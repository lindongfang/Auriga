# Tests

## 共用执行条件与真实边界

- **隔离临时数据目录、日志目录与独立通道端点**：所有平台通道、控制面集成与无头守护进程测试均必须在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、独立临时工作区及基于该隔离目录派生的独立 `LocalOwnerEndpoint`）中执行，严禁读写用户真实本地应用数据目录、生产配置、真实 `control.db` / `transcript.db` 或原生 `~/.codex` 会话历史。
- **受管进程树与测试进程清理**：每条用例结束、超时或断言失败中止时，均须按序关闭测试客户端连接与 `stdin` 写端、触发停机或整树强杀回收全部受管 Harness 主进程及子孙进程、等待 `HeadlessHost` / `auri` 子进程与 SQLite 专用写线程彻底退出释放 `host.lock`（通过进程句柄等待与 PID 存活核验确认归零），并删除所有临时目录与短路径 Unix Domain Socket 残留。
- **确定性模拟 ACP 子进程桩与真实 Codex L6 边界**：三平台（Windows / macOS / Linux）自动化闭环通过仓库内确定性跨进程模拟 ACP stdio JSON-RPC 2.0 二进制桩验证真实 OS 进程、管道、进程组与存储交互；真实 Codex ACP 端到端链路独立保留为 `DAEM-007`（L6，`#[ignore]`），测试函数体缺少前置条件时必须显式 `panic!`（严禁静默 `return` 报 `ok` 假阳性），验收执行前先核查环境变量 `AURIGA_CODEX_ACP_CMD` 与本地认证凭据，缺失时**不触发执行**并如实记为 `not-run`，绝不以模拟替身冒充通过或降级转为 `LX`。
- **Release 串行基准与本地运行日志边界**：`DAEM-006` 性能与资源质量基线为独立 `#[ignore]` Release 串行基准测试，仅在 `cargo build --release -p auriga-host --locked` 后以 `--release -- --ignored daem_006_ --test-threads=1 --nocapture`（对应 `PV7`）执行，不混入 Debug 并行测试集；详细测试输出、性能采样原始数据（启动、p95 延迟、RSS、CPU、停机耗时）保存于被 `.gitignore` 忽略的 `testing/runs/m1-headless-session-loop/` 目录（本文档仅以行内反引号路径提及，严禁写入 Markdown 超链接或用例执行结果）；新增依赖同步受 `cargo test -p auriga-host --test workspace_dependency_rules` 与 `cargo deny check` 约束。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 统一帧联合往返序列化与判别字段对齐 | PROT-001 |
| specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 长度头超过 256 KiB 硬上限或为零时拒绝分配内存 | PROT-002 |
| specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 单订阅拒绝帧携带分类错误与消息往返对齐 | PROT-008 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 深层数据目录下仍生成合法短路径本机通道 | PLAT-010 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 拒绝受管子进程接入本机 Owner 通道 | PLAT-011 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 本机通道带超时读取与停机唤醒退出 | PLAT-014 |
| specs/session-execution/spec.md | 控制面四层单向分层与能力令牌鉴权 | 四层单向依赖守护与越权指令拦截 | SESS-001、SESS-002 |
| specs/session-execution/spec.md | 协议入口连接生命周期、握手超时与资源限流 | 首帧握手超时、协议不兼容与在途并发限流 | SESS-003、SESS-004 |
| specs/session-execution/spec.md | 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传 | 单会话流式执行、回放环无缝续传、取消与慢连接隔离 | SESS-005、SESS-006 |
| specs/host-daemon/spec.md | 无头守护启动、选主锁与确定性五步停机 | 守护启停选主互斥与停机后受管进程组归零 | DAEM-001 |
| specs/host-daemon/spec.md | `auri` 管理与应急命令行及环境诊断 | 通过 `auri` 启停查询无头宿主并输出脱敏诊断 | DAEM-002 |
| specs/host-daemon/spec.md | 结构化轮转脱敏日志与全链路敏感信息零泄漏 | 轮转日志与诊断输出的敏感样本零泄漏断言 | DAEM-003 |
| specs/host-daemon/spec.md | 进程内单会话闭环、强杀脏恢复与 Milestone 1 基线达成 | 进程内单会话闭环、强杀脏恢复与真实基线实测 | DAEM-004、DAEM-005、DAEM-006 |
| specs/host-daemon/spec.md | 进程内单会话闭环、强杀脏恢复与 Milestone 1 基线达成 | 真实 Codex ACP 可配置适配器 L6 验证 | DAEM-007 |

