use super::{
    CommandOutcome, CommandPayload, CommandResponse, ConnectionGrant, ContractErrorCategory,
    ControlPlaneApp, err_outcome, map_outcome, map_prompt_outcome, unauthorized_outcome,
};
use crate::domain::ops::{CommandAuthRequirement as Auth, command_operation_meta};

impl ControlPlaneApp {
    /// 在受 `(clientId, requestId)` 两级有界幂等与在途防重保护下执行控制指令。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn execute_idempotent_command(
        &self,
        grant: &ConnectionGrant,
        request_id: &str,
        command: CommandPayload,
    ) -> CommandOutcome {
        self.execute_in_group(self.lease_owner(grant), grant, request_id, command)
            .await
    }

    pub(crate) async fn execute_in_group(
        &self,
        owner: super::LeaseOwner,
        grant: &ConnectionGrant,
        request_id: &str,
        command: CommandPayload,
    ) -> CommandOutcome {
        if !self.trust.is_grant_current(grant) {
            return CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                message: "连接授权已失效".to_owned(),
            };
        }
        if let CommandPayload::ReadOnlyExtension(cmd) = &command {
            if grant.owner_token().is_none() {
                return unauthorized_outcome("需要本机所有者授权");
            }
            // 不同未来值会规范化为同一 Unknown，必须在幂等指纹计算前拒绝。
            if cmd.operation == auriga_protocol::ExtensionOp::Unknown
                || cmd.kind == Some(auriga_protocol::ExtensionKind::Unknown)
            {
                return err_outcome(ContractErrorCategory::InvalidRequest, "未知扩展操作或事件");
            }
        }
        let is_history = matches!(
            command,
            CommandPayload::SessionHistoryPage(_)
                | CommandPayload::HistoryDetail(_)
                | CommandPayload::SessionSubagentsList(_)
        );
        let allowed = match command_operation_meta(&command).auth {
            Auth::LocalOwnerOnly => grant.owner_token().is_some(),
            Auth::LocalAdminOnly => grant.admin_token().is_some(),
            Auth::SessionRead => grant.read_token().is_some(),
            Auth::SessionWrite => grant.write_token().is_some(),
            Auth::SessionReadOrLocalAdmin => {
                grant.read_token().is_some() || grant.admin_token().is_some()
            }
            Auth::SessionWriteOrLocalAdmin => {
                grant.write_token().is_some() || grant.admin_token().is_some()
            }
            Auth::RemoteClientOnly => {
                grant.remote_role() == Some(auriga_protocol::RemotePeerRole::Client)
            }
        };
        if !allowed {
            return unauthorized_outcome("当前连接无命令权限");
        }
        let Some(subject) = self.trust.receipt_subject(grant) else {
            return unauthorized_outcome("授权已失效");
        };
        let client_id = grant.client_id();
        let command_for_exec = command.clone();
        let result = self
            .idempotency
            .execute_for_subject(
                client_id,
                request_id,
                &command,
                &subject,
                move || async move {
                    self.dispatch_authorized_command(request_id, owner, grant, command_for_exec)
                        .await
                },
            )
            .await;
        let result = if is_history && let CommandOutcome::Ok { response } = result {
            self.validate_history(grant, command, response).await
        } else {
            result
        };
        if is_history && !self.trust.is_grant_current(grant) {
            return unauthorized_outcome("连接授权已失效");
        }
        result
    }

    async fn validate_history(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
        mut response: CommandResponse,
    ) -> CommandOutcome {
        use crate::ports::snapshot::HistoryError;
        let Some(token) = grant.read_token() else {
            return unauthorized_outcome("无历史读取权限");
        };
        let owner = token.history_owner();
        let reader = self.snapshot_reader.clone();
        let control = self.control_store.clone();
        let checked = tokio::task::spawn_blocking(move || {
            let root = match &command {
                CommandPayload::SessionHistoryPage(p) => &p.session_id,
                CommandPayload::SessionSubagentsList(p) => &p.session_id,
                CommandPayload::HistoryDetail(p) => &p.session_id,
                _ => return Err(HistoryError::Invalid),
            };
            control
                .get_session(root)
                .map_err(|_| HistoryError::Restart)?
                .ok_or(HistoryError::Restart)?;
            reader.validate_delivery(owner, &command, &mut response)?;
            Ok(response)
        })
        .await
        .unwrap_or(Err(HistoryError::Restart));
        match checked {
            Ok(response) => CommandOutcome::Ok { response },
            Err(e) => {
                let (category, public) = e.public();
                err_outcome(category, public)
            }
        }
    }
    async fn manage_extension(
        &self,
        grant: &ConnectionGrant,
        request_id: &str,
        cmd: auriga_protocol::ExtensionCommand,
    ) -> CommandOutcome {
        if cmd.node_id != self.config.node_id {
            return err_outcome(ContractErrorCategory::InvalidRequest, "扩展节点不匹配");
        }
        let Some(bus) = self.session_hub.extensions() else {
            return err_outcome(ContractErrorCategory::InternalUnavailable, "扩展不可用");
        };
        let Ok(fingerprint) = crate::domain::ops::command_payload_sha256(
            &CommandPayload::ReadOnlyExtension(cmd.clone()),
        ) else {
            return err_outcome(
                ContractErrorCategory::InternalUnavailable,
                "扩展请求摘要失败",
            );
        };
        let entry = crate::ports::control_store::PersistentIdempotencyEntry {
            client_id: grant.client_id().to_owned(),
            request_id: request_id.to_owned(),
            fingerprint,
            receipt: crate::ports::control_store::Receipt::Unavailable,
            created_at_ms: crate::domain::ops::current_unix_ms(),
        };

        map_outcome(
            tokio::task::spawn_blocking(move || bus.manage(&cmd, entry))
                .await
                .unwrap_or(Err(ContractErrorCategory::InternalUnavailable)),
            CommandResponse::ReadOnlyExtension,
            "扩展操作失败",
        )
    }

    async fn dispatch_authorized_command(
        &self,
        request_id: &str,
        owner: super::LeaseOwner,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        if !self.trust.is_grant_current(grant) {
            return CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                message: "连接授权已失效".to_owned(),
            };
        }
        match command {
            CommandPayload::ReadOnlyExtension(cmd) => {
                self.manage_extension(grant, request_id, cmd).await
            }
            CommandPayload::HostStatus(_)
            | CommandPayload::HostDoctor(_)
            | CommandPayload::HostShutdown(_)
            | CommandPayload::HostBackupCreate(_)
            | CommandPayload::HarnessConfigList(_)
            | CommandPayload::HistoryDetail(_)
            | CommandPayload::SessionHistoryPage(_)
            | CommandPayload::SessionSubagentsList(_)
            | CommandPayload::SessionList(_)
            | CommandPayload::ExternalSessionsList(_)
            | CommandPayload::ExternalSessionPreview(_)
            | CommandPayload::WorkspaceFilesList(_)
            | CommandPayload::WorkspaceReadFile(_) => bound_workspace_result(
                request_id,
                self.dispatch_admin_or_read_command(grant, command).await,
            ),
            CommandPayload::DeviceList(_)
            | CommandPayload::DeviceApprove(_)
            | CommandPayload::DeviceRevoke(_)
            | CommandPayload::RemoteStatus(_)
            | CommandPayload::RemoteEnable(_)
            | CommandPayload::RemoteDisable(_)
            | CommandPayload::RemotePairingCode(_)
            | CommandPayload::PairingRequestsList(_)
            | CommandPayload::PairingRequestDecide(_)
            | CommandPayload::HarnessConfigUpdate(_)
            | CommandPayload::HarnessConfigRemove(_)
            | CommandPayload::HarnessReloadEnv(_) => {
                self.dispatch_device_admin_command(grant, command).await
            }
            CommandPayload::SessionCreate(_)
            | CommandPayload::SessionRename(_)
            | CommandPayload::SessionConfigUpdate(_)
            | CommandPayload::SessionPrompt(_)
            | CommandPayload::SessionCancel(_)
            | CommandPayload::SessionSteer(_)
            | CommandPayload::SessionFork(_)
            | CommandPayload::SessionRevert(_)
            | CommandPayload::SessionReview(_)
            | CommandPayload::ApprovalDecide(_)
            | CommandPayload::ElicitationRespond(_)
            | CommandPayload::BlobLeaseRelease(_)
            | CommandPayload::HostListDirectories(_)
            | CommandPayload::HostCreateDirectory(_) => {
                self.dispatch_session_write_command(
                    #[cfg(feature = "test-support")]
                    request_id,
                    owner,
                    grant,
                    command,
                )
                .await
            }
            CommandPayload::PushTargetRegister(params) => map_outcome(
                self.push_target_register(grant, params).await,
                CommandResponse::PushTargetRegister,
                "绑定推送目标失败",
            ),
            CommandPayload::PushTargetUnregister(_) => map_outcome(
                self.push_target_unregister(grant).await,
                CommandResponse::PushTargetUnregister,
                "注销推送目标失败",
            ),
            CommandPayload::SessionArchive(_)
            | CommandPayload::SessionDeleteHard(_)
            | CommandPayload::ExternalSessionPrompt(_) => {
                self.dispatch_lifecycle_write_command(owner, grant, command)
                    .await
            }
            CommandPayload::StorageStats(_) | CommandPayload::StorageCompactCold(_) => {
                self.dispatch_storage_command(grant, command).await
            }
            CommandPayload::ElicitationOpenUrl(params) => {
                if grant.owner_token().is_none() {
                    return unauthorized_outcome("仅本机桌面所有者可执行外部网页授权跳转");
                }
                map_outcome(
                    self.session_hub.open_elicitation_url(params).await,
                    CommandResponse::ElicitationOpenUrl,
                    "打开外部授权页面失败",
                )
            }
        }
    }

    async fn dispatch_fork(
        &self,
        _write: &super::SessionWriteToken,
        params: super::SessionForkParams,
    ) -> CommandOutcome {
        use crate::domain::session_hub::ForkFailure;
        match self
            .session_hub
            .fork_detailed(
                &params.session_id,
                params.use_worktree,
                params.base_branch,
                params.new_branch,
            )
            .await
        {
            Err(ForkFailure::Worktree(error)) => {
                err_outcome(error.category(), error.public_message())
            }
            Err(ForkFailure::IncompleteCleanup) => err_outcome(
                ContractErrorCategory::InternalUnavailable,
                "派生分支会话失败，工作树补偿未完成",
            ),
            result => map_outcome(
                result.map_err(ForkFailure::category),
                CommandResponse::SessionFork,
                "派生分支会话失败",
            ),
        }
    }

    async fn dispatch_session_write_command(
        &self,
        #[cfg(feature = "test-support")] request_id: &str,
        owner: super::LeaseOwner,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        let Some(write) = grant.write_token() else {
            let msg = match command {
                CommandPayload::ApprovalDecide(_) => "当前连接范围无权限审批裁决资格",
                CommandPayload::ElicitationRespond(_) => "当前连接范围无结构化提问回答权限",
                CommandPayload::BlobLeaseRelease(_) => "当前连接范围无附件租约释放权限",
                CommandPayload::HostListDirectories(_) => "当前连接范围无宿主机目录浏览权限",
                CommandPayload::HostCreateDirectory(_) => "当前连接范围无宿主机目录创建权限",
                _ => "当前连接范围无会话写入权限",
            };
            return unauthorized_outcome(msg);
        };
        match command {
            CommandPayload::SessionCreate(params) => {
                match self.session_create_detailed(write, params).await {
                    Ok(res) => CommandOutcome::Ok {
                        response: CommandResponse::SessionCreate(res),
                    },
                    Err(err) => err_outcome(err.category(), err.public_message()),
                }
            }
            CommandPayload::SessionRename(params) => map_outcome(
                self.session_rename(write, params).await,
                CommandResponse::SessionRename,
                "重命名会话失败",
            ),
            CommandPayload::SessionConfigUpdate(params) => map_outcome(
                self.session_config_update(write, params).await,
                CommandResponse::SessionConfigUpdate,
                "更新会话配置失败",
            ),
            CommandPayload::SessionPrompt(params) => map_prompt_outcome(
                self.session_prompt_detailed(
                    owner,
                    write,
                    params,
                    #[cfg(feature = "test-support")]
                    Some(request_id.to_owned()),
                )
                .await,
                CommandResponse::SessionPrompt,
                "提交提示词失败",
            ),
            CommandPayload::SessionCancel(params) => map_outcome(
                self.session_cancel(write, params).await,
                CommandResponse::SessionCancel,
                "取消会话失败",
            ),
            CommandPayload::SessionSteer(params) => map_outcome(
                self.session_steer_in_group(owner, write, params).await,
                CommandResponse::SessionSteer,
                "活跃回合实时插话失败",
            ),
            CommandPayload::SessionFork(params) => self.dispatch_fork(write, params).await,
            CommandPayload::SessionRevert(params) => map_outcome(
                self.session_revert(write, params).await,
                CommandResponse::SessionRevert,
                "回退会话历史失败",
            ),
            CommandPayload::SessionReview(params) => map_outcome(
                self.session_review(write, params).await,
                CommandResponse::SessionReview,
                "启动原生代码审查失败",
            ),
            CommandPayload::ApprovalDecide(params) => map_outcome(
                self.approval_decide(grant, write, params).await,
                CommandResponse::ApprovalDecide,
                "权限审批裁决被拒绝",
            ),
            CommandPayload::ElicitationRespond(params) => map_outcome(
                self.elicitation_respond(write, grant.owner_token().is_some(), params)
                    .await,
                CommandResponse::ElicitationRespond,
                "提交结构化提问裁决失败",
            ),
            CommandPayload::BlobLeaseRelease(params) => map_outcome(
                self.release_ephemeral_blob(owner, write, params).await,
                CommandResponse::BlobLeaseRelease,
                "释放临时附件租约失败",
            ),
            CommandPayload::HostListDirectories(params) => map_outcome(
                self.host_list_directories(write, params).await,
                CommandResponse::HostListDirectories,
                "浏览宿主机目录失败",
            ),
            CommandPayload::HostCreateDirectory(params) => {
                match self.host_create_directory_detailed(write, params).await {
                    Ok(res) => CommandOutcome::Ok {
                        response: CommandResponse::HostCreateDirectory(res),
                    },
                    Err(err) => err_outcome(err.category(), err.public_message()),
                }
            }
            _ => unreachable!("仅会话写入与审批/租约指令应分发到此路由"),
        }
    }

    async fn dispatch_storage_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        match command {
            CommandPayload::StorageStats(_) => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return unauthorized_outcome("当前连接范围无存储账单查看权限");
                }
                map_outcome(
                    self.storage_stats(grant).await,
                    CommandResponse::StorageStats,
                    "查询节点存储账单失败",
                )
            }
            CommandPayload::StorageCompactCold(params) => {
                if grant.write_token().is_none() && grant.admin_token().is_none() {
                    return unauthorized_outcome("当前连接范围无冷态存储瘦身权限");
                }
                map_outcome(
                    self.storage_compact_cold(grant, params).await,
                    CommandResponse::StorageCompactCold,
                    "执行冷态存储瘦身失败",
                )
            }
            _ => unreachable!("仅存储账单与冷态瘦身指令应分发到存储维护路由"),
        }
    }

    async fn dispatch_lifecycle_write_command(
        &self,
        owner: super::LeaseOwner,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        match command {
            CommandPayload::SessionArchive(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话归档权限");
                };
                map_outcome(
                    self.session_archive(write, params).await,
                    CommandResponse::SessionArchive,
                    "更新会话归档状态失败",
                )
            }
            CommandPayload::SessionDeleteHard(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无会话删除权限");
                };
                map_outcome(
                    self.session_delete_hard(write, params).await,
                    CommandResponse::SessionDeleteHard,
                    "硬删除会话失败",
                )
            }
            CommandPayload::ExternalSessionPrompt(params) => {
                let Some(write) = grant.write_token() else {
                    return unauthorized_outcome("当前连接范围无外部会话恢复与写入权限");
                };
                map_prompt_outcome(
                    self.external_session_prompt_detailed(owner, write, params)
                        .await,
                    CommandResponse::ExternalSessionPrompt,
                    "恢复或提示外部原生会话失败",
                )
            }
            _ => unreachable!("仅归档、硬删除与外部会话提示应分发到生命周期写命令路由"),
        }
    }

    async fn dispatch_admin_or_read_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        match command {
            CommandPayload::HostStatus(_) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.host_status(admin).await,
                    CommandResponse::HostStatus,
                    "查询宿主状态失败",
                )
            }
            CommandPayload::HostDoctor(_) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.host_doctor(admin).await,
                    CommandResponse::HostDoctor,
                    "执行宿主诊断失败",
                )
            }
            CommandPayload::HostShutdown(_) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    Ok(self.request_host_shutdown(admin)),
                    CommandResponse::HostShutdown,
                    "请求宿主停机失败",
                )
            }
            CommandPayload::HostBackupCreate(params) => {
                let Some(admin) = grant.admin_token() else {
                    return unauthorized_outcome("缺少本机管理令牌");
                };
                map_outcome(
                    self.host_backup_create(admin, params).await,
                    CommandResponse::HostBackupCreate,
                    "创建宿主一致性备份失败",
                )
            }
            CommandPayload::HarnessConfigList(_) => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return unauthorized_outcome("当前连接范围无 Harness 能力查询权限");
                }
                map_outcome(
                    self.harness_config_list(grant).await,
                    CommandResponse::HarnessConfigList,
                    "查询 Harness 运行配置失败",
                )
            }
            CommandPayload::HistoryDetail(_)
            | CommandPayload::SessionHistoryPage(_)
            | CommandPayload::SessionSubagentsList(_)
            | CommandPayload::SessionList(_)
            | CommandPayload::ExternalSessionsList(_)
            | CommandPayload::ExternalSessionPreview(_)
            | CommandPayload::WorkspaceFilesList(_)
            | CommandPayload::WorkspaceReadFile(_) => {
                self.dispatch_read_command(grant, command).await
            }
            _ => err_outcome(
                ContractErrorCategory::InvalidRequest,
                "未受支持的只读或管理命令",
            ),
        }
    }

    async fn dispatch_history(
        &self,
        read: &crate::domain::trust::ClientReadToken,
        command: CommandPayload,
    ) -> CommandOutcome {
        use crate::ports::snapshot::HistoryError;
        let initial_recovery =
            matches!(&command, CommandPayload::SessionHistoryPage(p) if p.target_seq.is_some());
        let attempt = || async {
            let command = command.clone();
            let owner = read.history_owner();
            let control = self.control_store.clone();
            let reader = self.snapshot_reader.clone();
            let sink = self.snapshot_sink.clone();
            tokio::task::spawn_blocking(move || {
                let root = match &command {
                    CommandPayload::HistoryDetail(p) => &p.session_id,
                    CommandPayload::SessionHistoryPage(p) => &p.session_id,
                    _ => return Err(HistoryError::Invalid),
                };
                let exists = || {
                    control
                        .get_session(root)
                        .map_err(|_| HistoryError::Restart)?
                        .ok_or(HistoryError::Invalid)
                };
                exists()?;
                let response = match &command {
                    CommandPayload::HistoryDetail(p) => {
                        CommandResponse::HistoryDetail(reader.detail(owner, p)?)
                    }
                    CommandPayload::SessionHistoryPage(p) => {
                        if !initial_recovery && p.continuation.is_none() && p.recovery_id.is_none()
                        {
                            let _ = sink.flush_pending_keep_dirty(root);
                        }
                        CommandResponse::SessionHistoryPage(reader.bound_page(owner, p)?)
                    }
                    _ => return Err(HistoryError::Invalid),
                };
                exists()?;
                Ok(response)
            })
            .await
            .unwrap_or(Err(HistoryError::Restart))
        };
        let result = if initial_recovery {
            wait_history(attempt).await
        } else {
            attempt().await
        };
        match result {
            Ok(response) => CommandOutcome::Ok { response },
            Err(e) => {
                let (category, reason) = e.public();
                err_outcome(category, reason)
            }
        }
    }

    async fn dispatch_read_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        let Some(read) = grant.read_token() else {
            let msg = match command {
                CommandPayload::HistoryDetail(_) | CommandPayload::SessionHistoryPage(_) => {
                    "当前连接范围无会话历史只读权限"
                }
                CommandPayload::SessionSubagentsList(_) => "当前连接范围无子 Agent 侧表只读权限",
                CommandPayload::SessionList(_) => "当前连接范围无会话列表只读权限",
                CommandPayload::ExternalSessionsList(_) => "当前连接范围无外部原生会话列表只读权限",
                CommandPayload::ExternalSessionPreview(_) => {
                    "当前连接范围无外部原生会话只读预览权限"
                }
                CommandPayload::WorkspaceFilesList(_) => "当前连接范围无工作区文件列表只读权限",
                CommandPayload::WorkspaceReadFile(_) => "当前连接范围无工作区文件只读读取权限",
                _ => "当前连接范围无只读查询权限",
            };
            return unauthorized_outcome(msg);
        };
        match command {
            CommandPayload::HistoryDetail(params) if !params.valid_position() => err_outcome(
                ContractErrorCategory::InvalidRequest,
                auriga_protocol::HISTORY_POSITION_INVALID,
            ),
            CommandPayload::SessionHistoryPage(params) if !params.valid_position() => err_outcome(
                ContractErrorCategory::InvalidRequest,
                auriga_protocol::HISTORY_POSITION_INVALID,
            ),
            command
            @ (CommandPayload::HistoryDetail(_) | CommandPayload::SessionHistoryPage(_)) => {
                self.dispatch_history(read, command).await
            }
            CommandPayload::SessionSubagentsList(params) => map_outcome(
                self.session_subagents_list(read, params).await,
                CommandResponse::SessionSubagentsList,
                "查询子 Agent 侧表失败",
            ),
            CommandPayload::SessionList(params) => map_outcome(
                self.session_list(read, params).await,
                CommandResponse::SessionList,
                "查询会话列表失败",
            ),
            CommandPayload::ExternalSessionsList(params) => map_outcome(
                self.external_sessions_list(read, params).await,
                CommandResponse::ExternalSessionsList,
                "列举外部原生会话失败",
            ),
            CommandPayload::ExternalSessionPreview(params) => map_outcome(
                self.external_session_preview(read, params).await,
                CommandResponse::ExternalSessionPreview,
                "预览外部原生会话失败",
            ),
            CommandPayload::WorkspaceFilesList(params) => map_outcome(
                self.workspace_files_list(read, params).await,
                CommandResponse::WorkspaceFilesList,
                "查询工作区文件列表失败",
            ),
            CommandPayload::WorkspaceReadFile(params) => map_outcome(
                self.workspace_read_file(read, params).await,
                CommandResponse::WorkspaceReadFile,
                "读取工作区文件失败",
            ),
            _ => unreachable!("仅只读查询指令应分发到此路由"),
        }
    }

    async fn dispatch_device_admin_command(
        &self,
        grant: &ConnectionGrant,
        command: CommandPayload,
    ) -> CommandOutcome {
        let Some(admin) = grant.admin_token() else {
            return unauthorized_outcome("缺少本机管理令牌");
        };
        match command {
            CommandPayload::DeviceList(_) => map_outcome(
                self.device_list(admin),
                CommandResponse::DeviceList,
                "查询已配对设备列表失败",
            ),
            CommandPayload::DeviceApprove(params) => map_outcome(
                self.device_approve(admin, params).await.map(Into::into),
                CommandResponse::DeviceApprove,
                "批准设备配对失败",
            ),
            CommandPayload::DeviceRevoke(params) => map_outcome(
                self.device_revoke(admin, params).await,
                CommandResponse::DeviceRevoke,
                "撤销设备授权失败",
            ),
            CommandPayload::RemoteStatus(_) => CommandOutcome::Ok {
                response: CommandResponse::RemoteStatus(self.remote_status(admin)),
            },
            CommandPayload::RemoteEnable(params) => match self.remote_enable(admin, params).await {
                Ok(res) => CommandOutcome::Ok {
                    response: CommandResponse::RemoteEnable(res),
                },
                Err((cat, msg)) => err_outcome(cat, &msg),
            },
            CommandPayload::RemoteDisable(_) => match self.remote_disable(admin).await {
                Ok(res) => CommandOutcome::Ok {
                    response: CommandResponse::RemoteDisable(res),
                },
                Err((cat, msg)) => err_outcome(cat, &msg),
            },
            CommandPayload::RemotePairingCode(params) => map_outcome(
                self.remote_pairing_code(admin, params),
                CommandResponse::RemotePairingCode,
                "生成远程配对窗口码失败",
            ),
            CommandPayload::PairingRequestsList(_) => map_outcome(
                self.pairing_requests_list(admin),
                CommandResponse::PairingRequestsList,
                "查询待审配对请求列表失败",
            ),
            CommandPayload::PairingRequestDecide(params) => map_outcome(
                self.pairing_request_decide(admin, params).await,
                CommandResponse::PairingRequestDecide,
                "裁决待审配对请求失败",
            ),
            CommandPayload::HarnessConfigUpdate(params) => map_outcome(
                self.harness_config_update(admin, params).await,
                CommandResponse::HarnessConfigUpdate,
                "更新本地 Harness 运行配置失败",
            ),
            CommandPayload::HarnessConfigRemove(params) => map_outcome(
                self.harness_config_remove(admin, params).await,
                CommandResponse::HarnessConfigRemove,
                "移除本地 Harness 集成配置失败",
            ),
            CommandPayload::HarnessReloadEnv(params) => map_outcome(
                self.harness_reload_env(admin, params).await,
                CommandResponse::HarnessReloadEnv,
                "重载本机登录环境失败",
            ),
            _ => unreachable!("仅设备与 Harness 管理指令应进入管理分发路由"),
        }
    }
}

