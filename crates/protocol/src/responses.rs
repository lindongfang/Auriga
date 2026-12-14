use crate::{
    ContractErrorCategory, ElicitationOpenUrlResult, ElicitationRespondedResult, ExtensionStatus,
    HarnessCapabilities, HarnessCatalogEntry, HarnessConfigRemoveResult, HarnessIntegrationSource,
    HarnessReloadEnvResult, HostCreateDirectoryResult, HostListDirectoriesResult, HostLogLevel,
    KeyProtectionLevel, PairedDeviceSummary, PairingRequestStatusWire, RemotePeerRole,
    RemoteTlsProvisioningModeWire, SessionSummary, StorageCompactColdResult, StorageStatsResult,
    SubagentIndexEntry, TimelineGeneration, TimelineHistoryItem, TimelineItemKind,
    WorkspaceFilesListResult, WorkspaceReadFileResult,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// 布尔序列化辅助：仅在为 `false` 时跳过序列化，保持旧版或默认状态简洁。
#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// 宿主实时概要状态快照（供 `host_status` 响应与 `WatchTopic::HostStatus` 共用）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostStatusSnapshot {
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 当前通信协议主版本号。
    pub protocol_version: u32,
    /// 当前宿主产品语义版本号。
    pub product_version: String,
    /// 当前活跃主会话数量。
    pub active_sessions: u32,
    /// 远程网关热插拔开启状态。
    pub remote_gateway_enabled: bool,
    /// 节点身份 SPKI 公钥 SHA-256 指纹（可选，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_fingerprint: Option<String>,
    /// 节点身份私钥保护级别（缺省为 `Unknown`）。
    #[serde(default)]
    pub key_protection: KeyProtectionLevel,
    /// 启动加载信任账本时检出的离线篡改或损坏记录数（未清除前持续上报）。
    #[serde(default)]
    pub trust_tampered_count: u32,
    /// 当前远程网关实际监听地址（仅远程网关开启时提供，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_listen_addr: Option<String>,
    /// 当前活跃远程 TLS 叶证书 SPKI SHA-256 指纹（仅远程网关开启时提供，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_tls_spki_fingerprint: Option<String>,
    /// 当前宿主生效的最大日志级别（严格枚举化，缺省为 `Info`，向后兼容旧版样本）。
    #[serde(default)]
    pub effective_log_level: HostLogLevel,
    /// 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
    #[serde(default)]
    pub log_level_elevated: bool,
}

/// 简单受理型指令统一确认载荷。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EmptyCommandAck {
    /// 指令是否已被宿主受理。
    pub accepted: bool,
}

/// 单个内置 Harness 的脱敏健康诊断明细。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessDoctorEntry {
    /// Harness 标识（如 `codex`、`pi`、`agy`）。
    pub harness_id: String,
    /// 是否已在本地节点配置中启用。
    pub enabled: bool,
    /// 是否探测到可用的原生可执行程序。
    pub binary_found: bool,
    /// 探测到的可执行路径（不含任意环境变量值或密钥）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    /// 可选 ACP 握手探针结果（未执行探针时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_probe_ok: Option<bool>,
    /// 可选脱敏版本或对端 `agentInfo` 摘要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_summary: Option<String>,
    /// 当前节点按静态选路暴露的实际驱动能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
}

/// 单个 Harness 的运行配置、探测路径与能力视图（对 `RemoteClient` 自动脱敏隐匿本地物理路径与 `customArgs`；自定义 `Debug` 强制脱敏）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessRuntimeConfigItem {
    /// Harness 标识。
    pub harness_id: String,
    /// 是否启用。
    pub enabled: bool,
    /// 管理员显式配置的自定义原生可执行路径（对 `RemoteClient` 恒为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_program: Option<String>,
    /// 自动探测（环境变量注册表或 `PATH`）到的原生可执行路径（对 `RemoteClient` 恒为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_program: Option<String>,
    /// 管理员为该 Harness 显式配置的默认权限模式标识（未配置时为 `None`，新建会话回退 `capabilities.default_permission_mode`；非敏感策略字段，对 `RemoteClient` 只读可见）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 当前节点按静态选路暴露的实际驱动能力声明（向后兼容旧版样本）。
    #[serde(default)]
    pub capabilities: HarnessCapabilities,
    /// 可选界面展示名称（向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// 自定义启动参数列表（对 `RemoteClient` 恒为空；向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_args: Vec<String>,
    /// 可选集成来源分类（向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<HarnessIntegrationSource>,
    /// 是否允许通过 `harness_config_remove` 从已集成清单移除（缺省为 `false` 并在序列化时省略）。
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub removable: bool,
}

