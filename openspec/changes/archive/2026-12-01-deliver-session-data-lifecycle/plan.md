# 交付原生会话删除与自有缓存清理（`deliver-session-data-lifecycle`）实施计划

本文为 OpenSpec 变更 `deliver-session-data-lifecycle` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/session-data-lifecycle/spec.md](specs/session-data-lifecycle/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../../docs/pitfalls.md) 约束。

## Execution Model

- **分支与基线**：基于本地 `v2`（`4144a44f77e6c3bd82e1daf215b746d01e968bbb`）创建本地特性分支 `feat/deliver-session-data-lifecycle`，按 OpenSpec 双门禁机制推进：编码前门禁（`编码前门禁`）通过并在 `## Code Review` 登记 `passed` 后，按工作包 `WP1 -> WP2 -> WP3 -> WP4` 依次落实红测（Red Check）、产品实现与增量回归，最终在单一干净集成提交 `<tested-sha>` 上通过并行独立 `openspec-tester` + `openspec-reviewer` 集成交付门禁（`WP5`）并执行四步原子归档。
- **既有平台资产基线（已核对当前代码树）**：
  - `node.sqlite3`（`app/src/storage.rs` 当前 `SCHEMA_VERSION = 16`）：本变更采用严格增量迁移 `16 -> 17` 新增 `node_session_delete_operations`、`node_session_delete_audit` 与 `node_retired_request_identities`（`app/src/session_storage/data_lifecycle_schema.rs`），零改动 Schema 1..16 历史表定义，且元数据清理严禁物理删除被 `node_session_automatic_releases` 等外键引用的只读锚点（防止重启 `validate_records` 报 `UnrecognizedSchema`）。
  - `transcript-cache.sqlite3`（Schema v2）：`TranscriptCacheCoordinator`（`app/src/transcript_cache/coordinator.rs`）已具备单会话 `purge_deleted_native_session`、`enforce_retention_and_budget`（30 天 / 10 GiB）与 `ProtectedSessionsPort`。
  - 控制权协调：`SessionControlCoordinator`（`app/src/application/session_control.rs`）全内存互斥维护 `RootControlRecord`，待补删除冻结与独占/归零原语。
  - **Web Tight-Budget 基线**：`workbench/shared-view-controller.ts`（647/650，仅通过紧凑冗余保持 `<= 650` 并补 `native_session_not_found` 销毁旧视图）、`workbench/source-session-controller.ts`（643/650，零改动或 `<= 650`）、`workbench/management-workbench.ts`（642/650，紧凑冗余并挂载 `SessionDeleteController`，总计 `<= 650`）、`main.ts`（60/250，**零改动**）、`management/session-protocol.ts`（84/120，仅 `+export `）。

## Parallel Assessment

- **跨工作包顺序依赖**：
  - `WP1 -> WP2` 存在直接契约依赖：`WP2` 的 `SessionDeleteCoordinator`、`NativeDeleteCapability` 三态校验、结构化 `scope_changed`/`not_found` 显式刷新与删除协调、控制权冻结/释放与 WSS 命令处理直接依赖 `WP1` 落地的 ACP/Dispatcher 扩展、`SessionControlCoordinator` 冻结原语及闭集线缆解析器。
  - `WP2 -> WP3` 依赖完整后端协议与错误码：`WP3` 新增的 `management/session-protocol/lifecycle.ts`、`management/session-delete-view.ts`、`workbench/session-delete-controller.ts` 及 6 个新错误码映射直接对接 `WP1`/`WP2` 冻结 DTO。
  - `WP1 + WP2 + WP3 -> WP4`：全链路双无痕 Edge 浏览器与真实 `codex-acp` / `pi-acp` 握手 E2E 依赖完整后端、WSS 接口及内嵌生产 Web 资源编译进 `acp-remote.exe`。
