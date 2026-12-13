# Plan

## Execution Model

基线 会话派生归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

侧栏视图与筛选共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 侧栏视图与筛选 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/organize-vue-sidebar/ | 目录、筛选与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/organize-vue-sidebar/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change organize-vue-sidebar 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VSBR-001、VSBR-002、VSBR-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 54bb61f9 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 4feedc5bc53722093f07bb1b70aa4c97e49b833b，R1 复核通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 549、构建 2、双内核 410；Red Check 临时屏蔽待回答判定，VSBR-002 如期失败，恢复后通过。日志位于 `testing/runs/organize-vue-sidebar/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VSBR-R1-01 | reviewer | minor | 23b967cf | 补齐 1280×800、390×600、溢出与控制台异常断言 | 4feedc5b | closed | R1 复核与独立双内核 8 项通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VSBR-001 | tester | 4feedc5bc53722093f07bb1b70aa4c97e49b833b | passed | 跨平台目录消歧、折叠、搜索和原路径操作通过 |
| VSBR-002 | tester | 4feedc5bc53722093f07bb1b70aa4c97e49b833b | passed | 状态优先级、筛选和保留选中行通过 |
| VSBR-003 | tester | 4feedc5bc53722093f07bb1b70aa4c97e49b833b | passed | 两种窗口、节点隔离、归档与命令跳转通过 |

独立 tester 在 23b967cf 上通过 PV1、静态 19、单测 549、构建 2、双内核 410。4feedc5b 仅改测试与用例说明，独立复验 PV1 与双内核侧栏 8 项通过。证据在 `testing/runs/organize-vue-sidebar/tester-*.log`。使用模拟桌面桥，未验证实机或真实驱动。
