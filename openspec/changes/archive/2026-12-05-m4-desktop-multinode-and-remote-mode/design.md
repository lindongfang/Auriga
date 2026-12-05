# Design

## Context

`m4-keyvault-trust-and-pairing`（`ADR-0020`）与 `m4-remote-gateway-and-tls`（`ADR-0021`）已合入 `main` 并归档至 `openspec/specs/`：节点拥有跨三平台 P-256 密钥保管（`KeyPurpose::NodeIdentity` 与预留 `KeyPurpose::DesktopDevice`）、单端口 Direct TLS 1.3 Only 纯协议远程网关（`/api/access/v1/ws`、`/api/access/v1/blobs`、`/api/access/v1/pair`）与全链路脱敏防线。与此同时，当前 `auri-desktop` 仍在启动阶段无条件调用 `prepare_storage_dirs()` 与 `AttachedOwnerClient::connect_or_spawn()` 拉起/附着单一本机 `auri daemon`，`auriga-blob` 仅读取本地 `blobs_dir`，前端工作台也尚未挂载多节点连接池、纯远程入口及本机远程运维 UI。

需求动机与拍板决策见 [proposal.md](proposal.md)。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-platform` 交付三平台零新外部 crate 依赖的同步网络路由与接口变动监听原语 `NetworkChangeWatcher`，与墙钟休眠跳变、前端 `online`/回前台探测及 15s 常规心跳构成**方案 A+** 半开死连接快速探活重连机制；
- 在 `auriga-host`（严格隔离在 `desktop-shell` 特性与 `auri-desktop` 下，保持默认无头 `auri` 零 GUI 与零远程客户端传递依赖）交付桌面首次启动二选一状态机、纯远程零本机库/锁/进程模式、运行中按需切回本机、`KeyPurpose::DesktopDevice` 独立密钥、`desktop_client.json` 节点元数据存储、`RemoteNodePool`（2A 配对发起 + TLS 1.3 SPKI 固定 + 自连回环拦截 + 大载荷读写代理）及向后兼容的多节点 `auriga-blob` / 上行旁路；
- 在 `@auriga/contract-client` 交付零 DOM / 零 Tauri 的 `MultiNodeSessionManager` 多节点纯协议状态机，并在 `@auriga/desktop-workbench` 交付首次引导、纯远程空态/切回本机、多节点分组会话树、添加与配对向导，以及 `HostOpsPanel` 远程网关开关/配对码/2A 审批/设备撤销全套运维 UI（完整收官 Milestone 4）；
- 全程严守不修改 `auriga-contract` 线上协议、严格不触碰 `auriga-remote-gateway` 物理隔离闭包、新增 Tauri 命令全量纳入 `"main"` 窗口最小白名单、全链路零密钥/JWS/配对码/轮询令牌泄漏。

**Non-Goals:**
- 不实现 Milestone 5 的 `RemoteNotifier` 推送中继配对界面与 RFC 9180 HPKE 摘要消费；
- 不修改或新增 `auriga-contract` 线上协议帧/指令字段（直接消费 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list`、`pairing_request_decide`、`device_list`、`device_revoke` 与 `paired_devices` Watch）；
- 不接入需新增外部 crate 或三平台重型电源框架（`IOKit`/`objc2`/D-Bus `zbus`）的原生电源事件。

## Decisions

### 1. 三平台零新依赖网络路由监听与方案 A+ 探活重连（`WP1` + `WP2`）

