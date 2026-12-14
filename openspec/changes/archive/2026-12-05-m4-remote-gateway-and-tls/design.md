# Design

## Context

M4-1 已完成跨三平台 P-256 密钥保管（`auriga-platform::keyvault`）、基于长度定界节点签名的持久化信任账本（`control.db` `paired_devices`）、`P256DeviceSignatureVerifier`（1A ES256 JWS + ±60s 时间窗 + 有界防重放）及 `auri device` 强交互配对工具，但当前：

1. [crates/remote-gateway/src/lib.rs](../../../../crates/node/src/transport/remote/mod.rs) 仅提供纯同步骨架 `RemoteGateway<B>` 与窄特征 `RemoteBackend`（仅有 `authenticate` 同步方法），尚未引入 TLS 1.3、WebSocket、HTTP `/blobs` 或配对端点；
2. [crates/control-plane/src/domain/trust.rs](../../../../crates/node/src/domain/trust.rs) 中 `P256DeviceSignatureVerifier::verify` 允许 `scope` 为 `"ws"` 或 `"blob"` 任一值且 `expected_spki_hex` 为构造期固定字符串，尚不支持按 WSS / `/blobs` 接入场景强制隔离 `scope` 与动态匹配自定义 TLS 证书指纹，也尚未承载 2A 短期配对窗口待审队列；
3. [crates/control-plane/src/ingress/session.rs](../../../../crates/node/src/ingress/session.rs) 的 `open_pre_authorized_channel` / `serve_connection` 与 `perform_handshake` 目前仍从入站流读取首帧 `Hello`，若由外部网关先读取 `Hello` 再转交则必须提供跳过二次读取 `Hello` 的预认证衔接入口；
4. [crates/host/src/desktop/blob_protocol.rs](../../../../clients/apps/desktop/src-tauri/src/desktop/blob_protocol.rs) 的安全 MIME 魔数探测与单区间 `Range` 解析目前仅在 `--features desktop-shell` 下编译，未抽离给无头远程 `/blobs` 复用；
5. [crates/host/src/bin/auri.rs](../../../../crates/node/src/bin/auri.rs) 中 `remote` 子命令仍返回 `UnimplementedSubcommand`。

## Goals / Non-Goals

**Goals:**
- 在严格维持 `auriga-remote-gateway` 工作区传递闭包**仅依赖 `auriga-contract`** 的前提下，落地单端口 Direct TLS 1.3 Only（`ring` provider）热插拔纯协议网关；
- 实现 `SelfSignedSpkiPinned`（通过 `TlsIdentitySigner` 直接使用节点 P-256 身份密钥签发自签 TLS 证书，确保 SPKI 恒等于节点 `identity_fingerprint`、支持不可导出硬件私钥且零额外私钥落盘）与 `CustomCertificate`（PEM 证书链 + 私钥加载并用 `der` 解析叶证书提取 SPKI 指纹）；
- 实现 `/api/access/v1/ws`（单次首帧 `Hello` 5s 超时 + `256 KiB` 分配前硬上限 + 服务端 Ping/Pong 心跳超时 `Goodbye(HeartbeatTimeout)`）、`/api/access/v1/blobs`（设备 JWS `scope == "blob"` 鉴权 + `RemoteClient` 权限校验 + 安全魔数降级 `GET Range` + `16 MiB` 流式硬上限 `POST`）、以及 2A 短期配对窗口端点 `/api/access/v1/pair`（平时关闭 404，开窗期间限流与有界待审队列）；
- 在 `auriga-control-plane` 落地 `scope`/活跃 SPKI 上下文验签、`PendingPairingRegistry`、6 类同名宿主管控指令及 `ingress::open_pre_authenticated_channel` 单次握手衔接；
- 在 `auriga-host` 交付远程网关热开关管理器（接入 `HeadlessHost` 五步停机）、`auri remote status | enable | disable | pairing-code`（`enable` 强制真实交互终端回显指纹输入 `"ENABLE"`）、`auri device pending` / `approve --request-id` 与完整远程协议测试客户端无头端到端闭环。

**Non-Goals:**
- 不实现桌面壳 `RemoteNodePool` 多节点并发连接池、纯远程启动模式与桌面首次启动默认模式裁决，也不修改 `@auriga/desktop-workbench` UI（留待 M4-3）；
- 不实现推送中继 `RemoteNotifier` 的 HPKE 定长加密 `AttentionDigest` 推送生成或外部移动端协议探针宿主（留待 Milestone 5）；
- 不支持 TLS 1.2 降级、不引入 `aws-lc-rs` 或 OpenSSL、不托管任何静态网页或前端资源、不提供内网穿透或中心发现中继（ADR-0009）。

## Decisions

### 1. `auriga-remote-gateway` 零控制面依赖与双模式 TLS 1.3 引擎（`WP3`）

在 `crates/remote-gateway/` 保持 Cargo 工作区传递依赖**严格仅含 `auriga-contract`**：

