#![forbid(unsafe_code)]

//! Auriga 统一 Harness 插件 SPI 纯契约 crate。
//!
//! 边界纪律：
//! - 零内部 crate 依赖、零 `tokio`、零 HTTP、零数据库、零 UI 框架依赖；
//! - 作为 `auriga-protocol`、`auriga-harness`、内置官方插件与未来外部插件的单一事实源，
//!   彻底消除类型双重定义与漂移；
//! - 所有启动与回合输入契约严禁包含任何隐藏指令注入字段，以保护各 Harness 原生 Prompt Cache。

pub mod direct;
use std::collections::BTreeMap;

/// 当前统一 Harness 插件 SPI 主次版本号。
pub const PLUGIN_SPI_VERSION: &str = "1.0";

/// 开放式 Harness 驱动标识符（内置 `builtin.<name>`，外部 `plugin.<namespace>.<name>`）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DriverId(String);

/// SPI 标识符与参数校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpiValidationError {
    /// 标识符为空。
    EmptyIdentifier,
    /// 标识符包含协议不允许的字符。
    InvalidCharacter(char),
    /// 标识符包含空段（如首尾 `.`、连续 `..` 或缺少名称段）。
    EmptySegment,
}

impl DriverId {
    /// 校验并构造开放式驱动标识符：仅允许小写 ASCII 字母、数字及 `.`、`-`、`_`，
    /// 且按 `.` 分隔的每一段均必须非空并包含至少一个字母或数字（阻断 `"builtin."` / `"plugin."`）。
    pub fn parse(raw: &str) -> Result<Self, SpiValidationError> {
        if raw.is_empty() {
            return Err(SpiValidationError::EmptyIdentifier);
        }
        for ch in raw.chars() {
            let allowed =
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-' | '_');
            if !allowed {
                return Err(SpiValidationError::InvalidCharacter(ch));
            }
        }
        for segment in raw.split('.') {
            if segment.is_empty() || !segment.chars().any(|c| c.is_ascii_alphanumeric()) {
                return Err(SpiValidationError::EmptySegment);
            }
        }
        Ok(Self(raw.to_string()))
    }

    /// 返回底层字符串切片。
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 判断是否为规范的内置官方插件标识（严格形如 `builtin.<name>`）。
    pub fn is_builtin(&self) -> bool {
        let mut parts = self.0.split('.');
        matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some("builtin"), Some(name), None) if !name.is_empty()
        )
    }

    /// 判断是否为规范的外部第三方插件标识（严格形如 `plugin.<namespace>.<name>`，至少 3 段非空）。
    pub fn is_external_plugin(&self) -> bool {
        let parts: Vec<&str> = self.0.split('.').collect();
        parts.len() >= 3 && parts[0] == "plugin" && parts[1..].iter().all(|seg| !seg.is_empty())
    }
}

/// 插件运行时进程所有权与托管拓扑声明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginRuntimeTopology {
    /// 外部独立共享守护进程（严禁纳入节点 `KILL_ON_JOB_CLOSE` Job Object，如官方 Codex daemon）。
    ExternalSharedDaemon,
    /// 节点托管唯一共享宿主进程（纳入节点 Job Object 兜底清理，单会话中止不连坐）。
    NodeManagedSharedHost,
    /// 每会话独立受管子进程（按会话挂接独立 Job Object）。
    PerSessionProcess,
}

/// 插件信任来源分级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginTrustTier {
    /// 系统内置随节点编译分发的官方插件。
    Builtin,
    /// 经管理员本地显式登记与哈希校验的第三方外部插件。
    UserTrusted,
}

/// 插件元信息清单。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifest {
    /// 开放驱动标识。
    pub driver_id: DriverId,
    /// 展示名称。
    pub display_name: String,
    /// 插件自身版本号。
    pub plugin_version: String,
    /// 兼容的 SPI 版本号。
    pub spi_version: String,
    /// 运行时进程托管拓扑。
    pub runtime_topology: PluginRuntimeTopology,
    /// 信任分级。
    pub trust_tier: PluginTrustTier,
}

/// 授权工作区信任等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTrustLevel {
    /// 用户显式信任的工作区。
    Trusted,
    /// 不信任工作区：宿主强制禁用项目扩展并覆写全局默认会话目录。
    Untrusted,
}

