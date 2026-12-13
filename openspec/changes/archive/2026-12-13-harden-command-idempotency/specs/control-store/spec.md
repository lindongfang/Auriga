## ADDED Requirements

### Requirement: 回执与原命令的语义一致性

持久成功回执 MUST 校验命令类别、必填标识非空、请求可确定的关联标识和结果字段组合，禁止依赖当前会话状态判定历史操作。

#### Scenario: 合法结构中存在错配

- **WHEN** 同键同参命中同类但关联目标不同、必填标识为空白或结果组合不可能的记录
- **THEN** MUST 返回 ReceiptUnavailable，不得披露记录、重新派发或自动重试，异参仍按冲突处理。
