# Tasks: 外部原生会话显式纳管（`deliver-native-session-import`）

- 本文件严格对照 [proposal.md](proposal.md)、[design.md](design.md)、[tests.md](tests.md) 与 [plan.md](plan.md) 拆解实施工作包与门禁节点。
- 实施前须完成编码前独立 `openspec-reviewer` 门禁签字（`plan.md` `## Code Review` `编码前门禁` = `passed`）；交付前须通过同一干净 `<tested-sha>` 的独立 `openspec-tester` + `openspec-reviewer` 双门禁并提交纯文档签字，再执行四步原子归档。

## 1. Implementation

- [x] 1.1 WP1 ACP 能力声明与结构化外部占用 `RemoteError { code, occupied }` 全链透传（含 `source_sessions.rs`/`shared_view_read.rs`/`observation.rs`/`runtime.rs` 与免触发 `on_resume_rejected` / `remote_missing_keys`）、`V1` `loadSession` 恢复加载、`SessionControlCoordinator::claim_if_uncontrolled`（原子预填 `root_target_id`）及 `session.import` WSS 闭集线缆契约（6 字段 `SourceLaunchSelectionInput`）；完成判据：先执行 Red Check 单测确认结构化占用误标 `remote_missing_keys`/未知字段未拒绝等失败基线，再通过 `NSI-003` 全部 Rust 协议与控制权单元检查且运行路径零 `unwrap`/`expect`
- [x] 1.2 WP2 Schema 15 → 16 增量表 `node_imported_native_roots`（统一 `session_capacity` / `request_registry` / `automatic_capacity_release` / `session_tree` 已验证根判定与 `v15->v16` 迁移测试）、`product_targets` 写事务并发幂等（含 `TargetEvidence` 同步）、多配置 `target.bind` 复用、子树刷新核验、Per-Root 单飞 `SessionImportCoordinator`（零名额 `probe_source_read`、`pure_memory` 拒绝、仅单次加载 + `sync_imported_replay` / `resume_only` 缺口保留、修正后四步失败回滚序 `release -> join_reads -> capacity_closed -> released=1` + `!capabilities.close` 独享整源/共享兜底及 `import_cleanup_unconfirmed`）与 WSS `session.import` 接入；完成判据：补齐 `docs/implementation/native-session-import.md`，通过 `NSI-004`–`NSI-012` 全部 WSS 集成与 Schema/Capacity/Control 回归测试
- [x] 1.3 WP3 Web Layer 0–3 显式纳管视图与控制器（`session-protocol/import.ts` 复用 6 字段选区与 7 字段控制快照、`protocol.ts` 4 错误码、`native-import-view.ts`、`native-import-controller.ts`、错误信息及 `source-session-controller.ts`/`management-workbench.ts` 各 `<= 10` 行极简挂载）、`web-structure.py`（基线 `6bd3e713`）与 `web-workbench.md` 更新；完成判据：`shared-view-controller.ts` 零改动且全模块 `<= 650` 行，`FIXTURE-SHA256.md` 六夹具字节零变化，通过 `NSI-002`、`NSI-013`、`npm run check:web` 与 `node clients/web/qa/timeline/browser.mjs`
- [x] 1.4 WP4 双端受控 `acp-remote.exe` 浏览器 E2E（`NSI-014`）、隔离 `CODEX_HOME` 真实 Codex E2E 与凭据零泄漏探针（`NSI-015`）及全仓门禁检查；完成判据：`npm run check`、`npm run build:rust`、`git diff --check` 全绿且 Windows Job Object 退出归 `0`，勾选 `1.1`–`1.4`（保持 `2.1` 未勾选）并提交干净受测 `<tested-sha>`

## 2. Delivery Gate & Archive

- [x] 2.1 WP5 并行执行独立 `openspec-tester`（逐例复测 `NSI-001`–`NSI-015`）与独立 `openspec-reviewer` 集成交付门禁；完成判据：全部阻断项在新 commit 经原提出者复核关闭，纯文档签字提交更新 `plan.md` 与本项勾选后，按四步原子提交完成规范/长期套件/归档与引用同步

## Workflow follow-up

- 编码前门禁通过前不得启动 `1.1` 产品代码修改；`tests.md` 由独立 `openspec-tester` 编写与修订，禁止同一对话兼做未合审越权编码。
- 严格禁止修改 Schema 1..15 既有历史表定义与行数据（仅允许 `schema_version = 15 -> 16` 严格增量 `node_imported_native_roots` 迁移），或修改 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 所列 6 个受保护前端夹具。
- 归档在同一本地提交内按原子顺序执行：① 合并 `specs/native-session-import/spec.md` 至 `openspec/specs/native-session-import/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-11-24-deliver-native-session-import/` 并补齐内部相对路径 `../` 层级，同时更新 `README.md`、`docs/architecture/capability-map.md` 与 `openspec/changes/deliver-session-data-lifecycle/proposal.md` 引用 → ③ 创建并合并主能力套件 `testing/suites/native-session-import/tests.md`（升序登记 `Source definitions` 与四列 100% 映射表）及同步核对 `docs/pitfalls.md` → ④ 运行 `npm run check:spec` 与 `git diff --check` 全绿后提交（本节严禁使用 `- [ ]` 或 `- [x]` checkbox）。
