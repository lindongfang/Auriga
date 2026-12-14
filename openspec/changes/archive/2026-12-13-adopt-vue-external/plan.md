# Plan

## Execution Model

基线 子代理审阅归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

列表与预览共用会话详情，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 外部浏览与接管 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/adopt-vue-external/ | 外部预览、接管和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/adopt-vue-external/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change adopt-vue-external 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VEXT-001、VEXT-002、VEXT-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 081d1a0d 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 附件、权限与归属 | 同提交独立验收且高危闭环 | passed | ff46b9e9985b907b42672c687d4b4b0fcedc6a6e，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 408、构建 2、双内核 268。日志位于 `testing/runs/adopt-vue-external/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VEXT-R1-01 | reviewer | major | 2af41f32 | 重开预览可能重复接管 | f09e23c9 | closed | 同连接在途和确认记录，三项先失败后通过 |
| VEXT-T01 | tester | minor | f09e23c9 | 重开后未知状态缺少核对 | ff46b9e9 | closed | 独立探针与 R2 同轮核实 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VEXT-001 | tester | ff46b9e9985b907b42672c687d4b4b0fcedc6a6e | passed | 目录分页、去重和降级 |
| VEXT-002 | tester | ff46b9e9985b907b42672c687d4b4b0fcedc6a6e | passed | 预览隔离、退出和附件回收 |
| VEXT-003 | tester | ff46b9e9985b907b42672c687d4b4b0fcedc6a6e | passed | 显式正文、接管和恢复 |

独立验收 2af41f32 的 PV1、静态 19、408 单测、构建 2 项和 268 项双内核通过。f09e23c9 增量静态、411 单测、候选构建及 38 项双内核通过。ff46b9e9 增量 PV1、静态、候选构建、26 项单测、20 项双内核和 4 项独立补测通过。日志位于 `testing/runs/adopt-vue-external/`，真实驱动、宿主数据库和远程网络未验。
