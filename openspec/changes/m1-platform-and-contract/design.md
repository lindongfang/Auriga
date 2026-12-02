# Design

## Context

本项目现状与架构约束见 [proposal.md](proposal.md)、`docs/architecture/modules.md`、`docs/architecture/platform.md` 与 `docs/architecture/protocol.md`。当前 `main` 分支已完成 Stage 0 工作区骨架（6 个 Rust Crate 与 2 个前端包），`crates/host/tests/workspace_dependency_rules.rs` 已启用基于 `cargo metadata` 的依赖方向门禁，`crates/control-plane` 已落地 `TrustGate` 唯一准入闸门与 `pub(in crate::domain::trust)` 编译期防伪造边界，但第 7 个 Crate `crates/platform` 尚未创建，供应链未引入 `cargo-deny`，`crates/contract` 仍只有零散帧零件而缺少顶层 `ClientFrame` / `ServerFrame` 判别联合、编解码硬上限拦截、强类型指令以及线上枚举未知值兜底。

## Goals / Non-Goals

**Goals:**
- 建立纯同步、零工作区依赖、零异步运行时耦合的 `crates/platform`（`auriga-platform`），在三平台收口所有系统调用与 `unsafe` 边界（继承工作区 `unsafe_op_in_unsafe_fn = "deny"`）。
- 建立基于 `cargo-deny` 的全工作区供应链许可证/漏洞/来源自动化门禁，并将 7-Crate 规则合入 `workspace_dependency_rules.rs`。
- 在 `auriga-contract` 落地完整顶层帧联合 `ClientFrame` / `ServerFrame`、长度前缀 `256 KiB` 硬上限同步编解码、首批强类型指令与响应、枚举 `Unknown` 兜底与安全失败关闭策略，并同步 TypeScript 契约与强类型 `@auriga/contract-client` 端口。

**Non-Goals:**
- 不移除 `auriga-harness-driver -> auriga-contract` 的 Stage 0 过渡依赖（留待 M1-2 接入 ACP 驱动栈时清理）。
- 不引入 `tokio`、`rusqlite` 或 `tracing`（留待 M1-2/M1-3）。
- 不实现本机通道的 `tokio` 异步服务端受理循环、`tauri` 桌面程序映像/代码签名深度核验（Milestone 3 才授 `LocalOwner`）以及系统密钥环 / TPM / Secure Enclave（Milestone 4）。

## Decisions

### 1. `auriga-platform` 模块架构与三平台实现选型

`crates/platform`（包名 `auriga-platform`）严格保持零工作区依赖、纯同步阻塞原语。短时同步原语（目录解析、文件锁、环境采样）可由异步宿主经 `spawn_blocking` 调用；**受管子进程拉起必须由常驻监督线程调用（禁止从可随时回收的临时线程池线程拉起长生命周期受管进程，因 Linux `PR_SET_PDEATHSIG` 监控的是执行 `fork` 的创建线程而非整个进程）**。

1. **依赖清单（最小必要，同步登记至 `docs/dependencies.md`）**：
   - 全平台：`getrandom`（只读操作系统真随机熵源生成 `host_boot_id`）。
   - Windows（`[target.'cfg(windows)'.dependencies]`）：`windows-sys`（最小特性集：`Win32_Foundation`、`Win32_System_IO`、`Win32_System_Threading`、`Win32_System_JobObjects`、`Win32_Storage_FileSystem`、`Win32_Security`、`Win32_Security_Authorization`、`Win32_System_Pipes`）。
   - Unix（`[target.'cfg(unix)'.dependencies]`）：`libc`（覆盖 `getpeereid`/`getsockopt`、`setpgid`、`kill`、`prctl`、`pipe`/`pipe2`、`fcntl`、`setxattr`/`getxattr`、`flock`、`chmod`）。
   - 备选对比：对于 macOS 云同步排除，放弃引入 `objc2`/`core-foundation` 等重量级绑定库，直接通过 `libc::setxattr` 写入 Finder/Time Machine 标准二进制 plist 属性 `com.apple.metadata:com_apple_backup_excludeItem`（值 `"com.apple.backupd"` 的标准 `bplist00` 字节常量）。该方式零额外依赖且在 macOS Runner 可用 `getxattr` 直接断言验证。

