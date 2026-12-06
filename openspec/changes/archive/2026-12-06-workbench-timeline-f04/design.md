# Design: 主/子共用对话时间线、4 档过程展示密度与提问/审批/变更卡片套件（F-04）

## Context

动机、成功判据与并行零冲突约束见 [proposal.md](proposal.md)。`origin/main` 已合入 `F-01`（三主题语义令牌、受控单色 `Icon`/`DriverIcon`、`WorkbenchShell`、LIFO `EscapeStackProvider`/`useEscapeHandler`）与 `F-02`（`@auriga/contract-client/src/timeline.ts` 全字段 `ProjectedTimelineItem` 与整树 `collectSessionTreePendingGates` 聚合、`workbench-store.ts` 活跃回合状态机与复合键草稿、`mock-transport.ts` 含 `planChecklist`/`fileDiff`/`turnUsage`/`elicitationCard`/二级嵌套子代理待审夹具）。`src/styles/timeline.css` 目前为空白占位文件，明确预留给本变更独占维护。

## Goals / Non-Goals

**Goals:**
- 在 `src/components/markdown/` 构建零 `innerHTML` 的块级 Markdown 解析器与 4 语言族词法着色器，支持 CRLF 归一化与流式未闭合代码块实时高亮。
- 在 `src/components/timeline/` 构建主/子 1:1 共用时间线渲染器，落地 `expanded / all / compact / zen` 4 档展示密度、多题左右翻页 `ElicitationCard`、双形态 `ApprovalCard`、只读 `PlanChecklistCard`、本轮 `TurnFileChangesCard` 及带能力门控的消息操作栏，同时 100% 向下兼容既有 `DesktopWorkbenchApp.tsx` 与既有单测。
- 在 `src/workbench/conversation/` 与 `src/styles/timeline.css` 构建会话顶栏（拓扑弹层与 4 档密度切换接入 `Escape` 焦点栈）、顶部唯一待介入聚合提醒条、向上分页滚动锚点保持与底部「最新输出」回底胶囊，并通过 `?conversation-preview=1` 独立入口完成双内核联调验证。

**Non-Goals:**
- 不修改任何 `crates/*` 与 `clients/packages/contract-client/src/generated/contract.ts`。
- 不修改旧 `DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`workbench-store.ts` 及除 `timeline.css` 外的既有样式文件（最终装配统一留给 `#316` `I-01`）。
- 不新增任何第三方 npm 依赖或自绘新图标文件修改 `icon-paths.ts`（全部复用既有受控图标）。

## Decisions

### 1. Rank 2 零 `innerHTML` Markdown 与词法着色设计（`src/components/markdown/`）
- **CRLF 归一化与流式围栏状态机**：`parseMarkdownDocument(rawText)` 先将 `\r\n` / `\r` 统一转为 `\n`，逐行扫描识别开围栏 `^\s*```([a-zA-Z0-9_+-]*)\s*$` 与闭围栏 `^\s*```\s*$`；若到达文本末尾仍处于 `inFence === true`，立即产出 `{ kind: "code", language, code, unclosed: true }`，确保流式输出未闭合代码块时仍可实时词法着色并渲染流式光标指示，绝不回退成乱码纯文本。
- **4 语言族纯 Token 分词器**：`tokenizeCodeLine(line, language)` 产出只读 `SyntaxToken[]`（`kind: "plain" | "kw" | "str" | "cmt" | "typ" | "fn" | "num" | "prop"`），渲染为受控 `<span class="tok-*">{tok.text}</span>`：
  - `shell`（`sh`/`bash`/`zsh`/`shell`/`powershell`/`ps1`）：字符串优先，仅当 `#` 位于行首或紧邻空白之后（`index === 0 || /\s/.test(line[index - 1])`）才判定为注释，保证 `https://example.com#frag` 中的 `#` 不被误染为注释；
  - `css`（`css`/`scss`）：优先匹配 `/*...*/`、引号字符串、`--css-var`、`#[0-9a-fA-F]{3,8}\b`（着色为 `num`，绝不当注释）、`:root`/`@rule`/常用 CSS 函数与数值单位；
  - `python`（`py`/`python`）：匹配 `#` 注释、三引号与单双引号字符串、关键字、PascalCase 类型、函数调用与数字；
  - `c-family`（`ts`/`tsx`/`js`/`jsx`/`rs`/`rust`/`json`/`c`/`cpp`/`go`/`java`）：匹配 `//` 与块注释、字符串/反引号模板、Rust+TS/JS 关键字、类型、函数调用与数字。
