# Spec Delta: session-execution

## ADDED Requirements

### Requirement: 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播

控制面 MUST 对 `session_rename` 强制校验 `SessionWriteToken` 并执行 `CommandDurability::Persistent` 持久级幂等（同一 `(clientId, requestId)` 与相同参数重放原结果而不重复写库，同键异参拒绝）；控制面 MUST 校验非空 `sessionId` 且拦截不存在或正在并发硬删除的会话，将 `None`、空串或纯空白标题归一化为 `None`（恢复默认路径派生展示），裁剪合法标题首尾空白并拒绝含控制字符或超长（超过 `200` 字符或 `1024` UTF-8 字节）标题；持久化更新 `control.db` 后 MUST 同步触发 `WatchTopic::SessionsSummary` 修订号递增广播并返回最新 `SessionSummary`，全程零 Harness 子进程拉起且错误响应、调试输出与日志均不得泄露用户标题原文。

#### Scenario: `session_rename` 权限隔离、标题归一化脱敏、状态校验与零进程执行

- **WHEN** 分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用控制面 `session_rename`（覆盖合法标题首尾裁剪、`title: None` 与纯空白恢复默认、含控制字符与超长 `> 200` 字符或 `> 1024` UTF-8 字节标题、空白或不存在 `sessionId`、正处于硬删除守卫中的 `sessionId` 以及冷态/已归档会话）时
- **THEN** `LocalOwner` 与 `RemoteClient` 对合法请求 MUST 成功持久化更新并按规范化语义返回最新 `SessionSummary`（`None` / 空串 / 纯空白返回 `title: None`，`archived` 会话保持 `archived: true`），且全程 `HarnessPort::start_session` 与 `HarnessPort::resume_session` 调用次数 MUST 为 `0`；`LocalAdmin` 与 `RemoteNotifier` MUST 被拦截返回 `Unauthorized`；空白/不存在/硬删除中 `sessionId` 与超长或含控制字符标题 MUST 返回 `InvalidRequest` 且原会话标题保持不变；所有失败响应与 `SessionRenameParams`/`SessionSummary` `Debug` 输出 MUST 不含标题原文

#### Scenario: `session_rename` 跨连接 `SessionsSummary` 实时广播与持久幂等跨重启重放

- **WHEN** 已授权客户端订阅 `WatchTopic::SessionsSummary` 期间，另一客户端先后通过 `ingress` 对活跃及冷态会话发送 `session_rename`（先重命名为自定义标题，再传 `title: None` 清空恢复），随后以同一 `(clientId, requestId)` 在同实例及共享持久化存储重建的新控制面实例上重放相同请求并对比同键异参请求时
- **THEN** 观察订阅端 MUST 实时收到 `revision` 严格递增的 `WatchUpdate(SessionsSummary)` 快照并精确反映最新 `title` 及清空回 `None` 结果；同键同参在持久窗口内（含跨实例重建后）MUST 直接重放先前的 `SessionSummary` 且 `ControlStore::update_session_title` 写入次数不再递增；同键异参请求 MUST 返回 `InvalidRequest`（幂等冲突）且不覆盖既有标题
