# Design

## Context

`main` 分支已完成 M1-1 与 M1-2：
- `auriga-platform`（`crates/platform`）已交付目录解析、文件独占锁、`LocalOwnerListener` / `LocalOwnerStream`、登录环境 `PATH` 快照与无 Shell 受管进程组回收（含 `stdin` 管道 EOF）；
- `auriga-contract`（`crates/contract`）已交付 `ClientFrame` / `ServerFrame`、`CommandPayload` / `CommandOutcome`、同步 `read_frame` / `write_frame`（`256 KiB` 上限）及 `ts-rs` 漂移门禁；
- `auriga-harness-driver`（`crates/harness-driver`）已交付零 `auriga-contract` 耦合的 `AcpConnection` / `connect_acp`；
- `auriga-transcript`（`crates/transcript`）与 `auriga-host::control_store`（`SqliteControlStore`）已交付双轨本地 SQLite 存储；
- `auriga-control-plane`（`crates/control-plane`）仍停留在骨架模块，缺少 `app/` 编排层、运行期 `SessionActor` 与 `ingress` 连接调度循环。

详细动机与 `SC1`~`SC6` 见 `proposal.md`。

## Goals / Non-Goals

**Goals:**
- 在不破坏 `auriga-platform` 零 `tokio` 耦合与 `auriga-control-plane` 零 SQLite/进程 I/O 耦合的前提下，完成 M1-3 全链路串联；
- 解决 Windows 非重叠命名管道同步阻塞与后台守护分离启动在 Job Object / 流继承上的工程问题，并补齐跨平台进程资源采样；
- 补齐 `ServerFrame::SubscriptionRejected` 单订阅拒绝线协议并同步生成 `contract.ts`；
- 升级 `auriga-control-plane` 内部目录至 `ingress → app → domain → ports` 四层并同步升级静态门禁测试；
- 落地确定性五步停机、`tracing` 结构化轮转脱敏日志（零 `deny.toml` 多版本及漏洞冲突）、`auri` CLI 实装与进程内协议测试客户端端到端闭环。

**Non-Goals:**
- 不在 `auriga-control-plane` 引入 `rusqlite` 或直接异步文件 I/O；
- 不新增独立工作区 Crate 承载测试客户端（协议测试客户端与强杀自举测试桩仅作为 `crates/host/tests/` 测试支撑代码）；
- 不实现 M2 的子 Agent 派生与 `0ms` 子审批、3600s 空闲进程回收、`auri backup`、M3 桌面 UI 与桌面程序代码签名核验，以及 M4 的密钥环/TPM/`p256`/真实网络 TLS 远程网关。

## Decisions

### 1. `auriga-platform`：带超时读取、可唤醒停机、分离启动与进程资源采样（WP1）

#### 1.1 带超时探测读取与停机唤醒（`crates/platform/src/ipc.rs`）
- **痛点与取舍**：Windows 命名管道未启用 `FILE_FLAG_OVERLAPPED`，若在一条线程阻塞 `ReadFile` 而另一线程 `WriteFile` 下发 `Goodbye` 或 `WatchUpdate` 会互相串行卡死；且不可引入 `tokio` 到 `auriga-platform`。因此保留纯同步跨平台原语，结合非阻塞可读探测：
- **`LocalOwnerStream::read_with_timeout(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Option<usize>>`**：
  - **Windows**：对 `Server(OwnedPipeHandle)` 与 `Client(File)` 通过 `AsRawHandle` 调用 `PeekNamedPipe(handle, null, 0, null, &avail, null)`：
    - `avail > 0`：立即调用 `self.read(buf)` 返回 `Ok(Some(n))`；
    - 返回 `ERROR_BROKEN_PIPE`（109）或 `ERROR_PIPE_NOT_CONNECTED`：返回 `Ok(Some(0))`（EOF）；
    - `avail == 0`：未到 `deadline` 则 `std::thread::sleep(min(remaining, 5ms))` 短睡轮询，到期返回 `Ok(None)`（期间不持有内核 `ReadFile` 锁，同线程循环可无阻塞写出下行帧）。
  - **Unix**：借助 `UnixStream::set_read_timeout(Some(timeout.max(Duration::from_millis(1))))`，遇 `ErrorKind::WouldBlock | ErrorKind::TimedOut` 返回 `Ok(None)`；Unix 全双工流支持同步读写互不阻塞。
  - `auriga-host` 桥接层为每条本机通道连接使用专用轻量收发线程循环（`read_with_timeout(..., 20ms)` 分段读 4 字节长度头与载荷并保留 `MAX_CONTROL_FRAME_BYTES` 分配前硬上限 + 排空 `mpsc::Receiver<ServerFrame>` + 响应 `CancellationToken`），彻底根除同步管道死锁与 5s 握手阻塞。
