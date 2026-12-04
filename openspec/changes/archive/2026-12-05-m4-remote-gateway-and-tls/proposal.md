# Proposal

## Why

M4-1 已落地跨三平台 P-256 密钥保管、带签名的持久化信任账本与 ES256 JWS 设备断言核验器，但 `auriga-remote-gateway` 仍为无网络传输入口的静态骨架，无头服务器尚无法接受远程会话协同连接或执行在线短期配对。现在推进 Milestone 4 第二个纵向切片，交付免配证书 TLS 1.3 纯协议远程网关（Direct TLS + WSS + `/api/access/v1/blobs` 旁路 + 短期配对窗口）、`auri remote` 热开关命令行及远程协议测试客户端无头端到端闭环。

## Success Criteria

- **SC1（免配证书 Direct TLS 1.3 热插拔启停与自定义证书）**：`auriga-remote-gateway` 默认处于 `LocalOnlyDisabled`（不绑定任何外部端口），支持热开启基于 TLS 1.3 Only（显式固定 `rustls` `ring` 后端，禁用 TLS 1.2、`aws-lc-rs` 与 OpenSSL）的纯协议服务；支持 `SelfSignedSpkiPinned`（经 `TlsIdentitySigner` 窄接口直接由节点 P-256 身份密钥签发自签名证书，保证 TLS 证书 SPKI SHA-256 指纹与节点 `identity_fingerprint` 一致且不导出或另落盘私钥）与 `CustomCertificate`（加载自定义 PEM 证书链与私钥并精确解析叶证书 SPKI 指纹）；热关闭或宿主机停机时优雅停止受理新连接、排空并释放监听端口。
- **SC2（WSS 控制通道接入、协议防线与心跳保活）**：在单一 TLS 监听端口提供 `/api/access/v1/ws` WebSocket 协议入口，强制首帧 `Hello` + `DeviceAssertion` 5 秒握手超时、`256 KiB` 单帧/单消息分配前硬上限、单连接并发订阅/在途命令上限与心跳保活超时（`HeartbeatTimeout`）；首帧仅读取并验证一次，经 `RemoteBackend` 交由宿主 `TrustGate`（强制 `scope == "ws"` 与活跃 TLS SPKI 指纹绑定）与 `control-plane::ingress` 统一驱动；非协议白名单路径一律返回 404/405，严禁托管任何静态前端网页资源。
- **SC3（设备 JWS 鉴权 `/api/access/v1/blobs` 上下行旁路）**：`/api/access/v1/blobs/<blob-id>`（`GET`）与 `/api/access/v1/blobs`（`POST`）强制校验设备 ES256 JWS（强制 `scope == "blob"`、绑定当前活跃 TLS SPKI 与防重放）；仅 `RemoteClient` 可读写（`RemoteNotifier` 返回 403，未授权/撤销/重放/错作用域返回 401）；`GET` 支持单区间 HTTP `Range`（`206`/`416`）、路径防穿越、魔数安全 MIME 降级与安全响应头；`POST` 经宿主授权签发 `SessionWriteToken` 后流式校验 `16 MiB` 硬上限（超限拒绝）并按权威 `grant.client_id()` 写入 `Blob` 租约。
- **SC4（2A 短期配对窗口在线提交待审与本机审批）**：仅在宿主主动生成短期高熵 `pairingToken` 配对码的窗口内开放 `POST /api/access/v1/pair` 与 `GET /api/access/v1/pair/<requestId>`（未开窗或窗口过期返回 404）；强制请求体 `<= 8 KiB`、常量时间 `pairingToken` 校验、速率限制与有界待审队列（上限 `8` 条，满返 429）；待审记录在批准前零控制面权限，批准时仍强制经本机管理端核对公钥指纹（或通过 `auri device approve --request-id <ID>` 交互式终端输入 `"APPROVE"`）。
- **SC5（协议契约扩展与前端内核同步）**：`auriga-contract` 新增远程网关与待审配对强类型指令（请求与响应严格同名：`remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list`、`pairing_request_decide`）、`RemoteTlsProvisioningModeWire` 与 `PairingRequestStatusWire`（均带 `Unknown` 安全兜底）、向后兼容的 `HostStatusSnapshot` 扩展字段及配对码脱敏包装；同步更新 `contract.ts` 与 `@auriga/contract-client` 双向类型断言，保持 `v1` 既有样本零破坏兼容。
- **SC6（`auri remote` CLI、宿主停机集成与无头端到端闭环）**：交付 `auri remote status | enable | disable | pairing-code` 及 `auri device pending` / `auri device approve --request-id <ID>`，其中 `auri remote enable` 强制真实交互式终端（`stdin.is_terminal()`）回显监听地址、TLS 模式与 SPKI 指纹并要求精确键入 `"ENABLE"`（物理禁止 `--yes`/`--force`，非交互拒绝）；远程网关接入 `HeadlessHost` 五步停机；独立远程协议测试客户端（含 TLS 1.3 SPKI 固定验证器与中间人篡改拒绝）在隔离目录跑通“无头 CLI 开启远程 → 2A 在线提交待审与本机交互审批 → WSS 建连执行模拟 ACP 会话与审批 → `/blobs` 上传下载 → 撤销即时 `Goodbye` 断连与 `/blobs` 失效 → 热关闭释放端口”全链路闭环，且日志/诊断/错误零泄漏密钥、JWS 与配对令牌。
- **SC7（工作区依赖物理隔离与供应链合规）**：`auriga-remote-gateway` 工作区传递闭包严格仅含 `auriga-contract`；`auriga-platform` 与 `auriga-contract` 零 `tokio`/`rusqlite`/`tracing`；默认无头 `auri` 零 GUI 依赖；6 大桌面目标 `desktop-shell` 运行时闭包零 `MPL-2.0` / `option-ext`；全仓 `cargo deny check --locked` 零传染性许可、零未登记多版本冲突且无 `aws-lc-rs`/OpenSSL。

