//! 下行 ACP Harness 运行时端口（依赖反转边界）。
//!
//! `auriga-control-plane` 仅依赖本模块定义的窄端口与生命周期事件，不依赖 `auriga-harness-driver` 具体实现（见 ADR-0013）：
//! - 生产环境由顶层 `auriga-host` 将 `auriga-harness-driver` 适配注入；
//! - 控制面单元与并发测试注入确定性的假 Harness，可复现验证时序不变量。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use auriga_contract::{ContractErrorCategory, DeltaMergeMode, TimelineItemKind};
use tokio::sync::mpsc;

/// 对象安全的装箱异步返回类型（避免额外引入第三方宏依赖）。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 受管 Harness 实例连接健康状态摘要。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HarnessConnectionHealth {
    /// ACP 握手已完成，可承载会话请求。
    Ready,
    /// 连接已断开或受管子进程组已退出。
    Disconnected,
}

/// 启动或恢复单会话下行 Harness 实例的规格参数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessLaunchSpec {
    /// 目标 Harness 配置标识。
    pub harness_id: String,
    /// 规范化后的工作区物理路径。
    pub workspace_path: String,
}

/// 下行 Harness 向控制面 `SessionActor` 回传的领域中性会话事件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HarnessStreamEvent {
    /// 结构化时间线条目增量（按稳定条目键原位合并或新增）。
    Delta {
        /// 当前代际内用于原位更新定位的稳定条目键。
        item_key: String,
        /// 原子条目类型。
        kind: TimelineItemKind,
        /// 是否已完成本条目输出。
        is_complete: bool,
        /// 积压窗口内的合并模式（`Append` / `Replace`）。
        merge_mode: DeltaMergeMode,
        /// 可选文本增量片段。
        text_delta: Option<String>,
    },
    /// 当前轮次运行正常或取消结束。
    TurnFinished {
        /// 结束原因描述（如 `"end_turn"` / `"cancelled"`）。
        stop_reason: String,
    },
    /// 下行传输、协议或执行发生脱敏错误。
    Failed {
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含提示词正文、路径或秘文的公开错误描述。
        message: String,
    },
}

/// 单个已建立的下行受管会话句柄。
pub trait HarnessSessionHandle: Send + Sync {
    /// 向当前下行会话投递用户输入提示词并启动一轮执行。
    fn prompt(&self, text: &str) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;

    /// 请求取消当前下行会话正在进行的执行。
    fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;

    /// 确定性关闭底层连接并回收受管进程组。
    fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>>;
}

/// 打开或恢复下行会话后返回给 `SessionActor` 的资源集合。
pub struct OpenedHarnessSession {
    /// 下行 Harness 分配或确认的原生会话标识。
    pub native_session_id: Option<String>,
    /// 受管会话控制句柄。
    pub handle: Arc<dyn HarnessSessionHandle>,
    /// 下行流式更新事件接收端。
    pub events: mpsc::Receiver<HarnessStreamEvent>,
}

/// 控制面向下行 ACP 驱动发起调度的依赖反转端口。
pub trait HarnessPort: Send + Sync {
    /// 查询指定 Harness 连接实例当前的运行健康状态。
    ///
    /// # Errors
    ///
    /// 连接标识不存在或底层驱动不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn connection_health(
        &self,
        connection_id: &str,
    ) -> Result<HarnessConnectionHealth, ContractErrorCategory>;

    /// 在目标工作区拉起并新建一个下行 ACP 会话。
    fn start_session(
        &self,
        spec: HarnessLaunchSpec,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;

    /// 在目标工作区拉起并按既有 `native_session_id` 恢复一个下行 ACP 会话。
    fn resume_session(
        &self,
        spec: HarnessLaunchSpec,
        native_session_id: String,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>>;
}