- **`LocalOwnerListener::accept_interruptible(&mut self, stop: &AtomicBool) -> Result<Option<(LocalOwnerStream, LocalPeerIdentity)>, PlatformError>`**：
  - **Unix（消除 macOS `O_NONBLOCK` 继承）**：`bind()` 保持阻塞语义与既有 `accept()` 完全兼容；`accept_interruptible` 内部以 `libc::poll(POLLIN, 25ms)` 轮询可读就绪（遇 `EINTR` 或 `accept` 遇 `WouldBlock` 时先重查 `stop.load(Ordering::Acquire)` 再重试），每次 `accept()` 得到 `UnixStream` 后**必须显式调用 `stream.set_nonblocking(false)`** 消除 macOS/BSD 潜在 `O_NONBLOCK` 继承，保证后续 `read_with_timeout` 正常等待；`stop` 置位立即返回 `Ok(None)`。
  - **Windows（消除 `next_pipe` 竞态与 `ERROR_NO_DATA`）**：进入等待前，若 `self.next_pipe` 为 `None` 先补建管道实例（不带 `FILE_FLAG_FIRST_PIPE_INSTANCE`）再检查 `stop.load(Ordering::Acquire)`；`ConnectNamedPipe` 返回后（包含 `ERROR_PIPE_CONNECTED`（535）与哑自连快速关闭触发的 `ERROR_NO_DATA`（232）），**立即优先检查 `stop.load(Ordering::Acquire)`**——若已置位，直接调用 `DisconnectNamedPipe` 且**不**预建下一实例，立即返回 `Ok(None)`。
  - 配套辅助 `LocalOwnerListener::wake_for_shutdown(endpoint: &LocalOwnerEndpoint, stop: &AtomicBool)`：先设 `stop.store(true, Ordering::Release)`，随后在 Windows 发起一次短连接 `LocalOwnerStream::connect(endpoint)` 并立即 `drop`，确保受理线程在 `< 50 ms` 内安全退出。

#### 1.2 纯后台分离启动原语与跨平台进程资源采样（`crates/platform/src/process.rs`）
- **`spawn_detached_daemon(program: &Path, args: &[OsString]) -> Result<std::process::Child, PlatformError>`**：
  - 供 `auri daemon start` 后台模式使用：**绝不**调用 `ManagedProcessRegistry`、**绝不**绑定 `KILL_ON_JOB_CLOSE` Job Object（避免 CLI 父进程退出时杀死后台守护），且显式将 `stdin`/`stdout`/`stderr` 重定向为 `Stdio::null()`（防止测试 `Command::output()` 挂起）：
  - **Windows**：设置 `creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)`；
  - **Unix**：使用 `CommandExt::pre_exec` 调用 `libc::setsid()` 脱离控制终端。
