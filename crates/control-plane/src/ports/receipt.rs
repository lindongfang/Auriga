//! 持久命令的封闭结果集合。运行期查询无法作为成功结果写入。
use auriga_protocol as wire;
#[derive(Clone, Eq, PartialEq)]
pub enum Receipt {
    SessionCreate(wire::SessionCreatedResult),
    SessionRename(wire::SessionMutationAck),
    SessionConfigUpdate(wire::SessionMutationAck),
    SessionPrompt(wire::SessionPromptAcceptedResult),
    SessionCancel(wire::EmptyCommandAck),
    SessionSteer(wire::SessionSteeredResult),
    SessionFork(wire::SessionForkedResult),
    SessionRevert(wire::SessionRevertedResult),
    SessionReview(wire::SessionReviewStartedResult),
    SessionArchive(wire::SessionArchivedResult),
    SessionDeleteHard(wire::SessionDeletedResult),
    ExternalSessionPrompt(wire::ExternalSessionPromptResult),
    ApprovalDecide(wire::ApprovalDecidedResult),
    ElicitationRespond(wire::ElicitationRespondedResult),
    DeviceApprove(wire::DeviceApprovedResult),
    DeviceRevoke(wire::DeviceRevokeResult),
    PairingRequestDecide(wire::PairingRequestDecidedResult),
    PushTargetRegister(wire::PushTargetRegisteredResult),
    PushTargetUnregister(wire::PushTargetUnregisteredResult),
    ReadOnlyExtension(wire::ExtensionStatus, Option<i64>),
    Failure {
        category: wire::ContractErrorCategory,
        hint: u16,
        extension: bool,
    },
    Unavailable,
}
impl std::fmt::Debug for Receipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Receipt(..)")
    }
}
fn extension_matches(
    r: &wire::ExtensionStatus,
    revision: Option<i64>,
    p: &wire::ExtensionCommand,
) -> bool {
    use wire::ExtensionOp as Op;
    !r.extension_id.trim().is_empty()
        && r.extension_id == p.extension_id
        && !r.version.trim().is_empty()
        && revision.is_none_or(|n| {
            n > 0 && (r.pending > 0 || r.failures == 0) && (!r.grants.is_empty() || r.pending == 0)
        })
        && (r.enabled || r.grants.is_empty())
        && !r.subscriptions.contains(&wire::ExtensionKind::Unknown)
        && r.grants.iter().all(|k| r.subscriptions.contains(k))
        && match (p.operation, p.kind) {
            (Op::Enable, None) => r.enabled,
            (Op::Disable, None) => !r.enabled && r.pending == 0 && r.failures == 0,
            (Op::Grant, Some(k)) => r.grants.contains(&k),
            (Op::Revoke, Some(k)) => r.subscriptions.contains(&k) && !r.grants.contains(&k),
            _ => false,
        }
}

