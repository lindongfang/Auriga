# Technical Design: 右侧检视面板、双栏只读源码/Split Diff 审阅弹窗与子 Agent 协同工作台（F-06）

## Context

- 前置底座 `F-01`（三主题 Token、三栏弹性 `WorkbenchShell`、全局 LIFO `EscapeStack`）、`F-02`（`createWorkbenchStore` 复合键草稿与 `WorkspaceMentionChip` 状态管理）与 `F-04`（零 `innerHTML` 词法着色 `tokenizeCodeLine`、主/子共用 `TimelineView`）均已合入 `origin/main`。
- 协议真源 `auriga-contract`（`C-01`/`C-02`）已冻结 `workspace_files_list`、`workspace_read_file`（内联 `<= 128 KiB` 与 `contentBlobId`/`baseContentBlobId` `128..=512 KiB` 旁路双源，单文件上限 `WORKSPACE_READ_FILE_MAX_BYTES = 524288`）、`FileDiffPayload` / `FileDiffEntry`（含 `preview` 与 `diffBlobId`）及 `SubagentIndexEntry`。
- 需求背景、成功判据与并行零冲突边界详见 `proposal.md`。

## Goals / Non-Goals

### Goals
- 严守 `styles -> components -> workbench` 单向导入与零 `innerHTML` 安全红线，将纯代码行/Diff 引擎与受控视图原语下沉到 `src/components/code/`（Rank 2），右栏面板与双弹窗容器置于 `src/workbench/inspector/`（Rank 3），样式独占维护在 `src/styles/inspector.css`（Rank 1）。
- 以结构化纯数据流（`SyntaxToken` + 行内词级 `DiffTextSegment` + 搜索命中 `searchHitIndex`）驱动 SolidJS `<For>` 声明式渲染，杜绝正则字符串替换拼接 HTML。
- 透明兼容实时工作区「内联直返 + `auriga-blob` 旁路双源」与不可变历史轮次 `FileDiffPayload` 快照，具备并发切文件 `AbortController` + 请求序号防竞态保护。
- 通过 `/?inspector-preview=1` 独立预览路由完成 Playwright `chromium` + `webkit` 双内核全交互验收，不触碰冻结的 `DesktopWorkbenchApp.tsx` 与 `mock-transport.ts`。

### Non-Goals
- 不实现任何工作区文件编辑、保存或还原/回滚写入按钮（严格只读审阅，仅归档 `F-06` 范围）。
- 不实现单栏 Unified Diff 视图切换（顶栏严格只保留 `源码` 与 `Split`）。
- 不修改 `crates/*`、协议代码 `clients/packages/contract-client` 或根入口默认装配 `DesktopWorkbenchApp.tsx`（由 `#316 I-01` 统一收口挂载）。
- 不引入 `@pierre/diffs` 或第三方代码高亮/Diff npm 依赖，坚持零外部运行时脚本与轻量自研受控原语。

## Decisions

### Decision 1: 两层组件划分与单向依赖边界
- **Rank 1 (`src/styles/inspector.css`)**：复用 `tokens.css` 的 `--diff-add-bg`、`--diff-del-bg`、`--diff-add-text`、`--diff-del-text`、`--diff-word-add`、`--diff-word-del`、`--diff-hunk-bar`、`--line-sel-bg` 与 `--tok-*` 变量，零硬编码十六进制色值，所有滚动子容器声明 `min-width: 0; min-height: 0`。
- **Rank 2 (`src/components/code/`)**：仅依赖 `solid-js`、`@auriga/contract-client`（类型/常量）、`../markdown/highlight.js`（`tokenizeCodeLine`）、`../ui/Icon.js` 与 `./diff-engine.js` / `./highlight-segments.js`，**严禁导入任何 `src/workbench/*` 模块**：
  - `diff-engine.ts`：纯 ES2023 算法与坐标工具；
  - `highlight-segments.ts`：将单行文本与可选词级差异片段、搜索关键字切分为平铺 `RenderedCodeSegment[]`；
  - `SourceCodeView.tsx`、`SplitDiffView.tsx`、`CodeSelectionBar.tsx`：纯受控展示与事件回调组件。
- **Rank 3 (`src/workbench/inspector/`)**：消费 `SessionTransportPort`、`HostPlatformPort`、`createWorkbenchStore`、`useEscapeHandler`、`TimelineView` 与 `src/components/code/`：
  - `inspector-model.ts`、`InspectorPanel.tsx`、`CodeReviewModal.tsx`、`SubagentWorkbenchModal.tsx`、`InspectorPreview.tsx`、`index.ts`。

