# Agent 会话树（`deliver-agent-session-tree`）实施计划

本文为 OpenSpec 变更 `deliver-agent-session-tree` 的编码前实施计划，依据 [proposal.md](proposal.md)、[specs/agent-session-tree/spec.md](specs/agent-session-tree/spec.md)、[design.md](design.md) 与独立编写的 [tests.md](tests.md) 制定，并受 [docs/hard-rules.md](../../../docs/hard-rules.md) 与 [docs/pitfalls.md](../../../docs/pitfalls.md) 约束。

## Execution Model

- **分支与基线**：基于干净 `v2`（提交 `cbd8bd36`）拉出本地特性分支 `feat/deliver-agent-session-tree`，按 OpenSpec 双门禁机制推进：编码前门禁（`编码前门禁`）通过后，按工作包 `WP1 -> WP2 -> WP3 -> WP4` 依次落实红测（Red Check）、产品实现与增量回归，最终在单一干净提交 `<tested-sha>` 上通过并行独立 `tester` + `reviewer` 集成交付门禁（`WP5`）并执行原子四步归档。
- **既有平台资产（已核对当前代码树）**：
  - `node.sqlite3`：`node_session_parents`（`app/src/session_storage/session_tree_schema.rs`、`session_tree.rs`、`source_tree.rs`、`session_tree_records.rs`）提供 `record_session_parent`、`resolve_session_tree`、`session_tree_members`。
  - `transcript-cache.sqlite3`（Schema v2）：`TranscriptCacheCoordinator` 实现物理隔离展示快照库、轮次索引 `transcript_turns`、30 天滑动保留与 10 GiB 上限清理及 `replace_with_replay` / `purge_deleted_native_session`。
  - 管理协议：`HistoryPageInput`（`target` / `child` / `turns` / `mode`）与 P-256 签名 `PageCursor`。
  - 控制权协调：`SessionControlCoordinator` 管理根目标 `controllerClientId` / `controlEpoch` 接管状态。
  - 实测协议基线：工作区 `@agentclientprotocol/codex-acp` `2.5.0` 在 ACP `Version::V2` 初始化并声明 `capabilities.subagents` 时启用 `StandardSubagentEventRouter`，在实时执行与根 `session/load` 重放（`streamStandardHistory`）期间输出 `subagent_update` + 子会话 `session/update`（含 `session_message`），不实现私有 `child-history` 扩展。

## Parallel Assessment

- **跨工作包顺序依赖**：
  - `WP1 -> WP2` 存在直接契约依赖：`WP2` 的重放树协调（`reconcile_replayed_tree`）、直属 `parent` 校验及子轮次索引依赖 `WP1` 落地的 ACP v2 `capabilities.subagents` 协商、`StructuredItemKind::{Subagent, Delegation}` 投影、`session_message` 轮次分类、重复委派锚点及 `HistoryPageInput.parent` / `CursorScope`。
  - `WP2 -> WP3` 依赖管理端线缆与集成行为：`WP3` 的 `management/session-protocol/history.ts` 与 `workbench/child-step-controller.ts` 对接 `WP1`/`WP2` 冻结的 `history.page`（`parent` + `turns` + `child` + 正序游标）与 `subagent`/`delegation` 投影载荷。
  - `WP1 + WP2 + WP3 -> WP4`：全链路受控双端/真实 Codex E2E 需要全部后端、控制器与前端静态资源嵌入产出完整构建的 `acp-remote.exe`。
- **包内可并行性**：
  - 在编码实现阶段，`WP1` 内部 ACP 协议/投影、轮次分类与 `history.page` 游标单测可并行检查；`WP3` Layer 0 视图（`subagent-step.ts`）与结构检查脚本可并行验证；`WP5` 门禁阶段独立 `tester` 与独立 `reviewer` 并行启动，互不继承编码对话。

## Work Packages