/// 经节点工作区边界校验后的不可伪造安全上下文。
///
/// 路径已由 `auriga-platform::fs_guard` 规范化与简化，绝不含 `\\?\` 前缀、裸 `..` 或非法 NTFS ADS。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSecurityContext {
    /// 不透明工作区标识。
    pub workspace_id: String,
    /// 经简化可供外部 CLI 安全使用的规范根目录。
    pub canonical_cli_root: String,
    /// 允许访问与列举原生会话的规范根目录列表（含主工作区及其托管 Worktree）。
    pub allowed_cwd_roots: Vec<String>,
    /// 工作区信任级别。
    pub trust_level: WorkspaceTrustLevel,
    /// 若绑定至并行 Git Worktree，记录其标识。
    pub worktree_id: Option<String>,
}

/// 驱动真实隔离能力声明，禁止为无沙箱 Harness 伪造高等级安全声明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationLevel {
    /// 操作系统级强制沙箱。
    OsEnforcedSandbox,
    /// 进程级策略门禁。
    ProcessPolicyGate,
    /// 无强制隔离。
    Unisolated,
}

/// 驱动原生审批介导能力声明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalMediation {
    /// 原生双向审批回调。
    NativeCallback,
    /// 仅透传用户自装扩展的交互弹窗。
    UserExtensionPassthrough,
    /// 原生不支持工具级审批拦截。
    Unsupported,
}

/// 驱动安全姿态与风险提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityPosture {
    /// 真实隔离等级。
    pub isolation_level: IsolationLevel,
    /// 原生审批介导能力。
    pub approval_mediation: ApprovalMediation,
    /// 面向 UI 展示的实时健康诊断与风险提示（`Unisolated` 时不可为空白）。
    pub security_notes: Vec<String>,
}

/// 诚实能力三态声明（刻意不包含 OS 级进程冻结式 `pause`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilitySupport {
    /// 完整支持。
    Supported,
    /// 降级支持并附诚实原因。
    Degraded(String),
    /// 不支持。
    Unsupported,
}

/// 第 1 环：Core 核心能力声明（必填）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreCapabilities {
    /// 原生会话恢复能力。
    pub resume: CapabilitySupport,
    /// 会话分叉能力。
    pub fork: CapabilitySupport,
    /// 运行中纠偏能力。
    pub steer: CapabilitySupport,
    /// 运行中排队追加能力。
    pub follow_up: CapabilitySupport,
    /// 单会话协作式中断能力。
    pub interrupt: CapabilitySupport,
    /// 外部终端续聊监听能力。
    pub native_history_watch: CapabilitySupport,
    /// 多端并发同时写入能力（Codex 为 `Supported`，Pi 为 `Unsupported` 顺次单活跃写入者）。
    pub concurrent_multi_writer: CapabilitySupport,
    /// 真实安全姿态。
    pub security_posture: SecurityPosture,
}

/// 第 2 环：Standard Slots 标准槽位支持声明（选填）。
///
/// 审查 #5 细化：严格拆分原生工具审批拦截槽位（`native_approvals`）与非审批类扩展交互弹窗槽位（`extension_ui`），
/// 使 Pi 等无原生工具门禁的 Harness 可在诚实声明 `ApprovalMediation::Unsupported` 的同时合法透传用户扩展 UI 弹窗。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StandardSlots {
    /// 统一 Skill 发现与胶囊意图翻译。
    pub skills: bool,
    /// 统一 `@` 文件与附件槽位。
    pub attachments: bool,
    /// 统一模型与思考档位选择槽位。
    pub models: bool,
    /// 统一原生工具调用审批拦截弹窗槽位（`ApprovalMediation::Unsupported` 时严禁置 `true`）。
    pub native_approvals: bool,
    /// 统一非审批类扩展交互弹窗槽位（如 Pi 用户自装扩展触发的 `ExtensionUI` 表单或选择器）。
    pub extension_ui: bool,
    /// 统一原生历史列表与只读回源槽位。
    pub native_sessions: bool,
}

/// 配置字段生效时机。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigApplyScope {
    /// 仅在新建会话时生效。
    SessionCreate,
    /// 下一个回合生效。
    NextTurn,
}

/// 第 3 环：配置字段描述，显式声明字段级 `clearable` 语义，不强求粘性协议伪造清空能力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFieldDescriptor {
    /// 字段键名。
    pub key: String,
    /// 是否真实支持 `Clear` 清空操作。
    pub clearable: bool,
    /// 生效时机。
    pub scope: ConfigApplyScope,
}

