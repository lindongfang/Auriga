# Tasks

## 1. 原生删除能力、存储清理协调与 Web 闭环实现

- [x] 1.1 WP1 实现 ACP 原生删除三态能力模型（`Capabilities.{delete, delete_scope_guard}` / `NativeDeleteCapability`）、`session/delete` 编解码、结构化 `RemoteError`（`scope_changed` 与 `not_found` 及 `occupied` 互斥）全链透传、`SessionControlCoordinator` 原子删除冻结/释放方法及 5 个闭集 WSS action 线缆契约；完成判据：先跑 Red Check 再完成 `SDL-003` 全部 Rust/协议单元单测且 `cargo clippy --all-targets --locked -- -D warnings` 零警告。
- [x] 1.2 WP2 落地 SQLite Schema 16 → 17 增量表与 `v16 -> v17` 迁移、三表联合审计预算、修复 `register_inner` 拦截 `retired=1`、实现 `SessionDeleteCoordinator`（控制权/范围复核/前置释放/派发前后故障分离/同步擦除快照与封存 live 视图/最小审计）、`ExplicitRefresh` `not_found` 淘汰快照且保持 `STC-008` 兼容、`NodeInputUploads` 空闲与删目标回收、`data_lifecycle_cleanup` 墓碑并发清理器、`DataLifecycleMaintenance` 与 WSS 集成；完成判据：完成 `SDL-004`–`SDL-013`、`STC-008` 回归与 `v16 -> v17`/重启校验单测，并同步写入 `docs/implementation/session-data-lifecycle.md`。
- [x] 1.3 WP3 实现 Web Layer 1/2 模块化原生删除、固定范围预览确认与最小删除审计界面及控制器（`session-protocol/lifecycle.ts`、`protocol.ts`、`error-messages.ts`、`client.ts`、`wire-codec.ts`、`session-delete-view.ts`、`session-delete-controller.ts`，在 `management-workbench.ts` 挂载并在 `shared-view-controller.ts` 处理 `native_session_not_found` 清除旧视图，通过紧凑冗余保持全部受限文件 `<= 650` 行；零改动 `main.ts` 与 6 受保护夹具）；完成判据：通过 `testing/probes/deliver-session-data-lifecycle/web-structure.py`（`SDL-002`）、`npm run check:web`（`SDL-014`）、`node clients/web/qa/timeline/browser.mjs` 回归及同步 `docs/implementation/web-workbench.md`。
- [x] 1.4 WP4 交付 `app/tests/session_data_lifecycle_e2e_acceptance.rs`（内嵌生产 Web 的 `acp-remote.exe` 双 Edge 受控全链路 + 本机真实 `codex-acp`/`pi-acp` 握手能力实测与 Job Object/凭据零泄漏）并跑通全仓工程检查；完成判据：`npm run check`、`npm run build:rust`、`web-structure.py`、`SDL-015` 及 `git diff --check` 全绿并锁定干净受测 `<tested-sha>`。

## 2. 集成验收与交付检视

- [ ] 2.1 WP5 基于固定干净受测 `<tested-sha>` 并行执行独立 `openspec-tester` 正式验收与独立 `openspec-reviewer` 交付检视（如有阻断问题则修补新 commit 并由原提出者复核关闭）；完成判据：`SDL-001`–`SDL-015` 必需项全部通过、双门禁签署 `passed` 且精简摘要与反引号证据路径回填 `plan.md`。

## Workflow follow-up

- 归档在同一本地提交内按原子顺序执行：① 将增量规格 `openspec/changes/deliver-session-data-lifecycle/specs/session-data-lifecycle/spec.md` 合并生成长期规格 `openspec/specs/session-data-lifecycle/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-11-30-deliver-session-data-lifecycle/` 并补齐内部指向变更外相对链接的 `../` 层级，同步更新 `README.md`、`docs/architecture/capability-map.md` 与 `openspec/changes/deliver-backup-recovery/proposal.md` 引用 → ③ 建立长期套件 `testing/suites/session-data-lifecycle/tests.md`（合并 `### SDL-*` 正文、按日期升序追加 `Source definitions` 并以四列 `## 需求关联` 表 100% 覆盖 15 个长期场景） → ④ 运行 `npm run check:spec` 与 `git diff --check` 校验通过后在当前本地分支提交。
