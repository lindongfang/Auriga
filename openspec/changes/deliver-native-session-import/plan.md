# 外部原生会话显式纳管（`deliver-native-session-import`）实施计划

本文为 OpenSpec 变更 `deliver-native-session-import` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/native-session-import/spec.md](specs/native-session-import/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../docs/pitfalls.md) 约束。

## Execution Model

- **分支与基线**：基于本地 `feat/deliver-agent-session-tree`（`6bd3e713`）创建本地特性分支 `feat/deliver-native-session-import`，按 OpenSpec 双门禁机制推进：编码前门禁（`编码前门禁`）通过后，按工作包 `WP1 -> WP2 -> WP3 -> WP4` 依次落实红测（Red Check）、产品实现与增量回归，最终在单一干净提交 `<tested-sha>` 上通过并行独立 `openspec-tester` + `openspec-reviewer` 集成交付门禁（`WP5`）并执行原子四步归档。
- **既有平台资产（已核对当前代码树）**：
  - `node.sqlite3`（`app/src/session_storage/schema.rs` `schema_version = 15`）：`product_targets` 与 `node_session_parents`（`node_configuration/management.rs`、`session_tree.rs`、`request_registry.rs`）；本变更保持零 Schema 变动。
  - `transcript-cache.sqlite3`（Schema v2）：`TranscriptCacheCoordinator`（`app/src/transcript_cache/coordinator.rs`）支持 `wait_pending_replay_persist`、`notify_synced_rebound` 与代际重放刷新。
  - 控制权协调：`SessionControlCoordinator`（`app/src/application/session_control.rs`）支持 `claim_initial`、`update_root_target_id`、`mark_loaded`、`inspect` 与 `clear_on_capacity_closed`。
  - 原生协调与重放：`NativeCoordinator`（`app/src/application/native_dispatch/`）、`AcpNativeAdapter`（`app/src/adapters/acp/`）与 `NodeNativeViewsService`（`app/src/node/native_views.rs`）。
  - **Web  Tight-Budget 基线**：`shared-view-controller.ts`（647/650）、`source-session-controller.ts`（636/650）、`management-workbench.ts`（633/650）、`source-session-view.ts`（606/650）、`main.ts`（60/250）、`session-protocol.ts`（82/120）。

## Parallel Assessment

- **跨工作包顺序依赖**：
  - `WP1 -> WP2` 存在直接契约依赖：`WP2` 的 `SessionImportCoordinator`、外部占用透传（且免误标 `NativeUnrecoverable`）、V1 `loadSession` 纳管、无主初始控权申领及 `session.import` WSS 派发依赖 `WP1` 落地的 ACP 能力与错误扩展、`SessionControlCoordinator::claim_if_uncontrolled` 及 `session.import` 闭集线缆解析器。
  - `WP2 -> WP3` 依赖完整后端协议与错误码：`WP3` 新增的 `management/session-protocol/import.ts`、`management/native-import-view.ts`、`workbench/native-import-controller.ts` 及错误提示映射直接对接 `WP1`/`WP2` 冻结的 `session.import` DTO 与错误码。
  - `WP1 + WP2 + WP3 -> WP4`：全链路双浏览器与真实 Codex E2E 依赖完整后端、WSS 接口与内嵌生产 Web 资源编译进 `acp-remote.exe`。
- **包内可并行性**：
  - `WP1` 内部 ACP 能力/占用识别单元测试、控制权原子申领单测与 `session.import` 线缆单测互不写冲突；`WP3` 结构探针 `web-structure.py` 与 Layer 0/1 模块可并行检验；`WP5` 集成交付门禁阶段并行启动独立 `openspec-tester` 与独立 `openspec-reviewer`，不共享开发上下文。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| `WP1` | 补齐 ACP `Capabilities.occupancy_detection`、结构化外部占用 `RemoteError`/`ExternalSessionOccupied`（免触发 `on_resume_rejected` 与 `remote_missing_keys`）、V1 `loadSession` 加载、`SessionControlCoordinator::claim_if_uncontrolled` 及 `session.import` WSS 闭集线缆解析；覆盖“无原生列表能力”“并发纳管加载同一外部原生会话”“检测到外部写入占用”核心协议与控制边界 | 编码前门禁 `passed` | Coder | `app/src/adapters/acp/{mod.rs,strategy.rs,transport.rs,transport/reader.rs,native_dispatch.rs,native_views/replay.rs}`, `app/src/domain/native_dispatch.rs`, `app/src/application/{session_control.rs,native_dispatch/ports.rs}`, `app/src/management_ws/session_protocol.rs` | 先运行对应 Red Check 单测确认失败，再完成上述 Rust 实现并附单元/协议测试 | `NSI-003`（Rust 定向单测 `cargo test --locked`） |
