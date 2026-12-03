//! 标准 ACP（v1/v2）JSON-RPC 2.0 载荷模型与无损扩展编解码。
//!
//! 为防止 `serde` `#[serde(flatten)]` 内部缓冲破坏 `Box<RawValue>` 的原始字面量解析
//! （并避免普通 `serde_json::Value` 将超 `2^53` 大整数舍入为浮点），本模块全部带扩展字段的结构体
//! 均使用显式 `Visitor::visit_map` 与 `SerializeMap` 实现，100% 保真未知字段与大整数字面量词法。

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use crate::error::AcpDriverError;

/// ACP 单行 JSON-RPC 载荷最大允许字节数（`4 MiB`，超越即截断报错防 OOM）。
pub const MAX_ACP_LINE_BYTES: usize = 4 * 1024 * 1024;

/// 平台已纳入兼容范围的标准 ACP 协议主版本。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AcpProtocolGeneration {
    /// ACP v1 标准协议。
    V1,
    /// ACP v2 标准协议（含原生前后台生命周期与子身份扩展）。
    V2,
}

impl AcpProtocolGeneration {
    /// 返回新连接初始化时优先发起协商的最高已声明协议版本。
    #[must_use]
    pub const fn preferred_highest() -> Self {
        Self::V2
    }

    /// 转换为线上协议版本号整数（`1` 或 `2`）。
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        match self {
            Self::V1 => 1,
            Self::V2 => 2,
        }
    }

    /// 从对端返回的整数版本号解析兼容的协议代际；不兼容则返回 `None`。
    #[must_use]
    pub const fn from_u32(version: u32) -> Option<Self> {
        match version {
            1 => Some(Self::V1),
            2 => Some(Self::V2),
            _ => None,
        }
    }
}