- **TLS 身份签名窄端口 `TlsIdentitySigner`（解决硬件不可导出密钥与零新增 `p256` 依赖）**：
  ```rust
  pub trait TlsIdentitySigner: Send + Sync {
      /// P-256 节点公钥 ASN.1 SPKI DER 编码。
      fn spki_der(&self) -> &[u8];
      /// 返回 SPKI DER 的 64 位小写十六进制 SHA-256 指纹。
      fn spki_fingerprint_hex(&self) -> &str;
      /// 对待签字节使用节点密钥计算标准 ASN.1 DER 编码的 ECDSA P-256 SHA-256 签名。
      fn sign_es256_der(&self, message: &[u8]) -> Result<Vec<u8>, String>;
  }
  ```
  - 为何返回 ASN.1 DER 而非 64-byte raw `r||s`：`rcgen::SigningKey` 与 `rustls::sign::Signer` 在 X.509 与 TLS 1.3 `CertificateVerify` 中均直接消费 DER 编码的 ECDSA 签名。由 `auriga-host` 基于已有 `p256::ecdsa::Signature::from_slice(&raw)?.to_der()` 实现 `TlsIdentitySigner`，既支持 TPM/Secure Enclave 不可导出句柄，又无需在 `auriga-remote-gateway` 重复引入 `p256`！
  - 在 `auriga-remote-gateway` 内部使用 `TlsIdentitySigner` 实现 `rcgen::PublicKeyData` + `rcgen::SigningKey` 与 `rustls::sign::SigningKey` + `rustls::sign::Signer`（`SignatureScheme::ECDSA_NISTP256_SHA256`、`SignatureAlgorithm::ECDSA`）：
    - **SPKI 防双重封装**：`rcgen::PublicKeyData::der_bytes(&self)` 规范要求返回 SubjectPublicKeyInfo `BIT STRING` 内部的原始公钥字节（P-256 为 `65` 字节非压缩点 `0x04 || X || Y`），而不能直接返回完整 SPKI DER；适配器须在构造期使用 `der 0.8` 从 `signer.spki_der()` 精确解包出原始 `BIT STRING` 公钥切片作为 `der_bytes()` 返回，同时覆写 `subject_public_key_info(&self)` 直接返回 `signer.spki_der().to_vec()`（并在单测断言生成证书提取的 SPKI DER 与节点 `spki_der()` 逐字节相等）；
    - 使用 `rcgen::CertificateParams` 签发自签名证书（有效期合理如 365 天，含配置 SAN 列表）获得 `CertificateDer`，**严禁生成临时额外可导出私钥落盘**。
- **自定义 PEM 证书模式（`CustomCertificate`）**：
  - 使用 `rustls_pki_types::pem::PemObject` 读取 PEM 证书链（`CertificateDer::pem_reader_iter`）与私钥（`PrivateKeyDer::from_pem_reader`），校验证书链非空且私钥与叶证书公钥匹配（借助 `rustls::crypto::ring::sign::any_supported_type` 与叶证书公钥一致性比对）；
  - 使用 `der 0.8` 严格解析叶证书 `Certificate -> tbsCertificate -> subjectPublicKeyInfo` 完整 DER TLV 字节（结合 `ring::digest::digest(&SHA256, spki_tlv)` 计算 64 位小写 hex 指纹），确保即使切换自定义证书，1A JWS `spki` 绑定与配对码输出的指纹也 100% 精准无误。
- **TLS 1.3 Only + 强制 `ring` 后端与证书解析器装配**：
  - `rustls::ServerConfig` 的 `.with_single_cert` 仅接受 `PrivateKeyDer<'static>` 不接受 `Arc<dyn rustls::sign::SigningKey>`；因此统一构造 `let certified_key = rustls::sign::CertifiedKey::new(cert_chain, signing_key);`，再通过：
    `rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))` -> `.with_protocol_versions(&[&rustls::version::TLS13])` -> `.with_no_client_auth()` -> `.with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(certified_key)))` 完成不可导出密钥装配；
  - 禁用 `rustls`、`tokio-rustls`、`rcgen` 与 `tokio-tungstenite` 的默认特性（绝不启用 `aws-lc-rs` / `tls12` / `pem` / `rustls-native-certs`），彻底杜绝 TLS 1.2 降级及多版本密码学后端混入。

### 2. 扩展 `RemoteBackend` 窄端口与单端口 HTTPS/WSS 服务（`WP3`）

将 [crates/remote-gateway/src/lib.rs](../../../../crates/node/src/transport/remote/mod.rs) 中的同步 `RemoteBackend` 升级为面向真实传输的异步窄端口（不透明会话通道隔离 `ConnectionGrant`）：

