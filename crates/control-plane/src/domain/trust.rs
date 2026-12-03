//! 身份信任、连接准入与编译期防越权能力令牌模块。
//!
//! # 准入链路
//!
//! [`TrustGate`] 是控制面**唯一**的连接准入入口，令牌与连接授权凭证只在核验成功时签发：
//! - 本机连接：宿主适配层提交 [`LocalPeerEvidence`]（进程内通道或 `auriga-platform` 读取的对端操作系统用户），
//!   与节点所有者身份比对后按通道证据授予 `LocalOwner` 或 `LocalAdmin`；
//! - 远程连接：`auriga-remote-gateway` 原样转交 `Hello` 与设备签名断言，由信任账本查出配对登记的角色并核验签名，
//!   `Hello` 自报的客户端形态只做交叉校验，不能决定权限范围。
//!
//! # 编译期能力边界
//!
//! 能力令牌与连接授权凭证 [`ConnectionGrant`] 均只能由 `domain::trust` 子模块在核验后签发
//! （`pub(in crate::domain::trust)`）。同 Crate 的其他子模块（含 `ingress`、`session_hub`、`ops`）与外部 Crate
//! 均不能凭空构造、拼装或复制令牌：
//!
//! ```
//! use auriga_control_plane::domain::trust::{
//!     ClientReadToken, ConnectionGrant, LocalAdminToken, LocalOwnerToken, NotifierWatchToken,
//!     SessionWriteToken, TrustGate,
//! };
//!
//! fn _accepts(
//!     _: &ClientReadToken,
//!     _: &SessionWriteToken,
//!     _: &LocalOwnerToken,
//!     _: &LocalAdminToken,
//!     _: &NotifierWatchToken,
//!     _: &ConnectionGrant,
//!     _: &TrustGate,
//! ) {}
//! ```
//!
//! 外部不得凭空获取本机 Owner 令牌：
//!
//! ```compile_fail,E0624
//! use auriga_control_plane::domain::trust::LocalOwnerToken;
//!
//! let _owner = LocalOwnerToken::mint_verified();
//! ```
//!
//! 外部不得凭空获取本机管理令牌：
//!
//! ```compile_fail,E0624
//! use auriga_control_plane::domain::trust::LocalAdminToken;
//!
//! let _admin = LocalAdminToken::mint_verified();
//! ```
//!
//! 外部不得绕过核验直接签发客户端读写令牌：
//!
//! ```compile_fail,E0425
//! use auriga_control_plane::domain::trust;
//!
//! let _tokens = trust::mint_verified_tokens_for_test(1);
//! ```
//!
//! 外部不得通过结构体字面量伪造只读令牌：
//!
//! ```compile_fail,E0451
//! use auriga_control_plane::domain::trust::ClientReadToken;
//!
//! let _read = ClientReadToken { auth_generation: 1 };
//! ```
//!
//! 外部不得通过结构体字面量伪造推送中继监听令牌：
//!
//! ```compile_fail,E0451
//! use auriga_control_plane::domain::trust::NotifierWatchToken;
//!
//! let _notifier = NotifierWatchToken {
//!     notifier_scope_id: 1,
//!     auth_generation: 1,
//! };
//! ```
//!
//! 会话写令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_control_plane::domain::trust::SessionWriteToken;
//!
//! fn _duplicate(token: SessionWriteToken) -> (SessionWriteToken, SessionWriteToken) {
//!     (token, token)
//! }
//! ```
//!
//! 读令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_control_plane::domain::trust::ClientReadToken;
//!
//! fn _duplicate(token: ClientReadToken) -> (ClientReadToken, ClientReadToken) {
//!     (token, token)
//! }
//! ```
//!
//! 本机 Owner 令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_control_plane::domain::trust::LocalOwnerToken;
//!
//! fn _duplicate(token: LocalOwnerToken) -> (LocalOwnerToken, LocalOwnerToken) {
//!     (token, token)
//! }
//! ```
//!
//! 本机管理令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_control_plane::domain::trust::LocalAdminToken;
//!
//! fn _duplicate(token: LocalAdminToken) -> (LocalAdminToken, LocalAdminToken) {
//!     (token, token)
//! }
//! ```
//!
//! 推送中继监听令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_control_plane::domain::trust::NotifierWatchToken;
//!
//! fn _duplicate(token: NotifierWatchToken) -> (NotifierWatchToken, NotifierWatchToken) {
//!     (token, token)
//! }
//! ```
//!
//! 外部（及同 Crate 非 `trust` 模块）即使持有令牌也无法绕过 `TrustGate` 自行拼装连接授权：
//!
//! ```compile_fail,E0624
//! use auriga_control_plane::domain::trust::{
//!     ClientReadToken, ConnectionGrant, LocalAdminToken, LocalOwnerToken, SessionWriteToken,
//! };
//!
//! fn _forge(
//!     read: ClientReadToken,
//!     write: SessionWriteToken,
//!     owner: LocalOwnerToken,
//!     admin: LocalAdminToken,
//! ) -> ConnectionGrant {
//!     ConnectionGrant::local_owner(read, write, owner, admin)
//! }
//! ```
//!
//! 外部不得从连接授权句柄中按值移出内部 `LocalOwnerToken` 另作他用：
//!
//! ```compile_fail,E0507
//! use auriga_control_plane::domain::trust::{ConnectionGrant, LocalOwnerToken};
//!
//! fn _steal(grant: &ConnectionGrant) -> Option<LocalOwnerToken> {
//!     grant.owner_token().map(|tok| *tok)
//! }
//! ```
//!
//! 会话事件定序器不可克隆，防止分叉出双定序器重复发号：
//!
//! ```compile_fail,E0599
//! use auriga_control_plane::domain::session_hub::SessionEventSequencer;
//!
//! fn _fork_sequencer(seq: &SessionEventSequencer) -> SessionEventSequencer {
//!     seq.clone()
//! }
//! ```

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use auriga_contract::{
    AccessScope, ClientKind, ContractErrorCategory, DeviceAssertion, DisconnectReason, HelloFrame,
    RemotePeerRole,
};
use tokio::sync::broadcast;

