use super::{
    ApprovalDecideParams, ApprovalDecidedResult, Arc, ClientReadToken, ConnectionGrant,
    ContractErrorCategory, ControlPlaneApp, ControlStoreError, CursorSubscription, Duration,
    ElicitationRespondParams, ElicitationRespondedResult, EmptyCommandAck, HarnessLaunchSpec,
    PromptError, SessionArchiveParams, SessionArchivedResult, SessionCancelParams,
    SessionConfigUpdateParams, SessionCreateError, SessionCreateParams, SessionCreatedResult,
    SessionDeleteHardParams, SessionDeletedResult, SessionForkParams, SessionForkedResult,
    SessionHistoryPageParams, SessionHistoryPageResult, SessionListParams, SessionListResult,
    SessionPromptAcceptedResult, SessionPromptParams, SessionRenameParams, SessionRevertParams,
    SessionRevertedResult, SessionReviewParams, SessionReviewStartedResult, SessionSteerParams,
    SessionSteeredResult, SessionSubagentsListParams, SessionSubagentsListResult, SessionSummary,
    SessionWriteToken, StreamResumeCursor, TimelineGeneration, TurnPageDirectionWire,
    TurnPromptOptions, build_session_summary, current_unix_ms, normalize_session_title,
    spawn_blocking,
};
#[cfg(any(test, feature = "test-support"))]
use auriga_protocol::{ElicitationOpenUrlParams, ElicitationOpenUrlResult};

impl ControlPlaneApp {
    /// 创建主会话并初始化唯一 `SessionActor`（需持 [`SessionWriteToken`]），返回细粒度脱敏错误。
    ///
    /// # Errors
    ///
    /// 目录校验、Harness 可用性、初始配置校验、Worktree 创建、存储或执行器初始化失败时返回 [`SessionCreateError`]。
    pub async fn session_create_detailed(
        &self,
        _write: &SessionWriteToken,
        params: SessionCreateParams,
    ) -> Result<SessionCreatedResult, SessionCreateError> {
        self.session_hub
            .create_session_with_patch_detailed(
                params.workspace_path,
                params.harness_id,
                params.title,
                params.model,
                params.permission_mode,
                params.session_options,
                params.use_worktree,
                params.base_branch,
                params.new_branch,
            )
            .await
    }