/// 克隆包含 `Box<RawValue>` 的扩展字段字典。
#[must_use]
pub fn clone_extra_map(src: &BTreeMap<String, Box<RawValue>>) -> BTreeMap<String, Box<RawValue>> {
    src.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

trait JsonFieldEq {
    fn field_eq(&self, other: &Self) -> bool;
}

impl JsonFieldEq for u32 {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl JsonFieldEq for bool {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl JsonFieldEq for String {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl JsonFieldEq for ClientInfo {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl JsonFieldEq for AgentInfo {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl JsonFieldEq for AcpListedSession {
    fn field_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl JsonFieldEq for Box<RawValue> {
    fn field_eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl<T: JsonFieldEq> JsonFieldEq for Option<T> {
    fn field_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.field_eq(b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl<T: JsonFieldEq> JsonFieldEq for Vec<T> {
    fn field_eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other.iter()).all(|(a, b)| a.field_eq(b))
    }
}

impl JsonFieldEq for BTreeMap<String, Box<RawValue>> {
    fn field_eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .zip(other.iter())
                .all(|((lk, lv), (rk, rv))| lk == rk && lv.get() == rv.get())
    }
}

/// 辅助宏：为带固定已知字段和 `extra: BTreeMap<String, Box<RawValue>>` 的结构体实现无损 JSON 编解码。
///
/// 禁止使用 `#[serde(flatten)]`，逐键直接读取 `Box<RawValue>` 以原样保留超 `2^53` 大整数与未知嵌套结构。
macro_rules! impl_extensible_json_struct {
    (
        $(#[$struct_meta:meta])*
        pub struct $name:ident {
            required {
                $(
                    $(#[$field_meta:meta])*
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
                $(#[$field_meta])*
                pub $req_field: $req_ty,
            )*
            $(
                $(#[$opt_meta])*
                pub $opt_field: Option<$opt_ty>,
            )*
            /// 未知扩展字段原样透传映射（保留原始 JSON 字面量与大数词法）。
            pub extra: BTreeMap<String, Box<RawValue>>,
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
                    $(&& JsonFieldEq::field_eq(&self.$req_field, &other.$req_field))*
                    $(&& JsonFieldEq::field_eq(&self.$opt_field, &other.$opt_field))*
                    && JsonFieldEq::field_eq(&self.extra, &other.extra)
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
                                        if $req_field.is_some() {
                                            return Err(de::Error::duplicate_field($req_wire));
                                        }
                                        $req_field = Some(map.next_value()?);
                                    }
                                )*
                                $(
                                    $opt_wire => {
                                        if $opt_field.is_some() {
                                            return Err(de::Error::duplicate_field($opt_wire));
                                        }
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

/// JSON-RPC 2.0 请求标识（支持整数与字符串）。
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcId {
    /// 非负整数请求编号。
    Number(u64),
    /// 字符串请求标识。
    String(String),
}

/// 客户端信息元数据。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    /// 客户端名称。
    pub name: String,
    /// 客户端版本号。
    pub version: String,
}

impl_extensible_json_struct! {
    /// ACP `initialize` 请求参数。
    #[derive(Debug)]
    pub struct InitializeParams {
        required {
            /// 客户端请求的协议版本号（优先发起 `2`）。
            protocol_version: u32 = "protocolVersion";
        }
        optional {
            /// 客户端标识信息。
            client_info: Option<ClientInfo> = "clientInfo";
            /// 客户端能力声明（原始 JSON 保留扩展）。
            client_capabilities: Option<Box<RawValue>> = "clientCapabilities";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP 对端服务端（Agent）在 `initialize` 中声明的元数据（全可选并无损保真扩展字段）。
    #[derive(Debug)]
    pub struct AgentInfo {
        required {}
        optional {
            /// Agent 内部标识符。
            name: Option<String> = "name";
            /// Agent 人类可读展示标题。
            title: Option<String> = "title";
            /// Agent 版本号（部分第三方适配器如早期 Pi ACP 可能省略，严禁因此误拒连）。
            version: Option<String> = "version";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `initialize` 握手响应结果。
    #[derive(Debug)]
    pub struct InitializeResult {
        required {
            /// 对端确认采用的协议版本号。
            protocol_version: u32 = "protocolVersion";
        }
        optional {
            /// 服务端身份与展示元数据（无损保留未知字段）。
            agent_info: Option<AgentInfo> = "agentInfo";
            /// 服务端能力声明（原始 JSON 保留扩展）。
            agent_capabilities: Option<Box<RawValue>> = "agentCapabilities";
        }
    }
}

/// 连接完成 `initialize` 握手后的脱敏只读协商摘要。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcpNegotiatedInfo {
    /// 最终协商定版的 ACP 协议主版本。
    pub protocol_generation: AcpProtocolGeneration,
    /// 对端可选声明的 `agentInfo`。
    pub agent_info: Option<AgentInfo>,
    /// 服务端是否显式声明支持 `loadSession`。
    pub supports_load_session: bool,
    /// 服务端是否显式声明支持 `session/resume`。
    pub supports_resume_session: bool,
}

impl_extensible_json_struct! {
    /// ACP `session/new` 请求参数。
    #[derive(Debug)]
    pub struct SessionNewParams {
        required {
            /// 会话工作区物理路径。
            cwd: String = "cwd";
        }
        optional {
            /// 可选 MCP 服务器配置列表（原始透传）。
            mcp_servers: Option<Vec<Box<RawValue>>> = "mcpServers";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/new` 响应结果。
    #[derive(Debug)]
    pub struct SessionCreated {
        required {
            /// Harness 原生会话标识。
            session_id: String = "sessionId";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/resume` 请求参数。
    #[derive(Debug)]
    pub struct SessionResumeParams {
        required {
            /// 要恢复的原生会话标识。
            session_id: String = "sessionId";
            /// 关联工作区物理路径。
            cwd: String = "cwd";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/load` 请求参数。
    #[derive(Debug)]
    pub struct SessionLoadParams {
        required {
            /// 要加载重放的原生会话标识。
            session_id: String = "sessionId";
            /// 关联工作区物理路径。
            cwd: String = "cwd";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/resume` 或 `session/load` 成功响应。
    #[derive(Debug)]
    pub struct SessionResumed {
        required {}
        optional {
            /// 恢复后的会话标识（部分实现返回或省略时由请求补齐）。
            session_id: Option<String> = "sessionId";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/prompt` 请求参数。
    #[derive(Debug)]
    pub struct SessionPromptParams {
        required {
            /// 目标会话标识。
            session_id: String = "sessionId";
            /// 提示词内容块数组（原样透传保留结构化附件/文本块）。
            prompt: Vec<Box<RawValue>> = "prompt";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/prompt` 结束响应结果。
    #[derive(Debug)]
    pub struct PromptOutcome {
        required {
            /// 停止原因（如 `"end_turn"`、`"cancelled"`）。
            stop_reason: String = "stopReason";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/cancel` 参数。
    #[derive(Debug)]
    pub struct SessionCancelParams {
        required {
            /// 目标会话标识。
            session_id: String = "sessionId";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/list` 请求参数。
    #[derive(Debug)]
    pub struct SessionListParams {
        required {
            /// 目标工作区物理路径。
            cwd: String = "cwd";
        }
        optional {
            /// 可选分页游标。
            cursor: Option<String> = "cursor";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/list` 返回的单条原生会话概要。
    #[derive(Debug)]
    pub struct AcpListedSession {
        required {
            /// 原生会话标识。
            session_id: String = "sessionId";
        }
        optional {
            /// 关联工作区路径。
            cwd: Option<String> = "cwd";
            /// 可选原生标题。
            title: Option<String> = "title";
            /// 可选最近更新时间。
            updated_at: Option<String> = "updatedAt";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/list` 分页响应结果。
    #[derive(Debug)]
    pub struct SessionListResult {
        required {
            /// 原生会话列表。
            sessions: Vec<AcpListedSession> = "sessions";
        }
        optional {
            /// 下一页分页游标。
            next_cursor: Option<String> = "nextCursor";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/delete` 请求参数。
    #[derive(Debug)]
    pub struct SessionDeleteParams {
        required {
            /// 目标原生会话标识。
            session_id: String = "sessionId";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/delete` 响应结果。
    #[derive(Debug)]
    pub struct SessionDeleteResult {
        required {}
        optional {
            /// 原生删除确认标志（部分实现省略或返回 `true`）。
            deleted: Option<bool> = "deleted";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/update` 下行流式增量通知载荷。
    #[derive(Debug)]
    pub struct AcpUpdateEvent {
        required {
            /// 目标会话标识。
            session_id: String = "sessionId";
            /// 结构化更新体（原样保真原始 JSON 与扩展字段）。
            update: Box<RawValue> = "update";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// Harness 反向发起的 `session/request_permission` 请求载荷。
    #[derive(Debug)]
    pub struct AcpPermissionParams {
        required {
            /// 目标会话标识。
            session_id: String = "sessionId";
            /// 请求审批的工具调用上下文（原样保真）。
            tool_call: Box<RawValue> = "toolCall";
            /// Harness 给出的原始可选审批项数组（原样透传不擅自改写或伪造）。
            options: Vec<Box<RawValue>> = "options";
        }
        optional {}
    }
}

/// 向上层回调提交的完整反向权限审批请求（含 JSON-RPC 请求标识与全部原始载荷）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcpPermissionRequest {
    /// 对端 JSON-RPC 请求 `id`，回送响应时原样匹配。
    pub request_id: JsonRpcId,
    /// 原始 `session/request_permission` 参数体。
    pub params: AcpPermissionParams,
}

/// 权限审批决策结果枚举。
#[derive(Clone, Debug)]
pub enum PermissionDecisionOutcome {
    /// 用户/上层选定授权选项标识（原样 JSON 值，如字符串或数字）。
    Selected {
        /// 与 `options` 中项匹配的原始 `optionId`。
        option_id: Box<RawValue>,
    },
    /// 拒绝或取消本次工具授权请求。
    Cancelled,
}

impl PartialEq for PermissionDecisionOutcome {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Selected { option_id: a }, Self::Selected { option_id: b }) => {
                a.get() == b.get()
            }
            (Self::Cancelled, Self::Cancelled) => true,
            _ => false,
        }
    }
}

impl Eq for PermissionDecisionOutcome {}

impl Serialize for PermissionDecisionOutcome {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Selected { option_id } => {
                map.serialize_entry("outcome", "selected")?;
                map.serialize_entry("optionId", option_id)?;
            }
            Self::Cancelled => {
                map.serialize_entry("outcome", "cancelled")?;
            }
        }
        map.end()
    }
}

/// 回传给 Harness `session/request_permission` 的应答载荷。
#[derive(Clone, Debug)]
pub struct AcpPermissionDecision {
    /// 审批裁决结果。
    pub outcome: PermissionDecisionOutcome,
    /// 可选附加扩展字段。
    pub extra: BTreeMap<String, Box<RawValue>>,
}

impl PartialEq for AcpPermissionDecision {
    fn eq(&self, other: &Self) -> bool {
        self.outcome == other.outcome && JsonFieldEq::field_eq(&self.extra, &other.extra)
    }
}

impl Eq for AcpPermissionDecision {}

impl Serialize for AcpPermissionDecision {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("outcome", &self.outcome)?;
        for (k, v) in &self.extra {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// JSON-RPC 2.0 通用请求信封（出站）。
#[derive(Serialize)]
pub(crate) struct OutgoingRpcRequest<'a, P: Serialize> {
    pub jsonrpc: &'static str,
    pub id: u64,
    pub method: &'a str,
    pub params: &'a P,
}

/// JSON-RPC 2.0 通用通知信封（出站）。
#[derive(Serialize)]
pub(crate) struct OutgoingRpcNotification<'a, P: Serialize> {
    pub jsonrpc: &'static str,
    pub method: &'a str,
    pub params: &'a P,
}

/// JSON-RPC 2.0 通用成功响应信封（出站，用于回送反向请求）。
#[derive(Serialize)]
pub(crate) struct OutgoingRpcResponse<'a, R: Serialize> {
    pub jsonrpc: &'static str,
    pub id: &'a JsonRpcId,
    pub result: &'a R,
}

/// JSON-RPC 2.0 通用错误响应信封（出站）。
#[derive(Serialize)]
pub(crate) struct OutgoingRpcErrorResponse<'a> {
    pub jsonrpc: &'static str,
    pub id: &'a JsonRpcId,
    pub error: RpcErrorObject<'a>,
}

#[derive(Serialize)]
pub(crate) struct RpcErrorObject<'a> {
    pub code: i64,
    pub message: &'a str,
}

/// JSON-RPC 2.0 标准错误码常量：方法不存在。
pub(crate) const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;

/// 入站 JSON-RPC 2.0 错误对象。
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct IncomingRpcError {
    pub code: i64,
    pub message: String,
}

/// 入站 JSON-RPC 2.0 原始帧中间结构体（仅识别顶层信封键）。
#[derive(Deserialize)]
struct RawIncomingRpcFrame {
    #[serde(default)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Option<JsonRpcId>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Option<Box<RawValue>>,
    #[serde(default)]
    result: Option<Box<RawValue>>,
    #[serde(default)]
    error: Option<IncomingRpcError>,
}

/// 分类后的入站 JSON-RPC 2.0 消息。
#[derive(Debug)]
pub(crate) enum IncomingRpcMessage {
    Response {
        id: JsonRpcId,
        outcome: Result<Box<RawValue>, IncomingRpcError>,
    },
    Request {
        id: JsonRpcId,
        method: String,
        params: Option<Box<RawValue>>,
    },
    Notification {
        method: String,
        params: Option<Box<RawValue>>,
    },
}

/// 解析单行 UTF-8 JSON-RPC 2.0 报文。
pub(crate) fn parse_incoming_rpc_line(line: &[u8]) -> Result<IncomingRpcMessage, AcpDriverError> {
    let raw: RawIncomingRpcFrame =
        serde_json::from_slice(line).map_err(|_| AcpDriverError::InvalidPayload {
            context: "无法解析 JSON-RPC 2.0 行报文",
        })?;
    if raw.jsonrpc.as_deref() != Some("2.0") {
        return Err(AcpDriverError::InvalidPayload {
            context: "缺少或非法的 jsonrpc \"2.0\" 版本声明",
        });
    }
    match (raw.id, raw.method) {
        (Some(id), Some(method)) => Ok(IncomingRpcMessage::Request {
            id,
            method,
            params: raw.params,
        }),
        (None, Some(method)) => Ok(IncomingRpcMessage::Notification {
            method,
            params: raw.params,
        }),
        (Some(id), None) => {
            if let Some(err) = raw.error {
                Ok(IncomingRpcMessage::Response {
                    id,
                    outcome: Err(err),
                })
            } else if let Some(result) = raw.result {
                Ok(IncomingRpcMessage::Response {
                    id,
                    outcome: Ok(result),
                })
            } else {
                Err(AcpDriverError::InvalidPayload {
                    context: "JSON-RPC 响应既无 result 也无 error",
                })
            }
        }
        (None, None) => Err(AcpDriverError::InvalidPayload {
            context: "JSON-RPC 帧既无 id 也无 method",
        }),
    }
}