use crate::ports::control_store::ApprovalSourceChannel;

/// 本机 Owner 连接绑定的固定认证代际（本机连接不经设备账本，不随撤销换代）。
const LOCAL_OWNER_AUTH_GENERATION: u64 = 0;

/// 已通过身份与未撤销状态核验的客户端只读访问凭证（`LocalAdmin` 与 `RemoteNotifier` 绝不持有）。
///
/// 构造函数严格限定为 `pub(in crate::domain::trust)`，同 Crate 的 `ingress` 等其他模块同样无法自行伪造。
#[derive(Debug, Eq, PartialEq)]
pub struct ClientReadToken {
    auth_generation: u64,
}

impl ClientReadToken {
    /// 返回凭证绑定的认证代际。
    #[must_use]
    pub const fn auth_generation(&self) -> u64 {
        self.auth_generation
    }

    #[must_use]
    pub(in crate::domain::trust) const fn mint(auth_generation: u64) -> Self {
        Self { auth_generation }
    }
}

/// 已通过身份与未撤销状态核验的连接级会话写与审批凭证（仅 `LocalOwner` 与 `RemoteClient` 持有，见 ADR-0017）。
///
/// 不实现 `Clone` / `Copy`；多客户端会话写入与审批统一交由根主会话唯一 `SessionActor` 串行执行。
#[derive(Debug, Eq, PartialEq)]
pub struct SessionWriteToken {
    auth_generation: u64,
}

impl SessionWriteToken {
    /// 返回凭证绑定的认证代际。
    #[must_use]
    pub const fn auth_generation(&self) -> u64 {
        self.auth_generation
    }

    #[must_use]
    pub(in crate::domain::trust) const fn mint(auth_generation: u64) -> Self {
        Self { auth_generation }
    }
}

/// 仅限桌面工作台完整本机连接（Tauri 进程内桌面通道，或 Milestone 3 经桌面程序核验通过的本机附着通道）持有的完整本机凭证。
#[derive(Debug, Eq, PartialEq)]
pub struct LocalOwnerToken {
    _private: (),
}

impl LocalOwnerToken {
    #[must_use]
    pub(in crate::domain::trust) const fn mint_verified() -> Self {
        Self { _private: () }
    }
}

