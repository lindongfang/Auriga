# 外部原生会话显式纳管（`deliver-native-session-import`）实施计划

本文为 OpenSpec 变更 `deliver-native-session-import` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/native-session-import/spec.md](specs/native-session-import/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../docs/pitfalls.md) 约束。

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
| `WP5` | 针对干净 `<tested-sha>` 并行发起独立 `openspec-tester`（逐例复跑实测）与独立 `openspec-reviewer`（代码/安全/协议/断言真实性检视）；阻断项由 `coder` 修补新 commit 并交原报告人增量复核关闭；双门禁通过后做纯文档签字提交（更新 `plan.md` 与勾选 `2.1`），再执行四步原子归档 | `WP4`（干净 `<tested-sha>`） | Independent `openspec-tester` & `openspec-reviewer` -> Coder | `openspec/changes/deliver-native-session-import/{plan.md,tasks.md}`, `docs/pitfalls.md`, `openspec/specs/native-session-import/spec.md`, `testing/suites/native-session-import/tests.md`, `openspec/changes/archive/2026-11-23-deliver-native-session-import/`, `README.md`, `docs/architecture/capability-map.md`, `openspec/changes/deliver-session-data-lifecycle/proposal.md` | 完成双门禁签署、`plan.md` 结果回填、长期规格与测试套件合并、跨文档引用更新及本地分支归档提交 | 完整 `NSI-001`–`NSI-015`, `npm run check:spec`, `git diff --check` |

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
| 集成交付门禁 | Independent `openspec-reviewer` & `openspec-tester` | Clean `<tested-sha>` 全量 diff、Rust 零 `unwrap`/`expect`、回滚与占用逻辑真实性、Job Object 与凭据扫描、`NSI-001`–`NSI-015` 独立复核 | 独立 `tester` 与 `reviewer` 双通过且全部阻断项在新 commit 闭环 | pending | 待 `WP4` 锁定 `<tested-sha>` 后并行启动 |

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
- **集成交付门禁交接（`WP4 -> WP5`）**：单一干净本地分支提交 `<tested-sha>`（`tasks.md` 勾选 `1.1`–`1.4`、`2.1` 保持 `- [ ]`），附全套 Red Check 证据与实测命令记录（原始输出存本地被忽略目录 `testing/runs/deliver-native-session-import/`，仅传 commit SHA 与仓库文件给独立的 `openspec-tester` 与 `openspec-reviewer`）。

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
| `NB5` | `openspec-reviewer` (`6e7c3dce`) | low | `512f91372d651577db513b54460a1ec69e97313e` | `load_resource` 收到 `ExternalSessionOccupied`/`ProtocolRejected` 等终端 `LifecycleResponseValue::Error` 时，目标从未加载成功但已写入 `node_session_capacity` 与 `resource.load`，需在 `resource_close.rs` 补 `abandon_unloaded_resource` 并执行步骤 3–4 清理以防容量泄漏与解锁重试复发旧错误 | `WP2` | open | 将在 `WP2` 与 `NSI-011` 一并实现并于交付门禁交 `6e7c3dce` 核验关闭 |
| `NB6` | `openspec-reviewer` (`6e7c3dce`) | low | `512f91372d651577db513b54460a1ec69e97313e` | 新增 `native_import_schema.rs` 时同步更新 `app/src/session_storage/mod.rs` 模块声明及 `schema.rs::validate_empty_identity` 的 `current >= 16` 校验 | `WP2` | open | 已纳入 `WP2` Write Scope，交付门禁核验关闭 |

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
- 问题关闭依据：`待编码前门禁与交付门禁独立提出者复核关闭`
