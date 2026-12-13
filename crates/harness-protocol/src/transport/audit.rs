//! 单进程单样本实机探针。原生标识仅在样本内存中比对，不落盘参数、正文或标识。
use auriga_platform::process::{ManagedProcessSpec, is_local_ipc_env_key};
use serde_json::Value;
use std::{ffi::OsString, sync::Mutex};

static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);
/// 共享守护的单次样本，只保留两个测试会话的标识及步骤。
#[derive(Default)]
struct SharedTurns {
    a: String,
    b: String,
    step: usize,
}

impl SharedTurns {
    fn observe(&mut self, method: &str, params: &Value) -> bool {
        if !matches!(method, "turn/start" | "turn/interrupt") {
            return true;
        }
        let (expected, text) = match self.step {
            0 => (
                &self.a,
                Some("Without tools, count from 1 to 200, one number per line."),
            ),
            1 => (&self.b, Some("Without using tools, reply with only OK.")),
            2 => (&self.a, None),
            3 => (&self.b, Some("Without using tools, reply with only READY.")),
            _ => return false,
        };
        let valid = !expected.is_empty()
            && self.a != self.b
            && params["threadId"].as_str() == Some(expected.as_str())
            && match text {
                None => {
                    method == "turn/interrupt"
                        && params["turnId"].as_str().is_some_and(|v| !v.is_empty())
                }
                Some(t) => {
                    method == "turn/start"
                        && params["input"].as_array().is_some_and(|v| {
                            v.len() == 1 && v[0]["type"] == "text" && v[0]["text"] == t
                        })
                }
            };
        if valid {
            self.step += 1;
        }
        valid
    }
}

pub fn bind_siblings(a: &str, b: &str) {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        s.shared = Some(SharedTurns {
            a: a.into(),
            b: b.into(),
            step: 0,
        });
    }
}

#[must_use]
pub fn shared_step() -> Option<usize> {
    let guard = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let s = guard.as_ref()?;
    s.shared.as_ref().map(|pair| pair.step)
}

struct Sample {
    baseline: Option<auriga_platform::env::LoginEnvSnapshot>,
    shared: Option<SharedTurns>,
    args: Vec<OsString>,
    codex: bool,
    models: usize,
    launches: usize,
    initialized: usize,
    ready: usize,
    started: usize,
    turns: usize,
    restored: usize,
    after_restore: usize,
    lifecycle: bool,
    awaiting_restore: bool,
    original: Option<String>,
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
        baseline: None,
        shared: None,
        args,
        codex,
        models: 0,
        launches: 0,
        initialized: 0,
        ready: 0,
        started: 0,
        turns: 0,
        restored: 0,
        after_restore: 0,
        lifecycle: false,
        awaiting_restore: false,
        original: None,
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
/// 绑定宿主在创建时实际收到的原生标识，覆盖恢复前后所有提示。
pub fn bind_session(id: &str) {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        if id.is_empty() || s.original.is_some() {
            s.invalid += 1;
        } else {
            s.original = Some(id.to_owned());
        }
    }
}

fn same_session(method: &str, params: &Value, expected: Option<&str>) -> bool {
    let key = match method {
        "thread/resume" | "turn/start" => "threadId",
        "session/resume" | "session/load" | "session/prompt" | "session/set_mode" => "sessionId",
        _ => return true,
    };
    expected.is_some_and(|id| !id.is_empty() && params[key].as_str() == Some(id))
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

/// 只在独立样本内比较登录快照，不展示环境变量名或值。
pub fn bind_environment(baseline: auriga_platform::env::LoginEnvSnapshot) {
    if let Some(s) = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        s.baseline = Some(baseline);
    }
}
pub(super) fn launch(spec: &ManagedProcessSpec) {
    let mut state = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(s) = state.as_mut() else { return };
    s.launches += 1;
    if s.baseline
        .as_ref()
        .is_some_and(|base| spec.inherit_parent_env || &spec.base_env != base.as_env_map())
        || !spec.env_overrides.is_empty()
        || s.args != spec.args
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
    if let Some(pair) = &mut s.shared
        && !pair.observe(method, &frame["params"])
    {
        s.invalid += 1;
    }
    if s.lifecycle && !same_session(method, &frame["params"], s.original.as_deref()) {
        s.invalid += 1;
        return;
    }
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
        "model/list" => s.models += 1,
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
/// 两个实例按序探测。即使共享进程，也必须排除重复的 model/list。
#[must_use]
pub fn cache_checkpoint(nodes: usize) -> bool {
    let guard = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(s) = guard.as_ref() else {
        return false;
    };
    println!(
        "cache nodes={nodes} launches={} handshakes={} lists={} invalid={}",
        s.launches, s.initialized, s.models, s.invalid
    );
    s.invalid == 0
        && s.launches == nodes
        && s.initialized == nodes
        && s.started == 0
        && s.turns == 0
        && (!s.codex || (s.models == nodes && s.ready == nodes))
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
    if let Some(pair) = &s.shared {
        println!(
            "shared step={} launches={} initialized={} ready={} started={} turns={} invalid={}",
            pair.step, s.launches, s.initialized, s.ready, s.started, s.turns, s.invalid
        );
        return pair.step == 4
            && s.launches == 1
            && s.initialized == 1
            && s.ready == 1
            && s.started == 2
            && s.turns == 3
            && s.invalid == 0;
    }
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
    fn sibling_cancel_rejects_wrong_target_and_injected_text() {
        let mut pair = super::SharedTurns {
            a: "a".into(),
            b: "b".into(),
            step: 1,
        };
        assert!(!pair.observe("turn/start", &json!({"threadId":"b","input":[{"type":"text","text":"added prefix Without using tools, reply with only OK."}]})));
        assert!(pair.observe("turn/start", &json!({"threadId":"b","input":[{"type":"text","text":"Without using tools, reply with only OK."}]})));
        assert!(!pair.observe("turn/interrupt", &json!({"threadId":"b","turnId":"t"})));
        assert!(pair.observe("turn/interrupt", &json!({"threadId":"a","turnId":"t"})));
        assert!(!pair.observe("turn/interrupt", &json!({"threadId":"a","turnId":"t"})));
    }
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
        super::bind_session("s");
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
        super::sent(
            br#"{"method":"session/load","params":{"sessionId":"other","cwd":"x"}}"#,
            &mut state,
        );
        super::sent(
            br#"{"method":"session/prompt","params":{"sessionId":"other","prompt":[]}}"#,
            &mut state,
        );
        let s = super::SAMPLE.lock().unwrap().take().unwrap();
        assert_eq!((s.restored, s.changes, s.invalid, s.turns), (1, 2, 3, 0));
    }

    #[test]
    fn different_native_id_never_matches_after_resume() {
        for method in ["thread/resume", "turn/start"] {
            assert!(super::same_session(
                method,
                &json!({"threadId":"a"}),
                Some("a")
            ));
            assert!(!super::same_session(
                method,
                &json!({"threadId":"b"}),
                Some("a")
            ));
        }
        for method in ["session/load", "session/resume", "session/prompt"] {
            assert!(!super::same_session(
                method,
                &json!({"sessionId":"b"}),
                Some("a")
            ));
        }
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