2. **冻结公共模块与接口边界（供 M1-2/M1-3 直接装配）**：
   - `error::PlatformError`：具象错误枚举（`InvalidPath`、`PathTooLong`、`RootUserForbidden`、`LockContention`、`ProcessSpawnFailed`、`ProcessTerminationTimeout`、`EnvCaptureTimeout`、`EnvCaptureFailed`、`PeerRejected`、`Io`），严禁暴露原始指针或敏感环境变量值。
   - `paths`：
     - `HostPaths::resolve_default() -> Result<Self, PlatformError>` 与 `HostPaths::from_data_dir(data_dir, log_dir)`（支持测试隔离覆盖，统一校验 `ensure_non_root_user()`）；
     - 内含 `data_dir`、`control_db`、`transcript_db`、`blobs_dir`、`lock_file`、`log_dir`；
     - `exclude_from_cloud_backup(path: &Path) -> Result<(), PlatformError>`（macOS 写扩展属性前确保目标 `transcript_db` 占位文件与 `blobs_dir` 目录已创建，Windows/Linux 无操作并返回 `Ok(())`）；
     - `canonicalize_workspace_path(path: &Path) -> Result<PathBuf, PlatformError>`（调用 `std::fs::canonicalize`，并在 Windows 下安全剥离非 UNC 的 `\\?\` 前缀且规范化盘符为大写，保持与用户常规工作区路径一致）；
     - `ensure_non_root_user() -> Result<(), PlatformError>`（Unix 拒绝 `geteuid() == 0`；Windows 拒绝内置系统服务账户 SID：`S-1-5-18` `LocalSystem`、`S-1-5-19` `LocalService` 与 `S-1-5-20` `NetworkService`）。
   - `random::generate_host_boot_id() -> Result<u64, PlatformError>`：循环读取 `getrandom::fill` 直至获得非零 `u64`（覆盖极小概率全零情况）。
   - `lock::DirectoryLock`：
     - `try_acquire(lock_path: &Path, metadata: Option<&str>) -> Result<Self, PlatformError>`：打开 `lock_path` 时严禁携带 `TRUNCATE_EXISTING` / `truncate(true)`；Windows 以 `LockFileEx(LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY)`、Unix 以 `flock(LOCK_EX | LOCK_NB)` 获取独占锁；仅在成功持锁后才原子更新伴随端点元数据（或随锁文件同目录写入辅助元数据文件 `host.endpoint` 并保持锁句柄不关闭），防止抢锁失败时误覆写现存宿主信息；`Drop` 自动释放锁并关闭句柄。
   - `process`：
     - `ManagedProcessSpec`（`executable: PathBuf`, `args: Vec<OsString>`, `cwd: Option<PathBuf>`, `env_overrides: BTreeMap<String, String>`, `inherit_env: BTreeMap<String, String>`），严禁任何路径经 `cmd /C` 或 `sh -c` 拼接执行；
     - 自动剥离本机通道环境变量前缀（如 `AURIGA_LOCAL_IPC_*`、`AURIGA_OWNER_CHANNEL`）；
     - `ManagedProcessRegistry`（基于 `Arc<Mutex<...>>` 的线程安全受管进程树登记表）：`is_pid_managed(pid: u32) -> bool`：
       - **Windows**：直接调用 `windows-sys` `CreateProcessW`（显式将绝对路径传入 `lpApplicationName`，构造可变且以 `0` 结尾的 UTF-16 `lpCommandLine` 缓冲区，配置 `STARTUPINFOEXW` 且 `StartupInfo.dwFlags` 包含 `STARTF_USESTDHANDLES` + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 仅继承显式标准流句柄，确保白名单标准流句柄设置 `HANDLE_FLAG_INHERIT` 并设置 `bInheritHandles = TRUE`，携带 `CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT`）拉起进程；先调用 `AssignProcessToJobObject`（配置 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）将子进程绑定至受管 Job Object，再调用 `ResumeThread` 并关闭主线程句柄 `hThread`，并登记 `JobHandle`；查询 `is_pid_managed(pid)` 时以 `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` 调用 `IsProcessInJob` 对照全部活跃受管 Job Object（查询后关闭句柄）；
       - **Unix**：由常驻监督线程调用 `std::process::Command::new(&spec.executable)`，并在 `pre_exec`（`unsafe` 块遵循异步信号安全规则，仅调用 `setpgid(0, 0)`、对存活探测管道写端清除 `FD_CLOEXEC` 及 Linux `prctl(PR_SET_PDEATHSIG, SIGTERM)`）将子进程置于独立进程组（`pgid == child_pid`）。存活探测匿名管道在父进程创建时原子/立即设置 `FD_CLOEXEC`（Linux 使用 `pipe2(..., O_CLOEXEC)`，macOS 使用 `pipe` + 立即 `fcntl(..., F_SETFD, FD_CLOEXEC)`），防止同进程多线程并发 `spawn` 误继承写端导致 `EOF` 假阻塞；仅目标子进程及自然继承的子孙进程持有写端，父进程仅保留读端并关闭父侧写端；登记活跃 `pgid`；`is_pid_managed(pid)` 调用 `getpgid(pid)` 比对登记列表；
     - `ManagedProcessGroup::terminate_and_wait(timeout: Duration)`：在调用 `child.wait()` 回收组长之前先排空整棵进程树——Windows 显式 `TerminateJobObject` 并显式等待 Job 内进程归零及主进程句柄退出后再关闭句柄；Unix 先向 `-pgid` 发送 `SIGTERM`，随后带 `timeout` 超时读取存活探测管道读端直至收到 `EOF`（组长及全部子孙进程均已退出，彻底规避僵尸组长导致 `kill(-pgid, 0)` 假存活超时）；超时仍未收到 `EOF` 时向 `-pgid` 发送 `SIGKILL` 并再带有限超时（如额外 `2s`）等待探测管道 `EOF`（防止极端子孙进程脱离会话且未关闭写端导致永久挂起；超限则记录并返回 `PlatformError::ProcessTerminationTimeout`）；最后无论正常排空还是强杀超限兜底均安全执行 `wait()` 回收组长句柄并从注册表注销 PGID。
   - `env`：
     - `LoginEnvSnapshot`（内部私有字段存储完整环境键值对，只允许按受控子进程白名单注入，自身 `Debug` 脱敏）；
     - `capture_login_shell_env(timeout: Duration) -> Result<LoginEnvSnapshot, PlatformError>`：Unix 校验 `SHELL` 为已存在可执行绝对路径（否则回退 `/bin/sh`），固定 `stdin(Stdio::null())` 在独立进程组中按平台分派非拼接采样命令启动并纳入超时看门狗（超时直接终止子进程组并返回 `EnvCaptureTimeout`）：
       - Linux：`[shell, "-ilc", "printf '__AURIGA_ENV_START__\\0'; /usr/bin/env -0"]`；
       - macOS：`[shell, "-ilc", "printf '__AURIGA_ENV_START__\\0'; /usr/bin/awk 'BEGIN { for (k in ENVIRON) printf \"%s=%s%c\", k, ENVIRON[k], 0 }'"]`（规避 macOS BSD `/usr/bin/env` 不支持 `-0` 参数的问题，同时保持含换行符环境变量值无损解析）；
       丢弃哨兵标记之前的全部 Shell 初始化输出后按 `\0` 切分解析 `KEY=VALUE` 并剥离本机通道变量（同步更新 `docs/architecture/platform.md` 第 18 行相关描述）；Windows 采集当前进程环境并同样剥离；
     - `PathProbeSummary` 与 `LoginEnvSnapshot::probe_paths(&self, bins: &[&str]) -> PathProbeSummary`：仅导出 `path_entries: Vec<PathBuf>` 与 `binaries: BTreeMap<String, Option<PathBuf>>`，严禁泄露任意环境变量值。
   - `ipc`：
     - `LocalOwnerEndpoint`（Windows 为 `\\.\pipe\auriga-<hash>`；Unix 优先尝试 `$XDG_RUNTIME_DIR/auriga/<hash>.sock`，若 `$XDG_RUNTIME_DIR` 缺失或拼接路径字节数 `>= 104`，自动回退至用户专属短目录 `/tmp/au-<uid>/<hash>.sock`，并在构造/绑定前仅对短路径目标子目录自身——避免向上误判 macOS `/tmp -> /private/tmp` 系统符号链接——校验非符号链接、属主等于 `geteuid()`、强制 `0700` 且实际路径字节数严格 `< 104`）；
     - `LocalOwnerListener::bind(endpoint, registry: Arc<ManagedProcessRegistry>)` 与 `accept() -> Result<LocalOwnerStream, PlatformError>`：
       - Windows：首个管道实例使用 `CreateNamedPipeW` + SDDL 安全描述符（由 `OpenProcessToken` + `GetTokenInformation(TokenUser)` 动态获取当前真实用户 SID 构造 `D:P(A;;GA;;;<USER_SID>)`）+ `FILE_FLAG_FIRST_PIPE_INSTANCE` 防同名抢注；后续受理轮转创建同名等待实例时仅携带 SDDL 安全描述符而不重复传 `FILE_FLAG_FIRST_PIPE_INSTANCE`；调用 `ConnectNamedPipe` 若返回 `0` 且 `GetLastError() == ERROR_PIPE_CONNECTED` 视为客户端抢先连入成功；受理连接后调用 `GetNamedPipeClientProcessId` 取得 `pid`，同时校验客户端进程 `OpenProcessToken` 用户 SID 等于当前用户且 `!registry.is_pid_managed(pid)`；
       - Unix：依托 `0700` 专属父目录隔离，不修改进程全局 `umask`（避免多线程测试竞态），`bind` 后立即对 socket 文件执行 `chmod 0600`；受理连接后，Linux 通过 `getsockopt(SO_PEERCRED)` 取得 `(uid, pid)`，macOS 通过 `getpeereid` 取得 `uid` 及 `getsockopt(SOL_LOCAL, LOCAL_PEERPID)` 取得 `pid`；校验 `uid == geteuid()` 且 `!registry.is_pid_managed(pid)`；核验不通过立即 `drop` 关闭连接并返回 `PeerRejected`。
     - `LocalOwnerStream::connect(endpoint)`：客户端连接并实现 `std::io::Read + std::io::Write` 以便与 `auriga-contract` 长度前缀编解码直接衔接。

### 2. `auriga-contract` 统一帧层、强类型指令与安全失败关闭

1. **枚举未知值兜底与失败关闭（ADR-0007）**：
   - 所有线上枚举追加 `#[serde(other)] Unknown`：`PrimitiveKind`、`AccessScope`、`ClientKind`、`RemotePeerRole`、`DeltaMergeMode`、`AttentionUrgency`、`TimelineItemKind`、`ContractErrorCategory`、新增 `DisconnectReason`（`HostShutdown` / `DeviceRevoked` / `RepairingInvalidated` / `ProtocolIncompatible` / `Unauthorized` / `HeartbeatTimeout` / `Unknown`）、新增 `SubscriptionCloseReason`（`Unsubscribed` / `SessionDeleted` / `Lagged` / `StreamEnded` / `Unknown`）。
   - 安全枚举失败关闭语义：
     - `ClientKind::Unknown`：`is_local_only()` 返回 `false`，且新辅助方法 `is_known_remote()` 同样为 `false`；`TrustGate::admit_local` 与 `TrustGate::admit_remote` 显式拒绝 `ClientKind::Unknown`；`RemoteGateway::admit` 必须先显式拒绝 `!hello.client_kind.is_known_remote()` 及 `RemotePeerRole::Unknown`，杜绝 `Unknown == Unknown` 意外放行；
     - `RemotePeerRole::Unknown`：`RemoteGateway::admit` 与 `HostRemoteBackend` 显式拒绝，不具备任何合法 `AccessScope`；
     - `AccessScope::Unknown`：不授予任何读写、管理或中继能力，仅作为反序列化兼容兜底。

