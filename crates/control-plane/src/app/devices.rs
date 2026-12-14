use super::{
    AccessScope, Arc, ConnectionGrant, ContractErrorCategory, ControlPlaneApp, ControlStoreError,
    DEFAULT_PAIRING_TTL_SECONDS, DeviceApproveParams, DeviceListResult, DeviceRevokeParams,
    DeviceRevokeResult, EmptyCommandAck, LocalAdminToken, PairedDeviceSummary, PairedDeviceWrite,
    PairingPollError, PairingPollOutcome, PairingRequestDecideParams, PairingRequestDecidedResult,
    PairingRequestsListResult, PairingSubmitError, PairingSubmitOutcome, PushTargetRecord,
    PushTargetRegisterParams, PushTargetRegisteredResult, PushTargetUnregisteredResult,
    RemoteEnableParams, RemoteEnableRequest, RemoteGatewayStatusResult,
    RemoteGatewayStatusSnapshot, RemotePairingCodeParams, RemotePairingCodeResult, RemotePeerRole,
    STANDARD, current_unix_ms, decode_and_canonicalize_p256_spki_b64,
    decode_and_validate_p256_hpke_public_key_b64, generate_random_push_target_id,
    resolve_pairing_granted_role, sign_push_target_record, sign_trust_record, spawn_blocking,
};
use base64::Engine as _;

