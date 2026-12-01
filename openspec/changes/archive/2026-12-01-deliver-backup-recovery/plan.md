# 交付一致性备份与恢复验证（`deliver-backup-recovery`）实施计划

本文为 OpenSpec 变更 `deliver-backup-recovery` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/backup-recovery/spec.md](specs/backup-recovery/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../../docs/pitfalls.md) 约束。

## Execution Model

- **分支与基线**：基于本地 `v2`（`9cdfe0aa456224fd106fb71f0e81b68bb48c9f8b2`）创建本地特性分支 `feat/deliver-backup-recovery`，按 OpenSpec 双门禁机制推进：编码前门禁（`编码前门禁`）通过并在 `## Code Review` 登记 `passed` 后，按工作包 `WP1 -> WP2 -> WP3 -> WP4` 依次落实红测（Red Check）、产品实现与增量回归，最终在单一干净集成提交 `<tested-sha>` 上通过并行独立 `tester` + `reviewer` 集成交付门禁（`WP5`）并执行四步原子归档。
- **既有平台资产基线（已核对当前代码树）**：
  - `node.sqlite3`（`app/src/storage.rs` 当前 `SCHEMA_VERSION = 17`）：本变更严格保持 Schema 17 零结构漂移，完全复用现有表结构与 `app/src/session_storage/schema.rs::validate` 校验体系，不新增表、不改动 Schema 1..17 既有 DDL。
  - 展示快照库（`app/src/data_dir.rs` 中的 `transcript-cache.sqlite3*`）与私钥（`identity.key`）：由设计显式排除在备份包之外；未启用的隔离恢复目标缺失 `identity.key` 时由既有 `app/src/identity.rs::initialize` 确定性返回 `IdentityError::KeyMissing`。
  - 控制权协调：`SessionControlCoordinator`（`app/src/application/session_control.rs`）全内存维护单会话控制权，节点重启或启用新节点天然初始归零；`product_control`（`request_epoch`、`time_floor_ms`）与 `node_retired_request_identities` 提供跨重启请求代际隔离与去重墓碑保护。
  - 无 Web 前端修改：本变更能力面为节点核心存储/备份引擎、owner-only 本地 IPC 与 `acp-remote` CLI 管理入口，不改动 `clients/web/` 代码。

## Parallel Assessment

- **跨工作包顺序依赖**：
  - `WP1 -> WP2` 存在直接契约依赖：`WP2` 的 `restore verify` 与 `restore activate` 直接消费 `WP1` 冻结的 `BackupManifest`、`platform/node.sqlite3` 校验与原生 scope 清单模型。
  - `WP1 + WP2 -> WP3`：`WP3` 的 CLI 子命令（`backup create`、`backup verify`、`restore verify`、`restore activate`）与 owner-only IPC `backup_snapshot` 通道挂载 `WP1`/`WP2` 引擎与 `Storage::consistent_snapshot_into`。
  - `WP1 + WP2 + WP3 -> WP4`：`backup_recovery_e2e_acceptance` 真实驱动编译内嵌后的 `acp-remote.exe` 走通全链路。
- **包内可并行性**：
  - `WP5` 集成交付门禁阶段并行启动独立零开发历史的 `tester` 与 `reviewer` 对同一干净受测 `<tested-sha>` 执行验收与检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| `WP1` | 实现核心备份引擎、在线/离线 `VACUUM INTO` 一致性快照导出、两阶段 `manifest.json` 原子落盘、展示快照库/私钥排除守卫及原生组件静止与双阶段防并发指纹校验 | 编码前门禁 `passed` | Coder | `app/src/lib.rs`, `app/src/error.rs`, `app/src/storage.rs`, `app/src/session_storage/schema.rs`, `app/src/backup/mod.rs`, `app/src/backup/error.rs`, `app/src/backup/model.rs`, `app/src/backup/snapshot.rs`, `app/src/backup/native.rs`, `app/src/backup/verify.rs` | 先跑 Red Check（未完成清单拒收、展示快照冒充拦截、并发漂移失败），再交付 Rust 备份与清单校验模块及单元/集成单测 | `BKR-002`, `BKR-003`, `BKR-004` |
