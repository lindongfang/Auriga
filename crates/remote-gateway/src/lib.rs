//! Auriga 免配证书热插拔纯协议远程网关边界（Direct TLS 1.3 + WSS + 设备 JWS 鉴权 `/blobs` + 2A 短期配对窗口）。
//!
//! 本 Crate 仅承载面向外部独立原生客户端与外部推送中继的纯协议网络传输壳，
//! **不托管任何前端网页静态资源**：
//! - 默认采用节点身份自动生成自签名 TLS 凭证（配对码内嵌 SPKI SHA-256 指纹供对端执行公钥固定），亦支持自定义证书；
//! - 由自身定义窄后端端口 [`RemoteBackend`]，由顶层 `host` 绑定控制面信任闸门实现。
//!
//! # 准入原则
//!
//! 远程连接的权限范围**只能**来自宿主信任账本中的配对登记：网关把首帧 [`HelloFrame`] 与设备签名断言
//! [`DeviceAssertion`] 原样交给后端核验，`Hello` 自报的客户端形态仅用于交叉校验。
//! 后端返回的会话句柄对网关不透明（关联类型 [`RemoteBackend::Session`]），控制面授权不会穿透到本 Crate。
//!
//! # 编译期物理隔离保证
//!
//! - **Cargo 依赖图隔离**：本 Crate 在依赖层级上**仅依赖纯契约包 `auriga-protocol`**，
//!   完全不依赖 `auriga-control-plane`、`auriga-host`、`auriga-platform`、`auriga-harness-protocol` 或 `auriga-transcript-store`
//!   （由 `crates/host/tests/workspace_dependency_rules.rs` 基于 `cargo metadata` 校验传递闭包），从依赖图根源杜绝触碰本机 Owner 令牌或数据库句柄。
//! - **闭合远程范围映射**：[`RemotePeerRole`] 在类型结构上仅可映射为 [`AccessScope::RemoteClient`]
//!   或 [`AccessScope::RemoteNotifier`]，不存在映射为 `LocalOwner` 的分支。

pub mod server;
pub mod tls;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use auriga_protocol::{
    AccessScope, BLOB_HTTP_PREFIX, ClientFrame, ContractErrorCategory, DeviceAssertion, HelloFrame,
    PairingRequestStatusWire, ServerFrame,
};
use tokio::sync::mpsc;

pub use auriga_protocol::RemotePeerRole;
pub use server::{RunningRemoteGateway, start_remote_gateway};
pub use tls::{
    ProvisionedTlsMaterials, TlsIdentitySigner, build_self_signed_tls_config,
    extract_cert_spki_der, inspect_and_build_custom_tls_config, sha256_hex,
};

/// 外部原生客户端大载荷旁路读取路由前缀（设备 JWS 请求头鉴权，支持 HTTP `Range`）。
pub const BLOB_ROUTE_PREFIX: &str = BLOB_HTTP_PREFIX;
/// 远程 WSS 控制通道路径。
pub const WS_ROUTE_PATH: &str = "/api/access/v1/ws";
/// 2A 短期在线配对提交路径。
pub const PAIR_ROUTE_PATH: &str = "/api/access/v1/pair";
/// 2A 短期在线配对状态轮询前缀。
pub const PAIR_ROUTE_PREFIX: &str = "/api/access/v1/pair/";
/// 默认首帧 `Hello` / TLS 握手超时（5 秒）。
pub const DEFAULT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// 默认服务端 WebSocket Ping 发送间隔（20 秒）。
pub const DEFAULT_WS_PING_INTERVAL: Duration = Duration::from_secs(20);
/// 默认服务端心跳超时断开阈值（40 秒）。
pub const DEFAULT_WS_PONG_TIMEOUT: Duration = Duration::from_secs(40);
/// 远程 `/api/access/v1/blobs` 单附件上行硬上限（`16 MiB`）。
pub const DEFAULT_MAX_BLOB_UPLOAD_BYTES: usize = 16 * 1024 * 1024;
/// 远程 `/api/access/v1/pair` 请求体硬上限（`8 KiB`）。
pub const DEFAULT_MAX_PAIR_BODY_BYTES: usize = 8 * 1024;

