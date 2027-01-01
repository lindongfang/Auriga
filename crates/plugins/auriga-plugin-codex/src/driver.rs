use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use auriga_platform::fs_guard::validate_relative_subpath;
use auriga_plugin_spi::direct::{
    Activity, Catalog, DirectDriver, DriverEvent, HistoryEntry, Reply, Sink,
};
use auriga_plugin_spi::{
    ConfigFieldPatch, HarnessPlugin, OpenSessionSpec, PluginError, TurnInput,
    WorkspaceSecurityContext,
};
use serde_json::{Value, json};

use crate::CodexPlugin;
use crate::discovery;
use crate::events::{Monitor, State};
use crate::rpc::{Client, Control, Result, failed};

struct Live {
    state: Arc<State>,
    control: Control,
}

impl Live {
    fn open(
        client: Client,
        thread: String,
        turn: Option<String>,
        cwd: String,
        sink: Sink,
    ) -> Result<Self> {
        if turn.is_some() {
            sink(DriverEvent::Activity(Activity::Tracking));
        }
        let state = State::new(thread, turn);
        let mut monitor = Monitor::new(state.clone(), cwd, sink);
        let control = client.listen(move |message, writer| monitor.receive(message, writer))?;
        Ok(Self { state, control })
    }

    fn command_processes(&mut self) -> Result<Vec<String>> {
        let commands = self.state.commands.lock().unwrap().clone();
        if commands.is_empty() {
            return Ok(Vec::new());
        }
        let mut request = json!({"threadId":self.state.thread});
        let mut processes = Vec::new();
        loop {
            let page = self
                .control
                .call("thread/backgroundTerminals/list", request.clone())?;
            let rows = page["data"]
                .as_array()
                .ok_or_else(|| failed("missing terminal list"))?;
            for row in rows {
                if row["itemId"]
                    .as_str()
                    .is_some_and(|id| commands.contains(id))
                {
                    let id = row["processId"]
                        .as_str()
                        .ok_or_else(|| failed("missing processId"))?;
                    processes.push(id.to_owned());
                }
            }
            let Some(cursor) = page["nextCursor"].as_str() else {
                break;
            };
            if cursor.is_empty() || request["cursor"] == cursor {
                return Err(failed("non-advancing terminal cursor"));
            }
            request["cursor"] = cursor.into();
        }
        Ok(processes)
    }

    // 官方 daemon 发出 interrupted 后，同一回合的后台终端仍可能存活。
    fn stop_commands(&mut self) -> Result<()> {
        for process_id in self.command_processes()? {
            let result = self.control.call(
                "thread/backgroundTerminals/terminate",
                json!({"threadId":self.state.thread,"processId":process_id}),
            )?;
            if result["terminated"] != true && self.command_processes()?.contains(&process_id) {
                return Err(failed("回合已中断，关联终端仍在运行"));
            }
        }
        Ok(())
    }

    fn current(&self) -> Result<&str> {
        self.state
            .turn
            .as_deref()
            .filter(|_| self.state.active.load(Ordering::Acquire))
            .ok_or_else(|| failed("此会话没有可控制的运行中回合"))
    }
}

type Slot = Arc<Mutex<Option<Live>>>;

#[derive(Default)]
pub struct Sessions(Mutex<HashMap<String, Slot>>);

impl Sessions {
    fn slot(&self, id: &str) -> Slot {
        self.0
            .lock()
            .unwrap()
            .entry(id.to_string())
            .or_default()
            .clone()
    }

    fn edit<T>(&self, id: &str, run: impl FnOnce(&mut Live) -> Result<T>) -> Result<T> {
        let slot = self
            .0
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| failed("会话未连接"))?;
        let mut live = slot.lock().unwrap();
        run(live.as_mut().ok_or_else(|| failed("会话未连接"))?)
    }
}

fn text_input(text: &str) -> Value {
    json!({"type":"text","text":text,"text_elements":[]})
}