## Cases

### PROT-001 统一帧联合往返序列化与判别字段对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 单元测试中构造全部 `ClientFrame` 变体（`Hello`（含与不含 `DeviceAssertion`）、`Command`、`Subscribe`（含 `Watch` 与 `CursorStream` 两种 `SubscriptionTarget`）、`Unsubscribe`）及全部 `ServerFrame` 变体（`Welcome`、`CommandResult`、`WatchUpdate`（含全部 `WatchState` 变体）、`StreamDelta`、`StreamReset`、`StreamLagged`、`SubscriptionClosed`、`Goodbye`），执行 `serde_json::to_value`、`to_string` 与 `from_str` 往返测试，并校验顶层 `type` 与属性键格式。
- 预期结果：全部上下行帧序列化结果均携带 `snake_case` 的 `type` 判别字段（如 `"hello"`、`"command"`、`"command_result"`、`"watch_update"`、`"stream_delta"`、`"stream_reset"`、`"stream_lagged"`、`"subscription_closed"`、`"goodbye"`）与 `camelCase` 属性键，反序列化无损还原并与原值完全相等。

### PROT-002 长度头超过 256 KiB 硬上限或为零时拒绝分配内存

- 用例级别：L2/L3/L5
- 操作步骤：在 `crates/contract` `codec` 单元测试中执行：① 对最小有效帧及序列化后恰好等于 `MAX_CONTROL_FRAME_BYTES`（`262144` 字节）的边界帧调用 `write_frame` 与 `read_frame` 验证正常收发；② 向 `read_frame` 喂入仅含 4 字节大端头 `0x0000_0000`（长度 `0`）、`0x0004_0001`（`262145` 字节）及 `0xFFFF_FFFF` 且后面无任何后续载荷字节的切片输入；③ 构造序列化后超过 `262144` 字节的帧调用 `encode_frame_bytes` / `write_frame`。
- 预期结果：合法帧（含 `262144` 字节上限帧）编码解码全绿；对于长度头为 `0`、`262145` 及 `0xFFFF_FFFF` 的短输入流，`read_frame` 在分配载荷缓冲或读取载荷字节之前即刻返回 `FrameCodecError::EmptyFrame` 或 `FrameCodecError::FrameTooLarge`（不会因缺载荷报 `UnexpectedEof`，也不触发大内存分配）；发送侧超限同样返回 `FrameCodecError::FrameTooLarge`。

### PROT-008 单订阅拒绝帧携带分类错误与消息往返对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 中构造包含 `subscription_id`、`category`（分别覆盖 `ContractErrorCategory::Unauthorized` 与 `ContractErrorCategory::InvalidRequest`）及脱敏 `message` 的 `ServerFrame::SubscriptionRejected` 变体执行 JSON 与 `codec` 长度前缀帧往返测试；检查 `crates/protocol/tests/fixtures/v1/wire_samples.json` 中新增的 `"subscription_rejected"` 样本解析回归；随后在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-protocol --locked` 与 `npm run check:web`，核对 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源的一致性。
- 预期结果：`ServerFrame::SubscriptionRejected` 序列化结果精确携带 `type: "subscription_rejected"` 与 `camelCase` 属性键（`subscriptionId`、`category`、`message`），反序列化与 `wire_samples.json` 回归完全还原无损；`ts_bindings` 漂移检测与 `npm run check:web` 全绿退出码为 `0`，证实 TypeScript 联合类型 `ServerFrame` 已同步包含 `subscription_rejected` 分支。

### PLAT-010 深层数据目录下仍生成合法短路径本机通道

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下构造字符长度超过 `120` 字节的深层 `data_dir` 并构建 `LocalOwnerEndpoint`，调用 `LocalOwnerListener::bind(endpoint, registry)`；在 Unix 上读取实际绑定的套接字路径字节长度以及其父目录与套接字文件的 POSIX 权限位，在 Windows 上核验具名管道绑定与安全描述符仅授权当前用户 SID；随后由同用户非受管客户端进程调用 `LocalOwnerStream::connect` 建立连接并完成请求/响应双向字节收发，测试结束后关闭流与监听器并清理套接字短目录与深层临时目录。
- 预期结果：在 `data_dir` 超过 `120` 字节条件下本机 Owner 通道仍成功绑定并完成双向字节收发；Unix 实际绑定套接字路径字节数严格 `< 104` 字节、目录权限为 `0700`、套接字文件权限为 `0600`；Windows 具名管道建连与读写正常。

