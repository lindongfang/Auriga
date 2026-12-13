# Spec Delta

## MODIFIED Requirements

### Requirement: Codex App Server 原生超集协议指令与遥测通知解析

`auriga-harness-protocol` 中的 `codex_app_server` 引擎 MUST 支持在 `turn/start` 携带可选 `effort`、发起 `turn/steer`（强制携带活跃 `expectedTurnId`）、`thread/fork`、`thread/revert`（传递 `{ threadId, beforeTurnId }`，遇 `-32601` MUST 精准返回 `CapabilityUnsupported` 而不猜测退回参数不兼容的旧 `thread/rollback`）与 `review/start`（`delivery: "inline"` 及四类目标），并防御性解析服务端推送的 `turn/diff/updated`、`item/fileChange/patchUpdated`、`thread/tokenUsage/updated` 与 `thread/reverted` 通知；全部新增模型 MUST 对未知扩展与新增字段保持前向容错且对敏感路径、Diff 内容与提示词正文的错误/日志输出持续脱敏。

#### Scenario: 原生超集 RPC 线格式往返、`-32601` 精确映射与遥测通知容错脱敏

- **WHEN** 在 `codex_app_server` 协议与跨进程驱动测试中分别校验 `turn/start(effort)`、`turn/steer(expectedTurnId)`、`thread/fork`、`thread/revert(beforeTurnId)`、`review/start` 的线格式往返、`-32601` 错误返回、含未知额外字段的 `turn/diff/updated` / `item/fileChange/patchUpdated` / `thread/tokenUsage/updated`（含大数/未知字段）解析及含合成路径与代码 Diff 哨兵的协议错误格式化时
- **THEN** 出站 JSONL MUST 省略 `"jsonrpc"` 且字段名与实机 `codex app-server` v2 Schema 精确一致；`thread/revert` 返回 `-32601` MUST 映射为 `DriverError::CapabilityUnsupported`（绝不错误调用 `thread/rollback`）；未知变体或未知字段 MUST 不导致断流，且错误日志与 `Display`/`Debug` 输出 MUST 零泄漏补丁文本与文件路径
