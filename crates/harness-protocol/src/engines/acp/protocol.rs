//! 标准 ACP（v1/v2）JSON-RPC 2.0 载荷模型与无损扩展编解码。
//!
//! 为防止 `serde` `#[serde(flatten)]` 内部缓冲破坏 `Box<RawValue>` 的原始字面量解析
//! （并避免普通 `serde_json::Value` 将超 `2^53` 大整数舍入为浮点），本模块全部带扩展字段的结构体
//! 均使用显式 `Visitor::visit_map` 与 `SerializeMap` 实现，100% 保真未知字段与大整数字面量词法。

use std::collections::BTreeMap;
use std::fmt;

pub mod session_modes;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;
use tokio_util::sync::CancellationToken;

use crate::error::DriverError;
use crate::transport::framing::MAX_FRAME_BYTES;
use crate::transport::router::{RpcCorrelationId, WireDialect, WireEnvelopeCodec};

/// ACP 单行 JSON-RPC 载荷最大允许字节数（`4 MiB`，超越即截断报错防 OOM）。
pub const MAX_ACP_LINE_BYTES: usize = MAX_FRAME_BYTES;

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
            $(local {
                $(
                    $(#[$local_meta:meta])*
                    $local_field:ident : $local_ty:ty ;
                )*
            })?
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
            $($(
                $(#[$local_meta])*
                pub $local_field: $local_ty,
            )*)?
            /// 未知扩展字段原样透传映射（保留原始 JSON 字面量与大数词法）。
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
                    $($($local_field: self.$local_field,)*)?
                    extra: clone_extra_map(&self.extra),
                }
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                true
                    $(&& JsonFieldEq::field_eq(&self.$req_field, &other.$req_field))*
                    $(&& JsonFieldEq::field_eq(&self.$opt_field, &other.$opt_field))*
                    $($(&& self.$local_field == other.$local_field)*)?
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
                            $($($local_field: <$local_ty>::default(),)*)?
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
#[derive(Clone, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcId {
    /// 非负整数请求编号。
    Number(u64),
    /// 负整数请求编号。
    NegativeNumber(i64),
    /// 字符串请求标识。
    String(String),
}

impl fmt::Debug for JsonRpcId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Number(_) => "Number",
            Self::NegativeNumber(_) => "NegativeNumber",
            Self::String(_) => "String",
        })
    }
}

impl From<&JsonRpcId> for RpcCorrelationId {
    fn from(id: &JsonRpcId) -> Self {
        match id {
            JsonRpcId::Number(v) => Self::U64(*v),
            JsonRpcId::NegativeNumber(v) => Self::I64(*v),
            JsonRpcId::String(s) => Self::Str(Box::from(s.as_str())),
        }
    }
}

/// 客户端信息元数据。
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    /// 客户端名称。
    pub name: String,
    /// 客户端版本号。
    pub version: String,
}

impl fmt::Debug for ClientInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientInfo").finish_non_exhaustive()
    }
}