### PLAT-011 拒绝受管子进程接入本机 Owner 通道

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：绑定 `LocalOwnerListener` 并关联 `ManagedProcessRegistry`，依次验证：① 通过 `ManagedProcessSpec` 拉起受管子进程及受管孙进程，令二者主动调用 `LocalOwnerStream::connect` 连接同一端点，记录服务端 `accept()` 结果与客户端连接结果；② 对对端操作系统用户核验函数注入与当前进程不同的用户 `uid`/SID 测试其拦截逻辑；③ 由非受管的同用户普通客户端连接同一端点并收发数据，结束后回收全部受管进程组、关闭监听器并清理临时资源。
- 预期结果：受管子进程及其孙进程的连接均被受理端识别属于受管进程树而立即拒绝（返回 `PlatformError::PeerRejected`，客户端侧建连或首读被关闭）；非同用户对端身份同样被拒绝；非受管的同用户客户端连接正常获准并完成双向收发。

### PLAT-014 本机通道带超时读取、停机唤醒、分离启动与资源采样

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 与 `crates/host` IPC 桥接集成测试中执行四项验证：① **带超时探测读取与写通道无阻塞**：绑定 `LocalOwnerListener`，非受管客户端建连后静默不发送字节，服务端以 `Duration::from_millis(50)` 调用 `LocalOwnerStream::read_with_timeout` 记录返回时间与值并立即向同一流写出下行测试帧；随后客户端发包并断开验证 `Ok(Some(n))` 与 `Ok(Some(0))`（EOF）；同时在 `auriga-host` IPC 帧桥接侧验证经 `LocalOwnerStream` 发送 `262145`（`MAX_CONTROL_FRAME_BYTES + 1`）长度头字节流时在载荷内存分配前即拦截拒绝；② **可中断停机唤醒退出**：后台线程阻塞于 `LocalOwnerListener::accept_interruptible(&stop)` 后由控制线程调用 `wake_for_shutdown(&endpoint, &stop)` 并测量监听线程退出耗时；③ **纯分离后台守护启动（`spawn_detached_daemon`）**：由测试通过 `Command::output()` 启动中间父进程，中间父进程内部调用 `spawn_detached_daemon`（`Stdio::null()`、不进入 `ManagedProcessRegistry` 且不绑定 `KILL_ON_JOB_CLOSE`）拉起长驻测试子进程将 PID 写入临时文件后立刻退出，观测中间父进程 `Command::output()` 是否无挂起立即返回且后台子进程在父进程退出后仍存活（随后清理后台子进程）；④ **跨平台进程资源采样（`sample_process_metrics`）**：对当前运行进程调用 `sample_process_metrics(pid)`，执行确定性 CPU 计算后再采样一次并比对字段。
- 预期结果：① 静默连接下 `read_with_timeout` 在 `40 ms ~ 500 ms` 超时窗口内返回 `Ok(None)` 且不阻塞同连接下行写出；有数据返回 `Ok(Some(n))`、对端断开返回 `Ok(Some(0))`；IPC 桥接对 `262145` 长度头在分配前拒绝关闭；② `wake_for_shutdown` 触发后监听线程在 `< 500 ms` 内返回 `Ok(None)` 且无额外挂起连接或 `O_NONBLOCK` 继承损坏；③ `Command::output()` 立即返回（绝不被后台子进程继承流句柄卡死），中间父进程退出后后台子进程保持存活且 `ManagedProcessRegistry::is_pid_managed` 返回 `false`；④ 两次 `sample_process_metrics` 均返回 `Ok`，`rss_bytes > 0` 且 `cpu_time` 单调非降。

### SESS-001 控制面四层单向分层与全工作区依赖门禁

