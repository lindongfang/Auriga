# Plan

## Execution Model

基线 系统运维归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

驱动管理共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 驱动管理 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/configure-vue-drivers/ | 驱动配置与权限和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/configure-vue-drivers/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change configure-vue-drivers 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VDRV-001、VDRV-002、VDRV-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 5c31c28e 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | cc871e7684629a5afd9e0e2f1949683526033ce8，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 456、构建 2、双内核 300。日志位于 `testing/runs/configure-vue-drivers/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VDRV-R1-01 | reviewer | major | f20839fa | 驱动写入时断连未提示 | cc871e76 | closed | 原审复核、双内核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VDRV-001 | tester | cc871e7684629a5afd9e0e2f1949683526033ce8 | passed | 本机授权 |
| VDRV-002 | tester | cc871e7684629a5afd9e0e2f1949683526033ce8 | passed | 目录添加与参数边界 |
| VDRV-003 | tester | cc871e7684629a5afd9e0e2f1949683526033ce8 | passed | 移除、重载与断连 |

独立验收 f20839fa PV1、PV2 通过（19 边界、456 单测、2 构建、300 双内核），cc871e76 增量单测 44、双内核 32 通过。见 testing/runs/configure-vue-drivers/tester-*.log。仅模拟桥，未操作真实驱动。
