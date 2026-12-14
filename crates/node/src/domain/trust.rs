//! 身份信任、连接准入与编译期防越权能力令牌模块。
//!
//! # 准入链路
//!
//! [`TrustGate`] 是控制面**唯一**的连接准入入口，令牌与连接授权凭证只在核验成功时签发：
//! - 本机连接：宿主适配层提交 [`LocalPeerEvidence`]（进程内通道或 `auriga-platform` 读取的对端操作系统用户），
//!   与节点所有者身份比对后按通道证据授予 `LocalOwner` 或 `LocalAdmin`；
//! - 远程连接：`transport::remote` 原样转交 `Hello` 与设备签名断言，由信任账本查出配对登记的角色并核验签名，
//!   `Hello` 自报的客户端形态只做交叉校验，不能决定权限范围。
//!
//! # 编译期能力边界
//!
//! 能力令牌与连接授权凭证 [`ConnectionGrant`] 均只能由 `domain::trust` 子模块在核验后签发
//! （`pub(in crate::domain::trust)`）。同 Crate 的其他子模块（含 `ingress`、`session_hub`、`ops`）与外部 Crate
//! 均不能凭空构造、拼装或复制令牌：
//!
//! ```
//! use auriga_node::test_support::{
//!     ClientReadToken, ConnectionGrant, LocalAdminToken, LocalOwnerToken, NotifierWatchToken,
//!     SessionWriteToken,
//! };
//!
//! fn _accepts(
//!     _: &ClientReadToken,
//!     _: &SessionWriteToken,
//!     _: &LocalOwnerToken,
//!     _: &LocalAdminToken,
//!     _: &NotifierWatchToken,
//!     _: &ConnectionGrant,
//! ) {}
//! ```
//!
//! 外部不得凭空获取本机 Owner 令牌：
//!
//! ```compile_fail,E0624
//! use auriga_node::test_support::LocalOwnerToken;
//!
//! let _owner = LocalOwnerToken::mint_verified();
//! ```
//!
//! 外部不得凭空获取本机管理令牌：
//!
//! ```compile_fail,E0624
//! use auriga_node::test_support::LocalAdminToken;
//!
//! let _admin = LocalAdminToken::mint_verified();
//! ```
//!
//! 外部不得绕过核验直接签发客户端读写令牌：
//!
//! ```compile_fail,E0425
//! use auriga_node::test_support as trust;
//!
//! let _tokens = trust::mint_verified_tokens_for_test(1);
//! ```
//!
//! 外部不得通过结构体字面量伪造只读令牌：
//!
//! ```compile_fail,E0451
//! use auriga_node::test_support::ClientReadToken;
//!
//! let _read = ClientReadToken { auth_generation: 1 };
//! ```
//!
//! 外部不得通过结构体字面量伪造推送中继监听令牌：
//!
//! ```compile_fail,E0451
//! use auriga_node::test_support::NotifierWatchToken;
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
//! use auriga_node::test_support::SessionWriteToken;
//!
//! fn _duplicate(token: SessionWriteToken) -> (SessionWriteToken, SessionWriteToken) {
//!     (token, token)
//! }
//! ```
//!
//! 读令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_node::test_support::ClientReadToken;
//!
//! fn _duplicate(token: ClientReadToken) -> (ClientReadToken, ClientReadToken) {
//!     (token, token)
//! }
//! ```
//!
//! 本机 Owner 令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_node::test_support::LocalOwnerToken;
//!
//! fn _duplicate(token: LocalOwnerToken) -> (LocalOwnerToken, LocalOwnerToken) {
//!     (token, token)
//! }
//! ```
//!
//! 本机管理令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_node::test_support::LocalAdminToken;
//!
//! fn _duplicate(token: LocalAdminToken) -> (LocalAdminToken, LocalAdminToken) {
//!     (token, token)
//! }
//! ```
//!
//! 推送中继监听令牌不可复制：
//!
//! ```compile_fail,E0382
//! use auriga_node::test_support::NotifierWatchToken;
//!
//! fn _duplicate(token: NotifierWatchToken) -> (NotifierWatchToken, NotifierWatchToken) {
//!     (token, token)
//! }
//! ```
//!
//! 外部（及同 Crate 非 `trust` 模块）即使持有令牌也无法绕过 `TrustGate` 自行拼装连接授权：
//!
//! ```compile_fail,E0624
//! use auriga_node::test_support::{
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
//! use auriga_node::test_support::{ConnectionGrant, LocalOwnerToken};
//!
//! fn _steal(grant: &ConnectionGrant) -> Option<LocalOwnerToken> {
//!     grant.owner_token().map(|tok| *tok)
//! }
//! ```
//!
//! 会话事件定序器不可克隆，防止分叉出双定序器重复发号：
//!
//! ```compile_fail,E0599
//! use auriga_node::test_support::session_hub::SessionEventSequencer;
//!
//! fn _fork_sequencer(seq: &SessionEventSequencer) -> SessionEventSequencer {
//!     seq.clone()
//! }
//! ```

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use auriga_protocol::{
    AccessScope, ClientKind, ContractErrorCategory, DeviceAssertion, DisconnectReason, HelloFrame,
    KeyProtectionLevel, PairedDeviceSummary, PairingRequestStatusWire,
    PendingPairingRequestSummary, RemotePairingCodeResult, RemotePeerRole,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hpke::{Deserializable as _, kem::DhP256HkdfSha256};
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::{DecodePublicKey as _, EncodePublicKey as _};
#[cfg(test)]
use p256::{
    SecretKey,
    ecdsa::{SigningKey, signature::hazmat::PrehashSigner},
};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;

use crate::ports::control_store::{ApprovalSourceChannel, PairedDeviceRecord, PushTargetRecord};

/// 本机 Owner 连接绑定的固定认证代际（本机连接不经设备账本，不随撤销换代）。
const LOCAL_OWNER_AUTH_GENERATION: u64 = 0;

/// 已通过身份与未撤销状态核验的客户端只读访问凭证（`LocalAdmin` 与 `RemoteNotifier` 绝不持有）。
///
/// 构造函数严格限定为 `pub(in crate::domain::trust)`，同 Crate 的 `ingress` 等其他模块同样无法自行伪造。
#[derive(Debug, Eq, PartialEq)]
pub struct ClientReadToken {
    history_owner: Arc<()>,
    auth_generation: u64,
}

impl ClientReadToken {
    /// 返回凭证绑定的认证代际。
    #[must_use]
    pub const fn auth_generation(&self) -> u64 {
        self.auth_generation
    }

    #[must_use]
    pub(crate) fn history_owner(&self) -> std::sync::Weak<()> {
        Arc::downgrade(&self.history_owner)
    }
    pub(in crate::domain::trust) fn mint(auth_generation: u64) -> Self {
        Self {
            auth_generation,
            history_owner: Arc::new(()),
        }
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
    #[cfg(any(test, feature = "test-support"))]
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
    #[cfg(any(test, feature = "test-support"))]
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
#[cfg(any(test, feature = "test-support"))]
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

    /// 按运行期动态活跃 TLS 证书 SPKI 指纹与指定接入作用域（如 `"ws"` / `"blob"`）核验设备断言。
    fn verify_with_context(
        &self,
        public_key: &[u8],
        assertion: &DeviceAssertion,
        expected_spki_hex: Option<&str>,
        expected_scope: Option<&str>,
    ) -> bool {
        let _ = (expected_spki_hex, expected_scope);
        self.verify(public_key, assertion)
    }
}

/// 设备签名密码学实现落地前使用的失败关闭核验器：拒绝一切远程设备断言。
#[derive(Clone, Copy, Debug, Default)]
#[cfg(test)]
pub struct RejectAllDeviceSignatures;

#[cfg(test)]
impl DeviceSignatureVerifier for RejectAllDeviceSignatures {
    fn verify(&self, _public_key: &[u8], _assertion: &DeviceAssertion) -> bool {
        false
    }
}

/// 控制面节点身份与信任账本签名窄端口（由 `auriga-node` 注入真实平台密钥保管适配器）。
pub trait NodeKeySigner: Send + Sync {
    /// 返回宿主权威 `nodeId`。
    fn node_id(&self) -> &str;
    /// 返回 64 位小写十六进制 SPKI 公钥 SHA-256 指纹。
    fn identity_fingerprint(&self) -> &str;
    /// 返回标准 P-256 SPKI DER 公钥字节流。
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        allow(dead_code, reason = "由端口一致性测试或集成夹具使用")
    )]
    fn spki_der(&self) -> &[u8];
    /// 返回节点密钥保护级别。
    fn protection_level(&self) -> KeyProtectionLevel;
    /// 对信任账本规范化载荷执行 ES256（ECDSA P-256 + SHA-256）签名，返回 64 字节原始 `r || s`。
    ///
    /// # Errors
    ///
    /// 底层签名失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn sign_es256(&self, payload: &[u8]) -> Result<[u8; 64], ContractErrorCategory>;
}

/// 纯内存 P-256 节点密钥签名桩（供控制面单元测试使用，严禁用于生产宿主）。
#[cfg(test)]
pub struct InMemoryNodeKeySigner {
    node_id: String,
    identity_fingerprint: String,
    spki_der: Vec<u8>,
    signing_key: SigningKey,
    protection_level: KeyProtectionLevel,
}

#[cfg(test)]
impl fmt::Debug for InMemoryNodeKeySigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InMemoryNodeKeySigner")
            .field("node_id", &self.node_id)
            .field("identity_fingerprint", &self.identity_fingerprint)
            .field("protection_level", &self.protection_level)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
