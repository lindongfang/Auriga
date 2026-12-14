# Spec Delta

## ADDED Requirements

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
