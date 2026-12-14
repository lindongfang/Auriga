# Plan

## Execution Model

基线 1286973d，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

审批、提问和网页授权共享目标模型，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 审批与提问 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/resolve-vue-gates/ | 显式裁决、隔离和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/resolve-vue-gates/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change resolve-vue-gates 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VGAT-001、VGAT-002、VGAT-003、VGAT-004、VGAT-005、VGAT-006 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 1286973d 及六项产物 R1 通过，VGAT-PRE-01 已复核整卡补充说明，PV1 通过。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 网页授权 | 同提交独立验收且高危闭环 | passed | 63f0e4b8be1af80260f681f161d69d6cd5435645，R1 销单，R2 clean-pass，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV1、PV2 通过。4173 已占用，未中断占用进程。依次运行静态、单测、双向构建及双内核测试，旧入口临时使用 14173，候选 4175 不变。通过 17、326、2、186 项。使用合成数据，未访问真实宿主、驱动或授权站点。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VGAT-R1-01 | R1 | blocker | 46560b9b | 子作用域审批未展示，旧夹具误放根历史 | a3a502f4 | closed | VGAT-001、004，修前单测及 Chromium 两档失败 |
| VGAT-R1-02 | R1 | major | 46560b9b | 换代期间可误裁决 | a3a502f4 | closed | VGAT-001，摘要和流先到两项修前失败 |
| VGAT-R1-03 | R1 | minor | 46560b9b | 无差异时误标命令 | a3a502f4 | closed | VGAT-004 及标题检查 |
| VGAT-T-01 | tester | minor | a3a502f4 | 主子会话同键导致定位循环 | 63f0e4b8 | closed | VGAT-004，Chromium 两档修前失败见 red-locate.log |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VGAT-001 | tester | 63f0e4b8be1af80260f681f161d69d6cd5435645 | passed | 授权与目标核对、子作用域和两种换代顺序 |
| VGAT-002 | tester | 63f0e4b8be1af80260f681f161d69d6cd5435645 | passed | 防重复、回执和跨连接隔离 |
| VGAT-003 | tester | 63f0e4b8be1af80260f681f161d69d6cd5435645 | passed | 逐题答案与整卡说明字节上限 |
| VGAT-004 | tester | 63f0e4b8be1af80260f681f161d69d6cd5435645 | passed | 两种内核双视口子待办、审批与取消 |
| VGAT-005 | tester | 63f0e4b8be1af80260f681f161d69d6cd5435645 | passed | 两种内核双视口多题回看和跳过 |
| VGAT-006 | tester | 63f0e4b8be1af80260f681f161d69d6cd5435645 | passed | 两种内核双视口网页授权与只读诊断 |

46560b9b 独立全量通过静态 17、单测 326、构建检查 2、双内核 186。交付审查发现子卡夹具及换代问题。修复前失败见 testing/runs/resolve-vue-gates/red.log、red-browser.log。a3a502f4 独立增量复测通过静态 17、定向单测 79、候选构建和双内核 24。63f0e4b8 独立增量复测候选构建和 24 项双内核回归通过，R2 同会话复核后保持通过，其余继承前次验收。旧入口使用备用回环端口 14173。合成桥不覆盖真实宿主、驱动、授权站点、未载入子历史和其他平台实机。
