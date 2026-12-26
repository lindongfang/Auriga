//! `codex app-server`（`stdio` v2 Thread/Turn 协议）省略 `"jsonrpc"` 头的 JSONL 编解码与防御性载荷模型。
//!
//! 为防止 `serde` `#[serde(flatten)]` 内部缓冲破坏 `Box<RawValue>` 的原始字面量解析
//! （并避免普通 `serde_json::Value` 将超 `2^53` 大整数舍入为浮点），本模块带未知扩展字段的
//! 结构体全部采用显式 `Visitor::visit_map` 与 `SerializeMap` 实现，并在联合枚举上提供
//! 未知变体兜底以容忍用户独立升级本机 `codex` CLI 带来的新增字段或实验通知。

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::engines::codex_app_server::error::ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE;
use crate::error::{DriverError, DriverErrorHint};
use crate::transport::framing::MAX_FRAME_BYTES;
use crate::transport::router::{RpcCorrelationId, WireDialect, WireEnvelopeCodec};

/// Codex App Server 单行 JSONL 报文最大允许字节数（`4 MiB`，与 L1 硬上限对齐）。
pub const MAX_CODEX_LINE_BYTES: usize = MAX_FRAME_BYTES;
/// JSON-RPC 标准方法不存在错误码。
pub const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
/// 发送给 `codex app-server` 的客户端标识名。
pub const CODEX_APP_SERVER_PROTOCOL_CLIENT_NAME: &str = "auriga";

