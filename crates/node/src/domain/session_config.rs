//! 会话级模型与受控权限模式配置校验辅助模块（SESS-025、SESS-033）。

use std::collections::BTreeMap;

use crate::ports::harness::{PermissionModeSource, SessionOptionPatch};
use auriga_protocol::{
    ContractErrorCategory, HarnessCapabilities, SessionConfigUpdateParams, SessionOptionScopeWire,
};

/// 会话级模型标识最大允许 Unicode 字符数。
pub const MAX_SESSION_MODEL_CHARS: usize = 256;

/// 会话级模型标识最大允许 UTF-8 字节数（`O(1)` 体积防御上限）。
pub const MAX_SESSION_MODEL_BYTES: usize = 512;

/// 单次提交/会话允许携带的声明式扩展选项最大条目数。
pub const SESSION_OPTIONS_MAX_ENTRIES: usize = 32;

/// 声明式扩展选项键名最大字节长度。
pub const SESSION_OPTION_KEY_MAX_BYTES: usize = 64;

/// 声明式扩展选项取值最大字节长度。
pub const SESSION_OPTION_VALUE_MAX_BYTES: usize = 512;

const RESERVED_OPTION_KEYS: [&str; 4] = ["model", "permissionMode", "permission_mode", "effort"];

/// 经语法与权威能力校验后的归一化会话配置补丁。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NormalizedSessionConfigPatch {
    /// 待更新的目标模型标识（未请求更新时为 `None`）。
    pub model: Option<String>,
    /// 待更新的目标权限模式标识（未请求更新时为 `None`）。
    pub permission_mode: Option<String>,
    /// 经语法、作用域与能力校验通过的扩展会话选项集合（`scope == "session"`）。
    pub session_options: BTreeMap<String, String>,
}

impl From<NormalizedSessionConfigPatch> for SessionOptionPatch {
    fn from(patch: NormalizedSessionConfigPatch) -> Self {
        Self {
            model: patch.model,
            permission_mode: patch.permission_mode,
            session_options: patch.session_options,
        }
    }
}

/// 仅由显式覆写构成的建连计划。恢复时才提供已有的保留覆写。
pub(super) struct HarnessOpenConfig {
    inherited: SessionOptionPatch,
    patch: SessionOptionPatch,
    is_resume: bool,
    explicit: SessionOptionPatch,
    reported_delivery: bool,
    permission_source: PermissionModeSource,
}

pub(super) struct ValidatedHarnessConfig {
    pub(super) patch: SessionOptionPatch,
    pub(super) capabilities: HarnessCapabilities,
    pub(super) apply_after_open: bool,
}

impl HarnessOpenConfig {
    pub(super) fn new(
        target: SessionOptionPatch,
        pending: SessionOptionPatch,
        retained: Option<SessionOptionPatch>,
        permission_source: PermissionModeSource,
    ) -> Self {
        let is_resume = retained.is_some();
        let explicit = target.clone();
        let mut inherited = retained.unwrap_or_default();
        if target.model.is_some() || pending.model.is_some() {
            inherited.model = None;
        }
        if target.permission_mode.is_some() || pending.permission_mode.is_some() {
            inherited.permission_mode = None;
        }
        inherited.session_options.retain(|key, _| {
            !target.session_options.contains_key(key) && !pending.session_options.contains_key(key)
        });
        let mut patch = inherited.clone();
        patch.model = target.model.or(pending.model).or(patch.model);
        patch.permission_mode = target
            .permission_mode
            .or(pending.permission_mode)
            .or(patch.permission_mode);
        patch.session_options.extend(pending.session_options);
        patch.session_options.extend(target.session_options);
        Self {
            inherited,
            patch,
            is_resume,
            explicit,
            reported_delivery: false,
            permission_source,
        }
    }

    fn defer_config(&self) -> bool {
        self.permission_source != PermissionModeSource::Static
            && self.patch.permission_mode.is_some()
    }

    pub(super) fn filter_inherited_model(&mut self, support: Option<bool>) -> Option<String> {
        if self.inherited.model.is_none() || support == Some(true) {
            return None;
        }
        let model = self.patch.model.take();
        if support.is_none() { model } else { None }
    }
    pub(super) fn keep_delivered(&mut self, delivered: &SessionOptionPatch) {
        self.reported_delivery = true;
        if self.is_resume || self.defer_config() {
            return;
        }
        if delivered.model.is_none() {
            self.patch.model = None;
        }
        if delivered.permission_mode.is_none() {
            self.patch.permission_mode = None;
        }
        self.patch
            .session_options
            .retain(|key, _| delivered.session_options.contains_key(key));
    }

    pub(super) fn initial_patch(&self) -> SessionOptionPatch {
        if self.defer_config() {
            SessionOptionPatch::default()
        } else {
            self.patch.clone()
        }
    }

    pub(super) fn validate_opened(
        mut self,
        mut cold_capabilities: HarnessCapabilities,
        opened_capabilities: Option<HarnessCapabilities>,
        initial_config_applied: bool,
    ) -> Result<ValidatedHarnessConfig, ContractErrorCategory> {
        let capabilities = opened_capabilities.unwrap_or_else(|| {
            if self.permission_source != PermissionModeSource::Static {
                cold_capabilities.permission_modes.clear();
                cold_capabilities.default_permission_mode = None;
            }
            cold_capabilities
        });
        if self.inherited.permission_mode.is_some()
            && validate_configured_against_capabilities(
                None,
                self.inherited.permission_mode.as_deref(),
                &capabilities,
            )
            .is_err()
        {
            self.patch.permission_mode = None;
        }
        for (key, value) in std::mem::take(&mut self.inherited.session_options) {
            if validate_session_config_values(
                None,
                None,
                &BTreeMap::from([(key.clone(), value)]),
                &capabilities,
            )
            .is_err()
            {
                self.patch.session_options.remove(&key);
            }
        }
        validate_session_override_patch(&mut self.patch, &capabilities)?;

        let defer_config = self.defer_config();
        if defer_config
            && !self.is_resume
            && self.explicit.permission_mode.is_none()
            && self.patch.permission_mode == capabilities.default_permission_mode
        {
            self.patch.permission_mode = None;
        }
        if defer_config && !self.is_resume && self.reported_delivery {
            if self.explicit.model.is_none() && self.patch.model == capabilities.default_model {
                self.patch.model = None;
            }
            self.patch.session_options.retain(|key, value| {
                self.explicit.session_options.contains_key(key)
                    || capabilities
                        .option_descriptors
                        .iter()
                        .find(|d| &d.key == key)
                        .is_none_or(|d| d.default_value.as_ref() != Some(value))
            });
        }
        let apply_after_open = (defer_config || !initial_config_applied) && !self.patch.is_empty();
        Ok(ValidatedHarnessConfig {
            patch: self.patch,
            capabilities,
            apply_after_open,
        })
    }
}

