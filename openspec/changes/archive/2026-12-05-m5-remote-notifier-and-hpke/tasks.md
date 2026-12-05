# Tasks

## 1. 协议契约与密码学依赖准入（WP1）

- [x] 1.1 WP1 在根 `Cargo.toml`、`Cargo.lock`、`deny.toml` 与 `crates/{control-plane,host}/Cargo.toml` 中按最小特性锁定纯 Rust RFC 9180 HPKE 依赖 `hpke = "0.15.2"`，保持 `auriga-contract` 零新运行时依赖与 `auriga-remote-gateway` 零新增依赖；完成判据：`cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 通过且零 `aws-lc-rs`/OpenSSL/`MPL-2.0` 运行时污染
- [x] 1.2 WP1 在 `crates/contract/src/lib.rs` 落地 `AttentionDigestPlaintext`、`AttentionDigestEnvelope.revision`、`push_target_register` / `push_target_unregister` 强类型指令与脱敏 `Debug`、`PairedDeviceSummary` 可选脱敏绑定摘要与特性协商常量，同步更新 `wire_samples.json`、`contract.ts` 与 `clients/tests/contract-types.test.ts` 双向类型断言；完成判据：`cargo test -p auriga-contract --locked`（含 `ts_bindings`）与 `npm run check:web` 全绿

## 2. `control.db` Schema v5 迁移、随机路由与级联撤销（WP2）

- [x] 2.1 WP2 在 `crates/control-plane/src/ports/control_store.rs`、`crates/host/src/control_store.rs` 与 `crates/control-plane/src/{m2_tests,m4_trust_tests,tests}.rs` 落地 `control.db` v4 -> v5 在线备份单事务只前进迁移（`push_targets` 签名表）、`InMemoryControlStore::new()` 升级至 v5、事务内设备校验、`FaultyControlStore`/`FailOnApproveStore`/`tests.rs` `schema_version: 5` 适配及与 `SqliteControlStore` 语义一致的增删查、撤销/跨角色重配对级联与跨机身份轮转清空实现（含 `backup.rs` 核对）；完成判据：`cargo test -p auriga-host --lib control_store --locked` 与控制面端口一致性单测全绿
- [x] 2.2 WP2 在 `crates/control-plane/src/domain/{trust,ops}.rs`、`crates/control-plane/src/app/mod.rs` 与 `crates/host/src/device_cli.rs` 落地移动客户端自属 `push_target_register` / `push_target_unregister`（`trust_write_lock` 串行并发防护与 `CommandDurability::Persistent`）、`getrandom` 随机不透明 `pt_<32hex>`、节点签名/启动验签与孤儿篡改计数、客户端/中继/跨角色重配对同事务级联撤销、`device_cli.rs` `PairedDeviceSummary` 字面量适配及移除 M4 占位 SHA-256 派生；完成判据：`cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib control_store --locked` 全绿

## 3. 差分静默抑制与 256B 定长 HPKE + AAD 推送流（WP3）

- [x] 3.1 WP3 新增 `crates/control-plane/src/domain/hpke_digest.rs` 与 `domain/attention.rs` 并联动 `session_hub.rs`/`app/mod.rs`/`ingress/session.rs`（含 `tests.rs`），落地 `256B` 定长填充与超长确定性裁剪、`Zeroizing`、绑定 `(nodeId, pushTargetId, revision, urgency)` AAD 的 RFC 9180 HPKE Base 加密、待决审批/异常终态差分状态机（单一原子 `transition_session_failed`、硬删除清零与 `subscribe_with_snapshot()` 原子订阅采样）、按 `notifier_scope_id` 过滤的专属 `WatchTopic::AttentionDigest` 订阅任务（`has_active_badge` 防漏消角标与定向唤醒）及 `Welcome.acceptedFeatures` 交集协商；完成判据：`cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-control-plane --doc --locked`（含内部单向分层与 `compile_fail` doctest）全绿

## 4. CLI 完善、日志脱敏与无头端到端全链路验收（WP4）

- [x] 4.1 WP4 完善 `crates/host/src/bin/auri.rs`（`run_device_list` 人类可读文本模式）与 `crates/host/src/device_cli.rs` 对推动绑定状态的脱敏展示、`logging.rs` 对 `hpkePublicKeyB64` 等敏感键名脱敏规则、`runtime.rs` 启动加载验签衔接与 `m2_lifecycle_external_backup.rs`/`m4_keyvault_trust_and_pairing.rs` 夹具适配，并新增 `crates/host/tests/m5_remote_notifier_and_hpke.rs` 覆盖双中继交叉隔离、真实 HPKE 客户端解密、桌面抢批 `alert -> silent`、AAD 篡改/重放拒解密、静默抑制零帧计数、撤销停发、跨机清空及全目录日志脱敏扫描；完成判据：`cargo test -p auriga-host --all-features --locked` 与 `PV2` 依赖闭包门禁全绿

## 5. 文档同步、`ADR-0024` 登记与全仓验证（WP5）

- [x] 5.1 WP5 在 `docs/architecture/decisions.md` 顺延登记 `ADR-0024`（记录 `ADR-0007` 跨端演进策略复评、RFC 9180 HPKE 与定长 AAD 规范及 v5 级联撤销）并互链修订 `ADR-0007`，同步 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md` 与 `README.md`；完成判据：`npm run check`、`npm run build:rust` 与 `cargo deny check --locked` 全绿并提交本地集成 `commit SHA`

## 6. 集成验收、交付检视与归档收尾（WP6）

- [x] 6.1 WP6 锁定受测集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 完成集成交付门禁闭环并回填 `plan.md` `Verification Results`；完成判据：全部必需用例通过、高危问题闭环、`npm run check:spec` 与 `npm run check` 全绿

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁使用任务复选框或裸跑 `openspec archive`）：① 将 4 份增量规范同步合并至 `openspec/specs/{client-protocol,control-store,device-trust,host-daemon}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-05-m5-remote-notifier-and-hpke/` 并修正相对链接层级与外部引用 → ③ 按单一主归属能力将新增用例合入 `testing/suites/{client-protocol,control-store,device-trust,host-daemon}/tests.md` 并追加 `Source definitions` 与更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确保全绿。
