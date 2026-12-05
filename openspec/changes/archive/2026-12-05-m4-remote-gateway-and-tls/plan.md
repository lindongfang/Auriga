# Plan

## Execution Model

- 执行：主执行者统筹，后续在独立于起草 `tests.md` 的全新 `coder` 会话中按工作包合并顺序推进并完成各自单元测试、边界检查与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP5` 在本地功能分支 `feat/m4-remote-gateway-and-tls` 上按明确写范围串行/有序推进，避免多包同时改写 `Cargo.lock` 与根 `Cargo.toml`。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m4-remote-gateway-and-tls` 与 `npm run check:spec` 通过后，独立双视角 `reviewer` 按绑定 `[Lens-*]` 靶点审阅方案与用例并完成受控两步收敛后在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/contract/`, `clients/packages/contract-client/`, `clients/tests/`）率先锁定 M4-2 根工作区依赖（`tokio` net/io-util、`rustls`+`ring`、`tokio-rustls`、`rustls-pki-types`、`rcgen`、`hyper`、`hyper-util`、`http`、`http-body-util`、`bytes`、`futures-util`、`tokio-tungstenite`、`tungstenite`、`der`、`ring`），联机拉齐 `ring 0.17.14` 引入的 `getrandom 0.2.17` 与 `windows-sys 0.52.x` 至缓存并在 `deny.toml` `[bans.skip]` 精确登记，实证 `cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 零 `aws-lc-rs`/OpenSSL/未豁免多版本冲突，并落地 `auriga-contract` 6 类同名指令/响应、枚举兜底、全 `Option` 带 `#[serde(default, skip_serializing_if = "Option::is_none")]` 的状态扩展、配对码脱敏包装及前端类型同步；
- `WP2`（`Cargo.lock`, `crates/control-plane/`）依赖 `WP1`，扩展 `DeviceSignatureVerifier` / `P256DeviceSignatureVerifier`（`scope` 隔离与动态 `active_tls_spki_hex`，错域/错指纹不污染防重放滑窗）、`TrustGate::admit_remote_with_context` 与 `authorize_remote_blob_access`、2A `PendingPairingRegistry`（常量时间 `pairingToken` 核对、滑窗限流、`Pending <= 8` 与独立 64 条有界轮询缓存、可配置 `AppConfig::min_pairing_ttl_seconds` 超界返回 `InvalidRequest`、抽离 `device_approve_holding_lock` 先落签名账本再转态防死锁）、`RemoteGatewayPort` 窄端口、`ControlPlaneApp` 6 类指令编排与 `ops::command_durability` 穷举，以及 `ingress::open_pre_authenticated_channel` 单次 `Hello` 衔接（登记 `ConnectionRegistry` 后二次复核 `check_grant_invalidation` 防撤销漏踢竞态）；
- `WP3`（`Cargo.lock`, `crates/remote-gateway/`）在严守工作区传递闭包仅依赖 `auriga-contract` 的前提下，落地 `TlsIdentitySigner`、`SelfSignedSpkiPinned`（`rcgen::PublicKeyData` + `rcgen::SigningKey` 解包 65B 非压缩点与覆写 `subject_public_key_info()` + `CertifiedKey` + `SingleCertAndKey`）/ `CustomCertificate`（PEM + `der` 提取叶证书 SPKI）、TLS 1.3 Only `ServerConfig`、单端口 `hyper` HTTP/1.1 + WSS（`/api/access/v1/ws` 5s 握手超时、`256 KiB` 分配前硬上限、Ping/Pong 心跳超时 `HeartbeatTimeout`）、`/api/access/v1/blobs`（头鉴权预检 `authorize_blob_write` 返回 `BlobWriteTicket` 后再读流防 DoS、Range/`16 MiB` 硬上限）与 `/api/access/v1/pair` 短期窗口路由及单测；
- `WP4`（`Cargo.lock`, `crates/host/`）汇聚 `WP1`~`WP3`：抽离无条件编译的 `blob_read.rs` 供 `desktop/blob_protocol.rs` 与远程 `/blobs` 复用；实现 `HostRemoteBackend`、`RemoteGatewayController`、`HeadlessHost` 五步停机排空；同步适配 `m3_desktop_shell.rs`（`HostStatusSnapshot` 新字段）与 `m4_keyvault_trust_and_pairing.rs`（`HostRemoteBackend` 签名）；交付 `auri remote`（`status` / `enable` / `disable` / `pairing-code`，含 `enable` 强制真实交互终端回显 SPKI 输入 `"ENABLE"`、成对 `--tls-cert`/`--tls-key` 校验及相对路径规范化）与互斥模式 `auri device pending` / `approve --request-id` CLI，并在 `crates/host/tests/` 落地独立 SPKI 固定远程协议测试客户端与全链路集成/脱敏测试（含 `PV2` 全量六目标依赖门禁）；
- `WP5`（`docs/`, `README.md`）在 `WP4` 就位后登记 `ADR-0021`（免配证书 Direct TLS 1.3 单端口远程网关、`/blobs` JWS 旁路与 2A 在线配对窗口），同步更新 `docs/dependencies.md`、`docs/roadmap.md` 与 `README.md` 引用并运行全仓检查与构建；
- `WP6`（`openspec/changes/m4-remote-gateway-and-tls/{plan.md,tasks.md}`）锁定受测集成 `commit SHA`，交独立 `tester` 与双视角 `reviewer` 完成交付门禁闭环。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在根 `Cargo.toml`/`Cargo.lock`/`deny.toml` 对齐锁定 M4-2 TLS 1.3/HTTP/WSS 依赖（`rustls` 固定 `ring`、零 `aws-lc-rs`/OpenSSL/`MPL-2.0`，在 `deny.toml` `[bans.skip]` 精确登记 `getrandom 0.2.17` 与 `windows-sys 0.52.x`）；在 `auriga-contract` 新增 `remote_status` / `remote_enable` / `remote_disable` / `remote_pairing_code` / `pairing_requests_list` / `pairing_request_decide` 同名指令响应、`RemoteTlsProvisioningModeWire`、`PairingRequestStatusWire`、全 `Option` 带 `#[serde(default, skip_serializing_if = "Option::is_none")]` 的 `HostStatusSnapshot` 扩展与 `RemotePairingCodeResult` 脱敏 `Debug`，同步 `ts_bindings` 与 `@auriga/contract-client` 双向类型断言（`RMTG-006`、`PROT-016`、`PROT-017`、`SC5`、`SC7`） | none | coder | `Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/contract/`, `clients/packages/contract-client/`, `clients/tests/` | 依赖锁定与零未登记多版本门禁、新增强类型协议契约与 `v1` 兼容样本、TypeScript 同步与前端类型测试 | `cargo test -p auriga-contract --locked`、`npm run check:web`、`cargo deny check --locked` 与 `cargo tree --workspace --duplicates --locked` |
| WP2 | 扩展 `auriga-control-plane`：`DeviceSignatureVerifier::verify_with_context` 与 `P256DeviceSignatureVerifier`（隔离 `ws`/`blob` 作用域及动态 SPKI 绑定，错域/错指纹不污染防重放滑窗）、`TrustGate::admit_remote_with_context` 与 `authorize_remote_blob_access`、有界 2A `PendingPairingRegistry`（常量时间 `pairingToken` 核对、滑窗防刷限流、`Pending <= 8` 与独立 64 条轮询缓存、可配置 `AppConfig::min_pairing_ttl_seconds` 超界返回 `InvalidRequest`、抽离 `device_approve_holding_lock` 先落签名账本再转态）、`RemoteGatewayPort` 窄端口、`ControlPlaneApp` 6 类指令编排与 `ops::command_durability` 穷举，以及 `ingress::open_pre_authenticated_channel` 单次 `Hello` 直接发 `Welcome` 衔接（登记后复核 `check_grant_invalidation` 防撤销竞态）（`TRST-005`、`TRST-006`、`SC2`~`SC4`） | WP1 | coder | `Cargo.lock`, `crates/control-plane/` | 作用域与活跃 SPKI 验签、2A 配对窗口与审批队列、单次 `Hello` 预认证衔接及控制面单测 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| WP3 | 扩展 `auriga-remote-gateway`（严守工作区传递闭包仅依赖 `auriga-contract`）：落地 `TlsIdentitySigner`、`SelfSignedSpkiPinned`（`rcgen::PublicKeyData` + `rcgen::SigningKey` 解包 65B 非压缩点与覆写 `subject_public_key_info()` + `CertifiedKey` + `SingleCertAndKey`）与 `CustomCertificate`（PEM + `der` 提取叶证书 SPKI）、TLS 1.3 Only `ServerConfig`（禁 TLS 1.2）、单端口 `hyper` HTTP/1.1 + WSS（`/api/access/v1/ws` 5s 超时 + `256 KiB` 分配前硬上限 + Ping/Pong 心跳超时 `HeartbeatTimeout`）、`/api/access/v1/blobs`（头鉴权预检 `authorize_blob_write` 返回 `BlobWriteTicket` 后再读流/Range/`16 MiB` 流式硬上限）、`/api/access/v1/pair`、非协议路径 404/405 零静态网页与热插拔启停排空（`RMTG-001`~`RMTG-006`、`SC1`~`SC4`、`SC7`） | WP1 | coder | `Cargo.lock`, `crates/remote-gateway/` | TLS 1.3 Only 单端口纯协议网关实现、异步窄端口 `RemoteBackend` 及网关单测 | `cargo test -p auriga-remote-gateway --locked`、`cargo tree -p auriga-remote-gateway --locked` 与 `cargo deny check --locked` |
| WP4 | 在 `auriga-host` 汇聚落地：抽离无条件编译的 `blob_read.rs` 供 `desktop/blob_protocol.rs` 与远程 `/blobs` 复用；实现 `HostRemoteBackend`、`RemoteGatewayController`、`HeadlessHost` 五步停机同步排空关闭；同步适配 `m3_desktop_shell.rs` 与 `m4_keyvault_trust_and_pairing.rs` 测试夹具；交付 `auri remote`（`status` / `enable` / `disable` / `pairing-code`，含 `enable` 强制真实交互终端回显 SPKI 输入 `"ENABLE"`、成对 TLS 参数校验及相对路径规范化）与互斥模式 `auri device pending` / `approve --request-id` CLI；落地含真 TLS 1.3 SPKI 固定验证器的独立远程协议测试客户端与全链路端到端/安全负向/脱敏测试（`RMTG-001`~`RMTG-005`、`DAEM-017`、`DAEM-018`、`SC1`~`SC6`） | WP1, WP2, WP3 | coder | `Cargo.lock`, `crates/host/` | 宿主远程网关装配与停机集成、共用安全读切片模块、`auri remote`/`device pending` CLI 与远程全链路集成测试 | `cargo test -p auriga-host --all-features --locked` 与 `PV2`~`PV5` |
| WP5 | 在 `docs/architecture/decisions.md` 登记 `ADR-0021`（免配证书 Direct TLS 1.3 单端口远程网关、`/blobs` JWS 旁路与 2A 在线配对窗口），同步更新 `docs/dependencies.md`（登记 `rustls`/`tokio-rustls`/`rcgen`/`hyper`/`tokio-tungstenite` 等边界）、`docs/roadmap.md`（更新 M4-2 状态）与 `README.md` 引用，运行全仓检查与二进制构建（`RMTG-006`、`SC7`） | WP4 | coder | `docs/`, `README.md` | `ADR-0021` 与依赖/路线图/README 同步及全仓静态、编译与测试校验 | `npm run check && npm run build:rust` 与 `PV2` |
| WP6 | 锁定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 并行验收与检视，闭环全部发现并将精简结果写入 `plan.md` `Verification Results` 及在纯文档收尾 commit 勾选集成门禁任务（`RMTG-001`~`RMTG-006`、`TRST-005`~`TRST-006`、`PROT-016`~`PROT-017`、`DAEM-017`~`DAEM-018`） | WP5 | tester & reviewer | `openspec/changes/m4-remote-gateway-and-tls/plan.md`, `openspec/changes/m4-remote-gateway-and-tls/tasks.md` | 绑定单一 `commit SHA` 的验收/审阅闭环证据与纯文档收尾 commit | `npm run check:spec`、`npm run check`、`PV1`~`PV5` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先锁定全部 M4-2 密码学/TLS/HTTP/WS 依赖与 `[bans.skip]`，并同步跨端协议契约与 TS 类型 | `cargo test -p auriga-contract --locked && npm run check:web && cargo deny check --locked && cargo tree --workspace --duplicates --locked` |
| 2 | WP2 | 在控制面落地作用域/SPKI 上下文验签、2A 配对窗口与单次 `Hello` 预认证衔接 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 3 | WP3 | 实现零控制面依赖的 `auriga-remote-gateway` 单端口 TLS 1.3/WSS/`/blobs`/`/pair` 核心网关 | `cargo test -p auriga-remote-gateway --locked && cargo tree -p auriga-remote-gateway --locked && cargo deny check --locked` |
| 4 | WP4 | 汇聚宿主适配器、五步停机、`auri remote` CLI 与独立 SPKI 固定远程客户端端到端集成测试并跑通全量 `PV2` | `cargo test -p auriga-host --all-features --locked` 与 `PV2` |
| 5 | WP5 | 登记 `ADR-0021` 与同步治理文档，跑通全仓 `npm run check` 与 `npm run build:rust` | `npm run check && npm run build:rust` |
| 6 | WP6 | 锁定受测集成 `commit SHA` 后交独立 `tester` 与独立双视角 `reviewer` 完成交付门禁闭环 | `npm run check:spec && npm run check` 与 `PV1`~`PV5` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec` 与 `node testing/suites/verify-suite.mjs --change m4-remote-gateway-and-tls`（仓库根目录） | OpenSpec 增量结构、四列映射 100% 覆盖、相对链接、`WP ↔ tasks` 双向绑定与校验器 0 错误通过 |
| PV2 | `cargo test -p auriga-host --test workspace_dependency_rules --locked && cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked && cargo tree --locked --offline --duplicates && cargo deny check --locked`（仓库根目录） | `RMTG-006` 覆盖：`auriga-remote-gateway` 传递闭包仅含 `auriga-contract`、零 `aws-lc-rs`/OpenSSL/`MPL-2.0`、零新增未豁免多版本冲突、无头 `auri` 零 GUI 依赖、`cargo-deny` 0 错误 |
| PV3 | `cargo test -p auriga-contract --locked && npm run check:web`（仓库根目录） | `PROT-016`、`PROT-017` 覆盖：6 类同名指令/响应与旧版兼容、配对码 `Debug` 脱敏、`ts_bindings` 零漂移与 `@auriga/contract-client` 双向类型测试全绿 |
| PV4 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked && cargo test -p auriga-remote-gateway --locked`（仓库根目录） | `TRST-005`、`TRST-006`、`RMTG-001`~`RMTG-005` 核心控制面与网关单测（TLS 1.3/1.2 拒降级、SPKI 固定与篡改拒绝、单次 `Hello`/5s 超时/`256 KiB` 帧上限/心跳超时、`/blobs` 鉴权与 `16 MiB` 上限、2A 配对窗口与限流、`compile_fail` 边界）全绿 |
| PV5 | `cargo test -p auriga-host --all-features --locked` 与 `npm run check && npm run build:rust`（仓库根目录） | `DAEM-017`、`DAEM-018` 及全仓集成门禁通过（`auri remote` 强交互开启确认、独立 SPKI 固定远程客户端端到端会话/审批/`/blobs`/撤销踢出/`HostShutdown` 排空闭环及全链路零敏感信息泄漏） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 reviewer（Tech/Sec + Spec/QA） | `[Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Governance]` TLS 1.3 `ring` 无 `aws-lc-rs`/OpenSSL 与 `deny.toml` 多版本兼容、`auriga-remote-gateway` 仅依赖 `auriga-contract`、`TlsIdentitySigner` 与 `der` SPKI 提取、单次 `Hello` 衔接、WS `256 KiB` 与心跳超时、`/blobs` `scope` 隔离与 `16 MiB` 流式中断、2A 短期配对窗口限流与常量时间令牌比对、同名指令映射与 `tests.md` 防假阳性 | `verify-suite.mjs --change m4-remote-gateway-and-tls` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | R1 -> R2 (clean-pass)：R1（Tech/Sec `8d26f509` + Spec/QA `0d77c6db`）13 条发现已全部闭环（`closed`）；冷启动 R2（`c3bfa444`）复核通过（Exit ①，0 new blocker / 0 new major）；实施 FYI：WP1 核对 `tungstenite` 间接 `sha1`/`rand_core` 与 `deny.toml`、WP4 按 `design.md` 补齐 `logging.rs` 脱敏规则 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（R1 Tech/Sec `b88ccb0c` + Spec/QA `0d3f708d` + R2 冷启动 `3926ccad`） | `[Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、工作区与网关依赖闭包实证、TLS 1.3/SPKI 固定与端到端撤销排空资源清理、脱敏零泄漏与 `Verification Results` 证据真实性 | 全部有效高危问题达成受控两步收敛闭环 | passed | `R1 -> R2 (passed)`：基于基准 `d7d6c208` 经 R1 双视角检出 1 blocker / 1 major / 4 minor（`R1-TS-D01` 经 `cargo metadata`、`cargo tree` 与 `main` 前例实证撤回为 `closed (invalid)`；`R1-TS-D02`、`R1-TS-D03` 与 `R1-SQ-D03` 修复于 `12fa920d`）；原 R1 双视角（`b88ccb0c`、`0d3f708d`）确认高危全数闭环、独立测试人（`4463a98e`）增量复测全绿，冷启动 R2（`3926ccad`）裁定收敛出口 ① `0 new blocker / 0 new major — passed`（仅保留 2 项非阻断 minor：`R1-SQ-D01`、`R1-SQ-D02`） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：经正式编译的 `auri` CLI 二进制、`HeadlessHost`（含 `HostRemoteGatewayController`）与 `crates/host/tests/` 中使用真 TLS 1.3（`rustls` `ring` + 严格 SPKI 固定验证器，零宽松跳过校验）的独立远程协议测试客户端在隔离临时 `--data-dir` / `--log-dir` 与本地回环 `127.0.0.1:0` 随机端口上运行，完整验证“默认无外部监听 → `auri remote enable` 交互终端确认开启 → 2A 在线提交待审与 `auri device approve --request-id` → `/blobs` 上传 → 单次 `Hello` WSS 会话/流式/审批 → `/blobs` 下载 → 设备撤销实时 `Goodbye(DeviceRevoked)` 与 `/blobs` 失效 → `HostShutdown` 排空释放端口”。
- **数据隔离与边界**：测试使用 `keyvault_prefer_hardware = false`（Linux 测试在清理/显式设置环境变量两组用例中分别守卫未授权拒启与显式 `allow_linux_keyfile_fallback` 隔离行为），结束后停机并验证受管 ACP 进程树、网关连接任务与 `host.lock` 归零，全链路扫描日志/诊断/错误确保零泄漏。

## Risks

- **新增 TLS/HTTP/WS 栈传递依赖触发 `deny.toml` 冲突**：`rustls`/`rcgen`/`tungstenite` 可能间接引入重复版本或默认特性开启 `aws-lc-rs`。→ `WP1` 率先显式锁定 `default-features = false` 并运行 `cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 实证；若个别底层辅助包存在不可避免的代次差异，在评估必要性后按 `docs/dependencies.md` 与 `deny.toml` 严格论证处置。
- **单端口 `hyper` HTTP/1.1 升级 WSS 与心跳资源清理竞态**：WebSocket 升级后若未绑定连接级取消令牌，热关闭 `remote_disable` 或五步停机可能残留悬空连接任务。→ 所有接入网关的连接统一挂在 `RemoteGatewayController` 的子 `CancellationToken` 与 `JoinSet` 下，先触发 `Goodbye` 再排空 `JoinSet`。
- **自定义证书（`CustomCertificate`）叶证书 SPKI 提取边界**：不同 PEM 私钥格式（PKCS#8 vs SEC1 `EC PRIVATE KEY`）及含中继证书链需正确匹配。→ 借助 `rustls_pki_types::pem::PemObject` 统一解析常见私钥格式，使用 `der 0.8` 严格导航首张叶证书 `tbsCertificate.subjectPublicKeyInfo` 并在加载期验证公钥与私钥一致。

