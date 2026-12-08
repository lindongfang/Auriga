# Plan

## Execution Model

- 执行：主执行者负责完成 `WP1`（前端纯模型、受控弹窗、右栏与命令中心入口、根装配、`mock-transport` 增强及单测/双内核 E2E），完成后提交干净集成快照 `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`）；由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行执行 `WP2` 验收与检视。
- 隔离：当前在分支 `issue352_auriga` 工作（已快进同步 `origin/main`），严禁 `rebase` 改写历史或直接推送 `main`。
- 门禁：两道独立门禁——① 编码前门禁（`verify-suite.mjs --change workbench-session-review-352` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并达成 `passed`）；② 集成交付门禁（绑定受测集成 `commit SHA` 由独立 `tester` 与 `reviewer` 并行验收与收敛检视）。

## Parallel Assessment

- `WP1` 全部改动均位于 `clients/` 工作区，文件之间存在紧密类型联动，在同一会话顺序实现并完成本地全量检验后锁定 `commit SHA`；`WP2` 交由独立 `tester` 与 `reviewer` 并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地 `session-review-model.ts`、`SessionReviewModal.tsx`、`InspectorPanel.tsx` 与 `CommandCenterModal.tsx` 双入口、`DesktopWorkbenchApp.tsx` 装配、`sidebar.css`/`inspector.css` 样式、`mock-transport.ts` 增强及 `workbench-session-review.test.ts` / `workbench-session-review.spec.ts`（覆盖 `WKBN-044`） | none | coder | `clients/apps/desktop-workbench/src/**`, `clients/tests/unit/workbench-session-review.test.ts`, `clients/tests/e2e/workbench-session-review.spec.ts` | 完整前端实现与双内核自动化测试 | `npm --prefix clients run test:unit`、`npm run check:web`、`npm run check:spec` |
| WP2 | 针对锁定集成 `commit SHA` 执行独立 `tester` 验收与独立 `reviewer` 交付检视并达成门禁闭环 | WP1 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/workbench-session-review-352/`（门禁通过后在纯文档提交回填 `plan.md`/`tasks.md` 并执行归档四步） | `plan.md` 门禁状态与 `## Verification Results` 摘要及归档后长期规格/套件同步 | `node testing/suites/verify-suite.mjs --change workbench-session-review-352`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 提交干净的集成快照 `commit SHA` 作为独立验收与审查基线 | `npm run check:spec && npm run check:web` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA` 完成独立验收与交付审查后方可归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change workbench-session-review-352` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物、全部长期套件、相对链接与映射覆盖率 100%，退出码 `0` |
| PV2 | `npm run check:web`（仓库根目录，确认 `127.0.0.1:4173` 空闲） | TS 严格检查、ESLint（含 `eslint-plugin-solid`）、边界扫描、全量 Vitest 单测、`vite build` 与 Playwright `chromium` + `webkit` 双内核全量 E2E 全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（产物与用例靶向审阅） | 独立 `reviewer`（不继承起草/开发对话） | `[Lens-Frontend]` `[Lens-Contract]` `[Lens-Security]`：核查 6 份产物一致性、`ReviewTargetWire` 类型映射、`AccessScope` 与控制面互斥门控、`@kobalte/core/dialog` + `EscapeStack` 及五道样式防线 | `verify-suite.mjs --change workbench-session-review-352` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | R1 clean-pass：独立 `reviewer`（会话 `cc4d89b9-49d4-4b9b-8e09-e6cb43f7b221`）核查 6 份产物及契约/控制面/前端源码，0 blocker / 0 major（3 项非阻断提醒：使用 `assistant_message`、省略空 `commit.title`、切换会话同步关闭弹窗） |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Contract]` `[Lens-Security]`：核查受测 `commit SHA` 实际代码变更、SolidJS 信号追踪与无解构 `props`、零 `innerHTML` / 零原生 `<select>`、四类目标校验与双内核测试断言真伪 | 独立 `tester` 全部必测用例通过且审查收敛 `passed` | passed | 受测 commit `48d67f633c6e03cc8e224fce135f031cdee01e52`：独立 `tester`（`72a16c2e-076a-4f1b-b529-c30f66e6d602`）全量通过，独立 `reviewer`（`29cc98b2-44c3-4b31-8c6a-8939b7fab3e3`）R1 clean-pass（0 blocker / 0 major / 0 minor） |

## Main E2E

```yaml
mode: required
```

- 端到端链路与真实/替身边界：
  - **桌面前端双内核端到端（`WKBN-044`）**：在 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 双视口）使用受控 `mock-transport` 环境演练 `supportsReview: true` 会话从右栏与 `⌘K` 打开 `SessionReviewModal`、四类 `ReviewTargetWire` 提交、主时间线流式文本与 `FileDiff` 渲染、互斥禁用态，以及 `supportsReview: false` / `remote_notifier` / 外部预览 / 已归档 / 离线节点隐藏门控；真实 Rust 后端 `session_review` 控制面与驱动链路已由既有 `session-execution` 套件覆盖，本变更前端不跨入 Rust 后端。

## Risks

- [并行工作树复用 `127.0.0.1:4173` 端口导致 Playwright E2E 命中其他分支 Vite 服务] → 运行 `npm run check:web` 前核对 `4173` 端口空闲。
- [`sess-alpha` 默认夹具带有 `pendingApprovals: 4` 导致与既有单测互斥逻辑冲突] → `mock-transport.ts` 保持兼容 `workbench-store.test.ts` L973，前端 UI 严格拦截待决审批并在 E2E 中以无待决空闲 Codex 会话测试完整提交闭环。

## Handoff

- 分支：`issue352_auriga`，基于 `origin/main`（`06714df9`）快进对齐；编码前门禁通过后实施 `WP1` 并交独立 `tester` 与 `reviewer` 并行验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 独立 `tester`（会话 `72a16c2e-076a-4f1b-b529-c30f66e6d602`）已完成集成快照 `48d67f633c6e03cc8e224fce135f031cdee01e52` 的全量验收，原始日志保存于 `testing/runs/workbench-session-review-352/`：
  - `WKBN-044`（`node testing/suites/verify-suite.mjs --change workbench-session-review-352`）：通过（`implementation-ready, 1 cases`，日志 `01-verify-suite.log`）。
  - `npm run check:spec`：通过（13 active items、50 archived items、12 durable suites 292 cases / 240/240 scenarios mapped，日志 `02-check-spec.log`）。
  - `npm run check:web`：通过（`check:static` 10/10 边界扫描通过；`vitest run` 23 文件 148 用例通过；`vite build` 2.53s；Playwright `chromium` + `webkit` 双内核 60/60 E2E 通过，含 `workbench-session-review.spec.ts` 双内核双视口零溢出与零控制台错误，日志 `03-check-web.log`）。
  - 边界与限制：前端 E2E 在受控内存 `mock-transport` 下执行（Rust 后端由既有 `session-execution` 套件覆盖，本变更未改动 Rust）；Linux / macOS 三平台 CI 矩阵由远端工作流补充验证（本地 `not-run`）。
