//! Engine-level context-source precedence with synthetic files and `NoDatabase`.
use super::{Value, json, put_hook, setup_mode};
use gc_engine::sources::context::source::HostContextSource;

#[test]
fn engine_uses_telemetry_then_injected_fallback_then_unavailable()
-> Result<(), Box<dyn std::error::Error>> {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("reward-context", now, true, "loop-end")?;
    let app = root.join("app");
    let home = root.join("home");
    let logs = app.join("brain/conv/.system_generated/logs");
    std::fs::create_dir_all(&logs)?;
    std::fs::create_dir_all(&home)?;
    std::fs::write(
        logs.join("transcript.jsonl"),
        "{\"type\":\"USER_INPUT\",\"content\":\"alpha\"}\n",
    )?;
    let source = HostContextSource::production(
        paths.active_conversation.clone(),
        Some(app.join("brain")),
        None,
        home,
        0.0,
    );
    engine.set_context_source(source);
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","turnId":"turn"}}),
        now,
    )?;
    std::fs::write(&paths.telemetry, json!({"conversation_id":"conv","context_window":{"context_window_size":200_000,"current_usage":{"input_tokens":12_000}},"model":{"display_name":"Telemetry model"}}).to_string())?;
    let telemetry = engine.tick(now, &mut |_, _| false)?;
    assert_eq!(
        telemetry.context.as_ref().unwrap()["used"].as_f64(),
        Some(12_000.0)
    );
    assert_eq!(telemetry.model_name, "Telemetry model");
    std::fs::remove_file(&paths.telemetry)?;
    let fallback = engine.tick(now + 2000.0, &mut |_, _| false)?;
    assert_eq!(fallback.context.as_ref().unwrap()["conversationId"], "conv");
    assert_eq!(fallback.context.as_ref().unwrap()["available"], true);
    assert_eq!(fallback.model_name, "Default model");
    std::fs::remove_file(logs.join("transcript.jsonl"))?;
    engine.set_context_source(HostContextSource::production(
        paths.active_conversation,
        Some(root.join("missing")),
        None,
        root.join("empty-home"),
        0.0,
    ));
    let unavailable = engine.tick(now + 4000.0, &mut |_, _| false)?;
    assert_eq!(unavailable.context, None::<Value>);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