- **包内可并行性**：
  - `WP1` 内部 ACP 三态解析与 `RemoteError` 透传单测、控制权冻结单测与 `session.delete.*` 线缆单测无写冲突；`WP3` 结构探针 `web-structure.py` 与 Layer 1/2 模块可协同检验；`WP5` 集成交付门禁阶段并行启动独立零开发历史的 `openspec-tester` 与 `openspec-reviewer`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| `WP1` | 实现 ACP `Capabilities.{delete, delete_scope_guard}` 与 `NativeDeleteCapability` 三态模型、`session/delete` RPC 编解码、`Response::RemoteError` 结构化 `scope_changed` 与 `not_found`（与 `occupied` 互斥）全链透传、`SessionControlCoordinator::{begin_delete_freeze, complete_delete_freeze, abort_delete_freeze}` 原子冻结与并发拦截，以及 5 个闭集 WSS action 线缆解析 | 编码前门禁 `passed` | Coder | `app/src/adapters/acp/{model.rs,strategy.rs,transport.rs,transport/reader.rs,native_dispatch.rs,source_sessions.rs,shared_view_read.rs,native_views/replay.rs}`, `app/src/domain/native_dispatch.rs`, `app/src/application/{session_control.rs,native_dispatch/ports.rs,native_dispatch/runtime.rs,native_dispatch/observation.rs,native_dispatch/read_source.rs,native_dispatch/source.rs}`, `app/src/management_ws/{session_protocol.rs,session_protocol/lifecycle.rs}` | 先对 V2 默认假阳性、无守卫降级、控制权冻结与线缆契约跑 Red Check，再交付全编译零回归 Rust 实现与单元测试 | `SDL-003`（`cargo test --manifest-path app/Cargo.toml --locked` 定向单测 + `clippy -D warnings`） |
