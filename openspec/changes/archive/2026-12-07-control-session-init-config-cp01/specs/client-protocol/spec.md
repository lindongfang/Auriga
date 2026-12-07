# Spec Delta: client-protocol

## MODIFIED Requirements

### Requirement: 会话重命名与运行配置动态切换强类型指令契约

共享通信协议 MUST 新增强类型会话指令 `session_rename`（`SessionRenameParams`，自定义脱敏 `Debug` 隐匿标题原文）与 `session_config_update`（`SessionConfigUpdateParams`），成功均返回 `SessionSummary`；`SessionCreateParams` 与 `SessionSummary` MUST 向后兼容扩展可选 `model` 与 `permissionMode` 且自定义脱敏 `Debug`；控制面 MUST 对两条指令及 `session_create` 初始配置参数强制执行 `SessionWriteToken` 鉴权与真实语法、能力及候选枚举校验（未配置能力的默认窄端口返回 `CapabilityUnsupported`，已知枚举越界或空白返回 `InvalidRequest`，合法参数生效并准确反映于 `SessionSummary`，绝不静默丢弃）。

#### Scenario: `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权

- **WHEN** 构造并编解码 `session_rename`（覆盖非空标题与 `title: null` 恢复默认）、`session_config_update`（可选 `model` / `permissionMode`）、携带或省略 `model`/`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary`，格式化打印其 `Debug` 输出，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 分别调用控制面 `session_rename`、`session_config_update` 或带新字段的 `session_create` 时
- **THEN** 全部合法请求与 `SessionSummary` 响应 MUST 按 `snake_case` `action` 与 `camelCase` 属性键无损往返且省略新字段的旧版样本正常解码；`SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 的 `Debug` 文本 MUST 不包含标题原文或工作区路径；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；`session_rename`、`session_config_update` 与带初始 `model`/`permissionMode` 的 `session_create` 对 `LocalOwner`/`RemoteClient` 的实际语法与能力校验 MUST 生效（不存在会话或空白/越界参数返回 `InvalidRequest`，未声明对应能力维度的默认桩返回 `CapabilityUnsupported`，合法初始配置创建成功并在 `SessionSummary` 回显，绝不静默丢弃）
