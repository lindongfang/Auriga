# Plan

## Execution Model

- 执行：按 `WP1 → WP2 → WP3` 串行推进开发实现与自测闭环；在 `tasks.md` 勾选全部开发任务（`1.x`）并保持集成交付门禁任务（`2.1`）为 `- [ ]` 后，提交至本地功能分支 `feat/f03-workbench-sidebar` 生成干净受测集成 `commit SHA`，再交由不继承开发对话的独立 `openspec-tester` 与独立 `openspec-reviewer` 针对同一 `commit SHA` 并行门禁。
- 隔离：当前分支仅修改 `clients/apps/desktop-workbench/src/styles/sidebar.css`、`clients/apps/desktop-workbench/src/workbench/sidebar/*`、`clients/apps/desktop-workbench/src/workbench/modals/*`、`clients/apps/desktop-workbench/src/app.tsx`（仅追加 `?sidebar-preview=1` 路由分支）以及对应单元测试与双内核 E2E；严禁触碰 `crates/*`、`clients/packages/contract-client/*`、`workbench-store.ts`、`WorkbenchShell.tsx`、`mock-transport.ts`、`DesktopWorkbenchApp.tsx`、`ExternalSessionsPanel.tsx` 与 `DesktopSmokeApp.tsx`，严禁未经授权执行 `git push`。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Frontend]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净受测 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`sidebar.css` 样式与 `sidebar-model.ts` / `session-modals-model.ts` 纯逻辑模型 + Vitest 单测）为公共底层模型与样式契约，是 `WP2`（`src/workbench/sidebar/`）与 `WP3`（`src/workbench/modals/`、`SidebarPreviewApp.tsx`、`app.tsx`、`workbench-sidebar.spec.ts`）的共同前置，按 `WP1 → WP2 → WP3` 顺序落地并遵守 `styles -> components -> workbench` 单向导入门禁。
- 集成门禁阶段由独立 `openspec-tester` 与 `openspec-reviewer` 针对同一锁定 `commit SHA` 并行只读/隔离执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地侧栏与弹窗独立样式 `sidebar.css`、跨平台路径消歧/三级树/防竞态纯模型与分叉/弹窗纯逻辑模型及 Vitest 单元测试（覆盖 `WKBN-028`、`WKBN-029`、`WKBN-030` 纯逻辑部分） | none | coder | `clients/apps/desktop-workbench/src/styles/sidebar.css`, `clients/apps/desktop-workbench/src/workbench/sidebar/sidebar-model.ts`, `clients/apps/desktop-workbench/src/workbench/modals/session-modals-model.ts`, `clients/tests/unit/workbench-sidebar-modals.test.ts` | 语义化侧栏/弹窗 CSS（零硬编码色值、零 `backdrop-filter: blur()`）、跨平台路径与同名消歧算法、分叉模式判定与分支名生成/校验及单测 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP2 | 实现左侧「节点-目录-会话」三级导航树、受控节点范围选择器、本地过滤框、状态筛选胶囊、单驱动外部会话按需懒加载与视口防溢出上下文菜单（覆盖 `WKBN-028`、`WKBN-029`、`WKBN-030` 菜单部分） | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/sidebar/SidebarHeader.tsx`, `clients/apps/desktop-workbench/src/workbench/sidebar/DirectoryExternalSessions.tsx`, `clients/apps/desktop-workbench/src/workbench/sidebar/SessionContextMenu.tsx`, `clients/apps/desktop-workbench/src/workbench/sidebar/WorkbenchSidebar.tsx`, `clients/apps/desktop-workbench/src/workbench/sidebar/index.ts` | 完整响应式 SolidJS 侧栏组件树（`@kobalte/core/select`、`<DriverIcon />`、`requestToken` 防竞态、`useEscapeStack` 分层接入、零自动扫描） | `npm --prefix clients run check:static` |
| WP3 | 实现四类 `@kobalte/core/dialog` 受控弹窗、独立 `?sidebar-preview=1` 双内核预览入口与 Playwright 双内核 E2E 验收套件（覆盖 `WKBN-028`、`WKBN-029`、`WKBN-030` 全端到端与回归） | WP1, WP2 | coder | `clients/apps/desktop-workbench/src/workbench/modals/RenameSessionModal.tsx`, `clients/apps/desktop-workbench/src/workbench/modals/NewSessionModal.tsx`, `clients/apps/desktop-workbench/src/workbench/modals/ForkSessionModal.tsx`, `clients/apps/desktop-workbench/src/workbench/modals/ArchiveDeleteSessionModal.tsx`, `clients/apps/desktop-workbench/src/workbench/modals/index.ts`, `clients/apps/desktop-workbench/src/workbench/sidebar/SidebarPreviewApp.tsx`, `clients/apps/desktop-workbench/src/app.tsx`, `clients/tests/e2e/workbench-sidebar.spec.ts` | 重命名/新建/Fork/归档硬删除四类受控弹窗（默认 `cleanupWorktree=false`）、独立 `?sidebar-preview=1` 预览入口与双内核 `1280×800` / `390×600` E2E 测试 | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立独立 CSS 与跨平台纯逻辑模型及单测基线 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 2 | WP2 | 消费 `WP1` 样式与纯模型构建左侧三级树、懒加载与上下文菜单 | `npm --prefix clients run check:static` |
| 3 | WP3 | 组装四类受控弹窗、`?sidebar-preview=1` 独立预览入口与双内核全量校验 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（工作区 `C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue310_auriga_progress`） | OpenSpec 全部活动/归档规范、`spec-driven` Schema 与 `verify-suite.mjs` 100% 通过（退出码 `0`） |
| PV2 | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build && npm --prefix clients run test:e2e -- --workers=4`（工作区 `C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue310_auriga_progress`） | 覆盖 `WKBN-028`、`WKBN-029`、`WKBN-030` 与既有全套回归：`check:static`（TS 全量严格检查 + ESLint SolidJS + 工作区/安全边界）、Vitest 全量单测、Vite 生产构建与 Playwright `chromium` + `webkit` 双内核全绿（零 `console.error`/`pageerror`、零原生 `<select>`、零 `innerHTML`、零溢出） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/desktop-workbench/spec.md`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | `openspec-reviewer`（独立只读） | `[Lens-Frontend]` `[Lens-Security]` 跨平台路径消歧、单驱动防脉冲与乱序竞态、`@kobalte/core` + `EscapeStack` 焦点分层、Wave 2 防冲突边界与用例防假阳性 | 0 有效 `blocker`/`major`（存在则遵循 R1 -> R2 受控两步收敛） | passed | R1 (`17422537`) 直通 `passed`：0 blocker / 0 major，3 minor（窄视口过滤框局部 Escape、预览延迟钩子对齐夹具、弹窗 z-index <= 90）已吸收至实施约束 |
| 集成交付门禁（`feat/f03-workbench-sidebar` 干净受测集成 `commit SHA`） | `openspec-reviewer`（独立只读） | `[Lens-Frontend]` `[Lens-Security]` `git diff origin/main..HEAD` 全量代码、SolidJS 信号边界、零 `innerHTML`/零 `<select>`/零模糊遮罩、防溢出与双内核测试真伪 | 独立 `tester` 与 `reviewer` 均 `passed`，0 遗留高危项 | passed | R1 (`6e9abde5`, `630457a2`) 发现 3 major + 1 minor → 修复于 `392c8a23` 并经 R1 销单 → R2 冷启动收敛审 (`3594a9d8`) `R1 -> R2 (clean-pass)` 0 新增高危 `passed` |

## Main E2E

```yaml
mode: required
```

## Risks

- `@kobalte/core/dialog` 自带 `DismissableLayer` `Escape` 监听可能与 `WorkbenchShell` 捕获阶段 `EscapeStack` 冲突 → 弹窗组件显式阻止 Kobalte 默认 `onEscapeKeyDown` 并统一接入 `useEscapeStack().push({ tier: "modal", ... })`，同时确保弹出内部 `Select` 时由 `hasExpandedExternalPopperLayer` 先行放行。
- `exactOptionalPropertyTypes: true` 与 `solid/no-destructure` 在 SolidJS 组件间传递可选回调函数时易触发类型报错 → 全部可选属性统一声明 `?: T | undefined`，不解构 `props` 并通过 `check:static` 强校验。

## Handoff

- 编码前门禁通过前严禁进入业务编码。
- 开发完成并自测全绿后勾选 `tasks.md` `1.1`–`1.3`（保持 `2.1` 为 `- [ ]`），在本地分支 `feat/f03-workbench-sidebar` 提交受测集成 `commit SHA` 并交接给独立 `openspec-tester` 与 `openspec-reviewer`。

## Findings

| ID | Source | Severity | Snapshot / SHA | Summary | Fix / Resolution SHA | Status | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F03-R1-01 | R1 (`[Lens-Frontend]`) | major | `630457a2d48fa083c03fe533099d40ef183139d5` | 窄视口左栏抽屉内展开本地过滤框后按 `Escape`，被 `WorkbenchShell` 捕获阶段 `EscapeStack` 截胡直接关闭整张抽屉 | `392c8a23e825b253728e3af8f387231acc6d9b39` | closed | `SidebarHeader.tsx` 已改用 `tier: "modal_substate"` + `ESCAPE_PASS_THROUGH` 并补 `390×600` 回归；R1 (`6e9abde5`) 销单、R2 (`3594a9d8`) 核验关闭 |
| F03-R1-02 | R1 (`[Lens-Frontend]`) | major | `630457a2d48fa083c03fe533099d40ef183139d5` | 四类受控弹窗初始化 `createEffect` 过度追踪 `nodesById` / `sessions` 信号，后台推送会重置用户输入与目标驱动 | `392c8a23e825b253728e3af8f387231acc6d9b39` | closed | 四类弹窗均已改用 `createEffect(on(..., () => untrack(...)))` 并补后台刷新不重置回归；R1 销单、R2 核验关闭 |
| F03-R1-03 | R1 (`[Lens-Frontend]` / `[Lens-Security]`) | major | `630457a2d48fa083c03fe533099d40ef183139d5` | `WKBN-028`–`WKBN-030` 对照 `tests.md` 存在命令参数、空白重命名、预设切换、右键菜单、`390×600` 全弹窗与超长文本溢出及 `requestToken` 单测缺口 | `392c8a23e825b253728e3af8f387231acc6d9b39` | closed | 已抽离 `applyExternalQuerySuccess` / `applyExternalQueryError` 单测并补全全部 E2E 断言；R1 销单、R2 核验关闭 |
| F03-R1-04 | R1 (`[Lens-Frontend]`) | minor | `630457a2d48fa083c03fe533099d40ef183139d5` | `ForkSessionModal` 空串 `baseBranch` 透传与 `SidebarHeader` `Select.Value` 缺省可选链防御 | `392c8a23e825b253728e3af8f387231acc6d9b39` | closed | 已补充 `src.gitBranch?.trim() || "main"` 与 `sel.selectedOption()?.label ?? ""`；R1 销单、R2 核验关闭 |

## Verification Results

- 受测集成版本：`392c8a23e825b253728e3af8f387231acc6d9b39`
- 执行者与环境：独立 `openspec-tester` (`9795a09c`)，Windows 本地隔离工作树，原始运行日志位于被忽略的 `testing/runs/workbench-sidebar-f03/`（`00-verify-suite.log` 至 `05-test-e2e.log`）
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change workbench-sidebar-f03` → exit `0`（`implementation-ready, 3 cases`）
  - `npm run check:spec` → exit `0`（13 项活跃规格/变更、31 项归档变更、`spec-driven` Schema 与 12 套件 250 用例 / 199/199 场景映射全绿）
  - `npm --prefix clients run check:static` → exit `0`（`tsc` 严格编译 + ESLint SolidJS + 边界与安全扫描 `10/10` 通过）
  - `npm --prefix clients run test:unit` → exit `0`（Vitest `13 passed (13)` files, `68 passed (68)` tests, `0 skipped`）
  - `npm --prefix clients run build` → exit `0`（`tsc --build` + Vite 生产构建 149 modules）
  - `npm --prefix clients run test:e2e -- --workers=4` → exit `0`（Playwright `chromium` 22 + `webkit` 22 = `44 passed`, `0 failed, 0 skipped`, 耗时 `51.9s`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-028 | 独立 `openspec-tester` (`9795a09c`) | `392c8a23e825b253728e3af8f387231acc6d9b39` | passed | 详见 `testing/runs/workbench-sidebar-f03/02-check-static.log`、`03-test-unit.log`、`05-test-e2e.log`（跨平台路径/同名目录消歧、三级树排序与折叠、断连探针、底部设置与 CSS/源码静态门禁全绿） |
