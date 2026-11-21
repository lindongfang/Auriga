# Agent 会话树（`deliver-agent-session-tree`）实施计划

本文为 OpenSpec 变更 `deliver-agent-session-tree` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/agent-session-tree/spec.md](specs/agent-session-tree/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../../docs/pitfalls.md) 约束。

## Execution Model

- **分支与基线**：基于干净 `v2`（提交 `cbd8bd36`）拉出本地特性分支 `feat/deliver-agent-session-tree`，按 OpenSpec 双门禁机制推进：编码前门禁（`编码前门禁`）通过后，按工作包 `WP1 -> WP2 -> WP3 -> WP4` 依次落实红测（Red Check）、产品实现与增量回归，最终在单一干净提交 `<tested-sha>` 上通过并行独立 `tester` + `reviewer` 集成交付门禁（`WP5`）并执行原子四步归档。
- **既有平台资产（已核对当前代码树）**：
  - `node.sqlite3`：`node_session_parents`（`app/src/session_storage/session_tree_schema.rs`、`session_tree.rs`、`source_tree.rs`、`session_tree_records.rs`）提供 `record_session_parent`、`resolve_session_tree`、`session_tree_members`。
  - `transcript-cache.sqlite3`（Schema v2）：`TranscriptCacheCoordinator` 实现物理隔离展示快照库、轮次索引 `transcript_turns`、延迟索引、30 天滑动保留与 10 GiB 上限清理及 `replace_with_replay` / `purge_deleted_native_session`。
  - 管理协议：`HistoryPageInput`（`target` / `child` / `turns` / `mode`）与 P-256 签名 `PageCursor`。
  - 控制权协调：`SessionControlCoordinator` 管理根目标 `controllerClientId` / `controlEpoch` 接管状态。
  - **实测 ACP v2 与 `codex-acp 2.5.0` 基线**：当前 [strategy.rs](../../../../app/src/adapters/acp/strategy.rs#L233-L269) 在 `Version::V1` 发 `session/load`、在 `Version::V2` 发 **`session/resume` + `replayFrom: {"type":"start"}`**；工作区 `@agentclientprotocol/codex-acp` `2.5.0` 在 `toV1ClientCapabilitiesView` 中会丢弃请求中的 `capabilities.subagents`，而在 V2 下默认启用 `StandardSubagentEventRouter`，在实时执行与 `session/resume` 重放（`streamStandardHistory`）期间输出 `subagent_update`（复合 ID `${encodeURIComponent(root)}:subagent:${encodeURIComponent(threadId)}`）、子会话标准 `user_message_chunk`/`agent_message_chunk`/`tool_call_update`/`state_update` 以及父侧 `CollabAgentReporter`/`SubagentActivityReporter` 委派工具更新；不支持私有 `_io.github.lindongfang.acp-remote/child-history`。

## Parallel Assessment

- **跨工作包顺序依赖**：
  - `WP1 -> WP2` 存在直接契约依赖：`WP2` 的重放窗口接纳子帧、树对账裁剪（`reconcile_replayed_tree`）、直属 `parent` + 同源跨树防火墙及子轮次索引依赖 `WP1` 落地的 ACP v2 `session/resume` / `capabilities.subagents` 协商、`StructuredItemKind::{Subagent, Delegation}` 投影、复合子 ID 归一化与重复 `toolCallId` 委派独立锚定、以及 `HistoryPageInput.parent` / `CursorScope`。
  - `WP2 -> WP3` 依赖管理端线缆、实时多流与集成行为：`WP3` 的 `management/session-protocol/history.ts`、`workbench/child-step-controller.ts` 与 `shared-view-controller.ts`（轻薄 `streamId` 多流委托）对接 `WP1`/`WP2` 冻结的 `history.page`（`target` + `child` + `parent` + `turns` + 正序游标）、实时活跃子流与 `Subagent`/`Delegation` 投影载荷。
  - `WP1 + WP2 + WP3 -> WP4`：全链路受控双端/真实 Codex E2E 需要全部后端、控制器与前端静态资源嵌入产出完整构建的 `acp-remote.exe`。
- **包内可并行性**：
  - 编码阶段，`WP1` 内部 ACP 协议/投影、复合子 ID 映射与 `history.page` 游标单测可并行检查；`WP3` Layer 0 视图（`subagent-step.ts`）与结构检查脚本可并行验证；`WP5` 门禁阶段独立 `tester` 与独立 `reviewer` 并行启动，互不继承编码对话。

## Work Packages

| ID | Scope | Owner / Role | Depends On | Files / Modules | Verification | Exit Criteria |
| --- | --- | --- | --- | --- | --- | --- |
| `WP1` | ACP v2 协商与 `V1` 边界保护、`Subagent` 原地状态更新与重复 `CollabAgent` / `delegation` 独立锚定、复合子 ID 归一化、标准用户轮次分类（兼 `session_message`）与 `history.page` `parent`/游标域隔离 | Coder | 编码前门禁 `passed` | `app/src/adapters/acp/{strategy.rs,shared_view_projection.rs,turn_classify.rs}`, `app/src/adapters/acp/native_dispatch/capacity_observation.rs`, `app/src/domain/{shared_projection.rs,history_page/cursor.rs,history_page.rs}`, `app/src/application/shared_views/{journal.rs,indexed_journal.rs,projection_wire.rs}`, `app/src/management_ws/session_protocol/{history.rs,tests.rs}` | `AST-003`, `AST-004`, `AST-005`, `AST-006` | Red Checks 转绿；`TOOL_FIELD_COUNT = 9` 与 `V1` 不变；同次 `subagent_update` 不分裂且多次不同 `toolCallId` 委派独立保留；无 `unwrap`/`expect`；相关 Rust 单测通过 |
| `WP2` | `verify_history_child` 显式直属 `parent` 与同源跨树校验、`transport/{state,reader}` 根 `session/resume` 窗口接纳子帧与 `reconcile_replayed_tree`（含 SQLite/`CapacityTree`/`SourceSlot`/快照裁剪）、实时子流 `SharedViews` 绑定、零开销离线展开四不变量与全链条 `SessionControlState`/建边屏障/50 槽位继承 | Coder | `WP1` | `app/src/adapters/acp/transport/{state.rs,reader.rs}`, `app/src/adapters/acp/native_views/replay.rs`, `app/src/application/native_dispatch/{read_source.rs,session_tree_records.rs,capacity_tree.rs,source_tree.rs,approval_inventory.rs,approval_association.rs,approval_service.rs}`, `app/src/application/shared_views/source.rs`, `app/src/session_storage/{session_tree.rs,request_registry.rs,approval_owner/mod.rs,approval_owner/association.rs}`, `app/src/node/{native_views.rs,native_views/history.rs,approval_owner.rs,request_authority.rs}`, `app/src/transcript_cache/coordinator.rs`, `app/src/node/tests/` | `AST-007`, `AST-008`, `AST-009`, `AST-010`, `AST-011`, `AST-012`, `AST-013`, 既有 `HN-*`/`SCT-*`/`STC-*`/`CP-*` | Red Checks 转绿；`node.sqlite3` 零新表；`!child_history_enabled` 保护 `HN-012`/`HN-029`；重放失败不误写 `on_live_update`；建边与审批无竞态丢单；父忙碌期间活跃子实时流可观察；离线四不变量与 WSS 测试全通 |
| `WP3` | Web Layer 0 反转端口与子步骤边界 DOM、Layer 1 `history.page` `parent` 与展示格式化、Layer 2 `child-step-controller.ts` 原位多流多层正序分页/独立重复委派、保留 `childControls()` 兼容与设计文档同步 | Coder | `WP1`, `WP2` | `clients/web/src/views/{subagent-step.ts,projection.ts,content-store.ts,timeline.ts,timeline.css}`, `clients/web/src/management/{session-protocol/history.ts,session-protocol.ts,session-view-display.ts}`, `clients/web/src/workbench/{child-step-controller.ts,history-page-controller.ts,shared-view-controller.ts}`, `clients/web/tests/`, `testing/probes/deliver-agent-session-tree/web-structure.py`, 实现文档 | `AST-002`, `AST-014`, `npm run check:web`, `clients/web/qa/timeline/browser.mjs`, 既有 `HN-025`/`HN-026` | DAG 单向无环；零 `innerHTML` 等注入；全部文件满足行数预算（`shared-view-controller.ts <= 650`）；`FIXTURE-SHA256.md` 六文件零改动；既有 `childControls` 兼容；Vitest 与 Edge DOM 回归全绿 |
| `WP4` | 受控双端 HTTPS/WSS + 生产 Web 浏览器全链路 E2E、真实 Codex CLI 隔离 `CODEX_HOME` 沙盒 E2E、凭据零泄漏探针与全仓 `check` / `build:rust` / 提交受测 `<tested-sha>` | Coder | `WP1`, `WP2`, `WP3` | E2E 测试套件（Rust/Web）、凭据脱敏探针、`openspec/changes/deliver-agent-session-tree/tasks.md`（勾选 `1.1`–`1.4`） | `AST-001`, `AST-010`, `AST-015`, `AST-016`, `npm run check`, `npm run build:rust`, `git diff --check` | 双端受控 E2E 全通；真实 Codex E2E 按隔离边界实测（或如实记录 `not-run`）；Windows Job Object 残余进程为 0；全仓检查全绿并生成干净 `<tested-sha>` |
| `WP5` | 集成交付独立验收（`tester`）与代码审查（`reviewer`）、阻塞项闭环复验、纯文档签字及 OpenSpec 四步原子归档 | Independent `tester` & `reviewer` -> Coder | `WP4`（干净 `<tested-sha>`） | `plan.md`, `tasks.md`, `docs/pitfalls.md`, `openspec/specs/agent-session-tree/spec.md`, `openspec/changes/archive/2026-11-22-deliver-agent-session-tree/`, `docs/architecture/`, `README.md`, `testing/suites/agent-session-tree/tests.md` | 完整 `AST-001`–`AST-016` 独立重跑与 `npm run check:spec`, `git diff --check` | 并行双门禁均 `passed`；纯文档签字提交后一次性原子提交完成四步归档闭环 |

## Merge Order

1. **前置门禁基准（`编码前门禁` 前）**：提交修订对齐后的规划基线（`.openspec.yaml`, `proposal.md`, `design.md`, `tests.md`, `plan.md`, `tasks.md`）至本地分支 `feat/deliver-agent-session-tree`；独立 `reviewer` 通过并登记纯文档签字提交。
2. **代码工作包推进（按序提交/验证）**：`WP1`（ACP 协议与投影/游标） -> `WP2`（重放子帧窗口、树校验与对账、实时子流、根控制与建边屏障） -> `WP3`（Web Layer 0–3 UI/多流控制器与结构守卫） -> `WP4`（双端 E2E、真实 Codex 沙盒 E2E 与全仓检查）。`1.1`–`1.4` 勾选后形成单一干净、未包含 `2.1` 勾选的提交 `<tested-sha>`。
3. **交付门禁与归档提交**：`WP5` 并行独立 `tester` 与 `reviewer` 严格校验 `<tested-sha>`；如有修补提交则交原报告人重验并更新 `<tested-sha>`；双门禁通过后先提交一次仅含 `plan.md` 与 `tasks.md`（勾选 `2.1`）的纯文档签字提交，随后执行一次原子四步归档提交。全过程严格留在本地分支 `feat/deliver-agent-session-tree`，未获用户明确要求不推送或改写历史。

## Project Verify

按工作区实际配置（`package.json` 与 `testing/suites/verify-suite.mjs`）执行如下命令验证（Windows PowerShell 链式执行）：

- **Spec 与规划完整性**：`node testing/suites/verify-suite.mjs --change deliver-agent-session-tree; if ($LASTEXITCODE -eq 0) { npm run check:spec }`
- **Web 分层、行预算与夹具不变性**：`python testing/probes/deliver-agent-session-tree/web-structure.py`、`npm run check:web`、`node clients/web/qa/timeline/browser.mjs`
- **Rust 单元、WSS 集成与完整构建**：`npm run check:rust`、`npm run build:rust`（含受控分包定向 `cargo test` 及真实 Node HTTPS/WSS 集成用例）
- **E2E 与全仓交付检查**：`npm run check`、受控双端浏览器 E2E 与隔离 `CODEX_HOME` 真实 Codex E2E、`git diff --check`

## Main E2E

```yaml
mode: required
entry: AST-015 / AST-016（真实构建 acp-remote.exe + 内嵌生产 Web + 隔离 HTTPS/WSS 双浏览端受控 ACP V2 E2E，及隔离 CODEX_HOME 真实 Codex E2E）
environments:
  - 受控 ACP V2 subagents 双浏览器端到端（AST-015，必跑通过）
  - 真实 Codex CLI / @agentclientprotocol/codex-acp 隔离认证沙盒（AST-016，缺环境时按规则如实记为 not-run）
gates:
  - 实时父子多流交错输出 + 同子会话多次委派独立步骤展开 + 3 层嵌套级联正序分页（默认 10 / 自定义 5）
  - 只读端只读展开但子审批与写操作被拒（session_not_controlled）；根会话 control.takeover 迁移整树控制权并拦截旧控制者子审批
  - 节点冷重启 0 新子进程命中 transcript-cache.sqlite3 离线子分页；外部删改后经 session/resume 显式同步清理陈旧边、内存树与快照；既有 childControls 兼容正常
  - Windows Job Object 验证 acp-remote.exe、测试 peer 及真实 Codex 完整子进程树退出归零且零敏感凭据泄漏
```

## Risks

- **旧私有扩展与标准 ACP V2 双轨迹共存回归**：既有 `HN-012`、`HN-020`、`HN-027`、`HN-029` 依赖 V1、`child_history`、缺省 `parent` 与手工 `childControls()` 入口，而 `codex-acp 2.5.0` 在 ACP v2 走 `session/resume` + `replayFrom` + `subagent_update` + `CollabAgentReporter`。
  - **缓解**：ACP `Version::V1` 不声明 `subagents` 且沿用 `session/load`；`Version::V2` 在 `!child_history_enabled` 下不强依赖响应回显 `subagents`；`HistoryPageInput` 在 `parent == None` 时完全保持既有游标指纹字节与后代校验，Web 保留 `childControls()`；显式传递 `parent` 时启用直属边与同源跨树校验。
- **`transport` 窗口误标子帧与重放失败脏写缓存**：未将子会话动态纳入 `DuringReplay` 窗口会导致子重放帧以 `Live`/`Current` 进入 `tap.on_live_update`。
  - **缓解**：`WP2` 直接改造 `transport/{state.rs,reader.rs}` 与 `replay.rs`，按在途根 `Replay` 窗动态收纳关联子/孙帧并在失败/取消分支测试确认零 `on_live_update` 污染。
- **异步树边写入与紧随子审批之间的竞态**：`source_tree` 异步落库若滞后于子 `session/request_permission` 会引发无归属失败。
  - **缓解**：在 `source_tree` 与 `approval_inventory` 间增加基于 `(source, child)` 的在途落库刷新等待屏障，纳入 `AST-012` 0ms 连发并发验证。
- **Web 行数红线与既有 `tool` 卡片 DOM 断言保护**：`shared-view-controller.ts` 仅余 19 行空间，且 `qa/timeline/browser.mjs` 对首按钮与 `.acp-timeline__raw` 相邻关系有硬断言。
  - **缓解**：全部展开/多流状态放在 `child-step-controller.ts`，`shared-view-controller.ts` 只增数行委托；`.acp-timeline__tree-boundary` 严格插入 `rawHost` 之后。

## Handoff

- **编码前门禁交付物**：修订后的 `.openspec.yaml`、`proposal.md`、`specs/agent-session-tree/spec.md`、`design.md`、`tests.md`、`plan.md`、`tasks.md`（通过 `verify-suite.mjs` 与 `npm run check:spec`）。
- **编码前门禁复核要点（供原独立 `reviewer` `75c50531` 复验 B1–B5 与 NB1–NB4 闭环）**：
  - B1：V2 重放已统一改为 `session/resume`（`replayFrom: {"type":"start"}`），V2 不依赖服务端响应回显 `subagents`，明确 `subagent_update` 原地更新 vs `CollabAgent`/重复委派独立卡片规则与 `<root>:subagent:<threadId>` 归一化映射，降级 `session_message`/`delegation` 为可选通用扩展兼容而非 Codex 主路径前提；
  - B2：`transport/{state,reader}` + `replay.rs` 重放子帧窗口归类、`reconcile_replayed_tree` 对 `node_session_parents` / `CapacityTree` / `SourceSlot` / 快照四端联动裁剪及 `WP2` 文件列表已完整补齐；
  - B3：`SharedViews` 活跃子目标实时只读绑定、`history.page` 父忙碌期活跃子实时读取与 Web `child-step-controller.ts` 多流注册链已闭环；
  - B4：`approval_inventory -> approval_association -> association::lookup -> node/approval_owner -> request_registry::current -> approval_service::verify_actor` 完整契约与 `spawn_guarded` 同步屏障已补齐；
  - B5：`HistoryPageController.childControls()` 与 `parent = None` 既有兼容已明确保留；
  - NB1–NB4：同源跨树校验、`shared-view-controller.ts` 行余量控制与 DOM 顺序、`AST-009` 冷热双工况、`Code Review` 标准六列表头已全数对齐。
- **交付阶段传递物（`WP4 -> WP5`）**：干净本地提交 `<tested-sha>`（勾选 `tasks.md` `1.1`–`1.4`，`2.1` 未勾选）、Red Check 前后记录与全量实测证据。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Independent Pre-code Reviewer (`75c50531`) | `proposal` / `specs` / `design` / `tests` / `plan` / `tasks` 与现行代码/ACP v2 契约一致性 | 无阻断级协议、架构、安全或回归冲突 | passed | 规划基线 `8d68fd78d08d38dc1d49fb430983be6e9eb03cdd` 复核通过（B1–B5 与 NB1–NB4 均闭环；准许启动 `WP1`） |
| 集成交付门禁 | Independent Delivery Reviewer & Independent Delivery Tester | `WP1`–`WP4` 全量代码、静态检查、红绿验证与真实双端/Codex E2E | 独立 `tester` 与 `reviewer` 双通过且签发在同一干净 `<tested-sha>` | passed | 受测提交 `f6ac88f771c06ce307738efa271e7044d4838005` 独立代码审查与独立测试验收双通过（`B1`/`NB1`/`NB2` 全部 `closed`，`AST-001`–`AST-015` `passed`，`AST-016` 按上游 `codex-acp 2.5.0` 子线程无 `userMessage` 边界如实记 `not-run` 且真实子代理与安全子项全通） |

## Findings

- **第一轮编码前独立审查（`aabf8d8`）阻塞项（B1–B5）与建议（NB1–NB4）**：独立 `reviewer`（`75c50531`）检出 5 项设计/协议与现行代码互斥点（B1 ACP v2 `session/resume` 与 `codex-acp 2.5.0` 实际事件模型、B2 `transport` 重放子帧窗口与子树裁剪缺失、B3 实时父子交替流与 `SharedViews`/父忙碌冲突、B4 全链条根树审批映射与建边竞态、B5 Non-Goals 与 `childControls()` 冲突）及 4 项建议（NB1 同源跨树防护、NB2 `shared-view-controller.ts` 19 行余量与 DOM 顺序、NB3 `AST-009` 冷热两工况、NB4 表头命名）。上述全部条目均已在本轮修订合并进 `proposal.md`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md`，已于 `8d68fd78d08d38dc1d49fb430983be6e9eb03cdd` 经原独立 `reviewer` 复验全部 `closed`。
- **第一轮 `WP5` 独立交付审查（`e40e735dbb5cfd8a601a9752243fa6857ada2dd2`）发现项（`B1`、`NB1`、`NB2`）**：独立 `reviewer` 检出：① `B1`（中 / 功能缺陷）：`CachedHistory` 跨页读取（`app/src/transcript_cache/store/history.rs::page_records`）仅捞取页内锚点同 `(session, identity)` 的旧记录，导致早期轮次（`< start`）或跨序轮次（`> end`）的 `subagent_update` 未进入私有 `IndexedJournal` 种子，使后续页上的 `CollabAgent` 跟进委派退化为 `Tool`（已先运行 Red Check `ast_b1_cached_later_page_preserves_collab_delegation_from_earlier_subagent_update` 确认失败，修复后 `before < start` 与 `after > end` `Subagent` 种子分置 `prior_tool_anchors` / `tool_updates` 并转绿）；② `NB1`（低）：`clients/web/src/management/session-view-display.ts` `commitStagingRebind` 替换传输对象时丢弃 `childStepPort`（已修复并补 Vitest 断言）；③ `NB2`（低）：`app/src/application/shared_views/indexed_journal.rs` 对 `sessionUpdate: "delegation"` 扩展亦统一执行 `known_subagents` 门控并补单测验证。上述三项已在受测提交 `f6ac88f771c06ce307738efa271e7044d4838005` 经独立 `reviewer` 复核与独立 `tester` 回归实测确认全部 `closed`，零新增问题。

## Verification Results

- **`AST-001`（全仓检查与依赖/Schema 守卫）**：`passed` —— 在本工作区执行 `npm run check`（`check:spec` 20/20 规范 + 8/8 归档 + `verify-suite.mjs` 253/253 场景映射；`check:web` `tsc --noEmit` + Vitest 47 文件 1086 测试 + `vite build`；`check:rust` `cargo fmt --check` + `cargo clippy --all-targets --locked -- -D warnings` + `--lib` 1167 测试 + 全集成/示例测试全通）、`npm run build:rust` 与 `git diff --check` 全部退出 `0`；`app/Cargo.toml`、`app/Cargo.lock`、`clients/web/package.json` 与 `app/src/session_storage/schema.rs` 零修改。
- **`AST-002`（Web 分层、行数预算与受保护夹具）**：`passed` —— `testing/probes/deliver-agent-session-tree/web-structure.py` 核查 61 模块、251 条导入边零反向、0 次 `innerHTML`/`outerHTML`/`insertAdjacentHTML`，`main.ts` `60/250`、`management/session-protocol.ts` `82/120`、`session-view-display.ts` `424/650`、`shared-view-controller.ts` `647/650`、`child-step-controller.ts` `472/650`，`FIXTURE-SHA256.md` 六文件字节与 SHA-256 零变动。
- **`AST-003`–`AST-014`（单元、WSS 集成与 Web/Edge DOM 回归）**：`passed` —— 覆盖 `agent_session_tree_wss_cases`（8/8，含 `[B1]` 跨页 `CollabAgent` 回归 `ast_b1_cached_later_page_preserves_collab_delegation_from_earlier_subagent_update`）、`child_history_wss_cases`（12/12）、`transcript_cache_wss_cases`（61/61）、`ast_nb2_delegation_extension_requires_known_subagent_before_promotion`、`principal_replay_complete_survives_post_response_live_segment`、`ast_wp4_v2_composite_child_frames_before_subagent_update_stay_during_replay`、`collect_operation_replay_frame_enrolls_early_composite_child_frames`、Vitest（`child-step-controller.test.ts` 含重绑 `childStepPort` 保留断言）及 `clients/web/qa/timeline/browser.mjs` 真实 Edge 回归（已确认 `tl-v3` 为基线既有正则差异）。
- **`AST-015`（受控双浏览器真实节点 HTTPS/WSS E2E）**：`passed` —— `ast_015_controlled_dual_browser_e2e` 通过（证据 `testing/runs/deliver-agent-session-tree/ast-015-e2e.json`）：验证双 Edge 配对、父忙碌 3 层子树与重复委派实时展开、只读端仅可展开不可批控、根 `control.takeover` 全树迁移与旧代际拦截、冷重启 `0` 子进程离线展开及传统 `childControls` 兼容、`explicit_refresh` 对账清理、双方零 `pageerror` 与 Job Object 退出归 `0`。
- **`AST-016`（隔离 `CODEX_HOME` 真实 Codex E2E）**：`not-run` —— 受限于工作区真实 `@agentclientprotocol/codex-acp` `2.5.0` 在子线程实时路由（`StandardSubagentEventRouter.handleChild`，`dist/index.js:35947,35963`）与历史重放（`streamStandardHistory`，`dist/index.js:52294`）均未向子会话输出用户帧（`userMessage`），子轮次边界按规格无法证明，正向多轮子分页记为 `not-run`；隔离 E2E（证据 `testing/runs/deliver-agent-session-tree/ast-016-real-e2e.json`）仍已实测通过真实 Codex `subagent_update` + `CollabAgent` 委派卡片展示、`unsupported_capability`（`"当前连接暂不支持对该子会话按轮次分页。"`）诚实边界提示、节点冷重启 `reopen` 同步（`0` 离线子进程）、`explicit_refresh` 同步、`0` `pageerror`、Job Object 退出归 `0` 与 `7` 个 `auth.json` 凭据零泄漏。
- **`WP5` 独立交付门禁**：`passed` —— 独立 `reviewer` 与独立 `tester` 在同一干净受测提交 `f6ac88f771c06ce307738efa271e7044d4838005` 并行完成复核签署：独立审查确认 `B1`/`NB1`/`NB2` 全部 `closed`、受保护基线与禁用宏扫描零违规；独立测试在前后干净工作区双检下重跑 `verify-suite.mjs`、`check:spec`、`web-structure.py`、`check:web`（Vitest 47/47 文件 1086/1086）、`qa/timeline/browser.mjs`（58/59，`TL-v3` 为 `cbd8bd36` 既有正则差异）、`cargo fmt --check`、全目标 `clippy -D warnings`、定向单测/WSS 套件、`build:rust` 与 `agent_session_tree_e2e_acceptance -- --ignored`，确认 `AST-001`–`AST-015` 全数 `passed`，`AST-016` 按上游 `codex-acp 2.5.0` 子线程未发 `userMessage` 边界如实记 `not-run` 且真实子代理卡片、受限提示、重启/刷新同步、Job Object 归零与 `7` 项凭据零泄漏全部验证通过。