- **`auriga-platform::net_watch`（同步原语，零异步耦合）**：
  - 在 `Cargo.toml` 为 `windows-sys` 补充 `"Win32_NetworkManagement_IpHelper"`、`"Win32_NetworkManagement_Ndis"` 与 `"Win32_Networking_WinSock"`（均为 `windows-sys 0.61.2` 已有同一版本特性，零新增外部 crate 与版本冲突）；Linux/macOS 复用已有 `libc 0.2.190`；严守仅 `auriga-platform` 直接依赖 `windows-sys`/`libc`；
  - 对外暴露极简阻塞/回调接口：
    - `pub trait NetworkChangeSink: Send + Sync + 'static { fn on_network_changed(&self); }`
    - `pub struct NetworkChangeWatcher { ... }`：`NetworkChangeWatcher::start(debounce: Duration, sink: Arc<dyn NetworkChangeSink>) -> Result<Self, PlatformError>` 与 `shutdown(self)`（以及 `Drop` 兜底调用幂等关闭路径）。
  - **三平台底层实现与半初始化/销毁防线**：
    - **Windows**：调用 `NotifyIpInterfaceChange(AF_UNSPEC = 0, Some(on_ip_change), ctx_ptr, false, &mut iface_handle)` 与 `NotifyRouteChange2(AF_UNSPEC = 0, Some(on_route_change), ctx_ptr, false, &mut route_handle)`（设置 `initialnotification = false`）；**若第二个注册 `NotifyRouteChange2` 失败，必须先调用 `CancelMibChangeNotify2(iface_handle)` 撤销首个句柄后再回收上下文并返回错误**。通知回调仅原子置位“脏变更”并 `thread::Thread::unpark`（或条件变量）唤醒专用防抖合并线程，绝不在 Windows 系统回调内重入 `CancelMibChangeNotify2`；幂等关闭路径严格遵循顺序：① 通过 `Option` 取出句柄先依次调用 `CancelMibChangeNotify2(iface_handle)` 与 `CancelMibChangeNotify2(route_handle)`（阻塞等待所有在途系统回调彻底结束）；② 置位停机标志并唤醒防抖线程执行 `join()`；③ 最后通过 `Box::from_raw` 释放共享回调上下文，彻底杜绝 UAF 或死锁。
    - **Linux**：打开 `socket(AF_NETLINK, SOCK_RAW | SOCK_NONBLOCK | SOCK_CLOEXEC, NETLINK_ROUTE)` 绑定组 `RTMGRP_LINK | RTMGRP_IPV4_IFADDR | RTMGRP_IPV4_ROUTE | RTMGRP_IPV6_IFADDR | RTMGRP_IPV6_ROUTE`，并建立 `pipe2(..., O_NONBLOCK | O_CLOEXEC)` 自管道唤醒句柄；后台线程以 `libc::poll` 等待 netlink fd 与自管道读端，读净报文并经 `300 ms` 防抖合并派发；停机向自管道写 `1` 字节并 `join()` 后依次关闭全部 fd。
    - **macOS**：打开 BSD 标准路由套接字 `socket(PF_ROUTE, SOCK_RAW, 0)` 与 `pipe` 自管道，并通过 `fcntl(fd, F_SETFD, FD_CLOEXEC)` 与 `fcntl(fd, F_SETFL, flags | O_NONBLOCK)` 显式设置两类句柄的非阻塞与关闭即执行标志（防子进程继承，且无需 root、零 Objective-C/Cocoa/CoreFoundation 链接）；其余 `poll` 与自管道停机模型同上。
  - **Best-effort 降级策略**：若受限内核/沙箱/容器（或 `start_with_backend_for_test` 模拟注册失败）导致初始化报错，`NetworkChangeWatcher::start` 返回结构化 `PlatformError`；`auriga-host` 捕获后仅输出脱敏 `WARN` 日志，桌面壳正常启动并无缝由墙钟跳变 + WebView `online`/回前台 + 15s 常规心跳接管探活。
