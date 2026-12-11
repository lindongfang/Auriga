# Spec Delta: session-execution

## ADDED Requirements

### Requirement: 可扩展会话与轮次选项的控制面安全/能力强校验、零覆写边界及部分成功状态同步

控制面 `domain::session_config` 与 `SessionActor` MUST 围绕 `SessionOptionPatch` 与 `TurnPromptOptions` 强制校验扩展选项数目/字节上限、保留键隔离、控制字符、作用域一致性、候选集合与能力白名单（未声明键返 `CapabilityUnsupported`），并在 `session_create` 剥离等于默认值的项及保持常规建连/多轮/`resume` 零隐式覆写；当 `set_session_config` 局部失败并返回非空 `applied_patch` 时，`SessionActor` MUST 即时同步已生效维度到状态快照与 `SessionsSummary` 广播后再返回错误。

#### Scenario: 扩展选项语法/保留键/作用域/未声明能力校验、默认值零覆写及 ACP 部分成功同步闭环

- **WHEN** 在控制面与宿主机跨进程测试中执行：（1）向 `session_create`、`session_config_update`、`session_prompt` 与 `external_session_prompt` 提交合法受支持扩展选项、未声明键、错误作用域键、越界候选值、保留键碰撞、控制字符/超长键值及超 `32` 项集合；（2）创建会话时携带等于 `default_value` 的扩展选项或常规建会话后接连续多轮普通提示并历经卸载 `resume`；以及（3）向声明支持多模式与自定义模型的 ACP 会话同时发送 `permissionMode`（可成功切换）与 `model`（底层拒绝失败）的 `session_config_update` 更新时
- **THEN** 场景（1）未声明键及未知作用域返回 `CapabilityUnsupported`，保留键/错作用域/越界枚举/非法字符/超限返回 `InvalidRequest`，合法声明选项精确透传至对应 `SessionOptionPatch` 或 `TurnPromptOptions`；场景（2）默认值被归一不触发下行覆写，常规建连/恢复全程维持扩展选项零下发；场景（3）即便请求最终返回错误，`SessionActor` 内部状态、`SessionSummary` 生效模式与实时 `SessionsSummary` 广播 MUST 已真实推进为成功切入的新 `permissionMode` 而 `model` 维持原值，消除前后端状态撕裂
