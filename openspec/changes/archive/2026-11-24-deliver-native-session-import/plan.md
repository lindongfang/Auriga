# 外部原生会话显式纳管（`deliver-native-session-import`）实施计划

本文为 OpenSpec 变更 `deliver-native-session-import` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/native-session-import/spec.md](specs/native-session-import/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../../docs/pitfalls.md) 约束。

## Execution Model

- **分支与基线**：基于本地 `feat/deliver-agent-session-tree`（`6bd3e713`）创建本地特性分支 `feat/deliver-native-session-import`，按 OpenSpec 双门禁机制推进：编码前门禁（`编码前门禁`）通过后，按工作包 `WP1 -> WP2 -> WP3 -> WP4` 依次落实红测（Red Check）、产品实现与增量回归，最终在单一干净提交 `<tested-sha>` 上通过并行独立 `openspec-tester` + `openspec-reviewer` 集成交付门禁（`WP5`）并执行原子四步归档。
- **既有平台资产与冻结变更基线（已核对当前代码树）**：
  - `node.sqlite3`（`app/src/session_storage/schema.rs` 当前 `schema_version = 15`）：本变更采用严格增量迁移 `15 -> 16` 新增 `node_imported_native_roots`（`native_import_schema.rs`），零改动 Schema 1..15 历史表定义，保留既有未纳管目标的 `SessionTreeUnverified` 防火墙，并与 `product_targets`、`node_target_launch_selection`、`node_session_capacity`、`node_session_parents` 联动。
  - `transcript-cache.sqlite3`（Schema v2）：`TranscriptCacheCoordinator`（`app/src/transcript_cache/coordinator.rs`）支持 `wait_pending_replay_persist`、`notify_synced_rebound` 与代际重放刷新。
  - 控制权协调：`SessionControlCoordinator`（`app/src/application/session_control.rs`）支持 `claim_initial`、`update_root_target_id`、`mark_loaded`、`inspect`、`clear_on_capacity_closed` 及本变更新增的原子无主申领 `claim_if_uncontrolled`。
  - 原生协调与重放：`NativeCoordinator`（`app/src/application/native_dispatch/`）、`AcpNativeAdapter`（`app/src/adapters/acp/`）与 `NodeNativeViewsService`（`app/src/node/native_views.rs`）。
  - **Web Tight-Budget 基线**：`shared-view-controller.ts`（647/650，**零改动**）、`source-session-controller.ts`（636/650，增量 `<= 10` 行）、`management-workbench.ts`（633/650，增量 `<= 10` 行）、`source-session-view.ts`（606/650）、`main.ts`（60/250）、`session-protocol.ts`（82/120，仅 `+export`）。

## Parallel Assessment

- **跨工作包顺序依赖**：
  - `WP1 -> WP2` 存在直接契约依赖：`WP2` 的 `SessionImportCoordinator`、结构化外部占用透传（`LifecycleResponseValue::Error { code, occupied }` 免误标 `NativeUnrecoverable`）、V1 `loadSession` 执行加载与 V2 重放链、无主初始控权申领 `claim_if_uncontrolled` 及 `session.import` WSS 派发依赖 `WP1` 落地的 ACP/Dispatcher 扩展与闭集线缆解析器。
  - `WP2 -> WP3` 依赖完整后端协议与错误码：`WP3` 新增的 `management/session-protocol/import.ts`、`management/native-import-view.ts`、`workbench/native-import-controller.ts`、6 字段 `SourceLaunchSelectionInput`、7 字段 `SessionControlSnapshot` 及新增 4 个错误码提示直接对接 `WP1`/`WP2` 冻结契约。
  - `WP1 + WP2 + WP3 -> WP4`：全链路双浏览器与真实 Codex E2E 依赖完整后端、WSS 接口与内嵌生产 Web 资源编译进 `acp-remote.exe`。
- **包内可并行性**：
  - `WP1` 内部 ACP 能力/占用识别与透传单测、控制权原子申领单测与 `session.import` 线缆单测互不写冲突；`WP3` 结构探针 `web-structure.py` 与 Layer 0/1 模块可并行检验；`WP5` 集成交付门禁阶段并行启动独立 `openspec-tester` 与独立 `openspec-reviewer`，不共享开发上下文。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| `WP1` | 补齐 ACP `Capabilities.occupancy_detection`、结构化外部占用 `Response::RemoteError { code, occupied }` 全链透传（含 `source_sessions.rs`/`shared_view_read.rs`/`observation.rs`/`runtime.rs`/`read_source.rs`/`source.rs` 联动与免触发 `on_resume_rejected` / `remote_missing_keys`）、V1 `loadSession` 恢复加载、`SessionControlCoordinator::claim_if_uncontrolled`（原子预填 `root_target_id`）及 `session.import` WSS 闭集线缆（6 字段 `SourceLaunchSelectionInput`）；覆盖“无原生列表能力”“并发纳管加载同一外部原生会话”“检测到外部写入占用”核心协议与控制边界 | 编码前门禁 `passed` | Coder | `app/src/adapters/acp/{mod.rs,model.rs,strategy.rs,transport.rs,transport/reader.rs,source_sessions.rs,shared_view_read.rs,native_dispatch.rs,native_views/replay.rs}`, `app/src/domain/native_dispatch.rs`, `app/src/application/{session_control.rs,native_dispatch/ports.rs,native_dispatch/runtime.rs,native_dispatch/observation.rs,native_dispatch/read_source.rs,native_dispatch/source.rs}`, `app/src/management_ws/session_protocol.rs` | 先运行对应 Red Check 单测确认失败，再完成上述 Rust 实现并附单元/协议测试（所有 `RemoteError` 匹配编译零回归） | `NSI-003`（Rust 定向单测 `cargo test --manifest-path app/Cargo.toml --locked`） |