- **方案 A+ 四源合一单飞探活总线（`RemoteNodePool::probe_all_connections`）**：
  - 信号源 1：`NetworkChangeWatcher` 经 `300 ms` 防抖触发；
  - 信号源 2：`RemoteNodePool` 内置每 `2 s` 运行的轻量巡检（比较 `(SystemTime, Instant)`，**防时钟回拨**：仅当 `now_sys.duration_since(prev_sys)` 为 `Ok(d_sys)` 且 `d_sys > d_mono.saturating_add(Duration::from_secs(5))` 时才判定休眠恢复；若 NTP 回拨导致 `Err(_)` 则仅重新锚定基线而不误触发）；
  - 信号源 3：桌面端白名单命令 `desktop_probe_remote_connections`（由工作台监听 `window` `online` 与 `visibilitychange === "visible"` / `focus` 时触发）；
  - 信号源 4：已建立远程 WSS 连接默认配置 `15 s` 常规 Ping 间隔（覆盖静默无事件场景）；
  - **每节点单飞（Single-Flight）探活执行**：对每个 `Connected` 节点维护活跃状态锁与“最近入站活动时间戳（含 `Pong` 或任意业务下行帧）”以及 `probe_in_flight: bool` 标志——① 若距离上次合法入站活动不足 `1 s`，直接判定连接鲜活跳过发送 `Ping`；② 若当前已有 `2 s` 在途探活未到期，则合并等待而不发送第二帧或重置原 `2 s` deadline（从根源消除风暴重复发包与误判）；③ 在 `2 s` 内收到 `Pong` 或任意下行帧即判健康复用，否则立即关闭旧 TLS/TCP 句柄、发射 `RemoteNodeStateChanged(Disconnected { category: NetworkUnreachable })` 并进入有界指数退避快连（`200 ms -> 500 ms -> 1 s -> 2 s -> 5 s` 上限）。

### 2. 桌面首次启动模式、纯远程零本机痕迹与运行期切回本机（`WP2`）

- **客户端独立配置存储（`<data_dir>/desktop_client.json`）**：
  - 独立于宿主 `control.db` / `transcript.db` / `host.lock`（绝不接触宿主目录锁）。结构示例：
    ```json
    {
      "schemaVersion": 1,
      "startupMode": "remote_only",
      "remoteNodes": [
        {
          "nodeId": "node_...",
          "label": "Workstation-HK",
          "url": "https://100.64.0.12:9443",
          "spkiSha256": "64-hex-lowercase",
          "addedAtMs": 1733356800000
        }
      ]
    }
    ```
  - 所有修改经同一目录临时文件写入后执行原子替换，且物理不含私钥、`pairingToken` 与 `pollToken`。
- **启动模式判定状态机（兼容 `--smoke-exit-after-ready` 自动化测试与 CLI `--mode` 不覆盖原则）**：
  - `tauri` CLI 参数新增可选 `--mode local-host | remote-only`（未知值返回 exit code 2）；**显式 `--mode` 仅对当前进程生效，绝不擅自覆写既有 `desktop_client.json` 中的持久化偏好**；
  - 启动解析顺序：
    1. 若显式传入 `--mode local-host` → `LocalHost`；显式传入 `--mode remote-only` → `RemoteOnly`；
    2. 否则若 `<data_dir>/desktop_client.json` 存在且设置了 `startupMode` → 遵循其值（`local_host` / `remote_only`）；
    3. 否则若 `<data_dir>/control.db` 存在（老用户升级）**或** `opts.smoke_exit_after_ready == true`（既有 CI 无交互冷启冒烟）→ 默认 `LocalHost`；
    4. 否则（全新交互式首次冷启动）→ **`PendingModeChoice`**。
- **零本机痕迹与延迟激活回调遗传（核心安全红线）**：
  - 在 `PendingModeChoice` 或 `RemoteOnly` 阶段，**严禁调用 `paths.prepare_storage_dirs()`**（后者会创建本机 `blobs/`）；仅调用轻量目录准备创建 `data_dir`、`log_dir` 与 `webview-profile/`。
  - 扩展 `OptionalLocalClientSlot`（管理 `RwLock<Option<Arc<DesktopClientSlot>>>`、持久化主窗口 `ServerFrameCallback` 与激活互斥锁），保留既有 `DesktopClientSlot` 与 `AttachedOwnerClient` 公开签名不变，确保 `crates/host/tests/m3_desktop_shell.rs` 零破坏。
  - 当运行期执行 `desktop_select_startup_mode("local_host")` 或 `desktop_enable_local_host()` 时：先原子持久化偏好（`local_host`）并按需准备存储，调用 `AttachedOwnerClient::connect_or_spawn` 附着，**入槽 `DesktopClientSlot` 前即绑定预先保存的主窗口 `ServerFrameCallback` 并排空初始缓冲**（零丢帧）；取得权威 `local_node_id` 后，**立即调用 `RemoteNodePool::disconnect_self_loopback(&local_node_id)`**，强制向已连接的同 `nodeId` 远程会话发 WebSocket Close 帧并断开 TLS/TCP（状态置为 `self_loopback` 停止重连），封堵运行期切换带来的自连回环窗口。