| `WP2` | 落地 Schema 16 → 17 增量表（`node_session_delete_operations`、`node_session_delete_audit`、`node_retired_request_identities`）、三表联合 `AUDIT_LIMIT` 预算、修复 `request_registry::register_inner` 拦截 `retired=1` 与并发清理墓碑器、`SessionDeleteCoordinator`（固定范围复核、释放/审批前置协调、共享 `!close` 不误杀兄弟、同步擦除根/级联快照与封存 live `AcpSourceViews`、故障不补发与补偿标记）、`ExplicitRefresh` `not_found` 淘汰快照且保持 `STC-008` 兼容、`NodeInputUploads` 空闲/删目标回收、`DataLifecycleMaintenance` 及 WSS 5 命令 + 6 错误码集成与文档 | `WP1` | Coder | `app/src/storage.rs`, `app/src/session_storage/{mod.rs,schema.rs,data_lifecycle_schema.rs,data_lifecycle.rs,data_lifecycle_cleanup.rs,management_audit_budget.rs,request_registry.rs,tests.rs}`, `app/src/application/{mod.rs,delete_session.rs,native_dispatch/mod.rs,native_dispatch/source.rs,native_dispatch/source_tree.rs}`, `app/src/adapters/acp/native_views.rs`, `app/src/transcript_cache/{coordinator.rs,store.rs}`, `app/src/node.rs`, `app/src/node/{session_services.rs,native_views.rs,input_upload.rs,delete_session.rs}`, `app/src/management_ws/session_commands.rs`, `app/src/node/tests/session_data_lifecycle_wss_cases.rs`, `docs/implementation/session-data-lifecycle.md` | 先写 Schema 迁移/清理墓碑并发/范围变化/释放失败/故障防补发/显式刷新 Red Check，再交付完整节点存储、协调器、清理器、WSS 集成套件与实现文档 | `SDL-001`（Schema 部分）, `SDL-004`, `SDL-005`, `SDL-006`, `SDL-007`, `SDL-008`, `SDL-009`, `SDL-010`, `SDL-011`, `SDL-012`, `SDL-013` |
| `WP3` | 实现 Web Layer 1/2 模块化原生删除、固定范围确认与最小审计视图及控制器：`session-protocol/lifecycle.ts`、`protocol.ts`（6 新错误码）、`error-messages.ts`、`client.ts`、`wire-codec.ts`、`session-delete-view.ts`、`session-delete-controller.ts`，在 `management-workbench.ts`（`openManagement`、`resetAllSessionState`、`showManagementDashboard`）挂载并在 `shared-view-controller.ts` 补 `native_session_not_found` 销毁旧视图（两文件均通过紧凑整理严格维持 `<= 650` 行；零改 `main.ts` 与 6 夹具），并交付 `session-delete.test.ts` 与以 `4144a44f77e6c3bd82e1daf215b746d01e968bbb` 为代码基准的 `web-structure.py` | `WP1`, `WP2` | Coder | `clients/web/src/management/{protocol.ts,error-messages.ts,client.ts,session-protocol.ts,session-protocol/wire-codec.ts,session-protocol/lifecycle.ts,session-delete-view.ts}`, `clients/web/src/workbench/{session-delete-controller.ts,management-workbench.ts,shared-view-controller.ts}`, `clients/web/tests/session-delete.test.ts`, `testing/probes/deliver-session-data-lifecycle/web-structure.py`, `docs/implementation/web-workbench.md` | 完成 Web 模块化视图/控制器、Vitest 单测与 Python DAG/行预算/夹具守卫探针，并验证 Edge 时间线 DOM 回归 | `SDL-002`, `SDL-014`, `npm run check:web`, `node clients/web/qa/timeline/browser.mjs` |
| `WP4` | 交付基于真实构建 `acp-remote.exe` 与内嵌生产 Web 的双无痕 Edge 受控全链路 + 本机真实 `codex-acp` / `pi-acp` 握手能力实测与 Job Object/凭据零泄漏 E2E（`app/tests/session_data_lifecycle_e2e_acceptance.rs`），完成全仓 `npm run check` 与 `npm run build:rust` 并锁定干净受测 `<tested-sha>`（勾选 `tasks.md` `1.1`–`1.4`，保持 `2.1` 未勾选） | `WP1`, `WP2`, `WP3` | Coder | `app/tests/session_data_lifecycle_e2e_acceptance.rs`, `openspec/changes/deliver-session-data-lifecycle/tasks.md` | 提交涵盖全部 Rust/Web 实现与 E2E 验收代码的单一干净 `<tested-sha>`，全过程使用 Windows Job Object 与隔离目录清理 | `SDL-001`, `SDL-015`, `npm run check`, `npm run build:rust`, `git diff --check` |
| `WP5` | 针对干净 `<tested-sha>` 并行发起独立 `openspec-tester`（逐例复跑 `SDL-001`–`SDL-015`）与独立 `openspec-reviewer`（代码/安全/Schema/清理防线/断言真实性检视）；阻断项由 `coder` 修补新 commit 并交原提出者增量复核关闭；双门禁通过后做纯文档签字提交（更新 `plan.md` 与勾选 `2.1`），再执行四步原子归档 | `WP4`（干净 `<tested-sha>`） | Independent `openspec-tester` & `openspec-reviewer` -> Coder | `openspec/changes/deliver-session-data-lifecycle/{plan.md,tasks.md}`, `docs/pitfalls.md`, `openspec/specs/session-data-lifecycle/spec.md`, `testing/suites/session-data-lifecycle/tests.md`, `openspec/changes/archive/2026-12-01-deliver-session-data-lifecycle/`, `README.md`, `docs/architecture/capability-map.md`, `openspec/changes/deliver-backup-recovery/proposal.md` | 完成双门禁签署、`plan.md` 结果回填、长期规格与测试套件合并、跨文档引用更新及本地分支归档提交 | 完整 `SDL-001`–`SDL-015`, `npm run check:spec`, `git diff --check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | 规划基线（`编码前门禁` 前） | 固化 `.openspec.yaml`、`proposal.md`、`specs/session-data-lifecycle/spec.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md` | `node testing/suites/verify-suite.mjs --change deliver-session-data-lifecycle` 与 `npm run check:spec` |
| 2 | `WP1` | 建立 ACP 删除三态能力、结构化错误透传、控制权删除冻结与 WSS 闭集线缆前置契约 | `SDL-003` 定向 Rust 单测与 `cargo clippy --all-targets --locked -- -D warnings` |
| 3 | `WP2` | 依赖 `WP1` 完成 Schema 17 增量表、删除协调器、快照与 live 视图同步擦除、`ExplicitRefresh` 淘汰快照与 `STC-008` 回归、及安全清理器 | `SDL-004`–`SDL-013`、`STC-008` 回归及 `v16 -> v17` 迁移与重启锚点测试 |
| 4 | `WP3` | 对接 `WP1`/`WP2` 冻结 DTO 与 6 错误码，完成 Web 删除交互、审计视图与 650 行防膨胀守卫 | `SDL-002`, `SDL-014`, `npm run check:web`, `node clients/web/qa/timeline/browser.mjs` |
| 5 | `WP4` | 编译内嵌生产 Web 的 `acp-remote.exe` 跑通受控双 Edge E2E 与真实适配器握手观测，锁定 `<tested-sha>` | `SDL-001`, `SDL-015`, `npm run check`, `npm run build:rust`, `git diff --check` |
| 6 | `WP5` | 在同一 `<tested-sha>` 并行执行独立 `openspec-tester` + `openspec-reviewer` 交付门禁并完成签字与四步原子归档 | 完整 `SDL-001`–`SDL-015`, `npm run check:spec`, `git diff --check` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| `PV1` | 仓库根：`node testing/suites/verify-suite.mjs --change deliver-session-data-lifecycle` 及 `npm run check:spec` | 全部规划文档、四列 `100%` 场景映射（`SDL-001`–`SDL-015`）、工作包绑定与相对链接合法性全部通过 |
| `PV2` | 仓库根：`python testing/probes/deliver-session-data-lifecycle/web-structure.py`、`npm run check:web`、`node clients/web/qa/timeline/browser.mjs` | `SDL-002` 与 `SDL-014` 通过：DAG 零环零反向、零 HTML 注入、`main.ts` 零改动、`shared-view-controller.ts` 与 `management-workbench.ts` 及全部受限模块严格 `<= 650` 行、`FIXTURE-SHA256.md` 六夹具一致、Vitest 全绿且 Edge DOM 回归受控 |
| `PV3` | 仓库根：`npm run check:rust`、`npm run build:rust` | `SDL-001`、`SDL-003`–`SDL-013`（含 `v16->v17` 迁移、`session_data_lifecycle_wss_cases` 与 `transcript_cache_wss_cases` `STC-008` 回归）全部通过且 zero warnings |
| `PV4` | 仓库根：`cargo test --manifest-path app/Cargo.toml --locked --test session_data_lifecycle_e2e_acceptance -- --ignored --test-threads=1 --nocapture`、`npm run check`、`git diff --check` | `SDL-015` 双 Edge 受控删除/快照擦除/元数据清理重启闭环及本机真实 `codex-acp`/`pi-acp` 握手能力实测（或如实 `not-run`）通过，且 Job Object `ActiveProcesses == 0`、凭据零泄漏 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立只读 `openspec-reviewer` (`3870d4d6-f31c-4850-93ac-d7e5af2ee82e`) | 需求依据、Schema 16→17 与外键锚点隔离、控制权冻结与清理防线、Web 650 行余量及 `tests.md` 断言有效性 | `verify-suite.mjs --change deliver-session-data-lifecycle` 与 `npm run check:spec` 通过且无阻断问题 | passed | 规划基线 commit `15a4e86a83d35a32894001e9688fad6b9`（对比 `32053c21`）经独立 `openspec-reviewer`（`3870d4d6`）复核关闭 `B1`–`B3` 与 `NB1`–`NB3` 后签发 `passed`（准许启动 `WP1`–`WP4`） |
| 集成交付门禁 | 独立 `openspec-reviewer` (`d7507b27-10ee-4f49-acfc-81cc45c2035f`) 与独立 `openspec-tester` (`330cac3c-6c0a-4897-b18c-a51b7c1efe0f`) | Clean `<tested-sha>` 全量 diff、Rust 零 `unwrap`/`expect`、去重墓碑/快照擦除/重启不变量、Job Object 与凭据零泄漏、Red Check 证据及 `SDL-001`–`SDL-015` 独立复核 | 独立 `tester` 与 `reviewer` 双通过且全部阻断项在新 commit 复查闭环 | passed | 首轮于实现基线 `4560741c8979c7462f4ba215c295d2adc67bf5e8` 由 `reviewer`（`d7507b27`）签发 `passed`、`tester`（`330cac3c`）提出 `SDL-T-B1`–`SDL-T-B4`；补齐测试提交 `cf15839aa63a8832add577e35dc2d6414c0cd18b` 后交原 `tester`（`330cac3c`）与原 `reviewer`（`d7507b27`）增量复核关闭全部 Blocker 并双签 `passed` |

## Main E2E

```yaml
mode: required
```

- **真实入口**：通过 `app/tests/session_data_lifecycle_e2e_acceptance.rs` 编译并启动完整产物 `acp-remote.exe`（内嵌 `vite build` 静态 Web 资源），由两个独立无痕 Edge 浏览器实例配对接入真实 HTTPS/WSS 服务，完成受控 ACP peer 全链路（只读他控拒删 → 主控固定范围确认删除并同步擦除快照与归零控制权 → 外部新增子会话范围失效重确认 → 不支持/无范围守卫诚实禁用 → 外部删除显式刷新淘汰快照 → 显式维护清理后旧身份拒收且重启 `validate_records` 锚点无损），并独立探测本机真实 `codex-acp` / `pi-acp` 握手能力与 `UnverifiedScope` 边界。
- **隔离数据与进程清理验证**：每个用例独占临时 `data_dir`、动态绑定环回端口（`127.0.0.1:0`）与隔离临时 HOME/工作区；所有子进程（`acp-remote.exe`、peer、浏览器及适配器）均纳入 Windows Job Object 并在退出路径调用 `TranscriptCacheStore::shutdown()`，断言退出后 `ActiveProcesses == 0`、临时目录可无锁移除且测试凭据零泄漏。

## Risks

- **本机真实 `codex-acp` / `pi-acp` 仅声明 `"delete": {}` 无范围守卫或未安装/缺认证**：当前实测适配器尚未声明固定范围防扩大保证。
  - **缓解**：生产协议严格坚持 `UnverifiedScope -> delete_scope_unverified`（绝不拿平台冻结代替协议保证）；受控 ACP peer 在 `SDL-004`–`SDL-015` 验证完整三态及 `VerifiedFixedScope` 删除闭环，真实适配器握手观察如实记录实际能力或 `not-run`。
- **清理核心管理表误删启动校验锚点或外键引发阻塞**：`automatic_capacity_release_schema.rs` 启动校验要求 `node_session_automatic_releases` 的锚点仍具备有效根标记；`node_management_audit` / `node_approval_audit` 带有 `ON DELETE NO ACTION` 外键。
  - **缓解**：清理器只针对已终结可安全剥离的操作附表与到期无 hold 审计行，原子写入 `node_retired_request_identities` 并置 `retired = 1`，绝不删 `clients`、`security_audit` 或仍被启动不变量引用的根目标锚点，并在 `SDL-013` 验证节点重启通过。
- **Web 核心控制器接近 650 行红线**：`shared-view-controller.ts` 已 647/650、`source-session-controller.ts` 已 643/650、`management-workbench.ts` 已 642/650。
  - **缓解**：新建独立 `management/session-delete-view.ts` 与 `workbench/session-delete-controller.ts`，对 `management-workbench.ts` 与 `shared-view-controller.ts` 紧凑冗余后做最小挂载/清理（两文件均维持严格 `<= 650` 行），并通过 `web-structure.py` 自动拦截超限。

## Handoff

- **编码前门禁交接**：本地分支 `feat/deliver-session-data-lifecycle` 上的 `.openspec.yaml`、`proposal.md`、`specs/session-data-lifecycle/spec.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md`（均通过 `verify-suite.mjs --change deliver-session-data-lifecycle` 与 `npm run check:spec`；注：代码对比基准 `4144a44f77e6c3bd82e1daf215b746d01e968bbb` 与规划基线之间仅含纯规划文档修改，零产品代码差异），交由原独立只读 `openspec-reviewer` 执行编码前合审复核。
- **集成交付门禁交接（待 `WP4` 完成）**：单一干净本地分支提交 `<tested-sha>`（`tasks.md` 勾选 `1.1`–`1.4`、`2.1` 保持 `- [ ]`），附 Red Check 证据与实测记录（原始日志存本地被忽略目录 `` `testing/runs/deliver-session-data-lifecycle/` ``）并行交接独立 `openspec-tester` 与 `openspec-reviewer`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `B1` | `openspec-reviewer` (`3870d4d6`) | high | `32053c211fda1269e3a110c8539dad77328268c1` | `tests.md` `SDL-005` 错误码写作 `"not_controlled"` 并要求错误响应帧内嵌 7 字段快照，与全仓 `"session_not_controlled"` 及 `parseCommandResult` 严格单键 `{ "code" }` 冲突 | `15a4e86a83d35a32894001e16695408c88fad6b9` | closed | 已修订 `design.md` 与 `tests.md` 对齐 `"session_not_controlled"` 及 `session.delete.preview` / `session.control.inspect` / `session.control.changed` 通道，`3870d4d6` 于 `15a4e86a` 复核关闭 |
| `B2` | `openspec-reviewer` (`3870d4d6`) | high | `32053c211fda1269e3a110c8539dad77328268c1` | `shared-view-controller.ts`（647/650）零改动约束与 `explicit_refresh` 收到 `native_session_not_found` 时清除页面旧视图与 stale 状态冲突 | `15a4e86a83d35a32894001e16695408c88fad6b9` | closed | 采纳方案 A：在 `design.md`/`plan.md`/`SDL-002` 允许对 `shared-view-controller.ts` 紧凑冗余并处理 `native_session_not_found` 清空旧视图，总行数维持 `<= 650`，`3870d4d6` 于 `15a4e86a` 复核关闭 |
| `B3` | `openspec-reviewer` (`3870d4d6`) | high | `32053c211fda1269e3a110c8539dad77328268c1` | `WP3` 对 `management-workbench.ts`（642/650）的 `<= +6` 增量预算在接入挂载、重连清理与面板渲染后可行性不足 | `15a4e86a83d35a32894001e16695408c88fad6b9` | closed | 已在 `design.md`/`plan.md`/`SDL-002` 明确 `openManagement`、`resetAllSessionState`、`showManagementDashboard` 挂载点，紧凑冗余并改约束为严格 `<= 650` 总行上限，`3870d4d6` 于 `15a4e86a` 复核关闭 |
| `NB1` | `openspec-reviewer` (`3870d4d6`) | low | `32053c211fda1269e3a110c8539dad77328268c1` | 独享 `!capabilities.close` 关闭源进程后发 `session/delete` 需重建源连接，冷会话探测需按需建立/复用源连接 | `15a4e86a83d35a32894001e16695408c88fad6b9` | closed | 已补注 `design.md` §3 Step 4 & Step 6，`3870d4d6` 于 `15a4e86a` 复核关闭 |
| `NB2` | `openspec-reviewer` (`3870d4d6`) | low | `32053c211fda1269e3a110c8539dad77328268c1` | `root_target_id` 需可空、`prune_converged_metadata` 严守 `ON DELETE NO ACTION`、审计预算三表联动、`ExplicitRefresh` 同步等待探测 | `15a4e86a83d35a32894001e16695408c88fad6b9` | closed | 已细化写入 `design.md` §2、§4 与 §5，`3870d4d6` 于 `15a4e86a` 复核关闭 |
| `NB3` | `openspec-reviewer` (`3870d4d6`) | low | `32053c211fda1269e3a110c8539dad77328268c1` | `SDL-006` 步骤（1）错误码与 `4144a44f` / `32053c21` 基线关系需精确标注 | `15a4e86a83d35a32894001e16695408c88fad6b9` | closed | 已精确化为 `delete_scope_changed` 并说明基线 SHA 关系，`3870d4d6` 于 `15a4e86a` 复核关闭 |
| `NB4` | `openspec-reviewer` (`3870d4d6`) | low | `32053c211fda1269e3a110c8539dad77328268c1` | 只读评审环境无终端，规划阶段 `verify-suite.mjs` / `check:spec` 由主执行者运行提供结果 | — | closed | 主执行者已实跑并附退出码 0 证据 |
| `SDL-T-B1` | `openspec-tester` (`330cac3c`) | high | `4560741c8979c7462f4ba215c295d2adc67bf5e8` | `SDL-009` 缺少组(3)快照擦除故障后置 `failed_pending_retry`、不补发 `session/delete` 及 `lifecycle.maintenance.run` 补偿收敛为 `completed` 的实测 | `cf15839aa63a8832add577e35dc2d6414c0cd18b` | closed | 新增 `#[cfg(test)] LifecycleFaultPoint::SnapshotPurge` 注入及 `sdl_009` 场景 5，`330cac3c` 复核确认关闭 |
| `SDL-T-B2` | `openspec-tester` (`330cac3c`) | high | `4560741c8979c7462f4ba215c295d2adc67bf5e8` | `SDL-012` 缺少跨三表 `100_000` 审计预算边界（过期优先回收与全 `retention_hold=1` 触发警告不回滚）及已撤销客户端调用审计/状态被拒实测 | `cf15839aa63a8832add577e35dc2d6414c0cd18b` | closed | 新增 `sdl_012_joint_audit_budget_limit_and_retention_hold_warning` 与 WSS `sdl_012` 撤销拒绝/10 万满载断言，`330cac3c` 独立沙盒实跑并复核关闭 |
| `SDL-T-B3` | `openspec-tester` (`330cac3c`) | high | `4560741c8979c7462f4ba215c295d2adc67bf5e8` | `SDL-013` 缺少 `BEGIN IMMEDIATE` 并发清理与旧请求重试零重受理窗口压测及 4 类未结责任行保护隔离断言 | `cf15839aa63a8832add577e35dc2d6414c0cd18b` | closed | 新增 `sdl_013_concurrent_prune_and_retry_zero_reaccept_window` 与 `sdl_013_unsettled_responsibility_rows_protected_from_cleanup`，`330cac3c` 独立沙盒实跑并复核关闭 |
| `SDL-T-B4` | `openspec-tester` (`330cac3c`) | high | `4560741c8979c7462f4ba215c295d2adc67bf5e8` | `SDL-011` 缺少多会话共享附件 `SHARED_ATTACHMENT_BLOB` 在淘汰/删除 S1 后完好性及经 WSS `lifecycle.maintenance.run(scope="uploads")` 实测 | `cf15839aa63a8832add577e35dc2d6414c0cd18b` | closed | 新增 `#[cfg(test)] age_all_uploads_for_test` / `acquire_ready_lease_for_test` 及 `sdl_011` 共享附件与 WSS 上传回收断言，`330cac3c` 复核确认关闭 |
| `SDL-R-NB1`–`SDL-R-NB3` | `openspec-reviewer` (`d7507b27`) | low | `4560741c8979c7462f4ba215c295d2adc67bf5e8` | 非阻断建议：Web 切换目标时清删除草稿状态、级联子目标上传取消与归档文档同步 | — | closed | `SDL-R-NB1`/`SDL-R-NB2` 留作后续体验微调（遵守 `management-workbench.ts` 646/650 行预算红线不新增 UI 变更）；`SDL-R-NB3` 于归档提交同步完成 |

