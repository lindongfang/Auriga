# Proposal: 实现右侧检视面板、双栏只读源码/Split Diff 审阅弹窗与子 Agent 协同工作台（F-06）

## Why

承接已合入 `origin/main` 的前置单 `#308`（`F-01`）、`#309`（`F-02`）、`#312`（`F-04`）及协议契约 `C-01`（`#317`）、`C-02`（`#319`），作为 **Wave 3 前端审阅工作台单（Track F 6/7，对应 GitHub Issue #313）**，需要基于封板原型（`docs/prototypes/auriga_agent.html`）并在严守 `styles -> components -> workbench` 单向分层与零 `innerHTML` 安全红线的前提下，构建右侧「文件 / 子 Agent」检视面板、兼容「内联直返 + `auriga-blob` 旁路双源」的双栏只读 `源码 / Split Diff` 代码审阅模态框与复用主对话流渲染器的双栏子 Agent 详情工作台，并归口完成原 `#289` 的全部前端检视与行号区间引用能力。

## Success Criteria

- **SC1（右侧「文件 / 子 Agent」检视面板）**：在 `src/workbench/inspector/` 落地右侧检视面板，文件标签页默认聚焦「会话变更」并支持切换「工作区文件」（当 `truncated == true` 时显示友好截断提示与总数信息）、按需刷新按钮、关键字过滤、可折叠目录及折叠态变更色点聚合，**单击文件行即直接打开代码审阅窗**，行尾悬浮 `@` 按钮一键加入输入框引用芯片（不误触发打开审阅窗）；子 Agent 标签页展示本会话委派子代理列表、状态/冒泡圆点与驱动徽章，点击打开子 Agent 详情窗。
- **SC2（双栏只读 `源码 / Split Diff` 代码审阅工作台与零 `innerHTML` 引擎）**：在 `src/components/code/` 落地 Rank 2 纯受控代码/Diff 引擎与原语（严禁反向导入 `workbench/*`），并在 `src/workbench/inspector/` 落地双栏代码审阅模态框；顶栏仅保留 `源码`（默认）与 `Split` 双视图切换（不含单栏 Unified 视图及工作区文件还原按钮）、上一/下一变更块跳转、未修改上下文折叠/展开、自动换行、页内搜索（`⌘F`/`Ctrl+F` + `Enter`/`Shift+Enter` 跳转，接入 LIFO `Escape` 栈优先关闭搜索框）及 `[` / `]` 切换文件；支持点击新版行号及 `Shift + 单击` 区间连选弹出底部选区胶囊（复制选区、追问选区、回填 `@relative/path:Lstart-Lend` 引用芯片），且 Split 左栏旧版删除行号禁止作为当前坐标引用。
- **SC3（实时工作区双源加载、安全拦截与不可变历史轮次快照隔离）**：实时工作区模式调用 `workspace_read_file`，内联 `content`/`baseContent`（`<= 128 KiB`）直接渲染，大文件 `contentBlobId`/`baseContentBlobId`（`128..=512 KiB`）透明经 `HostPlatformPort`（`auriga-blob`）拉取全文，拦截二进制（`isBinary`）与超限（`exceedsSizeLimit > 512 KiB`）文件，已删文件在源码态引导一键切至 `Split` 查看旧基线，并发切换带请求序号与 `AbortController` 竞态隔离；不可变轮次快照模式消费时间线 `FileDiffPayload`（内联 `preview` 或 `diffBlobId` 旁路完整补丁）解析为只读快照视图，与实时工作区完全隔离。
- **SC4（双栏子 Agent 协同审阅弹窗与 `Esc` 往返焦点栈）**：在 `src/workbench/inspector/` 落地双栏子 Agent 弹窗，外壳与代码审阅窗 1:1 统一（左侧子代理切换栏 + 顶栏 4 档展示密度切换 + `[` / `]` 切换 + 底部工具范围与关联文件胶囊），右侧主视口直接复用 `F-04` 受控 `TimelineView`（严禁提供独立停止按钮，运行中统一标注随根主回合取消）；点击底部关联文件打开代码审阅窗后，支持顶栏「返回子 Agent」或按 `Esc` 经全局 LIFO `Escape` 焦点栈原路退回（`returnToSubagentId`）。
- **SC5（并行边界与独占样式隔离）**：不修改任何 `crates/*` 与 `generated/contract.ts`，不修改冻结的 `DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`ConversationPreview.tsx`、`mock-transport.ts`、`workbench-store.ts` 及非 `inspector.css` 样式文件，独占填充 `src/styles/inspector.css` 并通过 `app.tsx` 的 `?inspector-preview=1` 独立预览入口完成联调验证（最终根入口挂载由 `#316 I-01` 收口）。
- **SC6（静态安全门禁、Vitest 单测与 Playwright 双内核 E2E）**：全组件严格零 `innerHTML` 且通过 `styles -> components -> workbench` 单向分层扫描；Vitest 覆盖 LCS 行级与行内词级差异拆分、大文件复杂度保护、Unified Diff 解析、新版行号区间格式化、内联与 `blobId` 旁路双源解析及历史快照隔离；Playwright `chromium` + `webkit` 双内核验证单击打开审阅窗（内联小文件与 Blob 旁路大文件）、`Shift` 连选行号回填 `@relative/path:Lstart-Lend`、子 Agent 与文件弹窗间 `Esc` 往返栈及 `390x600` 窄视口零水平溢出。

