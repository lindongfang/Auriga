# client-protocol Delta Specification

## MODIFIED Requirements

### Requirement: 统一顶层协议帧联合与长度前缀硬上限编解码

客户端上行与宿主下行控制通道帧 MUST 收敛为各自带有 `type` 判别字段的顶层 JSON 判别联合，覆盖握手、指令、订阅、状态快照、有序增量、换代重置、慢连接降级、订阅拒绝、订阅关闭与连接断开帧；当单条订阅因权限不足或超过连接并发上限被拒绝时，宿主 MUST 返回关联 `subscriptionId` 的独立订阅拒绝帧（携带公开 `ContractErrorCategory` 与脱敏说明）而不破坏同一连接上其余活跃订阅；长度前缀编解码器在读入 4 字节大端长度头后、分配载荷内存前 MUST 强制校验长度属于 `1` 至 `262144` 字节范围，越界长度头 MUST 立即拒绝。

#### Scenario: 统一帧联合往返序列化与判别字段对齐

- **WHEN** 对全部上行客户端帧与下行宿主帧变体执行 JSON 序列化与反序列化时
- **THEN** 序列化结果 MUST 包含符合 `snake_case` 命名的 `type` 判别字段与 `camelCase` 属性键，且反序列化能够无损还原全部标准帧载荷

#### Scenario: 长度头超过 256 KiB 硬上限或为零时拒绝分配内存

- **WHEN** 向长度前缀帧解码器输入长度头为 `0` 或 `262145` 及以上超大数值的字节流时
- **THEN** 解码器 MUST 在分配任何载荷缓冲之前立即返回帧尺寸越界错误

#### Scenario: 单订阅拒绝帧携带分类错误与消息往返对齐

- **WHEN** 构造并编解码包含 `subscriptionId`、`category`（如 `unauthorized`、`invalid_request`）与脱敏 `message` 的订阅拒绝下行帧及对应 TypeScript 契约时
- **THEN** 线上 JSON MUST 携带 `type: "subscription_rejected"` 与 `camelCase` 字段并无损往返，且生成的 TypeScript 契约与 Rust 真源保持逐字一致