- **危险协议白名单**：复用统一 URL 正则与白名单 `^https?:\/\/[^\s<>"'`]+$`，对 Markdown `` `[label](url)` `` 与裸 URL 中的 `javascript:`、`data:`、`vbscript:`、`file:` 一律降级为普通文本节点，零 `innerHTML` 与零 `href` 注入面。

### 2. Rank 2 主/子共用时间线、4 档展示密度与卡片套件（`src/components/timeline/`）
- **4 档过程展示密度（`density.ts`）**：
  - 定义 `ChatDisplayMode = "expanded" | "all" | "compact" | "zen"`，通过纯函数 `buildTimelineDisplayEntries(items, mode, opts)`（接收可选 `pendingGates`、`subagentTimelines`、`expandedWorkFolds`）驱动渲染。判定工具调用失败或错误条目依据协议已有特征：运行中工具（`!item.isComplete`）、带失败特征的 `tool_call`（如文本含失败/error/failed 标识）以及携带错误文本的 `kind: "unknown"` 提示条目（协议 `TimelineItemKind` 闭合于已知枚举，不含 `"error"` 变体）。
  - 在识别嵌套子代理是否携带有待决冒泡门禁或运行状态时，`density.ts` 优先读取 `pendingGates`（`pendingApprovalCountBySubagent` / `pendingElicitationCountBySubagent`），未传入时对 `subagentTimelines` 执行带环防御的递归扫描兜底，确保 `compact`/`zen` 绝不隐藏或折叠任何包含未决门禁的子代理卡片。
  - 各档位规则：
    - `expanded` / `all`：保留全量条目并将连续只读工具合并为 `readonly_tool_group`（`expanded` 下各卡片与工具输出默认展开，`all` 下思考与只读组默认折叠、工具输出施加 `max-height: 196px` 封顶）；
    - `compact`：将连续可折叠中间过程（`reasoning_block`、已完结且无错 `tool_call`、`plan_checklist`、非运行且无待决冒泡门禁 `subagent_delegation`）折叠为单行 `compact_work_fold`（「已执行 N 步工作流」），点击局部展开后呈标准分组视图；
    - `zen`：隐藏可折叠中间过程、`file_diff`、`turn_usage` 及同轮次内被后续 `assistant_message` 取代的中间助手气泡，同时按安全底线**永不隐藏**全部待决 `approval_card` / `elicitation_card`、带待决门禁的 `subagent_delegation`、运行中/错误 `tool_call` 与错误 `unknown` 提示，且保留待决门禁紧邻前一条 `assistant_message` 上下文。
  - **助手气泡模型与同轮 `TurnUsage` 归并**：冻结的 `contract.ts` / `timeline.ts` 不含耗时时间戳字段。`density.ts` 在同轮次（按 `turnIndex` 对齐）中将独立的 `kind: "turn_usage"` 条目关联到该轮最后一个已完成 `assistant_message` 上供 `MessageCard` 渲染缓存命中与 Token 统计（在 `zen` 模式下抑制独立卡片与用量遥测展示）；助手气泡展示的模型取自会话 `SessionSummary.model`（或可选 `defaultModel` 透传），可选运行时 `durationLabel` 仅在运行期调用方显式传入时展示，不对历史回放条目强行要求。
- **多题左右翻页 `ElicitationCard`（`elicitation-model.ts` + `ElicitationCard.tsx`）**：
  - 草稿态按题保存 `{ selectedIds: string[]; reviewed: boolean }` 与卡片级 `customNote: string`。初始化时根据 `recommended: true` 自动填充 `selectedIds`，但**`reviewed` 初始为 `false`**，从而明确区分「推荐预选」与「已确认」。
  - 点击选项切换时，无论是单选还是多选均允许取消最后一项（清空后自动把该题 `reviewed` 重置为 `false`）；通过顶部题号 Tab 或底部「上一题 / 下一题」翻页时，若当前题已有选中或有效补充说明则标为已确认，引导逐题确认。单题场景（无切题操作）或携带有默认 `recommended` 预选项时允许直接点击「提交回答」（仅当所有子题 `selectedIds` 均为空且无有效 `customNote` 时禁用提交按钮，不以 `reviewed === false` 死锁合法预选提交）。
  - `allowCustomInput === false` 时隐藏补充说明框并在提交构造阶段强制 `customNote: null`；提交/跳过内嵌防重守卫，进入 `submitted` / `cancelled` 终态后立即锁定全部交互，提供「全部对照 / 左右翻看」模式切换完整回显每道题干与提交答案快照。
- **双形态 `ApprovalCard`、只读 `PlanChecklistCard`、变更 `TurnFileChangesCard`、主/子 1:1 复用与非对称气泡操作**：
  - `ApprovalCard` 根据 `fileDiff` 或 `parseStructuredDiff(itemText)` 自动区分 `patch`（可折叠/展开 `DiffView`）与 `command`（等宽预览块）双形态；100% 遍历渲染 `approval.options` 并附加显式「取消本轮」按钮；子代理审批保留 `approval-subagent-${approvalId}` 并增加「查看子 Agent」跳转回调。
  - `PlanChecklistCard` 仅使用纯视觉状态图标（`check-circle-2` / `loader-2` / 圆形点）与进度条展示 `PlanChecklistPayload`，**严禁任何 checkbox 或点击切换状态逻辑**。
  - `TurnFileChangesCard` 统计 `FileDiffPayload.files` 各文件 `preview` 增删行并触发 `onOpenFileDiff(entry, fileDiff)` 审阅回调。
  - `SubagentDelegationCard` 展开态 1:1 复用 `TimelineView` 时，向嵌套 `TimelineView` 传入唯一 `testId={`subagent-timeline-${subagentSessionId}`}`（根时间线保持默认 `data-testid="timeline-view"`，避免嵌套多视图 `data-testid` 冲突），并完整透传 `onRespondElicitation`、`onDecideApproval`、`onInspectRaw`、`onOpenFileDiff`、`onJumpToSubagent`、`displayMode` 与 `sessionModel`。
  - `MessageCard` 保留全部既有 `data-testid`，并在 `supportsRevert` / `supportsFork` 门控开启时分别提供用户消息内联编辑 + 二次确认（「仅回退后续对话记录，工作区磁盘文件保持不变」）与助手消息模型/`TurnUsage` 统计展示 + 单条 `Fork` + `RawInspector` 入口。

### 3. 向后兼容既有 `DesktopWorkbenchApp.tsx` 与单测契约
- `TimelineView.tsx`、`MessageCard.tsx`、`ApprovalCard.tsx`、`SubagentDelegationCard.tsx`、`ToolCallCard.tsx`、`ReadOnlyToolGroup.tsx`、`ReasoningBlock.tsx` 与 `helpers.ts` 保留所有既有公开类型、函数签名与 `data-testid` 名称；全部新增能力均以可选 Props（显式 `| undefined` 满足 `exactOptionalPropertyTypes`）透传，确保旧 `DesktopWorkbenchApp.tsx` 无需任何改动即可编译和通过全部既有单元测试与双内核 E2E。
- 组件内严格遵循 `eslint-plugin-solid`：`props` 零解构、所有列表采用 `<For>`、派生值放入 `createMemo` 或函数访问器、零 `innerHTML`。

### 4. Rank 3 对话画布容器与独立验证入口（`src/workbench/conversation/`）
- **状态消费、折叠子代理静默预拉取与纯模型分离**：
  - 因为 `collectSessionTreePendingGates(state)` 仅扫描 `mainItems` 与已载入 `subagentTimelines` 的子会话条目，且首屏仅拉取主时间线与 `subagentIndex`（不展开子卡前默认为空），所以 `ConversationCanvas`（及 `ConversationPreview`）在挂载会话或收到 `subagentIndex` / 新 `subagent_delegation` 更新时，**在保持 `SubagentDelegationCard` UI 折叠态不变的前提下**，按队列静默预拉取尚未加载且 `hasHistory !== false` 的子/孙代理首页历史填入 `subagentTimelines`（受已访问集合防环与最大递归深度/单次并发上限保护）。由此保证在折叠态即可通过 `collectSessionTreePendingGates` 准确汇总主/子/孙全部待提问与待审批，支撑顶部提醒条计数与子代理折叠态冒泡徽章。
  - `conversation-model.ts` 纯逻辑构造顶部提醒条 `PendingAttentionItem[]`（按 `collectSessionTreePendingGates` 输出先汇总待提问、再汇总待审批，带 `ancestryPath` 与来源子代理名称）、工作区拓扑统计与向上分页高度差锚点计算 `computePrependedScrollTop`。
- **LIFO Escape 焦点栈集成**：`ConversationHeader` 的「工作区拓扑详情 Popover」与「4 档展示模式 Popover」通过 `useEscapeHandler`（来自 `../layout/escape-context.js`）声明式注册，按下 `Esc` 按 LIFO 顺序收起最顶层弹层。
- **顶部提醒条定位与祖先子代理自动展开**：`ConversationCanvas` 维护 `autoExpandedSubagentIds` 集合与 `highlightedItemKey` 状态；当用户在 `PendingAttentionBar` 点击「定位处理」或点击 `ApprovalCard`/`ElicitationCard` 的「查看子 Agent」时，先将 `ancestryPath` 全部祖先 ID 加入展开集并按需调用 `onExpandSubagent` 加载子会话历史，待 DOM 就绪后对目标元素调用 `scrollIntoView({ behavior: "smooth", block: "center" })` 并触发高亮闪烁样式。
- **独立双内核验证入口（`?conversation-preview=1`）**：在 `src/workbench/conversation/ConversationPreview.tsx` 复用 `WorkbenchShell` + `MockTransport` + `WorkbenchStore` 挂载完整 `ConversationCanvas`，并附加纯内嵌状态调试条（展示最近触发的 `inspectRaw`、`openFileDiff`、`forkFromItem`、`revertMessage` 回执与演示卡片开关），通过 `app.tsx` `?conversation-preview=1` 暴露给 Playwright，既能完整真实联调又零触碰旧 `DesktopWorkbenchApp.tsx`。

### 5. `timeline.css` 语义令牌与跨内核防线
- `src/styles/timeline.css` 100% 消费 `tokens.css` 语义变量（`--bg-surface`、`--bg-chrome`、`--accent`、`--cyan`、`--amber`、`--emerald`、`--rose`、`--tok-*` 等），零硬编码十六进制色值、零 `backdrop-filter: blur()`；
- 对话画布、顶栏、代码框、Diff 视图与长路径标题全部声明 `min-width: 0; min-height: 0` 与 `overflow-wrap: anywhere`，配合 `@media (max-width: 640px)` 响应式折行，保证 `390x600` 视口下 Chromium 与 WebKit 双内核零水平/垂直溢出。

## Risks / Trade-offs

- **新增 Props 与 `exactOptionalPropertyTypes: true` 严格检查冲突** → 所有新增可选 Props 一律显式标注 `| undefined`，且在每个工作包结束后立即执行 `npm --prefix clients run check:static` 兜底。
- **`WKWebView` / WebKit 下长代码块或长文件路径撑破 `390x600` 容器** → 为所有滚动区与卡片容器显式添加 `min-width: 0; min-height: 0; max-width: 100%` 及代码块横向独立滚动，并在 Playwright `webkit` 引擎下实测 `390x600` `scrollWidth <= clientWidth`。
- **与 `F-03`/`F-05`/`F-07` 并行开发的文件合并冲突风险** → 严格将修改限定在 F-04 专属目录、`timeline.css` 与 `app.tsx` 4 行路由增量，不触碰共享 `workbench-store.ts`、`icon-paths.ts` 与 `DesktopWorkbenchApp.tsx`。
