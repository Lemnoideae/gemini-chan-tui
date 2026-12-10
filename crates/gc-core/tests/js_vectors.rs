//! Differential tests of `gc_core::js` against committed Node output (`tests/oracle/p2/gen-js.mjs`).
#[cfg(test)]
mod tests {
    use gc_core::js::{self, Prop};
    use serde_json::{Value, json};
    use std::sync::LazyLock;

    static DATA: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("vectors/js.json")).unwrap());

    fn cases(name: &str) -> &'static [Value] {
        DATA[name].as_array().unwrap()
    }
    fn double(hex: &Value) -> f64 {
        f64::from_bits(u64::from_str_radix(hex.as_str().unwrap(), 16).unwrap())
    }
    fn hex(x: f64) -> String {
        format!("{:016x}", x.to_bits())
    }
    fn text(v: &Value) -> &str {
        v.as_str().unwrap()
    }
    /// Code-point ranges recorded by the generator, expanded.
    fn code_points(name: &str) -> Vec<u32> {
        cases(name)
            .iter()
            .flat_map(|r| {
                let r = r.as_array().unwrap();
                let lo = u32::try_from(r[0].as_u64().unwrap()).unwrap();
                let hi = u32::try_from(r[1].as_u64().unwrap()).unwrap();
                lo..=hi
            })
            .collect()
    }

    #[test]
    fn prototype_names_should_match_node() {
        let names = |kind: &str| -> Vec<&str> {
            DATA["prototypes"][kind]
                .as_array()
                .unwrap()
                .iter()
                .map(text)
                .collect()
        };
        assert_eq!(names("Object"), js::OBJECT_PROTOTYPE);
        assert_eq!(names("Array"), js::ARRAY_PROTOTYPE);
        assert_eq!(names("String"), js::STRING_PROTOTYPE);
        assert_eq!(names("Number"), js::NUMBER_PROTOTYPE);
        assert_eq!(names("Boolean"), js::BOOLEAN_PROTOTYPE);
    }

    #[test]
    fn character_classes_should_match_node_for_every_code_point() {
        let whitespace = code_points("whitespace");
        let terminators = code_points("lineTerminators");
        for c in (0..=0x0010_ffff).filter_map(char::from_u32) {
            let code = u32::from(c);
            assert_eq!(
                js::is_whitespace(c),
                whitespace.contains(&code),
                "{code:#x}"
            );
            assert_eq!(
                js::is_line_terminator(c),
                terminators.contains(&code),
                "{code:#x}"
            );
        }
    }

    #[test]
    fn lower_case_should_match_node_for_every_code_point() {
        let changed: std::collections::HashMap<u32, &str> = cases("lowerCase")
            .iter()
            .map(|e| (u32::try_from(e[0].as_u64().unwrap()).unwrap(), text(&e[1])))
            .collect();
        let differing: Vec<String> = (0..=0x0010_ffff)
            .filter_map(char::from_u32)
            .filter_map(|c| {
                let code = u32::from(c);
                let expected = changed
                    .get(&code)
                    .map_or_else(|| c.to_string(), |s| (*s).to_owned());
                let got = js::to_lower_case(&c.to_string());
                (got != expected).then(|| format!("U+{code:04X}: {got:?} != {expected:?}"))
            })
            .collect();
        assert!(differing.is_empty(), "{differing:#?}");
    }

    #[test]
    fn number_to_string_should_match_node() {
        for c in cases("numberToString") {
            assert_eq!(
                js::number_to_string(double(&c["x"])),
                text(&c["expected"]),
                "{c}"
            );
        }
    }

    #[test]
    fn math_round_should_match_node_bits() {
        for c in cases("mathRound") {
            assert_eq!(
                hex(js::math_round(double(&c["x"]))),
                text(&c["expected"]),
                "{c}"
            );
        }
    }

    #[test]
    fn to_fixed_should_match_node() {
        for c in cases("toFixed") {
            let digits = usize::try_from(c["digits"].as_u64().unwrap()).unwrap();
            assert_eq!(
                js::to_fixed(double(&c["x"]), digits),
                text(&c["expected"]),
                "{c}"
            );
        }
    }

    #[test]
    fn string_to_number_should_match_node_bits() {
        for c in cases("stringToNumber") {
            let got = js::string_to_number(text(&c["s"]));
            let expected = double(&c["expected"]);
            // Every NaN Number() makes is the same canonical NaN, so compare NaN as a class.
            if expected.is_nan() {
                assert!(got.is_nan(), "{c}: {got}");
            } else {
                assert_eq!(hex(got), text(&c["expected"]), "{c}");
            }
        }
    }

    #[test]
    fn conversions_should_match_node() {
        for c in cases("conversions") {
            let v = &c["v"];
            assert_eq!(js::truthy(v), c["truthy"].as_bool().unwrap(), "{c}");
            let string = js::to_string(v).unwrap_or_else(|_| "TypeError".to_owned());
            assert_eq!(string, text(&c["string"]), "{c}");
            match js::to_number(v) {
                Err(_) => assert_eq!(text(&c["number"]), "TypeError", "{c}"),
                Ok(n) if n.is_nan() => assert!(double(&c["number"]).is_nan(), "{c}"),
                Ok(n) => assert_eq!(hex(n), text(&c["number"]), "{c}"),
            }
        }
    }

    /// A [`Prop`] in the generator's shape: `{t: 'undefined' | 'builtin' | 'value', v, truthy}`.
    fn describe(prop: &Prop<'_>) -> Value {
        let value = match prop {
            Prop::Undefined => return json!({"t": "undefined"}),
            Prop::Builtin => return json!({"t": "builtin"}),
            Prop::Value(v) => (*v).clone(),
            Prop::Unit(c) => json!(c.to_string()),
            Prop::Length(n) => json!(n),
        };
        json!({"t": "value", "v": value, "truthy": prop.truthy()})
    }

    #[test]
    fn property_reads_should_match_node() {
        for c in cases("gets") {
            let first = js::get(&c["v"], text(&c["key"]));
            assert_eq!(describe(&first), c["expected"], "{c}");
            if !c["expected2"].is_null() {
                assert_eq!(
                    describe(&first.get(text(&c["key2"]))),
                    c["expected2"],
                    "{c}"
                );
            }
        }
    }

    #[test]
    fn entries_should_match_node() {
        for c in cases("entries") {
            let got: Vec<Value> = js::entries(&c["v"])
                .into_iter()
                .map(|(k, v)| json!([k, v]))
                .collect();
            assert_eq!(Value::Array(got), c["expected"], "{c}");
        }
    }

    #[test]
    fn posix_paths_should_match_node() {
        for c in cases("paths") {
            let p = text(&c["p"]);
            assert_eq!(js::posix_normalize(p), text(&c["normalize"]), "{c}");
            assert_eq!(js::posix_basename(p), text(&c["basename"]), "{c}");
            assert_eq!(js::posix_extname(p), text(&c["extname"]), "{c}");
        }
    }

    #[test]
    fn text_helpers_should_match_node() {
        for c in cases("texts") {
            let s = text(&c["s"]);
            assert_eq!(js::trim(s), text(&c["trim"]), "{c}");
            assert_eq!(js::to_lower_case(s), text(&c["lower"]), "{c}");
            let len = js::utf16_len(s);
            assert_eq!(
                len,
                usize::try_from(c["len"].as_u64().unwrap()).unwrap(),
                "{c}"
            );
            let index = |key: &str| usize::try_from(c[key].as_u64().unwrap()).unwrap().min(len);
            assert_eq!(
                js::utf16_slice(s, index("start"), index("end")),
                text(&c["slice"]),
                "{c}"
            );
        }
    }
}
