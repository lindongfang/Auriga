# Plan

## Execution Model

- 执行：主协调者统筹；由不继承编码对话的独立 `openspec-tester` 起草 `tests.md`；过编码前门禁后，按 `WP1 → WP2 → WP3` 串行实施并完成自测；锁定本地功能分支 `feat/f04-conversation-timeline` 干净 Git `commit SHA` 后，交由不继承开发对话的独立 `openspec-tester` 与独立 `openspec-reviewer` 针对同一 `commit SHA` 并行验收与检视。
- 隔离：全部修改与检查均在隔离工作树 `C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue312_auriga_progress`（分支 `feat/f04-conversation-timeline`）内完成；严禁触碰 `crates/*`、`generated/contract.ts`、`DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx`、`WorkbenchShellPreview.tsx`、`workbench-store.ts` 及非 `timeline.css` 样式文件；未获用户明确要求严禁 `git push`。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change workbench-timeline-f04` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净受测 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`src/components/markdown/` 零 `innerHTML` 块级 Markdown 与 4 语言族词法着色原语）为 `WP2`（`src/components/timeline/` `MessageCard` 渲染及卡片套件升级）的前置基础；`WP3`（`src/workbench/conversation/` 画布容器、独占样式 `timeline.css`、`app.tsx` 预览分支与双内核 E2E）依赖 `WP1` 与 `WP2`，故按 `WP1 → WP2 → WP3` 串行推进。
- 集成门禁阶段由独立 `openspec-tester` 与 `openspec-reviewer` 针对同一锁定 `commit SHA` 并行验收与只读检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 构建 Rank 2 零 `innerHTML` 块级 Markdown 与流式词法着色渲染器及单测（覆盖 `WKBN-023` Markdown 部分） | none | openspec-coder | `clients/apps/desktop-workbench/src/components/markdown/highlight.ts`, `clients/apps/desktop-workbench/src/components/markdown/parser.ts`, `clients/apps/desktop-workbench/src/components/markdown/MarkdownContent.tsx`, `clients/apps/desktop-workbench/src/components/markdown/index.ts`, `clients/tests/unit/markdown-renderer.test.ts` | CRLF 归一化、流式未闭合代码块实时着色、Shell URL `#`/CSS `#hex`/Python/Rust-TS 词法分析、一键复制、危险协议纯文本降级及 `markdown-renderer.test.ts` | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP2 | 构建与升级 Rank 2 主/子共用时间线、4 档展示密度与提问/审批/清单/变更卡片套件（覆盖 `WKBN-023` 卡片与密度部分） | WP1 | openspec-coder | `clients/apps/desktop-workbench/src/components/timeline/density.ts`, `clients/apps/desktop-workbench/src/components/timeline/PlanChecklistCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/TurnFileChangesCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/elicitation-model.ts`, `clients/apps/desktop-workbench/src/components/timeline/ElicitationCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/ApprovalCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/MessageCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/ToolCallCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/ReadOnlyToolGroup.tsx`, `clients/apps/desktop-workbench/src/components/timeline/ReasoningBlock.tsx`, `clients/apps/desktop-workbench/src/components/timeline/SubagentDelegationCard.tsx`, `clients/apps/desktop-workbench/src/components/timeline/TimelineView.tsx`, `clients/tests/unit/timeline-cards-and-density.test.ts` | `expanded`/`all`/`compact`/`zen` 过滤与保底规则、只读 `PlanChecklistCard`、`TurnFileChangesCard`、左右翻页多题 `ElicitationCard`、双形态 `ApprovalCard`、`196px` 封顶、`SubagentDelegationCard` 冒泡徽章与 1:1 复用 `TimelineView`、非对称气泡操作与向后兼容契约 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP3 | 构建 Rank 3 对话画布容器、独占样式 `timeline.css`、`?conversation-preview=1` 独立预览入口与双内核 E2E 验证闭环（覆盖 `WKBN-023` 画布部分及 `WKBN-024`） | WP1, WP2 | openspec-coder | `clients/apps/desktop-workbench/src/workbench/conversation/conversation-model.ts`, `clients/apps/desktop-workbench/src/workbench/conversation/ConversationHeader.tsx`, `clients/apps/desktop-workbench/src/workbench/conversation/PendingAttentionBar.tsx`, `clients/apps/desktop-workbench/src/workbench/conversation/ConversationCanvas.tsx`, `clients/apps/desktop-workbench/src/workbench/conversation/ConversationPreview.tsx`, `clients/apps/desktop-workbench/src/workbench/conversation/index.ts`, `clients/apps/desktop-workbench/src/styles/timeline.css`, `clients/apps/desktop-workbench/src/app.tsx`, `clients/tests/unit/conversation-canvas.test.ts`, `clients/tests/e2e/conversation-timeline.spec.ts` | 会话顶栏（拓扑弹层与 4 档密度接入 `Escape` 焦点栈）、顶部唯一待介入聚合提醒条定位、向上分页滚动锚点保持、底部「最新输出」胶囊、三主题/窄视口 `timeline.css` 及 `conversation-canvas.test.ts` 与双内核 `conversation-timeline.spec.ts` | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立 Rank 2 零 `innerHTML` Markdown 与词法着色原语基础 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 2 | WP2 | 基于 `WP1` 原语构建主/子共用时间线、4 档密度与卡片套件 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 3 | WP3 | 接入 Rank 3 对话画布、独占样式、`?conversation-preview=1` 预览与双内核全量回归 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change workbench-timeline-f04 && npm run check:spec`（工作树根目录） | OpenSpec 变更产物结构、`tests.md` 100% 映射及长期规格完整性校验通过（退出码 `0`） |
| PV2 | `npm --prefix clients run check:static && npm --prefix clients run test:unit`（工作树根目录，覆盖 `WKBN-023`） | TypeScript 严格检查、`eslint`（`eslint-plugin-solid`）、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`（零 `innerHTML` / 严守单向分层）与全量 Vitest 单测通过（退出码 `0`） |
| PV3 | `npm run check:web`（工作树根目录，覆盖 `WKBN-023` 与 `WKBN-024`） | 全量静态检查 + 单测 + Vite 生产构建 + Playwright `chromium` 与 `webkit` 双内核 E2E（含 `/?conversation-preview=1` 全部新场景、`390x600` 零溢出及全部既有 E2E 零退化）全绿通过（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks`） | 独立 `openspec-reviewer` (R2) | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]`：单向分层红线、零 `innerHTML` 与危险协议降级、4 档密度与 `zen` 保底规则、多题 `ElicitationCard` 状态机、向后兼容契约与 `tests.md` 防假阳性 | 全部有效 `blocker`/`major` 问题按两步收敛闭环 | passed | R1 (96d0b739, F04-R1-01..04 closed) -> R2 (clean-pass) |
| 集成交付门禁（绑定受测集成 `commit SHA`） | 独立 `openspec-reviewer` (R1) | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]`：`git diff` 隔离边界（零触碰冻结文件）、零 `innerHTML`、SolidJS 信号追踪与无 `props` 解构、`WKWebView` 溢出防线、双内核 E2E 断言真伪 | 全部有效高危问题达成两步收敛闭环 | passed | `R1 (66360906, 0 blocker / 0 major; F04-ID-R1-01..03 closed) -> passed on 7361653e29fa861d67cf63cbd604df9acf5b45b9` |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：通过 Vite Preview 静态服务在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核运行全部客户端端到端套件（覆盖新增 `/?conversation-preview=1` 独立画布预览页及既有 `/?smoke=1`、`/?shell-preview=1` 与 `/` 全回归）；测试全程在浏览器沙箱内存 `MockTransport` 下运行，无本机数据库或外部进程写入，测试退出时自动回收页面与服务进程。