### Decision 2: 防 OOM / 防卡死的行级与词级 Diff 引擎（`diff-engine.ts`）
- **CRLF 归一化与枚举归一**：统一将 `\r\n` / `\r` 规范化为 `\n`；统一将 `WorkspaceFileChangeKind`（`"added" | "modified" | "deleted" | "unknown"`）与 `FileDiffChangeKind`（`"add" | "delete" | "update" | "unknown"`）映射为内部标准变更态 `"added" | "modified" | "deleted" | null`。
- **LCS 前后缀裁剪与预算降级**：
  - 支持最高 `512 KiB`（约 `10,000+` 行）工作区大文件：若直接构建完整 `M * N` `Uint16Array` DP 矩阵，上万行文本既可能触发 `Uint16`（65535）行/值溢出，又会造成浏览器主线程内存爆炸；
  - 先按首尾相同行剥离公共前缀 `prefix` 与公共后缀 `suffix`，仅对中间差异窗 `(midA, midB)` 计算 LCS；
  - 当 `midA.length * midB.length <= 1_500_000` 时，使用 `Int32Array` 扁平一维 DP 数组回溯精确最小编辑序列；超过该预算时自动降级为基于行内容锚点匹配 + 线性序列输出（不抛异常、不卡死、保持 100% 行内容完整）。
- **行内词级差异（`computeIntralineWordDiff`）**：对 `SplitDiffView` 中连续 `del` 与 `add` 配对的对应行计算公共前后缀，中间差异片段分别标记为 `del` / `add`；当无公共前后缀或整行完全替换时退化为整行背景高亮，保持高可读性。
- **未修改上下文折叠（`foldSplitContext`）**：在 `Split` 视图且无激活搜索词时，连续超过 5 行的 `ctx` 行段保留首尾各 2 行上下文，中间折叠为 `HunkFoldMarker`（记录 `key`、`hiddenCount` 与向上扫描函数/类/选择器的 `scopeSignature`），支持逐块展开/收起与全量上下文切换。
- **行级源码表示与快照真实行号保真**：
  - `SourceCodeLine` 统一定义为 `{ readonly lineNumber: number; readonly text: string }`；实时工作区文件按 `1..N` 生成行号，历史轮次快照中 `parseUnifiedDiffToSplitModel` 解析的 `newLines` **必须保留 Unified Diff Hunk 头部（`@@ -oldStart,oldCount +newStart,newCount @@`）解析出的真实 `newLineNumber`**（例如从 `L120` 起始的 Hunk 必须保留 `120, 121, ...`，严禁重编为 `1, 2, ...` 导致 `@path:L1` 错误引用）。
- **新版行号坐标铁律**：
  - `formatLineRangeRef(path, start, end)` 与 `parseLineRefSpec(raw)` 仅接受 `>= 1` 的正整数新版坐标（`start <= end`，单行输出 `@path:Lstart`，多行输出 `@path:Lstart-Lend`）；
  - `SplitDiffView` 左栏旧版行号（`oldLineNumber`）渲染为只读不可点击的 `<span>`，任何情形下均不产生选区状态或引用芯片。

### Decision 3: 零 `innerHTML` 的词法 + 词级差异 + 搜索高亮片段叠加（`highlight-segments.ts`）
- 直接在纯数据层将三层视觉语义合并为平铺的 `RenderedCodeSegment[]`（每段含 `{ text, syntaxKind, wordDiffKind, searchHitIndex }`）：
  1. 先对原行执行 `tokenizeCodeLine(line, ext)` 得到 `[0, len)` 区间上的词法边界；
  2. 再叠加词级高亮边界（`same` vs `del`/`add`）；
  3. 再对页内搜索关键字执行大小写不敏感匹配切分，按行顺序递增分配全局唯一 `searchHitIndex`（供滚动定位 `[data-search-hit-idx="..."]` 与顶栏 `current/total` 计数）；
  4. `SourceCodeView` 与 `SplitDiffView` 仅使用 SolidJS `<For each={segments}>` 输出纯文本 `<span>` / `<mark>`，彻底消除 `innerHTML` 风险且避免搜索高亮破坏语法或词级高亮跨度。

### Decision 4: 实时双源透明加载、防竞态与不可变快照契约（`inspector-model.ts`）
- **抽象 Blob 文本加载端口**：
  ```ts
  export type BlobTextLoader = (
    nodeId: string,
    blobId: string,
    signal?: AbortSignal,
  ) => Promise<string>;
  ```
  提供默认适配器 `createHostBlobTextLoader(hostPort: HostPlatformPort)`，调用 `hostPort.resolveBlobUrl(nodeId, blobId)` 构造跨三平台（Windows `http://auriga-blob.localhost/...`、macOS/Linux `auriga-blob://localhost/...`）URL 并以 `fetch(url, { signal })` 读取 UTF-8 文本，校验 HTTP 状态与上限保护。