/// 本机宿主管控与应急治理凭证（`LocalOwner` 与 `LocalAdmin` 均持有，远程连接绝不持有，见 ADR-0004）。
///
/// 允许执行宿主启停状态查询、配对审批、应急设备撤销、远程开关与备份恢复；不含会话读写与权限审批资格。
#[derive(Debug, Eq, PartialEq)]
pub struct LocalAdminToken {
    _private: (),
}

impl LocalAdminToken {
    #[must_use]
    pub(in crate::domain::trust) const fn mint_verified() -> Self {
        Self { _private: () }
    }
}

/// 仅限已配对外部推送中继（`AccessScope::RemoteNotifier`）持有的受限摘要监听凭证。
///
/// 绑定中继身份作用域标识 `notifier_scope_id`，确保每个中继仅能订阅显式委托给它的 `pushTargetId` 信封。
#[derive(Debug, Eq, PartialEq)]
pub struct NotifierWatchToken {
    notifier_scope_id: u64,
    auth_generation: u64,
}

impl NotifierWatchToken {
    /// 返回该推送中继绑定的隔离作用域标识。
    #[must_use]
    pub const fn notifier_scope_id(&self) -> u64 {
        self.notifier_scope_id
    }

    /// 返回凭证绑定的认证代际。
    #[must_use]
    pub const fn auth_generation(&self) -> u64 {
        self.auth_generation
    }

    #[must_use]
    pub(in crate::domain::trust) const fn mint(
        notifier_scope_id: u64,
        auth_generation: u64,
    ) -> Self {
        Self {
            notifier_scope_id,
            auth_generation,
        }
    }
}

#[derive(Debug)]
enum GrantInner {
    LocalOwner {
        source_channel: ApprovalSourceChannel,
        read: ClientReadToken,
        write: SessionWriteToken,
        owner: LocalOwnerToken,
        admin: LocalAdminToken,
    },
    LocalAdmin {
        admin: LocalAdminToken,
    },
    RemoteClient {
        device_id: Box<str>,
        read: ClientReadToken,
        write: SessionWriteToken,
    },
    RemoteNotifier {
        device_id: Box<str>,
        notifier: NotifierWatchToken,
    },
}

/// 单个已建立连接在协议入口内持有的不可伪造权限凭证（闭合枚举隔离）。
///
/// 只能由 [`TrustGate`] 在准入核验成功后构造（构造函数严格受 `pub(in crate::domain::trust)` 保护，见 ADR-0018）：
/// - `LocalOwner`：桌面工作台完整权限，持有会话读写令牌、本机 Owner 令牌与本机管理令牌；
/// - `LocalAdmin`：CLI 等本机管理与应急权限（见 ADR-0004），仅持有本机管理令牌
///   （结构上**物理不含 `ClientReadToken`、`SessionWriteToken` 与 `LocalOwnerToken`**，无法读写会话或执行会话审批）；
/// - `RemoteClient`：持有绑定设备标识的会话读写令牌（`owner_token()` 与 `admin_token()` 恒为 `None`）；
/// - `RemoteNotifier`：仅持有中继作用域提醒监听令牌（结构上**物理不含 `ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken` 与 `LocalAdminToken`**）。
#[derive(Debug)]
pub struct ConnectionGrant {
    client_id: Box<str>,
    inner: GrantInner,
}

impl ConnectionGrant {
    pub(in crate::domain::trust) fn local_owner(
        read: ClientReadToken,
        write: SessionWriteToken,
        owner: LocalOwnerToken,
        admin: LocalAdminToken,
    ) -> Self {
        Self::local_owner_with_channel(ApprovalSourceChannel::InProcess, read, write, owner, admin)
    }

    pub(in crate::domain::trust) fn local_owner_ipc(
        read: ClientReadToken,
        write: SessionWriteToken,
        owner: LocalOwnerToken,
        admin: LocalAdminToken,
    ) -> Self {
        Self::local_owner_with_channel(
            ApprovalSourceChannel::LocalOwnerIpc,
            read,
            write,
            owner,
            admin,
        )
    }

    fn local_owner_with_channel(
        source_channel: ApprovalSourceChannel,
        read: ClientReadToken,
        write: SessionWriteToken,
        owner: LocalOwnerToken,
        admin: LocalAdminToken,
    ) -> Self {
        Self {
            client_id: "local:owner".into(),
            inner: GrantInner::LocalOwner {
                source_channel,
                read,
                write,
                owner,
                admin,
            },
        }
    }

