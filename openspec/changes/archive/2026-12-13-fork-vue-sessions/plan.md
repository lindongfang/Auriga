# Plan

## Execution Model

基线 原生审查归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

派生与工作树共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 派生与工作树 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/fork-vue-sessions/ | 派生、分支校验、清理与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/fork-vue-sessions/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change fork-vue-sessions 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VFRK-001、VFRK-002、VFRK-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | ab4f955f 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 9af1a0ec2caa80502036cb5684733e17de6b81bc，R1 无发现，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 546、构建 2、双内核 402。日志位于 `testing/runs/fork-vue-sessions/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VFRK-001 | tester | 9af1a0ec2caa80502036cb5684733e17de6b81bc | passed | 派生分流与回执隔离 |
| VFRK-002 | tester | 9af1a0ec2caa80502036cb5684733e17de6b81bc | passed | 新建目录和分支校验 |
| VFRK-003 | tester | 9af1a0ec2caa80502036cb5684733e17de6b81bc | passed | 显式清理与失效保护 |

独立验收 PV1、PV2 全量通过，静态 19、单测 546、构建 2、双内核 402（派生 20），另补测 4。旧端口 14173，模拟桥，未执行真实驱动、工作树创建或清理。日志 testing/runs/fork-vue-sessions/tester-*。Red Check 在忽略目录的独立 Vitest 配置内将缺省清理改成开启，两个默认保留用例均失败，原代码复跑 18 项通过，见同目录 red.log 和 green.log。
