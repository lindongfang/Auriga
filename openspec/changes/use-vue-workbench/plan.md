# Plan

## Execution Model

基线 5f538b0d。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

工作区配置、入口与测试共用同一构建链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 切换与回退 | none | coder | clients/、docs/、testing/、openspec/、README.md、AGENTS.md、.github/、.gitleaks.toml、crates/node/tests/、package.json | 回归与证据 | PV1、PV2、PV3 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/use-vue-workbench/ | 独立结论 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change use-vue-workbench 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web | 干净安装、单入口、单测与双内核通过 |
| PV3 | 根目录 node testing/suites/desktop-workbench/vue-startup.mjs 与 Windows vue-upgrade.ps1 -StandaloneDesktopHash 及 PR 三平台 CI | 三平台原生启动与热附着、Windows 同制品回退，记录未覆盖项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 入口与交互 [Lens-Security] 数据边界 [Lens-Spec/QA] 旧断言替代与回退 | 独立核验与高危闭环 | passed | cutreview R1 零发现。主线控制库 v7 与旧基线不兼容，按兼容回退原则选 1e0a75bb。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 入口与交互 [Lens-Security] 数据边界 [Lens-Spec/QA] 旧断言替代与回退 | 独立核验与高危闭环 | pending | 待核验 |

## Main E2E

```yaml
mode: required
```

## Risks

预览夹具渗入生产、旧用例误删与环境差异。切换前核对候选 CI 与 Windows 单入口回退；切换后正式提交执行 PV1–3。

## Handoff

候选 CI 49151187949 六项通过。正式入口 Windows 已通过干净安装、17 项静态检查、493 项单测、2 项构建检查、406 项双内核回归、Release 启动与同制品回退。详见 testing/evidence/vue-cutover.md。旧用例逐项核对并迁移共用断言后删除，testing/archive/desktop-before-vue 保留原提交链接和替代清单。等待正式 CI 和独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VPRD-R1-01 | cutreview | blocker | fa0faf59 | 热附着缺少实例连续性证明 | 本次修复 | open | 复核前台进程检查与更替反例 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
