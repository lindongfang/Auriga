## ADDED Requirements

### Requirement: 会话后台预热强类型指令契约与跨端同步

共享通信协议 MUST 新增以 `action: "session_prewarm"` 为判别字段的强类型单会话指令 `CommandPayload::SessionPrewarm`（携带 `camelCase` 字段 `sessionId`）与对应强类型响应 `CommandResponse::SessionPrewarm`（返回 `sessionId`、`generation` 与 `alreadyWarm` 布尔标识）；该指令 MUST 不向线上暴露 `durability` 或内部调度参数，保持既有 `v1` 线上 JSON 消息样本零破坏兼容，并 MUST 同步导出至 TypeScript 契约且在前端 `SessionTransportPort` 正负向编译期类型断言下严格校验通过。

#### Scenario: `session_prewarm` 指令往返编解码、旧版兼容与 TypeScript 契约逐字同步

- **WHEN** 构造并编解码 `CommandPayload::SessionPrewarm` 与 `CommandResponse::SessionPrewarm`（分别覆盖 `alreadyWarm: false` 与 `alreadyWarm: true`）、回归解析全量 `v1` 线上消息样本，并执行 `ts_bindings` 漂移检测与前端强类型传输端口正负向类型检查时
- **THEN** 线上 JSON MUST 精确携带 `action: "session_prewarm"` 与 `camelCase` 属性键（`sessionId`、`generation`、`alreadyWarm`）并无损往返；既有 `v1` 样本 MUST 100% 保持兼容；生成的 `contract.ts` MUST 与 Rust 真源逐字一致且前端错误参数或响应类型误配 MUST 触发编译期报错
