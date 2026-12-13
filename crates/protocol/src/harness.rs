use serde::{Deserialize, Serialize};

/// 协议中立的 Harness 下行驱动运行轨道分类。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DriverTrackWire {
    /// 按宿主配置或环境探测静态自动定轨。
    Auto,
    /// 标准 ACP（v1/v2）协议轨道。
    StandardAcp,
    /// 厂商原生协议方言轨道（如 Codex `app-server`）。
    Native,
    /// 未知未来轨道（前向兼容安全默认值）。
    #[default]
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 协议中立的单个受控权限模式能力描述符（由驱动权威上报，禁止前端硬编码 CLI 权限标志）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HarnessPermissionModeWire {
    /// 权限模式稳定标识（如 `read-only`、`workspace-write`、`danger-full-access`）。
    pub id: String,
    /// 面向界面展示的简明模式名称。
    pub label: String,
    /// 可选模式说明文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 是否属于免确认/高危放行权限模式（界面据此高亮警示）。
    #[serde(default)]
    pub dangerous: bool,
}

/// 协议中立的 Harness 与会话高阶能力声明清单。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct HarnessCapabilities {
    /// 当前或目标会话实际使用的驱动协议轨道。
    #[serde(default)]
    pub driver_track: DriverTrackWire,
    /// 是否支持在提问时显式传递推理强度档位 `effort`。
    #[serde(default)]
    pub supports_effort: bool,
    /// 声明支持的 `effort` 取值清单。
    #[serde(default)]
    pub supported_efforts: Vec<String>,
    /// 是否支持在活跃回合执行中注入 `session_steer` 插话纠偏。
    #[serde(default)]
    pub supports_steer: bool,
    /// 是否支持从既有原生线程派生独立子分支会话 `session_fork`。
    #[serde(default)]
    pub supports_fork: bool,
    /// 是否支持回退到指定历史轮次 `session_revert`。
    #[serde(default)]
    pub supports_revert: bool,
    /// 是否支持内联原生代码审查 `session_review`。
    #[serde(default)]
    pub supports_review: bool,
    /// 是否支持原生结构化文件变更 `FileDiff` 增量。
    #[serde(default)]
    pub supports_structured_diff: bool,
    /// 是否支持 Token 与 Prompt Cache 遥测 `TurnUsage` 增量。
    #[serde(default)]
    pub supports_usage_telemetry: bool,
    /// 当前驱动声明支持的候选模型名称清单（向后兼容旧版样本默认空列表）。
    #[serde(default)]
    pub models: Vec<String>,
    /// 当前驱动建议的默认模型标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    /// 当前驱动权威上报的候选权限模式列表（空列表表示该驱动不支持运行时切换权限模式）。
    #[serde(default)]
    pub permission_modes: Vec<HarnessPermissionModeWire>,
    /// 当前驱动建议的默认权限模式标识（向后兼容旧版样本默认为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_permission_mode: Option<String>,
    /// 是否支持运行时结构化交互审批（如工具执行放行或拒绝）。
    #[serde(default)]
    pub supports_interactive_approval: bool,
    /// 是否支持下行发起反向结构化表单或网页授权询问（`elicitation` / 提问卡）。
    #[serde(default)]
    pub supports_elicitation: bool,
    /// 是否支持跨卸载或重启后复用原生会话恢复执行（`resume` / `load`）。
    #[serde(default)]
    pub supports_native_resume: bool,
    /// 是否支持同工作区外部原生会话目录只读列举。
    #[serde(default)]
    pub supports_external_sessions: bool,
    /// 是否支持外部原生会话时间线只读预览。
    #[serde(default)]
    pub supports_external_preview: bool,
    /// 是否支持向驱动下发视觉图像附件载荷。
    #[serde(default)]
    pub supports_image_attachments: bool,
    /// 当前驱动声明的可扩展会话或轮次选项描述列表（不含一等核心维度，向后兼容默认空列表）。
    #[serde(default)]
    pub option_descriptors: Vec<SessionOptionDescriptorWire>,
}

/// 声明式扩展选项的作用域分类（前向兼容开放枚举）。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SessionOptionScopeWire {
    /// 会话级持久选项（随 `session_create` / `session_config_update` 设置并跨轮保持）。
    Session,
    /// 单轮次临时选项（仅随 `session_prompt` / `external_session_prompt` 当轮下发）。
    Turn,
    /// 未知未来作用域（前向兼容安全兜底，控制面拒收写入）。
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

/// 声明式扩展选项的单个枚举候选项描述。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionOptionChoiceWire {
    /// 选项取值标识。
    pub value: String,
    /// 面向界面的显示名称。
    pub label: String,
    /// 可选详细说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// 驱动声明的受控可扩展会话或轮次选项描述元数据。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SessionOptionDescriptorWire {
    /// 选项稳定键名（禁止与核心一等保留键冲突）。
    pub key: String,
    /// 面向界面的可读名称。
    pub label: String,
    /// 该选项生效作用域（`session` 或 `turn`）。
    pub scope: SessionOptionScopeWire,
    /// 可选补充说明文本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 允许的候选项列表；空列表表示接受受控非空自由文本。
    #[serde(default)]
    pub choices: Vec<SessionOptionChoiceWire>,
    /// 驱动声明的默认值（创建入参相等时控制面归一省略，保持零隐式覆写）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
}
