# Plan

## Execution Model

基于 f6103326 单独交付。主执行者迁入资料并维护记录。tester 和 review 分别独立验收和审查。

## Parallel Assessment

两个交付分支独立准备，分别以各自的主干索引为基础追加。合入前核实索引和检查结果。单个分支在开发完成后并行验收与审查。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 迁入并核对 | 无 | coder | docs/README.md、docs/plans 下两份规划 | 原稿和主干索引 | PV1、PV2 |
| WP2 | 核实交付范围与验收 | WP1 | tester、review | 只读，主执行者维护本目录 | 逐例结论和审查 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 以原始资料为准 | 按用例核查内容和导航 |
| 2 | WP2 | 同版确认 | 归档后的规格、差异和 PR 检查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 仓库根，逐份 diff 及索引检查 | PPN-001，原稿语义和决策边界保留 |
| PV2 | 仓库根，校验文档相对路径与锚点，核对 git diff | PPN-002，导航可达、仅文档变更 |
| PV3 | 根目录 `node testing/suites/verify-suite.mjs --change publish-product-planning-notes`、`npm run check:spec`、`git diff --check` | PPN-001、PPN-002，退出 0，归档后复验后两项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | review | [Lens-Governance] 范围、基准和资料边界 | 结构校验和独立审查通过 | passed | pre-code f6103326 规划 R1，单变更与全仓规格通过，独立审查无阻断项 |
| 集成交付门禁 | review | [Lens-Governance] 交付差异与验证输入 | 同版独立验收、审查通过且问题关闭 | passed | 9332b98dca7cb6fc4b6eaafd3d56cac72004f6f3 R1，原稿、索引及 9 项差异核对通过，无发现 |

## Main E2E

```yaml
mode: not-applicable
reason: docs-only
basis: 两份规划及索引不改变产品行为
alternative_checks:
  - 原稿逐项对照和相对链接核验
  - 规格与提交范围检查
```

## Risks

链接可能指向旧模块。核实当前路径并区分早期调研与现行契约。

## Handoff

以本目录提案、设计和用例为准，来源是旧工作树 fc0232cf 及用户新增资料。核对干净受测提交，不从原始工作树提交。验证仅限本次交付。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |


## Verification Results

独立验收通过。仅收录资料，无长期套件或规格调整。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PPN-001 | tester | 9332b98d | passed | Idea 原稿一致，竞争分析仅补历史说明并更新路径。未复核外部调研。 |
| PPN-002 | tester | 9332b98d | passed | 26 处链接含两处锚点有效，索引增两项，范围、单变更、全仓规格和差异检查通过。 |