/// 配置字段传参补丁。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigFieldPatch {
    /// 不传递，保护驱动默认值与 Prompt Cache。
    Unset,
    /// 显式设值（JSON 编码或标量文本）。
    Set(String),
    /// 清空已设值（仅对 `clearable == true` 字段允许）。
    Clear,
}

/// 结构化动作的风险等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionRisk {
    /// 只读动作。
    ReadOnly,
    /// 修改状态动作。
    Mutating,
    /// 破坏性动作。
    Destructive,
}

/// 第 3 环：动态动作声明，严格区分结构化动作（含可选 `input_schema`）与自由文本斜杠命令（审查 #6 补齐）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionDescriptor {
    /// 带明确输入契约与风险等级的结构化动作。
    Structured {
        /// 动作标识。
        action_id: String,
        /// 展示标题。
        title: String,
        /// 可选的动作输入参数 JSON Schema 文本（用于前端动态表单渲染与校验）。
        input_schema: Option<String>,
        /// 风险级别。
        risk: ActionRisk,
    },
    /// 自由文本斜杠命令，风险诚实保持未定（不伪造假风险标）。
    SlashCommand {
        /// 命令名称。
        command: String,
        /// 简要说明。
        description: Option<String>,
    },
}

/// 第 3 环开放命名空间特性值（纯 `std` 零外部依赖，与 JSON 标量/对象严格同构，审查 #6 补齐）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionValue {
    /// 布尔特性开关（例如 `codex.plan_stream = true`）。
    Bool(bool),
    /// 有符号整数配置值。
    Int(i64),
    /// 文本特性值。
    String(String),
    /// 结构化 JSON 对象/数组原文。
    Json(String),
}

impl From<bool> for ExtensionValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for ExtensionValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<String> for ExtensionValue {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for ExtensionValue {
    fn from(value: &str) -> Self {
        Self::String(value.to_string())
    }
}

/// 第 3 环：Open Extension 开放扩展面（选填）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenExtensions {
    /// 字段级配置 Schema 描述列表。
    pub config_schema: Vec<ConfigFieldDescriptor>,
    /// 动态动作列表。
    pub actions: Vec<ActionDescriptor>,
    /// 开放命名空间特性键集合（例如 `codex.plan_stream`、`pi.session_tree`、`plugin.*`）。
    pub features: BTreeMap<String, ExtensionValue>,
}

/// 三环插件能力快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverCapabilities {
    /// 驱动标识。
    pub driver_id: DriverId,
    /// 展示名称。
    pub display_name: String,
    /// 托管拓扑。
    pub runtime_topology: PluginRuntimeTopology,
    /// 第 1 环核心能力。
    pub core: CoreCapabilities,
    /// 第 2 环标准槽位。
    pub standard_slots: StandardSlots,
    /// 第 3 环开放扩展面。
    pub open_extensions: OpenExtensions,
}

/// 统一结构化回合输入：Auriga 层统一意图，插件在最后一公里翻译为原生方言。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnInput {
    /// 回合标识。
    pub turn_id: String,
    /// 幂等键。
    pub idempotency_key: String,
    /// 用户原始正文文本（平台严禁改写或注入隐藏系统提示）。
    pub text: String,
    /// 统一选择的 Skill 名称列表（由各插件翻译为 `$skill` 或 `/skill:name`）。
    pub skills: Vec<String>,
    /// 已通过路径守卫校验的工作区相对附件路径。
    pub attachments: Vec<String>,
    /// 本回合配置字段补丁。
    pub config_patch: BTreeMap<String, ConfigFieldPatch>,
}

/// 打开或恢复受控会话的规格（不包含任何隐藏提示词字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSessionSpec {
    /// 已校验的授权工作区上下文。
    pub workspace: WorkspaceSecurityContext,
    /// 若恢复或接管已有原生会话则携带原生引用；新建草稿态为 `None`。
    pub native_session_ref: Option<String>,
    /// 是否禁用项目级扩展（不信任工作区由宿主强制置 `true`）。
    pub disable_project_extensions: bool,
    /// 是否强制使用全局默认会话目录覆写项目配置（不信任工作区由宿主强制置 `true`）。
    pub force_global_default_session_dir: bool,
}

/// 原生会话摘要条目（用于统一列表发现与接管）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeSessionSummary {
    /// Harness 原生会话引用标识。
    pub native_ref: String,
    /// 原生会话记录的工作目录，供宿主与插件按规范化路径二次过滤。
    pub normalized_cwd: String,
    /// 简要标题。
    pub title: String,
}

