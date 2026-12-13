# Plan

## Execution Model

基线 1b9012a4，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

工作台设置与快捷键共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 工作台设置与快捷键 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/complete-vue-settings/ | 设置与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/complete-vue-settings/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change complete-vue-settings 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VSET-001、VSET-002、VSET-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 1b9012a4 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | d884459cafa600126509442d436968e74dd4ca21，独立验收与 R1 复核通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 577、构建 2、双内核 462。Red Check 在测试进程忽略登记身份，VSET-001 如期失败，正常用例通过。日志位于 `testing/runs/complete-vue-settings/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VSET-R1-01 | reviewer | minor | 0ef2fbc2 | 模型公开可变 Store 和预选写入方法 | 2dc0e9e7、d884459c | closed | 公开查询只保留 enabled，App 按当前设置节点受理切换，独立复验与 R1 销单 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VSET-001 | tester | d884459cafa600126509442d436968e74dd4ca21 | passed | 窗口、节点、登记身份与预勾选隔离，模型公开入口只读 |
| VSET-002 | tester | d884459cafa600126509442d436968e74dd4ca21 | passed | 快捷键、面板切换与返回路径 |
| VSET-003 | tester | d884459cafa600126509442d436968e74dd4ca21 | passed | 权限、未接入能力与安全版本摘要 |

独立 tester 在 2dc0e9e7 通过 PV1、静态 19、单测 577、构建 2 和双内核 462。d884459c 开发静态检查通过，独立增量通过 PV1、设置单测 3、候选构建及双内核 52 项，覆盖设置、派生与系统。桌面更新中断后重新完成独立验收和审查，日志在 `testing/runs/complete-vue-settings/tester-final-*.log` 与 `tester-narrow-*.log`。模拟桥和剪贴板不覆盖实际 Git、远程网络、驱动、系统快捷键、输入法或三平台实机。
