## MODIFIED Requirements

### Requirement: 会话重命名与运行配置动态切换强类型指令契约

协议 MUST 提供 `session_rename` 与 `session_config_update`，并扩展 `SessionCreateParams`/`SessionSummary` 可选 `model`/`permissionMode`（均自定义脱敏 `Debug`）；控制面 MUST 执行 `SessionWriteToken` 鉴权与真实校验：对 `model` 仅校验安全语法（零本地模型白名单阻断），对 `permissionMode` 校验能力枚举与支持性，绝不静默丢弃。

#### Scenario: `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权

- **WHEN** 构造并编解码 `session_rename`（覆盖非空标题与 `title: null` 恢复默认）、`session_config_update`（可选 `model` / `permissionMode`，含合法自定义模型名与非法控制字符模型名）、携带或省略 `model`/`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary`，格式化打印其 `Debug` 输出，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 分别调用控制面 `session_rename`、`session_config_update` 或带新字段的 `session_create` 时
- **THEN** 全部合法请求与 `SessionSummary` 响应 MUST 按 `snake_case` `action` 与 `camelCase` 属性键无损往返且省略新字段的旧版样本正常解码；`SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 的 `Debug` 文本 MUST 不包含标题原文或工作区路径；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；`session_rename`、`session_config_update` 与 `session_create` 对 `LocalOwner`/`RemoteClient` 的实际语法与权限枚举校验 MUST 生效（合法自定义 `model` 放行、非法空白/控制字符或越界 `permissionMode` 返回 `InvalidRequest`，未声明对应权限维度的默认桩返回 `CapabilityUnsupported`，绝不静默丢弃）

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
