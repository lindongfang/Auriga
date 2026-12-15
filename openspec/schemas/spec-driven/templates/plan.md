# Plan

<!-- 计划仅在无 x-deferred: true 标记且变更进入实施准备时生成，原地维护当前有效状态（不堆叠顶部历史横幅、重复二级标题或微测日记）。遵循 openspec/config.yaml。 -->

## Execution Model

- 主执行者统筹并统一维护 `plan.md` 和 `tasks.md`，可兼任 `coder`。独立 `tester` 设计用例并验收，独立 `reviewer` 审查。主执行者按原结论记录，不能代签。
- 验收与审查由不同执行者承担，不继承开发对话。按实际并行写入冲突隔离工作区与构建目录。
- 适用产物齐备且结构校验通过后启动编码前审查。开发完成后在同一干净提交上验收与审查，优先并行。按 `openspec/config.yaml` 处理阻塞和复核。

## Parallel Assessment

<!-- 列出可并行的工作包；串行部分说明依赖或写范围重叠原因。 -->

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| <!-- WP1 --> | <!-- 需求与可观察结果 --> | <!-- none / WPn --> | <!-- 执行角色 --> | <!-- 真实相对路径 --> | <!-- 提交与实现说明 --> | <!-- 定向或集成检查命令 --> |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| <!-- 1 --> | <!-- WP1 --> | <!-- 依赖或写范围重叠 --> | <!-- 合入后需跑的检查 --> |

## Project Verify

<!-- 涉及外部输入时在对应行写明来源、版本或时效、必要覆盖、允许的等价路径与必须实时验证的部分。执行后分别记录获取情况、核验依据和独立检查结果。 -->

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| <!-- PV1 --> | <!-- 引用 tests.md 用例 ID、命令与目录 --> | <!-- 必验范围、运行前提、可观察的通过条件 --> |

## Code Review

<!-- 由主执行者据实填写 pending、blocked 或 passed。单一领域由一名 reviewer 审查，跨域复杂变更分别记录技术与安全、规格与验收两个视角。首轮有有效 blocker 或 major 时，修复并核实后须独立复审一次，在末列记录 R1 -> R2。 -->

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | <!-- 独立 reviewer --> | <!-- 适用 [Lens-*] 标签与审查重点 --> | 两项结构校验通过，独立审查通过，编码前问题已关闭 | pending | <!-- 规划快照、轮次及审查依据 --> |
| 集成交付门禁 | <!-- 独立 reviewer --> | <!-- 适用 [Lens-*] 标签、提交差异、验收证据 --> | 必验项全部通过，独立验收与审查均通过，问题已关闭 | pending | <!-- 受测提交 SHA、tester 与 reviewer 各自的结论和审查轮次 --> |

## Main E2E

<!-- 二选一：
1) 需要端到端验收时，代码块内只写 `mode: required`（不得保留 reason / basis / alternative_checks 键），并在代码块下方写明真实入口、数据隔离与清理验证。
2) 不适用端到端验收时，使用下方 `mode: not-applicable`，reason 只能取 pure-refactor | docs-only | no-user-surface | isolated-internal-module 之一，basis 为非空字符串，alternative_checks 为非空字符串列表。 -->

```yaml
mode: required
```

## Risks

<!-- 关键技术风险、环境限制与缓解措施。 -->

## Handoff

<!-- 写明确认的要求、产物路径、范围、受审版本及复现入口。验收前核对工作区干净和提交号一致。只移交必要信息，不传开发对话。 -->

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

<!-- 编码前的 Commit SHA 以纯文本 pre-code 开头，空格后注明快照。集成时填写真实提交号。Source 标明提出者、轮次及视角。
Severity 取 blocker | major | minor。Status 取 open | closed | closed (invalid) | closed (by-design)。
优先由原提出者复核，记录修复版本、复核人和依据。原会话无法恢复时另记接替原因、独立接替者及重新核实的证据。 -->

## Verification Results

<!-- 主执行者汇总独立验收与检视。详细日志保存在本地 testing/runs/<change>/。必验项失败、未执行或覆盖不全均不得通过。仅记录、状态或归档变动按 openspec/config.yaml 核对差异后继承结论。 -->

- 受测版本：<!-- 本地工作分支 Git commit SHA（受跟踪文件工作区干净） -->
- 执行者与环境：<!-- tester / reviewer、OS 及关键工具版本 -->
- 验证命令及退出码：<!-- 实际执行的检查入口与结果 -->

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| <!-- 用例ID --> | <!-- 执行者 --> | <!-- commit SHA --> | <!-- passed / failed / not-run --> | <!-- 核心断言结论或受阻原因 --> |

- 未执行项与已知限制：<!-- 明确 none 或如实列出 not-run 原因 -->
- 问题关闭依据：<!-- 稳定 ID、修复 commit 与独立复验者；无问题写 none -->
