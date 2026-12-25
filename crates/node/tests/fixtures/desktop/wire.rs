//! 发行组合的两种线协议。记录前先校验输入和本组生成的会话、回合，禁止写入任意正文。
use super::{Driver, Instant, LiveRequest, Result, State, Value, json};

const APPROVAL_ID: u64 = 7001;

fn only_fields(params: &Value, allowed: &[&str]) -> Result<()> {
    if params.as_object().is_some_and(|fields| {
        fields.iter().all(|(key, val)| {
            val.is_null()
                || allowed.contains(&key.as_str())
                || (allowed.contains(&"cwd") && key == "mcpServers" && val == &json!([]))
        })
    }) {
        Ok(())
    } else {
        Err("override-or-extra-fields")
    }
}

fn label(driver: Driver, params: &Value) -> Result<&'static str> {
    let field = if driver == Driver::Agy {
        "prompt"
    } else {
        "input"
    };
    let Some([block]) = params[field].as_array().map(Vec::as_slice) else {
        return Err("input-count");
    };
    if block["type"] != "text"
        || block.as_object().is_none_or(|fields| {
            fields.iter().any(|(k, v)| {
                !(matches!(k.as_str(), "text" | "type")
                    || (k == "text_elements" && v == &json!([])))
            })
        })
    {
        return Err("input-structure");
    }
    match (driver, block["text"].as_str()) {
        (Driver::Agy, Some("npkg-acp-hold")) => Ok("acp-hold"),
        (Driver::Agy, Some("npkg-acp-approval")) => Ok("acp-approval"),
        (Driver::Agy, Some("npkg-acp-resume")) => Ok("acp-resume"),
        (Driver::Codex, Some("npkg-codex-a")) => Ok("codex-a"),
        (Driver::Codex, Some("npkg-codex-b")) => Ok("codex-b"),
        (Driver::Codex, Some("npkg-codex-resume")) => Ok("codex-resume"),
        _ => Err("non-fixture-input"),
    }
}