- **`ProcessResourceMetrics { rss_bytes: u64, cpu_time: Duration }` 与 `sample_process_metrics(pid: u32) -> Result<ProcessResourceMetrics, PlatformError>`**：
  - 供 `DAEM-006` Release 基准在不让 `auriga-host` 违反 `PLATFORM_ONLY_DIRECT_SYS_DEPS` 的前提下跨三平台读取宿主进程常驻内存与 CPU 时间：
  - **Windows**：根 `Cargo.toml` 为 `windows-sys` 追加 `"Win32_System_ProcessStatus"`，通过 `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)` + `GetProcessMemoryInfo`（取 `WorkingSetSize`）与 `GetProcessTimes`（`KernelTime + UserTime` 100ns 单位转 `Duration`）；
  - **Linux**：读取 `/proc/{pid}/statm` 第 2 列（resident pages × `sysconf(_SC_PAGESIZE)`）与 `/proc/{pid}/stat` 第 14/15 字段（`(utime + stime)` / `sysconf(_SC_CLK_TCK)`）；
  - **macOS**：调用 `libc::proc_pidinfo(pid, PROC_PIDTASKINFO, 0, ...)` 取 `pti_resident_size`，并结合 `libc::mach_timebase_info` 将 `(pti_total_user + pti_total_system)` Mach ticks 精确折算为纳秒 `Duration`。

### 2. `auriga-contract` & `auriga-control-plane`：单订阅拒绝帧、四层目录与 `SessionActor`（WP2）

#### 2.1 线协议新增 `ServerFrame::SubscriptionRejected`（`crates/contract/src/lib.rs`）
- `ServerFrame` 新增变体：
  ```rust
  /// 单个订阅请求被拒绝（权限不足或超出并发订阅上限），不影响同连接其他既有订阅。
  SubscriptionRejected {
      /// 关联客户端提交的订阅标识。
      subscription_id: String,
      /// 公开错误分类（权限不足为 `Unauthorized`，超限为 `InvalidRequest`）。
      category: ContractErrorCategory,
      /// 脱敏拒绝说明。
      message: String,
  },
  ```
- 同步在 `crates/contract/tests/fixtures/v1/wire_samples.json` 增加 `"subscription_rejected"` 样本，运行 `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract` 更新 `clients/packages/contract-client/src/generated/contract.ts`。

#### 2.2 控制面四层单向目录与静态门禁升级
`crates/control-plane/src/` 严格按四层组织：
- `ingress/`（允许引 `app`, `domain`, `ports`）
- `app/`（允许引 `domain`, `ports`；**严禁**引 `ingress`）
- `domain/`（允许引 `ports`；**严禁**引 `app`, `ingress`）
- `ports/`（零内部向上依赖；**严禁**引 `domain`, `app`, `ingress`）
- 同步更新 `crates/control-plane/src/tests.rs` 中的 `control_plane_internal_directories_enforce_one_way_layering`，将 `app` 与上述三项反向禁令纳入单测扫描。

#### 2.3 冻结 `ports` 跨模块契约接口
1. **`ports::control_store::ControlStore`**（`InMemoryControlStore` 与 `SqliteControlStore` 同步实现）：
   ```rust
   fn bind_native_session_id(
       &self,
       session_id: &str,
       native_session_id: &str,
       updated_at_ms: i64,
   ) -> Result<SessionRecord, ControlStoreError>;
   ```
   - `control.db` v1 `sessions` 表已含 `native_session_id TEXT`，无需修改 SQLite DDL。
2. **`ports::snapshot`**（新增非阻塞写入端口，严禁异步阻塞上游会话）：
   ```rust
   pub trait SnapshotWriteSink: Send + Sync {
       fn mark_session_active(&self, root_session_id: &str);
       fn append_delta(&self, root_session_id: &str, stamp: TimelineEventStamp, merge_mode: DeltaMergeMode, delta: TimelineDelta);
       fn flush_session_clean(&self, root_session_id: &str);
   }
   ```
   - **保序约束**：`HostSnapshotWriteAdapter` 必须通过**单一 FIFO 有界队列（专用轻量转发线程）**序列化 `mark_session_active` 与 `flush_session_clean` 到 `TranscriptStore`（`append_delta` 仍直接调用非阻塞 `TranscriptStore::append_delta`），彻底消除两者并发乱序竞态；并在宿主五步停机 Step 4 先排空此 FIFO 队列再调用 `TranscriptStore::shutdown()`。
