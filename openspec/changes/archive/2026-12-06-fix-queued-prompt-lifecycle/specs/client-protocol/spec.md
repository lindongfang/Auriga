# Spec Delta

## MODIFIED Requirements

### Requirement: 协议加法演进与安全枚举失败关闭兜底

协议对象反序列化 MUST 忽略未识别的扩展字段；全部线上枚举遇到未知枚举字符串时 SHALL 解析至兜底未知分支而不得导致整帧反序列化崩溃；任何涉及准入与授权判断的安全相关枚举在遇到未知变体时 MUST 一律执行失败关闭；时间线增量载荷与历史条目模型 SHALL 支持向后兼容的可选用户提示词状态枚举（`UserPromptStatus`，包含 `cancelled_queued` 与非安全敏感兜底 `Unknown`），常规已派发提示词与旧版历史载荷省略该字段时 MUST 默认反序列化为缺省值并按加法规则零破坏兼容。

#### Scenario: 含未知扩展字段与未知非安全枚举值的前向兼容解析

- **WHEN** 接收包含未知扩展字段或诸如未知时间线条目类型、未知关闭原因等未知枚举字符串的控制帧时
- **THEN** 解码 SHALL 成功返回对应结构的未知兜底分支，而不因单个未知枚举值导致连接帧解析失败

#### Scenario: 未知客户端形态与未知权限范围失败关闭

- **WHEN** 本机准入、远程准入或网关校验遇到解析为未知兜底分支的客户端形态或权限范围时
- **THEN** 准入闸门与网关 MUST 拒绝授予任何会话读写、管理或监听权限并返回未授权错误

#### Scenario: 排队取消用户提示状态枚举前向兼容、省略兼容及跨端契约同步

- **WHEN** 分别构造并编解码携带 `promptStatus: "cancelled_queued"` 与省略 `promptStatus` 的 `TimelineDelta` / `TimelineHistoryItem` 样本、反序列化含未知 `promptStatus` 字符串的 JSON，并运行 TypeScript 契约与 JSON Schema 零漂移校验时
- **THEN** `cancelled_queued` 载荷 MUST 严格按 `camelCase` / `snake_case` 无损往返；省略字段的旧版样本 MUST 正常反序列化为缺省值；未知 `promptStatus` 字符串 MUST 安全解析至 `Unknown` 而不引发整帧解析失败；`contract.ts` 与 `auriga-protocol.v1.schema.json` MUST 与 Rust 真源逐字一致