## Handoff

- **目标分支**：待开功能分支 `feat/m4-remote-gateway-and-tls`（基于当前最新 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m4-remote-gateway-and-tls/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：仅当编码前门禁在 `## Code Review` 标 `passed` 后，方可在**独立于起草 `tests.md` 的全新 `coder` 会话**按 `WP1`~`WP5` 推进；`coder` 勾选 `1.1`~`5.1` 并提交干净受测集成 `commit SHA`（保持 `6.1` 为 `- [ ]`）后，移交独立 `tester` 与独立 `reviewer` 并行验收和检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-TS-01 | reviewer `8d26f509` | blocker | pre-code | `ring 0.17.14` 依赖 `getrandom 0.2.17` 与 `windows-sys 0.52.x` 尚未入缓存且与根工作区 `0.61.2` 多版本冲突触发 `deny.toml` 失败 | pre-code | closed | 已补充 WP1 联机拉齐与 `deny.toml` `[bans.skip]`，原审阅者 `8d26f509` 复核确认闭环 |
| R1-TS-02 | reviewer `8d26f509` | blocker | pre-code | `rcgen 0.14` 无 `RemoteKeyPair`、`rustls::with_single_cert` 仅收静态私钥，且 `PublicKeyData::der_bytes()` 需返回 65B 非压缩 EC 点并覆写 `subject_public_key_info()` | pre-code | closed | 已更新为 `PublicKeyData` + `SigningKey` + `CertifiedKey` + `rustls::sign::SingleCertAndKey`，原审阅者 `8d26f509` 复核确认闭环 |
| R1-TS-03 | reviewer `8d26f509` | major | pre-code | `PUT /api/access/v1/blobs` 需先验 JWS 头鉴权再读入最大 `16 MiB` 请求体以防未认证内存/流消耗 DoS | pre-code | closed | 已补充 `RemoteBackend::authorize_blob_write` + `BlobWriteTicket` 预检及 `RMTG-004` 断言，原审阅者 `8d26f509` 复核确认闭环 |
| R1-TS-04 | reviewer `8d26f509` | major | pre-code | `pairing_request_decide(Approve)` 若调用 `device_approve` 会同线程重入 `TrustGate` 账本锁致死锁，且已审结记录挤占 `Pending <= 8` 槽位 | pre-code | closed | 已拆出 `device_approve_holding_lock`（先落签名账本再转态）并分离 `Pending <= 8` 与 64 条轮询缓存，原审阅者 `8d26f509` 复核确认闭环 |
| R1-TS-05 | reviewer `8d26f509` | major | pre-code | `open_pre_authenticated_channel` 注册通道前设备被吊销存在订阅空窗，且未明确复用 `serve_connection` 消息循环 | pre-code | closed | 已明确登记 `ConnectionRegistry` 与 `subscribe_invalidations` 后二次复核 `check_grant_invalidation` 并抽离共用循环，原审阅者 `8d26f509` 复核确认闭环 |
| R1-TS-06 | reviewer `8d26f509` | major | pre-code | `device_pairing_code` 下限 30s 与 `TRST-006` 短期过期窗口测试（`sleep`）冲突 | pre-code | closed | 已增加可配置 `AppConfig::min_pairing_ttl_seconds`（默认 30、测试注入 1s，不开放 wire/CLI 越权），原审阅者 `8d26f509` 复核确认闭环 |
| R1-TS-07 | reviewer `8d26f509` | minor | pre-code | `CustomCertificate` 相对路径校验未显式规范化且 `HostStatusSnapshot` 新增 `Option` 字段缺失 `skip_serializing_if` | pre-code | closed | 已在 `design.md`/`tasks.md` 补充 `std::fs::canonicalize` 后再校验存在性与可读性及 `skip_serializing_if` 对齐，原审阅者 `8d26f509` 复核确认闭环 |
| R1-SQ-01 | reviewer `0d77c6db` | blocker | pre-code | `WP1`/`WP3` Verify 要求提前运行 `auriga-host` 内的完整 `PV2`，在中间阶段会因未同步 `HostStatusSnapshot`/命令匹配而编译阻塞 | pre-code | closed | 已在 `plan.md` 将 `WP1`/`WP3` Verify 改为工作区/局部 `cargo deny` + `cargo tree`，全量 `PV2` 保留至 `WP4`+，原审阅者 `0d77c6db` 复核确认闭环 |
| R1-SQ-02 | reviewer `0d77c6db` | blocker | pre-code | `auri device approve` 与既有 `--device-id --role --pubkey` 必选参数的组合及排他语义未定义 | pre-code | closed | 已在 `specs/host-daemon/spec.md`、`design.md`、`tests.md` 定义互斥模式与拒绝逻辑并保留手工模式无回归，原审阅者 `0d77c6db` 复核确认闭环 |
| R1-SQ-03 | reviewer `0d77c6db` | major | pre-code | 配对窗口 TTL 越界（如 `<30s`/`>600s`）返回错误码不明确且与 `TRST-006` 等待冲突 | pre-code | closed | 已明确返回 `InvalidRequest` 并与 `R1-TS-06` 统一 `min_pairing_ttl_seconds` 可配置下限及写入 `TRST-006`/`RMTG-005`，原审阅者 `0d77c6db` 复核确认闭环 |
| R1-SQ-04 | reviewer `0d77c6db` | major | pre-code | `RemoteGatewayPort` 调用后与现有异步架构阻塞边界、`tauri` 无关夹具 `m3_desktop_shell.rs`/`m4_keyvault_trust_and_pairing.rs` 适配遗漏 | pre-code | closed | 已修正 `DAEM-017` 为 `HeadlessHost::start` 并保留 Linux 未授权对照及补充 `WP4` 夹具适配清单，原审阅者 `0d77c6db` 复核确认闭环 |
| R1-SQ-05 | reviewer `0d77c6db` | major | pre-code | `RMTG-002`~`RMTG-004`、`TRST-005`、`DAEM-017`~`DAEM-018` 与 `design.md` 的 `HostStatusSnapshot` 新增 `Option` 注解局部测试样本不足 | pre-code | closed | 已补充 `tests.md` 具体错误码/状态/并发时序/`pollToken` 脱敏/不污染防重放窗断言，原审阅者 `0d77c6db` 复核确认闭环 |
| R1-SQ-06 | reviewer `0d77c6db` | minor | pre-code | `WP1` `Option` 字段 `skip_serializing_if` 兼容细则与 `WP4` `auri device approve --help` 同步验证缺少对应文字记录 | pre-code | closed | 已修正 `RMTG-002` 笔误与动态 `actual_request_id`，并补齐 `skip_serializing_if` 与 `--help` 核验要求，原审阅者 `0d77c6db` 复核确认闭环 |
| R1-TS-D01 | R1 Tech/Sec (`b88ccb0c`) | blocker | `d7d6c208` | 质疑 `rcgen 0.14.10 -> yasna 0.6.0` 引入 `bit-vec 0.9.1` 与既有 `0.10.2` 冲突会导致 `cargo deny` 失败 | — | closed (invalid) | `cargo tree -i bit-vec@0.9.1 --target all --all-features --locked` 为空、`yasna@0.6.0` 仅启用 `default,std,time`（`bit-vec?/std` 未激活）且与 `main` 既有 `serde_with -> jiff@0.2.46` 同理；原审阅人 `b88ccb0c` 正式确认撤回关闭（最终仍以 CI `cargo-deny` 实跑收口） |
| R1-TS-D02 | R1 Tech/Sec (`b88ccb0c`) | major | `d7d6c208` | `crates/remote-gateway/src/server.rs` `handle_ws_upgrade` 使用裸 `tokio::spawn`，WS 任务未纳入 `supervisor_task` `JoinSet`，`shutdown_and_drain` 可能在发送 `Goodbye(HostShutdown)` 前提前返回 | `12fa920d` | closed | 已抽出 `serve_accepted_tls_connection` 将 `ws_handle` 发送至 `supervisor_tx`（`GatewayConnContext` 不持有发送端），新增 `ws_shutdown_and_drain_supervises_upgraded_ws_tasks`；原 R1 `b88ccb0c`、测试人 `4463a98e` 与 R2 `3926ccad` 确认关闭 |
| R1-TS-D03 | R1 Tech/Sec (`b88ccb0c`) | minor | `d7d6c208` | `ControlPlaneApp::pairing_request_decide` 在 `.await` `device_approve_holding_lock` 后再调用 `mark_decided`，跨 TTL 或同设备重提竞态时可能已写库却返回 `InvalidRequest` | `12fa920d` | closed | `PendingPairingRegistry` 新增 `finalize_approved_decision` 使用锁前快照落入已裁决轮询缓存并补充跨 TTL 回归测试；原 R1 `b88ccb0c`、测试人 `4463a98e` 与 R2 `3926ccad` 确认关闭 |
| R1-SQ-D01 | R1 Spec/QA (`0d3f708d`) | minor | `d7d6c208` | `m4_remote_gateway_and_tls` 与 `server.rs` 尚缺建连后二次 `Hello`、WS 自报 `LocalWorkbench`/`LocalAdminCli`/`Unknown`/`None`、`262144`B 及多分片超 `256 KiB` 在线注入探针（生产防线与单测已覆盖） | — | open | Spec/QA 审阅人 `0d3f708d` 判定为非阻断 `minor`（`0 blocker / 0 major` 放行），留待后续增量补充 |
| R1-SQ-D02 | R1 Spec/QA (`0d3f708d`) | minor | `d7d6c208` | `daem_017` 中 `enable`、`pairing-code`、`disable`、`pending` 走 Rust 公共辅助入口而非逐一子进程 `auri` CLI 调用（参数/TTY/JSON 边界已有子进程与集成覆测） | — | open | Spec/QA 审阅人 `0d3f708d` 判定为非阻断 `minor`（`0 blocker / 0 major` 放行），留待后续扩展 |
| R1-SQ-D03 | R1 Spec/QA (`0d3f708d`) | minor | `d7d6c208` | `README.md` 第 13/16 行仍写过时的 `17 类强类型指令` 且 `auri` 摘要遗漏 `device`、`remote` 子命令 | `12fa920d` | closed | 已按 `CommandPayload`（26 类）及 `auri` 真实子命令面同步更新 `README.md`，原 Spec/QA `0d3f708d` 与 R2 `3926ccad` 确认关闭 |