- 用例级别：L1/L3
- 操作步骤：在仓库根目录依次执行 `cargo test -p auriga-control-plane control_plane_internal_directories_enforce_one_way_layering --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`，检查 `crates/control-plane/src/` 下 `ingress`、`app`、`domain`、`ports` 四层源码的静态导入扫描结果以及工作区成员传递依赖图（含 `auriga-control-plane`、`auriga-host`、`auriga-platform`、`auriga-protocol` 与 `auriga-remote-gateway`）。
- 预期结果：两项静态依赖门禁全部通过（退出码 `0`）；确认 `auriga-control-plane` 内部严格保持 `ingress → app → domain → ports` 单向依赖（`app` 不得引用 `ingress`，`domain` 不得引用 `app`/`ingress`，`ports` 零内部向上依赖）；`auriga-control-plane` 工作区传递闭包仅含 `auriga-protocol`（零 `rusqlite`、`auriga-transcript-store`、`auriga-harness-protocol` 依赖），`auriga-platform` 与 `auriga-protocol` 保持零 `tokio` / `tracing` 传递依赖，且 `auriga-remote-gateway` 传递闭包仍严格只含 `auriga-protocol`。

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
- 操作步骤：使用 `auriga-protocol::codec` 与 `ingress::serve_connection` 在单条已握手的 `LocalOwner` 连接上执行三项限流断言：① **单帧上限**：尝试经由编解码入口投递长度为 `MAX_CONTROL_FRAME_BYTES + 1`（`262145` 字节）的帧；② **并发订阅上限**：在单连接连续发起 `MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN`（`16`）个合法 `Subscribe` 均成功建立后，再发起第 `17` 个 `Subscribe`，核验其拒绝帧及前 `16` 个既有订阅正常推送，随后退订 1 个订阅再重发第 `17` 个订阅；③ **在途命令上限**：配置 `FakeHarnessPort` 挂起命令响应直至手动放行，连续发送 `MAX_IN_FLIGHT_COMMANDS_PER_CONN`（`16`）条 `SessionPrompt` 使 16 条命令同时处于在途态后，立即发送第 `17` 条 `Command`，核对拒绝结果后再放行前 16 条在途命令并补发新命令，最后清理连接与任务。
- 预期结果：① 超出 `262144` 字节的帧在读取长度头阶段即返回 `FrameCodecError::FrameTooLarge` 并中断通道，未分配载荷缓冲；② 第 `17` 个并发订阅立即精确收到 `ServerFrame::SubscriptionRejected { subscription_id, category: ContractErrorCategory::InvalidRequest, .. }`，且前 `16` 个既有订阅连接不断开并继续正常接收更新；退订释放槽位后新订阅恢复成功；③ 在途命令满 `16` 条时第 `17` 条命令立即精确收到 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`（不无界入队阻塞），待在途命令完成释放槽位后新命令正常受理执行。

### SESS-005 单根会话 `SessionActor` 串行定序、阻塞写不卡死与非下溢回放环续传

- 用例级别：L4/L5
- 操作步骤：装配带可控阻塞 `FakeHarnessPort`、带阻塞门闩（模拟持久化写阻塞态）的受控测试 `SnapshotWriteSink`（并在宿主集成对照中使用 `TranscriptStore::set_block_writer_for_test` 真实阻塞后台写线程）及 `InMemoryControlStore` 的 `ControlPlaneApp`，通过 `LocalOwner` 连接执行：① 创建会话并订阅 `CursorStream`（`resume_cursor: None`），开启 `SnapshotWriteSink` 阻塞门闩（使落盘侧处于阻塞态）后并发提交 2 个 `SessionPrompt`，由 `FakeHarnessPort` 连续发出 20 条混合 `Append`/`Replace` 增量事件，测量 `SessionActor` 派发与客户端收到全部 `StreamDelta` 耗时，随后释放阻塞门闩；② 记录收到第 `10` 条 `StreamDelta` 时的 `(generation, event_seq)` 后客户端主动断开，等待剩余第 `11..=20` 条事件发出后，携带 `StreamResumeCursor { generation, last_event_seq: seq_10 }` 重新发起 `Subscribe(CursorStream)`；③ 向同会话注入超过内存回放环容量上限（`> 512` 帧）的突发事件流后，以过旧的 `seq_10` 游标重续订阅（同时验证干净重启空环状态下持旧序号 `seq < current_seq` 同代际重续或跨代际重续不发生 `u64` 下溢）；④ 以错误的旧代际 `TimelineGeneration` 重续订阅。测试结束后关闭会话与任务。
- 预期结果：① 即使在真实写入阻塞门闩锁住期间，`SessionActor` 仍顺序完成控制指令与 `spawn_blocking` `bind_native_session_id`，并在亚秒级内无阻塞向订阅端发出全部 `StreamDelta`，所有事件 `stamp.event_seq` 严格单调递增、无乱序无重复；② 带第 `10` 条水位重续时，客户端从内存回放环精确补齐第 `11..=20` 条全部缺口事件（零丢失、零重复、不发 `StreamReset`）；③ 游标落后超出回放环下界（`resume_cursor.last_event_seq < resumable_floor`，无任何下溢 panic）时立即下发 `ServerFrame::StreamLagged { subscription_id, notice: StreamLaggedNotice { generation, watermark_event_seq } }` 并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`；④ 代际不匹配时先行下发 `ServerFrame::StreamReset { generation }` 再推送当前代际缓冲事件。