| `WP2` | 落地 Schema 15 → 16 增量表 `node_imported_native_roots`（统一 `session_capacity` / `request_registry` / `automatic_capacity_release` / `session_tree` 已验证根判定与 `v15->v16` 迁移测试）、修复 `product_targets` 写事务幂等与 `TargetEvidence` 同步、实现多配置 `target.bind` 复用、`flush_source_tree_observations` 子树核验、`SessionImportCoordinator`（零名额 `probe_source_read`、`pure_memory` 拒绝、Per-Root 单飞、仅单次加载 + `NodeNativeViewsService::sync_imported_replay` / `resume_only` 缺口保留、修正后四步失败回滚序 `release -> join_reads -> capacity_closed -> released=1` + `!capabilities.close` 独享整源/共享兜底 + `abandon_unloaded_resource` 终端错误收敛（`NB5`）、`import_cleanup_unconfirmed`、不含正文审计）、接入 WSS `session.import` 与 4 错误码，并补齐实现文档与 WSS 集成测试；覆盖全部 4 项需求 8 场景 | `WP1` | Coder | `app/src/storage.rs`, `app/src/session_storage/{mod.rs,schema.rs,native_import_schema.rs,node_configuration/management.rs,session_tree.rs,session_capacity.rs,request_registry.rs,automatic_capacity_release.rs,automatic_capacity_release_schema.rs,tests.rs}`, `app/src/application/{mod.rs,import_session.rs,native_dispatch/mod.rs,native_dispatch/source.rs,native_dispatch/source_tree.rs,native_dispatch/capacity.rs,native_dispatch/capacity_close.rs,native_dispatch/resource_close.rs,native_dispatch/ports.rs}`, `app/src/node.rs`, `app/src/node/{session_services.rs,native_views.rs,import_session.rs}`, `app/src/management_ws/session_commands.rs`, `app/src/node/tests/native_session_import_wss_cases.rs`, `docs/implementation/native-session-import.md` | 先写并发竞态 / `resume_only` / 占用防误标 / 修正回滚归还名额 / 树未验证 Red Check，再交付完整 Schema 16 节点纳管协调器、WSS 集成套件与实现文档 | `NSI-004`, `NSI-005`, `NSI-006`, `NSI-007`, `NSI-008`, `NSI-009`, `NSI-010`, `NSI-011`, `NSI-012` |
| `WP3` | 实现 Web Layer 0–3 模块化显式纳管交互与结构守卫：`session-protocol/import.ts`（复用 6 字段 `sourceSelection` 与 7 字段 `parseSessionControlSnapshot`）、`wire-codec.ts`、`protocol.ts`（同步 4 新错误码）、`client.ts`、`error-messages.ts`、`native-import-view.ts` 与 `native-import-controller.ts`，仅在 `source-session-view.ts`、`source-session-controller.ts`（`<= 10` 行增量）与 `management-workbench.ts`（`<= 10` 行增量）做极简挂载（严格不修改 `shared-view-controller.ts` 与受保护夹具），同步文档并交付 Vitest 与以 `6bd3e713` 为基准的 `web-structure.py` | `WP1`, `WP2` | Coder | `clients/web/src/management/{session-protocol/import.ts,session-protocol/wire-codec.ts,session-protocol.ts,protocol.ts,client.ts,error-messages.ts,native-import-view.ts,source-session-view.ts}`, `clients/web/src/workbench/{native-import-controller.ts,source-session-controller.ts,management-workbench.ts}`, `clients/web/tests/native-import.test.ts`, `testing/probes/deliver-native-session-import/web-structure.py`, `docs/implementation/web-workbench.md` | 完成 Web 模块化视图/控制器、Vitest 单测与 Python DAG/行预算/夹具守卫探针，并验证 Edge 时间线 DOM 回归 | `NSI-002`, `NSI-013`, `npm run check:web`, `node clients/web/qa/timeline/browser.mjs` |
| `WP4` | 交付基于真实构建 `acp-remote.exe` 与内嵌生产 Web 的双端受控 HTTPS/WSS E2E（`NSI-014`）及隔离 `CODEX_HOME` 真实 Codex CLI E2E + 凭据零泄漏探针（`NSI-015`），补齐 `NSI-001` 全仓检查并锁定干净受测 `<tested-sha>`（勾选 `tasks.md` `1.1`–`1.4`，保持 `2.1` 未勾选） | `WP1`, `WP2`, `WP3` | Coder | `app/tests/native_session_import_e2e_acceptance.rs`, `openspec/changes/deliver-native-session-import/tasks.md` | 提交涵盖全部 Rust/Web 实现与 E2E 验收代码的单一干净 `<tested-sha>`，全过程使用 Windows Job Object 与隔离目录清理 | `NSI-001`, `NSI-014`, `NSI-015`, `npm run check`, `npm run build:rust`, `git diff --check` |
| `WP5` | 针对干净 `<tested-sha>` 并行发起独立 `openspec-tester`（逐例复跑实测）与独立 `openspec-reviewer`（代码/安全/协议/断言真实性检视）；阻断项由 `coder` 修补新 commit 并交原报告人增量复核关闭；双门禁通过后做纯文档签字提交（更新 `plan.md` 与勾选 `2.1`），再执行四步原子归档 | `WP4`（干净 `<tested-sha>`） | Independent `openspec-tester` & `openspec-reviewer` -> Coder | `openspec/changes/deliver-native-session-import/{plan.md,tasks.md}`, `docs/pitfalls.md`, `openspec/specs/native-session-import/spec.md`, `testing/suites/native-session-import/tests.md`, `openspec/changes/archive/2026-11-24-deliver-native-session-import/`, `README.md`, `docs/architecture/capability-map.md`, `openspec/changes/deliver-session-data-lifecycle/proposal.md` | 完成双门禁签署、`plan.md` 结果回填、长期规格与测试套件合并、跨文档引用更新及本地分支归档提交 | 完整 `NSI-001`–`NSI-015`, `npm run check:spec`, `git diff --check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | 规划基线（`编码前门禁` 前） | 固化对齐 `B1`–`B4`/`NB1`–`NB4` 后的 `.openspec.yaml`、`proposal.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md` | `node testing/suites/verify-suite.mjs --change deliver-native-session-import; if ($LASTEXITCODE -eq 0) { npm run check:spec }` |
| 2 | `WP1` | 建立 ACP 能力/占用全链透传/V1 加载、无主原子控权与 WSS `session.import` 6 字段选区协议前置契约 | `NSI-003` 定向 Rust 单元与协议测试 |
| 3 | `WP2` | 依赖 `WP1` 完成 Schema 16 `node_imported_native_roots`、单飞纳管协调、`product_targets` 幂等、多配置复用、子树继承与四步回滚 | `NSI-004`–`NSI-012` WSS 集成与 Schema/Capacity/Control 回归 |
| 4 | `WP3` | 对接 `WP1`/`WP2` 冻结 DTO（6 字段选区 / 7 字段控制快照）与 4 新错误码并验证 Web 分层及 650 行上限 | `NSI-002`, `NSI-013`, `npm run check:web`, `clients/web/qa/timeline/browser.mjs` |
| 5 | `WP4` | 全端编译集成进 `acp-remote.exe` 跑通受控双端与隔离真实 Codex E2E 并锁定 `<tested-sha>` | `NSI-001`, `NSI-014`, `NSI-015`, `npm run check`, `npm run build:rust`, `git diff --check` |
| 6 | `WP5` | 在同一 `<tested-sha>` 并行执行独立 `openspec-tester` + `openspec-reviewer` 交付门禁并完成签字与四步原子归档 | `NSI-001`–`NSI-015`, `npm run check:spec`, `git diff --check` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| `PV1` | 仓库根：`node testing/suites/verify-suite.mjs --change deliver-native-session-import; if ($LASTEXITCODE -eq 0) { npm run check:spec }` | 全部规划文档、四列 `100%` 场景映射（`NSI-001`–`NSI-015`）、工作包绑定与跨引用合法性通过 |
| `PV2` | 仓库根：`python testing/probes/deliver-native-session-import/web-structure.py; if ($LASTEXITCODE -eq 0) { npm run check:web; if ($LASTEXITCODE -eq 0) { node clients/web/qa/timeline/browser.mjs } }` | `NSI-002` 与 `NSI-013` 通过：DAG 零环零反向、零 HTML 注入、`shared-view-controller.ts` 未改、各模块 `<= 650` 行、`FIXTURE-SHA256.md` 六文件零改动、Vitest 与 Edge DOM 全绿 |
| `PV3` | 仓库根：`npm run check:rust; if ($LASTEXITCODE -eq 0) { npm run build:rust }` | `NSI-003`–`NSI-012` 与 `NSI-001`（Rust 部分）通过：`cargo fmt`、`clippy -D warnings`、`--lib` 单测及 `native_session_import_wss_cases` 全绿且 Schema 16 仅增量新增 `node_imported_native_roots` |
| `PV4` | 仓库根：`cargo test --manifest-path app/Cargo.toml --test native_session_import_e2e_acceptance -- --ignored --test-threads=1` 与 `npm run check`、`git diff --check` | `NSI-014`（受控双浏览器端到端）与 `NSI-015`（隔离 `CODEX_HOME` 真实 Codex 实测 + 凭据零泄漏；若上游能力受限按真实子项 + `not-run` 记）通过且 Job Object 进程归 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Independent `openspec-reviewer` (`6e7c3dce-893b-4a3c-a726-004356747fc6`) | `proposal`/`specs`/`design`/`tests`/`plan`/`tasks` 与真实代码树、Schema 16 隔离边界、四步回滚、`6+7` 线缆模型及 `tests.md` 断言有效性 | 首轮 `d6b1e184` 检出 `B1`–`B4` 与 `NB1`–`NB4`（`blocked`）；修订基线提交后经原评审人复核通过且无阻断问题 | passed | 基线 commit `512f91372d651577db513b54460a1ec69e97313e` 经独立 `openspec-reviewer`（`6e7c3dce`）增量复核通过（`B1`–`B4` 与 `NB1`–`NB4` 全部 `closed`，另附 `NB5`/`NB6` 实现注意点；准许启动 `WP1`–`WP4`） |
| 集成交付门禁 | Independent `openspec-reviewer` & `openspec-tester` | Clean `<tested-sha>` 全量 diff、Rust 零 `unwrap`/`expect`、回滚与占用逻辑真实性、Job Object 与凭据扫描、`NSI-001`–`NSI-015` 独立复核 | 独立 `tester` 与 `reviewer` 双通过且全部阻断项在新 commit 闭环 | passed | 受测 `<tested-sha>` = `481335355b29db013a47c34ecd57a428453dd212`（对比门禁 1 基线 `46862a6e9cc378b196d7cac9377897860684230c`）。独立 `openspec-reviewer`（`6e7c3dce`）核验 Rust/Schema 16/四步回滚/Web 结构与红线并确认 `NB5`/`NB6` 闭环，结论 **`passed`**（仅附非阻塞观察 `R-NB1`）；独立 `openspec-tester`（T3 `delegate_task` 零历史子线程 `Independent OpenSpec Tester (deliver-native-session-import Gate 2)`）完成 `NSI-001`–`NSI-015` 全量独立实测与回归验证，结论 **`passed`**（0 阻断，`NSI-015` 上游占用信号子项按实记 `not-run`，附非阻塞观察 `T-NB1`–`T-NB4`） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：通过 `app/tests/native_session_import_e2e_acceptance.rs` 编译并启动完整产物 `acp-remote.exe`（内嵌 `vite build` 生成的生产静态 Web 资源），由两个独立无痕 Edge 浏览器实例配对接入真实 HTTPS/WSS 服务（`NSI-014` 受控双浏览器全链路 + `NSI-015` 隔离 `CODEX_HOME` 真实 Codex CLI 沙盒实测）。
- **隔离数据与进程清理验证**：每个用例独占临时 `data_dir`、动态绑定环回端口（`127.0.0.1:0`）与独立认证临时 `CODEX_HOME`（仅复制 `auth.json` 与脱敏 `config.toml`）；所有子进程均绑定 Windows Job Object 并在退出路径调用 `TranscriptCacheStore::shutdown()`，断言退出后 `ActiveProcesses == 0`、无文件句柄锁且 `auth.json` 凭据零泄漏。

## Risks

- **Schema 16 `node_imported_native_roots` 与既有未纳管目标防火墙混淆**：既有接受测试明确依赖未创生且未纳管目标继续返回 `SessionTreeUnverified`。
  - **缓解**：保持 Schema 1..15 历史表定义零修改，仅在 `session.import` 核验非子节点且无未决创建冲突后写入 `node_imported_native_roots`，经统一谓词放行容量与控制权解析并覆盖 `v15 -> v16` 迁移与既往回归测试。
- **`shared-view-controller.ts` 与相邻控制台文件接近 650 行红线**：`shared-view-controller.ts` 已达 647 行、`source-session-controller.ts` 已达 636 行、`management-workbench.ts` 已达 633 行。
  - **缓解**：零修改 `shared-view-controller.ts`；将所有新状态与 DOM 收口至新建 `management/native-import-view.ts` 与 `workbench/native-import-controller.ts`，`source-session-controller.ts` 与 `management-workbench.ts` 各自仅增 `<= 10` 行薄委托并由 `web-structure.py`（基于 `6bd3e713`）自动把关。
- **回滚时名额停留在 `closed_pending` 或无 `close` 能力卡死**：仅调 `confirm_capacity_closed` 会留下 `released = 0` 导致后续重试 `Conflict`；ACP V1 若无 `session/close` 直接调 `release_installed_target` 会失败。
  - **缓解**：严格按 `release_installed_target` / `!capabilities.close` 独享整源关闭 → `join_capacity_reads` → `capacity_closed` → `release_rolled_back_import_capacity(released = 1)` + 清理暂存根顺序执行；共享 `!capabilities.close` 连接绝不误杀兄弟会话而诚实返回 `"import_cleanup_unconfirmed"`。
- **本机 `@agentclientprotocol/codex-acp` 版本外部占用信号差异**：上游 `codex-acp` 未必暴露外部 CLI 文件占用错误码。
  - **缓解**：受控 ACP peer（`NSI-011`/`NSI-014`）负责完整协议契约实测；`NSI-015` 对真实 Codex 的外部创建/纳管/释放续写/刷新做真实沙盒闭环，若上游暂缺某协议信号则如实记该子项 `not-run` 并保留真实版本证据。

## Handoff

- **编码前门禁复核交付物**：本地分支 `feat/deliver-native-session-import` 上修订并对齐 `B1`–`B4` 与 `NB1`–`NB4` 的 `.openspec.yaml`、`proposal.md`、`specs/native-session-import/spec.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md`（均通过 `verify-suite.mjs --change deliver-native-session-import` 与 `npm run check:spec`），移交原独立 `openspec-reviewer`（`6e7c3dce-893b-4a3c-a726-004356747fc6`）做编码前门禁增量复审。
- **集成交付门禁交接（`WP4 -> WP5`）**：单一干净本地分支提交 `481335355b29db013a47c34ecd57a428453dd212`（`tasks.md` 勾选 `1.1`–`1.4`、`2.1` 保持 `- [ ]`），附全套 Red Check 证据与实测命令记录（原始输出存本地被忽略目录 `testing/runs/deliver-native-session-import/`，仅传 commit SHA 与仓库文件给独立的 `openspec-tester` 与 `openspec-reviewer`）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `B1` | `openspec-reviewer` (`6e7c3dce`) | high | `d6b1e184610932dc2823429ebf156a29ecef0a70` | Schema 15 `root_verified = 1` 强依赖 `action = 'create'` 且 `SELECT_CONFIGURATION` 强依赖 `node_target_launch_selection`，外部会话必被 `reserve_capacity`/`resolve_control_root_inner`/`session_tree`/`automatic_capacity_release` 拒为 `SessionTreeUnverified` 且多配置 `P1`/`P2` 复绑触发 `Conflict` | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已按 `Schema 15 -> 16` 增量表 `node_imported_native_roots`、多配置 `target.bind` 复用及完整存储 `Write Scope` 修订，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `B2` | `openspec-reviewer` (`6e7c3dce`) | high | `d6b1e184610932dc2823429ebf156a29ecef0a70` | 回滚序写反（`capacity_closed` 要求先由 `release_installed_target` 置 `closed = true`），且 `confirm_capacity_closed` 留 `released = 0` 致重试 `Conflict` 并缺失 V1 `!capabilities.close` 收敛策略 | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已修正四步回滚序、`release_rolled_back_import_capacity(released = 1)`、独享/共享 `!capabilities.close` 规则及 `WP2` 范围，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `B3` | `openspec-reviewer` (`6e7c3dce`) | high | `d6b1e184610932dc2823429ebf156a29ecef0a70` | `design.md` `SessionControlSnapshot` 虚增 `controlState` 与既有 7 字段闭集冲突，且 `SourceSelectionInput` 未冻结 6 字段线缆模型 | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已严格冻结 6 字段 `SourceLaunchSelectionInput`、7 字段 `SessionControlSnapshot`、`parentTargetId: string \| null` 及 `protocol.ts` 4 错误码，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `B4` | `openspec-reviewer` (`6e7c3dce`) | high | `d6b1e184610932dc2823429ebf156a29ecef0a70` | 改动 `Response::RemoteError` 破坏 `source_sessions.rs:359` 编译、`observation.rs:224` 吞掉 `occupied`/`code`，且 V1 `loadSession` 与 V2 重放同步链未贯通 | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已补全 `source_sessions.rs`/`shared_view_read.rs`/`observation.rs`/`runtime.rs`/`read_source.rs`/`source.rs` 写入范围并冻结 `LifecycleResponseValue::Error` 及 V1/V2 同步链，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `NB1` | `openspec-reviewer` (`6e7c3dce`) | low | `d6b1e184610932dc2823429ebf156a29ecef0a70` | `WP2` 引用不存在的 `app/src/node/{mod.rs,tests/mod.rs}` 且需通过 `NativeRuntimeHandle` 暴露 `pub(crate)` 协调入口 | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已更正为 `app/src/node.rs` / `native_session_import_wss_cases.rs` 并明确 `NativeRuntimeHandle` `pub(crate)` 入口，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `NB2` | `openspec-reviewer` (`6e7c3dce`) | low | `d6b1e184610932dc2823429ebf156a29ecef0a70` | `register_target_inner` 写事务幂等命中时需同步调整 `TargetEvidence` 与一致 `workspace_id` 校验 | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已纳入 `design.md` §4 与 `WP2`，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `NB3` | `openspec-reviewer` (`6e7c3dce`) | low | `d6b1e184610932dc2823429ebf156a29ecef0a70` | 建议 `pure_memory` 先走 `probe_source_read` 零占额探测且 `claim_if_uncontrolled` 原子预填 `root_target_id` | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已冻结至 `design.md` §1/§3 与 `WP1`/`WP2`，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `NB4` | `openspec-reviewer` (`6e7c3dce`) | low | `d6b1e184610932dc2823429ebf156a29ecef0a70` | Web 行预算极限文件需把挂载增量压至 `<= 10` 行且 `web-structure.py` 需以本变更起始提交为 diff 基准 | `512f91372d651577db513b54460a1ec69e97313e` | closed | 已约束 `<= 10` 行并在 `WP3` 锁定 `6bd3e713` 基准，`6e7c3dce` 于 `512f9137` 复核关闭 |
| `NB5` | `openspec-reviewer` (`6e7c3dce`) | low | `512f91372d651577db513b54460a1ec69e97313e` | `load_resource` 收到 `ExternalSessionOccupied`/`ProtocolRejected` 等终端 `LifecycleResponseValue::Error` 时，目标从未加载成功但已写入 `node_session_capacity` 与 `resource.load`，需在 `resource_close.rs` 补 `abandon_unloaded_resource` 并执行步骤 3–4 清理以防容量泄漏与解锁重试复发旧错误 | `481335355b29db013a47c34ecd57a428453dd212` | closed | `close_rejected_unloaded_resource` 已接入 `source.rs:1600` 与 `session_import.rs:423-453`，`Response::RemoteError { code, .. }` 全量匹配已更新，`nsi_003`/`nsi_011`/`nsi_012` 通过，经 `6e7c3dce` 与独立 `openspec-tester` 于 `48133535` 复核关闭 |
| `NB6` | `openspec-reviewer` (`6e7c3dce`) | low | `512f91372d651577db513b54460a1ec69e97313e` | 新增 `native_import_schema.rs` 时同步更新 `app/src/session_storage/mod.rs` 模块声明及 `schema.rs::validate_empty_identity` 的 `current >= 16` 校验 | `481335355b29db013a47c34ecd57a428453dd212` | closed | `session_storage/mod.rs:26` 与 `schema.rs:398-400` 已补齐 `current >= 16` 判空校验，`nsi_015_real_codex_e2e` 实测 7 令牌零泄漏且 Job Object 归 0，经 `6e7c3dce` 与独立 `openspec-tester` 于 `48133535` 复核关闭 |
| `R-NB1` | `openspec-reviewer` (`6e7c3dce`) | low | `481335355b29db013a47c34ecd57a428453dd212` | `session_import.rs:423-453` `ensure_imported_target` 目前仅捕获 `Err(DispatchError::ProtocolRejected)` 调用 `close_rejected_unloaded_resource`；`load_resource` 在 `reserve_native_capacity` 后若发生非占用类早退错误将转入 Phase 2 fail-closed 回滚并返回 `ImportCleanupUnconfirmed`（行为安全无泄漏，后续可按需扩展预装载清理） | — | deferred (non-blocking) | 记录为低优先后续优化，不阻塞本次交付 |
| `T-NB1` | `openspec-tester` (T3 `delegate_task`) | low | `481335355b29db013a47c34ecd57a428453dd212` | `native_session_import_wss_cases.rs` 函数编号相对 `tests.md` 存在偏移（`nsi_006`–`nsi_009` 顺延），导致 L5 WSS 套件未单设 `NSI-009` 独立函数；该核心路径已由 L6 `NSI-014` Step 4（受控 V2）及 `NSI-015`（真实 Codex）端到端实测覆盖，且 `sync_imported_replay` 仅写 `transcript-cache.sqlite3` 不触碰队列/审批表 | — | deferred (non-blocking) | 已有双链路 L6 实测覆盖，不阻塞本次交付 |
| `T-NB2` | `openspec-tester` (T3 `delegate_task`) | low | `481335355b29db013a47c34ecd57a428453dd212` | `session_capacity.rs:400-409` 在 `create_operation IS NOT NULL AND root_verified = 0` 时返回 `DispatchError::Conflict`（`request_conflict`），与 `tests.md` `NSI-010` 笼统描述为 `session_tree_unverified` 存在错误码命名微差；两者均 fail-closed 零占额拒绝且符合 `design.md:88` | — | deferred (non-blocking) | 语义 fail-closed 一致，不阻塞本次交付 |
| `T-NB3` | `openspec-tester` (T3 `delegate_task`) | low | `481335355b29db013a47c34ecd57a428453dd212` | `testing/probes/deliver-native-session-import/web-structure.py:1` 顶部注释笔误写作 `NSI-013 structural probe`（实际校验 `NSI-002`），不影响任何校验逻辑 | — | deferred (non-blocking) | 仅注释文案，不阻塞本次交付 |
| `T-NB4` | `openspec-tester` (T3 `delegate_task`) | low | `481335355b29db013a47c34ecd57a428453dd212` | 既有 `management_audit::dev_tests::a2_default_wrapped_owner_and_clock_are_separate`、`transcript_cache_wss_cases` 与 `queue_read_upload_and_view_success_are_distinct_from_invalid_payloads` 在全并行跑测试时受 Windows 并发进程启动超时/纳秒时间戳重名影响，单线程顺序复跑全数通过 | — | deferred (non-blocking) | 已在独立 `openspec-tester` 全量复核通过（`1183/1183`） |

## Verification Results

- 受测版本：`481335355b29db013a47c34ecd57a428453dd212`（对比门禁 1 基线 `46862a6e9cc378b196d7cac9377897860684230c`，Web 结构基准 `6bd3e713`）
- 执行者与环境：`Windows 11` / 本地特性分支 `feat/deliver-native-session-import`；由独立 `openspec-tester`（T3 `delegate_task` 零历史子线程 `Independent OpenSpec Tester (deliver-native-session-import Gate 2)`）与独立 `openspec-reviewer`（`6e7c3dce`）在干净 `<tested-sha>` 并行执行门禁验收
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change deliver-native-session-import` & `npm run check:spec`：退出码 `0`（15 用例映射、20 规范 + 9 归档 + 16 长期套件 277 用例 265/265 场景全绿）
  - `web-structure.py`（uv Python 3.14.8）：退出码 `0`（64 模块、264 条导入边、0 违规、受控增量 `+7/10` 与 `+9/10`、`shared-view-controller.ts`/`main.ts` 零改动、6 受保护夹具 SHA-256 100% 一致）
  - `npm run check:web`：退出码 `0`（`tsc --noEmit`、Vitest 48 文件 / 1092 测试全通、`vite build` 69 模块成功）
  - `node clients/web/qa/timeline/browser.mjs`：58/59 通过、0 `pageErrors`、0 外部请求；唯一失败为 `timeline.ts` / `browser.mjs` 零改动下既有提交 `cbd8bd36` 引入的 `TL-v3` 文案正则差异（依既定 Option A 与归档 `2026-11-22-deliver-agent-session-tree/plan.md:106` 基线放行）
  - `cargo fmt --all --check` & `cargo clippy --all-targets --locked -- -D warnings` & `cargo build --locked`：退出码 `0`（0 警告）
  - Rust 全量 `--lib`（1183/1183 通过，其中 `transcript_cache_wss_cases` 62/62 经 `--test-threads=1` 顺序通过）+ `--bin acp-remote`（2/2）+ 20 个默认特性 `app/tests/*.rs`（238 passed / 0 failed / 11 ignored，清除 `NoDefaultCurrentDirectoryInExePath` 后 `platform_owner` 13/13 通过）+ `--features acp-runtime-acceptance-fixtures --test acp_runtime_remote_error_debug`（1/1）
  - `cargo test --manifest-path app/Cargo.toml --locked --test native_session_import_e2e_acceptance -- --ignored --test-threads=1 --nocapture`：2/2 通过（38.09s），产出见本地被忽略文件 `testing/runs/deliver-native-session-import/nsi-014-e2e.json` 与 `testing/runs/deliver-native-session-import/nsi-015-real-e2e.json`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NSI-001 | Independent `openspec-tester` | `48133535` | passed | `npm run check:spec`/`check:web`/`fmt`/`clippy`/`build --locked` 与 `v15_to_v16_*`（2/2）、`session_storage::schema::*`（7/7）、`session_storage::tests::*`（8/8）全通；仅增量新增 `node_imported_native_roots`、零新运行时依赖、零生产 `.unwrap()`/`.expect()` |
