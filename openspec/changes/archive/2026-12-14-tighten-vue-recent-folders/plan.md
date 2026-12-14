# Plan

## Execution Model

基线 09f99ae2。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

目录作用域、组件和测试共用同一链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 目录恢复 | none | coder | clients/、docs/、testing/、openspec/changes/scope-vue-recent-folders/ | 回归与证据 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/scope-vue-recent-folders/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change scope-vue-recent-folders 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm --prefix clients run test:unit -- vue-preferences 和 npm --prefix clients run test:e2e -- vue-preferences vue-settings | 候选构建后，专项单测与双内核通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 目录选择 [Lens-Security] 数据归属 | 独立核验与高危闭环 | passed | recentsreview R1 09f99ae2 与六份产物，PV1 通过，无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 目录选择 [Lens-Security] 数据归属 | 独立核验与高危闭环 | passed | recentsreview R1 零发现，recentsqa 验收通过，a64a6ff6d90c70ab279faca17009e92b4237ab50 |

## Main E2E

```yaml
mode: required
```

## Risks

不能把远端旧值当作本机数据。

## Handoff

实现与专项自测完成，PV1、静态检查、4 项单测及 20 项双内核测试通过。模拟桌面桥，原生升级回退另行核验。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VPREF-001、VPREF-002 | recentsqa | a64a6ff6d90c70ab279faca17009e92b4237ab50 | passed | PV1、4 项单测与 20 项双内核回归通过。模拟桌面桥。旧版 09f99ae2 独立复现远端读写，修复后远端存储调用为零。 |