- **启动状态扩展（全量向后兼容）**：
  - Rust `DesktopBootstrapState` 与 TS `DesktopBootstrapState` 扩展字段（TS 新增字段均标记为可选 `?: ...` 以零破坏兼容既有单测字面量）：
    - `mode`: `"pending_mode_choice" | "remote_only" | "local_host"`
    - `localHost?`: `LocalBootstrapSummary | null`（仅 `local_host` 且本机连通时非空；保留原有 `connected`/`backing`/`nodeId`/`grantedScope`/`platform`/`protocolVersion`/`productVersion`/`acceptedFeatures` 顶层字段，在 `pending_mode_choice` / `remote_only` 下 `connected = false`、`backing = "remote_only" | "pending_mode_choice"`、`nodeId = ""`、`grantedScope = "unknown"`）
    - `desktopDeviceId?`: `String | null`（基于延迟按需初始化的 `KeyPurpose::DesktopDevice` 派生）
    - `desktopDevicePublicKeyB64?`: `String | null`
    - `desktopKeyProtectionLevel?`: `String | null`
    - `desktopKeyError?`: `String | null`（例如 Linux 无密钥环且未授权降级时的脱敏错误提示，禁用远程操作但不阻塞窗口引导）
    - `remoteNodes?`: `Vec<RemoteNodeSnapshot>`

### 3. `RemoteNodePool` 多节点 TLS 1.3 客户端池、2A 配对与防环（`WP2`）

- **模块位置与依赖边界**：位于 `crates/host/src/desktop/remote_pool.rs`（仅在 `desktop-shell` 特性下编译）；在 `crates/host/Cargo.toml` 将根 `Cargo.toml` 已锁定的 `bytes`、`futures-util`、`http`、`http-body-util`、`hyper`（`client`, `http1`）、`hyper-util`、`ring`、`rustls`、`rustls-pki-types`、`tokio-rustls`、`tokio-tungstenite`、`tungstenite` 设为 `optional = true` 并挂入 `desktop-shell` feature（无头 `auri` 保持零远程客户端/GUI 依赖，零新增外部包）。
- **独立设备私钥与按需初始化（`PendingModeChoice` 不提前落盘）**：
  - `PendingModeChoice` 阶段**不调用 `load_or_init_key(KeyPurpose::DesktopDevice, policy)`**，防止尚未选模即在磁盘创建 `<data_dir>/keys/` 或因 Linux 无 Secret Service 阻断首屏选择弹窗；
  - 仅在已存密钥（通过 `load_key_if_exists` 仅于非 `PendingModeChoice` 且非未授权路径按需探查）、进入 `RemoteOnly`、或首次调用 `desktop_submit_pairing` / `desktop_connect_remote_node` / `desktop_enable_local_host` 前执行 `load_or_init_key(KeyPurpose::DesktopDevice, policy)`，失败时记脱敏 `desktopKeyError` 并拒绝远程签名操作。
- **SPKI 严格固定验证器、IPv6 解析与 WS 帧硬上限（Direct TLS 1.3 Only）**：
  - 使用 `rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_protocol_versions(&[&rustls::version::TLS13])` + 专属 `ServerCertVerifier`：拒绝空链与 TLS 1.2，使用 `auriga_remote_gateway::extract_cert_spki_der` + `sha256_hex` 对叶证书 SPKI 做常量时间比对，不一致立刻拒绝并返回 `TlsSpkiMismatch`，同时调用 `verify_tls13_signature` 完成服务端握手签名验真；
  - 解析 URL 主机构造 `ServerName` 时，若为带括号 IPv6 字面量（如 `[::1]`），**先剥离外层 `[` `]` 并解析 `IpAddr` 直接构造 `ServerName::IpAddress`**，避免 `ServerName::try_from` 对 `[::1]` 报错；
  - `tokio_tungstenite` 客户端显式传入 `WebSocketConfig` 配置 `max_frame_size = Some(MAX_CONTROL_FRAME_BYTES)` 与 `max_message_size = Some(MAX_CONTROL_FRAME_BYTES)`（`256 KiB`），与服务端对称阻断超大帧分配。