| ID | Scope | Owner / Role | Depends On | Files / Modules | Verification | Exit Criteria |
| --- | --- | --- | --- | --- | --- | --- |
| `WP1` | ACP v2 `subagents` 协商、`Subagent`/`Delegation` 结构化与原始 JSON 投影、重复委派独立锚定、`session_message` 轮次切分与 `history.page` `parent`/游标域隔离 | Coder | 编码前门禁 `passed` | `app/src/adapters/acp/{strategy.rs,shared_view_projection.rs,turn_classify.rs}`, `app/src/domain/{shared_projection.rs,history_page/cursor.rs,history_page.rs}`, `app/src/application/shared_views/{journal.rs,indexed_journal.rs,projection_wire.rs}`, `app/src/management_ws/session_protocol/{history.rs,tests.rs}` | `AST-003`, `AST-004`, `AST-005`, `AST-006` | Red Checks 转绿；`TOOL_FIELD_COUNT = 9` 与 `V1` 不变；无 `unwrap`/`expect`；相关 Rust 单元测试通过 |
| `WP2` | `verify_history_child` 显式直属 `parent` 严格校验、根 `session/load` 重放子事件缓冲与 `reconcile_replayed_tree` 对账清理、零开销本地快照离线展开与整树 `SessionControlState`/50 槽位继承 | Coder | `WP1` | `app/src/application/native_dispatch/{read_source.rs,session_tree_records.rs,approval_service.rs,approval_inventory.rs,approval_association.rs}`, `app/src/adapters/acp/native_views/replay.rs`, `app/src/node/{native_views.rs,native_views/history.rs,approval_owner.rs,request_authority.rs}`, `app/src/session_storage/approval_owner/{mod.rs,association.rs}`, `app/src/transcript_cache/coordinator.rs`, `app/src/node/tests/` | `AST-007`, `AST-008`, `AST-009`, `AST-010`, `AST-011`, `AST-012`, `AST-013`, 既有 `HN-*`/`SCT-*`/`STC-*`/`CP-*` | Red Checks 转绿；`node.sqlite3` 零新建表；`!child_history_enabled` 保护 `HN-012`/`HN-029`；四项零开销离线不变量与真实节点 HTTPS/WSS 测试全通 |
| `WP3` | Web Layer 0 反转端口与子步骤边界 DOM、Layer 1 `history.page` `parent` 与展示格式化、Layer 2 原位多层正序分页/独立重复委派控制器及设计文档同步 | Coder | `WP1`, `WP2` | `clients/web/src/views/{subagent-step.ts,projection.ts,content-store.ts,timeline.ts,timeline.css}`, `clients/web/src/management/{session-protocol/history.ts,session-protocol.ts,session-view-display.ts}`, `clients/web/src/workbench/{child-step-controller.ts,history-page-controller.ts,shared-view-controller.ts}`, `clients/web/tests/`, `testing/probes/deliver-agent-session-tree/web-structure.py`, 实现文档 | `AST-002`, `AST-014`, `npm run check:web`, `clients/web/qa/timeline/browser.mjs`, 既有 `HN-025`/`HN-026` | DAG 单向无环；零 `innerHTML` 等注入；满足行预算；`FIXTURE-SHA256.md` 六文件零改动；Vitest 与 Edge DOM 回归全绿 |
| `WP4` | 受控双端 HTTPS/WSS + 生产 Web 浏览器全链路 E2E、真实 Codex CLI 隔离 `CODEX_HOME` 沙盒 E2E、凭据零泄漏探针与全仓 `check` / `build:rust` / 提交受测 `<tested-sha>` | Coder | `WP1`, `WP2`, `WP3` | E2E 测试套件（Rust/Web）、凭据脱敏探针、`openspec/changes/deliver-agent-session-tree/tasks.md`（勾选 `1.1`–`1.4`） | `AST-001`, `AST-010`, `AST-015`, `AST-016`, `npm run check`, `npm run build:rust`, `git diff --check` | 双端受控 E2E 全通；真实 Codex E2E 按隔离边界实测（或如实记录 `not-run`）；Windows Job Object 残余进程为 0；全仓检查全绿并生成干净 `<tested-sha>` |
| `WP5` | 集成交付独立验收（`tester`）与代码审查（`reviewer`）、阻塞项闭环复验、纯文档签字及 OpenSpec 四步原子归档 | Independent `tester` & `reviewer` -> Coder | `WP4`（干净 `<tested-sha>`） | `plan.md`, `tasks.md`, `docs/pitfalls.md`, `openspec/specs/agent-session-tree/spec.md`, `openspec/changes/archive/2026-11-21-deliver-agent-session-tree/`, `docs/architecture/`, `README.md`, `testing/suites/agent-session-tree/tests.md` | 完整 `AST-001`–`AST-016` 独立重跑与 `npm run check:spec`, `git diff --check` | 并行双门禁均 `passed`；纯文档签字提交后一次性原子提交完成四步归档闭环 |

