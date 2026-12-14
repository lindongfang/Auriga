# Spec Delta

## MODIFIED Requirements

### Requirement: 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离

`auriga-node` 内的控制面 MUST 扩展 `HarnessPort`、`HarnessSessionHandle`、`HarnessStreamEvent` 与唯一根 `SessionActor`，在维持串行定序、`LocalOwner`/`RemoteClient` 写权限隔离及四层单向依赖的前提下支持：`SessionPrompt(effort)`/`ExternalSessionPrompt(effort)`；活跃期 `SessionSteer`（直发并发连接，持权威 `native_turn_id` 且 `activeTurnNotSteerable` 不破流）；空闲期 `SessionFork`（派生独立逻辑与原生会话）；空闲期 `SessionReview`（纳入现有回合与看门狗监管）；对于冷态未建连会话在执行 `effort`、`fork` 或 `review` 前 MUST 支持按需唤醒握手刷新 `HarnessCapabilities` 后再裁决。

#### Scenario: 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝

- **WHEN** 在 `SessionActor` 与 `ingress` 集成验证中，分别由 `LocalOwner`/`RemoteClient` 与越权 `RemoteNotifier`/`LocalAdmin` 调用 `session_prompt(effort)`（含冷态按需唤醒刷新能力）、`session_steer`（覆盖活跃可插话回合、`activeTurnNotSteerable` 拒收、无活跃回合）、`session_fork` 与 `session_review`（覆盖空闲态成功与忙碌/排队态冲突拒绝）时
- **THEN** 越权角色 MUST 被统一返回 `Unauthorized` 拦截且不触达下行驱动；合法 `session_steer` MUST 携正确 `expectedTurnId` 成功注入当前活跃回合且拒收不中断原有流；`session_fork` MUST 创建独立逻辑会话与独立代际，源会话原有时间线与快照 MUST 零污染；`session_review` MUST 纳入常规回合状态机直至正常完成或取消