impl InMemoryNodeKeySigner {
    /// 由 32 字节确定性私钥标量构造纯内存测试签名器。
    ///
    /// # Errors
    ///
    /// 种子非合法 P-256 标量时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn from_seed(
        seed: [u8; 32],
        protection_level: KeyProtectionLevel,
    ) -> Result<Self, ContractErrorCategory> {
        let secret =
            SecretKey::from_slice(&seed).map_err(|_| ContractErrorCategory::InvalidRequest)?;
        let spki_doc = secret
            .public_key()
            .to_public_key_der()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let spki_der = spki_doc.as_bytes().to_vec();
        let identity_fingerprint = compute_spki_fingerprint_hex(&spki_der);
        let node_id = format!("node_{}", &identity_fingerprint[..32]);
        Ok(Self {
            node_id,
            identity_fingerprint,
            spki_der,
            signing_key: SigningKey::from(secret),
            protection_level,
        })
    }
}

#[cfg(test)]
impl NodeKeySigner for InMemoryNodeKeySigner {
    fn node_id(&self) -> &str {
        &self.node_id
    }

    fn identity_fingerprint(&self) -> &str {
        &self.identity_fingerprint
    }

    fn spki_der(&self) -> &[u8] {
        &self.spki_der
    }

    fn protection_level(&self) -> KeyProtectionLevel {
        self.protection_level
    }

    fn sign_es256(&self, payload: &[u8]) -> Result<[u8; 64], ContractErrorCategory> {
        let digest = Sha256::digest(payload);
        let sig: Signature = self
            .signing_key
            .sign_prehash(&digest)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let mut out = [0_u8; 64];
        out.copy_from_slice(&sig.to_bytes());
        Ok(out)
    }
}

/// 计算 SPKI DER 公钥的 64 位小写十六进制 SHA-256 指纹。
#[must_use]
pub fn compute_spki_fingerprint_hex(spki_der: &[u8]) -> String {
    let digest = Sha256::digest(spki_der);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// 解码并校验标准 Base64 编码的 P-256 SPKI DER 公钥，返回规范 DER 字节流。
///
/// # Errors
///
/// 格式非法或非有效 P-256 SPKI DER 公钥时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn decode_and_canonicalize_p256_spki_b64(
    public_key_b64: &str,
) -> Result<Vec<u8>, ContractErrorCategory> {
    let trimmed = public_key_b64.trim();
    if trimmed.is_empty() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let public_key_der = STANDARD
        .decode(trimmed)
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    let vk = VerifyingKey::from_public_key_der(&public_key_der)
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    let canonical = vk
        .to_public_key_der()
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    Ok(canonical.as_bytes().to_vec())
}

/// 构造带域分离前缀与 `u32` 大端长度定界的信任账本签名规范化载荷（杜绝字段边界拼接歧义）。
#[must_use]
pub fn encode_trust_record_sign_payload(
    node_id: &str,
    device_id: &str,
    role: &str,
    public_key_b64: &str,
    auth_generation: u64,
    revoked: bool,
    push_target_id: Option<&str>,
) -> Vec<u8> {
    let push_len = push_target_id.map_or(0, str::len);
    let mut out = Vec::with_capacity(
        64 + node_id.len() + device_id.len() + role.len() + public_key_b64.len() + push_len,
    );
    out.extend_from_slice(b"auriga-trust-record-v1\0");
    push_len32_bytes(&mut out, node_id.as_bytes());
    push_len32_bytes(&mut out, device_id.as_bytes());
    push_len32_bytes(&mut out, role.as_bytes());
    push_len32_bytes(&mut out, public_key_b64.as_bytes());
    out.extend_from_slice(&auth_generation.to_be_bytes());
    out.push(u8::from(revoked));
    match push_target_id {
        None => out.extend_from_slice(&u32::MAX.to_be_bytes()),
        Some(target) => push_len32_bytes(&mut out, target.as_bytes()),
    }
    out
}

fn push_len32_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX - 1);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

/// 使用节点密钥签名器对一条信任账本记录生成标准 Base64 编码的 ES256 `record_signature`。
///
/// # Errors
///
/// 签名执行失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn sign_trust_record(
    signer: &dyn NodeKeySigner,
    device_id: &str,
    role: &str,
    public_key_b64: &str,
    auth_generation: u64,
    revoked: bool,
    push_target_id: Option<&str>,
) -> Result<String, ContractErrorCategory> {
    let payload = encode_trust_record_sign_payload(
        signer.node_id(),
        device_id,
        role,
        public_key_b64,
        auth_generation,
        revoked,
        push_target_id,
    );
    let sig = signer.sign_es256(&payload)?;
    Ok(STANDARD.encode(sig))
}

/// 使用当前节点 SPKI 公钥验签一条持久化信任账本记录。
#[must_use]
pub fn verify_trust_record_signature(
    node_id: &str,
    node_spki_der: &[u8],
    record: &PairedDeviceRecord,
) -> bool {
    let Some(sig_b64) = record.record_signature.as_deref() else {
        return false;
    };
    let Ok(sig_bytes) = STANDARD.decode(sig_b64.trim()) else {
        return false;
    };
    let Ok(sig) = Signature::from_slice(&sig_bytes) else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_public_key_der(node_spki_der) else {
        return false;
    };
    let payload = encode_trust_record_sign_payload(
        node_id,
        &record.device_id,
        &record.role,
        &record.public_key_b64,
        record.auth_generation,
        record.revoked,
        record.push_target_id.as_deref(),
    );
    let digest = Sha256::digest(&payload);
    vk.verify_prehash(&digest, &sig).is_ok()
}

/// 解码并校验标准 Base64 编码的 65 字节 SEC1 未压缩 P-256 HPKE 通知公钥（`0x04 || X || Y`）。
///
/// 强制拒绝 33 字节压缩公钥、非 `0x04` 前缀、无穷远点及非 P-256 曲线点。
///
/// # Errors
///
/// 公钥格式或曲线点非法时返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn decode_and_validate_p256_hpke_public_key_b64(
    hpke_public_key_b64: &str,
) -> Result<(Vec<u8>, String), ContractErrorCategory> {
    let trimmed = hpke_public_key_b64.trim();
    if trimmed.is_empty() {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    let raw = STANDARD
        .decode(trimmed)
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    if raw.len() != 65 || raw[0] != 0x04 {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    p256::PublicKey::from_sec1_bytes(&raw).map_err(|_| ContractErrorCategory::InvalidRequest)?;
    <DhP256HkdfSha256 as hpke::Kem>::PublicKey::from_bytes(&raw)
        .map_err(|_| ContractErrorCategory::InvalidRequest)?;
    let canonical_b64 = STANDARD.encode(&raw);
    Ok((raw, canonical_b64))
}

/// 生成独立于真实 `deviceId` 的随机不透明推送路由标识（`pt_<32 位小写十六进制>`，使用 OS CSPRNG）。
///
/// # Errors
///
/// 系统随机源不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn generate_random_push_target_id() -> Result<String, ContractErrorCategory> {
    let mut buf = [0_u8; 16];
    getrandom::fill(&mut buf).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut out = String::with_capacity(3 + 32);
    out.push_str("pt_");
    for byte in buf {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

/// 构造带域分离前缀与 `u32` 大端长度定界的 `push_targets` 签名规范化载荷。
#[must_use]
pub fn encode_push_target_record_sign_payload(
    node_id: &str,
    client_device_id: &str,
    notifier_device_id: &str,
    push_target_id: &str,
    hpke_public_key_b64: &str,
    auth_generation: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        64 + node_id.len()
            + client_device_id.len()
            + notifier_device_id.len()
            + push_target_id.len()
            + hpke_public_key_b64.len(),
    );
    out.extend_from_slice(b"auriga-push-target-record-v1\0");
    push_len32_bytes(&mut out, node_id.as_bytes());
    push_len32_bytes(&mut out, client_device_id.as_bytes());
    push_len32_bytes(&mut out, notifier_device_id.as_bytes());
    push_len32_bytes(&mut out, push_target_id.as_bytes());
    push_len32_bytes(&mut out, hpke_public_key_b64.as_bytes());
    out.extend_from_slice(&auth_generation.to_be_bytes());
    out
}

/// 使用节点密钥签名器对一条推送目标绑定记录生成标准 Base64 编码的 ES256 `record_signature`。
///
/// # Errors
///
/// 签名执行失败时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub fn sign_push_target_record(
    signer: &dyn NodeKeySigner,
    client_device_id: &str,
    notifier_device_id: &str,
    push_target_id: &str,
    hpke_public_key_b64: &str,
    auth_generation: u64,
) -> Result<String, ContractErrorCategory> {
    let payload = encode_push_target_record_sign_payload(
        signer.node_id(),
        client_device_id,
        notifier_device_id,
        push_target_id,
        hpke_public_key_b64,
        auth_generation,
    );
    let sig = signer.sign_es256(&payload)?;
    Ok(STANDARD.encode(sig))
}

/// 使用当前节点 SPKI 公钥验签一条持久化 `push_targets` 绑定记录。
#[must_use]
pub fn verify_push_target_record_signature(
    node_id: &str,
    node_spki_der: &[u8],
    record: &PushTargetRecord,
) -> bool {
    let Ok(sig_bytes) = STANDARD.decode(record.record_signature.trim()) else {
        return false;
    };
    let Ok(sig) = Signature::from_slice(&sig_bytes) else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_public_key_der(node_spki_der) else {
        return false;
    };
    let payload = encode_push_target_record_sign_payload(
        node_id,
        &record.client_device_id,
        &record.notifier_device_id,
        &record.push_target_id,
        &record.hpke_public_key_b64,
        record.auth_generation,
    );
    let digest = Sha256::digest(&payload);
    vk.verify_prehash(&digest, &sig).is_ok()
}

const MAX_DEVICE_JWS_BYTES: usize = 8192;
const MAX_CLOCK_SKEW_SECS: i64 = 60;
const MAX_ASSERTION_LIFETIME_SECS: i64 = 120;
const REPLAY_CACHE_CAPACITY: usize = 16_384;

struct DeviceJwsHeader {
    alg: String,
    typ: Option<String>,
}

struct DeviceJwsClaims {
    iss: String,
    aud: String,
    spki: String,
    iat: i64,
    exp: i64,
    jti: String,
    scope: String,
}

fn parse_jws_header(bytes: &[u8]) -> Option<DeviceJwsHeader> {
    let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let obj = val.as_object()?;
    let alg = obj.get("alg")?.as_str()?.to_owned();
    let typ = match obj.get("typ") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(v.as_str()?.to_owned()),
    };
    Some(DeviceJwsHeader { alg, typ })
}