/// 窄端口异步 Future 别名。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 远程网关开启时的 TLS 证书供应方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TlsProvisioningMode {
    /// 默认开箱即用模式：节点自动生成自签名 TLS 凭证，对端按配对码内嵌 SPKI 指纹执行公钥固定。
    SelfSignedSpkiPinned,
    /// 可选自定义证书模式：加载用户显式配置的证书链与私钥。
    CustomCertificate,
}

/// 免配证书纯协议远程网关的热插拔运行状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteGatewayMode {
    /// 纯本机模式（默认关闭，不绑定任何外部网络端口）。
    LocalOnlyDisabled,
    /// 已开启远程接入并监听指定地址。
    EnabledDirectTls(TlsProvisioningMode),
}

/// 远程网关运行期可调参数（允许集成测试缩短心跳周期以确定性验证超踢）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemoteGatewayConfig {
    /// TLS 握手与 WSS 首帧 `Hello` 超时（默认 5 秒）。
    pub handshake_timeout: Duration,
    /// 服务端下发 WebSocket Ping 帧周期（默认 20 秒）。
    pub ping_interval: Duration,
    /// 超过该时长未收到任何合法对端活动（`Pong`/`Text`/`Ping`）即判定心跳超时并断开（默认 40 秒）。
    pub pong_timeout: Duration,
    /// `/api/access/v1/blobs` 上行请求体流式硬上限（默认 `16 MiB`）。
    pub max_blob_upload_bytes: usize,
    /// `/api/access/v1/pair` 请求体硬上限（默认 `8 KiB`）。
    pub max_pair_body_bytes: usize,
}

impl Default for RemoteGatewayConfig {
    fn default() -> Self {
        Self {
            handshake_timeout: DEFAULT_HANDSHAKE_TIMEOUT,
            ping_interval: DEFAULT_WS_PING_INTERVAL,
            pong_timeout: DEFAULT_WS_PONG_TIMEOUT,
            max_blob_upload_bytes: DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            max_pair_body_bytes: DEFAULT_MAX_PAIR_BODY_BYTES,
        }
    }
}

/// 由宿主控制面 `open_pre_authenticated_channel` 返回并交给网关泵送的不透明双工帧通道。
#[derive(Debug)]
pub struct RemoteWsChannel {
    /// 向控制面发送上行客户端协议帧。
    pub tx: mpsc::Sender<ClientFrame>,
    /// 从控制面接收下行服务端协议帧（首帧已预置 `Welcome`）。
    pub rx: mpsc::Receiver<ServerFrame>,
}

/// HTTP 旁路或配对端点返回给远程网关的结构化脱敏错误。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteHttpError {
    /// HTTP 状态码（如 `400`/`401`/`403`/`404`/`413`/`416`/`429`/`500`）。
    pub status: u16,
    /// 不含密钥、JWS、配对令牌的脱敏说明文本。
    pub message: String,
}

impl RemoteHttpError {
    /// 构造指定状态码与脱敏错误消息的 HTTP 错误。
    #[must_use]
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    /// `400 Bad Request`
    #[must_use]
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, message)
    }

    /// `401 Unauthorized`
    #[must_use]
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(401, message)
    }

    /// `403 Forbidden`
    #[must_use]
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(403, message)
    }

    /// `404 Not Found`
    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, message)
    }

    /// `413 Payload Too Large`
    #[must_use]
    pub fn payload_too_large(message: impl Into<String>) -> Self {
        Self::new(413, message)
    }

    /// `416 Range Not Satisfiable`
    #[must_use]
    pub fn range_not_satisfiable(message: impl Into<String>) -> Self {
        Self::new(416, message)
    }

    /// `429 Too Many Requests`
    #[must_use]
    pub fn too_many_requests(message: impl Into<String>) -> Self {
        Self::new(429, message)
    }

    /// `500 Internal Server Error`
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(500, message)
    }
}