- **异步 `RemoteBackend` 接口（保持对网关零授权穿透 + 先鉴权后读 Body）**：
  - `type Session: Send;`（实际承载 `RemoteWsSessionBridge`，内含向控制面 `ingress` 发帧的 `mpsc::Sender<ClientFrame>`、从控制面收帧的 `mpsc::Receiver<ServerFrame>` 以及 `CancellationToken`，对网关完全不透明）；
  - `type BlobWriteTicket: Send;`（对网关不透明的已授权上行凭据，内部携带经 `TrustGate` 核验的权威 `client_id` 与写令牌确认，仅限 `authorize_blob_write` 核验通过后签发给 `stage_ephemeral_blob` 消费）；
  - `authenticate_ws(&self, hello: HelloFrame, assertion: DeviceAssertion, active_tls_spki_hex: &str) -> BoxFuture<'_, Result<AdmittedRemotePeer<Self::Session>, ContractErrorCategory>>`：当认证通过后，宿主内部通过控制面创建已通过认证的 `ServeHandle`（包含立刻写入的第一帧 `ServerFrame::Welcome`）并将其包装为不透明 `Session` 交还网关；
  - `read_blob_range(&self, assertion: DeviceAssertion, active_tls_spki_hex: &str, blob_id: &str, range_header: Option<&str>) -> BoxFuture<'_, Result<RemoteBlobReadOutcome, RemoteHttpError>>`；
  - `authorize_blob_write(&self, assertion: DeviceAssertion, active_tls_spki_hex: &str) -> BoxFuture<'_, Result<Self::BlobWriteTicket, RemoteHttpError>>`：**必须在读取任何 HTTP 上传请求体字节之前调用**，先核验 `scope == "blob"`、活跃 TLS SPKI 与 `RemoteClient` 写权限（提前拦截 `401` / `403`，严禁为未鉴权或无写权攻击者缓冲 `16 MiB` 内存）；
  - `stage_ephemeral_blob(&self, ticket: Self::BlobWriteTicket, req: RemoteBlobUploadInput) -> BoxFuture<'_, Result<RemoteBlobStagedOutcome, RemoteHttpError>>`；
  - `submit_pairing_request(&self, input: RemotePairingSubmitInput) -> BoxFuture<'_, Result<RemotePairingSubmitOutcome, RemoteHttpError>>`；
  - `poll_pairing_request(&self, request_id: &str, poll_token: &str) -> BoxFuture<'_, Result<RemotePairingPollOutcome, RemoteHttpError>>`。
