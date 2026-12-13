# Plan

## Execution Model

基线 9fd0aeaf 后归档，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

布局与协作共用会话详情，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 五区工作台 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/integrate-vue-stage/ | 投影展示、隔离和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/integrate-vue-stage/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change integrate-vue-stage 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VSTG-001、VSTG-002、VSTG-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 31df9e4c 与六产物，PV1 通过，独立编码前 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 载荷与归属 | 同提交独立验收且高危闭环 | passed | 27df62cab3aa54fbcaedf328ad2e810493d5ec13，R1 销单，R2 同会话复核通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV1 通过。PV2 分项执行，旧入口备用 14173。静态 17、单测 347、构建 2 通过。双内核 214 项通过，预览 VWSH-003 两项互斥抽屉失败。区分预览与真实候选抽屉背景后，重建并复测两个入口 24 项通过。WebKit 菜单点击失焦已修复。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VSTG-R1-01 | reviewer | major | ad00c6ce | 未覆盖流先换代同键复用 | 63b53d30 | closed | R1 验证双顺序与命令白名单 |
| VSTG-NATIVE-01 | coder | major | ad00c6ce | 空历史无水位时无法打开任务及配置 | 63b53d30 | closed | 修前实机与单测失败，修后通过 |
| VSTG-R2-01 | reviewer | major | 63b53d30 | 连续第三次重置中断后旧索引残留 | 27df62ca | closed | R2 同会话与独立验收复核 |
| VSTG-R2-02 | reviewer | minor | 63b53d30 | 重读绑定初始摘要版本 | 27df62ca | closed | R2 核对两项先失败后通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VSTG-001 | tester | 27df62cab3aa54fbcaedf328ad2e810493d5ec13 | passed | 主题、搜索、断点及草稿 |
| VSTG-002 | tester | 27df62cab3aa54fbcaedf328ad2e810493d5ec13 | passed | 投影增量、变更预览和子代理 |
| VSTG-003 | tester | 27df62cab3aa54fbcaedf328ad2e810493d5ec13 | passed | 检查器安全与还焦、同键复用 |

独立验收 ad00c6ce 静态 17、单测 347、构建 2、双内核 216 通过。63b53d30 静态 17、单测 348、候选构建和双内核 58 项通过。最终增量静态 17、单测 49、候选构建、双内核 46 项通过，其余继承此前结论。见 testing/runs/integrate-vue-stage/tester*.log。开发侧 Windows WebView2 自测在 63b53d30 对应改动验证空历史任务面板、模拟审批、回读和停止，未验证真实模型及其他系统。
