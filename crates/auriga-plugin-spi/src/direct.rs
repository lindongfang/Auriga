use super::*;
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub models: Vec<String>,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum DriverEvent {
    Bound(String),
    Stream(EphemeralStreamEvent),
    Extension(ExtensionEvent),
    Usage {
        input: u64,
        output: u64,
    },
    Interaction {
        request_id: String,
        kind: String,
        title: String,
        options: Vec<String>,
        detail_json: String,
        expires_at: Option<i64>,
    },
    Dismiss(String),
    TimedOut(String),
    ExternalUpdated,
    Diverged(String),
    Finished(Finish),
}

#[derive(Debug, Clone)]
pub enum Finish {
    Completed,
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Reply {
    Approve,
    Deny,
    Input(String),
}

pub type Sink = Arc<dyn Fn(DriverEvent) + Send + Sync>;

pub trait DirectDriver: Send + Sync {
    fn catalog(&self, workspace: &WorkspaceSecurityContext) -> Result<Catalog, PluginError>;
    fn observe(
        &self,
        _session_id: &str,
        _spec: &OpenSessionSpec,
        _sink: Sink,
    ) -> Result<(), PluginError> {
        Ok(())
    }
    fn unobserve(&self, _session_id: &str) -> Result<(), PluginError> {
        Ok(())
    }
    fn history(&self, spec: &OpenSessionSpec) -> Result<Vec<HistoryEntry>, PluginError>;
    fn start(
        &self,
        session_id: &str,
        spec: OpenSessionSpec,
        input: TurnInput,
        sink: Sink,
    ) -> Result<(), PluginError>;
    fn steer(&self, session_id: &str, text: &str) -> Result<(), PluginError>;
    fn interrupt(&self, session_id: &str) -> Result<(), PluginError>;
    fn respond(&self, session_id: &str, request_id: &str, reply: Reply) -> Result<(), PluginError>;
    fn close(&self, session_id: &str) -> Result<(), PluginError>;
}
