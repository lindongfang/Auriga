# Plan

## Execution Model

基线 关窗归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

外观和过程密度共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 外观和过程密度 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/style-vue-timeline/ | 窗口主题和密度与权限和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/style-vue-timeline/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change style-vue-timeline 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VAPP-001、VAPP-002、VAPP-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 9c48c7f2 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 1b2b57d0c79e90700ce0ada56b4392bb048a2a9b，R1 销单，R2 增量通过，独立全量验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 516、构建 2、双内核 346。日志位于 `testing/runs/style-vue-timeline/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VAPP-R1-01 | reviewer | major | 8649f157 | 主消息更新扫描子历史 | c6e5dc75 | closed | R1 复审及万行测试通过 |
| VAPP-R1-02 | reviewer | minor | 8649f157 | 视图直接写窗口状态 | c6e5dc75 | closed | R1 复审只读接口通过 |
| VAPP-R2-01 | reviewer | major | c6e5dc75 | 原型重名导致待办计数错误 | 1b2b57d0 | closed | R2 同会话复核十二组合通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VAPP-001 | tester | 1b2b57d0c79e90700ce0ada56b4392bb048a2a9b | passed | 窗口隔离与两处主题同步 |
| VAPP-002 | tester | 1b2b57d0c79e90700ce0ada56b4392bb048a2a9b | passed | 三档宽度、窄窗与草稿 |
| VAPP-003 | tester | 1b2b57d0c79e90700ce0ada56b4392bb048a2a9b | passed | 主子密度、万行更新与同名属性待办 |

独立全量验收 PV1、PV2 通过，静态 19、单测 517、构建 2、双内核 346。旧端口 14173，模拟桥，未覆盖真实宿主与驱动。日志 testing/runs/style-vue-timeline/tester-final-*.log。
