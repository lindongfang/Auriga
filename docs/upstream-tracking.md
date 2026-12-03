# Harness 上游协作跟踪

本页登记影响 Auriga 集成的上游 PR、验收证据和待跟进事项。GitHub 链接提供实时状态，以下为 2026-12-03 核对结果。

| 事项 | 上游记录 | 当前状态与待办 |
| --- | --- | --- |
| Pi 异步子任务转发 `ctx.ui.confirm()` | [pi-subagents #3428](https://github.com/nicobailon/pi-subagents/pull/3428) | 开放，待审查。Greptile 自动检查通过，自动评审指出 [未启用转发时也会读取 UI 上下文，可能影响现有测试](https://github.com/nicobailon/pi-subagents/pull/3428#discussion_r4784494998)，并要求 [补充变更日志署名](https://github.com/nicobailon/pi-subagents/pull/3428#discussion_r4784495009)。待处理两条意见和维护者评审。 |
| Pi ACP 按已登记的子会话路由审批与裁决 | [pi-acp #12](https://github.com/regadas/pi-acp/pull/12) | 开放，待审查。暂无评审和 CI 检查记录。与 `pi-subagents #3428` 互链，两个补丁需配套使用。 |
| Codex 子命令审批取消后父任务持续等待 | [Fork 补丁 `29b7942556`](https://github.com/lindongfang/codex/commit/29b79425564050a7b6e54902fa1113da8a88ebf2) | GitHub 拒绝创建上游 PR。Codex 的[贡献指南](https://github.com/openai/codex/blob/main/docs/contributing.md)指定通过 Issue 提交复现和根因。当前保留 fork 补丁，尚未提交 Issue。 |

## 验收证据

- **Pi**。Windows 用两份 PR 源码构建的组合通过真实批准和拒绝。覆盖直接启动的异步子任务，审批归属已登记的子会话，子任务实际收到对应的确认结果。公开发行版仍待两边发布兼容版本后复验。[Auriga #256 验收记录](https://github.com/lindongfang/Auriga/pull/256) · [归档计划](../openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/plan.md)
- **Codex**。补丁通过 2 项核心单测与 4 项 V2 集成测试，覆盖子审批取消后父等待收到停止通知。Windows 原提示词复验在出现子审批前被后端 `modelNotFound` 阻断。相同模型的独立对照中，已安装版本完成请求，补丁构建仍收到同样的错误。真实拒绝后父回合收尾仍待验证。[Codex 补丁分支](https://github.com/lindongfang/codex/tree/fix/child-approval-cancel-wait)

## 后续更新

- 有新评审、CI 结果、合入或发布时更新登记。分别记录两条 Pi PR，注明包含对应修复的发行版本。
- 两个兼容版本都发布后，以正式发行版重跑 Pi 子任务的批准和拒绝，记录适配器、扩展、运行时版本和结果。若 Codex 获得可用的补丁构建和模型组合，重跑原提示词并核对精确的 `cancel`、子命令未执行、子回合与父回合终态。