fn parse_jws_claims(bytes: &[u8]) -> Option<DeviceJwsClaims> {
    let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let obj = val.as_object()?;
    Some(DeviceJwsClaims {
        iss: obj.get("iss")?.as_str()?.to_owned(),
        aud: obj.get("aud")?.as_str()?.to_owned(),
        spki: obj.get("spki")?.as_str()?.to_owned(),
        iat: obj.get("iat")?.as_i64()?,
        exp: obj.get("exp")?.as_i64()?,
        jti: obj.get("jti")?.as_str()?.to_owned(),
        scope: obj.get("scope")?.as_str()?.to_owned(),
    })
}

#[derive(Default)]
struct ReplayCache {
    capacity: usize,
    entries: HashMap<(String, String), i64>,
    order: VecDeque<(String, String, i64)>,
}

impl ReplayCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn purge_expired(&mut self, now_secs: i64) {
        while let Some((_, _, exp)) = self.order.front() {
            if *exp < now_secs {
                if let Some((dev, jti, _)) = self.order.pop_front()
                    && self
                        .entries
                        .get(&(dev.clone(), jti.clone()))
                        .is_some_and(|&stored_exp| stored_exp < now_secs)
                {
                    self.entries.remove(&(dev, jti));
                }
            } else {
                break;
            }
        }
    }

    fn check_and_insert(
        &mut self,
        device_id: &str,
        jti: &str,
        valid_until: i64,
        now_secs: i64,
    ) -> bool {
        self.purge_expired(now_secs);
        let key = (device_id.to_owned(), jti.to_owned());
        if self.entries.get(&key).is_some_and(|&exp| exp >= now_secs) {
            return false;
        }
        while self.entries.len() >= self.capacity.max(1) {
            if let Some((old_dev, old_jti, _)) = self.order.pop_front() {
                self.entries.remove(&(old_dev, old_jti));
            } else {
                break;
            }
        }
        self.entries.insert(key.clone(), valid_until);
        self.order.push_back((key.0, key.1, valid_until));
        true
    }
}

/// 基于 P-256 ES256 紧凑型 JWS 与有界 `(deviceId, jti)` 滑窗防重放的远程设备断言核验器（1A 方案）。
pub struct P256DeviceSignatureVerifier {
    expected_node_id: String,
    expected_spki_hex: String,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    replay_cache: Mutex<ReplayCache>,
}

impl fmt::Debug for P256DeviceSignatureVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("P256DeviceSignatureVerifier")
            .field("expected_node_id", &self.expected_node_id)
            .field("expected_spki_hex", &self.expected_spki_hex)
            .finish_non_exhaustive()
    }
}

impl P256DeviceSignatureVerifier {
    /// 创建绑定目标权威 `nodeId` 与预期 SPKI 64 位小写十六进制指纹的 ES256 JWS 核验器。
    #[must_use]
    pub fn new(expected_node_id: impl Into<String>, expected_spki_hex: impl Into<String>) -> Self {
        Self {
            expected_node_id: expected_node_id.into(),
            expected_spki_hex: expected_spki_hex.into().to_ascii_lowercase(),
            clock: Arc::new(current_unix_secs),
            replay_cache: Mutex::new(ReplayCache::new(REPLAY_CACHE_CAPACITY)),
        }
    }

    /// 注入自定义系统时钟源（主要用于时间窗边界与过期淘汰测试）。
    #[must_use]
    #[cfg(test)]
    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_replay_capacity(self, capacity: usize) -> Self {
        if let Ok(mut guard) = self.replay_cache.lock() {
            guard.capacity = capacity.max(1);
        }
        self
    }

    /// 返回防重放滑窗硬容量上限。
    #[must_use]
    #[cfg(test)]
    pub const fn default_replay_cache_capacity() -> usize {
        REPLAY_CACHE_CAPACITY
    }

    /// 返回防重放滑窗当前在位条目数（供容量与驱逐测试校验）。
    #[must_use]
    #[cfg(test)]
    pub fn replay_cache_len(&self) -> usize {
        self.replay_cache
            .lock()
            .map_or(0, |guard| guard.entries.len())
    }
}

impl DeviceSignatureVerifier for P256DeviceSignatureVerifier {
    fn verify(&self, public_key: &[u8], assertion: &DeviceAssertion) -> bool {
        self.verify_with_context(public_key, assertion, None, None)
    }

    fn verify_with_context(
        &self,
        public_key: &[u8],
        assertion: &DeviceAssertion,
        expected_spki_hex: Option<&str>,
        expected_scope: Option<&str>,
    ) -> bool {
        if assertion.device_id.trim().is_empty()
            || assertion.compact_jws.len() > MAX_DEVICE_JWS_BYTES
        {
            return false;
        }
        let mut parts = assertion.compact_jws.split('.');
        let (Some(header_b64), Some(payload_b64), Some(sig_b64), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        if header_b64.is_empty() || payload_b64.is_empty() || sig_b64.is_empty() {
            return false;
        }

        let Ok(header_bytes) = URL_SAFE_NO_PAD.decode(header_b64) else {
            return false;
        };
        let Some(header) = parse_jws_header(&header_bytes) else {
            return false;
        };
        if header.alg != "ES256" {
            return false;
        }
        if let Some(typ) = header.typ.as_deref()
            && typ != "auriga-device+jwt"
        {
            return false;
        }

        let Ok(payload_bytes) = URL_SAFE_NO_PAD.decode(payload_b64) else {
            return false;
        };
        let Some(claims) = parse_jws_claims(&payload_bytes) else {
            return false;
        };

        let target_spki = expected_spki_hex
            .map_or_else(|| self.expected_spki_hex.clone(), str::to_ascii_lowercase);
        if claims.iss != assertion.device_id
            || claims.aud != self.expected_node_id
            || claims.spki != target_spki
        {
            return false;
        }
        let scope_ok = match expected_scope {
            Some(required) => claims.scope == required,
            None => claims.scope == "ws" || claims.scope == "blob",
        };
        if !scope_ok {
            return false;
        }
        if !(16..=64).contains(&claims.jti.len())
            || !claims.jti.bytes().all(|b| b.is_ascii_graphic())
        {
            return false;
        }

        // 防整数溢出时间窗检查：exp > iat, exp - iat <= 120, now ∈ [iat - 60, exp + 60]。
        if claims.exp <= claims.iat {
            return false;
        }
        let Some(lifetime) = claims.exp.checked_sub(claims.iat) else {
            return false;
        };
        if lifetime > MAX_ASSERTION_LIFETIME_SECS {
            return false;
        }
        let Some(valid_from) = claims.iat.checked_sub(MAX_CLOCK_SKEW_SECS) else {
            return false;
        };
        let Some(valid_until) = claims.exp.checked_add(MAX_CLOCK_SKEW_SECS) else {
            return false;
        };
        let now_secs = (self.clock)();
        if now_secs < valid_from || now_secs > valid_until {
            return false;
        }

        let Ok(sig_bytes) = URL_SAFE_NO_PAD.decode(sig_b64) else {
            return false;
        };
        if sig_bytes.len() != 64 {
            return false;
        }
        let Ok(sig) = Signature::from_slice(&sig_bytes) else {
            return false;
        };
        let Ok(vk) = VerifyingKey::from_public_key_der(public_key) else {
            return false;
        };

        let signing_input_len = header_b64.len() + 1 + payload_b64.len();
        let signing_input = &assertion.compact_jws.as_bytes()[..signing_input_len];
        let digest = Sha256::digest(signing_input);
        if vk.verify_prehash(&digest, &sig).is_err() {
            return false;
        }

        // 仅在全部字段检查（含 scope 与活跃 SPKI）及 ES256 验签通过后，才写入防重放滑窗表。
        let Ok(mut cache) = self.replay_cache.lock() else {
            return false;
        };
        cache.check_and_insert(&assertion.device_id, &claims.jti, valid_until, now_secs)
    }
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// 信任账本启动加载时检出的脱敏篡改摘要（绝不含公钥或签名原文）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TamperedTrustRecordNotice {
    /// 设备标识脱敏 SHA-256 前缀哈希。
    pub device_id_hash: String,
    /// 拒绝原因分类说明。
    pub reason: &'static str,
}

/// 信任账本启动逐条验签加载结果报告。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TrustLoadReport {
    /// 成功验签并载入运行期可信表（含有效已撤销记录）的条目数。
    pub loaded_count: usize,
    /// 被拒载作废的篡改/损坏记录脱敏告警列表。
    pub tampered_notices: Vec<TamperedTrustRecordNotice>,
}

