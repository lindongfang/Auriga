//! 会话级模型与受控权限模式配置更新校验辅助模块（SESS-025）。

use auriga_contract::{ContractErrorCategory, HarnessCapabilities, SessionConfigUpdateParams};

/// 经语法与权威能力校验后的归一化会话配置更新补丁。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedSessionConfigPatch {
    /// 待更新的目标模型标识（未请求更新时为 `None`）。
    pub model: Option<String>,
    /// 待更新的目标权限模式标识（未请求更新时为 `None`）。
    pub permission_mode: Option<String>,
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
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if params.model.is_none() && params.permission_mode.is_none() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let model = match params.model.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };
    let permission_mode = match params.permission_mode.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };
    Ok(NormalizedSessionConfigPatch {
        model,
        permission_mode,
    })
}

/// 对照当前会话权威 [`HarnessCapabilities`] 校验并归一化 [`SessionConfigUpdateParams`]。
///
/// # Errors
///
/// - 输入语法非法或目标值不在当前驱动声明的候选枚举中：返回 [`ContractErrorCategory::InvalidRequest`]；
/// - 请求更新的维度（`models` 或 `permission_modes`）在当前驱动上为空枚举（不支持）：返回 [`ContractErrorCategory::CapabilityUnsupported`]。
pub fn validate_session_config_update(
    params: &SessionConfigUpdateParams,
    caps: &HarnessCapabilities,
) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory> {
    let patch = validate_session_config_syntax(params)?;

    if let Some(ref model_id) = patch.model {
        if caps.models.is_empty() {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if !caps.models.iter().any(|candidate| candidate == model_id) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
    }

    if let Some(ref mode_id) = patch.permission_mode {
        if caps.permission_modes.is_empty() {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if !caps
            .permission_modes
            .iter()
            .any(|candidate| &candidate.id == mode_id)
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
    }

    Ok(patch)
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

        // 越界模型与越界权限模式 -> InvalidRequest。
        assert_eq!(
            validate_session_config_update(
                &SessionConfigUpdateParams {
                    session_id: "sess-1".to_owned(),
                    model: Some("nonexistent-model".to_owned()),
                    permission_mode: None,
                },
                &caps,
            ),
            Err(ContractErrorCategory::InvalidRequest)
        );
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

        // 维度不支持（空数组）-> CapabilityUnsupported。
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
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
    }
}