## What Changes

- **Rank 1 独占样式（`clients/apps/desktop-workbench/src/styles/inspector.css`）**：
  - 填充预留的 `inspector.css`，覆盖右侧检视面板、文件树缩进与变更色点、双栏代码审阅弹窗、Split Diff 网格、词级高亮、选区胶囊、子 Agent 协同弹窗与 `<768px` 窄视口响应式布局，全部消费 `tokens.css` 三主题语义令牌并声明 WebKit `min-width: 0; min-height: 0` 溢出防线。
- **Rank 2 纯受控代码与 Diff 渲染原语（`clients/apps/desktop-workbench/src/components/code/`）**：
  - 新增 `diff-engine.ts`（行级 LCS + 前后缀裁剪防大文件卡死、Split 配对、行内词级 Diff、上下文折叠/作用域签名、Unified Diff 快照解析、`@relative/path:Lstart-Lend` 新版坐标校验与格式化）、`highlight-segments.ts`（复用 `components/markdown/highlight.ts` 词法分词并叠加词级高亮与搜索命中结构化片段，零 `innerHTML`）、`SourceCodeView.tsx`、`SplitDiffView.tsx`、`CodeSelectionBar.tsx`、`index.ts`。
- **Rank 3 右侧检视面板与双审阅工作台（`clients/apps/desktop-workbench/src/workbench/inspector/`）**：
  - 新增 `inspector-model.ts`（文件目录树构建与变更统计聚合、基于 `HostPlatformPort.resolveBlobUrl` 的 `BlobTextLoader`、实时工作区双源透明加载、不可变历史轮次 `FileDiffPayload` + `diffBlobId` 解析、子代理面板数据归并）、`InspectorPanel.tsx`、`CodeReviewModal.tsx`、`SubagentWorkbenchModal.tsx`、`InspectorPreview.tsx`（`/?inspector-preview=1` 独立双内核验证页）、`index.ts`。
- **预览路由挂载与自动化测试资产**：
  - 在 `clients/apps/desktop-workbench/src/app.tsx` 增量挂载 `?inspector-preview=1` 分支（保留 `/` 与现有预览分支不变）；
  - 新增 Vitest 单元测试 `clients/tests/unit/code-diff-engine.test.ts` 与 `clients/tests/unit/workbench-inspector-model.test.ts`；
  - 新增 Playwright 双内核 E2E 测试 `clients/tests/e2e/workbench-inspector.spec.ts`。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 新增右侧「文件 / 子 Agent」检视面板、兼容「内联直返 + `auriga-blob` 旁路双源」与不可变历史轮次快照隔离的双栏只读 `源码 / Split Diff` 代码审阅工作台（含新版行号区间连选与 `@relative/path:Lstart-Lend` 引用回填），以及复用主/子共用时间线渲染器并接入 LIFO `Escape` 往返焦点栈的双栏子 Agent 协同审阅弹窗。