### SESS-006 在途运行取消、慢连接背压隔离与停机 `Goodbye` 通知

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 上创建会话并同时挂接两条 `LocalOwner` 订阅连接：健康订阅端 A 持续读取全部帧；慢连接订阅端 B 建立后停止从接收通道读取帧直至触及积压硬上限。通过 `FakeHarnessPort` 持续产生带不同 `anchor_seq` 的高吞吐增量事件直至慢连接 B 触顶降级；随后通过健康连接 A 发送 `CommandPayload::SessionCancel` 中断仍在进行的模拟运行，检查健康端 A 收到的终态帧与 `SnapshotWriteSink` 的最终 `flush_session_clean` 调用；最后向 `ControlPlaneApp` 触发宿主停机广播并检查全部剩余活跃连接收到的帧，结束后清理任务。
- 预期结果：慢连接 B 触及积压硬上限时精确收到 `ServerFrame::StreamLagged` 并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`，而健康订阅端 A 全程零丢帧（同类锚点按 `Append`/`Replace` 合法合并且 `event_seq` 严格递增）、接收延迟不受慢连接 B 拖累；`SessionCancel` 成功受理并调用底层 `HarnessSessionHandle::cancel()`，当前回合在超时前中断并将 `is_complete: true` 终态事件交付至健康订阅端 A 且顺序触发 `SnapshotWriteSink::flush_session_clean`；宿主停机广播触发后，所有活跃连接通过 `ConnectionRegistry` 收到 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 并有序关闭。

### DAEM-001 无头守护选主互斥与确定性五步停机后受管进程组归零

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 下开展两组互斥与停机验收：① **选主互斥**：以 `--foreground`（及默认后台模式）启动首宿主 A 守护进程并确认 `host.lock`（含元数据）与本机通道就绪，在 A 存活期间对同一 `--data-dir` 启动第二个宿主进程 B（同时由独立线程尝试直接打开同一 `control.db` 写入）；② **五步确定性停机与进程树归零**：在宿主 A 上通过 `InProcessProtocolClient`（或本机管理端连接保持一条活跃订阅以观察 `Goodbye`）拉起模拟 ACP 子进程验证两轮停机——轮次 1 使用可优雅响应 `stdin` EOF 退出的 `v2_full` 模拟 ACP 子进程，轮次 2 使用派生至少 1 个常驻孙进程且忽略 `stdin` EOF 挂起的 `hang_with_grandchild` 模拟 ACP 子进程（子进程将主进程 PID 与孙进程 PID 写入隔离临时文件）；分别向宿主发送停机命令（轮次 1 测 `auri stop`，轮次 2 测 `HostShutdown` 或中断信号），停机完成后核查进程表（宿主进程、受管 ACP 主进程及全部孙进程 PID）、`active_dirty_sessions` 表、`host.lock` 释放状态以及新宿主 C 对同一 `--data-dir` 的重启抢锁结果，最后清理临时目录。
- 预期结果：第二个守护进程 B 与外部并发写 `control.db` 连接均立即因独占锁争用失败退出（非零退出码，宿主 A 元数据与库内容零损坏）；宿主收到停机请求后严格按五步完成退出：① 停止受理新连接；② 活跃连接收到 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 后关闭；③ 全部 `SessionActor` 收敛且轮次 1 优雅退出、轮次 2 在强杀后主进程与孙进程 PID 在操作系统进程表中彻底退出归零（无孤儿进程）；④ `SnapshotWriteSink` FIFO 队列排空、`transcript.db` `active_dirty_sessions` 脏表清空、双轨 SQLite 写线程完整退出释放 `control.db` 锁；⑤ `host.lock` 释放且新宿主 C 可立即抢锁正常启动。

### DAEM-002 `auri` 管理命令闭环、`LocalAdmin` 通道权限边界与非管理入口拒斥

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中执行完整 `auri` CLI 集成测试：① **离线状态核查**：在未启动守护时执行 `auri status --data-dir <dir>` 与 `auri doctor --data-dir <dir> --log-dir <dir> --harness <existing_bin> --harness auri-missing-bin --json`；② **后台启停与在线诊断**：执行 `auri daemon start --data-dir <dir> --log-dir <dir>`（内部通过 `spawn_detached_daemon` 后台分离启动并探测就绪返回 `0`），随后依次执行 `auri status --data-dir <dir> --json`、`auri daemon status --data-dir <dir> --json`、`auri doctor --data-dir <dir> --log-dir <dir> --harness <existing_bin> --harness auri-missing-bin --json` 与 `auri stop --data-dir <dir>`；③ **本机通道权限边界与 CLI 负向校验**：重启测试宿主后，用测试客户端连接本机 Owner 通道（分别以 `ClientKind::LocalAdminCli` 及故意自报伪装 `ClientKind::LocalWorkbench` 握手），核验 `Welcome.grantedScope` 并向其发送 `SessionCreate`、`SessionPrompt`、`Subscribe(WatchTopic::SessionsSummary)` 与 `Subscribe(CursorStream)`；同时执行 `auri --help` 并依次调用 `auri session`、`auri prompt`、`auri approve` 等伪造会话交互子命令（以及检查 `device`/`remote`/`backup` 占位提示），最后清理进程与临时目录。
- 预期结果：① 离线 `auri status` 返回非零退出码并清晰提示守护未运行；离线/在线 `auri doctor --json` 均返回合法 JSON（退出码 `0`）且严格符合冻结 Schema（包含 `os`、`arch`、`dataDirOk`、`dataDir`、`logDir`、`lockActive`、`localEndpoint`、`pathEntriesCount`、`keyringAvailable` 与 `harnessProbes` 存在/缺失状态，不含任何环境变量值或密钥正文）；② `auri daemon start` 在就绪后退出码为 `0` 且父测试调用不阻塞，在线 `status` 返回有效 `HostStatusSnapshot` JSON，`auri stop` 优雅停止宿主、退出码为 `0` 且 `host.lock` 已释放；③ 本机 Owner 通道即使自报 `ClientKind::LocalWorkbench` 仍严格仅获授 `AccessScope::LocalAdmin`（或在交叉校验下被拒），且发起的任意 `SessionCreate`/`SessionPrompt` 均返回 `CommandOutcome::Err { category: Unauthorized, .. }`，发起的 `Subscribe(SessionsSummary)`/`Subscribe(CursorStream)` 均返回 `ServerFrame::SubscriptionRejected { subscription_id, category: Unauthorized, .. }`；`auri --help` 严禁列出会话/提示词/审批命令，伪造会话子命令一律以退出码 `2` 被拒绝。

### DAEM-003 结构化日志按大小轮转与预设敏感样本全链路零泄漏

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 下配置小单文件轮转阈值（如 `1024 B`，最大保留份数如 `5` 份，禁用 ANSI 输出）启动无头宿主，注入以下三类预设高辨识度敏感样本：① 环境变量样本 `AURIGA_TEST_SECRET_KEY=AURIGA_SECRET_ENV_VAL_998877` 与本机通道线索变量 `AURIGA_LOCAL_IPC_TOKEN=AURIGA_IPC_SECRET_001122`；② 会话提示词秘文样本 `"AURIGA_PROMPT_SECRET_DO_NOT_LEAK_445566"`；③ 模拟 Harness 错误/工具参数秘文样本 `"AURIGA_TOOL_SECRET_112233"`。依次执行会话创建、提示词流式输出、诱导 Harness 返回含敏感文本的错误（使控制面返回公开错误）、触发一次 `Unauthorized` 错误、校验 `Redacted<T>` 的 `Debug`/`Display` 实现并运行 `auri doctor --json`；收集 `log_dir` 下所有 `auriga.log` 与 `auriga.log.*` 轮转文件、宿主 `stderr` 全部捕获输出、`auri doctor` 输出及公开 `CommandOutcome::Err` 消息进行全量检索，结束后停机并清理临时文件。
- 预期结果：`log_dir` 下成功生成当前日志 `auriga.log` 与至少 1 个轮转归档文件（`auriga.log.1`..），单文件大小与保留文件数量受轮转策略约束，且 `stderr` 同步包含无 ANSI 转义符的脱敏结构化日志；在全部日志文件、轮转归档、`stderr` 输出、`auri doctor` 诊断 JSON 及公开错误消息中，预设样本 `"AURIGA_SECRET_ENV_VAL_998877"`、`"AURIGA_IPC_SECRET_001122"`、`"AURIGA_PROMPT_SECRET_DO_NOT_LEAK_445566"` 与 `"AURIGA_TOOL_SECRET_112233"` 的出现次数均严格等于 `0`；`Redacted<T>` 统一输出 `"[REDACTED]"`，日志中仅出现不透明 `session_id` 而无提示词正文。

### DAEM-004 进程内单会话流式闭环、取消与正常重启原代续接

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host/tests/` 中使用仅测试编译的 `InProcessProtocolClient`（直连 `ControlPlaneApp::open_in_process_channel()`，完整经过 `auriga_protocol::codec` 长度前缀编解码与 `Hello(LocalWorkbench)` → `Welcome(LocalOwner)` 握手）驱动装配了 `SqliteControlStore`、`TranscriptStore` 与 `HostHarnessAdapter`（配置指向仓库内确定性模拟 ACP 二进制）的无头宿主：① 创建隔离工作区并发送 `SessionCreate`；② 订阅 `CursorStream`（`resume_cursor: None`）并发送 `SessionPrompt`，实时接收全部 `StreamDelta` 直至回合完成；③ 发送第二轮 `SessionPrompt` 触发可挂起长响应后在途发送 `SessionCancel`；④ 验证 `control.db` 持久化记录（工作区与绑定 `native_session_id` 的会话）与 `transcript.db` 落盘记录后，执行正常五步停机并重启宿主，在重启后对同一会话以先前 `generation` 与 `last_event_seq` 检查恢复状态与原代续接，最后停机并清理临时目录。
- 预期结果：测试客户端未引入任何新工作区发布 Crate，握手精确获授 `AccessScope::LocalOwner`；首轮流式输出的全部 `StreamDelta` 按序号严格单调递增到达且拼接文本与模拟 ACP 输出完全一致；在途 `SessionCancel` 成功受理并中断模拟子进程当前回合、投递 `is_complete: true` 终态；`control.db` 准确绑定 `native_session_id`；正常停机重启后 `SnapshotRecoverySource` 返回 `SessionDirtyState::Clean` 且该会话保持原 `TimelineGeneration` 与已落盘水位续接（未发生虚假换代）。

