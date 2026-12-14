use crate::{
    ApprovalCardPayload, DiagnosticNoticePayload, ElicitationCardPayload, MAX_SAFE_TIMELINE_SEQ,
    PlanChecklistPayload, SubagentDelegationPayload,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::num::NonZeroU64;

/// `CursorStream` 在待发缓冲出现积压时对同一 `anchor_seq` 条目的跨交错帧合并语义。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DeltaMergeMode {
    /// 文本增量（消息正文、思考片段）按顺序拼接，绝不覆盖丢字。
    Append,
    /// 工具调用进度或运行状态快照以最新状态原位覆盖旧载荷。
    Replace,
    /// 未知未来合并语义（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 面向 `RemoteNotifier` 外层暴露的推送投递紧急度提示（无需提醒时直接静默抑制不下发帧）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AttentionUrgency {
    /// 新增待决权限审批或执行异常中断，需响铃/弹窗提醒用户。
    Alert,
    /// 先前未读提醒已在桌面端或其他设备处理完毕，需静默清除客户端角标而不触发震动响铃。
    Silent,
    /// 未知紧急度提示（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// “宿主启动标识 + 单次运行内全局单调计数”不透明令牌的统一编码（`<前缀>_<16 位十六进制>_<16 位十六进制>`）。
fn encode_boot_scoped(prefix: &str, host_boot_id: u64, counter: u64) -> String {
    format!("{prefix}_{host_boot_id:016x}_{counter:016x}")
}

/// 解析 [`encode_boot_scoped`] 生成的令牌；前缀、长度或十六进制格式不符时返回 `None`。
fn decode_boot_scoped(prefix: &str, token: &str) -> Option<(u64, u64)> {
    let rest = token.strip_prefix(prefix)?.strip_prefix('_')?;
    let (boot_hex, counter_hex) = rest.split_once('_')?;
    if boot_hex.len() != 16 || counter_hex.len() != 16 {
        return None;
    }
    let host_boot_id = u64::from_str_radix(boot_hex, 16).ok()?;
    let counter = u64::from_str_radix(counter_hex, 16).ok()?;
    Some((host_boot_id, counter))
}

/// 会话时间线代际（`generation`）。
///
/// 由“宿主启动标识 + 单次运行内全局单调计数”组成。宿主启动标识每次启动随机生成，
/// 因此代际跨重启、跨数据库损坏重建都不会复用，**无需在 `control.db` 预写代际租约**。
///
/// 代际只有相等比较语义：线上表示为不透明字符串，客户端续接时仅判断是否与本地游标代际相等，
/// 不得解析、排序或比较大小。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TimelineGeneration {
    host_boot_id: u64,
    counter: u64,
}

impl TimelineGeneration {
    const TOKEN_PREFIX: &str = "tg1";

    /// 由宿主启动标识与运行期全局计数构造时间线代际。
    #[must_use]
    pub const fn new(host_boot_id: u64, counter: u64) -> Self {
        Self {
            host_boot_id,
            counter,
        }
    }

    /// 返回宿主启动标识。
    #[must_use]
    pub const fn host_boot_id(&self) -> u64 {
        self.host_boot_id
    }

    /// 返回宿主单次运行内的全局单调计数。
    #[must_use]
    pub const fn counter(&self) -> u64 {
        self.counter
    }

    /// 编码为线上不透明时间线代际令牌字符串。
    #[must_use]
    pub fn encode_token(&self) -> String {
        encode_boot_scoped(Self::TOKEN_PREFIX, self.host_boot_id, self.counter)
    }

    /// 从线上不透明时间线代际令牌字符串还原结构。
    #[must_use]
    pub fn decode_token(token: &str) -> Option<Self> {
        decode_boot_scoped(Self::TOKEN_PREFIX, token)
            .map(|(host_boot_id, counter)| Self::new(host_boot_id, counter))
    }
}

