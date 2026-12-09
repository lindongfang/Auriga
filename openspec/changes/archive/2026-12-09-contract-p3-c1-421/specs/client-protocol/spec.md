# Spec Delta: client-protocol

## ADDED Requirements

### Requirement: 回合静默软提示实时状态契约

共享通信协议 MUST 定义强类型结构体 `TurnIdleWarningPayload`（包含已静默秒数 `idleSecs` 与首次触发 Unix 毫秒时间戳 `triggeredAtMs`），并在 `SessionSummary` 上以向后兼容可选字段 `idleWarning`（缺省反序列化为 `None`，为 `None` 时序列化省略）承载当前活跃回合的静默无响应软提示状态；省略该字段的旧版 `v1` 样本 MUST 零破坏解码。

#### Scenario: `TurnIdleWarningPayload` 与 `SessionSummary.idleWarning` 往返编解码及旧版兼容

- **WHEN** 构造并编解码包含 `idleWarning`（`idleSecs`、`triggeredAtMs`）的 `SessionSummary` 与 `WatchState::SessionsSummary` 帧、反序列化省略 `idleWarning` 的旧版 `v1` `SessionSummary` JSON 样本，以及格式化输出携带敏感工作区路径与标题哨兵的 `SessionSummary` `Debug` 文本时
- **THEN** 携带 `idleWarning` 的载荷 MUST 按 `camelCase` 属性键在 `serde_json` 与长度前缀帧中无损往返；省略 `idleWarning` 时 MUST 正常解码为 `None` 且重新序列化时省略该键；`SessionSummary` 的 `Debug` 输出 MUST 继续隐匿工作区路径、Worktree 路径与标题原文

### Requirement: 本机登录环境重载与驱动平滑换代强类型指令契约

共享通信协议 MUST 新增以 `action` 为判别字段的强类型宿主管控指令 `harness_reload_env`（`HarnessReloadEnvParams` 支持可选指定 `harnessId` 或全量重载）及同名响应 `HarnessReloadEnvResult`（包含刷新后环境修订号 `envRevision`、生效 `PATH` 条目数 `pathEntriesCount`、受影响平滑换代驱动列表 `reloadedHarnessIds` 与重载时间戳 `reloadedAtMs`）；控制面 MUST 将其归类为 `Ephemeral` 幂等、严格校验 `LocalAdminToken`（对 `RemoteClient` 与 `RemoteNotifier` 一律返回 `Unauthorized`）并在后端驱动接入前占位返回 `CapabilityUnsupported`；`HarnessReloadEnvParams` 与 `HarnessReloadEnvResult` 的自定义 `Debug` 输出 MUST 强制脱敏隐匿环境变量、路径与驱动标识明细。

#### Scenario: `harness_reload_env` 往返编解码、全量脱敏、本机管理权鉴与 `Ephemeral` 占位路由

- **WHEN** 构造并编解码全量（`{}`）与指定 `harnessId` 的 `harness_reload_env` 请求及 `HarnessReloadEnvResult` 响应、检查包含哨兵字符串与驱动标识的请求/响应 `Debug` 输出，并分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 调用控制面 `harness_reload_env`（含空白 `harnessId` 与正常参数）时
- **THEN** 请求与响应 MUST 精确按 `snake_case` `action: "harness_reload_env"` 与 `camelCase` 属性键无损往返；请求 `Debug` 文本 MUST 隐匿 `harnessId` 为 `"[REDACTED]"`，响应 `Debug` 文本 MUST 仅输出计数与标量元数据而不包含任何 `reloadedHarnessIds` 元素或路径环境变量原文；控制面对 `RemoteClient` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `LocalAdmin` MUST 登记 `Ephemeral` 幂等、对空白 `harnessId` 返回 `InvalidRequest` 并在占位阶段返回 `CapabilityUnsupported`

### Requirement: 声明式按需集成 Harness 配置与目录契约扩展

共享通信协议 MUST 定义开放枚举 `HarnessIntegrationSource`（`builtin_plugin`、`declarative_acp` 与兜底 `Unknown`）、目录项 `HarnessCatalogEntry`，向后兼容扩展 `HarnessConfigListResult.availableCatalog` 与配置项声明式字段（`displayName`、`customArgs`、`source`、`removable`），并新增 `harness_config_remove`（`45` 变体闭合且同步 TS / Schema 零漂移）；控制面 MUST 同步脱敏远程 `customArgs`、对移除指令校验 `LocalAdminToken` 与 `Ephemeral` 幂等，且全部配置结构 MUST 自定义脱敏 `Debug` 隐匿路径、参数、显示名与标识原文。

#### Scenario: `HarnessCatalogEntry`、声明式配置字段与 `harness_config_remove` 往返、脱敏、旧版兼容及 45 变体跨端零漂移

- **WHEN** 编解码含 `availableCatalog` 与声明式字段（`displayName`、`customArgs`、`source`、`removable`）的 `harness_config_list` / `harness_config_update`、`harness_config_remove` 指令与响应、含未知 `HarnessIntegrationSource` 字符串的样本、缺失新增字段的旧版 `v1` 配置样本以及 `PermissionOptionWire` 样本，检查各配置结构体的 `Debug` 脱敏输出，以四类身份调用控制面 `harness_config_list` 与 `harness_config_remove`，并运行无更新环境变量的 `ts_bindings` 与 `json_schema` 校验及前端类型检查时
- **THEN** 全部新旧样本与 `PermissionOptionWire` MUST 无损往返，未知 `HarnessIntegrationSource` MUST 安全降级为 `Unknown`，旧版 `v1` 配置样本 MUST 正常解码为默认缺省值；所有路径、启动参数、`displayName` 与移除目标 `harnessId` 在 `Debug` 输出中 MUST 严格脱敏；控制面对 `RemoteClient` 的 `harness_config_list` MUST 清空 `customProgram`/`detectedProgram`/`customArgs`，对 `harness_config_remove` 远程调用 MUST 返回 `Unauthorized` 且对本机管理合法参数返回占位 `CapabilityUnsupported`；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `45` 个闭合指令变体）MUST 与 Rust 真源逐字一致且前端正负向类型断言全绿通过
