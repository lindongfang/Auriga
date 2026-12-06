# Tasks

## 1. 主/子共用对话时间线、4 档过程展示密度与卡片套件实现

- [x] 1.1 WP1 在 `clients/apps/desktop-workbench/src/components/markdown/` 实现零 `innerHTML` 块级 Markdown 解析器与 4 语言族词法着色器（`highlight.ts`、`parser.ts`、`MarkdownContent.tsx`、`index.ts`），支持 CRLF 归一化、流式未闭合代码块实时着色、Shell URL `#` / CSS `#hex` / Python / Rust-TS 高亮、一键复制与危险协议纯文本降级，并编写 `clients/tests/unit/markdown-renderer.test.ts`；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 全绿且严守零反向导入
- [x] 1.2 WP2 在 `clients/apps/desktop-workbench/src/components/timeline/` 实现 `density.ts`（4 档展示密度与 `zen` 保底规则）、只读 `PlanChecklistCard.tsx`、`TurnFileChangesCard.tsx`、`elicitation-model.ts` 与左右翻页多题 `ElicitationCard.tsx`，并向后兼容升级 `ApprovalCard.tsx`（命令/补丁双形态与来源跳转）、`MessageCard.tsx`（`cancelled_queued` 徽章、`supportsRevert` 二次确认、`TurnUsage`/`supportsFork`/`RawInspector` 入口）、`ToolCallCard.tsx`（`196px` 封顶与 `auriga-blob` 分片）、`ReadOnlyToolGroup.tsx`、`ReasoningBlock.tsx`、`SubagentDelegationCard.tsx`（冒泡徽章与 1:1 复用 `TimelineView`）与 `TimelineView.tsx`，编写 `clients/tests/unit/timeline-cards-and-density.test.ts`；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 全绿且既有入口与单测零退化
- [x] 1.3 WP3 在 `clients/apps/desktop-workbench/src/workbench/conversation/` 实现 `conversation-model.ts`、`ConversationHeader.tsx`（工作区拓扑弹层与 4 档密度切换接入 LIFO `Escape` 焦点栈）、`PendingAttentionBar.tsx`（唯一顶部聚合提醒条且无盲批按钮）、`ConversationCanvas.tsx`（向上分页锚点保真、平滑定位展开祖先子代理与回底胶囊）与 `ConversationPreview.tsx`，独占完善 `clients/apps/desktop-workbench/src/styles/timeline.css` 并在 `clients/apps/desktop-workbench/src/app.tsx` 接入 `?conversation-preview=1` 预览入口，编写 `clients/tests/unit/conversation-canvas.test.ts` 与 Playwright 双内核 `clients/tests/e2e/conversation-timeline.spec.ts`；完成判据：`npm run check:spec` 与 `npm run check:web` 全绿（退出码 `0`）

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定本地分支 `feat/f04-conversation-timeline` 干净的受测集成 `commit SHA`，运行全量规范、静态与双内核验证并交独立 `openspec-tester` 与独立 `openspec-reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将 `specs/desktop-workbench/spec.md` 增量合并至 `openspec/specs/desktop-workbench/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-workbench-timeline-f04/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `WKBN-023`、`WKBN-024` 合入 `testing/suites/desktop-workbench/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不直接推送 `main`）。