## Merge Order

1. **前置门禁基准（`编码前门禁` 前）**：提交规范规划基线（`.openspec.yaml`, `proposal.md`, `design.md`, `tests.md`, `plan.md`, `tasks.md`）至本地分支 `feat/deliver-agent-session-tree`；独立 `reviewer` 通过并登记纯文档签字提交。
2. **代码工作包推进（按序提交/验证）**：`WP1`（ACP 协议与投影/游标） -> `WP2`（存储树校验、重放对账、根树控制继承） -> `WP3`（Web Layer 0–3 UI/控制器与结构守卫） -> `WP4`（双端 E2E、真实 Codex 沙盒 E2E 与全仓检查）。`1.1`–`1.4` 勾选后形成单一干净、未包含 `2.1` 勾选的提交 `<tested-sha>`。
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
  - 实时父子交错输出 + 同子会话多次委派独立步骤展开 + 3 层嵌套级联正序分页（默认 10 / 自定义 5）
  - 只读端只读展开但子审批与写操作被拒（session_not_controlled）；根会话 control.takeover 迁移整树控制权并拦截旧控制者子审批
  - 节点冷重启 0 新子进程命中 transcript-cache.sqlite3 离线子分页；外部删改后显式同步清理陈旧边与缓存
  - Windows Job Object 验证 acp-remote.exe、测试 peer 及真实 Codex 完整子进程树退出归零且零敏感凭据泄漏