- **1A ES256 JWS 签名（复用 `sign_jws_es256`）、单次 `Hello` 与自连回环拦截**：
  - 每个 WSS 握手（`scope = "ws"`）与每次 `/blobs` 请求（`scope = "blob"`）调用 `PlatformSigningKey::sign_jws_es256(node_id, spki_hex, scope, &jti, iat, exp)` 现签 ES256 JWS；
  - 经规范化 authority 连向 `wss://<authority>/api/access/v1/ws` 发送单次 `ClientFrame::Hello { hello: RemoteSessionClient, device_assertion }`；
  - 收到 `Welcome { nodeId, .. }` 后核对 `welcome.node_id == expected_node_id`，若 `OptionalLocalClientSlot` 当前持有权威 `local_node_id` 且 `welcome.node_id == local_node_id`，**立即向连接发送 WebSocket Close 帧并关闭 TLS/TCP 句柄**，报错 `self_loopback` 且不进入自动重连。
- **断开与错误分类精确映射（`ADR-0009`）**：
  - `RemoteDisconnectCategory`：`network_unreachable`（TCP/DNS/超踢/半开重置）、`tls_spki_mismatch`、`auth_rejected`（401/403/`Unauthorized`/`Goodbye(DeviceRevoked | RepairingInvalidated)`）、`self_loopback`、`protocol_incompatible`、`user_disconnected`；
  - **仅对 `network_unreachable` 执行后台有界指数退避自动重连**（其他认证/SPKI/回环/版本错误自动重连计数恒为 `0`）。
- **2A 配对码格式与轮询（`https://` 主协议 + 零敏感字段上行/落盘）**：
  - `parse_pairing_code(raw: &str)` 解析 `auriga-pair:v1:<b64>`：以 **`https://HOST:PORT`** 为权威协议（同时兼容合法 **`wss://HOST:PORT`**，严格拒绝明文 `http://`、`ws://`、空主机、含 `userinfo`/`query`/`fragment` 或非法 `64-hex spkiSha256`），返回规范化 `authority`（据此分别派生 `https://<authority>/api/access/v1/{pair,blobs}` 与 `wss://<authority>/api/access/v1/ws`）、`nodeId` 与 `spkiGroupedFingerprint`，以 `Redacted<String>` 内持 `pairingToken`；
  - `desktop_submit_pairing(raw_code, local_label)`：先检查本机 `local_node_id` 拦截自连；再以桌面 TLS 1.3 SPKI 固定客户端向 `https://<authority>/api/access/v1/pair` 发送 **严守现行 `RemotePairingSubmitInput` 契约的 JSON** `{ pairingToken, deviceId, role: "client", publicKeyB64 }`（节点备注名 `local_label` 仅保存于客户端本地 `desktop_client.json`，绝不向服务端追加未定义字段）；收到 `202` 后在 Rust 内存表保存 `pollToken` 并仅返回不透明句柄 `pairingSessionId`（**`pollToken` 严禁离开 Rust 进程**）；前端调用 `desktop_poll_pairing(pairingSessionId)` 查询状态，批准后原子持久入 `desktop_client.json` 并建连上线。

### 4. 多节点 `auriga-blob` 下行代理、上行旁路按节点分流与日志脱敏（`WP2`）

