# Plan

## Execution Model

基于 f6103326 单独交付。主执行者迁入资料并维护记录。tester 和 review 分别独立验收和审查。

## Parallel Assessment

两个交付分支独立准备，分别以各自的主干索引为基础追加。合入前核实索引和检查结果。单个分支在开发完成后并行验收与审查。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 迁入并核对 | 无 | coder | docs/README.md、docs/prototypes、.agents/skills/html-canvas | 可重建的评审原型、工具与说明 | PV1、PV2 |
| WP2 | 核实交付范围与验收 | WP1 | tester、review | 只读，主执行者维护本目录 | 逐例结论和审查 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 以原始资料为准 | 按用例核查内容和导航 |
| 2 | WP2 | 同版确认 | 归档后的规格、差异和 PR 检查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 仓库根，隔离副本运行 `node docs/prototypes/generate-canvas.mjs` | WHC-001，全部 27 帧路径和内容相同 |
| PV2 | 仓库根，使用技能 CLI 的 --no-open 选项启动副本，读取 /api/board 后关闭，核对 git diff | WHC-002，仅回环、无个人反馈、清单和内容正确 |
| PV3 | 根目录 `node testing/suites/verify-suite.mjs --change publish-workbench-html-canvas`、`npm run check:spec`、`git diff --check` | WHC-001、WHC-002，退出 0，归档后复验后两项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | review | [Lens-Frontend] [Lens-Governance] 范围、基准和资料边界 | 结构校验和独立审查通过 | passed | pre-code f6103326 规划 R1，单变更与全仓规格通过，独立审查无阻断项 |
| 集成交付门禁 | review | [Lens-Frontend] [Lens-Governance] 交付差异与验证输入 | 同版独立验收、审查通过且问题关闭 | passed | 90f128db8c433cf9cd6c3d4fb1f78cf0357c5704 R1，原型、工具和同版验收复核通过，WHC-R1-01 已关闭 |

## Main E2E

```yaml
mode: required
```

隔离目录使用 Node 22 生成评审页，真实本地服务验证帧内容，结束关闭进程，不读写工作区批注。

## Risks

误带本地反馈或错用主干旧原型。排除生成目录并按已有评审页逐一核对。

## Handoff

以本目录提案、设计和用例为准，来源是旧工作树 fc0232cf 及用户新增资料。核对干净受测提交，不从原始工作树提交。验证仅限本次交付。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

| WHC-R1-01 | review R1 前端 | minor | 1d7eef42 | Git 文本转换损坏四张 WebP 示例图 | 90f128db | closed | 二进制规则修复后双方核对 Git 对象与原图一致，RIFF 长度正确 |

## Verification Results

独立验收通过。仅收录资料，无长期套件或规格调整。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WHC-001 | tester | 90f128db | passed | Node 22.20.0 从 Git 归档重建六组 2/3/4/5/7/6 帧，27 帧路径与字节一致。 |
| WHC-002 | tester | 90f128db | passed | 回环接口 200，分组、内容一致，批注为空。7 处链接、MIT 来源、个人状态隔离、四张原图、规格与差异检查通过。 |
