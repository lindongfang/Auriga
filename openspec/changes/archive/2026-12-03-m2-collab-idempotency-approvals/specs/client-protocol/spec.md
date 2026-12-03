## ADDED Requirements

### Requirement: 严格权限审批与临时 Blob 租约强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `approval_decide`（提交选定 `optionId` 或取消裁决）与 `blob_lease_release`（显式释放临时上传 `Blob` 租约）及对应强类型响应结构，同时定义携带原始选项词法与可选标签的 `PermissionOptionWire` 与可选审批卡时间线载荷；`SessionSummary` MUST 新增默认兼容的排队输入计数字段，且全部新增载荷 MUST 保持与既有 v1 线上消息样本的前向兼容、同步导出至 TypeScript 契约并纳入样本回归验证。

#### Scenario: 新增指令、审批卡载荷序列化及 TypeScript 契约同步验证

- **WHEN** 构造并序列化 `approval_decide`、`blob_lease_release` 指令及其结果、带审批卡的时间线增量及新字段缺失的旧版 `SessionSummary` 样本，并校验生成的 TypeScript 契约与类型端口测试时
- **THEN** 新指令与增量载荷 MUST 精确按 `snake_case` 判别字段与 `camelCase` 字段往返编解码，旧版 v1 样本 MUST 保持零破坏兼容反序列化，且 `contract.ts` 与强类型端口检查全部通过
