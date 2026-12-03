# Spec Delta

## ADDED Requirements

### Requirement: 标准 ACP 原生会话列举与原生删除方法

下行 ACP 驱动 MUST 支持标准 `session/list`（含分页游标 `cursor` 与 `nextCursor` 及每项原生会话的 `sessionId`、`cwd`、`title`、`updatedAt`）与 `session/delete` 方法的发送与无损扩展编解码；反序列化时 MUST 无损保留未知扩展字段与大整数原始词法，并在对端 Harness 返回方法不存在（`-32601`）时精确映射并返回能力不支持错误而不静默忽略。

#### Scenario: 标准 `session/list`、`session/delete` 扩展保真与 `-32601` 能力不支持透传

- **WHEN** 向下行标准 ACP 子进程发送 `session/list` 分页请求与 `session/delete` 请求，并在“对端返回带未知扩展字段成功结果”和“对端返回 JSON-RPC `-32601` 方法未找到”两种情况下校验响应时
- **THEN** 成功响应 MUST 无损保留所有会话字段与未知扩展键值；当对端返回 `-32601` 时，驱动 MUST 明确返回 `CapabilityUnsupported` 错误而不得伪造成功结果
