## ADDED Requirements

### Requirement: 会话运行配置动态切换串行校验、权限拦截与摘要广播

控制面 `session_config_update` MUST 强制要求 `SessionWriteToken`（`LocalAdmin`/`RemoteNotifier` 返回 `Unauthorized`）并以 `Persistent` 语义幂等去重；空白会话、空更新与归档会话 MUST 被拒绝为 `InvalidRequest`。`SessionActor` 串行对照实时或探测 `HarnessCapabilities` 校验（无可用维度返回 `CapabilityUnsupported`，越界/空白返回 `InvalidRequest`）；活跃会话须驱动下发成功后再更新运行态，冷/重连会话记录并在唤醒就绪后自动同步，成功后通过 `WatchTopic::SessionsSummary` 广播最新 `SessionSummary`。

#### Scenario: `session_config_update` 权限矩阵、能力与枚举校验、幂等重放及 `SessionsSummary` 实时广播

- **WHEN** 在控制面分别执行：（1）以 `LocalAdmin` 与 `RemoteNotifier` 调用 `session_config_update`；（2）以合法写令牌向未声明 `permissionModes` 的驱动（如 `pi`）提交 `permissionMode`、向已声明能力的会话提交越界 `model`/`permissionMode`、向已归档会话提交或提交全空字段；（3）先验证驱动下发失败时运行态不被脏写，再以 `LocalOwner`/`RemoteClient` 对冷会话与活跃会话成功切换有效 `model`/`permissionMode` 并重复发送同幂等键请求
- **THEN** 场景（1）MUST 返回 `Unauthorized`；场景（2）不支持维度 MUST 返回 `CapabilityUnsupported`，越界/空参数/归档会话 MUST 返回 `InvalidRequest`（冷态越界不得拉起子进程）；场景（3）失败时 `SessionSummary` 生效值 MUST 保持原值，成功时同幂等键重放返回一致结果且仅执行一次真实切换、`WatchTopic::SessionsSummary` MUST 立即推送最新 `model`/`permissionMode`/`capabilities`，且冷会话后续唤醒提交回合时自动沿用已选配置
