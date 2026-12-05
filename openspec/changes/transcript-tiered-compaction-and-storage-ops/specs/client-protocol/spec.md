## ADDED Requirements

### Requirement: 节点存储账单查询与冷态瘦身强类型指令契约

共享通信协议 MUST 以纯加法方式新增以 `action` 为判别字段的强类型指令 `storage_stats` 与 `storage_compact_cold` 及各自强类型响应模型（`StorageStats` 与 `StorageCompactCold`），新增携带前向兼容兜底分支 `Unknown` 的存储软水位告警类型枚举 `StorageSoftWarningKind`，并在 `TimelineHistoryItem` 上向后兼容扩展可选的 `compactedAtMs` 与 `payloadRawBytes` 字段；全部新增协议结构 MUST 同步导出至 TypeScript 契约、保持与既有 `v1` 线上 JSON 样本零破坏兼容，且前端 `@auriga/contract-client` 强类型命令映射须准确推导参数与响应类型。

#### Scenario: 存储账单与瘦身指令往返编解码、旧样本兼容及未知软水位枚举兜底

- **WHEN** 构造并编解码 `storage_stats`、`storage_compact_cold` 请求与响应载荷，反序列化省略 `compactedAtMs`/`payloadRawBytes` 的旧版 `TimelineHistoryItem` 样本，以及解析包含未知未来软水位类型的 `StorageSoftWarning` JSON 样本时
- **THEN** 新指令与响应 MUST 严格按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返序列化；旧版 `TimelineHistoryItem` MUST 正常反序列化为缺省 `None`；未知软水位告警类型字符串 MUST 安全解析至 `Unknown` 兜底分支而不触发整帧解析失败

#### Scenario: TypeScript 契约逐字同步与前端存储指令强类型推导校验

- **WHEN** 执行跨端 TypeScript 契约漂移检测与 `@auriga/contract-client` 类型检查及单元测试时
- **THEN** 自动生成的 `contract.ts` MUST 与 Rust 真源逐字一致，且前端强类型传输与多节点客户端接口 MUST 精确推导 `storage_stats` 与 `storage_compact_cold` 的入参及响应类型
