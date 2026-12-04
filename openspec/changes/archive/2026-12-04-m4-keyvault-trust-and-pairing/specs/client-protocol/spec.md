# client-protocol Delta Specification

## ADDED Requirements

### Requirement: 设备信任管理强类型指令、配对状态快照与脱敏断言契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型宿主管控指令 `device_list`、`device_approve` 与 `device_revoke` 及对应结构化响应载荷，新增 `WatchTopic::PairedDevices` 及其对应状态快照，新增携带安全兜底分支 `Unknown` 的密钥保护级别枚举并向后兼容扩展宿主实时状态快照与脱敏环境诊断摘要（包含节点公钥指纹、密钥保护级别与账本篡改计数）；`DeviceAssertion` 调试输出 MUST 强制脱敏隐匿紧凑签名串；全部新增数据结构 MUST 同步导出至 TypeScript 契约并保持与既有 `v1` 线上 JSON 样本的无损兼容。

#### Scenario: 设备管理指令、PairedDevices 快照往返序列化与旧版样本兼容

- **WHEN** 序列化及反序列化 `device_list`、`device_approve`、`device_revoke` 指令与响应、`WatchTopic::PairedDevices` 快照、包含新字段或缺失新字段的旧版 `HostStatusSnapshot` 与 `HostDoctorSummary` 样本，以及含未知密钥保护级别字符串的 JSON 时
- **THEN** 新指令与快照 MUST 严格按 `snake_case` 判别字段与 `camelCase` 属性键无损往返；缺失新字段的旧版样本 MUST 正常反序列化为默认兜底值；未知密钥保护级别字符串 MUST 安全解析至 `Unknown` 分支；`DeviceAssertion` 的调试文本输出 MUST 不包含原始 `compactJws` 字符串

#### Scenario: TypeScript 契约生成逐字一致与前端强类型传输映射同步

- **WHEN** 执行跨端契约漂移检测与 `@auriga/contract-client` 严格 TypeScript 类型及单元测试时
- **THEN** 自动生成的 TypeScript 契约定义 MUST 与 Rust 契约真源逐字一致，且前端强类型命令映射与 `Watch` 主题映射 MUST 精确推导三类设备管理指令与 `paired_devices` 状态类型
