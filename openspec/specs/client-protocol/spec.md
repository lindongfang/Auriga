# client-protocol Specification

## Purpose

定义 Auriga 跨端共享通信的公开协议帧契约与演进边界，包含顶层统一判别联合帧、带 256 KiB 硬上限保护的长度前缀编解码、首批强类型宿主管控与单会话指令、安全枚举失败关闭未知值兜底、v1 线上消息样本回归以及跨端 TypeScript 契约同步机制。

## Requirements

### Requirement: 统一顶层协议帧联合与长度前缀硬上限编解码

客户端上行与宿主下行控制通道帧 MUST 收敛为各自带有 `type` 判别字段的顶层 JSON 判别联合，覆盖握手、指令、订阅、状态快照、有序增量、换代重置、慢连接降级、订阅拒绝、订阅关闭与连接断开帧；当单条订阅因权限不足或超过连接并发上限被拒绝时，宿主 MUST 返回关联 `subscriptionId` 的独立订阅拒绝帧（携带公开 `ContractErrorCategory` 与脱敏说明）而不破坏同一连接上其余活跃订阅；长度前缀编解码器在读入 4 字节大端长度头后、分配载荷内存前 MUST 强制校验长度属于 `1` 至 `262144` 字节范围，越界长度头 MUST 立即拒绝。

#### Scenario: 统一帧联合往返序列化与判别字段对齐

- **WHEN** 对全部上行客户端帧与下行宿主帧变体执行 JSON 序列化与反序列化时
- **THEN** 序列化结果 MUST 包含符合 `snake_case` 命名的 `type` 判别字段与 `camelCase` 属性键，且反序列化能够无损还原全部标准帧载荷

#### Scenario: 长度头超过 256 KiB 硬上限或为零时拒绝分配内存

- **WHEN** 向长度前缀帧解码器输入长度头为 `0` 或 `262145` 及以上超大数值的字节流时
- **THEN** 解码器 MUST 在分配任何载荷缓冲之前立即返回帧尺寸越界错误

#### Scenario: 单订阅拒绝帧携带分类错误与消息往返对齐

- **WHEN** 构造并编解码包含 `subscriptionId`、`category`（如 `unauthorized`、`invalid_request`）与脱敏 `message` 的订阅拒绝下行帧及对应 TypeScript 契约时
- **THEN** 线上 JSON MUST 携带 `type: "subscription_rejected"` 与 `camelCase` 字段并无损往返，且生成的 TypeScript 契约与 Rust 真源保持逐字一致

### Requirement: 首批强类型宿主管控与单会话指令契约

共享通信协议指令 MUST 采用以 `action` 为判别字段的强类型联合承载，首批涵盖宿主管控指令（状态查询、停机、环境诊断）与单会话指令（创建会话、提交提示、取消执行、权限审批裁决、临时附件租约释放、只读历史轮次分页查询与子 Agent 委派侧表查询）及其对应的强类型结果响应；时间线增量载荷与权限审批卡片载荷 SHALL 可选携带归属子会话标识及委派元数据且缺省时前向兼容，线上指令与响应不再暴露无约束字符串动作名或客户端声明的幂等级别字段。

#### Scenario: 强类型指令与对应结果响应序列化校验

- **WHEN** 构造并编码全部宿主管控指令、单会话指令（含 `session_history_page` 与 `session_subagents_list`）、携带子会话及委派元数据的时间线增量与审批卡片载荷，以及各自成功或分类错误响应时
- **THEN** 线上 JSON MUST 精确携带 `action` 判别字段与对应 `camelCase` 结构化参数，省略可选子会话字段的旧版载荷 MUST 正常反序列化兼容，未知或格式不匹配的 `action` 字符串在反序列化阶段 MUST 被明确拒绝

### Requirement: 主子会话树结构化模型与只读分页契约

共享协议契约 MUST 定义子 Agent 状态枚举（包含 `Unknown` 前向兼容兜底分支）、委派摘要载荷、轮次分页方向枚举（`backward_from_latest` / `forward_from_first` / `Unknown`）、子 Agent 侧表索引条目及只读历史条目模型；所有新增只读查询指令与状态枚举在未识别未知值时 SHALL 安全退化为 `Unknown` 而不得导致整帧反序列化崩溃。

#### Scenario: 子 Agent 状态、分页方向枚举前向兼容与往返序列化

- **WHEN** 分别序列化标准子会话委派载荷、多页历史响应与子会话侧表列表，以及反序列化包含未来未知 `SubagentStatus` 或 `TurnPageDirectionWire` 字符串的 JSON 样本时
- **THEN** 标准载荷 MUST 无损往返序列化且跨端 TypeScript 契约保持逐字一致；未知枚举字符串 MUST 安全解析至 `Unknown` 分支而不破坏同批其他合法字段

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

### Requirement: 线上协议样本回归与跨端 TypeScript 契约同步

契约模块 MUST 维护 v1 典型线上 JSON 消息样本集合（含标准帧与带未知字段/未知枚举的前向兼容样本）并在自动化测试期全量校验；Rust 契约真源与前端生成的 TypeScript 契约定义文件 MUST 保持逐字一致，前端协议客户端接口 SHALL 按强类型指令映射约束请求与响应类型。

#### Scenario: v1 线上消息样本全量解析与 TypeScript 契约漂移检测

- **WHEN** 执行契约回归测试与前端工作区静态类型检查及测试时
- **THEN** 全部 v1 线上 JSON 样本 MUST 成功按预期语义解析，生成的 TypeScript 契约文件 MUST 与 Rust 真源逐字一致，且前端强类型传输端口在严格 TypeScript 编译下零错误通过

### Requirement: 严格权限审批与临时 Blob 租约强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `approval_decide`（提交选定 `optionId` 或取消裁决）与 `blob_lease_release`（显式释放临时上传 `Blob` 租约）及对应强类型响应结构，同时定义携带原始选项词法与可选标签的 `PermissionOptionWire` 与可选审批卡时间线载荷；`SessionSummary` MUST 新增默认兼容的排队输入计数字段，且全部新增载荷 MUST 保持与既有 v1 线上消息样本的前向兼容、同步导出至 TypeScript 契约并纳入样本回归验证。

#### Scenario: 新增指令、审批卡载荷序列化及 TypeScript 契约同步验证

- **WHEN** 构造并序列化 `approval_decide`、`blob_lease_release` 指令及其结果、带审批卡的时间线增量及新字段缺失的旧版 `SessionSummary` 样本，并校验生成的 TypeScript 契约与类型端口测试时
- **THEN** 新指令与增量载荷 MUST 精确按 `snake_case` 判别字段与 `camelCase` 字段往返编解码，旧版 v1 样本 MUST 保持零破坏兼容反序列化，且 `contract.ts` 与强类型端口检查全部通过

### Requirement: 会话管理、外部原生会话与宿主在线备份强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `session_list`、`session_archive`、`session_delete_hard`、`external_sessions_list`、`external_session_preview`、`external_session_prompt` 与 `host_backup_create` 及各自强类型响应模型；`SessionSummary` MUST 新增默认缺省为 `false` 的 `archived` 布尔字段且保持旧版 v1 线上 JSON 样本零破坏反序列化兼容；上述新增指令与类型 MUST 同步导出至 TypeScript 契约并通过样本回归与前端严格编译检查。

