//! Overlay multi-monitor menu labels in every supported language.
use gc_engine::l10n;
use serde_json::json;

const LANGUAGES: [&str; 5] = ["ko", "en", "ja", "zh", "zh-TW"];

/// `(key, [ko, en, ja, zh, zh-TW])`.
const EXPECTED: [(&str, [&str; 5]); 3] = [
    (
        "overlay.monitor",
        ["모니터", "Monitor", "モニター", "显示器", "顯示器"],
    ),
    (
        "overlay.monitorAuto",
        ["자동", "Automatic", "自動", "自动", "自動"],
    ),
    (
        "overlay.monitorDisconnected",
        [
            "연결 해제됨",
            "disconnected",
            "未接続",
            "已断开",
            "已中斷連線",
        ],
    ),
];

#[test]
fn monitor_keys_are_translated_in_every_language() {
    for (key, texts) in EXPECTED {
        for (language, expected) in LANGUAGES.into_iter().zip(texts) {
            assert_eq!(
                l10n::t(language, key, &json!({})).unwrap(),
                expected,
                "{key} in {language}"
            );
        }
    }
}