/// 远程 `/api/access/v1/blobs/<blob-id>` `GET` 读取成功结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteBlobReadOutcome {
    /// `200` 或 `206`（`416` 时亦可附带 `bytes */len` 的 `content_range`）。
    pub status: u16,
    /// 按文件魔数安全降级判定的 MIME 类型。
    pub content_type: String,
    /// 可选 `Content-Range` 头值。
    pub content_range: Option<String>,
    /// 响应正文字节切片。
    pub body: Vec<u8>,
}

/// 远程 `POST /api/access/v1/blobs` 上行输入参数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteBlobUploadInput {
    /// 附件标识。
    pub blob_id: String,
    /// 客户端声明的 MIME 类型（已校验非空与无控制换行）。
    pub media_type: String,
    /// 已通过 `16 MiB` 流式硬上限校验的附件字节流。
    pub bytes: Vec<u8>,
}

/// 远程 `POST /api/access/v1/blobs` 暂存成功返回载荷。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBlobStagedOutcome {
    /// 附件标识。
    pub blob_id: String,
    /// 写入字节数。
    pub byte_len: u64,
    /// 临时租约到期 Unix 毫秒时间戳。
    pub expires_at_ms: i64,
}

/// 远程 `POST /api/access/v1/pair` 提交的配对申请载荷。
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingSubmitInput {
    /// 短期高熵配对令牌。
    pub pairing_token: String,
    /// 申请设备标识。
    pub device_id: String,
    /// 申请角色（`"client"` / `"notifier"`）。
    pub role: String,
    /// 标准 Base64 编码的 P-256 SPKI DER 公钥。
    pub public_key_b64: String,
}

/// 远程 `POST /api/access/v1/pair` 返回载荷。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingSubmitOutcome {
    /// 分配的待审请求标识。
    pub request_id: String,
    /// 仅限申请端持有的状态轮询令牌。
    pub poll_token: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 过期时间戳（Unix 毫秒）。
    pub expires_at_ms: i64,
}

/// 远程 `GET /api/access/v1/pair/<requestId>` 轮询返回载荷。
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingPollOutcome {
    /// 请求标识。
    pub request_id: String,
    /// 当前审核状态。
    pub status: PairingRequestStatusWire,
    /// 申请设备标识。
    pub device_id: String,
    /// 申请角色。
    pub role: RemotePeerRole,
    /// 过期时间戳（Unix 毫秒）。
    pub expires_at_ms: i64,
}

/// 经宿主信任闸门准入的远程对端：账本登记的角色与对网关不透明的会话句柄。
#[derive(Debug)]
pub struct AdmittedRemotePeer<S> {
    role: RemotePeerRole,
    session: S,
}

impl<S> AdmittedRemotePeer<S> {
    /// 由后端在信任账本核验成功后构造（`role` 必须取自配对登记，严禁为 `Unknown`）。
    ///
    /// # Errors
    ///
    /// 当 `role` 为 [`RemotePeerRole::Unknown`] 时按安全失败关闭原则返回 [`ContractErrorCategory::Unauthorized`]。
    pub fn try_new(role: RemotePeerRole, session: S) -> Result<Self, ContractErrorCategory> {
        if role.granted_scope().is_none() || role.expected_client_kind().is_none() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        Ok(Self { role, session })
    }

    /// 返回账本登记的远程对端角色。
    #[must_use]
    pub const fn role(&self) -> RemotePeerRole {
        self.role
    }

    /// 返回该对端被授予的权限范围（`Unknown` 角色返回 `None`，恒不可能是 `LocalOwner`）。
    #[must_use]
    pub const fn granted_scope(&self) -> Option<AccessScope> {
        self.role.granted_scope()
    }

    /// 取出宿主会话句柄，交由传输层绑定到共享通信入口。
    #[must_use]
    pub fn into_session(self) -> S {
        self.session
    }
}

