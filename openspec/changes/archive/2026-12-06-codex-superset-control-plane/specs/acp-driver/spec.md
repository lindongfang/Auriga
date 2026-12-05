## ADDED Requirements

### Requirement: Codex App Server 原生超集协议指令与遥测通知解析

`auriga-harness-driver` 中的 `codex_app_server` 引擎 MUST 支持在 `turn/start` 携带可选 `effort`、发起 `turn/steer`（强制携带活跃 `expectedTurnId`）、`thread/fork`、`thread/revert`（传递 `{ threadId, beforeTurnId }`，遇 `-32601` MUST 精准返回 `CapabilityUnsupported` 而不猜测退回参数不兼容的旧 `thread/rollback`）与 `review/start`（`delivery: "inline"` 及四类目标），并防御性解析服务端推送的 `turn/diff/updated`、`item/fileChange/patchUpdated`、`thread/tokenUsage/updated` 与 `thread/reverted` 通知；全部新增模型 MUST 对未知扩展与新增字段保持前向容错且对敏感路径、Diff 内容与提示词正文的错误/日志输出持续脱敏。

#### Scenario: 原生超集 RPC 线格式往返、`-32601` 精确映射与遥测通知容错脱敏

- **WHEN** 在 `codex_app_server` 协议与跨进程驱动测试中分别校验 `turn/start(effort)`、`turn/steer(expectedTurnId)`、`thread/fork`、`thread/revert(beforeTurnId)`、`review/start` 的线格式往返、`-32601` 错误返回、含未知额外字段的 `turn/diff/updated` / `item/fileChange/patchUpdated` / `thread/tokenUsage/updated`（含大数/未知字段）解析及含合成路径与代码 Diff 哨兵的协议错误格式化时
- **THEN** 出站 JSONL MUST 省略 `"jsonrpc"` 且字段名与实机 `codex app-server` v2 Schema 精确一致；`thread/revert` 返回 `-32601` MUST 映射为 `DriverError::CapabilityUnsupported`（绝不错误调用 `thread/rollback`）；未知变体或未知字段 MUST 不导致断流，且错误日志与 `Display`/`Debug` 输出 MUST 零泄漏补丁文本与文件路径

### Requirement: 双轨静态能力矩阵、严格不虚报不静默丢弃与 `DriverRegistry` 接入范式

`HostHarnessAdapter`、`AcpBackend` 与 `CodexAppServerBackend` MUST 按静态选定轨道精确返回各自真实的 `HarnessCapabilities`（标准 ACP 轨如实声明不支持原生 `effort`/`steer`/`fork`/`revert`/`review`/结构化 `FileDiff`/`TurnUsage`，Codex 原生轨按实测能力声明支持并开放可配置 `supportedEfforts`）；当请求携带当前生效轨道不支持的 `effort` 或超集操作时，驱动层 MUST 显式返回 `CapabilityUnsupported` 并严禁静默丢弃参数或跨轨切换；同时仓库架构文档 MUST 沉淀标准化的多驱动 `DriverTrack` + `HarnessCapabilities` 接入范式，供后续 `pi --mode rpc` 等原生驱动低成本复用。

#### Scenario: 能力声明诚实性、不支持能力显式拒绝与双轨选路能力一致

- **WHEN** 分别查询标准 ACP 轨（含 `"codex"` 在 `AURIGA_CODEX_DRIVER=acp` 与仅注册 ACP 命令场景）与 Codex 原生轨的 `HarnessCapabilities`，并向不支持 `effort`、`steer`、`fork`、`revert` 或 `review` 的轨道提交对应超集请求时
- **THEN** 标准 ACP 轨 MUST 如实上报不支持原生超集且调用超集能力 MUST 立即返回 `CapabilityUnsupported`（不得静默丢弃 `effort` 或伪装成功）；Codex 原生轨 `HostHarnessAdapter` 诊断与运行时配置视图 MUST 精确呈现其原生 `DriverTrack::Native` 能力矩阵