impl fmt::Debug for HarnessRuntimeConfigItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HarnessRuntimeConfigItem")
            .field("harness_id", &self.harness_id)
            .field("enabled", &self.enabled)
            .field(
                "custom_program",
                &self.custom_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "detected_program",
                &self.detected_program.as_ref().map(|_| "[REDACTED]"),
            )
            .field("default_permission_mode", &self.default_permission_mode)
            .field("capabilities", &self.capabilities)
            .field(
                "display_name",
                &self.display_name.as_ref().map(|_| "[REDACTED]"),
            )
            .field("custom_args_len", &self.custom_args.len())
            .field("source", &self.source)
            .field("removable", &self.removable)
            .finish()
    }
}

/// `harness_config_list` 查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigListResult {
    /// 本机节点受管 Harness 运行配置与能力视图列表。
    pub harnesses: Vec<HarnessRuntimeConfigItem>,
    /// 可按需添加到本机受管清单的内置或推荐驱动目录（向后兼容旧版样本，为空时省略）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_catalog: Vec<HarnessCatalogEntry>,
}

/// `host_doctor` 返回的脱敏环境诊断概要。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct HostDoctorSummary {
    /// 操作系统名称。
    pub os: String,
    /// 处理器架构。
    pub arch: String,
    /// 宿主应用数据目录与独占锁检查是否就绪。
    pub data_dir_ok: bool,
    /// 生效检索 `PATH` 条目数量（不含任何环境变量值）。
    pub path_entries_count: u32,
    /// 操作系统密钥环/安全硬件是否可用。
    pub keyring_available: bool,
    /// 节点身份私钥保护级别（缺省为 `Unknown`）。
    #[serde(default)]
    pub key_protection: KeyProtectionLevel,
    /// 当前节点密钥是否处于降级文件保护状态。
    #[serde(default)]
    pub key_degraded: bool,
    /// 节点身份 SPKI 公钥 SHA-256 指纹（可选，向后兼容旧版样本）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_fingerprint: Option<String>,
    /// 信任账本启动校验发现的篡改或无效签名记录计数。
    #[serde(default)]
    pub trust_tampered_count: u32,
    /// 内置 Harness（`codex`/`pi`/`agy`）的脱敏诊断与能力明细（向后兼容旧版样本）。
    #[serde(default)]
    pub harnesses: Vec<HarnessDoctorEntry>,
    /// 当前宿主生效的最大日志级别（严格枚举化，缺省为 `Info`，向后兼容旧版样本）。
    #[serde(default)]
    pub effective_log_level: HostLogLevel,
    /// 当前宿主日志级别是否高于默认 `info`（即开启了 `debug` 或 `trace` 级别）。
    #[serde(default)]
    pub log_level_elevated: bool,
}

/// `session_create` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct SessionCreatedResult {
    /// 宿主分配的新会话标识。
    pub session_id: String,
    /// 会话初始时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
}

/// 配对批准时实际授予的角色及认证代际。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceApprovedResult {
    /// 已批准的设备标识。
    pub device_id: String,
    /// 实际授予角色。
    pub role: RemotePeerRole,
    /// 本次批准产生的认证代际。
    pub auth_generation: u64,
}

impl From<PairedDeviceSummary> for DeviceApprovedResult {
    fn from(summary: PairedDeviceSummary) -> Self {
        Self {
            device_id: summary.device_id,
            role: summary.role,
            auth_generation: summary.auth_generation,
        }
    }
}

