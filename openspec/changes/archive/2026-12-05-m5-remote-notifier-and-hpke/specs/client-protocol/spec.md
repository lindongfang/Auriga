# Spec Delta

## ADDED Requirements

### Requirement: 推送目标自助绑定强类型指令与定长 HPKE 摘要明文契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `push_target_register`（携带目标中继设备标识与标准 Base64 编码 P-256 HPKE 公钥）与 `push_target_unregister` 及各自强类型响应载荷（返回随机不透明推送路由标识或注销确认状态），并在调试输出中强制脱敏隐匿 HPKE 公钥文本；契约同时 MUST 定义面向接收端解码的 `AttentionDigestPlaintext` 强类型内层明文结构（仅包含结构版本、待决审批计数、异常运行计数、不透明审批与会话短标识列表及生成时间戳，严禁携带提示词、工具参数、路径或正文），向后兼容扩展 `AttentionDigestEnvelope` 的可选默认单调修订号字段及 `PairedDeviceSummary` 的可选脱敏推送绑定状态摘要字段，并声明对应的特性协商标识常量；全部契约变更 MUST 同步导出至 TypeScript 契约与 `v1` 线上消息样本。

#### Scenario: 推送绑定指令、摘要明文与扩展字段往返序列化及旧版兼容与脱敏

- **WHEN** 构造并编解码 `push_target_register` / `push_target_unregister` 指令及响应、`AttentionDigestPlaintext`、携带或省略 `revision` 的 `AttentionDigestEnvelope` 样本以及携带或省略推送绑定摘要字段的 `PairedDeviceSummary` 样本，并格式化输出 `PushTargetRegisterParams` 的调试文本时
- **THEN** 新指令与结构 MUST 精确按 `snake_case` 判别字段与 `camelCase` 属性键无损往返；省略新增可选默认字段的旧版 `v1` 样本 MUST 正常反序列化兼容；`PushTargetRegisterParams` 的调试输出 MUST 不包含原始 `hpkePublicKeyB64` 内容

#### Scenario: TypeScript 契约零漂移与新增推送指令双向类型推导

- **WHEN** 执行跨端 TypeScript 契约漂移检测与 `@auriga/contract-client` 严格类型校验及单元测试时
- **THEN** 生成的 `contract.ts` MUST 与 Rust 契约真源逐字一致，且前端强类型命令映射 MUST 精确推导 `push_target_register` 与 `push_target_unregister` 的请求参数与响应类型
