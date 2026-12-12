# Harness 上游协作跟踪

本页登记影响 Auriga 集成的上游 PR、验收证据和待跟进事项。Pi 条目核对于 2026-12-12，Codex 条目核对于 2026-12-03。GitHub 链接提供实时状态。

| 事项 | 上游记录 | 当前状态与待办 |
| --- | --- | --- |
| Pi 异步子任务转发 `ctx.ui.confirm()` | [pi-subagents #3428](https://github.com/nicobailon/pi-subagents/pull/3428) | 2026-12-06 关闭，未合并。[维护者说明](https://github.com/nicobailon/pi-subagents/pull/3428#issuecomment-7459542718)指出补丁影响既有测试和子任务 UI 行为，直连客户端也绕过了父会话。建议由子任务经监督通道请求父会话裁决，并先明确无人应答时的行为。 |
| Pi ACP 按已登记的子会话路由审批与裁决 | [pi-acp #12](https://github.com/regadas/pi-acp/pull/12) | 仍开放，暂无评审和 CI 检查记录。原验证依赖上述子任务补丁，仅合入适配器一侧不能复现完整链路。 |
| Codex 子命令审批取消后父任务持续等待 | [Fork 补丁 `29b7942556`](https://github.com/lindongfang/codex/commit/29b79425564050a7b6e54902fa1113da8a88ebf2) | GitHub 拒绝创建上游 PR。Codex 的[贡献指南](https://github.com/openai/codex/blob/main/docs/contributing.md)指定通过 Issue 提交复现和根因。当前保留 fork 补丁，尚未提交 Issue。 |

## 验收证据

- **Pi**。Windows 用两份 PR 源码构建的组合通过真实批准和拒绝。覆盖直接启动的异步子任务，审批归属已登记的子会话，子任务实际收到对应的确认结果。证据仅限配套补丁。[Auriga #256 验收记录](https://github.com/lindongfang/Auriga/pull/256) · [归档计划](../openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/plan.md) · [Pi 原生 RPC 与 ACP 收益评估](test/pi-rpc-assessment.md)
- **Codex**。补丁通过 2 项核心单测与 4 项 V2 集成测试，覆盖子审批取消后父等待收到停止通知。Windows 原提示词复验在出现子审批前被后端 `modelNotFound` 阻断。相同模型的独立对照中，已安装版本完成请求，补丁构建仍收到同样的错误。真实拒绝后父回合收尾仍待验证。[Codex 补丁分支](https://github.com/lindongfang/codex/tree/fix/child-approval-cancel-wait)

## 后续更新

- 有新评审、CI 结果、合入或发布时更新登记。若 Pi 上游提供兼容的父子审批通道，以正式发行版重跑子任务的批准和拒绝，记录适配器、扩展、运行时版本和结果。
- 若 Codex 获得可用的补丁构建和模型组合，重跑原提示词并核对精确的 `cancel`、子命令未执行、子回合与父回合终态。
