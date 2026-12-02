# session-execution 长期验收套件

- 对应长期规格：openspec/specs/session-execution/spec.md
- Stable IDs: SESS-001, SESS-002, SESS-003, SESS-004, SESS-005, SESS-006
- Source definitions: openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-execution/spec.md | 控制面四层单向分层与能力令牌鉴权 | 四层单向依赖守护与越权指令拦截 | SESS-001、SESS-002 |
| openspec/specs/session-execution/spec.md | 协议入口连接生命周期、握手超时与资源限流 | 首帧握手超时、协议不兼容与在途并发限流 | SESS-003、SESS-004 |
| openspec/specs/session-execution/spec.md | 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传 | 单会话流式执行、回放环无缝续传、取消与慢连接隔离 | SESS-005、SESS-006 |

## Cases

### SESS-001 控制面四层单向分层与全工作区依赖门禁

- 用例级别：L1/L3
- 操作步骤：在仓库根目录依次执行 `cargo test -p auriga-control-plane control_plane_internal_directories_enforce_one_way_layering --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`，检查 `crates/control-plane/src/` 下 `ingress`、`app`、`domain`、`ports` 四层源码的静态导入扫描结果以及工作区成员传递依赖图（含 `auriga-control-plane`、`auriga-host`、`auriga-platform`、`auriga-contract` 与 `auriga-remote-gateway`）。
- 预期结果：两项静态依赖门禁全部通过（退出码 `0`）；确认 `auriga-control-plane` 内部严格保持 `ingress → app → domain → ports` 单向依赖（`app` 不得引用 `ingress`，`domain` 不得引用 `app`/`ingress`，`ports` 零内部向上依赖）；`auriga-control-plane` 工作区传递闭包仅含 `auriga-contract`（零 `rusqlite`、`auriga-transcript`、`auriga-harness-driver` 依赖），`auriga-platform` 与 `auriga-contract` 保持零 `tokio` / `tracing` 传递依赖，且 `auriga-remote-gateway` 传递闭包仍严格只含 `auriga-contract`。

### SESS-002 基于能力令牌的越权指令拦截与订阅拒绝断言

