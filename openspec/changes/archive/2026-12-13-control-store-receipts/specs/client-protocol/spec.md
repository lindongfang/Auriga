## MODIFIED Requirements

### Requirement: `HarnessCapabilities` 能力协商契约与运行视图扩展

共享通信协议 MUST 定义强类型 `HarnessCapabilities` 结构（含驱动轨道、既有能力布尔标记、`supportedEfforts`，以及向后兼容扩展的候选模型清单 `models`、`defaultModel`、权限模式清单 `permissionModes` 与 `defaultPermissionMode`），并以向后兼容默认值挂接至 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary`，客观声明驱动实际生效能力。

#### Scenario: 能力清单向后兼容往返与旧版样本解码

- **WHEN** 分别构造携带完整 `HarnessCapabilities`（含 `models`、`defaultModel`、`permissionModes`（含 `HarnessPermissionModeWire { id, label, description, dangerous }` 及 `dangerous: true` 高危项）与 `defaultPermissionMode`）的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 样本以及省略 `capabilities` 或新扩展字段的旧版 `v1` JSON 样本执行 `serde_json` 编解码往返时
- **THEN** 新版样本 MUST 按 `camelCase` 精确无损往返序列化所有能力布尔标记、受支持的 `effort` 列表及模型/权限模式描述符；省略 `capabilities` 或新字段的旧版样本 MUST 正常解码并回填保守的不可用默认能力视图（空 `models`/`permissionModes` 与 `null` 默认值）而不失败

### Requirement: 会话重命名与运行配置动态切换强类型指令契约

协议 MUST 提供 `session_rename` 与 `session_config_update`，并扩展 `SessionCreateParams`/`SessionSummary` 可选 `model`/`permissionMode`（均自定义脱敏 `Debug`）；控制面 MUST 执行 `SessionWriteToken` 鉴权与真实校验：对 `model` 仅校验安全语法（零本地模型白名单阻断），对 `permissionMode` 校验能力枚举与支持性，绝不静默丢弃。

#### Scenario: `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权

- **WHEN** 构造并编解码 `session_rename`（覆盖非空标题与 `title: null` 恢复默认）、`session_config_update`（可选 `model` / `permissionMode`，含合法自定义模型名与非法控制字符模型名）、携带或省略 `model`/`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary`，格式化打印其 `Debug` 输出，并以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 分别调用控制面 `session_rename`、`session_config_update` 或带新字段的 `session_create` 时
- **THEN** 全部合法请求与 仅含 `sessionId` 的改名与配置成功数据 MUST 按 `snake_case` `action` 与 `camelCase` 属性键无损往返，摘要由订阅或查询获取；`SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 的 `Debug` 文本 MUST 不包含标题原文或工作区路径；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；`session_rename`、`session_config_update` 与 `session_create` 对 `LocalOwner`/`RemoteClient` 的实际语法与权限枚举校验 MUST 生效（合法自定义 `model` 放行、非法空白/控制字符或越界 `permissionMode` 返回 `InvalidRequest`，未声明对应权限维度的默认桩返回 `CapabilityUnsupported`，绝不静默丢弃）

## ADDED Requirements

### Requirement: 持久命令的唯一精简回执

发布前协议版本 MUST 保持 1。改名与配置更新成功数据仅含 sessionId，创建仅含 sessionId 和 generation，设备批准及配对批准内的设备仅含 deviceId、authGeneration 和实际授予的 role。客户端 MUST 通过订阅或重新读取获取当前摘要。

#### Scenario: 迟到的成功确认与结果不可用

- **WHEN** 标题从甲改乙再改丙，第一次成功确认迟到，或客户端收到 ReceiptUnavailable
- **THEN** 客户端 MUST 保持订阅中的丙和实时提醒，不得从回执更新摘要；不可用时 MUST 提示核实结果，禁止自动重发或跨节点续发