#### Scenario: 新增七类强类型指令往返序列化、旧版兼容与 TypeScript 同步

- **WHEN** 构造并编解码 `session_list`、`session_archive`、`session_delete_hard`、`external_sessions_list`、`external_session_preview`、`external_session_prompt`、`host_backup_create` 全部指令与响应载荷，以及反序列化缺失 `archived` 字段的旧版 `SessionSummary` JSON 样本时
- **THEN** 全部新指令 MUST 精确按 `snake_case` `action` 判别字段与 `camelCase` 字段往返序列化，省略 `archived` 的旧版 `SessionSummary` MUST 默认解析为 `archived = false`，且 `contract.ts` 与前端 `@auriga/contract-client` 类型测试全部逐字同步通过

### Requirement: 设备信任管理强类型指令、配对状态快照与脱敏断言契约

共享通信协议 MUST 新增以 `action` 为判别字段的指令 `device_list`、`device_approve` 与 `device_revoke` 及对应响应载荷，新增 `WatchTopic::PairedDevices` 及其状态快照，新增携带 `Unknown` 兜底分支的 `KeyProtectionLevel` 与 `HostLogLevel` 枚举，并向后兼容扩展 `HostStatusSnapshot` 与 `HostDoctorSummary`（含公钥指纹、保护级别、篡改计数及脱敏默认字段 `effectiveLogLevel`、`logLevelElevated`，禁透传原始 `RUST_LOG`）；`DeviceAssertion` 调试输出 MUST 脱敏隐匿紧凑签名串；上述契约 MUST 同步导出至 TS 与 Schema 并兼容既有 `v1` 样本。

#### Scenario: 设备管理指令、PairedDevices 快照往返序列化与旧版样本兼容

- **WHEN** 序列化及反序列化 `device_list`、`device_approve`、`device_revoke` 指令与响应、`WatchTopic::PairedDevices` 快照、包含新字段或缺失新字段的旧版 `HostStatusSnapshot` 与 `HostDoctorSummary` 样本，以及含未知密钥保护级别字符串的 JSON 时
- **THEN** 新指令与快照 MUST 严格按 `snake_case` 判别字段与 `camelCase` 属性键无损往返；缺失新字段的旧版样本 MUST 正常反序列化为默认兜底值；未知密钥保护级别字符串 MUST 安全解析至 `Unknown` 分支；`DeviceAssertion` 的调试文本输出 MUST 不包含原始 `compactJws` 字符串

#### Scenario: TypeScript 契约生成逐字一致与前端强类型传输映射同步

- **WHEN** 执行跨端契约漂移检测与 `@auriga/contract-client` 严格 TypeScript 类型及单元测试时
- **THEN** 自动生成的 TypeScript 契约定义 MUST 与 Rust 契约真源逐字一致，且前端强类型命令映射与 `Watch` 主题映射 MUST 精确推导三类设备管理指令与 `paired_devices` 状态类型

### Requirement: 远程网关热插拔与待审配对请求强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型宿主管控指令 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list` 与 `pairing_request_decide` 及严格同名的响应载荷，新增带安全兜底分支 `Unknown` 的 TLS 供应模式枚举与待审配对状态枚举，向后兼容扩展宿主状态快照的可选远程监听地址与活跃 TLS 公钥指纹字段；配对码响应结构 MUST 在调试输出中强制脱敏隐匿高熵令牌与完整配对码串；全部新增契约 MUST 同步导出至 TypeScript 并保持既有 `v1` 样本零破坏兼容。

#### Scenario: 远程网关与配对请求六类指令往返编解码、旧样本兼容及配对码脱敏