/// 会话属性变更的确认，当前属性由订阅或查询提供。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionMutationAck {
    /// 本次变更的目标会话。
    pub session_id: String,
}

/// `session_steer` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSteeredResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 当前活跃平台 `Run` 标识。
    pub run_id: String,
    /// 接受本次插话的原生回合标识。
    pub turn_id: String,
}

/// `session_fork` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionForkedResult {
    /// 源逻辑会话标识。
    pub source_session_id: String,
    /// 新建派生逻辑会话标识。
    pub forked_session_id: String,
    /// 派生新会话初始时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
}

/// `session_revert` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionRevertedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 回退后同步推进的新时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 已回退保留边界轮次索引（`< reverted_to_turn_index` 均保留）。
    pub reverted_to_turn_index: u32,
    /// 明确声明本地工作区磁盘文件保持原样未改动。
    pub filesystem_unchanged: bool,
}

/// `session_review` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionReviewStartedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 为本次审查回合分配的平台 `Run` 标识。
    pub run_id: String,
    /// 会话当前时间线代际令牌。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
}

/// `session_prompt` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionPromptAcceptedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 宿主关联的平台 `Run` 标识。
    pub run_id: String,
}

/// `approval_decide` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDecidedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 已裁决的权限审批标识。
    pub approval_id: String,
    /// 裁决是否已被控制面唯一受理应用。
    pub applied: bool,
}

/// `session_history_page` 只读历史分页查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionHistoryPageResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_scopes: Option<Vec<crate::HistoryScopeRange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_turn: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_turn_complete: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_turn_complete: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_continuation: Option<String>,
    /// 目标根主会话标识。
    pub session_id: String,
    /// 实际命中的快照时间线代际（无快照时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 所查询的子会话作用域标识（主会话查询为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 当前页内始终按时间正序排列的历史条目列表。
    pub items: Vec<TimelineHistoryItem>,
    /// 下一页轮次游标（无更多页时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor_turn: Option<u32>,
    /// 当前查询快照代际中已确定落盘的最大 `eventSeq`（无已落盘记录时为 `0`）。
    pub persisted_watermark_seq: u64,
    /// 当前快照代际内是否发生过持久化写入缺口。
    pub has_write_gap: bool,
}

/// `session_subagents_list` 只读子 Agent 侧表查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionSubagentsListResult {
    /// 目标根主会话标识。
    pub session_id: String,
    /// 实际命中的快照时间线代际（无快照时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(type = "TimelineGenerationToken | null"))]
    pub generation: Option<TimelineGeneration>,
    /// 匹配父作用域的子 Agent 委派侧表索引条目（按 `parent_anchor_seq` 升序排列）。
    pub subagents: Vec<SubagentIndexEntry>,
}

/// `session_list` 会话列表查询响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionListResult {
    /// 会话摘要列表。
    pub sessions: Vec<SessionSummary>,
}

/// `session_archive` 会话归档状态切换响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionArchivedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 更新后的归档状态。
    pub archived: bool,
}

/// `session_delete_hard` 彻底硬删除响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionDeletedResult {
    /// 目标会话标识。
    pub session_id: String,
    /// 本地会话记录与快照是否已删除。
    pub deleted: bool,
    /// 是否尝试调用底层原生 `session/delete`。
    pub native_delete_attempted: bool,
    /// 底层原生 `session/delete` 是否成功（不支持或失败时为 `false`，不阻断本地清理）。
    pub native_delete_succeeded: bool,
}

/// 外部原生会话摘要条目（零落库只读列举）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalNativeSessionSummary {
    /// Harness 原生会话标识。
    pub native_session_id: String,
    /// 规范化工作区物理路径。
    pub workspace_path: String,
    /// Harness 配置标识。
    pub harness_id: String,
    /// 可选原生标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 可选最近更新时间字符串。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// 若已登记到 Auriga 控制面则回填对应逻辑 `sessionId`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_session_id: Option<String>,
}

