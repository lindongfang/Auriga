# Plan

## Execution Model

基线 1286973d，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

审批、提问和网页授权共享目标模型，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 审批与提问 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/resolve-vue-gates/ | 显式裁决、隔离和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/resolve-vue-gates/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change resolve-vue-gates 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VGAT-001、VGAT-002、VGAT-003、VGAT-004、VGAT-005、VGAT-006 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 1286973d 及六项产物 R1 通过，VGAT-PRE-01 已复核整卡补充说明，PV1 通过。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 网页授权 | 同提交独立验收且高危闭环 | pending | 待提交 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV1、PV2 通过。4173 已占用，未中断占用进程。依次运行静态、单测、双向构建及双内核测试，旧入口临时使用 14173，候选 4175 不变。通过 17、326、2、186 项。使用合成数据，未访问真实宿主、驱动或授权站点。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VGAT-R1-01 | R1 | blocker | 46560b9b | 子作用域审批未展示，旧夹具误放根历史 | — | open | VGAT-001、004，修前单测及 Chromium 两档失败 |
| VGAT-R1-02 | R1 | major | 46560b9b | 换代期间可误裁决 | — | open | VGAT-001，摘要和流先到两项修前失败 |
| VGAT-R1-03 | R1 | minor | 46560b9b | 无差异时误标命令 | — | open | VGAT-004 及标题检查 |
| VGAT-T-01 | tester | minor | a3a502f4 | 主子会话同键导致定位循环 | — | open | VGAT-004，Chromium 两档修前失败见 red-locate.log |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