/// 由远程网关自身定义、由顶层宿主 `auriga-host` 绑定控制面信任闸门实现的窄后端端口。
///
/// 端口保持在传输层：只负责准入、旁路读写授权与配对窗口桥接，之后的命令、订阅与流全部经会话句柄
/// 交给 `auriga_control_plane::ingress` 统一处理，不在本端口逐个镜像业务指令。
pub trait RemoteBackend: Send + Sync {
    /// 宿主为已准入远程连接保存的不透明会话句柄（内部持有控制面通道，授权不穿透至网关）。
    type Session: Send;
    /// 仅在 `authorize_blob_write` 核验通过后签发的不透明上行写凭据。
    type BlobWriteTicket: Send;

    /// 将远程 WSS 首帧 `Hello`、设备签名断言与活跃 TLS SPKI 指纹交由宿主信任闸门核验（强制 `scope == "ws"`）。
    fn authenticate_ws<'a>(
        &'a self,
        hello: HelloFrame,
        assertion: DeviceAssertion,
        active_tls_spki_hex: &'a str,
    ) -> BoxFuture<'a, Result<AdmittedRemotePeer<Self::Session>, ContractErrorCategory>>;

    /// 核验 `scope == "blob"` 设备断言与活跃 SPKI 后，执行 `/blobs/<id>` 安全魔数降级与单区间读取。
    fn read_blob_range<'a>(
        &'a self,
        assertion: DeviceAssertion,
        active_tls_spki_hex: &'a str,
        blob_id: &'a str,
        range_header: Option<&'a str>,
    ) -> BoxFuture<'a, Result<RemoteBlobReadOutcome, RemoteHttpError>>;

    /// 在读取任何 HTTP 上传请求体字节之前，预先核验 `scope == "blob"`、活跃 SPKI 与 `RemoteClient` 写权。
    fn authorize_blob_write<'a>(
        &'a self,
        assertion: DeviceAssertion,
        active_tls_spki_hex: &'a str,
    ) -> BoxFuture<'a, Result<Self::BlobWriteTicket, RemoteHttpError>>;

    /// 消费已授权的 [`Self::BlobWriteTicket`] 将上行附件写入临时租约存储。
    fn stage_ephemeral_blob(
        &self,
        ticket: Self::BlobWriteTicket,
        req: RemoteBlobUploadInput,
    ) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>>;

    /// 向控制面 2A 配对窗口提交待审请求（未开窗/过期返 404，令牌不匹配返 401，限流/队满返 429）。
    fn submit_pairing_request(
        &self,
        input: RemotePairingSubmitInput,
    ) -> BoxFuture<'_, Result<RemotePairingSubmitOutcome, RemoteHttpError>>;

    /// 查询指定 2A 配对请求状态（需携带匹配 `X-Auriga-Poll-Token`）。
    fn poll_pairing_request<'a>(
        &'a self,
        request_id: &'a str,
        poll_token: &'a str,
    ) -> BoxFuture<'a, Result<RemotePairingPollOutcome, RemoteHttpError>>;
}

/// 免配证书热插拔纯协议远程网关骨架与状态包装。
#[derive(Debug)]
pub struct RemoteGateway<B: RemoteBackend> {
    backend: B,
    mode: RemoteGatewayMode,
}

impl<B: RemoteBackend> RemoteGateway<B> {
    /// 以宿主注入的窄后端实现创建远程网关（初始处于 [`RemoteGatewayMode::LocalOnlyDisabled`]，不绑定端口）。
    #[must_use]
    pub const fn new(backend: B) -> Self {
        Self {
            backend,
            mode: RemoteGatewayMode::LocalOnlyDisabled,
        }
    }

    /// 返回当前热插拔运行状态。
    #[must_use]
    pub const fn mode(&self) -> RemoteGatewayMode {
        self.mode
    }

