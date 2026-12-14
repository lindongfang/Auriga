use super::*;
pub(super) fn same_session(method: &str, params: &Value, expected: Option<&str>) -> bool {
    let key = match method {
        "thread/resume" | "turn/start" => "threadId",
        "session/resume" | "session/load" | "session/prompt" | "session/set_mode" => "sessionId",
        _ => return true,
    };
    expected.is_some_and(|id| !id.is_empty() && params[key].as_str() == Some(id))
}
pub(super) fn valid(method: &str, p: &Value) -> bool {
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
    pub(super) fn accept(&mut self, method: &str) -> bool {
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
impl Audit {
    /// 独立运行的实机续聊样本，标准 ACP 允许列表和预览短连接。
    pub fn begin_lifecycle(&self, acp_args: Option<Vec<OsString>>, mode: Option<String>) {
        if let Some(args) = acp_args {
            self.begin(args, false);
        } else {
            self.codex();
        }
        if let Some(s) = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            s.lifecycle = true;
            s.expected_mode = mode;
        }
    }
    /// 绑定宿主在创建时实际收到的原生标识，覆盖恢复前后所有提示。
    pub fn bind_session(&self, id: &str) {
        if let Some(s) = self
            .sample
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
    /// 排除历史预览为读取内容执行的 session/load。
    pub fn expect_restore(&self) {
        if let Some(s) = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            s.awaiting_restore = true;
        }
    }
    pub(super) fn sent(&self, line: &[u8], handshake: &mut Handshake) {
        let mut state = self
            .sample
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
}