impl ControlPlaneApp {
    /// 查询已配对与已撤销设备列表及启动篡改计数（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 信任账本内存锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn device_list(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<DeviceListResult, ContractErrorCategory> {
        let devices = self.trust.list_device_summaries()?;
        Ok(DeviceListResult {
            devices,
            tampered_record_count: self.trust.tampered_record_count(),
        })
    }

    /// 批准新设备配对或重配对已有设备（持 `trust_write_lock` 串行化持久化签名提交、单调更新内存、广播失效与通知 Watch）。
    ///
    /// # Errors
    ///
    /// 设备标识空白、角色非法、公钥无效或持久化/节点密钥不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn device_approve(
        &self,
        admin: &LocalAdminToken,
        params: DeviceApproveParams,
    ) -> Result<PairedDeviceSummary, ContractErrorCategory> {
        let _write_guard = self.trust_write_lock.lock().await;
        self.device_approve_holding_lock(admin, params).await
    }

    async fn device_approve_holding_lock(
        &self,
        admin: &LocalAdminToken,
        params: DeviceApproveParams,
    ) -> Result<PairedDeviceSummary, ContractErrorCategory> {
        if params.device_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let role_str = match params.role {
            RemotePeerRole::Client => "client",
            RemotePeerRole::Notifier => "notifier",
            RemotePeerRole::Unknown => return Err(ContractErrorCategory::InvalidRequest),
        };
        let spki_der = decode_and_canonicalize_p256_spki_b64(&params.public_key_b64)?;
        let canonical_b64 = STANDARD.encode(&spki_der);
        let Some(signer) = self.config.node_key_signer.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };

        let now_ms = current_unix_ms();
        let store = Arc::clone(&self.control_store);
        let write_req = PairedDeviceWrite {
            device_id: params.device_id,
            role: role_str.to_owned(),
            public_key_b64: canonical_b64.clone(),
            push_target_id: None,
            updated_at_ms: now_ms,
        };
        let dev_id_for_sign = write_req.device_id.clone();
        let role_for_sign = write_req.role.clone();
        let sign_fn = Box::new(move |next_gen: u64| {
            sign_trust_record(
                signer.as_ref(),
                &dev_id_for_sign,
                &role_for_sign,
                &canonical_b64,
                next_gen,
                false,
                None,
            )
            .map_err(|_| ControlStoreError::Unavailable("节点密钥签名失败".to_owned()))
        });
        let persisted =
            spawn_blocking(move || store.approve_or_repair_device_record(write_req, sign_fn))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

        let summary = self
            .trust
            .apply_persisted_device_record(admin, &persisted)?;
        self.notify_devices_updated();
        Ok(summary)
    }

    fn map_remote_status_snapshot(
        &self,
        snap: RemoteGatewayStatusSnapshot,
    ) -> RemoteGatewayStatusResult {
        RemoteGatewayStatusResult {
            enabled: snap.enabled,
            listen_addr: snap.listen_addr,
            tls_mode: snap.tls_mode,
            tls_spki_fingerprint: snap.tls_spki_fingerprint,
            active_remote_connections: snap.active_remote_connections,
            active_pairing_windows: self.pending_pairings.active_window_count(),
        }
    }

    /// 查询远程纯协议网关当前运行状态（需持 [`LocalAdminToken`]）。
    #[must_use]
    pub fn remote_status(&self, _admin: &LocalAdminToken) -> RemoteGatewayStatusResult {
        let snap = self.config.remote_gateway_port.current_status();
        self.map_remote_status_snapshot(snap)
    }

    /// 热开启 Direct TLS 1.3 纯协议远程网关（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、证书加载或端口绑定失败时返回 `(ContractErrorCategory, String)`。
    pub async fn remote_enable(
        &self,
        _admin: &LocalAdminToken,
        params: RemoteEnableParams,
    ) -> Result<RemoteGatewayStatusResult, (ContractErrorCategory, String)> {
        let req = RemoteEnableRequest {
            listen_addr: params.listen_addr,
            tls_cert_pem_path: params.tls_cert_pem_path,
            tls_key_pem_path: params.tls_key_pem_path,
        };
        let snap = self.config.remote_gateway_port.enable(req).await?;
        self.session_hub.notify_host_updated();
        Ok(self.map_remote_status_snapshot(snap))
    }

    /// 热关闭远程纯协议网关、排空并释放监听端口（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 网关排空关闭失败时返回 `(ContractErrorCategory, String)`。
    pub async fn remote_disable(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<RemoteGatewayStatusResult, (ContractErrorCategory, String)> {
        let snap = self.config.remote_gateway_port.disable().await?;
        self.session_hub.notify_host_updated();
        Ok(self.map_remote_status_snapshot(snap))
    }

    /// 签发短期 2A 在线配对码窗口（需持 [`LocalAdminToken`] 且远程网关处于开启状态）。
    ///
    /// # Errors
    ///
    /// 远程网关未开启或 `ttl_seconds` 超出 `[min_pairing_ttl_seconds, 600]` 返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn remote_pairing_code(
        &self,
        _admin: &LocalAdminToken,
        params: RemotePairingCodeParams,
    ) -> Result<RemotePairingCodeResult, ContractErrorCategory> {
        let snap = self.config.remote_gateway_port.current_status();
        if !snap.enabled {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let spki_hex = snap
            .tls_spki_fingerprint
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or(ContractErrorCategory::InternalUnavailable)?;
        let advertise_url = if let Some(url) = params.advertise_url {
            let trimmed = url.trim().to_owned();
            if trimmed.is_empty() {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            trimmed
        } else {
            let listen_addr = snap
                .listen_addr
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or(ContractErrorCategory::InvalidRequest)?;
            format!("https://{listen_addr}")
        };
        let ttl = params.ttl_seconds.unwrap_or(DEFAULT_PAIRING_TTL_SECONDS);
        self.pending_pairings.issue_window(
            &self.config.node_id,
            &advertise_url,
            spki_hex,
            ttl,
            self.config.min_pairing_ttl_seconds,
        )
    }

    /// 查询当前未过期在线待审配对请求列表（需持 [`LocalAdminToken`]，绝不含 `pollToken`）。
    ///
    /// # Errors
    ///
    /// 内部锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn pairing_requests_list(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<PairingRequestsListResult, ContractErrorCategory> {
        let requests = self.pending_pairings.list_pending_summaries()?;
        Ok(PairingRequestsListResult { requests })
    }

    /// 在本机管理端裁决待审在线配对请求（无死锁、支持单向最小权限降级、先原子写签名信任账本后再移出待审队列）。
    ///
    /// # Errors
    ///
    /// 携带 `Unknown`、拒绝配对附带 `granted_role`、尝试 `Notifier -> Client` 越权提级或请求不存在/已过期，
    /// 返回 [`ContractErrorCategory::InvalidRequest`]；写库失败保持原 `Pending` 状态并返回对应错误。
    pub async fn pairing_request_decide(
        &self,
        admin: &LocalAdminToken,
        params: PairingRequestDecideParams,
    ) -> Result<PairingRequestDecidedResult, ContractErrorCategory> {
        // 入口前置失败关闭：Unknown 与拒绝时携带 granted_role 不等待锁、不查询队列，直接拒绝。
        if matches!(params.granted_role, Some(RemotePeerRole::Unknown))
            || (!params.approve && params.granted_role.is_some())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let _write_guard = self.trust_write_lock.lock().await;
        let pending = self
            .pending_pairings
            .get_pending_for_decision(&params.request_id)?;
        let effective_role_opt =
            resolve_pairing_granted_role(pending.role, params.approve, params.granted_role)?;

        if params.approve {
            let effective_role = effective_role_opt.ok_or(ContractErrorCategory::InvalidRequest)?;
            let summary = self
                .device_approve_holding_lock(
                    admin,
                    DeviceApproveParams {
                        device_id: pending.device_id.clone(),
                        role: effective_role,
                        public_key_b64: pending.public_key_b64.clone(),
                    },
                )
                .await?;
            let status = self
                .pending_pairings
                .finalize_approved_decision(pending, effective_role)?;
            Ok(PairingRequestDecidedResult {
                request_id: params.request_id,
                status,
                approved_device: Some(summary.into()),
            })
        } else {
            let status = self
                .pending_pairings
                .mark_decided(&params.request_id, false)?;
            Ok(PairingRequestDecidedResult {
                request_id: params.request_id,
                status,
                approved_device: None,
            })
        }
    }

    /// 供宿主远程网关适配器提交在线 2A 待审配对请求（无任何控制面授权）。
    ///
    /// # Errors
    ///
    /// 转发 [`PendingPairingRegistry::submit_request`] 的结构化 HTTP 映射错误。
    pub fn submit_remote_pairing_request(
        &self,
        pairing_token: &str,
        device_id: &str,
        role_raw: &str,
        public_key_b64: &str,
    ) -> Result<PairingSubmitOutcome, PairingSubmitError> {
        self.pending_pairings
            .submit_request(pairing_token, device_id, role_raw, public_key_b64)
    }

    /// 供宿主远程网关适配器查询在线 2A 配对请求状态（需携带匹配的 `poll_token`）。
    ///
    /// # Errors
    ///
    /// 转发 [`PendingPairingRegistry::poll_request`] 的结构化 HTTP 映射错误。
    pub fn poll_remote_pairing_request(
        &self,
        request_id: &str,
        poll_token: &str,
    ) -> Result<PairingPollOutcome, PairingPollError> {
        self.pending_pairings.poll_request(request_id, poll_token)
    }

    /// 撤销指定已配对设备并广播 `DeviceRevoked` 主动断开活跃连接（持 `trust_write_lock` 串行化）。
    ///
    /// # Errors
    ///
    /// `device_id` 空白或持久化/签名不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn device_revoke(
        &self,
        admin: &LocalAdminToken,
        params: DeviceRevokeParams,
    ) -> Result<DeviceRevokeResult, ContractErrorCategory> {
        if params.device_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let Some(signer) = self.config.node_key_signer.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };

        let _write_guard = self.trust_write_lock.lock().await;
        let now_ms = current_unix_ms();
        let store = Arc::clone(&self.control_store);
        let device_id = params.device_id.clone();
        let persisted_opt = spawn_blocking(move || {
            let existing = store
                .list_paired_device_records()?
                .into_iter()
                .find(|r| r.device_id == device_id);
            let Some(prev) = existing else {
                return Ok(None);
            };
            if prev.revoked {
                return Ok(None);
            }
            let dev_for_sign = prev.device_id;
            let role_for_sign = prev.role;
            let pubkey_for_sign = prev.public_key_b64;
            let push_for_sign = prev.push_target_id;
            let sign_fn = Box::new(move |next_gen: u64| {
                sign_trust_record(
                    signer.as_ref(),
                    &dev_for_sign,
                    &role_for_sign,
                    &pubkey_for_sign,
                    next_gen,
                    true,
                    push_for_sign.as_deref(),
                )
                .map_err(|_| ControlStoreError::Unavailable("节点密钥签名失败".to_owned()))
            });
            store.revoke_paired_device_record(&device_id, now_ms, sign_fn)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|err| ContractErrorCategory::from(&err))?;

        let Some(persisted) = persisted_opt else {
            return Ok(DeviceRevokeResult {
                device_id: params.device_id,
                revoked: false,
                auth_generation: None,
            });
        };

        let summary = self
            .trust
            .apply_persisted_device_record(admin, &persisted)?;
        self.notify_devices_updated();
        Ok(DeviceRevokeResult {
            device_id: summary.device_id,
            revoked: true,
            auth_generation: Some(summary.auth_generation),
        })
    }

    /// 移动客户端（`RemoteClient`）为其自身自助登记或覆盖推送目标与 HPKE 公钥（持 `trust_write_lock` 串行化）。
    ///
    /// # Errors
    ///
    /// 非 `RemoteClient`、连接授权失效、中继不存在或非活跃、HPKE 公钥不合法或持久化/签名失败时返回协议错误分类。
    pub async fn push_target_register(
        &self,
        grant: &ConnectionGrant,
        params: PushTargetRegisterParams,
    ) -> Result<PushTargetRegisteredResult, ContractErrorCategory> {
        if grant.access_scope() != AccessScope::RemoteClient {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(client_device_id) = grant.device_id().map(str::to_owned) else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        let notifier_device_id = params.notifier_device_id.trim().to_owned();
        if notifier_device_id.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let (_raw_pk, canonical_hpke_b64) =
            decode_and_validate_p256_hpke_public_key_b64(&params.hpke_public_key_b64)?;
        let Some(signer) = self.config.node_key_signer.as_ref().map(Arc::clone) else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };

        let _write_guard = self.trust_write_lock.lock().await;
        if !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let auth_generation = grant.auth_generation();
        let push_target_id = generate_random_push_target_id()?;
        let record_signature = sign_push_target_record(
            signer.as_ref(),
            &client_device_id,
            &notifier_device_id,
            &push_target_id,
            &canonical_hpke_b64,
            auth_generation,
        )?;
        let now_ms = current_unix_ms();
        let record = PushTargetRecord {
            client_device_id,
            notifier_device_id,
            push_target_id,
            hpke_public_key_b64: canonical_hpke_b64,
            auth_generation,
            record_signature,
            updated_at_ms: now_ms,
        };
        let store = Arc::clone(&self.control_store);
        let persisted = spawn_blocking(move || store.upsert_push_target_record(record))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        self.trust.apply_persisted_push_target(grant, &persisted)?;
        self.notify_devices_updated();
        self.session_hub
            .attention_tracker()
            .notify_target_registered(&persisted.notifier_device_id, &persisted.push_target_id);
        Ok(PushTargetRegisteredResult {
            push_target_id: persisted.push_target_id,
            notifier_device_id: persisted.notifier_device_id,
            updated_at_ms: persisted.updated_at_ms,
        })
    }

    /// 移动客户端（`RemoteClient`）为其自身自助注销推送目标绑定（持 `trust_write_lock` 串行化）。
    ///
    /// # Errors
    ///
    /// 非 `RemoteClient`、连接授权失效或持久化存储失败时返回协议错误分类。
    pub async fn push_target_unregister(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<PushTargetUnregisteredResult, ContractErrorCategory> {
        if grant.access_scope() != AccessScope::RemoteClient {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(client_device_id) = grant.device_id().map(str::to_owned) else {
            return Err(ContractErrorCategory::Unauthorized);
        };

        let _write_guard = self.trust_write_lock.lock().await;
        if !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let store = Arc::clone(&self.control_store);
        let removed_id =
            spawn_blocking(move || store.delete_push_target_for_client(&client_device_id))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

        let _ = self.trust.remove_push_target_for_client(grant)?;
        self.notify_devices_updated();
        Ok(PushTargetUnregisteredResult {
            removed: removed_id.is_some(),
            push_target_id: removed_id,
        })
    }

    /// 触发宿主确定性停机流程（需持 [`LocalAdminToken`]）。
    ///
    /// # Errors
    ///
    /// 当前实现总返回受理成功。
    pub fn request_host_shutdown(
        &self,
        _admin: &LocalAdminToken,
    ) -> Result<EmptyCommandAck, ContractErrorCategory> {
        self.shutdown_trigger.cancel();
        Ok(EmptyCommandAck { accepted: true })
    }
}
