# Plan

## Execution Model

- 执行：主执行者统筹，严格先由不继承开发对话的独立 `openspec-tester` 起草 `tests.md` 并经独立 `openspec-reviewer` 通过编码前门禁后，按 `WP1 → WP2 → WP3` 推进实施与自测；提交干净本地 Git `commit SHA` 后，交由不继承开发对话的独立 `openspec-tester` 与独立 `openspec-reviewer` 针对同一 `commit SHA` 并行执行集成交付门禁。
- 隔离：工作区即当前功能分支 `issue311_auriga_progress`，代码仅限定在 `src/styles/composer.css`、`src/workbench/composer/`、`src/app.tsx`（仅追加 `?composer-preview=1` 路由）及对应测试文件，零修改 `crates/*`、`clients/packages/contract-client/*`、`DesktopWorkbenchApp.tsx`、`workbench-store.ts`、`mock-transport.ts`、`tsconfig.json`，严禁执行 `git push`。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs --change workbench-composer-f05` 与 `npm run check:spec` 通过，且独立 `reviewer` 审阅 6 份产物收敛 `passed`）；② 集成交付门禁（绑定同一干净 `commit SHA` 并行验收与检视收敛 `passed`）。

## Parallel Assessment

- `WP1`（`composer.css` 与 `composer-model.ts` / `prewarm-controller.ts` 纯逻辑）无 UI 组件依赖，率先建成底层样式与纯函数契约；
- `WP2`（SolidJS 组件套件、`ComposerPreview.tsx` 与 `app.tsx` 预览挂载）消费 `WP1` 样式与纯模型；
- `WP3`（Vitest 单元测试与 Playwright 双内核 E2E 验收）验证 `WP1` 与 `WP2` 全部行为；集成门禁阶段由独立 `openspec-tester` 与 `openspec-reviewer` 并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地 `.awc-*` 弹性输入坞样式、能力门控纯模型、工作区 `@` 引用提取/消歧、`16 MiB` 附件校验、载荷构造及非阻塞防抖预热控制器（覆盖 `WKBN-036`、`WKBN-037` 纯逻辑与样式防线） | none | coder | `clients/apps/desktop-workbench/src/styles/composer.css`, `clients/apps/desktop-workbench/src/workbench/composer/composer-model.ts`, `clients/apps/desktop-workbench/src/workbench/composer/prewarm-controller.ts` | 三主题兼容样式（零硬编码色值、零 `backdrop-filter`）、纯逻辑状态与引用提取函数及防抖预热控制器 | `npm --prefix clients run check:static` |
| WP2 | 实现 `ComposerDock` 及子组件、`ComposerPreview` 独立验证页与 `/?composer-preview=1` 入口挂接（覆盖 `WKBN-036`、`WKBN-037` 界面与协议交互） | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/composer/ComposerStatusStack.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/CapabilitySelectors.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/DriverForkPopover.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/AtMentionPopover.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/ComposerChipsBar.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/ComposerActionGroup.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/ComposerDock.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/ComposerPreview.tsx`, `clients/apps/desktop-workbench/src/workbench/composer/index.ts`, `clients/apps/desktop-workbench/src/app.tsx` | 全套 `@kobalte/core` 动态选择器、状态栈、分叉引导、`@` 浮层、芯片栏、动态动作组及 `/?composer-preview=1` 预览视图 | `npm --prefix clients run check:static && npm --prefix clients run build` |
| WP3 | 补齐 Vitest 单元测试与 Playwright `chromium` + `webkit` 双内核端到端用例并完成全量检查（覆盖 `WKBN-036`、`WKBN-037`） | WP1, WP2 | coder | `clients/tests/unit/workbench-composer.test.ts`, `clients/tests/e2e/workbench-composer.spec.ts` | `WKBN-036`/`WKBN-037` 纯逻辑/源码扫描单测与 `720px` + `390×600` 双内核全量 E2E | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定样式类名与纯逻辑模型接口边界 | `npm --prefix clients run check:static` |
| 2 | WP2 | 消费 `WP1` 样式与模型建成组件套件并挂接独立预览路由 | `npm --prefix clients run check:static && npm --prefix clients run build` |
| 3 | WP3 | 以 Vitest 单测与 Playwright 双内核 E2E 完整验证全部交互与既有全回归 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（当前工作树根目录） | OpenSpec 全部长期规格、归档变更、`workbench-composer-f05` 增量规格与 `verify-suite.mjs` 100% 通过（退出码 `0`） |
| PV2 | `npm run check:web`（当前工作树根目录；E2E 并发稳定可按 `-- --workers=4` 分步对照执行） | 覆盖 `WKBN-036`、`WKBN-037` 与既有全套回归：`check:static`（TS + ESLint SolidJS + 边界扫描 10/10）、`test:unit`、Vite `build` 与 Playwright `chromium` + `webkit` 双内核全绿（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Security]`：写范围防冲突、`HarnessCapabilities` 显隐与协议契约一致性（`session_config_update` vs `session_prompt` `effort`、`session_archive(archived=false)`、外部预览 `text: null`、`queuedInputs` 只读展示）、`@` 单一事实源与同名消歧、`16 MiB` 上限、权限与 `Ctrl+C` 门控、零 `<select>`/零 `innerHTML`/零硬编码色值 | `verify-suite.mjs --change workbench-composer-f05` 与 `npm run check:spec` 通过，且达成 R1/R2 收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 `F05-R1-01`~`F05-R1-05` 已修复并由原 R1 reviewer (`e10ea1cb`) 核验关闭；R2 冷启动收敛审 (`df50292b`) `0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Security]`：核查实际 `git diff`（严守独占目录与未修改红线）、SolidJS 响应式/计时器与事件清理、IME 与 `Ctrl+C` 防误抢、双内核 `720px`/`390×600` 零溢出及测试断言防假阳性 | 全部有效高危问题达成两步收敛闭环 | passed | `R1 (clean-pass) on 6a48b09ae328164e77438d329b5b9b0136f4853e`：独立 reviewer (`f4776548`) 只读核查 `0 blocker / 0 major`（1 轮闭环直通）；3 项非阻断 `minor`（`F05-IG-R1-01`~`03`）留存记录，与独立 tester (`df354fbf`) 的 `git diff --stat` 及全量检查交叉印证 |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：通过 Vite Preview 静态服务（`http://127.0.0.1:4173`）在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核分别加载 `/?composer-preview=1`（F-05 弹性输入坞独立验证视图）及既有 `/?shell-preview=1`、`/?smoke=1` 与 `/` 回归入口；全部运行于内存态 Mock 传输层，无真实数据库或外部子进程写入，测试结束后由 Playwright 自动关闭页面与服务进程。

