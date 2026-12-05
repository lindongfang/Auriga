# client-protocol Delta Specification

## ADDED Requirements

### Requirement: 远程网关热插拔与待审配对请求强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型宿主管控指令 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list` 与 `pairing_request_decide` 及严格同名的响应载荷，新增带安全兜底分支 `Unknown` 的 TLS 供应模式枚举与待审配对状态枚举，向后兼容扩展宿主状态快照的可选远程监听地址与活跃 TLS 公钥指纹字段；配对码响应结构 MUST 在调试输出中强制脱敏隐匿高熵令牌与完整配对码串；全部新增契约 MUST 同步导出至 TypeScript 并保持既有 `v1` 样本零破坏兼容。

#### Scenario: 远程网关与配对请求六类指令往返编解码、旧样本兼容及配对码脱敏

- **WHEN** 构造并编解码 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list` 与 `pairing_request_decide` 全部请求及同名响应载荷、反序列化缺失新字段的旧版 `HostStatusSnapshot` JSON 样本及含未知 TLS 模式字符串的样本，并格式化打印 `RemotePairingCodeResult` 调试输出时
- **THEN** 全部六类指令与响应 MUST 严格按同名 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返；缺失新字段的旧版 `HostStatusSnapshot` MUST 正常反序列化；未知 TLS 模式字符串 MUST 解析至 `Unknown` 兜底分支；`RemotePairingCodeResult` 的 `Debug` 文本 MUST 不包含原始 `pairingCode` 或 `pairingToken` 字符串

#### Scenario: TypeScript 契约逐字同步与前端六类指令强类型推导校验

- **WHEN** 执行跨端 TypeScript 契约漂移检测与 `@auriga/contract-client` 类型测试时
- **THEN** 自动生成的 `contract.ts` MUST 与 Rust 真源逐字一致，且前端强类型传输端口 MUST 精确推导六类新指令的参数与同名响应类型并在负向断言下准确捕获参数或响应类型错误