/// 会话模型、权限模式与扩展选项配置的细粒度校验错误（不含未脱敏参数值）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionConfigValidationError {
    /// 会话标识为空白字符串。
    EmptySessionId,
    /// 未传入任何待更新的配置维度。
    EmptyPatch,
    /// 所选模型标识为空或仅含空白字符。
    BlankModel,
    /// 所选模型标识包含控制字符或超过长度上限。
    InvalidModel,
    /// 所选权限模式标识为空或仅含空白字符。
    BlankPermissionMode,
    /// 当前驱动不支持权限模式维度（候选权限模式列表为空）。
    PermissionModeUnsupported,
    /// 所选权限模式不在当前驱动支持的候选列表中。
    PermissionModeOutOfRange,
    /// 扩展选项数量超出上限（`> 32` 项）。
    TooManySessionOptions,
    /// 扩展选项键名或取值非法（空白、控制字符、字节超限或碰撞核心保留键）。
    InvalidSessionOption,
    /// 扩展选项未在当前驱动声明或作用域属于未知枚举。
    SessionOptionUnsupported,
    /// 扩展选项作用域与调用阶段不匹配（如 `turn` 选项传给 `session`）。
    SessionOptionScopeMismatch,
    /// 扩展选项取值不在声明候选项集合中。
    SessionOptionValueOutOfRange,
}

impl SessionConfigValidationError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::PermissionModeUnsupported | Self::SessionOptionUnsupported => {
                ContractErrorCategory::CapabilityUnsupported
            }
            Self::EmptySessionId
            | Self::EmptyPatch
            | Self::BlankModel
            | Self::InvalidModel
            | Self::BlankPermissionMode
            | Self::PermissionModeOutOfRange
            | Self::TooManySessionOptions
            | Self::InvalidSessionOption
            | Self::SessionOptionScopeMismatch
            | Self::SessionOptionValueOutOfRange => ContractErrorCategory::InvalidRequest,
        }
    }

    /// 返回可直接展示给客户端的脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::EmptySessionId => "会话标识不能为空",
            Self::EmptyPatch => "未指定需要更新的模型、权限模式或扩展选项",
            Self::BlankModel => "所选模型标识不能为空白",
            Self::InvalidModel => "所选模型标识包含非法控制字符或超过长度上限",
            Self::BlankPermissionMode => "所选权限模式标识不能为空白",
            Self::PermissionModeUnsupported => "当前驱动不支持指定权限模式",
            Self::PermissionModeOutOfRange => "所选权限模式不受当前驱动支持",
            Self::TooManySessionOptions => "扩展选项条目数量超出上限",
            Self::InvalidSessionOption => "扩展选项键值格式非法、超限或碰撞核心保留键",
            Self::SessionOptionUnsupported => "当前驱动未声明支持请求的扩展选项",
            Self::SessionOptionScopeMismatch => "扩展选项作用域与当前接口不匹配",
            Self::SessionOptionValueOutOfRange => "扩展选项取值不在驱动声明的候选列表中",
        }
    }
}

fn normalize_optional_model(
    raw: Option<&str>,
) -> Result<Option<String>, SessionConfigValidationError> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Err(SessionConfigValidationError::BlankModel);
    }
    if trimmed.len() > MAX_SESSION_MODEL_BYTES {
        return Err(SessionConfigValidationError::InvalidModel);
    }
    let mut char_count = 0usize;
    for ch in trimmed.chars() {
        if ch.is_control() {
            return Err(SessionConfigValidationError::InvalidModel);
        }
        char_count += 1;
        if char_count > MAX_SESSION_MODEL_CHARS {
            return Err(SessionConfigValidationError::InvalidModel);
        }
    }
    Ok(Some(trimmed.to_owned()))
}

fn normalize_optional_value(
    raw: Option<&str>,
    blank_err: SessionConfigValidationError,
) -> Result<Option<String>, SessionConfigValidationError> {
    match raw {
        Some(val) => {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                return Err(blank_err);
            }
            Ok(Some(trimmed.to_owned()))
        }
        None => Ok(None),
    }
}

fn is_valid_option_key_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-' | '/')
}

