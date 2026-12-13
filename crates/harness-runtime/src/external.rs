//! 原生会话与预览预算。
use auriga_harness_api::{DriverError, HarnessCapabilities, TimelineItemKind};
/// 领域中性的外部原生会话摘要条目（来自标准 ACP `session/list`）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalSessionEntry {
    /// 原生会话标识。
    pub native_session_id: String,
    /// 工作区物理路径。
    pub workspace_path: String,
    /// 可选原生标题。
    pub title: Option<String>,
    /// 可选更新时间字符串。
    pub updated_at: Option<String>,
}

/// 领域中性的外部原生会话分页结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalSessionPage {
    /// 会话摘要列表。
    pub sessions: Vec<ExternalSessionEntry>,
    /// 下一页游标。
    pub next_cursor: Option<String>,
}

/// 领域中性的外部原生会话只读预览条目（来自 `session/load`）。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPreviewEntry {
    /// 条目原子类型。
    pub kind: TimelineItemKind,
    /// 预览展示文本。
    pub text: String,
    /// 是否已完成。
    pub is_complete: bool,
    /// 可选子会话标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagent_session_id: Option<String>,
}

/// 领域中性的外部原生会话只读预览结果（含体积预算截断标记）。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExternalPreviewResult {
    /// 经单条截断与单帧总量预算裁剪后的预览条目列表。
    pub items: Vec<ExternalPreviewEntry>,
    /// 是否因单条文本截断、最大条数上限或单帧总字节预算上限发生了内容截断。
    pub truncated: bool,
}

/// 单条外部原生会话预览文本的最大 UTF-8 字节数（4 KiB）。
pub const MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES: usize = 4 * 1024;

/// 外部原生会话预览条目 JSON 数组的最大总字节预算（160 KiB，远低于 256 KiB 控制帧硬上限）。
pub const MAX_EXTERNAL_PREVIEW_FRAME_BUDGET_BYTES: usize = 160 * 1024;

/// 外部原生会话单次预览最多保留的条目数量上限（须高于短消息回归基准 270 条）。
pub const MAX_EXTERNAL_PREVIEW_ITEMS: usize = 512;

/// 预览文本单条超长截断时追加的提示后缀。
const TRUNCATED_PREVIEW_TEXT_SUFFIX: &str = "…[已截断]";

/// 零堆分配的 JSON 线缆字节计数器，避免 ASCII 控制字符等转义膨胀导致估算失真。
struct JsonByteCounter(usize);

impl std::io::Write for JsonByteCounter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len());
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 按 UTF-8 字符边界原地截断单条预览文本并附加截断后缀；发生截断时返回 `true`。
pub fn truncate_preview_text_utf8(text: &mut String, max_bytes: usize) -> bool {
    if text.len() <= max_bytes {
        return false;
    }
    let suffix_len = TRUNCATED_PREVIEW_TEXT_SUFFIX.len();
    if max_bytes <= suffix_len {
        text.clear();
        return true;
    }
    let mut limit = max_bytes - suffix_len;
    while limit > 0 && !text.is_char_boundary(limit) {
        limit -= 1;
    }
    text.truncate(limit);
    text.push_str(TRUNCATED_PREVIEW_TEXT_SUFFIX);
    true
}

/// 外部原生会话只读预览的流式与控制面共享有界收集器。
///
/// 统一约束单条文本长度、最大条目数与精确 JSON 序列化总字节预算，防止击穿
/// `MAX_CONTROL_FRAME_BYTES`（256 KiB）控制帧硬上限。
#[derive(Debug)]
pub struct ExternalPreviewBudget {
    max_item_text_bytes: usize,
    max_json_bytes: usize,
    max_items: usize,
    used_json_bytes: usize,
    items: Vec<ExternalPreviewEntry>,
    truncated: bool,
    budget_exhausted: bool,
}

impl Default for ExternalPreviewBudget {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalPreviewBudget {
    /// 使用默认生产预算（单条 4 KiB、总 JSON 160 KiB、最多 512 条）构造收集器。
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(
            MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES,
            MAX_EXTERNAL_PREVIEW_FRAME_BUDGET_BYTES,
            MAX_EXTERNAL_PREVIEW_ITEMS,
        )
    }

    /// 使用自定义预算上限构造收集器（主要用于测试及预留开销扣减场景）。
    #[must_use]
    pub fn with_limits(
        max_item_text_bytes: usize,
        max_json_bytes: usize,
        max_items: usize,
    ) -> Self {
        Self {
            max_item_text_bytes,
            max_json_bytes,
            max_items,
            // 预留 JSON 数组外层 `[]` 的 2 字节。
            used_json_bytes: 2,
            items: Vec::new(),
            truncated: false,
            budget_exhausted: false,
        }
    }