- **WHEN** 构造并编解码 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list` 与 `pairing_request_decide` 全部请求及同名响应载荷、反序列化缺失新字段的旧版 `HostStatusSnapshot` JSON 样本及含未知 TLS 模式字符串的样本，并格式化打印 `RemotePairingCodeResult` 调试输出时
- **THEN** 全部六类指令与响应 MUST 严格按同名 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返；缺失新字段的旧版 `HostStatusSnapshot` MUST 正常反序列化；未知 TLS 模式字符串 MUST 解析至 `Unknown` 兜底分支；`RemotePairingCodeResult` 的 `Debug` 文本 MUST 不包含原始 `pairingCode` 或 `pairingToken` 字符串

#### Scenario: TypeScript 契约逐字同步与前端六类指令强类型推导校验

- **WHEN** 执行跨端 TypeScript 契约漂移检测与 `@auriga/contract-client` 类型测试时
- **THEN** 自动生成的 `contract.ts` MUST 与 Rust 真源逐字一致，且前端强类型传输端口 MUST 精确推导六类新指令的参数与同名响应类型并在负向断言下准确捕获参数或响应类型错误

### Requirement: 节点存储账单查询与冷态瘦身强类型指令契约

共享通信协议 MUST 以纯加法方式新增以 `action` 为判别字段的强类型指令 `storage_stats` 与 `storage_compact_cold` 及各自强类型响应模型（`StorageStats` 与 `StorageCompactCold`），新增携带前向兼容兜底分支 `Unknown` 的存储软水位告警类型枚举 `StorageSoftWarningKind`，并在 `TimelineHistoryItem` 上向后兼容扩展可选的 `compactedAtMs` 与 `payloadRawBytes` 字段；全部新增协议结构 MUST 同步导出至 TypeScript 契约、保持与既有 `v1` 线上 JSON 样本零破坏兼容，且前端 `@auriga/contract-client` 强类型命令映射须准确推导参数与响应类型。

#### Scenario: 存储账单与瘦身指令往返编解码、旧样本兼容及未知软水位枚举兜底

- **WHEN** 构造并编解码 `storage_stats`、`storage_compact_cold` 请求与响应载荷，反序列化省略 `compactedAtMs`/`payloadRawBytes` 的旧版 `TimelineHistoryItem` 样本，以及解析包含未知未来软水位类型的 `StorageSoftWarning` JSON 样本时
- **THEN** 新指令与响应 MUST 严格按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返序列化；旧版 `TimelineHistoryItem` MUST 正常反序列化为缺省 `None`；未知软水位告警类型字符串 MUST 安全解析至 `Unknown` 兜底分支而不触发整帧解析失败

#### Scenario: TypeScript 契约逐字同步与前端存储指令强类型推导校验

- **WHEN** 执行跨端 TypeScript 契约漂移检测与 `@auriga/contract-client` 类型检查及单元测试时
- **THEN** 自动生成的 `contract.ts` MUST 与 Rust 真源逐字一致，且前端强类型传输与多节点客户端接口 MUST 精确推导 `storage_stats` 与 `storage_compact_cold` 的入参及响应类型

### Requirement: Harness 运行时健康、风控熔断契约与本机管理指令

共享通信协议 MUST 仅保留真实上游鉴权/条款/配额错误分类（`HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`，移除 `HarnessCircuitOpen`），精简 `HarnessDoctorEntry` 与 `HarnessRuntimeConfigItem`（含可选 `defaultPermissionMode` 与 `capabilities`），扩展 `HarnessConfigUpdateParams`（含可选 `defaultPermissionMode`）及可选 `HostDoctorSummary.harnesses`；`harness_config_list` 对 `RemoteClient` 返回脱敏 `{ harnessId, enabled, defaultPermissionMode, capabilities }`（隐匿路径），`harness_config_update` 仅限本机管理，并零漂移导出至 TS 与 Schema（`41` 个指令）。

#### Scenario: 风控枚举前向兼容、旧版 `HostDoctorSummary` 兼容与指令授权裁剪

- **WHEN** 分别编解码 `harness_config_list`、`harness_config_update` 指令、含 `harnesses`（精简 `HarnessDoctorEntry`）的新版 `HostDoctorSummary`、省略 `harnesses` 的旧版样本及包含 `HarnessAuthRequired` / `HarnessTosRestricted` / `HarnessQuotaExhausted` 与未知错误字符串的样本，并以 `LocalOwner`/`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 分别调用 `harness_config_list` 与 `harness_config_update` 时
- **THEN** 全部指令与枚举 MUST 按 `snake_case` / `camelCase` 规则无损往返且未知错误分类退化为 `Unknown`；旧版样本 MUST 正常反序列化为空列表；`harness_config_list` 对 `LocalOwner`/`LocalAdmin` MUST 返回完整配置、对 `RemoteClient` MUST 仅返回脱敏 `{ harnessId, enabled, defaultPermissionMode, capabilities }`（`customProgram` 与 `detectedProgram` 恒为 `None`，零宿主机物理路径暴露）并对 `RemoteNotifier` 返回 `Unauthorized`；`RemoteClient` 与 `RemoteNotifier` 越权调用 `harness_config_update` MUST 被控制面返回 `Unauthorized` 拒绝，且生成的 `contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `41` 个闭合 `CommandPayload` 变体）MUST 与 Rust 真源逐字一致

### Requirement: 推送目标自助绑定强类型指令与定长 HPKE 摘要明文契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `push_target_register`（携带目标中继设备标识与标准 Base64 编码 P-256 HPKE 公钥）与 `push_target_unregister` 及各自强类型响应载荷（返回随机不透明推送路由标识或注销确认状态），并在调试输出中强制脱敏隐匿 HPKE 公钥文本；契约同时 MUST 定义面向接收端解码的 `AttentionDigestPlaintext` 强类型内层明文结构（仅包含结构版本、待决审批计数、异常运行计数、不透明审批与会话短标识列表及生成时间戳，严禁携带提示词、工具参数、路径或正文），向后兼容扩展 `AttentionDigestEnvelope` 的可选默认单调修订号字段及 `PairedDeviceSummary` 的可选脱敏推送绑定状态摘要字段，并声明对应的特性协商标识常量；全部契约变更 MUST 同步导出至 TypeScript 契约与 `v1` 线上消息样本。

#### Scenario: 推送绑定指令、摘要明文与扩展字段往返序列化及旧版兼容与脱敏

- **WHEN** 构造并编解码 `push_target_register` / `push_target_unregister` 指令及响应、`AttentionDigestPlaintext`、携带或省略 `revision` 的 `AttentionDigestEnvelope` 样本以及携带或省略推送绑定摘要字段的 `PairedDeviceSummary` 样本，并格式化输出 `PushTargetRegisterParams` 的调试文本时
- **THEN** 新指令与结构 MUST 精确按 `snake_case` 判别字段与 `camelCase` 属性键无损往返；省略新增可选默认字段的旧版 `v1` 样本 MUST 正常反序列化兼容；`PushTargetRegisterParams` 的调试输出 MUST 不包含原始 `hpkePublicKeyB64` 内容

#### Scenario: TypeScript 契约零漂移与新增推送指令双向类型推导

- **WHEN** 执行跨端 TypeScript 契约漂移检测与 `@auriga/contract-client` 严格类型校验及单元测试时
- **THEN** 生成的 `contract.ts` MUST 与 Rust 契约真源逐字一致，且前端强类型命令映射 MUST 精确推导 `push_target_register` 与 `push_target_unregister` 的请求参数与响应类型

### Requirement: 公开协议版本化 JSON Schema 单一真源导出与防漂移门禁

`auriga-protocol` MUST 作为唯一真源在测试与导出阶段生成覆盖公开客户端共享协议全部顶层入口类型（`ClientFrame`、`ServerFrame`、`CommandPayload`、`CommandResponse`、`WatchState`、`AttentionDigestPlaintext`、`ContractErrorCategory` 及关联传输结构）的版本化 JSON Schema 资产至 `schemas/protocol/v1/auriga-protocol.v1.schema.json`，并配套发布多语言移动端/推送中继接入对接说明；Schema 生成逻辑及元数据注解库（`schemars`）MUST 严格限定在开发测试期启用，绝不引入 `auriga-protocol` 生产运行时依赖；契约自动化测试 MUST 在未显式设置更新环境变量的默认模式下执行 Rust 真源输出与仓储 Schema 文件的逐字零漂移校验，同时核验 `v1` 线上典型消息样本相对导出 Schema 的结构覆盖一致性。

#### Scenario: 公开协议 JSON Schema 导出逐字一致、样本兼容校验及生产零新依赖

- **WHEN** 在默认校验模式下运行 `crates/protocol` 单元测试与跨仓库依赖规则检查（未设置 `AURIGA_UPDATE_JSON_SCHEMA`），并校验 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 中的 `$defs`、所有顶层帧变体及 `AttentionDigestPlaintext` 定义与 `crates/protocol/tests/fixtures/v1/wire_samples.json` 样本结构及 `crates/protocol/Cargo.toml` 依赖清单时
- **THEN** 测试从当前 `auriga-protocol` 类型实时渲染的规范 JSON Schema 文本 MUST 与仓内已提交的 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字完全一致；Schema MUST 完整覆盖全部强类型指令、全部 `ServerFrame` / `WatchState` 与 `AttentionDigestPlaintext` 结构且正确兼容 `v1` 线上 JSON 样本；`auriga-protocol` 生产 `[dependencies]` MUST 保持零新增外部运行时依赖，全工作区依赖图与许可证策略 MUST 通过合规校验

### Requirement: `HarnessCapabilities` 能力协商契约与运行视图扩展

共享通信协议 MUST 定义强类型 `HarnessCapabilities` 结构（含驱动轨道、既有能力布尔标记、`supportedEfforts`，以及向后兼容扩展的候选模型清单 `models`、`defaultModel`、权限模式清单 `permissionModes` 与 `defaultPermissionMode`），并以向后兼容默认值挂接至 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary`，客观声明驱动实际生效能力。

#### Scenario: 能力清单向后兼容往返与旧版样本解码

- **WHEN** 分别构造携带完整 `HarnessCapabilities`（含 `models`、`defaultModel`、`permissionModes`（含 `HarnessPermissionModeWire { id, label, description, dangerous }` 及 `dangerous: true` 高危项）与 `defaultPermissionMode`）的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 样本以及省略 `capabilities` 或新扩展字段的旧版 `v1` JSON 样本执行 `serde_json` 编解码往返时
- **THEN** 新版样本 MUST 按 `camelCase` 精确无损往返序列化所有能力布尔标记、受支持的 `effort` 列表及模型/权限模式描述符；省略 `capabilities` 或新字段的旧版样本 MUST 正常解码并回填保守的不可用默认能力视图（空 `models`/`permissionModes` 与 `null` 默认值）而不失败

