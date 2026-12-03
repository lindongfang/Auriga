## MODIFIED Requirements

### Requirement: 首批强类型宿主管控与单会话指令契约

共享通信协议指令 MUST 采用以 `action` 为判别字段的强类型联合承载，首批涵盖宿主管控指令（状态查询、停机、环境诊断）与单会话指令（创建会话、提交提示、取消执行、权限审批裁决、临时附件租约释放、只读历史轮次分页查询与子 Agent 委派侧表查询）及其对应的强类型结果响应；时间线增量载荷与权限审批卡片载荷 SHALL 可选携带归属子会话标识及委派元数据且缺省时前向兼容，线上指令与响应不再暴露无约束字符串动作名或客户端声明的幂等级别字段。

#### Scenario: 强类型指令与对应结果响应序列化校验

- **WHEN** 构造并编码全部宿主管控指令、单会话指令（含 `session_history_page` 与 `session_subagents_list`）、携带子会话及委派元数据的时间线增量与审批卡片载荷，以及各自成功或分类错误响应时
- **THEN** 线上 JSON MUST 精确携带 `action` 判别字段与对应 `camelCase` 结构化参数，省略可选子会话字段的旧版载荷 MUST 正常反序列化兼容，未知或格式不匹配的 `action` 字符串在反序列化阶段 MUST 被明确拒绝

## ADDED Requirements

### Requirement: 主子会话树结构化模型与只读分页契约

共享协议契约 MUST 定义子 Agent 状态枚举（包含 `Unknown` 前向兼容兜底分支）、委派摘要载荷、轮次分页方向枚举（`backward_from_latest` / `forward_from_first` / `Unknown`）、子 Agent 侧表索引条目及只读历史条目模型；所有新增只读查询指令与状态枚举在未识别未知值时 SHALL 安全退化为 `Unknown` 而不得导致整帧反序列化崩溃。

#### Scenario: 子 Agent 状态、分页方向枚举前向兼容与往返序列化

- **WHEN** 分别序列化标准子会话委派载荷、多页历史响应与子会话侧表列表，以及反序列化包含未来未知 `SubagentStatus` 或 `TurnPageDirectionWire` 字符串的 JSON 样本时
- **THEN** 标准载荷 MUST 无损往返序列化且跨端 TypeScript 契约保持逐字一致；未知枚举字符串 MUST 安全解析至 `Unknown` 分支而不破坏同批其他合法字段