/// `external_sessions_list` 外部原生会话列表响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionsListResult {
    /// 外部原生会话列表。
    pub sessions: Vec<ExternalNativeSessionSummary>,
    /// 下一页分页游标（无更多页时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// 外部原生会话只读预览条目模型。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalPreviewItem {
    /// 原子时间线条目类型。
    pub kind: TimelineItemKind,
    /// 预览展示文本内容。
    pub text: String,
    /// 条目是否已完结。
    pub is_complete: bool,
    /// 可选归属子 Agent 会话标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

/// `external_session_preview` 只读预览响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPreviewResult {
    /// 原生会话标识。
    pub native_session_id: String,
    /// 从原生 `session/load` 重放聚合的只读预览条目列表。
    pub items: Vec<ExternalPreviewItem>,
    /// 是否因单条文本截断或单帧总字节/条数预算上限而截断预览内容。
    #[serde(default)]
    pub truncated: bool,
}

/// `external_session_prompt` 自动登记与恢复/提示响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExternalSessionPromptResult {
    /// 绑定或复用的宿主逻辑会话标识。
    pub session_id: String,
    /// 当前会话时间线代际。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 若提交了提示词则返回关联的平台 `Run` 标识；仅恢复唤醒时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// 是否由本次调用首次自动登记入 `control.db`。
    pub newly_registered: bool,
}

/// `host_backup_create` 一致性备份创建响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HostBackupCreatedResult {
    /// 生成的备份封包输出路径。
    pub output_path: String,
    /// 源节点权威标识。
    pub node_id: String,
    /// 源节点身份密钥指纹。
    pub identity_fingerprint: String,
    /// `control.db` 结构版本号。
    pub control_schema_version: u32,
    /// 一致性 `control.db` 负载 SHA-256 十六进制摘要。
    pub control_db_sha256: String,
    /// 生成的完整备份封包字节长度。
    pub byte_len: u64,
}

/// `device_list` 查询已配对设备列表响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceListResult {
    /// 已载入并完成验签（或运行期已批准）的设备摘要列表。
    pub devices: Vec<PairedDeviceSummary>,
    /// 启动加载信任账本时检出的篡改或无效签名记录计数。
    pub tampered_record_count: u32,
}

/// `device_revoke` 设备撤销操作响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DeviceRevokeResult {
    /// 目标设备标识。
    pub device_id: String,
    /// 本次调用是否实际撤销了一台此前未撤销的设备。
    pub revoked: bool,
    /// 撤销生效后的新认证代际（仅当 `revoked == true` 时提供）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_generation: Option<u64>,
}

/// `remote_status` / `remote_enable` / `remote_disable` 共用的远程网关运行状态结果载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemoteGatewayStatusResult {
    /// 远程网关是否处于开启监听状态。
    pub enabled: bool,
    /// 当前监听地址（关闭时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_addr: Option<String>,
    /// 当前 TLS 证书供应模式（关闭时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_mode: Option<RemoteTlsProvisioningModeWire>,
    /// 当前活跃 TLS 叶证书 SPKI SHA-256 64 位十六进制指纹（关闭时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_spki_fingerprint: Option<String>,
    /// 当前活跃远程传输连接数。
    pub active_remote_connections: u32,
    /// 当前未过期的短期配对窗口数。
    pub active_pairing_windows: u32,
}

/// `remote_pairing_code` 返回的短期 2A 在线配对码结果（`Debug` 强制脱敏隐匿配对码与令牌原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingCodeResult {
    /// 完整 `auriga-pair:v1:...` 配对码字符串（严禁写入日志或调试文本）。
    pub pairing_code: String,
    /// 短期高熵配对令牌原文（严禁写入日志或调试文本）。
    pub pairing_token: String,
    /// 对外通告的 HTTPS 访问地址。
    pub advertise_url: String,
    /// 宿主权威节点标识。
    pub node_id: String,
    /// 绑定当前活跃 TLS 证书的 SPKI SHA-256 指纹。
    pub tls_spki_fingerprint: String,
    /// 配对窗口到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