fn params(plugin: &CodexPlugin, spec: &OpenSessionSpec, input: &TurnInput) -> Result<Value> {
    let mut text = String::new();
    for skill in &input.skills {
        text.push_str(&plugin.translate_skill_intent(skill));
        text.push(' ');
    }
    text.push_str(&input.text);
    for attachment in &input.attachments {
        validate_relative_subpath(attachment).map_err(|_| failed("无效文件引用"))?;
        text.push_str("\n@");
        text.push_str(attachment);
    }
    let mut args = json!({
        "input":[text_input(&text)],"cwd":spec.workspace.canonical_cli_root,
        "approvalPolicy":"untrusted","approvalsReviewer":"user",
        "sandboxPolicy":{"type":"readOnly","networkAccess":false}
    });
    for (key, op) in &input.config_patch {
        let value = match op {
            ConfigFieldPatch::Unset => continue,
            ConfigFieldPatch::Clear => {
                return Err(PluginError::DisallowedClearPatch {
                    field_key: key.clone(),
                });
            }
            ConfigFieldPatch::Set(value) => value,
        };
        match key.as_str() {
            "model" | "effort" | "summary" | "serviceTier" => args[key] = value.clone().into(),
            "action" if matches!(value.as_str(), "review/start" | "thread/compact/start") => {}
            _ => return Err(failed(format!("不支持的配置项 {key}"))),
        }
    }
    Ok(args)
}

impl DirectDriver for CodexPlugin {
    fn catalog(&self, workspace: &WorkspaceSecurityContext) -> Result<Catalog> {
        discovery::catalog(workspace)
    }

    fn history(&self, spec: &OpenSessionSpec) -> Result<Vec<HistoryEntry>> {
        discovery::history(spec)
    }

    fn observe(&self, id: &str, spec: &OpenSessionSpec, sink: Sink) -> Result<()> {
        let Some(native) = spec.native_session_ref.as_deref() else {
            return Ok(());
        };
        let slot = self.sessions.slot(id);
        let mut observer = slot.lock().unwrap();
        if observer
            .as_ref()
            .is_some_and(|live| !live.state.disconnected.load(Ordering::Acquire))
        {
            return Ok(());
        }
        let mut client = Client::connect()?;
        discovery::check_ref(&mut client, spec, native)?;
        let response = client.call(
            "thread/resume",
            json!({"threadId":native,"excludeTurns":true}),
        )?;
        let thread = discovery::validate(&response["thread"], &spec.workspace, Some(native))?;
        *observer = Some(Live::open(
            client,
            thread,
            None,
            spec.workspace.canonical_cli_root.clone(),
            sink,
        )?);
        Ok(())
    }

    fn start(&self, id: &str, spec: OpenSessionSpec, input: TurnInput, sink: Sink) -> Result<()> {
        let slot = self.sessions.slot(id);
        let mut session = slot.lock().unwrap();
        if session.as_ref().is_some_and(|live| live.current().is_ok()) {
            return Err(failed("会话仍有回合在运行"));
        }
        let mut args = params(self, &spec, &input)?;
        let action = match input.config_patch.get("action") {
            Some(ConfigFieldPatch::Set(value)) => value.as_str(),
            _ => "turn/start",
        };
        if action == "turn/start"
            && input.text.trim().is_empty()
            && input.skills.is_empty()
            && input.attachments.is_empty()
        {
            return Err(failed("空消息不会启动原生会话"));
        }
        if action == "thread/compact/start" && spec.native_session_ref.is_none() {
            return Err(failed("空会话无法压缩"));
        }
        let mut client = Client::connect()?;
        let readiness = client.call("windowsSandbox/readiness", Value::Null)?;
        if readiness["status"] != "ready" {
            return Err(failed(format!(
                "Windows Sandbox 未就绪 {}",
                readiness["status"]
            )));
        }
        let expected = spec.native_session_ref.as_deref();
        let response = if let Some(native) = expected {
            discovery::check_ref(&mut client, &spec, native)?;
            client.call(
                "thread/resume",
                json!({"threadId":native,"excludeTurns":true}),
            )?
        } else {
            let mut options = json!({
                "cwd": spec.workspace.canonical_cli_root,
                "approvalPolicy": "untrusted",
                "approvalsReviewer": "user",
                "sandbox": "read-only"
            });
            if let Some(model) = args.get("model") {
                options["model"] = model.clone();
            }
            client.call("thread/start", options)?
        };
        let thread = discovery::validate(&response["thread"], &spec.workspace, expected)?;
        if response["thread"]["status"]["type"] == "active" {
            return Err(failed("原生终端正在运行回合，请稍后重试"));
        }
        args["threadId"] = thread.clone().into();
        let result = if action == "turn/start" {
            client.call(action, args)?
        } else {
            args.as_object_mut().unwrap().remove("input");
            client.call("thread/settings/update", args)?;
            if action == "review/start" {
                let target = if input.text.trim().is_empty() {
                    json!({"type":"uncommittedChanges"})
                } else {
                    json!({"type":"custom","instructions":input.text})
                };
                client.call(
                    action,
                    json!({"threadId":thread,"target":target,"delivery":"inline"}),
                )?
            } else {
                client.call(action, json!({"threadId":thread}))?;
                client.await_compaction(&thread)?
            }
        };
        let turn = result["turn"]["id"]
            .as_str()
            .ok_or_else(|| failed("missing turn id"))?
            .to_owned();
        if expected.is_none() {
            sink(DriverEvent::Bound(thread.clone()));
        }
        *session = Some(Live::open(
            client,
            thread,
            Some(turn),
            spec.workspace.canonical_cli_root,
            sink,
        )?);
        Ok(())
    }

