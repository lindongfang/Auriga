# Tests

## 共用执行条件与真实边界

- **纯逻辑模型、静态扫描与隔离物理边界**：
  - `@auriga/desktop-workbench` 新增纯 `.ts` 模型（`src/workbench/sidebar/sidebar-model.ts`、`src/workbench/modals/session-modals-model.ts`）与样式/源码边界扫描断言在 Vitest `environment: "node"` 下通过 `npm --prefix clients run test:unit`（`clients/tests/unit/workbench-sidebar-modals.test.ts`）执行；
  - 全部 `.ts` / `.tsx` 类型严格校验（`tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`tsc --noEmit -p apps/desktop-workbench/tsconfig.app.json`、`exactOptionalPropertyTypes: true`）、ESLint SolidJS 规则（`eslint .` 启用 `eslint-plugin-solid`，含 `solid/no-destructure`、`solid/no-innerhtml`）、两包隔离与安全红线（`tests/workspace-boundaries.test.mjs`、`tests/security-boundaries.test.mjs`：零原生 `<select>`、零 `innerHTML`、遵守 `styles -> components -> workbench` 单向导入）通过 `npm --prefix clients run check:static` 执行；
  - Wave 2 并行物理隔离边界须通过 `git status` / `git diff` 确认：除 `clients/apps/desktop-workbench/src/styles/sidebar.css`、`src/workbench/sidebar/*`、`src/workbench/modals/*`、`src/app.tsx` 最小 `?sidebar-preview=1` 分支及 `clients/tests/` 测试文件外，严禁修改 `crates/*`、`clients/packages/contract-client/*`、`workbench-store.ts`、`WorkbenchShell.tsx`、`mock-transport.ts`、`DesktopWorkbenchApp.tsx`、`ExternalSessionsPanel.tsx` 与 `DesktopSmokeApp.tsx`。
- **双内核 UI 验收与全回归边界**：
  - 左侧三级树、单驱动外部会话懒加载/预览/接管、上下文菜单及四类 `@kobalte/core/dialog` 模态框完整 DOM 交互与双视口布局回归，在本地 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下通过独立隔离入口 `/?sidebar-preview=1`（`SidebarPreviewApp.tsx` + `createWorkbenchStore` + `createMockWorkbenchTransport`，测试脚本 `clients/tests/e2e/workbench-sidebar.spec.ts`）执行，本地并发建议使用 `--workers=4` 以避免轮询抖动；
  - 既有回归门禁通过 `npm run check:web` 同步复跑 `/?smoke=1`（`desktop-smoke.spec.ts`）、`/?shell-preview=1`（`workbench-shell.spec.ts`）与 `/`（`desktop-workbench.spec.ts`）全套用例，确认零退化且无测试污染；
  - 本变更不直接修改后端 Rust 控制面与 `DesktopWorkbenchApp.tsx` 主装配视图，真实多进程 Harness（Codex / Antigravity / Pi）与宿主机本地 SQLite 联动不在本变更范围；Linux（`WebKitGTK`）与 macOS（`WKWebView`）真机物理外观在缺乏对应物理设备时于 `plan.md` 如实记为 `not-run`（交由 GitHub Actions 三平台矩阵执行），严禁降级为 `LX` 或凭推断代签。
- **运行日志边界**：详细测试输出、Vitest / Playwright 运行日志与失败截图统一保存于被 `.gitignore` 忽略的 `testing/runs/workbench-sidebar-f03/` 目录（本文档及后续 `plan.md` 仅以行内反引号文本提及，严禁写入 Markdown 超链接或执行结果）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/desktop-workbench/spec.md | 左侧「节点-目录-会话」三级可折叠导航树、筛选与断连重连 | 三级导航树折叠、跨平台同名目录消歧、状态筛选、超 3 条折叠、断连探针与底部设置入口 | WKBN-025 |
| specs/desktop-workbench/spec.md | 防脉冲单驱动外部原生会话按需懒加载与零落库双路径接管 | 零自动扫描、单驱动懒加载与不支持降级、零落库预览与双路径接管 | WKBN-026 |
| specs/desktop-workbench/spec.md | 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除） | 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出 | WKBN-027 |

跨能力及既有桌面工作台与壳层回归关联：

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/desktop-workbench/spec.md | 多栏桌面工作台会话管理、共享队列输入与高频零失焦 | 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失 | WKBN-027 |
| openspec/specs/desktop-workbench/spec.md | 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒 | 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化 | WKBN-027 |
| openspec/specs/desktop-workbench/spec.md | 平台中立可拖拽三栏插槽壳层、窄视口抽屉自适应与全局 LIFO Escape 焦点栈 | 三栏拖拽钳位与双击复位、断点收起抽屉零溢出、LIFO 逐层剥离与外围守护挂接 | WKBN-027 |

## Cases

### WKBN-025 左侧「节点-目录-会话」三级导航树、跨平台同名目录消歧、状态筛选、断连探针与静态边界校验

- 用例级别：L1/L2/L3/L5（Windows 本地静态扫描 + Node 单测 + Playwright 双内核）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **静态分层、样式隔离与 Wave 2 边界校验**（`npm --prefix clients run check:static` 及 `workbench-sidebar-modals.test.ts` 源码扫描）：验证 `tsc` 严格编译（含 `exactOptionalPropertyTypes: true`）、`eslint-plugin-solid`、两包边界、`security-boundaries.test.mjs`（零 `innerHTML`、零原生 `<select>`、`styles -> components -> workbench` 单向导入）；扫描 `src/styles/sidebar.css` 确认去除注释后零硬编码 `#hex` 色值且零 `backdrop-filter`，扫描 `src/workbench/sidebar/*` 与 `src/workbench/modals/*` 确认零 `<select>` 与零 `innerHTML`；② **跨平台路径提取、同名消歧与树分组/排序/折叠单测**（`npm --prefix clients run test:unit`）：在 `workbench-sidebar-modals.test.ts` 中输入含 Windows 盘符路径（`D:\work\Auriga`）、UNC 路径（`\\wsl$\Ubuntu\work\Auriga`）及 POSIX 路径（`/Users/dev/Auriga`、`~/projects/Auriga`）的同节点同名目录，测试 2 段消歧（`projects/Auriga` vs `sandbox/Auriga`）、深层多级消歧（`/a/sub/Auriga` vs `/b/sub/Auriga`）及仅盘符/根前缀不同（`C:\work\Auriga` vs `D:\work\Auriga`）的紧凑路径回退；校验目录 `pinned` 置顶排序、同目录会话按 `approval -> question -> running -> idle -> done` 排序、五胶囊状态筛选与计数（`all`/`blocked`/`running`/`done`/`archived`）、单目录超 3 条默认折叠与搜索非空时自动展开全部命中目录；③ **Playwright 双内核三级导航树交互**（`npm --prefix clients run test:e2e -- tests/e2e/workbench-sidebar.spec.ts`）：在 `chromium`（Blink）与 `webkit`（WebKit）访问 `/?sidebar-preview=1`：通过 `@kobalte/core/select` 切换环境节点范围并核对原生 `<select>` 计数为 `0`；点击展开本地过滤框输入关键字筛选后按 `Escape` 收起；点击「一键折叠/展开全部目录」与节点折叠开关；验证同节点同名目录展示已消歧父路径段，测试目录置顶/取消置顶与目录内「按目录新建」入口；在超过 3 条会话的目录验证默认仅显示 3 条，点击展开历史与再次收起；切换五胶囊状态筛选核对计数与会话列表联动；核查所有会话行仅含状态圆点、标题、分支与单色驱动图标且不含 `+N / -M` 代码增删行数噪音；点击断连节点的重连探针按钮及底部统一设置入口按钮并校验对应回调触发与节点/启用驱动摘要显示。
- 预期结果：① `check:static` 与源码扫描全绿，零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter`、零硬编码 `#hex` 色值，严格遵守单向分层与 Wave 2 文件隔离边界；② Windows 盘符/UNC 与 POSIX 路径提取及逐级父路径段消歧在所有碰撞层级下 100% 区分，目录置顶、状态排序、计数与超 3 条折叠/搜索展开纯逻辑单测全部通过；③ `chromium` 与 `webkit` 双内核下三级树筛选、折叠、置顶、断连探针回调、底部设置入口及无代码行数噪音呈现均符合预期，全局原生 `<select>` 计数为 `0` 且零 `console.error` / `pageerror`。

### WKBN-026 防脉冲单驱动外部原生会话按需懒加载、乱序竞态防护、不支持降级与零落库双路径接管

- 用例级别：L2/L5（Windows 本地 Node 单测 + Playwright 双内核）
- 操作步骤：在 `clients/` 下通过 Vitest Node 单测（`npm --prefix clients run test:unit`）及 Playwright `chromium` + `webkit` 双内核（`npm --prefix clients run test:e2e -- tests/e2e/workbench-sidebar.spec.ts` 访问 `/?sidebar-preview=1`）执行：① **零自动扫描防脉冲基线**：记录 `window.__aurigaMockHost.getCommandCalls()`，打开 `/?sidebar-preview=1` 首屏加载后立即切换 `@kobalte/core/select` 节点范围与五胶囊状态筛选（`全部` → `待介入` → `全部`），核对目录内外部会话面板保持收起且 `external_sessions_list` 调用次数；② **单驱动按需懒加载与游标「加载更多」**：在指定目录下显式点击「加载外部历史会话」，校验仅针对当前选中单个驱动（如 `codex`）发出 1 次 `external_sessions_list`（`cursor: null`）；随后点击「加载更多」携带 `nextCursor` 追加第 2 页；③ **快切驱动乱序防护与 `capability_unsupported` 降级**：在纯逻辑单测与双内核交互中连续切换 `Codex` → `Antigravity` → `Pi` 胶囊（使前序慢请求晚于最新请求返回），验证递增 `requestToken` 丢弃过期响应不覆盖当前驱动视图，且每次请求仅含单一 `harnessId`；切至返回 `capability_unsupported` 的 `Pi` 驱动验证界面呈现明确可读降级提示且目录其他功能不受影响；④ **零落库只读预览（含截断与防 XSS）**：切回 `Codex` 分别点击第 1 条与第 2 条外部原生会话条目触发 `external_session_preview`（第 1 条包含超长早期截断 `truncated: true` 与含脚本字符串正文），核查独立只读预览槽位 `externalPreviewThread` 渲染、截断提醒文本、安全纯文本呈现（零脚本执行）及常规 `sessions` 列表条目数量；⑤ **双路径接管闭环**：对第 1 条外部预览会话点击「登记并接管」，核查发出 `external_session_prompt`（`text: null`）且新登记会话进入常规会话列表并清空 `externalPreviewThread`；打开第 2 条外部预览会话输入非空首条消息并点击「直接发消息接管」，核查发出 `external_session_prompt`（携带非空 `text`）并将新会话切入常规会话列表；同时验证单测中已登记会话从外部未登记列表中去重过滤。
- 预期结果：① 首屏加载、刷新及切换节点/状态筛选期间 `external_sessions_list` 调用次数严格为 `0`；② 显式点击后严格按单驱动发出单次分页请求并支持游标「加载更多」追加；③ 快速切驱动时过期慢响应被安全丢弃，`Pi` 返回 `capability_unsupported` 时呈现友好可读降级提示；④ 点击预览仅写入独立只读预览槽位、展示截断提示且零执行脚本，未接管前常规本地会话列表零新增（零落库）；⑤ 「登记并接管（`text: null`）」与「直接发消息接管（非空 `text`）」两条路径均精确调用 `external_session_prompt` 并无缝切入常规会话列表，双内核全程零 `console.error` / `pageerror`。

### WKBN-027 会话上下文菜单、四类 `@kobalte/core/dialog` 受控弹窗生命周期、双视口双内核零溢出与全量回归

- 用例级别：L2/L3/L5（Windows 本地静态扫描 + Node 单测 + Playwright 双内核及全回归）
- 操作步骤：在仓库根目录与 `clients/` 下依次执行：① **弹窗纯模型单测**（`npm --prefix clients run test:unit`）：在 `workbench-sidebar-modals.test.ts` 中验证 `session-modals-model.ts`：常用工作区预设收集去重（仅源自已知会话目录及注入预设）；`resolveForkExecutionMode` 对外部只读预览返回 `locked_external_preview`、对同驱动且 `supportsFork: true` 返回 `native_fork`、对异构驱动或 `supportsFork: false` 返回 `fresh_worktree_fallback`；`suggestForkBranchName` 生成 `fork/<原分支语义>-<harness>-f<序号>` 并跳过同节点同目录已有分支；`validateForkBranchName` 拦截空串、空白、`..`、`~`、`^`、`:`、`\`、连续/尾斜杠、`.lock` 及大小写不敏感重名分支；跨平台隔离 Worktree 路径预览格式；② **上下文菜单、LIFO `EscapeStack` 与四类 `@kobalte/core/dialog` 弹窗实测**（Playwright `chromium` 与 `webkit` 访问 `/?sidebar-preview=1`）：分别通过右键与三点按钮打开上下文菜单（验证视口防溢出定位与 `Escape` 单层收起）；① 打开**重命名弹窗**提交新标题验证 `session_rename`，再输入空白提交恢复默认名；② 打开**新建会话弹窗**验证常用预设芯片填充、手动路径输入、`@kobalte/core/switch` Worktree 开关，切换至离线节点（`connected: false`）验证提交按钮禁用、离线提示与点击「前往环境设置」关闭弹窗并触发 `onOpenEnvironmentSettings` 回调，切回在线节点提交验证 `session_create`；③ 先在外部只读预览态验证 Fork 入口锁定不可提交分叉，再对支持原生分叉的 `Codex` 会话打开 **Fork 弹窗**：输入重名/非法分支名确认阻断提交，保持同驱动与合法建议名提交验证 `session_fork`；重新打开 Fork 弹窗切换目标驱动为异构 `Antigravity` 验证降级为独立 Worktree 启动全新空白会话模式并调用 `session_create`（`useWorktree: true`）；④ 对含受管未清理 Worktree（`isWorktree && !worktreeCleaned`）的会话先后打开**归档弹窗**与**彻底删除确认弹窗**，验证每次打开且切换目标时 `cleanupWorktree` `@kobalte/core/checkbox` 默认均为不勾选 `false`；先不勾选确认归档验证 `session_archive({ cleanupWorktree: false })`，切至「已归档」筛选测试取消归档；再打开彻底删除弹窗确认初始未勾选后显式勾选并点击危险确认按钮，验证发出 `session_delete_hard({ cleanupWorktree: true })` 与列表移除；③ **双视口（`1280×800` 与 `390×600`）防溢出与 `EscapeStack` 下拉放行**：在 `390×600` 窄视口展开左栏抽屉并分别在上下文菜单、四类弹窗打开态（含弹窗内展开 `@kobalte/core/select` 下拉按 `Escape` 验证仅关闭下拉不误关弹窗）及注入超长不可换行分支/路径名后，测量 `document.documentElement` 与 `[data-testid="workbench-shell"]` 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`，检查所有模态/抽屉遮罩 `backdropFilter === "none"`、原生 `<select>` 计数为 `0`、零 `innerHTML`；④ **全量工程检查与既有回归零退化**：执行 `npm run check:spec && npm run check:web`（包含 `check:static`、`test:unit`、`vite build` 与 Playwright `chromium` + `webkit` 全套 `desktop-smoke.spec.ts` `/?smoke=1`、`workbench-shell.spec.ts` `/?shell-preview=1`、`desktop-workbench.spec.ts` `/` 及 `workbench-sidebar.spec.ts` `/?sidebar-preview=1`），并检查 `git diff` 确认未修改任何受保护边界文件。
- 预期结果：① `session-modals-model.ts` 纯逻辑单测 100% 通过，工作区预设、三态 Fork 模式判定、分支命名/非法与重名校验及跨平台隔离路径预览全部准确；② 上下文菜单防溢出与四类 `@kobalte/core/dialog` 受控弹窗均按精确契约参数发出指令，离线节点新建强拦截并可跳转环境设置，外部只读预览锁定 Fork，异构或不支持原生分叉准确降级为独立 Worktree 新建，`cleanupWorktree` 每次打开强制默认不勾选 `false`（未勾选传 `false`，显式勾选传 `true`）；③ `1280×800` 与 `390×600` 双视口双内核下弹窗下拉 `Escape` 逐层剥离准确、`backdropFilter === "none"`、根文档与 `[data-testid="workbench-shell"]` 零水平/垂直溢出、零原生 `<select>`、零 `innerHTML`、零 `console.error` / `pageerror`；④ `npm run check:spec`、`npm run check:web` 及既有 `/?smoke=1`、`/?shell-preview=1`、`/` 全套回归保持全绿零退化，且 Wave 2 物理零修改边界完全成立。