- **HTTP/1.1 路由白名单与零网页原则（`hyper 1.13` + `hyper_util::rt::TokioIo`）**：
  - 外层 `tokio::net::TcpListener` 受理 TCP 连接，每条连接在 `tokio::task::JoinSet` 内先经 `tokio_rustls::TlsAcceptor` 完成 TLS 1.3 握手（配握手超时 `5s` 防止慢速 TLS 占坑）后，由 `hyper::server::conn::http1::Builder::new().keep_alive(true).serve_connection_with_upgrades(...)` 分发；
  - 仅允许以下精确路由，其他一切路径返回 `404 Not Found`（纯文本/空体），已知路径不允许的 HTTP Method 返回 `405 Method Not Allowed`（绝无静态 HTML/JS/CSS 文件响应）：
    1. **`GET /api/access/v1/ws`**：校验 `Upgrade: websocket`（大小写不敏感）、`Connection` 含 `upgrade`、`Sec-WebSocket-Version: 13` 与非空 `Sec-WebSocket-Key`，生成 `Sec-WebSocket-Accept` 返回 `101 Switching Protocols`，在 `hyper::upgrade::on(req)` 后以 `tokio_tungstenite::WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, Some(ws_cfg))` 接管：
       - 设置 `WebSocketConfig { max_message_size: Some(MAX_CONTROL_FRAME_BYTES), max_frame_size: Some(MAX_CONTROL_FRAME_BYTES), .. }`，强制在 WS 帧头阶段于 `256 KiB` 处拒绝分配超限内存；
       - 设置 5 秒首帧超时（`tokio::time::timeout(handshake_timeout, ws.next())`）：必须收到文本 JSON 帧并反序列化为 `ClientFrame::Hello { hello, device_assertion: Some(assertion) }`；缺失断言、首帧类型错误或超时未收帧直接发送对应 `ServerFrame::Goodbye`（或关闭）并断开；
       - 调用 `backend.authenticate_ws(hello, assertion, &active_spki_hex).await`：失败时回送 `ServerFrame::Goodbye { reason: ProtocolIncompatible | Unauthorized }` 后发 WS Close 断开；
       - 成功后进入双向泵循环：同时监听 ① 来自控制面 `Session` 的 `ServerFrame` 序列化下发（首个收到的即是 `Welcome`）；② 来自 WS 对端的 `Message::Text` 反序列化为 `ClientFrame`（遇二次 `Hello` 或解析错误按协议错误处理，超大帧由 `tungstenite` 直接报错断开）；③ **心跳保活定时器**（默认 `ping_interval = 20s`、`pong_timeout = 40s`，可在 `RemoteGatewayConfig` 配置以便测试设为 `150ms`/`350ms`）：到达 `ping_interval` 发送 `Message::Ping`，任何合法入站消息（`Pong` / `Text` / `Ping`）刷新最后活跃时刻；若距上次活跃超过 `pong_timeout`，向对端下发 `ServerFrame::Goodbye { reason: DisconnectReason::HeartbeatTimeout }` 并退出关闭；④ 网关关闭或热停机取消令牌触发时停止泵并关闭 WS。
    2. **`GET /api/access/v1/blobs/<blob-id>` 与 `POST /api/access/v1/blobs`**：
       - 解析请求头：`Authorization: Bearer <compact_jws>` 与 `X-Auriga-Device-Id: <device_id>`（缺失或格式非法直接返回 `401 Unauthorized`）；
       - `GET`：从 URL path 剥离前缀 `/api/access/v1/blobs/` 得到 `<blob-id>`（注意直接把完整剩余路径交给 `validate_blob_id`，杜绝 `%2e%2e`/`/`/`\` 路径穿越），转交 `backend.read_blob_range(...)` 校验 `scope == "blob"` 与 `RemoteClient` 权限后返回 `200` / `206` / `416` / `413` / `404` / `401` / `403`；响应强制携带 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Accept-Ranges: bytes`；
       - `POST`：校验请求头 `X-Auriga-Blob-Id`（必须合法且符合 `16..=64` 小写字母/数字/连字符）、`Content-Type`（非空且不含换行控制字符）；**预先检查 `Content-Length`（若存在且 `> 16 MiB` 立即返 `413`）**；随后在读取 HTTP 请求体之前**先行调用 `backend.authorize_blob_write(assertion, &active_spki_hex).await` 获取 `BlobWriteTicket`**（未配对/重放/错域立刻返回 `401`，`RemoteNotifier` 立刻返回 `403`，零体缓冲分配）；取得授权凭据后流式读取 HTTP body frame，一旦累计读入字节数 `> 16 MiB`（`DEFAULT_MAX_EPHEMERAL_BLOB_BYTES`）立即中止读取并返回 `413 Payload Too Large`；最后调用 `backend.stage_ephemeral_blob(ticket, req).await` 登记临时租约并返回 `201 Created` JSON。
    3. **`POST /api/access/v1/pair` 与 `GET /api/access/v1/pair/<requestId>`**：
       - `POST`：流式读取请求体（上限 `8 KiB`，超限立即返 `413`），解析 JSON `{ pairingToken, deviceId, role, publicKeyB64 }` 后交由 `backend.submit_pairing_request(...)`（未开窗/过期窗口映射 `404`、错误配对令牌映射 `401`、限流或队列满映射 `429`、成功返回 `202 Accepted` JSON）；
       - `GET`：提取路径 `<requestId>` 与请求头 `X-Auriga-Poll-Token`，交由 `backend.poll_pairing_request(...)`（未开窗且无对应记录返 `404`、令牌不匹配返 `401`、正常返回 `200 OK` JSON）。

### 3. 控制面上下文验签、单次 `Hello` 衔接与 2A `PendingPairingRegistry`（`WP2`）

- **`DeviceSignatureVerifier` 作用域与动态 SPKI 扩展（`crates/control-plane/src/domain/trust.rs`）**：
  - 在 `DeviceSignatureVerifier` trait 增加默认方法：
    ```rust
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
    ```
  - `P256DeviceSignatureVerifier` 实现 `verify_with_context`：当 `expected_spki_hex` 为 `Some(spki)` 时强制匹配 `claims.spki == spki.to_ascii_lowercase()`（替代构造期默认值，使自定义证书热切换立即生效）；当 `expected_scope` 为 `Some(scope)` 时强制匹配 `claims.scope == scope`；其余 JWS 校验与**后置** `(device_id, jti)` 滑窗防重放保持完全一致；
  - `TrustGate` 新增：
    - `admit_remote_with_context(&self, hello: &HelloFrame, assertion: &DeviceAssertion, active_tls_spki_hex: &str, expected_scope: &str) -> Result<ConnectionGrant, ContractErrorCategory>`；
    - `authorize_remote_blob_access(&self, assertion: &DeviceAssertion, active_tls_spki_hex: &str) -> Result<ConnectionGrant, ContractErrorCategory>`（内部查账本校验未撤销 + 调 `verify_with_context(..., Some(active_tls_spki_hex), Some("blob"))`，`RemoteNotifier` 虽可能通过验签但返回的 `ConnectionGrant` 无 `read_token()`/`write_token()`，由宿主适配器据此精确返回 `403 Forbidden`！）。