    fn steer(&self, id: &str, text: &str) -> Result<()> {
        self.sessions.edit(id, |live| {
            let params = json!({
                "threadId": live.state.thread,
                "expectedTurnId": live.current()?,
                "input": [text_input(text)]
            });
            live.control.call("turn/steer", params).map(|_| ())
        })
    }

    fn interrupt(&self, id: &str) -> Result<()> {
        self.sessions.edit(id, |live| {
            let params = json!({"threadId":live.state.thread,"turnId":live.current()?});
            live.control.call("turn/interrupt", params)?;
            live.stop_commands()
        })
    }

    fn respond(&self, id: &str, request_id: &str, reply: Reply) -> Result<()> {
        self.sessions.edit(id, |live| {
            if live.state.disconnected.load(Ordering::Acquire) {
                return Err(failed("会话已断开"));
            }
            let request = live
                .state
                .requests
                .lock()
                .unwrap()
                .remove(request_id)
                .ok_or_else(|| failed("审批已失效"))?;
            live.control.send(request.message(reply))
        })
    }

    fn unobserve(&self, id: &str) -> Result<()> {
        self.close(id)
    }

    fn close(&self, id: &str) -> Result<()> {
        let mut sessions = self.sessions.0.lock().unwrap();
        if let Some(slot) = sessions.get(id)
            && (Arc::strong_count(slot) > 1
                || slot
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|live| live.current().is_ok()))
        {
            return Err(failed("请先中断运行中的回合"));
        }
        sessions.remove(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_intent_preserves_text_and_rejects_policy_overrides() {
        let spec = OpenSessionSpec {
            workspace: WorkspaceSecurityContext {
                workspace_id: "1".into(),
                canonical_cli_root: r"D:\test".into(),
                allowed_cwd_roots: vec![r"D:\test".into()],
                trust_level: auriga_plugin_spi::WorkspaceTrustLevel::Trusted,
                worktree_id: None,
            },
            native_session_ref: None,
            disable_project_extensions: false,
            force_global_default_session_dir: false,
        };
        let mut input = TurnInput {
            turn_id: "t".into(),
            idempotency_key: "k".into(),
            text: "a\u{2028}b".into(),
            skills: vec!["sample".into()],
            attachments: vec!["entry.rs".into()],
            config_patch: Default::default(),
        };
        let plugin = CodexPlugin::new();
        let args = params(&plugin, &spec, &input).unwrap();
        assert_eq!(args["input"][0]["text"], "$sample a\u{2028}b\n@entry.rs");
        assert_eq!(args["sandboxPolicy"]["type"], "readOnly");
        assert_eq!(args["approvalsReviewer"], "user");
        for key in ["sandbox", "sandboxPolicy", "approvalPolicy", "action"] {
            input.config_patch.clear();
            input
                .config_patch
                .insert(key.into(), ConfigFieldPatch::Set("unrestricted".into()));
            assert!(params(&plugin, &spec, &input).is_err());
        }
        input.config_patch.clear();
        input.attachments = vec!["../outside".into()];
        assert!(params(&plugin, &spec, &input).is_err());
    }
}