fn derive_notifier_scope_id(device_id: &str) -> u64 {
    let digest = Sha256::digest(device_id.as_bytes());
    let mut bytes = [0_u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    let val = u64::from_be_bytes(bytes);
    if val == 0 { 1 } else { val }
}

fn short_device_id_hash(device_id: &str) -> String {
    let digest = Sha256::digest(device_id.as_bytes());
    let mut out = String::with_capacity(16);
    for b in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn parse_device_kind_from_record(record: &PairedDeviceRecord) -> Option<PairedDeviceKind> {
    match record.role.as_str() {
        "client" => Some(PairedDeviceKind::Client),
        "notifier" => Some(PairedDeviceKind::Notifier {
            notifier_scope_id: derive_notifier_scope_id(&record.device_id),
        }),
        _ => None,
    }
}

#[derive(Debug)]
struct DeviceEntry {
    kind: PairedDeviceKind,
    public_key: Box<[u8]>,
    auth_generation: u64,
    revoked: bool,
}

#[derive(Clone, Debug)]
struct StoredPushTarget {
    client_device_id: Box<str>,
    notifier_device_id: Box<str>,
    notifier_scope_id: u64,
    push_target_id: Box<str>,
    hpke_public_key_sec1: Box<[u8]>,
    auth_generation: u64,
}

/// 经信任账本核验且严格隔离至对应 `RemoteNotifier` 作用域的推送目标快照。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedPushTarget {
    /// 宿主签发的随机不透明推送路由标识（`pt_<32 位十六进制>`）。
    pub push_target_id: String,
    /// 所属委托中继设备标识。
    pub notifier_device_id: String,
    /// 65 字节未压缩 P-256 HPKE 通知公钥（`0x04 || X || Y`）。
    pub hpke_public_key_sec1: Vec<u8>,
}

/// 推送绑定表启动逐条验签加载结果报告。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PushTargetLoadReport {
    /// 成功验签且所属客户端/中继均有效的推送绑定条目数。
    pub loaded_count: usize,
    /// 被拒载作废的篡改或孤立无效绑定脱敏告警列表。
    pub tampered_notices: Vec<TamperedTrustRecordNotice>,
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
/// 信任账本由 `control.db` 签名事务持久化，运行期持有已验签设备账本与隔离推送目标映射。
pub struct TrustGate {
    host_boot_id: u64,
    owner: OsUserId,
    trusted_desktop_executables: Vec<PathBuf>,
    verifier: Box<dyn DeviceSignatureVerifier>,
    devices: RwLock<HashMap<Box<str>, DeviceEntry>>,
    push_targets: RwLock<HashMap<Box<str>, StoredPushTarget>>,
    tampered_devices: RwLock<HashSet<Box<str>>>,
    tampered_count: AtomicU32,
    tampered_push_target_count: AtomicU32,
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
            push_targets: RwLock::new(HashMap::new()),
            tampered_devices: RwLock::new(HashSet::new()),
            tampered_count: AtomicU32::new(0),
            tampered_push_target_count: AtomicU32::new(0),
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
    #[cfg(any(test, feature = "test-support"))]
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
    #[cfg(any(test, feature = "test-support"))]
    pub fn admit_remote(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        self.admit_remote_internal(hello, assertion, None, None)
    }

    /// 按运行期活跃 TLS SPKI 指纹与接入作用域（如 `"ws"`）受理远程连接。
    ///
    /// # Errors
    ///
    /// - 协议主版本不兼容时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 设备未配对、已撤销、作用域/SPKI 不匹配、签名无效或自报形态不符时返回 [`ContractErrorCategory::Unauthorized`]；
    /// - 信任账本不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn admit_remote_with_context(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
        active_tls_spki_hex: &str,
        expected_scope: &str,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        self.admit_remote_internal(
            hello,
            assertion,
            Some(active_tls_spki_hex),
            Some(expected_scope),
        )
    }

    /// 核验远程设备对 `/api/access/v1/blobs` 旁路端点的 `scope == "blob"` JWS 访问断言。
    ///
    /// 注意：已配对的 `RemoteNotifier` 若持合法 `blob` 断言仍能通过签名验证，但其返回的
    /// [`ConnectionGrant`] 不含 `read_token()` / `write_token()`，由调用方据此映射 HTTP `403`。
    ///
    /// # Errors
    ///
    /// - 设备未配对、已撤销、作用域不为 `"blob"`、SPKI 不匹配或签名无效时返回 [`ContractErrorCategory::Unauthorized`]；
    /// - 信任账本不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn authorize_remote_blob_access(
        &self,
        assertion: &DeviceAssertion,
        active_tls_spki_hex: &str,
    ) -> Result<ConnectionGrant, ContractErrorCategory> {
        let snapshot = self
            .devices
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .get(assertion.device_id.as_str())
            .filter(|entry| !entry.revoked)
            .map(|entry| (entry.kind, entry.public_key.clone(), entry.auth_generation));
        let (kind, public_key, auth_generation) =
            snapshot.ok_or(ContractErrorCategory::Unauthorized)?;
        if !self.verifier.verify_with_context(
            &public_key,
            assertion,
            Some(active_tls_spki_hex),
            Some("blob"),
        ) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        Ok(Self::mint_remote_grant(
            assertion.device_id.as_str().into(),
            kind,
            auth_generation,
        ))
    }

    fn admit_remote_internal(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
        expected_spki_hex: Option<&str>,
        expected_scope: Option<&str>,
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
        if !self.verifier.verify_with_context(
            &public_key,
            assertion,
            expected_spki_hex,
            expected_scope,
        ) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(expected_kind) = kind.role().expected_client_kind() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        if hello.client_kind != expected_kind {
            return Err(ContractErrorCategory::Unauthorized);
        }
        Ok(Self::mint_remote_grant(
            assertion.device_id.as_str().into(),
            kind,
            auth_generation,
        ))
    }

    fn mint_remote_grant(
        device_id: Box<str>,
        kind: PairedDeviceKind,
        auth_generation: u64,
    ) -> ConnectionGrant {
        match kind {
            PairedDeviceKind::Client => ConnectionGrant::remote_client(
                device_id,
                ClientReadToken::mint(auth_generation),
                SessionWriteToken::mint(auth_generation),
            ),
            PairedDeviceKind::Notifier { notifier_scope_id } => ConnectionGrant::remote_notifier(
                device_id,
                NotifierWatchToken::mint(notifier_scope_id, auth_generation),
            ),
        }
    }

    /// 本机管理端（桌面工作台或 `auri` CLI）批准设备配对（重复配对同一设备会推进认证代际，使旧连接授权失效）。
    ///
    /// # Errors
    ///
    /// - 设备标识或公钥为空时返回 [`ContractErrorCategory::InvalidRequest`]；
    /// - 信任账本不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[cfg(any(test, feature = "test-support"))]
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
        let is_notifier = matches!(device.kind, PairedDeviceKind::Notifier { .. });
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
        if let Ok(mut targets) = self.push_targets.write() {
            if is_notifier {
                targets.remove(device_id_for_event.as_str());
            } else {
                targets.retain(|cid, pt| {
                    cid.as_ref() != device_id_for_event
                        && pt.notifier_device_id.as_ref() != device_id_for_event
                });
            }
        }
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
    #[cfg(any(test, feature = "test-support"))]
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
        if invalidated_gen.is_some()
            && let Ok(mut targets) = self.push_targets.write()
        {
            targets.retain(|cid, pt| {
                cid.as_ref() != device_id && pt.notifier_device_id.as_ref() != device_id
            });
        }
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

    /// 从同一份已验证账本快照派生请求主体，禁止重配后混用旧结果。
    pub(crate) fn receipt_subject(&self, grant: &ConnectionGrant) -> Option<String> {
        let Some(id) = grant.device_id() else {
            return Some(String::new());
        };
        let devices = self.devices.read().ok()?;
        let entry = devices.get(id)?;
        if entry.revoked
            || entry.auth_generation != grant.auth_generation()
            || Some(entry.kind.role()) != grant.remote_role()
        {
            return None;
        }
        Some(format!("{:x}", Sha256::digest(&entry.public_key)))
    }

    /// 处理每个请求前复核连接授权仍然有效（设备撤销或重新配对后，既有远程连接立即失效）。
    ///
    /// 信任账本不可用时按失败关闭处理，返回 `false`。
    #[must_use]
    pub fn is_grant_current(&self, grant: &ConnectionGrant) -> bool {
        self.check_grant_invalidation(grant).is_none()
    }

    /// 返回启动加载信任账本与推送绑定表时检出且尚未修复的篡改/孤儿记录总计数。
    #[must_use]
    pub fn tampered_record_count(&self) -> u32 {
        self.tampered_count
            .load(Ordering::Acquire)
            .saturating_add(self.tampered_push_target_count.load(Ordering::Acquire))
    }

    /// 列出当前内存中已验证（含已撤销）的设备摘要列表（按 `device_id` 升序，含脱敏推送绑定状态）。
    ///
    /// # Errors
    ///
    /// 内存读锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn list_device_summaries(&self) -> Result<Vec<PairedDeviceSummary>, ContractErrorCategory> {
        let devices = self
            .devices
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let targets = self
            .push_targets
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let mut list: Vec<PairedDeviceSummary> = devices
            .iter()
            .map(|(device_id, entry)| {
                let role = entry.kind.role();
                let (push_target_configured, push_binding_notifier_id, bound_push_target_count) =
                    match role {
                        RemotePeerRole::Client => {
                            if let Some(binding) = targets.get(device_id.as_ref()) {
                                (
                                    Some(true),
                                    Some(binding.notifier_device_id.as_ref().to_owned()),
                                    None,
                                )
                            } else {
                                (Some(false), None, None)
                            }
                        }
                        RemotePeerRole::Notifier => {
                            let cnt = targets
                                .values()
                                .filter(|pt| pt.notifier_device_id.as_ref() == device_id.as_ref())
                                .count();
                            (None, None, Some(u32::try_from(cnt).unwrap_or(u32::MAX)))
                        }
                        RemotePeerRole::Unknown => (None, None, None),
                    };
                PairedDeviceSummary {
                    device_id: device_id.as_ref().to_owned(),
                    role,
                    revoked: entry.revoked,
                    auth_generation: entry.auth_generation,
                    public_key_fingerprint: Some(compute_spki_fingerprint_hex(&entry.public_key)),
                    push_target_configured,
                    push_binding_notifier_id,
                    bound_push_target_count,
                }
            })
            .collect();
        list.sort_by(|a, b| a.device_id.cmp(&b.device_id));
        Ok(list)
    }

    /// 校验目标设备是否处于已配对、未撤销且角色为 `Notifier` 的活跃状态。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn is_active_notifier_device(&self, notifier_device_id: &str) -> bool {
        let Ok(devices) = self.devices.read() else {
            return false;
        };
        devices
            .get(notifier_device_id)
            .is_some_and(|entry| !entry.revoked && entry.kind.role() == RemotePeerRole::Notifier)
    }

    /// 逐条验签启动加载的 `push_targets` 持久化记录并核对关联客户端与中继仍有效。
    ///
    /// 任何签名缺失/失败、公钥非法、代际不一致或所属设备缺失/角色不符/已撤销的孤儿记录均拒绝加载，
    /// 并计入 `tampered_push_target_count` 供状态与诊断告警。
    ///
    /// # Errors
    ///
    /// 内部锁损坏时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn load_verified_push_targets(
        &self,
        node_id: &str,
        node_spki_der: &[u8],
        records: &[PushTargetRecord],
    ) -> Result<PushTargetLoadReport, ContractErrorCategory> {
        let devices = self
            .devices
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let mut verified_map: HashMap<Box<str>, StoredPushTarget> = HashMap::new();
        let mut seen_push_target_ids: HashSet<String> = HashSet::new();
        let mut notices = Vec::new();

        for record in records {
            match Self::validate_loaded_push_target_record(
                node_id,
                node_spki_der,
                record,
                &devices,
                &mut seen_push_target_ids,
            ) {
                Ok(target) => {
                    verified_map.insert(record.client_device_id.clone().into_boxed_str(), target);
                }
                Err(notice) => notices.push(notice),
            }
        }
        drop(devices);

        let loaded_count = verified_map.len();
        let tampered_total = u32::try_from(notices.len()).unwrap_or(u32::MAX);
        {
            let mut targets_guard = self
                .push_targets
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            *targets_guard = verified_map;
        }
        self.tampered_push_target_count
            .store(tampered_total, Ordering::Release);

        Ok(PushTargetLoadReport {
            loaded_count,
            tampered_notices: notices,
        })
    }

    fn validate_loaded_push_target_record(
        node_id: &str,
        node_spki_der: &[u8],
        record: &PushTargetRecord,
        devices: &HashMap<Box<str>, DeviceEntry>,
        seen_push_target_ids: &mut HashSet<String>,
    ) -> Result<StoredPushTarget, TamperedTrustRecordNotice> {
        let make_notice = |reason: &'static str| TamperedTrustRecordNotice {
            device_id_hash: short_device_id_hash(&record.client_device_id),
            reason,
        };
        if record.client_device_id.trim().is_empty()
            || record.notifier_device_id.trim().is_empty()
            || record.push_target_id.trim().is_empty()
        {
            return Err(make_notice("invalid_push_target_fields"));
        }
        if !verify_push_target_record_signature(node_id, node_spki_der, record) {
            return Err(make_notice("push_target_signature_failed"));
        }
        let Ok((hpke_bytes, _)) =
            decode_and_validate_p256_hpke_public_key_b64(&record.hpke_public_key_b64)
        else {
            return Err(make_notice("invalid_hpke_public_key"));
        };
        let Some(client_entry) = devices.get(record.client_device_id.as_str()) else {
            return Err(make_notice("orphan_push_target_missing_client"));
        };
        if client_entry.revoked
            || client_entry.kind.role() != RemotePeerRole::Client
            || client_entry.auth_generation != record.auth_generation
        {
            return Err(make_notice("orphan_or_stale_push_target_client"));
        }
        let Some(notifier_entry) = devices.get(record.notifier_device_id.as_str()) else {
            return Err(make_notice("orphan_push_target_missing_notifier"));
        };
        let PairedDeviceKind::Notifier { notifier_scope_id } = notifier_entry.kind else {
            return Err(make_notice("orphan_push_target_non_notifier"));
        };
        if notifier_entry.revoked {
            return Err(make_notice("orphan_push_target_revoked_notifier"));
        }
        if !seen_push_target_ids.insert(record.push_target_id.clone()) {
            return Err(make_notice("duplicate_push_target_id"));
        }
        Ok(StoredPushTarget {
            client_device_id: record.client_device_id.clone().into_boxed_str(),
            notifier_device_id: record.notifier_device_id.clone().into_boxed_str(),
            notifier_scope_id,
            push_target_id: record.push_target_id.clone().into_boxed_str(),
            hpke_public_key_sec1: hpke_bytes.into_boxed_slice(),
            auth_generation: record.auth_generation,
        })
    }

    /// 将已落库的推送目标绑定写入内存表（仅限合法 `RemoteClient` 绑定后同步内存态）。
    ///
    /// # Errors
    ///
    /// 客户端或中继已失效、公钥非法或锁不可用时返回对应 [`ContractErrorCategory`]。
    pub fn apply_persisted_push_target(
        &self,
        grant: &ConnectionGrant,
        record: &PushTargetRecord,
    ) -> Result<(), ContractErrorCategory> {
        if grant.access_scope() != AccessScope::RemoteClient
            || grant.device_id() != Some(record.client_device_id.as_str())
        {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let (hpke_bytes, _) =
            decode_and_validate_p256_hpke_public_key_b64(&record.hpke_public_key_b64)?;
        let devices = self
            .devices
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let Some(client_entry) = devices.get(record.client_device_id.as_str()) else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        if client_entry.revoked
            || client_entry.kind.role() != RemotePeerRole::Client
            || client_entry.auth_generation != record.auth_generation
        {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(notifier_entry) = devices.get(record.notifier_device_id.as_str()) else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let PairedDeviceKind::Notifier { notifier_scope_id } = notifier_entry.kind else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        if notifier_entry.revoked {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        drop(devices);

        let mut targets = self
            .push_targets
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        targets.insert(
            record.client_device_id.clone().into_boxed_str(),
            StoredPushTarget {
                client_device_id: record.client_device_id.clone().into_boxed_str(),
                notifier_device_id: record.notifier_device_id.clone().into_boxed_str(),
                notifier_scope_id,
                push_target_id: record.push_target_id.clone().into_boxed_str(),
                hpke_public_key_sec1: hpke_bytes.into_boxed_slice(),
                auth_generation: record.auth_generation,
            },
        );
        Ok(())
    }

    /// 从内存推送绑定表中移除指定 `RemoteClient` 的绑定记录。
    ///
    /// # Errors
    ///
    /// 锁不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn remove_push_target_for_client(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<Option<String>, ContractErrorCategory> {
        if grant.access_scope() != AccessScope::RemoteClient {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let Some(client_id) = grant.device_id() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        let mut targets = self
            .push_targets
            .write()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        Ok(targets
            .remove(client_id)
            .map(|removed| removed.push_target_id.as_ref().to_owned()))
    }

    /// 严格按 [`NotifierWatchToken`] 绑定的 `notifier_scope_id` 列出该中继有权观测的推送目标（编译期隔离）。
    ///
    /// # Errors
    ///
    /// 内存锁不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn list_push_targets_for_notifier(
        &self,
        notifier: &NotifierWatchToken,
    ) -> Result<Vec<VerifiedPushTarget>, ContractErrorCategory> {
        let devices = self
            .devices
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let targets = self
            .push_targets
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let scope_id = notifier.notifier_scope_id();
        let mut out: Vec<VerifiedPushTarget> = targets
            .values()
            .filter(|pt| pt.notifier_scope_id == scope_id)
            .filter(|pt| {
                devices.get(pt.client_device_id.as_ref()).is_some_and(|c| {
                    !c.revoked
                        && c.kind.role() == RemotePeerRole::Client
                        && c.auth_generation == pt.auth_generation
                }) && devices
                    .get(pt.notifier_device_id.as_ref())
                    .is_some_and(|n| {
                        !n.revoked
                            && matches!(
                                n.kind,
                                PairedDeviceKind::Notifier {
                                    notifier_scope_id: ns
                                } if ns == scope_id && n.auth_generation == notifier.auth_generation()
                            )
                    })
            })
            .map(|pt| VerifiedPushTarget {
                push_target_id: pt.push_target_id.as_ref().to_owned(),
                notifier_device_id: pt.notifier_device_id.as_ref().to_owned(),
                hpke_public_key_sec1: pt.hpke_public_key_sec1.as_ref().to_vec(),
            })
            .collect();
        out.sort_by(|a, b| a.push_target_id.cmp(&b.push_target_id));
        Ok(out)
    }

    /// 按 [`NotifierWatchToken`] 与指定 `push_target_id` 精确查找单一受管目标（用于新绑定定向唤醒）。
    ///
    /// # Errors
    ///
    /// 内存锁不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    #[cfg(any(test, feature = "test-support"))]
    pub fn find_push_target_for_notifier(
        &self,
        notifier: &NotifierWatchToken,
        push_target_id: &str,
    ) -> Result<Option<VerifiedPushTarget>, ContractErrorCategory> {
        let targets = self.list_push_targets_for_notifier(notifier)?;
        Ok(targets
            .into_iter()
            .find(|target| target.push_target_id == push_target_id))
    }

    /// 启动加载并逐条验签持久化信任账本记录；任何签名缺失、格式非法或验签失败记录一律作废并累加告警计数。
    ///
    /// # Errors
    ///
    /// 内部锁损坏时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn load_verified_records(
        &self,
        node_id: &str,
        node_spki_der: &[u8],
        records: &[PairedDeviceRecord],
    ) -> Result<TrustLoadReport, ContractErrorCategory> {
        let mut verified_map = HashMap::new();
        let mut tampered_set = HashSet::new();
        let mut notices = Vec::new();

        for record in records {
            if record.device_id.trim().is_empty() {
                notices.push(TamperedTrustRecordNotice {
                    device_id_hash: "empty".to_owned(),
                    reason: "invalid_device_id",
                });
                continue;
            }
            let Some(kind) = parse_device_kind_from_record(record) else {
                tampered_set.insert(record.device_id.clone().into_boxed_str());
                notices.push(TamperedTrustRecordNotice {
                    device_id_hash: short_device_id_hash(&record.device_id),
                    reason: "invalid_role",
                });
                continue;
            };
            if record.auth_generation == 0 {
                tampered_set.insert(record.device_id.clone().into_boxed_str());
                notices.push(TamperedTrustRecordNotice {
                    device_id_hash: short_device_id_hash(&record.device_id),
                    reason: "invalid_auth_generation",
                });
                continue;
            }
            let Ok(spki_der) = decode_and_canonicalize_p256_spki_b64(&record.public_key_b64) else {
                tampered_set.insert(record.device_id.clone().into_boxed_str());
                notices.push(TamperedTrustRecordNotice {
                    device_id_hash: short_device_id_hash(&record.device_id),
                    reason: "invalid_public_key",
                });
                continue;
            };
            if !verify_trust_record_signature(node_id, node_spki_der, record) {
                tampered_set.insert(record.device_id.clone().into_boxed_str());
                notices.push(TamperedTrustRecordNotice {
                    device_id_hash: short_device_id_hash(&record.device_id),
                    reason: "signature_verification_failed",
                });
                continue;
            }
            verified_map.insert(
                record.device_id.clone().into_boxed_str(),
                DeviceEntry {
                    kind,
                    public_key: spki_der.into_boxed_slice(),
                    auth_generation: record.auth_generation,
                    revoked: record.revoked,
                },
            );
        }

        let loaded_count = verified_map.len();
        let tampered_total = u32::try_from(notices.len()).unwrap_or(u32::MAX);
        {
            let mut devices_guard = self
                .devices
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            *devices_guard = verified_map;
        }
        {
            let mut tampered_guard = self
                .tampered_devices
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            *tampered_guard = tampered_set;
        }
        self.tampered_count.store(tampered_total, Ordering::Release);

        Ok(TrustLoadReport {
            loaded_count,
            tampered_notices: notices,
        })
    }

    /// 在持 [`LocalAdminToken`] 且落盘成功后原子应用一条持久化设备记录至内存账本（带单调高水位守卫），
    /// 并在重配对或撤销时广播 [`AuthInvalidationEvent`]。
    ///
    /// # Errors
    ///
    /// 角色/公钥非法、代际非严格递增（防乱序回退覆写）或内部锁不可用时返回对应 [`ContractErrorCategory`]。
    pub fn apply_persisted_device_record(
        &self,
        _admin: &LocalAdminToken,
        record: &PairedDeviceRecord,
    ) -> Result<PairedDeviceSummary, ContractErrorCategory> {
        if record.device_id.trim().is_empty() || record.auth_generation == 0 {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let kind =
            parse_device_kind_from_record(record).ok_or(ContractErrorCategory::InvalidRequest)?;
        let spki_der = decode_and_canonicalize_p256_spki_b64(&record.public_key_b64)?;
        let fp = compute_spki_fingerprint_hex(&spki_der);

        let had_previous = {
            let mut devices = self
                .devices
                .write()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            let prev = devices.get(record.device_id.as_str());
            if let Some(existing) = prev
                && record.auth_generation <= existing.auth_generation
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let had_prev = prev.is_some();
            devices.insert(
                record.device_id.clone().into_boxed_str(),
                DeviceEntry {
                    kind,
                    public_key: spki_der.into_boxed_slice(),
                    auth_generation: record.auth_generation,
                    revoked: record.revoked,
                },
            );
            had_prev
        };

        if let Ok(mut tampered_guard) = self.tampered_devices.write()
            && tampered_guard.remove(record.device_id.as_str())
        {
            let new_count = u32::try_from(tampered_guard.len()).unwrap_or(u32::MAX);
            self.tampered_count.store(new_count, Ordering::Release);
        }

        if let Ok(mut targets) = self.push_targets.write() {
            if record.revoked || kind.role() != RemotePeerRole::Notifier {
                targets.retain(|cid, pt| {
                    cid.as_ref() != record.device_id
                        && pt.notifier_device_id.as_ref() != record.device_id
                });
            } else {
                targets.remove(record.device_id.as_str());
            }
        }

        if record.revoked {
            let _ = self.invalidation_tx.send(AuthInvalidationEvent {
                device_id: record.device_id.clone(),
                min_valid_generation: record.auth_generation.saturating_add(1),
                reason: DisconnectReason::DeviceRevoked,
            });
        } else if had_previous {
            let _ = self.invalidation_tx.send(AuthInvalidationEvent {
                device_id: record.device_id.clone(),
                min_valid_generation: record.auth_generation,
                reason: DisconnectReason::RepairingInvalidated,
            });
        }

        let (push_target_configured, push_binding_notifier_id, bound_push_target_count) =
            match kind.role() {
                RemotePeerRole::Client => (Some(false), None, None),
                RemotePeerRole::Notifier => {
                    let cnt = self.push_targets.read().map_or(0, |targets| {
                        targets
                            .values()
                            .filter(|pt| pt.notifier_device_id.as_ref() == record.device_id)
                            .count()
                    });
                    (None, None, Some(u32::try_from(cnt).unwrap_or(u32::MAX)))
                }
                RemotePeerRole::Unknown => (None, None, None),
            };

        Ok(PairedDeviceSummary {
            device_id: record.device_id.clone(),
            role: kind.role(),
            revoked: record.revoked,
            auth_generation: record.auth_generation,
            public_key_fingerprint: Some(fp),
            push_target_configured,
            push_binding_notifier_id,
            bound_push_target_count,
        })
    }
}

/// 控制面内部单元测试专用的读写令牌核验入口（不进入非测试构建）。
#[cfg(test)]
#[must_use]
pub(crate) fn mint_verified_tokens_for_test(
    auth_generation: u64,
) -> (ClientReadToken, SessionWriteToken) {
    (
        ClientReadToken::mint(auth_generation),
        SessionWriteToken::mint(auth_generation),
    )
}

/// 并发活跃短期配对窗口最大数量。
pub const MAX_ACTIVE_PAIRING_WINDOWS: usize = 4;
/// 内存有界待审配对请求队列硬上限（仅计入未过期 `Pending` 条目）。
pub const MAX_PENDING_PAIRING_REQUESTS: usize = 8;
/// 独立已裁决轮询缓存容量上限（防止已审批/已拒绝记录挤占 `Pending` 槽位）。
pub const MAX_DECIDED_PAIRING_POLL_CACHE: usize = 64;
/// 已裁决结果在轮询缓存中的保留时长（5 分钟）。
pub const DECIDED_PAIRING_POLL_TTL_MS: i64 = 300_000;
/// 短期配对提交滑窗限流时间窗（60 秒）。
pub const PAIRING_RATE_LIMIT_WINDOW_MS: i64 = 60_000;
/// 短期配对提交单窗口最大尝试次数（含错误令牌尝试）。
pub const PAIRING_RATE_LIMIT_MAX_ATTEMPTS: usize = 16;
/// 短期配对窗口允许的最大有效期（600 秒）。
pub const MAX_PAIRING_TTL_SECONDS: u32 = 600;
/// 短期配对窗口默认有效期（300 秒）。
pub const DEFAULT_PAIRING_TTL_SECONDS: u32 = 300;
/// 短期配对窗口默认最小有效期（30 秒）。
pub const DEFAULT_MIN_PAIRING_TTL_SECONDS: u32 = 30;
/// 单个 `Pending` 待审请求在队列中的最长保留时间（10 分钟）。
const PENDING_REQUEST_TTL_MS: i64 = 600_000;

/// 常量时间字节序列相等比较，防止配对令牌/轮询令牌时序侧信道泄露。
#[must_use]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for idx in 0..max_len {
        let lhs = a.get(idx).copied().unwrap_or(0);
        let rhs = b.get(idx).copied().unwrap_or(0);
        diff |= usize::from(lhs ^ rhs);
    }
    diff == 0
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_i64, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn generate_random_url_token(byte_len: usize) -> Result<String, ContractErrorCategory> {
    let mut buf = vec![0_u8; byte_len];
    getrandom::fill(&mut buf).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

fn generate_random_request_id() -> Result<String, ContractErrorCategory> {
    let mut buf = [0_u8; 16];
    getrandom::fill(&mut buf).map_err(|_| ContractErrorCategory::InternalUnavailable)?;
    let mut out = String::with_capacity(5 + 32);
    out.push_str("preq_");
    for byte in buf {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Ok(out)
}

#[derive(Clone)]
struct PairingWindowEntry {
    pairing_token: String,
    expires_at_ms: i64,
}

/// 待本机管理员审批的 2A 配对请求记录。
#[derive(Clone, Eq, PartialEq)]
pub struct PendingPairingRecord {
    /// 请求唯一标识。
    pub request_id: String,
    /// 申请设备标识。
    pub device_id: String,
    /// 申请授予的远程角色。
    pub role: RemotePeerRole,
    /// 规范化标准 Base64 P-256 SPKI DER 公钥。
    pub public_key_b64: String,
    /// 64 位小写十六进制 SPKI SHA-256 指纹。
    pub public_key_fingerprint: String,
    /// 创建时间（Unix 毫秒）。
    pub created_at_ms: i64,
    /// 过期时间（Unix 毫秒）。
    pub expires_at_ms: i64,
    poll_token: String,
}

impl fmt::Debug for PendingPairingRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingPairingRecord")
            .field("request_id", &self.request_id)
            .field("device_id", &self.device_id)
            .field("role", &self.role)
            .field("public_key_fingerprint", &self.public_key_fingerprint)
            .field("poll_token", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
struct DecidedPairingEntry {
    request_id: String,
    device_id: String,
    role: RemotePeerRole,
    status: PairingRequestStatusWire,
    expires_at_ms: i64,
    cache_until_ms: i64,
    poll_token: String,
}

/// 远程在线提交 2A 配对请求的成功返回结果（仅回传给提交端用于后续轮询）。
#[derive(Clone, Eq, PartialEq)]
pub struct PairingSubmitOutcome {
    /// 分配的待审请求标识。
    pub request_id: String,
    /// 仅限该提交端持有的状态轮询令牌。
    pub poll_token: String,
    /// 当前状态（`Pending`）。
    pub status: PairingRequestStatusWire,
    /// 待审记录过期时间（Unix 毫秒）。
    pub expires_at_ms: i64,
}

impl fmt::Debug for PairingSubmitOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingSubmitOutcome")
            .field("request_id", &self.request_id)
            .field("poll_token", &"[REDACTED]")
            .field("status", &self.status)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// 远程轮询 2A 配对请求状态的返回结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairingPollOutcome {
    /// 请求标识。
    pub request_id: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 申请设备标识。
    pub device_id: String,
    /// 待审时为申请角色；批准后为实际授予角色。
    pub role: RemotePeerRole,
    /// 过期时间戳（Unix 毫秒）。
    pub expires_at_ms: i64,
}

/// 远程提交 2A 配对请求时的错误分类（供网关映射 HTTP 404/401/400/429）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PairingSubmitError {
    /// 当前无活跃配对窗口或所有窗口已过期（映射 HTTP 404）。
    WindowClosed,
    /// 配对令牌不匹配（映射 HTTP 401）。
    InvalidPairingToken,
    /// 请求参数（设备标识、角色或 P-256 公钥）非法（映射 HTTP 400）。
    InvalidInput(String),
    /// 触发提交速率限制或待审队列已达容量上限（映射 HTTP 429）。
    RateLimitedOrFull,
    /// 内部状态异常（映射 HTTP 500）。
    Internal(String),
}

/// 远程轮询 2A 配对请求时的错误分类（供网关映射 HTTP 404/401）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PairingPollError {
    /// 未开窗且无对应记录，或记录已清理（映射 HTTP 404）。
    NotFound,
    /// 轮询令牌不匹配（映射 HTTP 401）。
    Unauthorized,
    /// 内部状态异常（映射 HTTP 500）。
    Internal(String),
}

