# Plan

## Execution Model

基线 外观归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

命令搜索与跳转共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 命令搜索与跳转 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/navigate-vue-commands/ | 命令入口、跳转、权限与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/navigate-vue-commands/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change navigate-vue-commands 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VCMD-001、VCMD-002、VCMD-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | cfaf6c85 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | c7f29362c658036242de9629931bcdd7b085059c，R1 销单，R2 无发现，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 520、构建 2、双内核 358。日志位于 `testing/runs/navigate-vue-commands/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VCMD-R1-01 | reviewer | major | 2ae257dc | 同路径二次打开可能仍停留列表 | c7f29362 | closed | 同路径重开双内核通过 |
| VCMD-R1-02 | reviewer | major | 2ae257dc | 受限角色与迟到回执覆盖不足 | c7f29362 | closed | 跨节点、跨会话与仅通知角色复测通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VCMD-001 | tester | c7f29362c658036242de9629931bcdd7b085059c | passed | 键盘互斥与还焦 |
| VCMD-002 | tester | c7f29362c658036242de9629931bcdd7b085059c | passed | 跨节点归档与分支 |
| VCMD-003 | tester | c7f29362c658036242de9629931bcdd7b085059c | passed | 文件重开与窗口命令 |

独立验收 2ae257dc PV1、PV2 全量通过，静态 19、单测 520、构建 2、双内核 358，补测 4。c7f29362 增量 PV1、3 项命令单测、候选构建和双内核 32 项通过。旧端口 14173，模拟桥，未覆盖真实宿主与系统输入法。日志 testing/runs/navigate-vue-commands/tester-*.log。