### DAEM-005 异常强杀重启脏会话换代、干净冷会话保代与深层路径闭环

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在长度超过 `120` 字节的深层临时 `--data-dir` 与 `--log-dir` 下使用 `crates/host/tests/` 内的**仅测试编译自举子进程桩**（测试环境门控入口在测试子进程内装配 `HeadlessHost` + `InProcessProtocolClient`，绝不在生产 `auri`、`HeadlessHost` 或 `TrustGate` 添加任何绕过 `LocalAdmin` 的后门）：① 在自举子进程内建立两个会话——会话 A 激活并写入流式增量直至处于 `active_dirty_sessions` 活跃未排空状态（记录 `gen_a_old`、`seq_a`），会话 B 完成一次短回合后通过 `SnapshotWriteSink::flush_session_clean`（及 `TranscriptStore` 排空）转为干净冷会话（记录 `gen_b_old`、`seq_b`），并将两会话标识与水位写入隔离临时状态文件后进入等待态；② 外层测试先经本机 Owner 通道在超 `120` 字节路径下完成 `HostStatus` 探测，随后直接调用 OS 进程强制终止（`Child::kill` / `TerminateProcess`）强杀该自举宿主进程模拟异常断电，回收测试残留模拟 ACP 子进程（保留 `transcript.db` 脏表与 `control.db`）；③ 在同一深层 `--data-dir` 重新装配宿主与测试客户端，分别恢复并订阅会话 A（持 `(gen_a_old, seq_a)`）与会话 B（持 `(gen_b_old, seq_b)`）并再测一次本机通道连通，最后停机清理临时目录。
- 预期结果：① 超 `120` 字节深层数据目录下本机通道在强杀前后均正常绑定与建连（Unix 套接字路径 `< 104` 字节）；② 强杀后重启，内核已自动释放陈旧 `host.lock`，新宿主顺利启动；③ 脏会话 A 恢复后分配全新代际 `gen_a_new != gen_a_old` 且订阅端在任何新事件之前精确收到 `ServerFrame::StreamReset { generation: gen_a_new }`；④ 干净冷会话 B 恢复后保持 `SessionDirtyState::Clean` 与原代际 `gen_b_old` 续接（不触发换代 `StreamReset`）。