    pub(in crate::domain::trust) fn local_admin(admin: LocalAdminToken) -> Self {
        Self {
            client_id: "local:admin".into(),
            inner: GrantInner::LocalAdmin { admin },
        }
    }

    pub(in crate::domain::trust) fn remote_client(
        device_id: Box<str>,
        read: ClientReadToken,
        write: SessionWriteToken,
    ) -> Self {
        let client_id: Box<str> = format!("device:{device_id}").into_boxed_str();
        Self {
            client_id,
            inner: GrantInner::RemoteClient {
                device_id,
                read,
                write,
            },
        }
    }

    pub(in crate::domain::trust) fn remote_notifier(
        device_id: Box<str>,
        notifier: NotifierWatchToken,
    ) -> Self {
        let client_id: Box<str> = format!("notifier:{device_id}").into_boxed_str();
        Self {
            client_id,
            inner: GrantInner::RemoteNotifier {
                device_id,
                notifier,
            },
        }
    }

    /// 返回由准入闸门权威派生的不可伪造客户端标识（用于两级幂等与临时 `Blob` 租约归属隔离）。
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// 返回供控制面审批最小审计使用的 `(来源通道, 来源主体标识)` 二元组。
    #[must_use]
    pub fn audit_source(&self) -> (ApprovalSourceChannel, String) {
        let channel = match &self.inner {
            GrantInner::LocalOwner { source_channel, .. } => *source_channel,
            GrantInner::LocalAdmin { .. } => ApprovalSourceChannel::LocalOwnerIpc,
            GrantInner::RemoteClient { .. } | GrantInner::RemoteNotifier { .. } => {
                ApprovalSourceChannel::RemoteWss
            }
        };
        (channel, self.client_id.as_ref().to_owned())
    }

    /// 返回该连接在握手时被授予的权限范围。
    #[must_use]
    pub const fn access_scope(&self) -> AccessScope {
        match &self.inner {
            GrantInner::LocalOwner { .. } => AccessScope::LocalOwner,
            GrantInner::LocalAdmin { .. } => AccessScope::LocalAdmin,
            GrantInner::RemoteClient { .. } => AccessScope::RemoteClient,
            GrantInner::RemoteNotifier { .. } => AccessScope::RemoteNotifier,
        }
    }

    /// 返回远程连接的对端角色（本机连接恒为 `None`）。
    #[must_use]
    pub const fn remote_role(&self) -> Option<RemotePeerRole> {
        match &self.inner {
            GrantInner::LocalOwner { .. } | GrantInner::LocalAdmin { .. } => None,
            GrantInner::RemoteClient { .. } => Some(RemotePeerRole::Client),
            GrantInner::RemoteNotifier { .. } => Some(RemotePeerRole::Notifier),
        }
    }

    /// 返回远程连接绑定的已配对设备标识（本机连接恒为 `None`）。
    #[must_use]
    pub fn device_id(&self) -> Option<&str> {
        match &self.inner {
            GrantInner::LocalOwner { .. } | GrantInner::LocalAdmin { .. } => None,
            GrantInner::RemoteClient { device_id, .. }
            | GrantInner::RemoteNotifier { device_id, .. } => Some(device_id),
        }
    }

    /// 返回授权签发时绑定的认证代际（供 [`TrustGate::is_grant_current`] 复核撤销）。
    #[must_use]
    pub const fn auth_generation(&self) -> u64 {
        match &self.inner {
            GrantInner::LocalOwner { read, .. } | GrantInner::RemoteClient { read, .. } => {
                read.auth_generation()
            }
            GrantInner::LocalAdmin { .. } => 0,
            GrantInner::RemoteNotifier { notifier, .. } => notifier.auth_generation(),
        }
    }