    /// 创建主会话并初始化唯一 `SessionActor`（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 参数非法、驱动不支持所选初始配置维度、存储失败或定序器溢出时返回 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn session_create(
        &self,
        write: &SessionWriteToken,
        params: SessionCreateParams,
    ) -> Result<SessionCreatedResult, ContractErrorCategory> {
        self.session_create_detailed(write, params)
            .await
            .map_err(SessionCreateError::category)
    }

    /// 重命名指定会话展示标题（需持 [`SessionWriteToken`]，持久化更新并触发摘要广播）。
    ///
    /// # Errors
    ///
    /// 会话标识空白/不存在/正在硬删除、标题含控制字符或超长返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 存储不可用或超时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_rename(
        &self,
        _write: &SessionWriteToken,
        params: SessionRenameParams,
    ) -> Result<SessionSummary, ContractErrorCategory> {
        if params.session_id.trim().is_empty()
            || self.session_hub.is_deleting_session(&params.session_id)?
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let normalized_title = normalize_session_title(params.title)?;
        let sid = params.session_id;
        let store = Arc::clone(&self.control_store);
        let now_ms = current_unix_ms();
        let bridge = spawn_blocking(move || {
            let updated = store.update_session_title(&sid, normalized_title, now_ms)?;
            let ws_path = store
                .get_workspace(&updated.workspace_id)?
                .map_or_else(String::new, |w| w.canonical_path);
            Ok::<_, ControlStoreError>((updated, ws_path))
        });
        let (updated, ws_path) = tokio::time::timeout(Duration::from_secs(5), bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;

        self.session_hub.notify_watch_updated();
        let live_map = self.session_hub.live_summaries();
        let live = live_map.get(&updated.session_id);
        let cfg_map = self.session_hub.session_configs();
        let cfg_snap = cfg_map.get(&updated.session_id);
        let capabilities = self.harness_port.capabilities(&updated.harness_id).await;
        let fallback_gen = TimelineGeneration::new(self.trust.host_boot_id(), 0);
        Ok(build_session_summary(
            updated,
            ws_path,
            live,
            cfg_snap,
            fallback_gen,
            Some(&capabilities),
        ))
    }

    /// 运行期动态更新会话模型或受控权限模式（需持 [`SessionWriteToken`]，走 `Persistent` 幂等）。
    ///
    /// # Errors
    ///
    /// 参数非法、会话不存在/已归档、越界枚举返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 驱动不支持目标维度或返回 `-32601` 时返回 [`ContractErrorCategory::CapabilityUnsupported`]。
    pub async fn session_config_update(
        &self,
        _write: &SessionWriteToken,
        params: SessionConfigUpdateParams,
    ) -> Result<SessionSummary, ContractErrorCategory> {
        let sid = params.session_id.clone();
        self.session_hub.update_session_config(params).await?;
        let summaries = self.load_session_summaries(true).await?;
        summaries
            .into_iter()
            .find(|item| item.session_id == sid)
            .ok_or(ContractErrorCategory::InvalidRequest)
    }

    /// 向目标会话提交用户输入并校验转正携带的临时附件（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数无效、临时附件非法/过期/越权或驱动不可用时返回 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn session_prompt(
        &self,
        grant: &ConnectionGrant,
        write: &SessionWriteToken,
        params: SessionPromptParams,
    ) -> Result<SessionPromptAcceptedResult, ContractErrorCategory> {
        self.session_prompt_detailed(grant, write, params)
            .await
            .map_err(Into::into)
    }

    pub(super) async fn session_prompt_detailed(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: SessionPromptParams,
    ) -> Result<SessionPromptAcceptedResult, PromptError> {
        if params.text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest.into());
        }
        // 临时 Blob 认领统一收口至 SessionActor 串行边界内，避免队满或唤醒失败产生孤儿转正。
        self.session_hub
            .prompt_session_with_options_detailed(
                &params.session_id,
                params.text,
                params.attachment_blob_ids,
                TurnPromptOptions {
                    effort: params.effort,
                    turn_options: params.turn_options,
                },
                grant.client_id().to_owned(),
            )
            .await
    }

    /// 向处于活跃执行中的原生回合发送实时插话纠偏（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// 复用与 `session_prompt` 一致的附件租约转正机制（严格校验权威 `grant.client_id()`），随后并发注入活跃连接。
    ///
    /// # Errors
    ///
    /// 会话无活跃可插话回合、引擎不支持、附件非法/越权或对端业务拒绝时返回对应错误。
    pub async fn session_steer(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: SessionSteerParams,
    ) -> Result<SessionSteeredResult, ContractErrorCategory> {
        if params.text.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !params.attachment_blob_ids.is_empty() {
            self.session_hub
                .ensure_session_ready(&params.session_id)
                .await?;
            let blob_lease = Arc::clone(&self.blob_lease);
            let blob_ids = params.attachment_blob_ids.clone();
            let sid = params.session_id.clone();
            let owner = grant.client_id().to_owned();
            let now_ms = current_unix_ms();
            spawn_blocking(move || blob_lease.claim_for_session(&blob_ids, &sid, &owner, now_ms))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        }
        self.session_hub
            .steer_session(&params.session_id, params.text, params.attachment_blob_ids)
            .await
    }

    /// 从既有原生会话派生独立分支新会话（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 源会话忙碌、未绑定原生会话、不支持分支派生或落库失败时返回对应错误。
    pub async fn session_fork(
        &self,
        _write: &SessionWriteToken,
        params: SessionForkParams,
    ) -> Result<SessionForkedResult, ContractErrorCategory> {
        self.session_hub
            .fork_session_with_worktree(
                &params.session_id,
                params.use_worktree,
                params.base_branch,
                params.new_branch,
            )
            .await
    }

    /// 在空闲态回退指定会话历史至指定轮次边界，同步推进时间线代际且绝不改写磁盘文件（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话忙碌、目标轮次无效、不支持或回退失败时返回对应错误。
    pub async fn session_revert(
        &self,
        _write: &SessionWriteToken,
        params: SessionRevertParams,
    ) -> Result<SessionRevertedResult, ContractErrorCategory> {
        self.session_hub
            .revert_session(&params.session_id, params.before_turn_index)
            .await
    }

    /// 在空闲态发起原生内联代码审查回合（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话忙碌、目标参数非法、引擎不支持或驱动失败时返回对应错误。
    pub async fn session_review(
        &self,
        _write: &SessionWriteToken,
        params: SessionReviewParams,
    ) -> Result<SessionReviewStartedResult, ContractErrorCategory> {
        self.session_hub
            .review_session(&params.session_id, params.target)
            .await
    }

    /// 对目标会话待决权限审批提交唯一裁决（需持 [`SessionWriteToken`] 与 [`ConnectionGrant`]）。
    ///
    /// # Errors
    ///
    /// 会话或审批不存在、选项不在候选集合内或审计持久化失败时返回 [`ContractErrorCategory`]。
    pub async fn approval_decide(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: ApprovalDecideParams,
    ) -> Result<ApprovalDecidedResult, ContractErrorCategory> {
        let (source_channel, source_actor) = grant.audit_source();
        self.session_hub
            .decide_approval(
                &params.session_id,
                params.approval_id,
                params.decision,
                source_channel,
                source_actor,
            )
            .await
    }

    /// 对指定会话下待决的结构化提问或外部网页授权卡执行单次串行裁决（需持 [`SessionWriteToken`]；`url` 模式还要求为本机桌面所有者）。
    ///
    /// # Errors
    ///
    /// 会话不存在、提问卡已决/不存在或答案不合规时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 非本机所有者裁决 `url` 模式提问卡时返回 [`ContractErrorCategory::Unauthorized`]。
    pub async fn elicitation_respond(
        &self,
        _write: &SessionWriteToken,
        is_local_owner: bool,
        params: ElicitationRespondParams,
    ) -> Result<ElicitationRespondedResult, ContractErrorCategory> {
        self.session_hub
            .respond_elicitation(params, is_local_owner)
            .await
    }

    /// 仅限本机桌面所有者触发以系统默认浏览器打开待决 `url` 模式外部认证链接。
    ///
    /// # Errors
    ///
    /// 非本机所有者应在上游鉴权拦截至 [`ContractErrorCategory::Unauthorized`]；
    /// 会话不存在、提问卡非待决 `url` 模式返回 [`ContractErrorCategory::InvalidRequest`]；
    /// 宿主未装配或系统浏览器拉起失败返回对应 [`ContractErrorCategory`]。
    #[cfg(any(test, feature = "test-support"))]
    pub async fn elicitation_open_url(
        &self,
        owner: &crate::domain::trust::LocalOwnerToken,
        params: ElicitationOpenUrlParams,
    ) -> Result<ElicitationOpenUrlResult, ContractErrorCategory> {
        let _ = owner;
        self.session_hub.open_elicitation_url(params).await
    }

    /// 请求取消目标会话当前运行中任务（需持 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在或驱动不可用时返回 [`ContractErrorCategory`]。
    pub async fn session_cancel(
        &self,
        _write: &SessionWriteToken,
        params: SessionCancelParams,
    ) -> Result<EmptyCommandAck, ContractErrorCategory> {
        self.session_hub.cancel_session(&params.session_id).await?;
        Ok(EmptyCommandAck { accepted: true })
    }

    /// 订阅指定会话的有序时间线增量流（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在或内部异常时返回 [`ContractErrorCategory`]。
    pub async fn subscribe_cursor_stream(
        &self,
        _read: &ClientReadToken,
        stream_id: String,
        resume_cursor: Option<StreamResumeCursor>,
    ) -> Result<CursorSubscription, ContractErrorCategory> {
        self.session_hub
            .subscribe_session(&stream_id, resume_cursor)
            .await
    }

    /// 零进程只读分页查询历史时间线（需持 [`ClientReadToken`]，先以非清脏语义对齐待写批量后再查快照）。
    ///
    /// # Errors
    ///
    /// 会话 ID、子作用域或分页方向非法时返回 [`ContractErrorCategory::InvalidRequest`]；底层库故障返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_history_page(
        &self,
        _read: &ClientReadToken,
        params: SessionHistoryPageParams,
    ) -> Result<SessionHistoryPageResult, ContractErrorCategory> {
        if params.session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if params
            .subagent_session_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if matches!(params.direction, Some(TurnPageDirectionWire::Unknown)) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if matches!(params.turns_per_page, Some(0)) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let direction = params.direction.unwrap_or_else(|| {
            if params.subagent_session_id.is_some() {
                TurnPageDirectionWire::ForwardFromFirst
            } else {
                TurnPageDirectionWire::BackwardFromLatest
            }
        });
        let turns_per_page = params.turns_per_page.unwrap_or(10).clamp(1, 50);
        let control_store = Arc::clone(&self.control_store);
        let sink = Arc::clone(&self.snapshot_sink);
        let reader = Arc::clone(&self.snapshot_reader);
        let root_sid = params.session_id;
        let sub_sid = params.subagent_session_id;
        let gen_opt = params.generation;
        let cursor_turn = params.cursor_turn;
        spawn_blocking(move || {
            let exists = control_store
                .get_session(&root_sid)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .is_some();
            if !exists {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            // 运行期若存在滞后写批，在不移除 active_dirty_sessions 脏标的前提下对齐至最新落盘水位。
            let _ = sink.flush_pending_keep_dirty(&root_sid);
            reader.query_history_page(
                &root_sid,
                gen_opt,
                sub_sid.as_deref(),
                direction,
                cursor_turn,
                turns_per_page,
            )
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 零进程只读检索指定主/子父节点派生的子 Agent 侧表索引（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话 ID 或 `parent_session_id` 为空白字符串时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub async fn session_subagents_list(
        &self,
        _read: &ClientReadToken,
        params: SessionSubagentsListParams,
    ) -> Result<SessionSubagentsListResult, ContractErrorCategory> {
        if params.session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if params
            .parent_session_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let control_store = Arc::clone(&self.control_store);
        let sink = Arc::clone(&self.snapshot_sink);
        let reader = Arc::clone(&self.snapshot_reader);
        let root_sid = params.session_id;
        let parent_sid = params.parent_session_id;
        let gen_opt = params.generation;
        spawn_blocking(move || {
            let exists = control_store
                .get_session(&root_sid)
                .map_err(|err| ContractErrorCategory::from(&err))?
                .is_some();
            if !exists {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let _ = sink.flush_pending_keep_dirty(&root_sid);
            reader.list_subagents(&root_sid, gen_opt, parent_sid.as_deref())
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 零进程只读列举控制面会话摘要（需持 [`ClientReadToken`]，支持归档过滤）。
    ///
    /// # Errors
    ///
    /// 控制面数据库不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_list(
        &self,
        _read: &ClientReadToken,
        params: SessionListParams,
    ) -> Result<SessionListResult, ContractErrorCategory> {
        let summaries = self.load_session_summaries(params.include_archived).await?;
        Ok(SessionListResult {
            sessions: summaries,
        })
    }

    /// 切换指定主会话归档标记（需持 [`SessionWriteToken`]，不强制停止运行中进程；`cleanup_worktree == true` 时先排空进程句柄再移除受管 Worktree）。
    ///
    /// # Errors
    ///
    /// 会话不存在、参数非法或共享工作区存在其他关联会话返回 [`ContractErrorCategory::InvalidRequest`]；
    /// Worktree 未启用返回 [`ContractErrorCategory::CapabilityUnsupported`]；存储故障返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn session_archive(
        &self,
        _write: &SessionWriteToken,
        params: SessionArchiveParams,
    ) -> Result<SessionArchivedResult, ContractErrorCategory> {
        if params.cleanup_worktree && !self.config.worktree_port.is_enabled() {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        if params.session_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if params.cleanup_worktree && !params.archived {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let sid = params.session_id;
        let archived = params.archived;
        let now_ms = current_unix_ms();

        if params.cleanup_worktree {
            let store_meta = Arc::clone(&self.control_store);
            let sid_meta = sid.clone();
            let meta = spawn_blocking(
                move || -> Result<Option<(bool, bool, String, usize)>, ContractErrorCategory> {
                    let Some(sess) = store_meta
                        .get_session(&sid_meta)
                        .map_err(|err| ContractErrorCategory::from(&err))?
                    else {
                        return Ok(None);
                    };
                    let ws_path = store_meta
                        .get_workspace(&sess.workspace_id)
                        .map_err(|err| ContractErrorCategory::from(&err))?
                        .ok_or(ContractErrorCategory::InternalUnavailable)?
                        .canonical_path;
                    let other_sessions_in_ws = store_meta
                        .list_sessions(true)
                        .map_err(|err| ContractErrorCategory::from(&err))?
                        .into_iter()
                        .filter(|other| {
                            other.workspace_id == sess.workspace_id && other.session_id != sid_meta
                        })
                        .count();
                    Ok(Some((
                        sess.is_worktree,
                        sess.worktree_cleaned,
                        ws_path,
                        other_sessions_in_ws,
                    )))
                },
            )
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

            let Some((is_worktree, worktree_cleaned, ws_path, other_sessions_in_ws)) = meta else {
                return Err(ContractErrorCategory::InvalidRequest);
            };

            if is_worktree && !worktree_cleaned {
                if other_sessions_in_ws > 0 {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                let _cleaning_guard = self.session_hub.begin_cleaning_workspace(&ws_path)?;
                let _ = self
                    .session_hub
                    .shutdown_actors_for_workspace(&ws_path)
                    .await;
                let _ = self.config.worktree_port.remove_worktree(&ws_path).await?;

                let store_cleaned = Arc::clone(&self.control_store);
                let sid_cleaned = sid.clone();
                spawn_blocking(move || {
                    store_cleaned.mark_session_worktree_cleaned(&sid_cleaned, true, now_ms)
                })
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;
            }
        }

        let store = Arc::clone(&self.control_store);
        let updated = spawn_blocking(move || store.set_session_archived(&sid, archived, now_ms))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))?;
        self.session_hub.notify_watch_updated();
        if updated.archived {
            self.session_hub
                .clear_archived_session_runtime(&updated.session_id)
                .await;
        }
        Ok(SessionArchivedResult {
            session_id: updated.session_id,
            archived: updated.archived,
        })
    }

    /// 彻底硬删除指定会话（停用 Actor 与受管进程组、发 `SessionDeleted` 关订阅、排空删快照及 `Blob`、删控制面记录、尽力原生删除；`cleanup_worktree == true` 时先排空全部同路径 Actor 与受管进程句柄再移除受管 Worktree）。
    ///
    /// # Errors
    ///
    /// 会话不存在、正并发删除或存在共享兄弟会话阻断清理返回 [`ContractErrorCategory::InvalidRequest`]；
    /// Worktree 未启用返回 [`ContractErrorCategory::CapabilityUnsupported`]；底层库或排空故障返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[allow(clippy::too_many_lines)]
    pub async fn session_delete_hard(
        &self,
        _write: &SessionWriteToken,
        params: SessionDeleteHardParams,
    ) -> Result<SessionDeletedResult, ContractErrorCategory> {
        struct DeleteSessionMeta {
            harness_id: String,
            native_session_id: Option<String>,
            workspace_path: String,
            is_worktree: bool,
            worktree_cleaned: bool,
            other_sessions_in_ws: usize,
        }

        if params.cleanup_worktree && !self.config.worktree_port.is_enabled() {
            return Err(ContractErrorCategory::CapabilityUnsupported);
        }
        let _deleting_guard = self
            .session_hub
            .begin_deleting_session(&params.session_id)?;

        let store = Arc::clone(&self.control_store);
        let sid_lookup = params.session_id.clone();
        let meta = spawn_blocking(
            move || -> Result<Option<DeleteSessionMeta>, ContractErrorCategory> {
                let Some(sess) = store
                    .get_session(&sid_lookup)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                else {
                    return Ok(None);
                };
                let ws_path = store
                    .get_workspace(&sess.workspace_id)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                    .ok_or(ContractErrorCategory::InternalUnavailable)?
                    .canonical_path;
                let other_sessions_in_ws = store
                    .list_sessions(true)
                    .map_err(|err| ContractErrorCategory::from(&err))?
                    .into_iter()
                    .filter(|other| {
                        other.workspace_id == sess.workspace_id && other.session_id != sid_lookup
                    })
                    .count();
                Ok(Some(DeleteSessionMeta {
                    harness_id: sess.harness_id,
                    native_session_id: sess.native_session_id,
                    workspace_path: ws_path,
                    is_worktree: sess.is_worktree,
                    worktree_cleaned: sess.worktree_cleaned,
                    other_sessions_in_ws,
                }))
            },
        )
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

        let Some(DeleteSessionMeta {
            harness_id,
            native_session_id,
            workspace_path,
            is_worktree,
            worktree_cleaned,
            other_sessions_in_ws,
        }) = meta
        else {
            return Err(ContractErrorCategory::InvalidRequest);
        };

        let should_cleanup_wt = params.cleanup_worktree && is_worktree && !worktree_cleaned;
        if should_cleanup_wt && other_sessions_in_ws > 0 {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let _cleaning_guard = if should_cleanup_wt {
            Some(self.session_hub.begin_cleaning_workspace(&workspace_path)?)
        } else {
            None
        };

        self.session_hub
            .delete_active_session(&params.session_id)
            .await;

        let (native_delete_attempted, native_delete_succeeded) = if should_cleanup_wt {
            // 当需移除受管 Worktree 时，先在目录尚存阶段尽力完成原生会话删除（避免 cwd 不存在），
            // 再紧接着排空全部同路径 Actor 与受管进程句柄后执行目录移除。
            let native_res = if let Some(native_id) = native_session_id {
                let spec = HarnessLaunchSpec {
                    harness_id,
                    workspace_path: workspace_path.clone(),
                    root_session_id: None,
                };
                match self
                    .harness_port
                    .delete_native_detailed(spec, native_id)
                    .await
                {
                    Ok(outcome) => (
                        true,
                        outcome == crate::ports::harness::NativeDeletion::Deleted,
                    ),
                    Err(_) => (true, false),
                }
            } else {
                (false, false)
            };

            let _ = self
                .session_hub
                .shutdown_actors_for_workspace(&workspace_path)
                .await;
            let _ = self
                .config
                .worktree_port
                .remove_worktree(&workspace_path)
                .await?;

            let sink = Arc::clone(&self.snapshot_sink);
            let sid_snap = params.session_id.clone();
            spawn_blocking(move || sink.delete_session_hard(&sid_snap))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

            let store_del = Arc::clone(&self.control_store);
            let sid_ctrl = params.session_id.clone();
            spawn_blocking(move || store_del.delete_session_hard(&sid_ctrl))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

            native_res
        } else {
            let sink = Arc::clone(&self.snapshot_sink);
            let sid_snap = params.session_id.clone();
            spawn_blocking(move || sink.delete_session_hard(&sid_snap))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)??;

            let store_del = Arc::clone(&self.control_store);
            let sid_ctrl = params.session_id.clone();
            spawn_blocking(move || store_del.delete_session_hard(&sid_ctrl))
                .await
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .map_err(|err| ContractErrorCategory::from(&err))?;

            if let Some(native_id) = native_session_id {
                let spec = HarnessLaunchSpec {
                    harness_id,
                    workspace_path,
                    root_session_id: None,
                };
                match self
                    .harness_port
                    .delete_native_detailed(spec, native_id)
                    .await
                {
                    Ok(outcome) => (
                        true,
                        outcome == crate::ports::harness::NativeDeletion::Deleted,
                    ),
                    Err(_) => (true, false),
                }
            } else {
                (false, false)
            }
        };

        self.session_hub.clear_session_attention(&params.session_id);
        self.session_hub.notify_watch_updated();
        Ok(SessionDeletedResult {
            session_id: params.session_id,
            deleted: true,
            native_delete_attempted,
            native_delete_succeeded,
        })
    }
}