#[derive(Default)]
struct PairingRegistryState {
    windows: VecDeque<PairingWindowEntry>,
    pending: Vec<PendingPairingRecord>,
    decided: VecDeque<DecidedPairingEntry>,
    attempt_timestamps_ms: VecDeque<i64>,
}

impl PairingRegistryState {
    fn purge_expired(&mut self, now_ms: i64) {
        while let Some(front) = self.windows.front() {
            if front.expires_at_ms <= now_ms {
                self.windows.pop_front();
            } else {
                break;
            }
        }
        self.windows.retain(|w| w.expires_at_ms > now_ms);
        self.pending.retain(|p| p.expires_at_ms > now_ms);
        self.decided.retain(|d| d.cache_until_ms > now_ms);
        let cutoff = now_ms.saturating_sub(PAIRING_RATE_LIMIT_WINDOW_MS);
        while let Some(front) = self.attempt_timestamps_ms.front() {
            if *front < cutoff {
                self.attempt_timestamps_ms.pop_front();
            } else {
                break;
            }
        }
    }
}

/// 2A 短期配对窗口与有界待审配对请求注册表（线程安全、零持久权）。
pub struct PendingPairingRegistry {
    state: Mutex<PairingRegistryState>,
    clock_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl fmt::Debug for PendingPairingRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingPairingRegistry")
            .field("active_windows", &self.active_window_count())
            .finish_non_exhaustive()
    }
}

