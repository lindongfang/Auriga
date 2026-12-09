//! 会话级模型与受控权限模式配置校验辅助模块（SESS-025、SESS-033）。

use auriga_contract::{
    ContractErrorCategory, DriverTrackWire, HarnessCapabilities, SessionConfigUpdateParams,
};

/// 会话级模型标识最大允许 Unicode 字符数。
pub const MAX_SESSION_MODEL_CHARS: usize = 256;

/// 会话级模型标识最大允许 UTF-8 字节数（`O(1)` 体积防御上限）。
pub const MAX_SESSION_MODEL_BYTES: usize = 512;

/// 经语法与权威能力校验后的归一化会话配置补丁。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedSessionConfigPatch {
    /// 待更新的目标模型标识（未请求更新时为 `None`）。
    pub model: Option<String>,
    /// 待更新的目标权限模式标识（未请求更新时为 `None`）。
    pub permission_mode: Option<String>,
}

/// 会话模型与权限模式配置的细粒度校验错误（不含未脱敏参数值）。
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
}

impl SessionConfigValidationError {
    /// 映射到对外契约错误分类。
    #[must_use]
    pub const fn category(self) -> ContractErrorCategory {
        match self {
            Self::PermissionModeUnsupported => ContractErrorCategory::CapabilityUnsupported,
            Self::EmptySessionId
            | Self::EmptyPatch
            | Self::BlankModel
            | Self::InvalidModel
            | Self::BlankPermissionMode
            | Self::PermissionModeOutOfRange => ContractErrorCategory::InvalidRequest,
        }
    }

    /// 返回可直接展示给客户端的脱敏中文错误提示。
    #[must_use]
    pub const fn public_message(self) -> &'static str {
        match self {
            Self::EmptySessionId => "会话标识不能为空",
            Self::EmptyPatch => "未指定需要更新的模型或权限模式",
            Self::BlankModel => "所选模型标识不能为空白",
            Self::InvalidModel => "所选模型标识包含非法控制字符或超过长度上限",
            Self::BlankPermissionMode => "所选权限模式标识不能为空白",
            Self::PermissionModeUnsupported => "当前驱动不支持指定权限模式",
            Self::PermissionModeOutOfRange => "所选权限模式不受当前驱动支持",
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

/// 判断给定驱动能力快照是否属于“尚未经历任何 ACP 握手探测的标准 ACP 冷态基线”。
///
/// 仅当轨道为 [`DriverTrackWire::StandardAcp`] 且模型/权限列表及默认值全为空时返回 `true`，
/// 允许创建期在不拉起子进程的前提下先行登记语法合法的初始配置，待首轮唤醒握手后复核。
#[must_use]
pub fn is_unprobed_standard_acp(caps: &HarnessCapabilities) -> bool {
    caps.driver_track == DriverTrackWire::StandardAcp
        && caps.models.is_empty()
        && caps.permission_modes.is_empty()
        && caps.default_model.is_none()
        && caps.default_permission_mode.is_none()
}

/// 仅执行基础输入语法检查（空白 ID、全空载荷、空白字段值），不依赖驱动能力枚举。
///
/// # Errors
///
/// 当 `session_id` 为空、两个字段同时为 `None` 或任一传入字段为空白串时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn validate_session_config_syntax(
    params: &SessionConfigUpdateParams,
) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory> {
    if params.session_id.trim().is_empty() {
        return Err(SessionConfigValidationError::EmptySessionId.category());
    }
    if params.model.is_none() && params.permission_mode.is_none() {
        return Err(SessionConfigValidationError::EmptyPatch.category());
    }
    let model = normalize_optional_model(params.model.as_deref())
        .map_err(SessionConfigValidationError::category)?;
    let permission_mode = normalize_optional_value(
        params.permission_mode.as_deref(),
        SessionConfigValidationError::BlankPermissionMode,
    )
    .map_err(SessionConfigValidationError::category)?;
    Ok(NormalizedSessionConfigPatch {
        model,
        permission_mode,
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
pub fn validate_session_config_update(
    params: &SessionConfigUpdateParams,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory> {
    let patch = validate_session_config_syntax(params)?;
    validate_configured_against_capabilities(
        patch.model.as_deref(),
        patch.permission_mode.as_deref(),
        caps,
    )?;
    Ok(patch)
}

/// 在 `session_create` 阶段执行零子进程初始 `model` 与 `permission_mode` 前置校验并归一化（细粒度错误版）。
///
/// # Errors
///
/// 空白字符串返回 `BlankModel` / `BlankPermissionMode`；包含控制字符或超长的模型返回 `InvalidModel`；
/// 权限模式枚举越界返回 `PermissionModeOutOfRange`；驱动不支持权限模式维度返回 `PermissionModeUnsupported`。
pub fn validate_initial_session_config_detailed(
    model: Option<&str>,
    permission_mode: Option<&str>,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, SessionConfigValidationError> {
    let norm_model = normalize_optional_model(model)?;
    let norm_mode = normalize_optional_value(
        permission_mode,
        SessionConfigValidationError::BlankPermissionMode,
    )?;
    if norm_model.is_none() && norm_mode.is_none() {
        return Ok(NormalizedSessionConfigPatch {
            model: None,
            permission_mode: None,
        });
    }
    if !is_unprobed_standard_acp(caps) {
        validate_configured_against_capabilities_detailed(
            norm_model.as_deref(),
            norm_mode.as_deref(),
            caps,
        )?;
    }
    Ok(NormalizedSessionConfigPatch {
        model: norm_model,
        permission_mode: norm_mode,
    })
}

/// 在 `session_create` 阶段执行零子进程初始 `model` 与 `permission_mode` 前置校验并归一化。
///
/// 规则如下：
/// 1. 两字段均为 `None` 时直接返回空补丁，保持缺省创建兼容；
/// 2. 任一传入字段裁剪后为空白串，或 `model` 包含控制字符/超长，优先返回 [`ContractErrorCategory::InvalidRequest`]；
/// 3. 模型维度不做控制面静态白名单拦截，交由底层 Harness 最终裁决；若驱动已具备已知权限能力
///    （`Native`、`Unknown` 兜底或已完成过握手发现的 `StandardAcp`），立即对照 `permission_modes` 校验
///    （空枚举返回 `CapabilityUnsupported`，越界返回 `InvalidRequest`）；
/// 4. 仅当目标驱动处于尚未握手探测的 `StandardAcp` 冷态基线时，先行放行语法合法权限模式待首轮唤醒复核。
///
/// # Errors
///
/// 空白字符串、非法模型或已知权限枚举越界返回 [`ContractErrorCategory::InvalidRequest`]；明确不支持权限模式维度返回
/// [`ContractErrorCategory::CapabilityUnsupported`]。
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
    use auriga_contract::{DriverTrackWire, HarnessPermissionModeWire};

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
    #[allow(clippy::too_many_lines)]
    fn validates_syntax_capability_unsupported_and_out_of_range() {
        let caps = sample_caps();

        // 合法双字段（带首尾空白自动归一化）。
        let ok = validate_session_config_update(
            &SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: Some(" gpt-5.4-mini ".to_owned()),
                permission_mode: Some(" read-only ".to_owned()),
            },
            &caps,
        )
        .expect("valid patch");
        assert_eq!(
            ok,
            NormalizedSessionConfigPatch {
                model: Some("gpt-5.4-mini".to_owned()),
                permission_mode: Some("read-only".to_owned()),
            }
        );

        // 空白会话 / 空载荷 / 空白字段。
        for bad in [
            SessionConfigUpdateParams {
                session_id: "   ".to_owned(),
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
            },
            SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: None,
                permission_mode: None,
            },
            SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: Some("  ".to_owned()),
                permission_mode: None,
            },
            SessionConfigUpdateParams {
                session_id: "sess-1".to_owned(),
                model: None,
                permission_mode: Some(String::new()),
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
                },
                &caps,
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/my-model-2026".to_owned()),
                permission_mode: None,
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
                },
                &HarnessCapabilities::default(),
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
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
            })
        );