### Requirement: 会话超集控制指令与原生反馈响应契约

共享通信协议 MUST 为已有 `session_prompt` / `external_session_prompt` 向后兼容增加可选 `effort` 字段，并在 `CommandPayload` / `CommandResponse` 中新增五组（含 `session_steer`、`session_fork`、`session_revert`、`session_review`）强类型指令与对应响应（含 `SessionSteeredResult`、`SessionForkedResult`、`SessionRevertedResult { sessionId, generation, revertedToTurnIndex, filesystemUnchanged }` 与 `SessionReviewStartedResult`），同时定义结构化 `ReviewTargetWire` 审查目标联合与脱敏调试边界。

#### Scenario: 超集指令、审查目标与省略新字段旧样本编解码

- **WHEN** 构造携带或省略 `effort` 的 `session_prompt` / `external_session_prompt` 样本、`session_steer`、`session_fork`、`session_revert`（显式携带 `filesystemUnchanged: true` 与新 `generation`）、覆盖四种目标（`uncommittedChanges`、`baseBranch`、`commit`、`custom`）的 `session_review` 样本及未知审查目标/非法参数样本执行序列化与反序列化校验时
- **THEN** 全部合法新指令与响应 MUST 精确携带 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返，旧版无 `effort` 样本 MUST 兼容解码；未知或非法指令参数 MUST 在反序列化阶段被拒绝（或非安全枚举按协议明确失败关闭）

### Requirement: 结构化文件 Diff（Blob 旁路引用）与 Token 缓存遥测时间线契约

共享通信协议 MUST 在 `TimelineItemKind` 新增 `FileDiff` 与 `TurnUsage`（保留 `#[serde(other)] Unknown`），并在 `TimelineDelta` 与 `TimelineHistoryItem` 中向后兼容增加可选 `fileDiff`（含 `path`、`kind`、`movePath`、`byteLen`、`preview`、`truncated`、`diffBlobId`）与 `turnUsage`（含 `last`、`total` 与 `modelContextWindow`）字段；`FileDiffPayload` MUST 约束预览上限并通过 `diffBlobId` 旁路完整补丁，同步更新 `wire_samples.json` 与 `@auriga/contract-client` TypeScript 契约。

#### Scenario: Diff 与 Token 遥测往返、旧版样本兼容及 TypeScript 契约零漂移

- **WHEN** 编解码包含 `FileDiff`（带受限预览与 `diffBlobId`）与 `TurnUsage`（含 `cachedInputTokens` 与未知 `FileDiffChangeKind::Unknown`）的 `TimelineDelta` / `TimelineHistoryItem`、回归校验全部 `crates/protocol/tests/fixtures/v1/wire_samples.json` 样本，并运行 `ts_bindings` 漂移检测与 `npm run check:web`（含 `clients/tests/contract-types.test.ts` 正负向 `// @ts-expect-error` 类型断言）时
- **THEN** 新增时间线载荷 MUST 精确无损往返且省略新字段时从 JSON 中隐去（旧版样本 100% 兼容）；`clients/packages/contract-client/src/generated/contract.ts` 与 `@auriga/contract-client` 导出 MUST 与 Rust 契约逐字一致，错误参数或响应类型误配 MUST 在 TypeScript 编译期触发类型错误且零新增外部运行时依赖

### Requirement: 会话重命名与运行配置动态切换强类型指令契约

协议 MUST 提供 `session_rename` 与 `session_config_update`，并扩展 `SessionCreateParams`/`SessionSummary` 可选 `model`/`permissionMode`（均自定义脱敏 `Debug`）；控制面 MUST 执行 `SessionWriteToken` 鉴权与真实校验：对 `model` 仅校验安全语法（零本地模型白名单阻断），对 `permissionMode` 校验能力枚举与支持性，绝不静默丢弃。

#### Scenario: `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权

