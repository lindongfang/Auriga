# session-execution 长期验收套件

- 对应长期规格：openspec/specs/session-execution/spec.md
- Stable IDs: SESS-001, SESS-002, SESS-003, SESS-004, SESS-005, SESS-006, SESS-007, SESS-008, SESS-009, SESS-010, SESS-011, SESS-012, SESS-013, SESS-014, SESS-015, SESS-016, SESS-017, SESS-018, DAEM-012
- Source definitions: openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-execution/spec.md | 控制面四层单向分层与能力令牌鉴权 | 四层单向依赖守护与越权指令拦截 | SESS-001、SESS-002 |
| openspec/specs/session-execution/spec.md | 协议入口连接生命周期、握手超时与资源限流 | 首帧握手超时、协议不兼容与在途并发限流 | SESS-003、SESS-004 |
| openspec/specs/session-execution/spec.md | 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传 | 单会话流式执行、回放环无缝续传、取消与慢连接隔离 | SESS-005、SESS-006、SESS-012 |
| openspec/specs/session-execution/spec.md | 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传 | 多子 Agent 交错索引合并保真、多次委派与无身份工具结果不伪造子会话 | SESS-011 |
| openspec/specs/session-execution/spec.md | 零进程拉起的历史只读分页与子 Agent 侧表查询编排 | 跨重启零进程拉起命中快照首屏与越权读拦截 | SESS-013 |
| openspec/specs/session-execution/spec.md | `(clientId, requestId)` 两级有界幂等、在途防重与设备撤销主动断连 | 两级有界幂等在途合并、同键异参冲突与设备撤销主动断开 | SESS-007、SESS-008 |
| openspec/specs/session-execution/spec.md | 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入 | 多连接免顶号排队执行、动态 Watch 推送与非法附件拦截 | SESS-009、SESS-010 |
| openspec/specs/session-execution/spec.md | 人工交互会话空闲静默卸载、透明唤醒与每会话内存基线 | 默认策略、并发输入防误杀、缩时自动空闲卸载与原代际无感唤醒及内存基线 | SESS-014、SESS-015、DAEM-012 |
| openspec/specs/session-execution/spec.md | 外部原生会话零副作用浏览与发消息自动登记恢复 | 外部原生会话只读浏览零落库、发消息自动登记恢复与不支持能力报错 | SESS-016、SESS-017 |
| openspec/specs/session-execution/spec.md | 会话列表、归档控制与级联硬删除闭环 | 会话归档筛选与彻底硬删除在线订阅通知及全链路清理 | SESS-018 |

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

### SESS-007 两级有界幂等、权威 clientId 隔离与在途并发防重合并