/// 第 2 层瞬时流式事件（绝不写入 `node.db`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EphemeralStreamEvent {
    /// 流式正文文本增量。
    TextDelta(String),
    /// 流式思考摘要增量。
    ReasoningDelta(String),
    /// 工具命令实时输出块。
    ToolOutputChunk(String),
}

/// 第 3 层控制面状态事件（经单写入者事务落盘最小控制元数据后同步发布）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlStateEvent {
    /// 草稿会话首轮落盘后绑定原生会话引用。
    NativeSessionBound { native_ref: String },
    /// 回合启动。
    TurnStarted { turn_id: String },
    /// 回合完成。
    TurnCompleted { turn_id: String },
    /// 原生审批或扩展交互弹窗请求。
    InteractionRequested { request_id: String, summary: String },
    /// 外部终端续聊触发的原生状态更新。
    NativeSessionExternalUpdated { native_ref: String },
    /// 写后复核发现原生历史父链并发分叉，必须向用户显式告警。
    NativeHistoryDiverged { native_ref: String, detail: String },
}

/// 第 3 环开放扩展保真透传事件（默认归属瞬时流轨道，绝不写入 `node.db`，审查 #6 补齐）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionEvent {
    /// 扩展命名空间（例如 `codex`、`pi`、`plugin.acme`）。
    pub namespace: String,
    /// 原生事件类型（例如 `turn/plan/updated`、`setWidget`、`compaction_end`）。
    pub event_type: String,
    /// 面向 UI 与日志的简明摘要。
    pub summary: String,
    /// 原始 JSON 负载文本。
    pub payload_json: String,
    /// 面向前端的轻量展示提示（例如 `plan_card`、`status_badge`、`widget`）。
    pub display_hint: Option<String>,
}

/// 类型级双轨事件联合体：在编译期固化“零正文/零 delta 落盘”的边界纪律。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginSessionEvent {
    /// 瞬时流轨道（仅入内存有界环形缓冲）。
    EphemeralStream(EphemeralStreamEvent),
    /// 控制面轨道（入最小控制元数据事务与控制面事件流）。
    ControlState(ControlStateEvent),
    /// 第 3 环开放扩展事件轨道（默认按瞬时流处理，严禁写入 `node.db`）。
    Extension(ExtensionEvent),
}

/// 统一插件错误分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    /// 驱动能力声明违反安全自洽不变式。
    InvalidCapability(String),
    /// 试图对 `clearable == false` 字段下发 `Clear` 补丁。
    DisallowedClearPatch { field_key: String },
    /// 线协议帧格式非法或超出长度限制。
    InvalidFrame(String),
    /// 插件不支持该操作。
    Unsupported(String),
    /// 运行期诊断错误。
    Runtime(String),
}

/// 统一 Harness 插件基础 SPI Trait（内置官方插件与外部子进程桥接均实现同一契约）。
pub trait HarnessPlugin: Send + Sync {
    fn direct(&self) -> Option<&dyn direct::DirectDriver> {
        None
    }

    /// 返回插件清单。
    fn manifest(&self) -> &PluginManifest;

