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
    ready: usize,
    started: usize,
    turns: usize,
    restored: usize,
    after_restore: usize,
    lifecycle: bool,
    awaiting_restore: bool,
    expected_mode: Option<String>,
    changes: usize,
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
        ready: 0,
        started: 0,
        turns: 0,
        restored: 0,
        after_restore: 0,
        lifecycle: false,
        awaiting_restore: false,
        expected_mode: None,
        changes: 0,
        invalid: 0,
    });
}
/// 独立运行的实机续聊样本，标准 ACP 允许列表和预览短连接。
pub fn begin_lifecycle(acp_args: Option<Vec<OsString>>, mode: Option<String>) {
    if let Some(args) = acp_args {
        begin(args, false);
    } else {
        codex();
    }
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        s.lifecycle = true;
        s.expected_mode = mode;
    }
}
/// 排除历史预览为读取内容执行的 session/load。
pub fn expect_restore() {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        s.awaiting_restore = true;
    }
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
// 每条连接只有一个 stdin 写线程，交错启动时分别验证握手顺序。
#[derive(Default)]
pub(super) enum Handshake {
    #[default]
    New,
    Pending,
    Ready,
}

impl Handshake {
    fn accept(&mut self, method: &str) -> bool {
        match (&*self, method) {
            (Self::New, "initialize") => *self = Self::Pending,
            (Self::Pending, "initialized") => *self = Self::Ready,
            (_, "initialize" | "initialized") => return false,
            (Self::Ready, _) => (),
            _ => return false,
        }
        true
    }
}

pub(super) fn sent(line: &[u8], handshake: &mut Handshake) {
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
    if s.lifecycle && method == "session/set_mode" {
        let params = &frame["params"];
        if s.codex
            || s.awaiting_restore
            || s.expected_mode.is_none()
            || params["modeId"].as_str() != s.expected_mode.as_deref()
            || params["sessionId"].as_str().is_none_or(str::is_empty)
            || !params["modelId"].is_null()
        {
            s.invalid += 1;
        }
        s.changes += 1;
        return;
    }
    if (s.codex && !handshake.accept(method))
        || !valid(method, &frame["params"])
        || (!s.codex && !s.lifecycle && method != "initialize")
    {
        s.invalid += 1;
    }
    match method {
        "initialize" => s.initialized += 1,
        "initialized" => s.ready += 1,
        "thread/start" if s.codex => s.started += 1,
        "session/new" if !s.codex => s.started += 1,
        "thread/resume" if s.codex && s.awaiting_restore => s.restored += 1,
        "session/resume" | "session/load" if !s.codex && s.awaiting_restore => s.restored += 1,
        "turn/start" | "session/prompt" if (method == "turn/start") == s.codex => {
            s.turns += 1;
            if s.restored > 0 {
                s.after_restore += 1;
            }
        }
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
    if s.lifecycle {
        return s.launches > 0
            && s.initialized == s.launches
            && s.invalid == 0
            && (!s.codex || s.ready == s.launches)
            && s.started > 0
            && s.turns >= 3
            && s.changes == usize::from(s.expected_mode.is_some())
            && s.turns >= s.after_restore + 2
            && s.after_restore > 0;
    }
    (if s.codex {
        s.launches > 0
    } else {
        s.launches == 1
    }) && s.initialized == s.launches
        && s.invalid == 0
        && (!s.codex || (s.ready == s.launches && s.started > 0))
        && (!turn || s.turns > 0)
}
#[cfg(test)]
mod tests {
    use super::valid;
    #[test]
    fn native_handshake_is_ordered_per_connection() {
        let mut a = super::Handshake::default();
        let mut b = super::Handshake::default();
        assert!(!a.accept("initialized"));
        assert!(a.accept("initialize"));
        assert!(!a.accept("thread/start"));
        assert!(b.accept("initialize"));
        assert!(a.accept("initialized"));
        assert!(!b.accept("turn/start"));
        assert!(a.accept("thread/start"));
        assert!(!a.accept("initialized"));
    }
    use serde_json::json;
    #[test]
    fn preview_load_is_not_a_resume_and_mode_cannot_be_replayed() {
        super::begin_lifecycle(Some(Vec::new()), Some("low".into()));
        let mut state = super::Handshake::default();
        let load = br#"{"method":"session/load","params":{"sessionId":"s","cwd":"x"}}"#;
        let mode = br#"{"method":"session/set_mode","params":{"sessionId":"s","modeId":"low"}}"#;
        super::sent(load, &mut state);
        super::sent(mode, &mut state);
        super::expect_restore();
        {
            let guard = super::SAMPLE.lock().unwrap();
            let s = guard.as_ref().unwrap();
            assert_eq!((s.restored, s.changes, s.invalid), (0, 1, 0));
        }
        super::sent(load, &mut state);
        super::sent(mode, &mut state);
        let s = super::SAMPLE.lock().unwrap().take().unwrap();
        assert_eq!((s.restored, s.changes, s.invalid), (1, 2, 1));
    }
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
