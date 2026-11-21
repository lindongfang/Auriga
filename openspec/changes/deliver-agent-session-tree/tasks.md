# Tasks: Agent 会话树（`deliver-agent-session-tree`）

- 本文件严格对照 [proposal.md](proposal.md)、[design.md](design.md)、[tests.md](tests.md) 与 [plan.md](plan.md) 拆解实施工作包与门禁节点。
- 实施前须完成编码前独立 `reviewer` 门禁签字（`plan.md` `## Code Review` `编码前门禁` = `passed`）；交付前须通过同一干净 `<tested-sha>` 的独立 `tester` + `reviewer` 双门禁并提交纯文档签字，再执行四步归档。

## 1. Implementation

- [ ] 1.1 WP1 协议协商、结构投影、轮次分类与 `history.page` 游标扩展
  - 执行对应 Red Checks（重复委派覆盖、`session_message` 未切分、带 `parent` 游标跨用、V1 越权），完成 Rust 协议与领域单测并验证 `AST-003`、`AST-004`、`AST-005`、`AST-006` 全绿。
- [ ] 1.2 WP2 严格直属父子校验证明、根重放子事件缓冲与快照对账清理、根树控制与容量继承
  - 执行对应 Red Checks（显式 `parent` 跨级/兄弟冒充、重放缺失子成员快照残留、只读端或旧控制者子审批放行），实现并验证 `node_session_parents` 直属校验、零开销本地快照离线展开（0 进程 / 0 槽位 / 不重置 30m 闲置 / 不续期 30d TTL）、`reconcile_replayed_tree` 与 `!child_history_enabled` 保护、以及 `SessionControlState` 全链路继承；验证 `AST-007`、`AST-008`、`AST-009`、`AST-010`、`AST-011`、`AST-012`、`AST-013` 全绿。
- [ ] 1.3 WP3 Web Layer 0–3 分层子步骤卡片、原位正序多级展开与结构守卫
  - 执行对应 Red Checks（原位展开污染父分页、嵌套收起残留或 DOM 顺序破坏），完成 `views/subagent-step.ts`、`management/session-protocol/history.ts`、`workbench/child-step-controller.ts` 及相关控制器/样式与实现文档同步；运行 Vitest、`npm run check:web`、真实 Edge `clients/web/qa/timeline/browser.mjs` 及 `testing/probes/deliver-agent-session-tree/web-structure.py`，验证 `AST-002`、`AST-014` 全绿且 `FIXTURE-SHA256.md` 六文件零改动。
- [ ] 1.4 WP4 双端受控 HTTPS/WSS 浏览器 E2E、真实 Codex 沙盒 E2E 与全仓门禁检查
  - 交付双浏览器受控 `acp-remote.exe` 全链路 E2E（`AST-015`）、隔离 `CODEX_HOME` 真实 Codex E2E（`AST-016`，环境不足时按边界记 `not-run`）与敏感凭据零泄漏探针（`AST-010`）；运行 `npm run check`、`npm run build:rust`、`npm run check:spec` 与 `git diff --check` 验证 `AST-001` 全绿；勾选 `1.1`–`1.4` 并提交用于独立交付门禁的干净 `<tested-sha>`。

## 2. Delivery Gate & Archive

- [ ] 2.1 WP5 独立 `tester` + `reviewer` 集成交付门禁验收、纯文档签字与 OpenSpec 归档闭环
  - 仅在 `1.1`–`1.4` 全部完成并提交干净 `<tested-sha>` 后触发：并行委托独立 `tester`（实测验证 `AST-001`–`AST-016` 并记录实际执行/环境条件）与独立 `reviewer`（审查全部代码、测试、安全与契约合规）；若有任何阻塞则修补新提交并回原报告人复验；全部 `passed` 后做纯文档签字提交（更新 `plan.md` 与勾选本项），随后一次性完成 OpenSpec 四步归档提交。

## 3. Workflow follow-up

- 编码前门禁仅审核 `proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md` 与 `tasks.md` 之间的闭环一致性及测试可验证性，未获门禁签字不启动 `1.1` 产品代码修改。
- 严格禁止在 `node.sqlite3` 增加或篡改未授权表结构；严格禁止修改 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 所列 6 个受保护夹具字节。
- 所有 `L6` 真实 Harness 验收必须使用独立临时 `CODEX_HOME` 与 Windows Job Object 守卫，真实前提不满足时如实记为 `not-run`，绝不以模拟对端结论冒充真实 Codex 通过。
- 归档前核查并沉淀本次踩坑观察至 `docs/pitfalls.md`，按四步闭环同步 `openspec/specs/agent-session-tree/spec.md`、`docs/architecture/` 与 `testing/suites/agent-session-tree/tests.md`，严禁直接裸跑 `openspec archive` CLI 命令。
