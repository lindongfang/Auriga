# Plan

## Execution Model

基线 网关归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

节点连接共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 节点连接 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/connect-vue-nodes/ | 配对连接与权限和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/connect-vue-nodes/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change connect-vue-nodes 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VNOD-001、VNOD-002、VNOD-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | e952cb5c 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 843eb7a1b71da3ed7028de6566e05ff9a780d859，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 494、构建 2、双内核 328，补租约清理后静态 19、单测 495 和候选构建、双内核定向 20。日志位于 `testing/runs/connect-vue-nodes/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VNOD-R1-01 | reviewer | major | db83e008 | 重配旧授权和隔离连接回执 | 843eb7a1 | closed | 原审复核、双内核通过 |
| VNOD-R1-02 | reviewer | major | db83e008 | 令牌空白与备注校验 | 1464602d | closed | 原审复核、双内核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VNOD-001 | tester | 843eb7a1b71da3ed7028de6566e05ff9a780d859 | passed | 粘贴预检 |
| VNOD-002 | tester | 843eb7a1b71da3ed7028de6566e05ff9a780d859 | passed | 待审轮询与回执 |
| VNOD-003 | tester | 843eb7a1b71da3ed7028de6566e05ff9a780d859 | passed | 连接、移除与探活 |

独立验收 db83e008 PV1、PV2 通过（19 边界、495 单测、2 构建、328 双内核、另补 4 项），1464602d 增量单测 70、双内核 28，843eb7a1 增量单测 58、双内核 12 通过。见 testing/runs/connect-vue-nodes/tester-*。仅模拟桥，未真实配对。