## Risks

- 若 `origin/main` 后续在未合并本单前合入其他 Wave 2 分支修改 `src/app.tsx`，可能引起路由分支轻微上下文冲突 → `src/app.tsx` 仅在既有 `?shell-preview=1` 后追加独立的 `isComposerPreview` 判断行，极易合并且零破坏既有路由。
- Windows 本地 Playwright 过高并发下既有 `WKBN-012` 曾有偶发轮询超时记录 → 必要时使用 `npm --prefix clients run test:e2e -- --workers=4` 并在验证结果中如实记录参数。
- 本地为 Windows 宿主，Linux（`WebKitGTK`）与 macOS（`WKWebView`）物理机真机外观及 Rust 检查（本变更零 `crates/*` 修改）由 CI 矩阵补齐，在交付报告中如实记为 `not-run`。

## Handoff

- 分支：`issue311_auriga_progress`（基于 `origin/main` `33b5616d`）。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `openspec-tester` 与 `openspec-reviewer` 并行验收与检视；原始日志写入被忽略的 `testing/runs/workbench-composer-f05/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F05-R1-01 | R1 pre-code reviewer | major | working-tree | `agy` 的 `supportedEfforts` 预设与 `mock-transport.ts` 冲突，且误写 `createMockSessionTransport` | working-tree (pre-code) | closed | 已解绑 `agy` 为空描述并增设独立无推理预设、更正 `createMockWorkbenchTransport`，R1 reviewer (`e10ea1cb`) 核验关闭 |
| F05-R1-02 | R1 pre-code reviewer | major | working-tree | 服务端只读排队展示缺少与 `SessionSummary.queuedInputs` 的协议/接口映射 | working-tree (pre-code) | closed | 已在 `design.md` §2 补齐 `queuedCount` + 可选 `queuedItems` 契约并对齐 `spec.md`/`tests.md`，R1 reviewer (`e10ea1cb`) 核验关闭 |
| F05-R1-03 | R1 pre-code reviewer | major | working-tree | `WorkspaceFileEntryWire` 无 `isBinary` 字段且 `mock-transport.ts` 无 Monorepo 同名文件夹具 | working-tree (pre-code) | closed | 已定义 `WorkspaceFileCandidate`（`isBinary` + 扩展名过滤）并在 `ComposerPreview` 注入同名夹具，R1 reviewer (`e10ea1cb`) 核验关闭 |
| F05-R1-04 | R1 pre-code reviewer | major | working-tree | `Ctrl+C` 快捷中断遗漏 `canWrite` 与 `!hasDraft` 门控，`ComposerPreview` 缺少 `<EscapeStackProvider>` 挂载设计且 `EscapeEntry.tier` 拼写为 `priority` | working-tree (pre-code) | closed | 已补全 `Ctrl+C` 安全门控、更正 `tier: "floating_menu"` 与 `<EscapeStackProvider>` 捕获分发设计，R1 reviewer (`e10ea1cb`) 核验关闭 |
| F05-R1-05 | R1 pre-code reviewer | minor | working-tree | 预热连击首字不丢触发、切会话复位 `PlanChecklist`、默认配置回显、单点释放租约与 CSS/局部裁剪断言细节建议 | working-tree (pre-code) | closed | 已全部吸收写入 `design.md` 与 `tests.md`，R1 reviewer (`e10ea1cb`) 核验关闭 |
| F05-IG-R1-01 | R1 integration reviewer | minor | 6a48b09ae328164e77438d329b5b9b0136f4853e | `extractInlineHandTypedRefs` 末尾 `\s{2,}` 会将多行提示词的段间换行折叠为空格，建议改为仅合并水平空白 | - | open | 非阻断 `minor` 局部改进项，保留记录待后续 `#316 I-01` 总装配或增量润色时按需吸收 |
| F05-IG-R1-02 | R1 integration reviewer | minor | 6a48b09ae328164e77438d329b5b9b0136f4853e | `ComposerDock.tsx` `handleCancelActiveTurn` 建议增加 `submitting()` 防连击守卫 | - | open | 非阻断 `minor` 局部改进项，服务端 `session_cancel` 幂等，留存记录待后续按需吸收 |
| F05-IG-R1-03 | R1 integration reviewer | minor | 6a48b09ae328164e77438d329b5b9b0136f4853e | `@` 浮层点击空白外部区域未自动收起，且 `DriverForkPopover` `useEscapeHandler` 建议同步叠加 `!isForkButtonDisabled()` 条件 | - | open | 非阻断 `minor` 局部改进项，留存记录待后续按需吸收 |

