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
impl Receipt {
    pub(crate) fn matches_command(&self, command: &wire::CommandPayload) -> bool {
        use wire::CommandPayload as Cmd;
        match self {
            Self::SessionCreate(..) => matches!(command, Cmd::SessionCreate(_)),
            Self::SessionRename(..) => matches!(command, Cmd::SessionRename(_)),
            Self::SessionConfigUpdate(..) => matches!(command, Cmd::SessionConfigUpdate(_)),
            Self::SessionPrompt(..) => matches!(command, Cmd::SessionPrompt(_)),
            Self::SessionCancel(..) => matches!(command, Cmd::SessionCancel(_)),
            Self::SessionSteer(..) => matches!(command, Cmd::SessionSteer(_)),
            Self::SessionFork(..) => matches!(command, Cmd::SessionFork(_)),
            Self::SessionRevert(..) => matches!(command, Cmd::SessionRevert(_)),
            Self::SessionReview(..) => matches!(command, Cmd::SessionReview(_)),
            Self::SessionArchive(..) => matches!(command, Cmd::SessionArchive(_)),
            Self::SessionDeleteHard(..) => matches!(command, Cmd::SessionDeleteHard(_)),
            Self::ExternalSessionPrompt(..) => matches!(command, Cmd::ExternalSessionPrompt(_)),
            Self::ApprovalDecide(..) => matches!(command, Cmd::ApprovalDecide(_)),
            Self::ElicitationRespond(..) => matches!(command, Cmd::ElicitationRespond(_)),
            Self::DeviceApprove(..) => matches!(command, Cmd::DeviceApprove(_)),
            Self::DeviceRevoke(..) => matches!(command, Cmd::DeviceRevoke(_)),
            Self::PairingRequestDecide(..) => matches!(command, Cmd::PairingRequestDecide(_)),
            Self::PushTargetRegister(..) => matches!(command, Cmd::PushTargetRegister(_)),
            Self::PushTargetUnregister(..) => matches!(command, Cmd::PushTargetUnregister(_)),
            Self::ReadOnlyExtension(..) => matches!(command, Cmd::ReadOnlyExtension(_)),
            Self::Failure { extension, .. } => {
                *extension == matches!(command, Cmd::ReadOnlyExtension(_))
            }
            Self::Unavailable => false,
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