/// 线上以不透明令牌字符串表示（`tg1_<16 位十六进制>_<16 位十六进制>`）。
impl Serialize for TimelineGeneration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.encode_token())
    }
}

impl<'de> Deserialize<'de> for TimelineGeneration {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let token = String::deserialize(deserializer)?;
        Self::decode_token(&token)
            .ok_or_else(|| serde::de::Error::custom("generation 令牌格式无效"))
    }
}

/// 构造 [`TimelineEventStamp`] 时违反顺序或跨语言安全整数边界的错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventStampError {
    /// 原位更新引用的首次位置序号 `anchor_seq` 大于当前事件序号 `event_seq`（不能指向未来尚未出现的条目）。
    AnchorExceedsEventSeq {
        /// 尝试绑定的锚点序号。
        anchor_seq: NonZeroU64,
        /// 当前分配的事件序号。
        event_seq: NonZeroU64,
    },
    /// 事件序号超出跨语言安全整数上限 [`MAX_SAFE_TIMELINE_SEQ`]（`2^53 - 1`）。
    ExceedsSafeJsInteger {
        /// 超出上限的字段值。
        value: NonZeroU64,
    },
}

impl fmt::Display for EventStampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AnchorExceedsEventSeq {
                anchor_seq,
                event_seq,
            } => write!(
                f,
                "原位更新锚点序号 ({anchor_seq}) 不得大于当前事件序号 ({event_seq})"
            ),
            Self::ExceedsSafeJsInteger { value } => write!(
                f,
                "时间线事件序号 ({value}) 超出跨语言安全整数上限 ({MAX_SAFE_TIMELINE_SEQ})"
            ),
        }
    }
}

impl std::error::Error for EventStampError {}

const fn validate_safe_seq(value: NonZeroU64) -> Result<(), EventStampError> {
    if value.get() > MAX_SAFE_TIMELINE_SEQ {
        Err(EventStampError::ExceedsSafeJsInteger { value })
    } else {
        Ok(())
    }
}

/// 会话接入层统一签发的时间线事件定序戳（实时 `CursorStream` 推送与 `transcript.db` 历史快照共用）。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineEventStamp {
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    generation: TimelineGeneration,
    event_seq: NonZeroU64,
    anchor_seq: NonZeroU64,
}

impl TimelineEventStamp {
    /// 为新首次出现的时间线条目构造事件定序戳（`anchor_seq == event_seq`，校验 `<= 2^53 - 1`）。
    ///
    /// # Errors
    ///
    /// 当 `event_seq` 超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`EventStampError::ExceedsSafeJsInteger`]。
    pub const fn try_new_anchor(
        generation: TimelineGeneration,
        event_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
        if let Err(err) = validate_safe_seq(event_seq) {
            return Err(err);
        }
        Ok(Self {
            generation,
            event_seq,
            anchor_seq: event_seq,
        })
    }

    /// 为已有条目的原位更新构造事件定序戳（校验安全整数上限与 `anchor_seq <= event_seq`）。
    ///
    /// # Errors
    ///
    /// - 当任一序号超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`EventStampError::ExceedsSafeJsInteger`]；
    /// - 当 `anchor_seq > event_seq` 时返回 [`EventStampError::AnchorExceedsEventSeq`]。
    pub const fn try_in_place_update(
        generation: TimelineGeneration,
        event_seq: NonZeroU64,
        anchor_seq: NonZeroU64,
    ) -> Result<Self, EventStampError> {
        if let Err(err) = validate_safe_seq(event_seq) {
            return Err(err);
        }
        if let Err(err) = validate_safe_seq(anchor_seq) {
            return Err(err);
        }
        if anchor_seq.get() > event_seq.get() {
            return Err(EventStampError::AnchorExceedsEventSeq {
                anchor_seq,
                event_seq,
            });
        }
        Ok(Self {
            generation,
            event_seq,
            anchor_seq,
        })
    }