    /// 返回注入的窄后端引用。
    #[must_use]
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// 在同步或异步测试中直接校验 `Hello` 与后端准入交叉规则。
    ///
    /// # Errors
    ///
    /// - 协议主版本不匹配时返回 [`ContractErrorCategory::ProtocolIncompatible`]；
    /// - 自报本机专属形态、后端拒绝或角色与自报形态不一致时返回 [`ContractErrorCategory::Unauthorized`]。
    pub async fn admit(
        &self,
        hello: &HelloFrame,
        assertion: &DeviceAssertion,
        active_tls_spki_hex: &str,
    ) -> Result<AdmittedRemotePeer<B::Session>, ContractErrorCategory> {
        hello.validate_version()?;
        // 先显式拒绝未知形态与本机专属形态，杜绝 `Unknown == Unknown` 旁路。
        if !hello.client_kind.is_known_remote() {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let admitted = self
            .backend
            .authenticate_ws(hello.clone(), assertion.clone(), active_tls_spki_hex)
            .await?;
        let Some(expected_kind) = admitted.role().expected_client_kind() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        if expected_kind != hello.client_kind {
            return Err(ContractErrorCategory::Unauthorized);
        }
        Ok(admitted)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use auriga_protocol::{ClientKind, PROTOCOL_VERSION};

    use super::*;

    /// 测试桩：角色按设备标识查表决定（模拟信任账本），并统计后端被调用次数。
    struct RegistryBackend {
        calls: AtomicUsize,
        lie_about_role: bool,
    }

    impl RemoteBackend for RegistryBackend {
        type Session = String;
        type BlobWriteTicket = ();

        fn authenticate_ws<'a>(
            &'a self,
            _hello: HelloFrame,
            assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
        ) -> BoxFuture<'a, Result<AdmittedRemotePeer<String>, ContractErrorCategory>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                let role = match assertion.device_id.as_str() {
                    "phone" => RemotePeerRole::Client,
                    "relay" => RemotePeerRole::Notifier,
                    _ => return Err(ContractErrorCategory::Unauthorized),
                };
                let role = if self.lie_about_role {
                    RemotePeerRole::Notifier
                } else {
                    role
                };
                AdmittedRemotePeer::try_new(role, assertion.device_id)
            })
        }

        fn read_blob_range<'a>(
            &'a self,
            _assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
            _blob_id: &'a str,
            _range_header: Option<&'a str>,
        ) -> BoxFuture<'a, Result<RemoteBlobReadOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::not_found("unused")) })
        }

        fn authorize_blob_write<'a>(
            &'a self,
            _assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
        ) -> BoxFuture<'a, Result<(), RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::unauthorized("unused")) })
        }

        fn stage_ephemeral_blob(
            &self,
            _ticket: (),
            _req: RemoteBlobUploadInput,
        ) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::internal("unused")) })
        }

        fn submit_pairing_request(
            &self,
            _input: RemotePairingSubmitInput,
        ) -> BoxFuture<'_, Result<RemotePairingSubmitOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::not_found("unused")) })
        }

        fn poll_pairing_request<'a>(
            &'a self,
            _request_id: &'a str,
            _poll_token: &'a str,
        ) -> BoxFuture<'a, Result<RemotePairingPollOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::not_found("unused")) })
        }
    }

    struct UnknownRoleBackend;

    impl RemoteBackend for UnknownRoleBackend {
        type Session = String;
        type BlobWriteTicket = ();

        fn authenticate_ws<'a>(
            &'a self,
            _hello: HelloFrame,
            assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
        ) -> BoxFuture<'a, Result<AdmittedRemotePeer<String>, ContractErrorCategory>> {
            Box::pin(async move {
                AdmittedRemotePeer::try_new(RemotePeerRole::Unknown, assertion.device_id)
            })
        }

        fn read_blob_range<'a>(
            &'a self,
            _assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
            _blob_id: &'a str,
            _range_header: Option<&'a str>,
        ) -> BoxFuture<'a, Result<RemoteBlobReadOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::not_found("unused")) })
        }

        fn authorize_blob_write<'a>(
            &'a self,
            _assertion: DeviceAssertion,
            _active_tls_spki_hex: &'a str,
        ) -> BoxFuture<'a, Result<(), RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::unauthorized("unused")) })
        }

        fn stage_ephemeral_blob(
            &self,
            _ticket: (),
            _req: RemoteBlobUploadInput,
        ) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::internal("unused")) })
        }

        fn submit_pairing_request(
            &self,
            _input: RemotePairingSubmitInput,
        ) -> BoxFuture<'_, Result<RemotePairingSubmitOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::not_found("unused")) })
        }

        fn poll_pairing_request<'a>(
            &'a self,
            _request_id: &'a str,
            _poll_token: &'a str,
        ) -> BoxFuture<'a, Result<RemotePairingPollOutcome, RemoteHttpError>> {
            Box::pin(async { Err(RemoteHttpError::not_found("unused")) })
        }
    }

    fn assertion(device_id: &str) -> DeviceAssertion {
        DeviceAssertion {
            device_id: device_id.to_owned(),
            compact_jws: "jws".to_owned(),
        }
    }

    #[tokio::test]
    async fn starts_local_only_and_admits_by_registry_role() {
        let gateway = RemoteGateway::new(RegistryBackend {
            calls: AtomicUsize::new(0),
            lie_about_role: false,
        });
        assert_eq!(gateway.mode(), RemoteGatewayMode::LocalOnlyDisabled);
        assert_eq!(BLOB_ROUTE_PREFIX, "/api/access/v1/blobs");

        let Ok(client) = gateway
            .admit(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &assertion("phone"),
                "spki",
            )
            .await
        else {
            unreachable!("已登记客户端必须获准");
        };
        assert_eq!(client.granted_scope(), Some(AccessScope::RemoteClient));
        assert_eq!(client.into_session(), "phone");

        let Ok(relay) = gateway
            .admit(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &assertion("relay"),
                "spki",
            )
            .await
        else {
            unreachable!("已登记中继必须获准");
        };
        assert_eq!(relay.role(), RemotePeerRole::Notifier);
        assert_eq!(relay.granted_scope(), Some(AccessScope::RemoteNotifier));

        // 中继自报为协同客户端：账本角色与自报形态不符，拒绝。
        assert_eq!(
            gateway
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("relay"),
                    "spki",
                )
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    #[tokio::test]
    async fn rejects_local_only_kinds_and_incompatible_versions_before_backend() {
        let gateway = RemoteGateway::new(RegistryBackend {
            calls: AtomicUsize::new(0),
            lie_about_role: false,
        });
        for kind in [
            ClientKind::LocalAdminCli,
            ClientKind::LocalWorkbench,
            ClientKind::Unknown,
        ] {
            assert_eq!(
                gateway
                    .admit(&HelloFrame::current(kind), &assertion("phone"), "spki")
                    .await
                    .err(),
                Some(ContractErrorCategory::Unauthorized)
            );
        }
        let mut future = HelloFrame::current(ClientKind::RemoteSessionClient);
        future.protocol_version = PROTOCOL_VERSION + 1;
        assert_eq!(
            gateway
                .admit(&future, &assertion("phone"), "spki")
                .await
                .err(),
            Some(ContractErrorCategory::ProtocolIncompatible)
        );
        assert_eq!(gateway.backend().calls.load(Ordering::SeqCst), 0);

        let unknown_role_gw = RemoteGateway::new(UnknownRoleBackend);
        assert_eq!(
            unknown_role_gw
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("phone"),
                    "spki",
                )
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        assert_eq!(
            unknown_role_gw
                .admit(
                    &HelloFrame::current(ClientKind::Unknown),
                    &assertion("phone"),
                    "spki",
                )
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    #[tokio::test]
    async fn rejects_backend_role_that_contradicts_hello_claim() {
        let gateway = RemoteGateway::new(RegistryBackend {
            calls: AtomicUsize::new(0),
            lie_about_role: true,
        });
        assert_eq!(
            gateway
                .admit(
                    &HelloFrame::current(ClientKind::RemoteSessionClient),
                    &assertion("phone"),
                    "spki",
                )
                .await
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }
}
