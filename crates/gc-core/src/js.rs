//! JavaScript value semantics needed to port the hook and statusline scripts byte for byte (P2 plan
//! §3, P2-D3).
//!
//! Values are [`serde_json::Value`], what `JSON.parse` produces. Rust strings cannot hold a lone
//! UTF-16 surrogate, so where JavaScript would create one (indexing or cutting a surrogate pair)
//! these helpers produce U+FFFD, which is also what Node writes for it to a UTF-8 stream.

mod number;
mod path;
mod text;

use std::borrow::Cow;

use serde_json::Value;

use crate::json::{array_index, js_entries};

pub use number::{math_round, number_to_string, string_to_number, to_fixed};
pub use path::{posix_basename, posix_extname, posix_normalize};
pub use text::{is_line_terminator, is_whitespace, to_lower_case, trim, utf16_len, utf16_slice};

/// The `TypeError` that `ToPrimitive` throws for a JSON object with an own `toString` key: the key
/// shadows `Object.prototype.toString` with a value that is not callable, and the inherited
/// `valueOf` returns the object itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeError;

impl std::fmt::Display for TypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cannot convert object to primitive value")
    }
}

impl std::error::Error for TypeError {}

/// `ToBoolean`: `false` for `null`, `false`, `0`, `-0`, `NaN` and `""`.
#[must_use]
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `ToString`, as a template literal or `String(value)` applies it.
///
/// # Errors
///
/// [`TypeError`] for an object with an own `toString` key, or an array containing one.
pub fn to_string(value: &Value) -> Result<String, TypeError> {
    match value {
        Value::Null => Ok("null".to_owned()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Number(n) => Ok(number_to_string(n.as_f64().unwrap_or(f64::NAN))),
        Value::String(s) => Ok(s.clone()),
        Value::Array(items) => join(items),
        Value::Object(map) if map.contains_key("toString") => Err(TypeError),
        Value::Object(_) => Ok("[object Object]".to_owned()),
    }
}

/// `Array.prototype.join(',')`: `null` elements become empty strings.
fn join(items: &[Value]) -> Result<String, TypeError> {
    let mut out = String::new();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if !item.is_null() {
            out.push_str(&to_string(item)?);
        }
    }
    Ok(out)
}

/// `ToNumber` (`Number(value)`).
///
/// # Errors
///
/// [`TypeError`] in the same cases as [`to_string`].
pub fn to_number(value: &Value) -> Result<f64, TypeError> {
    match value {
        Value::Null => Ok(0.0),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => Ok(string_to_number(s)),
        Value::Array(items) => Ok(string_to_number(&join(items)?)),
        Value::Object(_) => to_string(value).map(|_| f64::NAN),
    }
}

/// Own property names of the built-in prototypes in Node v26 (`Object.getOwnPropertyNames`), used
/// to decide whether a property read on a JSON value finds an inherited built-in. The oracle
/// vectors record the same lists, so a Node upgrade that changes them fails the oracle test.
pub const OBJECT_PROTOTYPE: &[&str] = &[
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];
/// See [`OBJECT_PROTOTYPE`].
pub const ARRAY_PROTOTYPE: &[&str] = &[
    "length",
    "constructor",
    "at",
    "concat",
    "copyWithin",
    "fill",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "lastIndexOf",
    "pop",
    "push",
    "reverse",
    "shift",
    "unshift",
    "slice",
    "sort",
    "splice",
    "includes",
    "indexOf",
    "join",
    "keys",
    "entries",
    "values",
    "forEach",
    "filter",
    "flat",
    "flatMap",
    "map",
    "every",
    "some",
    "reduce",
    "reduceRight",
    "toReversed",
    "toSorted",
    "toSpliced",
    "with",
    "toLocaleString",
    "toString",
];
/// See [`OBJECT_PROTOTYPE`].
pub const STRING_PROTOTYPE: &[&str] = &[
    "length",
    "constructor",
    "anchor",
    "at",
    "big",
    "blink",
    "bold",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "concat",
    "endsWith",
    "fontcolor",
    "fontsize",
    "fixed",
    "includes",
    "indexOf",
    "isWellFormed",
    "italics",
    "lastIndexOf",
    "link",
    "localeCompare",
    "match",
    "matchAll",
    "normalize",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "search",
    "slice",
    "small",
    "split",
    "strike",
    "sub",
    "substr",
    "substring",
    "sup",
    "startsWith",
    "toString",
    "toWellFormed",
    "trim",
    "trimStart",
    "trimLeft",
    "trimEnd",
    "trimRight",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "toLowerCase",
    "toUpperCase",
    "valueOf",
];
/// See [`OBJECT_PROTOTYPE`].
pub const NUMBER_PROTOTYPE: &[&str] = &[
    "constructor",
    "toExponential",
    "toFixed",
    "toPrecision",
    "toString",
    "valueOf",
    "toLocaleString",
];
/// See [`OBJECT_PROTOTYPE`].
pub const BOOLEAN_PROTOTYPE: &[&str] = &["constructor", "toString", "valueOf"];