    /// 返回时间线代际。
    #[must_use]
    pub const fn generation(&self) -> TimelineGeneration {
        self.generation
    }

    /// 返回当前代际内的单调事件序号。
    #[must_use]
    pub const fn event_seq(&self) -> NonZeroU64 {
        self.event_seq
    }

    /// 返回目标条目首次出现的位置锚点序号。
    #[must_use]
    pub const fn anchor_seq(&self) -> NonZeroU64 {
        self.anchor_seq
    }

    /// 返回该事件是否为已有锚点条目的原位状态更新。
    #[must_use]
    pub const fn is_in_place_update(&self) -> bool {
        self.anchor_seq.get() < self.event_seq.get()
    }
}

/// [`TimelineEventStamp`] 的线上反序列化中间形态（反序列化后必须经安全整数与锚点顺序校验）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimelineEventStampWire {
    generation: TimelineGeneration,
    event_seq: NonZeroU64,
    anchor_seq: NonZeroU64,
}

impl TryFrom<TimelineEventStampWire> for TimelineEventStamp {
    type Error = EventStampError;

    fn try_from(wire: TimelineEventStampWire) -> Result<Self, Self::Error> {
        Self::try_in_place_update(wire.generation, wire.event_seq, wire.anchor_seq)
    }
}

/// 反序列化时重新执行安全整数上限与 `anchor_seq <= event_seq` 校验，拒绝越界线上数据。
impl<'de> Deserialize<'de> for TimelineEventStamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = TimelineEventStampWire::deserialize(deserializer)?;
        Self::try_from(wire).map_err(serde::de::Error::custom)
    }
}

/// 慢连接待发缓冲触及字节硬上限时下发的流滞后降级通知（引导客户端走快照分页补齐后重续游标）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StreamLaggedNotice {
    /// 当前活跃时间线代际。
    #[cfg_attr(test, ts(type = "TimelineGenerationToken"))]
    pub generation: TimelineGeneration,
    /// 丢弃积压缓冲时的最新事件水位序号。
    pub watermark_event_seq: u64,
}

/// 面向 `RemoteNotifier` 按中继管辖范围下发的端到端 HPKE 加密提醒信封。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttentionDigestEnvelope {
    /// 独立于真实 `deviceId` 的随机不透明推送路由标识（防多中继枚举设备列表）。
    pub push_target_id: String,
    /// 推送去重标识。
    pub notification_id: String,
    /// 目标 `pushTargetId` 作用域内的单调递增修订号（参与绑定 HPKE AAD，防重放与旧样本兼容默认 `0`）。
    #[serde(default)]
    pub revision: u64,
    /// 外层投递紧急度提示（`Alert` 或 `Silent`）。
    pub urgency: AttentionUrgency,
    /// 经定长填充并绑定 AAD 的 RFC 9180 HPKE 密文（Base64URL 编码，严禁含会话敏感正文）。
    pub ciphertext: String,
}

/// 端到端 HPKE 加密提醒信封解密后的内层结构化明文（供接收端 SDK 解码，严禁含提示词、参数、路径或正文）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttentionDigestPlaintext {
    /// 明文契约版本号（当前固定为 `1`）。
    pub schema_version: u8,
    /// 当前活跃待决严格权限审批总计数。
    pub pending_approval_count: u32,
    /// 当前存在异常中断终态的会话总计数。
    pub failed_run_count: u32,
    /// 可选不透明待决审批短标识列表（超长裁剪后可能截断末尾，仅辅助客户端定位）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_approval_ids: Vec<String>,
    /// 可选不透明关联会话短标识列表（超长裁剪后可能截断末尾，严禁含路径或标题正文）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_ids: Vec<String>,
    /// 摘要生成时的宿主 Unix 毫秒时间戳。
    pub generated_at_ms: i64,
}