impl State {
    pub(super) fn handle(&mut self, msg: &Value) -> Result<()> {
        let params = &msg["params"];
        let id = &msg["id"];
        let method = msg["method"].as_str().unwrap_or("");
        if (self.driver == Driver::Agy && msg["jsonrpc"] != "2.0")
            || (self.driver == Driver::Codex && msg.get("jsonrpc").is_some())
        {
            return Err("wrong-envelope");
        }
        if method == "initialize" && !self.initialized && !id.is_null() {
            self.initialized = true;
            self.record(&json!({"event":"initialize"}));
            let result = match self.driver {
                Driver::Agy => {
                    json!({"protocolVersion":1,"agentInfo":{"name":"npkg","version":"1.0.0"},
                    "agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{}}}})
                }
                Driver::Codex => {
                    json!({"userAgent":"npkg/1.0.0","platformOs":std::env::consts::OS})
                }
            };
            return self.emit(json!({"id":id,"result":result}));
        }
        if !self.initialized {
            return Err("missing-initialize");
        }
        if self.driver == Driver::Codex && method == "initialized" && !self.notified && id.is_null()
        {
            self.notified = true;
            self.record(&json!({"event":"initialized"}));
            return Ok(());
        }
        if self.driver == Driver::Codex && !self.notified {
            return Err("missing-initialized");
        }
        match (self.driver, method) {
            (Driver::Agy, "session/new" | "session/load" | "session/resume")
            | (Driver::Codex, "thread/start" | "thread/resume") => {
                self.establish(method, id, params)
            }
            (Driver::Agy, "session/prompt") | (Driver::Codex, "turn/start") => {
                self.prompt(id, params)
            }
            (Driver::Agy, "session/cancel") | (Driver::Codex, "turn/interrupt") => {
                self.interrupt(id, params)
            }
            (Driver::Agy, "") if id == APPROVAL_ID => self.approve(&msg["result"]),
            (Driver::Codex, "thread/unsubscribe") => {
                let native = params["threadId"].as_str().ok_or("missing-thread")?;
                if self.active.contains_key(native) || !self.sessions.remove(native) {
                    return Err("unexpected-unsubscribe");
                }
                self.record(&json!({"event":method,"native":native}));
                self.emit(json!({"id":id,"result":{"status":"unsubscribed"}}))
            }
            (Driver::Codex, "model/list") => {
                self.record(&json!({"event":method}));
                self.emit(json!({"id":id,"result":{"data":[{"id":"npkg","model":"npkg","displayName":"Fixture","isDefault":true}],"nextCursor":null}}))
            }
            (Driver::Codex, "thread/list") | (Driver::Agy, "session/list") => {
                self.record(&json!({"event":method}));
                let result = if self.driver == Driver::Agy {
                    json!({"sessions":[]})
                } else {
                    json!({"data":[],"nextCursor":null})
                };
                self.emit(json!({"id":id,"result":result}))
            }
            _ => Err("unexpected-method"),
        }
    }

    fn key(&self) -> &'static str {
        if self.driver == Driver::Agy {
            "sessionId"
        } else {
            "threadId"
        }
    }

    fn establish(&mut self, method: &str, id: &Value, params: &Value) -> Result<()> {
        let resume = matches!(method, "session/load" | "session/resume" | "thread/resume");
        let keys = ["cwd", self.key()];
        only_fields(params, if resume { &keys } else { &keys[..1] })?;
        if self.driver == Driver::Codex && !params["mcpServers"].is_null() {
            return Err("override-or-extra-fields");
        }
        let cwd = self.check_workspace(params, resume)?;
        let prefix = format!("npkg-{}-{}-", self.driver.tag(), self.nonce);
        let native = if resume {
            let native = params[self.key()].as_str().ok_or("missing-resume-id")?;
            let (pid, number) = native
                .strip_prefix(&prefix)
                .and_then(|s| s.split_once('-'))
                .ok_or("wrong-resume")?;
            if pid.parse::<u32>().is_err() || number.parse::<u32>().is_err() {
                return Err("wrong-resume");
            }
            native.to_owned()
        } else {
            self.counter += 1;
            format!("{prefix}{}-{}", std::process::id(), self.counter)
        };
        if id.is_null() || !self.sessions.insert(native.clone()) {
            return Err("duplicate-session");
        }
        let model = match (self.driver, resume, cwd) {
            (_, true, _) => "npkg-restored",
            (Driver::Agy, false, _) => "npkg-default",
            (Driver::Codex, false, "workspace") => "npkg-first",
            (Driver::Codex, false, _) => "npkg-second",
        };
        let result = match self.driver {
            Driver::Agy => json!({"sessionId":native,"models":{"currentModelId":model,
                "availableModels":[{"modelId":model,"name":"Synthetic"}]}}),
            Driver::Codex => json!({"thread":{"id":native,"cwd":params["cwd"]},
                "model":model,"approvalPolicy":"on-request","sandbox":"workspace-write","reasoningEffort":"medium"}),
        };
        self.record(
            &json!({"event":method,"native":native,"observedModel":model,"cwd":cwd,"noOverrides":true}),
        );
        self.emit(json!({"id":id,"result":result}))
    }

    fn prompt(&mut self, id: &Value, params: &Value) -> Result<()> {
        let (method, fields) = match self.driver {
            Driver::Agy => ("session/prompt", ["sessionId", "prompt"]),
            Driver::Codex => ("turn/start", ["threadId", "input"]),
        };
        only_fields(params, &fields)?;
        let native = params[self.key()].as_str().ok_or("missing-native")?;
        if id.is_null() || !self.sessions.contains(native) || self.active.contains_key(native) {
            return Err("wrong-target");
        }
        let label = label(self.driver, params)?;
        self.counter += 1;
        let turn = format!("npkg-turn-{}-{}", std::process::id(), self.counter);
        self.record(&json!({"event":method,"label":label,"native":native,"turn":turn,"noOverrides":true,"oneText":true}));
        if self.driver == Driver::Codex {
            let started = json!({"id":turn,"status":"inProgress"});
            self.emit(json!({"id":id,"result":{"turn":started}}))?;
            self.emit(
                json!({"method":"turn/started","params":{"threadId":native,"turn":started}}),
            )?;
        }
        self.active.insert(
            native.to_owned(),
            LiveRequest {
                label,
                request: id.clone(),
                started: Instant::now(),
                turn,
                steps: 0,
                approved: label != "acp-approval",
            },
        );
        self.delta(native, "started")?;
        if label == "acp-approval" {
            self.emit(json!({"id":APPROVAL_ID,"method":"session/request_permission","params":{
                "sessionId":native,"toolCall":{"toolCallId":"npkg-approval","toolName":"npkg_demo","arguments":{}},
                "options":[{"kind":"allow_once","optionId":"once","label":"Allow once"},
                    {"kind":"reject_once","optionId":"no","label":"Reject"}]}}))?;
            self.record(&json!({"event":"permission","native":native}));
        } else if label.ends_with("-resume") {
            self.complete(native, false)?;
        }
        Ok(())
    }

    fn approve(&mut self, result: &Value) -> Result<()> {
        let (native, turn) = self
            .active
            .iter_mut()
            .find(|(_, turn)| !turn.approved)
            .ok_or("no-approval")?;
        if result["outcome"]["optionId"] != "once" {
            return Err("wrong-decision");
        }
        turn.approved = true;
        let native = native.clone();
        self.record(&json!({"event":"approved","native":native}));
        Ok(())
    }

    fn interrupt(&mut self, id: &Value, params: &Value) -> Result<()> {
        let native = params[self.key()].as_str().ok_or("missing-cancel-target")?;
        let active = self.active.get(native).ok_or("no-target")?;
        if self.driver == Driver::Codex {
            only_fields(params, &["threadId", "turnId"])?;
            if id.is_null() || params["turnId"] != active.turn || active.label != "codex-a" {
                return Err("wrong-turn");
            }
            self.record(&json!({"event":"turn/interrupt","native":native,"turn":active.turn}));
            self.emit(json!({"id":id,"result":{}}))?;
        } else {
            self.record(&json!({"event":"session/cancel","native":native}));
        }
        self.complete(native, true)
    }
}
