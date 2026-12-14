# Plan

## Execution Model

基线 4937c672，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

任务、变更与委派卡片共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 任务、变更与委派卡片 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/connect-vue-cards/ | 会话与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/connect-vue-cards/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change connect-vue-cards 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VCARD-001、VCARD-002、VCARD-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 4937c672 与六产物，独立 R1 和 PV1 通过，无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 来源归属 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | af33561128b84ee24022b2ef415f4b81529f6771 独立验收与 R1 复审通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验通过静态 19、单测 626、构建 2、双内核 522（旧入口备用 14173）。增补冲突与迟到用例后静态、卡片单测 4、候选构建与双内核 24 通过。Red Check 在测试进程移除委派冲突校验，VCARD-003 如期失败，正常用例通过。证据在 `testing/runs/connect-vue-cards/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VCARD-R1-01 | reviewer | minor | 388c293d | 无 git 分隔符时聚合补丁第二组文件头误算进正文 | af335611 | closed | 按补丁区间计数，三文件复现从 +5 −4 修正为 +3 −2，独立复验与审查通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VCARD-001 | tester | af33561128b84ee24022b2ef415f4b81529f6771 | passed | 主子任务进度与只读清单 |
| VCARD-002 | tester | af33561128b84ee24022b2ef415f4b81529f6771 | passed | 文件头、预览统计、快照与返回 |
| VCARD-003 | tester | af33561128b84ee24022b2ef415f4b81529f6771 | passed | 祖先计数、冲突保护、来源与迟到结果 |

独立 tester 在 388c293d 通过 PV1、静态 19、单测 626、构建 2。双内核首轮 528/530，WebKit VPRM-006、WKBN-020-B 各超时一次，同提交各复测三次通过，原因未明。新增卡片 24 项和额外探针 12 项全部通过。af335611 开发增量通过静态、单测 21、候选构建及双内核 76（含两组曾超时用例），独立增量 PV1、单测 5、候选构建、双内核 58 通过。见 `testing/runs/connect-vue-cards/tester-*.log`。模拟桥未验证真实宿主、远端授权或驱动。
