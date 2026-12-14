# Plan

## Execution Model

基线 8350aeb1，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

新建与运行时配置共用候选展示，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 会话配置 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/configure-vue-sessions/ | 显式选择、隔离和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/configure-vue-sessions/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change configure-vue-sessions 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VCFG-001、VCFG-002、VCFG-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 8350aeb1 加六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 模型与权限 | 同提交独立验收且高危闭环 | passed | 9fd0aeaf835c7692220ca071986d58d8e1b97e92，R1 复核通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV1 通过。PV2 分项运行，备用旧入口 14173，静态 17、单测 342、构建检查 2 通过。双内核 197 通过，旧入口 WebKit WKBN-020-B 缩窗后左栏断言失败，单独串行复测三次均通过，原因未确定。记录在 testing/runs/configure-vue-sessions/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VCFG-R1-01 | reviewer | minor | 9eeaa3c5 | 缺少重开、离线和跨会话延迟拒绝等回归 | 9fd0aeaf | closed | R1 增量复核和独立验收通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VCFG-001 | tester | 9fd0aeaf835c7692220ca071986d58d8e1b97e92 | passed | 驱动隔离、默认省略和撤下候选 |
| VCFG-002 | tester | 9fd0aeaf835c7692220ca071986d58d8e1b97e92 | passed | 单项更新、在途防重与撤权隔离 |
| VCFG-003 | tester | 9fd0aeaf835c7692220ca071986d58d8e1b97e92 | passed | 普通发送强度校验和切换隔离 |

独立 PV1 通过，PV2 静态 17、单测 346、构建检查 2、双内核 202 全过。旧入口 WKBN-020-B 未复现。模拟桥未验证真实驱动。见 testing/runs/configure-vue-sessions/tester-r1-*.log。
