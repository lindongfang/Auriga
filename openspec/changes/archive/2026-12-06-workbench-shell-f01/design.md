# Design: 三主题设计令牌、平台中立三栏可拖拽壳层与 LIFO Escape 焦点栈（F-01）

## Context

动机与工程约束见 [proposal.md](proposal.md)。当前仓库中 `clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx` 仍运行旧版 M3–M5 工作台界面，并有对应全量 Playwright E2E 回归（`desktop-workbench.spec.ts`）。为确保后续 `F-03..F-07` 五条并行分支与本底座分支互不碰撞，本设计遵循“底座先建、插槽解耦、旧入口延后至 `I-01`（`#316`）统一切换”的原则。

## Goals / Non-Goals

**Goals:**
- 以封板原型 `docs/prototypes/auriga_agent.html` 为视觉与交互基准，建立三套语义 Token（`Obsidian` / `Slate` / `Daylight`）并无缝向后兼容旧版 `"dark"` / `"light"`。
- 物理拆分 CSS 文件（`tokens.css` / `shell.css` 及 5 个预留模块 CSS），避免后续并行分支在同一样式文件尾端频繁冲突。
- 建成零外部 CDN、零 `innerHTML` 的全套受控单色 SVG 图标库与驱动专属标识。
- 建成可拖拽三栏插槽壳层 `WorkbenchShell`、断点响应式状态模型与全局 LIFO 四级 `Escape` 焦点栈，并提供独立 `/?shell-preview=1` 双内核可测入口。

**Non-Goals:**
- 不修改 Rust 后端（`crates/*`）或纯协议包（`@auriga/contract-client`）。
- 不重构或破坏性覆写旧 `DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx` 及 `RawInspectorDrawer.tsx`。
- 不实现具体侧栏会话树（`F-03`）、时间线卡片（`F-04`）、弹性输入坞（`F-05`）、右侧代码/Diff 检视器（`F-06`）或设置中心/`⌘K` 命令面板（`F-07`）的业务逻辑。

## Decisions

### 1. 三主题 CSS 变量与旧版兼容策略
- **主题映射与归一化**：在 `src/styles/theme.ts` 中扩展 `ThemeScheme = CanonicalThemeScheme | LegacyThemeScheme`，默认 `DEFAULT_THEME_SCHEME = "obsidian"`；`normalizeThemeScheme()` 将 `"dark"` 映射为 `"obsidian"`、`"light"` 映射为 `"daylight"`，未知值安全回退至 `"obsidian"`。
- **CSS 选择器与旧变量保留**：在 `src/styles/tokens.css` 中分别为 `:root, :root[data-theme="obsidian"], :root[data-theme="dark"]`、`:root[data-theme="slate"]` 与 `:root[data-theme="daylight"], :root[data-theme="light"]` 定义完整三套令牌（含 `--bg-chrome` / `--bg-sidebar` / `--bg-canvas` / `--bg-surface` / `--bg-elevated` / `--bg-composer`、`--accent`、`--cyan`/`--amber`/`--emerald`/`--rose`、`--diff-*`、`--tok-*`、`--modal-mask` 与 `--shadow-*`），同时保留并映射旧组件消费的 `--accent-primary`、`--status-ok/warn/danger` 与旧 `.desktop-*`/`.wb-*`/`.tl-*`/`.ops-*`/`.storage-*` 类名，使现有 `/?smoke=1` 与 `/` 回归零破坏。
- **WebKitGTK 性能红线**：所有模态遮罩与窄视口抽屉遮罩均只使用实色半透明 `var(--modal-mask)`，禁止声明 `backdrop-filter: blur()`。

### 2. 物理分模块 CSS 与 `styles -> components -> workbench` 单向分层
- `src/styles/shell.css` 仅定义 `.aw-*` 前缀壳层、顶栏（`data-tauri-drag-region` + `-webkit-app-region: drag` / 交互控件 `no-drag`）、分隔条（`.aw-sash`）、图标与窄视口抽屉规则；同步建立预留文件 `sidebar.css`、`timeline.css`、`composer.css`、`inspector.css`、`settings.css` 并于 `src/app.tsx` 依次导入。`src/components/ui/`（Layer 2）仅引用 `src/styles/` 或同目录纯数据，严禁反向导入 `src/workbench/`（Layer 3）；`clients/apps/desktop-workbench/tsconfig.json` 仅收录纯无 JSX 的 `.ts` 模块以保持 `@auriga/desktop-workbench` Node 入口编译兼容。

### 3. 受控单色矢量图标库（`src/components/ui/`）
- 在 `icon-paths.ts` 中以判别联合类型 `SvgPrimitive` 静态定义 86 个常用线性单色 SVG 图标（`24×24`）及 `auriga-brand`、`driver-codex`、`driver-agy`、`driver-pi`（`16×16`）；
- `Icon.tsx` 使用 SolidJS `<For>` + `<Switch>/<Match>` 受控渲染 SVG 子节点，默认设置 `aria-hidden="true"`（仅传入 `label` 时切换为 `role="img"` + `aria-label`），杜绝任何 `innerHTML` 与外部 CDN 依赖；组件代码严格遵守 `solid/no-destructure`、`solid/prefer-for` 与 `exactOptionalPropertyTypes`。

