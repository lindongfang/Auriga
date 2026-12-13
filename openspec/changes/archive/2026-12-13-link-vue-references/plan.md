# Plan

## Execution Model

基线 d7dfb1d5，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

用户消息与文件定位共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 用户消息与文件定位 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/link-vue-references/ | 会话与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/link-vue-references/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change link-vue-references 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VREF-001、VREF-002 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | d7dfb1d5 与六产物，独立 R1 和 PV1 通过，无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 文件来源 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 38597ddfea72e97ae2281b8e90a4be91589a608d 独立验收与 R1 增量复核通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验通过静态 19、单测 602、构建 2、双内核 494（旧入口备用 14173）。Red Check 在测试进程移除相对路径保护，VREF-001 五例失败，正常用例通过。证据在 `testing/runs/link-vue-references/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VREF-R1-01 | reviewer | minor | fe9c22c7 | 保留坐标 old: 会生成无效按钮 | 38597ddf | closed | 排除旧版坐标并保留目录内同名文件，独立验收与复审通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VREF-001 | tester | 38597ddfea72e97ae2281b8e90a4be91589a608d | passed | 前缀识别、复制、旧版坐标与只读隔离 |
| VREF-002 | tester | 38597ddfea72e97ae2281b8e90a4be91589a608d | passed | 实时定位、异常、迟到清单、焦点与草稿 |

独立 tester 在 fe9c22c7 通过 PV1、静态 19、单测 602、构建 2、双内核 494，附加只读入口验证 8 项。38597ddf 开发增量通过静态、单测 61、候选构建和双内核 92，独立增量 PV1、单测 24、候选构建和双内核 52 通过。见 `testing/runs/link-vue-references/tester-*.log`，模拟桥不覆盖真实授权、文件、远程连接与三平台实机。