impl fmt::Debug for RemotePairingCodeResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemotePairingCodeResult")
            .field("pairing_code", &"[REDACTED]")
            .field("pairing_token", &"[REDACTED]")
            .field("advertise_url", &self.advertise_url)
            .field("node_id", &self.node_id)
            .field("tls_spki_fingerprint", &self.tls_spki_fingerprint)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// 在线待审配对请求摘要条目（严禁携带任何 `pollToken` 或 `pairingToken`）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PendingPairingRequestSummary {
    /// 待审请求唯一标识。
    pub request_id: String,
    /// 申请配对的设备标识。
    pub device_id: String,
    /// 申请授予的远程角色。
    pub role: RemotePeerRole,
    /// 设备提交的 P-256 公钥 SHA-256 64 位小写十六进制指纹。
    pub public_key_fingerprint: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 提交请求时的 Unix 毫秒时间戳。
    pub created_at_ms: i64,
    /// 请求过期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// `pairing_requests_list` 查询待审配对请求列表响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestsListResult {
    /// 当前待审配对请求列表。
    pub requests: Vec<PendingPairingRequestSummary>,
}

/// `pairing_request_decide` 审批待审配对请求响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PairingRequestDecidedResult {
    /// 已裁决的请求标识。
    pub request_id: String,
    /// 裁决后的请求终态。
    pub status: PairingRequestStatusWire,
    /// 当批准生效时返回已落库的信任设备摘要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_device: Option<DeviceApprovedResult>,
}

/// `push_target_register` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PushTargetRegisteredResult {
    /// 宿主通过密码学安全随机源签发的随机不透明推送路由标识（`pt_<32 位十六进制>`）。
    pub push_target_id: String,
    /// 绑定受理投递的中继设备标识。
    pub notifier_device_id: String,
    /// 绑定写入完成时的 Unix 毫秒时间戳。
    pub updated_at_ms: i64,
}

/// `push_target_unregister` 成功响应载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PushTargetUnregisteredResult {
    /// 本次注销是否实际移除了先前存在的推送绑定。
    pub removed: bool,
    /// 若实际移除了绑定，返回被注销的原 `pushTargetId`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_target_id: Option<String>,
}