- 用例级别：L3/L5
- 操作步骤：在 `crates/control-plane` 测试中构造挂载 `FakeHarnessPort`（支持手动挂起/放行 `create_session` / `prompt`）与可注入故障的 `ControlStore` 的 `ControlPlaneApp`，经 `ingress::serve_connection` 与 `TrustGate` 建立 `LocalOwner` 与已配对 `RemoteClient` 连接：① 配置 `FakeHarnessPort` 挂起 `SessionCreate`，在同一 `LocalOwner` 连接上并发发送两条携带完全相同 `(request_id, params)` 的 `SessionCreate` 请求（同时覆盖高并发 `join!` 竞争同步占位路径），随后放行 Harness 并比对两条返回结果；② 使用同一 `request_id` 但不同工作区/标题参数再发送一次 `SessionCreate`；③ 由另一次配对的 `RemoteClient`（不同权威 `client_id`）使用相同 `request_id` 发送 `SessionCreate`；④ 发送超过内存有界 LRU 容量（128 条）的 `Ephemeral` 指令（`HostStatus`、`BlobLeaseRelease`），校验最旧键被淘汰且 `ControlStore` 持久幂等表未写入任何 `Ephemeral` 记录；⑤ 注入 `ControlStore` 瞬态 `InternalUnavailable` 错误测试失败后，关闭故障开关再用同一 `request_id` 与参数重试，完成后关闭任务。
- 预期结果：① 并发同键同参 `SessionCreate` 仅向 `FakeHarnessPort` 派发 `1` 次实际执行，两条在途请求合并等待并收到字节语义完全一致的 `CommandOutcome::Ok`；② 同 `clientId` 同 `requestId` 异参请求立即返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`；③ 不同权威 `clientId` 连接复用相同 `requestId` 各自独立执行互不串扰；④ `Ephemeral` 指令仅走容量 128 的内存 LRU 去重而不落持久表；⑤ 瞬态 `InternalUnavailable` 失败不写持久幂等与内存 LRU 缓存，后续同键合法重试正常成功。

### SESS-008 设备撤销与重配对推进代际时连接注册表主动 Goodbye 断连

- 用例级别：L4/L5
- 操作步骤：装配绑定 `TrustGate` 与 `ConnectionRegistry` 的 `ControlPlaneApp`：① 配对设备 `dev-1` 并由 `TrustGate::admit_remote` 建立持有旧认证代际 `gen_1` 的在线 `RemoteClient` 连接（同时挂接一条长期 `Subscribe(WatchTopic::SessionsSummary)` 与一条 `LocalOwner` 对照连接），随后通过 `TrustGate::revoke_device("dev-1")` 撤销该设备；② 为另一已配对设备 `dev-2` 建立基于旧代际的在线连接并再次执行 `TrustGate::approve_pairing` 推进至新代际 `gen_2`；③ 在模拟高频广播导致 `broadcast` 接收通道触发 `RecvError::Lagged` 的极端条件下撤销第 3 个在线设备 `dev-3`，并在断连窗口内尝试通过旧句柄提交指令，最后关闭测试任务。
- 预期结果：① `revoke_device("dev-1")` 后，对应在线连接立即收到 `ServerFrame::Goodbye`（携带撤销原因）并终止活跃订阅与连接任务，而 `LocalOwner` 对照连接不受影响；② 重配对推进代际 `gen_2` 时，`dev-2` 旧代际连接同样立即收到 `Goodbye` 主动踢出；③ 即使发生 `broadcast` `Lagged`，`ConnectionRegistry` 兜底遍历扫描与 `dispatch_command` 的 `TrustGate::is_grant_current` 二道防线仍能彻底踢出并拦截 `dev-3` 旧连接。

### SESS-009 多连接免顶号共享输入队列与动态 Watch 修订增量推送

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 中配置 `SessionResourcePolicy { max_queued_inputs_per_session: 2, .. }`，通过 `LocalOwner` 创建会话并建立另一条持有 `SessionWriteToken` 的已授权 `RemoteClient` 连接及一条订阅 `WatchTopic::SessionsSummary` 与 `WatchTopic::HostStatus` 的观察连接：① 配置 `FakeHarnessPort` 挂起首轮 `SessionPrompt` 执行；② 先由 `LocalOwner` 提交 Prompt A 使会话处于运行中，随后在无显式锁抢占下交替由 `RemoteClient` 与 `LocalOwner` 连续向同一会话提交 Prompt B、Prompt C（填满容量 2 的队列），再提交第 3 个排队请求 Prompt D 验证超限拦截；③ 逐轮放行 `FakeHarnessPort` 完成各轮执行，全程记录执行顺序、各次 `WatchUpdate` 的 `revision` 与 `SessionsSummary` 中的运行态、`queuedInputs` 和 `pendingApprovals` 字段值，结束后关闭连接。
- 预期结果：两个连接无需顶号抢锁即可向同一会话入队；Prompt B、C 进入唯一 `SessionActor` 有界共享输入队列并在 Prompt A 完成后严格按 FIFO 顺序依次唤醒执行，超出队列容量 `2` 的 Prompt D 被明确拒绝返回 `InvalidRequest`；观察连接持续收到 `revision` 严格单调递增的 `WatchUpdate`，准确反映运行中、`queuedInputs` 增减与最终归零状态。

### SESS-010 控制面 BlobLeasePort 租约接入、非法附件拦截与断连自动清理

- 用例级别：L3/L5
- 操作步骤：在 `crates/control-plane` 测试中构建带探针记录的 `FakeBlobLeasePort` 与 `ControlPlaneApp`（同时核查 `auriga-control-plane/Cargo.toml` 不含 `auriga-transcript`）：① 为 `LocalOwner` 暂存合法临时 `blob-valid-1`，由另一客户端 `RemoteClient` 暂存归属于 `RemoteClient` 的 `blob-other-1`，另预设已过期 `blob-expired-1`；② 由 `LocalOwner` 分别提交携带 `blob-other-1`（越权）、`blob-expired-1`（过期）、`"../bad"`（格式非法）与未注册 `blob-missing-1` 的 `SessionPrompt`，记录是否调用 `FakeHarnessPort::prompt`；③ `LocalOwner` 提交携带 `blob-valid-1` 的合法 `SessionPrompt` 验证转正并执行；④ 对同一个 `client_id`（`RemoteClient`）建立两条并发连接，暂存 `blob-orphan-1` 后先断开第 1 条连接确认未误清，再断开第 2 条连接使该 `client_id` 活跃连接数归零（同时测试 `BlobLeaseRelease` 幂等释放与同连接内释放），结束后清理任务。
- 预期结果：① 所有携带非法、不存在、过期或越权 `blobId` 的 `SessionPrompt` 均在送入 `SessionActor` 与 `FakeHarnessPort` 前被立即拒绝返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`；② 合法 `blob-valid-1` 经 `BlobLeasePort::claim_for_session` 转正后正常派发提示词执行；③ 当 `RemoteClient` 首条连接断开而尚有同 `client_id` 连接在线时不误删 `blob-orphan-1`，待该 `client_id` 活跃连接数归零时自动触发 `BlobLeasePort::release_owner_leases` 清理未转正 `blob-orphan-1` 而不影响已转正 `blob-valid-1`。