- **`crates/host/src/blob_read.rs` 与多节点 `auriga-blob` 动态路由**：
  - 将 `crates/host/src/blob_read.rs` 与 `crates/host/src/logging.rs` 纳入 `WP2` 写范围；在 `blob_read.rs` 提取无文件句柄依赖的 `pub fn sniff_safe_content_type_bytes(sample: &[u8]) -> &'static str` 供本地与代理共用；
  - 桌面端构造平台资源 URL：`buildPlatformBlobUrl(platform, blobId, nodeId?)` 在提供 `nodeId` 时生成 `http://auriga-blob.localhost/nodes/<encodeURIComponent(nodeId)>/<encodeURIComponent(blobId)>`（Windows）或 `auriga-blob://localhost/nodes/<encodeURIComponent(nodeId)>/<encodeURIComponent(blobId)>`（Unix）；省略 `nodeId` 时维持原 `/<blobId>` 兼容；
  - 非 Tauri 模拟测试环境 `loadBlobRange` 固定使用单段路径 `/__mock_blobs/${encodeURIComponent(blobId)}?nodeId=${encodeURIComponent(nodeId)}`（保证 `WKBN-003`既有 `**/__mock_blobs/*` 路由断言 100% 兼容）；
  - `auri_desktop.rs` 注册的 `auriga-blob` 异步处理器**每次请求均动态向 `OptionalLocalClientSlot` 查询当前 `local_node_id` 与 `blobs_dir`（绝不静态缓存冷启初始值）**：
    - 校验主窗口标签与精确平台 `MAIN_ORIGIN`（违规立即 `403`）；
    - 解析 `/nodes/<raw_node_id>/<raw_blob_id>`（含 URL 解码与防 `..` 穿越及 `validate_blob_id` 检验，非法返 `400`）；若 `<raw_node_id>` 等于当前活跃 `local_node_id` 走本机 `read_blob_range_from_dir`（纯远程时 `blobs_dir` 为空则仅接受远端节点，未识别节点返 `404`）；
    - 远端目标由 `RemoteNodePool::fetch_blob_proxy(node_id, blob_id, range)` 转发 `GET https://<authority>/api/access/v1/blobs/<blob_id>`（携现签 `scope = "blob"` JWS 与 `Range`）：
      - 分配前检查响应头 `Content-Length` 且分块流式累加读取严格限制 `<= MAX_BLOB_RESPONSE_BYTES`（`2 MiB`），超限立即中断流并返 `413`；
      - 校验远端响应 `Content-Type`（仅白名单放行 `image/png`、`image/jpeg`、`image/gif`、`image/webp`、`text/plain; charset=utf-8`、`application/octet-stream`，其余如 `image/svg+xml`/`text/html` 一律降级为 `text/plain; charset=utf-8`）；对于 `200` 全量或起始偏移为 `0`（`bytes 0-...`）的 `206` 响应，再调用 `sniff_safe_content_type_bytes` 魔数复检取更安全类型（**不误降级非 0 偏移的 `206` 图片分片**）；
      - 统一附带 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site` 与精确 `Access-Control-Allow-Origin`；节点断连或被撤销时立即返回 `503`/`403`，**绝不写入本地磁盘缓存**。
- **上行临时附件按节点分流（`desktop_stage_ephemeral_blob`）**：
  - 读取请求头可选 `x-auriga-node-id`：若指向已连接的远程节点，经 `RemoteNodePool::stage_remote_blob` 通过 `POST https://<authority>/api/access/v1/blobs`（携现签 `scope = "blob"` JWS、`<= 16 MiB` 硬上限）上传；否则若当前已启用本机宿主且（头省略或等于 `local_node_id`）走 `LocalBlobIngressEndpoint`（纯远程未传远端节点头时返回明确错误）。