impl Receipt {
    pub(crate) fn matches_command(&self, command: &wire::CommandPayload) -> bool {
        use wire::{
            CommandPayload as Cmd, ElicitationCardStatus as Card, PairingRequestStatusWire as Pair,
        };
        let id = |s: &str| !s.trim().is_empty();
        let same = |a: &str, b: &str| id(a) && a == b;
        match (self, command) {
            (Self::SessionCreate(r), Cmd::SessionCreate(_)) => id(&r.session_id),
            (Self::SessionRename(r), Cmd::SessionRename(p)) => same(&r.session_id, &p.session_id),
            (Self::SessionConfigUpdate(r), Cmd::SessionConfigUpdate(p)) => {
                same(&r.session_id, &p.session_id)
            }
            (Self::SessionPrompt(r), Cmd::SessionPrompt(p)) => {
                same(&r.session_id, &p.session_id) && id(&r.run_id)
            }
            (Self::SessionCancel(r), Cmd::SessionCancel(_)) => r.accepted,
            (Self::SessionSteer(r), Cmd::SessionSteer(p)) => {
                same(&r.session_id, &p.session_id) && id(&r.run_id) && id(&r.turn_id)
            }
            (Self::SessionFork(r), Cmd::SessionFork(p)) => {
                same(&r.source_session_id, &p.session_id)
                    && id(&r.forked_session_id)
                    && r.forked_session_id != p.session_id
            }
            (Self::SessionRevert(r), Cmd::SessionRevert(p)) => {
                same(&r.session_id, &p.session_id)
                    && r.reverted_to_turn_index == p.before_turn_index
                    && r.filesystem_unchanged
            }
            (Self::SessionReview(r), Cmd::SessionReview(p)) => {
                same(&r.session_id, &p.session_id) && id(&r.run_id)
            }
            (Self::SessionArchive(r), Cmd::SessionArchive(p)) => {
                same(&r.session_id, &p.session_id) && r.archived == p.archived
            }
            (Self::SessionDeleteHard(r), Cmd::SessionDeleteHard(p)) => {
                same(&r.session_id, &p.session_id)
                    && r.deleted
                    && (!r.native_delete_succeeded || r.native_delete_attempted)
            }
            (Self::ExternalSessionPrompt(r), Cmd::ExternalSessionPrompt(p)) => {
                p.text.is_some() == r.run_id.is_some()
                    && id(&r.session_id)
                    && r.run_id.as_deref().is_none_or(id)
            }
            (Self::ApprovalDecide(r), Cmd::ApprovalDecide(p)) => {
                same(&r.session_id, &p.session_id)
                    && same(&r.approval_id, &p.approval_id)
                    && r.applied
            }
            (Self::ElicitationRespond(r), Cmd::ElicitationRespond(p)) => {
                same(&r.session_id, p.session_id.trim())
                    && same(&r.elicitation_id, &p.elicitation_id)
                    && r.status
                        == match p.decision {
                            wire::ElicitationDecisionInput::Cancelled => Card::Cancelled,
                            wire::ElicitationDecisionInput::Submit { .. }
                            | wire::ElicitationDecisionInput::UrlAuthCompleted => Card::Submitted,
                        }
            }
            (Self::DeviceApprove(r), Cmd::DeviceApprove(p)) => {
                same(&r.device_id, &p.device_id)
                    && r.role == p.role
                    && r.role != wire::RemotePeerRole::Unknown
                    && r.auth_generation > 0
            }
            (Self::DeviceRevoke(r), Cmd::DeviceRevoke(p)) => {
                same(&r.device_id, &p.device_id)
                    && r.revoked == r.auth_generation.is_some()
                    && r.auth_generation != Some(0)
            }
            (Self::PairingRequestDecide(r), Cmd::PairingRequestDecide(p)) => {
                same(&r.request_id, &p.request_id)
                    && match (p.approve, r.status, &r.approved_device) {
                        (true, Pair::Approved, Some(d)) => {
                            id(&d.device_id)
                                && d.auth_generation > 0
                                && d.role != wire::RemotePeerRole::Unknown
                                && p.granted_role.is_none_or(|role| role == d.role)
                        }
                        (false, Pair::Rejected, None) => true,
                        _ => false,
                    }
            }
            (Self::PushTargetRegister(r), Cmd::PushTargetRegister(p)) => {
                same(&r.notifier_device_id, p.notifier_device_id.trim()) && id(&r.push_target_id)
            }
            (Self::PushTargetUnregister(r), Cmd::PushTargetUnregister(_)) => {
                r.removed == r.push_target_id.is_some()
                    && r.push_target_id.as_deref().is_none_or(id)
            }
            (Self::ReadOnlyExtension(r, revision), Cmd::ReadOnlyExtension(p)) => {
                extension_matches(r, *revision, p)
            }
            (Self::Failure { extension, .. }, _) => {
                *extension == matches!(command, Cmd::ReadOnlyExtension(_))
            }
            _ => false,
        }
    }

