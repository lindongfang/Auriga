# Tasks

## 1. 三平台密钥保管原语与供应链底座（WP1）

- [x] 1.1 WP1 在根 `Cargo.toml`、`Cargo.lock` 与 `deny.toml` 对齐引入 `p256`（`0.14`）、`zeroize`（`1.9`）、`base64`（`0.23.1`）及 `windows-sys`（`Win32_Security_Cryptography`），确保零新增多版本冲突、零传染性许可与 `auriga-platform` 零 `tokio`/`rusqlite`/`tracing` 传递依赖；完成判据：`PV2`（`workspace_dependency_rules`、`cargo tree --duplicates` 与 `cargo deny check --locked`）全绿。
- [x] 1.2 WP1 在 `auriga-platform` 新增 `keyvault` 模块落地三平台节点与设备 P-256 密钥保管（Windows TPM/CNG 优先 + DPAPI 隔离路径并清零 `pbData`、macOS Security.framework/Keychain 与隔离存储、Linux 无 Shell `secret-tool` `stdin`/EOF 3s 超时与默认拒启/显式 `O_NOFOLLOW` + `0600` 降级校验及 `secret_tool_override` 桩支持）、统一 `DegradedKeyFile` 级别、SPKI/`nodeId`/指纹派生、`rotate_node_key` 与 `zeroize` 清零及脱敏单测（含物理硬件 `#[ignore]` 探针）并同步模块文档注释；完成判据：`cargo test -p auriga-platform --locked` 全绿通过 `PLAT-017`、`PLAT-018`、`PLAT-019`。

## 2. 协议契约扩展与前端类型同步（WP2）

- [x] 2.1 WP2 在 `auriga-contract` 新增 `device_list`、`device_approve`、`device_revoke` 强类型指令与同名响应（`CommandResponse::DeviceList / DeviceApprove / DeviceRevoke`）、`WatchTopic::PairedDevices`、`KeyProtectionLevel`（`DegradedKeyFile` + `Unknown` 兜底）、向后兼容的 `HostStatusSnapshot` / `HostDoctorSummary` 扩展字段及 `PairedDeviceSummary.public_key_fingerprint`，为 `DeviceAssertion` 实现脱敏 `Debug` 包装，扩充 `wire_samples.json` 与契约单测，并执行 `AURIGA_UPDATE_TS_BINDINGS=1` 同步 `contract.ts` 与更新 `@auriga/contract-client` 映射及 `clients/tests/contract-types.test.ts` 正反双向类型断言；完成判据：`cargo test -p auriga-contract --locked` 与 `npm run check:web` 全绿通过 `PROT-014`、`PROT-015`。

## 3. 持久化信任账本、ES256 JWS 验签与控制面编排（WP3）

- [x] 3.1 WP3 扩展 `auriga-control-plane` `ControlStore` 对象安全原子签名事务端口（`TrustRecordSignFn`、`approve_or_repair_device_record`、`revoke_paired_device_record`）与 `InMemoryControlStore` 语义对等实现，落地 `NodeKeySigner` 窄端口、定界规范化账本签名、启动逐条验签与离线篡改告警计数，以及 `P256DeviceSignatureVerifier`（ES256、`iss`/`aud`/64-hex `spki` 绑定、防溢出 ±60s 时间窗与后置有界 `(deviceId, jti)` 滑窗防重放）；同步更新 `Cargo.lock`；完成判据：`cargo test -p auriga-control-plane --locked` 全绿通过 `TRST-001`~`TRST-003`、`CSTR-008` 控制面单测。
- [x] 3.2 WP3 在 `auriga-control-plane` 实现 `device_list`/`device_approve`/`device_revoke` 编排（仅 `LocalOwner`/`LocalAdmin`、`trust_write_lock` 串行化“落库 → `TrustGate::apply_persisted_device_record` 单调代际守卫更新 → `AuthInvalidationEvent` `Goodbye` 广播 → `WatchTopic::PairedDevices` 推送”），在 `ingress/session.rs` 将 `PairedDevices` 纳入增量推送循环，扩展状态/诊断快照注入密钥保护与篡改计数，并保持全部 `compile_fail` 文档防伪造边界与同步模块注释；完成判据：`cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` 全绿通过 `TRST-004`。

## 4. 宿主装配、`auri device` CLI 与备份恢复衔接（WP4）

- [x] 4.1 WP4 在 `auriga-host` 实现 `SqliteControlStore` 持久化信任账本事务方法，将 `HeadlessHost` 接入平台节点密钥保管、确定性 `nodeId` 派生、账本启动验签与 `P256DeviceSignatureVerifier`（保持外部端口关闭），落地 Linux 显式降级授权接口（`auriga.toml` `[security]` / `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` / `--allow-linux-keyfile-fallback`），并将 `auri backup restore`（新增 `restore_backup_with_policy_and_terminal` 与 `keys/` 保护路径）与 `auri doctor` 衔接至真实节点密钥指纹与保护状态，同步更新 `Cargo.lock` 与既有集成测试夹具；完成判据：`cargo test -p auriga-host --all-features --locked` 通过 `CSTR-008` 与 `DAEM-016`。
- [x] 4.2 WP4 落地 `auri device list | approve | revoke` CLI（支持在线 IPC 与离线 `host.lock` 双路径，强制 `stdin.is_terminal()` 回显公钥指纹并精确输入 `"APPROVE"`，物理禁止 `--yes`/`--force`，提供 `approve_device_with_policy_and_terminal` 及离线锁互斥入口）及全链路端到端/脱敏测试（在线撤销主动发 `Goodbye`、重配对失效、日志/诊断/错误零私钥与断言泄漏）并同步帮助说明；完成判据：`PV5`（`DAEM-015`、`DAEM-016`、`TRST-001`~`TRST-004`）通过。

## 5. 架构文档同步与全仓基线校验（WP5）

- [x] 5.1 WP5 在 `docs/architecture/decisions.md` 登记 `ADR-0020`（固化 `1A` ES256 JWS 认证与 `2A` 配对交互模型），同步更新 `docs/dependencies.md` 与 `docs/roadmap.md`，按需在 `.github/workflows/ci.yml` 的 `ubuntu-latest` 无桌面密钥环 CI 步配置显式 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK: "1"`，并执行全仓静态检查、依赖检查与编译构建；完成判据：`npm run check && npm run build:rust` 与 `PV2` 全绿通过（物理安全硬件受限探针记 `not-run`）。

## 6. 集成验收与交付检视门禁（WP6）

- [x] 6.1 WP6 锁定本地功能分支干净集成 `commit SHA`（确保 `1.1`~`5.1` 已完成并提交，本项保持未勾选交接），由不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行完成 `tests.md` 全量实测/环境边界记录及受控两步收敛检视；完成判据：全部阻断问题闭环、精简实测摘要回填 `plan.md` `Verification Results`，门禁全绿后在纯文档收尾 commit 勾选本项。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{device-trust,host-platform,client-protocol,control-store,host-daemon}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m4-keyvault-trust-and-pairing/` 并补齐相对链接层级及文档引用 → ③ 合并新增/修订用例至主归属 `testing/suites/{device-trust,host-platform,client-protocol,control-store,host-daemon}/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