- **单次 `Hello` 预认证入口（`crates/control-plane/src/ingress/session.rs`）**：
  - 从 `serve_connection` 抽离共用主循环 `run_authenticated_connection_loop(app, registry, grant, rx_frames, tx_frames, shutdown_token)`，防止代码重复；
  - 在共用 `run_authenticated_connection_loop` 中完成 `registry.register(...)` 与 `app.trust().subscribe_invalidations()` 订阅后，**立即执行一次 `app.trust().check_grant_invalidation(&grant)` 二次复核**（关闭从 pre-auth 投递 `Welcome` 到异步 task 真正入表登记之间的调度窗口内发生的撤销/重配对漏踢竞态）；若已失效则即刻下发 `Goodbye` 并注销退出；
  - 新增 `pub fn open_pre_authenticated_channel(app: Arc<ControlPlaneApp>, registry: Arc<ConnectionRegistry>, grant: ConnectionGrant, hello: &HelloFrame, shutdown: CancellationToken) -> Result<(mpsc::Sender<ClientFrame>, mpsc::Receiver<ServerFrame>), ContractErrorCategory>`：
    - 入口同步校验 `hello.validate_version()?`、`grant.access_scope().is_known()` 与 `trust.check_grant_invalidation(&grant)`；
    - 构造 `WelcomeFrame { node_id, protocol_version, product_version, granted_scope, accepted_features }` 并立即投递至 `tx_frames`（保证远端收到的第一条帧即为 `Welcome`），随后 spawn `run_authenticated_connection_loop`（零二次 `Hello` 等待）。
- **2A 短期配对窗口与有界队列 `PendingPairingRegistry`（`crates/control-plane/src/domain/trust.rs` + `app/mod.rs`）**：
  - 窗口签发：仅本机 `LocalOwner` / `LocalAdmin` 可调用 `issue_pairing_code(admin, advertise_url, ttl_seconds)`：
    - 校验网关处于已开启状态并取得当前监听地址/活跃 SPKI 指纹（否则返回 `InvalidRequest`）；
    - 为 `crates/control-plane` 添加 `getrandom.workspace = true` 生成 32 字节安全随机 `pairing_token`（URL-safe Base64 无填充）；
    - `ttl_seconds` 严格校验处于 `[app.config().min_pairing_ttl_seconds, 600]`（超出即返回 `InvalidRequest` 拒绝；`AppConfig` 默认 `min_pairing_ttl_seconds = 30`，并允许测试夹具覆写为 `1` 以验证短窗口过期而不依赖 `tokio::time::pause` 冻结真实墙壁时钟），允许最多 `4` 个并存未过期窗口；
    - 配对码 JSON `{ "v": 1, "url": advertise_url, "nodeId": node_id, "spkiSha256": active_spki_hex, "pairingToken": token, "expiresAtMs": expires_at_ms }` 编码为 `auriga-pair:v1:<base64url>`。
  - 在线提交与限流：
    - 常量时间比较 `ct_eq(a: &[u8], b: &[u8]) -> bool` 核对 `pairingToken`（不匹配统一返回 `401 Unauthorized`）；
    - 每分钟滑窗速率限制（如每 60 秒最多 16 次提交尝试，超限直接返 `429`）；
    - **待审队列与已裁决轮询缓存分离**：未决待审队列硬上限 `MAX_PENDING_PAIRING_REQUESTS = 8` **仅统计未过期且 `status == Pending` 的记录**（先惰性淘汰过期请求；仍满 `8` 条时返回 `429`）；已裁决结果（`Approved`/`Rejected`）移入独立的 64 条有界轮询状态缓存（保留 300s 供对端轮询），绝不挤占新待审名额；
    - 校验 P-256 SPKI DER 合法性并计算 64-hex 指纹；生成随机 `requestId` 与 `pollToken`。
  - 审批裁决（无死锁 + 原子状态推进）：
    - 从 `ControlPlaneApp::device_approve` 抽离内部 `device_approve_holding_lock(&self, admin, params)`；
    - `pairing_request_decide(admin, request_id, approve)` 持有 `self.trust_write_lock.lock().await` 时，先**只读检查/克隆** `Pending` 记录（不提前删除或改写为 `Approved`）；若 `approve == true`，调用 `device_approve_holding_lock` 先完成 `control.db` 原子签发落库、`TrustGate::apply_persisted_device_record` 更新与 `WatchTopic::PairedDevices` 推送，**落库全部成功后**才将该条待审请求从 `Pending` 移至 `Approved` 轮询缓存（若落库失败，原 `Pending` 状态保持不变不丢失）；若 `approve == false` 则直接移至 `Rejected`。

### 4. `auriga-contract` 同名指令与 `RemoteGatewayPort` 窄端口（`WP1` / `WP2`）

在 [crates/contract/src/lib.rs](../../../../crates/protocol/src/lib.rs) 执行纯加法扩展，全部请求与响应保持**严格同名**（防 `CommandResponseByAction` 坍塌为 `never` 与 `transport.ts` 拒绝）：