| NSI-002 | Independent `openspec-tester` | `48133535` | passed | `web-structure.py`（64 模块、264 导入边、0 环、0 HTML 注入、`shared-view-controller.ts` 零改动、`source-session-controller.ts +7/10`、`management-workbench.ts +9/10`、6 夹具 SHA-256 一致） |
| NSI-003 | Independent `openspec-tester` | `48133535` | passed | Rust `nsi_003_*` + `nsi_wp1_red_*`（5/5）与 Web `native-import.test.ts`（4/4 协议与错误码用例）通过，覆盖占用结构化透传、`V1` `loadSession`、`claim_if_uncontrolled` 与闭集 6+7+4 线缆契约 |
| NSI-004 | Independent `openspec-tester` | `48133535` | passed | `nsi_004_explicit_import_v2_replay_resync_and_non_hijack_control`（1/1）+ `NSI-013`/`NSI-014` Step 1a–1d 验证只读分离、`takeControl: false` 写拦截与他控不夺权 |
| NSI-005 | Independent `openspec-tester` | `48133535` | passed | `nsi_005`、`nsi_006`、`nsi_008`（3/3）+ `NSI-014` Step 3 验证 `!capabilities.list` 按 ID 纳管、`V1` 无重放加载及 `pure_memory` 零名额 `probe_source_read` 拒收（0 槽位） |
| NSI-006 | Independent `openspec-tester` | `48133535` | passed | `nsi_009_singleflight_multi_profile_reuse_and_mismatch_rejection` + `NSI-014` Step 2 验证 Per-Root 单飞 1 次加载、`singleflightJoined: true` 与 `TargetEvidence` 幂等同步 |
| NSI-007 | Independent `openspec-tester` | `48133535` | passed | `nsi_009` 多配置与冲突部分验证同源 `P1`/`P2` 复用既有绑定与 1 槽位，非法选区拒为 `invalid_selection`、跨区拒为 `request_conflict` |
| NSI-008 | Independent `openspec-tester` | `48133535` | passed | `nsi_007_resume_only_import_preserves_cache_and_marks_gap`（1/1）+ `NSI-014` Step 3 验证 `loaded_resume_only`、`historyGap: true` 与保留快照/无缓存区分 |
| NSI-009 | Independent `openspec-tester` | `48133535` | passed | 见 `T-NB1`：已在真实 `acp-remote.exe`（`NSI-014` Step 4）与真实 Codex（`NSI-015`）双端到端实测释放后外部续写重导并核查 `sync_imported_replay` 零伪造平台 Run/审批 |
| NSI-010 | Independent `openspec-tester` | `48133535` | passed | `nsi_010_child_session_verification_and_zero_slot_inheritance`（1/1，另见 `T-NB2`），验证孤儿/跨树拒为 `session_tree_unverified`、合法子目标零槽位继承 `rootTargetId` 与 `controlEpoch` |
| NSI-011 | Independent `openspec-tester` | `48133535` | passed | `nsi_011_external_occupation_cleanup_retry_and_no_occupancy_advisory`（1/1）+ `NSI-014` Step 5a 验证结构化占用不误标 `NativeUnrecoverable`、NB5 清理及解锁后重导成功 |
| NSI-012 | Independent `openspec-tester` | `48133535` | passed | `nsi_012_phase2_rollback_close_unsupported_and_fail_closed`（1/1）+ `NSI-014` Step 5b/5c 验证四步回滚归还名额、V1 `!close` 独享整源停机及共享兄弟保护返回 `import_cleanup_unconfirmed` |
| NSI-013 | Independent `openspec-tester` | `48133535` | passed | `npm run check:web`（`native-import.test.ts` 6/6 + 全仓 48 文件 / 1092 测试）+ `qa/timeline/browser.mjs` 58/59（`TL-v3` 既有 `cbd8bd36` 基线差，0 `pageErrors`/0 外部请求） |
| NSI-014 | Independent `openspec-tester` | `48133535` | passed | `nsi_014_controlled_dual_browser_e2e`（1/1），双 Edge Step 1–5 全通、0 页面/控制台错误、`activeJobProcessesAfterStop: 0`（证据 `` `testing/runs/deliver-native-session-import/nsi-014-e2e.json` ``） |
| NSI-015 | Independent `openspec-tester` | `48133535` | passed（外部占用信号子项 not-run） | `nsi_015_real_codex_e2e`（1/1）：隔离 `CODEX_HOME` 真实 `codex.exe` + `@agentclientprotocol/codex-acp` `2.5.0` 完成外部创建→纳管接续→释放→外部续写→重导刷新；7 令牌 5 目标 0 泄漏、`activeJobProcessesAfterStop: 0`；因上游 `2.5.0` 未声明 `occupancyDetection`，真实外部占用信号子项如实记 `not-run`（证据 `` `testing/runs/deliver-native-session-import/nsi-015-real-e2e.json` ``） |