| WKBN-029 | 独立 `openspec-tester` (`9795a09c`) | `392c8a23e825b253728e3af8f387231acc6d9b39` | passed | 详见 `testing/runs/workbench-sidebar-f03/03-test-unit.log` 与 `05-test-e2e.log`（零自动扫描、单驱动懒加载、游标分页、`requestToken` 乱序防护、`Pi` 降级、XSS 零执行零落库预览与双路径接管全绿） |
| WKBN-030 | 独立 `openspec-tester` (`9795a09c`) | `392c8a23e825b253728e3af8f387231acc6d9b39` | passed | 详见 `testing/runs/workbench-sidebar-f03/03-test-unit.log` 与 `05-test-e2e.log`（右键/三点上下文菜单、`Rename`/`New`/`Fork`/`ArchiveDelete` 四类受控弹窗、`cleanupWorktree` 强制默认 `false`、`390×600` 抽屉过滤框 `Escape` 与全弹窗超长不可换行零溢出及既有 38 项双内核回归全绿） |

- 未执行项与实质限制：`not-run` 项为 Linux（`WebKitGTK`）与 macOS（`WKWebView`）真机物理外观验证（本地仅 Windows 物理宿主机，留待 GitHub Actions 三平台矩阵），以及 Rust 后端控制面与 `DesktopWorkbenchApp.tsx` 主视图联调（本变更严格遵循 Wave 2 隔离边界，零修改 `crates/*` 与旧工作台主视图，统一由后续集成变更收口）。
- 问题关闭依据：`F03-R1-01`–`F03-R1-04` 经原 R1 `openspec-reviewer` (`6e9abde5`) 复核关闭且零局部副作用，并经全新冷启动 R2 `openspec-reviewer` (`3594a9d8`) 达成 `R1 -> R2 (clean-pass)` 0 新增高危 `passed`。