/// 会话时间线条目原子类型枚举（跨桌面工作台与外部移动端共享的单一真源）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TimelineItemKind {
    /// 用户提交的提示词条目。
    UserPrompt,
    /// 模型助手生成的消息正文条目。
    AssistantMessage,
    /// 模型推理/思考折叠块条目。
    ReasoningBlock,
    /// 工具调用条目（按稳定条目键原位更新状态）。
    ToolCall,
    /// 派生子 Agent 委派卡片条目。
    SubagentDelegation,
    /// 严格权限审批卡片条目。
    ApprovalCard,
    /// 结构化文件变更 Unified Diff 摘要条目。
    FileDiff,
    /// 单轮与会话累计 Token / Prompt Cache 遥测条目。
    TurnUsage,
    /// 单向只读任务规划清单条目。
    PlanChecklist,
    /// 多子题结构化提问卡条目。
    ElicitationCard,
    /// 只读诊断提示卡条目（如未知反向请求透明提示或危险授权链接拦截提示）。
    DiagnosticNotice,
    /// 未知未来时间线条目类型（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 结构化文件变更类型（保留 `Unknown` 前向兼容兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FileDiffChangeKind {
    /// 新增文件。
    Add,
    /// 删除文件。
    Delete,
    /// 修改或重命名文件。
    Update,
    /// 未知未来变更类型。
    #[default]
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 用户提示词生命周期状态（非安全敏感前向兼容枚举）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UserPromptStatus {
    /// 活跃运行期入队成功，但在实际派发给下行 Harness 前因取消、前序失败或停机而被排空。
    CancelledQueued,
    /// 未知未来用户提示词状态（前向兼容兜底）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 结构化文件变更 Diff 单文件条目（控制流只携带受限预览与只读 `diffBlobId` 指针）。
///
/// 自定义 `Debug` 隐匿文件物理/相对路径与补丁预览正文，防止工作区文件与代码泄露至日志。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileDiffEntry {
    /// 文件相对路径（回合级聚合条目时可为空串）。
    pub path: String,
    /// 文件变更类型。
    #[serde(default)]
    pub kind: FileDiffChangeKind,
    /// 若涉及文件重命名/搬移时的目标路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_path: Option<String>,
    /// 完整原始 Unified Diff 字节长度。
    pub byte_len: u64,
    /// 控制流内联预览（受单文件与单帧字节硬上限安全截断）。
    pub preview: String,
    /// 是否因超出内联预算而被截断（为 `true` 时可通过 `diffBlobId` 按需读取全文）。
    pub truncated: bool,
    /// 关联的只读受管 Diff Blob 标识（`df-*` 前缀，经 `auriga-blob` / 远程 `/blobs` 鉴权读取）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_blob_id: Option<String>,
}

impl fmt::Debug for FileDiffEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileDiffEntry")
            .field("path", &"[REDACTED]")
            .field("kind", &self.kind)
            .field("move_path", &self.move_path.as_ref().map(|_| "[REDACTED]"))
            .field("byte_len", &self.byte_len)
            .field("preview", &"[REDACTED]")
            .field("truncated", &self.truncated)
            .field("diff_blob_id", &self.diff_blob_id)
            .finish()
    }
}

/// 回合或工具条目级结构化文件 Diff 载荷。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileDiffPayload {
    /// 关联的原生条目标识（回合级聚合固定为 `"turn-diff"`）。
    pub item_id: String,
    /// 文件变更明细列表。
    pub files: Vec<FileDiffEntry>,
    /// 本载荷对应的完整原始补丁总字节数。
    pub total_raw_bytes: u64,
}

