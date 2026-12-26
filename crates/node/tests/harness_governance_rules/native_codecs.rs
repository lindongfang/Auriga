//! 保护两轨已经迁出的协议职责，内置驱动不选择保留未知通知原文。

use super::{
    Path, collect_rust_files, extract_rust_string_literals, mask_rust_literals,
    strip_cfg_test_items, strip_rust_comments,
};

fn production(source: &str) -> String {
    strip_cfg_test_items(&strip_rust_comments(source))
}

fn duplicates_codec(source: &str) -> bool {
    let prod = production(source);
    let code = mask_rust_literals(&prod);
    if code.contains("_with_unknown_frames") || code.contains("unknown_frame(") {
        return true;
    }
    extract_rust_string_literals(&prod).iter().any(|(_, lit)| {
        matches!(
            lit.as_str(),
            "sessionUpdate"
                | "subagentSessionId"
                | "toolCallId"
                | "optionId"
                | "availableDecisions"
                | "expectedTurnId"
                | "session/prompt"
                | "turn/start"
                | "turn/steer"
        ) || ["session/prompt", "turn/start", "turn/steer"]
            .iter()
            .any(|method| lit.contains(method) && lit.contains("params"))
    })
}

#[test]
fn native_wire_grammar_stays_in_protocol() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let runtime = crates.join("harness-runtime/src/harness_adapter");
    let mut files = vec![runtime.join("kernel/attachments.rs")];
    for driver in ["acp", "codex"] {
        collect_rust_files(&runtime.join("drivers").join(driver), &mut files);
    }
    for file in &files {
        let source = std::fs::read_to_string(file).unwrap();
        assert!(!duplicates_codec(&source), "原生编解码职责回流到 {file:?}");
    }
    for (path, call) in [
        ("acp/dialect", ".budgeted_frame_len("),
        ("acp/backend", ".replay_active("),
        ("acp/session", "Delegation::probe("),
        ("acp/session", "Update::parse("),
        ("acp/preview", "Update::parse("),
        ("acp/approvals", "PermissionOption::parse("),
        ("acp/approvals", "ToolMeta::parse("),
        ("codex/attachments", ".budgeted_frame_len("),
        ("codex/session", ".budgeted_frame_len("),
        ("codex/approvals", "DecisionKind::classify("),
        ("codex/preview", "UserContent::for_preview("),
        ("codex/config_toml", "CodexSandboxPolicy::observed("),
    ] {
        let file = runtime.join(format!("drivers/{path}.rs"));
        assert!(files.contains(&file), "未扫描 {path}");
        let code = production(&std::fs::read_to_string(file).unwrap());
        assert!(
            mask_rust_literals(&code).contains(call),
            "{path} 缺少 {call}"
        );
    }
}

#[test]
fn reject_duplicate_envelopes_native_fields_and_opt_in_by_default() {
    for source in [
        r##"let s = r#"{"method":"turn/start","params":{}}"#;"##,
        r#"val.get("sessionUpdate")"#,
        r#"val["optionId"]"#,
        r#"json!({"availableDecisions":[]})"#,
        "mux.thread_resume_with_unknown_frames(args)",
        "let raw = event.unknown_frame();",
    ] {
        assert!(duplicates_codec(source));
    }
    assert!(!duplicates_codec(
        r#"// val.get("toolCallId")
           #[cfg(test)] fn sample() { send("turn/steer"); }
           fn use_typed() { Update::parse(raw); }"#
    ));
}