## Verification Results

- 受测版本：`12fa920deb6e82f6348ca6bad8103f19f3a9c054`（分支 `feat/m4-remote-gateway-and-tls`）
- 执行者与环境：独立 `tester`（`4463a98e-cb83-4f96-aa9c-ce6e2ad9fe23`），Windows 11 `x86_64-pc-windows-msvc` / PowerShell 5.1 / Node `>=22.12.0`（原始日志位于 `.gitignore` 忽略目录 `testing/runs/m4-remote-gateway-and-tls/`）
- 验证命令及退出码：`node testing/suites/verify-suite.mjs --change m4-remote-gateway-and-tls`（0）、`npm run check`（0：`check:spec` 12 passed + 11 archived + 11 套件 134 用例，`check:web` 10 node + 27 Vitest + Vite + Playwright Chromium/WebKit 16/16，`check:rust` `fmt --check` / `clippy -D warnings` / workspace 全测试与 13 条 `compile_fail` doctest 全绿）、`npm run build:rust`（0）、`workspace_dependency_rules` 默认与 `--features desktop-shell`（均 0：8+8 passed）、`cargo test -p auriga-remote-gateway --locked`（0：6/6 passed）、`cargo test -p auriga-control-plane --locked`（0：46/46 + 1+13 doctest）、`cargo test -p auriga-host --test m4_remote_gateway_and_tls --locked`（0：7/7）、`cargo test -p auriga-host --test m4_keyvault_trust_and_pairing --locked`（0：4/4）、`cargo tree -p auriga-remote-gateway --locked`（0），以及本机安装 `cargo-deny 0.22.3` 后在 `12fa920d` 树补跑的 `cargo deny --locked check -s`（0：`advisories ok / bans ok / licenses ok / sources ok`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| RMTG-001 | tester (Windows) | 12fa920 | pass | `auriga-remote-gateway::tls::tests::rmtg_001_*` 与 `m4_remote_gateway_and_tls::rmtg_001_lifecycle_*` 实测全绿（默认关闭、TLS 1.3 自签与自定义 PEM SPKI 固定、TLS 1.2 拒连、热关闭端口释放） |
| RMTG-002 | tester (Windows) | 12fa920 | pass | `server::tests::rmtg_002_to_005_*`、`ws_shutdown_and_drain_supervises_upgraded_ws_tasks` 与 `m4_remote_gateway_and_tls::{rmtg_002_wss_*,rmtg_005_no_static_web_assets_*}` 实测全绿 |
| RMTG-003 | tester (Windows) | 12fa920 | pass | `auriga-remote-gateway`（6/6）与 `m4_remote_gateway_and_tls`（7/7）实测全绿（超 256 KiB、5s 握手超时、跨协议版本、`ClientKind` 越权自报与角色交叉拦截） |
| RMTG-004 | tester (Windows) | 12fa920 | pass | `server::tests::rmtg_002_to_005_*` 与 `m4_remote_gateway_and_tls::rmtg_003_blobs_*` 实测全绿（头预检先行、16 MiB 流式/Chunked 413、Range 206/416、SVG/HTML 降级、重放与撤销 401） |
| RMTG-005 | tester (Windows) | 12fa920 | pass | `server::tests::rmtg_002_to_005_*`、`m4_remote_gateway_and_tls::rmtg_004_2a_pairing_*` 与 `trst_006` 实测全绿（404 未开窗/过期、8 KiB 413、常量时间 401、队列/滑窗 429 与轮询转态） |
| RMTG-006 | tester + local (Windows) | 12fa920 | pass | `workspace_dependency_rules`（默认与 `desktop-shell` 8/8）、`cargo tree --duplicates`、`cargo tree -p auriga-remote-gateway`、`clippy -D warnings` 与本机补跑 `cargo deny --locked check -s`（`cargo-deny 0.22.3`，`advisories ok / bans ok / licenses ok / sources ok`，0 errors，12 notes 精确对应 `deny.toml` 既有 `skip`，实证 `bit-vec@0.9.1` 未激活）全部通过（日志 `testing/runs/m4-remote-gateway-and-tls/pv2-cargo-deny.log`） |
| TRST-005 | tester (Windows) | 12fa920 | pass | `m4_trust_tests::trst_005_scope_isolation_dynamic_spki_and_no_replay_pollution` 实测通过（`ws`/`blob` 隔离、自定义 SPKI 动态匹配与失败请求不污染防重放滑窗） |
| TRST-006 | tester (Windows) | 12fa920 | pass | `m4_trust_tests::trst_006_pairing_window_bounded_queue_rate_limit_and_pre_auth_channel`（含 `finalize_approved_decision` 跨 TTL 竞态断言）实测通过 |
| PROT-016 | tester (Windows) | 12fa920 | pass | `auriga-contract` `prot_016_remote_gateway_and_pairing_contracts_roundtrip_compat_and_redaction` 等 19/19 通过（6 类同名指令、v1 兼容、`Debug` 脱敏与零新外部运行时依赖） |
| PROT-017 | tester (Windows) | 12fa920 | pass | `ts_bindings::generated_typescript_contract_is_up_to_date` 与 `npm run check:web` 全绿（含 27 Vitest 与 Playwright 双内核 16/16） |
| DAEM-017 | tester (Windows) | 12fa920 | pass | `m4_remote_gateway_and_tls::daem_017_cli_remote_and_device_approve_guards` 与 `m4_keyvault_trust_and_pairing`（4/4）实测通过 |
| DAEM-018 | tester (Windows) | 12fa920 | pass | `m4_remote_gateway_and_tls::daem_018_host_shutdown_drains_remote_wss_and_zero_secret_leakage` 实测通过（全链路闭环、五步停机排空与轮转日志零泄漏） |

- 未执行项与已知限制：macOS 与 Linux（含无桌面密钥环环境）真机及 CI 实跑需在 PR 多平台 CI 中完成；本机 `cargo deny --locked check -s`（`cargo-deny 0.22.3`）已补跑通过（退出码 `0`）；另额外点名回归 `PROT-004` 与 `WKBN-009`（Chromium + WebKit）已在 `npm run check` 中全绿通过。
- 问题关闭依据：R1 Tech/Sec（`b88ccb0c`）正式关闭 `R1-TS-D01` (`closed (invalid)`)、`R1-TS-D02` (`closed`)、`R1-TS-D03` (`closed`)；R1 Spec/QA（`0d3f708d`）正式关闭 `R1-SQ-D03` (`closed`) 并确认 `R1-SQ-D01`/`R1-SQ-D02` 为非阻断 `minor`；独立测试人（`4463a98e`）在 `12fa920d` 增量复测零发现全绿；冷启动 R2（`3926ccad`）对 `12fa920d` 与全部 `[Lens-*]` P0 必查点达成收敛出口 ① `passed`（0 new blocker / 0 new major）。
