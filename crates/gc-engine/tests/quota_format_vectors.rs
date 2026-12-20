//! Node vectors for quota formatting.
use gc_engine::upstream::quota_format::{
    QuotaMeter, format_countdown_in_zone, format_countdown_ms, format_countdown_with,
    format_percent, format_percent_value, normalize_weekly_quota_segments, quota_meter_copy,
    weekly_quota_meter,
};
use serde_json::{Value, json};
#[test]
fn quota_format_should_match_node_rounding_and_countdown_boundaries() {
    let data: Value = serde_json::from_str(include_str!("vectors/quota-format.json")).unwrap();
    for row in data["percentages"].as_array().unwrap() {
        assert_eq!(
            format_percent(row["value"].as_f64().unwrap()),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["percentValues"].as_array().unwrap() {
        let actual = format_percent_value(&row["value"]);
        if row["error"].as_bool().unwrap() {
            assert!(actual.is_err(), "{row}");
        } else {
            assert_eq!(actual.unwrap(), row["result"].as_str().unwrap(), "{row}");
        }
    }
    for row in data["parsed"].as_array().unwrap() {
        let parser = |s: &str| data["conversions"].get(s).and_then(Value::as_f64);
        let actual = format_countdown_with(
            &row["input"],
            1_700_000_000_000.0,
            row["lang"].as_str().unwrap(),
            &parser,
        );
        if row["error"].as_bool().unwrap() {
            assert!(actual.is_err(), "{row}");
        } else {
            assert_eq!(actual.unwrap().as_deref(), row["result"].as_str(), "{row}");
        }
    }
    for row in data["endToEnd"].as_array().unwrap() {
        let actual = format_countdown_in_zone(
            &row["input"],
            1_700_000_000_000.0,
            row["lang"].as_str().unwrap(),
            &jiff::tz::TimeZone::UTC,
        );
        if row["error"].as_bool().unwrap() {
            assert!(actual.is_err(), "{row}");
        } else {
            assert_eq!(actual.unwrap().as_deref(), row["result"].as_str(), "{row}");
        }
    }
    for row in data["countdowns"].as_array().unwrap() {
        assert_eq!(
            format_countdown_ms(
                row["target"].as_f64().unwrap(),
                row["now"].as_f64().unwrap(),
                row["lang"].as_str().unwrap()
            )
            .unwrap()
            .as_deref(),
            row["result"].as_str(),
            "{row}"
        );
    }
}
#[test]
fn weekly_meter_and_copy_should_match_node() {
    let data: Value = serde_json::from_str(include_str!("vectors/quota-format.json")).unwrap();
    let meters = data["meters"].as_array().unwrap();
    assert!(meters.len() > 140);
    for row in meters {
        let meter = weekly_quota_meter(
            &row["pool"],
            &row["config"],
            row["now"].as_f64().unwrap(),
            &jiff::tz::TimeZone::UTC,
        );
        let expected = &row["result"];
        assert_eq!(
            u64::from(meter.segments),
            expected["segments"].as_u64().unwrap(),
            "{row}"
        );
        assert_eq!(
            meter.future_active_days.map(u64::from),
            expected["futureActiveDays"].as_u64(),
            "{row}"
        );
        assert_eq!(meter.expected, expected["expected"].as_f64(), "{row}");
        assert_eq!(
            meter.pace.map(i64::from),
            expected["pace"].as_i64(),
            "{row}"
        );
    }
    for row in data["copies"].as_array().unwrap() {
        let input = &row["meter"];
        let meter = QuotaMeter {
            segments: 0,
            future_active_days: input["futureActiveDays"]
                .as_u64()
                .map(|n| u32::try_from(n).unwrap()),
            expected: input["expected"].as_f64(),
            pace: input["pace"].as_i64().map(|n| i32::try_from(n).unwrap()),
        };
        let (guide, status) = quota_meter_copy(&meter, row["lang"].as_str().unwrap()).unwrap();
        assert_eq!(guide, row["result"]["guide"].as_str().unwrap(), "{row}");
        assert_eq!(status, row["result"]["status"].as_str().unwrap(), "{row}");
    }
}

fn meter_at(now: &str, reset: &str, config: &Value) -> Result<QuotaMeter, jiff::Error> {
    let zone = jiff::tz::TimeZone::fixed(jiff::tz::offset(9));
    let at: jiff::Timestamp = now.parse()?;
    Ok(weekly_quota_meter(
        &json!({"id":"gemini:weekly","fraction":0.5,"resetTime":reset}),
        config,
        at.as_duration().as_secs_f64() * 1000.0,
        &zone,
    ))
}

#[test]
fn weekly_meter_days_follow_the_local_midnight_of_the_zone() {
    let reset = "2026-12-18T12:00:00+09:00";
    let before = meter_at("2026-12-14T23:59:59.999+09:00", reset, &json!({})).unwrap();
    let after = meter_at("2026-12-15T00:00:00+09:00", reset, &json!({})).unwrap();
    assert_eq!(before.future_active_days, Some(4));
    assert_eq!(after.future_active_days, Some(3));
}

#[test]
fn weekly_meter_counts_the_reset_day_only_from_noon() {
    let now = "2026-12-15T09:00:00+09:00";
    let morning = meter_at(now, "2026-12-18T11:59:00+09:00", &json!({})).unwrap();
    let noon = meter_at(now, "2026-12-18T12:00:00+09:00", &json!({})).unwrap();
    assert_eq!(morning.future_active_days, Some(2));
    assert_eq!(noon.future_active_days, Some(3));
}

#[test]
fn weekly_meter_caps_future_days_for_a_weekend_query() {
    // Saturday, with a Monday to Friday schedule and a reset next Saturday.
    let meter = meter_at(
        "2026-12-19T09:00:00+09:00",
        "2026-12-26T08:00:00+09:00",
        &json!({"weeklyQuotaDays":[1,2,3,4,5]}),
    )
    .unwrap();
    assert_eq!((meter.segments, meter.future_active_days), (5, Some(5)));
    assert_eq!(meter.expected, Some(1.0));
    assert_eq!(meter.pace, Some(-50));
}

#[test]
fn custom_segments_are_clamped_and_five_hour_pools_stay_plain() {
    for (value, segments) in [(1, 2), (2, 2), (10, 10), (11, 11), (25, 20)] {
        assert_eq!(normalize_weekly_quota_segments(&json!(value)), segments);
    }
    for config in [
        json!({}),
        json!({"weeklyQuotaSegmentMode":"custom","weeklyQuotaSegments":10}),
    ] {
        for id in ["gemini:5h", "claude:5h"] {
            let pool = json!({"id":id,"fraction":0.5,"resetTime":"2026-12-18T00:00:00Z"});
            let meter = weekly_quota_meter(&pool, &config, 1.8e12, &jiff::tz::TimeZone::UTC);
            assert_eq!(meter, QuotaMeter::default(), "{id}");
        }
    }
}

#[cfg(feature = "oracle")]
#[test]
fn quota_format_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-quota-format.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
