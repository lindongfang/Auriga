# Plan

## Execution Model

基线 9384c3e5。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

界面偏好、组件和测试共用同一链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 偏好与隔离 | none | coder | clients/、docs/、testing/、openspec/changes/store-vue-local-preferences/ | 偏好与证据 | PV1、PV2、PV3 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/store-vue-local-preferences/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change store-vue-local-preferences 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm --prefix clients run test:unit -- vue-preferences vue-management vue-appearance vue-sidebar 和 npm --prefix clients run test:e2e -- vue-preferences vue-management vue-appearance vue-sidebar vue-settings | 三入口构建后，双内核与偏好专项通过 |
| PV3 | 根目录 npm run check:web | 完整前端回归，主会话记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 偏好恢复 [Lens-Security] 节点隔离 | 独立核验与高危闭环 | passed | prefreview R1 零发现，9384c3e5 与六份产物，PV1 通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 偏好恢复 [Lens-Security] 节点隔离 | 独立核验与高危闭环 | pending | 待核验 |

## Main E2E

```yaml
mode: required
```

## Risks

WebView 同源存储可能不可用。旧键保持原样。

## Handoff

WP1 已完成。配置、协议、权限及正式入口不变。PV1、PV2（27 项单测与 48 项浏览器测试）、PV3（630 项单测与 534 项浏览器测试）通过。Windows WebView2 升级回退四阶段通过，真实宿主与模拟驱动，详见 testing/evidence/vue-cutover.md。独立验收使用同提交构建的三入口产物。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