fn bound_workspace_result(request_id: &str, outcome: CommandOutcome) -> CommandOutcome {
    use auriga_protocol::{MAX_CONTROL_FRAME_BYTES, ServerFrame};
    if !matches!(
        outcome,
        CommandOutcome::Ok {
            response: CommandResponse::WorkspaceFilesList(_)
        }
    ) {
        return outcome;
    }
    let mut frame = ServerFrame::CommandResult {
        request_id: request_id.into(),
        outcome,
    };
    let Ok(mut length) = auriga_protocol::codec::encoded_frame_len(&frame) else {
        return err_outcome(ContractErrorCategory::InternalUnavailable, "响应编码失败");
    };
    let ServerFrame::CommandResult {
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::WorkspaceFilesList(list),
            },
        ..
    } = &mut frame
    else {
        unreachable!()
    };
    // 节点按路径输出。完整帧超限时先从未变更文件末尾裁剪，再恢复路径顺序。
    let oversized = length >= MAX_CONTROL_FRAME_BYTES;
    if oversized {
        list.files.sort_by_key(|entry| entry.change_kind.is_none());
    }
    while length >= MAX_CONTROL_FRAME_BYTES {
        let Some(entry) = list.files.pop() else {
            return err_outcome(
                ContractErrorCategory::InvalidRequest,
                "请求标识超出响应预算",
            );
        };
        length = length.saturating_sub(
            auriga_protocol::codec::encoded_payload_len(&entry).unwrap_or(0)
                + usize::from(!list.files.is_empty())
                + usize::from(!list.truncated),
        );
        list.truncated = true;
    }
    if oversized {
        list.files.sort_by(|a, b| a.path.cmp(&b.path));
        if !matches!(auriga_protocol::codec::encoded_frame_len(&frame), Ok(n) if n < MAX_CONTROL_FRAME_BYTES)
        {
            return err_outcome(ContractErrorCategory::InvalidRequest, "响应超出帧预算");
        }
    }
    let ServerFrame::CommandResult {
        outcome: bounded, ..
    } = frame
    else {
        unreachable!()
    };
    bounded
}
#[test]
fn wgit_frame_counts_envelope_and_availability() {
    use auriga_protocol::{
        MAX_CONTROL_FRAME_BYTES, ServerFrame, WorkspaceFileEntryWire, WorkspaceFilesListResult,
    };
    let mut list = WorkspaceFilesListResult {
        session_id: "session".into(),
        files: vec![WorkspaceFileEntryWire {
            path: "多字节\"".repeat(20000),
            change_kind: None,
            additions: None,
            deletions: None,
        }],
        truncated: false,
        total_count: Some(1),
        changes_available: None,
    };
    let wrap = |list| CommandOutcome::Ok {
        response: CommandResponse::WorkspaceFilesList(list),
    };
    let frame = |id: String, outcome| ServerFrame::CommandResult {
        request_id: id,
        outcome,
    };
    let overhead = serde_json::to_vec(&frame(String::new(), wrap(list.clone())))
        .unwrap()
        .len();
    let id = "r".repeat(MAX_CONTROL_FRAME_BYTES - overhead - 1);
    list.changes_available = Some(false);
    let result = bound_workspace_result(&id, wrap(list));
    assert!(
        serde_json::to_vec(&frame(id, result.clone()))
            .unwrap()
            .len()
            < MAX_CONTROL_FRAME_BYTES
    );
    assert!(matches!(
        result,
        CommandOutcome::Ok {
            response: CommandResponse::WorkspaceFilesList(WorkspaceFilesListResult {
                truncated: true,
                changes_available: Some(false),
                ..
            })
        }
    ));
}