/// 强类型指令成功结果联合（与 [`crate::CommandPayload`] 一一对应）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(tag = "action", content = "data", rename_all = "snake_case")]
pub enum CommandResponse {
    ReadOnlyExtension(ExtensionStatus),
    /// `host_status` 响应。
    HostStatus(HostStatusSnapshot),
    /// `host_shutdown` 响应。
    HostShutdown(EmptyCommandAck),
    /// `host_doctor` 响应。
    HostDoctor(HostDoctorSummary),
    /// `session_create` 响应。
    SessionCreate(SessionCreatedResult),
    /// `session_rename` 响应。
    SessionRename(SessionMutationAck),
    /// `session_config_update` 响应。
    SessionConfigUpdate(SessionMutationAck),
    /// `session_prompt` 响应。
    SessionPrompt(SessionPromptAcceptedResult),
    /// `session_cancel` 响应。
    SessionCancel(EmptyCommandAck),
    /// `approval_decide` 响应。
    ApprovalDecide(ApprovalDecidedResult),
    /// `elicitation_respond` 响应。
    ElicitationRespond(ElicitationRespondedResult),
    /// `elicitation_open_url` 响应。
    ElicitationOpenUrl(ElicitationOpenUrlResult),
    /// `blob_lease_release` 响应。
    BlobLeaseRelease(EmptyCommandAck),
    /// `workspace_files_list` 只读工作区文件列表响应。
    WorkspaceFilesList(WorkspaceFilesListResult),
    /// `workspace_read_file` 只读工作区文件源码混合响应。
    WorkspaceReadFile(WorkspaceReadFileResult),
    /// `host_list_directories` 受控宿主机目录浏览响应。
    HostListDirectories(HostListDirectoriesResult),
    /// `host_create_directory` 受控宿主机单层目录创建响应。
    HostCreateDirectory(HostCreateDirectoryResult),
    /// `session_history_page` 只读历史分页响应。
    SessionHistoryPage(SessionHistoryPageResult),
    /// 逐段读取仍获授权的文本详情。
    HistoryDetail(crate::HistoryDetailResult),
    /// `session_subagents_list` 只读子 Agent 侧表响应。
    SessionSubagentsList(SessionSubagentsListResult),
    /// `session_list` 会话摘要列表响应。
    SessionList(SessionListResult),
    /// `session_archive` 会话归档状态响应。
    SessionArchive(SessionArchivedResult),
    /// `session_delete_hard` 彻底硬删除响应。
    SessionDeleteHard(SessionDeletedResult),
    /// `external_sessions_list` 外部原生会话列表响应。
    ExternalSessionsList(ExternalSessionsListResult),
    /// `external_session_preview` 外部原生会话预览响应。
    ExternalSessionPreview(ExternalSessionPreviewResult),
    /// `external_session_prompt` 外部原生会话自动登记与恢复响应。
    ExternalSessionPrompt(ExternalSessionPromptResult),
    /// `host_backup_create` 宿主一致性备份创建响应。
    HostBackupCreate(HostBackupCreatedResult),
    /// `device_list` 设备列表查询响应。
    DeviceList(DeviceListResult),
    /// `device_approve` 设备配对/重配对审批响应。
    DeviceApprove(DeviceApprovedResult),
    /// `device_revoke` 设备撤销响应。
    DeviceRevoke(DeviceRevokeResult),
    /// `remote_status` 响应。
    RemoteStatus(RemoteGatewayStatusResult),
    /// `remote_enable` 响应。
    RemoteEnable(RemoteGatewayStatusResult),
    /// `remote_disable` 响应。
    RemoteDisable(RemoteGatewayStatusResult),
    /// `remote_pairing_code` 响应。
    RemotePairingCode(RemotePairingCodeResult),
    /// `pairing_requests_list` 响应。
    PairingRequestsList(PairingRequestsListResult),
    /// `pairing_request_decide` 响应。
    PairingRequestDecide(PairingRequestDecidedResult),
    /// `push_target_register` 响应。
    PushTargetRegister(PushTargetRegisteredResult),
    /// `push_target_unregister` 响应。
    PushTargetUnregister(PushTargetUnregisteredResult),
    /// `harness_config_list` 响应。
    HarnessConfigList(HarnessConfigListResult),
    /// `harness_config_update` 响应。
    HarnessConfigUpdate(HarnessRuntimeConfigItem),
    /// `harness_config_remove` 响应。
    HarnessConfigRemove(HarnessConfigRemoveResult),
    /// `harness_reload_env` 响应。
    HarnessReloadEnv(HarnessReloadEnvResult),
    /// `storage_stats` 存储拆解账单响应。
    StorageStats(StorageStatsResult),
    /// `storage_compact_cold` L1 冷态瘦身响应。
    StorageCompactCold(StorageCompactColdResult),
    /// `session_steer` 活跃插话成功响应。
    SessionSteer(SessionSteeredResult),
    /// `session_fork` 派生独立会话成功响应。
    SessionFork(SessionForkedResult),
    /// `session_revert` 回退换代成功响应。
    SessionRevert(SessionRevertedResult),
    /// `session_review` 启动代码审查回合响应。
    SessionReview(SessionReviewStartedResult),
}

/// 指令执行结果信封（成功返回强类型响应，失败返回公开错误分类与脱敏说明）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
// 保持公开指令响应枚举模式匹配稳定，避免引入破坏性的 Box<CommandResponse> 间接层。
#[allow(clippy::large_enum_variant)]
pub enum CommandOutcome {
    /// 指令执行成功。
    Ok {
        /// 强类型响应数据。
        response: CommandResponse,
    },
    /// 指令被拒绝或执行失败。
    Err {
        /// 公开错误分类。
        category: ContractErrorCategory,
        /// 不含内部路径与敏感正文的公开错误描述。
        message: String,
    },
}
