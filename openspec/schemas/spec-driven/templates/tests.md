# Tests

<!-- 非冻结变更进入实施准备后由独立 tester 编写。先自查编号、映射和可执行性，交主执行者在计划与任务齐备后统一校验。
只写可重复执行的用例定义；运行日志另存本地被忽略的 `testing/runs/<change>/`（文档内勿用超链接指向被忽略目录），主执行者将精简摘要回填 plan.md。
保留稳定编号和标题（不与既有长期套件或活跃变更重复，除非修订所属能力既有 ID），每例正文只必填“用例级别、操作步骤、预期结果”三项。
LX 仅用于无法通过工具验证、必须人工判断的场景；缺环境/凭据/入口记 not-run，不自动转 LX。
补齐真实内容后删除示例占位行。完整规则见 openspec/config.yaml。 -->

## 共用执行条件与真实边界

<!-- 标明必验用例、运行前提和适用范围。按需说明数据目录、端口、进程隔离及清理，区分真实依赖和可控替身。 -->

## 需求关联

<!-- 逐行 100% 覆盖本变更 specs/<capability>/spec.md 中全部 ADDED / MODIFIED 的 Requirement 与 Scenario（多场景可用顿号“、”分隔）。
跨能力长期回归另表使用 openspec/specs/<capability>/spec.md；skip_specs: true 变更须 100% 覆盖 proposal.md Success Criteria 的全部 SCn：| proposal.md | Success Criteria | SC1 | CAP-001 |。 -->

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/<capability>/spec.md | <Requirement 名称> | <Scenario 名称> | CAP-001 |

## Cases

### CAP-001 用例标题

- 用例级别：L5
- 操作步骤：替换为可执行的操作或命令，必要前提与清理要求直接写在步骤里
- 预期结果：替换为可观察、可独立判断通过或不通过的结果