    pub(crate) fn capture(outcome: &wire::CommandOutcome, extension: bool) -> Option<Self> {
        use wire::{CommandOutcome, CommandResponse};
        Some(match outcome {
            CommandOutcome::Ok { response } => match response {
                CommandResponse::SessionCreate(value) => Self::SessionCreate(value.clone()),
                CommandResponse::SessionRename(value) => Self::SessionRename(value.clone()),
                CommandResponse::SessionConfigUpdate(value) => {
                    Self::SessionConfigUpdate(value.clone())
                }
                CommandResponse::SessionPrompt(value) => Self::SessionPrompt(value.clone()),
                CommandResponse::SessionCancel(value) => Self::SessionCancel(*value),
                CommandResponse::SessionSteer(value) => Self::SessionSteer(value.clone()),
                CommandResponse::SessionFork(value) => Self::SessionFork(value.clone()),
                CommandResponse::SessionRevert(value) => Self::SessionRevert(value.clone()),
                CommandResponse::SessionReview(value) => Self::SessionReview(value.clone()),
                CommandResponse::SessionArchive(value) => Self::SessionArchive(value.clone()),
                CommandResponse::SessionDeleteHard(value) => Self::SessionDeleteHard(value.clone()),
                CommandResponse::ExternalSessionPrompt(value) => {
                    Self::ExternalSessionPrompt(value.clone())
                }
                CommandResponse::ApprovalDecide(value) => Self::ApprovalDecide(value.clone()),
                CommandResponse::ElicitationRespond(value) => {
                    Self::ElicitationRespond(value.clone())
                }
                CommandResponse::DeviceApprove(value) => Self::DeviceApprove(value.clone()),
                CommandResponse::DeviceRevoke(value) => Self::DeviceRevoke(value.clone()),
                CommandResponse::PairingRequestDecide(value) => {
                    Self::PairingRequestDecide(value.clone())
                }
                CommandResponse::PushTargetRegister(value) => {
                    Self::PushTargetRegister(value.clone())
                }
                CommandResponse::PushTargetUnregister(value) => {
                    Self::PushTargetUnregister(value.clone())
                }
                CommandResponse::ReadOnlyExtension(value) => {
                    Self::ReadOnlyExtension(value.clone(), None)
                }
                CommandResponse::HostStatus(_)
                | CommandResponse::HostShutdown(_)
                | CommandResponse::HostDoctor(_)
                | CommandResponse::ElicitationOpenUrl(_)
                | CommandResponse::BlobLeaseRelease(_)
                | CommandResponse::WorkspaceFilesList(_)
                | CommandResponse::WorkspaceReadFile(_)
                | CommandResponse::HostListDirectories(_)
                | CommandResponse::HostCreateDirectory(_)
                | CommandResponse::HistoryDetail(_)
                | CommandResponse::SessionHistoryPage(_)
                | CommandResponse::SessionSubagentsList(_)
                | CommandResponse::SessionList(_)
                | CommandResponse::ExternalSessionsList(_)
                | CommandResponse::ExternalSessionPreview(_)
                | CommandResponse::HostBackupCreate(_)
                | CommandResponse::DeviceList(_)
                | CommandResponse::RemoteStatus(_)
                | CommandResponse::RemoteEnable(_)
                | CommandResponse::RemoteDisable(_)
                | CommandResponse::RemotePairingCode(_)
                | CommandResponse::PairingRequestsList(_)
                | CommandResponse::HarnessConfigList(_)
                | CommandResponse::HarnessConfigUpdate(_)
                | CommandResponse::HarnessConfigRemove(_)
                | CommandResponse::HarnessReloadEnv(_)
                | CommandResponse::StorageStats(_)
                | CommandResponse::StorageCompactCold(_) => return None,
            },
            CommandOutcome::Err { category, message } => Self::Failure {
                category: *category,
                hint: hint_code(message),
                extension,
            },
        })
    }
    pub(crate) fn replay(self) -> wire::CommandOutcome {
        use wire::{CommandOutcome, CommandResponse};
        let response = match self {
            Self::SessionCreate(value) => CommandResponse::SessionCreate(value),
            Self::SessionRename(value) => CommandResponse::SessionRename(value),
            Self::SessionConfigUpdate(value) => CommandResponse::SessionConfigUpdate(value),
            Self::SessionPrompt(value) => CommandResponse::SessionPrompt(value),
            Self::SessionCancel(value) => CommandResponse::SessionCancel(value),
            Self::SessionSteer(value) => CommandResponse::SessionSteer(value),
            Self::SessionFork(value) => CommandResponse::SessionFork(value),
            Self::SessionRevert(value) => CommandResponse::SessionRevert(value),
            Self::SessionReview(value) => CommandResponse::SessionReview(value),
            Self::SessionArchive(value) => CommandResponse::SessionArchive(value),
            Self::SessionDeleteHard(value) => CommandResponse::SessionDeleteHard(value),
            Self::ExternalSessionPrompt(value) => CommandResponse::ExternalSessionPrompt(value),
            Self::ApprovalDecide(value) => CommandResponse::ApprovalDecide(value),
            Self::ElicitationRespond(value) => CommandResponse::ElicitationRespond(value),
            Self::DeviceApprove(value) => CommandResponse::DeviceApprove(value),
            Self::DeviceRevoke(value) => CommandResponse::DeviceRevoke(value),
            Self::PairingRequestDecide(value) => CommandResponse::PairingRequestDecide(value),
            Self::PushTargetRegister(value) => CommandResponse::PushTargetRegister(value),
            Self::PushTargetUnregister(value) => CommandResponse::PushTargetUnregister(value),
            Self::ReadOnlyExtension(value, _) => CommandResponse::ReadOnlyExtension(value),
            Self::Failure { category, hint, .. } => {
                return CommandOutcome::Err {
                    category,
                    message: hint_message(hint).to_owned(),
                };
            }
            Self::Unavailable => {
                return CommandOutcome::Err {
                    category: wire::ContractErrorCategory::ReceiptUnavailable,
                    message: "原操作结果不可用，请核实状态，勿自动重发".to_owned(),
                };
            }
        };
        CommandOutcome::Ok { response }
    }
}

