# Plan

## Execution Model

基线 命令中心归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

原生审查与跟随共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 原生审查与跟随 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/start-vue-review/ | 原生审查、互斥、隔离与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/start-vue-review/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change start-vue-review 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VREV-001、VREV-002、VREV-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | a08f2a21 与六产物，PV1 通过，独立编码前 R1-01 minor 自定义指令保真已复核关闭 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 0300b3abf043f34540147523ad2252ea3248ae99，R1 销单，R2 无发现，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 528、构建 2、双内核 374。日志位于 `testing/runs/start-vue-review/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VREV-R1-01 | reviewer | major | 1dba56c2 | 失权、归档、外部预览及迟到流隔离覆盖不足 | 0300b3ab | closed | 补齐回归并明确断连后重选附件，R1 复核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VREV-001 | tester | 0300b3abf043f34540147523ad2252ea3248ae99 | passed | 能力、互斥、失权和离线 |
| VREV-002 | tester | 0300b3abf043f34540147523ad2252ea3248ae99 | passed | 四类目标与焦点恢复 |
| VREV-003 | tester | 0300b3abf043f34540147523ad2252ea3248ae99 | passed | 跟随、错误回执、断连与迟到隔离 |

独立验收 1dba56c2 PV1、PV2 全量通过，静态 19、单测 528、构建 2、双内核 374。0300b3ab 增量 PV1、8 项审查单测、候选构建和双内核 72 项通过。开发定向 WebKit 曾等待附件超时，改为按可访问按钮名断言后开发与独立复测通过。旧端口 14173，模拟桥，未覆盖真实宿主与驱动。日志 testing/runs/start-vue-review/tester-*.log。