3. **`ports::harness`**（保持 `dyn HarnessPort` object-safe 与零 `auriga-harness-driver` 耦合）：
   - 定义 `HarnessLaunchSpec { harness_id, workspace_path }`、`HarnessStreamEvent`（`Delta { item_key, kind, turn_index, is_complete, merge_mode, text_delta }`、`TurnFinished { stop_reason }`、`Failed { category, message }`）与 `HarnessSessionHandle` 特征（`prompt(&self, text: &str)`、`cancel(&self)`、`shutdown(&self)` 及事件流接收），方法返回 `Pin<Box<dyn Future<Output = ...> + Send>>`，无需引入 `async-trait`。

#### 2.4 `domain::session_hub` & `app` 编排模型与非下溢回放环
- **`SessionActor`（每活跃根会话 1 个 Tokio 任务 + 有界邮箱 `mpsc::Receiver<ActorCommand>`，容量 `64`）**：
  - 状态：持有 `session_id`、独占 `SessionEventSequencer`、`active_run_id: Option<String>`、`turn_index: u32`、有界内存回放环 `VecDeque<CursorStreamFrame<TimelineDelta>>`（默认上限 `512` 帧 / `2 MiB`）、当前订阅分发映射及可选 `HarnessSessionHandle`。
  - **有序生命周期与脏表触发时机**：
    - 激活 `SessionActor` 或开始首轮 `Prompt` 前调用 `SnapshotWriteSink::mark_session_active(&session_id)`；
    - 收到 `Prompt` 时先通过 `tokio::task::spawn_blocking`（附 `5s` 超时）检查/绑定 `ControlStore`，再派发底层 `HarnessSessionHandle::prompt`；
    - 高频 `HarnessStreamEvent::Delta` 仅推送内存订阅与非阻塞 `SnapshotWriteSink::append_delta`，不触碰 `ControlStore`；
    - 回合正常完成、取消定稿且无活跃 `Run` 时（或停机收敛期间），通过 `SnapshotWriteSink::flush_session_clean(&session_id)` 排空会话并移除 `active_dirty_sessions` 标记（注：异常强杀场景因直接杀死进程未经过 `flush_session_clean`，使正在运行/刚写入的脏会话准确留在 `active_dirty_sessions`，而先前已空闲排空或完成回合的冷会话已移除脏标）。
  - **非下溢回放环续传三态裁决**：
    - 令 `current_gen = sequencer.generation()`，`current_seq = sequencer.current_watermark().last_event_seq()`，`resumable_floor = replay_ring.front().map_or(current_seq, |f| f.stamp.event_seq().get() - 1)`（因 `event_seq` 为 `NonZeroU64`，`>= 1` 永不下溢；空环时直接锚定当前水位 `current_seq`）。
    - 收到带 `resume_cursor` 的订阅请求：
      1. `resume_cursor.generation != current_gen` → 下发 `ServerFrame::StreamReset { subscription_id, generation: current_gen }`，并推环内当前缓冲；
      2. `resume_cursor.last_event_seq >= current_seq` → 零补发，直接挂入实时流；
      3. `resumable_floor <= resume_cursor.last_event_seq < current_seq` → 从回放环提取所有 `stamp.event_seq().get() > resume_cursor.last_event_seq` 补齐后无缝转实时流；
      4. `resume_cursor.last_event_seq < resumable_floor` → 下发 `ServerFrame::StreamLagged`（含 `generation: current_gen, watermark_event_seq: current_seq`）并紧跟 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::Lagged }`。
- **能力令牌强约束**：`app::ControlPlaneApp` 对外用例分别强制索取 `&LocalAdminToken`、`&SessionWriteToken` 或 `&ClientReadToken`，在编译期物理隔离越权路径。

#### 2.5 `ingress` 统一连接处理与限流参数
- 新增 `crates/control-plane/src/ingress/session.rs`：
  - 冻结常量：`HANDSHAKE_TIMEOUT = Duration::from_secs(5)`、`MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN = 16`、`MAX_IN_FLIGHT_COMMANDS_PER_CONN = 16`、`MAX_PENDING_SESSION_EVENTS_PER_SUB = 256`。
  - 越限与越权错误分类：`Subscribe` 权限不足返回 `ServerFrame::SubscriptionRejected { category: ContractErrorCategory::Unauthorized, .. }`，超并发上限 `16` 返回 `ServerFrame::SubscriptionRejected { category: ContractErrorCategory::InvalidRequest, .. }`；`Command` 权限不足返回 `CommandOutcome::Err { category: ContractErrorCategory::Unauthorized, .. }`，在途命令超上限 `16` 返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`。
  - `ConnectionRegistry` 维护活跃连接发送端，停机广播时向所有活跃连接下发 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 并有序关闭。

