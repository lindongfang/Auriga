//! 仅供单进程单样本的独立实机探针。断言时只保留计数，不落盘参数、正文或标识。
use auriga_platform::process::{ManagedProcessSpec, is_local_ipc_env_key};
use serde_json::Value;
use std::{ffi::OsString, sync::Mutex};

static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);
struct Sample {
    args: Vec<OsString>,
    codex: bool,
    launches: usize,
    initialized: usize,
    started: usize,
    turns: usize,
    invalid: usize,
}
pub fn codex() {
    begin(vec!["app-server".into(), "--stdio".into()], true);
}
pub fn begin(args: Vec<OsString>, codex: bool) {
    *SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Sample {
        args,
        codex,
        launches: 0,
        initialized: 0,
        started: 0,
        turns: 0,
        invalid: 0,
    });
}
pub(super) fn launch(spec: &ManagedProcessSpec) {
    let mut state = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(s) = state.as_mut() else { return };
    s.launches += 1;
    if s.args != spec.args
        || spec
            .build_clean_env()
            .keys()
            .any(|k| is_local_ipc_env_key(k))
    {
        s.invalid += 1;
    }
}
fn valid(method: &str, p: &Value) -> bool {
    let present = |k: &str| p[k].as_str().is_some_and(|s| !s.is_empty());
    let required = match method {
        "session/new" | "thread/start" => present("cwd"),
        "session/resume" | "session/load" => present("sessionId") && present("cwd"),
        "session/prompt" => present("sessionId") && p["prompt"].is_array(),
        "thread/resume" => present("threadId"),
        "turn/start" => present("threadId") && p["input"].is_array() && p["cwd"].is_null(),
        "session/set_model" | "session/set_mode" => false,
        _ => return true,
    };
    required
        && [
            "model",
            "effort",
            "modelId",
            "modeId",
            "approvalPolicy",
            "sandboxPolicy",
            "sandbox",
        ]
        .iter()
        .all(|k| p[*k].is_null())
}
pub(super) fn sent(line: &[u8]) {
    let mut state = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(s) = state.as_mut() else { return };
    let Ok(frame) = serde_json::from_slice::<Value>(line) else {
        s.invalid += 1;
        return;
    };
    let Some(method) = frame["method"].as_str() else {
        return;
    };
    if !valid(method, &frame["params"]) || (!s.codex && method != "initialize") {
        s.invalid += 1;
    }
    match method {
        "initialize" => s.initialized += 1,
        "thread/start" => s.started += 1,
        "turn/start" => s.turns += 1,
        _ => {}
    }
}
#[must_use]
pub fn finish(turn: bool) -> bool {
    let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
    else {
        return false;
    };
    (if s.codex {
        s.launches > 0
    } else {
        s.launches == 1
    }) && s.initialized == s.launches
        && s.invalid == 0
        && (!s.codex || s.started > 0)
        && (!turn || s.turns > 0)
}
#[cfg(test)]
mod tests {
    use super::valid;
    use serde_json::json;
    #[test]
    fn rejects_missing_ids_and_unrequested_settings() {
        for method in ["session/load", "session/resume"] {
            assert!(!valid(method, &json!({"cwd":"x"})));
            assert!(valid(method, &json!({"cwd":"x","sessionId":"s"})));
        }
        assert!(!valid("thread/resume", &json!({})));
        assert!(valid("thread/start", &json!({"cwd":"x","model":null})));
        assert!(!valid(
            "turn/start",
            &json!({"threadId":"s","input":[],"model":"x"})
        ));
        assert!(!valid("session/set_mode", &json!({})));
    }
}
