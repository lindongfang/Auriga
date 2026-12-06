# Tasks

## 1. 右侧检视面板、双栏代码/Diff 审阅工作台与子 Agent 弹窗实现

- [x] 1.1 WP1 在 `clients/apps/desktop-workbench/src/styles/inspector.css` 与 `clients/apps/desktop-workbench/src/components/code/` 实现独占检视/弹窗样式及 Rank 2 纯受控代码/Diff 引擎与原语（`diff-engine.ts`、`highlight-segments.ts`、`SourceCodeView.tsx`、`SplitDiffView.tsx`、`CodeSelectionBar.tsx`、`index.ts`），支持 CRLF/枚举归一、前后缀裁剪 + `1_500_000` 预算降级 LCS、行内词级差异、`>5` 行上下文折叠、Unified Diff 快照解析、新版行号 `@relative/path:Lstart-Lend` 校验（拒绝旧版删除行坐标）与零 `innerHTML` 三层高亮渲染，并编写 `clients/tests/unit/code-diff-engine.test.ts`；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 全绿且严守零反向导入
- [x] 1.2 WP2 在 `clients/apps/desktop-workbench/src/workbench/inspector/` 实现 `inspector-model.ts` 与 `InspectorPanel.tsx`（目录树构建与折叠色点聚合、基于 `HostPlatformPort.resolveBlobUrl` 的 `BlobTextLoader`、实时内联/`auriga-blob` 旁路透明加载、不可变 `FileDiffPayload` + `diffBlobId` 快照加载、子代理列表归并、默认「会话变更」/切「工作区文件」与 `truncated == true` 友好提示、刷新、关键字过滤、单击直达审阅窗、行尾 `@` 防冒泡注入输入框芯片及子 Agent 标签页展示），并编写 `clients/tests/unit/workbench-inspector-model.test.ts`；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 全绿
- [x] 1.3 WP3 在 `clients/apps/desktop-workbench/src/workbench/inspector/` 实现 `CodeReviewModal.tsx`、`SubagentWorkbenchModal.tsx` 与 `index.ts`：代码审阅窗顶栏仅保留 `源码`（默认）与 `Split`（无 Unified/还原按钮）、支持变更块跳转、上下文折叠/展开、自动换行、`⌘F`/`Ctrl+F` + `Enter`/`Shift+Enter` 页内搜索、`[`/`]` 切换文件、并发 `AbortController` + `loadSeq` 防竞态、安全拦截与已删切 `Split` 引导、新版行号连选底部胶囊（复制/追问/回填芯片）；子 Agent 窗外壳与代码审阅窗 1:1 统一、复用 `TimelineView`、支持 4 档密度与 `[`/`]` 切换、无独立停止按钮标注随主回合取消、底部工具范围与关联文件胶囊及点击关联文件跳转代码审阅窗后的「返回子 Agent」与 LIFO `Escape` 往返焦点栈；完成判据：`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit` 全绿
- [x] 1.4 WP4 在 `clients/apps/desktop-workbench/src/workbench/inspector/` 实现 `InspectorPreview.tsx`（复用 `WorkbenchShell`、`createWorkbenchStore`、`createMockWorkbenchTransport`、`ConversationCanvas` 与确定性 `MockBlobTextMap` 及快照触发器），在 `clients/apps/desktop-workbench/src/app.tsx` 增量挂载 `?inspector-preview=1` 预览入口（零触碰冻结文件），并编写 Playwright `chromium` + `webkit` 双内核验收套件 `clients/tests/e2e/workbench-inspector.spec.ts`；完成判据：`npm run check:spec` 与 `npm run check:web` 全绿（退出码 `0`）

## 2. 集成验收与交付检视

- [ ] 2.1 WP1 WP2 WP3 WP4 锁定本地分支 `feat/f06-workbench-inspector` 干净的受测集成 `commit SHA`，运行全量规范、静态与双内核验证并交独立 `tester` 与独立 `reviewer` 并行验收与检视收敛；完成判据：必需用例全部通过、高危问题全部闭环且精简验证摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地纯文档提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将 `specs/desktop-workbench/spec.md` 增量合并至 `openspec/specs/desktop-workbench/spec.md` → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-workbench-inspector-f06/` 并补齐内部指向外部相对链接的一层 `../` → ③ 将 `WKBN-025`–`WKBN-027` 合入 `testing/suites/desktop-workbench/tests.md` 并追加 `Source definitions`、更新 `Stable IDs` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿（不直接推送 `main`）。
