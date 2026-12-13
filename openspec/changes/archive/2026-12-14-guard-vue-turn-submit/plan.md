# Plan

## Execution Model

基线 3c496a81。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

输入检查、组件和测试共用同一链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 误派发 | none | coder | clients/、docs/、testing/、openspec/changes/guard-vue-turn-submit/ | 回归与证据 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/guard-vue-turn-submit/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change guard-vue-turn-submit 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm --prefix clients run test:unit -- vue-prompts vue-management 和 npm --prefix clients run test:e2e -- vue-prompts vue-context | 候选构建后，专项单测与双内核通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 键盘输入 [Lens-Security] 代际隔离 | 独立核验与高危闭环 | passed | inputreview R1 3c496a81 与变更产物，PV1 通过，零发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 键盘输入 [Lens-Security] 代际隔离 | 独立核验与高危闭环 | passed | inputreview R1 销单，inputr2 零发现，inputtest 验收通过，b1f860e443aaa76ec27ab271b0bf934b7bcc4a02 |

## Main E2E

```yaml
mode: required
```

## Risks

检查不能妨碍正常停止。

## Handoff

受测基线 3c496a81 的 6 项单测与 Chromium 两项键盘回归复现误派发。修复后 PV2 通过 51 项单测和 24 项双内核检查，静态检查及全部 639 项单测通过。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VTSG-R1-01 | inputreview | major | 8b90f8fc | 文件预读跨代复用 | b1f860e443aaa76ec27ab271b0bf934b7bcc4a02 | closed | 两例先红后绿，原审查确认关闭，inputr2 复核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VTSG-001、VTSG-002、VTSG-003 | inputtest | b1f860e443aaa76ec27ab271b0bf934b7bcc4a02 | passed | PV2 53 项单测与 24 项双内核，含旧代请求成功或失败。Vue 真界面、模拟桥，未调用真实驱动。 |