- 用例级别：L3/L5
- 操作步骤：在 `crates/control-plane` 测试中构造注入 `FakeHarnessPort`、`InMemoryControlStore` 与内存 `SnapshotRecoverySource` / `SnapshotWriteSink` 的 `ControlPlaneApp`，通过共享 `ingress::serve_connection` 入口建立三类已授权测试连接：① `LocalAdmin` 连接（`ClientKind::LocalAdminCli`，经 `TrustGate::admit_local` 授予 `AccessScope::LocalAdmin`）；② `LocalOwner` 连接（`ClientKind::LocalWorkbench`，经 `TrustGate::admit_local` 授予 `AccessScope::LocalOwner`）；③ `RemoteNotifier` 模拟授权连接（仅持 `NotifierWatchToken`）。依次向 `LocalAdmin` 与 `RemoteNotifier` 发送 `SessionCreate`、`SessionPrompt`、`SessionCancel`、`Subscribe(WatchTopic::HostStatus)`（测 `RemoteNotifier` 越权）、`Subscribe(WatchTopic::PairedDevices)`（测 `RemoteNotifier` 越权）、`Subscribe(WatchTopic::SessionsSummary)` 与 `Subscribe(CursorStream)`（同时验证 `LocalAdmin` 的合法 `HostStatus`/`HostDoctor` 命令不受影响）；随后通过 `LocalOwner` 连接执行合法会话创建/订阅/提示与取消，并以同一 `request_id` 先后发送参数不同的 `SessionCreate` 验证幂等冲突，结束后关闭所有连接与任务。
- 预期结果：① `LocalAdmin` 的 `HostStatus` / `HostDoctor` 正常成功，但其发起的 `SessionCreate`、`SessionPrompt`、`SessionCancel` 一律返回 `CommandOutcome::Err { category: ContractErrorCategory::Unauthorized, .. }`，其发起的 `Subscribe(WatchTopic::SessionsSummary)` 与 `Subscribe(CursorStream)` 一律返回 `ServerFrame::SubscriptionRejected { subscription_id, category: ContractErrorCategory::Unauthorized, .. }`（不创建会话、不调用 `FakeHarnessPort`、不破坏该连接既有合法订阅）；② `RemoteNotifier` 发起的任意会话读写命令返回 `CommandOutcome::Err { category: Unauthorized, .. }`，且发起 `Subscribe(WatchTopic::HostStatus)`、`WatchTopic::PairedDevices`、`WatchTopic::SessionsSummary` 与 `CursorStream` 均返回 `ServerFrame::SubscriptionRejected { subscription_id, category: Unauthorized, .. }`；③ `LocalOwner` 所有会话指令与订阅正常通过；④ 同 `request_id` 异参数重复请求确定性返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`。

### SESS-003 首帧 5 秒握手超时、非 `Hello` 首帧与不兼容版本拒连

- 用例级别：L4/L5
- 操作步骤：通过 `ingress::serve_connection` 启动四组独立连接边界测试（保持至少 1 条健康对照连接同步运行）：① **静默超时**：客户端建连后不发送任何帧持续静默超过 `5 s`（`HANDSHAKE_TIMEOUT`）；② **首帧非 `Hello`**：客户端首帧直接发送 `ClientFrame::Command`（如 `HostStatus`）；③ **协议主版本不兼容**：客户端首帧发送 `HelloFrame { protocol_version: PROTOCOL_VERSION + 1, .. }`；④ **未知客户端形态**：客户端首帧发送 `HelloFrame { client_kind: ClientKind::Unknown, .. }`。记录各连接下行收到的帧及服务端连接任务退出耗时，结束后关闭健康对照连接。
- 预期结果：① 静默连接在 `5 s` 超时窗口到达后（约 `5.0 s ~ 5.5 s` 内）被服务端主动断开（未返回 `Welcome`）；② 首帧非 `Hello` 连接在毫秒级立即被拒绝并关闭（未返回 `Welcome`）；③ 协议版本不兼容连接精确收到 `ServerFrame::Goodbye { reason: DisconnectReason::ProtocolIncompatible }` 后关闭；④ `ClientKind::Unknown` 连接精确收到 `ServerFrame::Goodbye { reason: DisconnectReason::Unauthorized }` 后关闭；上述 4 类异常连接全程零影响健康对照连接。

### SESS-004 单帧 `256 KiB` 上限、最大并发订阅数与在途命令数限流

- 用例级别：L3/L5
- 操作步骤：使用 `auriga-contract::codec` 与 `ingress::serve_connection` 在单条已握手的 `LocalOwner` 连接上执行三项限流断言：① **单帧上限**：尝试经由编解码入口投递长度为 `MAX_CONTROL_FRAME_BYTES + 1`（`262145` 字节）的帧；② **并发订阅上限**：在单连接连续发起 `MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN`（`16`）个合法 `Subscribe` 均成功建立后，再发起第 `17` 个 `Subscribe`，核验其拒绝帧及前 `16` 个既有订阅正常推送，随后退订 1 个订阅再重发第 `17` 个订阅；③ **在途命令上限**：配置 `FakeHarnessPort` 挂起命令响应直至手动放行，连续发送 `MAX_IN_FLIGHT_COMMANDS_PER_CONN`（`16`）条 `SessionPrompt` 使 16 条命令同时处于在途态后，立即发送第 `17` 条 `Command`，核对拒绝结果后再放行前 16 条在途命令并补发新命令，最后清理连接与任务。
- 预期结果：① 超出 `262144` 字节的帧在读取长度头阶段即返回 `FrameCodecError::FrameTooLarge` 并中断通道，未分配载荷缓冲；② 第 `17` 个并发订阅立即精确收到 `ServerFrame::SubscriptionRejected { subscription_id, category: ContractErrorCategory::InvalidRequest, .. }`，且前 `16` 个既有订阅连接不断开并继续正常接收更新；退订释放槽位后新订阅恢复成功；③ 在途命令满 `16` 条时第 `17` 条命令立即精确收到 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`（不无界入队阻塞），待在途命令完成释放槽位后新命令正常受理执行。