/// 克隆包含 `Box<RawValue>` 的扩展字段映射。
#[must_use]
pub fn clone_extra_map(src: &BTreeMap<String, Box<RawValue>>) -> BTreeMap<String, Box<RawValue>> {
    src.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

trait CodexJsonFieldEq {
    fn field_eq(&self, other: &Self) -> bool;
}

impl CodexJsonFieldEq for bool {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for i64 {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for String {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexClientInfo {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexInitializeCapabilities {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexThread {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexTurn {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexTurnStatus {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexTurnError {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexThreadItem {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexSandboxPolicy {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexReasoningEffortOption {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for CodexModelEntry {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for ThreadUnsubscribeStatus {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl CodexJsonFieldEq for Box<RawValue> {
    fn field_eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl<T: CodexJsonFieldEq> CodexJsonFieldEq for Option<T> {
    fn field_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.field_eq(b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl<T: CodexJsonFieldEq> CodexJsonFieldEq for Vec<T> {
    fn field_eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other.iter()).all(|(a, b)| a.field_eq(b))
    }
}

impl CodexJsonFieldEq for BTreeMap<String, Box<RawValue>> {
    fn field_eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .zip(other.iter())
                .all(|((lk, lv), (rk, rv))| lk == rk && lv.get() == rv.get())
    }
}

/// 为 Codex 结构体实现显式 `Visitor::visit_map` + `SerializeMap` 无损 JSON 编解码（严禁 `#[serde(flatten)]`）。
macro_rules! impl_codex_extensible_struct {
    (
        $(#[$struct_meta:meta])*
        pub struct $name:ident {
            required {
                $(
                    $(#[$req_meta:meta])*
                    $req_field:ident : $req_ty:ty = $req_wire:literal ;
                )*
            }
            optional {
                $(
                    $(#[$opt_meta:meta])*
                    $opt_field:ident : Option<$opt_ty:ty> = $opt_wire:literal ;
                )*
            }
        }
    ) => {
        $(#[$struct_meta])*
        pub struct $name {
            $(
                $(#[$req_meta])*
                pub $req_field: $req_ty,
            )*
            $(
                $(#[$opt_meta])*
                pub $opt_field: Option<$opt_ty>,
            )*
            /// 未知扩展字段原样透传映射（保留原始 JSON 字面量与超 53 位大整数词法）。
            pub extra: BTreeMap<String, Box<RawValue>>,
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name))
                    .field("extra_count", &self.extra.len())
                    .finish_non_exhaustive()
            }
        }

        impl Clone for $name {
            fn clone(&self) -> Self {
                Self {
                    $($req_field: self.$req_field.clone(),)*
                    $($opt_field: self.$opt_field.clone(),)*
                    extra: clone_extra_map(&self.extra),
                }
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                true
                    $(&& CodexJsonFieldEq::field_eq(&self.$req_field, &other.$req_field))*
                    $(&& CodexJsonFieldEq::field_eq(&self.$opt_field, &other.$opt_field))*
                    && CodexJsonFieldEq::field_eq(&self.extra, &other.extra)
            }
        }

        impl Eq for $name {}

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let mut map = serializer.serialize_map(None)?;
                $(
                    map.serialize_entry($req_wire, &self.$req_field)?;
                )*
                $(
                    if let Some(val) = &self.$opt_field {
                        map.serialize_entry($opt_wire, val)?;
                    }
                )*
                for (k, v) in &self.extra {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct StructVisitor;

                impl<'de> Visitor<'de> for StructVisitor {
                    type Value = $name;

                    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                        formatter.write_str(concat!("JSON object for ", stringify!($name)))
                    }

                    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                        $(let mut $req_field: Option<$req_ty> = None;)*
                        $(let mut $opt_field: Option<$opt_ty> = None;)*
                        let mut extra = BTreeMap::new();

                        while let Some(key) = map.next_key::<String>()? {
                            match key.as_str() {
                                $(
                                    $req_wire => {
                                        $req_field = Some(map.next_value()?);
                                    }
                                )*
                                $(
                                    $opt_wire => {
                                        $opt_field = map.next_value()?;
                                    }
                                )*
                                _ => {
                                    let raw: Box<RawValue> = map.next_value()?;
                                    extra.insert(key, raw);
                                }
                            }
                        }

                        Ok($name {
                            $(
                                $req_field: $req_field.ok_or_else(|| de::Error::missing_field($req_wire))?,
                            )*
                            $($opt_field,)*
                            extra,
                        })
                    }
                }

                deserializer.deserialize_map(StructVisitor)
            }
        }
    };
}

/// JSON-RPC 请求标识（兼容整数与字符串）。
#[derive(Clone, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CodexRequestId {
    /// 非负整数标识。
    Number(u64),
    /// 负整数标识。
    NegativeNumber(i64),
    /// 字符串标识。
    String(String),
}

impl fmt::Debug for CodexRequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Number(_) => "Number",
            Self::NegativeNumber(_) => "NegativeNumber",
            Self::String(_) => "String",
        })
    }
}

impl From<&CodexRequestId> for RpcCorrelationId {
    fn from(id: &CodexRequestId) -> Self {
        match id {
            CodexRequestId::Number(v) => Self::U64(*v),
            CodexRequestId::NegativeNumber(v) => Self::I64(*v),
            CodexRequestId::String(s) => Self::Str(Box::from(s.as_str())),
        }
    }
}

/// 客户端标识元数据（`initialize.params.clientInfo`）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexClientInfo {
    /// 客户端名称。
    pub name: String,
    /// 可选展示标题。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 客户端版本。
    pub version: String,
}

impl fmt::Debug for CodexClientInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexClientInfo").finish_non_exhaustive()
    }
}

/// 客户端初始化能力声明（`initialize.params.capabilities`）。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexInitializeCapabilities {
    /// 是否开启实验 API。
    pub experimental_api: bool,
    /// 可选屏蔽的通知方法集合。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opt_out_notification_methods: Option<Vec<String>>,
}

impl fmt::Debug for CodexInitializeCapabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexInitializeCapabilities")
            .field("experimental_api", &self.experimental_api)
            .field(
                "opt_out_count",
                &self
                    .opt_out_notification_methods
                    .as_ref()
                    .map_or(0, Vec::len),
            )
            .finish_non_exhaustive()
    }
}

impl_codex_extensible_struct! {
    /// `initialize` 请求参数。
    pub struct CodexInitializeParams {
        required {
            client_info: CodexClientInfo = "clientInfo";
        }
        optional {
            capabilities: Option<CodexInitializeCapabilities> = "capabilities";
        }
    }
}

impl_codex_extensible_struct! {
    /// `initialize` 成功响应（全部字段设为可选并保留 `extra`，兼容简化 Mock 与未来版本）。
    #[derive(Default)]
    pub struct CodexInitializeResult {
        required {}
        optional {
            user_agent: Option<String> = "userAgent";
            codex_home: Option<String> = "codexHome";
            platform_family: Option<String> = "platformFamily";
            platform_os: Option<String> = "platformOs";
        }
    }
}

/// `turn/start` 受控沙箱策略线格式（与实机 `codex app-server` v2 `SandboxPolicy` tagged union 对齐）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CodexSandboxPolicy {
    /// 只读沙箱，禁止修改工作区或执行写命令。
    ReadOnly,
    /// 受控工作区写入，仅允许修改工作区并在越界或敏感动作时走审批。
    WorkspaceWrite,
    /// 完全访问模式（高危，免确认执行）。
    DangerFullAccess,
}

impl_codex_extensible_struct! {
    /// `thread/start` 请求参数。
    #[derive(Default)]
    pub struct ThreadStartParams {
        required {}
        optional {
            cwd: Option<String> = "cwd";
            model: Option<String> = "model";
            approval_policy: Option<String> = "approvalPolicy";
            sandbox: Option<String> = "sandbox";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/start` 成功响应。
    pub struct ThreadStartResult {
        required {
            thread: CodexThread = "thread";
        }
        optional {
            model: Option<String> = "model";
            model_provider: Option<String> = "modelProvider";
            cwd: Option<String> = "cwd";
            approval_policy: Option<Box<RawValue>> = "approvalPolicy";
            sandbox: Option<Box<RawValue>> = "sandbox";
            reasoning_effort: Option<String> = "reasoningEffort";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/resume` 请求参数。
    pub struct ThreadResumeParams {
        required {
            thread_id: String = "threadId";
        }
        optional {
            cwd: Option<String> = "cwd";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/resume` 成功响应。
    pub struct ThreadResumeResult {
        required {
            thread: CodexThread = "thread";
        }
        optional {
            model: Option<String> = "model";
            model_provider: Option<String> = "modelProvider";
            cwd: Option<String> = "cwd";
            approval_policy: Option<Box<RawValue>> = "approvalPolicy";
            sandbox: Option<Box<RawValue>> = "sandbox";
            reasoning_effort: Option<String> = "reasoningEffort";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/list` 请求参数。
    #[derive(Default)]
    pub struct ThreadListParams {
        required {}
        optional {
            cwd: Option<String> = "cwd";
            cursor: Option<String> = "cursor";
            archived: Option<bool> = "archived";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/list` 成功响应。
    pub struct ThreadListResult {
        required {
            data: Vec<CodexThread> = "data";
        }
        optional {
            next_cursor: Option<String> = "nextCursor";
            backwards_cursor: Option<String> = "backwardsCursor";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/read` 请求参数。
    pub struct ThreadReadParams {
        required {
            thread_id: String = "threadId";
        }
        optional {
            include_turns: Option<bool> = "includeTurns";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/read` 成功响应。
    pub struct ThreadReadResult {
        required {
            thread: CodexThread = "thread";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `thread/archive` 请求参数。
    pub struct ThreadArchiveParams {
        required {
            thread_id: String = "threadId";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `thread/delete` 请求参数。
    pub struct ThreadDeleteParams {
        required {
            thread_id: String = "threadId";
        }
        optional {}
    }
}

/// `thread/unsubscribe` 原生线程卸载状态枚举（带未知变体前向兼容兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadUnsubscribeStatus {
    /// 已成功取消订阅（最后订阅者离开后将触发服务端卸载与单写者锁释放）。
    Unsubscribed,
    /// 当前连接原本未订阅目标线程。
    NotSubscribed,
    /// 目标线程当前未在服务端内存中加载。
    NotLoaded,
    /// 未来新增未知卸载状态安全兜底。
    #[default]
    #[serde(other)]
    Unknown,
}

impl_codex_extensible_struct! {
    /// `thread/unsubscribe` 原生线程卸载请求参数。
    pub struct ThreadUnsubscribeParams {
        required {
            /// 目标原生线程 ID。
            thread_id: String = "threadId";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `thread/unsubscribe` 成功响应。
    pub struct ThreadUnsubscribeResult {
        required {
            /// 卸载执行结果状态。
            status: ThreadUnsubscribeStatus = "status";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `turn/start` 请求参数。
    pub struct TurnStartParams {
        required {
            thread_id: String = "threadId";
            input: Vec<Box<RawValue>> = "input";
        }
        optional {
            cwd: Option<String> = "cwd";
            effort: Option<String> = "effort";
            model: Option<String> = "model";
            approval_policy: Option<String> = "approvalPolicy";
            sandbox_policy: Option<CodexSandboxPolicy> = "sandboxPolicy";
        }
    }
}

impl_codex_extensible_struct! {
    /// `model/list` 请求参数。
    #[derive(Default)]
    pub struct ModelListParams {
        required {}
        optional {
            cursor: Option<String> = "cursor";
            include_hidden: Option<bool> = "includeHidden";
            limit: Option<u32> = "limit";
            model_provider: Option<String> = "modelProvider";
        }
    }
}

impl CodexJsonFieldEq for u32 {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl_codex_extensible_struct! {
    /// `model/list` 中单个模型的推理强度选项。
    #[derive(Default)]
    pub struct CodexReasoningEffortOption {
        required {}
        optional {
            reasoning_effort: Option<String> = "reasoningEffort";
            description: Option<String> = "description";
        }
    }
}

impl_codex_extensible_struct! {
    /// `model/list` 返回的单个模型描述条目（双向兼容 `model` / `id` 且容错未知字段）。
    #[derive(Default)]
    pub struct CodexModelEntry {
        required {}
        optional {
            id: Option<String> = "id";
            model: Option<String> = "model";
            display_name: Option<String> = "displayName";
            description: Option<String> = "description";
            hidden: Option<bool> = "hidden";
            is_default: Option<bool> = "isDefault";
            default_reasoning_effort: Option<String> = "defaultReasoningEffort";
            supported_reasoning_efforts: Option<Vec<CodexReasoningEffortOption>> = "supportedReasoningEfforts";
        }
    }
}

impl CodexModelEntry {
    /// 提取规范模型标识（优先 `model`，缺失或空白时回退 `id`）。
    #[must_use]
    pub fn canonical_model_id(&self) -> Option<&str> {
        self.model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| self.id.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    }
}

impl_codex_extensible_struct! {
    /// `model/list` 分页响应结果。
    #[derive(Default)]
    pub struct ModelListResult {
        required {
            data: Vec<CodexModelEntry> = "data";
        }
        optional {
            next_cursor: Option<String> = "nextCursor";
        }
    }
}

impl_codex_extensible_struct! {
    /// `turn/start` 成功响应。
    pub struct TurnStartResult {
        required {
            turn: CodexTurn = "turn";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `turn/interrupt` 请求参数。
    pub struct TurnInterruptParams {
        required {
            thread_id: String = "threadId";
            turn_id: String = "turnId";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `turn/steer` 活跃回合实时插话纠偏请求参数。
    pub struct TurnSteerParams {
        required {
            thread_id: String = "threadId";
            expected_turn_id: String = "expectedTurnId";
            input: Vec<Box<RawValue>> = "input";
        }
        optional {
            client_user_message_id: Option<String> = "clientUserMessageId";
        }
    }
}

impl_codex_extensible_struct! {
    /// `turn/steer` 成功响应。
    pub struct TurnSteerResult {
        required {
            turn_id: String = "turnId";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `thread/fork` 原生线程分支派生请求参数。
    pub struct ThreadForkParams {
        required {
            thread_id: String = "threadId";
        }
        optional {
            cwd: Option<String> = "cwd";
        }
    }
}

impl_codex_extensible_struct! {
    /// `thread/fork` 成功响应。
    pub struct ThreadForkResult {
        required {
            thread: CodexThread = "thread";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `thread/revert` 历史回退请求参数（严格不修改本地工作区文件）。
    pub struct ThreadRevertParams {
        required {
            thread_id: String = "threadId";
            before_turn_id: String = "beforeTurnId";
        }
        optional {}
    }
}

impl_codex_extensible_struct! {
    /// `thread/revert` 成功响应。
    pub struct ThreadRevertResult {
        required {
            thread: CodexThread = "thread";
        }
        optional {
            turns_backwards_cursor: Option<String> = "turnsBackwardsCursor";
            items_backwards_cursor: Option<String> = "itemsBackwardsCursor";
        }
    }
}

/// `review/start` 代码审查目标。调试输出仅区分目标类型。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CodexReviewTarget {
    /// 审查工作区未提交更改。
    UncommittedChanges,
    /// 审查当前分支相对基准分支的改动。
    BaseBranch {
        /// 基准分支名称。
        branch: String,
    },
    /// 审查指定提交引入的改动。
    Commit {
        /// 提交哈希。
        sha: String,
        /// 可选展示标题。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// 自定义审查提示指令。
    Custom {
        /// 自定义提示指令。
        instructions: String,
    },
}

impl fmt::Debug for CodexReviewTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UncommittedChanges => write!(f, "UncommittedChanges"),
            Self::BaseBranch { .. } => f.write_str("BaseBranch"),
            Self::Commit { .. } => f.write_str("Commit"),
            Self::Custom { .. } => f
                .debug_struct("Custom")
                .field("instructions", &"[REDACTED]")
                .finish(),
        }
    }
}

impl CodexJsonFieldEq for CodexReviewTarget {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl_codex_extensible_struct! {
    /// `review/start` 启动原生内联审查回合请求参数。
    pub struct ReviewStartParams {
        required {
            thread_id: String = "threadId";
            target: CodexReviewTarget = "target";
        }
        optional {
            delivery: Option<String> = "delivery";
        }
    }
}

impl_codex_extensible_struct! {
    /// `review/start` 成功响应。
    pub struct ReviewStartResult {
        required {
            review_thread_id: String = "reviewThreadId";
            turn: CodexTurn = "turn";
        }
        optional {}
    }
}

/// `item/fileChange/patchUpdated` 中的单文件变更类型（带 `Unknown` 前向兼容兜底）。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CodexPatchChangeKind {
    /// 新增文件。
    Add,
    /// 删除文件。
    Delete,
    /// 修改文件（可能伴随重命名/搬移 `move_path`，Codex Schema 固定使用 `snake_case`）。
    Update {
        /// 可选目标路径。
        #[serde(default)]
        move_path: Option<String>,
    },
    /// 未知变体兜底。
    #[default]
    #[serde(other)]
    Unknown,
}

impl fmt::Debug for CodexPatchChangeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Add => write!(f, "Add"),
            Self::Delete => write!(f, "Delete"),
            Self::Update { move_path } => f
                .debug_struct("Update")
                .field("move_path", &move_path.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

/// `item/fileChange/patchUpdated` 单文件补丁更新条目（自定义 `Debug` 隐匿路径与 Diff 原文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexFilePatchChange {
    /// 文件路径。
    pub path: String,
    /// 变更类型与可选搬移目标。
    pub kind: CodexPatchChangeKind,
    /// 完整补丁 Diff 正文。
    pub diff: String,
}

impl fmt::Debug for CodexFilePatchChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexFilePatchChange")
            .field("path", &"[REDACTED]")
            .field("kind", &self.kind)
            .field("diff_bytes", &self.diff.len())
            .finish()
    }
}

fn de_i64_clamped_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let raw = i64::deserialize(deserializer)?;
    Ok(u64::try_from(raw.max(0)).unwrap_or(0))
}

fn de_opt_i64_clamped_u64<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    let raw = Option::<i64>::deserialize(deserializer)?;
    Ok(raw.map(|v| u64::try_from(v.max(0)).unwrap_or(0)))
}

/// Codex Token 用量分项明细（带负值安全钳位与可选 `cacheWriteInputTokens` 兼容）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTokenUsageBreakdown {
    /// 总输入 Token 数。
    #[serde(deserialize_with = "de_i64_clamped_u64")]
    pub input_tokens: u64,
    /// Prompt Cache 命中 Token 数。
    #[serde(deserialize_with = "de_i64_clamped_u64")]
    pub cached_input_tokens: u64,
    /// Prompt Cache 写入 Token 数（Codex 线上通知允许省略，默认 `0`）。
    #[serde(default, deserialize_with = "de_i64_clamped_u64")]
    pub cache_write_input_tokens: u64,
    /// 输出 Token 数。
    #[serde(deserialize_with = "de_i64_clamped_u64")]
    pub output_tokens: u64,
    /// 推理输出 Token 数。
    #[serde(deserialize_with = "de_i64_clamped_u64")]
    pub reasoning_output_tokens: u64,
    /// 合计总 Token 数。
    #[serde(deserialize_with = "de_i64_clamped_u64")]
    pub total_tokens: u64,
}

/// Codex `thread/tokenUsage/updated` 载荷。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexThreadTokenUsage {
    /// 本轮最新增量用量。
    pub last: CodexTokenUsageBreakdown,
    /// 当前原生线程累计用量。
    pub total: CodexTokenUsageBreakdown,
    /// 模型上下文窗口容量（可选）。
    #[serde(default, deserialize_with = "de_opt_i64_clamped_u64")]
    pub model_context_window: Option<u64>,
}

impl_codex_extensible_struct! {
    /// Codex `Thread` 结构（`updatedAt` 为 Unix 秒整数）。
    pub struct CodexThread {
        required {
            id: String = "id";
        }
        optional {
            cwd: Option<String> = "cwd";
            name: Option<String> = "name";
            preview: Option<String> = "preview";
            updated_at: Option<i64> = "updatedAt";
            created_at: Option<i64> = "createdAt";
            parent_thread_id: Option<String> = "parentThreadId";
            turns: Option<Vec<CodexTurn>> = "turns";
        }
    }
}

/// Codex 回合状态枚举（带未知变体兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CodexTurnStatus {
    /// 正常完成。
    Completed,
    /// 已中断（如 `turn/interrupt` 或审批 `cancel`）。
    Interrupted,
    /// 回合失败。
    Failed,
    /// 执行中。
    InProgress,
    /// 未来新增未知回合状态。
    #[default]
    #[serde(other)]
    Unknown,
}

impl_codex_extensible_struct! {
    /// Codex 回合失败错误对象。
    #[derive(Default)]
    pub struct CodexTurnError {
        required {}
        optional {
            message: Option<String> = "message";
            additional_details: Option<String> = "additionalDetails";
            codex_error_info: Option<Box<RawValue>> = "codexErrorInfo";
        }
    }
}

impl_codex_extensible_struct! {
    /// Codex `Turn` 结构。
    pub struct CodexTurn {
        required {
            id: String = "id";
            status: CodexTurnStatus = "status";
        }
        optional {
            items: Option<Vec<CodexThreadItem>> = "items";
            error: Option<CodexTurnError> = "error";
            started_at: Option<i64> = "startedAt";
            completed_at: Option<i64> = "completedAt";
        }
    }
}

/// `fileChange` 条目中的单文件变更描述。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexFileUpdateChange {
    /// 变更文件路径（仅在内部投影使用，严禁写入脱敏日志或公开错误）。
    #[serde(default)]
    pub path: String,
    /// 补丁或变更摘要（可选）。
    #[serde(default)]
    pub diff: Option<String>,
}

impl fmt::Debug for CodexFileUpdateChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexFileUpdateChange")
            .field("has_diff", &self.diff.is_some())
            .finish_non_exhaustive()
    }
}

/// `collabAgentToolCall` 动作枚举（带未知变体兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollabAgentTool {
    /// 派生新子智能体。
    SpawnAgent,
    /// 向子智能体追加输入。
    SendInput,
    /// 恢复子智能体。
    ResumeAgent,
    /// 等待子智能体。
    Wait,
    /// 关闭子智能体。
    CloseAgent,
    /// 发送消息。
    SendMessage,
    /// 后续任务。
    FollowupTask,
    /// 中断子智能体。
    InterruptAgent,
    /// 列举子智能体。
    ListAgents,
    /// 未来未知协同动作。
    #[default]
    #[serde(other)]
    Unknown,
}

/// `collabAgentToolCall` 调用状态（带未知变体兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollabAgentToolCallStatus {
    /// 进行中。
    InProgress,
    /// 已完成。
    Completed,
    /// 失败。
    Failed,
    /// 未来未知状态。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 目标子智能体实时状态枚举（带未知变体兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollabAgentStatus {
    /// 初始化中。
    PendingInit,
    /// 运行中。
    Running,
    /// 已中断。
    Interrupted,
    /// 已完成。
    Completed,
    /// 异常出错。
    Errored,
    /// 已关闭。
    Shutdown,
    /// 未找到。
    NotFound,
    /// 未来未知状态。
    #[default]
    #[serde(other)]
    Unknown,
}

/// 目标子智能体状态记录。
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabAgentState {
    /// 当前状态。
    #[serde(default)]
    pub status: CollabAgentStatus,
    /// 可选状态消息。
    #[serde(default)]
    pub message: Option<String>,
}

impl fmt::Debug for CollabAgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CollabAgentState")
            .field("status", &self.status)
            .field("has_message", &self.message.is_some())
            .finish_non_exhaustive()
    }
}

/// 防御性 `ThreadItem` 联合枚举（通过先提取 `"type"` 标签再容错解析，确保未知条目类型永不断连）。
#[derive(Clone)]
pub enum CodexThreadItem {
    /// 用户消息条目。
    UserMessage {
        /// 条目 ID。
        id: String,
        /// 原始输入块。
        content: Vec<Box<RawValue>>,
    },
    /// 助手消息正文条目。
    AgentMessage {
        /// 条目 ID。
        id: String,
        /// 正文文本。
        text: String,
    },
    /// 计划条目。
    Plan {
        /// 条目 ID。
        id: String,
        /// 计划文本。
        text: String,
    },
    /// 推理思考条目。
    Reasoning {
        /// 条目 ID。
        id: String,
        /// 推理摘要片段。
        summary: Vec<String>,
        /// 推理原文片段。
        content: Vec<String>,
    },
    /// 命令执行条目。
    CommandExecution {
        /// 条目 ID。
        id: String,
        /// 脱敏摘要标签源（不原样写入公开日志）。
        command: Option<String>,
        /// 执行状态。
        status: Option<String>,
        /// 聚合输出。
        aggregated_output: Option<String>,
        /// 退出码。
        exit_code: Option<i64>,
    },
    /// 文件变更条目。
    FileChange {
        /// 条目 ID。
        id: String,
        /// 执行状态。
        status: Option<String>,
        /// 变更清单。
        changes: Vec<CodexFileUpdateChange>,
    },
    /// MCP 工具调用条目。
    McpToolCall {
        /// 条目 ID。
        id: String,
        /// MCP 服务名。
        server: Option<String>,
        /// 工具名。
        tool: Option<String>,
        /// 执行状态。
        status: Option<String>,
    },
    /// 动态工具调用条目。
    DynamicToolCall {
        /// 条目 ID。
        id: String,
        /// 工具名。
        tool: Option<String>,
        /// 执行状态。
        status: Option<String>,
    },
    /// 网络检索条目。
    WebSearch {
        /// 条目 ID。
        id: String,
        /// 检索语句。
        query: Option<String>,
    },
    /// 原生多智能体协同委派条目。
    CollabAgentToolCall {
        /// 条目 ID。
        id: String,
        /// 协同动作。
        tool: CollabAgentTool,
        /// 动作状态。
        status: CollabAgentToolCallStatus,
        /// 发起委派的父线程 ID。
        sender_thread_id: String,
        /// 接收委派的子线程 ID 集合。
        receiver_thread_ids: Vec<String>,
        /// 可选任务摘要提示词。
        prompt: Option<String>,
        /// 各子线程当前状态表。
        agents_states: BTreeMap<String, CollabAgentState>,
    },
    /// 未来新增未知 `ThreadItem` 变体安全兜底。
    Unknown {
        /// 可选条目 ID。
        id: Option<String>,
        /// 原始类型标签。
        item_type: String,
    },
}

impl fmt::Debug for CodexThreadItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UserMessage { .. } => "UserMessage",
            Self::AgentMessage { .. } => "AgentMessage",
            Self::Plan { .. } => "Plan",
            Self::Reasoning { .. } => "Reasoning",
            Self::CommandExecution { .. } => "CommandExecution",
            Self::FileChange { .. } => "FileChange",
            Self::McpToolCall { .. } => "McpToolCall",
            Self::DynamicToolCall { .. } => "DynamicToolCall",
            Self::WebSearch { .. } => "WebSearch",
            Self::CollabAgentToolCall { .. } => "CollabAgentToolCall",
            Self::Unknown { .. } => "Unknown",
        })
    }
}

impl CodexThreadItem {
    /// 提取条目唯一 ID（未知变体若携带 `id` 亦保留）。
    #[must_use]
    pub fn item_id(&self) -> Option<&str> {
        match self {
            Self::UserMessage { id, .. }
            | Self::AgentMessage { id, .. }
            | Self::Plan { id, .. }
            | Self::Reasoning { id, .. }
            | Self::CommandExecution { id, .. }
            | Self::FileChange { id, .. }
            | Self::McpToolCall { id, .. }
            | Self::DynamicToolCall { id, .. }
            | Self::WebSearch { id, .. }
            | Self::CollabAgentToolCall { id, .. } => Some(id.as_str()),
            Self::Unknown { id, .. } => id.as_deref(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItemTypeProbe {
    #[serde(rename = "type")]
    item_type: String,
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserMessageWire {
    id: String,
    #[serde(default)]
    content: Vec<Box<RawValue>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentMessageWire {
    id: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReasoningWire {
    id: String,
    #[serde(default)]
    summary: Vec<String>,
    #[serde(default)]
    content: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommandExecutionWire {
    id: String,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    aggregated_output: Option<String>,
    #[serde(default)]
    exit_code: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileChangeWire {
    id: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    changes: Vec<CodexFileUpdateChange>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct McpToolCallWire {
    id: String,
    #[serde(default)]
    server: Option<String>,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DynamicToolCallWire {
    id: String,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebSearchWire {
    id: String,
    #[serde(default)]
    query: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollabAgentToolCallWire {
    id: String,
    #[serde(default)]
    tool: CollabAgentTool,
    #[serde(default)]
    status: CollabAgentToolCallStatus,
    sender_thread_id: String,
    #[serde(default)]
    receiver_thread_ids: Vec<String>,
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    agents_states: BTreeMap<String, CollabAgentState>,
}

impl<'de> Deserialize<'de> for CodexThreadItem {
    #[allow(clippy::too_many_lines)]
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let probe: RawItemTypeProbe = serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
        match probe.item_type.as_str() {
            "userMessage" => {
                let w: UserMessageWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::UserMessage {
                    id: w.id,
                    content: w.content,
                })
            }
            "agentMessage" => {
                let w: AgentMessageWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::AgentMessage {
                    id: w.id,
                    text: w.text,
                })
            }
            "plan" => {
                let w: AgentMessageWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::Plan {
                    id: w.id,
                    text: w.text,
                })
            }
            "reasoning" => {
                let w: ReasoningWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::Reasoning {
                    id: w.id,
                    summary: w.summary,
                    content: w.content,
                })
            }
            "commandExecution" => {
                let w: CommandExecutionWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::CommandExecution {
                    id: w.id,
                    command: w.command,
                    status: w.status,
                    aggregated_output: w.aggregated_output,
                    exit_code: w.exit_code,
                })
            }
            "fileChange" => {
                let w: FileChangeWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::FileChange {
                    id: w.id,
                    status: w.status,
                    changes: w.changes,
                })
            }
            "mcpToolCall" => {
                let w: McpToolCallWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::McpToolCall {
                    id: w.id,
                    server: w.server,
                    tool: w.tool,
                    status: w.status,
                })
            }
            "dynamicToolCall" => {
                let w: DynamicToolCallWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::DynamicToolCall {
                    id: w.id,
                    tool: w.tool,
                    status: w.status,
                })
            }
            "webSearch" => {
                let w: WebSearchWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::WebSearch {
                    id: w.id,
                    query: w.query,
                })
            }
            "collabAgentToolCall" => {
                let w: CollabAgentToolCallWire =
                    serde_json::from_str(raw.get()).map_err(de::Error::custom)?;
                Ok(Self::CollabAgentToolCall {
                    id: w.id,
                    tool: w.tool,
                    status: w.status,
                    sender_thread_id: w.sender_thread_id,
                    receiver_thread_ids: w.receiver_thread_ids,
                    prompt: w.prompt,
                    agents_states: w.agents_states,
                })
            }
            _ => Ok(Self::Unknown {
                id: probe.id,
                item_type: probe.item_type,
            }),
        }
    }
}

impl PartialEq for CodexThreadItem {
    #[allow(clippy::too_many_lines)]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::UserMessage {
                    id: li,
                    content: lc,
                },
                Self::UserMessage {
                    id: ri,
                    content: rc,
                },
            ) => li == ri && CodexJsonFieldEq::field_eq(lc, rc),
            (Self::AgentMessage { id: li, text: lt }, Self::AgentMessage { id: ri, text: rt })
            | (Self::Plan { id: li, text: lt }, Self::Plan { id: ri, text: rt }) => {
                li == ri && lt == rt
            }
            (
                Self::Reasoning {
                    id: li,
                    summary: ls,
                    content: lc,
                },
                Self::Reasoning {
                    id: ri,
                    summary: rs,
                    content: rc,
                },
            ) => li == ri && ls == rs && lc == rc,
            (
                Self::CommandExecution {
                    id: li,
                    command: lcmd,
                    status: lst,
                    aggregated_output: lout,
                    exit_code: le,
                },
                Self::CommandExecution {
                    id: ri,
                    command: rcmd,
                    status: rst,
                    aggregated_output: rout,
                    exit_code: re,
                },
            ) => li == ri && lcmd == rcmd && lst == rst && lout == rout && le == re,
            (
                Self::FileChange {
                    id: li,
                    status: lst,
                    changes: lc,
                },
                Self::FileChange {
                    id: ri,
                    status: rst,
                    changes: rc,
                },
            ) => li == ri && lst == rst && lc == rc,
            (
                Self::McpToolCall {
                    id: li,
                    server: ls,
                    tool: lt,
                    status: lst,
                },
                Self::McpToolCall {
                    id: ri,
                    server: rs,
                    tool: rt,
                    status: rst,
                },
            ) => li == ri && ls == rs && lt == rt && lst == rst,
            (
                Self::DynamicToolCall {
                    id: li,
                    tool: lt,
                    status: lst,
                },
                Self::DynamicToolCall {
                    id: ri,
                    tool: rt,
                    status: rst,
                },
            ) => li == ri && lt == rt && lst == rst,
            (Self::WebSearch { id: li, query: lq }, Self::WebSearch { id: ri, query: rq }) => {
                li == ri && lq == rq
            }
            (
                Self::CollabAgentToolCall {
                    id: li,
                    tool: lt,
                    status: lst,
                    sender_thread_id: lsend,
                    receiver_thread_ids: lrecv,
                    prompt: lp,
                    agents_states: las,
                },
                Self::CollabAgentToolCall {
                    id: ri,
                    tool: rt,
                    status: rst,
                    sender_thread_id: rsend,
                    receiver_thread_ids: rrecv,
                    prompt: rp,
                    agents_states: ras,
                },
            ) => {
                li == ri
                    && lt == rt
                    && lst == rst
                    && lsend == rsend
                    && lrecv == rrecv
                    && lp == rp
                    && las == ras
            }
            (
                Self::Unknown {
                    id: li,
                    item_type: lt,
                },
                Self::Unknown {
                    id: ri,
                    item_type: rt,
                },
            ) => li == ri && lt == rt,
            _ => false,
        }
    }
}

impl Eq for CodexThreadItem {}

impl Serialize for CodexThreadItem {
    #[allow(clippy::too_many_lines)]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::UserMessage { id, content } => {
                map.serialize_entry("type", "userMessage")?;
                map.serialize_entry("id", id)?;
                map.serialize_entry("content", content)?;
            }
            Self::AgentMessage { id, text } => {
                map.serialize_entry("type", "agentMessage")?;
                map.serialize_entry("id", id)?;
                map.serialize_entry("text", text)?;
            }
            Self::Plan { id, text } => {
                map.serialize_entry("type", "plan")?;
                map.serialize_entry("id", id)?;
                map.serialize_entry("text", text)?;
            }
            Self::Reasoning {
                id,
                summary,
                content,
            } => {
                map.serialize_entry("type", "reasoning")?;
                map.serialize_entry("id", id)?;
                map.serialize_entry("summary", summary)?;
                map.serialize_entry("content", content)?;
            }
            Self::CommandExecution {
                id,
                command,
                status,
                aggregated_output,
                exit_code,
            } => {
                map.serialize_entry("type", "commandExecution")?;
                map.serialize_entry("id", id)?;
                if let Some(v) = command {
                    map.serialize_entry("command", v)?;
                }
                if let Some(v) = status {
                    map.serialize_entry("status", v)?;
                }
                if let Some(v) = aggregated_output {
                    map.serialize_entry("aggregatedOutput", v)?;
                }
                if let Some(v) = exit_code {
                    map.serialize_entry("exitCode", v)?;
                }
            }
            Self::FileChange {
                id,
                status,
                changes,
            } => {
                map.serialize_entry("type", "fileChange")?;
                map.serialize_entry("id", id)?;
                if let Some(v) = status {
                    map.serialize_entry("status", v)?;
                }
                map.serialize_entry("changes", changes)?;
            }
            Self::McpToolCall {
                id,
                server,
                tool,
                status,
            } => {
                map.serialize_entry("type", "mcpToolCall")?;
                map.serialize_entry("id", id)?;
                if let Some(v) = server {
                    map.serialize_entry("server", v)?;
                }
                if let Some(v) = tool {
                    map.serialize_entry("tool", v)?;
                }
                if let Some(v) = status {
                    map.serialize_entry("status", v)?;
                }
            }
            Self::DynamicToolCall { id, tool, status } => {
                map.serialize_entry("type", "dynamicToolCall")?;
                map.serialize_entry("id", id)?;
                if let Some(v) = tool {
                    map.serialize_entry("tool", v)?;
                }
                if let Some(v) = status {
                    map.serialize_entry("status", v)?;
                }
            }
            Self::WebSearch { id, query } => {
                map.serialize_entry("type", "webSearch")?;
                map.serialize_entry("id", id)?;
                if let Some(v) = query {
                    map.serialize_entry("query", v)?;
                }
            }
            Self::CollabAgentToolCall {
                id,
                tool,
                status,
                sender_thread_id,
                receiver_thread_ids,
                prompt,
                agents_states,
            } => {
                map.serialize_entry("type", "collabAgentToolCall")?;
                map.serialize_entry("id", id)?;
                map.serialize_entry("tool", tool)?;
                map.serialize_entry("status", status)?;
                map.serialize_entry("senderThreadId", sender_thread_id)?;
                map.serialize_entry("receiverThreadIds", receiver_thread_ids)?;
                if let Some(v) = prompt {
                    map.serialize_entry("prompt", v)?;
                }
                map.serialize_entry("agentsStates", agents_states)?;
            }
            Self::Unknown { id, item_type } => {
                map.serialize_entry("type", item_type)?;
                if let Some(v) = id {
                    map.serialize_entry("id", v)?;
                }
            }
        }
        map.end()
    }
}

/// 反向权限审批类别。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CodexApprovalKind {
    /// 终端命令执行审批（`item/commandExecution/requestApproval`）。
    CommandExecution,
    /// 工作区文件修改审批（`item/fileChange/requestApproval`）。
    FileChange,
}

/// Codex 权限审批决策（向后兼容四态标准词，并支持原生 JSON 决策原文盲透传）。
#[derive(Clone)]
pub enum CodexApprovalDecision {
    /// 单次放行。
    Accept,
    /// 本会话内后续免审放行。
    AcceptForSession,
    /// 拒绝本次动作并继续回合。
    Decline,
    /// 拒绝本次动作并立即中断回合。
    Cancel,
    /// 原生决策原始 JSON 字面量（盲透传写回 `result.decision`，如规则建议对象或网络策略对象）。
    RawJson(Box<RawValue>),
}

impl fmt::Debug for CodexApprovalDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Accept => f.write_str("Accept"),
            Self::AcceptForSession => f.write_str("AcceptForSession"),
            Self::Decline => f.write_str("Decline"),
            Self::Cancel => f.write_str("Cancel"),
            Self::RawJson(raw) => f
                .debug_tuple("RawJson")
                .field(&format_args!("[REDACTED; bytes={}]", raw.get().len()))
                .finish(),
        }
    }
}

impl PartialEq for CodexApprovalDecision {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Accept, Self::Accept)
            | (Self::AcceptForSession, Self::AcceptForSession)
            | (Self::Decline, Self::Decline)
            | (Self::Cancel, Self::Cancel) => true,
            (Self::RawJson(lhs), Self::RawJson(rhs)) => lhs.get() == rhs.get(),
            _ => false,
        }
    }
}

impl Eq for CodexApprovalDecision {}

impl Serialize for CodexApprovalDecision {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Accept => serializer.serialize_str("accept"),
            Self::AcceptForSession => serializer.serialize_str("acceptForSession"),
            Self::Decline => serializer.serialize_str("decline"),
            Self::Cancel => serializer.serialize_str("cancel"),
            Self::RawJson(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for CodexApprovalDecision {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        if let Ok(text) = serde_json::from_str::<&str>(raw.get()) {
            match text {
                "accept" => return Ok(Self::Accept),
                "acceptForSession" => return Ok(Self::AcceptForSession),
                "decline" => return Ok(Self::Decline),
                "cancel" => return Ok(Self::Cancel),
                _ => {}
            }
        }
        Ok(Self::RawJson(raw))
    }
}

impl CodexApprovalDecision {
    /// 返回与标准四态 JSON 字面量一致的字符串标识；`RawJson` 变体返回 `None`。
    #[must_use]
    pub const fn as_wire_str(&self) -> Option<&'static str> {
        match self {
            Self::Accept => Some("accept"),
            Self::AcceptForSession => Some("acceptForSession"),
            Self::Decline => Some("decline"),
            Self::Cancel => Some("cancel"),
            Self::RawJson(_) => None,
        }
    }

    /// 返回精确的 JSON 决策字面量（标准四态为带引号字符串，`RawJson` 返回原始 JSON 文本）。
    #[must_use]
    pub fn as_raw_json_literal(&self) -> &str {
        match self {
            Self::Accept => "\"accept\"",
            Self::AcceptForSession => "\"acceptForSession\"",
            Self::Decline => "\"decline\"",
            Self::Cancel => "\"cancel\"",
            Self::RawJson(raw) => raw.get(),
        }
    }

    /// 从客户端透传的 `option_id_raw_json` 或规范标识安全解析四态决策（未知值按失败关闭降级为 `Cancel`）。
    #[must_use]
    pub fn from_raw_json_or_id(raw_json: &str) -> Self {
        let trimmed = raw_json.trim();
        let unquoted = trimmed
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(trimmed);
        match unquoted {
            "accept" => Self::Accept,
            "acceptForSession" => Self::AcceptForSession,
            "decline" => Self::Decline,
            _ => Self::Cancel,
        }
    }
}

/// 反向权限请求元数据（用于读线程同步路由归属判定；自定义脱敏 `Debug` 防止命令参数或域名泄漏）。
#[derive(Clone)]
pub struct CodexApprovalMeta {
    /// 原始 `RequestId` JSON 字面量（整数或字符串）。
    pub raw_id: Box<RawValue>,
    /// 归一化关联键。
    pub correlation_id: RpcCorrelationId,
    /// 审批类型。
    pub kind: CodexApprovalKind,
    /// 归属线程 ID。
    pub thread_id: String,
    /// 归属回合 ID。
    pub turn_id: String,
    /// 关联条目 ID。
    pub item_id: String,
    /// 可选脱敏原因说明。
    pub reason: Option<String>,
    /// 可选原生决策原始 JSON 列表（盲透传自 `availableDecisions`；老版本省略、`null` 或空数组时为 `None`）。
    pub available_decisions: Option<Vec<Box<RawValue>>>,
}

impl fmt::Debug for CodexApprovalMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redacted_decisions = self
            .available_decisions
            .as_ref()
            .map(|items| format!("[REDACTED; count={}]", items.len()));
        f.debug_struct("CodexApprovalMeta")
            .field("kind", &self.kind)
            .field("reason", &self.reason.as_ref().map(|_| "[REDACTED]"))
            .field("available_decisions", &redacted_decisions)
            .finish_non_exhaustive()
    }
}

/// 下行服务端发起的反向权限审批请求上下文（含提交回执接收端）。
pub struct CodexApprovalRequest {
    /// 请求元数据。
    pub meta: CodexApprovalMeta,
    /// 与此反向请求绑定的取消令牌（断连或 `serverRequest/resolved` 时取消）。
    pub cancellation: CancellationToken,
    /// 当下行响应真实写入传输队列时收到 `true`，被对端或连接取消时收到 `false`。
    pub response_committed: oneshot::Receiver<bool>,
}

impl fmt::Debug for CodexApprovalRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexApprovalRequest")
            .field("meta", &self.meta)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommandApprovalParamsWire {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub available_decisions: Option<Vec<Box<RawValue>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileChangeApprovalParamsWire {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub available_decisions: Option<Vec<Box<RawValue>>>,
}

/// 回合计划步骤状态枚举（兼容 Codex App Server v2 `inProgress` 与 `in_progress` 及未来状态兜底）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum CodexTurnPlanStepStatus {
    /// 待执行。
    #[default]
    #[serde(rename = "pending")]
    Pending,
    /// 进行中。
    #[serde(rename = "inProgress", alias = "in_progress")]
    InProgress,
    /// 已完成。
    #[serde(rename = "completed")]
    Completed,
    /// 未来或未知状态前向兜底。
    #[serde(other)]
    Unknown,
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// 回合计划单条步骤结构（自定义脱敏 `Debug` 隐匿 `step` 正文）。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexTurnPlanStep {
    /// 步骤描述文本。
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub step: String,
    /// 步骤当前生命周期状态。
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub status: CodexTurnPlanStepStatus,
}

impl fmt::Debug for CodexTurnPlanStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexTurnPlanStep")
            .field("step", &"[REDACTED]")
            .field("status", &self.status)
            .finish()
    }
}

/// 服务端推送的结构化通知（对未识别方法名提供 `Unknown` 安全兜底，自定义 `Debug` 屏蔽正文）。
#[derive(Clone)]
pub enum CodexServerNotification {
    /// 回合开始（`turn/started`）。
    TurnStarted {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合对象。
        turn: CodexTurn,
    },
    /// 回合完成（`turn/completed`）。
    TurnCompleted {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合对象。
        turn: CodexTurn,
    },
    /// 条目开始（`item/started`）。
    ItemStarted {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目。
        item: CodexThreadItem,
    },
    /// 条目完成（`item/completed`）。
    ItemCompleted {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目。
        item: CodexThreadItem,
    },
    /// 助手文本增量（`item/agentMessage/delta`）。
    AgentMessageDelta {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 文本增量。
        delta: String,
    },
    /// 计划文本增量（`item/plan/delta`）。
    PlanDelta {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 文本增量。
        delta: String,
    },
    /// 推理正文增量（`item/reasoning/textDelta`）。
    ReasoningTextDelta {
        /// 公开块索引。旧帧缺省时保持未知。
        block_index: Option<u32>,
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 文本增量。
        delta: String,
    },
    /// 推理摘要增量（`item/reasoning/summaryTextDelta`）。
    ReasoningSummaryTextDelta {
        /// 公开块索引。旧帧缺省时保持未知。
        block_index: Option<u32>,
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 文本增量。
        delta: String,
    },
    /// 命令输出增量（`item/commandExecution/outputDelta`）。
    CommandExecutionOutputDelta {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 增量文本。
        delta: String,
    },
    /// 文件补丁增量（`item/fileChange/outputDelta`）。
    FileChangeOutputDelta {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 增量文本。
        delta: String,
    },
    /// 文件补丁结构化更新（`item/fileChange/patchUpdated`）。
    FileChangePatchUpdated {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 条目 ID。
        item_id: String,
        /// 文件变更列表。
        changes: Vec<CodexFilePatchChange>,
    },
    /// 回合聚合 Diff 更新（`turn/diff/updated`）。
    TurnDiffUpdated {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 完整聚合 Unified Diff 字符串。
        diff: String,
    },
    /// 回合计划更新（`turn/plan/updated`）。
    TurnPlanUpdated {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 可选计划说明或上下文摘要。
        explanation: Option<String>,
        /// 按执行顺序排列的计划步骤列表。
        plan: Vec<CodexTurnPlanStep>,
    },
    /// 线程 Token 遥测更新（`thread/tokenUsage/updated`）。
    ThreadTokenUsageUpdated {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 结构化 Token 与缓存命中明细。
        token_usage: CodexThreadTokenUsage,
    },
    /// 原生线程历史已回退通知（`thread/reverted`）。
    ThreadReverted {
        /// 归属线程 ID。
        thread_id: String,
        /// 回退后的可选线程元数据快照。
        thread: Option<CodexThread>,
    },
    /// 服务端已撤回/关闭一笔反向请求（`serverRequest/resolved`）。
    ServerRequestResolved {
        /// 归属线程 ID。
        thread_id: String,
        /// 被关闭的原始请求关联键。
        request_id: RpcCorrelationId,
    },
    /// 服务端通知错误（`error`）。
    Error {
        /// 归属线程 ID。
        thread_id: String,
        /// 回合 ID。
        turn_id: String,
        /// 是否将会自动重试。
        will_retry: bool,
        /// 错误负载。
        error: CodexTurnError,
    },
    /// 未来或当前暂不消费的通知方法兜底。
    Unknown {
        /// 原始方法名。
        method: String,
        /// 若载荷恰好包含 `threadId` 则提取供活跃保活判别。
        thread_id: Option<String>,
    },
}

impl fmt::Debug for CodexServerNotification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let delta_summary = |f: &mut fmt::Formatter<'_>, name, delta: &str| {
            f.debug_struct(name)
                .field("delta_bytes", &delta.len())
                .finish_non_exhaustive()
        };
        match self {
            Self::TurnStarted { .. } => f.write_str("TurnStarted"),
            Self::TurnCompleted { .. } => f.write_str("TurnCompleted"),
            Self::ItemStarted { item, .. } => f
                .debug_struct("ItemStarted")
                .field("item", item)
                .finish_non_exhaustive(),
            Self::ItemCompleted { item, .. } => f
                .debug_struct("ItemCompleted")
                .field("item", item)
                .finish_non_exhaustive(),
            Self::AgentMessageDelta { delta, .. } => delta_summary(f, "AgentMessageDelta", delta),
            Self::PlanDelta { delta, .. } => delta_summary(f, "PlanDelta", delta),
            Self::ReasoningTextDelta { delta, .. } => delta_summary(f, "ReasoningTextDelta", delta),
            Self::ReasoningSummaryTextDelta { delta, .. } => {
                delta_summary(f, "ReasoningSummaryTextDelta", delta)
            }
            Self::CommandExecutionOutputDelta { delta, .. } => {
                delta_summary(f, "CommandExecutionOutputDelta", delta)
            }
            Self::FileChangeOutputDelta { delta, .. } => {
                delta_summary(f, "FileChangeOutputDelta", delta)
            }
            Self::FileChangePatchUpdated { changes, .. } => f
                .debug_struct("FileChangePatchUpdated")
                .field("change_count", &changes.len())
                .finish_non_exhaustive(),
            Self::TurnDiffUpdated { diff, .. } => f
                .debug_struct("TurnDiffUpdated")
                .field("diff_bytes", &diff.len())
                .finish_non_exhaustive(),
            Self::TurnPlanUpdated {
                explanation, plan, ..
            } => f
                .debug_struct("TurnPlanUpdated")
                .field("explanation_present", &explanation.is_some())
                .field("step_count", &plan.len())
                .field("plan", &"[REDACTED]")
                .finish_non_exhaustive(),
            Self::ThreadTokenUsageUpdated { .. } => f.write_str("ThreadTokenUsageUpdated"),
            Self::ThreadReverted { .. } => f.write_str("ThreadReverted"),
            Self::ServerRequestResolved { .. } => f.write_str("ServerRequestResolved"),
            Self::Error { will_retry, .. } => f
                .debug_struct("Error")
                .field("will_retry", will_retry)
                .finish_non_exhaustive(),
            Self::Unknown { .. } => f.write_str("Unknown"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TurnNotificationWire {
    thread_id: String,
    turn: CodexTurn,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemNotificationWire {
    thread_id: String,
    turn_id: String,
    item: CodexThreadItem,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemDeltaWire {
    content_index: Option<u32>,
    summary_index: Option<u32>,
    thread_id: String,
    turn_id: String,
    item_id: String,
    delta: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TurnPlanUpdatedWire {
    thread_id: String,
    turn_id: String,
    #[serde(default)]
    explanation: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    plan: Vec<CodexTurnPlanStep>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TurnDiffUpdatedWire {
    thread_id: String,
    turn_id: String,
    #[serde(default)]
    diff: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileChangePatchUpdatedWire {
    thread_id: String,
    turn_id: String,
    item_id: String,
    #[serde(default)]
    changes: Vec<CodexFilePatchChange>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadTokenUsageUpdatedWire {
    thread_id: String,
    turn_id: String,
    token_usage: CodexThreadTokenUsage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadRevertedWire {
    thread_id: String,
    #[serde(default)]
    thread: Option<CodexThread>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerRequestResolvedWire {
    thread_id: String,
    request_id: CodexRequestId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ErrorNotificationWire {
    thread_id: String,
    turn_id: String,
    #[serde(default)]
    will_retry: bool,
    error: CodexTurnError,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionalThreadIdProbe {
    #[serde(default)]
    thread_id: Option<String>,
}

// 未知通知和未知反向请求都只读取线程号。字符串可能含 JSON 转义，不能只借用输入。
pub(super) fn probe_thread_id(params: &RawValue) -> Option<String> {
    // 派生的结构体解码器也接受按字段排列的数组。位置参数没有可确认的线程来源。
    if !params.get().trim_start().starts_with('{') {
        return None;
    }
    serde_json::from_str::<OptionalThreadIdProbe>(params.get())
        .ok()
        .and_then(|p| p.thread_id)
}

type NotificationDecoder = fn(&RawValue) -> Result<CodexServerNotification, DriverError>;

impl CodexServerNotification {
    /// 提取该通知归属的 `threadId`（如存在）。
    #[must_use]
    pub fn thread_id(&self) -> Option<&str> {
        match self {
            Self::TurnStarted { thread_id, .. }
            | Self::TurnCompleted { thread_id, .. }
            | Self::ItemStarted { thread_id, .. }
            | Self::ItemCompleted { thread_id, .. }
            | Self::AgentMessageDelta { thread_id, .. }
            | Self::PlanDelta { thread_id, .. }
            | Self::ReasoningTextDelta { thread_id, .. }
            | Self::ReasoningSummaryTextDelta { thread_id, .. }
            | Self::CommandExecutionOutputDelta { thread_id, .. }
            | Self::FileChangeOutputDelta { thread_id, .. }
            | Self::FileChangePatchUpdated { thread_id, .. }
            | Self::TurnDiffUpdated { thread_id, .. }
            | Self::TurnPlanUpdated { thread_id, .. }
            | Self::ThreadTokenUsageUpdated { thread_id, .. }
            | Self::ThreadReverted { thread_id, .. }
            | Self::ServerRequestResolved { thread_id, .. }
            | Self::Error { thread_id, .. } => Some(thread_id.as_str()),
            Self::Unknown { thread_id, .. } => thread_id.as_deref(),
        }
    }

    /// 解析来自线路的通知方法名与原始参数 JSON；遇到未知实验通知名返回 `Unknown` 而不报错。
    ///
    /// # Errors
    ///
    /// 已提供的已知通知参数缺失必要字段或 JSON 损坏时返回 [`DriverError::InvalidPayload`]。
    pub fn parse(method: &str, params: Option<&RawValue>) -> Result<Self, DriverError> {
        if let Some(raw) = params
            && let Some(decode) = Self::known_decoder(method)
        {
            return decode(raw);
        }
        // 保留缺参时旧接收者的兼容投影。只有未识别的方法才可额外交付原文。
        Ok(Self::Unknown {
            method: method.to_owned(),
            thread_id: params.and_then(probe_thread_id),
        })
    }

    pub(super) fn is_unknown_method(&self) -> bool {
        matches!(self, Self::Unknown { method, .. } if Self::known_decoder(method).is_none())
    }

    #[allow(clippy::too_many_lines)]
    fn known_decoder(method: &str) -> Option<NotificationDecoder> {
        fn decode_err() -> DriverError {
            DriverError::InvalidPayload {
                context: "解析 Codex App Server 通知参数失败",
            }
        }
        Some(match method {
            "turn/started" => |raw| {
                let w: TurnNotificationWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::TurnStarted {
                    thread_id: w.thread_id,
                    turn: w.turn,
                })
            },
            "turn/completed" => |raw| {
                let w: TurnNotificationWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::TurnCompleted {
                    thread_id: w.thread_id,
                    turn: w.turn,
                })
            },
            "item/started" => |raw| {
                let w: ItemNotificationWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ItemStarted {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item: w.item,
                })
            },
            "item/completed" => |raw| {
                let w: ItemNotificationWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ItemCompleted {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item: w.item,
                })
            },
            "item/agentMessage/delta" => |raw| {
                let w: ItemDeltaWire = serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::AgentMessageDelta {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    delta: w.delta,
                })
            },
            "item/plan/delta" => |raw| {
                let w: ItemDeltaWire = serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::PlanDelta {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    delta: w.delta,
                })
            },
            "item/reasoning/textDelta" => |raw| {
                let w: ItemDeltaWire = serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ReasoningTextDelta {
                    block_index: w.content_index,
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    delta: w.delta,
                })
            },
            "item/reasoning/summaryTextDelta" => |raw| {
                let w: ItemDeltaWire = serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ReasoningSummaryTextDelta {
                    block_index: w.summary_index,
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    delta: w.delta,
                })
            },
            "item/commandExecution/outputDelta" => |raw| {
                let w: ItemDeltaWire = serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::CommandExecutionOutputDelta {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    delta: w.delta,
                })
            },
            "item/fileChange/outputDelta" => |raw| {
                let w: ItemDeltaWire = serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::FileChangeOutputDelta {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    delta: w.delta,
                })
            },
            "item/fileChange/patchUpdated" => |raw| {
                let w: FileChangePatchUpdatedWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::FileChangePatchUpdated {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    item_id: w.item_id,
                    changes: w.changes,
                })
            },
            "turn/diff/updated" => |raw| {
                let w: TurnDiffUpdatedWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::TurnDiffUpdated {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    diff: w.diff,
                })
            },
            "turn/plan/updated" => |raw| {
                let w: TurnPlanUpdatedWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::TurnPlanUpdated {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    explanation: w.explanation,
                    plan: w.plan,
                })
            },
            "thread/tokenUsage/updated" => |raw| {
                let w: ThreadTokenUsageUpdatedWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ThreadTokenUsageUpdated {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    token_usage: w.token_usage,
                })
            },
            "thread/reverted" => |raw| {
                let w: ThreadRevertedWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ThreadReverted {
                    thread_id: w.thread_id,
                    thread: w.thread,
                })
            },
            "serverRequest/resolved" => |raw| {
                let w: ServerRequestResolvedWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::ServerRequestResolved {
                    thread_id: w.thread_id,
                    request_id: RpcCorrelationId::from(&w.request_id),
                })
            },
            "error" => |raw| {
                let w: ErrorNotificationWire =
                    serde_json::from_str(raw.get()).map_err(|_| decode_err())?;
                Ok(Self::Error {
                    thread_id: w.thread_id,
                    turn_id: w.turn_id,
                    will_retry: w.will_retry,
                    error: w.error,
                })
            },
            _ => return None,
        })
    }
}

/// JSON-RPC 错误对象。
#[derive(Clone, Serialize, Deserialize)]
pub struct CodexRpcErrorObject {
    /// 数字错误码。
    pub code: i64,
    /// 错误信息。
    pub message: String,
    /// 可选附加结构化错误数据。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Box<RawValue>>,
}

impl fmt::Debug for CodexRpcErrorObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexRpcErrorObject")
            .field("has_data", &self.data.is_some())
            .finish_non_exhaustive()
    }
}

impl PartialEq for CodexRpcErrorObject {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
            && self.message == other.message
            && CodexJsonFieldEq::field_eq(&self.data, &other.data)
    }
}

impl Eq for CodexRpcErrorObject {}

/// 分类后的入站 Codex JSONL 帧。
pub enum IncomingCodexMessage {
    /// 成功响应。
    Response {
        /// 关联键。
        id: RpcCorrelationId,
        /// 原始结果 JSON。
        result: Box<RawValue>,
    },
    /// 失败响应。
    ErrorResponse {
        /// 关联键。
        id: RpcCorrelationId,
        /// 错误体。
        error: CodexRpcErrorObject,
    },
    /// 服务端发起的反向请求。
    ServerRequest {
        /// 原始 `id` 字面量。
        raw_id: Box<RawValue>,
        /// 归一化关联键。
        id: RpcCorrelationId,
        /// 方法名。
        method: String,
        /// 可选原始参数 JSON。
        params: Option<Box<RawValue>>,
    },
    /// 服务端单向通知。
    Notification {
        /// 方法名。
        method: String,
        /// 可选原始参数 JSON。
        params: Option<Box<RawValue>>,
    },
}

/// 兼容省略 `"jsonrpc"` 字段并容忍纯空白心跳行的 `codex app-server` 信封编解码器。
pub struct CodexAppServerCodec;

impl fmt::Debug for IncomingCodexMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Response { .. } => "Response",
            Self::ErrorResponse { .. } => "ErrorResponse",
            Self::ServerRequest { .. } => "ServerRequest",
            Self::Notification { .. } => "Notification",
        })
    }
}

impl WireEnvelopeCodec for CodexAppServerCodec {
    const ALLOW_BLANK_LINES: bool = WireDialect::HeaderlessJsonRpc.allow_blank_lines();
    type IncomingMessage = IncomingCodexMessage;

    fn parse_line(line: &[u8]) -> Result<Self::IncomingMessage, DriverError> {
        parse_incoming_codex_message(line)
    }
}

// 缺字段才取默认的 None。显式 null 必须参与信封分类，不能把请求或响应降为通知。
fn present_field<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct RawEnvelope<'a> {
    #[serde(default, deserialize_with = "present_field")]
    jsonrpc: Option<String>,
    #[serde(default, deserialize_with = "present_field")]
    id: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_field")]
    method: Option<String>,
    // 保持已知通知缺参或空参时的兼容投影。
    #[serde(default)]
    params: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_field")]
    result: Option<Box<RawValue>>,
    #[serde(default, borrow, deserialize_with = "present_field")]
    error: Option<&'a RawValue>,
}

/// 解析来自 `codex app-server` 的单行 JSONL 帧（允许省略 `"jsonrpc"`，若存在则必须为 `"2.0"`）。
///
/// # Errors
///
/// 非法 UTF-8、非 JSON 对象、非法 `"jsonrpc"` 版本或冲突字段组合均返回 [`DriverError::InvalidPayload`]。
pub fn parse_incoming_codex_message(line: &[u8]) -> Result<IncomingCodexMessage, DriverError> {
    let text = std::str::from_utf8(line).map_err(|_| DriverError::InvalidPayload {
        context: "Codex App Server 报文不是合法 UTF-8",
    })?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(DriverError::InvalidPayload {
            context: "Codex App Server 报文为空",
        });
    }
    if !trimmed.starts_with('{') {
        return Err(DriverError::InvalidPayload {
            context: "Codex App Server 报文必须为 JSON 对象",
        });
    }
    let env: RawEnvelope<'_> =
        serde_json::from_str(trimmed).map_err(|_| DriverError::InvalidPayload {
            context: "Codex App Server 报文 JSON 语法或结构无效",
        })?;
    if let Some(version) = env.jsonrpc
        && version != "2.0"
    {
        return Err(DriverError::InvalidPayload {
            context: "Codex App Server 报文 jsonrpc 版本字段无效",
        });
    }

    match (env.id, env.method, env.result, env.error) {
        (Some(raw_id), Some(method), None, None) if raw_id.get() != "null" => {
            let parsed_id: CodexRequestId =
                serde_json::from_str(raw_id.get()).map_err(|_| DriverError::InvalidPayload {
                    context: "Codex App Server 反向请求 id 类型无效",
                })?;
            Ok(IncomingCodexMessage::ServerRequest {
                id: RpcCorrelationId::from(&parsed_id),
                raw_id,
                method,
                params: env.params,
            })
        }
        // 删除、归档和中断的调用者只检查操作是否成功，不能把空结果作为确认。
        (Some(raw_id), None, Some(result), None)
            if raw_id.get() != "null" && result.get() != "null" =>
        {
            let parsed_id: CodexRequestId =
                serde_json::from_str(raw_id.get()).map_err(|_| DriverError::InvalidPayload {
                    context: "Codex App Server 响应 id 类型无效",
                })?;
            Ok(IncomingCodexMessage::Response {
                id: RpcCorrelationId::from(&parsed_id),
                result,
            })
        }
        (Some(raw_id), None, None, Some(raw_error))
            if raw_id.get() != "null" && raw_error.get().starts_with('{') =>
        {
            let parsed_id: CodexRequestId =
                serde_json::from_str(raw_id.get()).map_err(|_| DriverError::InvalidPayload {
                    context: "Codex App Server 错误响应 id 类型无效",
                })?;
            let error =
                serde_json::from_str(raw_error.get()).map_err(|_| DriverError::InvalidPayload {
                    context: "Codex App Server 错误对象无效",
                })?;
            Ok(IncomingCodexMessage::ErrorResponse {
                id: RpcCorrelationId::from(&parsed_id),
                error,
            })
        }
        (None, Some(method), None, None) => Ok(IncomingCodexMessage::Notification {
            method,
            params: env.params,
        }),
        _ => Err(DriverError::InvalidPayload {
            context: "Codex App Server 帧缺少必要字段或字段组合非法",
        }),
    }
}

/// 出站请求帧（省略 `"jsonrpc"` 字段，对齐 `codex app-server` `stdio` 协议）。
#[derive(Serialize)]
pub(crate) struct OutgoingCodexRequest<'a, P> {
    pub id: u64,
    pub method: &'static str,
    pub params: &'a P,
}

/// 出站通知帧（如 `{"method":"initialized"}`，无 `id` 与 `"jsonrpc"`）。
#[derive(Serialize)]
pub(crate) struct OutgoingCodexEmptyNotification {
    pub method: &'static str,
}

/// 出站反向请求成功响应帧（原样回传 `id` 字面量，省略 `"jsonrpc"`）。
#[derive(Serialize)]
pub(crate) struct OutgoingCodexResponse<'a, R> {
    pub id: &'a RawValue,
    pub result: R,
}

/// 出站反向请求错误响应帧（省略 `"jsonrpc"`）。
#[derive(Serialize)]
pub(crate) struct OutgoingCodexErrorResponse<'a> {
    pub id: &'a RawValue,
    pub error: OutgoingCodexErrorBody<'a>,
}

#[derive(Serialize)]
pub(crate) struct OutgoingCodexErrorBody<'a> {
    pub code: i64,
    pub message: &'a str,
}

#[derive(Serialize)]
pub(crate) struct ApprovalDecisionResponseBody<'a> {
    pub decision: &'a CodexApprovalDecision,
}

fn value_has_active_turn_not_steerable(val: &serde_json::Value) -> bool {
    match val {
        serde_json::Value::String(s) => s.contains("activeTurnNotSteerable"),
        serde_json::Value::Array(arr) => arr.iter().any(value_has_active_turn_not_steerable),
        serde_json::Value::Object(map) => {
            map.contains_key("activeTurnNotSteerable")
                || map.values().any(value_has_active_turn_not_steerable)
        }
        _ => false,
    }
}

/// 将 Codex JSON-RPC 错误码与原始消息脱敏映射为 [`DriverError`]，同时保留 [`DriverErrorHint`] 分类。
///
/// 严禁把对端原始错误正文中的提示词、文件路径、Diff 或环境密钥透传给上层展示或日志。
#[must_use]
pub fn sanitize_codex_rpc_error(
    code: i64,
    raw_message: &str,
    operation: &'static str,
) -> DriverError {
    sanitize_codex_rpc_error_with_data(code, raw_message, None, operation)
}

/// 携带可选结构化 `error.data` 的 Codex JSON-RPC 脱敏映射（白名单识别 `activeTurnNotSteerable`）。
#[must_use]
pub fn sanitize_codex_rpc_error_with_data(
    code: i64,
    raw_message: &str,
    raw_data: Option<&RawValue>,
    operation: &'static str,
) -> DriverError {
    if code == JSONRPC_METHOD_NOT_FOUND {
        return DriverError::CapabilityUnsupported {
            capability: operation.to_owned(),
        };
    }
    let data_steerable_reject = raw_data
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw.get()).ok())
        .is_some_and(|v| value_has_active_turn_not_steerable(&v));
    if data_steerable_reject || raw_message.contains("activeTurnNotSteerable") {
        return DriverError::JsonRpcError {
            code,
            hint: DriverErrorHint::None,
            message: ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE.to_owned(),
        };
    }
    let hint = DriverError::classify_code_and_text(code, raw_message);
    let safe_message = match hint {
        DriverErrorHint::AuthInvalid => "Codex App Server auth invalid or unauthorized",
        DriverErrorHint::RateLimited => "Codex App Server rate limit exceeded (429)",
        DriverErrorHint::QuotaExceeded => "Codex App Server quota exceeded",
        DriverErrorHint::PolicyRestricted => "Codex App Server policy or account suspended",
        DriverErrorHint::None => "Codex App Server rejected request",
    };
    DriverError::JsonRpcError {
        code,
        hint,
        message: safe_message.to_owned(),
    }
}

/// 依据已有脱敏提示生成安全公开消息文本（不泄露原始错误信息）。
#[must_use]
pub fn sanitize_turn_error_message(error: &CodexTurnError) -> (DriverErrorHint, &'static str) {
    let mut hint = DriverError::classify_text(error.message.as_deref().unwrap_or(""));
    if hint == DriverErrorHint::None
        && let Some(details) = error.additional_details.as_deref()
    {
        hint = DriverError::classify_text(details);
    }
    if hint == DriverErrorHint::None
        && let Some(info) = error.codex_error_info.as_deref()
    {
        hint = DriverError::classify_text(info.get());
    }
    let msg = match hint {
        DriverErrorHint::AuthInvalid => "Codex 回合鉴权失效，请检查本机登录状态",
        DriverErrorHint::RateLimited => "Codex 回合触发速率限制，请稍后重试",
        DriverErrorHint::QuotaExceeded => "Codex 账户配额已耗尽",
        DriverErrorHint::PolicyRestricted => "Codex 回合触发策略或合规限制",
        DriverErrorHint::None => "Codex 回合执行失败",
    };
    (hint, msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_notification_uses_only_a_named_top_level_thread_field() {
        for (raw, expected) in [
            (r#"{"threadId":" Y\t","future":true}"#, Some(" Y\t")),
            (r#"{"thread\u0049d":"\u0059"}"#, Some("Y")),
            (r#"{"other":{"threadId":"Y"}}"#, None),
            (r#"{"threadId":"X","thread\u0049d":"Y"}"#, None),
            (r#"["Y"]"#, None),
            (r#"["Y\t"]"#, None),
            (r#""Y""#, None),
            ("null", None),
        ] {
            let params = RawValue::from_string(raw.into()).expect("notification fixture");
            let notification = CodexServerNotification::parse("future/test", Some(&params))
                .expect("unknown notification");
            assert!(
                matches!(notification, CodexServerNotification::Unknown { .. })
                    && notification.thread_id() == expected,
                "unknown notification routing key"
            );
        }
    }

    #[test]
    fn turn_plan_updated_parses_statuses_null_tolerance_and_redacts_debug() {
        let raw = RawValue::from_string(
            r#"{
                "threadId": "thr-1",
                "turnId": "turn-1",
                "explanation": "PLAN_TITLE_SENTINEL",
                "plan": [
                    { "step": "STEP_ONE_SENTINEL", "status": "completed" },
                    { "step": "STEP_TWO_SENTINEL", "status": "inProgress" },
                    { "step": "STEP_THREE_SENTINEL", "status": "in_progress" },
                    { "step": "STEP_FOUR_SENTINEL", "status": "future_state_xyz" },
                    { "step": null, "status": null }
                ],
                "unknownExtra": { "k": 1 }
            }"#
            .to_owned(),
        )
        .expect("raw");

        let parsed = CodexServerNotification::parse("turn/plan/updated", Some(&raw))
            .expect("parse turn/plan/updated");
        match &parsed {
            CodexServerNotification::TurnPlanUpdated {
                thread_id,
                turn_id,
                explanation,
                plan,
            } => {
                assert!(
                    thread_id == "thr-1" && turn_id == "turn-1",
                    "计划通知归属异常"
                );
                assert!(
                    explanation.as_deref() == Some("PLAN_TITLE_SENTINEL"),
                    "计划说明解析异常"
                );
                assert_eq!(plan.len(), 5);
                assert_eq!(plan[0].status, CodexTurnPlanStepStatus::Completed);
                assert_eq!(plan[1].status, CodexTurnPlanStepStatus::InProgress);
                assert_eq!(plan[2].status, CodexTurnPlanStepStatus::InProgress);
                assert_eq!(plan[3].status, CodexTurnPlanStepStatus::Unknown);
                assert!(plan[4].step.is_empty(), "计划缺省步骤异常");
                assert_eq!(plan[4].status, CodexTurnPlanStepStatus::Pending);
            }
            other => panic!("unexpected variant: {other:?}"),
        }

        let dbg = format!("{parsed:?}");
        for marker in [
            "PLAN_TITLE_SENTINEL",
            "STEP_ONE_SENTINEL",
            "STEP_TWO_SENTINEL",
            "STEP_THREE_SENTINEL",
            "STEP_FOUR_SENTINEL",
        ] {
            assert!(!dbg.contains(marker), "计划调试输出含敏感内容");
        }
        assert!(dbg.contains("explanation_present: true"));
        assert!(dbg.contains("[REDACTED]"));

        // 缺失或显式 null plan/explanation 均降级为空列表而不报错
        let null_raw = RawValue::from_string(
            r#"{ "threadId": "thr-2", "turnId": "turn-2", "explanation": null, "plan": null }"#
                .to_owned(),
        )
        .expect("null_raw");
        let parsed_null = CodexServerNotification::parse("turn/plan/updated", Some(&null_raw))
            .expect("parse null plan");
        match parsed_null {
            CodexServerNotification::TurnPlanUpdated {
                explanation, plan, ..
            } => {
                assert!(explanation.is_none());
                assert!(plan.is_empty());
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn cmux_002_thread_unsubscribe_wire_format_unknown_status_big_int_and_error_redaction() {
        let mut req_extra = BTreeMap::new();
        req_extra.insert(
            "futureHint".to_owned(),
            RawValue::from_string(r#"{"keep":true,"seq":900719925474099312345}"#.to_owned())
                .expect("raw extra"),
        );
        let req_params = ThreadUnsubscribeParams {
            thread_id: "thr_unsub_1".to_owned(),
            extra: req_extra,
        };
        let wire_req = serde_json::to_string(&OutgoingCodexRequest {
            id: 42,
            method: "thread/unsubscribe",
            params: &req_params,
        })
        .expect("serialize thread/unsubscribe request");
        assert!(!wire_req.contains("\"jsonrpc\""));
        let wire_val: serde_json::Value = serde_json::from_str(&wire_req).expect("valid json");
        assert!(
            wire_val["id"] == 42
                && wire_val["method"] == "thread/unsubscribe"
                && wire_val["params"]["threadId"] == "thr_unsub_1",
            "取消订阅请求编号、方法或归属异常"
        );
        assert!(
            wire_req.contains("900719925474099312345"),
            "取消订阅请求丢失大整数"
        );

        for (raw_status, expected) in [
            ("unsubscribed", ThreadUnsubscribeStatus::Unsubscribed),
            ("notSubscribed", ThreadUnsubscribeStatus::NotSubscribed),
            ("notLoaded", ThreadUnsubscribeStatus::NotLoaded),
            ("futurePendingUnload", ThreadUnsubscribeStatus::Unknown),
        ] {
            let raw_resp = format!(
                r#"{{"status":"{raw_status}","bigSeq":900719925474099312345,"xMeta":{{"v":2}}}}"#
            );
            let parsed: ThreadUnsubscribeResult =
                serde_json::from_str(&raw_resp).expect("parse ThreadUnsubscribeResult");
            assert_eq!(parsed.status, expected);
            assert!(
                parsed.extra.get("bigSeq").map(|v| v.get()) == Some("900719925474099312345"),
                "取消订阅回应序号异常"
            );
            let cloned = parsed.clone();
            assert_eq!(parsed, cloned);
            let re_encoded = serde_json::to_string(&parsed).expect("re-encode result");
            assert!(
                re_encoded.contains("900719925474099312345"),
                "取消订阅重编码丢失大整数"
            );
            assert!(
                re_encoded.contains("\"xMeta\":{\"v\":2}"),
                "取消订阅重编码丢失扩展"
            );
        }

        // 缺失必填 status 字段必须拒绝反序列化。
        assert!(serde_json::from_str::<ThreadUnsubscribeResult>(r#"{"extraOnly":1}"#).is_err());

        // -32601 精确映射为 CapabilityUnsupported("thread/unsubscribe")。
        let unsupported = sanitize_codex_rpc_error_with_data(
            -32601,
            "Method not found: thread/unsubscribe",
            None,
            "thread/unsubscribe",
        );
        assert_eq!(
            unsupported,
            DriverError::CapabilityUnsupported {
                capability: "thread/unsubscribe".to_owned(),
            }
        );

        // 非 -32601 错误保留风控分类且完全脱敏密钥、本机路径、控制字符与提示词哨兵。
        for (code, raw_msg, expected_hint) in [
            (
                401,
                "401 unauthorized sk-secret-unsub-9981 at /Users/alice/.codex/auth.json\u{0007} SECRET_UNSUB_PROMPT",
                DriverErrorHint::AuthInvalid,
            ),
            (
                429,
                "429 rate limit sk-secret-unsub-9981 /Users/alice/.codex/auth.json\nSECRET_UNSUB_PROMPT",
                DriverErrorHint::RateLimited,
            ),
            (
                -32000,
                "internal failure sk-secret-unsub-9981 /Users/alice/.codex/session_state.json\r\nSECRET_UNSUB_PROMPT",
                DriverErrorHint::None,
            ),
        ] {
            let err = sanitize_codex_rpc_error_with_data(code, raw_msg, None, "thread/unsubscribe");
            assert_eq!(err.risk_hint(), expected_hint);
            let rendered = format!("{err} {err:?}");
            for marker in [
                "sk-secret-unsub-9981",
                "/Users/alice",
                "SECRET_UNSUB_PROMPT",
            ] {
                assert!(!rendered.contains(marker), "取消订阅错误含敏感内容");
            }
            assert!(!rendered.contains('\u{0007}'));
        }
    }

    #[test]
    fn p3hd1_thread_start_wire_config_and_big_ints() {
        let mut req_extra = BTreeMap::new();
        req_extra.insert(
            "xHint".to_owned(),
            RawValue::from_string(r#"{"seq":900719925474099312345}"#.to_owned()).expect("raw"),
        );
        let full_start = ThreadStartParams {
            cwd: Some("/repo/app".to_owned()),
            model: Some("gpt-5.4".to_owned()),
            approval_policy: Some("on-request".to_owned()),
            sandbox: Some("workspace-write".to_owned()),
            extra: req_extra,
        };
        let wire_full = serde_json::to_string(&OutgoingCodexRequest {
            id: 101,
            method: "thread/start",
            params: &full_start,
        })
        .expect("serialize full thread/start");
        assert!(!wire_full.contains("\"jsonrpc\""));
        assert!(
            wire_full.contains("900719925474099312345"),
            "线程创建请求丢失大整数"
        );
        let full_val: serde_json::Value = serde_json::from_str(&wire_full).expect("json");
        assert_eq!(full_val["params"]["cwd"], "/repo/app");
        assert_eq!(full_val["params"]["model"], "gpt-5.4");
        assert_eq!(full_val["params"]["approvalPolicy"], "on-request");
        assert_eq!(full_val["params"]["sandbox"], "workspace-write");

        let min_start = ThreadStartParams::default();
        let wire_min = serde_json::to_string(&OutgoingCodexRequest {
            id: 102,
            method: "thread/start",
            params: &min_start,
        })
        .expect("serialize default thread/start");
        assert!(!wire_min.contains("\"jsonrpc\""));
        assert!(!wire_min.contains("\"cwd\""));
        assert!(!wire_min.contains("\"model\""));
        assert!(!wire_min.contains("\"approvalPolicy\""));
        assert!(!wire_min.contains("\"sandbox\""));

        let parsed_start_str: ThreadStartResult = serde_json::from_str(
            r#"{
                "thread": {"id": "thr_st_1"},
                "model": "o3",
                "approvalPolicy": "on-request",
                "sandbox": "read-only",
                "reasoningEffort": null
            }"#,
        )
        .expect("parse ThreadStartResult str");
        assert_eq!(parsed_start_str.model.as_deref(), Some("o3"));
        assert_eq!(
            parsed_start_str.approval_policy.as_ref().map(|v| v.get()),
            Some("\"on-request\"")
        );
        assert_eq!(
            parsed_start_str.sandbox.as_ref().map(|v| v.get()),
            Some("\"read-only\"")
        );
        assert!(parsed_start_str.reasoning_effort.is_none());
    }

    #[test]
    fn p3hd1_thread_resume_result_preserves_policy_sandbox_and_big_ints() {
        // ThreadResumeParams 仅携带 threadId 与可选 cwd，不强制覆写模型或沙箱
        let resume_req = ThreadResumeParams {
            thread_id: "thr_res_1".to_owned(),
            cwd: None,
            extra: BTreeMap::new(),
        };
        let wire_resume = serde_json::to_string(&OutgoingCodexRequest {
            id: 103,
            method: "thread/resume",
            params: &resume_req,
        })
        .expect("serialize thread/resume");
        assert!(!wire_resume.contains("\"jsonrpc\""));
        assert!(!wire_resume.contains("\"model\""));
        assert!(!wire_resume.contains("\"sandbox\""));
        assert!(!wire_resume.contains("\"approvalPolicy\""));

        // ThreadResumeResult 支持对象与字符串形式的 approvalPolicy / sandbox 及大整数保留
        let raw_resume_obj = r#"{
            "thread": {"id": "thr_res_1"},
            "model": "gpt-5.4",
            "modelProvider": "openai",
            "cwd": "/repo/app",
            "approvalPolicy": {"granular": {"sandbox_approval": true, "rules": true}},
            "sandbox": {"type": "workspaceWrite", "writableRoots": ["/repo/app"], "networkAccess": false},
            "reasoningEffort": "high",
            "bigSeq": 900719925474099312345
        }"#;
        let parsed_resume: ThreadResumeResult =
            serde_json::from_str(raw_resume_obj).expect("parse ThreadResumeResult obj");
        assert_eq!(parsed_resume.model.as_deref(), Some("gpt-5.4"));
        assert_eq!(parsed_resume.model_provider.as_deref(), Some("openai"));
        assert_eq!(parsed_resume.cwd.as_deref(), Some("/repo/app"));
        assert_eq!(parsed_resume.reasoning_effort.as_deref(), Some("high"));
        assert!(
            parsed_resume
                .approval_policy
                .as_ref()
                .is_some_and(|v| v.get().contains("\"granular\""))
        );
        assert!(
            parsed_resume
                .sandbox
                .as_ref()
                .is_some_and(|v| v.get().contains("\"workspaceWrite\""))
        );
        assert!(
            parsed_resume.extra.get("bigSeq").map(|v| v.get()) == Some("900719925474099312345"),
            "恢复回应序号异常"
        );
        let re_encoded = serde_json::to_string(&parsed_resume).expect("re-encode resume");
        assert!(
            re_encoded.contains("900719925474099312345"),
            "恢复重编码丢失大整数"
        );

        let parsed_resume_min: ThreadResumeResult =
            serde_json::from_str(r#"{"thread":{"id":"thr_min"}}"#).expect("parse min resume");
        assert!(parsed_resume_min.model.is_none());
        assert!(parsed_resume_min.approval_policy.is_none());
        assert!(parsed_resume_min.sandbox.is_none());
        assert!(parsed_resume_min.reasoning_effort.is_none());
    }

    #[test]
    fn p3hd1_approval_decision_raw_json_roundtrip_and_redaction() {
        // 四态编解码与辅助方法
        for (variant, expected_wire, expected_lit) in [
            (CodexApprovalDecision::Accept, "accept", "\"accept\""),
            (
                CodexApprovalDecision::AcceptForSession,
                "acceptForSession",
                "\"acceptForSession\"",
            ),
            (CodexApprovalDecision::Decline, "decline", "\"decline\""),
            (CodexApprovalDecision::Cancel, "cancel", "\"cancel\""),
        ] {
            assert!(
                variant.as_wire_str() == Some(expected_wire)
                    && variant.as_raw_json_literal() == expected_lit,
                "标准审批决策原文异常"
            );
            let encoded = serde_json::to_string(&variant).expect("encode four-state");
            assert!(encoded == expected_lit, "标准审批决策编码异常");
            let decoded: CodexApprovalDecision =
                serde_json::from_str(&encoded).expect("decode four-state");
            assert_eq!(decoded, variant);
            assert_eq!(
                CodexApprovalDecision::from_raw_json_or_id(&encoded),
                variant
            );
        }

        // RawJson 无损保留复合对象、未知规则及超 2^53 大整数，且 Debug 零泄漏
        let raw_rule = RawValue::from_string(
            r#"{"acceptWithExecpolicyAmendment":{"execpolicy_amendment":["curl","https://internal.corp.local/api"],"auditSeq":900719925474099312345}}"#
                .to_owned(),
        )
        .expect("raw rule");
        let decision = CodexApprovalDecision::RawJson(raw_rule.clone());
        assert!(decision.as_wire_str().is_none());
        assert!(
            decision.as_raw_json_literal() == raw_rule.get(),
            "审批原文不一致"
        );

        let dbg_decision = format!("{decision:?}");
        assert!(
            !dbg_decision.contains("internal.corp.local"),
            "审批决策调试输出含域名"
        );
        assert!(!dbg_decision.contains("curl"), "审批决策调试输出含命令");
        assert!(dbg_decision.contains("[REDACTED"));

        let wrapped = serde_json::to_string(&ApprovalDecisionResponseBody {
            decision: &decision,
        })
        .expect("serialize response body");
        assert!(
            wrapped.contains("900719925474099312345"),
            "审批决策丢失大整数"
        );
        assert!(wrapped.starts_with(r#"{"decision":{"acceptWithExecpolicyAmendment""#));

        let roundtrip: CodexApprovalDecision =
            serde_json::from_str(raw_rule.get()).expect("decode raw decision");
        assert_eq!(roundtrip, decision);

        // 未知字符串同样归入 RawJson 原样保留，不强行丢弃或折叠
        let future_str: CodexApprovalDecision =
            serde_json::from_str(r#""allowForProject""#).expect("decode future string");
        assert!(matches!(future_str, CodexApprovalDecision::RawJson(_)));
        assert!(
            future_str.as_raw_json_literal() == r#""allowForProject""#,
            "未知审批决策未原样保留"
        );

        // CodexApprovalMeta / CodexApprovalRequest Debug 脱敏零命令/域名泄漏
        let meta = CodexApprovalMeta {
            raw_id: RawValue::from_string("99".to_owned()).expect("id"),
            correlation_id: RpcCorrelationId::U64(99),
            kind: CodexApprovalKind::CommandExecution,
            thread_id: "thr_1".to_owned(),
            turn_id: "turn_1".to_owned(),
            item_id: "item_1".to_owned(),
            reason: Some("命令执行权限审批".to_owned()),
            available_decisions: Some(vec![
                RawValue::from_string(r#""accept""#.to_owned()).expect("d0"),
                raw_rule,
            ]),
        };
        let (_, rx) = oneshot::channel::<bool>();
        let req = CodexApprovalRequest {
            meta: meta.clone(),
            cancellation: CancellationToken::new(),
            response_committed: rx,
        };
        let dbg_meta = format!("{meta:?}");
        let dbg_req = format!("{req:?}");
        for text in [&dbg_meta, &dbg_req] {
            assert!(
                !text.contains("internal.corp.local"),
                "审批请求调试输出含域名"
            );
            assert!(!text.contains("curl"), "审批请求调试输出含命令");
            assert!(
                !text.contains("命令执行权限审批"),
                "审批请求调试输出含审批理由"
            );
            assert!(text.contains("[REDACTED; count=2]"));
        }
    }

    #[test]
    fn sanitize_turn_error_message_inspects_details_and_info_without_leaking_secrets() {
        let auth_err = CodexTurnError {
            message: Some("401 unauthorized sk-secret-turn-token".to_owned()),
            ..Default::default()
        };
        let (hint_auth, msg_auth) = sanitize_turn_error_message(&auth_err);
        assert_eq!(hint_auth, DriverErrorHint::AuthInvalid);
        assert!(
            !msg_auth.contains("sk-secret-turn-token"),
            "授权错误含敏感内容"
        );

        let policy_err = CodexTurnError {
            message: Some("request failed".to_owned()),
            additional_details: Some("HTTP 403 forbidden sk-secret-turn-token".to_owned()),
            ..Default::default()
        };
        let (hint_policy, msg_policy) = sanitize_turn_error_message(&policy_err);
        assert_eq!(hint_policy, DriverErrorHint::PolicyRestricted);
        assert!(
            !msg_policy.contains("sk-secret-turn-token"),
            "策略错误含敏感内容"
        );

        let quota_err = CodexTurnError {
            message: Some("upstream error".to_owned()),
            additional_details: None,
            codex_error_info: Some(
                RawValue::from_string(
                    r#"{"code":"usageLimitExceeded","token":"sk-secret-turn-token"}"#.to_owned(),
                )
                .expect("raw"),
            ),
            ..Default::default()
        };
        let (hint_quota, msg_quota) = sanitize_turn_error_message(&quota_err);
        assert_eq!(hint_quota, DriverErrorHint::QuotaExceeded);
        assert!(
            !msg_quota.contains("sk-secret-turn-token"),
            "配额错误含敏感内容"
        );
    }
}