## Verification Results

- 受测版本：`6a48b09ae328164e77438d329b5b9b0136f4853e`（分支 `issue311_auriga_progress`）
- 执行者与环境：独立 `openspec-tester` (`df354fbf`)，Windows 本地隔离工作树，原始运行日志位于被 `.gitignore` 忽略的 `testing/runs/workbench-composer-f05/`（`00-verify-suite.log` 至 `05-test-e2e.log`）
- 核心不变量 Red Check：临时失效 `validateAttachmentFile`（`composer-model.ts`）中 `16 MiB` 单文件上限后，`workbench-composer.test.ts` 精确报错拦截（`expected true to be false`），随即恢复并通过 `10/10`
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change workbench-composer-f05` -> exit `0`（`implementation-ready`, `2 cases`）
  - `npm run check:spec` -> exit `0`（`13 passed`, `31 passed`, `12 durable suite(s) (250 cases, 199/199 scenarios mapped)`）
  - `npm --prefix clients run check:static` -> exit `0`（`tsc` + `eslint .` + 边界测试 `10/10 pass`）
  - `npm --prefix clients run test:unit` -> exit `0`（`13 passed (13)` files, `73 passed (73)` tests, `0 skipped`；其中 `workbench-composer.test.ts` `10/10 passed`）
  - `npm --prefix clients run build` -> exit `0`（`143 modules transformed`）
  - `$env:CI="1"; npm --prefix clients run test:e2e -- --workers=4` -> exit `0`（Playwright `42 passed`：`chromium` 21 + `webkit` 21, `0 failed, 0 skipped`；其中 `workbench-composer.spec.ts` `4/4 passed`）
- 合入 `origin/main` (`29cd89ff`) 及顺延编号为 `WKBN-028` / `WKBN-029` 后全量复验（当前合并工作区）：
  - `npm run check:spec` -> exit `0`（`12 passed`, `37 passed`, `12 durable suite(s) (265 cases, 221/221 scenarios mapped)`）
  - `npm --prefix clients run check:static` -> exit `0`（`tsc` + `eslint .` + 边界测试 `10/10 pass`）
  - `npm --prefix clients run test:unit` -> exit `0`（`18 passed (18)` files, `98 passed (98)` tests, `0 skipped`）
  - `npm --prefix clients run build` -> exit `0`（`168 modules transformed`）
  - `$env:CI="1"; npm --prefix clients run test:e2e -- --workers=4` -> exit `0`（Playwright `48 passed`：Chromium + WebKit 各 24 例全绿，含 F-01/F-04/F-05/F-06 与既有回归，`0 failed, 0 skipped`）
- 合入 `origin/main` (`f3df476f`, F-03) 及顺延编号为 `WKBN-031` / `WKBN-032` 后全量复验（当前合并工作区）：
  - `npm run check:spec` -> exit `0`（`12 passed`, `38 passed`, `12 durable suite(s) (268 cases, 224/224 scenarios mapped)`）
  - `npm --prefix clients run check:static` -> exit `0`（`tsc` + `eslint .` + 边界测试 `10/10 pass`）
  - `npm --prefix clients run test:unit` -> exit `0`（`19 passed (19)` files, `103 passed (103)` tests, `0 skipped`）
  - `npm --prefix clients run build` -> exit `0`（`185 modules transformed`）
  - `$env:CI="1"; npm --prefix clients run test:e2e -- --workers=4` -> exit `0`（Playwright `54 passed`：Chromium + WebKit 各 27 例全绿，含 F-01/F-03/F-04/F-05/F-06 与既有回归，`0 failed, 0 skipped`）
- 合入 `origin/main` (`2391a722`, B-07/B-08/F-07) 及顺延编号为 `WKBN-036` / `WKBN-037` 后全量复验（当前合并工作区）：
  - `npm run check:spec` -> exit `0`（`12 passed`, `41 passed`, `12 durable suite(s) (277 cases, 234/234 scenarios mapped)`）
  - `npm --prefix clients run check:static` -> exit `0`（`tsc` + `eslint .` + 边界测试 `10/10 pass`）
  - `npm --prefix clients run test:unit` -> exit `0`（`20 passed (20)` files, `112 passed (112)` tests, `0 skipped`）
  - `npm --prefix clients run build` -> exit `0`（`199 modules transformed`）
  - `$env:CI="1"; npm --prefix clients run test:e2e -- --workers=4` -> exit `0`（`61 passed, 1 flaky (retry #1 passed)`：Chromium + WebKit 全部 62 项收敛通过，`WKBN-036`/`WKBN-037` 均一次通过；`--workers=2` 复跑 `62 passed`，`0 failed, 0 skipped`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-036 | 独立 `openspec-tester` (`df354fbf`) | `6a48b09ae328164e77438d329b5b9b0136f4853e` | passed | 详见 `testing/runs/workbench-composer-f05/02-check-static.log`、`03-test-unit.log`、`05-test-e2e.log`（能力显隐、高危警示、`session_config_update`、分叉菜单、任务条、防抖预热、离线重连、归档禁用与恢复全绿）；Linux/macOS 物理真机及 E2E 切会话折叠复位交 CI/源码印证 |
| WKBN-037 | 独立 `openspec-tester` (`df354fbf`) | `6a48b09ae328164e77438d329b5b9b0136f4853e` | passed | 详见 `testing/runs/workbench-composer-f05/03-test-unit.log` 与 `05-test-e2e.log`（`@` 二进制/已删过滤、手打行号与 Monorepo 歧义保留、`16 MiB` 校验、单点释放 `blob_lease_release`、纯载荷发送、外部接管、`Ctrl+C` 权限/选区门控、IME、`Enter` 入队、`session_steer` 及 `720px`/`390×600` 三主题零溢出零裁剪与既有全回归全绿） |

- 未执行项（`not-run`）：Linux（`WebKitGTK`）与 macOS（`WKWebView`）物理机真机渲染验证（交 GitHub Actions 三平台矩阵执行）以及 Rust 工作区构建测试（`npm run build:rust` / `cargo test`，本变更零 `crates/*` 及 `contract-client` 改动）。