- **桌面命令最小权限白名单收口（同步 `build.rs`、`capabilities/main.json`、`desktop/security.rs`、`m3_desktop_shell.rs`）**：
  - 新增桌面命令（函数首行校验 `window.label() == MAIN_WINDOW_LABEL`）：`desktop_select_startup_mode`、`desktop_enable_local_host`、`desktop_remote_send_frame`、`desktop_remote_nodes_list`、`desktop_preview_pairing_code`、`desktop_submit_pairing`、`desktop_poll_pairing`、`desktop_connect_remote_node`、`desktop_disconnect_remote_node`、`desktop_remove_remote_node`、`desktop_probe_remote_connections`、`desktop_inspect_tls_cert`（复用 `auriga_remote_gateway::inspect_and_build_custom_tls_config` 与 `canonicalize` 在确认开启前只读校验自定义 PEM 并计算真实叶证书 SPKI 指纹）；
  - 主窗口专属事件（`emit_to(MAIN_WINDOW_LABEL, ...)`）：`auriga://remote-server-frame`（`{ nodeId, frame }`）与 `auriga://remote-node-state`（`RemoteNodeSnapshot`）；
  - 同步补充 `crates/host/src/desktop/security.rs` 必选最小权限与 `crates/host/tests/m3_desktop_shell.rs` `desk_004` 权限样本，保持对 `shell:`/`fs:`/`dialog:` 及缺项负向守卫全绿。
- **`logging.rs` JSON 冒号脱敏防逃逸**：在 `crates/host/src/logging.rs` `redact_kv_secret` 中除了既有 `key=` / `Header:` 形式，补充对 JSON 序列化格式（`"pairingToken":`、`"pairing_token":`、`"pollToken":`、`"poll_token":`、`"compactJws":`、`"compact_jws":`、`"pairingCode":`、`"pairing_code":`）中携带双引号/冒号及可选空白敏感值的脱敏替换。

### 5. `@auriga/contract-client` 纯协议多节点内核（`WP3`）

- 在 `clients/packages/contract-client/src/multinode.ts`（并在 `index.ts` 导出）落地完全传输无关、零 `@tauri-apps/*` 与零 DOM 依赖的 `MultiNodeSessionManager`：
  - 基于 `RawFrameChannel` 工厂为每个接入节点动态创建独立 `FrameSessionTransport`；
  - 维护每个节点的状态元数据 `{ nodeId, label, kind: "local" | "remote", status: "connecting" | "ready" | "disconnected", disconnectCategory, errorMessage, grantedScope, acceptedFeatures }`；
  - 单节点掉线或重连仅清理该节点上未完成的 `inFlight` 请求而不触碰任何其他已连接节点的传输实例、会话列表或时间线游标。
- 在 `clients/tests/unit/multinode-client.test.ts` 添加纯 Node 运行时 Vitest 并发与隔离测试，并继续由 `security-boundaries.test.mjs` 验证 `@auriga/contract-client` 零 DOM 与零 Tauri 边界。

### 6. `@auriga/desktop-workbench` 多节点协同、纯远程引导与本机远程运维 UI（`WP4`）

- **`workbench-store.ts` 与引导握手兼容扩展**：
  - `DesktopWorkbenchApp` 先调用 `bridge.bootstrap()` 读取 `mode`（非 Tauri 预览/测试环境默认返回 `mode: "local_host"` 以保障 `/?smoke=1` 与既有 `WKBN-003`~`WKBN-009` 零回归）：仅当 `mode === "local_host"` 且本机 `connected` 语义就绪时挂载 `createTauriFrameTransport`；当处于 `"pending_mode_choice"` 或 `"remote_only"` 时直接挂入纯远程模式/引导视图，不触发本机断连误报错；
  - 存储扩展 `nodesById`、`activeNodeId`、`startupMode`、`remoteNodes`，全部时间线与子会话继续按 `makeSessionKey(nodeId, sessionId)` 严格隔离，单本机节点自动映射无缝兼容既有 `/?smoke=1`；
  - `pending_mode_choice` 呈现二选一受控引导卡片（本机+远程 vs 纯远程）；`remote_only` 隐藏 `HostOpsPanel` Tab 并提供「开启本机宿主」快捷按钮与添加节点空态指引。
- **多节点左侧栏与「添加/配对远程节点」向导**：
  - 左侧栏按 `nodeId` 分组列出节点标签、状态点/断线分类提示、重连/断开/移除按钮、会话列表及各自「新建会话」（按 `grantedScope` 控制写/外部会话权限，远程节点固定隐藏「宿主运维」）；
  - 添加节点弹窗粘贴 `auriga-pair:v1:`（解析 `https://` / `wss://` 配对码即刻回显目标地址、目标 `nodeId` 与 4 字符分组 SPKI 指纹且绝对脱敏隐藏 `pairingToken` 原文），提交 2A 配对请求并轮询展示状态，批准后自动建连上线；挂载 `window` `online`、`focus`、`visibilitychange` 节流触发 `bridge.probeRemoteConnections?.()`。