### SESS-011 唯一根 `SessionActor` 主子定序、可靠身份委派约束与多子交错合并保真

- 用例级别：L4/L5
- 操作步骤：在 `crates/control-plane`（`cargo test -p auriga-control-plane --locked`）与 `crates/host` 单元测试中装配挂载 `FakeHarnessPort` 的 `ControlPlaneApp` 及独立 `IndexedStreamCoalescer` / `ingress::session` 测试：① 通过 `LocalOwner` 创建根会话并订阅 `CursorStream`，由 `FakeHarnessPort` 在同一根会话上连续派发：同一 `subagent_session_id = "sub-1"` 的两次不同委派（`del-1`、`del-2`）、嵌套二级子委派（`parent_session_id = "sub-1"`, `subagent_session_id = "sub-2"`）、并行的 `"sub-1"` 与 `"sub-2"` 流式输出，以及一条仅含 `tool_call` 但无可靠非空子会话 ID 的工具调用结果（并对照验证空/纯空白 `subagent_session_id` 不得伪造子会话）；② 在 `IndexedStreamCoalescer` 与 `ingress::session` 积压合并测试中，在未发出窗口内连续推入交错帧序列 `[Sub1#10(Append, sub="sub-1", del=del-1), Sub2#11(Replace, sub="sub-2"), Sub1#10(Append, sub="sub-1", del=None), Sub2#11(Append, sub="sub-2")]`，再弹出合并后下发给订阅端的 `ServerFrame::StreamDelta`。
- 预期结果：① 整棵主子会话树全部经唯一根 `SessionActor` 与共享 `SessionEventSequencer` 串行定序，全部输出 `event_seq` 严格单调递增；② 两次委派 `del-1` 与 `del-2` 均在父作用域分别生成独立 `delegation:{id}` 与不同 `anchor_seq`，嵌套 `sub-2` 委派归属 `subagent_session_id: Some("sub-1")`，子正文与工具增量携带各自 `sub:{sub_id}:t{turn}:{item_key}` 与 `subagent_session_id: Some(sub_id)`；③ 无可靠子会话 ID 的工具调用仅产生 `TimelineItemKind::ToolCall`（`subagent_session_id: None`），严禁伪造子会话或委派事件；④ 积压合并后弹出下发的 `ServerFrame::StreamDelta` 必须严格合并为 **`2` 帧**（锚点 `#10` 与 `#11` 各 1 帧，杜绝提前排空成 4 帧未合并而误绿）且对应 **`frame.coalesced == true`**，保持 `event_seq` 严格递增、`#11` 粘滞 `Replace` 语义以及各自 `subagentSessionId` 与首帧 `delegation` 元数据无丢失。

### SESS-012 慢连接 mid-turn `StreamLagged` 降级、不清除脏标快照补齐与新水位重续恢复闭环