- **新增安全兜底枚举**：
  - `RemoteTlsProvisioningModeWire`：`SelfSignedSpkiPinned`（`"self_signed_spki_pinned"`）、`CustomCertificate`（`"custom_certificate"`）、`#[serde(other)] Unknown`；
  - `PairingRequestStatusWire`：`Pending`（`"pending"`）、`Approved`（`"approved"`）、`Rejected`（`"rejected"`）、`Expired`（`"expired"`）、`#[serde(other)] Unknown`。
- **新增 6 类强类型指令与同名响应（`CommandPayload` ↔ `CommandResponse`）**：
  1. `RemoteStatus(EmptyCommandParams)` ↔ `RemoteStatus(RemoteGatewayStatusResult { enabled: bool, listen_addr: Option<String>, tls_mode: Option<RemoteTlsProvisioningModeWire>, tls_spki_fingerprint: Option<String>, active_remote_connections: u32, active_pairing_windows: u32 })`
  2. `RemoteEnable(RemoteEnableParams { listen_addr: Option<String>, tls_cert_pem_path: Option<String>, tls_key_pem_path: Option<String> })` ↔ `RemoteEnable(RemoteGatewayStatusResult)`（`RemoteEnableParams` 所有 `Option` 字段均标注 `#[serde(default, skip_serializing_if = "Option::is_none")]` 以兼容全省略 `{}` 载荷）
  3. `RemoteDisable(EmptyCommandParams)` ↔ `RemoteDisable(RemoteGatewayStatusResult)`
  4. `RemotePairingCode(RemotePairingCodeParams { advertise_url: Option<String>, ttl_seconds: Option<u32> })` ↔ `RemotePairingCode(RemotePairingCodeResult { pairing_code: String, pairing_token: String, advertise_url: String, node_id: String, tls_spki_fingerprint: String, expires_at_ms: i64 })`（`RemotePairingCodeParams` 所有 `Option` 字段均标注 `#[serde(default, skip_serializing_if = "Option::is_none")]`；`RemotePairingCodeResult` 手动 `fmt::Debug` 脱敏：`pairing_code` 与 `pairing_token` 恒输出 `"[REDACTED]"`！）
  5. `PairingRequestsList(EmptyCommandParams)` ↔ `PairingRequestsList(PairingRequestsListResult { requests: Vec<PendingPairingRequestSummary> })`（条目含 `request_id`、`device_id`、`role`、`public_key_fingerprint`、`status`、`created_at_ms`、`expires_at_ms`，**绝不含 `poll_token` 或 `pairing_token`**）
  6. `PairingRequestDecide(PairingRequestDecideParams { request_id: String, approve: bool })` ↔ `PairingRequestDecide(PairingRequestDecidedResult { request_id: String, status: PairingRequestStatusWire, approved_device: Option<PairedDeviceSummary> })`
- **向后兼容 `HostStatusSnapshot` 扩展**：
  - 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub remote_listen_addr: Option<String>` 与 `#[serde(default, skip_serializing_if = "Option::is_none")] pub remote_tls_spki_fingerprint: Option<String>`（旧版 JSON 缺失时无损解析为 `None`）。
- **权限与幂等持久级别（`ops::command_durability`）**：
  - 全部 6 类指令仅对持有 `grant.admin_token()` 的 `LocalOwner` / `LocalAdmin` 开放（`RemoteClient` 与 `RemoteNotifier` 拒绝返回 `Unauthorized`）；
  - `PairingRequestDecide` 写入持久 `control.db` `paired_devices` 信任账本，定为 `CommandDurability::Persistent`；其余 5 类运行期热网关状态/窗口协调指令（`RemoteStatus` / `RemoteEnable` / `RemoteDisable` / `RemotePairingCode` / `PairingRequestsList`）定为 `CommandDurability::Ephemeral`（与网关热插拔、重启归回关闭语义一致）。
- **`RemoteGatewayPort` 控制面窄端口（保持 `control-plane` 零依赖 `remote-gateway`）**：
  - 在 `crates/control-plane/src/ports/remote_gateway.rs` 定义异步或线程安全控制端口：
    - `current_status(&self) -> RemoteGatewayStatusSnapshot`
    - `enable(&self, req: RemoteEnableRequest) -> Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>`
    - `disable(&self) -> Result<RemoteGatewayStatusSnapshot, (ContractErrorCategory, String)>`
  - 默认 `AppConfig` 注入 `DisabledRemoteGatewayPort`（单测可选装），`HeadlessHost` 装配真实 `HostRemoteGatewayController` 注入 `AppConfig`。

### 5. `auriga-host` 装配、共用 `/blobs` 读逻辑、`auri remote` CLI 与五步停机（`WP4`）

