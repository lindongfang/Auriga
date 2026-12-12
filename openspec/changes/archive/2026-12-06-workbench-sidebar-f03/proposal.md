# Proposal: 实现左侧「节点-目录-会话」三级树、单驱动外部会话懒加载与新建/Fork/归档弹窗（F-03）

## Why

基于封板桌面工作台原型（`docs/prototypes/auriga_agent.html`）以及已合入 `main` 的底座 `F-01`（`#308` / `#318`）与 `F-02`（`#309` / `#325`），需要作为 **Wave 2 前端核心模块单（Track F 3/7，对应 GitHub Issue #310）**，落地左侧「环境节点 → 项目目录 → 会话列表」三级导航树、防脉冲单驱动外部原生会话按需懒加载与零落库预览接管，以及会话右键/三点菜单与新建/Fork/重命名/归档/彻底删除全套受控模态框（完整承接原 `#292`，并完成原 `#286` 重命名弹窗与 `#291` Worktree 创建/归档弹窗的前端部分）。

## Success Criteria

- **SC1（三级可折叠导航树、筛选头与跨平台路径消歧）**：在 `clients/apps/desktop-workbench/src/workbench/sidebar/` 与 `src/styles/sidebar.css` 中实现左栏头部（基于 `@kobalte/core/select` 的环境节点范围选择器、可展开/Esc 收起的本地过滤框、一键折叠/展开目录与顶部「新建」入口）、五胶囊状态筛选（`全部 / 待介入 / 运行 / 已完成 / 已归档` 及对应计数）、三级树（节点折叠/在线状态/断连一键探针重连 → 同节点同名目录自动逐级补齐父路径段消歧、支持目录置顶与按目录新建 → 会话状态圆点/标题/分支/单色驱动图标且无代码增删行数噪音、单目录超 3 条默认折叠与展开切换）以及底部统一设置入口按钮与当前活跃节点/启用驱动数摘要。
- **SC2（防脉冲单驱动外部会话按需懒加载与零落库双路径接管）**：严禁工作台启动或切换节点时自动调用 `external_sessions_list`；仅在用户显式点击指定目录下的「加载外部历史会话」后按单个选中驱动（`Codex | Antigravity | Pi` 胶囊）请求 `external_sessions_list(harnessId)` 并支持游标「加载更多」与过期乱序请求防护；对不支持枚举的驱动（如标准 ACP `Pi` 返回 `capability_unsupported`）展示友好提示；点击条目触发 `external_session_preview` 写入独立 `externalPreviewThread` 槽位（含 `truncated` 截断提示且零新增本地落库会话），并支持「登记并接管（`external_session_prompt` 传 `text: null`）」与「直接发消息接管（传非空 `text`）」双路径闭环。
- **SC3（会话上下文菜单与四类 `@kobalte/core/dialog` 受控弹窗）**：实现定位防溢出的会话右键/三点上下文菜单及四类受控模态框：① **重命名弹窗**（对接 `session_rename`，空白恢复默认名）；② **新建会话弹窗**（手动工作区路径输入 + 常用预设芯片、严禁宿主机任意目录遍历、Worktree 隔离切换、离线节点强拦截提交并提供「前往环境设置」回调跳转）；③ **Fork 弹窗**（外部只读预览未接管前强锁定 Fork；同驱动且 `supportsFork == true` 走原生 `session_fork`，异构驱动或不支持原生分叉时引导在新建独立 Worktree 启动全新空白会话；自动按 `fork/<原分支语义>-<harness>-f<序号>` 生成建议并拦截非法或重名分支）；④ **归档 / 彻底删除确认弹窗**（严格区分可逆 `session_archive` 与不可逆 `session_delete_hard`，受管未清理 Worktree 的 `cleanupWorktree` 复选框**每次打开默认强制不勾选 `false`**）。
- **SC4（Wave 2 四路并行防冲突边界）**：代码严格限定在独占目录 `clients/apps/desktop-workbench/src/workbench/sidebar/`、`clients/apps/desktop-workbench/src/workbench/modals/` 与 `clients/apps/desktop-workbench/src/styles/sidebar.css`，并在 `app.tsx` 中仅以最小隔离查询参数 `?sidebar-preview=1` 挂载独立预览壳 `SidebarPreviewApp.tsx`；严禁修改 `crates/*`、`clients/packages/contract-client/*`、`workbench-store.ts`、`WorkbenchShell.tsx`、旧 `DesktopWorkbenchApp.tsx` 与旧 `ExternalSessionsPanel.tsx`（旧入口清退与总装配统一留待 `#316` `I-01`）。
- **SC5（静态门禁、跨平台单测与双内核 390×600 零溢出）**：全量通过静态门禁（原生 `<select>` 为 `0`、零 `innerHTML`、零 `backdrop-filter: blur()`、遵守 `styles -> components -> workbench` 单向分层与 ESLint SolidJS 规则）；Vitest 单元测试覆盖跨平台（Windows `\` / 盘符 / UNC 与 POSIX `/` / `~`）路径提取、同名目录多级消歧、状态排序/折叠与分叉分支命名/校验规则；Playwright `chromium` + `webkit` 双内核验证 `?sidebar-preview=1` 全交互流程与 `1280×800` / `390×600` 窄视口零溢出，且既有用例（`/`、`?shell-preview=1`、`?smoke=1`）全绿零退化。

## What Changes

- **独立侧栏与弹窗样式（`clients/apps/desktop-workbench/src/styles/sidebar.css`）**：
  - 在 `F-01` 预留的独占样式文件中落地 `.aw-sidebar*`、`.aw-context-menu*` 与 `.aw-modal*` 样式规则，全量消费 `tokens.css` 三层语义变量，保持实色分层与 `.scroll-region` / `min-width: 0; min-height: 0` WebKit 防溢出防线。
- **左侧三级树、筛选头、单驱动外部会话懒加载与上下文菜单（`clients/apps/desktop-workbench/src/workbench/sidebar/`）**：
  - 新增纯模型 `sidebar-model.ts`（跨平台路径提取与同名消歧、树分组与优先级排序、状态计数与超 3 条折叠、外部会话防竞态去重逻辑）；
  - 新增组件 `SidebarHeader.tsx`、`DirectoryExternalSessions.tsx`、`SessionContextMenu.tsx`、`WorkbenchSidebar.tsx`、`SidebarPreviewApp.tsx`（独立预览与双内核验收入口）及 `index.ts`。
- **四类会话生命周期受控模态框（`clients/apps/desktop-workbench/src/workbench/modals/`）**：
  - 新增纯模型 `session-modals-model.ts`（工作区预设收集、同驱动原生 vs 异构/不支持独立 Worktree 分叉判定、规则分支名生成、Git 分支名合法性与重名拦截、跨平台隔离路径预览）；
  - 新增组件 `RenameSessionModal.tsx`、`NewSessionModal.tsx`、`ForkSessionModal.tsx`、`ArchiveDeleteSessionModal.tsx` 及 `index.ts`。
- **最小预览路由与测试资产（`src/app.tsx`、`clients/tests/`）**：
  - 在 `clients/apps/desktop-workbench/src/app.tsx` 追加 `?sidebar-preview=1` 路由分支；
  - 新增 Vitest 单元测试 `clients/tests/unit/workbench-sidebar-modals.test.ts` 与 Playwright 双内核端到端用例 `clients/tests/e2e/workbench-sidebar.spec.ts`。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 新增桌面工作台左侧「环境节点 → 项目目录 → 会话」三级导航树（跨平台同名目录消歧、状态筛选与断连重连探针）、防脉冲单驱动外部原生会话懒加载与双路径接管，以及会话上下文菜单与重命名/新建/Fork/归档/彻底删除四类受控模态框交互规范。

## Impact

- 受影响前端应用：`clients/apps/desktop-workbench`（仅新增或修改 `src/styles/sidebar.css`、`src/workbench/sidebar/*`、`src/workbench/modals/*` 及 `src/app.tsx` 预览参数路由分支）。
- 受影响测试资产：`clients/tests/unit/workbench-sidebar-modals.test.ts`、`clients/tests/e2e/workbench-sidebar.spec.ts`。
- 零修改边界：零 `crates/*`、零 `clients/packages/contract-client/*`、零修改 `workbench-store.ts` / `WorkbenchShell.tsx` / `mock-transport.ts` / `DesktopWorkbenchApp.tsx` / `ExternalSessionsPanel.tsx` / `DesktopSmokeApp.tsx`，不新增第三方依赖。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#310`（`[F-03]`，归口 `#292` 与 `#286` / `#291` 前端部分）、封板原型 [auriga_agent.html](../../../../docs/prototypes/auriga_agent.html) 及已合入 `origin/main` 的前置底座 `F-01`（`#318`）、`F-02`（`#325`）、`C-01`（`#317`）、`B-01`（`#322`）与 `B-04`（`#323`）。
- **依赖与接口确认**：已实测确认 `origin/main`（`33b5616d`）完整提供 `WorkbenchShell`、`EscapeStackProvider`/`useEscapeStack`、`Icon`/`DriverIcon`、`createWorkbenchStore`（含 `applySidebarFilter`、`matchesSidebarFilter`、`computeThreadLifecycleStatus`、`externalPreviewThread`、`openExternalPreviewThread`、`adoptExternalPreviewThread`）与 `createMockWorkbenchTransport`（含 `external_sessions_list`、`external_session_preview`、`external_session_prompt`、`session_create`、`session_rename`、`session_fork`、`session_archive`、`session_delete_hard`），且 `@kobalte/core`（`^0.13.10`）已自带 `dialog`、`select`、`checkbox`、`switch` 子路径，无需新增任何依赖。
- **既有测试与术语复核**：已核查 `testing/suites/desktop-workbench/tests.md` 当前稳定用例编号至 `WKBN-027`（含已合入 `origin/main` 的 F-04 `WKBN-023`–`WKBN-024` 与 F-06 `WKBN-025`–`WKBN-027`），本变更增量用例重编为从 `WKBN-028` 起编（`WKBN-028`–`WKBN-030`）；已复核 [领域术语表](../../../../docs/architecture/glossary.md)、[前端模块与样式架构](../../../../docs/architecture/frontend/overview.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有规范，无需新增术语或 ADR。
