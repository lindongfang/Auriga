# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包合并顺序在独立 worktree（`d:\Project\Auriga\.worktrees\m5-remote-notifier-and-hpke`，分支 `feat/m5-remote-notifier-and-hpke`）推进实施并完成各自单元测试与边界检查；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行验收与检视。
- 隔离：编码前用例编写、编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承开发对话的独立子会话；Rust 构建与测试统一显式隔离 `$env:CARGO_TARGET_DIR = "d:\Project\Auriga\.target-wt\m5-remote-notifier-and-hpke"`，与并行推进的 `#268`/`#269`/`#273`/`#274` 零写范围冲突。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m5-remote-notifier-and-hpke` 与 `npm run check:spec` 通过后，独立双视角 `reviewer` 按绑定 `[Lens-*]` 靶点审阅方案与用例并完成受控两步收敛后在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/contract/`, `crates/control-plane/Cargo.toml`, `crates/host/Cargo.toml`, `clients/packages/contract-client/`, `clients/tests/`）率先锁定纯 Rust RFC 9180 HPKE 依赖 `hpke = "0.15.2"`（`alloc`, `getrandom`, `nistp`, `chacha`）并通过全仓依赖冲突与许可证门禁；同时落地 `auriga-contract` 的 `AttentionDigestPlaintext`、`AttentionDigestEnvelope.revision`、`push_target_register`/`push_target_unregister` 强类型指令、`PairedDeviceSummary` 可选脱敏扩展、特性常量与 TS 契约/双向类型断言。
- `WP2`（`crates/control-plane/src/ports/control_store.rs`, `crates/control-plane/src/domain/{trust,ops}.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/{m2_tests,m4_trust_tests,tests}.rs`, `crates/host/src/{control_store,backup,device_cli}.rs`）依赖 `WP1`，升级 `control.db` 至 `v5`（在线备份只前进迁移 `push_targets` 签名表 + 跨机身份轮转清空）、落地 `ControlStore` 与 `InMemoryControlStore` 语义一致的推送绑定端口（含 `FaultyControlStore`/`FailOnApproveStore`/`tests.rs` `schema_version: 5` 适配及 `device_cli.rs` `PairedDeviceSummary` 适配与移除 M4 占位 SHA-256 派生）、随机不透明 `pt_<32hex>` 签发、`trust_write_lock` 串行并发防护与事务内设备校验、客户端/中继级联撤销及跨角色重配对清理。
- `WP3`（`crates/control-plane/src/domain/{mod,attention,hpke_digest,session_hub}.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/ingress/session.rs`, `crates/control-plane/src/tests.rs`）依赖 `WP2`，实现 `256B` 定长填充 + 超长确定性裁剪 + 绑定 `(nodeId, pushTargetId, revision, urgency)` AAD 的 HPKE 加密器、`AttentionTracker` 差分聚合状态机（含单一原子 `transition_session_failed`、硬删除清零与 `subscribe_with_snapshot()` 原子采样订阅）及按 `notifier_scope_id` 过滤的专属 `WatchTopic::AttentionDigest` 订阅任务（`has_active_badge` 防 `Lagged` 漏消角标、精准目标注册唤醒与 `Welcome.acceptedFeatures` 交集协商）。
- `WP4`（`crates/host/src/{device_cli,logging,runtime}.rs`, `crates/host/src/bin/auri.rs`, `crates/host/tests/{m5_remote_notifier_and_hpke,m4_keyvault_trust_and_pairing,m2_lifecycle_external_backup}.rs`）依赖 `WP2` 与 `WP3`，完善 `auri device list` 文本（`auri.rs` `run_device_list`）与 `--json` 脱敏绑定展示、`logging.rs` HPKE 字段脱敏、宿主启动加载验签与 `m2`/`m4` 旧版本/占位断言适配，并在 `crates/host/tests/` 落地含真实 HPKE 客户端解密、Direct TLS 1.3 双中继隔离、桌面抢批 `alert -> silent`、AAD 篡改与重放拦截、撤销停发及全目录日志脱敏扫描的端到端集成验收。
- `WP5`（`docs/`, `README.md`）在 `WP4` 就位后顺延登记 `ADR-0024`（含 `ADR-0007` 跨端演进策略复评及修订互链），同步更新 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md` 与 `README.md`，跑通全仓 `npm run check`、`npm run build:rust` 与 `cargo deny check --locked`。
- `WP6`（`openspec/changes/m5-remote-notifier-and-hpke/{plan,tasks}.md`）锁定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 完成交付门禁闭环与纯文档归档。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在根 `Cargo.toml`/`Cargo.lock`/`deny.toml` 锁定 `hpke = "0.15.2"`（纯 `nistp`/`chacha`/`getrandom`/`alloc`，零 `aws-lc-rs`/OpenSSL/`MPL-2.0`）；在 `auriga-contract` 新增 `AttentionDigestPlaintext`、`AttentionDigestEnvelope.revision`、`push_target_register`/`push_target_unregister`、`PairedDeviceSummary` 脱敏绑定摘要字段与特性常量，同步 `v1` 兼容样本、`contract.ts` 与 `@auriga/contract-client` 双向类型断言（`PROT-022`、`PROT-023`、`SC1`、`SC4`、`SC6`） | none | coder | `Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/contract/`, `crates/control-plane/Cargo.toml`, `crates/host/Cargo.toml`, `clients/packages/contract-client/`, `clients/tests/` | 依赖锁定与零未豁免多版本冲突、新增推送与明文协议契约及前端类型测试全绿 | `cargo test -p auriga-contract --locked`、`npm run check:web`、`cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` |
| WP2 | 升级 `control.db` 至 `v5` 在线备份只前进迁移；在 `ControlStore`/`InMemoryControlStore`/`SqliteControlStore`（含 `m2_tests.rs`/`m4_trust_tests.rs`/`tests.rs` `schema_version: 5` 适配）落地节点签名 `push_targets` 表、事务内设备校准、同事务客户端/中继及跨角色重配对级联擦除与跨机身份轮转清空；在 `TrustGate` 与 `device_cli.rs` 落地 `getrandom` 随机 `pt_<32hex>`、`trust_write_lock` 并发保护下客户端自属 `push_target_register`/`unregister`、启动验签与孤儿篡改计数及移除 M4 占位派生（`CSTR-009`、`TRST-007`、`SC3`） | WP1 | coder | `crates/control-plane/src/ports/control_store.rs`, `crates/control-plane/src/domain/{trust,ops}.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/{m2_tests,m4_trust_tests,tests}.rs`, `crates/host/src/{control_store,backup,device_cli}.rs` | `control.db` v5 迁移与双轨端口一致、随机推送目标签发与同事务级联撤销、`WP2` 验证全量可编译通过 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib control_store --locked` |
| WP3 | 落地 `domain/hpke_digest.rs`（`256B` 定长填充、超长裁剪、`Zeroizing`、绑定 `(nodeId, pushTargetId, revision, urgency)` AAD 与 RFC 9180 HPKE Base 加密）、`domain/attention.rs`（待决审批与异常终态差分聚合、单一原子 `transition_session_failed`、硬删除清零、`subscribe_with_snapshot()` 原子订阅采样）与 `ingress/session.rs` 专属 `AttentionBroadcaster` 订阅过滤任务（`has_active_badge` 防漏消角标、精准目标唤醒与 `Welcome.acceptedFeatures` 交集协商）（`TRST-008`、`SC2`、`SC4`、`SC5`） | WP2 | coder | `crates/control-plane/src/domain/{mod,attention,hpke_digest,session_hub}.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/ingress/session.rs`, `crates/control-plane/src/tests.rs` | HPKE 定长加解密、差分静默抑制与中继作用域隔离及控制面单测/内部单向分层/doctest 全绿 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-control-plane --doc --locked` |
| WP4 | 完善 `crates/host/src/bin/auri.rs`（`run_device_list` 人类可读文本模式）与 `device_cli.rs` 脱敏绑定展示、`logging.rs` HPKE 字段脱敏、宿主启动 `push_targets` 验签接入及 `m2`/`m4` 测试夹具版本适配；新增 `m5_remote_notifier_and_hpke` 端到端集成验收测试（真实 HPKE 客户端解密、Direct TLS 1.3 双中继隔离、桌面抢批 `alert -> silent`、AAD 篡改重放拒解密、撤销停发与日志脱敏扫描）（`DAEM-026`、`DAEM-027`、`SC1`~`SC6`） | WP2, WP3 | coder | `crates/host/src/{device_cli,logging,runtime}.rs`, `crates/host/src/bin/auri.rs`, `crates/host/tests/{m5_remote_notifier_and_hpke,m4_keyvault_trust_and_pairing,m2_lifecycle_external_backup}.rs` | `auri device` 与日志脱敏闭环、无头端到端 HPKE 推送与隔离验收全绿、`PV2` 依赖门禁全绿 | `cargo test -p auriga-host --test m5_remote_notifier_and_hpke --locked`、`cargo test -p auriga-host --all-features --locked` 与 `PV2` |
| WP5 | 在 `docs/architecture/decisions.md` 登记 `ADR-0024`（含 `ADR-0007` 跨端演进策略复评结论）并互链修订；同步 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md` 与 `README.md`；执行全仓 `npm run check` 与 `npm run build:rust`（`SC6`、`SC7`） | WP4 | coder | `docs/`, `README.md` | `ADR-0024` 与架构/依赖/路线图同步、全仓编译与静态门禁全绿 | `npm run check && npm run build:rust && cargo deny check --locked` |
| WP6 | 锁定受测集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 并行验收与交付检视，完成问题闭环与纯文档原子四步归档（`PROT-022`~`PROT-023`、`CSTR-009`、`TRST-007`~`TRST-008`、`DAEM-026`~`DAEM-027`） | WP5 | tester & reviewer | `openspec/changes/m5-remote-notifier-and-hpke/{plan,tasks}.md` | 绑定单一 `commit SHA` 的验收/审阅证据与纯文档归档提交 | `npm run check:spec`、`npm run check` 与 `PV1`~`PV5` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先锁定 `hpke` 依赖、`deny.toml` 多版本合规及 `auriga-contract` / TS 跨端协议真源 | `cargo test -p auriga-contract --locked`、`npm run check:web`、`cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` |
| 2 | WP2 | 落地 `control.db` v5 迁移、双轨 `push_targets` 签名表、写范围全量编译适配与同事务级联清理 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib control_store --locked` |
| 3 | WP3 | 实现定长 HPKE 加密封装、差分静默抑制与专属 `AttentionDigest` 推送任务 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-control-plane --doc --locked` |
| 4 | WP4 | 汇聚 CLI 文本/`--json` 脱敏、日志脱敏与无头宿主 Direct TLS 1.3 全链路端到端验收测试 | `cargo test -p auriga-host --all-features --locked` 与 `PV2` |
| 5 | WP5 | 登记 `ADR-0024` 与同步设计文档，执行全仓构建与跨端全量门禁 | `npm run check`、`npm run build:rust` 与 `cargo deny check --locked` |
| 6 | WP6 | 锁定受测 `commit SHA` 并执行独立集成交付门禁与原子四步归档 | `npm run check:spec`、`npm run check` 与 `PV1`~`PV5` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec` 与 `node testing/suites/verify-suite.mjs --change m5-remote-notifier-and-hpke`（worktree 根目录） | OpenSpec 增量结构、四列映射 100% 覆盖、相对链接、`WP ↔ tasks` 双向绑定与全局用例 ID 唯一性 0 错误通过 |
| PV2 | `cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked`、`cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked`（worktree 根目录，独立 `CARGO_TARGET_DIR`） | `auriga-remote-gateway` 传递闭包仅含 `auriga-contract`、`auriga-contract` 零异步/密码学/系统调用、零 `aws-lc-rs`/OpenSSL/`MPL-2.0` 运行时污染、`cargo-deny` 0 错误 |
| PV3 | `cargo test -p auriga-contract --locked` 与 `npm run check:web`（worktree 根目录） | `PROT-022`、`PROT-023` 覆盖：`AttentionDigestPlaintext` / `push_target_register` / `push_target_unregister` / `PairedDeviceSummary` 兼容与脱敏、`ts_bindings` 逐字一致与 `@auriga/contract-client` 双向类型测试全绿 |
| PV4 | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-control-plane --doc --locked` 与 `cargo test -p auriga-host --lib control_store --locked`（worktree 根目录） | `CSTR-009`、`TRST-007`、`TRST-008` 覆盖：`control.db` v5 迁移与双轨一致性、随机 `pushTargetId`、客户端自属绑定、启动篡改检测、客户端/中继级联清理、`256B` 定长填充与 RFC 9180 HPKE + AAD、差分静默抑制与内部单向分层/`compile_fail` 全绿 |
| PV5 | `cargo test -p auriga-host --test m5_remote_notifier_and_hpke --locked`、`cargo test -p auriga-host --all-features --locked`、`npm run check` 与 `npm run build:rust`（worktree 根目录） | `DAEM-026`、`DAEM-027` 及全仓集成门禁通过：`auri device list` 文本/`--json` 脱敏展示、真实 Direct TLS 1.3 双中继隔离、真实客户端 HPKE 解密、桌面抢批 `alert -> silent`、AAD 篡改与重放拦截、撤销停发、全目录日志零泄漏及桌面双内核回归全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 reviewer（Tech/Sec `43a0ee64` + Spec/QA `02785617` + R2 冷启动 `1b2a2cfa`） | `[Lens-Contract] [Lens-Security] [Lens-Governance]` RFC 9180 HPKE 套件选型与 `deny.toml` 多版本风险、`256B` 定长填充与超长裁剪策略、`AttentionDigestEnvelope.revision` 兼容性与 AAD 绑定、`control.db` v5 迁移与同事务级联撤销、`domain::trust` 签名与 `NotifierWatchToken` 编译期隔离、差分聚合静默抑制与 `remote-gateway` 零新增依赖隔离、`tests.md` 边界与防假阳性 | `verify-suite.mjs --change m5-remote-notifier-and-hpke` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (exit-2 converged)`：R1 检出 `R1-SQ-01`、`R1-TS-01`~`R1-TS-05`、`R1-MIN-01` 经原 R1 审阅者核验关闭；R2（`1b2a2cfa`）检出点状遗漏 `R2-TS-01`（及 `R2-MIN-01`）修复后由 R2 复核关闭并放行（0 open blocker / 0 open major） |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（Tech/Sec `691b50d7` + Spec/QA `37d7027d`） | `[Lens-Contract] [Lens-Security] [Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、工作区与网关依赖闭包实证、HPKE 加解密与 AAD 验真、双中继隔离与级联撤销清理、脱敏零泄漏与 `Verification Results` 证据真实性 | 全部有效高危问题达成受控两步收敛闭环 | passed | 已绑定提交 `cde9bb18bc4cd86e8b021319a014d7add6e38e14` 完成独立双视角 R1 交付检视，Tech/Sec 与 Spec/QA 均签发 `PASS`（0 Blocker / 0 Major，非阻断 Minor/Nit 记录于 `testing/runs/m5-remote-notifier-and-hpke/review-r1.md`） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：在独立 worktree 中经真实编译的 `auri` CLI 二进制、`HeadlessHost`（装配真实 `SqliteControlStore` v5、`PlatformSigningKey` 与 Direct TLS 1.3 `RemoteGateway`）以及 `crates/host/tests/m5_remote_notifier_and_hpke.rs` 中包含真实 RFC 9180 HPKE 客户端私钥解密器与 SPKI 固定 TLS 客户端的多端测试，在隔离临时 `--data-dir` / `--log-dir` 与本地回环随机端口上完整验证“双 `RemoteNotifier` 订阅 → `RemoteClient` 注册随机 `pushTargetId` 与 HPKE 公钥 → 无关提示/流式零帧静默 → `LocalOwner` 与 `RemoteClient` 并发审批 `alert` 与抢批 `silent` → 真实接收端解密验真与 AAD 篡改/重放拒绝 → 客户端/中继撤销停发断连 → `auri device list` 脱敏与全目录日志零泄漏”。
- **数据隔离与清理**：测试使用临时目录、`keyvault_prefer_hardware = false` 与回环随机端口，结束时严格调用五步停机回收全部连接、写线程、受管进程与目录锁，不触碰宿主真实数据目录。

## Risks

- **`hpke 0.15.2` 间接多版本触发 `cargo deny`**：`nistp`/`hkdfsha2` 可能激活与工作区既有 `sha2@0.10.9`、`digest@0.10.7`、`block-buffer@0.10.4`、`cpufeatures@0.2.17`、`crypto-common@0.1.7` 等并行的 `0.11`/`0.12`/`0.3`/`0.2` 代次（均已在 `deny.toml` `[bans.skip]` 登记），另需在 WP1 实跑 `cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 核验新增 `chacha20poly1305` / `aead` / `hkdf` 是否引入未豁免代次。
- **`control.db` 升 v5 与移除占位 `push_target_id` 对存量测试的影响**：`control_store.rs`、`m2_tests.rs`、`m4_trust_tests.rs`、`m2_lifecycle_external_backup.rs`、`m4_keyvault_trust_and_pairing.rs` 及 `device_cli.rs` 已全部纳入对应工作包写范围同步适配。
- **独立 worktree 缺少被忽略的 `node_modules`**：worktree 默认未安装前端依赖导致 `npm run check:spec`/`check:web` 需要处理。→ 若 worktree 缺少 `node_modules`，只读链接或隔离安装并确认 `.gitignore` 严格忽略且 `git status` 干净。

## Handoff

- **目标 worktree 与分支**：`d:\Project\Auriga\.worktrees\m5-remote-notifier-and-hpke`（分支 `feat/m5-remote-notifier-and-hpke`，基于 `main` `ea3fb365`）。
- **独立 Cargo Target**：`$env:CARGO_TARGET_DIR = "d:\Project\Auriga\.target-wt\m5-remote-notifier-and-hpke"`。
- **交接要求**：编码前门禁在 `## Code Review` 标 `passed` 后方可进入 `WP1`~`WP5` 编码；开发勾选 `1.1`~`5.1` 并提交受测集成 `commit SHA`（保持 `6.1` 为 `- [ ]`）后，交由独立 `tester` 与独立双视角 `reviewer` 并行验收和检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-SQ-01 | R1 Spec/QA (`02785617`) | blocker | pre-code | `WP1`/`WP2` 扩展 `PairedDeviceSummary` 与 `ControlStore` Trait 后，`WP2` Verify（编译整个 `auriga-host` 库与 `control-plane` 单测）因 `device_cli.rs`、`m2_tests.rs`、`m4_trust_tests.rs` 未入 `WP2` 写范围将编译失败 | pre-code | closed | 已将 `m2_tests.rs`、`m4_trust_tests.rs`、`tests.rs` 与 `device_cli.rs`（结构适配与占位移除）纳入 `WP2` Write Scope；原 R1 Spec/QA `02785617` 核验确认关闭 |
| R1-TS-01 | R1 Tech/Sec (`43a0ee64`) | major | pre-code | `push_target_register`/`unregister` 未规定持有 `trust_write_lock` 及存储事务内状态复核，存在并发撤销后复活竞态 | pre-code | closed | 已在 `design.md` §4.4 明确持 `trust_write_lock` 串行执行、写前复核 `is_grant_current` 及存储事务内校验 `client`/`notifier` 有效性；原 R1 Tech/Sec `43a0ee64` 核验确认关闭 |
| R1-TS-02 | R1 Tech/Sec (`43a0ee64`) | major | pre-code | `design.md` 对“签名有效但所属设备已撤销的孤儿 `push_targets` 行”不计 `tampered_record_count` 的括号豁免与规格及 `TRST-007` 冲突 | pre-code | closed | 已删除 `design.md` §4.2 豁免，统一将篡改及孤立无效 `push_targets` 拒绝载入并计入 `tampered_record_count`；原 R1 Tech/Sec `43a0ee64` 核验确认关闭 |
| R1-TS-03 | R1 Tech/Sec (`43a0ee64`) | major | pre-code | `AttentionDigest` 订阅循环存在首帧/订阅顺序竞态、`2->1->0` `Lagged` 误复位漏消角标与新目标唤醒范围不明确 | pre-code | closed | 已在 `design.md` §5.3 增加 `subscribe_with_snapshot()` 原子锁采样订阅、`has_active_badge` 状态机及目标定向唤醒过滤；原 R1 Tech/Sec `43a0ee64` 核验确认关闭 |
| R1-TS-04 | R1 Tech/Sec (`43a0ee64`) | major | pre-code | `SessionHub::handle_delete_shutdown` 绕过 `fail_close_pending_approvals` 遗留幽灵关注态，且 `Failed` 两步拆分发触发虚假消角标闪烁 | pre-code | closed | 已在 `design.md` §5.2 补齐硬删除 `clear_session_attention` 与单一原子 `transition_session_failed`；原 R1 Tech/Sec `43a0ee64` 核验确认关闭 |
| R1-TS-05 | R1 Tech/Sec (`43a0ee64`) & R1 Spec/QA (`02785617`) | major | pre-code | `plan.md` 与 `tasks.md` 遗漏 `crates/host/src/bin/auri.rs`（`run_device_list` 文本模式）、`m2_tests.rs`、`tests.rs`（`schema_version: 5`）与 `m2_lifecycle_external_backup.rs` | pre-code | closed | 已将 `auri.rs`、`m2_lifecycle_external_backup.rs` 补入 `WP4`，`m2_tests.rs` 与 `tests.rs` 补入 `WP2` 并更新 `tasks.md`；原 R1 双视角核验确认关闭 |
| R1-MIN-01 | R1 Tech/Sec & Spec/QA | minor | pre-code | 吸纳补充：`InMemoryControlStore::new()`/`cstr_007` 同步升 v5、`read_watch_snapshot` 统一、`command_durability` 明确 `Persistent`、`notifier -> client` 跨角色重配对级联清理、`Welcome.acceptedFeatures` 交集断言与 65B `0x04` 前置校验 | pre-code | closed | 已全部补充入 `design.md`、`specs/device-trust/spec.md` 与 `tests.md`；原 R1 双视角核验确认关闭 |
| R2-TS-01 | R2 (`1b2a2cfa`) | major | pre-code | `client -> notifier` 跨角色重配对时未清理 `client_device_id = ?1` 的既有 `push_targets` 绑定，会残存孤儿行并触发启动篡改告警 | pre-code | closed | 已在 `design.md` §4.4 明确 `write.role == "notifier"` 亦同事务清理 `WHERE client_device_id = ?1` 并于 `tests.md` `CSTR-009` 补充验证，同时吸纳 `R2-MIN-01` 将广播发送置于同锁内；原 R2 审阅者 `1b2a2cfa` 核验确认关闭 |

## Verification Results

- 受测版本：`cde9bb18bc4cd86e8b021319a014d7add6e38e14`（worktree：`d:\Project\Auriga\.worktrees\m5-remote-notifier-and-hpke`，分支：`feat/m5-remote-notifier-and-hpke`）
- 执行者与环境：独立交付测试员 `4f29a8a3`（`tester-report.md`）+ Windows 本机全仓门禁（`verify.log`），统一设置 `CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\m5-remote-notifier-and-hpke`
- 验证命令及退出码：
  - `npm run check`：exit 0（`check:spec` 13 active + 15 archived + 12 durable suites；`check:web` 10 boundary + 35 Vitest + `vite build` + 22 Playwright `chromium`+`webkit`；`check:rust` `fmt --check` + `clippy -D warnings` + 全工作区单元/集成/14 doctest）
  - `npm run build:rust`：exit 0
  - `cargo deny --locked check -s`：exit 0（`advisories ok`, `bans ok` 12 notes, `licenses ok`, `sources ok`）
  - 独立测试员复验（`4f29a8a3`）：`auriga-contract` 20/20、`auriga-control-plane` 50/50 + 14 doctests、`auriga-host --lib control_store` 3/3、`m5_remote_notifier_and_hpke` 2/2、`workspace_dependency_rules` 8/8、`cargo deny --locked check -s`、`npm run check:spec`、`npm --prefix clients run test:unit` (35/35) 与 `npm run check:web` (22 e2e) 全部 exit 0

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-022 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `auriga-contract` `prot_022_*`、`v1_wire_fixture_samples_regress_cleanly`、`contract_crate_keeps_minimal_dependency_footprint` 全绿（20/20）；特性常量由 `TRST-008` / `DAEM-027` 联合验证 |
| PROT-023 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `ts_bindings::generated_typescript_contract_is_up_to_date`、`clients/tests/contract-types.test.ts` 与 `clients/tests/unit/contract-client-transport.test.ts` 全绿（35/35） |
| CSTR-009 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `cstr_009_sqlite_v4_to_v5_migration_push_targets_and_cascade` 及 `InMemoryControlStore` 双轨一致通过（3/3，含 `cstr_007`/`cstr_008`）；Spec/QA R1 提示部分 v4 表回查与直删用例由 `TRST-007` 补齐 |
| TRST-007 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `trst_007_push_target_self_binding_random_id_tamper_and_cascade`（越权矩阵、65B P-256 校验、CSPRNG `pt_<32hex>`、v4 兼容性、篡改/孤儿计数 3、并发竞争、重配对/撤销级联）通过 |
| TRST-008 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `hpke_digest`、`attention`、`trust` 13 `compile_fail` doctests 及 `trst_008_notifier_scope_isolation_silence_and_hpke_digest`（双中继隔离、静默抑制、`Failed` 零闪烁、冷删/归档、`Lagged`、AAD 篡改）通过 |
| DAEM-026 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `daem_026_device_list_redacted_binding_and_hpke_log_redaction` 与 `redacts_hpke_public_and_private_keys_across_formats` 通过；真实 `auri device list` 在线/离线文本与 JSON 零泄露公钥及 `pt_*` |
| DAEM-027 | 独立交付测试员 `4f29a8a3` | `cde9bb18` | passed | `daem_027_headless_tls13_dual_notifier_hpke_desktop_race_and_log_scan`（真实 Direct TLS 1.3 双中继隔离、真实 HPKE 客户端解密、桌面抢批 `alert->silent`、跨机清空与全目录日志扫描）与 `workspace_dependency_rules` (8/8) 通过 |

- 未执行项与已知限制：`not-run` 项包括 macOS / Linux KeyVault 实机验证、物理 TPM 2.0 硬件探针与真实外部 Codex / Pi L6 探针（Windows 无硬件探针环境）；`m4_keyvault_trust_and_pairing.rs` 经核对无受影响字面量未修改；R1 审阅非阻断 Minor/Nit（`session_hub.rs` 排队失败路径未调 `transition_session_failed`、`PushTargetRecord` `Debug` 等）已记入 `testing/runs/m5-remote-notifier-and-hpke/review-r1.md`。
- 问题关闭依据：R1 技术/安全与规格/QA 审阅均零阻断项，独立交付测试员 `4f29a8a3` 实测全绿交付归档。
- 合入 `origin/main`（`95ecee69`）对齐注记：因主线平行合入占用顺延，将本切片编号对齐为 `ADR-0024`、`PROT-022`~`PROT-023` 与 `DAEM-026`~`DAEM-027`（`CSTR-009`、`TRST-007`~`TRST-008` 不变）；已在合并态全量复验 `npm run check:spec`（12 长期规格 / 20 归档 / 12 套件 201 用例）、`npm run check:web`（10 边界 / 44 Vitest / 28 Playwright `chromium`+`webkit`）、`npm run check:rust`（含 `auriga-contract` 23/23、`auriga-control-plane` 53/53 + 14 doctests、`m5_remote_notifier_and_hpke` 2/2、`workspace_dependency_rules` 8/8）、`npm run build:rust` 与 `cargo deny --locked check -s` 全部退出码 0。
