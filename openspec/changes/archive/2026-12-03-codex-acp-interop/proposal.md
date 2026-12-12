# Proposal

## Why

Windows 上的 `DAEM-007` 已经使用真实 `codex-acp` 2.13.0 和本机 Codex CLI 0.172.0 复现失败。适配器要求标准 ACP v2 握手和回合生命周期，Auriga 目前在 v2 请求中使用 v1 字段，并把提示词确认当成完整回合响应。此修复为后续真实 Codex 主子会话验收建立可工作的单会话基线。

## Success Criteria

- **用户要求**：“这部分在新的worktree分支修改，不要影响当前分支的开发”。从 `main` 在 `fix/codex-acp-interop` 独立工作区修复真实 Codex ACP，保留原 M2-2 草稿。Tauri 桌面拓扑仍按路线图另行实测。
- **SC1**：严格 v2 服务端接受首帧。仅支持 v1 的服务端仍能完成协商，并收到包含 `mcpServers` 数组的 v1 会话请求。不支持的版本继续拒连并回收进程。
- **SC2**：v2 的 `session/prompt` 提交确认与前台工作终态分别处理。单个本机会话能接收真实文本增量、按有效状态迁移结束回合，取消或超时有明确结果。v1 保持由 RPC 的 `stopReason` 结束回合，结构化内容与未知扩展继续保真。
- **SC3**：三平台自动化使用仓库编译出的确定性 ACP 子进程。真实 `DAEM-007` 使用隔离的本地 Auriga 数据、固定外部适配器与现有登录，验证真实模型输出、有序增量、回合终态、进程树回收和日志脱敏。缺少外部前提记录 `not-run`。

## What Changes

- 按握手版本处理 ACP 初始化的实现信息与能力字段，以及会话启动参数。
- 实现 v2 确认回包与 `state_update` 的分工，保留 v1 流程，区分用户消息与模型输出。
- 以标准协议样本加固模拟 Harness，并完善 `DAEM-007` 的截止时间和验收断言。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `acp-driver`：明确 v1/v2 初始化与提示词生命周期的线上语义。

## Impact

- 修改 `auriga-harness-driver`、`auriga-host` 与对应测试。沿用现有外部适配器入口、进程组、控制面准入、会话串行定序及存储边界。
- 真实适配器是本地 L6 前提。工作区及 CI 无新增产品依赖，无上行客户端协议或数据库迁移。M2-2 接入时需要以协商后的字段和生命周期为基础重新核对覆盖。

## Exploration

- 直接 stdio 对照已验证。当前请求 `protocolVersion: 2` 加 `clientInfo` 返回 `-32602` 并指出 `info`。改用 `info` 后 v2 能创建会话，响应 `messageId`，随后输出 `agent_message_chunk` 和 `state_update(idle, end_turn)`。v1 模式缺少 `mcpServers` 时创建会话返回 `-32602`，传空数组后收到模型增量及 `stopReason: end_turn`。
- 本机 `codex login status` 返回已通过 ChatGPT 登录。Codex 自带 stdio 入口使用 App Server 协议，标准 ACP 由 `@agentclientprotocol/codex-acp` 提供。
- 沿用 [领域术语表](../../../../docs/architecture/glossary.md) 中的会话定序和通信术语。现有模块边界足以表达此修复。
