# Plan

## Execution Model

基线 外部会话归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

设置与系统运维共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 设置与系统运维 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/manage-vue-system/ | 设置、系统与权限和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/manage-vue-system/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change manage-vue-system 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VSYS-001、VSYS-002、VSYS-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | a7ec7bcb 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 诊断脱敏、权限与归属 | 同提交独立验收且高危闭环 | passed | 1682488dee8f338b63d620f46e4fd25065e2bbac，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 430、构建 2、双内核 288。日志位于 `testing/runs/manage-vue-system/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VSYS-R1-01 | reviewer | major | 9f8eb0dc | UNC 误拒和目录尾分隔符漏检 | 1682488d | closed | 原审复核、双内核通过 |
| VSYS-R1-02 | reviewer | major | 9f8eb0dc | 推送标识和未知枚举未过滤 | 1682488d | closed | 原审复核、双内核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VSYS-001 | tester | 1682488dee8f338b63d620f46e4fd25065e2bbac | passed | 分组与权限 |
| VSYS-002 | tester | 1682488dee8f338b63d620f46e4fd25065e2bbac | passed | 存储与确认 |
| VSYS-003 | tester | 1682488dee8f338b63d620f46e4fd25065e2bbac | passed | 诊断和备份 |

独立验收 9f8eb0dc PV1、PV2 通过（19 边界、430 单测、2 构建、288 双内核及额外 4 项），1682488d 增量单测 23、双内核 16 通过。见 testing/runs/manage-vue-system/tester-*.log。仅模拟桥，未操作真实文件或执行维护。
