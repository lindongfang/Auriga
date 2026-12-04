# Tasks

## 1. 远程栈供应链底座与跨端契约同步（WP1）

- [x] 1.1 WP1 在根 `Cargo.toml`、`Cargo.lock` 与 `deny.toml` 对齐锁定 `tokio`（补充 `net`/`io-util`）、`rustls`（固定 `ring`，禁用 `aws-lc-rs` 与 `tls12`）、`tokio-rustls`、`rustls-pki-types`、`rcgen`（`crypto`, `ring`）、`hyper`、`hyper-util`、`http`、`http-body-util`、`bytes`、`futures-util`、`tokio-tungstenite`、`tungstenite`、`der` 与 `ring`；联机拉齐 `ring 0.17.14` 引入的 `getrandom 0.2.17` 与 `windows-sys 0.52.x` 至缓存并在 `deny.toml` `[bans.skip]` 精确登记；完成判据：`cargo deny check --locked` 与 `cargo tree --workspace --duplicates --locked` 全绿，零 `aws-lc-rs`/OpenSSL/`MPL-2.0` 或未登记多版本冲突。
- [x] 1.2 WP1 在 `auriga-contract` 新增 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list`、`pairing_request_decide` 同名指令与响应、`RemoteTlsProvisioningModeWire` 与 `PairingRequestStatusWire`（含 `Unknown` 兜底）、全部 `Option` 字段带 `#[serde(default, skip_serializing_if = "Option::is_none")]` 的参数与 `HostStatusSnapshot` 扩展字段及 `RemotePairingCodeResult` 脱敏 `Debug` 包装，扩充 `wire_samples.json` 与契约单测，并同步 `ts_bindings` 至 `contract.ts` 与更新 `@auriga/contract-client` 及 `clients/tests/contract-types.test.ts` 双向类型断言；完成判据：`cargo test -p auriga-contract --locked` 与 `npm run check:web` 全绿通过 `PROT-016`、`PROT-017`。

## 2. 控制面上下文验签、2A 配对窗口与单次 `Hello` 衔接（WP2）

- [x] 2.1 WP2 在 `auriga-control-plane` 扩展 `DeviceSignatureVerifier::verify_with_context` 与 `P256DeviceSignatureVerifier`（强制校验 `ws`/`blob` 作用域及动态活跃 TLS 证书 SPKI，错域/错指纹不污染防重放滑窗）、`TrustGate::admit_remote_with_context` 与 `authorize_remote_blob_access`，并落地内存有界 `PendingPairingRegistry`（32B 随机 `pairingToken` 常量时间比对、滑窗防刷限流、分离 `Pending <= 8` 与独立 64 条有界轮询缓存、可配置 `AppConfig::min_pairing_ttl_seconds` 超界返回 `InvalidRequest` 校验、以及抽离 `device_approve_holding_lock` 防死锁并先落签名账本再转态）；同步更新 `Cargo.lock`；完成判据：`cargo test -p auriga-control-plane --locked` 通过 `TRST-005`、`TRST-006`。
- [x] 2.2 WP2 在 `auriga-control-plane` 落地 `RemoteGatewayPort` 窄端口、`ControlPlaneApp` 六类新指令编排与 `ops::command_durability` 穷举登记（`PairingRequestDecide` 为 `Persistent`、其余 5 类瞬态网关命令为 `Ephemeral`），并从 `ingress::serve_connection` 抽离复用循环落地 `ingress::open_pre_authenticated_channel`（入口校验版本并在登记 `ConnectionRegistry` 与 `subscribe_invalidations` 后立即二次复核 `check_grant_invalidation` 防撤销漏踢竞态），保持全部 `compile_fail` 边界并同步模块注释；完成判据：`cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` 全绿。

## 3. 免配证书 Direct TLS 1.3 纯协议远程网关（WP3）

