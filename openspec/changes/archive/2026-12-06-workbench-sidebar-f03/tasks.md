# Tasks

## 1. 开发实现与自测

- [x] 1.1 WP1 在 `clients/apps/desktop-workbench/src/styles/sidebar.css` 实现三层语义化侧栏与弹窗样式（零硬编码色值、零 `backdrop-filter: blur()`、WebKit 防溢出），在 `src/workbench/sidebar/sidebar-model.ts` 与 `src/workbench/modals/session-modals-model.ts` 实现跨平台路径提取与同节点同名目录多级消歧、三级树排序/超 3 条折叠、单驱动防竞态合并、工作区预设收集、分叉模式判定与规则分支名建议/重名校验，并在 `clients/tests/unit/workbench-sidebar-modals.test.ts` 完成全覆盖单测且 `npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 通过。
- [x] 1.2 WP2 在 `clients/apps/desktop-workbench/src/workbench/sidebar/` 实现 `SidebarHeader.tsx`（`@kobalte/core/select` 节点范围、可展开本地过滤与 `inline_edit` Escape 收起、折叠/展开全部与新建按钮、五胶囊状态筛选）、`DirectoryExternalSessions.tsx`（零自动扫描按需单驱动懒加载、`requestToken` 防竞态、游标加载更多、`capability_unsupported` 友好提示）、`SessionContextMenu.tsx`（视口防溢出定位、`floating_menu` Escape 关闭、权限与外部预览锁定）及 `WorkbenchSidebar.tsx` / `index.ts`（三级可折叠树、断连探针、目录置顶、超 3 条折叠、简洁会话行无增删行数噪音、底部摘要与设置入口）且 `npm --prefix clients run check:static` 通过。
- [x] 1.3 WP3 在 `clients/apps/desktop-workbench/src/workbench/modals/` 实现 `RenameSessionModal.tsx`、`NewSessionModal.tsx`（手动路径+预设、Worktree 开关、离线强拦截+前往环境设置回调）、`ForkSessionModal.tsx`（外部预览锁定、同驱动原生 `session_fork` vs 异构/不支持独立 Worktree `session_create`、规则建议与重名拦截）、`ArchiveDeleteSessionModal.tsx`（可逆归档 vs 不可逆硬删除、`cleanupWorktree` 每次打开强制默认 `false`）与 `index.ts`，在 `SidebarPreviewApp.tsx` 与 `app.tsx` 挂载隔离 `?sidebar-preview=1` 入口，并新增 `clients/tests/e2e/workbench-sidebar.spec.ts` 通过 `npm run check:spec` 与 `npm run check:web`（`chromium` + `webkit` 双内核 `1280×800` / `390×600` 全绿及既有回归零退化）。

## 2. 集成交付门禁

- [x] 2.1 WP1 WP2 WP3 提交本地分支干净受测集成 `commit SHA` 后，交由独立 `openspec-tester` 完成 `WKBN-025`、`WKBN-026`、`WKBN-027` 与全量回归验收，并由独立 `openspec-reviewer` 按 `[Lens-Frontend]` `[Lens-Security]` 完成集成交付检视且达到 `passed`。

## Workflow follow-up

- 集成交付门禁通过后，回填 `plan.md` `Verification Results` 与 `Code Review` 状态，并在纯文档收尾提交中勾选任务 `2.1` 为 `- [x]`。
- 核对 `docs/governance/pitfalls.md` 后按原子四步归档：合入增量规格至 `openspec/specs/desktop-workbench/spec.md`、移动目录至 `openspec/changes/archive/YYYY-MM-DD-workbench-sidebar-f03/` 并补齐相对路径、合入测试用例正文与四列映射至 `testing/suites/desktop-workbench/tests.md`，最后运行 `npm run check:spec` 并在本地功能分支提交归档 commit。