## Verification Results

- 受测版本：`cf15839aa63a8832add577e35dc2d6414c0cd18b`（相对完整实现基线 `4560741c8979c7462f4ba215c295d2adc67bf5e8` 仅包含 5 个 Rust 文件的纯测试与 `#[cfg(test)]` 注入；本地分支 `feat/deliver-session-data-lifecycle`，工作区干净）
- 执行者与环境：主执行者（非沙盒 Windows 11 + 双无痕 Microsoft Edge CDP + `codex-acp` V2）与独立 `openspec-tester` (`330cac3c`，受限沙盒复跑及全量/证据审计) + 独立 `openspec-reviewer` (`d7507b27`，全量代码、架构与差异审计)
- 验证命令及退出码：
  - `cargo fmt --manifest-path app/Cargo.toml --all -- --check` -> 0（主执行者与 `330cac3c` 于 `cf15839a` 双实跑通过）
  - `cargo clippy --manifest-path app/Cargo.toml --all-targets --locked -- -D warnings` -> 0（主执行者与 `330cac3c` 于 `cf15839a` 双实跑通过，零代码告警）
  - `npm run check:spec` -> 0（`cf15839a` 与归档收尾均实跑通过，20 passed, 11 archived）
  - `npm run check:web` -> 0（`tsc --noEmit` 0 errors、Vitest 49 files / 1098 tests passed、`vite build` 72 modules；基线 `4560741c` 实跑，`4560741c..cf15839a` 零 Web 改动）
  - `python.exe testing/probes/deliver-session-data-lifecycle/web-structure.py` -> 0（`cf15839a` 实跑：67 modules, 278 edges，全部受限文件 <= 650、`main.ts` 60/250、`session-protocol.ts` 86/120、`FIXTURE-SHA256.md` 六文件零漂移）
  - `cargo test --manifest-path app/Cargo.toml --all-targets --locked -j 2 -- --test-threads=1` -> 0（基线 `4560741c` 实跑全绿：`--lib` 1203 passed; 0 failed，全集成测试与示例 0 failed）
  - `cargo test --manifest-path app/Cargo.toml --locked --lib -- session_storage::tests::sdl_ session_storage::tests::v16_to_v17 session_storage::request_registry::tests::sdl_013 adapters::acp::tests::sdl_003 application::session_control::tests::sdl_003 management_ws::session_protocol::tests::sdl_003 --test-threads=1` -> 0（`330cac3c` 于 `cf15839a` 独立沙盒实跑 `12 passed; 0 failed`）
  - `cargo test --manifest-path app/Cargo.toml --locked --lib session_data_lifecycle_wss_cases -- --test-threads=1` -> 0（主执行者于 `cf15839a` 实跑 `10 passed; 0 failed`）
  - `cargo test --manifest-path app/Cargo.toml --locked --lib node::tests::input_upload_development::sdl_011_ -- --test-threads=1` -> 0（主执行者于 `cf15839a` 实跑 `1 passed; 0 failed`）
  - `cargo test --manifest-path app/Cargo.toml --locked --lib management_ws::session_protocol -- --test-threads=1` -> 0（主执行者于 `cf15839a` 实跑 `14 passed; 0 failed`）
  - `cargo test --manifest-path app/Cargo.toml --locked --lib stc_008 -- --test-threads=1` -> 0（主执行者于 `cf15839a` 实跑 `1 passed; 0 failed`）
  - `cargo test --manifest-path app/Cargo.toml --locked --test session_data_lifecycle_e2e_acceptance -- --ignored --test-threads=1 --nocapture` -> 0（主执行者于 `cf15839a` 实跑 `1 passed; 0 failed` (15.44s)，实测证据见 `` `testing/runs/deliver-session-data-lifecycle/sdl-015-e2e.json` ``）
  - `node clients/web/qa/timeline/browser.mjs` -> `not-run`（本机缺失 `playwright` 依赖）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SDL-001 | Main + Independent Tester | cf15839a | passed | `check:spec`/`check:web`/`fmt`/`clippy` 与 `v16_to_v17` 2 项迁移单测独立实跑通过 |