- **抽离共用只读区间读模块 `crates/host/src/blob_read.rs`**：
  - 将原 `crates/host/src/desktop/blob_protocol.rs` 中的魔数 MIME 安全判定（`image/png`、`image/jpeg`、`image/gif`、`image/webp`、合法 UTF-8 降级为 `text/plain; charset=utf-8`，其余及 `<svg>`/`<html>`/`<?xml>` 一律安全降级为 `text/plain` 或 `application/octet-stream`）、单区间 `parse_byte_range`（`206`/`416`）与 `MAX_BLOB_RESPONSE_BYTES`（`2 MiB`）抽离至无特征门控的 `crates/host/src/blob_read.rs`，供 `desktop/blob_protocol.rs` 与 `HostRemoteBackend::read_blob_range` 共同调用，消除任何重复逻辑。
- **远程网关热插拔与五步停机集成**：
  - `HostRemoteGatewayController` 持有 `Arc<RemoteGateway<HostRemoteBackend>>` 生命周期句柄（仅在启用时绑定 `TcpListener` 并管理连接 `JoinSet` + `CancellationToken`）；默认启动处于 `LocalOnlyDisabled`（0 端口）；
  - `HeadlessHost::shutdown()` Step 1 在停止 `LocalOwnerListener` 与 `LocalBlobIngressEndpoint` 的同时调用 `remote_controller.stop_accepting().await` 停止受理新远程连接；Step 2 经共享 `ConnectionRegistry::broadcast_goodbye_and_drain(DisconnectReason::HostShutdown)` 向所有本机与远程连接发出 `Goodbye` 并等待连接归零；再等待网关内部 TLS/HTTP 任务 `JoinSet` 排空退出释放端口。
- **`auri remote` 与 `auri device` 扩展 CLI（`crates/host/src/remote_cli.rs` + `bin/auri.rs`）**：
  - `auri remote status [--data-dir <DIR>] [--allow-linux-keyfile-fallback] [--json]`
  - `auri remote enable [--listen <ADDR:PORT>] [--tls-cert <PEM> --tls-key <PEM>] [--data-dir <DIR>] [--allow-linux-keyfile-fallback] [--json]`：
    - 强制验证 `stdin.is_terminal()`（物理禁止 `--yes`/`-y`/`--force`/`-f`/`--non-interactive`，存在未知参数立即报错）；
    - `--tls-cert` 与 `--tls-key` **必须成对出现**（单传其一返回 `InvalidUsage` 退出码 `2`），并在向守护进程发送 `RemoteEnable` 之前由 CLI 端将两者解析规范化为绝对物理路径（若文件不存在直接前置报错），避免后台守护工作目录不同造成路径失效；
    - 预先根据配置（默认 `127.0.0.1:0` 或用户指定 `--listen`、默认自签或校验规范化自定义证书算出的 64-hex SPKI 指纹）向终端清晰打印即将开启的监听地址、TLS 模式与格式化 SPKI 指纹，要求人工精确键入 `"ENABLE"` 后经本机 Owner 通道发送 `CommandPayload::RemoteEnable`；暴露 `enable_remote_with_terminal` 供自动化测试注入真实/模拟终端流。
  - `auri remote disable [--data-dir <DIR>] [--json]`
  - `auri remote pairing-code [--advertise-url <URL>] [--ttl-seconds <N>] [--data-dir <DIR>] [--json]`：支持不传 `--advertise-url` 时自动探测当前活跃网关端口并列举可用非回环本地网卡地址或回退提示，向在线宿主请求 `CommandPayload::RemotePairingCode`。
  - `auri device pending [--data-dir <DIR>] [--json]` 与 `auri device approve --request-id <ID> [--data-dir <DIR>] [--json]`：
    - `auri device approve` 严格实行**两组互斥参数模式**：① 在线待审审批模式（`--request-id <ID>`，可选 `--json`，宿主离线时立即报错拒绝）；② 既有 M4-1 手动录入审批模式（`--device-id <ID> --role <client|notifier> --pubkey <SPKI_B64>`，支持在线与离线）。同时混传两组参数或任一组参数缺失均返回 `InvalidUsage`（退出码 `2`）；
    - 在 `--request-id` 模式下先拉取 `PairingRequestsList` 定位匹配项，在真实交互式终端回显目标设备 ID、角色与分组 SHA-256 指纹并要求精确输入 `"APPROVE"` 后提交 `PairingRequestDecide { request_id, approve: true }`。
  - 脱敏保障：更新 `logging::redact_sensitive_text`（按需）与全部错误路径，确保任何日志、错误或诊断中绝不出现 `auriga-pair:v1:`、`pairingToken`、PEM 私钥正文或 `compact_jws`。

### 6. 供应链与依赖版本对齐（`WP1`～`WP4`）

