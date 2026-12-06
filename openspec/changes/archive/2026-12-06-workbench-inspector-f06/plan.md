# Plan

## Execution Model

- 执行：主协调者统筹；由不继承编码对话的独立 `tester` 起草 `tests.md`；过编码前门禁后，按 `WP1 → WP2 → WP3 → WP4` 串行推进并完成本地单测、静态检查与双内核预览回归；锁定本地功能分支 `feat/f06-workbench-inspector` 干净 Git `commit SHA` 后，交由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行验收与检视。
- 隔离：全部修改与检查均在工作树 `C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue313_auriga`（分支 `feat/f06-workbench-inspector`）内完成；严禁修改 `crates/*`、`clients/packages/contract-client`、`DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`ConversationPreview.tsx`、`mock-transport.ts`、`workbench-store.ts` 及除 `inspector.css` 外的既有样式文件；未获用户明确要求严禁 `git push`。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change workbench-inspector-f06` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净受测 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`src/styles/inspector.css` 与 `src/components/code/*` 纯受控代码/Diff 引擎及原语）是 `WP2`（`src/workbench/inspector/inspector-model.ts` 与 `InspectorPanel.tsx`）和 `WP3`（`CodeReviewModal.tsx` 与 `SubagentWorkbenchModal.tsx`）的前置基础；`WP4`（`InspectorPreview.tsx`、`app.tsx` 预览分支与 Playwright 双内核 E2E）依赖 `WP1`–`WP3` 收口，故开发阶段按 `WP1 → WP2 → WP3 → WP4` 串行推进，避免并行编辑冲突与重复构建。
- 集成交付门禁阶段由独立 `tester` 与独立 `reviewer` 针对同一锁定 `commit SHA` 并行验收与只读检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 构建 Rank 1 独占样式 `inspector.css` 与 Rank 2 纯受控代码/Diff 引擎及渲染原语（覆盖 `WKBN-025` Diff 引擎、零 `innerHTML` 片段合成与静态分层部分） | none | coder | `clients/apps/desktop-workbench/src/styles/inspector.css`, `clients/apps/desktop-workbench/src/components/code/diff-engine.ts`, `clients/apps/desktop-workbench/src/components/code/highlight-segments.ts`, `clients/apps/desktop-workbench/src/components/code/SourceCodeView.tsx`, `clients/apps/desktop-workbench/src/components/code/SplitDiffView.tsx`, `clients/apps/desktop-workbench/src/components/code/CodeSelectionBar.tsx`, `clients/apps/desktop-workbench/src/components/code/index.ts`, `clients/tests/unit/code-diff-engine.test.ts` | CRLF/枚举归一化、前后缀裁剪 + `1_500_000` 预算降级 LCS、行内词级差异、`>5` 行上下文折叠、Unified Diff 快照解析、新版行号 `@path:Lstart-Lend` 校验与零 `innerHTML` 结构化源码/Split Diff 原语及 `code-diff-engine.test.ts` | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP2 | 构建 Rank 3 右侧「文件 / 子 Agent」检视面板及双源/不可变快照数据模型（覆盖 `WKBN-025` 双源/快照/目录聚合单测部分及右侧面板规格） | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/inspector/inspector-model.ts`, `clients/apps/desktop-workbench/src/workbench/inspector/InspectorPanel.tsx`, `clients/tests/unit/workbench-inspector-model.test.ts` | 目录树构建与折叠色点聚合、基于 `HostPlatformPort.resolveBlobUrl` 的 `BlobTextLoader`、实时内联/`auriga-blob` 旁路透明加载、不可变 `FileDiffPayload` 快照加载、子代理条目归并及 `InspectorPanel.tsx`（含 `truncated` 提示与 `@` 防冒泡注入芯片）和 `workbench-inspector-model.test.ts` | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP3 | 构建 Rank 3 双栏只读代码审阅工作台与双栏子 Agent 协同审阅弹窗（覆盖 `WKBN-026`、`WKBN-027` 弹窗交互与 LIFO `Escape` 往返栈） | WP1, WP2 | coder | `clients/apps/desktop-workbench/src/workbench/inspector/CodeReviewModal.tsx`, `clients/apps/desktop-workbench/src/workbench/inspector/SubagentWorkbenchModal.tsx`, `clients/apps/desktop-workbench/src/workbench/inspector/index.ts` | `CodeReviewModal`（仅 `源码`/`Split`、变更块导航、上下文折叠、自动换行、`⌘F`/`Ctrl+F` 搜索、`[`/`]` 切换、并发 `AbortController` + `loadSeq` 防竞态、安全拦截、已删引导、新版行号连选胶囊与两层 LIFO `Escape` 栈）与 `SubagentWorkbenchModal`（1:1 外壳、复用 `TimelineView`、4 档密度、`[`/`]` 切换、无独立停止按钮、底部工具范围与关联文件胶囊、`returnToSubagentId` 往返栈） | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP4 | 构建独立双内核预览联调页 `/?inspector-preview=1` 与 Playwright Chromium + WebKit E2E 验收套件（覆盖 `WKBN-026`、`WKBN-027` 全部双内核验证场景） | WP1, WP2, WP3 | coder | `clients/apps/desktop-workbench/src/workbench/inspector/InspectorPreview.tsx`, `clients/apps/desktop-workbench/src/app.tsx`, `clients/tests/e2e/workbench-inspector.spec.ts` | `InspectorPreview.tsx`（`WorkbenchShell` + `InspectorPanel` + `ConversationCanvas` + 双弹窗 + 确定性 `MockBlobTextMap` 与历史快照触发器）、`app.tsx` 增量挂接 `?inspector-preview=1` 及双内核 `workbench-inspector.spec.ts` 端到端断言 | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立 Rank 1 `inspector.css` 与 Rank 2 纯受控代码/Diff 引擎及原语基础 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 2 | WP2 | 基于 `WP1` 原语构建双源/快照模型与右侧「文件 / 子 Agent」检视面板 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 3 | WP3 | 基于 `WP1`/`WP2` 构建双栏代码审阅工作台、双栏子 Agent 协同弹窗与 `Escape` 往返栈 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 4 | WP4 | 挂接 `?inspector-preview=1` 独立预览入口并执行全量静态、构建与双内核端到端验收 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change workbench-inspector-f06 && npm run check:spec`（工作树根目录） | OpenSpec 变更产物结构、`tests.md` 100% 映射及长期规格完整性校验通过（退出码 `0`） |
| PV2 | `npm --prefix clients run check:static && npm --prefix clients run test:unit`（工作树根目录，覆盖 `WKBN-025`） | TypeScript 严格检查、`eslint`（`eslint-plugin-solid`）、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`（零 `innerHTML` / 零反向分层 / 零原生 `<select>`）与全量 Vitest 单测通过（退出码 `0`） |
| PV3 | `npm run check:web`（工作树根目录，覆盖 `WKBN-025`、`WKBN-026`、`WKBN-027`） | 全量静态检查 + 单测 + Vite 生产构建 + Playwright `chromium` 与 `webkit` 双内核 E2E（含 `/?inspector-preview=1` 全部新场景、`390x600` 零溢出及全部既有 E2E 零退化）全绿通过（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks`） | 独立 `reviewer` (R2) | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]`：单向分层红线、零 `innerHTML` 与三层纯数据片段合成、大文件 LCS 预算保护、双源/快照与竞态隔离契约、新版行号坐标铁律、LIFO `Escape` 往返栈与 `tests.md` 100% 覆盖且防假阳性 | 全部有效 `blocker`/`major` 问题按两步收敛闭环 | passed | R1 -> R2 (clean-pass)：F06-R1-01..05 全部闭环，R2 0 blocker / 0 major / 0 minor |
| 集成交付门禁（绑定受测集成 `commit SHA`） | 独立 `reviewer` (R1) | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]`：`git diff` 隔离边界（零触碰冻结文件）、零 `innerHTML`、SolidJS 信号追踪与无 `props` 解构、`WKWebView` 溢出防线、并发 `AbortController` 回收与双内核 E2E 断言真伪 | 全部有效高危问题达成两步收敛闭环 | passed | `R1 (66828e49, 0 blocker / 0 major; F06-ID-R1-01..04 closed) -> passed on 62b67a31b7f7cff8e28da8165b35542b95fe0c53` |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：通过 Vite Preview 静态服务在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核运行全部客户端端到端套件（覆盖新增 `/?inspector-preview=1` 独立检视与双弹窗预览页及既有 `/?smoke=1`、`/?shell-preview=1`、`/?conversation-preview=1` 与 `/` 全回归）；测试全程在浏览器沙箱内存 `MockTransport` 与确定性 `BlobTextLoader` 替身下运行，无本机数据库或外部进程写入，测试退出时自动回收服务与浏览器进程。

