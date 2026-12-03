# Spec Delta

## ADDED Requirements

### Requirement: 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线

人工交互主会话在连续无活跃运行 `Run`、无待决权限审批且无共享排队输入达到配置的空闲阈值（默认 `3600` 秒，配置为 `0` 时关闭自动卸载）后，宿主 MUST 经受控串行复核安全关闭底层受管进程组、干净排空快照脏标记并卸载内存 `SessionActor`，避免定时器与并发新输入产生 TOCTOU 竞争误杀；此后客户端再次提交提示或订阅时 MUST 透明通过 `session/resume` 唤醒原会话，保持原有时间线代际与连续递增轮次索引；同时每活跃主会话的额外宿主内存占用 SHALL 满足质量基线（`≤ 5 MB`）。

#### Scenario: 默认策略、并发输入防误杀、缩时自动空闲卸载与原代际无感唤醒及内存基线

- **WHEN** 验证默认会话资源策略与关闭阈值的行为边界、在空闲即将到期并发提交新提示词防误杀，随后在缩短的测试空闲窗口静置已执行过一轮对话的会话直至底层进程退出归零并再次发送新提示词，以及在 Release 下创建多个并发活跃主会话并采样宿主进程常驻内存增量时
- **THEN** 默认阈值 MUST 为 `3600` 秒且 `0` 时绝不自动卸载；并发输入不得被空闲卸载误杀；超时静置后底层受管进程组 MUST 彻底退出归零且脏标已清理；再次发消息 MUST 透明触发 `session/resume` 沿用原代际并从 `turn_index = 1` 续接执行；每活跃主会话额外宿主内存均值 MUST `≤ 5 MB`

### Requirement: 外部原生会话零副作用浏览与发消息自动登记恢复

持有只读令牌的连接查询或预览外部原生会话列表与内容时，控制面 MUST 仅通过短生命周期下行 ACP 请求（`session/list` 与只读 `session/load`）返回结果，严禁向 `control.db`、`transcript.db` 写入记录或残留存活受管子进程；仅当持有会话写令牌的连接向目标外部原生会话显式发起提示或恢复时，控制面 MUST 自动登记工作区与会话记录、接入或复用既有逻辑会话并经 `session/resume` 恢复执行；当对端不支持对应标准 ACP 方法时 MUST 返回 `CapabilityUnsupported`。

#### Scenario: 外部原生会话只读浏览零落库、发消息自动登记恢复与不支持能力报错

- **WHEN** 分别调用 `external_sessions_list`、`external_session_preview` 浏览外部原生会话、随后调用 `external_session_prompt` 向外部原生会话发起提示词，以及向返回 `-32601` 的 Harness 发起外部列表或预览请求时
- **THEN** 只读列表与预览完成后 `control.db` 与 `transcript.db` MUST 保持零新增写入且底层临时子进程全部归零退出；`external_session_prompt` MUST 首次自动登记并在重复调用时复用同一逻辑 `sessionId` 恢复执行；对不支持的 ACP 方法 MUST 返回 `CapabilityUnsupported`

### Requirement: 会话列表、归档控制与级联硬删除闭环

持有相应授权的连接 MUST 支持通过 `session_list` 按归档标记筛选会话列表、通过 `session_archive` 切换归档状态（零进程拉起）；执行 `session_delete_hard` 彻底删除会话时，控制面 MUST 先停止活跃 `SessionActor` 并向全部在线 `CursorStream` 订阅者下发 `SubscriptionClosed(SessionDeleted)`（不中断同一连接其余订阅）、回收受管进程组，随后严格排空展示快照 FIFO 队列后删除该会话全部时间线与子表记录及磁盘 `Blob` 文件并触发增量空间回收，从 `control.db` 删除会话记录（保留最小审计记录），并尽力调用原生 `session/delete`（失败或不支持不回滚本地删除）。

#### Scenario: 会话归档筛选与彻底硬删除在线订阅通知及全链路清理

- **WHEN** 创建并运行包含持久 `Blob` 与审批审计的会话并在连接同时订阅多条流期间先切换归档筛选列表，随后执行 `session_delete_hard` 彻底删除目标会话时
- **THEN** 归档会话 MUST 从默认 `includeArchived = false` 列表隐藏并可切回；硬删除期间目标会话在线订阅 MUST 立即收到 `SubscriptionClosed`（`reason = session_deleted`）而其余会话订阅不受影响；受管进程组、`transcript.db` 明细与磁盘 `Blob` 及 `control.db` 会话记录 MUST 全部彻底清除并触发空间回收，最小 `approval_audit` 保留，尽力原生删除结果准确回传