    /// 在给定授权工作区上下文下探测插件真实能力与安全姿态。
    fn probe(
        &self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<DriverCapabilities, PluginError>;

    /// 列举给定工作区内的原生会话摘要。
    fn list_native_sessions(
        &self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError>;

    /// 将 Auriga 统一 Skill 名称翻译为目标 Harness 原生方言。
    fn translate_skill_intent(&self, skill_name: &str) -> String;
}

/// 严格按字节 LF (`0x0A`) 切分的线协议帧解码器，彻底规避通用行读取器误切 `U+2028`/`U+2029`。
///
/// 安全与边界保证（F2 修复）：
/// 1. 未闭合超长帧触发后进入 `discarding_oversized` 状态，持续丢弃直至下一个 `0x0A`，防止超长尾段走私成合法新帧；
/// 2. 先剥离尾部 `\r` 再检查有效载荷上限，不误杀 Windows 最大长度 CRLF 帧；
/// 3. 按逐帧结果输出（`next_frame` / `push_bytes` 返回 `Vec<Result<...>>`），同块后帧出错绝不丢失前置合法帧；
/// 4. 严格执行 UTF-8 校验，与 Node 侧 `TextDecoder('utf-8', { fatal: true })` 行为完全一致。
pub mod framing {
    use super::PluginError;

    /// 默认单帧上限（4 MiB），防止恶意或失控输出引发 OOM。
    pub const DEFAULT_MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

    /// 增量式严格 LF 切帧器。
    #[derive(Debug)]
    pub struct LfFrameDecoder {
        max_frame_bytes: usize,
        buffer: Vec<u8>,
        discarding_oversized: bool,
    }

    impl LfFrameDecoder {
        /// 按指定单帧最大有效载荷字节上限创建切帧器。
        pub fn new(max_frame_bytes: usize) -> Self {
            Self {
                max_frame_bytes,
                buffer: Vec::new(),
                discarding_oversized: false,
            }
        }

        /// 写入增量字节流并返回本批可产出的全部逐帧解码结果（保留同块前置合法帧，超长尾段绝不走私）。
        pub fn push_bytes(&mut self, chunk: &[u8]) -> Vec<Result<String, PluginError>> {
            self.push(chunk);
            let mut results = Vec::new();
            while let Some(item) = self.next_frame() {
                results.push(item);
            }
            results
        }

        /// 向解码器追加原始字节块。
        pub fn push(&mut self, chunk: &[u8]) {
            self.buffer.extend_from_slice(chunk);
        }

        /// 逐帧消费缓冲区中的下一条完整帧或当前超限错误；若尚无完整帧且未超限则返回 `None`。
        pub fn next_frame(&mut self) -> Option<Result<String, PluginError>> {
            loop {
                if self.discarding_oversized {
                    if let Some(pos) = self.buffer.iter().position(|&b| b == b'\n') {
                        self.buffer.drain(..=pos);
                        self.discarding_oversized = false;
                        continue;
                    }
                    self.buffer.clear();
                    return None;
                }

                if let Some(pos) = self.buffer.iter().position(|&b| b == b'\n') {
                    let mut raw_frame: Vec<u8> = self.buffer.drain(..=pos).collect();
                    raw_frame.pop(); // 去除 LF
                    if raw_frame.last() == Some(&b'\r') {
                        raw_frame.pop(); // 先剥离 CRLF 的 CR，再核对有效载荷长度上限
                    }
                    if raw_frame.len() > self.max_frame_bytes {
                        return Some(Err(PluginError::InvalidFrame(format!(
                            "frame length {} exceeds max {}",
                            raw_frame.len(),
                            self.max_frame_bytes
                        ))));
                    }
                    return Some(String::from_utf8(raw_frame).map_err(|err| {
                        PluginError::InvalidFrame(format!("invalid utf-8: {err}"))
                    }));
                }

                // 尚无 LF：若恰好超出 1 字节且末字节为 '\r'，允许等待紧随的 '\n' 组成合法最大 CRLF 帧（防 usize::MAX 溢出）
                let waiting_for_lf_after_cr = self
                    .max_frame_bytes
                    .checked_add(1)
                    .is_some_and(|limit| self.buffer.len() == limit)
                    && self.buffer.last() == Some(&b'\r');
                if self.buffer.len() > self.max_frame_bytes && !waiting_for_lf_after_cr {
                    let pending = self.buffer.len();
                    self.buffer.clear();
                    self.discarding_oversized = true;
                    return Some(Err(PluginError::InvalidFrame(format!(
                        "unterminated frame length {pending} exceeds max {}",
                        self.max_frame_bytes
                    ))));
                }

                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::framing::LfFrameDecoder;
    use super::*;

    #[test]
    fn driver_id_validates_segments_and_namespaces() {
        let codex = DriverId::parse("builtin.codex").expect("合法内置驱动标识");
        let ext = DriverId::parse("plugin.acme.agent-1").expect("合法外部插件标识");
        assert!(codex.is_builtin());
        assert!(!codex.is_external_plugin());
        assert!(ext.is_external_plugin());
        assert!(!ext.is_builtin());

        // F6 回归：阻断空名称段与缺失命名空间的残缺标识
        assert_eq!(
            DriverId::parse(""),
            Err(SpiValidationError::EmptyIdentifier)
        );
        assert_eq!(
            DriverId::parse("builtin."),
            Err(SpiValidationError::EmptySegment)
        );
        assert_eq!(
            DriverId::parse("plugin."),
            Err(SpiValidationError::EmptySegment)
        );
        assert_eq!(
            DriverId::parse("plugin..agent"),
            Err(SpiValidationError::EmptySegment)
        );
        assert_eq!(
            DriverId::parse(".builtin.codex"),
            Err(SpiValidationError::EmptySegment)
        );
        assert_eq!(
            DriverId::parse("Plugin.Bad"),
            Err(SpiValidationError::InvalidCharacter('P'))
        );
        assert_eq!(
            DriverId::parse("plugin/escape"),
            Err(SpiValidationError::InvalidCharacter('/'))
        );

        let missing_ns = DriverId::parse("plugin.nonamespace").expect("语法合法但缺命名空间");
        assert!(!missing_ns.is_external_plugin());
    }

    #[test]
    fn lf_frame_decoder_handles_unicode_crlf_limit_chunk_smuggling_and_batch_preservation() {
        // 1. 保留 U+2028/U+2029 且按精确 CRLF 载荷长度放行最大长度帧
        let mut decoder = LfFrameDecoder::new(8);
        assert_eq!(
            decoder.push_bytes(b"12345678\r\n"),
            vec![Ok("12345678".to_string())]
        );
        // 跨块拆分最大长度 CRLF：第一块以 '\r' 结尾，第二块补 '\n'
        assert!(decoder.push_bytes(b"12345678\r").is_empty());
        assert_eq!(decoder.push_bytes(b"\n"), vec![Ok("12345678".to_string())]);

        let mut unicode_decoder = LfFrameDecoder::new(1024);
        let payload = "{\"text\":\"a\u{2028}b\u{2029}c\"}\n{\"ok\":true}\r\n";
        assert_eq!(
            unicode_decoder.push_bytes(payload.as_bytes()),
            vec![
                Ok("{\"text\":\"a\u{2028}b\u{2029}c\"}".to_string()),
                Ok("{\"ok\":true}".to_string()),
            ]
        );

        // 2. F2 回归：未闭合超长帧进入丢弃态直至下一个 LF，严禁将尾段走私为新帧
        let mut smuggle_decoder = LfFrameDecoder::new(8);
        let r1 = smuggle_decoder.push_bytes(b"123456789");
        assert_eq!(r1.len(), 1);
        assert!(matches!(r1[0], Err(PluginError::InvalidFrame(_))));
        let r2 = smuggle_decoder.push_bytes(b"{\"ok\":1}\n{\"r\":2}\n");
        assert_eq!(r2, vec![Ok("{\"r\":2}".to_string())]);

        // 3. F2 回归：同块含 [合法 A, 超长 B, 合法 C] 与 [合法 A, 非法 UTF-8 B, 合法 C]，前置与后置合法帧均不丢失
        let mut oversized_batch_decoder = LfFrameDecoder::new(8);
        let ob = oversized_batch_decoder.push_bytes(b"{\"a\":1}\n123456789\n{\"b\":2}\n");
        assert_eq!(ob.len(), 3);
        assert_eq!(ob[0], Ok("{\"a\":1}".to_string()));
        assert!(matches!(ob[1], Err(PluginError::InvalidFrame(_))));
        assert_eq!(ob[2], Ok("{\"b\":2}".to_string()));

        let mut batch_decoder = LfFrameDecoder::new(64);
        let mut mixed = Vec::new();
        mixed.extend_from_slice(b"{\"a\":1}\n");
        mixed.extend_from_slice(&[0xff, 0xfe, b'\n']);
        mixed.extend_from_slice(b"{\"c\":3}\n");
        let results = batch_decoder.push_bytes(&mixed);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0], Ok("{\"a\":1}".to_string()));
        assert!(matches!(results[1], Err(PluginError::InvalidFrame(_))));
        assert_eq!(results[2], Ok("{\"c\":3}".to_string()));

        // 4. R2-F3 回归：max_frame_bytes == usize::MAX 无整数溢出 Panic，且原样保留 UTF-8 BOM
        let mut max_limit_decoder = LfFrameDecoder::new(usize::MAX);
        assert!(max_limit_decoder.push_bytes(b"{\"ok\":1}").is_empty());
        assert_eq!(
            max_limit_decoder.push_bytes(b"\n"),
            vec![Ok("{\"ok\":1}".to_string())]
        );

        let mut bom_decoder = LfFrameDecoder::new(64);
        let bom_frame = [0xef, 0xbb, 0xbf, b'{', b'}', b'\n'];
        assert_eq!(
            bom_decoder.push_bytes(&bom_frame),
            vec![Ok("\u{feff}{}".to_string())]
        );
    }
}