    /// 尝试按预算追加一条预览条目。
    ///
    /// 若单条文本超长会先按 UTF-8 边界截断并置位 `truncated`；若条数或精确 JSON 字节数
    /// 触顶，则拒绝追加并置位 `budget_exhausted` 与 `truncated`（返回 `false`）。
    pub fn push(&mut self, mut entry: ExternalPreviewEntry) -> bool {
        if self.budget_exhausted {
            self.truncated = true;
            return false;
        }
        let text_cut = truncate_preview_text_utf8(&mut entry.text, self.max_item_text_bytes);
        let wire_item = ExternalPreviewEntry {
            kind: entry.kind,
            text: entry.text,
            is_complete: entry.is_complete,
            subagent_session_id: entry.subagent_session_id,
        };
        let mut counter = JsonByteCounter(0);
        if serde_json::to_writer(&mut counter, &wire_item).is_err() {
            self.budget_exhausted = true;
            self.truncated = true;
            return false;
        }
        let comma_bytes = usize::from(!self.items.is_empty());
        let delta_bytes = counter.0.saturating_add(comma_bytes);
        if self.items.len() >= self.max_items
            || self.used_json_bytes.saturating_add(delta_bytes) > self.max_json_bytes
        {
            self.budget_exhausted = true;
            self.truncated = true;
            return false;
        }
        self.used_json_bytes = self.used_json_bytes.saturating_add(delta_bytes);
        if text_cut {
            self.truncated = true;
        }
        self.items.push(ExternalPreviewEntry {
            kind: wire_item.kind,
            text: wire_item.text,
            is_complete: wire_item.is_complete,
            subagent_session_id: wire_item.subagent_session_id,
        });
        true
    }

    /// 若总体积/条数预算已耗尽且确认截断，调用方可据此跳过后续条目的解析以节省开销。
    #[must_use]
    pub const fn should_drop_remaining(&self) -> bool {
        self.budget_exhausted && self.truncated
    }

    /// 当前是否已发生任何单条或整批截断。
    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// 结束收集并返回最终 [`ExternalPreviewResult`]。
    #[must_use]
    pub fn finish(self) -> ExternalPreviewResult {
        ExternalPreviewResult {
            items: self.items,
            truncated: self.truncated,
        }
    }

    /// 在控制面出口按扣减额外响应字段开销后的默认预算执行兜底裁剪，并保留既有 `truncated` 标记。
    #[must_use]
    pub fn enforce(
        raw: ExternalPreviewResult,
        reserved_overhead_bytes: usize,
    ) -> ExternalPreviewResult {
        let mut budget = Self::with_limits(
            MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES,
            MAX_EXTERNAL_PREVIEW_FRAME_BUDGET_BYTES.saturating_sub(reserved_overhead_bytes),
            MAX_EXTERNAL_PREVIEW_ITEMS,
        );
        for item in raw.items {
            if !budget.push(item) && budget.should_drop_remaining() {
                break;
            }
        }
        let mut out = budget.finish();
        out.truncated |= raw.truncated;
        out
    }

    /// 为指定 `native_session_id` 计算序列化开销后在控制面出口执行兜底预算裁剪。
    #[must_use]
    pub fn enforce_for_session_preview(
        raw: ExternalPreviewResult,
        native_session_id: &str,
    ) -> ExternalPreviewResult {
        let mut counter = JsonByteCounter(0);
        let overhead = if serde_json::to_writer(&mut counter, native_session_id).is_ok() {
            counter.0
        } else {
            native_session_id.len().saturating_add(2)
        };
        Self::enforce(raw, overhead)
    }
}
/// 权限枚举的权威来源，与线协议上的能力展示字段分离。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionModeSource {
    /// 端口自身的声明已完整，允许打开结果省略快照。
    Static,
    /// 需等本次连接发现，暂不对照枚举或默认项。
    Pending,
    /// 当前范围已可前置校验（含空枚举），下发前仍必须由本次连接复核。
    Confirmed,
}

/// 创建或冷态配置时的只读快照，工作区未知时不得沿用其他工作区的结论。
pub struct SessionCapabilities {
    /// 当前范围内可用的能力声明。
    pub capabilities: HarnessCapabilities,
    /// 权限模式的校验依据。
    pub permission_source: PermissionModeSource,
}

/// 此次原生恢复的失败证据。仅方法已耗尽时允许提示用户新建。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryError {
    /// 当前连接没有可用的原生恢复方法。
    MethodsUnavailable,
    /// 其他故障或只有错误类别，不能推断为永久失效。
    Failed(DriverError),
}

impl RecoveryError {
    /// 兼容只消费错误类别的调用方。
    #[must_use]
    pub const fn category(self) -> DriverError {
        match self {
            Self::MethodsUnavailable => DriverError::CapabilityUnsupported,
            Self::Failed(category) => category,
        }
    }
}

impl From<DriverError> for RecoveryError {
    fn from(category: DriverError) -> Self {
        Self::Failed(category)
    }
}