- **本机 `HostOpsPanel` 远程接入与 2A 信任管控区（严格对齐现行 `auriga-contract` 字段，`local_owner`/`local_admin` 独占）**：
  - **远程网关热开关**：输入可选监听地址（**默认提示与空值回退为 `127.0.0.1:0`，与后端契约严格一致**，需要局域网/VPN 可达性时显式填写）与可选自定义 PEM 证书/私钥路径；开启前**自签名模式取 `hostStatus.identityFingerprint`、自定义 PEM 模式调用受白名单保护的 `desktop_inspect_tls_cert` 预校验匹配并获取真实叶证书 SPKI 指纹**，统一弹出受控 `ConfirmDialog` 回显监听地址、TLS 模式与服务端 64 位分段 SPKI 指纹确认后再调用 `remote_enable`；已开启后提供 `remote_disable`；
  - **短期配对码签发**：支持设置可选对外通告地址（明示需通过局域网 / Tailscale / VPN 等网络可达性，Auriga 不提供中继）与有效期（30~600 秒），调用 `remote_pairing_code` 后展示倒计时与安全复制；
  - **2A 待审请求队列**：通过 `pairing_requests_list` 轮询（非推送）实时展示真实 `PendingPairingRequestSummary` 字段：`requestId`、`deviceId`、`role`、4 字符分组 `publicKeyFingerprint` 与到期时间（不含服务端不存在的设备名字段），经 `ConfirmDialog` 审批 `Approve` 或 `Reject`；
  - **已配对设备清单与撤销**：合并 `WatchTopic::PairedDevices` 与 `device_list` 展示真实字段：`deviceId`、`role`、`revoked`、`authGeneration`、`publicKeyFingerprint` 与 `tamperedRecordCount`，经 `ConfirmDialog` 二次确认调用 `device_revoke`。

## Risks / Trade-offs

- **Windows `NotifyIpInterfaceChange` / `NotifyRouteChange2` 回调与半初始化清理竞态**： → 回调内不持复杂锁只唤醒防抖线程；半初始化失败先 `CancelMibChangeNotify2` 撤销已成功句柄；关闭按“取消等待在途回调 → 停止防抖线程并 `join` → 释放上下文”严格幂等执行。
- **既有 `--smoke-exit-after-ready` 冒烟用例跑在空目录上却不带 `--mode`**： → `--mode` 仅生效于当次进程，优先级 `--mode > desktop_client.json > control.db / --smoke-exit-after-ready > PendingModeChoice`，兼顾首次二选一体验与已有 CI 冒烟零回归。
- **工作台新增多节点分组侧栏与远程运维面板引发窄视口 WebKit 溢出或破坏 `/?smoke=1` / `WKBN-003`**： → `.scroll-region` 与 `min-width: 0; min-height: 0` 全覆盖、非 Tauri 模拟保持单段 `/__mock_blobs/<id>?nodeId=`、TypeScript 扩展字段向后可选、Playwright 双内核全回归实证。
- **`tauri-desktop` 引入客户端网络依赖可能污染无头 `auri` 或破坏六目标 `option-ext`/`MPL-2.0` 门禁**： → 将 `hyper`/`rustls`/`tokio-tungstenite` 等仅以 `optional = true` 接入 `crates/host/Cargo.toml` 的 `desktop-shell` feature，并通过 `PV2` 在全部六大目标上离线验证传递闭包。

## Migration Plan

- 本切片不涉及 `control.db` 或 `transcript.db` 表结构升级。
- 已完成 M3 升级的桌面用户，首次启动新版 `auri-desktop` 时检测到 `<data_dir>/control.db` 已存在，自动保持本机宿主默认附着模式并无缝继承全部本地会话，随后按需在侧栏添加远程节点即可。