- **WHEN** 构造并编解码 `session_rename`（覆盖非空标题与 `title: null` 恢复默认）、`session_config_update`（可选 `model` / `permissionMode`，含合法自定义模型名与非法控制字符模型名）、携带或省略 `model`/`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary`，格式化打印其 `Debug` 输出，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 分别调用控制面 `session_rename`、`session_config_update` 或带新字段的 `session_create` 时
- **THEN** 全部合法请求与 仅含 `sessionId` 的改名与配置成功数据 MUST 按 `snake_case` `action` 与 `camelCase` 属性键无损往返，摘要由订阅或查询获取；`SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 的 `Debug` 文本 MUST 不包含标题原文或工作区路径；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；`session_rename`、`session_config_update` 与 `session_create` 对 `LocalOwner`/`RemoteClient` 的实际语法与权限枚举校验 MUST 生效（合法自定义 `model` 放行、非法空白/控制字符或越界 `permissionMode` 返回 `InvalidRequest`，未声明对应权限维度的默认桩返回 `CapabilityUnsupported`，绝不静默丢弃）

### Requirement: Git Worktree 隔离生命周期字段与 2A 配对最小权限降级契约

共享通信协议 MUST 为 `SessionCreateParams` / `SessionForkParams` 扩展可选 Worktree 参数、为 `SessionSummary` 扩展 Worktree 状态与脱敏 `worktreePath`、为 `SessionArchiveParams` / `SessionDeleteHardParams` 扩展默认 `false` 的 `cleanupWorktree`，并为 `PairingRequestDecideParams` 扩展可选 `grantedRole`；控制面 MUST 对未实现 Worktree 返回 `CapabilityUnsupported`，对 `Some(RemotePeerRole::Unknown)` 及拒绝配对附带 `grantedRole` 在入口前置返回 `InvalidRequest`，且契约须同步导出至 TS、JSON Schema 与 `v1` 样本。

#### Scenario: Worktree 与 `grantedRole` 向后兼容、失败关闭及跨端 TS/Schema 零漂移

- **WHEN** 编解码携带与省略 Worktree 生命周期字段（`useWorktree`、`baseBranch`、`newBranch`、`gitBranch`、`isWorktree`、`worktreePath`、`worktreeCleaned`、`cleanupWorktree`）的会话载荷、携带或省略 `grantedRole`（含未知角色字符串）的 `PairingRequestDecideParams`，执行控制面入口前置失败关闭与未实现 Worktree 保护校验，并运行无更新环境变量的 `ts_bindings`、`json_schema`（`41` 个闭合 `CommandPayload` 变体）、`v1/wire_samples.json` 全量样本校验及前端 `contract-types.test.ts` 正负向断言时
- **THEN** 省略新增字段的旧版载荷 MUST 正常解码（`cleanupWorktree == false`、`isWorktree == false`、`worktreeCleaned == false`、`grantedRole == None`），未知 `grantedRole` 字符串 MUST 解析为 `Some(RemotePeerRole::Unknown)` 且 `SessionSummary` `Debug` MUST 隐匿 `worktreePath`；控制面对 `pairing_request_decide` 携带 `Some(RemotePeerRole::Unknown)` 或在 `approve == false` 时携带非空 `grantedRole` MUST 在入口前置返回 `InvalidRequest`，对其余未实现 Worktree 请求 MUST 返回 `CapabilityUnsupported`；`contract.ts` 与 `auriga-protocol.v1.schema.json` MUST 与 Rust 真源逐字一致且前端正负向类型断言零错误通过

### Requirement: 单向只读任务规划清单时间线契约

共享通信协议 MUST 在 `TimelineItemKind` 上向后兼容新增 `plan_checklist`（`PlanChecklist`）变体，并在 `TimelineDelta` 与 `TimelineHistoryItem` 上提供可选载荷 `planChecklist`（`PlanChecklistPayload { title?, items }`，含 `PlanChecklistItem { id, text, status }` 及非安全开放枚举 `PlanChecklistItemStatus { pending, in_progress, completed, unknown }`）；`PlanChecklistItem` 与 `PlanChecklistPayload` MUST 实现自定义脱敏 `Debug` 隐匿任务标题与条目文本，控制面增量流合并 MUST 无损透传 `planChecklist`。

#### Scenario: `PlanChecklist` 编解码、旧版省略兼容、脱敏 `Debug` 与流合并透传

- **WHEN** 编解码包含 `PlanChecklist`（覆盖 `pending`/`in_progress`/`completed` 与未知未来状态字符串）的 `TimelineDelta` 与 `TimelineHistoryItem`、反序列化省略 `planChecklist` 的旧版时间线 JSON、格式化输出 `PlanChecklistPayload` 的 `Debug` 文本，并经控制面时间线增量合并窗口处理连续 `Append` / `Replace` 帧时
- **THEN** 新载荷 MUST 按 `snake_case` 枚举与 `camelCase` 属性键无损往返且未知条目状态映射为 `PlanChecklistItemStatus::Unknown`，旧版省略样本 MUST 解码为 `plan_checklist == None`；`Debug` 输出 MUST 不包含 `title` 或条目 `text` 原文；控制面时间线流合并帧 MUST 完整保留最新 `planChecklist` 快照

### Requirement: 多子题结构化提问卡与单次裁决强类型指令契约

共享通信协议 MUST 在 `TimelineItemKind` 新增 `elicitation_card`，在 `TimelineDelta` 与 `TimelineHistoryItem` 提供可选 `elicitationCard`（`ElicitationCardPayload`，含 `1..N` 子题、`allowCustomInput`、`subagentSessionId`、开放状态 `ElicitationCardStatus` 与 `submittedAnswer`），并新增 `elicitation_respond` 指令；`ElicitationDecisionInput` MUST 拒绝未知裁决变体，含敏感文本的结构体 MUST 脱敏 `Debug`，控制面校验 `SessionWriteToken`、登记 `Persistent` 幂等分类并路由至目标 `SessionActor` 执行单次裁决屏障（对未知/未决提问或非法答案提交返回 `InvalidRequest`）。

#### Scenario: `ElicitationCard` 与 `elicitation_respond` 往返编解码、闭合裁决失败关闭、脱敏与控制面占位鉴权

- **WHEN** 编解码处于 `pending` 与 `submitted`（含 `submittedAnswer` 与 `customNote`）状态的 `ElicitationCardPayload`、编解码 `elicitation_respond`（覆盖 `submit` 与 `cancelled` 分支及未知裁决变体）、输出各结构体的 `Debug` 文本，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `elicitation_respond` 时
- **THEN** 合法多题卡片与裁决请求 MUST 无损往返且省略 `elicitationCard` 的旧版时间线 JSON 正常解码为 `None`；未知 `ElicitationDecisionInput` 变体 MUST 反序列化失败关闭；所有 `Debug` 文本 MUST 不包含 `shortStem`、`prompt`、`label`、`description` 或 `customNote` 原文；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 调用 MUST 登记 `Persistent` 幂等分类并交由 `SessionActor` 串行校验裁决（无对应待决卡片时返回 `InvalidRequest`）

### Requirement: 严守 `256 KiB` 硬上限的工作区文件列表与内联加 Blob 源码读取契约

共享通信协议 MUST 导出 `WORKSPACE_READ_FILE_MAX_BYTES`（`524_288`）与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`131_072`），新增 `workspace_files_list` 与 `workspace_read_file`（支持 `<= 128 KiB` 内联与 `<= 512 KiB` 转只读 Blob 旁路，含二进制/超限与字节数元数据）；敏感结构体 MUST 脱敏 `Debug`，控制面归类 `Ephemeral`、校验 `ClientReadToken` 并委托已装配的工作区只读端口真实执行（未装配工作区适配器时返回 `CapabilityUnsupported`），同步零漂移导出 TS、JSON Schema（`41` 变体）与 `v1` 样本。

#### Scenario: 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移

- **WHEN** 编解码 `workspace_files_list`（含变更统计、`Unknown` 变更类型与 `truncated: true`）和 `workspace_read_file`（分别覆盖内联模式样本与 `blobId` 旁路模式样本，及 `exceedsSizeLimit: true` / `isBinary: true` 状态）、输出全部请求/响应 `Debug` 文本、以四类身份调用控制面接口（覆盖默认未装配适配器的占位回退与已装配工作区只读端口的真实会话校验路径），并运行无更新环境变量的 `ts_bindings`、`json_schema`、`v1/wire_samples.json` 全量回归与前端正负向类型断言时
- **THEN** 全部合法请求/响应与 `v1` 双模式样本 MUST 无损往返；`Debug` 输出 MUST 隐匿所有工作区路径、`pathPrefix`、`content` 与 `baseContent`；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 调用 MUST 归类为 `Ephemeral`、对空白/不存在/并发硬删除会话返回 `InvalidRequest`、在默认未装配适配器下返回 `CapabilityUnsupported` 并在装配真实宿主工作区适配器后返回真实工作区列表与源码读取结果；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `41` 个闭合 `CommandPayload` 变体）MUST 与 Rust 真源逐字一致且前端正负向编译断言零错误通过

### Requirement: 受控宿主机目录浏览强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `host_list_directories`（请求/响应实现全路径与目录名脱敏 `Debug`）；控制面 MUST 归类为 `Ephemeral` 幂等、校验 `SessionWriteToken` 并委托工作区端口执行；闭合指令集同步扩展至 `42` 类并与 TS 及 JSON Schema 零漂移一致。

#### Scenario: `host_list_directories` 往返编解码、路径脱敏、写令牌鉴权及 42 变体跨端零漂移

- **WHEN** 构造并编解码省略 `path`、携带 `~/...` 与完整路径的 `host_list_directories` 请求及含 `roots` / `homePath` / `isGitRepo` 与 `truncated` 标记的响应，校验其 `Debug` 文本脱敏输出，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及已撤销设备调用控制面（含同键同参缓存命中与同键异参冲突），并执行无更新环境变量的 `ts_bindings` 与 `json_schema` 零漂移校验时
- **THEN** 全部合法请求与响应 MUST 精确按 `snake_case` `action: "host_list_directories"` 与 `camelCase` 属性键无损往返，`Debug` 文本 MUST 不包含任何路径或子目录名称原文；控制面对 `LocalAdmin`、`RemoteNotifier` 与撤销设备 MUST 返回 `Unauthorized` 且零调用底层端口，对 `LocalOwner` 与 `RemoteClient` MUST 登记 `Ephemeral` 幂等并正常转发及拦截同键异参冲突；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `42` 个闭合指令变体）MUST 与 Rust 真源逐字一致

### Requirement: 受控宿主机目录创建强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型指令 `host_create_directory`（请求载荷 `{ parentPath, name }` 与响应载荷 `{ path, name, parentPath }` 均实现全路径与目录名脱敏 `Debug`）；控制面 MUST 归类为 `Ephemeral` 幂等、校验 `SessionWriteToken` 并委托工作区端口执行，且将宿主端父目录无效、名称非法、重名已存在、无写权限及能力未装配等结果映射为脱敏中文公开错误；闭合指令集同步扩展至 `43` 类并与 TS 及 JSON Schema 零漂移一致。

#### Scenario: `host_create_directory` 往返编解码、路径脱敏、写令牌鉴权、细化错误透传及 43 变体跨端零漂移

- **WHEN** 构造并编解码携带 `parentPath`（含 `~/...` 与完整路径）和 `name` 的 `host_create_directory` 请求及包含 `path` / `name` / `parentPath` 的响应，校验其 `Debug` 文本脱敏输出，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及已撤销设备调用控制面（覆盖同键同参缓存命中、同键异参冲突与默认 `NoopWorkspaceFsPort` 及各类 `HostCreateDirectoryError` 细化错误回显），并执行无更新环境变量的 `ts_bindings` 与 `json_schema` 零漂移校验时
- **THEN** 全部合法请求与响应 MUST 精确按 `snake_case` `action: "host_create_directory"` 与 `camelCase` 属性键无损往返，`Debug` 文本 MUST 不包含任何路径或目录名原文；控制面对 `LocalAdmin`、`RemoteNotifier` 与撤销设备 MUST 返回 `Unauthorized` 且零调用底层端口，对 `LocalOwner` 与 `RemoteClient` MUST 登记 `Ephemeral` 幂等、转发请求、拦截同键异参冲突并精确透传脱敏中文错误信息；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `43` 个闭合指令变体）MUST 与 Rust 真源逐字一致

### Requirement: 回合静默软提示实时状态契约

共享通信协议 MUST 定义强类型结构体 `TurnIdleWarningPayload`（包含已静默秒数 `idleSecs` 与首次触发 Unix 毫秒时间戳 `triggeredAtMs`），并在 `SessionSummary` 上以向后兼容可选字段 `idleWarning`（缺省反序列化为 `None`，为 `None` 时序列化省略）承载当前活跃回合的静默无响应软提示状态；省略该字段的旧版 `v1` 样本 MUST 零破坏解码。

#### Scenario: `TurnIdleWarningPayload` 与 `SessionSummary.idleWarning` 往返编解码及旧版兼容

- **WHEN** 构造并编解码包含 `idleWarning`（`idleSecs`、`triggeredAtMs`）的 `SessionSummary` 与 `WatchState::SessionsSummary` 帧、反序列化省略 `idleWarning` 的旧版 `v1` `SessionSummary` JSON 样本，以及格式化输出携带敏感工作区路径与标题哨兵的 `SessionSummary` `Debug` 文本时
- **THEN** 携带 `idleWarning` 的载荷 MUST 按 `camelCase` 属性键在 `serde_json` 与长度前缀帧中无损往返；省略 `idleWarning` 时 MUST 正常解码为 `None` 且重新序列化时省略该键；`SessionSummary` 的 `Debug` 输出 MUST 继续隐匿工作区路径、Worktree 路径与标题原文

### Requirement: 本机登录环境重载与驱动平滑换代强类型指令契约

协议 MUST 提供强类型 `harness_reload_env` 请求与 `HarnessReloadEnvResult` 响应（返回修订号、路径计数、换代列表与时间戳，自定义 `Debug` 全量脱敏）；控制面 MUST 归类为 `Ephemeral`、强制校验 `LocalAdminToken`（拒收远程端）并转发至已装配宿主端口真实执行重采与换代（仅未装配 `Noop` 兜底 `CapabilityUnsupported`）。

#### Scenario: `harness_reload_env` 往返编解码、全量脱敏、本机管理权鉴与 `Ephemeral` 占位路由

- **WHEN** 构造并编解码全量（`{}`）与指定 `harnessId` 的 `harness_reload_env` 请求及 `HarnessReloadEnvResult` 响应、检查包含哨兵字符串与驱动标识的请求/响应 `Debug` 输出，并分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 在未装配端口与已装配宿主端口的控制面上调用 `harness_reload_env`（含空白 `harnessId` 与正常参数）时
- **THEN** 请求与响应 MUST 精确按 `snake_case` `action: "harness_reload_env"` 与 `camelCase` 属性键无损往返；请求 `Debug` 文本 MUST 隐匿 `harnessId` 为 `"[REDACTED]"`，响应 `Debug` 文本 MUST 仅输出计数与标量元数据而不包含任何 `reloadedHarnessIds` 元素或路径环境变量原文；控制面对 `RemoteClient` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `LocalAdmin` MUST 登记 `Ephemeral` 幂等、对空白 `harnessId` 返回 `InvalidRequest`，已装配宿主端口时 MUST 真实重载并返回刷新结果（仅默认未装配端口返回 `CapabilityUnsupported`）

### Requirement: 声明式按需集成 Harness 配置与目录契约扩展

协议 MUST 定义 `HarnessIntegrationSource`、`HarnessCatalogEntry`、扩展 `availableCatalog` 与声明式配置字段及 `harness_config_remove`（45 变体闭合且 TS/Schema 零漂移）；控制面 MUST 脱敏远程参数、对移除校验 `LocalAdminToken` 并转发真实端口执行（内置受保护插件返 `removed: false`，仅 `Noop` 返 `CapabilityUnsupported`），且结构 `Debug` 全量脱敏。

#### Scenario: `HarnessCatalogEntry`、声明式配置字段与 `harness_config_remove` 往返、脱敏、旧版兼容及 45 变体跨端零漂移

- **WHEN** 编解码含 `availableCatalog` 与声明式字段（`displayName`、`customArgs`、`source`、`removable`）的 `harness_config_list` / `harness_config_update`、`harness_config_remove` 指令与响应、含未知 `HarnessIntegrationSource` 字符串的样本、缺失新增字段的旧版 `v1` 配置样本以及 `PermissionOptionWire` 样本，检查各配置结构体的 `Debug` 脱敏输出，以四类身份调用控制面 `harness_config_list` 与 `harness_config_remove`（覆盖已装配与未装配端口），并运行无更新环境变量的 `ts_bindings` 与 `json_schema` 校验及前端类型检查时
- **THEN** 全部新旧样本与 `PermissionOptionWire` MUST 无损往返，未知 `HarnessIntegrationSource` MUST 安全降级为 `Unknown`，旧版 `v1` 配置样本 MUST 正常解码为默认缺省值；所有路径、启动参数、`displayName` 与移除目标 `harnessId` 在 `Debug` 输出中 MUST 严格脱敏；控制面对 `RemoteClient` 的 `harness_config_list` MUST 清空 `customProgram`/`detectedProgram`/`customArgs`，对 `harness_config_remove` 远程调用 MUST 返回 `Unauthorized`，对本机管理合法参数在已装配端口时 MUST 真实执行移除（对内置受保护插件返回 `removed: false` 且空白参数返 `InvalidRequest`，仅未装配端口兜底返回 `CapabilityUnsupported`）；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `45` 个闭合指令变体）MUST 与 Rust 真源逐字一致且前端正负向类型断言全绿通过

### Requirement: URL 模式网页授权契约、`elicitation_open_url` 指令与只读诊断提示卡片（46 变体）

共享协议 MUST 扩展 `ElicitationMode`（`Form` / `Url` / `Unknown`）与脱敏 `ElicitationUrlAuthWire`（含来源摘要且零完整 URL），新增 `elicitation_open_url` 指令（闭合 46 变体）与 `ElicitationDecisionInput::UrlAuthCompleted`，并新增 `TimelineItemKind::DiagnosticNotice` 及 `DiagnosticNoticePayload`；敏感字段 `Debug` MUST 全量脱敏且 TS/JSON Schema 零漂移。

#### Scenario: ElicitationMode::Url、elicitation_open_url 与 DiagnosticNotice 往返编解码、全脱敏与 46 变体零漂移

- **WHEN** 构造并编解码携带 `mode: "url"` 与 `urlAuth`（`ElicitationUrlAuthWire`）的 `ElicitationCardPayload`、`elicitation_open_url` 请求/响应、`elicitation_respond` 携带 `UrlAuthCompleted` 变体以及携带 `DiagnosticNotice`（含 `UnsupportedReverseRequest` 与 `BlockedExternalUrlAuth`）的 `TimelineDelta`/`TimelineHistoryItem`，测试未知 `ElicitationMode`/`DiagnosticNoticeKind` 枚举前向兼容及省略新字段的旧版 `v1` JSON 解码，注入敏感 URL/查询参数与来源哨兵核查 `Debug` 脱敏输出，并校验未设更新环境变量的 `ts_bindings`/`json_schema` 与 TypeScript 正负向断言时
- **THEN** 全部结构、指令与诊断通知 MUST 按 `snake_case` 动作名与 `camelCase` 属性键无损往返，未知开放枚举安全退化为 `Unknown`、省略新字段的旧版样本正常解码为默认值（`mode == Form`、`urlAuth == None`、`diagnosticNotice == None`），且未知 `ElicitationDecisionInput` 变体仍失败关闭；全部新结构 `Debug` 输出 MUST 隐匿展示来源、主机与诊断摘要字段为安全脱敏输出；`contract.ts` 与 `auriga-protocol.v1.schema.json`（严格包含 `46` 个闭合 `CommandPayload` 与 `46` 个 `CommandResponse` 变体）MUST 逐字零漂移且前端类型断言全部通过

### Requirement: 扩展驱动交互/模态能力矩阵与声明式会话/轮次选项契约

共享协议 MUST 为 `HarnessCapabilities` 增补 `supportsInteractiveApproval`、`supportsElicitation`、`supportsNativeResume`、`supportsExternalSessions`、`supportsExternalPreview`、`supportsImageAttachments` 与 `optionDescriptors`，新增 `SessionOptionScopeWire`（`session` / `turn` / `Unknown`）及选项描述结构体，为 `SessionCreateParams`/`SessionConfigUpdateParams`/`SessionSummary` 增加 `sessionOptions`、为提示参数增加 `turnOptions`，保持 `46` 闭合指令变体、`Debug` 脱敏及 TS/Schema 零漂移。

#### Scenario: 新增能力位与扩展选项契约的 v1 前向兼容、敏感脱敏及 46 变体零漂移导出

- **WHEN** 构造并编解码：（1）携带完整 6 个能力布尔位与覆盖 `session`/`turn` 双作用域（含带候选项枚举与自由文本、带/不带默认值）的 `HarnessCapabilities`、`SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary`、`SessionPromptParams` 与 `ExternalSessionPromptParams`；（2）省略全部新增字段及包含未知 `SessionOptionScopeWire` 枚举值的旧版与跨版本 `v1` JSON 样本；（3）包含敏感口令特征扩展选项值的结构体 `Debug` 文本检验；以及（4）在不设导出环境变量条件下执行 `auriga-protocol` TS/Schema 零漂移校验与前端正负向类型断言时
- **THEN** 全量新样本 MUST 按 `camelCase` 与 `snake_case` 规则无损往返且所有 `v1` `WireSample` 覆盖闭环；省略新字段的旧版样本 MUST 正常解码为 conservative 默认（新增布尔位全为 `false`、`optionDescriptors` 为空、`sessionOptions`/`turnOptions` 为空映射），未知 `SessionOptionScopeWire` MUST 安全退化为 `Unknown`；请求与摘要 `Debug` 输出 MUST 绝不泄露 `sessionOptions`/`turnOptions` 中的用户敏感值文本；生成的 `contract.ts` 与 `auriga-protocol.v1.schema.json`（闭合 `46` 个指令变体，其中 TS 中扩展选项字段保持向后兼容可选）MUST 与 Rust 真源逐字零漂移且客户端正负向类型检查全绿通过

### Requirement: 只读扩展的未知值兼容和执行拒绝

客户端协议 MUST 解码未知扩展操作与事件为 Unknown，保留状态中已知项；宿主 MUST 在执行前拒绝未知操作或未知事件，禁止产生授权、投递或成功幂等记录。

#### Scenario: 状态包含未来事件
- **WHEN** 订阅和授权列表混有未来事件
- **THEN** 整帧 MUST 可读且未知项不能解释为已知事件

#### Scenario: 请求包含未来操作或授权事件
- **WHEN** 已协商的本机所有者提交未知操作或携带未知事件的授权或撤权命令
- **THEN** 宿主 MUST 返回 InvalidRequest，策略和成功幂等记录不变

### Requirement: 配对与临时附件旁路兼容

配对响应 MUST 保留线上轮询令牌且调试格式隐藏其内容；临时附件协议默认上限 MUST 为 16 MiB，存储策略可独立收紧，旁路元数据省略有效期 MUST 解码为 600 秒。

#### Scenario: 轮询令牌仅通过线上响应交付
- **WHEN** 同一配对提交结果被调试格式化并序列化
- **THEN** 调试文本 MUST 隐藏令牌且线上值无损往返

#### Scenario: 附件默认边界和有效期
- **WHEN** 上传恰好达到默认上限或多一字节且省略有效期
- **THEN** 默认大小检查 MUST 允许前者并拒绝后者，有效期为 600 秒，显式值仍按原规则处理

### Requirement: TypeScript 扩展状态的运行时兼容

共享 TypeScript 客户端 MUST 在交付只读扩展成功响应前将 subscriptions 和 grants 的未来事件字符串转为 unknown，保留顺序、已知项和其余数据，且不得更改原始帧。

#### Scenario: 客户端直接接收新版节点的扩展状态
- **WHEN** 已就绪的 TypeScript 传输端口收到与请求匹配、未经 Rust 解码的扩展状态 JSON 帧
- **THEN** 两组列表中的未来事件 MUST 原位对应为 unknown，已知项与其余字段不变，后续请求可正常完成

### Requirement: Rust 客户端远程控制通道与命令结果判定

Rust 客户端与桌面远程控制通道 MUST 统一帧上限及有界写入。调用方 SHALL 能区分发送前拒绝、写入期间结果未知、等待中断及协议错误。

#### Scenario: 远程写入受阻或协议错误

- **WHEN** 对端停止读取、发送超限或非法控制帧，或调用方中止正在写入的操作
- **THEN** 受阻写入 MUST 在写入期限或更早的探活期限内结束，取消或半帧失败后不得复用连接。非法帧 SHALL 报告协议错误

#### Scenario: 未确认命令与恢复

- **WHEN** 客户端本地拒绝命令、写入中断、取消等待、断开或收到撤权通知
- **THEN** 本地拒绝 MUST 明确未发送，写入或等待中断无法确定执行结果，取消等待不代表服务端取消。重连 SHALL 仅恢复仍获准的订阅且使用已应用游标，不重发命令

### Requirement: Rust 客户端连接级历史编号预算

独立 Rust 客户端 SHALL 允许调用方显式限制每连接已使用的请求与订阅编号总数和编号 UTF-8 文本总字节。未设置预算时保留原行为。两类编号分别判重，共用预算。

#### Scenario: 编号达到预算及换连接

- **WHEN** 新操作将超过任一上限，或再次使用已完成、已取消或已退订的同类编号
- **THEN** 客户端 MUST 在发送前拒绝，区分超额与重复，保留在途操作和退订能力。已用编号不得淘汰。新连接 SHALL 重新记账，恢复订阅占用新连接的预算

### Requirement: Rust 远程节点访问操作

仅启用 remote 的 Rust 客户端 MUST 提供节点地址及配对码解析、配对提交和单次查询、设备断言构造及远程附件下载与暂存。操作 SHALL 使用既有网关契约，不依赖平台密钥库、Desktop 或 Node，不接管轮询、持久化或重连。

#### Scenario: 配对及设备签名

- **WHEN** 调用方解析配对信息、提交设备公钥、查询审批或提供签名能力生成设备断言
- **THEN** Client MUST 沿用加密地址、节点公钥指纹固定和配对令牌隔离，分别绑定控制与附件作用域，保留原有效期和唯一标识规则。错误与调试输出 SHALL 隐藏令牌、签名及敏感正文

#### Scenario: 远程附件及连接代际

- **WHEN** 通过 Client 下载或暂存远程附件，期间发生鉴权拒绝、超限或桌面连接更换
- **THEN** Client MUST 沿用附件标识、区间、字节限制和回执契约，并使调用方可识别授权拒绝。Desktop SHALL 保留节点和代际校验、撤权处理与安全展示，旧连接结果不得影响新连接

### Requirement: 文件列表区分变更不可用与成功空集

工作区文件列表响应 MUST 兼容可选布尔字段 `changesAvailable`。提供该语义的宿主 MUST 在成功取得状态清单时返回 true，在非 Git 或清单获取失败时返回 false。缺省表示未知。解码该字段时 MUST 拒绝显式 null 和其他非布尔值，其他可空字段不变。该字段与列表截断和单项行数独立。

#### Scenario: 跨版本空列表与响应预算
- **WHEN** 客户端接收成功无变化、清单不可用、旧宿主缺省字段以及接近帧上限的响应
- **THEN** 新客户端 MUST 区分 true、false 与缺省，只有成功且未截断的空变更结果可断言查询范围内无变化，旧客户端可忽略新增字段，编码后控制帧 MUST 小于 256 KiB

### Requirement: 持久命令的唯一精简回执

发布前协议版本 MUST 保持 1。改名与配置更新成功数据仅含 sessionId，创建仅含 sessionId 和 generation，设备批准及配对批准内的设备仅含 deviceId、authGeneration 和实际授予的 role。客户端 MUST 通过订阅或重新读取获取当前摘要。

#### Scenario: 迟到的成功确认与结果不可用

- **WHEN** 标题从甲改乙再改丙，第一次成功确认迟到，或客户端收到 ReceiptUnavailable
- **THEN** 客户端 MUST 保持订阅中的丙和实时提醒，不得从回执更新摘要；不可用时 MUST 提示核实结果，禁止自动重发或跨节点续发

### Requirement: 桌面请求标识的生成与复用

桌面 MUST 为每次新的用户操作或查询分配跨启动唯一的随机请求号，仅重传同一节点同一主体的原请求时才可复用。

#### Scenario: 重启后重复操作

- **WHEN** 桌面以相同身份重启并再次发起相同配置或不同配置的创建请求
- **THEN** 新请求 MUST 使用新标识，不能误重放旧会话或触发旧键冲突，不得自动重发未知结果。

### Requirement: 一致轮内续读和授权详情

历史请求 MUST 支持不透明续读位置，响应分别提供代际、持久化水位、缺口、边界和下一位置。每页限制轮次、条目、编码字节与解压内存，详情独立限制返回量和解压内存。新增 history_detail 后请求和响应各 48 种闭合变体，取代此前阶段计数，Rust、JSON Schema 和 TypeScript MUST 同步，旧样本缺失恢复证据不得推断完整。

#### Scenario: 双方向分片与并发修改
- **WHEN** 主倒序或子正序补齐超大单轮，期间有追加或原位替换
- **THEN** 固定边界按稳定条目切页，页内正序，无重无漏，后续变化通过增量衔接，边界无法维持则明确要求重读。
- **THEN** session_history_page 首次恢复 SHALL 带 recoveryAfterSeq、targetSeq、expandedScopes，子域首读携 recoveryId。续页 continuation 与 cursorTurn 互斥。响应 SHALL 返回 generation、persistedWatermarkSeq、hasWriteGap、boundarySeq、recoveryId、各域 requiredFromTurn 与 requiredThroughTurn（空域均为 null）、firstTurnComplete、lastTurnComplete 和可选 nextContinuation。未完轮不得只返回 nextCursorTurn。

#### Scenario: 位置失效与详情限制
- **WHEN** 跨节点、根、作用域、代际、方向或边界使用位置，权限失效或最小条目加引用超限
- **THEN** 逐次重验，未授权统一 unauthorized，位置错配和最小条目超限分别为 invalid_request 下的 history_position_invalid 和 history_limit，快照丢失或修订变化为 internal_unavailable 下的 history_restart_required，禁止静默回首页或空页循环。合法详情按段返回完整度和下一位置

- **THEN** history_detail MUST 按 sessionId、generation、可选 subagentSessionId、itemKey、field、revision、offset 读取消息、公开推理、工具输入输出或差异文本，返回 dataBase64、status 和可选 nextOffset，按原字节推进。禁止指定路径、Blob 标识、附件或媒体，完整补丁 diffBlobId 和附件继续经授权旁路读取。每段、同键重试和并发等待者均须重验权限、有效引用及边界。

#### Scenario: 下行增量超出整帧预算后的单订阅恢复

- **WHEN** 合法输入已经受理，实时投递或回放的增量加上订阅标识与协议封装后，编码长度超过 256 KiB 硬上限
- **THEN** 宿主 MUST 保持帧上限，禁止发送超限帧或静默截断正文。仅对受影响订阅通知 StreamLagged 并以 lagged 关闭该订阅，保留连接与其他订阅。待发缓冲预算不能替代整帧限制
- **THEN** 客户端 MUST 保留已应用位置。历史暂未提交时宿主在首个恢复请求中有界异步等待，不阻塞其他订阅，超时返回 internal_unavailable 下的 history_wait_timeout。客户端待同代目标历史可用并实际补齐后再续订。原文可完整读取，后续实时增量无重无漏，不得重新提交输入或重复驱动执行。超时或写入缺口须明示未恢复，换代或断开时不得应用迟到旧页
