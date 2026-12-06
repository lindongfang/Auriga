# Plan

## Execution Model

- 执行：主协调者统筹；由不继承开发对话的独立 `openspec-tester` 起草 `tests.md`；过编码前门禁后，由独立 `openspec-coder` 按 `WP1 → WP2 → WP3` 串行实施并完成自测；锁定本地功能分支 `feat/f02-workbench-store` 干净 Git `commit SHA` 后，交由不继承开发对话的独立 `openspec-tester` 与独立 `openspec-reviewer` 针对同一 `commit SHA` 并行门禁。
- 隔离：全部修改与检查均在隔离工作树 `D:\Project\Auriga\.worktrees\f02-workbench-store`（分支 `feat/f02-workbench-store`）内完成，严禁修改主工作区、严禁触碰 `crates/*`、严禁修改旧 `DesktopWorkbenchApp.tsx`，未获用户明确要求严禁 `git push`。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change workbench-store-f02` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Contract]` `[Lens-Frontend]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净受测 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`timeline.ts` 全字段投影、整树门禁聚合与既有手写字面量补齐）为 `WP2`（`workbench-store.ts` 状态机、防跳台、复合键草稿/租约隔离与外部预览槽位）的前置类型与函数真源；`WP3`（`mock-transport.ts` 夹具完善、`workbench-store.test.ts` 全量单测与 `WKBN-004` 子会话展开对齐）依赖 `WP1` 与 `WP2`，故按 `WP1 → WP2 → WP3` 串行推进。
- 集成门禁阶段由独立 `openspec-tester` 与 `openspec-reviewer` 针对同一锁定 `commit SHA` 并行只读/隔离执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 补齐 `@auriga/contract-client` 六大时间线结构化字段投影与主子会话树待决门禁聚合冒泡（覆盖 `WKBN-021`） | none | openspec-coder | `clients/packages/contract-client/src/timeline.ts`, `clients/apps/desktop-workbench/src/workbench/layout/WorkbenchShellPreview.tsx`, `clients/tests/unit/contract-client-timeline-recovery.test.ts`, `clients/tests/unit/timeline-helpers.test.ts`, `clients/tests/unit/workbench-ops-inspector.test.ts` | `ProjectedTimelineItem` 六字段透传与单调保真、`collectSessionTreePendingGates` 整树去重冒泡及对应单测、既有字面量兼容补齐 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP2 | 实现 `workbench-store.ts` 活跃回合状态机、防跳台守卫、复合键草稿/引用/附件隔离与四类 `blob_lease_release` 及零落库外部预览槽位（覆盖 `WKBN-022` 状态存储部分） | WP1 | openspec-coder | `clients/apps/desktop-workbench/src/workbench/workbench-store.ts` | `MutableTimelineItem` 同步、`hasLiveRunningWork` / `isThreadBlockedOnUser` / `computeThreadLifecycleStatus`、`canKeepActiveThreadPinned` / `applySidebarFilter`、`composerDraftsByKey` 隔离与四类租约释放、`externalPreviewThread` 内存槽位 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP3 | 修正 `mock-transport.ts` 子/孙审批夹具并补齐全部 `C-01`/`C-02` 确定性响应，补全 Store/Mock 单测并对齐 `WKBN-004` E2E（覆盖 `WKBN-022` 及既有全回归） | WP1, WP2 | openspec-coder | `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/tests/unit/workbench-store.test.ts`, `clients/tests/e2e/desktop-workbench.spec.ts` | `alpha-appr-sub` 移入 `sub1Page0` + `appr-grandchild-1` 孙会话审批、全量新契约本机/远程 Mock、`workbench-store.test.ts` 全套单测及 `WKBN-004` 子会话展开前置点击 | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立 `@auriga/contract-client` 六字段投影与整树门禁聚合基础契约 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 2 | WP2 | 基于 `WP1` 投影模型构建多节点工作台 Store 状态机、防跳台与草稿租约隔离 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 3 | WP3 | 完善 `mock-transport.ts` 夹具、全套 Vitest 单测及对齐双内核 E2E 验证闭环 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change workbench-store-f02 && npm run check:spec`（工作树 `D:\Project\Auriga\.worktrees\f02-workbench-store`） | OpenSpec 变更产物结构、4 列需求映射覆盖率与长期套件一致性 100% 通过（退出码 `0`） |
| PV2 | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build && npm --prefix clients run test:e2e -- --workers=4`（工作树 `D:\Project\Auriga\.worktrees\f02-workbench-store`） | 覆盖 `WKBN-021`、`WKBN-022` 与 `WKBN-001`..`WKBN-020` 全套回归：`check:static`（TS 全量构建、`eslint-plugin-solid`、工作区与安全边界）、Vitest 全套 Node 单测、Vite 生产构建及 Playwright `chromium` + `webkit` 双内核 E2E 全部通过（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `openspec-reviewer`（不继承开发/测试对话） | `[Lens-Contract]` `[Lens-Frontend]` `[Lens-Security]`：六字段可空与 `exactOptionalPropertyTypes` 兼容、整树聚合按 `lastItemEventSeq` 去重与环引用防御、状态机无死锁与防跳台解耦、四类 `blob_lease_release` 跨节点正确性与异常隔离、零落库外部预览及 `WKBN-004` 兼容性与零修改旧 `DesktopWorkbenchApp.tsx` | `verify-suite.mjs --change workbench-store-f02` 与 `npm run check:spec` 通过，且达成 R1/R2 收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 `F02-PC-R1-01`–`04` 已修复并由原 R1 reviewer (`789362f8`) 核验关闭；R2 冷启动收敛审 (`20d383b4`) `0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `openspec-reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Frontend]` `[Lens-Security]`：核查 `origin/main..<tested-sha>` 全量 diff、写范围边界（零 `crates/*`、零修改 `DesktopWorkbenchApp.tsx`）、`@auriga/contract-client` 纯 `ES2023` 零 DOM 约束、状态机/租约/冒泡实现与测试断言防假阳性 | 全部有效高危问题达成两步收敛闭环 | passed | `R1 -> R2 (clean-pass) on 5d261d5789b9f3219cefe532e4804e863c281a26`：R1 `F02-ID-R1-01`–`02` 已于 `5d261d57` 修复并由原 R1 reviewer (`f91ae6d8`) 核验关闭；R2 冷启动收敛审 (`dc2544fb`) `0 findings / passed` |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：通过 Vite Preview 静态服务在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核运行全部客户端端到端套件（覆盖 `/` 正式工作台、`/?smoke=1` 与 `/?shell-preview=1`，含修订后的 `WKBN-004` 子会话展开前置交互）；测试全程在浏览器沙箱内存 mock 传输下运行，无本机数据库或外部进程写入，测试退出时自动回收页面与服务进程。

