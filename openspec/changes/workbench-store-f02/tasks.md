# Tasks

## 1. 多节点会话 Store 状态机、投影引擎与确定性 Mock 实现

- [x] 1.1 WP1 在 `clients/packages/contract-client/src/timeline.ts` 补齐 `ProjectedTimelineItem` 六大结构化字段（`fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist`、`elicitationCard`）透传与单调保真逻辑，导出主子会话树待决门禁聚合纯函数 `collectSessionTreePendingGates`，并补齐 `WorkbenchShellPreview.tsx` 与既有单测字面量兼容字段及 `contract-client-timeline-recovery.test.ts` 新增断言；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 全绿且 `@auriga/contract-client` 保持纯 `ES2023` 零 DOM 边界
- [x] 1.2 WP2 在 `clients/apps/desktop-workbench/src/workbench/workbench-store.ts` 同步 `MutableTimelineItem` 与热路径更新，落地活跃回合状态机（`hasLiveRunningWork`、`isThreadBlockedOnUser`、`isThreadActiveTurn`、`computeThreadLifecycleStatus`）、筛选防跳台守卫（`matchesSidebarFilter`、`canKeepActiveThreadPinned`、`applySidebarFilter`）、复合键草稿/引用芯片/附件隔离与四类 `blob_lease_release` 清理及零落库 `externalPreviewThread` 内存槽位；完成判据：`npm --prefix clients run check:static` 与既有 `test:unit` 保持全绿且完全向下兼容旧入口
- [x] 1.3 WP3 在 `clients/apps/desktop-workbench/src/workbench/mock-transport.ts` 修正子会话审批 `alpha-appr-sub` 外层 `subagentSessionId` 并新增孙会话审批夹具 `appr-grandchild-1`、补齐本机与远程节点全部 `C-01`/`C-02` 新契约确定性响应，在 `clients/tests/unit/workbench-store.test.ts` 补齐全部状态机/防跳台/草稿隔离/租约释放/冒泡/外部预览/Mock 契约单测，并在 `clients/tests/e2e/desktop-workbench.spec.ts` `WKBN-004` 补齐前置子会话展开点击；完成判据：`npm run check:spec` 与 `npm run check:web` 全绿（退出码 `0`）

## 2. 集成验收与交付检视

- [ ] 2.1 WP1 WP2 WP3 锁定本地分支 `feat/f02-workbench-store` 干净的受测集成 `commit SHA`，运行全量规范、静态与双内核验证并交独立 `openspec-tester` 与独立 `openspec-reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将 `specs/desktop-workbench/spec.md` 增量合并至 `openspec/specs/desktop-workbench/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-workbench-store-f02/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `WKBN-021`、`WKBN-022` 合入 `testing/suites/desktop-workbench/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不直接推送 `main`）。