```

## Risks

- **旧私有扩展与新标准协议共存回归**：既有 `HN-012`、`HN-020`、`HN-029` 依赖 `_io.github.lindongfang.acp-remote/child-history` 与缺省 `parent` 后的根后代语义。
  - **缓解**：ACP `Version::V1` 保持不声明 `capabilities.subagents`；重放子树对账严格加 `!child_history_enabled` 守卫；`HistoryPageInput` 当 `parent == None` 时完全保持既有游标指纹字节与后代校验路径，Web 步骤卡片显式传 `parent` 则走严格直属边与作用域隔离游标。
- **同子多委托在单次子回合不可分割时的误裁风险**：`spec.md` 与 `design.md` 均确认目前无独立子回合区间协议字段。
  - **缓解**：`ContentIdentity` 与 Web `child-step-controller.ts` 按委托步骤实例键保留独立父步骤与各自独立展开状态；展开底层共有子历史时显式渲染作用范围边界说明，绝不猜测截取。
- **子会话审批链路跨多处解析遗漏**：除 `approval_owner::association::lookup` 外，`app/src/node/approval_owner.rs` 与 `approval_service.rs::verify_actor` 亦涉及原生会话 ID 与根目标比对。
  - **缓解**：在 `WP2` 通过 Red Check 先行验证只读端被拒、根接管后新控制端放行子审批、旧控制端被 fenced 拒绝的整条 HTTPS/WSS 真实链路。
- **Web 既有 `tool` 卡片 DOM 断言与受保护夹具破坏风险**：修改 `PROJECTION_FIELDS` 或在 `rawNotice`/`.acp-timeline__raw` 之前插入 DOM 节点会破坏 `qa/timeline/browser.mjs` 或 `FIXTURE-SHA256.md`。
  - **缓解**：保持 9 项 `PROJECTION_FIELDS` 与 `ItemProjection` 顶层键不变；仅将 `.acp-timeline__tree-boundary` 置于 `rawHost` 之后，并用独立复制的 `web-structure.py` 与 `browser.mjs` 全量验证。

## Handoff

- **编码前门禁交付物**：`.openspec.yaml`、`proposal.md`、`specs/agent-session-tree/spec.md`、`design.md`、`tests.md`、`plan.md`、`tasks.md`（均通过 `verify-suite.mjs` 与 `npm run check:spec`）。
- **编码前门禁审查要点（给独立 `reviewer`）**：确认 `HistoryPageInput { target, child, parent?, turns?, mode }` 与现行代码及 `HN-003`/`HN-007`/`HN-020` 无冲突；确认 `verify_history_child` 显式 `parent` 严格直属校验证明；确认 `approval_owner` + `approval_service` 全链路覆盖；确认 `AST-001`–`AST-016` 对齐全部 Spec Requirements/Scenarios；确认无 `innerHTML` 与夹具破坏隐患。
- **交付阶段传递物（`WP4 -> WP5`）**：干净本地提交 `<tested-sha>`（勾选 `tasks.md` `1.1`–`1.4`，`2.1` 未勾选）、Red Check 前后记录、`npm run check` / `npm run build:rust` / `web-structure.py` / `browser.mjs` / `AST-015` / `AST-016`（含环境判定与 `passed`/`not-run` 原文输出）。

## Code Review

| Gate | Phase | Reviewer | Scope | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Pre-code Gate | 待指派 | `proposal.md`、`specs/agent-session-tree/spec.md`、`design.md`、`tests.md`、`plan.md`、`tasks.md` | pending | 待计划基线提交后由独立 `reviewer` 审查并签署 `passed` |
| 集成交付门禁 | Delivery Gate | 待指派 | `WP1`–`WP4` 全量代码、测试、安全与真实 E2E | pending | 待提交干净 `<tested-sha>` 后由独立 `tester` 与 `reviewer` 并行验收复核 |

## Findings

- 编码前架构对照核查已于本计划内完成消歧：
  1. 将原设计草案中的 `limit` / `target = childSessionId` 收敛为兼容现行 `HistoryPageInput { target, child, parent?, turns?, mode }` 模型，保护既有 `HN-003`/`HN-007`/`HN-020` 基线；
  2. 明确 `verify_history_child` 在携带显式 `parent` 时必须仅校验证明直属 `parent_session_id == p`，消除原有仅查祖先集合放行跨级访问的安全盲区；
  3. 明确除 `approval_owner::association::lookup` 外，须同步打通 `app/src/node/approval_owner.rs` 与 `approval_service.rs::verify_actor` 以完整支撑子审批继承根控制权与接管切换；
  4. 在编码前阶段发现并修正前次独立 `tester` 子 Agent 因交互确认超时未能写盘 `tests.md` 的问题，已核验其独立产出的 `AST-001`–`AST-016` 并同步微调 `AST-003`/`AST-006`/`AST-007` 对 `target/child/parent/turns` 的描述一致性。
- 实施与门禁阶段若出现新发现，将在对应工作包或 `WP5` 如实追加记录。

## Verification Results

- **当前阶段（编码前规划期）**：待执行 `node testing/suites/verify-suite.mjs --change deliver-agent-session-tree` 与 `npm run check:spec` 校验；编码实现、Red Checks、`WP1`–`WP4` 及 `WP5` 独立验收与真实 Codex 运行状态均尚处于 `not-run`，严禁提前填写为通过。