## What Changes

- 新增 `remote-gateway` 长期能力规格，定义 Direct TLS 1.3（`SelfSignedSpkiPinned` / `CustomCertificate`）热插拔启停、WSS 控制通道、设备 JWS 鉴权 `/api/access/v1/blobs` 上下行旁路以及 2A 短期配对窗口端点。
- 扩展 `device-trust`：为远程设备断言增加基于接入场景的作用域（`ws` / `blob`）与活跃 TLS 证书 SPKI 动态绑定校验，并增加有界短期配对请求队列与本机审批决策能力。
- 扩展 `client-protocol`：新增 6 类远程网关与待审配对管理强类型指令（同名请求与响应）、TLS 模式与配对请求状态安全枚举（含 `Unknown` 兜底）、向后兼容 `HostStatusSnapshot` 监听地址/SPKI 字段以及配对码脱敏包装，并同步导出 TypeScript 契约与 `@auriga/contract-client` 类型测试。
- 扩展 `host-daemon`：在 `HeadlessHost` 集成远程网关热启停与五步停机排空，交付 `auri remote status | enable | disable | pairing-code`（含 `enable` 强交互确认）及 `auri device pending` / `approve --request-id` 命令行支持，落地独立远程协议测试客户端端到端闭环。
- 桌面多节点远程客户端连接池（`RemoteNodePool`）、桌面多节点/配对界面及纯远程启动模式保留至后续 M4-3 变更实施。

## Capabilities

### New Capabilities

- `remote-gateway`: 免配证书 Direct TLS 1.3 热插拔纯协议远程网关（WSS 控制接入、设备 JWS 鉴权 `/api/access/v1/blobs` 上下行旁路与 2A 短期在线配对窗口）。

### Modified Capabilities

- `device-trust`: 强化远程断言接入作用域（`ws`/`blob`）与活跃 TLS SPKI 动态绑定校验，新增短期配对码窗口及有界待审队列管理。
- `client-protocol`: 新增远程网关管理与待审配对审批强类型指令、`HostStatusSnapshot` 远程状态扩展字段及配对码脱敏包装。
- `host-daemon`: 集成 `HeadlessHost` 远程热插拔与五步停机排空，交付 `auri remote` CLI（含强交互开启确认）及 `auri device pending` / `approve --request-id`。

## Impact

- **Rust 工作区**：修改 `Cargo.toml`、`Cargo.lock`、`deny.toml`（按需核对零未登记多版本）、`crates/contract`、`crates/control-plane`、`crates/remote-gateway`、`crates/host`；`auriga-remote-gateway` 继续严守工作区传递闭包仅依赖 `auriga-contract`（通过 `workspace_dependency_rules.rs` 门禁）；`auriga-platform` 与 `auriga-transcript` 保持核心逻辑稳定（仅复用已导出只读/路径原语）。
- **前端工作区**：重新生成 `clients/packages/contract-client/src/generated/contract.ts`，同步更新 `clients/packages/contract-client/src/index.ts`（如有需要）与 `clients/tests/contract-types.test.ts` 双向类型测试（不修改 `@auriga/desktop-workbench` UI，桌面多节点 UI 留待 M4-3）。
- **文档与规范**：本变更实施收尾阶段将在 `docs/architecture/decisions.md` 登记 `ADR-0021`（单端口 Direct TLS 1.3 远程网关、`/blobs` JWS 旁路与 2A 短期配对窗口架构），并同步更新 `docs/dependencies.md`、`docs/roadmap.md` 与 `README.md`；归档时合并至 `openspec/specs/` 与 `testing/suites/`。
- **跨里程碑依赖**：直接承接 M4-1 已落地的三平台密钥保管、持久化带签名信任账本与 `P256DeviceSignatureVerifier`；为 M4-3（桌面多节点远程连接与纯远程模式）提供可直接接入的无头 TLS 1.3/WSS/`/blobs`/配对服务器真源。

## Exploration

- **前置已确认决策落地对齐**：
  - **1A（单程 ES256 JWS 远程断言）**：复用 M4-1 `P256DeviceSignatureVerifier`，在 M4-2 中按连接类型严格隔离 `scope == "ws"`（WSS 首帧握手）与 `scope == "blob"`（`/api/access/v1/blobs` HTTP 请求头），并绑定当前活跃 TLS 证书（自签模式恒等于节点 SPKI 指纹，自定义证书模式取真实叶证书 SPKI 指纹）。
  - **2A（短期 `pairingToken` 在线提交待审 + 本机指纹确认）**：仅在用户通过 `remote_pairing_code` / `auri remote pairing-code` 显式打开配对窗口期间开放 `/api/access/v1/pair`；平时默认关闭并返回 404；提交后必须在本机管理端或交互式终端 `auri device approve --request-id` 核对公钥指纹并输入 `"APPROVE"` 后方可写入信任账本。
  - **M4-3 未决项保持隔离**：桌面首次启动默认模式及桌面多节点 UI 属于 M4-3，本变更不预先定案或假定。
- **术语表复核**：核对 `docs/glossary.md` 中的 `热插拔远程协议网关（Hot-Swappable Remote Gateway）`、`能力凭证令牌（CapabilityToken）` 与 `响应式通信三原语（Command / Watch / CursorStream）`，语义均与本变更设计完全对齐，无需变更术语表。
- **ADR 计划**：待本变更实施收尾（`WP5`）在 `docs/architecture/decisions.md` 登记 `ADR-0021`，记录单端口 TLS 1.3 Only + `ring` provider + `TlsIdentitySigner` 与 2A 短期配对窗口工程细节。