## Risks

- 512 KiB 极端大文件在 `Split` 视图引发 LCS 内存/耗时尖峰或整数溢出 → `computeLineDiff` 先执行公共前后缀裁剪且对中间差异超过 `1_500_000` DP 单元格预算时自动降级，非搜索态折叠 `> 5` 行连续未修改上下文。
- `WorkspaceFileChangeKind`（`added/modified/deleted`）与 `FileDiffChangeKind`（`add/update/delete`）枚举字面量不一致 → 在 `diff-engine.ts` 入口显式归一化为统一状态，避免快照或实时模式状态错判。
- `exactOptionalPropertyTypes: true` 与 `noUncheckedIndexedAccess: true` 类型严格检查 → 所有新增可选属性显式标注 `| undefined`，所有下标访问加空值兜底并在每个工作包完成后执行 `check:static`。
- `WKWebView` / WebKit 下双栏弹窗或宽行代码块在 `390x600` 窄视口发生撑破溢出 → 对弹窗体、侧栏、代码主滚动区声明 `min-width: 0; min-height: 0; max-width: 100%` 并由 Playwright `webkit` `390x600` 实测 `scrollWidth <= clientWidth`。

## Handoff

- 分支：`feat/f06-workbench-inspector`（位于工作树 `C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue313_auriga`，基于 `origin/main` `fc87546f67e4522ff3bb756ed470ff75636843ae`）。
- 受测交接原则：完成 `1.1`–`1.4` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `tester` 与 `reviewer` 并行验收与检视；原始日志写入被忽略的 `testing/runs/workbench-inspector-f06/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F06-R1-01 | R1 pre-code reviewer | major | working-tree | `design.md` Decision 5 LIFO `Escape` 注册示例遗漏必填字段 `tier`，且搜索子层优先顺序不应依赖注册先后 | working-tree (pre-code) | closed | 已在 `design.md` 补全 `tier: "modal"` / `"modal_substate"` / `"floating_menu"`；原 R1 reviewer 核验关闭 |
| F06-R1-02 | R1 pre-code reviewer | major | working-tree | `design.md` Decision 4 `content !== null` 未防 `undefined` 且单字段判断会在单侧内联时漏拉另一侧 `baseContentBlobId` | working-tree (pre-code) | closed | 已在 `design.md` 改为 `content`/`baseContent` 各自独立 `!= null` 与并行回退；原 R1 reviewer 核验关闭 |
| F06-R1-03 | R1 pre-code reviewer | major | working-tree | `tests.md` 缺少对生产适配器 `createHostBlobTextLoader` 的直接单测断言，存在假阳性死角 | working-tree (pre-code) | closed | 独立 `tester` 已在 `tests.md` `WKBN-025` 补全 `createHostBlobTextLoader` 断言；原 R1 reviewer 核验关闭 |
| F06-R1-04 | R1 pre-code reviewer | minor | working-tree | `parseUnifiedDiffToSplitModel` 产出的 `newLines` 未明确携带真实 `newLineNumber` | working-tree (pre-code) | closed | 已在 `design.md` 明确 `SourceCodeLine` 保留真实 `newLineNumber` 并同步 `tests.md`；原 R1 reviewer 核验关闭 |
| F06-R1-05 | R1 pre-code reviewer | minor | working-tree | `InspectorPreview` 缺少对 `ConversationCanvas` 无输入区及冻结 `mock-transport.ts` 仅单子代理的衔接说明 | working-tree (pre-code) | closed | 已在 `design.md` Decision 6 明确挂载预览草稿芯片栏与多子代理增量注入；原 R1 reviewer 核验关闭 |
| F06-ID-R1-01 | R1 integration reviewer (`66828e49`) | minor | `66828e49ed8995d4a899796dca0ff777c7c6c5e2` | `CodeReviewModal.tsx` 初始化 `createEffect` 追踪了 `props.files` 范围过宽 | `62b67a31b7f7cff8e28da8165b35542b95fe0c53` | closed | 已改用 `untrack` 包裹初始化查找与实时读取查找；原 R1 reviewer 核验关闭 |
| F06-ID-R1-02 | R1 integration reviewer (`66828e49`) | minor | `66828e49ed8995d4a899796dca0ff777c7c6c5e2` | `SplitDiffView.tsx` 仅凭 `changeKind !== null` 判断可能使 `unknown` 有效差异快照落空态 | `62b67a31b7f7cff8e28da8165b35542b95fe0c53` | closed | 已改为 `props.pairs.length > 0`；原 R1 reviewer 核验关闭 |
| F06-ID-R1-03 | R1 integration reviewer (`66828e49`) | minor | `66828e49ed8995d4a899796dca0ff777c7c6c5e2` | `InspectorPreview.tsx` 切主会话时未清空 `codeModalPath` 与 `activeSubagentId` | `62b67a31b7f7cff8e28da8165b35542b95fe0c53` | closed | 已补充清零逻辑；原 R1 reviewer 核验关闭 |
| F06-ID-R1-04 | R1 integration reviewer (`66828e49`) | minor | `66828e49ed8995d4a899796dca0ff777c7c6c5e2` | `code-diff-engine.test.ts` 缺少无 Hunk 头降级断言及 `WKBN-026/027` 缺少无子代理空态断言 | `62b67a31b7f7cff8e28da8165b35542b95fe0c53` | closed | 已补齐 `isFallbackPreview: true` 单测与 `inspector-subagents-empty` E2E 断言；原 R1 reviewer 核验关闭 |

## Verification Results

- `WKBN-025`：`passed`（受测 commit `62b67a31b7f7cff8e28da8165b35542b95fe0c53`：`npm run check:spec` 1 active + 33 archived + 12 durable suites 256 cases 208/208 scenarios 全通过，日志 `testing/runs/workbench-inspector-f06/check-spec-retest.log`；`npm --prefix clients run check:static` 零错误通过，含 `tsc`、`eslint-plugin-solid` 及 `security-boundaries.test.mjs` 9/9 + `workspace-boundaries.test.mjs` 1/1 共 10/10 通过，日志 `testing/runs/workbench-inspector-f06/check-static-retest.log`；`npm --prefix clients run test:unit` Vitest 17 文件 88/88 用例全通过，耗时 884ms、零跳过，含新增 `code-diff-engine.test.ts` 7 项与 `workbench-inspector-model.test.ts` 7 项共 14 项及既有 15 文件 74 项全绿，日志 `testing/runs/workbench-inspector-f06/test-unit-retest.log`；`npm run build:web` 156 模块生产构建通过，日志 `testing/runs/workbench-inspector-f06/vite-build-retest.log`）
- `WKBN-026`：`passed`（受测 commit `62b67a31b7f7cff8e28da8165b35542b95fe0c53`：`npm --prefix clients run test:e2e -- --workers=4` Playwright `chromium`（2.1s）与 `webkit`（13.7s）双内核一次通过，日志 `testing/runs/workbench-inspector-f06/playwright-e2e-retest.log`）
- `WKBN-027`：`passed`（受测 commit `62b67a31b7f7cff8e28da8165b35542b95fe0c53`：`npm --prefix clients run test:e2e -- --workers=4` Playwright `chromium`（1.2s）与 `webkit`（10.4s）双内核一次通过；全量 E2E 44/44 全绿无重试无退化，日志 `testing/runs/workbench-inspector-f06/playwright-e2e-retest.log`；另保留初测 `66828e49` 原始日志 `check-spec.log`、`check-static.log`、`test-unit.log`、`vite-build.log`、`playwright-e2e.log`、`playwright-e2e-rerun.log`）
- Linux `WebKitGTK` / macOS `WKWebView` 原生桌面壳构建与真机渲染验收：`not-run`（当前为 Windows 物理环境，留待 GitHub Actions 跨平台 CI 矩阵执行）