/// 仅执行扩展选项语法、数量、字节上限与保留键隔离检查（不依赖驱动能力清单）。
///
/// # Errors
///
/// 条目数超限、键值格式越界、含控制字符或碰撞保留键返回对应 [`SessionConfigValidationError`]。
pub fn validate_options_syntax_detailed(
    options: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, SessionConfigValidationError> {
    if options.is_empty() {
        return Ok(BTreeMap::new());
    }
    if options.len() > SESSION_OPTIONS_MAX_ENTRIES {
        return Err(SessionConfigValidationError::TooManySessionOptions);
    }
    let mut normalized = BTreeMap::new();
    for (raw_key, raw_val) in options {
        if raw_key.is_empty()
            || raw_key.trim() != raw_key
            || raw_key.len() > SESSION_OPTION_KEY_MAX_BYTES
            || raw_key.chars().any(char::is_control)
            || !raw_key.chars().all(is_valid_option_key_char)
            || RESERVED_OPTION_KEYS.contains(&raw_key.as_str())
        {
            return Err(SessionConfigValidationError::InvalidSessionOption);
        }
        if raw_val.chars().any(char::is_control) {
            return Err(SessionConfigValidationError::InvalidSessionOption);
        }
        let trimmed_val = raw_val.trim();
        if trimmed_val.is_empty() || trimmed_val.len() > SESSION_OPTION_VALUE_MAX_BYTES {
            return Err(SessionConfigValidationError::InvalidSessionOption);
        }
        normalized.insert(raw_key.clone(), trimmed_val.to_owned());
    }
    Ok(normalized)
}

/// 对照驱动 `option_descriptors` 校验作用域、候选枚举并可选在建态剥离等于 `default_value` 的值。
///
/// # Errors
///
/// 未声明键与 `Unknown` 作用域返回 `SessionOptionUnsupported`；作用域错配、候选值越界或语法非法返回对应错误。
pub fn validate_options_for_scope_detailed(
    options: &BTreeMap<String, String>,
    expected_scope: SessionOptionScopeWire,
    caps: &HarnessCapabilities,
    strip_defaults: bool,
) -> Result<BTreeMap<String, String>, SessionConfigValidationError> {
    validate_option_descriptors(
        options,
        expected_scope,
        &caps.option_descriptors,
        strip_defaults,
    )
}

pub(super) fn validate_option_descriptors(
    options: &BTreeMap<String, String>,
    expected_scope: SessionOptionScopeWire,
    descriptors: &[auriga_protocol::SessionOptionDescriptorWire],
    strip_defaults: bool,
) -> Result<BTreeMap<String, String>, SessionConfigValidationError> {
    let syntax_ok = validate_options_syntax_detailed(options)?;
    if syntax_ok.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut out = BTreeMap::new();
    for (key, val) in syntax_ok {
        let Some(desc) = descriptors.iter().find(|d| d.key == key) else {
            return Err(SessionConfigValidationError::SessionOptionUnsupported);
        };
        if desc.scope == SessionOptionScopeWire::Unknown {
            return Err(SessionConfigValidationError::SessionOptionUnsupported);
        }
        if desc.scope != expected_scope {
            return Err(SessionConfigValidationError::SessionOptionScopeMismatch);
        }
        if !desc.choices.is_empty() && !desc.choices.iter().any(|c| c.value == val) {
            return Err(SessionConfigValidationError::SessionOptionValueOutOfRange);
        }
        if strip_defaults && desc.default_value.as_deref() == Some(val.as_str()) {
            continue;
        }
        out.insert(key, val);
    }
    Ok(out)
}

/// 校验并归一化单轮 `turnOptions`（语法、保留键、能力宣言、`Turn` 作用域及枚举值）。
///
/// # Errors
///
/// 未声明键及未知作用域返回 `CapabilityUnsupported`；语法、保留键、错配作用域或枚举越界返回 `InvalidRequest`。
pub fn validate_turn_options(
    turn_options: &BTreeMap<String, String>,
    caps: &HarnessCapabilities,
) -> Result<BTreeMap<String, String>, ContractErrorCategory> {
    validate_options_for_scope_detailed(turn_options, SessionOptionScopeWire::Turn, caps, true)
        .map_err(SessionConfigValidationError::category)
}

/// 仅执行基础输入语法检查（空白 ID、全空载荷、空白字段值与扩展选项限额/保留键），不依赖驱动能力枚举。
///
/// # Errors
///
/// 当 `session_id` 为空、所有维度皆为空或任一字段语法非法时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_session_config_syntax(
    params: &SessionConfigUpdateParams,
) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory> {
    if params.session_id.trim().is_empty() {
        return Err(SessionConfigValidationError::EmptySessionId.category());
    }
    if params.model.is_none()
        && params.permission_mode.is_none()
        && params.session_options.is_empty()
    {
        return Err(SessionConfigValidationError::EmptyPatch.category());
    }
    let model = normalize_optional_model(params.model.as_deref())
        .map_err(SessionConfigValidationError::category)?;
    let permission_mode = normalize_optional_value(
        params.permission_mode.as_deref(),
        SessionConfigValidationError::BlankPermissionMode,
    )
    .map_err(SessionConfigValidationError::category)?;
    let session_options = validate_options_syntax_detailed(&params.session_options)
        .map_err(SessionConfigValidationError::category)?;
    Ok(NormalizedSessionConfigPatch {
        model,
        permission_mode,
        session_options,
    })
}

/// 对照给定权威 [`HarnessCapabilities`] 校验已归一化配置值是否被支持且未越界，并返回细粒度校验错误。
///
/// - 模型维已移除静态白名单拦截（D3），仅保留基础安全语法防线（非空白、无控制字符、长度封顶）；
/// - 权限模式仍严格对照当前驱动声明的 `permission_modes` 白名单校验。
///
/// # Errors
///
/// - 模型包含控制字符或超长：返回 `InvalidModel`；
/// - 权限模式枚举在当前驱动上为空（明确不支持）：返回 `PermissionModeUnsupported`；
/// - 权限模式不在当前驱动声明的候选枚举集合内：返回 `PermissionModeOutOfRange`。
pub fn validate_configured_against_capabilities_detailed(
    model: Option<&str>,
    permission_mode: Option<&str>,
    caps: &HarnessCapabilities,
) -> Result<(), SessionConfigValidationError> {
    let _ = normalize_optional_model(model)?;

    if let Some(mode_id) = permission_mode {
        if caps.permission_modes.is_empty() {
            return Err(SessionConfigValidationError::PermissionModeUnsupported);
        }
        if !caps
            .permission_modes
            .iter()
            .any(|candidate| candidate.id == mode_id)
        {
            return Err(SessionConfigValidationError::PermissionModeOutOfRange);
        }
    }

    Ok(())
}

/// 对照给定权威 [`HarnessCapabilities`] 校验已归一化配置值是否被支持且未越界。
///
/// # Errors
///
/// - 请求维度对应的枚举在当前驱动上为空（明确不支持）：返回 [`ContractErrorCategory::CapabilityUnsupported`]；
/// - 目标值不在当前驱动声明的候选枚举集合内：返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_configured_against_capabilities(
    model: Option<&str>,
    permission_mode: Option<&str>,
    caps: &HarnessCapabilities,
) -> Result<(), ContractErrorCategory> {
    validate_configured_against_capabilities_detailed(model, permission_mode, caps)
        .map_err(SessionConfigValidationError::category)
}