/// 单轮或累计 Token 与缓存命中明细（契约层统一钳位为非负 `u64`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageBreakdownWire {
    /// 总输入 Token 数。
    pub input_tokens: u64,
    /// 命中 Prompt Cache 的输入 Token 数。
    pub cached_input_tokens: u64,
    /// 写入 Prompt Cache 的输入 Token 数（协议省略时默认 `0`）。
    #[serde(default)]
    pub cache_write_input_tokens: u64,
    /// 输出 Token 数。
    pub output_tokens: u64,
    /// 推理输出 Token 数。
    pub reasoning_output_tokens: u64,
    /// 合计总 Token 数。
    pub total_tokens: u64,
}

/// 单轮与会话累计 Token / Prompt Cache 遥测载荷。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TurnUsagePayload {
    /// 最近一轮采样用量。
    pub last: TokenUsageBreakdownWire,
    /// 当前原生线程累计用量。
    pub total: TokenUsageBreakdownWire,
    /// 模型上下文窗口总容量（可选）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_context_window: Option<u64>,
}
/// 单条结构化对话时间线条目投影模型（单一真源）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineItemModel {
    /// 当前代际内用于原位更新定位的稳定条目键。
    pub item_key: String,
    /// 统一事件定序戳（`anchorSeq` 锁定首次出现位置）。
    pub stamp: TimelineEventStamp,
    /// 所属对话轮次索引（从 0 开始）。
    pub turn_index: u32,
    /// 条目类型。
    pub kind: TimelineItemKind,
    /// 该条目是否已结束流式输出并定稿。
    pub is_complete: bool,
}

/// `CursorStream` 下发的时间线增量载荷（承载文本增量或状态原位更新）。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TimelineDelta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<Box<crate::DisplayFacts>>,
    /// 当前代际内用于原位更新定位的稳定条目键。
    pub item_key: String,
    /// 目标时间线条目原子类型。
    pub kind: TimelineItemKind,
    /// 所属对话轮次索引（从 0 开始）。
    pub turn_index: u32,
    /// 该条目是否已结束流式输出并定稿。
    pub is_complete: bool,
    /// 可选文本增量片段。
    pub text_delta: Option<String>,
    /// 可选归属子 Agent 会话标识（根主会话条目省略为 `None`，兼容旧版）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
    /// 可选派生子 Agent 委派元数据载荷（仅 `SubagentDelegation` 条目携带，兼容旧版省略）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<SubagentDelegationPayload>,
    /// 可选严格权限审批卡片载荷（非审批卡条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_card: Option<ApprovalCardPayload>,
    /// 可选结构化文件变更 Diff 载荷（非 Diff 条目省略序列化）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_diff: Option<FileDiffPayload>,
    /// 可选 Token 与 Prompt Cache 遥测载荷（非用量条目省略序列化）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_usage: Option<TurnUsagePayload>,
    /// 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_status: Option<UserPromptStatus>,
    /// 可选单向只读任务规划清单载荷（非任务清单条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_checklist: Option<PlanChecklistPayload>,
    /// 可选多子题结构化提问卡载荷（非提问卡条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation_card: Option<ElicitationCardPayload>,
    /// 可选只读诊断提示卡载荷（非诊断提示条目省略序列化，兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic_notice: Option<DiagnosticNoticePayload>,
    /// 该时间线条目首次创建时的宿主本地时钟时间戳（Unix 毫秒；兼容旧版缺失时默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at_ms: Option<i64>,
}

/// `CursorStream` 原语的线上有序增量帧。
///
/// 线上 `eventSeq` 严格单调递增但**不保证连续**：积压合并会折叠同锚点的中间事件，
/// 客户端续接时只依赖 `(generation, lastEventSeq)` 水位比较。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CursorStreamFrame<D> {
    /// 流标识（会话时间线或子 Agent 步骤流）。
    pub stream_id: String,
    /// 统一事件定序戳。
    pub stamp: TimelineEventStamp,
    /// 客户端应用该增量时采用的合并语义。
    pub merge_mode: DeltaMergeMode,
    /// 该帧是否由积压窗口内多条增量折叠而成。
    pub coalesced: bool,
    /// 增量载荷。
    pub delta: D,
}