### 3. `auriga-host`：安全合规依赖、脱敏日志、五步停机与 `auri` CLI（WP3）

#### 3.1 依赖配置与合规红线（消除 `RUSTSEC-2025-0055` 与多版本冲突）
- 根 `Cargo.toml` 增补：
  - `tokio` 特性扩至：`["rt", "rt-multi-thread", "sync", "time", "macros", "signal"]`；
  - `windows-sys` 追加 `"Win32_System_ProcessStatus"`；
  - 新增 `tracing = { version = "0.1.41", default-features = false, features = ["std", "attributes"] }` 与 `tracing-subscriber = { version = "0.3.22", default-features = false, features = ["std", "fmt"] }`（**严禁开启 `"env-filter"` 与 `"ansi"`**，消除 `RUSTSEC-2025-0055`、`regex-automata` 多版本冲突与 `winapi 0.3.9`；使用内置 `tracing_subscriber::filter::Targets` 解析 `RUST_LOG` 且禁用 ANSI 输出）；
  - `crates/host/Cargo.toml` `[dependencies]` 引入 `auriga-harness-driver.workspace = true`、`tokio.workspace = true`、`tokio-util.workspace = true`、`tracing.workspace = true`、`tracing-subscriber.workspace = true`、`serde.workspace = true`、`serde_json.workspace = true`；同步更新 `docs/dependencies.md`。

#### 3.2 `crates/host/src/logging.rs`（结构化轮转与脱敏）
- `RotatingLogWriter`（纯 `std::fs` + `Mutex`，`with_ansi(false)`）：写至 `HostPaths::log_dir/auriga.log`，达到单文件阈值（默认 `10 MiB`，测试可设 `1024 B`）原子滚动为 `auriga.log.1`..`auriga.log.N`（保留最近文件数与 `7` 天内归档），无头模式双写至 `stderr`。
- `Redacted<T>` 包装类型：`Debug` 与 `Display` 一律固定输出 `"[REDACTED]"`。

#### 3.3 `crates/host/src/harness_adapter.rs` & `runtime.rs`
- `HostHarnessAdapter` 注入 `LoginEnvSnapshot`（已自动剥离 `AURIGA_LOCAL_IPC_*`），支持配置标准 ACP 启动表（默认及可配 `command` + `args`），包装 `auriga-harness-driver::connect_acp` 并脱敏返回错误摘要。
- `HeadlessHost` 按 `HostPaths`、`DirectoryLock`、`SqliteControlStore`、`TranscriptStore`、`TrustGate`、`ControlPlaneApp`、`LocalOwnerListener` 装配启动，并严格按五步停机（停受理并 `wake_for_shutdown` → 广播 `Goodbye` 排空连接 → 收敛全部 `SessionActor` 并确认 `ManagedProcessRegistry` 归零 → 排空 `SnapshotWriteSink` 队列并等待 `TranscriptStore` 与 `SqliteControlStore` 退出 → 释放 `DirectoryLock`）。

#### 3.4 `crates/host/src/bin/auri.rs`（管理应急 CLI 与 `auri doctor --json` Schema）
- `auri daemon start [--data-dir <DIR>] [--log-dir <DIR>] [--foreground]`：
  - 未带 `--foreground` 时，调用 `auriga_platform::process::spawn_detached_daemon` 拉起同二进制 `--foreground --data-dir ... --log-dir ...`，在就绪等待循环（总超时 `5s`）内先调用 `child.try_wait()` 快速捕获锁争用早退，再探测本机 Owner 通道完成 `Hello(LocalAdminCli)` → `Welcome(LocalAdmin)` → `HostStatus` 验证后退出 `0`；
  - 带 `--foreground` 时阻塞运行 `HeadlessHost` 主循环直至收到停机命令或 OS 终止信号。