| `WP2` | 实现隔离恢复目标强守卫与 `restore verify`（SR-005 声明原生组件缺失/损坏整体失败不降级、纯平台保留不可解析引用不触碰原生存储）及 `restore activate --confirm-new-identity`（单事务 Schema 17 全表收敛、新密钥、新 `request_epoch`、`time_floor_ms=0`、旧端 `revoked`、旧命令/审批/未终态冻结落墓碑与 `schema::validate`） | `WP1` | Coder | `app/src/identity.rs`, `app/src/backup/mod.rs`, `app/src/backup/restore.rs`, `app/src/backup/activate.rs` | 先跑 Red Check（声明原生缺失降级失败、无 `--confirm-new-identity` 拒启、旧审批/旧请求/旧客户端不复活与原节点重启对照），再交付完整恢复校验与启用模块及单测 | `BKR-005`, `BKR-006`, `BKR-007`, `BKR-008` |
| `WP3` | 实现 owner-only Named Pipe `backup_snapshot` IPC 通道、`NodeCloseOperation`/IPC 注入与 `acp-remote` CLI 子命令（`backup create`、`backup verify`、`restore verify`、`restore activate` 及 `--json`），同步编写实现文档 | `WP1`, `WP2` | Coder | `app/src/ipc.rs`, `app/src/node/lifecycle.rs`, `app/src/main.rs`, `docs/implementation/backup-recovery.md` | 交付在线/离线全自动备份与恢复 CLI/IPC 接口及实现文档，完成定向 Rust 单测与 `clippy -D warnings` | `BKR-001`（Schema 与静态检查）, `BKR-002`（在线 IPC 路径） |
| `WP4` | 交付基于真实构建 `acp-remote.exe` 的独立进程 E2E 测试（`app/tests/backup_recovery_e2e_acceptance.rs`，Windows Job Object 零残留）、完成全仓工程检查 `npm run check` 与 `npm run build:rust` 并锁定干净受测 `<tested-sha>`（勾选 `tasks.md` `1.1`–`1.4`，保持 `2.1` 未勾选） | `WP1`, `WP2`, `WP3` | Coder | `app/tests/backup_recovery_e2e_acceptance.rs`, `openspec/changes/deliver-backup-recovery/tasks.md` | 提交涵盖全部实现与 E2E 验收代码的单一干净 `<tested-sha>`，验证 `ActiveProcesses == 0` 与零私钥/快照泄漏 | `BKR-001`, `BKR-009`, `npm run check`, `npm run build:rust`, `git diff --check` |
| `WP5` | 针对干净 `<tested-sha>` 并行发起独立 `tester`（逐例验证 `BKR-001`–`BKR-009`）与独立 `reviewer`（代码/安全/Schema/清理防线/断言真实性检视）；阻断项由 `coder` 修补新 commit 并交原提出者复核关闭；双门禁通过后做纯文档签字提交并执行四步原子归档 | `WP4`（干净 `<tested-sha>`） | Independent `tester` & `reviewer` -> Coder | `openspec/changes/deliver-backup-recovery/{plan.md,tasks.md}`, `docs/pitfalls.md`, `openspec/specs/backup-recovery/spec.md`, `testing/suites/backup-recovery/tests.md`, `openspec/changes/archive/2026-12-01-deliver-backup-recovery/`, `README.md`, `docs/architecture/{capability-map.md,overview.md}`, `openspec/changes/archive/2026-11-20-deliver-session-transcript-cache/proposal.md` | 完成双门禁签署、`plan.md` 结果回填、长期规格与测试套件合并、跨文档引用更新及本地分支归档提交 | 完整 `BKR-001`–`BKR-009`, `npm run check:spec`, `git diff --check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | 规划基线（`编码前门禁` 前） | 固化 `.openspec.yaml`、`proposal.md`、`specs/backup-recovery/spec.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md` | `node testing/suites/verify-suite.mjs --change deliver-backup-recovery` 与 `npm run check:spec` |
| 2 | `WP1` | 建立备份包契约、两阶段 `manifest.json`、`VACUUM INTO` 快照与原生静止守卫前置契约 | `BKR-002`–`BKR-004` 定向 Rust 单测与 `cargo clippy --all-targets --locked -- -D warnings` |
| 3 | `WP2` | 依赖 `WP1` 完成隔离恢复校验与新目标显式启用 Schema 17 全表收敛 | `BKR-005`–`BKR-008` 定向 Rust 单测与 `cargo test` 全量不退化 |
| 4 | `WP3` | 对接 `WP1`/`WP2` 实现 `ipc.rs`、`lifecycle.rs`、`main.rs` CLI 入口与实现文档 | `BKR-001`–`BKR-002` 在线 IPC 与 CLI 测试及 `npm run check:rust` |
| 5 | `WP4` | 编译真实 `acp-remote.exe` 跑通独立进程 E2E 与全仓检查，锁定 `<tested-sha>` | `BKR-001`, `BKR-009`, `npm run check`, `npm run build:rust`, `git diff --check` |
| 6 | `WP5` | 在同一 `<tested-sha>` 并行执行独立 `tester` + `reviewer` 交付门禁并完成签字与四步原子归档 | 完整 `BKR-001`–`BKR-009`, `npm run check:spec`, `git diff --check` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| `PV1` | 仓库根：`node testing/suites/verify-suite.mjs --change deliver-backup-recovery` 及 `npm run check:spec` | 全部规划文档、四列 `100%` 场景映射（`BKR-001`–`BKR-009`）、工作包绑定与相对链接合法性全部通过 |
| `PV2` | 仓库根：`npm run check` 与 `npm run build:rust` | `BKR-001` 通过：`check:spec`、`check:web`、`check:rust`（`fmt` + `clippy -D warnings` + 全部 Rust 目标测试）及完整 `acp-remote.exe` 构建退出码 `0` |
| `PV3` | 仓库根：`cargo test --manifest-path app/Cargo.toml --locked --lib backup:: -- --test-threads=1` | `BKR-002`–`BKR-008` 全部单元与协议/事务收敛测试通过 |
| `PV4` | 仓库根：`cargo test --manifest-path app/Cargo.toml --locked --test backup_recovery_e2e_acceptance -- --ignored --test-threads=1 --nocapture` 与 `git diff --check` | `BKR-009` 真实 `acp-remote.exe` 在线/离线备份、隔离恢复校验、显式启用新节点启动及原节点无损重启闭环通过，且 Job Object `ActiveProcesses == 0`、零私钥/快照泄漏 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立只读 `reviewer` (`a85013e0-a0c1-49a0-acaa-eaf4ff88a2a5`) | 需求依据、Schema 17 表收敛完整度、展示快照与私钥零混入、原生静止守卫与 `tests.md` 断言有效性 | `verify-suite.mjs --change deliver-backup-recovery` 与 `npm run check:spec` 通过且无阻断问题 | passed | 规划基线 commit `8210724b2953f4485f02cc905de6eb0b79b71512` 经独立只读 `reviewer`（`a85013e0`）一次性合审无阻断签发 `passed`（4 条非阻断实现建议已纳入 `design.md` §4 与 `WP1`–`WP3` 落实） |
| 集成交付门禁 | 独立 `reviewer` (`26beb98e-8c95-4e62-be77-efb4234dcee6`) 与独立 `tester` (`53ed153e-7425-4209-9570-5707d3a537fd`) | 受测集成 commit `git diff`、Rust 零 `unwrap`/`expect`、私钥与正文零泄漏、隔离启用安全边界、Job Object 清理、Red Check 与 E2E 断言真实性 | 独立 `tester` 与 `reviewer` 双通过且全部阻断问题在新 commit 复查闭环 | passed | 首轮 commit `78a1de28add2b5976f6a54ba02fe4f9a4df4b366` 经独立 `reviewer` 发现 `BKR-REV-001`（blocker）及 `BKR-REV-002`–`005`；修复并增强断言后锁定 `<tested-sha-2> = 421e637496b5d61e59505c2ab3c844164bb9273d`，原独立 `reviewer`（`26beb98e`）与原独立 `tester`（`53ed153e`）均复核签批 `passed` |

## Main E2E

```yaml
mode: required
```

- **真实入口**：通过 `app/tests/backup_recovery_e2e_acceptance.rs` 编译并调用真实产物 `acp-remote.exe`（配对与管理服务全链），在隔离临时目录与动态端口上完成：原节点启动与管理事实写入（含带高熵特征串的 `transcript-cache.sqlite3`） → 运行中在线 `backup create` 与停机离线 `backup create` + `backup verify`（二进制扫描零私钥/零快照特征串） → `restore verify` 到隔离新目录（纯平台通过及声明原生篡改整包失败） → 未启用副本直接启动 fail-closed 失败 → `restore activate --confirm-new-identity` 启用新目标并以独立配置启动新节点实例（新 `nodeId`、旧端认证被拒、旧请求被拒、控制权归零、新端配对可用） → 原节点正常重启保留信任与去重对照。
- **隔离数据与进程清理验证**：每个用例独占临时 `data_dir`、备份目录、隔离恢复目录与动态环回端口（`127.0.0.1:0`）；所有 `acp-remote.exe` 子进程纳入 Windows Job Object 并在退出路径验证 `ActiveProcesses == 0`、临时目录可无锁移除且测试凭据零泄漏。

## Risks

- **Schema 17 外键与 `CHECK` 约束密集可能导致 `restore activate` 更新失败或破坏重启校验**：例如 `product_deliveries` ↔ `product_delivery_attempts` 的 `(approval_id, claim_id)` 外键及 `node_approval_commands` 的状态约束。
  - **缓解**：在 `restore activate` 单事务末尾强制调用 `crate::session_storage::schema::validate_connection(&mut conn, SCHEMA_VERSION)` 与 `PRAGMA main.foreign_key_check`，并在 `BKR-007` 构造包含全部 17 个版本关键表的完整固件实测通过。
- **`VACUUM INTO` 在运行中节点 WAL 模式下出现短暂锁竞争或目标文件冲突**：
  - **缓解**：由运行中节点主 `Storage` 池在事务外执行 `VACUUM INTO ?` 并保证目标为全新不存在文件；失败或中断时立即清理残留文件且清单保持非 `"complete"`。
- **Windows Named Pipe IPC 与真实进程 E2E 在沙盒下可能遇到 `os error 5`**：
  - **缓解**：编码与自测按规则先在沙盒运行，若 Windows Named Pipe 权限受沙盒阻塞，按终端规则仅对对应 IPC/E2E 命令使用 `BypassSandbox: true`，并完整记录执行结果。

## Handoff

- **编码前门禁交接**：当前 `feat/deliver-backup-recovery` 分支上的 `.openspec.yaml`、`proposal.md`、`specs/backup-recovery/spec.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md` 交由独立只读 `reviewer` 执行编码前合审。
- **集成交付门禁交接（待 `WP4` 完成）**：单一干净本地分支提交 `<tested-sha>`（`tasks.md` 勾选 `1.1`–`1.4`、`2.1` 保持 `- [ ]`），附 Red Check 证据与实测记录（原始日志存本地被忽略目录 `` `testing/runs/deliver-backup-recovery/` ``）并行交接独立 `tester` 与 `reviewer`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `BKR-REV-001` | 独立 `reviewer` (`26beb98e`) | blocker | `78a1de2` | `verify_native_components` 与 `restore_declared_native` 未校验 `manifest.json` 的 `scope_id` 合法性与唯一性，存在路径逃逸风险 | `421e637` | closed | `26beb98e` 核实关闭；`53ed153e` 确认越界/重复测试通过 |
| `BKR-REV-002` | 独立 `reviewer` (`26beb98e`) | major | `78a1de2` | `snapshot.rs` 与 `activate.rs` 的测试故障注入使用全局单槽，存在并行 `cargo test` 竞态 | `421e637` | closed | `26beb98e` 核实改为按规范路径隔离的 `BTreeSet`；并发 `backup::tests` 通过 |
| `BKR-REV-003` | 独立 `reviewer` (`26beb98e`) | minor | `78a1de2` | 合并平台校验导致单侧失败归因模糊，且清单头缺少 `control_plane_schema_version`/`FIXED_EXCLUSIONS`/`native_sessions_included` 约束 | `421e637` | closed | `26beb98e` 与 `53ed153e` 核实分拆校验与清单断言关闭 |
| `BKR-REV-004` | 独立 `reviewer` (`26beb98e`) | minor | `78a1de2` | `ipc.rs` `backup.snapshot` 使用 `exists()` 检查目标未拦悬空符号链接与空文件名 | `421e637` | closed | `26beb98e` 核实 `file_name().is_some()` 与 `symlink_metadata` 关闭 |
| `BKR-REV-005` | 独立 `reviewer` (`26beb98e`) | note | `78a1de2` | `activate.rs` 事务未使用显式 `BEGIN IMMEDIATE` 与设计文档表述一致 | `421e637` | closed | `26beb98e` 核实改为 `pool.begin_with("BEGIN IMMEDIATE")` |
| `F1` | 独立 `tester` (`53ed153e`) | non-blocking | `78a1de2` | 沙盒权限限制 Named Pipe 导致子会话未独立重跑 `ipc::tests::backup_snapshot` 与 E2E；`WP1`/`WP2` Red Check 历史日志未另行落盘 | `421e637` | noted | 主控在零代码变动下通过 `BypassSandbox: true` 全量跑通 `check:rust` 与 `BKR-009`（证据 `testing/runs/deliver-backup-recovery/bkr-009-e2e.json`） |
| `F2` | 独立 `tester` (`53ed153e`) | non-blocking | `78a1de2` | `bkr_007_008` 对 Schema 17 全部收敛表、不可启用及重复启用边界未逐一 `SELECT` 断言 | `421e637` | closed | `53ed153e` 核实全部收敛表逐表 `SELECT` 与拒启断言已补齐并通过 |
| `F3` | 独立 `tester` (`53ed153e`) | non-blocking | `78a1de2` | 运行态挂载受控 ACP peer 对旧删除/释放/审批重放“派发计数为 0”的端到端细粒度断言未单列 | — | accepted | 已由旧签名验证失败、墓碑拦截 `is_identity_retired == true`、`SessionControlState` 归零与真实二进制 WSS 拒连充分覆盖 |
| `F4` | 独立 `tester` (`53ed153e`) | non-blocking | `78a1de2` | 清单排除标志/列表篡改与独立状态归因补充单测覆盖；symlink/reparse point `restore verify` 单独注入未单列 | `421e637` | mostly closed | `53ed153e` 确认 `recovery_promise`/`exclusions`/`scope_id` 篡改与分项状态单测已补齐 |

## Verification Results

- 受测版本：`421e637496b5d61e59505c2ab3c844164bb9273d`（分支 `feat/deliver-backup-recovery`）
- 执行者与环境：主控代理（Windows 11 + Rust 1.98.1 + Node.js，Named Pipe 相关测试在沙盒记录失败后经 `BypassSandbox: true` 跑通）及独立 `tester`（`53ed153e`）/ 独立 `reviewer`（`26beb98e`）
- 验证命令及退出码：
  - `npm run check:spec` -> exit code `0`（20 active passed, 12 archived passed, 321 cases / 300/300 mapped）
  - `npm run check:web` -> exit code `0`（49 test files, 1098 tests passed，相对 `421e637` 零 Web 文件改动）
  - `cargo fmt --manifest-path app/Cargo.toml --all --check` -> exit code `0`
  - `cargo clippy --manifest-path app/Cargo.toml --all-targets --locked -- -D warnings` -> exit code `0`
  - `cargo test --manifest-path app/Cargo.toml --locked --lib backup::tests`（并发执行） -> exit code `0`（`5 passed; 0 failed`）
  - `$env:CARGO_BUILD_JOBS='2'; $env:RUST_TEST_THREADS='4'; npm run check:rust`（`BypassSandbox: true`，对应 `421e637` 零代码增量工作树） -> exit code `0`（1212 lib tests 含 `ipc::tests::backup_snapshot` 及全部集成测试与示例通过）
  - `npm run build:rust` -> exit code `0`
  - `cargo test --manifest-path app/Cargo.toml --locked --test backup_recovery_e2e_acceptance -- --ignored --test-threads=1 --nocapture`（`BypassSandbox: true`） -> exit code `0`（`1 passed` in `2.28s`，证据落盘于 `` `testing/runs/deliver-backup-recovery/bkr-009-e2e.json` ``，`activeProcessesAfterStop == 0`）
  - `git diff --check` -> exit code `0`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| `BKR-001` | 独立 `tester` (`53ed153e`) + 主控 | `421e637` | passed | `check:spec`、`fmt --check`、`clippy -D warnings`、`check:rust`（`BypassSandbox: true`, `RUST_TEST_THREADS=4`）、`check:web`、`build:rust` 与 `git diff --check` 全过；`SCHEMA_VERSION = 17` 与依赖零漂移 |
| `BKR-002` | 独立 `tester` (`53ed153e`) + 主控 | `421e637` | passed | 离线 `backup::tests::bkr_002_*` 在沙盒与宿主机通过；在线 Named Pipe IPC `ipc::tests::backup_snapshot_*` 在宿主机全量 `check:rust` 与 `BKR-009`（`` `testing/runs/deliver-backup-recovery/bkr-009-e2e.json` ``）通过（沙盒内报 `os error 5`） |
| `BKR-003` | 独立 `tester` (`53ed153e`) | `421e637` | passed | `backup::tests::bkr_003_*` 并发通过，含中断状态拒收、`recovery_promise`/`exclusions` 篡改与独立组件失败状态断言 |
| `BKR-004` | 独立 `tester` (`53ed153e`) | `421e637` | passed | `backup::tests::bkr_004_*` 并发通过，含 `transcript-cache` 表冒充拦截、静止前置拒绝与双阶段防漂移钩子（按规范路径隔离） |
| `BKR-005` | 独立 `tester` (`53ed153e`) | `421e637` | passed | `backup::tests::bkr_005_006_*` 并发通过，确认不生成 `identity.key`、不连接原生存储与 `IdentityError::KeyMissing` 拒启 |
| `BKR-006` | 独立 `tester` (`53ed153e`) | `421e637` | passed | `backup::tests::bkr_005_006_*` 并发通过，含 `SR-005` 缺失原生整包失败不降级与 `scope_id` 逃逸/重复拦截 |
| `BKR-007` | 独立 `tester` (`53ed153e`) | `421e637` | passed | `backup::tests::bkr_007_008_*` 并发通过，含 `BEGIN IMMEDIATE` 回滚、Schema 17 全部收敛表逐表 `SELECT`、`schema::validate_connection`、`PRAGMA foreign_key_check` 与重复/不可启用拒收 |
| `BKR-008` | 独立 `tester` (`53ed153e`) | `421e637` | passed | `backup::tests::bkr_007_008_*` 并发通过（结合 `BKR-009` 真实节点旧端拒连与原节点无损重启对照）；未单列运行态受控 ACP peer 重放计数测试（`F3`） |
| `BKR-009` | 主控（`53ed153e` 审阅断言与产物） | `421e637` | passed | `BypassSandbox: true` 下基于最新 `acp-remote.exe` 实跑 `2.28s` 通过；`` `testing/runs/deliver-backup-recovery/bkr-009-e2e.json` `` 记录 `origNodeId`、`newNodeId`、在线/离线 `backupId` 与 `activeProcessesAfterStop: 0`（独立 `tester` 沙盒无 Named Pipe 权限未直接重跑） |

- 未执行项与已知限制：因默认沙盒限制 Windows Named Pipe（`os error 5`）及主机多核满并发 `rustc` 触发页面文件限制（`os error 1455`），`npm run check:rust` 与 `BKR-009` 在宿主机以 `$env:CARGO_BUILD_JOBS='2'; $env:RUST_TEST_THREADS='4'` 及 `BypassSandbox: true` 跑通全量；未单独为 `WP1`/`WP2` Red Check 或 symlink/reparse point 故障新增额外独立测试二进制。
- 问题关闭依据：`BKR-REV-001`–`005` 经独立 `reviewer`（`26beb98e`）在 `421e637496b5d61e59505c2ab3c844164bb9273d` 上复查全部 `closed`；`F2` 经独立 `tester`（`53ed153e`）在同一受测提交上复测 `closed` 并双双签署 `passed`。
