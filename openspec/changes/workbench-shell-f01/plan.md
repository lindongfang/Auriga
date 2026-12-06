# Plan

## Execution Model

- 执行：主执行者统筹，按 `WP1 → WP2 → WP3` 完成实现与自测闭环；锁定本地功能分支 `feat/f01-workbench-shell` 干净 Git `commit SHA` 后，交由不继承开发对话的独立 `openspec-tester` 与独立 `openspec-reviewer` 针对同一 `commit SHA` 并行门禁。
- 隔离：工作区即当前功能分支 `feat/f01-workbench-shell`（仅修改 `clients/apps/desktop-workbench/` 与 `clients/tests/` 中属于 F-01 的文件，零 `crates/*` 与零 `@auriga/contract-client` 改动，不破坏性改写 `DesktopWorkbenchApp.tsx`，严禁执行 `git push` 或触碰并行分支历史直到门禁与归档完成）。
- 门禁：仅设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change workbench-shell-f01` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Frontend]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净受测 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（三主题令牌与物理分模块 CSS）位于最底层 `src/styles/`，是 `WP2`（`src/components/ui/`）与 `WP3`（`src/workbench/layout/` 与 `app.tsx`）的共同前置，按 `WP1 → WP2 → WP3` 串行推进并遵守 `styles -> components -> workbench` 单向导入门禁。
- 集成门禁阶段由独立 `openspec-tester` 与 `openspec-reviewer` 针对同一锁定 `commit SHA` 并行只读/隔离执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地 `Obsidian` / `Slate` / `Daylight` 三套语义 Token、兼容 `"dark"`/`"light"` 映射、三平台安全区与物理分模块 CSS（覆盖 `WKBN-019` 样式部分） | none | coder | `clients/apps/desktop-workbench/src/styles/theme.ts`, `clients/apps/desktop-workbench/src/styles/tokens.css`, `clients/apps/desktop-workbench/src/styles/shell.css`, `clients/apps/desktop-workbench/src/styles/sidebar.css`, `clients/apps/desktop-workbench/src/styles/timeline.css`, `clients/apps/desktop-workbench/src/styles/composer.css`, `clients/apps/desktop-workbench/src/styles/inspector.css`, `clients/apps/desktop-workbench/src/styles/settings.css` | 三主题规范令牌、平台快捷键提示辅助、`.aw-*` 壳层样式（零 `backdrop-filter`）与 5 个预留样式边界 | `npm --prefix clients run check:static` |
| WP2 | 实现内联受控单色 SVG 图标库与 `codex`/`agy`/`pi` 驱动图标组件（覆盖 `WKBN-019` 图标部分） | WP1 | coder | `clients/apps/desktop-workbench/src/components/ui/icon-paths.ts`, `clients/apps/desktop-workbench/src/components/ui/Icon.tsx`, `clients/apps/desktop-workbench/src/components/ui/index.ts` | 86 个受控单色 SVG 图标定义、`<Icon />` 与 `<DriverIcon />`（默认 `aria-hidden="true"`、零 CDN、零 `innerHTML`） | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP3 | 实现全局 LIFO `Escape` 焦点栈、可拖拽三栏插槽壳层、`/?shell-preview=1` 验证视图及全套单测与双内核 E2E（覆盖 `WKBN-019`、`WKBN-020`） | WP1, WP2 | coder | `clients/apps/desktop-workbench/src/workbench/layout/`, `clients/apps/desktop-workbench/src/workbench/shell.ts`, `clients/apps/desktop-workbench/src/app.tsx`, `clients/apps/desktop-workbench/tsconfig.json`, `clients/tests/unit/workbench-shell-foundation.test.ts`, `clients/tests/e2e/workbench-shell.spec.ts` | `createEscapeStack`（`ESCAPE_PASS_THROUGH` 防误透传）、`EscapeStackProvider`、`layout-model`、`WorkbenchShell`、`WorkbenchShellPreview`、单测与双内核 E2E | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立底层主题令牌与分模块 CSS 边界 | `npm --prefix clients run check:static` |
| 2 | WP2 | 消费 `WP1` 样式层级提供受控 UI 图标原语 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 3 | WP3 | 组装 `WP1` 样式与 `WP2` 图标完成三栏壳层、焦点栈与双内核验证 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（工作区 `D:\Project\Auriga`） | OpenSpec 全部活动/归档规范、`spec-driven` Schema 与 `verify-suite.mjs` 100% 通过（退出码 `0`） |
| PV2 | `npm run check:web`（工作区 `D:\Project\Auriga`） | 覆盖 `WKBN-019`、`WKBN-020` 与既有全套回归：`check:static`（TS 全量编译 + ESLint SolidJS + 工作区/安全边界 10/10）、Vitest 全部单测、Vite 生产构建与 Playwright `chromium` + `webkit` 双内核全绿（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Security]`：三主题令牌与旧别名兼容、零 `backdrop-filter`、零 `innerHTML` / 原生 `<select>`、单向导入分层、LIFO `Escape` 焦点栈四级优先级及 `ESCAPE_PASS_THROUGH` 防误透传、三栏宽度钳位与 `/?shell-preview=1` 对旧入口零破坏 | `verify-suite.mjs --change workbench-shell-f01` 与 `npm run check:spec` 通过，且达成 R1/R2 收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 `F01-R1-01`–`F01-R1-08` 已修复并由原 R1 reviewer (`4dd17f7c`) 核验标 `closed`；R2 冷启动收敛审 (`d6c81c20`) `0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Security]`：核查 `main..<tested-sha>` 全量 diff、文件写范围防冲突（零 `crates/*`、零 `contract-client`、零改写 `DesktopWorkbenchApp.tsx`）、SolidJS 响应式与事件监听器清理、双内核零溢出与断言防假阳性 | 全部有效高危问题达成两步收敛闭环 | pending | 待锁定受测 `commit SHA` 后由独立 `openspec-reviewer` 检视 |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：通过 Vite Preview 静态服务（`http://127.0.0.1:4173`）在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核分别加载 `/?shell-preview=1`（新壳层独立预览与 `scope=remote_notifier` 分流）、`/?smoke=1`（既有冒烟壳）与 `/`（既有正式工作台）；测试完全运行于浏览器沙箱内存，无本地数据库或外部宿主进程写入，测试结束由 Playwright 自动回收页面与 Vite Preview 服务进程。