- 用例级别：L4/L5
- 操作步骤：在 `crates/host` 集成测试中装配真实 `TranscriptStore`（v2，保留 50ms 批落盘时间窗）、`HostSnapshotRecoveryAdapter`、`SqliteControlStore`（v3）与 `ControlPlaneApp`（设定有界小积压字节上限以确定性触发慢流），建立两条 `LocalOwner` 连接订阅同一会话的 `CursorStream`：健康连接 A 持续消费全部下行帧，慢连接 B 建立并收到初始几帧后暂停读取，在**回合尚未结束（mid-turn，未触发 `flush_session_clean` 且 `active_dirty_sessions` 仍保持脏标）**的阶段持续驱动根会话及多个并行子会话产生多轮交错流式增量，直至慢连接 B 积压超限触发 `StreamLagged`（期间并另测一条短断连重续连接 C 命中内存回放环无缝补帧、一次模拟脏崩溃换代触发 `StreamReset` 以及一次 `SessionCancel` 取消终态交付）。当慢连接 B 在 mid-turn 收到 `StreamLagged` 后，先只读检查 `transcript.db` `active_dirty_sessions` 确认当前会话仍为脏标，随后立即调用 `CommandPayload::SessionHistoryPage`（分别查询主会话与相关子会话隔离页，触发内置不清除脏标的队列排空屏障 `flush_pending_keep_dirty` 并返回 `persistedWatermarkSeq`），再核对 `active_dirty_sessions` 仍保持脏标，随后以已确认的 `persistedWatermarkSeq`（对齐 `notice.watermark_event_seq`）作为 `StreamResumeCursor { generation: notice.generation, last_event_seq: persisted_watermark_seq }` 重新发起 `Subscribe(CursorStream)` 并放行该回合剩余增量直至回合自然结束，最后将慢连接 B 通过快照分页补齐的条目与重续后收到的实时事件按 `event_seq` 拼接并清理临时目录。
- 预期结果：① 慢连接 B 在 mid-turn 触及积压硬上限时精确收到 `ServerFrame::StreamLagged { subscription_id, notice }` 与 `ServerFrame::SubscriptionClosed { reason: Lagged }`，全程零阻塞健康连接 A 与 `SessionActor`；② 短断连连接 C 命中内存回放环无缝补发缺口不发 `StreamReset`，换代场景先下发 `StreamReset` 再推送新代际事件，`SessionCancel` 将终态完整投递至订阅端与快照库；③ `SessionHistoryPage` 通过 `flush_pending_keep_dirty` 将 50ms 落盘窗口内在途增量原子刷盘并返回准确 `persistedWatermarkSeq`，且整个补齐过程中 `active_dirty_sessions` 未被提前抹除（直到回合正常结束或停机才清脏）；④ 慢连接 B 携 `persistedWatermarkSeq` 重续订阅后无缝恢复实时接收，最终重拼序列 `[1..=final_seq]` 严格连续、零丢帧、零重复。