#[test]
fn wgit_frame_prefers_changed_file_over_earlier_path() {
    use auriga_protocol::{
        MAX_CONTROL_FRAME_BYTES, ServerFrame, WorkspaceFileChangeKind, WorkspaceFileEntryWire,
        WorkspaceFilesListResult,
    };
    let entry = |path: &str, change_kind| WorkspaceFileEntryWire {
        path: path.into(),
        change_kind,
        additions: None,
        deletions: None,
    };
    let changed = entry("z.txt", Some(WorkspaceFileChangeKind::Modified));
    let wrap = |files, truncated| CommandOutcome::Ok {
        response: CommandResponse::WorkspaceFilesList(WorkspaceFilesListResult {
            session_id: "session".into(),
            files,
            truncated,
            total_count: Some(2),
            changes_available: Some(true),
        }),
    };
    let size = |request_id, outcome| {
        auriga_protocol::codec::encode_frame_bytes(&ServerFrame::CommandResult {
            request_id,
            outcome,
        })
        .unwrap()
        .len()
    };
    let budget = size(String::new(), wrap(vec![changed.clone()], true));
    let id = "r".repeat(MAX_CONTROL_FRAME_BYTES - budget - 1);
    let result = bound_workspace_result(
        &id,
        wrap(vec![entry("a.txt", None), changed.clone()], false),
    );
    assert!(size(id, result.clone()) < MAX_CONTROL_FRAME_BYTES);
    assert_eq!(result, wrap(vec![changed], true));
}

