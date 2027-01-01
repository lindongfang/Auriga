use auriga_plugin_spi::{
    ConfigFieldPatch, HarnessPlugin, NativeSessionSummary, OpenSessionSpec, PluginError, TurnInput,
    WorkspaceSecurityContext, WorkspaceTrustLevel,
    direct::{Catalog, DirectDriver, HistoryEntry, Reply, Sink},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::PiPlugin;

fn workspace(ws: &WorkspaceSecurityContext) -> Value {
    json!({"cwd":ws.canonical_cli_root, "trusted": ws.trust_level == WorkspaceTrustLevel::Trusted})
}

fn session(spec: &OpenSessionSpec) -> Value {
    let mut ws = workspace(&spec.workspace);
    if spec.disable_project_extensions || spec.force_global_default_session_dir {
        ws["trusted"] = json!(false);
    }
    json!({"workspace":ws, "native":spec.native_session_ref})
}

fn parse<T: serde::de::DeserializeOwned>(result: Value) -> Result<T, PluginError> {
    serde_json::from_value(result).map_err(|e| PluginError::InvalidFrame(e.to_string()))
}

impl PiPlugin {
    pub(super) fn native_sessions(
        &self,
        ws: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError> {
        #[derive(Deserialize)]
        struct Item {
            native: String,
            cwd: String,
            title: String,
        }
        let items: Vec<Item> = parse(
            self.runtime
                .host()?
                .request("list", json!({"workspace":workspace(ws)}))?,
        )?;
        Ok(items
            .into_iter()
            .map(|i| NativeSessionSummary {
                native_ref: i.native,
                normalized_cwd: i.cwd,
                title: i.title,
            })
            .collect())
    }

    fn prompt(&self, input: &TurnInput) -> Result<String, PluginError> {
        if input.skills.len() > 1 {
            return Err(PluginError::Unsupported(
                "Pi 每条原生消息支持一个 Skill".into(),
            ));
        }
        let mut parts = Vec::new();
        if let Some(skill) = input.skills.first() {
            parts.push(self.translate_skill_intent(skill));
        }
        parts.push(input.text.clone());
        Ok(parts.join(" "))
    }
}

impl DirectDriver for PiPlugin {
    fn catalog(&self, ws: &WorkspaceSecurityContext) -> Result<Catalog, PluginError> {
        let result = self
            .runtime
            .host()?
            .request("catalog", json!({"workspace":workspace(ws)}))?;
        Ok(Catalog {
            models: parse(result["models"].clone())?,
            skills: parse(result["skills"].clone())?,
        })
    }

    fn history(&self, spec: &OpenSessionSpec) -> Result<Vec<HistoryEntry>, PluginError> {
        #[derive(Deserialize)]
        struct Message {
            role: String,
            text: String,
        }
        let items: Vec<Message> = parse(self.runtime.host()?.request("history", session(spec))?)?;
        Ok(items
            .into_iter()
            .map(|item| HistoryEntry {
                role: item.role,
                text: item.text,
            })
            .collect())
    }

    fn observe(&self, id: &str, spec: &OpenSessionSpec, sink: Sink) -> Result<(), PluginError> {
        if spec.native_session_ref.is_none() {
            return Ok(());
        }
        let mut params = session(spec);
        params["session"] = json!(id);
        self.runtime.host()?.observe(id, params, sink)
    }

    fn unobserve(&self, id: &str) -> Result<(), PluginError> {
        self.runtime.unobserve(id)
    }

    fn start(
        &self,
        id: &str,
        spec: OpenSessionSpec,
        input: TurnInput,
        sink: Sink,
    ) -> Result<(), PluginError> {
        let mut params = session(&spec);
        params["session"] = json!(id);
        params["turn"] = json!(input.turn_id);
        params["text"] = json!(self.prompt(&input)?);
        params["attachments"] = json!(input.attachments);
        let mut config = json!({});
        for (key, value) in input.config_patch {
            config[key] = match value {
                ConfigFieldPatch::Set(text) => json!(text),
                ConfigFieldPatch::Clear => Value::Null,
                ConfigFieldPatch::Unset => continue,
            };
        }
        params["config"] = config;
        self.runtime.host()?.start(id, input.turn_id, params, sink)
    }

    fn steer(&self, id: &str, text: &str) -> Result<(), PluginError> {
        self.runtime
            .host()?
            .request("steer", json!({"session":id,"text":text}))?;
        Ok(())
    }

    fn interrupt(&self, id: &str) -> Result<(), PluginError> {
        self.runtime
            .host()?
            .request("interrupt", json!({"session":id}))?;
        Ok(())
    }

    fn respond(&self, id: &str, request_id: &str, reply: Reply) -> Result<(), PluginError> {
        let value = match reply {
            Reply::Approve => json!(true),
            Reply::Deny => json!(false),
            Reply::Input(text) => json!(text),
        };
        self.runtime.host()?.request(
            "respond",
            json!({"session":id,"interaction":request_id,"reply":value}),
        )?;
        Ok(())
    }

    fn close(&self, id: &str) -> Result<(), PluginError> {
        self.runtime.host()?.close(id)
    }
}