impl_extensible_json_struct! {
    /// ACP `initialize` 请求参数。
    pub struct InitializeParams {
        required {
            /// 客户端请求的协议版本号（优先发起 `2`）。
            protocol_version: u32 = "protocolVersion";
        }
        optional {
            /// 客户端标识信息。
            client_info: Option<ClientInfo> = "info";
            /// 客户端能力声明（原始 JSON 保留扩展）。
            client_capabilities: Option<Box<RawValue>> = "capabilities";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP 对端服务端（Agent）在 `initialize` 中声明的元数据（全可选并无损保真扩展字段）。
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

/// ACP `initialize` 握手响应，按协商版本提取信息和能力。
#[derive(Clone)]
pub struct InitializeResult {
    /// 对端确认采用的协议版本号。
    pub protocol_version: u32,
    /// 对端实现信息及其扩展。
    pub agent_info: Option<Box<RawValue>>,
    /// 对端声明的原始能力对象。
    pub agent_capabilities: Option<Box<RawValue>>,
    /// 未知扩展字段的原始 JSON 数据。
    pub extra: BTreeMap<String, Box<RawValue>>,
}

impl fmt::Debug for InitializeResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InitializeResult")
            .field("extra_count", &self.extra.len())
            .finish_non_exhaustive()
    }
}

impl InitializeResult {
    fn wire_keys(protocol_version: u32) -> (&'static str, &'static str) {
        match AcpProtocolGeneration::from_u32(protocol_version) {
            Some(AcpProtocolGeneration::V1) => ("agentInfo", "agentCapabilities"),
            _ => ("info", "capabilities"),
        }
    }
}

impl PartialEq for InitializeResult {
    fn eq(&self, other: &Self) -> bool {
        self.protocol_version == other.protocol_version
            && self.agent_info.field_eq(&other.agent_info)
            && self.agent_capabilities.field_eq(&other.agent_capabilities)
            && self.extra.field_eq(&other.extra)
    }
}

impl Eq for InitializeResult {}

impl Serialize for InitializeResult {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (info_key, capabilities_key) = Self::wire_keys(self.protocol_version);
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("protocolVersion", &self.protocol_version)?;
        if let Some(info) = &self.agent_info {
            map.serialize_entry(info_key, info)?;
        }
        if let Some(capabilities) = &self.agent_capabilities {
            map.serialize_entry(capabilities_key, capabilities)?;
        }
        for (key, value) in &self.extra {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for InitializeResult {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        impl_extensible_json_struct! {
            pub struct WireInitializeResult {
                required { protocol_version: u32 = "protocolVersion"; }
                optional {}
            }
        }
        let WireInitializeResult {
            protocol_version,
            mut extra,
        } = WireInitializeResult::deserialize(deserializer)?;
        let (info_key, capabilities_key) = Self::wire_keys(protocol_version);
        let agent_info = extra.remove(info_key).filter(|value| value.get() != "null");
        let agent_capabilities = extra
            .remove(capabilities_key)
            .filter(|value| value.get() != "null");
        Ok(Self {
            protocol_version,
            agent_info,
            agent_capabilities,
            extra,
        })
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
    /// 服务端是否显式声明支持 `session/list`（对应控制面外部原生会话列举能力）。
    pub supports_list_sessions: bool,
}

/// 对端在 `initialize` 中协商声明的 `promptCapabilities` 只读能力摘要。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcpPromptCapabilities {
    /// 是否支持在提示词中内联光栅图 `image` 块。
    pub image: bool,
    /// 是否支持内嵌文本上下文 `resource` 块。
    pub embedded_context: bool,
    /// 是否支持标准资源链接 `resource_link` 块（省略 `promptCapabilities` 时按基线默认为 `true`）。
    pub resource_link: bool,
}

impl Default for AcpPromptCapabilities {
    fn default() -> Self {
        Self {
            image: false,
            embedded_context: false,
            resource_link: true,
        }
    }
}

impl AcpPromptCapabilities {
    /// 从 `initialize` 响应解析对端声明的提示词内容块能力。
    ///
    /// 优先读取 `result.agent_capabilities`，缺失时回退至 `result.extra["agentCapabilities"]`；
    /// 缺失或非布尔字段维持 [`Default`] 基线（`image = false`、`embedded_context = false`、`resource_link = true`）。
    #[must_use]
    pub fn from_initialize(result: &InitializeResult) -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct AgentCapsProbe<'a> {
            #[serde(borrow)]
            prompt_capabilities: Option<&'a RawValue>,
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PromptCapsProbe<'a> {
            #[serde(borrow)]
            image: Option<&'a RawValue>,
            #[serde(borrow)]
            embedded_context: Option<&'a RawValue>,
            #[serde(borrow)]
            resource_link: Option<&'a RawValue>,
        }

        let mut caps = Self::default();
        let raw_agent_caps = result
            .agent_capabilities
            .as_deref()
            .or_else(|| result.extra.get("agentCapabilities").map(Box::as_ref));
        let Some(raw_agent_caps) = raw_agent_caps else {
            return caps;
        };
        let Ok(agent_caps) = serde_json::from_str::<AgentCapsProbe<'_>>(raw_agent_caps.get())
        else {
            return caps;
        };
        let Some(raw_prompt_caps) = agent_caps.prompt_capabilities else {
            return caps;
        };
        if !raw_prompt_caps.get().starts_with('{') {
            return caps;
        }
        let Ok(prompt_caps) = serde_json::from_str::<PromptCapsProbe<'_>>(raw_prompt_caps.get())
        else {
            return caps;
        };
        if let Some(val) = parse_strict_bool_raw(prompt_caps.image) {
            caps.image = val;
        }
        if let Some(val) = parse_strict_bool_raw(prompt_caps.embedded_context) {
            caps.embedded_context = val;
        }
        if let Some(val) = parse_strict_bool_raw(prompt_caps.resource_link) {
            caps.resource_link = val;
        }
        caps
    }
}

