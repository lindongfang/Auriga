use crate::{
    AttentionDigestEnvelope, HarnessCapabilities, HostStatusSnapshot, RemotePeerRole,
    TimelineGeneration, TurnIdleWarningPayload,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// `Watch` 状态快照流订阅主题枚举。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum WatchTopic {
    /// 宿主节点运行概要状态。
    HostStatus,
    /// 可信设备列表与待审批配对概要（仅本机管理端可订阅）。
    PairedDevices,
    /// 活跃及历史会话摘要列表。
    SessionsSummary,
    /// 面向推送中继的加密待关注摘要流。
    AttentionDigest,
    /// 未知未来主题（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 订阅 `CursorStream` 时提交的增量游标续接水位。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StreamResumeCursor {
    /// 客户端已持有的时间线代际（仅做相等比较）。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 客户端已应用的最后事件序号。
    pub last_event_seq: u64,
}

/// `Subscribe` 帧订阅目标联合。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SubscriptionTarget {
    /// 状态覆盖流。
    Watch {
        /// 目标订阅主题。
        topic: WatchTopic,
    },
    /// 有序时间线或子 Agent 增量流。
    CursorStream {
        /// 目标流标识。
        stream_id: String,
        /// 可选游标续接水位。
        resume_cursor: Option<StreamResumeCursor>,
    },
}

/// 已配对设备摘要条目（用于 `WatchTopic::PairedDevices` 与 `device_list` / `device_approve` 响应）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairedDeviceSummary {
    /// 宿主分配的设备标识。
    pub device_id: String,
    /// 配对审批时登记的远程角色。
    pub role: RemotePeerRole,
    /// 是否已被撤销。
    pub revoked: bool,
    /// 当前认证代际。
    pub auth_generation: u64,
    /// 设备 SPKI 公钥 64 位小写十六进制 SHA-256 指纹（可选，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key_fingerprint: Option<String>,
    /// 脱敏状态：仅对 `Client` 角色指示是否已配置有效的 HPKE 推送绑定（不含公钥与 `pushTargetId`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_target_configured: Option<bool>,
    /// 脱敏状态：仅对已配置推送绑定的 `Client` 角色显示其委托的中继设备标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_binding_notifier_id: Option<String>,
    /// 脱敏状态：仅对 `Notifier` 角色统计当前委托给该中继的有效客户端推送目标数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_push_target_count: Option<u32>,
}

/// 会话列表摘要条目（用于 `WatchTopic::SessionsSummary`；自定义 `Debug` 强制脱敏隐匿工作区路径、Worktree 路径与标题原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct SessionSummary {
    /// 会话标识。
    pub session_id: String,
    /// 关联工作区物理路径。
    pub workspace_path: String,
    /// 关联 Harness 配置标识。
    pub harness_id: String,
    /// 可选会话展示标题。
    pub title: Option<String>,
    /// 当前时间线代际。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 是否存在活跃运行中 `Run`。
    pub is_running: bool,
    /// 待决权限审批数量。
    pub pending_approvals: u32,
    /// 当前共享排队待执行输入数量（兼容旧版缺失时默认为 `0`）。
    #[serde(default)]
    pub queued_inputs: u32,
    /// 会话是否已归档（兼容旧版缺失时默认为 `false`）。
    #[serde(default)]
    pub archived: bool,
    /// 该会话所绑定驱动的实际能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
    /// 当前会话实际生效的模型标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 当前会话实际生效的权限模式标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// 当前会话关联的 Git 分支名（非 Git 仓库或未探测时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    /// 该会话是否运行在独立的受管 Git Worktree 隔离目录中。
    #[serde(default)]
    pub is_worktree: bool,
    /// 受管 Git Worktree 隔离目录路径（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    /// 该会话关联的受管 Git Worktree 是否已被回收清理。
    #[serde(default)]
    pub worktree_cleaned: bool,
    /// 活跃回合长时间静默无新输出时的软提示状态（收到任意新输出或回合终结时自动清除为 `None`，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_warning: Option<TurnIdleWarningPayload>,
    /// 当前会话已生效的扩展会话选项快照（向后兼容旧版样本默认空映射）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(test, ts(type = "Record<string, string>", optional))]
    pub session_options: BTreeMap<String, String>,
}

impl fmt::Debug for SessionSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionSummary")
            .field("session_id", &self.session_id)
            .field("workspace_path", &"[REDACTED]")
            .field("harness_id", &self.harness_id)
            .field("title", &self.title.as_ref().map(|_| "[REDACTED]"))
            .field("generation", &self.generation)
            .field("is_running", &self.is_running)
            .field("pending_approvals", &self.pending_approvals)
            .field("queued_inputs", &self.queued_inputs)
            .field("archived", &self.archived)
            .field("capabilities", &self.capabilities)
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("git_branch", &self.git_branch)
            .field("is_worktree", &self.is_worktree)
            .field(
                "worktree_path",
                &self.worktree_path.as_ref().map(|_| "[REDACTED]"),
            )
            .field("worktree_cleaned", &self.worktree_cleaned)
            .field("idle_warning", &self.idle_warning)
            .field(
                "session_options",
                &format!("[REDACTED; {} entries]", self.session_options.len()),
            )
            .finish()
    }
}

/// `WatchUpdate` 帧下发的强类型状态快照联合。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "topic", content = "snapshot", rename_all = "snake_case")]
pub enum WatchState {
    /// 宿主运行状态快照。
    HostStatus(HostStatusSnapshot),
    /// 可信设备列表快照。
    PairedDevices(Vec<PairedDeviceSummary>),
    /// 会话摘要列表快照。
    SessionsSummary(Vec<SessionSummary>),
    /// 推送中继提醒信封快照。
    AttentionDigest(Vec<AttentionDigestEnvelope>),
}