        // 2. 空白字符串及非法控制字符/超长模型优先拦截为 InvalidRequest（即使驱动为空/未探测/不支持）。
        let unprobed_acp = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        };
        assert!(is_unprobed_standard_acp(&unprobed_acp));
        assert!(!is_unprobed_standard_acp(&HarnessCapabilities::default()));
        assert!(!is_unprobed_standard_acp(&caps));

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
            })
        );
        assert_eq!(
            validate_initial_session_config(Some("custom/unlisted-model"), None, &caps),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/unlisted-model".to_owned()),
                permission_mode: None,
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
            })
        );

        // 4. 已完成过握手发现的标准 ACP（如 Pi 有模型无权限模式）：不再视作未探测。
        let probed_pi = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            models: vec!["claude-sonnet-4".to_owned()],
            default_model: Some("claude-sonnet-4".to_owned()),
            permission_modes: Vec::new(),
            ..HarnessCapabilities::default()
        };
        assert!(!is_unprobed_standard_acp(&probed_pi));
        assert_eq!(
            validate_initial_session_config(Some(" claude-sonnet-4 "), None, &probed_pi),
            Ok(NormalizedSessionConfigPatch {
                model: Some("claude-sonnet-4".to_owned()),
                permission_mode: None,
            })
        );
        assert_eq!(
            validate_initial_session_config(Some("custom-acp-model"), None, &probed_pi),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom-acp-model".to_owned()),
                permission_mode: None,
            })
        );
        assert_eq!(
            validate_initial_session_config(None, Some("read-only"), &probed_pi),
            Err(ContractErrorCategory::CapabilityUnsupported)
        );

        // 5. 未探测过的 StandardAcp 先行放行语法合法配置待唤醒复核。
        assert_eq!(
            validate_initial_session_config(
                Some("  gemini-2.5-pro "),
                Some(" ask "),
                &unprobed_acp,
            ),
            Ok(NormalizedSessionConfigPatch {
                model: Some("gemini-2.5-pro".to_owned()),
                permission_mode: Some("ask".to_owned()),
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
            })
        );

        // 显式选择任意合法自定义模型（无论是否在 capabilities.models）均正常放行。
        assert_eq!(
            validate_initial_session_config_detailed(Some(" custom/my-codex "), None, &caps),
            Ok(NormalizedSessionConfigPatch {
                model: Some("custom/my-codex".to_owned()),
                permission_mode: None,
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
            })
        );
    }
}
