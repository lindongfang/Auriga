# Spec Delta: client-protocol

## ADDED Requirements

### Requirement: 受控宿主机目录创建强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `host_create_directory`（请求载荷 `{ parentPath, name }` 与响应载荷 `{ path, name, parentPath }` 均实现全路径与目录名脱敏 `Debug`）；控制面 MUST 归类为 `Ephemeral` 幂等、校验 `SessionWriteToken` 并委托工作区端口执行，且将宿主端父目录无效、名称非法、重名已存在、无写权限及能力未装配等结果映射为脱敏中文公开错误；闭合指令集同步扩展至 `43` 类并与 TS 及 JSON Schema 零漂移一致。

#### Scenario: `host_create_directory` 往返编解码、路径脱敏、写令牌鉴权、细化错误透传及 43 变体跨端零漂移

- **WHEN** 构造并编解码携带 `parentPath`（含 `~/...` 与完整路径）和 `name` 的 `host_create_directory` 请求及包含 `path` / `name` / `parentPath` 的响应，校验其 `Debug` 文本脱敏输出，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及已撤销设备调用控制面（覆盖同键同参缓存命中、同键异参冲突与默认 `NoopWorkspaceFsPort` 及各类 `HostCreateDirectoryError` 细化错误回显），并执行无更新环境变量的 `ts_bindings` 与 `json_schema` 零漂移校验时
- **THEN** 全部合法请求与响应 MUST 精确按 `snake_case` `action: "host_create_directory"` 与 `camelCase` 属性键无损往返，`Debug` 文本 MUST 不包含任何路径或目录名原文；控制面对 `LocalAdmin`、`RemoteNotifier` 与撤销设备 MUST 返回 `Unauthorized` 且零调用底层端口，对 `LocalOwner` 与 `RemoteClient` MUST 登记 `Ephemeral` 幂等、转发请求、拦截同键异参冲突并精确透传脱敏中文错误信息；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `43` 个闭合指令变体）MUST 与 Rust 真源逐字一致