### 4. 全局 LIFO `Escape` 焦点栈与防误透传、防冒泡抢跑机制
- **纯逻辑优先级栈（`escape-stack.ts`）**：定义 4 个优先级递增层级 `floating_menu (1) < modal_substate (2) < modal (3) < inline_edit (4)`，同层级按注册递增序号 `order` 倒序（LIFO）剥离；栈内无活跃项且焦点位于 `INPUT` / `TEXTAREA` / `isContentEditable` 时仅调用 `blur()`，绝不取消后台运行会话回合；组词态（`event.isComposing === true`）直接忽略。
- **`ESCAPE_PASS_THROUGH` 哨兵防御**：由于 SolidJS 信号 `setter(false)` 会返回 `false`，若用 `outcome === false` 判定透传极易因 `onEscape: () => setOpen(false)` 简写造成一次 `Escape` 穿透关闭全部层。设计上改用显式符号常量 `ESCAPE_PASS_THROUGH` 作为唯一透传标识，其余任意返回值（含 `false` / `undefined`）均视为已消费该按键并停止继续剥离。
- **捕获阶段拦截防抢跑与 Kobalte 浮动层协同防线**：
  - `WorkbenchShell` 在 `window` 捕获阶段（`{ capture: true }`）监听 `Escape` 并通过 `escapeStack.handleKeyDown(ev)` 调用 `preventDefault()` + `stopPropagation()` + `stopImmediatePropagation()`，保证外围冒泡监听器（如旧 `RawInspectorDrawer` 内部 `window` `keydown`）不会在上层浮层存在时抢先关闭抽屉。
  - **与 `@kobalte/core` 浮动控件的协同边界**：工作台所有基于 `@kobalte/core` 的自定义弹出层推荐接入 `useEscapeHandler` 注册为 `floating_menu` / `modal_substate`；同时为防未入栈的通用 `@kobalte/core` 下拉/菜单（如 `PlatformSelect` / `SelectField`）展开时被捕获阶段截胡，捕获监听在拦截前检查页面是否存在活跃的 Kobalte 展开弹出层（`[data-popper-positioner], [role="listbox"][data-expanded], [role="menu"][data-expanded]`）且栈顶并非 `floating_menu`——命中时主动放行该次 `Escape` 交由 Kobalte `DismissableLayer` 优先关闭下拉框，绝不误关底层抽屉或模态框。
- **`EscapeStackProvider` & `useEscapeHandler`（`escape-context.tsx`）**：为子组件（含经插槽挂载的模态/浮层）提供声明式注册与 `onCleanup` 自动出栈能力。

### 5. 可拖拽三栏壳层、断点响应式模型与外围守护挂接（`src/workbench/layout/`）
- `layout-model.ts` 集中维护纯数值钳位与断点迁移规则：`clampLeftSidebarWidth`（`240..=360`，默认 `276`）、`clampRightPanelWidth`（`240..=640`，默认 `288`）、`computeDragWidth`、`classifyViewportMode`（`<768` `"narrow"`、`<1140` `"compact"`、`>=1140` `"wide"`）与 `reconcilePaneVisibilityOnResize`。
- `WorkbenchShell.tsx` 暴露 `topBanner`、`sidebar`、`main`、`rightPanel`、`modals`、`restrictedView` 插槽及 `startupModeDialog` / `closeGuard` / `rawInspector` 标准守护挂接属性：
  - 在 `grantedScope === "remote_notifier"`（`isRestricted()`）时物理跳过三栏工作区并渲染受限视图，同时对 `rawInspector` 施加 `!isRestricted()` 纵深门控（既不注册其 `Escape` 栈项也不挂载 `<RawInspectorDrawer>`，防止误传泄露会话时间线载荷）；
  - 在 `<768px`（`narrow`）模式下隐藏顶栏右栏切换按钮（因右栏在该视口下不挂载），并在 `narrow` 及阻断性外围守护弹窗（`startupModeDialog` / `closeGuard`）打开期间拦截全局 `Cmd/Ctrl + K / B / J / I` 快捷键；
  - 所有滚动插槽与布局层严格声明 `min-width: 0; min-height: 0` 防止 Blink / WebKit 溢出；所有分隔条拖拽监听与全局快捷键监听均在 `onCleanup` 确定性释放。
- 新增 `WorkbenchShellPreview.tsx` 挂载于 `/?shell-preview=1`，供 F-01 独立验证三主题、三平台安全区、拖拽/复位、断点抽屉、LIFO 栈、外围守护及 `RemoteNotifier` 分流。

## Risks / Trade-offs

- **旧入口与新壳层样式共存带来的 CSS 体积微增** → 通过独立 `.aw-*` 命名前缀与分文件隔离，互不污染样式选择器，待 `#316` `I-01` 完成切换后再清理旧类名。
- **高并发下 Playwright `chromium` / `webkit` 定时器抖动** → 对拖拽、焦点与动画断言不依赖固定 `waitForTimeout`，全部使用 Playwright 条件等待（`toBeVisible` / `toHaveCount` / `toBeFocused`）与同步状态读取。
- **SolidJS `props` 插槽二次求值与幽灵实例化风险** → 将主渲染体拆入 `<EscapeStackProvider>` 内部的 `<WorkbenchShellBody>`，对 `topBanner` / `restrictedView` / `modals` 使用 `SingleRenderSlot`（内部 `children(() => props.content)` 单次求值），对 `hasRightPaneSlot` 改用 `"rightPanel" in props` 与 `hasRightPanel` 属性存在性检测，确保 `props.rightPanel` 仅在展开且非受限/非窄视口分支内单次实例化与挂载；捕获阶段 Kobalte 放行判定过滤 `item.active`（`snapshot().find((item) => item.active)?.tier`），防止停用态 `floating_menu` 阻塞下拉收起。