- 根 `Cargo.toml` 更新：
  - `tokio` `features` 补充 `"net"`, `"io-util"`（仅用于异步 TCP 与读写传输）；
  - 新增：`rustls`（`0.23.46`, `default-features = false, features = ["ring", "std"]`）、`tokio-rustls`（`0.26.6`, `default-features = false, features = ["ring"]`）、`rustls-pki-types`（`1.15.1`, `default-features = false, features = ["std"]`）、`rcgen`（`0.14.10`, `default-features = false, features = ["crypto", "ring"]`）、`hyper`（`1.13.0`, `default-features = false, features = ["server", "http1"]`）、`hyper-util`（`0.1.21`, `default-features = false, features = ["tokio"]`）、`http`（`1.6.0`, `default-features = false, features = ["std"]`）、`http-body-util`（`0.1.5`, `default-features = false`）、`bytes`（`1.12.2`, `default-features = false, features = ["std"]`）、`futures-util`（`0.3.34`, `default-features = false, features = ["sink", "std"]`）、`tokio-tungstenite`（`0.30.0`, `default-features = false, features = ["handshake"]`）、`tungstenite`（`0.30.0`, `default-features = false, features = ["handshake"]`）、`der`（`0.8.3`, `default-features = false, features = ["std"]`）、`ring`（`0.17.14`, `default-features = false, features = ["std"]`）、`getrandom`（已有 `0.4.3`）；
  - `auriga-host` `[dev-dependencies]` 可复用工作区 `hyper`（开启 `client` + `http1` 特性，或直接在 `dev-dependencies` 引入 `hyper` `client` feature）以构建包含 SPKI 固定与中间人校验的独立远程协议测试客户端，确保不污染生产二进制；
- 校验与多版本豁免边界：
  - 实查 `ring 0.17.14` 会引入 `getrandom 0.2.17` 与 `aarch64-pc-windows-msvc` 目标的 `windows-sys 0.52.x`（工作区与 Tauri 分别锁定 `getrandom 0.4.3`/`0.3.4` 与 `windows-sys 0.61.2`），且目前离线缓存缺失 `windows-sys 0.52.*`。
  - 因此 `WP1` 更新 `Cargo.toml`/`Cargo.lock` 时须先联机执行 `cargo update` / `cargo fetch` 将 `windows-sys 0.52.x` 与 `getrandom 0.2.17` 拉齐至本地缓存与锁文件，并在 `deny.toml` `[bans.skip]` 明确登记 `getrandom@0.2.17` 与 `windows-sys@0.52.x`（均注明源自 `ring 0.17.14` 传递依赖），随后立即运行 `cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 实证零 `aws-lc-rs`、零 OpenSSL、零传染性/未登记多版本冲突；并在 `WP4` 汇聚后运行全仓六目标 `workspace_dependency_rules`。

## Risks / Trade-offs

- **新增网络与 TLS 栈依赖的 `cargo deny` 多版本校验**：`rustls`/`rcgen`/`tungstenite` 传递依赖较广（如 `ring`、`webpki`、`sha1`、`data-encoding`、`httparse` 等）。→ **缓解**：已在离线索引核对主要 Crate 均命中现有 `Cargo.lock` 的 `der 0.8.3`、`bytes 1.12.2`、`http 1.6.0`、`httparse 1.10.1`、`time 0.3.55`、`rand_core 0.10.1`；关闭 `rcgen` `pem` 特性且不开启 `tokio-tungstenite` 任何 TLS 特性，并在 `WP1` 第一步用 `cargo tree --duplicates` 与 `cargo deny check --locked` 实证。
- **`CustomCertificate` 在客户端与服务端的热切换一致性**：若用户在开启期间替换自定义证书再重启开启，已连入使用旧证书指纹缓存 JWS 的客户端或 `/blobs` 请求在切换后可能持旧指纹被拒。→ **缓解**：这是刻意的安全行为（绑定活跃 TLS SPKI 防跨证书重放）；客户端断连重连握手或刷新取当前 TLS 证书指纹即可重连。
- **`auri remote` 无头热开关与重启持久化边界**：M4-2 将 `remote_enable`/`remote_disable` 设计为守护进程运行期热开关（默认 `LocalOnlyDisabled`，重启回归关闭以符合安全最小暴露面基线）。→ **缓解**：在 `CLI` 输出与 `ADR-0021` 中明确说明该运行期热开关语义，避免用户误以为开启一次会永久跨重启开放公网端口。
- **`auri` Linux 无桌面密钥环 CI 环境兼容性**：新增 `auri remote` 与端到端远程测试在 `ubuntu-latest` CI 运行时依然需要遵守 M4-1 的显式降级边界。→ **缓解**：测试夹具与 `auri remote` CLI 均透传 `--allow-linux-keyfile-fallback` 与 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK` 解析，同时不削弱默认拒启守卫。

## Migration Plan

- 仍处于正式 `v1` 发布前阶段（ADR-0007、ADR-0014），`control.db` 保持 `v4` 结构不变（远程网关启停与短期配对待审队列均为运行期热状态，批准结果写入既有 `paired_devices` 表）；
- 所有新增 `HostStatusSnapshot` 字段均为 `Option` + `#[serde(default)]`，新增指令与枚举均带向后兼容与 `Unknown` 兜底，不破坏既有客户端与测试样本。
