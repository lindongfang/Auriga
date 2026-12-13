# Plan

## Execution Model

基线 4aed85ef，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

浏览与创建目录共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 浏览与创建目录 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/browse-vue-folders/ | 目录浏览、创建与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/browse-vue-folders/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change browse-vue-folders 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VFLD-001、VFLD-002、VFLD-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 4aed85ef 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 022c8bbef4f450e130573395f62cd67c2704dd1a，R1 复核与独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 552、构建 2、双内核 422，Red Check 在测试进程放宽字节上限后 VFLD-002 如期失败，正常检查通过。日志位于 `testing/runs/browse-vue-folders/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VFLD-R1-01 | reviewer | minor | 2d9d950e | 输入法组合期按 Esc 引起新建条退出 | 022c8bbe | closed | 双内核宽窄视口修复前 4 项复现，修复后独立复验与 R1 复核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VFLD-001 | tester | 022c8bbef4f450e130573395f62cd67c2704dd1a | passed | 本机和远程导航、筛选、路径回填通过 |
| VFLD-002 | tester | 022c8bbef4f450e130573395f62cd67c2704dd1a | passed | 单层创建校验和失败恢复通过 |
| VFLD-003 | tester | 022c8bbef4f450e130573395f62cd67c2704dd1a | passed | 嵌套焦点、失权隔离和模拟组合期 Esc 通过 |

独立 tester 在 2d9d950e 通过 PV1、静态 19、单测 552、构建 2、双内核 422。022c8bbe 开发全量复跑通过，独立增量 PV1、单测 24、构建 2、双内核 84 通过。证据位于 `testing/runs/browse-vue-folders/` 下的 tester-*.log、ime-red.log、ime-full.log。使用模拟桌面桥和输入事件，未覆盖真实文件系统、系统输入法、远程连接与驱动。
