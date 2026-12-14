//! Overlay frame-quality labels and status messages in every supported language.
use gc_engine::l10n;
use serde_json::json;

const LANGUAGES: [&str; 5] = ["ko", "en", "ja", "zh", "zh-TW"];

/// `(key, [ko, en, ja, zh, zh-TW])` with `{done}` = 3 and `{total}` = 37 substituted.
const EXPECTED: [(&str, [&str; 5]); 7] = [
    (
        "overlay.frameQuality",
        ["화질", "Quality", "画質", "画质", "畫質"],
    ),
    (
        "overlay.frameQuality.standard",
        [
            "표준 (392×252)",
            "Standard (392×252)",
            "標準 (392×252)",
            "标准 (392×252)",
            "標準 (392×252)",
        ],
    ),
    (
        "overlay.frameQuality.hq",
        [
            "고화질 (560×360)",
            "High (560×360)",
            "高画質 (560×360)",
            "高画质 (560×360)",
            "高畫質 (560×360)",
        ],
    ),
    (
        "overlay.frameQuality.extracting",
        [
            "고화질 (추출 중 3/37)",
            "High (extracting 3/37)",
            "高画質 (抽出中 3/37)",
            "高画质 (提取中 3/37)",
            "高畫質 (擷取中 3/37)",
        ],
    ),
    (
        "overlay.frameQuality.started",
        [
            "고화질 프레임을 준비하고 있어 (3/37)",
            "Preparing high-quality frames (3/37)",
            "高画質フレームを準備中だよ (3/37)",
            "正在准备高画质帧 (3/37)",
            "正在準備高畫質影格 (3/37)",
        ],
    ),
    (
        "overlay.frameQuality.completed",
        [
            "고화질 모드로 전환했어!",
            "Switched to high-quality mode!",
            "高画質モードに切り替えたよ！",
            "已切换到高画质模式！",
            "已切換至高畫質模式！",
        ],
    ),
    (
        "overlay.frameQuality.failed",
        [
            "고화질 프레임 추출에 실패해서 표준 화질로 유지할게",
            "Failed to extract high-quality frames; staying on standard",
            "高画質フレームの抽出に失敗したため標準画質を続けるよ",
            "高画质帧提取失败，将继续使用标准画质",
            "高畫質影格擷取失敗，將維持標準畫質",
        ],
    ),
];

#[test]
fn frame_quality_keys_are_translated_in_every_language() {
    let values = json!({"done": 3, "total": 37});
    for (key, texts) in EXPECTED {
        for (language, expected) in LANGUAGES.into_iter().zip(texts) {
            assert_eq!(
                l10n::t(language, key, &values).unwrap(),
                expected,
                "{key} in {language}"
            );
        }
    }
}

#[test]
fn frame_quality_placeholders_stay_visible_without_values() {
    for language in LANGUAGES {
        let text = l10n::t(language, "overlay.frameQuality.extracting", &json!({})).unwrap();
        assert!(text.contains("{done}/{total}"), "{language}: {text}");
    }
}
