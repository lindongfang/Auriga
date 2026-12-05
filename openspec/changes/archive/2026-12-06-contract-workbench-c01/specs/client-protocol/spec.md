## MODIFIED Requirements

### Requirement: `HarnessCapabilities` 能力协商契约与运行视图扩展

共享通信协议 MUST 定义强类型 `HarnessCapabilities` 结构（含驱动轨道、既有能力布尔标记、`supportedEfforts`，以及向后兼容扩展的候选模型清单 `models`、`defaultModel`、权限模式清单 `permissionModes` 与 `defaultPermissionMode`），并以向后兼容默认值挂接至 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 与 `SessionCreatedResult`，客观声明驱动实际生效能力。

#### Scenario: 能力清单向后兼容往返与旧版样本解码

- **WHEN** 分别构造携带完整 `HarnessCapabilities`（含 `models`、`defaultModel`、`permissionModes`（含 `HarnessPermissionModeWire { id, label, description, dangerous }` 及 `dangerous: true` 高危项）与 `defaultPermissionMode`）的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary`、`SessionCreatedResult` 样本以及省略 `capabilities` 或新扩展字段的旧版 `v1` JSON 样本执行 `serde_json` 编解码往返时
- **THEN** 新版样本 MUST 按 `camelCase` 精确无损往返序列化所有能力布尔标记、受支持的 `effort` 列表及模型/权限模式描述符；省略 `capabilities` 或新字段的旧版样本 MUST 正常解码并回填保守的不可用默认能力视图（空 `models`/`permissionModes` 与 `null` 默认值）而不失败

## ADDED Requirements

### Requirement: 会话重命名与运行配置动态切换强类型指令契约

共享通信协议 MUST 新增强类型会话指令 `session_rename`（`SessionRenameParams`，自定义脱敏 `Debug` 隐匿标题原文）与 `session_config_update`（`SessionConfigUpdateParams`），成功均返回 `SessionSummary`；`SessionCreateParams` 与 `SessionSummary` MUST 向后兼容扩展可选 `model` 与 `permissionMode` 且自定义脱敏 `Debug`；控制面在后端实现落地前 MUST 为新指令与未就绪参数预置 `SessionWriteToken` 鉴权与非静默 `CapabilityUnsupported` 占位保护。

#### Scenario: `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权

- **WHEN** 构造并编解码 `session_rename`（覆盖非空标题与 `title: null` 恢复默认）、`session_config_update`（可选 `model` / `permissionMode`）、携带或省略 `model`/`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary`，格式化打印其 `Debug` 输出，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 分别调用控制面 `session_rename` / `session_config_update` 或带新字段的 `session_create` 时
- **THEN** 全部合法请求与 `SessionSummary` 响应 MUST 按 `snake_case` `action` 与 `camelCase` 属性键无损往返且省略新字段的旧版样本正常解码；`SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 的 `Debug` 文本 MUST 不包含标题原文或工作区路径；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner`/`RemoteClient` 占位调用及未就绪 `SessionCreateParams` 新参数 MUST 返回 `CapabilityUnsupported` 而非静默丢弃

### Requirement: 宿主级全局并发进程池向后兼容契约与管理指令

共享通信协议 MUST 在 `HarnessConfigListResult` 向后兼容扩展 `globalMaxConcurrentProcesses`（默认 `8`，受控区间 `1..=16`）与 `activeRootProcesses`（默认 `0`），并新增 `host_concurrency_update` 管理指令（`HostConcurrencyUpdateParams` → `HostConcurrencyUpdatedResult`）；`HarnessConfigUpdateParams.maxConcurrentProcesses` MUST 转为可选字段，控制面 MUST 强制 `LocalAdminToken` 鉴权并预置窄端口默认占位拒绝。

#### Scenario: 全局并发池默认回填、可选单驱动并发字段与管理权限门禁

- **WHEN** 反序列化省略 `globalMaxConcurrentProcesses` 与 `activeRootProcesses` 的旧版 `HarnessConfigListResult` 样本以及省略 `maxConcurrentProcesses` 的 `HarnessConfigUpdateParams` 样本，编解码 `host_concurrency_update` 指令及响应，并以 `RemoteClient` / `RemoteNotifier` 与 `LocalOwner` / `LocalAdmin` 调用 `host_concurrency_update` 时
- **THEN** 旧版 `HarnessConfigListResult` MUST 自动回填 `globalMaxConcurrentProcesses == 8` 与 `activeRootProcesses == 0`；省略 `maxConcurrentProcesses` 的 `HarnessConfigUpdateParams` MUST 成功解析为 `None` 且既有携带数值的旧样本保持完全兼容；`RemoteClient` 与 `RemoteNotifier` 调用 `host_concurrency_update` MUST 被返回 `Unauthorized` 拒绝，本机管理端占位默认路径 MUST 返回 `CapabilityUnsupported`

### Requirement: Git Worktree 隔离生命周期字段与 2A 配对最小权限降级契约

共享通信协议 MUST 为 `SessionCreateParams` / `SessionForkParams` 扩展可选 Worktree 参数、为 `SessionSummary` 扩展 Worktree 状态与脱敏 `worktreePath`、为 `SessionArchiveParams` / `SessionDeleteHardParams` 扩展默认 `false` 的 `cleanupWorktree`，并为 `PairingRequestDecideParams` 扩展可选 `grantedRole`；控制面在后端落地前 MUST 对未实现能力及未知角色非静默拒绝，且契约须同步导出至 TS、JSON Schema 与 `v1` 样本。

#### Scenario: Worktree 与 `grantedRole` 向后兼容、失败关闭及跨端 TS/Schema 零漂移

- **WHEN** 编解码携带与省略 Worktree 生命周期字段（`useWorktree`、`baseBranch`、`newBranch`、`gitBranch`、`isWorktree`、`worktreePath`、`worktreeCleaned`、`cleanupWorktree`）的会话载荷、携带或省略 `grantedRole`（含未知角色字符串）的 `PairingRequestDecideParams`，执行控制面非静默保护校验，并运行无更新环境变量的 `ts_bindings`、`json_schema`（`41` 个闭合 `CommandPayload` 变体）、`v1/wire_samples.json` 全量样本校验及前端 `contract-types.test.ts` 正负向断言时
- **THEN** 省略新增字段的旧版载荷 MUST 正常解码（`cleanupWorktree == false`、`isWorktree == false`、`worktreeCleaned == false`、`grantedRole == None`），未知 `grantedRole` 字符串 MUST 解析为 `Some(RemotePeerRole::Unknown)` 且 `SessionSummary` `Debug` MUST 隐匿 `worktreePath`；控制面收到 `RemotePeerRole::Unknown` MUST 返回 `InvalidRequest`、收到其余未实现 Worktree/`grantedRole` 请求 MUST 返回 `CapabilityUnsupported`；`contract.ts` 与 `auriga-protocol.v1.schema.json` MUST 与 Rust 真源逐字一致且前端正负向类型断言零错误通过