2. **强类型指令与响应契约（ADR-0008）**：
   - **BREAKING**：移除 Stage 0 泛型的 `CommandEnvelope<P>`（及其无约束字符串 `action`）与 `WatchFrame<S>`（统一收口为下述 `ServerFrame::WatchUpdate` + `WatchState`）；保留 `CursorStreamFrame<D>` 承载 `ServerFrame::StreamDelta` 内嵌增量载荷以直接衔接 `auriga-control-plane` 现有的 `IndexedStreamCoalescer`。
   - **线格式命名铁律**：所有枚举的 `type` / `action` / `status` / `kind` / `topic` 判别值与普通枚举变体名采用 `snake_case`，**全部结构体属性字段及枚举变体内嵌结构体的属性字段统一显式使用 `#[serde(rename_all = "camelCase")]`（或枚举标注 `rename_all_fields = "camelCase"`）**，严禁因枚举 `rename_all = "snake_case"` 泄漏 `snake_case` 属性键。
   - **指令联合 `CommandPayload`**（`#[serde(tag = "action", content = "payload", rename_all = "snake_case")]`，每个变体绑定独立的 `#[serde(rename_all = "camelCase")]` 参数结构体，彻底消除无参变体到底省略还是带 `{}` 的歧义）：
     - `HostStatus(EmptyCommandParams)`（线上恒为 `{"action":"host_status","payload":{}}`）
     - `HostShutdown(EmptyCommandParams)`
     - `HostDoctor(EmptyCommandParams)`
     - `SessionCreate(SessionCreateParams)`（`workspace_path: String`, `harness_id: String`, `title: Option<String>`）
     - `SessionPrompt(SessionPromptParams)`（`session_id: String`, `text: String`, `attachment_blob_ids: Vec<String>`）
     - `SessionCancel(SessionCancelParams)`（`session_id: String`）
   - **指令结果联合 `CommandResponse`**（`#[serde(tag = "action", content = "data", rename_all = "snake_case")]`，各变体绑定独立 `#[serde(rename_all = "camelCase")]` 结构体）：
     - `HostStatus(HostStatusSnapshot)`（`node_id: String`, `protocol_version: u32`, `product_version: String`, `active_sessions: u32`, `remote_gateway_enabled: bool`）
     - `HostShutdown(EmptyCommandAck)`（`accepted: bool`）
     - `HostDoctor(HostDoctorSummary)`（`os: String`, `arch: String`, `data_dir_ok: bool`, `path_entries_count: u32`, `keyring_available: bool`）
     - `SessionCreate(SessionCreatedResult)`（`session_id: String`, `#[cfg_attr(test, ts(type = "TimelineGenerationToken"))] generation: TimelineGeneration`）
     - `SessionPrompt(SessionPromptAcceptedResult)`（`session_id: String`, `run_id: String`）
     - `SessionCancel(EmptyCommandAck)`（`accepted: bool`）
   - **`CommandOutcome`**（`#[serde(tag = "status", rename_all = "snake_case", rename_all_fields = "camelCase")]`）：
     - `Ok { response: CommandResponse }`
     - `Err { category: ContractErrorCategory, message: String }`
   - **不再保留无约束泛型的 `CommandEnvelope<P>`**：指令请求与结果统一收口至 `ClientFrame::Command { request_id, command }` 与 `ServerFrame::CommandResult { request_id, outcome }`。

