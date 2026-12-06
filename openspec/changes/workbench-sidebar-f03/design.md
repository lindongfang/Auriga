# Design: 左侧「节点-目录-会话」三级树、单驱动外部会话懒加载与新建/Fork/归档弹窗（F-03）

## Context

- 当前仓库基线已合入 `F-01`（`WorkbenchShell`、三主题 `tokens.css`、受控 `Icon`/`DriverIcon`、LIFO `Escape` 焦点栈）与 `F-02`（`createWorkbenchStore` 状态机、`computeThreadLifecycleStatus`、`matchesSidebarFilter`、`applySidebarFilter`、`externalPreviewThread` 与对齐 `C-01`/`C-02` 契约的 `mock-transport.ts`）。
- Issue `#310`（`F-03`）处于 **Wave 2 四路前端并行开发窗口**，代码必须严格物理隔离在独占目录 `clients/apps/desktop-workbench/src/workbench/sidebar/`、`clients/apps/desktop-workbench/src/workbench/modals/` 与 `clients/apps/desktop-workbench/src/styles/sidebar.css`，不修改 `DesktopWorkbenchApp.tsx` 与 `ExternalSessionsPanel.tsx`（由 `#316` `I-01` 统一收口总装配）。

## Goals / Non-Goals

- **Goals**:
  1. 完整实现高密度左侧三级树（节点 → 目录 → 会话）与顶部筛选头、状态胶囊、目录置顶/消歧/折叠、断连探活及底部设置入口。
  2. 实现防脉冲单驱动外部会话按需懒加载（零启动扫描、单驱动查询防竞态、游标加载更多、`capability_unsupported` 降级、零落库预览与双路径接管）。
  3. 实现防溢出上下文菜单与基于 `@kobalte/core/dialog` + `EscapeStack` 的重命名、新建、Fork、归档/硬删除四类受控弹窗。
  4. 通过独立 `?sidebar-preview=1` 入口实现组件级 Vitest + Playwright `chromium`/`webkit` 双内核（含 `390×600` 窄视口）真实验收。
- **Non-Goals**:
  1. 不在本次变更修改 `crates/*`、`clients/packages/contract-client/*`、`workbench-store.ts`、`WorkbenchShell.tsx`、`DesktopWorkbenchApp.tsx` 或 `ExternalSessionsPanel.tsx`。
  2. 不实现主对话时间线卡片（`F-04`）、弹性输入坞（`F-05`）、右侧面板/源码审阅弹窗（`F-06`）或设置中心/`⌘K` 命令中心内部视图（`F-07`），对应设置跳转仅暴露语义化回调接口（如 `onOpenSettings`、`onOpenEnvironmentSettings`）。

## Decisions

### D1. Wave 2 零冲突目录边界与 `styles -> components -> workbench` 单向分层
- `src/styles/sidebar.css` 仅消费 `tokens.css` 语义 CSS 变量，零硬编码十六进制色值、零 `backdrop-filter: blur()`。
- `src/workbench/sidebar/*` 与 `src/workbench/modals/*` 均属于 `workbench` 层，可消费 `src/components/ui`（`Icon`、`DriverIcon`）、`src/workbench/layout/escape-context.tsx`、`src/workbench/workbench-store.ts` 及 `@auriga/contract-client` 导出类型；严禁被 `styles/` 或 `components/` 反向导入。
- `src/workbench/modals/` 与 `src/workbench/sidebar/` 通过纯数据模型与回调 Props 解耦：`sidebar` 不强绑定具体弹窗实例内部状态，由上层协调器（本次为 `SidebarPreviewApp.tsx`，未来为 `I-01`）按需串联。