/// 对照当前会话权威 [`HarnessCapabilities`] 校验并归一化 [`SessionConfigUpdateParams`]。
///
/// - 模型仅做基础安全语法防线（非空白、无控制字符、长度封顶），最终合法性交还底层 Harness 裁决；
/// - 权限模式对照当前驱动声明的 `permission_modes` 候选枚举校验。
///
/// # Errors
///
/// - 输入语法非法（空白、控制字符或超长模型）或权限模式不在当前驱动候选枚举中：返回 [`ContractErrorCategory::InvalidRequest`]；
/// - 请求更新的权限模式维度在当前驱动上为空枚举（不支持）：返回 [`ContractErrorCategory::CapabilityUnsupported`]。
#[cfg(test)]
pub fn validate_session_config_update(
    params: &SessionConfigUpdateParams,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory> {
    let mut patch = validate_session_config_syntax(params)?;
    patch.session_options = validate_session_config_values(
        patch.model.as_deref(),
        patch.permission_mode.as_deref(),
        &patch.session_options,
        caps,
    )?;
    Ok(patch)
}

pub(super) fn validate_session_override_patch(
    patch: &mut SessionOptionPatch,
    caps: &HarnessCapabilities,
) -> Result<(), ContractErrorCategory> {
    patch.session_options = validate_session_config_values(
        patch.model.as_deref(),
        patch.permission_mode.as_deref(),
        &patch.session_options,
        caps,
    )?;
    Ok(())
}

fn validate_session_config_values(
    model: Option<&str>,
    permission_mode: Option<&str>,
    session_options: &BTreeMap<String, String>,
    caps: &HarnessCapabilities,
) -> Result<BTreeMap<String, String>, ContractErrorCategory> {
    validate_configured_against_capabilities(model, permission_mode, caps)?;
    validate_options_for_scope_detailed(
        session_options,
        SessionOptionScopeWire::Session,
        caps,
        false,
    )
    .map_err(SessionConfigValidationError::category)
}

/// 在 `session_create` 阶段执行零子进程初始配置（含扩展 `session_options`）前置校验与归一化（细粒度错误版）。
///
/// 未在 `caps.option_descriptors` 中声明的键一律立即
/// 返回 [`SessionConfigValidationError::SessionOptionUnsupported`]；与描述符 `default_value` 一致的值将自动剥离保持零覆写。
///
/// # Errors
///
/// 语法、保留键、作用域或枚举越界返回对应错误；未声明扩展选项或明确不支持的权限维度返回对应不支持错误。
#[cfg(test)]
pub fn validate_initial_session_config_with_options_detailed(
    model: Option<&str>,
    permission_mode: Option<&str>,
    session_options: &BTreeMap<String, String>,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, SessionConfigValidationError> {
    validate_initial_session_config_with_source(
        model,
        permission_mode,
        session_options,
        caps,
        PermissionModeSource::Static,
    )
}

/// 仅待建连的权限枚举可延后裁决，参数语法与扩展声明始终前置校验。
pub(crate) fn validate_initial_session_config_with_source(
    model: Option<&str>,
    permission_mode: Option<&str>,
    session_options: &BTreeMap<String, String>,
    caps: &HarnessCapabilities,
    source: PermissionModeSource,
) -> Result<NormalizedSessionConfigPatch, SessionConfigValidationError> {
    let norm_model = normalize_optional_model(model)?;
    let norm_mode = normalize_optional_value(
        permission_mode,
        SessionConfigValidationError::BlankPermissionMode,
    )?;
    let norm_options = validate_options_for_scope_detailed(
        session_options,
        SessionOptionScopeWire::Session,
        caps,
        true,
    )?;
    if source != PermissionModeSource::Pending {
        validate_configured_against_capabilities_detailed(None, norm_mode.as_deref(), caps)?;
    }
    Ok(NormalizedSessionConfigPatch {
        model: norm_model,
        permission_mode: norm_mode,
        session_options: norm_options,
    })
}

/// 在 `session_create` 阶段执行零子进程初始 `model` 与 `permission_mode` 前置校验并归一化（细粒度错误版）。
///
/// # Errors
///
/// 空白字符串返回 `BlankModel` / `BlankPermissionMode`；包含控制字符或超长的模型返回 `InvalidModel`；
/// 权限模式枚举越界返回 `PermissionModeOutOfRange`；驱动不支持权限模式维度返回 `PermissionModeUnsupported`。
#[cfg(test)]
pub fn validate_initial_session_config_detailed(
    model: Option<&str>,
    permission_mode: Option<&str>,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, SessionConfigValidationError> {
    validate_initial_session_config_with_options_detailed(
        model,
        permission_mode,
        &BTreeMap::new(),
        caps,
    )
}

/// 在 `session_create` 阶段执行零子进程初始 `model` 与 `permission_mode` 前置校验并归一化。
///
/// 规则如下：
/// 1. 两字段均为 `None` 时直接返回空补丁，保持缺省创建兼容；
/// 2. 任一传入字段裁剪后为空白串，或 `model` 包含控制字符/超长，优先返回 [`ContractErrorCategory::InvalidRequest`]；
/// 3. 模型不设白名单，权限按给定的权威能力校验（空枚举不支持，越界拒绝）。
///
/// # Errors
///
/// 空白字符串、非法模型或已知权限枚举越界返回 [`ContractErrorCategory::InvalidRequest`]；明确不支持权限模式维度返回
/// [`ContractErrorCategory::CapabilityUnsupported`]。
#[cfg(test)]
pub fn validate_initial_session_config(
    model: Option<&str>,
    permission_mode: Option<&str>,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory> {
    validate_initial_session_config_detailed(model, permission_mode, caps)
        .map_err(SessionConfigValidationError::category)
}

#[cfg(test)]
mod tests {
    use auriga_protocol::{DriverTrackWire, HarnessPermissionModeWire};

    use super::*;

    fn sample_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            models: vec!["gpt-5.4".to_owned(), "gpt-5.4-mini".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "read-only".to_owned(),
                    label: "只读".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "workspace-write".to_owned(),
                    label: "受控写入".to_owned(),
                    description: None,
                    dangerous: false,
                },
            ],
            default_permission_mode: Some("workspace-write".to_owned()),
            ..HarnessCapabilities::default()
        }
    }

    #[test]
    fn resume_unknown_retains_model_without_replaying_it() {
        let patch = SessionOptionPatch {
            model: Some("open/model".into()),
            ..SessionOptionPatch::default()
        };
        let mut plan = HarnessOpenConfig::new(
            SessionOptionPatch::default(),
            SessionOptionPatch::default(),
            Some(patch),
            PermissionModeSource::Static,
        );
        assert_eq!(
            plan.filter_inherited_model(None).as_deref(),
            Some("open/model")
        );
        assert!(plan.patch.is_empty());
    }

    #[test]
    fn resume_drops_revoked_model_only_if_inherited() {
        let model = SessionOptionPatch {
            model: Some("open/model".into()),
            ..SessionOptionPatch::default()
        };
        for explicit in [true, false] {
            let target = if explicit {
                model.clone()
            } else {
                SessionOptionPatch::default()
            };
            let mut plan = HarnessOpenConfig::new(
                target,
                SessionOptionPatch::default(),
                Some(model.clone()),
                PermissionModeSource::Static,
            );
            assert!(plan.filter_inherited_model(Some(false)).is_none());
            let result = plan
                .validate_opened(sample_caps(), Some(sample_caps()), false)
                .unwrap();
            assert_eq!(result.patch.model.is_some(), explicit);
            assert_eq!(result.apply_after_open, explicit);
        }
    }

    #[test]
    fn resume_drops_revoked_retained_items_but_rejects_explicit_requests() {
        let old = SessionOptionPatch {
            model: Some("open/model".into()),
            permission_mode: Some("revoked".into()),
            session_options: BTreeMap::from([("removed".into(), "value".into())]),
        };
        for explicit in [false, true] {
            let target = if explicit {
                old.clone()
            } else {
                SessionOptionPatch::default()
            };
            let plan = HarnessOpenConfig::new(
                target,
                SessionOptionPatch::default(),
                Some(old.clone()),
                PermissionModeSource::Static,
            );
            let validated = plan.validate_opened(sample_caps(), Some(sample_caps()), false);
            if explicit {
                assert!(validated.is_err());
            } else {
                let result = validated.unwrap();
                assert_eq!(result.patch.model.as_deref(), Some("open/model"));
                assert!(
                    result.patch.permission_mode.is_none()
                        && result.patch.session_options.is_empty()
                );
            }
        }
    }

    #[test]
    fn sess_063_open_config_merges_only_explicit_overrides() {
        let target = SessionOptionPatch {
            model: Some("custom/model".into()),
            session_options: BTreeMap::from([("shared".into(), "target".into())]),
            ..SessionOptionPatch::default()
        };
        let pending = SessionOptionPatch {
            model: Some("pending-model".into()),
            permission_mode: Some("read-only".into()),
            session_options: BTreeMap::from([
                ("shared".into(), "pending".into()),
                ("pending-only".into(), "pending".into()),
            ]),
        };
        let retained = SessionOptionPatch {
            model: Some("retained-model".into()),
            permission_mode: Some("workspace-write".into()),
            session_options: BTreeMap::from([
                ("shared".into(), "retained".into()),
                ("retained-only".into(), "retained".into()),
            ]),
        };
        for is_resume in [false, true] {
            let patch = HarnessOpenConfig::new(
                target.clone(),
                pending.clone(),
                is_resume.then(|| retained.clone()),
                PermissionModeSource::Static,
            )
            .patch;
            assert_eq!(patch.model.as_deref(), Some("custom/model"));
            assert_eq!(patch.permission_mode.as_deref(), Some("read-only"));
            assert_eq!(patch.session_options["shared"], "target");
            assert_eq!(patch.session_options["pending-only"], "pending");
            assert_eq!(
                patch.session_options.contains_key("retained-only"),
                is_resume
            );
        }
        let replay = HarnessOpenConfig::new(
            SessionOptionPatch::default(),
            SessionOptionPatch::default(),
            Some(retained.clone()),
            PermissionModeSource::Static,
        );
        assert_eq!(replay.patch, retained);
    }

    #[test]
    fn sess_063_open_config_requires_current_dynamic_permission_evidence() {
        let caps = sample_caps();
        for source in [
            PermissionModeSource::Pending,
            PermissionModeSource::Confirmed,
            PermissionModeSource::Static,
        ] {
            let plan = || {
                HarnessOpenConfig::new(
                    SessionOptionPatch::default(),
                    SessionOptionPatch {
                        model: Some("custom/model".into()),
                        permission_mode: Some("read-only".into()),
                        ..SessionOptionPatch::default()
                    },
                    None,
                    source,
                )
            };
            let dynamic = source != PermissionModeSource::Static;
            assert_eq!(plan().initial_patch().is_empty(), dynamic);
            let without_evidence = plan().validate_opened(caps.clone(), None, true);
            if dynamic {
                assert_eq!(
                    without_evidence.err(),
                    Some(ContractErrorCategory::CapabilityUnsupported)
                );
            } else {
                assert!(!without_evidence.expect("static fallback").apply_after_open);
            }
            let mut narrowed = caps.clone();
            narrowed
                .permission_modes
                .retain(|mode| mode.id != "read-only");
            assert_eq!(
                plan()
                    .validate_opened(caps.clone(), Some(narrowed), true)
                    .err(),
                Some(ContractErrorCategory::InvalidRequest)
            );
            let validated = plan()
                .validate_opened(caps.clone(), Some(caps.clone()), true)
                .expect("current evidence");
            assert_eq!(validated.apply_after_open, dynamic);
            assert_eq!(validated.patch.model.as_deref(), Some("custom/model"));
            assert_eq!(
                validated.patch.permission_mode.as_deref(),
                Some("read-only")
            );
        }
    }

    #[test]
    fn deferred_creation_elides_only_initial_defaults_after_discovery() {
        let mut caps = sample_caps();
        caps.option_descriptors
            .push(auriga_protocol::SessionOptionDescriptorWire {
                key: "detail".into(),
                label: "Detail".into(),
                description: None,
                scope: SessionOptionScopeWire::Session,
                choices: vec![],
                default_value: Some("low".into()),
            });
        let pending = SessionOptionPatch {
            model: caps.default_model.clone(),
            permission_mode: caps.default_permission_mode.clone(),
            session_options: BTreeMap::from([("detail".into(), "low".into())]),
        };
        for (explicit, resume, changed) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            let mut initial = pending.clone();
            if changed {
                initial.model = Some("other".into());
                initial
                    .session_options
                    .insert("detail".into(), "high".into());
            }
            let target = if explicit {
                SessionOptionPatch {
                    permission_mode: None,
                    ..initial.clone()
                }
            } else {
                SessionOptionPatch::default()
            };
            let mut plan = HarnessOpenConfig::new(
                target,
                initial.clone(),
                resume.then(SessionOptionPatch::default),
                PermissionModeSource::Pending,
            );
            assert!(plan.initial_patch().is_empty());
            plan.keep_delivered(&SessionOptionPatch::default());
            let result = plan
                .validate_opened(HarnessCapabilities::default(), Some(caps.clone()), !resume)
                .unwrap();
            assert_eq!(result.apply_after_open, explicit || resume || changed);
            if result.apply_after_open {
                assert_eq!(result.patch.model, initial.model);
                assert_eq!(result.patch.session_options, initial.session_options);
                assert_eq!(result.patch.permission_mode.is_some(), resume);
            } else {
                assert!(result.patch.is_empty());
            }
        }
    }

    #[test]
    fn sess_063_open_config_only_elides_a_deferred_creation_default() {
        let caps = sample_caps();
        let selected_default = SessionOptionPatch {
            permission_mode: caps.default_permission_mode.clone(),
            ..SessionOptionPatch::default()
        };
        for (is_resume, explicit, apply_after_open) in [
            (false, false, false),
            (false, true, true),
            (true, false, true),
        ] {
            let target = if explicit {
                selected_default.clone()
            } else {
                SessionOptionPatch::default()
            };
            let plan = HarnessOpenConfig::new(
                target,
                selected_default.clone(),
                is_resume.then(SessionOptionPatch::default),
                PermissionModeSource::Confirmed,
            );
            let resolved = plan
                .validate_opened(caps.clone(), Some(caps.clone()), false)
                .expect("discovered default");
            assert_eq!(resolved.apply_after_open, apply_after_open);
            assert_eq!(resolved.patch.is_empty(), !apply_after_open);
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn validates_syntax_capability_unsupported_and_out_of_range() {
        let caps = sample_caps();

        // 合法双字段（带首尾空白自动归一化）。
        let ok = validate_session_config_update(
            &SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: Some(" gpt-5.4-mini ".to_owned()),
                permission_mode: Some(" read-only ".to_owned()),
                session_options: BTreeMap::new(),
            },
            &caps,
        )
        .expect("valid patch");
        assert_eq!(
            ok,
            NormalizedSessionConfigPatch {
                model: Some("gpt-5.4-mini".to_owned()),
                permission_mode: Some("read-only".to_owned()),
                ..NormalizedSessionConfigPatch::default()
            }
        );

        // 空白会话 / 空载荷 / 空白字段。
        for bad in [
            SessionConfigUpdateParams {
                session_id: "   ".to_owned(),
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
                session_options: BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: None,
                permission_mode: None,
                session_options: BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: Some("  ".to_owned()),
                permission_mode: None,
                session_options: BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: None,
                permission_mode: Some(String::new()),
                session_options: BTreeMap::new(),
            },
        ] {
            assert_eq!(
                validate_session_config_update(&bad, &caps),
                Err(ContractErrorCategory::InvalidRequest)
            );
        }

        // 合法自定义模型名（即使未列入 capabilities.models）也允许放行，交由底层 Harness 裁决；
        // 控制字符与超长模型标识仍拦截为 InvalidRequest。
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "sess-1".to_owned(),
                    model: Some("custom/my-model-2026".to_owned()),
                    permission_mode: None,
                    session_options: BTreeMap::new(),
                },
                &caps,
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/my-model-2026".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        for bad_model in [
            "gpt-5\nrm -rf",
            "gpt-5\x1b[31m",
            "gpt-5\0",
            &"m".repeat(MAX_SESSION_MODEL_CHARS + 1),
            &"中".repeat((MAX_SESSION_MODEL_BYTES / 3) + 1),
        ] {
            assert_eq!(
                validate_session_config_update(
                    &SessionConfigUpdateParams {
                        session_id: "sess-1".to_owned(),
                        model: Some(bad_model.to_owned()),
                        permission_mode: None,
                        session_options: BTreeMap::new(),
                    },
                    &caps,
                ),
                Err(ContractErrorCategory::InvalidRequest)
            );
        }
        // 越界权限模式 -> InvalidRequest。
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "sess-1".to_owned(),
                    model: None,
                    permission_mode: Some("--dangerously-skip-permissions".to_owned()),
                    session_options: BTreeMap::new(),
                },
                &caps,
            ),
            Err(ContractErrorCategory::InvalidRequest)
        );

        // 权限维度不支持（空数组）-> CapabilityUnsupported；空模型清单不再拦截任意合法自定义模型名。
        let pi_caps = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            models: vec!["claude-sonnet-4".to_owned()],
            default_model: Some("claude-sonnet-4".to_owned()),
            permission_modes: Vec::new(),
            ..HarnessCapabilities::default()
        };
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "sess-pi".to_owned(),
                    model: None,
                    permission_mode: Some("read-only".to_owned()),
                    session_options: BTreeMap::new(),
                },
                &pi_caps,
            ),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "sess-empty".to_owned(),
                    model: Some("gpt-5.4".to_owned()),
                    permission_mode: None,
                    session_options: BTreeMap::new(),
                },
                &HarnessCapabilities::default(),
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
    }

    #[test]
    fn validates_initial_session_config_tri_state_matrix() {
        let caps = sample_caps();

        // 1. 全 None 即使对默认未知空能力也直接放行，保持缺省创建兼容。
        assert_eq!(
            validate_initial_session_config(None, None, &HarnessCapabilities::default()),
            Ok(NormalizedSessionConfigPatch {
                model: None,
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );

        // 2. 空白字符串及非法控制字符/超长模型优先拦截为 InvalidRequest（即使驱动为空/未探测/不支持）。
        let unprobed_acp = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        };
        for cap_case in [&caps, &unprobed_acp, &HarnessCapabilities::default()] {
            assert_eq!(
                validate_initial_session_config(Some("  \t "), None, cap_case),
                Err(ContractErrorCategory::InvalidRequest)
            );
            assert_eq!(
                validate_initial_session_config(Some("bad\nmodel"), None, cap_case),
                Err(ContractErrorCategory::InvalidRequest)
            );
            assert_eq!(
                validate_initial_session_config(None, Some(""), cap_case),
                Err(ContractErrorCategory::InvalidRequest)
            );
        }

        // 3. Native 已知/自定义合法模型（带空白裁剪）均放行，权限越界返回 InvalidRequest，空权限维度返回 CapabilityUnsupported。
        assert_eq!(
            validate_initial_session_config(Some(" gpt-5.4-mini "), Some(" read-only "), &caps,),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gpt-5.4-mini".to_owned()),
                permission_mode: Some("read-only".to_owned()),
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config(Some("custom/unlisted-model"), None, &caps),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/unlisted-model".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config(None, Some("--yolo"), &caps),
            Err(ContractErrorCategory::InvalidRequest)
        );
        let native_no_modes = HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            models: vec!["gpt-5.4".to_owned()],
            ..HarnessCapabilities::default()
        };
        assert_eq!(
            validate_initial_session_config(None, Some("read-only"), &native_no_modes),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_initial_session_config(Some("gpt-5.4"), None, &HarnessCapabilities::default(),),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );

        // 4. 已完成过握手发现或尚未探测的 StandardAcp 均独立覆盖于标准 ACP 矩阵测试。
    }

    #[test]
    fn validates_initial_session_config_standard_acp_matrix() {
        let unprobed_acp = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        };
        let probed_pi = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            models: vec!["claude-sonnet-4".to_owned()],
            default_model: Some("claude-sonnet-4".to_owned()),
            permission_modes: Vec::new(),
            ..HarnessCapabilities::default()
        };
        assert_eq!(
            validate_initial_session_config(Some(" claude-sonnet-4 "), None, &probed_pi),
            Ok(NormalizedSessionConfigPatch {
                model: Some("claude-sonnet-4".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config(Some("custom-acp-model"), None, &probed_pi),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom-acp-model".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config(None, Some("read-only"), &probed_pi),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );

        // 同一份握手快照只因来源不同，分别待连接确认或明确不支持。
        for source in [
            PermissionModeSource::Static,
            PermissionModeSource::Confirmed,
        ] {
            assert_eq!(
                validate_initial_session_config_with_source(
                    None,
                    Some("ask"),
                    &BTreeMap::new(),
                    &unprobed_acp,
                    source,
                ),
                Err(SessionConfigValidationError::PermissionModeUnsupported)
            );
        }
        assert_eq!(
            validate_initial_session_config_with_source(
                Some("  gemini-2.5-pro "),
                Some(" ask "),
                &BTreeMap::new(),
                &unprobed_acp,
                PermissionModeSource::Pending,
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gemini-2.5-pro".to_owned()),
                permission_mode: Some("ask".to_owned()),
                ..NormalizedSessionConfigPatch::default()
            })
        );
    }

    #[test]
    fn validates_initial_session_config_detailed_error_variants() {
        let caps = sample_caps();
        assert_eq!(
            validate_initial_session_config_detailed(Some("   "), None, &caps),
            Err(SessionConfigValidationError::BlankModel)
        );
        assert_eq!(
            validate_initial_session_config_detailed(Some("bad\0model"), None, &caps),
            Err(SessionConfigValidationError::InvalidModel)
        );
        assert_eq!(
            validate_initial_session_config_detailed(None, Some(""), &caps),
            Err(SessionConfigValidationError::BlankPermissionMode)
        );
        assert_eq!(
            validate_initial_session_config_detailed(Some("custom/model"), None, &caps),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/model".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config_detailed(None, Some("bad-mode"), &caps),
            Err(SessionConfigValidationError::PermissionModeOutOfRange)
        );

        let empty_caps = HarnessCapabilities::default();
        assert_eq!(
            validate_initial_session_config_detailed(Some("gpt-5.4"), None, &empty_caps),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config_detailed(None, Some("read-only"), &empty_caps),
            Err(SessionConfigValidationError::PermissionModeUnsupported)
        );
    }

    #[test]
    fn allows_default_null_and_arbitrary_custom_model_without_whitelist() {
        let mut caps = sample_caps();
        caps.models.insert(0, "custom/my-codex".to_owned());
        caps.default_model = Some("custom/my-codex".to_owned());

        // 未手动切换模型时下发 None 沿用默认配置。
        assert_eq!(
            validate_initial_session_config_detailed(None, Some("workspace-write"), &caps),
            Ok(NormalizedSessionConfigPatch {
                model: None,
                permission_mode: Some("workspace-write".to_owned()),
                ..NormalizedSessionConfigPatch::default()
            })
        );

        // 显式选择任意合法自定义模型（无论是否在 capabilities.models）均正常放行。
        assert_eq!(
            validate_initial_session_config_detailed(Some(" custom/my-codex "), None, &caps),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/my-codex".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
        assert_eq!(
            validate_initial_session_config_detailed(
                Some("unregistered-custom-model"),
                None,
                &caps
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("unregistered-custom-model".to_owned()),
                permission_mode: None,
                ..NormalizedSessionConfigPatch::default()
            })
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn sess_040_extensible_session_and_turn_options_validation_boundaries() {
        use auriga_protocol::{SessionOptionChoiceWire, SessionOptionDescriptorWire};

        let mut caps = sample_caps();
        caps.option_descriptors = vec![
            SessionOptionDescriptorWire {
                key: "thinking_budget".to_owned(),
                label: "思考预算".to_owned(),
                scope: SessionOptionScopeWire::Session,
                description: None,
                choices: vec![
                    SessionOptionChoiceWire {
                        value: "low".to_owned(),
                        label: "低".to_owned(),
                        description: None,
                    },
                    SessionOptionChoiceWire {
                        value: "balanced".to_owned(),
                        label: "均衡".to_owned(),
                        description: None,
                    },
                    SessionOptionChoiceWire {
                        value: "high".to_owned(),
                        label: "高".to_owned(),
                        description: None,
                    },
                ],
                default_value: Some("balanced".to_owned()),
            },
            SessionOptionDescriptorWire {
                key: "turn_tag".to_owned(),
                label: "单轮标记".to_owned(),
                scope: SessionOptionScopeWire::Turn,
                description: None,
                choices: vec![],
                default_value: None,
            },
            SessionOptionDescriptorWire {
                key: "future_x".to_owned(),
                label: "未来作用域".to_owned(),
                scope: SessionOptionScopeWire::Unknown,
                description: None,
                choices: vec![],
                default_value: None,
            },
        ];

        // 1. 32 条边界合法，33 条超限报错
        let mut exact_32 = BTreeMap::new();
        let mut caps_32 = caps.clone();
        for i in 0..SESSION_OPTIONS_MAX_ENTRIES {
            let key = format!("opt_{i}");
            caps_32
                .option_descriptors
                .push(SessionOptionDescriptorWire {
                    key: key.clone(),
                    label: key.clone(),
                    scope: SessionOptionScopeWire::Session,
                    description: None,
                    choices: vec![],
                    default_value: None,
                });
            exact_32.insert(key, "ok".to_owned());
        }
        assert!(
            validate_options_for_scope_detailed(
                &exact_32,
                SessionOptionScopeWire::Session,
                &caps_32,
                false,
            )
            .is_ok()
        );
        let mut over_33 = exact_32;
        over_33.insert("opt_32".to_owned(), "over".to_owned());
        assert_eq!(
            validate_options_syntax_detailed(&over_33),
            Err(SessionConfigValidationError::TooManySessionOptions)
        );

        // 2. 键字节 64 边界 / 65 超限，值 512 边界 / 513 超限，空白与控制字符，合法字符集合
        let key_64 = "k".repeat(SESSION_OPTION_KEY_MAX_BYTES);
        let key_65 = "k".repeat(SESSION_OPTION_KEY_MAX_BYTES + 1);
        let val_512 = "v".repeat(SESSION_OPTION_VALUE_MAX_BYTES);
        let val_513 = "v".repeat(SESSION_OPTION_VALUE_MAX_BYTES + 1);
        let mut ok_boundary = BTreeMap::new();
        ok_boundary.insert(key_64, val_512);
        assert!(validate_options_syntax_detailed(&ok_boundary).is_ok());

        for bad_pair in [
            ("", "ok"),
            ("   ", "ok"),
            (" bad", "ok"),
            ("bad ", "ok"),
            ("bad key", "ok"),
            ("bad=key", "ok"),
            ("bad\nkey", "ok"),
            (key_65.as_str(), "ok"),
            ("thinking_budget", ""),
            ("thinking_budget", "   "),
            ("thinking_budget", "a\nb"),
            ("thinking_budget", "a\0b"),
            ("thinking_budget", "a\x1bb"),
            ("thinking_budget", val_513.as_str()),
        ] {
            let mut m = BTreeMap::new();
            m.insert(bad_pair.0.to_owned(), bad_pair.1.to_owned());
            assert_eq!(
                validate_options_syntax_detailed(&m),
                Err(SessionConfigValidationError::InvalidSessionOption)
            );
        }

        // 3. 四大保留键拦截防碰撞
        for reserved in ["model", "permissionMode", "permission_mode", "effort"] {
            let mut m = BTreeMap::new();
            m.insert(reserved.to_owned(), "val".to_owned());
            assert_eq!(
                validate_options_syntax_detailed(&m),
                Err(SessionConfigValidationError::InvalidSessionOption)
            );
        }

        // 4. 未声明键 & Unknown 作用域返回 CapabilityUnsupported（即使冷态未探测 ACP 也不豁免）
        let unprobed_acp = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        };
        let mut undeclared = BTreeMap::new();
        undeclared.insert("nonexistent_opt".to_owned(), "v".to_owned());
        assert_eq!(
            validate_initial_session_config_with_source(
                None,
                Some("plan"),
                &undeclared,
                &unprobed_acp,
                PermissionModeSource::Pending,
            )
            .map_err(SessionConfigValidationError::category),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            validate_turn_options(&undeclared, &caps),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        let mut unknown_scope = BTreeMap::new();
        unknown_scope.insert("future_x".to_owned(), "v".to_owned());
        assert_eq!(
            validate_options_for_scope_detailed(
                &unknown_scope,
                SessionOptionScopeWire::Session,
                &caps,
                false,
            ),
            Err(SessionConfigValidationError::SessionOptionUnsupported)
        );

        // 5. 作用域错配 & 候选枚举越界 -> InvalidRequest
        let mut turn_in_session = BTreeMap::new();
        turn_in_session.insert("turn_tag".to_owned(), "fast".to_owned());
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "s1".to_owned(),
                    model: None,
                    permission_mode: None,
                    session_options: turn_in_session,
                },
                &caps,
            ),
            Err(ContractErrorCategory::InvalidRequest)
        );

        let mut session_in_turn = BTreeMap::new();
        session_in_turn.insert("thinking_budget".to_owned(), "high".to_owned());
        assert_eq!(
            validate_turn_options(&session_in_turn, &caps),
            Err(ContractErrorCategory::InvalidRequest)
        );

        let mut bad_choice = BTreeMap::new();
        bad_choice.insert("thinking_budget".to_owned(), "ultra".to_owned());
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "s1".to_owned(),
                    model: None,
                    permission_mode: None,
                    session_options: bad_choice,
                },
                &caps,
            ),
            Err(ContractErrorCategory::InvalidRequest)
        );

        // 6. 创建态 equal-to-default 剥离为空；运行期显式设值（带首尾空白裁剪）精确透传
        let mut create_default = BTreeMap::new();
        create_default.insert("thinking_budget".to_owned(), " balanced ".to_owned());
        let create_norm = validate_initial_session_config_with_options_detailed(
            None,
            None,
            &create_default,
            &caps,
        )
        .expect("default value should strip cleanly");
        assert!(create_norm.session_options.is_empty());

        let mut create_override = BTreeMap::new();
        create_override.insert("thinking_budget".to_owned(), " high ".to_owned());
        let create_override_norm = validate_initial_session_config_with_options_detailed(
            None,
            None,
            &create_override,
            &caps,
        )
        .expect("non-default override");
        assert_eq!(
            create_override_norm
                .session_options
                .get("thinking_budget")
                .map(String::as_str),
            Some("high")
        );

        let mut turn_valid = BTreeMap::new();
        turn_valid.insert("turn_tag".to_owned(), " fast-lane ".to_owned());
        let turn_norm = validate_turn_options(&turn_valid, &caps).expect("valid turn option");
        assert_eq!(
            turn_norm.get("turn_tag").map(String::as_str),
            Some("fast-lane")
        );
    }

    #[test]
    fn sess_040_multibyte_utf8_option_byte_bounds() {
        // 键名限制为 ASCII 标识符字符且按字节精确卡 64B vs 65B；值允许多字节 UTF-8 且按 UTF-8 字节精确卡 512B vs 513B。
        let ascii_key_64 = "k".repeat(64);
        let ascii_key_65 = "k".repeat(65);
        assert_eq!(
            validate_options_syntax_detailed(&BTreeMap::from([(
                ascii_key_64.clone(),
                "v".to_owned()
            )])),
            Ok(BTreeMap::from([(ascii_key_64, "v".to_owned())]))
        );
        assert_eq!(
            validate_options_syntax_detailed(&BTreeMap::from([(ascii_key_65, "v".to_owned())])),
            Err(SessionConfigValidationError::InvalidSessionOption)
        );
        assert_eq!(
            validate_options_syntax_detailed(&BTreeMap::from([(
                "中文键".to_owned(),
                "v".to_owned()
            )])),
            Err(SessionConfigValidationError::InvalidSessionOption)
        );

        // "值" 为 3 字节 UTF-8 字符：170 * 3 + 2 = 512 字节放行，170 * 3 + 3 = 513 字节拦截。
        let utf8_val_512 = format!("{}ab", "值".repeat(170));
        let utf8_val_513 = format!("{}abc", "值".repeat(170));
        assert_eq!(utf8_val_512.len(), 512);
        assert_eq!(utf8_val_513.len(), 513);
        assert_eq!(
            validate_options_syntax_detailed(&BTreeMap::from([(
                "k".to_owned(),
                utf8_val_512.clone()
            )])),
            Ok(BTreeMap::from([("k".to_owned(), utf8_val_512)]))
        );
        assert_eq!(
            validate_options_syntax_detailed(&BTreeMap::from([("k".to_owned(), utf8_val_513)])),
            Err(SessionConfigValidationError::InvalidSessionOption)
        );
    }
}
