## ADDED Requirements

### Requirement: TypeScript 扩展状态的运行时兼容

共享 TypeScript 客户端 MUST 在交付只读扩展成功响应前将 subscriptions 和 grants 的未来事件字符串转为 unknown，保留顺序、已知项和其余数据，且不得更改原始帧。

#### Scenario: 客户端直接接收新版节点的扩展状态
- **WHEN** 已就绪的 TypeScript 传输端口收到与请求匹配、未经 Rust 解码的扩展状态 JSON 帧
- **THEN** 两组列表中的未来事件 MUST 原位对应为 unknown，已知项与其余字段不变，后续请求可正常完成