## Risks

- 修改 `ProjectedTimelineItem` 新增 6 个必填可空字段会导致既有的静态字面量测试/预览样例编译失败 → 在 `WP1` 中同步为检索确认的 4 处字面量位置补齐 `null` 字段并以 `check:static` 兜底验证。
- 修正 `mock-transport.ts` 中 `alpha-appr-sub` 外层 `subagentSessionId` 后，旧版 `DesktopWorkbenchApp.tsx` 需展开 `sub-sec-1` 才会渲染 `appr-sub-2` → 在 `WP3` 中同步为 `WKBN-004` 增加先点击 `subagent-toggle-sub-sec-1` 的一步展开，避免触碰旧 `DesktopWorkbenchApp.tsx`。
- 旧入口 `DesktopWorkbenchApp.tsx` 与新版 Store 过渡期共存，存在移除附件重复触发 `blob_lease_release` 风险 → Store 仅在显式注入 `releaseBlobLease` 回调时发指令，不向未注入回调的旧调用方自动发包。

## Handoff

- 分支：`feat/f02-workbench-store`（位于隔离工作树 `D:\Project\Auriga\.worktrees\f02-workbench-store`，基于 `origin/main` `333fd782`）。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `openspec-tester` 与 `openspec-reviewer` 并行验收与检视；原始日志写入被忽略的 `testing/runs/workbench-store-f02/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F02-PC-R1-01 | R1 pre-code reviewer (`789362f8`) | major | working-tree | `workspace_read_file` 单文件 `> 512 KiB` 超限应按 `WorkspaceReadFileResult` 返回 `exceedsSizeLimit: true`（`content: null`, `contentBlobId: null`），而非命令级拒绝；需同步明确 `includeBase` 下 `> 128 KiB` 双 Blob 旁路语义 | working-tree (pre-code) | closed | 已同步更新 `spec.md`/`design.md`/`tests.md`，原 R1 reviewer (`789362f8`) 核验关闭 |
| F02-PC-R1-02 | R1 pre-code reviewer (`789362f8`) | major | working-tree | `tests.md` 与 `design.md` 混列仅本机管理指令（`host_concurrency_update` / `pairing_request_decide`）至远程通道测试且缺失新指令权限负向矩阵断言 | working-tree (pre-code) | closed | 已在 `spec.md`/`design.md`/`tests.md` 拆分会话与本机管理权限矩阵，原 R1 reviewer (`789362f8`) 核验关闭 |
| F02-PC-R1-03 | R1 pre-code reviewer (`789362f8`) | minor | working-tree | `canKeepActiveThreadPinned` 签名缺少 `sessionNodeId` 参数以核对 `nodeScope` | working-tree (pre-code) | closed | 已补充 `sessionNodeId` 入参及对应测试断言，原 R1 reviewer (`789362f8`) 核验关闭 |
| F02-PC-R1-04 | R1 pre-code reviewer (`789362f8`) | minor | working-tree | `adoptExternalPreviewThread` 的 `ext::` 草稿键迁移清理及 `disconnectRemoteNode` 清理外部预览槽位细节未显式收口 | working-tree (pre-code) | closed | 已明确迁入删除 `ext::` 键与节点断开置空外部预览槽位，原 R1 reviewer (`789362f8`) 核验关闭 |
| F02-ID-R1-01 | R1 integration reviewer (`f91ae6d8`) | major | `df5141476c4ad3bc5f22c4d0b4f31b952a31eb7d` | `workbench-store.ts` 将 `summary.pendingApprovals > 0` 绑定在 `!hasLoadedTimelineContent(timeline)` 上，导致主时间线已加载但折叠子/孙会话未加载时漏判 `"approval"` 与阻塞状态 | `5d261d5789b9f3219cefe532e4804e863c281a26` | closed | 已移除 `hasLoadedTimelineContent` 抑制并在 `workbench-store.test.ts` 补齐折叠子会话待审回归断言；原 R1 reviewer (`f91ae6d8`) 核验关闭，R2 (`dc2544fb`) clean-pass |
| F02-ID-R1-02 | R1 integration reviewer (`f91ae6d8`) | minor | `df5141476c4ad3bc5f22c4d0b4f31b952a31eb7d` | `mock-transport.ts` `workspace_read_file` 超限判定未对称校验 `includeBase` 的 `baseByteLen > 524288`；`workbench-store.test.ts` `subscribeStream` 可显式传 `<TimelineDelta>` 去除 `frame as never` | `5d261d5789b9f3219cefe532e4804e863c281a26` | closed | 已补齐 `includeBase` 对称超限校验与泛型显式标注；原 R1 reviewer (`f91ae6d8`) 核验关闭，R2 (`dc2544fb`) clean-pass |

## Verification Results

- 受测版本：`5d261d5789b9f3219cefe532e4804e863c281a26`
- 执行者与环境：独立 `openspec-tester` (`1d53e83b`)，Windows 本地隔离工作树 `D:\Project\Auriga\.worktrees\f02-workbench-store`，原始运行日志位于 `testing/runs/workbench-store-f02/`（`00-verify-suite.log` 至 `05-test-e2e.log`）
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change workbench-store-f02` -> exit `0`（`implementation-ready`, `2 cases`）
  - `npm run check:spec` -> exit `0`（`13 passed`, `28 passed`, `12 durable suite(s) (236 cases, 188/188 scenarios mapped)`）
  - `npm --prefix clients run check:static` -> exit `0`（`tsc` + `eslint` + 工作区/安全边界 `10/10 pass`）
  - `npm --prefix clients run test:unit` -> exit `0`（Vitest `12 passed (12)` files, `63 passed (63)` tests, `0 skipped`）
  - `npm --prefix clients run build` -> exit `0`（`vite build`, `131 modules transformed`）
  - `npm --prefix clients run test:e2e -- --workers=4` -> exit `0`（Playwright `38 passed`：`chromium` 19 + `webkit` 19, `0 failed, 0 skipped`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-021 | 独立 `openspec-tester` (`1d53e83b`) | `5d261d5789b9f3219cefe532e4804e863c281a26` | passed | 详见 `testing/runs/workbench-store-f02/02-check-static.log` 与 `03-test-unit.log`（六字段投影与显式 `null` 保护、主/子/孙全树去重冒泡与环引用防御全绿）；纯 Node/静态验证 |