### SESS-013 跨重启零进程拉起命中快照首屏、`LocalAdmin`/`RemoteNotifier` 越权拦截与 Release 200ms 基准

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录执行权限边界与跨重启只读基线两项验证：① **控制面权限、降级态与零进程隔离边界**：在 `crates/control-plane` 验证 `auriga-control-plane/Cargo.toml` 零 `auriga-transcript` 依赖；通过 `ingress::serve_connection` 以 `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 连接发起 `SessionHistoryPage`（覆盖传入 `TurnPageDirectionWire::Unknown`、`subagent_session_id: Some("")`/`Some("  ")` 与未登记 `session_id`）及 `SessionSubagentsList`（覆盖 `parent_session_id: Some("")`/`Some("  ")`），确认两类指令映射为 `CommandDurability::Ephemeral` 且 `FakeHarnessPort` 的 `start_calls == 0 && resume_calls == 0`；同时验证 `HostSnapshotRecoveryAdapter::unavailable()` 降级态下调用 `SnapshotReadSource`（`SessionHistoryPage` / `SessionSubagentsList`）返回 `ContractErrorCategory::InternalUnavailable`；② **跨重启零进程首屏与 Release 200ms 基线**：作为独立 `#[ignore = "SESS-013: M2-2 Release 200ms first-screen baseline"]` 用例，先在正常 `HeadlessHost` 会话中通过 `mock_acp_harness` 生成多轮主对话、多次子 Agent 委派（含嵌套二级子委派）与多轮子对话后执行五步停机；清零 `mock_acp_harness` 进程启动计数文件并重启全新 `HeadlessHost`（在 `HeadlessHost::start` 进程初始化完成且握手就绪后，排除宿主启动期耗时），在 `cargo build --release -p auriga-host --locked` 后执行 `cargo test --release -p auriga-host -- --ignored sess_013_ --test-threads=1 --nocapture`（将原始耗时采样存入 `testing/runs/m2-subagent-tree-pi-compat/`），由 `LocalOwner`（`ClientReadToken`）测量冷重启后**首次**（未预热缓存的）`SessionHistoryPage` + `SessionSubagentsList` 协议往返延迟，并查询 `HostStatus` 与启动计数文件，结束后停机清理临时目录。
- 预期结果：① `LocalAdmin` 与 `RemoteNotifier` 发起的 `SessionHistoryPage` / `SessionSubagentsList` 一律返回 `CommandOutcome::Err { category: ContractErrorCategory::Unauthorized, .. }`；未登记 `session_id`、空白子/父 ID 或 `TurnPageDirectionWire::Unknown` 返回 `InvalidRequest`；两类只读指令均走 `CommandDurability::Ephemeral`（零写 `control.db` `command_idempotency`），控制面 `FakeHarnessPort` 保持 `start_calls == 0 && resume_calls == 0`；`HostSnapshotRecoveryAdapter::unavailable()` 降级态返回 `InternalUnavailable`；② 跨重启命中本地有效快照时，`LocalOwner` 精确取回隔离分页的父/子历史条目与嵌套委派侧表（含正确 `has_history`），Release 模式下冷重启首次 `SessionHistoryPage` + `SessionSubagentsList` 协议往返延迟（不含 `HeadlessHost::start` 耗时）`<= 200 ms`，且同步确认 `HostStatus.active_sessions == 0`、`mock_acp_harness` 启动计数 `== 0`。

### SESS-014 默认 `3600s` 空闲阈值、配置 `0` 禁用与运行/审批/排队活跃期不卸载边界

- 用例级别：L3/L4/L5
- 操作步骤：在 `crates/control-plane` 与 `crates/host` 中验证空闲卸载策略边界：① 断言 `SessionResourcePolicy::default().idle_reclaim_seconds == 3600`；② 将 `idle_reclaim_seconds` 设为 `0`（禁用自动卸载）装配 `ControlPlaneApp`（及 `FakeHarnessPort`），创建并完成一轮 `SessionPrompt` 后持续静置超过短观察窗口（如 `300 ms`），核对在线 `SessionActor` 与 `FakeHarnessPort` 句柄存活状态；③ 启用亚秒级 `idle_reclaim_override`（如 `120 ms`），分别构造三种非空闲态持续超过 `250 ms` 观测计时行为：a) `active_run_id.is_some()`（`FakeHarnessPort` 挂起运行中）；b) `pending_approvals` 非空（反向审批尚未裁决）；c) `queued_prompts` 非空（共享队列尚有排队输入）；最后放行使其完全空闲并继续等待超过 `idle_reclaim_override` 窗口（如 `250 ms`），断言 `active_session_count() == 0` 确认定时器确实已激活卸载，随后清理连接与任务。
- 预期结果：① 默认空闲阈值严格为 `3600` 秒；② 配置为 `0` 时绝不触发自动空闲卸载，`SessionActor` 与底层 Harness 句柄保持在线；③ 处于活跃运行、待决审批或有排队输入任一状态时，即使挂钟时间超过测试空闲阈值也绝不误卸载底层进程与 `SessionActor`，仅当三项全部归零并满阈值后才真实卸载至 `active_session_count() == 0`。