## Impact

- 受影响前端源码：`clients/apps/desktop-workbench/src/styles/inspector.css`（独占填充）、`clients/apps/desktop-workbench/src/components/code/`（新建）、`clients/apps/desktop-workbench/src/workbench/inspector/`（新建）、`clients/apps/desktop-workbench/src/app.tsx`（仅增 `?inspector-preview=1` 预览分支）。
- 受影响测试资产：`clients/tests/unit/code-diff-engine.test.ts`、`clients/tests/unit/workbench-inspector-model.test.ts`、`clients/tests/e2e/workbench-inspector.spec.ts`。
- 零修改边界：不修改 `crates/*`、`clients/packages/contract-client`、`DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`ConversationPreview.tsx`、`mock-transport.ts`、`workbench-store.ts` 及除 `inspector.css` 外的既有样式文件；不新增第三方依赖。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#313`（`[F-06]`，归口 `#289` 全部前端检视与行号引用需求）、封板原型 [auriga_agent.html](../../../../docs/prototypes/auriga_agent.html) 及已合入 `origin/main` 的前置单 `F-01`（`#318`）、`F-02`（`#325`）、`F-04`（`#328`）、`C-01`（`#317`）、`C-02`（`#319`）。
- **既有代码基线核查**：
  - [contract.ts](../../../../clients/packages/contract-client/src/generated/contract.ts) 已提供 `WorkspaceFilesListParams/Result`、`WorkspaceReadFileParams/Result`（`WORKSPACE_READ_FILE_INLINE_MAX_BYTES = 131072`、`WORKSPACE_READ_FILE_MAX_BYTES = 524288`）、`FileDiffEntry/Payload`（`diffBlobId`）、`SubagentIndexEntry` 与 `SessionSubagentsListParams/Result`；其中 `WorkspaceFileChangeKind` 为 `"added" | "modified" | "deleted" | "unknown"`，而 `FileDiffChangeKind` 为 `"add" | "delete" | "update" | "unknown"`，已确认需在 Diff 引擎内统一归一化。
  - [transport index.ts](../../../../clients/packages/contract-client/src/index.ts) 的 `HostPlatformPort` 已提供 `resolveBlobUrl(nodeId, blobId)`；[highlight.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/components/markdown/highlight.ts) 已导出 `tokenizeCodeLine(rawLine, rawLang)` 可直接复用于代码着色；[icon-paths.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/components/ui/icon-paths.ts) 已包含 `folder-tree`、`file-diff`、`file-minus-2`、`file-warning`、`chevrons-up-down`、`chevrons-down-up`、`wrap-text`、`search-code`、`refresh-cw`、`at-sign`、`history` 等全部所需单色图标，无需改动 `ui/`。
  - [tokens.css](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/styles/tokens.css) 已内置 Obsidian / Slate / Daylight 三主题 `--diff-*`、`--line-sel-bg` 与 `--tok-*` 语义令牌；[escape-context.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/layout/escape-context.tsx) 已提供声明式 `useEscapeHandler`。
  - [mock-transport.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/mock-transport.ts) 已内置 `workspace_files_list`、`workspace_read_file` 与 `session_subagents_list` 处理及 `blob-ws-large-cur` / `blob-ws-large-base` / `blob-ws-medium-cur` 等样例，无需改动冻结的 `mock-transport.ts`。
- **兼容性与术语/ADR 复核**：已核查 [desktop-workbench 长期规格](../../../../openspec/specs/desktop-workbench/spec.md)、[desktop-workbench 长期测试套件](../../../../testing/suites/desktop-workbench/tests.md)（现存 `WKBN-001..WKBN-024`，本变更用例从 `WKBN-025` 起连续编号）、[领域术语表](../../../../docs/architecture/glossary.md)、[前端模块与样式架构](../../../../docs/architecture/frontend/overview.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，无需新增术语或 ADR。