### DAEM-006 Milestone 1 性能与资源质量基线首次实测

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DAEM-006: M1 release performance baseline"]` Release 串行基准测试，按 `PV7` 先执行 `cargo build --release -p auriga-host --locked`，再在隔离临时 `--data-dir` 与 `--log-dir` 中执行 `cargo test --release -p auriga-host -- --ignored daem_006_ --test-threads=1 --nocapture` 对当前主机硬件实测 5 项基线（将机器配置概要与原始采样序列保存至本地 `testing/runs/m1-headless-session-loop/`）：① **无头启动可连耗时**（连续冷启 5 轮测量从拉起 Release `auri` 到本机通道完成 `Hello`/`Welcome` + `HostStatus` 的挂钟毫秒数）；② **本机流式增量延迟 p95**（驱动模拟 ACP 输出至少 100 条增量，逐帧采集下游增量发出至客户端通道收到 `StreamDelta` 的单向延迟并计算 p95）；③ **空闲常驻内存**（无头宿主无活跃会话静置 3 秒后调用 `auriga_platform::process::sample_process_metrics` 采集 3 次 `rss_bytes`）；④ **空闲宿主 CPU 占用**（无活跃连接与会话状态下连续 5 秒窗口调用 `sample_process_metrics` 计算 `cpu_time` 增量与挂钟时间比值）；⑤ **确定性停机与强杀回收耗时**（各测 3 轮：正常/优雅子进程下 `auri stop` 到 `host.lock` 释放与进程退出耗时；挂起且带孙进程子进程下停机触发至进程树全部退出耗时）。结束后清理所有进程与临时目录。
- 预期结果：5 项 Milestone 1 基线指标在 Release 串行实测中全部达标：① 无头启动可连耗时 ≤ `500 ms`；② 本机流式增量延迟 `p95` ≤ `50 ms`；③ 空闲常驻内存 ≤ `50 MB`；④ 空闲宿主 CPU 占用 `< 1%`；⑤ 正常停机耗时 ≤ `5 s`，不响应子进程强杀回收耗时 ≤ `10 s`（全部原始采样记录归档至 `testing/runs/m1-headless-session-loop/`）。

