# Plan

## Execution Model

基线 文件审阅归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

分页与协作共用会话详情，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 子代理审阅 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/review-vue-agents/ | 投影展示、隔离和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/review-vue-agents/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change review-vue-agents 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VAGT-001、VAGT-002、VAGT-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | eadda06b 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 载荷与归属 | 同提交独立验收且高危闭环 | passed | e7dc0b7aa82fa1d99a92dead06764f9190c4ac12，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 379、构建 2、双内核 252。日志位于 `testing/runs/review-vue-agents/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VAGT-R1-01 | reviewer | major | 9a57c949 | 滞后恢复遗漏子审批终态 | e7dc0b7a | closed | 7 项回归先失败后通过，R1 核实过期票据、缺口和终态 |
| VAGT-R1-02 | reviewer | major | 9a57c949 | 早期待办与折叠工具状态不可见 | e7dc0b7a | closed | R1 复核四档窗口外待办与可见性 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VAGT-001 | tester | e7dc0b7aa82fa1d99a92dead06764f9190c4ac12 | passed | 子历史分页与滞后恢复 |
| VAGT-002 | tester | e7dc0b7aa82fa1d99a92dead06764f9190c4ac12 | passed | 四档密度与待办 |
| VAGT-003 | tester | e7dc0b7aa82fa1d99a92dead06764f9190c4ac12 | passed | 双内核三主题往返 |

独立验收 9a57c949 的 PV1、静态、379 单测、构建 2 项通过，浏览器因缓存不可见未执行。e7dc0b7a 独立 PV1、静态 19、单测 386、构建 2、双内核 252、布局补验 12 组均通过。日志位于 `testing/runs/review-vue-agents/`，真实驱动及系统剪贴板未验。