### SESS-005 单根会话 `SessionActor` 串行定序、阻塞写不卡死与非下溢回放环续传

- 用例级别：L4/L5
- 操作步骤：装配带可控阻塞 `FakeHarnessPort`、带阻塞门闩（模拟持久化写阻塞态）的受控测试 `SnapshotWriteSink`（并在宿主集成对照中使用 `TranscriptStore::set_block_writer_for_test` 真实阻塞后台写线程）及 `InMemoryControlStore` 的 `ControlPlaneApp`，通过 `LocalOwner` 连接执行：① 创建会话并订阅 `CursorStream`（`resume_cursor: None`），开启 `SnapshotWriteSink` 阻塞门闩（使落盘侧处于阻塞态）后并发提交 2 个 `SessionPrompt`，由 `FakeHarnessPort` 连续发出 20 条混合 `Append`/`Replace` 增量事件，测量 `SessionActor` 派发与客户端收到全部 `StreamDelta` 耗时，随后释放阻塞门闩；② 记录收到第 `10` 条 `StreamDelta` 时的 `(generation, event_seq)` 后客户端主动断开，等待剩余第 `11..=20` 条事件发出后，携带 `StreamResumeCursor { generation, last_event_seq: seq_10 }` 重新发起 `Subscribe(CursorStream)`；③ 向同会话注入超过内存回放环容量上限（`> 512` 帧）的突发事件流后，以过旧的 `seq_10` 游标重续订阅（同时验证干净重启空环状态下持旧序号 `seq < current_seq` 同代际重续或跨代际重续不发生 `u64` 下溢）；④ 以错误的旧代际 `TimelineGeneration` 重续订阅。测试结束后关闭会话与任务。
- 预期结果：① 即使在真实写入阻塞门闩锁住期间，`SessionActor` 仍顺序完成控制指令与 `spawn_blocking` `bind_native_session_id`，并在亚秒级内无阻塞向订阅端发出全部 `StreamDelta`，所有事件 `stamp.event_seq` 严格单调递增、无乱序无重复；② 带第 `10` 条水位重续时，客户端从内存回放环精确补齐第 `11..=20` 条全部缺口事件（零丢失、零重复、不发 `StreamReset`）；③ 游标落后超出回放环下界（`resume_cursor.last_event_seq < resumable_floor`，无任何下溢 panic）时立即下发 `ServerFrame::StreamLagged { subscription_id, notice: StreamLaggedNotice { generation, watermark_event_seq } }` 并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`；④ 代际不匹配时先行下发 `ServerFrame::StreamReset { generation }` 再推送当前代际缓冲事件。

### SESS-006 在途运行取消、慢连接背压隔离与停机 `Goodbye` 通知

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 上创建会话并同时挂接两条 `LocalOwner` 订阅连接：健康订阅端 A 持续读取全部帧；慢连接订阅端 B 建立后停止从接收通道读取帧直至触及积压硬上限。通过 `FakeHarnessPort` 持续产生带不同 `anchor_seq` 的高吞吐增量事件直至慢连接 B 触顶降级；随后通过健康连接 A 发送 `CommandPayload::SessionCancel` 中断仍在进行的模拟运行，检查健康端 A 收到的终态帧与 `SnapshotWriteSink` 的最终 `flush_session_clean` 调用；最后向 `ControlPlaneApp` 触发宿主停机广播并检查全部剩余活跃连接收到的帧，结束后清理任务。
- 预期结果：慢连接 B 触及积压硬上限时精确收到 `ServerFrame::StreamLagged` 并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`，而健康订阅端 A 全程零丢帧（同类锚点按 `Append`/`Replace` 合法合并且 `event_seq` 严格递增）、接收延迟不受慢连接 B 拖累；`SessionCancel` 成功受理并调用底层 `HarnessSessionHandle::cancel()`，当前回合在超时前中断并将 `is_complete: true` 终态事件交付至健康订阅端 A 且顺序触发 `SnapshotWriteSink::flush_session_clean`；宿主停机广播触发后，所有活跃连接通过 `ConnectionRegistry` 收到 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 并有序关闭。