// 版本 1 持久提示码按下标分配，仅可追加。未知文本不能进入回执。
const HINTS: &[&str] = &[
    "操作未完成，请核实当前状态",
    "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。",
    "Harness 凭证未认证 (401)",
    "Harness 触发服务条款或账号限制 (403/ToS)",
    "Harness 触发配额或速率上限 (429)",
    "扩展操作失败",
    "绑定推送目标失败",
    "注销推送目标失败",
    "重命名会话失败",
    "更新会话配置失败",
    "提交提示词失败",
    "取消会话失败",
    "活跃回合实时插话失败",
    "派生分支会话失败",
    "回退会话历史失败",
    "启动原生代码审查失败",
    "权限审批裁决被拒绝",
    "提交结构化提问裁决失败",
    "更新会话归档状态失败",
    "硬删除会话失败",
    "恢复或提示外部原生会话失败",
    "批准设备配对失败",
    "撤销设备失败",
    "裁决待审配对请求失败",
    "扩展节点不匹配",
    "会话标识不能为空",
    "未指定需要更新的模型、权限模式或扩展选项",
    "所选模型标识不能为空白",
    "所选模型标识包含非法控制字符或超过长度上限",
    "所选权限模式标识不能为空白",
    "当前驱动不支持指定权限模式",
    "所选权限模式不受当前驱动支持",
    "扩展选项条目数量超出上限",
    "扩展选项键值格式非法、超限或碰撞核心保留键",
    "当前驱动未声明支持请求的扩展选项",
    "扩展选项作用域与当前接口不匹配",
    "扩展选项取值不在驱动声明的候选列表中",
    "目标 Harness 未启用，请在设置中启用后重试",
    "目标 Harness 未就绪，请检查本地安装与配置状态",
    "目标 Harness 不受支持或当前驱动轨道不可用",
    "目标 Harness 当前不可用，请检查宿主运行状态",
    "工作区目录路径不能为空",
    "目标工作区目录不存在",
    "目标工作区路径不是有效目录",
    "目标工作区目录不可访问（权限不足）",
    "目标工作区目录路径无效或无法访问",
    "目标 Harness 驱动标识不能为空",
    "当前宿主未启用 Git Worktree 隔离能力",
    "基准分支名称不能为空白",
    "目标新建分支名称不能为空白",
    "未启用 Git Worktree 隔离时不能指定基准分支或目标分支",
    "目标工作区正在执行清理回收，请稍后重试",
    "会话或工作区记录冲突，请重试",
    "会话或工作区存储参数无效",
    "控制面存储不可用，请检查宿主状态后重试",
    "控制面存储写入超时，请稍后重试",
    "目标会话状态冲突，无法初始化会话执行器",
    "控制面会话执行器初始化失败，请稍后重试",
    "控制面会话事件流初始化失败，请稍后重试",
    "控制面内部状态不可用，请稍后重试",
    "宿主机父目录不存在、不是有效目录或无法访问",
    "文件夹名称不合法：请勿包含空白、. / ..、路径分隔符、控制字符、特殊非法字符、尾部点或空格及系统保留名称",
    "当前目录下已存在同名文件或文件夹",
    "宿主机父目录无写入权限，无法创建文件夹",
    "当前宿主节点暂不支持受控创建目录协议",
    "创建宿主机目录失败，请检查磁盘状态后重试",
    "Git Worktree 创建失败：目标工作区目录不是有效的 Git 仓库",
    "Git Worktree 创建失败：指定的基准分支不存在或仓库尚无有效提交",
    "Git Worktree 创建失败：目标分支已存在或已被其他 Worktree 占用",
    "Git Worktree 创建失败：隔离 Worktree 目录已存在或被占用",
    "Git Worktree 创建失败：分支名称不合法",
    "Git Worktree 创建失败：工作区或隔离目录路径无效",
    "Git Worktree 创建失败：参数无效或当前仓库状态不满足创建条件",
    "Git Worktree 创建失败：宿主机未找到可用的 git 可执行文件",
    "Git Worktree 创建失败：git 命令执行超时",
    "Git Worktree 创建失败：底层 git 执行或文件系统不可用",
];
fn hint_code(message: &str) -> u16 {
    HINTS
        .iter()
        .position(|item| *item == message)
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or_default()
}
fn hint_message(code: u16) -> &'static str {
    HINTS.get(usize::from(code)).copied().unwrap_or(HINTS[0])
}