| `WP2` | 修复 `product_targets` 写事务并发幂等竞态、增加 `session_tree` 目标反查与 `flush_source_tree_observations` 子树核验、实现 `SessionImportCoordinator`（Per-Root Singleflight、跨配置唯一归属、`standard_replay` 新代际同步、`resume_only` 缺口保留、`pure_memory` 拒绝、无 `session/list` 按 ID 导入、结构化占用传递、加载后失败回滚与 `import_cleanup_unconfirmed`、不含正文审计），接入 WSS `session.import` 与错误映射，并补齐实现文档与 WSS 集成测试；覆盖全部 4 项需求 8 场景 | `WP1` | Coder | `app/src/session_storage/{node_configuration/management.rs,session_tree.rs}`, `app/src/application/{mod.rs,import_session.rs,native_dispatch/mod.rs,native_dispatch/source.rs,native_dispatch/source_tree.rs,native_dispatch/ports.rs}`, `app/src/node/{mod.rs,session_services.rs,import_session.rs}`, `app/src/management_ws/session_commands.rs`, `app/src/node/tests/{mod.rs,native_session_import_wss_cases.rs}`, `docs/implementation/native-session-import.md` | 先写并发竞态 / `resume_only` / 占用防误标 / 回滚 / 树未验证 Red Check，再交付完整节点纳管协调器、`node.sqlite3` 零新表实现、WSS 集成套件与实现文档 | `NSI-004`, `NSI-005`, `NSI-006`, `NSI-007`, `NSI-008`, `NSI-009`, `NSI-010`, `NSI-011`, `NSI-012` |
| `WP3` | 实现 Web Layer 0–3 模块化显式纳管交互与结构守卫：`session-protocol/import.ts`、`wire-codec.ts`、`protocol.ts`、`client.ts`、`error-messages.ts`、`native-import-view.ts` 与 `native-import-controller.ts`，仅在 `source-session-view.ts`、`source-session-controller.ts` 与 `management-workbench.ts` 做极简挂载（严格不修改 `shared-view-controller.ts` 与受保护夹具），同步文档并交付 Vitest 与 Web 结构探针；覆盖只读 vs 纳管、无列表按 ID 导入、缺口与占用/回滚错误 UI | `WP1`, `WP2` | Coder | `clients/web/src/management/{session-protocol/import.ts,session-protocol/wire-codec.ts,session-protocol.ts,protocol.ts,client.ts,error-messages.ts,native-import-view.ts,source-session-view.ts}`, `clients/web/src/workbench/{native-import-controller.ts,source-session-controller.ts,management-workbench.ts}`, `clients/web/tests/native-import.test.ts`, `testing/probes/deliver-native-session-import/web-structure.py`, `docs/implementation/web-workbench.md` | 完成 Web 模块化视图/控制器、Vitest 单测与 Python DAG/行预算/夹具守卫探针，并验证 Edge 时间线 DOM 回归 | `NSI-002`, `NSI-013`, `npm run check:web`, `node clients/web/qa/timeline/browser.mjs` |
| `WP4` | 交付基于真实构建 `acp-remote.exe` 与内嵌生产 Web 的双端受控 HTTPS/WSS E2E（`NSI-014`）及隔离 `CODEX_HOME` 真实 Codex CLI E2E + 凭据零泄漏探针（`NSI-015`），补齐 `NSI-001` 全仓检查并锁定干净受测 `<tested-sha>`（勾选 `tasks.md` `1.1`–`1.4`，保持 `2.1` 未勾选） | `WP1`, `WP2`, `WP3` | Coder | `app/tests/native_session_import_e2e_acceptance.rs`, `openspec/changes/deliver-native-session-import/tasks.md` | 提交涵盖全部 Rust/Web 实现与 E2E 验收代码的单一干净 `<tested-sha>`，全过程使用 Windows Job Object 与隔离目录清理 | `NSI-001`, `NSI-014`, `NSI-015`, `npm run check`, `npm run build:rust`, `git diff --check` |
| `WP5` | 针对干净 `<tested-sha>` 并行发起独立 `openspec-tester`（逐例复跑实测）与独立 `openspec-reviewer`（代码/安全/协议/断言真实性检视）；阻断项由 `coder` 修补新 commit 并交原报告人增量复核关闭；双门禁通过后做纯文档签字提交（更新 `plan.md` 与勾选 `2.1`），再执行四步原子归档 | `WP4`（干净 `<tested-sha>`） | Independent `openspec-tester` & `openspec-reviewer` -> Coder | `openspec/changes/deliver-native-session-import/{plan.md,tasks.md}`, `docs/pitfalls.md`, `openspec/specs/native-session-import/spec.md`, `testing/suites/native-session-import/tests.md`, `openspec/changes/archive/2026-11-23-deliver-native-session-import/`, `README.md`, `docs/architecture/capability-map.md`, `openspec/changes/deliver-session-data-lifecycle/proposal.md` | 完成双门禁签署、`plan.md` 结果回填、长期规格与测试套件合并、跨文档引用更新及本地分支归档提交 | 完整 `NSI-001`–`NSI-015`, `npm run check:spec`, `git diff --check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | 规划基线（`编码前门禁` 前） | 固化 `.openspec.yaml`、`proposal.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md` 供独立合审 | `node testing/suites/verify-suite.mjs --change deliver-native-session-import; if ($LASTEXITCODE -eq 0) { npm run check:spec }` |
| 2 | `WP1` | 建立 ACP 能力/占用错误/V1 加载、无主原子控权与 WSS `session.import` 协议前置契约 | `NSI-003` 定向 Rust 单元与协议测试 |
| 3 | `WP2` | 依赖 `WP1` 完成单飞纳管协调、`product_targets` 并发幂等、子树继承与回滚逻辑 | `NSI-004`–`NSI-012` WSS 集成与 Rust 回归 |
| 4 | `WP3` | 对接 `WP1`/`WP2` 冻结 DTO 与错误码并验证 Web 分层及 650 行上限 | `NSI-002`, `NSI-013`, `npm run check:web`, `clients/web/qa/timeline/browser.mjs` |
| 5 | `WP4` | 全端编译集成进 `acp-remote.exe` 跑通受控双端与隔离真实 Codex E2E 并锁定 `<tested-sha>` | `NSI-001`, `NSI-014`, `NSI-015`, `npm run check`, `npm run build:rust`, `git diff --check` |
| 6 | `WP5` | 在同一 `<tested-sha>` 并行执行独立 `openspec-tester` + `openspec-reviewer` 交付门禁并完成签字与四步原子归档 | `NSI-001`–`NSI-015`, `npm run check:spec`, `git diff --check` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| `PV1` | 仓库根：`node testing/suites/verify-suite.mjs --change deliver-native-session-import; if ($LASTEXITCODE -eq 0) { npm run check:spec }` | 全部规划文档、四列 `100%` 场景映射（`NSI-001`–`NSI-015`）、工作包绑定与跨引用合法性通过 |
| `PV2` | 仓库根：`python testing/probes/deliver-native-session-import/web-structure.py; if ($LASTEXITCODE -eq 0) { npm run check:web; if ($LASTEXITCODE -eq 0) { node clients/web/qa/timeline/browser.mjs } }` | `NSI-002` 与 `NSI-013` 通过：DAG 零环零反向、零 HTML 注入、`shared-view-controller.ts` 未改、各模块 `<= 650` 行、`FIXTURE-SHA256.md` 六文件零改动、Vitest 与 Edge DOM 全绿 |
| `PV3` | 仓库根：`npm run check:rust; if ($LASTEXITCODE -eq 0) { npm run build:rust }` | `NSI-003`–`NSI-012` 与 `NSI-001`（Rust 部分）通过：`cargo fmt`、`clippy -D warnings`、`--lib` 单测及 `native_session_import_wss_cases` 全绿且 `schema_version = 15` 零变更 |
| `PV4` | 仓库根：`cargo test --manifest-path app/Cargo.toml --test native_session_import_e2e_acceptance -- --ignored --test-threads=1` 与 `npm run check`、`git diff --check` | `NSI-014`（受控双浏览器端到端）与 `NSI-015`（隔离 `CODEX_HOME` 真实 Codex 实测 + 凭据零泄漏；若上游能力受限按真实子项 + `not-run` 记）通过且 Job Object 进程归 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Independent `openspec-reviewer` | `proposal`/`specs`/`design`/`tests`/`plan`/`tasks` 与真实代码树、ACP 能力边界、并发单飞及 `tests.md` 断言有效性 | `verify-suite.mjs --change deliver-native-session-import` 与 `npm run check:spec` 通过且无阻断级问题 | pending | 待规划基线提交后发起独立编码前合审 |
| 集成交付门禁 | Independent `openspec-reviewer` & `openspec-tester` | Clean `<tested-sha>` 全量 diff、Rust 零 `unwrap`/`expect`、回滚与占用逻辑真实性、Job Object 与凭据扫描、`NSI-001`–`NSI-015` 独立复核 | 独立 `tester` 与 `reviewer` 双通过且全部阻断项在新 commit 闭环 | pending | 待 `WP4` 锁定 `<tested-sha>` 后并行启动 |

## Main E2E

```yaml
mode: required
```

- **真实入口**：通过 `app/tests/native_session_import_e2e_acceptance.rs` 编译并启动完整产物 `acp-remote.exe`（内嵌 `vite build` 生成的生产静态 Web 资源），由两个独立无痕 Edge 浏览器实例配对接入真实 HTTPS/WSS 服务（`NSI-014` 受控双浏览器全链路 + `NSI-015` 隔离 `CODEX_HOME` 真实 Codex CLI 沙盒实测）。
- **隔离数据与进程清理验证**：每个用例独占临时 `data_dir`、动态绑定环回端口（`127.0.0.1:0`）与独立认证临时 `CODEX_HOME`（仅复制 `auth.json` 与脱敏 `config.toml`）；所有子进程均绑定 Windows Job Object 并在退出路径调用 `TranscriptCacheStore::shutdown()`，断言退出后 `ActiveProcesses == 0`、无文件句柄锁且 `auth.json` 凭据零泄漏。

## Risks

- **`shared-view-controller.ts` 与相邻控制台文件接近 650 行红线**：`shared-view-controller.ts` 已达 647 行、`source-session-controller.ts` 已达 636 行、`management-workbench.ts` 已达 633 行。
  - **缓解**：零修改 `shared-view-controller.ts`；将所有新状态与 DOM 收口至新建 `management/native-import-view.ts` 与 `workbench/native-import-controller.ts`，其余既有文件仅做极简一行/数行委托并交由 `web-structure.py` 自动把关。
- **`product_targets` 首次并发插入竞态与无控制权静默夺权**：并发 `session.import` 若先读后写会触发 SQLite `UNIQUE(source_id, native_id)` 失败；带 `takeControl: true` 的并发导入若直接覆盖控制权会破坏 `session-control-takeover`。
  - **缓解**：将查重与插入收进 `BEGIN IMMEDIATE` 单写事务幂等复用，协调层按 `root_key` 做 Per-Root 单飞，控制权仅通过 `claim_if_uncontrolled` 在无主状态下原子申领。
- **外部占用错误触发 `NativeUnrecoverable` 误判与半途失败资源泄漏**：当前重放代码默认将 `RemoteError` 记入 `remote_missing_keys` 导致后续无法再恢复。
  - **缓解**：精确识别结构化外部占用错误，跳过 `on_resume_rejected`/`remote_missing_keys`；加载后 Phase 2 失败必须保留协调占位直到 `capacity_closed` + `release_installed_target` + `clear_on_capacity_closed` 确认关闭，未确认则返回 `"import_cleanup_unconfirmed"`。
- **本机 `@agentclientprotocol/codex-acp` 版本外部占用信号差异**：上游 `codex-acp` 未必暴露外部 CLI 文件占用错误码。
  - **缓解**：受控 ACP peer（`NSI-011`/`NSI-014`）负责完整协议契约实测；`NSI-015` 对真实 Codex 的外部创建/纳管/释放续写/刷新做真实沙盒闭环，若上游暂缺某协议信号则如实记该子项 `not-run` 并保留真实版本证据。

## Handoff

- **编码前门禁交付物**：本地分支 `feat/deliver-native-session-import` 上已解除 `x-deferred: true` 的 `.openspec.yaml`、对齐后的 `proposal.md`、`specs/native-session-import/spec.md`、`design.md`、`tests.md`（独立 `openspec-tester` 起草）、`plan.md` 与 `tasks.md`（均通过 `verify-suite.mjs --change deliver-native-session-import` 与 `npm run check:spec`）。
- **集成交付门禁交接（`WP4 -> WP5`）**：单一干净本地分支提交 `<tested-sha>`（`tasks.md` 勾选 `1.1`–`1.4`、`2.1` 保持 `- [ ]`），附全套 Red Check 证据与实测命令记录（原始输出存本地被忽略目录 `testing/runs/deliver-native-session-import/`，仅传 commit SHA 与仓库文件给独立的 `openspec-tester` 与 `openspec-reviewer`）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：`pending`（待 `WP1`–`WP4` 完成后锁定干净 `<tested-sha>`）
- 执行者与环境：`Windows 11` / `acp-remote` 本地工作分支 `feat/deliver-native-session-import`
- 验证命令及退出码：`待 WP4/WP5 实测回填`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NSI-001 | pending | pending | not-run | 待 WP4/WP5 执行 |
| NSI-002 | pending | pending | not-run | 待 WP3/WP5 执行 |
| NSI-003 | pending | pending | not-run | 待 WP1/WP5 执行 |
| NSI-004 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-005 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-006 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-007 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-008 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-009 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-010 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-011 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-012 | pending | pending | not-run | 待 WP2/WP5 执行 |
| NSI-013 | pending | pending | not-run | 待 WP3/WP5 执行 |
| NSI-014 | pending | pending | not-run | 待 WP4/WP5 执行 |
| NSI-015 | pending | pending | not-run | 待 WP4/WP5 执行 |

- 未执行项与已知限制：`编码前阶段，全部实施与验收尚未开始；详细原始日志将存放在被忽略目录 testing/runs/deliver-native-session-import/ 中`
- 问题关闭依据：`none`
