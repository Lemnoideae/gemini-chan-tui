//! Registry and typed-view contracts.
#[cfg(test)]
mod tests {
    use gc_core::{json::WriteStyle, paths::Paths, runtime::*};
    use serde_json::json;
    use std::path::Path;
    #[test]
    fn registry_paths_styles_and_write_ownership() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve(dir.path(), |_| None);
        let entries = [
            (RuntimeFile::TuiConfig, "tui-config.json", WriteStyle::Tui),
            (
                RuntimeFile::OverlayConfig,
                "overlay-config.json",
                WriteStyle::Tui,
            ),
            (RuntimeFile::HookHint, "tui-hook-hint.json", WriteStyle::Tui),
            (
                RuntimeFile::Telemetry,
                "cli-telemetry.json",
                WriteStyle::Tui,
            ),
            (RuntimeFile::HookState, "state.json", WriteStyle::Upstream),
            (
                RuntimeFile::RoutineGreetings,
                "routine-greetings.json",
                WriteStyle::Upstream,
            ),
            (
                RuntimeFile::QuotaSnapshot,
                "quota-snapshot.json",
                WriteStyle::Upstream,
            ),
            (
                RuntimeFile::CustomQuotes,
                "custom-quotes.json",
                WriteStyle::Upstream,
            ),
        ];
        for (file, name, style) in entries {
            assert_eq!(file.path(&paths), paths.runtime_dir.join(name));
            assert_eq!(file.owner_style(), style);
            let result = write_runtime_file(&paths, file, &json!({"ok":true}));
            if style == WriteStyle::Tui {
                result.unwrap();
                assert_eq!(
                    std::fs::read(file.path(&paths)).unwrap(),
                    b"{\"ok\":true}\n"
                );
            } else {
                assert_eq!(
                    result.unwrap_err().kind(),
                    std::io::ErrorKind::PermissionDenied
                );
                assert!(!file.path(&paths).exists());
            }
        }
        assert!(paths.runtime_dir.starts_with(Path::new(dir.path())));
    }
    #[test]
    fn typed_views_keep_raw_and_reject_wrong_types() {
        let raw = json!({"skin":"bad-custom-is-still-a-string","renderer":"kitty","scale":"auto","language":"ko","playerName":"Player","configVersion":-1.5,"petCount":-9,"showBubble":true,"quietBubbles":false,"autoMode":true,"pinned":null,"quotaSelection":"p","transitionMode":"immediate","unknown":42});
        let c = TuiConfigView::new(&raw);
        assert_eq!(c.raw(), &raw);
        assert_eq!(c.skin(), Some("bad-custom-is-still-a-string"));
        assert_eq!(c.config_version(), Some(-1.5));
        assert_eq!(c.pet_count(), Some(-9.0));
        assert_eq!(c.pinned(), Some(&serde_json::Value::Null));
        assert_eq!(c.quota_selection().and_then(|v| v.as_str()), Some("p"));
        assert_eq!(c.transition_mode(), Some("immediate"));
        let wrong = json!({"skin":2,"renderer":"not-renderer","scale":3,"language":"x","playerName":false,"configVersion":"1","petCount":null,"showBubble":"true","quietBubbles":0,"autoMode":[],"pinned":false,"quotaSelection":{},"transitionMode":"bad"});
        let c = TuiConfigView::new(&wrong);
        assert_eq!(c.skin(), None);
        assert_eq!(c.renderer(), None);
        assert_eq!(c.scale(), None);
        assert_eq!(c.language(), None);
        assert_eq!(c.player_name(), None);
        assert_eq!(c.config_version(), None);
        assert_eq!(c.pet_count(), None);
        assert_eq!(c.show_bubble(), None);
        assert_eq!(c.quiet_bubbles(), None);
        assert_eq!(c.auto_mode(), None);
        assert_eq!(c.pinned(), None);
        assert_eq!(c.quota_selection(), None);
        assert_eq!(c.transition_mode(), None);
        let good = json!({"ctxPos":{"marginX":-2.5,"marginY":6},"quotaPos":null,"size":9,"shadow":"strong","showCtx":false});
        let o = OverlayConfigView::new(&good);
        assert!(o.ctx_pos().is_some());
        assert_eq!(o.quota_pos(), Some(&serde_json::Value::Null));
        assert_eq!(o.size(), Some(9.0));
        assert_eq!(o.shadow(), Some("strong"));
        assert_eq!(o.show_ctx(), Some(false));
        let bad = json!({"ctxPos":{"marginX":"1","marginY":2},"quotaPos":[],"size":"9","shadow":"bad","showCtx":0});
        let o = OverlayConfigView::new(&bad);
        assert_eq!(o.ctx_pos(), None);
        assert_eq!(o.quota_pos(), None);
        assert_eq!(o.size(), None);
        assert_eq!(o.shadow(), None);
        assert_eq!(o.show_ctx(), None);
        for quality in ["standard", "hq"] {
            let raw = json!({ "frameQuality": quality });
            assert_eq!(OverlayConfigView::new(&raw).frame_quality(), Some(quality));
        }
        for quality in [json!("ultra"), json!(1), json!(null), json!(["hq"])] {
            let raw = json!({ "frameQuality": quality });
            assert_eq!(OverlayConfigView::new(&raw).frame_quality(), None);
        }
        let good = json!({"version":1,"activeConversationId":"id","updatedAt":2,"conversations":{},"conversation_id":"id","model":{},"latestConversationId":"id","sessions":{},"quota":{},"quotaUpdatedAt":null,"states":{},"ambient":["hi"],"languages":{},"desktop":{},"sidecar":{}});
        assert_eq!(HookHintView::new(&good).version(), Some(1.0));
        assert!(HookHintView::new(&good).conversations().is_some());
        assert!(TelemetryView::new(&good).model().is_some());
        assert!(HookStateView::new(&good).sessions().is_some());
        assert!(QuotaSnapshotView::new(&good).quota().is_some());
        assert!(CustomQuotesView::new(&good).ambient().is_some());
        assert!(RoutineGreetingsView::new(&good).desktop().is_some());
        let wrong = json!({"version":"1","conversations":[],"model":null,"sessions":false,"quota":[],"ambient":[1],"desktop":[]});
        assert_eq!(HookHintView::new(&wrong).version(), None);
        assert_eq!(HookHintView::new(&wrong).conversations(), None);
        assert_eq!(TelemetryView::new(&wrong).model(), None);
        assert_eq!(HookStateView::new(&wrong).sessions(), None);
        assert_eq!(QuotaSnapshotView::new(&wrong).quota(), None);
        assert_eq!(CustomQuotesView::new(&wrong).ambient(), None);
        assert_eq!(RoutineGreetingsView::new(&wrong).desktop(), None);
    }
    #[test]
    fn overlay_frame_quality_defaults_to_standard_and_accepts_known_values() {
        let defaults = overlay_defaults();
        assert_eq!(defaults["frameQuality"], json!("standard"));
        for quality in ["standard", "hq"] {
            let patch = validate_overlay_patch(&json!({ "frameQuality": quality }), &defaults);
            assert_eq!(patch.get("frameQuality"), Some(&json!(quality)));
        }
        for quality in [
            json!("ultra"),
            json!("HQ"),
            json!(123),
            json!(true),
            json!(null),
        ] {
            let patch = validate_overlay_patch(&json!({ "frameQuality": quality }), &defaults);
            assert!(patch.is_empty(), "accepted {quality}: {patch:?}");
        }
        assert_eq!(
            overlay_saved(Some(&json!({ "frameQuality": "hq" })))["frameQuality"],
            json!("hq")
        );
        assert_eq!(overlay_saved(None)["frameQuality"], json!("standard"));
    }
    #[test]
    fn overlay_monitor_view_accepts_null_and_strings_only() {
        let null = json!({ "monitor": null });
        assert_eq!(
            OverlayConfigView::new(&null).monitor(),
            Some(&serde_json::Value::Null)
        );
        let name = json!({ "monitor": "DP-1" });
        assert_eq!(
            OverlayConfigView::new(&name).monitor(),
            Some(&json!("DP-1"))
        );
        assert_eq!(OverlayConfigView::new(&json!({})).monitor(), None);
        for bad in [
            json!(1),
            json!(true),
            json!(["DP-1"]),
            json!({"name": "DP-1"}),
        ] {
            let raw = json!({ "monitor": bad });
            assert_eq!(OverlayConfigView::new(&raw).monitor(), None);
        }
    }
    #[test]
    fn overlay_monitor_defaults_to_null_and_validates_patches() {
        let defaults = overlay_defaults();
        assert_eq!(defaults["monitor"], serde_json::Value::Null);
        let accepted = [
            (json!(null), json!(null)),
            (json!("auto"), json!(null)),
            (json!("  auto  "), json!(null)),
            (json!("DP-1"), json!("DP-1")),
            (json!("  HDMI-A-1  "), json!("HDMI-A-1")),
            (json!("a".repeat(128)), json!("a".repeat(128))),
            (json!("Auto"), json!("Auto")),
        ];
        for (input, expected) in accepted {
            let patch = validate_overlay_patch(&json!({ "monitor": input }), &defaults);
            assert_eq!(patch.get("monitor"), Some(&expected), "input {input}");
        }
        let rejected = [
            json!(""),
            json!("   "),
            json!("DP-1\n"),
            json!("\tDP-1"),
            json!("DP\n-1"),
            json!("DP\t-1"),
            json!("\u{7f}"),
            json!("a".repeat(129)),
            json!(1),
            json!(true),
            json!(["DP-1"]),
            json!({"name": "DP-1"}),
        ];
        for input in rejected {
            let patch = validate_overlay_patch(&json!({ "monitor": input }), &defaults);
            assert!(patch.is_empty(), "accepted {input}: {patch:?}");
        }
    }
    #[test]
    fn overlay_monitor_is_saved_and_survives_position_reset() {
        assert_eq!(
            overlay_saved(Some(&json!({ "monitor": "DP-1" })))["monitor"],
            json!("DP-1")
        );
        assert_eq!(
            overlay_saved(Some(&json!({ "monitor": "  auto " })))["monitor"],
            serde_json::Value::Null
        );
        assert_eq!(
            overlay_saved(Some(&json!({ "monitor": 7 })))["monitor"],
            serde_json::Value::Null
        );
        assert_eq!(overlay_saved(None)["monitor"], serde_json::Value::Null);
        let saved = overlay_saved(Some(&json!({ "monitor": "DP-1", "marginX": 99 })));
        let reset = reset_overlay_positions(&saved);
        assert_eq!(reset["monitor"], json!("DP-1"));
        assert_eq!(reset["marginX"], json!(24));
    }
}