- **实时工作区加载（`loadLiveWorkspaceFile`）**：
  - 调用 `transport.sendCommand(reqId, "workspace_read_file", { sessionId, path, includeBase: true })`；
  - 若 `exceedsSizeLimit || isBinary` 直接返回受控拦截结果，不继续拉取 Blob；
  - 对 `content` 与 `baseContent` **分别独立执行 `!= null`（同时防护 `null` 与 `undefined`）与各自 Blob 指针回退**：
    - `content` 侧：`res.content != null` 时直接取 `res.content`，否则当 `res.contentBlobId` 非空时调用 `loadBlobText(nodeId, res.contentBlobId, signal)`；
    - `baseContent` 侧：若 `includeBase` 为真，`res.baseContent != null` 时直接取 `res.baseContent`，否则当 `res.baseContentBlobId` 非空时调用 `loadBlobText(nodeId, res.baseContentBlobId, signal)`；
    - 当两侧均需走 Blob 旁路时，通过 `Promise.all` 并行拉取并统一透传 `AbortSignal`，避免省略字段误判或单侧内联（如已删文件 `content: ""`）导致另一侧 `baseContentBlobId` 漏拉；
  - `CodeReviewModal` 每次切换文件/会话或关闭时递增 `loadSeq` 并调用前一次 `AbortController.abort()`，仅当响应序号匹配当前 `loadSeq` 且未中止时写入视图状态，防止慢响应覆盖快切换。
- **不可变历史轮次快照模式（`loadSnapshotFileDiff` & `parseUnifiedDiffToSplitModel`）**：
  - 由时间线 `TurnFileChangesCard`（或 `InspectorPreview` 快照触发器）传入不可变 `{ turnEventId, payload: FileDiffPayload, initialPath }`；
  - 对每个 `FileDiffEntry`：若 `entry.truncated && entry.diffBlobId` 存在且提供了 `loadBlobText`，按需拉取完整 Unified Diff 全文，否则使用 `entry.preview`；
  - `parseUnifiedDiffToSplitModel` 解析标准 Unified Diff 的 `@@ -a,b +c,d @@` 块头与 `-`/`+`/` ` 行，同时生成 `diffRows`、`splitPairs`、`newLines: readonly SourceCodeLine[]`（携带真实 `newLineNumber` 供 `源码` 视图渲染该轮次结果文本）与统计值；当补丁为无改动预览或纯文本摘要时优雅降级显示。
  - 快照状态保存在弹窗独立的不可变 `CodeReviewSnapshotContext` 对象内，不回写或查询当前实时工作区树，确保后续工作区还原或修改完全不影响历史轮次快照。

### Decision 5: 双弹窗 LIFO `Escape` 焦点栈与 `returnToSubagentId` 往返状态机
- `SubagentWorkbenchModal` 通过 `useEscapeHandler(() => (props.open ? { id: "subagent-workbench-modal", tier: "modal", onEscape: props.onClose } : null))` 注册（显式指定必填字段 `tier: "modal"`，priority 3）。
- `CodeReviewModal` 通过 `useEscapeHandler` 显式按 `EscapeTier` 注册各层（不依赖同层注册顺序）：
  1. 主层：`props.open ? { id: "code-review-modal", tier: "modal", onEscape: handleRequestClose } : null`（priority 3）；
  2. 搜索子层：`props.open && searchOpen() ? { id: "code-review-search", tier: "modal_substate", onEscape: () => setSearchOpen(false) } : null`（priority 2，由 `escape-stack.ts` 严格保证优先于 `modal` 剥离）；
  3. 追问浮层展开时：`props.open && askOpen() ? { id: "code-review-ask", tier: "modal_substate", onEscape: () => setAskOpen(false) } : null`（priority 2，优先于主弹窗收起）。
