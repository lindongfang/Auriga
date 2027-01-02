# V0.1 直聊状态与缓存保护

2027-01-02，L2，基线 `1569b13`。本次只更新[产品总纲](../requirements/000-auriga-product-roadmap.md)、[运行时约束](../architecture/auriga-harness-runtime.md#状态观察与缓存保护)与[需求 002](../requirements/002-direct-session-and-remote-approval.md#验收表)。[上一轮的 11 项验收](phase-one-v01.md)保持原结论。

## 新增验收项

以下为新增需求时的基线。[后续探测](session-status-probe-v01.md)对照了原生事件和节点快照。实践结果见[四态实现与回归验证](session-activity-v01.md)和[缓存与恢复复核](session-acceptance-v01.md)，两项仍为 PARTIAL。

| 项目 | 结果 | 尚缺的证据 |
| --- | --- | --- |
| 直聊状态与子 Agent | PARTIAL | 需求已明确，尚未实现和验证四种状态的汇总。需分别核实 Codex 和 Pi 能否观察到子任务启动、主回合先结束、子任务完成及断线后的状态，防止误报空闲。 |
| 状态跟踪不干扰缓存 | PARTIAL | 尚未执行启用和停用跟踪的对照测试。已有 Pi 前缀一致性测试无法证明新功能不会额外调用模型、恢复会话或写入文件。 |

## 文档检查

`npm run verify` 返回 0，八项门禁通过，Rust 52 项、Node.js 41 项测试通过。`git diff --cached --check` 无输出。对比 `git show 1569b13:docs/requirements/002-direct-session-and-remote-approval.md`，原 11 行验收标准未变，表尾新增 2 行。独立只读复核未发现阻断项。

本次不改变运行逻辑，未重跑双驱动集成、长连接续签和真机测试。现有用例不能覆盖上述新增场景。