impl Default for PendingPairingRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PendingPairingRegistry {
    /// 创建使用系统时钟的 2A 配对注册表。
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Mutex::new(PairingRegistryState::default()),
            clock_ms: Arc::new(current_unix_ms),
        }
    }

    /// 注入自定义毫秒时钟源（供窗口超时与限流滑窗测试使用）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_clock(mut self, clock_ms: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock_ms = clock_ms;
        self
    }

    /// 返回当前未过期短期配对窗口数量。
    #[must_use]
    pub fn active_window_count(&self) -> u32 {
        let now_ms = (self.clock_ms)();
        let Ok(mut guard) = self.state.lock() else {
            return 0;
        };
        guard.purge_expired(now_ms);
        u32::try_from(guard.windows.len()).unwrap_or(u32::MAX)
    }

    /// 签发一个新的短期高熵配对码窗口（受 `min_ttl_seconds..=600` 校验）。
    ///
    /// # Errors
    ///
    /// 参数非法、TTL 越界或内部随机数/锁不可用时返回对应 [`ContractErrorCategory`]。
    pub fn issue_window(
        &self,
        node_id: &str,
        advertise_url: &str,
        active_spki_hex: &str,
        ttl_seconds: u32,
        min_ttl_seconds: u32,
    ) -> Result<RemotePairingCodeResult, ContractErrorCategory> {
        let min_bound = min_ttl_seconds.max(1);
        if ttl_seconds < min_bound || ttl_seconds > MAX_PAIRING_TTL_SECONDS {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if advertise_url.trim().is_empty() || active_spki_hex.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }

        let now_ms = (self.clock_ms)();
        let expires_at_ms = now_ms.saturating_add(i64::from(ttl_seconds).saturating_mul(1000));
        let pairing_token = generate_random_url_token(32)?;

        let payload_json = serde_json::json!({
            "v": 1,
            "url": advertise_url,
            "nodeId": node_id,
            "spkiSha256": active_spki_hex,
            "pairingToken": pairing_token,
            "expiresAtMs": expires_at_ms,
        });
        let encoded_payload = serde_json::to_vec(&payload_json)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let pairing_code = format!("auriga-pair:v1:{}", URL_SAFE_NO_PAD.encode(encoded_payload));

        let mut guard = self
            .state
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        guard.purge_expired(now_ms);
        while guard.windows.len() >= MAX_ACTIVE_PAIRING_WINDOWS {
            guard.windows.pop_front();
        }
        guard.windows.push_back(PairingWindowEntry {
            pairing_token: pairing_token.clone(),
            expires_at_ms,
        });

        Ok(RemotePairingCodeResult {
            pairing_code,
            pairing_token,
            advertise_url: advertise_url.to_owned(),
            node_id: node_id.to_owned(),
            tls_spki_fingerprint: active_spki_hex.to_owned(),
            expires_at_ms,
        })
    }

    /// 受理远程端在线提交的 2A 待审配对请求（未开窗/过期返回 `WindowClosed`、常量时间核对令牌、限流与有界队列）。
    ///
    /// # Errors
    ///
    /// 按校验阶段依次返回 [`PairingSubmitError`]。
    pub fn submit_request(
        &self,
        pairing_token: &str,
        device_id: &str,
        role_raw: &str,
        public_key_b64: &str,
    ) -> Result<PairingSubmitOutcome, PairingSubmitError> {
        let now_ms = (self.clock_ms)();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| PairingSubmitError::Internal("配对注册表锁异常".to_owned()))?;
        guard.purge_expired(now_ms);

        if guard.windows.is_empty() {
            return Err(PairingSubmitError::WindowClosed);
        }

        if guard.attempt_timestamps_ms.len() >= PAIRING_RATE_LIMIT_MAX_ATTEMPTS {
            return Err(PairingSubmitError::RateLimitedOrFull);
        }
        guard.attempt_timestamps_ms.push_back(now_ms);

        let token_matched = guard.windows.iter().fold(false, |acc, w| {
            acc | ct_eq(w.pairing_token.as_bytes(), pairing_token.as_bytes())
        });
        if !token_matched {
            return Err(PairingSubmitError::InvalidPairingToken);
        }

        let trimmed_dev = device_id.trim();
        if trimmed_dev.is_empty()
            || trimmed_dev.len() > 128
            || trimmed_dev.chars().any(char::is_control)
        {
            return Err(PairingSubmitError::InvalidInput(
                "非法的设备标识".to_owned(),
            ));
        }
        let role = match role_raw.trim() {
            "client" => RemotePeerRole::Client,
            "notifier" => RemotePeerRole::Notifier,
            _ => {
                return Err(PairingSubmitError::InvalidInput(
                    "设备角色仅支持 'client' 或 'notifier'".to_owned(),
                ));
            }
        };
        let spki_der = decode_and_canonicalize_p256_spki_b64(public_key_b64)
            .map_err(|_| PairingSubmitError::InvalidInput("非法的 P-256 SPKI 公钥".to_owned()))?;
        let canonical_b64 = STANDARD.encode(&spki_der);
        let public_key_fingerprint = compute_spki_fingerprint_hex(&spki_der);

        let existing_idx = guard
            .pending
            .iter()
            .position(|item| item.device_id == trimmed_dev);
        if existing_idx.is_none() && guard.pending.len() >= MAX_PENDING_PAIRING_REQUESTS {
            return Err(PairingSubmitError::RateLimitedOrFull);
        }

        let request_id = generate_random_request_id()
            .map_err(|_| PairingSubmitError::Internal("生成请求标识失败".to_owned()))?;
        let poll_token = generate_random_url_token(32)
            .map_err(|_| PairingSubmitError::Internal("生成轮询令牌失败".to_owned()))?;
        let expires_at_ms = now_ms.saturating_add(PENDING_REQUEST_TTL_MS);

        let record = PendingPairingRecord {
            request_id: request_id.clone(),
            device_id: trimmed_dev.to_owned(),
            role,
            public_key_b64: canonical_b64,
            public_key_fingerprint,
            created_at_ms: now_ms,
            expires_at_ms,
            poll_token: poll_token.clone(),
        };
        if let Some(idx) = existing_idx {
            guard.pending[idx] = record;
        } else {
            guard.pending.push(record);
        }

        Ok(PairingSubmitOutcome {
            request_id,
            poll_token,
            status: PairingRequestStatusWire::Pending,
            expires_at_ms,
        })
    }

    /// 供远程端凭 `X-Auriga-Poll-Token` 轮询待审或已裁决结果。
    ///
    /// # Errors
    ///
    /// 无有效窗口或记录不存在时返回 [`PairingPollError::NotFound`]，令牌不匹配时返回 [`PairingPollError::Unauthorized`]。
    pub fn poll_request(
        &self,
        request_id: &str,
        poll_token: &str,
    ) -> Result<PairingPollOutcome, PairingPollError> {
        let now_ms = (self.clock_ms)();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| PairingPollError::Internal("配对注册表锁异常".to_owned()))?;
        guard.purge_expired(now_ms);
        if guard.windows.is_empty() {
            return Err(PairingPollError::NotFound);
        }
        if poll_token.is_empty() {
            return Err(PairingPollError::Unauthorized);
        }

        if let Some(pending) = guard.pending.iter().find(|p| p.request_id == request_id) {
            if !ct_eq(pending.poll_token.as_bytes(), poll_token.as_bytes()) {
                return Err(PairingPollError::Unauthorized);
            }
            return Ok(PairingPollOutcome {
                request_id: pending.request_id.clone(),
                status: PairingRequestStatusWire::Pending,
                device_id: pending.device_id.clone(),
                role: pending.role,
                expires_at_ms: pending.expires_at_ms,
            });
        }

        if let Some(decided) = guard.decided.iter().find(|d| d.request_id == request_id) {
            if !ct_eq(decided.poll_token.as_bytes(), poll_token.as_bytes()) {
                return Err(PairingPollError::Unauthorized);
            }
            return Ok(PairingPollOutcome {
                request_id: decided.request_id.clone(),
                status: decided.status,
                device_id: decided.device_id.clone(),
                role: decided.role,
                expires_at_ms: decided.expires_at_ms,
            });
        }

        Err(PairingPollError::NotFound)
    }

    /// 返回当前全部未过期 `Pending` 待审请求摘要（绝不含 `poll_token`）。
    ///
    /// # Errors
    ///
    /// 内部锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn list_pending_summaries(
        &self,
    ) -> Result<Vec<PendingPairingRequestSummary>, ContractErrorCategory> {
        let now_ms = (self.clock_ms)();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        guard.purge_expired(now_ms);
        let mut list: Vec<PendingPairingRequestSummary> = guard
            .pending
            .iter()
            .map(|p| PendingPairingRequestSummary {
                request_id: p.request_id.clone(),
                device_id: p.device_id.clone(),
                role: p.role,
                public_key_fingerprint: p.public_key_fingerprint.clone(),
                status: PairingRequestStatusWire::Pending,
                created_at_ms: p.created_at_ms,
                expires_at_ms: p.expires_at_ms,
            })
            .collect();
        list.sort_by_key(|item| item.created_at_ms);
        Ok(list)
    }

    /// 在不移出队列的前提下只读检索指定 `Pending` 请求用于持久化审批。
    ///
    /// # Errors
    ///
    /// 未找到或已过期时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn get_pending_for_decision(
        &self,
        request_id: &str,
    ) -> Result<PendingPairingRecord, ContractErrorCategory> {
        let now_ms = (self.clock_ms)();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        guard.purge_expired(now_ms);
        guard
            .pending
            .iter()
            .find(|p| p.request_id == request_id)
            .cloned()
            .ok_or(ContractErrorCategory::InvalidRequest)
    }

    /// 持久化审批或拒绝完成后，将该请求从 `Pending` 队列移出并写入独立有界 64 条轮询缓存。
    ///
    /// # Errors
    ///
    /// 请求不存在（或并发提前过期）时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub fn mark_decided(
        &self,
        request_id: &str,
        approved: bool,
    ) -> Result<PairingRequestStatusWire, ContractErrorCategory> {
        let now_ms = (self.clock_ms)();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        guard.purge_expired(now_ms);
        let Some(pos) = guard
            .pending
            .iter()
            .position(|p| p.request_id == request_id)
        else {
            return Err(ContractErrorCategory::InvalidRequest);
        };
        let removed = guard.pending.remove(pos);
        let status = if approved {
            PairingRequestStatusWire::Approved
        } else {
            PairingRequestStatusWire::Rejected
        };
        while guard.decided.len() >= MAX_DECIDED_PAIRING_POLL_CACHE {
            guard.decided.pop_front();
        }
        guard.decided.push_back(DecidedPairingEntry {
            request_id: removed.request_id,
            device_id: removed.device_id,
            role: removed.role,
            status,
            expires_at_ms: removed.expires_at_ms,
            cache_until_ms: now_ms.saturating_add(DECIDED_PAIRING_POLL_TTL_MS),
            poll_token: removed.poll_token,
        });
        Ok(status)
    }

    /// 在 `control.db` 与 [`TrustGate`] 落库提交成功后，使用锁前捕获快照原子登记 `Approved` 轮询回执与实际授予角色。
    ///
    /// 若在异步写库期间该请求恰逢 TTL 到达或被同设备新请求覆盖，仍必须依据已落库事实返回
    /// `Approved` 并保留原 `request_id` 与实际生效 `granted_role` 的轮询结果，避免控制面与内存队列分叉。
    ///
    /// # Errors
    ///
    /// `granted_role` 为 [`RemotePeerRole::Unknown`] 时返回 [`ContractErrorCategory::InvalidRequest`]（不移出待审队列）；
    /// 内部锁异常时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn finalize_approved_decision(
        &self,
        snapshot: PendingPairingRecord,
        granted_role: RemotePeerRole,
    ) -> Result<PairingRequestStatusWire, ContractErrorCategory> {
        if granted_role == RemotePeerRole::Unknown {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let now_ms = (self.clock_ms)();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if let Some(pos) = guard
            .pending
            .iter()
            .position(|p| p.request_id == snapshot.request_id)
        {
            guard.pending.remove(pos);
        }
        guard.purge_expired(now_ms);
        while guard.decided.len() >= MAX_DECIDED_PAIRING_POLL_CACHE {
            guard.decided.pop_front();
        }
        guard.decided.push_back(DecidedPairingEntry {
            request_id: snapshot.request_id,
            device_id: snapshot.device_id,
            role: granted_role,
            status: PairingRequestStatusWire::Approved,
            expires_at_ms: snapshot.expires_at_ms,
            cache_until_ms: now_ms.saturating_add(DECIDED_PAIRING_POLL_TTL_MS),
            poll_token: snapshot.poll_token,
        });
        Ok(PairingRequestStatusWire::Approved)
    }
}