### DAEM-007 真实 Codex ACP 可配置适配器 L6 端到端闭环

- 用例级别：L6
- 操作步骤：验收执行前先核查环境前提：① 环境变量 `AURIGA_CODEX_ACP_CMD` 是否已设置且指向存在的真实标准 ACP 适配器可执行文件；② 本地 Codex 认证凭据（如 `~/.codex/auth.json` 或等价认证）是否就绪。若任一前置条件缺失，验收阶段**禁止执行**该用例并严格在结果表中记为 **`not-run`**（记录具体缺失项，严禁以模拟桩代替通过）；同时验证 `daem_007_real_codex_acp_e2e` 测试函数体在缺失 `AURIGA_CODEX_ACP_CMD` 或认证文件时必须显式 `panic!`（禁止静默 `return` 报 `ok` 假阳性）。当环境完全就绪时，使用隔离临时 `--data-dir`、`--log-dir` 与隔离临时工作区执行 `cargo test -p auriga-host -- --ignored daem_007_real_codex_acp_e2e --locked`：装配 `HeadlessHost` 将目标 Harness 配置指向 `AURIGA_CODEX_ACP_CMD`，通过 `InProcessProtocolClient` 完成握手、`SessionCreate`、`Subscribe(CursorStream)` 与简短确定性只读 `SessionPrompt`，等待真实模型流式响应与回合终态，随后执行五步停机并核查操作系统进程表与 `log_dir` 日志内容，最后清理临时目录。
- 预期结果：环境就绪执行时，真实 Codex ACP 适配器完成协议握手并返回非空流式 `StreamDelta`（事件序号严格单调递增）及回合终态，停机后真实 Codex 适配进程及全部子孙进程彻底退出归零（无孤儿进程），且日志与错误输出零泄露提示词或 `~/.codex/auth.json` 凭据内容；当本地缺少 `AURIGA_CODEX_ACP_CMD` 或认证凭据时，测试代码若被强行触发必显式 `panic!` 阻断假阳性，且验收结论严格记为 `not-run`。