## Risks

- 旧 `DesktopWorkbenchApp.tsx` 与新 `WorkbenchShell` 共享 `tokens.css`，若更改已有语义变量色值可能影响既有视觉或截图断言 → 在 `tokens.css` 完整保留既有兼容语义变量与选择器，仅在 `:root` / `obsidian` / `slate` / `daylight` 下统一对齐。
- 在 SolidJS 中向 `<WorkbenchShell modals={...}>` 传递 JSX 属性时，若使用 `() => setOpen(false)` 简写作为 `onEscape` 会返回 `false` → 采用显式 `ESCAPE_PASS_THROUGH` 哨兵代替布尔 `false` 作为透传信号，并在单测与双内核 E2E 中回归验证。
- 当前物理环境为 Windows，Linux（`WebKitGTK`）与 macOS（`WKWebView`）真机外观由 GitHub Actions CI 与 Playwright `webkit` 内核辅助覆盖，未在本地物理执行的跨平台真机项在交付报告中如实记为 `not-run`。

## Handoff

- 分支：`feat/f01-workbench-shell`（基于 `main` `0965591c`，绝不触碰并发分支 `feat/contract-workbench-c01`）。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `openspec-tester` 与 `openspec-reviewer` 并行验收与检视；原始日志写入被忽略的 `testing/runs/workbench-shell-f01/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F01-R1-01 | R1 pre-code reviewer | major | working-tree | `WKBN-019` 将未在 `check:static` 落地的 CSS 零模糊、零外部图标 CDN 与 7 CSS 分文件拆分误归因于 `check:static` | working-tree (pre-code) | closed | 已补充真实文件扫描断言至 `workbench-shell-foundation.test.ts` 并修正 `tests.md` 步骤归因，R1 reviewer 复核关闭 |
| F01-R1-02 | R1 pre-code reviewer | major | working-tree | `WKBN-020` 缺少 `RawInspectorDrawer` + 上层浮层叠加防抢跑与事件传播阻断 Spy 断言，且单测含死变量空断言 | working-tree (pre-code) | closed | 已移除死变量并补齐传播阻断 Spy 与叠加态双内核 E2E，同步更新 `tests.md`，R1 reviewer 复核关闭 |
| F01-R1-03 | R1 pre-code reviewer | major | working-tree | `WKBN-019` 缺失三平台（含 Linux）`--safe-*` 计算样式及 `<Icon label>` 无障碍属性真实 DOM 验证 | working-tree (pre-code) | closed | 已在 `WorkbenchShellPreview`、`workbench-shell.spec.ts` 与 `tests.md` 补齐三平台计算样式与 `label` 无障碍验证，R1 reviewer 复核关闭 |
| F01-R1-04 | R1 pre-code reviewer | major | working-tree | 捕获阶段 `Escape` 拦截与未入栈 `@kobalte/core` 弹出控件存在截胡冲突风险，未在 `design.md` 闭环契约 | working-tree (pre-code) | closed | 已在 `design.md` Decision #4 明确协同放行防线并在 `WorkbenchShell`、`tests.md` 与 E2E 落地实测，R1 reviewer 复核关闭 |
| F01-R1-05 | R1 pre-code reviewer | minor | working-tree | `RemoteNotifier` 受限分流下建议对 `rawInspector` 同步施加 `!isRestricted()` 纵深门控 | working-tree (pre-code) | closed | 已在 `design.md` 与 `WorkbenchShell` 同步施加 `!isRestricted()` 门控，R1 reviewer 复核关闭 |
| F01-R1-06 | R1 pre-code reviewer | minor | working-tree | `WKBN-020` 建议补充 `CloseGuard` 按钮取消/确认回调与 `busy: true` 不可 Escape 关闭验证 | working-tree (pre-code) | closed | 已在 `WorkbenchShellPreview`、`workbench-shell.spec.ts` 与 `tests.md` 补齐，R1 reviewer 复核关闭 |
| F01-R1-07 | R1 pre-code reviewer | minor | working-tree | `<768px` 窄视口下顶栏右栏开关不可用但仍显示 | working-tree (pre-code) | closed | 已在 `WorkbenchShell`（`!isNarrow()`）与 `design.md` 中隐藏窄视口右栏开关，R1 reviewer 复核关闭 |
| F01-R1-08 | R1 pre-code reviewer | minor | working-tree | `design.md` 引用 `tsconfig.json` 路径笔误 | working-tree (pre-code) | closed | 已修正为 `clients/apps/desktop-workbench/tsconfig.json`，R1 reviewer 复核关闭 |
| F01-IG-R1-01 | R1 integration reviewer | major | dc1507adc5a6d4934f4bca70949dd3e74ae3df29 | `WorkbenchShell` 对 `rightPanel`/`modals`/`topBanner`/`restrictedView` 存在 JSX getter 二次求值与收起/受限态 `rightPanel` 幽灵实例化 | working-tree (post-dc1507ad) | open | 已引入 `WorkbenchShellBody` + `SingleRenderSlot`（`children()` 单次求值）+ `"rightPanel" in props` 惰性探测，并新增实例化/挂载次数双内核断言，待 R1 reviewer 核验关闭 |
| F01-IG-R1-02 | R1 integration reviewer | major | dc1507adc5a6d4934f4bca70949dd3e74ae3df29 | `WorkbenchShell` 捕获阶段 Kobalte 放行判定读取 `stack.snapshot()[0]` 未过滤 `active` 状态 | working-tree (post-dc1507ad) | open | 已改为 `stack.snapshot().find((item) => item.active)?.tier` 并补充停用态 `floating_menu` + Kobalte 下拉双内核断言，待 R1 reviewer 核验关闭 |
| F01-IG-R1-03 | R1 integration reviewer | minor | dc1507adc5a6d4934f4bca70949dd3e74ae3df29 | `Icon.tsx` `<For>` 内传递静态 `strokeWidth()` 值导致动态更新 `props.strokeWidth` 时子图元不跟随响应 | working-tree (post-dc1507ad) | open | 已改为子图元继承 `<svg stroke-width={strokeWidth()}>` 并补充动态线宽断言，待 R1 reviewer 核验关闭 |
| F01-IG-R1-04 | R1 integration reviewer | minor | dc1507adc5a6d4934f4bca70949dd3e74ae3df29 | `narrow` 视口 `Cmd+J/I` 与阻断性外围守护弹窗期间未拦截全局快捷键 | working-tree (post-dc1507ad) | open | 已在 `WorkbenchShell` 补充 `!isNarrow()` 与 `isBlockingGuardOpen` 拦截并新增回归断言，待 R1 reviewer 核验关闭 |

## Verification Results

- 受测版本：`pending`
- 执行者与环境：待独立 `openspec-tester`（Windows 本地环境）执行
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-019 | 独立 `tester` | `pending` | not-run | 待受测版本锁定后执行 |
| WKBN-020 | 独立 `tester` | `pending` | not-run | 待受测版本锁定后执行 |

- 未执行项与已知限制：待填写
- 问题关闭依据：none