/// 裁决在线 2A 配对请求的实际授予角色（仅允许保持原申请角色或将 `Client` 单向最小权限降级为 `Notifier`）。
///
/// # 裁决规则
/// - `approve == false`：`granted_role` 必须为 `None`（返回 `Ok(None)`）；若携带任何 `Some(_)` 则返回 `InvalidRequest`。
/// - `approve == true`：
///   - `requested_role == Unknown` → 返回 `Err(InvalidRequest)`；
///   - `(Client, None | Some(Client))` → 返回 `Ok(Some(Client))`；
///   - `(Client, Some(Notifier))` → 返回 `Ok(Some(Notifier))`（合法单向最小权限降级）；
///   - `(Notifier, None | Some(Notifier))` → 返回 `Ok(Some(Notifier))`；
///   - `(Notifier, Some(Client))` → 返回 `Err(InvalidRequest)`（严禁越权提级）；
///   - `(_, Some(Unknown))` → 返回 `Err(InvalidRequest)`（未知角色失败关闭）。
///
/// # Errors
///
/// 尝试 `Notifier -> Client` 越权提级、包含 `RemotePeerRole::Unknown` 或拒绝配对附带非空 `granted_role` 时，
/// 失败关闭并返回 [`ContractErrorCategory::InvalidRequest`]。
pub fn resolve_pairing_granted_role(
    requested_role: RemotePeerRole,
    approve: bool,
    granted_role: Option<RemotePeerRole>,
) -> Result<Option<RemotePeerRole>, ContractErrorCategory> {
    if matches!(granted_role, Some(RemotePeerRole::Unknown)) {
        return Err(ContractErrorCategory::InvalidRequest);
    }
    if !approve {
        return if granted_role.is_some() {
            Err(ContractErrorCategory::InvalidRequest)
        } else {
            Ok(None)
        };
    }
    match (requested_role, granted_role) {
        (RemotePeerRole::Unknown, _) | (RemotePeerRole::Notifier, Some(RemotePeerRole::Client)) => {
            Err(ContractErrorCategory::InvalidRequest)
        }
        (RemotePeerRole::Client, None | Some(RemotePeerRole::Client)) => {
            Ok(Some(RemotePeerRole::Client))
        }
        (RemotePeerRole::Client, Some(RemotePeerRole::Notifier))
        | (RemotePeerRole::Notifier, None | Some(RemotePeerRole::Notifier)) => {
            Ok(Some(RemotePeerRole::Notifier))
        }
        (_, Some(RemotePeerRole::Unknown)) => Err(ContractErrorCategory::InvalidRequest),
    }
}
