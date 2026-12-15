use super::{
    AccessScope, Arc, CancellationToken, ConnectionGrant, ContractErrorCategory, ControlPlaneApp,
    HarnessConfigListResult, HarnessConfigRemoveParams, HarnessConfigRemoveResult,
    HarnessConfigUpdateParams, HarnessReloadEnvParams, HarnessReloadEnvResult,
    HarnessRuntimeConfigItem, HashMap, HostBackupCreateParams, HostBackupCreatedResult,
    HostDoctorSummary, HostLogLevel, HostStatusSnapshot, KeyProtectionLevel, LocalAdminToken,
    PRODUCT_VERSION, PROTOCOL_VERSION, StorageCompactColdParams, StorageCompactColdResult,
    StorageStatsResult, current_unix_ms, spawn_blocking, validate_host_backup_output_path,
};

impl ControlPlaneApp {
    /// 返回宿主停机通知取消令牌（当受理 `HostShutdown` 指令时触发）。
    #[must_use]
    pub fn shutdown_trigger(&self) -> CancellationToken {
        self.shutdown_trigger.clone()
    }

    /// 查询宿主实时运行概要状态（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 内部状态异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn host_status(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<HostStatusSnapshot, ContractErrorCategory> {
        let active_sessions = self.session_hub.active_session_count().await;
        Ok(self.build_host_status_snapshot(active_sessions))
    }

    pub(super) fn build_host_status_snapshot(&self, active_sessions: u32) -> HostStatusSnapshot {
        let (identity_fingerprint, key_protection) =
            self.config.node_key_signer.as_ref().map_or_else(
                || (None, KeyProtectionLevel::Unknown),
                |signer| {
                    (
                        Some(signer.identity_fingerprint().to_owned()),
                        signer.protection_level(),
                    )
                },
            );
        let remote_snap = self.config.remote_gateway_port.current_status();
        let remote_gateway_enabled =
            remote_snap.enabled || (self.config.remote_gateway_enabled_probe)();
        HostStatusSnapshot {
            node_id: self.config.node_id.clone(),
            protocol_version: PROTOCOL_VERSION,
            product_version: PRODUCT_VERSION.to_owned(),
            active_sessions,
            remote_gateway_enabled,
            identity_fingerprint,
            key_protection,
            trust_tampered_count: self.trust.tampered_record_count(),
            remote_listen_addr: remote_snap.listen_addr,
            remote_tls_spki_fingerprint: remote_snap.tls_spki_fingerprint,
            effective_log_level: self.config.effective_log_level,
            log_level_elevated: self.config.log_level_elevated
                || self.config.effective_log_level.is_elevated(),
        }
    }

    /// 执行脱敏宿主环境异步诊断汇总（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 存储不可用时返回 [`ContractErrorCategory::InternalUnavailable`]，并透传宿主诊断错误。
    pub async fn host_doctor(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<HostDoctorSummary, ContractErrorCategory> {
        let control_store = Arc::clone(&self.control_store);
        spawn_blocking(move || control_store.readiness())
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        let mut summary = (self.config.doctor_probe)().await?;
        if let Some(signer) = &self.config.node_key_signer {
            if summary.identity_fingerprint.is_none() {
                summary.identity_fingerprint = Some(signer.identity_fingerprint().to_owned());
            }
            if summary.key_protection == KeyProtectionLevel::Unknown {
                summary.key_protection = signer.protection_level();
            }
            if summary.key_protection == KeyProtectionLevel::DegradedKeyFile {
                summary.key_degraded = true;
            }
        }
        summary.trust_tampered_count = summary
            .trust_tampered_count
            .max(self.trust.tampered_record_count());
        if self.config.effective_log_level != HostLogLevel::Info
            && summary.effective_log_level == HostLogLevel::Info
            && !summary.log_level_elevated
        {
            summary.effective_log_level = self.config.effective_log_level;
            summary.log_level_elevated = self.config.log_level_elevated;
        }
        summary.log_level_elevated |= summary.effective_log_level.is_elevated();
        Ok(summary)
    }

    /// 查询节点内置 Harness 配置与能力状态。
    ///
    /// - 持有 [`LocalAdminToken`]（`LocalOwner` / `LocalAdmin`）：返回包含 `custom_program`、`detected_program` 与 `default_permission_mode` 的完整视图；
    /// - 仅持有会话读权限（如 `RemoteClient`）：允许只读获取 `{ harnessId, enabled, defaultPermissionMode, capabilities }`，并强制抹除宿主机本地物理路径；
    /// - 无管理及读权限（如 `RemoteNotifier`）：拒绝并返回 [`ContractErrorCategory::Unauthorized`]。
    ///
    /// # Errors
    ///
    /// 权限不足或底层适配器不支持/不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn harness_config_list(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<HarnessConfigListResult, ContractErrorCategory> {
        if grant.read_token().is_none() && grant.admin_token().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let mut harnesses = self.harness_port.list_harness_configs().await?;
        let probed_caps: HashMap<_, _> = harnesses
            .iter()
            .filter(|h| h.enabled)
            .map(|h| (h.harness_id.clone(), h.capabilities.clone()))
            .collect();
        self.session_hub
            .refresh_probed_harness_capabilities(&probed_caps);
        let mut available_catalog = self.harness_port.list_harness_catalog().await?;
        // 失败关闭：无本机管理令牌（如 RemoteClient）一律抹除宿主机本地物理路径与自定义启动参数。
        if grant.admin_token().is_none() {
            for item in &mut harnesses {
                item.custom_program = None;
                item.detected_program = None;
                item.custom_args.clear();
            }
            for entry in &mut available_catalog {
                entry.detected_program = None;
                entry.default_args.clear();
            }
        }
        Ok(HarnessConfigListResult {
            harnesses,
            available_catalog,
        })
    }

    /// 更新本机节点指定 Harness 运行配置（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、包含被禁用的批处理扩展名或底层不可用时返回 [`ContractErrorCategory`]。
    pub async fn harness_config_update(
        &self,
        _admin: &LocalAdminToken,
        params: HarnessConfigUpdateParams,
    ) -> Result<HarnessRuntimeConfigItem, ContractErrorCategory> {
        if params.harness_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        self.harness_port.update_harness_config(params).await
    }

    /// 按需移除本地声明式 Harness 集成项（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// `harness_id` 空白时返回 [`ContractErrorCategory::InvalidRequest`]；底层适配器未实现时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn harness_config_remove(
        &self,
        _admin: &LocalAdminToken,
        params: HarnessConfigRemoveParams,
    ) -> Result<HarnessConfigRemoveResult, ContractErrorCategory> {
        let trimmed = params.harness_id.trim();
        if trimmed.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        self.harness_port
            .remove_harness_config(HarnessConfigRemoveParams {
                harness_id: trimmed.to_owned(),
            })
            .await
    }

    /// 显式重载本机登录环境并平滑换代受影响驱动（需持 [`LocalAdminToken`]，D9）。
    ///
    /// # Errors
    ///
    /// 指定了空白 `harness_id` 时返回 [`ContractErrorCategory::InvalidRequest`]；底层适配器未实现时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn harness_reload_env(
        &self,
        _admin: &LocalAdminToken,
        params: HarnessReloadEnvParams,
    ) -> Result<HarnessReloadEnvResult, ContractErrorCategory> {
        let normalized_id = match params.harness_id {
            Some(id) => {
                let trimmed = id.trim();
                if trimmed.is_empty() {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                Some(trimmed.to_owned())
            }
            None => None,
        };
        self.harness_port
            .reload_env(HarnessReloadEnvParams {
                harness_id: normalized_id,
            })
            .await
    }

    /// 经由宿主在线写线程导出一致性 `control.db` 封包（需持 [`LocalAdminToken`]，`LocalOwner`/`LocalAdmin` 均可用）。
    ///
    /// # Errors
    ///
    /// 目标路径非物理绝对路径（含相对路径、`~` 开头未展开路径、控制字符、空白或尾部目录斜杠）、
    /// 自覆写冲突或写盘失败时返回对应 [`ContractErrorCategory`]。
    pub async fn host_backup_create(
        &self,
        _admin: &LocalAdminToken,
        params: HostBackupCreateParams,
    ) -> Result<HostBackupCreatedResult, ContractErrorCategory> {
        let output_path = validate_host_backup_output_path(&params.output_path)?.to_owned();
        let port = Arc::clone(&self.config.host_backup_port);
        spawn_blocking(move || port.create_consistent_backup(&output_path))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 只读查询节点存储拆解账单与软水位提示（对 `RemoteClient` 强制脱敏隐匿宿主机本地绝对路径）。
    ///
    /// # Errors
    ///
    /// 权限不足或底层存储不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn storage_stats(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<StorageStatsResult, ContractErrorCategory> {
        if grant.read_token().is_none() && grant.admin_token().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let store = Arc::clone(&self.control_store);
        let port = Arc::clone(&self.config.storage_maintenance_port);
        let redact_paths = grant.admin_token().is_none()
            && matches!(grant.access_scope(), AccessScope::RemoteClient);
        let mut res = spawn_blocking(move || {
            let archived_ids: Vec<String> = store
                .list_sessions(true)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .into_iter()
                .filter(|record| record.archived)
                .map(|record| record.session_id)
                .collect();
            port.query_storage_stats(&archived_ids)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

        if redact_paths {
            for entry in &mut res.native_harness_dirs {
                entry.display_path = None;
            }
        }
        Ok(res)
    }

    /// 触发无损 L1 冷态过程条目折叠（根据 `archived_min_age_days` 从控制库筛选已归档会话范围）。
    ///
    /// # Errors
    ///
    /// 权限不足、参数非法或底层存储维护失败时返回对应 [`ContractErrorCategory`]。
    pub async fn storage_compact_cold(
        &self,
        grant: &ConnectionGrant,
        params: StorageCompactColdParams,
    ) -> Result<StorageCompactColdResult, ContractErrorCategory> {
        if grant.write_token().is_none() && grant.admin_token().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let store = Arc::clone(&self.control_store);
        let port = Arc::clone(&self.config.storage_maintenance_port);
        let days = params.archived_min_age_days.unwrap_or(0);
        let cutoff_ms = if days == 0 {
            None
        } else {
            let age_ms = i64::from(days).saturating_mul(86_400_000);
            Some(current_unix_ms().saturating_sub(age_ms))
        };
        spawn_blocking(move || {
            let archived_ids: Vec<String> = store
                .list_sessions(true)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .into_iter()
                .filter(|record| {
                    record.archived && cutoff_ms.is_none_or(|cutoff| record.updated_at_ms <= cutoff)
                })
                .map(|record| record.session_id)
                .collect();
            port.compact_cold_history(&archived_ids, params)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }
}