3. **顶层统一帧联合与订阅结构（ADR-0011）**：
   - `StreamResumeCursor`（`#[serde(rename_all = "camelCase")]`）：`{ #[cfg_attr(test, ts(type = "TimelineGenerationToken"))] generation: TimelineGeneration, last_event_seq: u64 }`。
   - `WatchTopic`（`#[serde(rename_all = "snake_case")]`）：`HostStatus` | `PairedDevices` | `SessionsSummary` | `AttentionDigest` | `#[serde(other)] Unknown`。
   - `SubscriptionTarget`（`#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]`）：
     - `Watch { topic: WatchTopic }`
     - `CursorStream { stream_id: String, resume_cursor: Option<StreamResumeCursor> }`
   - `PairedDeviceSummary`（`#[serde(rename_all = "camelCase")]`）：`{ device_id: String, role: RemotePeerRole, revoked: bool, auth_generation: u64 }`；`SessionSummary`（`#[serde(rename_all = "camelCase")]`）：`{ session_id: String, workspace_path: String, harness_id: String, title: Option<String>, #[cfg_attr(test, ts(type = "TimelineGenerationToken"))] generation: TimelineGeneration, is_running: bool, pending_approvals: u32 }`。
   - `WatchState`（`#[serde(tag = "topic", content = "snapshot", rename_all = "snake_case")]`）：`HostStatus(HostStatusSnapshot)` | `PairedDevices(Vec<PairedDeviceSummary>)` | `SessionsSummary(Vec<SessionSummary>)` | `AttentionDigest(Vec<AttentionDigestEnvelope>)`（各内嵌结构体均显式标注 `#[serde(rename_all = "camelCase")]`）。
   - `TimelineDelta`（`#[serde(rename_all = "camelCase")]`）：`{ item_key: String, kind: TimelineItemKind, turn_index: u32, is_complete: bool, text_delta: Option<String> }`。
   - `ClientFrame`（`#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]`，均避免在枚举内混用 `#[serde(flatten)]`）：
     - `Hello { hello: HelloFrame, device_assertion: Option<DeviceAssertion> }`
     - `Command { request_id: String, command: CommandPayload }`
     - `Subscribe { subscription_id: String, target: SubscriptionTarget }`
     - `Unsubscribe { subscription_id: String }`
   - `ServerFrame`（`#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]`）：
     - `Welcome { welcome: WelcomeFrame }`
     - `CommandResult { request_id: String, outcome: CommandOutcome }`
     - `WatchUpdate { subscription_id: String, revision: u64, state: WatchState }`
     - `StreamDelta { subscription_id: String, frame: CursorStreamFrame<TimelineDelta> }`
     - `StreamReset { subscription_id: String, #[cfg_attr(test, ts(type = "TimelineGenerationToken"))] generation: TimelineGeneration }`
     - `StreamLagged { subscription_id: String, notice: StreamLaggedNotice }`
     - `SubscriptionClosed { subscription_id: String, reason: SubscriptionCloseReason }`
     - `Goodbye { reason: DisconnectReason }`