## Risks

- 新增组件可选 Props 触及 `exactOptionalPropertyTypes: true` 严格检查导致类型报错 → 所有新增可选字段显式标注 `| undefined` 并在每个 WP 后跑 `npm --prefix clients run check:static` 验证。
- `WKWebView` / WebKit 下长代码块或长路径在 `390x600` 窄视口下发生撑破溢出 → 对所有 Flex/Grid 容器及卡片声明 `min-width: 0; min-height: 0; max-width: 100%` 并在 `webkit` `390x600` 实测 `scrollWidth <= clientWidth`。
- 升级既有 `MessageCard`/`ApprovalCard`/`SubagentDelegationCard`/`TimelineView` 破坏原有 `DesktopWorkbenchApp.tsx` 或既有单测/E2E → 完整保留既有导出符号、默认回调签名与全部既有 `data-testid`，并以全量 `npm run check:web` 验证零退化。

## Handoff

- 分支：`feat/f04-conversation-timeline`（位于隔离工作树 `C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue312_auriga_progress`，基于 `origin/main` `33b5616d1c76c797327b8e2e0a9a568aafce21fb`）。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `openspec-tester` 与 `openspec-reviewer` 并行验收与检视；原始日志写入被忽略的 `testing/runs/workbench-timeline-f04/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F04-R1-01 | R1 pre-code reviewer (`96d0b739`) | major | working-tree | 冻结契约不含耗时字段，spec 强制要求助手气泡展示「耗时」与事实冲突，且未说明模型与 `TurnUsage` 归并真源 | working-tree (pre-code) | closed | 已核验 `proposal.md`、`specs/`、`design.md` 与 `tests.md` 修复闭环，进入 R2 |
| F04-R1-02 | R1 pre-code reviewer (`96d0b739`) | major | working-tree | `collectSessionTreePendingGates` 仅扫描已加载子时间线，折叠态未预拉取子/孙代理历史导致顶部提醒条与冒泡徽章数据断层 | working-tree (pre-code) | closed | 已核验 `design.md` 与 `tests.md` 折叠态静默预拉取与递归冒泡兜底契约闭环，进入 R2 |
| F04-R1-03 | R1 pre-code reviewer (`96d0b739`) | minor | working-tree | `tests.md` 误写 `"error"` `TimelineItemKind` | working-tree (pre-code) | closed | 已核验修订为失败 `tool_call` 与 `kind: "unknown"` 错误提示 |
| F04-R1-04 | R1 pre-code reviewer (`96d0b739`) | minor | working-tree | `ElicitationCard` 单题推荐预选提交边界与嵌套 `TimelineView` `testId`/回调透传待明确 | working-tree (pre-code) | closed | 已核验 `design.md` 与 `tests.md` 单题预选放行、`testId` 隔离与回调透传设计 |
| F04-ID-R1-01 | R1 integration reviewer (`66360906`) | minor | `0a2288e44b1a46207753a4a3910fdb69305dc5be` | `expanded` 展示密度逻辑完整，但单测与 E2E 未显式点击断言 `expanded` 模式 | `7361653e29fa861d67cf63cbd604df9acf5b45b9` | closed | 已在 `timeline-cards-and-density.test.ts` 与 `conversation-timeline.spec.ts` 补齐 `expanded` 断言；原 R1 reviewer (`66360906`) 核验关闭 |
| F04-ID-R1-02 | R1 integration reviewer (`66360906`) | minor | `0a2288e44b1a46207753a4a3910fdb69305dc5be` | `TimelineView.tsx` `showIcons` 局部快照及 `compact_work_fold` 图标门控、`zen` 下内联 `item.turnUsage` 防御补充 | `7361653e29fa861d67cf63cbd604df9acf5b45b9` | closed | 已改为访问器函数、补齐折叠条图标门控及 `zen` 显式传 `null`；原 R1 reviewer (`66360906`) 核验关闭 |
| F04-ID-R1-03 | R1 integration reviewer (`66360906`) | minor | `0a2288e44b1a46207753a4a3910fdb69305dc5be` | `ToolCallCard.tsx` `display` 单次渲染重复计算 | `7361653e29fa861d67cf63cbd604df9acf5b45b9` | closed | 已改用 `createMemo(() => buildToolCardDisplay(props.item))` 缓存；原 R1 reviewer (`66360906`) 核验关闭 |

## Verification Results

- `WKBN-023`：`passed`（受测 commit `7361653e29fa861d67cf63cbd604df9acf5b45b9`：`npm run check:spec` 13 active + 31 archived + 12 durable suites 199/199 scenarios 全通过，日志 `testing/runs/workbench-timeline-f04/check-spec-retest.log`；`npm --prefix clients run check:static` 零错误通过，含 `tsc`、`eslint-plugin-solid` 及 `security-boundaries.test.mjs` 9 项 + `workspace-boundaries.test.mjs` 1 项共 10/10 通过，日志 `testing/runs/workbench-timeline-f04/check-static-retest.log`；`npm --prefix clients run test:unit` Vitest 15 文件 74/74 用例全通过，耗时 554ms、零跳过，含 `markdown-renderer.test.ts` 5 项、`timeline-cards-and-density.test.ts` 3 项、`conversation-canvas.test.ts` 3 项及既有 12 文件 63 项全绿，日志 `testing/runs/workbench-timeline-f04/test-unit-retest.log`）
- `WKBN-024`：`passed`（受测 commit `7361653e29fa861d67cf63cbd604df9acf5b45b9`：`npm --prefix clients run build` 144 模块生产构建通过，日志 `testing/runs/workbench-timeline-f04/vite-build-retest.log`；隔离端口 `4174` `--workers=4` 运行全量 Playwright `chromium` + `webkit` 双内核 E2E `40/40 passed`（46.9s，零重试、零跳过），其中 `WKBN-024` 在 `chromium` 2.1s、`webkit` 6.1s 一次通过，日志 `testing/runs/workbench-timeline-f04/playwright-e2e-retest.log`；另保留初测 `0a2288e4` 原始日志 `playwright-e2e.log` 与 `playwright-e2e-workers4.log`）
- Linux `WebKitGTK` / macOS `WKWebView` 原生桌面壳构建：`not-run`（当前为 Windows 环境，交由 GitHub Actions 跨平台矩阵覆盖）