- 未执行项与已知限制：`NSI-015` 本机 `@agentclientprotocol/codex-acp` `2.5.0` 未声明标准 `occupancyDetection`，对应真实 Codex 外部占用信号子项按规则如实记为 `not-run`（控制协议与 UI 契约已在 `NSI-011` / `NSI-014` 全量实测）；`qa/timeline/browser.mjs` `TL-v3` 为既有 `cbd8bd36` 文案正则基线差异（Option A 维持不改）；全并行 `cargo test --lib` 下既有 Windows 并发超时/临时目录竞态已在独立 `--test-threads=1` 全量复核通过；详细原始输出保存在 `.gitignore` 忽略目录 `` `testing/runs/deliver-native-session-import/` ``。
- 问题关闭依据：编码前 `B1`–`B4` 与 `NB1`–`NB4` 已于 `512f9137` 由 `6e7c3dce` 复核关闭；实现遗留 `NB5`、`NB6` 已在受测提交 `481335355b29db013a47c34ecd57a428453dd212` 落地并通过独立 `openspec-reviewer`（`6e7c3dce`）与独立 `openspec-tester` 并行复核关闭；非阻塞项 `R-NB1`、`T-NB1`–`T-NB4` 已书面记录并延迟处理；核查 `docs/pitfalls.md` 当前 7 条目均为 `Seen 1×`，无达到 `3×` 需晋升 `docs/hard-rules.md` 的规则。