4. **长度前缀同步帧编解码（`crates/contract/src/codec.rs`）**：
   - 将 `serde_json` 由 `crates/contract/Cargo.toml` 的 `[dev-dependencies]` 晋升为 `[dependencies]`（同步更新 `docs/dependencies.md` 表格描述，保持文档唯一权威一致）。
   - 帧线格式：`[4 字节大端无符号长度 L][L 字节 UTF-8 JSON 文本]`。
   - `encode_frame_bytes<T: Serialize>(&T) -> Result<Vec<u8>, FrameCodecError>` 与 `write_frame<W: Write, T: Serialize>(&mut W, &T)`：序列化后若 `len == 0 || len > MAX_CONTROL_FRAME_BYTES` 则拒绝写入并返回 `FrameCodecError::FrameTooLarge` / `EmptyFrame`。
   - `read_frame<R: Read, T: DeserializeOwned>(&mut R) -> Result<T, FrameCodecError>`：先 `read_exact(&mut len_buf)`；解析 `len = u32::from_be_bytes(len_buf) as usize`；**在执行任何 `vec![0u8; len]` 堆内存分配之前**检查 `(1..=MAX_CONTROL_FRAME_BYTES).contains(&len)`，越界立即返回 `FrameCodecError::FrameTooLarge { size: len, limit: MAX_CONTROL_FRAME_BYTES }` 或 `FrameCodecError::EmptyFrame`。