### D2. 跨平台路径提取与同节点同名目录消歧算法（`sidebar-model.ts`）
- **跨平台路径拆分**：`splitPathSegments(rawPath)` 统一按 `/` 与 `\` 拆分，过滤空段；提取 Windows 盘符前缀（如 `C:`）或 UNC 根前缀与 POSIX `/` 根，保证 `extractPathBasename("D:\\work\\Auriga")` 与 `extractPathBasename("/Users/dev/Auriga")` 均返回 `"Auriga"`。
- **目录消歧 Scope**：按规范：**同节点内**收集全部可见项目目录列表（若某节点可见多条目录具有相同 `basename` 且路径规范化后不同，视为碰撞）：
  1. 优先尝试取最后 2 段（如 `projects/Auriga` vs `sandbox/Auriga`）；
  2. 若 2 段仍碰撞（如 `/a/sub/Auriga` vs `/b/sub/Auriga`），逐级向前增加父路径段（3 段、4 段……）直到与同一节点内全部其他碰撞目录完全区分；
  3. 仅当全部段仍相同（例如仅盘符或根前缀不同，如 `C:\work\Auriga` vs `D:\work\Auriga`）时展示带盘符/根前缀的紧凑缩短路径（`middleTruncatePath`）。
- **目录置顶与会话排序**：目录按 `pinned` 优先，再保持节点内出现序；目录内会话按生命周期优先级 `approval(0) -> question(0) -> running(1) -> idle(2) -> done(3)` 排序（保持稳定次序），且当 `searchQuery` 非空时自动展开全部命中目录而不受 3 条折叠限制。

### D3. 防脉冲单驱动外部会话按需懒加载与乱序防护（`DirectoryExternalSessions.tsx`）
- **零自动扫描保证**：外部会话浏览器按 `dirKey = "${nodeId}::${workspacePath}"` 懒惰初始化且默认 `open = false`。组件挂载、切换 `sidebarNodeScope`、切换 `sidebarStatusFilter` 或 `WorkbenchSidebar` 重渲染均**绝对不**触发 `onListExternalSessions`。
- **单驱动查询与 `requestToken` 防竞态**：
  - 用户点击某目录下「加载外部历史会话」后打开面板，取该目录现有会话常用驱动或节点已启用驱动列表中的首个驱动（默认回退 `"codex"`），发起**单次** `onListExternalSessions(nodeId, workspacePath, harnessId, null)`；
  - 每次发请求分配单调递增的 `requestToken`（按 `dirKey` 追踪最新 Token）；用户快速在 `Codex -> Antigravity -> Pi` 之间切换胶囊或点击「收起」时递增 Token，旧请求返回后校验 Token 不匹配直接丢弃，防止慢响应覆盖当前选中驱动视图。
  - 若后端/Mock 返回 `capability_unsupported`（或错误消息指示驱动不支持 `session/list`），标记该驱动为 `unsupported` 状态并渲染友好降级说明卡片，不破坏目录其他功能。
  - 已存在于当前节点常规 `sessions` 列表（匹配 `nativeSessionId` 或已被接管映射的记录）从外部未登记列表中过滤隐藏。

- **外部会话状态持久化与乱序防护**：目录外部会话状态字典 `externalBrowsers` 按 `dirKey` 提升由 `WorkbenchSidebar` 持久持有（避免后台 `sessions_summary` 更新重建目录对象时丢失展开态与分页），并通过纯函数 `applyExternalQuerySuccess` / `applyExternalQueryError` 与递增 `requestToken` 严格丢弃过期乱序响应。

### D4. 四类受控模态框、`EscapeStack` 分层与规则分支名算法（`src/workbench/modals/`）
- **受控原语选择**：全部弹窗使用 `@kobalte/core/dialog`（配合实色半透明 `.aw-modal-overlay`），节点范围选择使用 `@kobalte/core/select`，Worktree 开关使用 `@kobalte/core/switch`，`cleanupWorktree` 清理勾选使用 `@kobalte/core/checkbox`，**原生 `<select>` 为 0**。
- **`EscapeStack` 分层协作与弹窗表单隔离**：
  - 每个打开的模态框注册 `tier: "modal"`（`RenameSessionModal` / `NewSessionModal` / `ForkSessionModal` / `ArchiveDeleteSessionModal`）；
  - 模态框内部打开下拉菜单时由 Kobalte 自身弹出层或 `WorkbenchShell` 的 Popper 放行守卫优先关闭下拉而不连带关掉弹窗；
  - 全部弹窗初始化均采用 SolidJS `createEffect(on(..., () => untrack(...)))` 仅追踪打开边沿与目标 ID/模式变化，绝对不追踪 `nodesById` / `sessions` 响应式列表，防止后台 `sessions_summary` 推送静默覆盖或重置用户表单输入；
  - `SessionContextMenu` 注册 `tier: "floating_menu"`；`SidebarHeader` 展开过滤框注册 `tier: "modal_substate"`（优先级高于 `<768px` 左栏抽屉的 `mobile-sidebar` `modal` 层），并在 `onEscape` 检测到存在其他业务 `modal`（`entry.active && entry.tier === "modal" && entry.id !== "workbench-shell:mobile-sidebar"`）时返回 `ESCAPE_PASS_THROUGH`，从而既保证窄视口抽屉内按 `Escape` 优先收起过滤框，又不拦截真实业务弹窗的 `Escape` 关闭。
- **新建会话防越界与离线强拦截**：
  - 仅提供手动输入框 + 常用预设芯片（取自当前节点已知会话目录去重集合及调用方注入的预设芯片），严禁触发任何宿主机文件系统目录枚举；
  - 所选节点 `connected === false`（或 `status !== "connected"`）时禁用提交按钮并展示离线告警与「前往环境设置」回调按钮（点击后关闭当前新建弹窗并触发 `onOpenEnvironmentSettings(nodeId)`）。
- **Fork 双模式与分支名规则**：
  - `resolveForkExecutionMode(source, targetHarnessId)`：
    - 若源对象为外部只读预览（`isExternalPreview === true`），返回 `locked_external_preview`（UI 锁定且不开放分叉提交）；
    - 若 `targetHarnessId === source.harnessId && source.capabilities.supportsFork === true`，返回 `native_fork`（提交调用 `session_fork`）；
    - 否则（异构驱动或 `supportsFork === false`）返回 `fresh_worktree_fallback`（强制 `useWorktree: true` 并引导调用 `session_create` 在独立 Worktree 启动全新空白会话）。
  - `suggestForkBranchName(sourceBranchOrDir, harnessId, existingBranches)`：
    - 清洗前缀 `^(feat|fix|chore|refactor|docs|test|fork|wt|relay)/` 与尾部 `-(codex|agy|pi)-f\d+$` / `-f\d+$`，规整为小写 `[a-z0-9._-]+`（最大 26 字符，空则回退 `work`）；
    - 递增 `seq = 1..99` 生成 `fork/${slug}-${prov}-f${seq}`，跳过同节点同目录已存在分支（大小写不敏感）。
  - `validateForkBranchName(branchName, existingBranches)`：校验非空、无空白/`..`/`~`/`^`/`:`/`\\`/连续斜杠/尾斜杠/`.lock` 等非法 Git 引用字符，并拦截与同节点同目录现有分支重名（大小写不敏感）。
- **归档 / 彻底删除防误删护栏**：
  - `ArchiveDeleteSessionModal` 区分 `mode: "archive" | "delete_hard"`（不可逆警告 + 红色危险确认按钮），且每次打开且切换目标会话/模式时通过 `createEffect` **强制将 `cleanupWorktree` 信号重置为 `false`**，仅当会话存在未清理 Worktree（`isWorktree && !worktreeCleaned`）时显示复选框。

### D5. 独立 `?sidebar-preview=1` 双内核验证入口
- 新增 `SidebarPreviewApp.tsx`：组合 `WorkbenchShell` + `createWorkbenchStore` + `createMockWorkbenchTransport`，初始化两个环境节点（在线 `auriga-preview` 含同名碰撞目录 `~/projects/Auriga`（4 条会话测试超 3 条折叠 + 含 Worktree 会话）与 `~/sandbox/Auriga`；在线远程节点 `remote-linux`；以及可一键切换/预设的断连节点 `remote-offline`），并在主工作区渲染最小化的「当前选中会话 / 外部只读预览接管状态面板」（支持点击「登记并接管」发送 `external_session_prompt(text: null)` 或输入首条消息发送 `external_session_prompt(text: nonEmpty)`，直接验证双路径闭环而无需触碰 `F-04`/`F-05` 目录）。

## Risks / Trade-offs

- **风险 1：`@kobalte/core` `Dialog` 与 `WorkbenchShell` 全局 `EscapeStack` 捕获阶段监听竞争** → `WorkbenchShell` 已在捕获阶段对 `[data-popper-positioner]` 做放行，而 `Dialog` 自身 `DismissableLayer` 会在冒泡/文档阶段监听 `Escape`；在模态组件中为 `Dialog` 传入 `onEscapeKeyDown={(e) => e.preventDefault()}`，将关闭权力统一收口至 `useEscapeStack().push({ tier: "modal", ... })`，确保严格 LIFO 单层剥离。
- **风险 2：`exactOptionalPropertyTypes: true` 下 SolidJS Props 与 Kobalte 类型兼容性** → 所有可选组件 Props 均显式标注 `?: T | undefined`，不解构 `props`（遵守 `solid/no-destructure`），并经 `npm --prefix clients run check:static` 全量严格类型与 ESLint 校验。
- **风险 3：Playwright 双内核并发度问题** → 遵循 `F-01`/`F-02` 经验，本地全量 E2E 使用 `--workers=4` 以避免多核过度争抢引发 5s 轮询抖动。