#[cfg(test)]
mod tests {
    use super::Receipt as R;
    use auriga_protocol::{self as w, CommandPayload as C};

    #[test]
    fn cstr_017_target_and_required_identifiers() {
        let sid = || "source".to_string();
        let generation = w::TimelineGeneration::new(1, 2);
        let cfg = C::SessionConfigUpdate(w::SessionConfigUpdateParams {
            session_id: sid(),
            model: None,
            permission_mode: None,
            session_options: std::collections::BTreeMap::new(),
        });
        let fork = C::SessionFork(w::SessionForkParams {
            session_id: sid(),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
        });
        let steer = C::SessionSteer(w::SessionSteerParams {
            session_id: sid(),
            text: "turn".into(),
            attachment_blob_ids: vec![],
        });
        let prompt = C::SessionPrompt(w::SessionPromptParams {
            session_id: sid(),
            text: "prompt".into(),
            attachment_blob_ids: vec![],
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        });
        let review = C::SessionReview(w::SessionReviewParams {
            session_id: sid(),
            target: w::ReviewTargetWire::UncommittedChanges,
        });
        for bad in ["", "   ", "other"] {
            assert!(
                !R::SessionConfigUpdate(w::SessionMutationAck {
                    session_id: bad.into()
                })
                .matches_command(&cfg)
            );
            assert!(
                !R::SessionFork(w::SessionForkedResult {
                    generation,
                    source_session_id: bad.into(),
                    forked_session_id: "child".into()
                })
                .matches_command(&fork)
            );
            assert!(
                !R::SessionPrompt(w::SessionPromptAcceptedResult {
                    session_id: bad.into(),
                    run_id: "r".into()
                })
                .matches_command(&prompt)
            );
            assert!(
                !R::SessionReview(w::SessionReviewStartedResult {
                    session_id: bad.into(),
                    run_id: "r".into(),
                    generation
                })
                .matches_command(&review)
            );
        }
        for bad in ["", " "] {
            assert!(
                !R::SessionSteer(w::SessionSteeredResult {
                    session_id: sid(),
                    turn_id: bad.into(),
                    run_id: "run".into()
                })
                .matches_command(&steer)
            );
            assert!(
                !R::SessionPrompt(w::SessionPromptAcceptedResult {
                    session_id: sid(),
                    run_id: bad.into()
                })
                .matches_command(&prompt)
            );
        }
        assert!(
            !R::SessionFork(w::SessionForkedResult {
                generation,
                source_session_id: sid(),
                forked_session_id: sid()
            })
            .matches_command(&fork)
        );
    }

    #[test]
    fn cstr_018_session_combinations() {
        let id = || "s".to_string();
        let archive = C::SessionArchive(w::SessionArchiveParams {
            session_id: id(),
            archived: true,
            cleanup_worktree: false,
        });
        assert!(
            !R::SessionArchive(w::SessionArchivedResult {
                session_id: id(),
                archived: false
            })
            .matches_command(&archive)
        );
        let revert = C::SessionRevert(w::SessionRevertParams {
            session_id: id(),
            before_turn_index: 3,
        });
        assert!(
            !R::SessionRevert(w::SessionRevertedResult {
                session_id: id(),
                generation: w::TimelineGeneration::new(1, 1),
                reverted_to_turn_index: 2,
                filesystem_unchanged: true
            })
            .matches_command(&revert)
        );
        let delete = C::SessionDeleteHard(w::SessionDeleteHardParams {
            session_id: id(),
            cleanup_worktree: false,
        });
        for (attempted, succeeded, valid) in [
            (false, true, false),
            (true, false, true),
            (false, false, true),
        ] {
            assert_eq!(
                R::SessionDeleteHard(w::SessionDeletedResult {
                    session_id: id(),
                    deleted: true,
                    native_delete_attempted: attempted,
                    native_delete_succeeded: succeeded
                })
                .matches_command(&delete),
                valid
            );
        }
        let answer = C::ElicitationRespond(w::ElicitationRespondParams {
            session_id: " s ".into(),
            elicitation_id: "e".into(),
            decision: w::ElicitationDecisionInput::Cancelled,
        });
        for (key, status, valid) in [
            ("e", w::ElicitationCardStatus::Pending, false),
            ("other", w::ElicitationCardStatus::Cancelled, false),
            ("e", w::ElicitationCardStatus::Cancelled, true),
        ] {
            assert_eq!(
                R::ElicitationRespond(w::ElicitationRespondedResult {
                    session_id: id(),
                    elicitation_id: key.into(),
                    status
                })
                .matches_command(&answer),
                valid
            );
        }
    }
    #[test]
    fn cstr_017_normalized_relay_target() {
        let command = C::PushTargetRegister(w::PushTargetRegisterParams {
            notifier_device_id: " relay ".into(),
            hpke_public_key_b64: "pk".into(),
        });
        for (target, valid) in [("relay", true), ("other", false)] {
            let receipt = R::PushTargetRegister(w::PushTargetRegisteredResult {
                push_target_id: "t".into(),
                notifier_device_id: target.into(),
                updated_at_ms: 1,
            });
            assert_eq!(receipt.matches_command(&command), valid);
        }
    }