- `auri daemon status` / `auri status`、`auri daemon stop` / `auri stop`、`auri doctor [--data-dir <DIR>] [--log-dir <DIR>] [--harness <BIN>...] [--json]`：
  - 冻结 `auri doctor --json` 聚合输出 Schema（兼容在线 `HostDoctorSummary` 并补充本机目录、锁状态、本机通道地址与探测摘要）：
    ```json
    {
      "os": "windows",
      "arch": "x86_64",
      "dataDirOk": true,
      "dataDir": "...",
      "logDir": "...",
      "lockActive": true,
      "localEndpoint": "...",
      "pathEntriesCount": 12,
      "keyringAvailable": false,
      "harnessProbes": { "codex": { "found": true, "path": "..." } }
    }
    ```
  - 严禁暴露任何会话读写或审批命令（`session` / `prompt` / `approve` 返回退出码 `2`）。

### 4. `crates/host/tests/` 进程内测试客户端、纯测试强杀桩与 Release/L6 边界（WP4）

- **`InProcessProtocolClient`**（仅 `crates/host/tests/support/` 编译，不增工作区 Crate，不随发行版分发）：直连 `ControlPlaneApp::open_in_process_channel()`，完整走 `auriga-contract::codec` 编解码与 `Hello(LocalWorkbench)` → `Welcome(LocalOwner)` 握手。
- **`DAEM-005` 纯测试自举强杀进程桩**：强杀宿主场景由 `crates/host/tests/` 的测试二进制自举子进程（`env` 门控测试辅助入口）在测试子进程内装配 `HeadlessHost` + `InProcessProtocolClient` 完成会话 A（保持活跃未排空）与会话 B（完成回合后调用 `flush_session_clean` 清脏）后进入等待态，由外层测试 `kill()` 强杀并重开验证。**严禁**在生产 `auri`、`HeadlessHost` 或 `TrustGate` 中添加任何绕过 `LocalAdmin` 的后门。
- **`DAEM-006` Release 基准独立入口**：标记为 `#[ignore = "DAEM-006: M1 release performance baseline"]`，由 `PV7` 先执行 `cargo build --release -p auriga-host --locked` 再串行执行（调用 `auriga_platform::process::sample_process_metrics` 实测 `WorkingSetSize`/`VmRSS` 与 CPU 时间）。
- **`DAEM-007` 真实 Codex L6 探针防空跑守卫**：`daem_007_real_codex_acp_e2e` 函数体内缺少 `AURIGA_CODEX_ACP_CMD` 或认证文件时**必须显式 `panic!`**（禁止静默 `return` 报 `ok`）；集成验收时先检查环境条件，缺失则不执行该 `#[ignore]` 测试并在报告记为 `not-run`。

## Risks / Trade-offs

- **Windows `PeekNamedPipe` 短睡轮询对空闲 CPU 的影响**：空闲期间以 `15ms~20ms` 步长检测退出并仅在有活动连接时存在轮询线程（无活跃客户端连接时零轮询，仅监听线程阻塞待连），将在 `DAEM-006` Release 下实测空闲 CPU `< 1%` 与增量延迟 `p95 <= 50 ms`。
- **移除 `tracing-subscriber` `"env-filter"` 与 `"ansi"` 的取舍**：改用内置 `Targets` 解析 `RUST_LOG` 与禁用 ANSI 转义色，完全规避 `RUSTSEC-2025-0055` 与 `regex-automata`/`winapi` 多版本冲突，足够满足标准结构化日志级别过滤需求。
- **跨平台 Unix 原生分支与 L6 真实适配器环境差异**：Windows 11 本机无法运行 `#[cfg(unix)]` 代码及缺失 `@agentclientprotocol/codex-acp` 时，`DAEM-007` 与 Unix 路径须在 `Verification Results` 中严格记为 `not-run`。