- 若子 Agent 弹窗底部「更多关联文件」弹层展开：`{ id: "subagent-files-popover", tier: "floating_menu", onEscape: () => setFilesPopoverOpen(false) }`（priority 1，最先剥离）。
- 打开链与退回规则：
  - 从右侧面板或主对话 `TurnFileChangesCard` 打开代码审阅窗：`returnToSubagentId = null`，关闭或按 `Esc` 直接关闭弹窗；
  - 从 `SubagentWorkbenchModal` 底部关联文件或子代理内部文件变更卡打开代码审阅窗：记录 `returnToSubagentId = activeSubagentId` 并切至 `CodeReviewModal`（保证两弹窗互斥可见，焦点栈始终清晰）；顶栏渲染「返回子 Agent」按钮；触发返回或按 `Esc`（在无 `floating_menu` / `modal_substate` 激活时）调用 `onBackToSubagent(returnToSubagentId)` 关闭代码审阅窗并原路恢复 `SubagentWorkbenchModal`，再按 `Esc` 关闭 `SubagentWorkbenchModal`。
  - 切换主会话时清空 `activeCodeModal`、`activeSubagentModal` 与 `returnToSubagentId`，杜绝跨会话弹窗串台。

### Decision 6: 预览页挂载（`InspectorPreview.tsx` & `/?inspector-preview=1`）
- 复用 `WorkbenchShell`（`rightPanel` 挂载 `InspectorPanel`，`modals` 挂载 `CodeReviewModal` + `SubagentWorkbenchModal`）、`createWorkbenchStore`、`createMockWorkbenchTransport` 与 `ConversationCanvas`：
  - 鉴于 `ConversationCanvas` 仅负责时间线画布而不含 `F-05` 输入坞，`InspectorPreview` 内直接挂载轻量受控的预览输入草稿与引用芯片栏（绑定 `store.getComposerDraft()`、`store.addMentionChip()`、`store.removeMentionChip()` 与 `store.setDraftText()`），用于实测并断言 `@` 按钮与代码选区胶囊将 `@relative/path:Lstart-Lend` 及追问内容精准回填至 `workbench-store` 复合键草稿；
  - 鉴于冻结的 `mock-transport.ts` 默认仅含 1 条已完成子代理且不含子代理内 `file_diff` 条目，参照 `ConversationPreview.tsx` 的 `injectPreviewEnhancementDeltas` 模式，在 `InspectorPreview` 挂载初始化阶段向本地 `store` 注入额外多子代理索引与时间线增量（至少覆盖 1 条 `status: "running"` 且内含 `file_diff` 卡片的子代理与 1 条 `completed` 子代理，以验证 `[` / `]` 切换、无独立停止按钮「随主回合统一取消」提示及子代理关联文件跳代码审阅窗），同时保持零修改 `mock-transport.ts`；
  - 注入确定性 `MockBlobTextMap`，完整模拟 `blob-ws-large-cur`、`blob-ws-large-base`、`blob-ws-medium-cur` 与快照 `df-snapshot-blob-1`（长补丁旁路拉取，包含非 `L1` 起始 hunk），并提供可控切换 `truncated: true` 文件列表开关与历史轮次快照打开按钮，供 `WKBN-026`、`WKBN-027` 双内核 E2E 真实全链路验收。

## Risks / Trade-offs

- **风险 1：512 KiB 极端大文件在 `Split` 模式下渲染上万行 DOM 导致卡顿** → **缓解**：① `computeLineDiff` 先做前后缀剥离且超出 `1_500_000` DP 单元格预算自动降级；② 非搜索态下默认折叠连续 `> 5` 行未修改上下文，通常仅渲染变更块邻近行；③ 避免在渲染路径中对未变更文件计算 `Split` 差异（`Split` 视图对未变更文件直接显示引导卡）。
- **风险 2：`exactOptionalPropertyTypes: true` 与 `noUncheckedIndexedAccess: true` 类型严格检查** → **缓解**：所有组件 Props 与模型接口的可选字段显式声明 `| undefined`，所有数组索引访问加空值兜底并在每个工作包后运行 `npm --prefix clients run check:static`。
- **风险 3：`WebKit` 下双栏弹窗与 `SplitDiffView` 横向/纵向滚动冲突或 `390x600` 窄视口溢出** → **缓解**：弹窗壳体、左侧栏、代码区主滚动容器统一设置 `min-width: 0; min-height: 0; overflow: hidden/auto`，`<768px` 下隐藏弹窗左侧栏（或以紧凑抽屉/切换模式替代）并收敛工具栏换行，并在 Playwright `webkit` `390x600` 实测 `document.documentElement.scrollWidth <= window.innerWidth`。
- **风险 4：与未合并的 `#311`（`F-05`）和 `#314`（`F-07`）潜在文件/路由冲突** → **缓解**：本变更严守仅修改 `src/styles/inspector.css`、新增 `src/components/code/` 与 `src/workbench/inspector/` 及在 `app.tsx` 增量增加 `?inspector-preview=1` 分支，不修改 `composer`、`settings`、`DesktopWorkbenchApp.tsx` 与 `mock-transport.ts`。
