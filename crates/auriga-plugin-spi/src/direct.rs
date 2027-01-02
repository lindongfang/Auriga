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
pub enum Activity {
    /// 此回合能观察原生派生任务。未报告时只声明主回合可见。
    Tracking,
    /// 同一租约内每次执行使用唯一标识，终态后不可复用。
    Started(String),
    /// 原生宿主已自行恢复写入，结束前只可执行驱动声明的只读动作。
    Writer {
        task_id: String,
        read_only_actions: Vec<String>,
    },
    /// 包含接收结果后继续执行的主 Agent，不能仅以子进程退出判定。
    Ended(String),
    /// 已失去可信观测，未完成的任务不能据此判为空闲。
    Lost,
    /// 只转交已登记任务的流、扩展和交互。请求 ID 在同一租约内唯一。
    Signal {
        task_id: String,
        event: Box<DriverEvent>,
    },
}

#[derive(Debug, Clone)]
pub enum DriverEvent {
    Activity(Activity),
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
    /// 主回合结果，不代表已登记的后台任务也已结束。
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