### SESS-015 缩时空闲静默卸载、防 TOCTOU 并发 `Prompt` 抢占与原代际 `session/resume` 续轮次唤醒

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/control-plane`（并发竞态 Red Check）与 `crates/host/tests/m2_lifecycle_external_backup.rs`（配置 `HeadlessHostConfig.idle_reclaim_override = Some(Duration::from_millis(150))` 的真实 `HeadlessHost` + `SqliteControlStore` v4 + `TranscriptStore` v2 + `mock_acp_harness`）执行两组验证：① **缩时空闲卸载与原代际续轮次唤醒**：通过 `InProcessProtocolClient`（`LocalOwner`）创建会话并订阅 `CursorStream`，发送首轮 `SessionPrompt`（记录 `turn_index = 0`、初始 `generation = gen_0`、首轮最后序号 `last_event_seq`、模拟 ACP `start_calls` / `resume_calls` 计数及子进程 PID）；首轮完成后静置超过 `150 ms` 直至空闲卸载触发（注意空闲卸载会关闭旧订阅者），只读核查底层模拟 ACP 子进程 PID 退出归零、`transcript.db` `active_dirty_sessions` 已清脏（`SessionDirtyState::Clean`）且 `HostStatus.active_sessions == 0`；随后分别验证“先发第二轮 `SessionPrompt` 再发起新 `Subscribe(Some(StreamResumeCursor { generation: gen_0, last_event_seq }))`”以及另一会话“先发起新 `Subscribe(Some(StreamResumeCursor { generation: gen_0, last_event_seq }))` 再发 `SessionPrompt`”两条唤醒路径，核查收到的 `StreamDelta`、`turn_index`、`generation`、`mock_acp_harness` 启动/恢复计数与是否有 `StreamReset`/`StreamLagged`；② **防 TOCTOU 并发唤醒与活动刷新**：在控制面测试中于空闲定时器即将触发（`TryIdleShutdown` 与通道关闭边界）窗口内高并发交错投递 `SessionPrompt`、`SessionCancel` 或 `ApprovalDecide`，同时校验 `Prompt`/`Cancel`/`ApprovalDecide`/`TurnFinished` 对 `last_activity` 的重置刷新以及 `SessionHub` 仅在遇到 `ActorClosed` 时回退 `get_or_recover_actor` 重试一次（非 `HarnessPort::prompt` 失败误重发），最后停机清理进程树与临时目录。
- 预期结果：① 空闲阈值到期后，宿主经 `actor_instance_id` 比对与邮箱二次复核安全关闭受管 ACP 进程组（OS 进程表 PID 归零）、清理快照脏标并卸载内存 `SessionActor`；② 再次发送 `SessionPrompt` 时宿主透明调用 `session/resume`（`resume_calls` 递增而未重新调用 `session/new`）唤醒原会话，两条唤醒路径经新 `Subscribe(resume_cursor)` 均保持同一 `gen_0` 代际（绝不产生虚假 `StreamReset`/`StreamLagged`）且新条目精确从 `turn_index = 1` 续接，零主键碰撞；③ 临界窗口并发提交的 `SessionPrompt` 均被正确受理执行，绝不因定时竞态被误杀或丢帧报错。

### SESS-016 外部原生会话 `external_sessions_list` / `external_session_preview` 零落库只读浏览与进程回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配真实 `HeadlessHost`（`SqliteControlStore` v4 + `TranscriptStore` v2 + `HostHarnessAdapter` + 预置外部原生会话列表与超 `260` 条历史 `session/update` 通知的 `mock_acp_harness`），并建立 `LocalOwner`（`ClientReadToken`）、`LocalAdmin` 与模拟 `RemoteNotifier` 连接：① 先使用 `LocalAdmin` 与 `RemoteNotifier` 调用 `external_sessions_list` 与 `external_session_preview`；② 使用 `LocalOwner` 调用 `external_sessions_list`（分别测试首页、带 `cursor` 分页翻页、以及既有已登记会话混排时 `registeredSessionId` 准确回填）与 `external_session_preview`（触发短生命周期 `session/load` 并接收超 `256` 条历史更新验证并发排空不死锁）；③ 调用完成后立即只读查询 `control.db`（`workspaces`、`sessions`、`command_idempotency` 行数）与 `transcript.db`（`transcript_events`、`session_subagents`、`blobs` 行数）及 OS 进程表，确认较调用前无任何新增写入；④ 将目标 Harness 指向返回 JSON-RPC `-32601` 的模拟桩，再次调用 `external_sessions_list` 与 `external_session_preview` 并核查进程回收，结束后停机清理临时目录。
- 预期结果：① `LocalAdmin` 与 `RemoteNotifier` 调用一律返回 `CommandOutcome::Err { category: Unauthorized, .. }`；② `LocalOwner` 精确取回分页外部会话列表（含正确 `registeredSessionId` 与 `nextCursor`）和结构化只读预览条目（含正确 `kind`/`text`/`subagentSessionId`，且超 256 条通知不阻塞超时）；③ 浏览与预览全过程严格 `Ephemeral`，`control.db` 与 `transcript.db` 均保持零新增写入，且每次短连接调用返回后（无论成功还是出错）临时模拟 ACP 子进程及孙进程全部彻底退出归零；④ 对端不支持 `-32601` 时均精确返回 `ContractErrorCategory::CapabilityUnsupported` 且临时进程同样回收归零。

### SESS-017 `external_session_prompt` 自动登记、复用同一逻辑 ID、`text: None` 仅恢复与空文本/越权拦截

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配真实 `HeadlessHost`（含 `SqliteControlStore` v4、`TranscriptStore` v2、`HostBlobLeaseAdapter` 与 `mock_acp_harness`）并接入 `LocalOwner`、`LocalAdmin` 与 `RemoteNotifier`：① 先以 `LocalAdmin`/`RemoteNotifier` 调用 `external_session_prompt` 验证权限边界；② 由 `LocalOwner` 传入 `text: Some("")`、`text: Some("   ")`（纯空白）以及 `text: None` 但非空 `attachment_blob_ids` 调用 `external_session_prompt`；③ 对未登记的外部原生会话 A（`(ws_a, "mock", "native-ext-1")`）发送 `external_session_prompt { text: None, attachment_blob_ids: [], .. }`（仅登记绑定与恢复确认）；④ 对未登记的外部原生会话 B（`(ws_b, "mock", "native-ext-2")`）先传越权/过期 `blob_id` 测失败不留孤儿记录，再发送携带已暂存合法 `attachment_blob_ids: [blob_ext_1]` 与非空 `text: Some("continue here")` 的 `external_session_prompt`；⑤ 随后以同一工作区 B 的不同原始路径格式（但经物理路径规范化后与 `ws_b` 一致）与 `"native-ext-2"` 再次调用 `external_session_prompt` 发送第二条非空提示词，并测试同 `(clientId, requestId)` 跨重启幂等重放，结束后停机清理进程树与临时目录。
- 预期结果：① `LocalAdmin`/`RemoteNotifier` 返回 `Unauthorized`；`text: Some("")`、`Some("   ")` 及 `text: None` 携带非空 `attachment_blob_ids` 均返回 `InvalidRequest`，零写入 `control.db` 且零拉起子进程；② `text: None` 自动在 `control.db` 登记工作区与会话并触发 `session/resume` 确认（`newly_registered == true`、`run_id == None`）；③ 首次对未登记会话 B 提交非法/越权 `Blob` 必须报错且回滚不留孤儿会话记录（`newly_registered` 不被污染）；携带合法 `blob_ext_1` 与非空 `text` 自动登记会话（`newly_registered == true`）、原子转正 `blob_ext_1` 并派发首轮运行（`run_id == Some(...)`）；④ 不同路径写法重复向 `(ws_b, "mock", "native-ext-2")` 发消息严格命中同一规范化工作区与会话，返回 `newly_registered == false` 并复用同一逻辑 `session_id`（触发部分唯一索引防重复建表），同键跨重启重放不重复派发执行。

### SESS-018 `session_list` / `session_archive` 零进程筛选与 `session_delete_hard` 在线通知、FIFO 排空清理闭环

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配真实 `HeadlessHost`（含 `SqliteControlStore` v4、`TranscriptStore` v2、`HostSnapshotWriteAdapter`、`HostBlobLeaseAdapter` 与 `mock_acp_harness`）：① 验证 `LocalAdmin`/`RemoteNotifier` 调用 `session_list`、`session_archive`、`session_delete_hard` 越权拦截；② 通过 `LocalOwner` 创建会话 A（产生足够体积多轮主/子时间线促使 `transcript.db` 页面增长、`session_subagents` 记录、已转正磁盘 `Blob` 与 `approval_audit` 最小审计，经 `wal_checkpoint(TRUNCATE)` 记录 `page_count_before`，并在硬删除前保留活跃进程、一条待决权限审批、排队输入以及紧随一批新写入流式帧触发竞态）与对照会话 B，先切换 `session_archive(A, true)` / `false` 验证 `session_list(includeArchived: false/true)` 筛选与零新进程拉起；③ 在同一 `LocalOwner` 连接上同时订阅会话 A 与会话 B 的 `CursorStream`，对会话 A 执行 `session_delete_hard`（分别测试 `mock_acp_harness` 支持 `session/delete` 与返回 `-32601` 两种模式），随后再次对已删除会话 A 发送非幂等 `session_delete_hard`（以及使用原 `requestId` 发送幂等重放），完成后核查两路订阅帧、`control.db`、`transcript.db`、`blobs/` 磁盘文件、`PRAGMA freelist_count` / `PRAGMA page_count` 与 OS 进程表，停机清理临时目录。
- 预期结果：① 越权端返回 `Unauthorized`；`session_archive` 零拉起进程，`session_list(false)` 隐藏已归档会话、`session_list(true)` 含 `archived == true` 返回全集；② 执行 `session_delete_hard(A)` 时，会话 A 的在线订阅立即收到 `ServerFrame::SubscriptionClosed { reason: SubscriptionCloseReason::SessionDeleted }` 而同一连接及对照会话 B 的订阅保持正常不断连；③ A 的在线 `SessionActor` 停用、待决审批自动 fail-close、受管 ACP 进程组 PID 退出归零；④ `HostSnapshotWriteAdapter` FIFO 队列先排空在途写帧后再原子删除 A 的 `transcript_events`、`transcript_sessions`、`session_subagents`、`active_dirty_sessions` 与磁盘 `blobs/` 并执行增量空间回收（零幽灵回写，`PRAGMA freelist_count == 0` 且 `PRAGMA page_count < page_count_before`，会话 B 全部数据完好）；⑤ `control.db` 删除 A 的 `sessions` 记录但完整保留 `approval_audit` 最小审计；⑥ 支持原生删除时返回 `nativeDeleteAttempted: true, nativeDeleteSucceeded: true`，原生返回 `-32601` 时返回 `nativeDeleteAttempted: true, nativeDeleteSucceeded: false` 而不阻断本地硬删除；重复非幂等硬删除返回 `InvalidRequest`（同键幂等重放返回原结果）。

### DAEM-012 Release 模式下多活跃主会话每会话额外宿主内存 ≤ 5 MB 与缩时空闲卸载基线实测

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DAEM-012: M2-3 Release per-session memory & idle reclaim baseline"]` Release 串行基准测试，按 `PV7` 执行 `cargo build --release -p auriga-host --locked`，随后在隔离临时 `--data-dir`、`--log-dir` 与工作区运行 `cargo test --release -p auriga-host --test m2_lifecycle_external_backup -- --ignored m2_3_baseline_ --test-threads=1 --nocapture`（将原始 RSS 采样与卸载耗时记录存入本地 `testing/runs/m2-lifecycle-external-backup/`）：① **阶段 A（每会话宿主内存增量基线）**：启动禁用自动卸载（`idle_reclaim_seconds = 0`）的隔离 `HeadlessHost`，先空载稳定 `2s` 通过 `auriga_platform::sample_process_metrics` 采集宿主基线 `rss_bytes`；随后顺序创建并运行至少 `5` 个独立活跃主会话（每会话订阅 `CursorStream` 并执行一轮真实 `mock_acp_harness` 对话保持 `SessionActor` 与受管进程活跃），稳定后连续采集宿主控制面进程 `rss_bytes` 中位数并计算单活跃会话平均内存增量，然后优雅停机释放实例；② **阶段 B（多会话缩时空闲卸载与无感唤醒）**：另行装配配置 `idle_reclaim_override = Some(Duration::from_millis(250))` 的隔离 `HeadlessHost`，创建并运行 `5` 个活跃主会话后静置等待全部会话完成空闲卸载，核查全部底层受管进程 PID 归零与 `HostStatus.active_sessions == 0`，随后逐一发送新提示词通过 `session/resume` 无感唤醒并经新 `Subscribe(resume_cursor)` 校验原代际与连续轮次 `turn_index = 1`，最后停机清理全部进程树与临时目录。
- 预期结果：① 阶段 A Release 模式下实测“每活跃主会话额外宿主内存增量均值”严格满足 `≤ 5 MB`（`<= 5 * 1024 * 1024` 字节）；② 阶段 B 缩时空闲卸载后全部受管进程退出归零，后续重发消息透明通过 `session/resume` 原代际续轮次无感恢复；③ 全部原始采样数据归档至 `testing/runs/m2-lifecycle-external-backup/` 且测试结束无进程或临时目录残留。