fn parse_strict_bool_raw(raw: Option<&RawValue>) -> Option<bool> {
    match raw?.get() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl_extensible_json_struct! {
    /// ACP `session/new` 请求参数。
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
    pub struct PromptOutcome {
        required {
            /// 停止原因（如 `"end_turn"`、`"cancelled"`）。
            stop_reason: String = "stopReason";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP v2 `session/prompt` 插入确认。
    pub struct PromptAccepted {
        required {
            /// Agent 为已插入消息分配的标识。
            message_id: String = "messageId";
        }
        optional {}
    }
}

/// 按协商版本返回提示词 RPC 的结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AcpPromptResponse {
    /// ACP v1 回合终态。
    Finished(PromptOutcome),
    /// ACP v2 插入确认，前台终态由后续状态通知交付。
    Inserted(PromptAccepted),
}

impl_extensible_json_struct! {
    /// ACP `session/cancel` 参数。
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
    pub struct SessionDeleteResult {
        required {}
        optional {
            /// 原生删除确认标志（部分实现省略或返回 `true`）。
            deleted: Option<bool> = "deleted";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/set_mode` 请求参数。
    pub struct SessionSetModeParams {
        required {
            /// 目标原生会话标识。
            session_id: String = "sessionId";
            /// 目标权限模式标识。
            mode_id: String = "modeId";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/set_mode` 成功响应结果（全可选且无损透传未知字段）。
    #[derive(Default)]
    pub struct SessionSetModeResult {
        required {}
        optional {
            /// 服务端回显确认的当前模式标识。
            current_mode_id: Option<String> = "currentModeId";
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/set_model` 请求参数。
    pub struct SessionSetModelParams {
        required {
            /// 目标原生会话标识。
            session_id: String = "sessionId";
            /// 目标模型标识。
            model_id: String = "modelId";
        }
        optional {}
    }
}

impl_extensible_json_struct! {
    /// ACP `session/set_model` 成功响应结果（全可选且无损透传未知字段）。
    #[derive(Default)]
    pub struct SessionSetModelResult {
        required {}
        optional {
            /// 服务端回显确认的当前模型标识。
            current_model_id: Option<String> = "currentModelId";
        }
    }
}

/// 从标准 ACP 握手或会话建连响应中只读提取出的权限模式候选条目。
#[derive(Clone, Eq, PartialEq)]
pub struct AcpSessionModeOption {
    /// 模式唯一标识（供 `session/set_mode` 回传）。
    pub id: String,
    /// 展示名称。
    pub label: String,
    /// 可选说明。
    pub description: Option<String>,
}

impl fmt::Debug for AcpSessionModeOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpSessionModeOption")
            .field("has_description", &self.description.is_some())
            .finish_non_exhaustive()
    }
}

/// 从标准 ACP `initialize` 或 `session/new`/`session/resume`/`session/load` 只读提取的模型与模式枚举。
#[derive(Clone, Default, Eq, PartialEq)]
pub struct AcpDiscoveredSessionConfig {
    /// 候选模型标识列表（按出现顺序去重）。
    pub models: Vec<String>,
    /// 对端建议的默认模型标识。
    pub default_model: Option<String>,
    /// 候选权限模式列表（按 `id` 去重）。
    pub modes: Vec<AcpSessionModeOption>,
    /// 对端建议的默认权限模式标识。
    pub default_mode: Option<String>,
}

impl fmt::Debug for AcpDiscoveredSessionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpDiscoveredSessionConfig")
            .field("model_count", &self.models.len())
            .field("mode_count", &self.modes.len())
            .finish_non_exhaustive()
    }
}

impl AcpDiscoveredSessionConfig {
    /// 从 `initialize` 响应只读提取可选模型与模式声明（零破坏原 `extra` / `agent_capabilities`）。
    #[must_use]
    pub fn from_initialize(result: &InitializeResult) -> Self {
        let mut discovered = Self::from_session_extra(&result.extra);
        let raw_caps = result
            .agent_capabilities
            .as_deref()
            .or_else(|| result.extra.get("agentCapabilities").map(Box::as_ref));
        if let Some(raw_caps) = raw_caps
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_caps.get())
            && let Some(obj) = val.as_object()
        {
            let mut from_caps = Self::default();
            if let Some(modes_val) = obj.get("modes") {
                parse_modes_value(modes_val, &mut from_caps);
            }
            if let Some(models_val) = obj.get("models") {
                parse_models_value(models_val, &mut from_caps);
            }
            if from_caps.default_model.is_none()
                && let Some(dm) = obj.get("defaultModel").and_then(non_empty_trimmed_json_str)
            {
                from_caps.default_model = Some(dm);
            }
            if from_caps.default_mode.is_none()
                && let Some(dm) = obj.get("defaultMode").and_then(non_empty_trimmed_json_str)
            {
                from_caps.default_mode = Some(dm);
            }
            discovered = from_caps.merge_with(&discovered);
        }
        discovered
    }

    /// 从 `session/new` / `session/resume` / `session/load` 的 `extra` 借用只读提取 `modes` 与 `models`。
    #[must_use]
    pub fn from_session_extra(extra: &BTreeMap<String, Box<RawValue>>) -> Self {
        let mut out = Self::default();
        if let Some(raw_modes) = extra.get("modes")
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_modes.get())
        {
            parse_modes_value(&val, &mut out);
        }
        if let Some(raw_models) = extra.get("models")
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_models.get())
        {
            parse_models_value(&val, &mut out);
        }
        if out.default_model.is_none()
            && let Some(raw_dm) = extra.get("defaultModel")
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_dm.get())
        {
            out.default_model = non_empty_trimmed_json_str(&val);
        }
        if out.default_mode.is_none()
            && let Some(raw_dm) = extra.get("defaultMode")
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_dm.get())
        {
            out.default_mode = non_empty_trimmed_json_str(&val);
        }
        out
    }

    /// 合并两个发现结果（优先采用 `override_cfg` 中的非空列表与默认值）。
    #[must_use]
    pub fn merge_with(&self, override_cfg: &Self) -> Self {
        Self {
            models: if override_cfg.models.is_empty() {
                self.models.clone()
            } else {
                override_cfg.models.clone()
            },
            default_model: override_cfg
                .default_model
                .clone()
                .or_else(|| self.default_model.clone()),
            modes: if override_cfg.modes.is_empty() {
                self.modes.clone()
            } else {
                override_cfg.modes.clone()
            },
            default_mode: override_cfg
                .default_mode
                .clone()
                .or_else(|| self.default_mode.clone()),
        }
    }
}

fn non_empty_trimmed_json_str(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn push_unique_model(out: &mut Vec<String>, candidate: String) {
    if !out.iter().any(|existing| existing == &candidate) {
        out.push(candidate);
    }
}

fn push_unique_mode(out: &mut Vec<AcpSessionModeOption>, candidate: AcpSessionModeOption) {
    if !out.iter().any(|existing| existing.id == candidate.id) {
        out.push(candidate);
    }
}

fn parse_modes_value(val: &serde_json::Value, out: &mut AcpDiscoveredSessionConfig) {
    let arr = match val {
        serde_json::Value::Object(obj) => {
            if out.default_mode.is_none() {
                out.default_mode = obj
                    .get("currentModeId")
                    .or_else(|| obj.get("defaultModeId"))
                    .and_then(non_empty_trimmed_json_str);
            }
            obj.get("availableModes")
                .or_else(|| obj.get("modes"))
                .and_then(serde_json::Value::as_array)
        }
        serde_json::Value::Array(items) => Some(items),
        _ => None,
    };
    let Some(items) = arr else {
        return;
    };
    for item in items {
        match item {
            serde_json::Value::String(raw_id) => {
                let id = raw_id.trim();
                if !id.is_empty() {
                    push_unique_mode(
                        &mut out.modes,
                        AcpSessionModeOption {
                            id: id.to_owned(),
                            label: id.to_owned(),
                            description: None,
                        },
                    );
                }
            }
            serde_json::Value::Object(map) => {
                let Some(id) = map
                    .get("id")
                    .or_else(|| map.get("modeId"))
                    .and_then(non_empty_trimmed_json_str)
                else {
                    continue;
                };
                let label = map
                    .get("name")
                    .or_else(|| map.get("label"))
                    .and_then(non_empty_trimmed_json_str)
                    .unwrap_or_else(|| id.clone());
                let description = map.get("description").and_then(non_empty_trimmed_json_str);
                push_unique_mode(
                    &mut out.modes,
                    AcpSessionModeOption {
                        id,
                        label,
                        description,
                    },
                );
            }
            _ => {}
        }
    }
}

fn parse_models_value(val: &serde_json::Value, out: &mut AcpDiscoveredSessionConfig) {
    let arr = match val {
        serde_json::Value::Object(obj) => {
            if out.default_model.is_none() {
                out.default_model = obj
                    .get("currentModelId")
                    .or_else(|| obj.get("defaultModelId"))
                    .and_then(non_empty_trimmed_json_str);
            }
            obj.get("availableModels")
                .or_else(|| obj.get("models"))
                .and_then(serde_json::Value::as_array)
        }
        serde_json::Value::Array(items) => Some(items),
        _ => None,
    };
    let Some(items) = arr else {
        return;
    };
    for item in items {
        match item {
            serde_json::Value::String(raw_id) => {
                let id = raw_id.trim();
                if !id.is_empty() {
                    push_unique_model(&mut out.models, id.to_owned());
                }
            }
            serde_json::Value::Object(map) => {
                let Some(id) = map
                    .get("modelId")
                    .or_else(|| map.get("id"))
                    .or_else(|| map.get("model"))
                    .and_then(non_empty_trimmed_json_str)
                else {
                    continue;
                };
                push_unique_model(&mut out.models, id);
            }
            _ => {}
        }
    }
}

impl_extensible_json_struct! {
    /// ACP `session/update` 下行流式增量通知载荷。
    pub struct AcpUpdateEvent {
        required {
            /// 目标会话标识。
            session_id: String = "sessionId";
            /// 结构化更新体（原样保真原始 JSON 与扩展字段）。
            update: Box<RawValue> = "update";
        }
        optional {}
        local {
            /// 此通知是否在首个有效的会话建立响应之后到达（仅本地元数据）。
            after_session_established: bool;
        }
    }
}

impl_extensible_json_struct! {
    /// Harness 反向发起的 `session/request_permission` 请求载荷。
    pub struct AcpPermissionParams {
        required {
            /// 目标会话标识。
            session_id: String = "sessionId";
            /// Harness 给出的原始可选审批项数组（原样透传不擅自改写或伪造）。
            options: Vec<Box<RawValue>> = "options";
        }
        optional {
            /// ACP v1 工具调用上下文。
            tool_call: Option<Box<RawValue>> = "toolCall";
            /// ACP v2 权限请求的展示标题。
            title: Option<String> = "title";
            /// ACP v2 权限请求主体及其原始扩展。
            subject: Option<Box<RawValue>> = "subject";
        }
    }
}

impl AcpPermissionParams {
    pub(crate) fn parse(
        raw: &RawValue,
        generation: AcpProtocolGeneration,
    ) -> Result<Self, serde_json::Error> {
        match generation {
            AcpProtocolGeneration::V1 => {
                impl_extensible_json_struct! {
                    pub struct V1PermissionParams {
                        required {
                            session_id: String = "sessionId";
                            options: Vec<Box<RawValue>> = "options";
                        }
                        optional { tool_call: Option<Box<RawValue>> = "toolCall"; }
                    }
                }
                let v1: V1PermissionParams = serde_json::from_str(raw.get())?;
                Ok(Self {
                    session_id: v1.session_id,
                    options: v1.options,
                    tool_call: v1.tool_call,
                    title: None,
                    subject: None,
                    extra: v1.extra,
                })
            }
            AcpProtocolGeneration::V2 => {
                let mut v2: Self = serde_json::from_str(raw.get())?;
                if v2.title.is_none() {
                    return Err(de::Error::missing_field("title"));
                }
                if let Some(tool_call) = v2.tool_call.take() {
                    v2.extra.insert("toolCall".to_owned(), tool_call);
                }
                Ok(v2)
            }
        }
    }

    /// 返回 ACP v1 或 ACP v2 权限请求携带的原始工具调用上下文。
    #[must_use]
    pub fn tool_call(&self) -> Option<&RawValue> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Subject<'a> {
            #[serde(rename = "type", borrow)]
            kind: std::borrow::Cow<'a, str>,
            #[serde(borrow)]
            tool_call: Option<&'a RawValue>,
        }

        if let Some(tool_call) = &self.tool_call {
            return Some(tool_call);
        }
        let subject: Subject<'_> = serde_json::from_str(self.subject.as_ref()?.get()).ok()?;
        (subject.kind == "tool_call")
            .then_some(subject.tool_call)
            .flatten()
    }
}

/// 向上层回调提交的完整反向权限审批请求（含 JSON-RPC 请求标识与全部原始载荷）。
pub struct AcpPermissionRequest {
    /// 对端 JSON-RPC 请求 `id`，回送响应时原样匹配。
    pub request_id: JsonRpcId,
    /// 原始 `session/request_permission` 参数体。
    pub params: AcpPermissionParams,
    /// 观察当前反向请求的取消信号。
    pub cancellation: CancellationToken,
    /// 回调决定成功提交到出站队列时为 `true`，取消或提交失败时为 `false`。
    /// 通道关闭也表示决定未提交。接收端须移交给独立任务等待，回调本身须先返回决定。
    pub response_committed: tokio::sync::oneshot::Receiver<bool>,
}

impl fmt::Debug for AcpPermissionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpPermissionRequest")
            .finish_non_exhaustive()
    }
}

/// 权限审批决策结果枚举。
#[derive(Clone)]
pub enum PermissionDecisionOutcome {
    /// 用户/上层选定授权选项标识（原样 JSON 值，如字符串或数字）。
    Selected {
        /// 与 `options` 中项匹配的原始 `optionId`。
        option_id: Box<RawValue>,
    },
    /// 拒绝或取消本次工具授权请求。
    Cancelled,
}

impl fmt::Debug for PermissionDecisionOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Selected { .. } => "Selected",
            Self::Cancelled => "Cancelled",
        })
    }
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
#[derive(Clone)]
pub struct AcpPermissionDecision {
    /// 审批裁决结果。
    pub outcome: PermissionDecisionOutcome,
    /// 可选附加扩展字段。
    pub extra: BTreeMap<String, Box<RawValue>>,
}

impl fmt::Debug for AcpPermissionDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AcpPermissionDecision")
            .field("outcome", &self.outcome)
            .field("extra_count", &self.extra.len())
            .finish_non_exhaustive()
    }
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
    jsonrpc: &'static str,
    id: u64,
    method: &'a str,
    params: &'a P,
}

impl<'a, P: Serialize> OutgoingRpcRequest<'a, P> {
    pub(super) fn new(id: u64, method: &'a str, params: &'a P) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            method,
            params,
        }
    }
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
#[derive(Clone, Deserialize)]
pub struct IncomingRpcError {
    /// JSON-RPC 错误码。
    pub code: i64,
    /// 对端返回的原始错误描述。
    #[serde(default, rename = "message")]
    pub message: String,
}

impl fmt::Debug for IncomingRpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IncomingRpcError").finish_non_exhaustive()
    }
}

/// 入站 JSON-RPC 2.0 原始帧中间结构体（仅识别顶层信封键）。
#[derive(Deserialize)]
struct RawIncomingRpcFrame {
    #[serde(default)]
    jsonrpc: Option<String>,
    #[serde(default, deserialize_with = "present_raw")]
    id: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_raw")]
    method: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_raw")]
    params: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_raw")]
    result: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present_raw")]
    error: Option<Box<RawValue>>,
}

fn present_raw<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(deserializer).map(Some)
}

/// 分类后的入站 JSON-RPC 2.0 消息。
pub enum IncomingRpcMessage {
    /// JSON-RPC 响应。
    Response {
        /// 关联请求 ID。
        id: JsonRpcId,
        /// 原始成功载荷或错误对象。
        outcome: Result<Box<RawValue>, IncomingRpcError>,
    },
    /// 对端发起的反向请求。
    Request {
        /// 对端请求 ID。
        id: JsonRpcId,
        /// 方法名称。
        method: String,
        /// 可选参数体。
        params: Option<Box<RawValue>>,
    },
    /// 单向通知。
    Notification {
        /// 方法名称。
        method: String,
        /// 可选参数体。
        params: Option<Box<RawValue>>,
    },
    /// 无法关联请求 ID 的错误响应。
    UncorrelatedError,
}

impl fmt::Debug for IncomingRpcMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Response { outcome, .. } => f
                .debug_struct("Response")
                .field("is_error", &outcome.is_err())
                .finish_non_exhaustive(),
            Self::Request { .. } => f.write_str("Request"),
            Self::Notification { .. } => f.write_str("Notification"),
            Self::UncorrelatedError => f.write_str("UncorrelatedError"),
        }
    }
}

/// 标准 ACP JSON-RPC 2.0 传输信封编解码器（严格拒收空行）。
pub struct StandardAcpCodec;

impl WireEnvelopeCodec for StandardAcpCodec {
    const ALLOW_BLANK_LINES: bool = WireDialect::StandardJsonRpc2.allow_blank_lines();
    type IncomingMessage = IncomingRpcMessage;

    fn parse_line(line: &[u8]) -> Result<Self::IncomingMessage, DriverError> {
        parse_incoming_rpc_line(line)
    }
}

/// 解析单行 UTF-8 JSON-RPC 2.0 报文。
pub(crate) fn parse_incoming_rpc_line(line: &[u8]) -> Result<IncomingRpcMessage, DriverError> {
    let invalid = || DriverError::InvalidPayload {
        context: "无法解析 JSON-RPC 2.0 行报文",
    };
    if line.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid());
    }
    let raw: RawIncomingRpcFrame = serde_json::from_slice(line).map_err(|_| invalid())?;
    if raw.jsonrpc.as_deref() != Some("2.0") {
        return Err(DriverError::InvalidPayload {
            context: "缺少或非法的 jsonrpc \"2.0\" 版本声明",
        });
    }
    let id: Option<Option<JsonRpcId>> = raw
        .id
        .map(|id| serde_json::from_str(id.get()).map_err(|_| invalid()))
        .transpose()?;
    match (id, raw.method, raw.params, raw.result, raw.error) {
        (id, Some(method), params, None, None) => {
            let method = serde_json::from_str(method.get()).map_err(|_| invalid())?;
            if params
                .as_ref()
                .is_some_and(|params| !params.get().starts_with(['{', '[']))
            {
                return Err(invalid());
            }
            match id {
                Some(Some(id)) => Ok(IncomingRpcMessage::Request { id, method, params }),
                None => Ok(IncomingRpcMessage::Notification { method, params }),
                Some(None) => Err(invalid()),
            }
        }
        (Some(Some(id)), None, None, Some(result), None) => Ok(IncomingRpcMessage::Response {
            id,
            outcome: Ok(result),
        }),
        (Some(id), None, None, None, Some(error)) if error.get().starts_with('{') => {
            let error = serde_json::from_str(error.get()).map_err(|_| invalid())?;
            match id {
                Some(id) => Ok(IncomingRpcMessage::Response {
                    id,
                    outcome: Err(error),
                }),
                None => Ok(IncomingRpcMessage::UncorrelatedError),
            }
        }
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_capabilities_parse_baseline_v2_v1_fallback_and_malformed() {
        // 缺失 capabilities 时默认基线：仅开启 resource_link。
        let missing: InitializeResult =
            serde_json::from_str(r#"{"protocolVersion":2}"#).expect("parse minimal");
        assert_eq!(
            AcpPromptCapabilities::from_initialize(&missing),
            AcpPromptCapabilities {
                image: false,
                embedded_context: false,
                resource_link: true,
            }
        );

        // v2 capabilities.promptCapabilities 完整解析。
        let v2: InitializeResult = serde_json::from_str(
            r#"{
                "protocolVersion": 2,
                "capabilities": {
                    "promptCapabilities": {
                        "image": true,
                        "embeddedContext": true,
                        "resourceLink": false
                    }
                }
            }"#,
        )
        .expect("parse v2");
        assert_eq!(
            AcpPromptCapabilities::from_initialize(&v2),
            AcpPromptCapabilities {
                image: true,
                embedded_context: true,
                resource_link: false,
            }
        );

        // v1 及回退 agentCapabilities.promptCapabilities，同时容忍非法类型字段。
        let fallback_and_mixed: InitializeResult = serde_json::from_str(
            r#"{
                "protocolVersion": 2,
                "agentCapabilities": {
                    "promptCapabilities": {
                        "image": "yes",
                        "embeddedContext": true,
                        "resourceLink": 0
                    }
                }
            }"#,
        )
        .expect("parse fallback");
        assert_eq!(
            AcpPromptCapabilities::from_initialize(&fallback_and_mixed),
            AcpPromptCapabilities {
                image: false,
                embedded_context: true,
                resource_link: true,
            }
        );
    }

    #[test]
    fn discovered_session_config_extracts_modes_models_without_mutating_extra_or_big_ints() {
        let init: InitializeResult = serde_json::from_str(
            r#"{
                "protocolVersion": 2,
                "capabilities": {
                    "models": {
                        "currentModelId": "gemini-3.1-pro",
                        "availableModels": [
                            {"modelId": "gemini-3.1-pro", "name": "Gemini 3.1 Pro"},
                            {"modelId": "gemini-3-flash", "name": "Gemini 3 Flash"}
                        ]
                    },
                    "modes": {
                        "currentModeId": "default",
                        "availableModes": [
                            {"id": "default", "name": "标准审批", "description": "需要确认"},
                            {"id": "bypassPermissions", "name": "完全跳过"}
                        ]
                    }
                }
            }"#,
        )
        .expect("init");
        let init_cfg = AcpDiscoveredSessionConfig::from_initialize(&init);
        assert_eq!(init_cfg.models, vec!["gemini-3.1-pro", "gemini-3-flash"]);
        assert_eq!(init_cfg.default_model.as_deref(), Some("gemini-3.1-pro"));
        assert_eq!(init_cfg.modes.len(), 2);
        assert_eq!(init_cfg.modes[1].id, "bypassPermissions");
        assert_eq!(init_cfg.default_mode.as_deref(), Some("default"));

        let created: SessionCreated = serde_json::from_str(
            r#"{
                "sessionId": "acp-s-1",
                "modes": {
                    "currentModeId": "plan",
                    "availableModes": [
                        {"id": "plan", "name": "只读规划"},
                        {"id": "plan", "name": "重复忽略"},
                        {"id": "accept-edits", "label": "自动编辑"}
                    ]
                },
                "models": ["gemini-3.1-pro", "gemini-3-flash", "gemini-3.1-pro"],
                "bigCounter": 900719925474099312345,
                "unknownNested": {"keep": true}
            }"#,
        )
        .expect("created");
        let sess_cfg = AcpDiscoveredSessionConfig::from_session_extra(&created.extra);
        assert_eq!(sess_cfg.models, vec!["gemini-3.1-pro", "gemini-3-flash"]);
        assert_eq!(sess_cfg.modes.len(), 2);
        assert_eq!(sess_cfg.modes[0].id, "plan");
        assert_eq!(sess_cfg.modes[1].label, "自动编辑");
        assert_eq!(sess_cfg.default_mode.as_deref(), Some("plan"));

        let merged = init_cfg.merge_with(&sess_cfg);
        assert_eq!(merged.default_mode.as_deref(), Some("plan"));
        assert_eq!(merged.default_model.as_deref(), Some("gemini-3.1-pro"));

        // 原 extra 与超 53 位大整数字面量必须 100% 原样保留。
        let re_encoded = serde_json::to_string(&created).expect("encode");
        assert!(
            re_encoded.contains("900719925474099312345"),
            "会话配置丢失大整数"
        );
        let re_val: serde_json::Value =
            serde_json::from_str(&re_encoded).expect("parse re-encoded");
        assert!(
            re_val["unknownNested"] == serde_json::json!({"keep": true}),
            "未知嵌套配置改变"
        );
        assert!(created.extra.contains_key("modes"));
        assert!(created.extra.contains_key("models"));

        // 畸形结构不 panic 且缺 modes 时返回空列表。
        let malformed: SessionResumed = serde_json::from_str(
            r#"{"sessionId": "acp-pi-1", "modes": 12345, "models": {"availableModels": [{"modelId": " "}]}}"#,
        )
        .expect("malformed");
        let pi_cfg = AcpDiscoveredSessionConfig::from_session_extra(&malformed.extra);
        assert!(pi_cfg.modes.is_empty());
        assert!(pi_cfg.models.is_empty());
        assert_eq!(pi_cfg.default_mode, None);

        // set_mode / set_model 线格式校验。
        let set_mode = serde_json::to_value(&SessionSetModeParams {
            session_id: "s-1".to_owned(),
            mode_id: "plan".to_owned(),
            extra: BTreeMap::new(),
        })
        .expect("set_mode");
        assert_eq!(
            set_mode,
            serde_json::json!({"sessionId": "s-1", "modeId": "plan"})
        );

        let set_model = serde_json::to_value(&SessionSetModelParams {
            session_id: "s-1".to_owned(),
            model_id: "gemini-3-flash".to_owned(),
            extra: BTreeMap::new(),
        })
        .expect("set_model");
        assert_eq!(
            set_model,
            serde_json::json!({"sessionId": "s-1", "modelId": "gemini-3-flash"})
        );
    }
}