5. **前端 TypeScript 契约与 `SessionTransportPort` 收紧**：
   - 在 `WP2` 中同步更新 `ts_bindings::render()` 并执行 `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract` 更新 `clients/packages/contract-client/src/generated/contract.ts`，保证 `WP2` 自测 `cargo test -p auriga-contract` 全绿不阻塞。
   - 在 `WP3` 中收紧 `clients/packages/contract-client/src/index.ts`：
     - 基于生成的 `CommandPayload` 与 `CommandResponse` 判别联合建立强类型映射（`CommandPayloadByAction<A>` / `CommandResponseByAction<A>`），将 `sendCommand` 收紧为 `<A extends CommandAction>(requestId: string, action: A, payload: CommandPayloadByAction<A>): Promise<CommandResponseByAction<A>>`，移除无约束双泛型；
     - 移除 `WatchFrame<S>` 后，将 `subscribeWatch` 收紧为基于已知 `WatchTopic`（排除 `"unknown"` 的 `KnownWatchTopic`）推导强类型快照的签名：`subscribeWatch<T extends KnownWatchTopic>(topic: T, onUpdate: (frame: { readonly revision: number; readonly state: WatchStateByTopic<T> }) => void): () => void`；
     - 新增独立 `clients/tests/tsconfig.json`（显式设置 `"composite": false`、`"declaration": false`、`"declarationMap": false` 与 `"noEmit": true` 避免继承 `tsconfig.base.json` 触发 `TS5053`，包含 `clients/tests/` 下的 `.ts` 类型测试文件并引用 `@auriga/contract-client`），并在 `clients/package.json` 的 `check` 脚本中追加 `&& tsc --noEmit -p tests/tsconfig.json`，确保 `npm run check:web` 强制覆盖 `sendCommand` 与 `subscribeWatch` 的正向和 `// @ts-expect-error` 负向类型断言，同时绝不污染应用生产 `dist/`。
   - 维护 `crates/contract/tests/fixtures/v1/` 线上消息样本集并在测试期全量回归。

### 3. `cargo-deny` 规则与工作区门禁更新