#[test]
fn wgit_complete_frame_boundary() {
    use auriga_protocol::{
        MAX_CONTROL_FRAME_BYTES as LIMIT, ServerFrame, WorkspaceFileEntryWire,
        WorkspaceFilesListResult,
        codec::{encode_frame_bytes, encoded_frame_len},
    };
    let outcome = CommandOutcome::Ok {
        response: CommandResponse::WorkspaceFilesList(WorkspaceFilesListResult {
            session_id: "会话".into(),
            files: vec![WorkspaceFileEntryWire {
                path: "转义\"".into(),
                change_kind: None,
                additions: None,
                deletions: None,
            }],
            truncated: false,
            total_count: Some(1),
            changes_available: Some(true),
        }),
    };
    let frame = |request_id: String, outcome| ServerFrame::CommandResult {
        request_id,
        outcome,
    };
    let base = encoded_frame_len(&frame(String::new(), outcome.clone())).unwrap();
    for size in [LIMIT - 1, LIMIT, LIMIT + 1] {
        let id = "r".repeat(size - base);
        let candidate = frame(id.clone(), outcome.clone());
        assert_eq!(encoded_frame_len(&candidate).unwrap(), size);
        assert_eq!(encode_frame_bytes(&candidate).unwrap().len(), size);
        let result = bound_workspace_result(&id, outcome.clone());
        assert_eq!(result == outcome, size < LIMIT);
        assert!(
            matches!(&result,CommandOutcome::Ok{response:CommandResponse::WorkspaceFilesList(list)} if list.truncated==(size>=LIMIT))
        );
        assert!(encode_frame_bytes(&frame(id, result)).unwrap().len() < LIMIT);
    }
    let huge = "x".repeat(LIMIT);
    assert!(encoded_frame_len(&huge).unwrap() > LIMIT);
    assert!(encode_frame_bytes(&huge).is_err());
}

/// 只给首次恢复读等待自动批提交，普通分页不重试。每次尝试都丢弃尚未达标的读视图。
async fn wait_history<F, Fut>(
    mut attempt: F,
) -> Result<CommandResponse, crate::ports::snapshot::HistoryError>
where
    F: FnMut() -> Fut,
    Fut:
        std::future::Future<Output = Result<CommandResponse, crate::ports::snapshot::HistoryError>>,
{
    use crate::ports::snapshot::HistoryError;
    use std::time::Duration;
    let wait = async {
        let mut delay = 20;
        loop {
            match attempt().await {
                Err(HistoryError::Pending) => {
                    #[cfg(feature = "test-support")]
                    if let Some(observe) = crate::ports::snapshot::PENDING_OBSERVER.get() {
                        observe();
                    }
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    delay = (delay * 2).min(320);
                }
                result => return result,
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(3), wait)
        .await
        .unwrap_or(Err(HistoryError::Pending))
}