| SDL-002 | Main + Independent Tester | cf15839a | passed | `web-structure.py`（67 模块 278 边）与 6 夹具 SHA-256 零漂移校验通过 |
| SDL-003 | Main + Independent Tester | cf15839a | passed | Rust `sdl_003_*` 5 项单测与 Vitest `SDL-003` 协议/错误码用例独立实跑通过 |
| SDL-004 | Main + Tester (Audit) | cf15839a | passed | `session_data_lifecycle_wss_cases::sdl_004_*` 通过（0 RPC、无隐藏接口、原生文件无损） |
| SDL-005 | Main + Tester (Audit) | cf15839a | passed | `session_data_lifecycle_wss_cases::sdl_005_*` 覆盖 `session_not_controlled` 与冻结并发拦截 |
| SDL-006 | Main + Tester (Audit) | cf15839a | passed | `session_data_lifecycle_wss_cases::sdl_006_*` 覆盖固定范围、`-32043` 与外部新增重确认 |
| SDL-007 | Main + Tester (Audit) | cf15839a | passed | `session_data_lifecycle_wss_cases::sdl_007_*` 覆盖释放失败与共享 `!close` 不误杀兄弟 |
| SDL-008 | Main + Tester (Audit) | cf15839a | passed | `session_data_lifecycle_wss_cases::sdl_008_*` 覆盖 WAL 擦除、幂等复用与 `dispatch_unknown` |
| SDL-009 | Main + Tester (Audit) | cf15839a | passed | `session_data_lifecycle_wss_cases::sdl_009_*` 覆盖 5 类故障含 `failed_pending_retry` 维护收敛 |
| SDL-010 | Main + Independent Tester | cf15839a | passed | `sdl_010_*`、`stc_008` 与 Vitest `SharedViewController` 验证 `explicit_refresh` 淘汰与 `STC-008` 兼容 |
| SDL-011 | Main + Tester (Audit) | cf15839a | passed | `sdl_011_*` 覆盖 30 天淘汰、`SHARED_ATTACHMENT_BLOB` 无损及 WSS `scope="uploads"` 租约回收 |
| SDL-012 | Main + Independent Tester | cf15839a | passed | 独立实跑 100k 三表预算告警单测；WSS 覆盖游标分页、无正文、撤销拒查与满额告警 |
| SDL-013 | Main + Independent Tester | cf15839a | passed | 独立实跑并发清理竞态（12+12）与 4 类未结责任保护单测；WSS 覆盖墓碑与重启锚点 |
| SDL-014 | Main + Independent Tester | cf15839a | passed | `npm run check:web` 49 文件 / 1098 用例通过；`browser.mjs` 因缺 `playwright` 记 `not-run` |
| SDL-015 | Main + Tester (Audit) | cf15839a | passed | 双 Edge CDP（7 断言全 `true` / 0 错误）、Job Object 零残留、零泄漏、`codex-acp` V2 (`unverified_scope`) 通过；`pi-acp` 因缺入口记 `not-run` |

- 未执行项与已知限制：`node clients/web/qa/timeline/browser.mjs` 因本机缺失 `playwright` 模块（`MODULE_NOT_FOUND`）记 `not-run`（前端删除交互及视图淘汰行为由 Vitest `session-delete.test.ts` 与 `SDL-015` 真实双无痕 Edge E2E 覆盖）；`SDL-015` 真实 `pi-acp` 适配器握手探针因本机缺失 `testing/probes/pi-harness/discovery/node_modules/pi-acp/dist/index.js` 记 `not-run`；独立 `openspec-tester` 在沙盒内因 Windows Named Pipe IPC `os error 5` 未直接执行 WSS/E2E 用例，已对新增断言与主执行者 `cf15839a` 同工作树实跑产出逐项审计确认。
- 问题关闭依据：全部 4 项 `openspec-tester` Blocker（`SDL-T-B1`–`SDL-T-B4`）在 `cf15839aa63a8832add577e35dc2d6414c0cd18b` 补齐测试后经原 `openspec-tester` (`330cac3c`) 复核关闭并签发 `passed`；`openspec-reviewer` (`d7507b27`) 亦于 `cf15839a` 增量复签 `passed`。