| WKBN-022 | 独立 `openspec-tester` (`1d53e83b`) | `5d261d5789b9f3219cefe532e4804e863c281a26` | passed | 详见 `testing/runs/workbench-store-f02/02-check-static.log`、`03-test-unit.log` 与 `05-test-e2e.log`（状态机闭环含折叠子会话审批回退、防跳台、复合键隔离与四类租约异常隔离、零落库外部预览、`mock-transport` 权限矩阵与双内核 38/38 全绿）；Linux/macOS 真机交 CI 矩阵 |

- 未执行项与已知限制：`not-run` 项为 Linux（`WebKitGTK`）与 macOS（`WKWebView`）物理宿主机实测（交 GitHub Actions 三平台矩阵）以及 Rust（`crates/*`）测试与真实后端联动（本变更相对基线 `333fd782` 零修改 `crates/*` 与 `generated/contract.ts`，双内核 E2E 由确定性内存 `mock-transport.ts` 驱动）。
- 问题关闭依据：`F02-PC-R1-01`–`04` 由原编码前 R1 reviewer (`789362f8`) 核验关闭且 R2 (`20d383b4`) `0 findings / passed`；`F02-ID-R1-01`–`02` 于 `5d261d57` 修复并由原集成 R1 reviewer (`f91ae6d8`) 核验关闭且集成 R2 (`dc2544fb`) `0 findings / passed`。
