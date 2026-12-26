# Plan

## Execution Model

本次仅修正工作台浏览器测试。主执行者负责实施和记录。macos_tester 独立起草用例和验收，macos_reviewer 独立审查。以 b7538529 为基线，在独立工作树交付。

## Parallel Assessment

两处改动共享 macOS 验证入口，集中提交。验收和审查并行只读核对同一受测版本，独立测试结果交审查者复核。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 键盘设置和布局条件 | 无 | coder | `.github/workflows/ci.yml`、`testing/ci/`、`clients/tests/e2e/vue-appearance.spec.ts`、`testing/guides/vue-workbench.md` | 回归前置条件与说明 | PV1、PV2、PV3 |
| WP2 | SC3 集成核验 | WP1 | macos_tester、macos_reviewer | 独立只读，主执行者回填本变更计划和任务 | 逐例结论与复核记录 | PV1 至 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 两项测试修正共享运行环境 | 定向十例、脚本异常路径和完整 macOS 前端回归 |
| 2 | WP2 | 绑定同一提交并核对差异 | 归档后规格校验，正式 PR 检查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 仓库根目录，托管 macOS 运行键盘设置脚本并驱动真实 WebKit | MWT-001，键盘行为、成功和失败退出、偏好恢复符合预期 |
| PV2 | `clients` 下执行 `npx playwright test --workers=1 --retries=0`，按引擎和原始标题筛选 | MWT-002，WebKit 九例和 Chromium 一例逐一通过，保留原判据 |
| PV3 | 临时分支复用正式 macOS 步骤执行 `npm run check:web` | MWT-003，静态、单元、构建隔离和两内核全套通过，核对首次失败及重试 |
| PV4 | 根目录执行 `node testing/suites/verify-suite.mjs --change fix-macos-workbench-tests`、`npm run check:spec` 和 `git diff --check` | 全部用例，核实受测版本与临时分支输入一致、无调试代码进入交付。归档后复跑后两项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | macos_reviewer | [Lens-Frontend] [Lens-Platform] 采样条件、设置恢复和原始断言 | 两项结构校验及独立审查通过 | passed | R1 通过。pre-code b7538529 规划快照的配置、提案、设计、用例、计划、任务分别为 bc8cf255、fcc44e7f、0a327261、32bb96f6、3745f99c、3f6980df。两项结构校验通过，无阻塞或重大问题 |
| 集成交付门禁 | macos_reviewer | [Lens-Frontend] [Lens-Platform] 实际差异、失败传播与双内核实跑 | 同版必验项、独立验收与审查均通过，问题闭环 | passed | R1，受测提交 7cca4b07ca2dbdb15b8d56d827243f09dd5b4dc7。macos_tester 三项全部通过，macos_reviewer 复核同一提交、三项原始证据和输入一致性后通过，无新增问题，无须 R2。 |

## Main E2E

```yaml
mode: required
```

使用锁定依赖构建工作台，真实 Chromium 与 WebKit 通过 Playwright 的隔离上下文加载测试会话和合成草稿。结束时关闭上下文与本地服务并还原键盘设置。

## Risks

任务跳过和零例发现均不能计作通过。PR 事件会跳过 macOS 浏览器步骤，需用同一测试输入在临时分支实跑。无法凭浏览器断言替代发布专项。

## Handoff

以本目录提案、设计和用例为准。原始输入来自 [主干日志](https://github.com/lindongfang/Auriga/actions/runs/51928564653/job/160552274240)。使用 `codex/wp7-b7538529-macos-probe` 临时作业验证，保留作业号和文件对照。验收者独立核对托管运行原始记录、受测树及实际覆盖，不以旧作业替代新验证。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| MWT-R1-01 | macos_reviewer R1 Spec/QA | minor | pre-code b7538529 tests 8d6ab8a7 | 无规格变更时误用通用映射表头 | pre-code tests 32bb96f6 | closed | 原审查者复核仅表头变化，验收内容保持一致 |

## 开发自测

- 保留 b7538529 的 [10 项原始失败](https://github.com/lindongfang/Auriga/actions/runs/51928564653/job/160552274240)，正式改动仅涉及键盘辅助脚本、工作流、外观用例及复验说明。开发者将独立测试者的验收脚本和这四份文件放到授权分支 [990e3d49](https://github.com/lindongfang/Auriga/commit/990e3d4928ea62293ca8f30e2ed3b9aba02f2632) 触发[托管机实跑](https://github.com/lindongfang/Auriga/actions/runs/51937632582/job/160580719705)，逐文件核对 Git 对象一致。
- macOS ARM64、Node 22.24.0。定向关闭重试，WebKit 9 例与 Chromium 1 例通过。完整 `npm run check:web` 退出 0，单元 1,034 例和双内核 992 例通过，两个引擎各 496 例，无重试和跳过。
- 本地脚本语法、非 macOS 拒绝执行、ESLint、用例发现与规格检查通过。初次类型检查缺少 Node 类型，改用客户端锁文件相同的已有依赖后通过。Windows Chromium 额外用动画帧采样重复 VAPP-002 三次，15 次缩窄共 34 帧未见溢出。采样只覆盖该环境，未作原生窗口或所有帧的保证。

## Verification Results

受测提交为 `7cca4b07ca2dbdb15b8d56d827243f09dd5b4dc7`。macos_tester 独立设计的脚本由主执行者推到授权临时分支执行。测试者以原始日志和 Git 对象独立核查受测提交与作业 51937632582 第一次运行，在 macOS 26.7.3 ARM64、Node 22.24.0 上确认以下结果。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| MWT-001 | macos_tester | 7cca4b07ca2dbdb15b8d56d827243f09dd5b4dc7 | passed | 作业 160580719705 原始日志 335–343 行。WebKit 27.2 Tab 到达按钮，退出 0 和 47 后均恢复缺省。隔离替身核对已有整数、缺省、自托管拒绝、读取异常、写后读回不符和恢复失败。 |
| MWT-002 | macos_tester | 7cca4b07ca2dbdb15b8d56d827243f09dd5b4dc7 | passed | 日志 344–356 行。原九个 WebKit 和一个 Chromium 实例均只执行一次并通过。精确标题排除宽窗同名按钮，五组往返仍检查草稿、节点、持久化、列宽和溢出。 |
| MWT-003 | macos_tester | 7cca4b07ca2dbdb15b8d56d827243f09dd5b4dc7 | passed | 日志 359、677、754–2061 行。按引擎、文件、标题和视口比对原 992 个实例，全部首次通过。原始十例也在全量中通过，四份交付文件与受测作业一致。 |

测试者独立复跑单变更校验、`npm run check:spec` 和差异检查，退出码均为 0。必验项无未执行或遗留问题。未修改长期规格和用例映射，三平台 PR 检查由 GitHub 在正式提交后触发。
