# Spec Delta: client-protocol

## ADDED Requirements

### Requirement: 受控宿主机目录浏览强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `host_list_directories`（请求/响应实现全路径与目录名脱敏 `Debug`）；控制面 MUST 归类为 `Ephemeral` 幂等、校验 `SessionWriteToken` 并委托工作区端口执行；闭合指令集同步扩展至 `42` 类并与 TS 及 JSON Schema 零漂移一致。

#### Scenario: `host_list_directories` 往返编解码、路径脱敏、写令牌鉴权及 42 变体跨端零漂移

- **WHEN** 构造并编解码省略 `path`、携带 `~/...` 与完整路径的 `host_list_directories` 请求及含 `roots` / `homePath` / `isGitRepo` 与 `truncated` 标记的响应，校验其 `Debug` 文本脱敏输出，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及已撤销设备调用控制面（含同键同参缓存命中与同键异参冲突），并执行无更新环境变量的 `ts_bindings` 与 `json_schema` 零漂移校验时
- **THEN** 全部合法请求与响应 MUST 精确按 `snake_case` `action: "host_list_directories"` 与 `camelCase` 属性键无损往返，`Debug` 文本 MUST 不包含任何路径或子目录名称原文；控制面对 `LocalAdmin`、`RemoteNotifier` 与撤销设备 MUST 返回 `Unauthorized` 且零调用底层端口，对 `LocalOwner` 与 `RemoteClient` MUST 登记 `Ephemeral` 幂等并正常转发及拦截同键异参冲突；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `42` 个闭合指令变体）MUST 与 Rust 真源逐字一致
