# Spec Delta

## ADDED Requirements

### Requirement: 会话管理、外部原生会话与宿主在线备份强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `session_list`、`session_archive`、`session_delete_hard`、`external_sessions_list`、`external_session_preview`、`external_session_prompt` 与 `host_backup_create` 及各自强类型响应模型；`SessionSummary` MUST 新增默认缺省为 `false` 的 `archived` 布尔字段且保持旧版 v1 线上 JSON 样本零破坏反序列化兼容；上述新增指令与类型 MUST 同步导出至 TypeScript 契约并通过样本回归与前端严格编译检查。

#### Scenario: 新增七类强类型指令往返序列化、旧版兼容与 TypeScript 同步

- **WHEN** 构造并编解码 `session_list`、`session_archive`、`session_delete_hard`、`external_sessions_list`、`external_session_preview`、`external_session_prompt`、`host_backup_create` 全部指令与响应载荷，以及反序列化缺失 `archived` 字段的旧版 `SessionSummary` JSON 样本时
- **THEN** 全部新指令 MUST 精确按 `snake_case` `action` 判别字段与 `camelCase` 字段往返序列化，省略 `archived` 的旧版 `SessionSummary` MUST 默认解析为 `archived = false`，且 `contract.ts` 与前端 `@auriga/contract-client` 类型测试全部逐字同步通过
