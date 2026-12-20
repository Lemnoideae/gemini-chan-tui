//! Upstream 2.0.0 behavior that the recorded vectors do not pin down on their own.
use gc_engine::{
    clock::LocalClock,
    engine::config::initial_config,
    frames::actions::{ActionDef, GEMINI_WORK_VARIANTS},
    l10n::action_label,
    random::Mulberry32,
    upstream::{
        quota::{LOW_QUOTA_THRESHOLD, bound_quota_tier},
        routine,
    },
};
use serde_json::{Value, json};

#[test]
fn low_quota_starts_below_twenty_percent() {
    assert!((LOW_QUOTA_THRESHOLD - 0.2).abs() < f64::EPSILON);
    for (fraction, tier) in [
        (0.19, "low"),
        (0.20, "half"),
        (0.50, "half"),
        (0.51, "normal"),
    ] {
        let quota = json!({"available":true,"windows":{"geminiWeekly":{"fraction":fraction}}});
        let bound = bound_quota_tier(&quota, "gemini:weekly");
        assert_eq!(bound["tier"], tier, "{fraction}");
        assert_eq!(bound["low"], Value::Bool(tier == "low"), "{fraction}");
    }
}

#[test]
fn a_pinned_low_quota_pose_from_older_builds_returns_to_auto_mode() {
    let ids = [
        "idle".to_owned(),
        "low_quota".to_owned(),
        "coffee".to_owned(),
    ];
    let auto = |saved: Value| {
        initial_config(&saved, &json!({}), &json!({}), &ids).config["autoMode"].clone()
    };
    assert_eq!(auto(json!({"pinned":"low_quota","autoMode":false})), true);
    assert_eq!(auto(json!({"pinned":"coffee","autoMode":false})), false);
}

#[test]
fn the_low_quota_reminder_is_offered_once_and_only_while_low() {
    let routine = routine::evaluate(LocalClock::new(jiff::tz::TimeZone::UTC).at(0.0));
    let actions = ["coffee".to_owned(), "low_quota".to_owned()];
    let picks = |tier: &str, last: Option<&str>| {
        let mut rng = Mulberry32::new(7);
        (0..200)
            .filter(|_| {
                routine::pick_ambient(&actions, &routine, false, tier, last, &mut rng)
                    == Some("low_quota")
            })
            .count()
    };
    for tier in ["low", "critical", "empty"] {
        assert!(picks(tier, None) > 0, "{tier}");
        assert_eq!(picks(tier, Some("low_quota")), 0, "{tier} back to back");
    }
    for tier in ["half", "normal"] {
        assert_eq!(picks(tier, None), 0, "{tier}");
    }
}

#[test]
fn work_variations_borrow_their_parent_label() {
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    for language in ["ko", "en"] {
        for (variant, parent) in GEMINI_WORK_VARIANTS {
            assert_eq!(
                action_label(language, variant, Some("fallback"), 0.0, &clock),
                action_label(language, parent, Some("fallback"), 0.0, &clock),
                "{language} {variant}"
            );
        }
    }
}

#[test]
fn ambient_one_shot_flags_survive_catalog_parsing() {
    let action = ActionDef::from_value(
        &json!({"id":"low_quota","oneShot":true,"idleAmbient":true,"group":"reaction"}),
    );
    assert_eq!(action.extra["oneShot"], true);
    assert_eq!(action.extra["idleAmbient"], true);
}
