# Plan

## Execution Model

f461adf1 干净分支基线。独立 tester 起草连接及展示用例，单写者串行实施。无真实用户数据。

## Parallel Assessment

候选和协议接线串行开发。独立验收及只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 渲染与恢复 | none | coder | clients/、testing/guides/vue-workbench.md、docs/plans/frontend-refactor/mapping.md、openspec/changes/stream-vue-timeline/ | 受控渲染、恢复接线与验证 | PV1、PV2、PV3 |
| WP2 | 独立验收及交付审查 | WP1 | tester、reviewer | testing/runs/stream-vue-timeline/ | 证据摘要及问题清单 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选接线 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change stream-vue-timeline 及 npm run check:spec | 映射和规格通过 |
| PV2 | 根目录 npm run check:web | VTLM-001、VTLM-002、VTLM-003、VTLM-004、VTLM-005、VTLM-006、VTLM-007 三入口、流生命周期、Markdown 及双内核回归通过 |
| PV3 | 根目录 npm --prefix clients run test:e2e -- vue-timeline | VTLM-008、VTLM-009 双内核重连及长历史回归，合成与真实链路分列 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 恢复与隔离 [Lens-Frontend] Markdown 安全和局部更新 | PV1 通过且高危闭环 | passed | R1 审阅 f461adf1 基线上的六份产物，PV1 两项通过。对照客户端协议、恢复实现、工作台长期规格及前端状态规范，核对 VTLM-001 至 009 的水位衔接、换代与授权失效、受控节点、局部刷新和双内核锚点断言。增量复核无 blocker 或 major，直接放行编码。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 重连和授权 [Lens-Frontend] 构建边界与界面 | 同提交独立验收通过且高危闭环 | pending | 待提交 |

## Main E2E

```yaml
mode: required
```

## Risks

测试替身不代替真实宿主。真实远端、其他平台及驱动未验证时保留旧生产。

## Handoff

开发自验 npm run check:web 通过，静态 17、单测 267、构建检查 2、双内核 160。VTLM-009 按实际窗口容量检查补页内容，要求可见消息相同且偏移不超过 1px，Chromium / WebKit 各挂载 80 行，偏移 0 / 0.5px。注入桥仅验证候选客户端，未验证真实宿主、远端、驱动与系统剪贴板。待同提交独立验收和交付审查。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VTLM-R1-01 | R1 | major | 516a1a4c | 摘要换代打断跟随 | — | open | VTLM-005 三种时序 |
| VTLM-R1-02 | R1 | major | 516a1a4c | 旧页水位跳过新事件 | — | open | VTLM-004 |
| T-VTLM-02 | tester | major | 516a1a4c | 同 VTLM-R1-02 | — | open | VTLM-004 |
| VTLM-R1-03 | R1 | major | 516a1a4c | 缺少指定视口及浏览器错误断言 | — | open | VTLM-007 至 009 |
| T-VTLM-01 | tester | major | 516a1a4c | 同 VTLM-R1-03 | — | open | VTLM-007 至 009 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