- 根目录新增 `deny.toml`：
  - `[advisories]`：拒绝已知未处理漏洞；
  - `[licenses]`：严格允许 `MIT`、`Apache-2.0`、`BSD-2-Clause`、`BSD-3-Clause`、`ISC`、`Unicode-3.0`（对齐 `docs/dependencies.md` 第 3 节），明确拒绝 copyleft 与商业受限许可证；
  - `[bans]`：拒绝已知多版本重复冲突（合理使用 `skip` 白名单仅限确实无法合并的传递依赖）；
  - `[sources]`：仅允许 `https://github.com/rust-lang/crates.io-index`（拒绝未知 Git/非官方源）。
- `.github/workflows/ci.yml`：在 `checks` 任务或独立安全扫描步骤接入 `cargo-deny` 检查（可采用官方 `EmbarkStudios/cargo-deny-action@v2` 或锁定版本安装后运行 `cargo-deny check`，不跳过任何检查维度）。
- `crates/host/tests/workspace_dependency_rules.rs`：新增 `("auriga-platform", &[])` 并在 `"auriga-host"` 允许列表中增加 `"auriga-platform"`；同时去掉 `cargo metadata` 命令中的 `--no-deps`（保持 `--offline`）以解析第三方传递依赖图，新增两项机器断言：① `auriga-platform` 与 `auriga-contract` 的传递依赖中禁止出现 `tokio`、`rusqlite`、`tracing`；② 除 `auriga-platform` 外，其余工作区成员禁止直接依赖 `windows-sys` 或 `libc`。
- `commitlint.config.mjs`：`SCOPES` 数组增补 `"platform"`。

## Risks / Trade-offs

- **[Unix PID/PGID 回收时序竞态与线程级 `PR_SET_PDEATHSIG` 误杀风险]** → 存活探测管道在父侧创建时立即设置 `FD_CLOEXEC`，仅在目标子进程 `pre_exec` 单线程阶段清除写端 `FD_CLOEXEC`，避免同进程并发 `spawn` 误继承写端造成 `EOF` 假阻塞；`SIGKILL` 后对 `EOF` 排空附加有限超时兜底；明确仅由常驻监督线程调用进程拉起接口，严禁从可回收临时工作线程拉起受管进程；最终确认进程树退出或兜底超时后再 `child.wait()` 并注销 PGID。
- **[Unix 登录 Shell 含交互阻塞命令或非标准输出导致环境变量采集挂起/污染]** → 在独立进程组中按平台分派哨兵 + 无损 NUL 采样（Linux `/usr/bin/env -0`、macOS `/usr/bin/awk` 遍历 `ENVIRON`），固定 `stdin(Stdio::null())` 并限制严格超时（如 `2s`），超时后强杀 `-pgid`；仅提取合法 `KEY=VALUE` 行并剥离本机通道线索变量，不把任何 Shell 报错或密钥原文暴露到 `PathProbeSummary` 或 `PlatformError`。
- **[Windows Named Pipe DACL 与当前进程 SID 获取在 CI Runner 上因权限差异失败]** → 使用 `OpenProcessToken` + `GetTokenInformation(TokenUser)` 动态读取当前真实用户 SID 并以 `ConvertSidToStringSidW` 构造精确 SDDL，不硬编码本地用户名或测试 SID。
- **[`serde(flatten)` 与 `ts-rs` 在枚举带载荷变体上的 TypeScript 导出差异]** → 优先保持枚举内聚元组/命名字段结构避免在带 tag 枚举内嵌套 flatten 导致 `ts-rs` 报错或前后端 JSON 歧义，在 WP2/WP3 阶段由 `cargo test -p auriga-contract` 与 `tsc --build` 双重验证线上 JSON 与 TS 类型严格对齐。
- **[`cargo-deny` 初次接入可能遇到系统传递依赖（如 `windows-sys` 子包或 `unicode-*`）的多版本/特殊许可证提示]** → 在 WP4 阶段实际对完整 `Cargo.lock` 运行 `cargo-deny check`，若属合法宽松许可（如 `Unicode-3.0`）核对 `docs/dependencies.md` 第 3 节确认合规后配置，否则优先升级/精简特性避免放宽红线。

## Migration Plan

本项目尚处于首个正式版本发布前（`PROTOCOL_VERSION = 1`，ADR-0007 / ADR-0014），无线上存量用户数据与外部运行节点需要迁移；本次对 `CommandEnvelope` 的强类型重构随 TypeScript 契约文件与 v1 线上消息样本同步提交，确保仓库内全端同版本编译一致。
