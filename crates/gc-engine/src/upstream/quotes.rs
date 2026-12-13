//! Quote pool merging and shuffle-bag selection.
use crate::Rng;
use serde_json::{Map, Value};
use std::collections::HashMap;

fn clean(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |array| {
            array
                .iter()
                .filter_map(Value::as_str)
                .map(gc_core::js::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
}
fn merge(builtin: Option<&Value>, custom: Option<&Value>) -> Value {
    let mut out = Vec::new();
    for line in clean(builtin).into_iter().chain(clean(custom)) {
        if !out.contains(&line) {
            out.push(line);
        }
    }
    Value::Array(out.into_iter().map(Value::String).collect())
}
/// Merge selected action and ambient pools, retaining upstream greeting and pout data.
#[must_use]
pub fn merge_quotes(ids: &[String], builtin: &Value, custom: &Value) -> Value {
    let mut states = Map::new();
    for id in ids {
        let base = builtin
            .get("states")
            .and_then(|v| v.get(id))
            .filter(|v| !v.is_null())
            .or_else(|| builtin.get("upcomingActions").and_then(|v| v.get(id)));
        states.insert(
            id.clone(),
            merge(base, custom.get("states").and_then(|v| v.get(id))),
        );
    }
    let mut out = Map::new();
    out.insert("states".into(), Value::Object(states));
    if let Some(v) = builtin.get("greetings").filter(|v| gc_core::js::truthy(v)) {
        out.insert("greetings".into(), v.clone());
    }
    out.insert(
        "ambient".into(),
        merge(builtin.get("ambient"), custom.get("ambient")),
    );
    if let Some(v) = builtin.get("pout").filter(|v| gc_core::js::truthy(v)) {
        out.insert("pout".into(), v.clone());
    }
    Value::Object(out)
}
/// Merge English and each supplied localized quote book.
#[must_use]
pub fn merge_localized_quotes(
    ids: &[String],
    builtin: &Value,
    localized: &Value,
    custom: &Value,
) -> Value {
    let mut out = Map::new();
    out.insert("en".into(), merge_quotes(ids, builtin, custom));
    if let Some(books) = localized.as_object() {
        for (language, book) in books {
            out.insert(
                language.clone(),
                merge_quotes(
                    ids,
                    book,
                    custom
                        .get("languages")
                        .and_then(|v| v.get(language))
                        .unwrap_or(&Value::Null),
                ),
            );
        }
    }
    Value::Object(out)
}
/// Quote shuffle bags and per-action previous quote.
#[derive(Debug, Default)]
pub struct QuotePicker {
    bags: HashMap<String, Vec<QuoteItem>>,
    ambient_bag: Vec<QuoteItem>,
    last: HashMap<String, QuoteItem>,
}
#[derive(Clone, Debug)]
struct QuoteItem {
    value: Value,
    origin: String,
    index: usize,
}
impl QuoteItem {
    fn same_as(&self, other: &Self) -> bool {
        match (&self.value, &other.value) {
            (Value::Array(_) | Value::Object(_), Value::Array(_) | Value::Object(_)) => {
                self.origin == other.origin && self.index == other.index
            }
            (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
            (a, b) => a == b,
        }
    }
}
/// A quote pool cannot be iterated by JavaScript's spread operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NonIterablePool;
impl std::fmt::Display for NonIterablePool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("quote pool is not iterable")
    }
}
impl std::error::Error for NonIterablePool {}
fn draw(
    bag: &mut Vec<QuoteItem>,
    pool: Option<&[QuoteItem]>,
    previous: Option<&QuoteItem>,
    rng: &mut impl Rng,
) -> Result<Option<QuoteItem>, NonIterablePool> {
    if !bag
        .iter()
        .any(|line| previous.is_none_or(|p| !line.same_as(p)))
    {
        *bag = pool.ok_or(NonIterablePool)?.to_vec();
        for i in (1..bag.len()).rev() {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "JavaScript's Math.floor(random() * (index + 1)) for finite RNG draws"
            )]
            let j = (rng.next_f64() * (i + 1) as f64).floor() as usize;
            bag.swap(i, j);
        }
    }
    Ok(bag
        .iter()
        .position(|line| previous.is_none_or(|p| !line.same_as(p)))
        .map(|index| bag.remove(index)))
}
impl QuotePicker {
    /// Pick a quote for an action, consuming the shared random stream.
    ///
    /// # Errors
    /// Returns an error when a selected pool must be refilled but is not iterable.
    pub fn pick(
        &mut self,
        id: &str,
        allow_ambient: bool,
        book: &Value,
        rng: &mut impl Rng,
    ) -> Result<Option<Value>, NonIterablePool> {
        let previous = self.last.get(id).cloned();
        let pool_value = book
            .get("states")
            .and_then(|v| v.get(id))
            .filter(|v| !v.is_null())
            .or_else(|| {
                id.strip_prefix("greeting_")
                    .and_then(|key| book.get("greetings").and_then(|g| g.get(key)))
            })
            .filter(|value| !value.is_null());
        let raw = |value: Option<&Value>, origin: &str| -> Option<Vec<QuoteItem>> {
            let values: Vec<Value> = match value {
                None => Vec::new(),
                Some(Value::Array(items)) => items.clone(),
                Some(Value::String(text)) => {
                    text.chars().map(|c| Value::String(c.to_string())).collect()
                }
                _ => return None,
            };
            Some(
                values
                    .into_iter()
                    .enumerate()
                    .map(|(index, value)| QuoteItem {
                        value,
                        origin: origin.to_owned(),
                        index,
                    })
                    .collect(),
            )
        };
        let pool = raw(pool_value, id);
        let ambient = raw(book.get("ambient"), "\0ambient");
        let use_ambient = if id != "idle" || !allow_ambient {
            false
        } else {
            match book.get("ambient") {
                None | Some(Value::Null) => return Err(NonIterablePool),
                Some(Value::Array(values)) => !values.is_empty(),
                Some(Value::String(text)) => !text.is_empty(),
                Some(Value::Object(map)) => match map.get("length") {
                    Some(length) => {
                        gc_core::js::to_number(length).map_err(|_| NonIterablePool)? > 0.0
                    }
                    None => false,
                },
                Some(_) => false,
            }
        };
        let prefer_ambient = use_ambient && rng.next_f64() < 0.25;
        let state_bag = self.bags.entry(id.to_owned()).or_default();
        let quote = if prefer_ambient {
            let first = draw(
                &mut self.ambient_bag,
                ambient.as_deref(),
                previous.as_ref(),
                rng,
            )?;
            if first.as_ref().is_none_or(|v| v.value.is_null()) {
                draw(state_bag, pool.as_deref(), previous.as_ref(), rng)?
            } else {
                first
            }
        } else {
            let first = draw(state_bag, pool.as_deref(), previous.as_ref(), rng)?;
            if first.as_ref().is_none_or(|v| v.value.is_null()) && use_ambient {
                draw(
                    &mut self.ambient_bag,
                    ambient.as_deref(),
                    previous.as_ref(),
                    rng,
                )?
            } else if first.as_ref().is_some_and(|v| v.value.is_null()) {
                None
            } else {
                first
            }
        };
        if let Some(line) = &quote {
            self.last.insert(id.into(), line.clone());
        }
        Ok(quote
            .filter(|item| !item.value.is_null())
            .or(previous)
            .map(|item| item.value))
    }
}