/// The result of `value[key]` on a JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum Prop<'a> {
    /// `undefined`.
    Undefined,
    /// An own property of an object or an element of an array.
    Value(&'a Value),
    /// One UTF-16 code unit of a string, read by index (U+FFFD for half of a surrogate pair).
    Unit(char),
    /// The `length` of an array or a string, in elements or UTF-16 code units.
    Length(usize),
    /// An inherited built-in: a function, or a prototype object for `__proto__`. Always truthy.
    /// [`Prop::get`] on one is `undefined`, which holds for the data keys this crate reads but not
    /// for names functions or prototypes have themselves (`length`, `name`, `call`, ...).
    Builtin,
}

impl<'a> Prop<'a> {
    /// `ToBoolean` of the property value.
    #[must_use]
    pub fn truthy(&self) -> bool {
        match self {
            Self::Undefined => false,
            Self::Value(value) => truthy(value),
            Self::Unit(_) | Self::Builtin => true,
            Self::Length(n) => *n != 0,
        }
    }

    /// The stored value, when the property is one.
    #[must_use]
    pub fn value(&self) -> Option<&'a Value> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }

    /// Reads a property of this property value (`prop?.[key]`; `undefined` stays `undefined`).
    /// See [`Prop::Builtin`] for its one approximation.
    #[must_use]
    pub fn get(&self, key: &str) -> Prop<'a> {
        match self {
            Self::Value(value) => get(value, key),
            Self::Unit(unit) => match key {
                "length" => Self::Length(1),
                "0" => Self::Unit(*unit),
                _ if array_index(key).is_some() => Self::Undefined,
                _ => primitive_get(key, STRING_PROTOTYPE),
            },
            Self::Length(_) => primitive_get(key, NUMBER_PROTOTYPE),
            // Functions and `Object.prototype` have no own property this crate reads.
            Self::Undefined | Self::Builtin => Self::Undefined,
        }
    }
}

/// `value[key]` for a JSON value. `null` yields [`Prop::Undefined`] as `null?.[key]` does; callers
/// that must throw on `null` check for it first.
#[must_use]
pub fn get<'a>(value: &'a Value, key: &str) -> Prop<'a> {
    match value {
        Value::Null => Prop::Undefined,
        Value::Object(map) => map
            .get(key)
            .map_or_else(|| primitive_get(key, &[]), Prop::Value),
        Value::Array(items) => {
            if key == "length" {
                return Prop::Length(items.len());
            }
            match array_index(key) {
                Some(index) => usize::try_from(index)
                    .ok()
                    .and_then(|index| items.get(index))
                    .map_or(Prop::Undefined, Prop::Value),
                None => primitive_get(key, ARRAY_PROTOTYPE),
            }
        }
        Value::String(s) => {
            if key == "length" {
                return Prop::Length(utf16_len(s));
            }
            match array_index(key) {
                Some(index) => usize::try_from(index)
                    .ok()
                    .and_then(|index| s.encode_utf16().nth(index))
                    .map_or(Prop::Undefined, |unit| Prop::Unit(unit_char(unit))),
                None => primitive_get(key, STRING_PROTOTYPE),
            }
        }
        Value::Number(_) => primitive_get(key, NUMBER_PROTOTYPE),
        Value::Bool(_) => primitive_get(key, BOOLEAN_PROTOTYPE),
    }
}

/// A key that is not an own property: a built-in if the prototype chain (`own_prototype`, then
/// `Object.prototype`) has it.
fn primitive_get(key: &str, own_prototype: &[&str]) -> Prop<'static> {
    if own_prototype.contains(&key) || OBJECT_PROTOTYPE.contains(&key) {
        Prop::Builtin
    } else {
        Prop::Undefined
    }
}

fn unit_char(unit: u16) -> char {
    char::from_u32(u32::from(unit)).unwrap_or('\u{fffd}')
}

/// `Object.entries(value)` for a JSON value that is not `null`: object properties in JavaScript
/// order, array elements by index, and string code units by index. Numbers and booleans have none.
#[must_use]
pub fn entries(value: &Value) -> Vec<(Cow<'_, str>, Cow<'_, Value>)> {
    match value {
        Value::Object(map) => js_entries(map)
            .into_iter()
            .map(|(key, value)| (Cow::Borrowed(key.as_str()), Cow::Borrowed(value)))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, value)| (Cow::Owned(i.to_string()), Cow::Borrowed(value)))
            .collect(),
        Value::String(s) => s
            .encode_utf16()
            .enumerate()
            .map(|(i, unit)| {
                (
                    Cow::Owned(i.to_string()),
                    Cow::Owned(Value::String(unit_char(unit).to_string())),
                )
            })
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn own_to_string_key_should_make_conversion_throw() {
        assert_eq!(to_string(&json!({"toString": 1})), Err(TypeError));
        assert_eq!(to_number(&json!([{"toString": 1}])), Err(TypeError));
        assert_eq!(
            to_string(&json!({"valueOf": 1})),
            Ok("[object Object]".into())
        );
    }

    #[test]
    fn inherited_names_should_be_truthy_builtins() {
        assert_eq!(get(&json!({}), "toString"), Prop::Builtin);
        assert_eq!(get(&json!([]), "length"), Prop::Length(0));
        assert!(!get(&json!([]), "length").truthy());
        assert_eq!(get(&json!("a😀"), "1"), Prop::Unit('\u{fffd}'));
        assert_eq!(get(&json!(5), "toFixed"), Prop::Builtin);
        assert_eq!(get(&json!(5), "map"), Prop::Undefined);
    }
}