- [x] 3.1 WP3 在 `auriga-remote-gateway` 实现 `TlsIdentitySigner` 窄端口、`SelfSignedSpkiPinned`（`rcgen::PublicKeyData` + `rcgen::SigningKey` 解包 65B 非压缩点与覆写 `subject_public_key_info()` + `rustls::sign::CertifiedKey` + `SingleCertAndKey` 复用节点不可导出私钥）与 `CustomCertificate`（PEM + `der` 严格提取叶证书 SPKI）、TLS 1.3 Only `ServerConfig`（固定 `ring`、禁 TLS 1.2），并保持 `auriga-remote-gateway` 工作区传递闭包仅依赖 `auriga-contract`；完成判据：`cargo test -p auriga-remote-gateway --locked && cargo tree -p auriga-remote-gateway --locked && cargo deny check --locked` 通过 `RMTG-001`、`RMTG-006`。
- [x] 3.2 WP3 在 `auriga-remote-gateway` 升级异步窄端口 `RemoteBackend` 并实现单端口 `hyper` HTTP/1.1 服务：`/api/access/v1/ws`（5s 握手超时、`256 KiB` 分配前硬上限、单次 `Hello` 与 Ping/Pong 心跳超时 `Goodbye(HeartbeatTimeout)`）、`/api/access/v1/blobs`（头鉴权预检 `authorize_blob_write` 返回 `BlobWriteTicket` 后再读流防 DoS、Range 区间下载与安全头、`16 MiB` 流式上传中止）、`/api/access/v1/pair` 短期窗口端点、非白名单路径 404/405 零静态网页与热插拔启停排空；同步更新 `Cargo.lock` 与网关单测；完成判据：`cargo test -p auriga-remote-gateway --locked` 通过 `RMTG-001`~`RMTG-005`。

## 4. 宿主装配、`auri remote` CLI 与远程全链路端到端测试（WP4）

- [x] 4.1 WP4 在 `auriga-host` 抽离无条件编译共用安全读写模块 `blob_read.rs` 供 `desktop/blob_protocol.rs` 与远程 `/blobs` 复用，实现 `HostRemoteBackend`、`RemoteGatewayController` 并在 `HeadlessHost` 接入热插拔开关与五步停机同步排空关闭（默认保持 `LocalOnlyDisabled`），并同步适配既有 `crates/host/tests/m3_desktop_shell.rs`（`HostStatusSnapshot` 新字段）与 `crates/host/tests/m4_keyvault_trust_and_pairing.rs`（`HostRemoteBackend` 签名）及更新 `Cargo.lock`；完成判据：`cargo test -p auriga-host --all-features --locked` 内部单元、停机排空及 `PV2` 全部六目标依赖规则通过。
- [x] 4.2 WP4 落地 `auri remote status | enable | disable | pairing-code`（含 `enable` 强制真实 `stdin.is_terminal()` 回显监听地址/TLS 模式/SPKI 指纹精确输入 `"ENABLE"`、成对 `--tls-cert`/`--tls-key` 校验及相对路径规范化、物理禁止 `--yes`/`--force`）及互斥模式 `auri device approve --request-id` / `device pending` CLI（保留并校验既有 `--device-id` 手动审批无回归），并在 `crates/host/tests/` 落地含真 TLS 1.3 SPKI 固定验证器的独立远程协议测试客户端与全链路端到端/安全负向/全链路脱敏测试及同步命令帮助文档；完成判据：`PV5`（`DAEM-017`、`DAEM-018` 与 `RMTG-001`~`RMTG-005` 宿主集成）全绿通过。

## 5. 架构文档同步与全仓基线校验（WP5）

- [x] 5.1 WP5 在 `docs/architecture/decisions.md` 登记 `ADR-0021`（单端口 Direct TLS 1.3 远程网关、`/blobs` JWS 旁路与 2A 在线配对窗口），同步更新 `docs/dependencies.md`、`docs/roadmap.md` 与 `README.md`，并执行全仓静态校验、依赖门禁与编译构建；完成判据：`npm run check && npm run build:rust` 与 `PV2` 全绿通过。

## 6. 集成验收与交付检视门禁（WP6）

- [ ] 6.1 WP6 锁定本地功能分支干净集成 `commit SHA`（确保 `1.1`~`5.1` 已完成并提交，本项保持未勾选交接），由不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行完成 `tests.md` 全量实测/环境边界记录及受控两步收敛检视；完成判据：全部阻断问题闭环、精简实测摘要回填 `plan.md` `Verification Results`，门禁全绿后在纯文档收尾 commit 勾选本项。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{remote-gateway,device-trust,client-protocol,host-daemon}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m4-remote-gateway-and-tls/` 并补齐相对链接层级及文档引用 → ③ 合并新增/修订用例至主归属 `testing/suites/{remote-gateway,device-trust,client-protocol,host-daemon}/tests.md`（并更新 `host-platform` 长期回归映射）与更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
