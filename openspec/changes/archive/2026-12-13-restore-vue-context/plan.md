# Plan

## Execution Model

基线 2d76a1a8，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

会话上下文与输入共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3、SC4 会话上下文与输入 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/restore-vue-context/ | 会话与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/restore-vue-context/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change restore-vue-context 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VCTX-001、VCTX-002、VCTX-003、VCTX-004 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 2d76a1a8 与六产物，独立 R1 与 PV1 通过，无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 8cadc34953a77b92d26fd048008443f7ae41c0b7 独立验收通过，R1 → R2 (clean-pass) |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验通过静态 19、单测 580、构建 2、双内核 478（旧入口备用 14173）与 Windows 模拟驱动桌面脚本。Red Check 在测试进程移除原消息身份校验，VCTX-004 如期失败，正常用例通过。证据在 `testing/runs/restore-vue-context/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VCTX-R1-01 | reviewer | major | 3237ed45 | 主回合运行时仍能回填 | 8cadc349 | closed | 双内核独立复现与增量复验，运行中与有排队时禁用，恢复空闲可用，R1 销单且 R2 通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VCTX-001 | tester | 8cadc34953a77b92d26fd048008443f7ae41c0b7 | passed | 恢复声明、失败保稿、回执脱敏与隔离 |
| VCTX-002 | tester | 8cadc34953a77b92d26fd048008443f7ae41c0b7 | passed | 静默消退、手动中断与撤权 |
| VCTX-003 | tester | 8cadc34953a77b92d26fd048008443f7ae41c0b7 | passed | 工作区详情、展示与派生 |
| VCTX-004 | tester | 8cadc34953a77b92d26fd048008443f7ae41c0b7 | passed | 回填归属、空闲、附件和草稿保护 |

独立 tester 在 3237ed45 通过 PV1、静态 19、单测 580、构建 2、双内核 478，额外复现 VCTX-R1-01。8cadc349 独立增量 PV1、候选构建、单测 52、双内核 48 和额外 4 项复验通过。见 `testing/runs/restore-vue-context/tester-*.log`。独立验收使用模拟桥，不覆盖真实驱动、远端、三平台实机或 Git。