    #[test]
    fn cstr_018_authority_results() {
        use w::{PairingRequestStatusWire as Status, RemotePeerRole as Role};
        let device = |id: &str| w::DeviceApprovedResult {
            device_id: id.into(),
            role: Role::Notifier,
            auth_generation: 1,
        };
        let decide = |approve| {
            C::PairingRequestDecide(w::PairingRequestDecideParams {
                request_id: "pair".into(),
                approve,
                granted_role: approve.then_some(Role::Notifier),
            })
        };
        let result = |status, approved_device| {
            R::PairingRequestDecide(w::PairingRequestDecidedResult {
                request_id: "pair".into(),
                status,
                approved_device,
            })
        };
        assert!(result(Status::Approved, Some(device("d"))).matches_command(&decide(true)));
        assert!(!result(Status::Approved, Some(device(" "))).matches_command(&decide(true)));
        assert!(!result(Status::Approved, None).matches_command(&decide(true)));
        assert!(!result(Status::Rejected, Some(device("d"))).matches_command(&decide(false)));
        assert!(result(Status::Rejected, None).matches_command(&decide(false)));
        let revoke = C::DeviceRevoke(w::DeviceRevokeParams {
            device_id: "d".into(),
        });
        let unregister = C::PushTargetUnregister(w::EmptyCommandParams {});
        for changed in [true, false] {
            for present in [true, false] {
                assert_eq!(
                    R::DeviceRevoke(w::DeviceRevokeResult {
                        device_id: "d".into(),
                        revoked: changed,
                        auth_generation: present.then_some(2)
                    })
                    .matches_command(&revoke),
                    changed == present
                );
                assert_eq!(
                    R::PushTargetUnregister(w::PushTargetUnregisteredResult {
                        removed: changed,
                        push_target_id: present.then(|| "t".into())
                    })
                    .matches_command(&unregister),
                    changed == present
                );
            }
        }
        let disable = C::ReadOnlyExtension(w::ExtensionCommand {
            node_id: "node".into(),
            extension_id: "x".into(),
            operation: w::ExtensionOp::Disable,
            kind: None,
        });
        let mut status = w::ExtensionStatus {
            extension_id: "x".into(),
            version: "1".into(),
            subscriptions: vec![w::ExtensionKind::TurnCompleted],
            enabled: false,
            grants: vec![],
            pending: 0,
            received: 0,
            failures: 0,
            enqueue_errors: 0,
        };
        assert!(R::ReadOnlyExtension(status.clone(), Some(2)).matches_command(&disable));
        let mut enabled = status.clone();
        enabled.enabled = true;
        let enable = C::ReadOnlyExtension(w::ExtensionCommand {
            node_id: "node".into(),
            extension_id: "x".into(),
            operation: w::ExtensionOp::Enable,
            kind: None,
        });
        enabled.pending = 1;
        assert!(!R::ReadOnlyExtension(enabled.clone(), Some(2)).matches_command(&enable));
        enabled.grants = enabled.subscriptions.clone();
        enabled.failures = 3;
        assert!(R::ReadOnlyExtension(enabled.clone(), Some(2)).matches_command(&enable));
        enabled.pending = 0;
        assert!(!R::ReadOnlyExtension(enabled, Some(2)).matches_command(&enable));
        status.grants = status.subscriptions.clone();
        assert!(!R::ReadOnlyExtension(status, Some(2)).matches_command(&disable));
    }
}
