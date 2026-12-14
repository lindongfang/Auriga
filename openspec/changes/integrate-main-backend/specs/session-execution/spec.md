# Spec Delta

## ADDED Requirements

### Requirement: 持久和瞬态命令共享请求键

同一节点 MUST 在授权后按同一客户端与请求号检查两个窗口。有效期与容量仍分别计算，瞬态命令只写内存，不争抢控制库写锁。

#### Scenario: 跨窗口同键异参

- **WHEN** 有效持久请求键被瞬态命令复用，或有效瞬态请求键被持久命令复用
- **THEN** MUST 返回 InvalidRequest 且不执行第二条命令，跨重启仍识别有效持久键，已淘汰键和其他客户端的键不构成冲突。

## MODIFIED Requirements

### Requirement: 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播

控制面 MUST 对 `session_rename` 强制校验 `SessionWriteToken` 并执行 `CommandDurability::Persistent` 持久级幂等（同一 `(clientId, requestId)` 与相同参数重放原结果而不重复写库，同键异参拒绝）；控制面 MUST 校验非空 `sessionId` 且拦截不存在或正在并发硬删除的会话，将 `None`、空串或纯空白标题归一化为 `None`（恢复默认路径派生展示），裁剪合法标题首尾空白并拒绝含控制字符或超长（超过 `200` 字符或 `1024` UTF-8 字节）标题；持久化更新 `control.db` 后 MUST 同步触发 `WatchTopic::SessionsSummary` 修订号递增广播并仅确认目标 `sessionId`，全程零 Harness 子进程拉起且错误响应、调试输出与日志均不得泄露用户标题原文。

#### Scenario: `session_rename` 权限隔离、标题归一化脱敏、状态校验与零进程执行

- **WHEN** 分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `session_rename`（覆盖合法标题首尾裁剪、`title: None` 与纯空白恢复默认、含控制字符与超长 `> 200` 字符或 `> 1024` UTF-8 字节标题、空白或不存在 `sessionId`、正处于硬删除守卫中的 `sessionId` 以及冷态/已归档会话）时
- **THEN** `LocalOwner` 与 `RemoteClient` 对合法请求 MUST 成功持久化更新并返回目标 `sessionId`，读取摘要反映规范化状态（`None` / 空串 / 纯空白返回 `title: None`，`archived` 会话保持 `archived: true`），且全程 `HarnessPort::start_session` 与 `HarnessPort::resume_session` 调用次数 MUST 为 `0`；`LocalAdmin` 与 `RemoteNotifier` MUST 被拦截返回 `Unauthorized`；空白/不存在/硬删除中 `sessionId` 与超长或含控制字符标题 MUST 返回 `InvalidRequest` 且原会话标题保持不变；所有失败响应与 `SessionRenameParams`/`SessionSummary` `Debug` 输出 MUST 不含标题原文

#### Scenario: `session_rename` 跨连接 `SessionsSummary` 实时广播与持久幂等跨重启重放

- **WHEN** 已授权客户端订阅 `WatchTopic::SessionsSummary` 期间，另一客户端先后通过 `ingress` 对活跃及冷态会话发送 `session_rename`（先重命名为自定义标题，再传 `title: None` 清空恢复），随后以同一 `(clientId, requestId)` 在同实例及共享持久化存储重建的新控制面实例上重放相同请求并对比同键异参请求时
- **THEN** 观察订阅端 MUST 实时收到 `revision` 严格递增的 `WatchUpdate(SessionsSummary)` 快照并精确反映最新 `title` 及清空回 `None` 结果；同键同参在持久窗口内（含跨实例重建后）MUST 直接重放原 `sessionId` 成功确认 且 `ControlStore::update_session_title` 写入次数不再递增；同键异参请求 MUST 返回 `InvalidRequest`（幂等冲突）且不覆盖既有标题

### Requirement: 会话运行配置动态切换串行校验、权限拦截与摘要广播

控制面 `session_config_update` MUST 强制校验 `SessionWriteToken` 与 `Persistent` 幂等，拒绝空白/空更新/归档会话；`SessionActor` 串行校验更新：对 `model` 仅检查安全语法且零本地白名单拦截，对 `permissionMode` 校验能力支持与枚举；仅将显式改动项记为覆写并在激活/唤醒时按单维 Delta 下发，失败不脏写且成功时仅返回 `sessionId` 并实时广播 `SessionsSummary`。

#### Scenario: `session_config_update` 权限矩阵、能力与枚举校验、幂等重放及 `SessionsSummary` 实时广播

- **WHEN** 在控制面分别执行：（1）以 `LocalAdmin` 与 `RemoteNotifier` 调用 `session_config_update`；（2）以合法写令牌向未声明 `permissionModes` 的驱动（如 `pi`）提交 `permissionMode`、向已声明能力会话提交越界 `permissionMode` 与非法控制字符 `model`、提交任意合法自定义模型名（如 `"custom/my-model-2026"`，包含空模型列表冷态驱动）、向已归档会话提交或全空字段；（3）先验证驱动下发失败时不脏写，再对冷会话与活跃会话成功切换合法自定义 `model` 或 `permissionMode` 并重放同幂等键请求时
- **THEN** 场景（1）MUST 返回 `Unauthorized`；场景（2）不支持权限维度 MUST 返回 `CapabilityUnsupported`，越界 `permissionMode`/含控制字符 `model`/空参数/归档会话 MUST 返回 `InvalidRequest`，合法自定义模型名 MUST 无白名单阻断并成功转发至底层驱动（如 `turn/start` 或 `session/set_model`）；场景（3）失败时 `SessionSummary` 生效值保持原值，成功时首次和重放仅确认 `sessionId`，同幂等键仅执行一次真实切换、`SessionsSummary` 广播最新状态且未修改维度保持零覆写