    /// 借用连接持有的已核验会话只读凭证（`LocalAdmin` 与 `RemoteNotifier` 恒返回 `None`）。
    #[must_use]
    pub const fn read_token(&self) -> Option<&ClientReadToken> {
        match &self.inner {
            GrantInner::LocalOwner { read, .. } | GrantInner::RemoteClient { read, .. } => {
                Some(read)
            }
            GrantInner::LocalAdmin { .. } | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用连接持有的已核验会话写与审批凭证（`LocalAdmin` 与 `RemoteNotifier` 恒返回 `None`）。
    #[must_use]
    pub const fn write_token(&self) -> Option<&SessionWriteToken> {
        match &self.inner {
            GrantInner::LocalOwner { write, .. } | GrantInner::RemoteClient { write, .. } => {
                Some(write)
            }
            GrantInner::LocalAdmin { .. } | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用桌面工作台完整本机 Owner 凭证（`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 恒返回 `None`）。
    #[must_use]
    pub const fn owner_token(&self) -> Option<&LocalOwnerToken> {
        match &self.inner {
            GrantInner::LocalOwner { owner, .. } => Some(owner),
            GrantInner::LocalAdmin { .. }
            | GrantInner::RemoteClient { .. }
            | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用本机管理与应急凭证（`LocalOwner` 与 `LocalAdmin` 返回 `Some`，远程连接恒返回 `None`）。
    #[must_use]
    pub const fn admin_token(&self) -> Option<&LocalAdminToken> {
        match &self.inner {
            GrantInner::LocalOwner { admin, .. } | GrantInner::LocalAdmin { admin } => Some(admin),
            GrantInner::RemoteClient { .. } | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用外部推送中继摘要监听凭证（仅 `RemoteNotifier` 返回 `Some`）。
    #[must_use]
    pub const fn notifier_token(&self) -> Option<&NotifierWatchToken> {
        match &self.inner {
            GrantInner::RemoteNotifier { notifier, .. } => Some(notifier),
            GrantInner::LocalOwner { .. }
            | GrantInner::LocalAdmin { .. }
            | GrantInner::RemoteClient { .. } => None,
        }
    }
}

/// 操作系统用户身份标识（Windows 为 SID 字符串，macOS / Linux 为十进制 uid）。
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct OsUserId(Box<str>);

impl OsUserId {
    /// 由平台层读取的原始用户标识构造（空白标识返回 `None`）。
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Option<Self> {
        let raw = raw.into();
        if raw.trim().is_empty() {
            None
        } else {
            Some(Self(raw.into_boxed_str()))
        }
    }

    /// 返回原始用户标识字符串。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 本机连接受理前由宿主适配层提交的对端证据。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalPeerEvidence {
    /// Tauri 桌面壳进程内双工通道（与控制面同进程，无需对端凭据）。
    InProcessChannel,
    /// 本机 Owner 通道由 `auriga-platform` 读取的对端操作系统用户凭据
    /// （Windows Named Pipe 客户端 SID / Linux `SO_PEERCRED` / macOS `getpeereid`）。
    OsPeerCredential(OsUserId),
    /// 本机 Owner 通道经内核读取到同用户身份且成功查询到规范化对端可执行文件路径的凭据。
    VerifiedDesktopPeer {
        /// 对端操作系统用户标识。
        user: OsUserId,
        /// 经平台层规范化后的对端可执行文件物理路径。
        peer_executable: PathBuf,
    },
}

/// 已配对远程设备在信任账本中登记的类型（由本机 Owner 配对审批时确定，而非连接时自报）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairedDeviceKind {
    /// 远程会话协同客户端（桌面远程模式或外部移动端）。
    Client,
    /// 外部推送中继，绑定其管辖的隔离作用域。
    Notifier {
        /// 中继隔离作用域标识（仅能订阅委托给该作用域的提醒信封）。
        notifier_scope_id: u64,
    },
}

impl PairedDeviceKind {
    /// 返回该登记类型对应的远程对端角色。
    #[must_use]
    pub const fn role(self) -> RemotePeerRole {
        match self {
            Self::Client => RemotePeerRole::Client,
            Self::Notifier { .. } => RemotePeerRole::Notifier,
        }
    }
}

/// 本机 Owner 审批通过的配对设备登记信息。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairedDevice {
    /// 宿主分配的设备标识。
    pub device_id: String,
    /// 配对审批时确定的设备类型。
    pub kind: PairedDeviceKind,
    /// 设备认证公钥（编码格式由 [`DeviceSignatureVerifier`] 实现约定）。
    pub public_key: Vec<u8>,
}

/// 设备签名核验端口：只回答“断言是否由该公钥有效签发”，设备身份与权限范围一律以信任账本为准。
pub trait DeviceSignatureVerifier: Send + Sync {
    /// 核验设备断言签名、时效与防重放约束。
    fn verify(&self, public_key: &[u8], assertion: &DeviceAssertion) -> bool;
}

/// 设备签名密码学实现落地前使用的失败关闭核验器：拒绝一切远程设备断言。
#[derive(Clone, Copy, Debug, Default)]
pub struct RejectAllDeviceSignatures;

impl DeviceSignatureVerifier for RejectAllDeviceSignatures {
    fn verify(&self, _public_key: &[u8], _assertion: &DeviceAssertion) -> bool {
        false
    }
}

#[derive(Debug)]
struct DeviceEntry {
    kind: PairedDeviceKind,
    public_key: Box<[u8]>,
    auth_generation: u64,
    revoked: bool,
}

/// 设备撤销或重新配对推进认证代际时发布的实时授权失效广播事件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthInvalidationEvent {
    /// 受影响的设备标识。
    pub device_id: String,
    /// 当前要求持有的最低有效认证代际（低于此代际的连接须立即 `Goodbye` 断开）。
    pub min_valid_generation: u64,
    /// 失效原因（`DeviceRevoked` 或 `RepairingInvalidated`）。
    pub reason: DisconnectReason,
}

/// 控制面唯一的连接准入与令牌签发闸门。
///
/// 信任账本当前为运行期内存实现，Milestone 4（远程接入）改由 `control.db` 事务持久化，对外接口保持不变。
pub struct TrustGate {
    host_boot_id: u64,
    owner: OsUserId,
    trusted_desktop_executables: Vec<PathBuf>,
    verifier: Box<dyn DeviceSignatureVerifier>,
    devices: RwLock<HashMap<Box<str>, DeviceEntry>>,
    invalidation_tx: broadcast::Sender<AuthInvalidationEvent>,
}

impl fmt::Debug for TrustGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrustGate")
            .field("host_boot_id", &self.host_boot_id)
            .field(
                "trusted_desktop_executables_count",
                &self.trusted_desktop_executables.len(),
            )
            .finish_non_exhaustive()
    }
}

impl TrustGate {
    /// 以宿主启动代际、节点所有者操作系统身份与设备签名核验器创建信任闸门。
    #[must_use]
    pub fn new(
        host_boot_id: u64,
        owner: OsUserId,
        verifier: Box<dyn DeviceSignatureVerifier>,
    ) -> Self {
        let (invalidation_tx, _) = broadcast::channel(64);
        Self {
            host_boot_id,
            owner,
            trusted_desktop_executables: Vec::new(),
            verifier,
            devices: RwLock::new(HashMap::new()),
            invalidation_tx,
        }
    }

    /// 配置受托桌面可执行程序白名单（由宿主完成软链规范化后传入，严禁来自环境变量）。
    #[must_use]
    pub fn with_trusted_desktop_executables(mut self, executables: Vec<PathBuf>) -> Self {
        self.trusted_desktop_executables = executables;
        self
    }

    /// 返回当前登记的受托桌面可执行程序白名单路径切片。
    #[must_use]
    pub fn trusted_desktop_executables(&self) -> &[PathBuf] {
        &self.trusted_desktop_executables
    }

    fn is_trusted_desktop_executable(&self, candidate: &Path) -> bool {
        #[cfg(windows)]
        {
            let candidate_text = candidate.to_string_lossy();
            self.trusted_desktop_executables.iter().any(|allowed| {
                allowed
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&candidate_text)
            })
        }
        #[cfg(not(windows))]
        {
            self.trusted_desktop_executables
                .iter()
                .any(|allowed| allowed == candidate)
        }
    }

    /// 订阅设备撤销与重配对推进代际的实时失效广播（供连接注册表主动踢出旧连接）。
    #[must_use]
    pub fn subscribe_invalidations(&self) -> broadcast::Receiver<AuthInvalidationEvent> {
        self.invalidation_tx.subscribe()
    }

    /// 返回当前控制面实例绑定的宿主启动代际。
    #[must_use]
    pub const fn host_boot_id(&self) -> u64 {
        self.host_boot_id
    }

    /// 受理本机连接：校验协议版本、拒绝远程专属客户端形态，并按通道证据区分桌面 `LocalOwner` 与管理 `LocalAdmin`（见 ADR-0004、ADR-0005）：
    /// - 进程内通道（仅限 `LocalWorkbench`）：授予完整 `LocalOwner`（`ApprovalSourceChannel::InProcess`）；
    /// - 本机 Owner 通道（`VerifiedDesktopPeer`）：同用户、对端可执行路径命中受托桌面程序白名单且自报 `LocalWorkbench` 时授予 `LocalOwner`（`ApprovalSourceChannel::LocalOwnerIpc`）；其他同用户连接自动降级授予 `LocalAdmin`（无会话读写与审批权）。
    ///
    /// # Errors
    ///
    /// - 协议主版本不兼容时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 对端用户不是节点所有者、进程内通道自报非桌面形态，或自报为远程客户端形态时返回 [`ContractErrorCategory::Unauthorized`]。
    pub fn admit_local(
        &self,
        hello: &HelloFrame,
        evidence: &LocalPeerEvidence,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        hello.validate_version()?;
        if !hello.client_kind.is_local_only() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        match evidence {
            LocalPeerEvidence::InProcessChannel => {
                if hello.client_kind != ClientKind::LocalWorkbench {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                Ok(Self::local_owner_grant())
            }
            LocalPeerEvidence::VerifiedDesktopPeer {
                user,
                peer_executable,
            } if *user == self.owner => {
                if hello.client_kind == ClientKind::LocalWorkbench
                    && self.is_trusted_desktop_executable(peer_executable)
                {
                    Ok(Self::local_owner_ipc_grant())
                } else {
                    Ok(ConnectionGrant::local_admin(
                        LocalAdminToken::mint_verified(),
                    ))
                }
            }
            LocalPeerEvidence::VerifiedDesktopPeer { .. } => {
                Err(ContractErrorCategory::Unauthorized)
            }
            LocalPeerEvidence::OsPeerCredential(user) if *user == self.owner => Ok(
                ConnectionGrant::local_admin(LocalAdminToken::mint_verified()),
            ),
            LocalPeerEvidence::OsPeerCredential(_) => Err(ContractErrorCategory::Unauthorized),
        }
    }

    fn local_owner_grant() -> ConnectionGrant {
        ConnectionGrant::local_owner(
            ClientReadToken::mint(LOCAL_OWNER_AUTH_GENERATION),
            SessionWriteToken::mint(LOCAL_OWNER_AUTH_GENERATION),
            LocalOwnerToken::mint_verified(),
            LocalAdminToken::mint_verified(),
        )
    }

    fn local_owner_ipc_grant() -> ConnectionGrant {
        ConnectionGrant::local_owner_ipc(
            ClientReadToken::mint(LOCAL_OWNER_AUTH_GENERATION),
            SessionWriteToken::mint(LOCAL_OWNER_AUTH_GENERATION),
            LocalOwnerToken::mint_verified(),
            LocalAdminToken::mint_verified(),
        )
    }

    /// 受理远程连接：权限范围由信任账本中的配对登记决定，`Hello` 自报形态只做交叉校验。
    ///
    /// # Errors
    ///
    /// - 协议主版本不兼容时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 设备未配对、已撤销、签名无效或自报形态与登记角色不一致时返回 [`ContractErrorCategory::Unauthorized`]；
    /// - 信任账本不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn admit_remote(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        hello.validate_version()?;
        // 先在读锁内取出登记快照并立即释放锁，避免签名核验期间阻塞配对与撤销写入；
        // 快照与签发之间若发生撤销，授权的认证代际已过期，会被 `is_grant_current` 在首个请求前拒绝。
        let snapshot = self
            .devices
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .get(assertion.device_id.as_str())
            .filter(|entry| !entry.revoked)
            .map(|entry| (entry.kind, entry.public_key.clone(), entry.auth_generation));
        let (kind, public_key, auth_generation) =
            snapshot.ok_or(ContractErrorCategory::Unauthorized)?;
        if !self.verifier.verify(&public_key, assertion) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(expected_kind) = kind.role().expected_client_kind() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        if hello.client_kind != expected_kind {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let device_id: Box<str> = assertion.device_id.as_str().into();
        Ok(match kind {
            PairedDeviceKind::Client => ConnectionGrant::remote_client(
                device_id,
                ClientReadToken::mint(auth_generation),
                SessionWriteToken::mint(auth_generation),
            ),
            PairedDeviceKind::Notifier { notifier_scope_id } => ConnectionGrant::remote_notifier(
                device_id,
                NotifierWatchToken::mint(notifier_scope_id, auth_generation),
            ),
        })
    }

    /// 本机管理端（桌面工作台或 `auri` CLI）批准设备配对（重复配对同一设备会推进认证代际，使旧连接授权失效）。
    ///
    /// # Errors
    ///
    /// - 设备标识或公钥为空时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// - 信任账本不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn approve_pairing(
        &self,
        _admin: &LocalAdminToken,
        device: PairedDevice,
    ) -> Result<(), ContractErrorCategory> {
        if device.device_id.trim().is_empty() || device.public_key.is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut devices = self
            .devices
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let previous = devices.get(device.device_id.as_str());
        let had_previous = previous.is_some();
        let auth_generation = previous.map_or(1, |prev| prev.auth_generation.saturating_add(1));
        let device_id_for_event = device.device_id.clone();
        devices.insert(
            device.device_id.into_boxed_str(),
            DeviceEntry {
                kind: device.kind,
                public_key: device.public_key.into_boxed_slice(),
                auth_generation,
                revoked: false,
            },
        );
        drop(devices);
        if had_previous {
            let _ = self.invalidation_tx.send(AuthInvalidationEvent {
                device_id: device_id_for_event,
                min_valid_generation: auth_generation,
                reason: DisconnectReason::RepairingInvalidated,
            });
        }
        Ok(())
    }

    /// 本机管理端（桌面工作台或 `auri` CLI）撤销设备；返回该设备此前是否处于已配对且未撤销状态。
    ///
    /// # Errors
    ///
    /// 信任账本不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn revoke_device(
        &self,
        _admin: &LocalAdminToken,
        device_id: &str,
    ) -> Result<bool, ContractErrorCategory> {
        let mut devices = self
            .devices
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let invalidated_gen = match devices.get_mut(device_id) {
            Some(entry) if !entry.revoked => {
                entry.revoked = true;
                entry.auth_generation = entry.auth_generation.saturating_add(1);
                Some(entry.auth_generation)
            }
            _ => None,
        };
        drop(devices);
        if let Some(min_valid_generation) = invalidated_gen {
            let _ = self.invalidation_tx.send(AuthInvalidationEvent {
                device_id: device_id.to_owned(),
                min_valid_generation,
                reason: DisconnectReason::DeviceRevoked,
            });
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 核验指定远程设备与认证代际是否仍有效；失效时返回明确的 [`DisconnectReason`]。
    #[must_use]
    pub fn check_device_invalidation(
        &self,
        device_id: &str,
        auth_generation: u64,
    ) -> Option<DisconnectReason> {
        let Ok(devices) = self.devices.read() else {
            return Some(DisconnectReason::Unauthorized);
        };
        let Some(entry) = devices.get(device_id) else {
            return Some(DisconnectReason::DeviceRevoked);
        };
        if entry.revoked {
            return Some(DisconnectReason::DeviceRevoked);
        }
        if entry.auth_generation != auth_generation {
            return Some(DisconnectReason::RepairingInvalidated);
        }
        None
    }

    /// 核验连接授权是否仍有效；若已失效则返回对应 [`DisconnectReason`]。
    #[must_use]
    pub fn check_grant_invalidation(&self, grant: &ConnectionGrant) -> Option<DisconnectReason> {
        let device_id = grant.device_id()?;
        self.check_device_invalidation(device_id, grant.auth_generation())
    }

    /// 处理每个请求前复核连接授权仍然有效（设备撤销或重新配对后，既有远程连接立即失效）。
    ///
    /// 信任账本不可用时按失败关闭处理，返回 `false`。
    #[must_use]
    pub fn is_grant_current(&self, grant: &ConnectionGrant) -> bool {
        self.check_grant_invalidation(grant).is_none()
    }
}

/// 控制面内部单元测试专用的读写令牌核验入口（不进入非测试构建）。
#[cfg(test)]
#[must_use]
pub(crate) const fn mint_verified_tokens_for_test(
    auth_generation: u64,
) -> (ClientReadToken, SessionWriteToken) {
    (
        ClientReadToken::mint(auth_generation),
        SessionWriteToken::mint(auth_generation),
    )
}
