# Proposal: 实现主/子共用对话时间线、4 档过程展示密度与提问/审批/变更卡片套件（F-04）

## Why

承接已合入 `origin/main` 的底座与状态真源单 `#308`（`F-01`）、`#309`（`F-02`）及协议契约 `C-01`（`#317`）、`C-02`（`#319`），作为 **Wave 2 前端核心模块单（Track F 4/7，对应 GitHub Issue #312）**，需要在严守 `styles -> components -> workbench` 单向分层与零 `innerHTML` 安全红线的前提下，构建主会话与子 Agent 1:1 共用的结构化对话时间线渲染套件，落地会话顶栏、顶部唯一待介入聚合提醒条、4 档过程展示密度以及块级 Markdown 与词法着色器、多题左右翻页提问卡、双形态审批卡、只读任务清单卡、本轮文件变更卡与向上分页历史锚点加载，同时归口完成历史项 `#281`（顶部提醒条与子代理折叠徽章）、`#287`（只读 `PlanChecklistCard`）与 `#290`（多题 `ElicitationCard`）的前端交付。

## Success Criteria

- **SC1（会话顶栏、顶部唯一聚合提醒条与冷历史向上分页）**：在 `src/workbench/conversation/` 落地会话顶栏（节点状态胶囊、会话标题、分支与增删统计胶囊及点击弹出物理工作区拓扑详情 + Fork 入口、右侧 4 档对话过程展示模式切换 Popover 且接入 LIFO Escape 焦点栈）、对话区顶部唯一聚合提醒条（汇总主会话与嵌套子会话全部未决提问/待审计数，支持 `◀ / ▶` 切换与「定位处理」自动展开祖先子代理并平滑滚动高亮，绝不提供高危盲批按钮），以及顶部 `session_history_page`「加载更早历史轮次」按钮（插入后保持阅读滚动锚点不跳动）和底部悬浮纯「最新输出」回底胶囊。
- **SC2（零 `innerHTML` 块级 Markdown 与过程折叠套件）**：在 `src/components/markdown/` 与 `src/components/timeline/` 落地纯受控原语（绝对禁止反向 `import` 任何 `src/workbench/*` 模块）：纯 AST/Token Markdown 渲染器支持 CRLF 与流式未闭合代码块围栏实时词法着色（覆盖 Shell URL `#`、CSS `#hex`、Python、Rust/TS）与一键复制，危险协议链接一律降级纯文本；标准模式下连续只读检索工具自动折叠为单行摘要组，常规工具输出施加 `196px` 封顶并保留按需 `auriga-blob` 分片拉取全文能力；落地只读 `PlanChecklistCard`（进度条 + 步骤状态，严禁假勾选交互）、本轮变更摘要卡 `TurnFileChangesCard`（对接 `FileDiffPayload` 与审阅回调）以及严格按 `delegationIds` 范围渲染的 `SubagentDelegationCard`（折叠态同步展示子代理待审/待答/运行冒泡徽章，展开态 1:1 复用共用时间线渲染器）。
- **SC3（左右翻页多题提问卡、双形态审批卡、4 档展示密度与非对称消息操作）**：落地 `ElicitationCard`（区分「推荐预选」与「已确认」进度计数、顶栏题号 Tab 与底部上一题/下一题切换、单/多选自由取消最后一项、受 `allowCustomInput` 门控的卡片级补充说明框、提交或跳过后立即终态锁定并支持「全部对照 / 左右翻看」完整回显）；升级 `ApprovalCard`（支持命令与补丁预览双形态、100% 依据服务端 `options` 动态渲染决策按钮并补齐显式「取消本轮」分支、子代理冒泡审批清晰标注来源并支持跳转查看子 Agent）；实现 `expanded / all / compact / zen` 4 档过程展示密度过滤规则（待审、待答、运行中与失败/错误提示在 `zen` 下永不隐藏）；用户气泡保留 `cancelled_queued` 徽章并按 `supportsRevert` 门控「重新编辑」（二次确认明确声明仅回退对话、不改动磁盘文件），已完成助手回复展示模型/`TurnUsage` 统计（及可选运行时耗时）并按 `supportsFork` 门控单条 `Fork`，同时保留 `RawInspector` 入口。
- **SC4（并行零冲突与物理文件隔离边界）**：不修改任何 `crates/*` 与 `generated/contract.ts`，不改写旧 `DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`workbench-store.ts` 及非 `timeline.css` 的既有样式文件，仅通过 `app.tsx` 的 `?conversation-preview=1` 独立预览路由挂接双内核联调验证入口，确保与 `F-03 / F-05 / F-07` 并行零冲突且不依赖后端 `B-05`/`B-06` 完成。
- **SC5（静态安全门禁、单测与双内核全量验收）**：全组件严格零 `innerHTML` 并通过 `styles -> components -> workbench` 单向导入静态扫描；Vitest 覆盖流式未闭合围栏解析、多语言词法着色、提问卡多题校验与已确认计数联动、4 档密度过滤与提醒条/锚点逻辑；Playwright `chromium` + `webkit` 双内核验证顶部提醒条定位、提问卡提交锁定问答回显、子代理冒泡审批裁决及 `390x600` 零溢出，全量既有测试零退化。

## What Changes

- **Rank 2 零 `innerHTML` Markdown 与词法着色原语（`clients/apps/desktop-workbench/src/components/markdown/`）**：
  - 新增 `highlight.ts`、`parser.ts`、`MarkdownContent.tsx`、`index.ts`，提供 CRLF 归一化、流式未闭合 fenced 代码块、4 语言族词法着色、一键复制与危险协议降级纯文本渲染。
- **Rank 2 主/子共用时间线与结构化卡片套件（`clients/apps/desktop-workbench/src/components/timeline/`）**：
  - 新增 `density.ts`（4 档展示密度过滤与紧凑工作流折叠分组）、`PlanChecklistCard.tsx`、`TurnFileChangesCard.tsx`、`elicitation-model.ts`、`ElicitationCard.tsx`；
  - 升级 `TimelineView.tsx`、`MessageCard.tsx`、`ToolCallCard.tsx`、`ReadOnlyToolGroup.tsx`、`ReasoningBlock.tsx`、`ApprovalCard.tsx`、`SubagentDelegationCard.tsx`，保持既有组件导出与 `data-testid` 完全兼容，并在子代理内部 1:1 复用 `TimelineView`。
- **Rank 3 对话画布容器、独占样式与独立验证入口（`clients/apps/desktop-workbench/src/workbench/conversation/`、`src/styles/timeline.css`、`src/app.tsx`）**：
  - 新增 `conversation-model.ts`、`ConversationHeader.tsx`、`PendingAttentionBar.tsx`、`ConversationCanvas.tsx`、`ConversationPreview.tsx`、`index.ts`；
  - 完善预留独占样式 `src/styles/timeline.css`（全部消费 `tokens.css` 三主题语义变量，含 WebKit `min-width: 0; min-height: 0` 溢出防线与窄视口适配）；
  - 在 `src/app.tsx` 新增 `?conversation-preview=1` 独立预览分支供 Playwright 双内核自动化验证。
- **单测与双内核端到端验证资产（`clients/tests/`）**：
  - 新增 `clients/tests/unit/markdown-renderer.test.ts`、`clients/tests/unit/timeline-cards-and-density.test.ts`、`clients/tests/unit/conversation-canvas.test.ts`；
  - 新增 `clients/tests/e2e/conversation-timeline.spec.ts`（Chromium + WebKit 双内核验证 `WKBN-024`）。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 扩展主/子共用结构化对话时间线渲染器、零 `innerHTML` 流式块级 Markdown 词法着色、4 档过程展示密度、多题左右翻页提问卡、双形态审批卡、只读任务清单卡、本轮文件变更卡、会话顶栏与工作区拓扑弹层、顶部唯一待介入聚合提醒条及冷历史滚动锚点分页画布。

## Impact

- 受影响前端源码：`clients/apps/desktop-workbench/src/components/markdown/`（新建）、`clients/apps/desktop-workbench/src/components/timeline/`（新增与升级）、`clients/apps/desktop-workbench/src/workbench/conversation/`（新建）、`clients/apps/desktop-workbench/src/styles/timeline.css`（独占填充）、`clients/apps/desktop-workbench/src/app.tsx`（仅增 `?conversation-preview=1` 分支）。
- 受影响测试资产：`clients/tests/unit/markdown-renderer.test.ts`、`clients/tests/unit/timeline-cards-and-density.test.ts`、`clients/tests/unit/conversation-canvas.test.ts`、`clients/tests/e2e/conversation-timeline.spec.ts`。
- 零修改边界：严禁修改 `crates/*`、`clients/packages/contract-client`、`DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`workbench-store.ts` 及 `tokens.css`/`shell.css`/`sidebar.css`/`composer.css`/`inspector.css`/`settings.css`；不新增第三方依赖。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#312`（`[F-04]`）及归口项 `#281`、`#287`、`#290`、封板原型 [auriga_agent.html](../../../../docs/prototypes/auriga_agent.html) 及已合入 `origin/main` 的前置单 `F-01`（`#318`）、`F-02`（`#325`）、`C-01`（`#317`）、`C-02`（`#319`）；已确认 `origin/main` 的 `contract.ts`、`timeline.ts`、`workbench-store.ts`、`mock-transport.ts`、`icon-paths.ts` 与 `escape-context.tsx` 已完备，无需修改冻结基础层。
- **既有回归兼容性核查**：已核查 [desktop-workbench 长期规格](../../../../openspec/specs/desktop-workbench/spec.md)、[desktop-workbench 长期测试套件](../../../../testing/suites/desktop-workbench/tests.md)（现存 `WKBN-001..WKBN-022`，本次新用例固定编号为 `WKBN-023` 与 `WKBN-024`），以及既有单测 `components-model.test.ts`、`timeline-helpers.test.ts`、`desktop-workbench.spec.ts` 所依赖的全部 `helpers.ts` 导出与 `data-testid` 命名；升级组件均保持既有 Props 默认行为和 `data-testid` 完全兼容。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md)、[前端模块与样式架构](../../../../docs/architecture/frontend/overview.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循 `styles -> components -> workbench` 单向分层与零 `innerHTML` 红线，无需新增术语或 ADR。
