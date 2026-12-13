# Plan

## Execution Model

基线 b15952fe，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

消息操作与回退共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 消息操作与回退 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/edit-vue-messages/ | 消息、回退与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/edit-vue-messages/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change edit-vue-messages 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VMSG-001、VMSG-002、VMSG-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | b15952fe 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 70f713a50bb0892b7d635755b4a65e5a94d23e32，R1 无发现，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 574、构建 2、双内核 446。Red Check 在测试进程去掉磁盘标志核验，VMSG-003 如期失败，正常定向 22 项通过。日志位于 `testing/runs/edit-vue-messages/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VMSG-001 | tester | 70f713a50bb0892b7d635755b4a65e5a94d23e32 | passed | 正文复制、时间与模型展示通过 |
| VMSG-002 | tester | 70f713a50bb0892b7d635755b4a65e5a94d23e32 | passed | 编辑资格、取消、撤权与归档限制通过 |
| VMSG-003 | tester | 70f713a50bb0892b7d635755b4a65e5a94d23e32 | passed | 换代重读、重发、失败保留与跨节点隔离通过 |

独立 tester 在 70f713a5 通过 PV1、静态 19、单测 574、三入口构建检查 2、双内核 446，含消息单测 22、浏览器测试 24。日志在 `testing/runs/edit-vue-messages/tester-*.log`。使用模拟桌面桥和剪贴板，未验证真实会话裁剪、磁盘状态、系统剪贴板、远程网络与真实驱动。
