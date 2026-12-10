//! Compare pure statusline formatting and telemetry with isolated Node oracle vectors.
#[cfg(test)]
mod tests {
    use gc_core::{
        js,
        json::{parse_js_json, to_js_string},
        runtime::telemetry_record,
        statusline::format_line,
    };
    use serde_json::Value;

    fn input(case: &Value) -> String {
        if let Some(hex) = case["stdin_hex"].as_str() {
            let bytes = hex
                .as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect::<Vec<_>>();
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            case["stdin"].as_str().unwrap().to_owned()
        }
    }

    #[test]
    fn statusline_and_telemetry_match_node() {
        let root: Value = serde_json::from_str(include_str!("vectors/statusline.json")).unwrap();
        let cases = root["cases"].as_array().unwrap();
        assert!(cases.len() >= 1500);
        for (i, case) in cases.iter().enumerate() {
            let raw = input(case);
            let parsed = parse_js_json(js::trim(&raw));
            let Some(payload) = parsed.as_ref().and_then(Value::as_object) else {
                assert!(case["telemetry"].is_null(), "case {i}: {case}");
                assert_eq!(case["stdout"], "", "case {i}");
                continue;
            };
            let now = case["now"].as_f64().unwrap();
            if !case["lonely"].as_bool().unwrap() {
                let file = format!(
                    "{}\n",
                    to_js_string(&Value::Object(telemetry_record(now, payload)))
                );
                assert_eq!(
                    file,
                    case["telemetry"].as_str().unwrap(),
                    "telemetry case {i}: {case}"
                );
            }
            if case["silent"] == "1" {
                assert_eq!(case["stdout"], "", "silent case {i}");
                continue;
            }
            let state = case["state"].as_str().and_then(parse_js_json);
            let output = format_line(payload, state.as_ref(), now);
            let expected = case["stdout"].as_str().unwrap();
            if expected.is_empty() {
                assert!(output.is_err(), "expected JS TypeError case {i}: {case}");
            } else {
                assert_eq!(
                    format!("{}\n", output.unwrap()),
                    expected,
                    "stdout case {i}: {case}"
                );
            }
        }
    }
}
