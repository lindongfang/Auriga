# Design

## Context

本变更处于 Milestone 1 第二阶段（M1-2），承接 M1-1（`2026-12-02-m1-platform-and-contract`）已交付的 `auriga-platform` 系统原语与 `auriga-contract` 统一帧层契约。动机与成功判据详见 [proposal.md](proposal.md)，全局架构边界见 `docs/architecture/{modules,platform,protocol,security,operations}.md`。

当前仓库核心现状与直接约束：
1. `crates/platform/src/process.rs` 的 `SpawnedManagedProcess` 仅暴露 `stdout` 与 `stderr`，`ManagedProcessRegistry::spawn_captured` 显式拒绝 `stdin: ProcessStdio::Piped`；
2. `crates/host/tests/workspace_dependency_rules.rs` 尚保留 `auriga-harness-driver -> auriga-contract` 过渡依赖；
3. `crates/harness-driver` 与 `crates/transcript` 仍为无运行时依赖的占位骨架；
4. `crates/control-plane/src/ports/control_store.rs` 仅有 `readiness()` 探针方法，尚未定义工作区与会话持久化端口契约及内存替身，`crates/host` 尚未接入 `rusqlite` 或 `tokio`。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-platform` 安全补齐受管进程 `stdin: ProcessStdio::Piped`（Windows 句柄白名单与 Unix `FD_CLOEXEC` 隔离），保持其零工作区依赖与零异步耦合。
- 在 `auriga-harness-driver` 移除 `auriga-contract` 过渡依赖并落地标准 ACP（v1/v2）JSON-RPC stdio 引擎，借助常驻进程拉起监督线程与专用轻量 I/O 线程安全桥接三平台管道、防单行 OOM 与保真未知扩展/大数词法。
- 在 `auriga-transcript` 基于 `rusqlite`（`bundled`）落地物理分置的本地 `transcript.db` 与 `blobs/` 存储，实现专用单写线程时间窗合并、过载零阻塞 `has_write_gap` 降级、会话级 `active_dirty_sessions` 脏表、只读分页及硬删除增量回收。
- 在 `auriga-control-plane` 扩展类型化 `ControlStore` 端口与 `InMemoryControlStore`，在 `auriga-host` 落地 `SqliteControlStore`（`locking_mode = EXCLUSIVE`、单写线程、在线备份只前进迁移、高版本零字节触碰拒启）与 `HostSnapshotRecoveryAdapter`，并同步收紧 `workspace_dependency_rules.rs` 与 `docs/dependencies.md`。

**Non-Goals:**
- 不增设 `auriga-control-plane::app` 层或 `SessionActor` 异步事件循环（M1-3）。
- 不实现 `auri daemon` / `auri doctor` CLI 子命令、本机 Owner 异步服务端循环、进程内协议测试客户端或真实 Codex CLI L6 验收（M1-3）。
- 不实现 `session_subagents` 侧表、多端共享排队/并发审批或 `auri backup`（M2）。
- 不涉及密钥环 / TPM / `p256` / `rustls` 远程网关或 Tauri 前端（M3/M4）。

## Decisions

### 1. `auriga-platform` 受管进程 `stdin: ProcessStdio::Piped` 原语冻结

为确保三平台严格遵守“禁止继承无关句柄/FD”与“父侧关闭写端立即向子进程投递 EOF”：
1. **结构扩展（`crates/platform/src/process.rs`）**：
   - `SpawnedManagedProcess` 新增公开字段 `pub stdin: Option<File>`（当 `spec.stdin == ProcessStdio::Piped` 时返回 `Some(write_end)`，其余模式为 `None`）；
   - 移除 `spawn_captured` 中对 `ProcessStdio::Piped` 的拦截。
2. **Windows 管道创建与句柄白名单**：
   - 新增 `create_windows_inheritable_stdin_pipe() -> Result<(OwnedWindowsHandle, File), PlatformError>`：先以 `bInheritHandle = FALSE` 调用 `CreatePipe(&raw mut read_raw, &raw mut write_raw, &raw const sa, 0)`；
   - 仅对**子进程读端 `read_raw`** 调用 `SetHandleInformation(read_raw, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)`，父侧写端 `write_raw` 保持不可继承并封装为 `File` 返回；
   - 将 `read_raw` 放入 `temp_handles` 与 `whitelist`（`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`）并赋给 `si.StartupInfo.hStdInput`；
   - `CreateProcessW` 返回后先 `drop(attr_guard)` 再 `drop(stdio)`，确保父进程内 `read_raw` 副本立即关闭。此后若父进程再关闭持有的 `stdin: File`，子进程读端立即收到 EOF（`ERROR_BROKEN_PIPE` / 读字节数为 `0`）。
3. **Unix 管道创建与所有权移交**：
   - `std::process::Command::stdin(Stdio::piped())` 在 Rust 标准库内自动带有 `FD_CLOEXEC`（对父侧写端），且子进程接管读端为 fd `0`；
   - `spawn()` 成功后 `let stdin_file = child.stdin.take().map(|inn| unsafe { File::from_raw_fd(inn.into_raw_fd()) });`（与现有 `stdout_file` / `stderr_file` 完全对称）；父侧 drop `stdin_file` 即关闭唯一写端，向子进程投递 EOF。
4. **保持纯同步边界**：`auriga-platform` 绝不引入 `tokio`，所有句柄均为标准 `std::fs::File`。

### 2. `auriga-harness-driver` 线程模型、ACP 线协议与解耦设计

1. **移除 `auriga-contract` 过渡依赖与第三方最小特性**：
   - `crates/harness-driver/Cargo.toml` 移除 `auriga-contract`，改为依赖 `auriga-platform`、`tokio`（`features = ["rt", "sync", "time", "macros"]`）、`tokio-util`（`features = ["rt"]`）、`serde`（`workspace = true`）、`serde_json`（`workspace = true`，同时在根 `Cargo.toml` 启用 `raw_value` 特性以支持 `&RawValue`/`Box<RawValue>`）。
   - 更新 `crates/host/tests/workspace_dependency_rules.rs`：同步将 `RULES` 更新为 `("auriga-harness-driver", &["auriga-platform"])` 与 `("auriga-transcript", &["auriga-contract", "auriga-platform"])`，并新增断言 `closure(&graphs.workspace_direct, "auriga-harness-driver") == BTreeSet::from(["auriga-platform".to_owned()])`（彻底不含 `auriga-contract`）。
2. **解决两大底层运行时陷阱（常驻监督线程 + 专用同步管道 I/O 线程 + 无死锁取消唤醒）**：
   - **常驻进程拉起监督线程（Linux `PR_SET_PDEATHSIG` 铁律）**：`auriga-harness-driver` 内部维护进程级惰性初始化的唯一常驻后台线程 `auriga-proc-spawner`（永不销毁的 `std::thread::Builder::new().name("auriga-proc-spawner".into())`），所有 `ManagedProcessRegistry::spawn_captured` 请求均经有界通道投递至该常驻线程执行并通过 `tokio::sync::oneshot` 返回句柄，彻底规避 `tokio::task::spawn_blocking` 临时工作线程空闲退出触发 Linux `PR_SET_PDEATHSIG(SIGTERM)` 误杀受管 Harness 的风险。
   - **专用同步管道 I/O 线程（Windows 匿名管道非重叠 I/O 兼容与防 `join()` 死锁）**：Windows 匿名管道不支持 Tokio IOCP 异步重叠 `tokio::fs::File` 且直接放进 Tokio worker 会阻塞调度器。每条 `AcpConnection` 在建立后启动三个受监督轻量 OS 线程，所有跨线程唤醒均响应显式关闭信号（**严禁**依赖外部 `Sender` 全部 drop 才退出，也**严禁**在满队列阻塞且不响应取消）：
     1. `acp-stdin-writer`：采用“带 `closed: bool` 状态位的 `Arc<(Mutex<VecDeque<Vec<u8>>>, Condvar)>` 有界队列（容量如 `256`）”（或 `tokio::sync::mpsc` + 独立写线程 `select!` 取消），异步调用方通过 `tokio::sync::mpsc` / 通知机制非阻塞入队；`shutdown()` 立即将 `closed = true` 并调用 `condvar.notify_all()` 唤醒写线程（即使仍有在途 `Arc<AcpConnection>` 或异步任务持有写句柄也能立即停止写入），写线程排空或中止后退出并 `drop(stdin)` 立即投递 EOF；
     2. `acp-stdout-reader`：从 `stdout: File` 按固定 `16 KiB` 块调用 `Read::read` 手工扫描 `\n` 换行边界（**严禁使用 `BufRead::read_line`**），每行累计字节上限 **`MAX_ACP_LINE_BYTES: usize = 4 * 1024 * 1024`（4 MiB）**。一旦单行未见 `\n` 即超过 `4 MiB`，立即丢弃缓冲、向下行监听发送 `AcpDriverError::LineTooLarge { limit: MAX_ACP_LINE_BYTES }` 并退出读取循环，从根源阻断恶意或异常超长行诱导 OOM；向异步消费者推送 `session/update` 或 `session/request_permission` 时，采用 `try_send` / 带 `CancellationToken` 响应的异步发送（队列满或已取消时立即退出或触发流控制而非在 `blocking_send` 上永久挂死阻碍 `join()`）；
     3. `acp-stderr-reader`：逐块读取 `stderr: File` 并仅保留末尾有界环形脱敏字节摘要（如最近 `4 KiB`，过滤控制字符并绝不原样转储至正常业务结果），用于进程异常退出的错误定位。
   - **确定性关闭顺序**：`AcpConnection::shutdown(grace_timeout)` 顺序执行：① 触发内部 `CancellationToken` 并显式关闭 `stdin` 队列唤醒 `acp-stdin-writer` 使 `stdin` 写端 `drop` 投递 EOF（在 Windows/Unix 下子进程挂起未退出时，`stdout`/`stderr` 读取线程先进入第 ②~③ 步回收子进程以打断阻塞 `read`，绝不在子进程存活时提前卡死 `join` 读线程！）；② 在 `grace_timeout` 内轮询等待进程组自然退出（`wait_timeout`）；③ 未退出则执行 `group.terminate_and_wait(force_timeout)` 强杀整棵受管进程树（同步关闭子进程全部 `stdout`/`stderr` 写端使读线程立即收到 EOF 退出）；④ `join` 全部 3 个 I/O 线程确保句柄与线程完全回收，不留孤儿。
3. **ACP JSON-RPC 2.0 协议模型与未知/大数保真（禁用 `#[serde(flatten)]`）**：
   - **严格禁用 `#[serde(flatten)]` 与内部 `#[serde(tag)]` 混合 `Box<RawValue>`**：在 `serde` + `serde_json` 中，`#[serde(flatten)]` 会把对象缓冲至内部 `Content` 枚举从而绕过 `RawValue` 反序列化钩子，导致运行期报 `invalid type: newtype struct` 错误；而普通 `serde_json::Value`（未开启 `arbitrary_precision`）会将超 `2^53` 大整数舍入为 `f64`。因此所有包含 `extra: BTreeMap<String, Box<RawValue>>` 或 `Box<RawValue>` 字段的 ACP 协议结构（`InitializeParams`/`Result`、`SessionNewParams`/`Result`、`SessionResumeParams`/`LoadParams`、`SessionPromptParams`/`Result`、`AcpUpdateEvent`、`AcpPermissionRequest`、`AcpPermissionResponse`）**一律通过基于 `serde::de::Visitor::visit_map` + `SerializeMap` 的统一辅助宏/函数手写编解码**：已知键直接反序列化为强类型字段，未知键直接 `map.next_value::<Box<RawValue>>()` 收入 `extra` map，原始大整数字面量与嵌套未知扩展对象 100% 零失真保真；
   - 请求与通知：JSON-RPC 2.0（`jsonrpc: "2.0"`, `id`, `method`, `params` / `result` / `error`）；
   - `AcpProtocolGeneration`：`V2`（协议标识版本 `2`）与 `V1`（协议标识版本 `1`）；`initialize` 握手优先携带 `protocolVersion: 2`（以及客户端能力声明），若对端响应支持 `v2` 则锁定 `V2`，若回退返回 `v1`（或整数 `1`）则协商为 `V1`，若返回未知/低于最低支持版本或握手返回错误，立即关闭连接、回收子进程并返回 `AcpDriverError::ProtocolIncompatible`；
   - 会话调度方法契约：
     - `session/new`（`cwd`、`extra: BTreeMap<String, Box<RawValue>>`）→ `SessionCreated { session_id, extra }`；
     - `session/resume` / `session/load`（`session_id`、`cwd`、`extra`）→ 支持成功恢复与加载后继续 `session/prompt`；若 JSON-RPC 返回 `-32601`（Method not found）或能力未声明，精确映射为 `AcpDriverError::CapabilityUnsupported { capability }`，绝不静默成功；
     - `session/prompt`（`session_id`、`prompt` 内容块、`extra`）→ 返回 `PromptOutcome`（含 `stop_reason` 与保留原始字段的 `extra`），运行期间持续将对端发来的 `session/update` 通知解析交付为 `AcpUpdateEvent`；
     - `session/cancel`（`session_id`）→ 发送取消通知/请求；
     - 双向**反向权限审批回调**（Harness → 宿主 `session/request_permission`）：解析出 JSON-RPC `id`、`session_id`、`tool_call: Box<RawValue>`、`options: Vec<Box<RawValue>>` 与 `extra: BTreeMap<String, Box<RawValue>>`，经注册的异步审批回调/通道交给调用方，收到 `AcpPermissionDecision`（例如原样透传选定 `option_id: Box<RawValue>` 或 `cancelled` 结果）后按原 JSON-RPC `id` 回写响应。
   - **请求多路复用与超时/取消语义**：维护待决请求映射 `HashMap<u64, oneshot::Sender<Result<Box<RawValue>, JsonRpcError>>>`；任意请求支持 `tokio::time::timeout`（超时后清理待决槽位避免泄漏）；连接断开或进程崩溃时，立刻唤醒所有在途 `oneshot` 返回 `AcpDriverError::TransportClosed`（不伪造成功）。
   - **严格脱敏 `AcpDriverError`**：`Display` 与 `Debug` 严禁包含提示词、工具输入输出或环境变量正文；stderr 仅输出脱敏状态码或有界末行错误摘要。
4. **确定性 Mock ACP 测试架构**：
   - 在 `crates/harness-driver/tests/acp_driver_integration.rs` 中仿照 `auriga-platform` 自调用测试二进制的模式（通过专有环境变量 `AURIGA_TEST_ACP_MOCK_MODE` 触发测试二进制自身进入同步 stdio JSON-RPC 2.0 模拟 Harness 模式，无需额外发行二进制）：
     - 支持模式：`v2_full`（v2 协商 + `session/new` + `session/update` 流式分片 + 反向 `session/request_permission` + 未知字段与 `900719925474099312345` 超大整数原样回显）、`v1_fallback`、`unsupported_version`、`missing_capability`、`hang_with_grandchild`（派生孙进程并忽略 stdin EOF，验证整树强杀）、`oversized_line`（输出超过 `4 MiB` 无换行载荷触发 `LineTooLarge`）与 `hang_request`（触发请求超时）。

### 3. `auriga-transcript` SQLite Schema、写入合并与 `Blob` 契约

1. **依赖边界**：`crates/transcript/Cargo.toml` 仅依赖 `auriga-contract`、`auriga-platform`、`rusqlite`（`default-features = false, features = ["bundled"]`）、`serde`、`serde_json`、`sha2`；严禁引入 `tokio`（仅用标准库专用系统写线程）或 `auriga-control-plane`。
2. **`transcript.db` Schema（`CURRENT_SCHEMA_VERSION = 1`）与打开策略**：
   - 打开已有非空文件时，**在执行任何建表、`journal_mode` 切换或写语句前**先以 `OpenFlags::SQLITE_OPEN_READ_ONLY` 只读检查 `PRAGMA user_version`：若 `user_version > 1`，立即关闭连接并返回 `TranscriptError::IncompatibleNewerSchema { found, supported: 1 }`，确保高版本库零字节改动、不抹除历史；
   - 初始化/建表顺序（`PRAGMA auto_vacuum = INCREMENTAL` 必须在创建第一张表前设置方生效）：
     ```sql
     PRAGMA auto_vacuum = INCREMENTAL;
     PRAGMA journal_mode = WAL;
     PRAGMA synchronous = NORMAL;
     PRAGMA foreign_keys = ON;
     PRAGMA busy_timeout = 5000;
     ```
   - 核心表结构（冻结字段）：
     ```sql
     CREATE TABLE IF NOT EXISTS transcript_sessions (
       root_session_id TEXT PRIMARY KEY,
       generation      TEXT NOT NULL,
       last_event_seq  INTEGER NOT NULL,
       has_write_gap   INTEGER NOT NULL DEFAULT 0,
       updated_at_ms   INTEGER NOT NULL
     );

     CREATE TABLE IF NOT EXISTS transcript_events (
       root_session_id TEXT NOT NULL,
       generation      TEXT NOT NULL,
       anchor_seq      INTEGER NOT NULL,
       event_seq       INTEGER NOT NULL,
       turn_index      INTEGER NOT NULL,
       item_kind       TEXT NOT NULL,
       merge_mode      TEXT NOT NULL,
       is_complete     INTEGER NOT NULL DEFAULT 0,
       payload_json    TEXT NOT NULL,
       PRIMARY KEY (root_session_id, generation, anchor_seq)
     );

     CREATE INDEX IF NOT EXISTS idx_transcript_events_session_seq
       ON transcript_events (root_session_id, generation, event_seq);

     CREATE INDEX IF NOT EXISTS idx_transcript_events_turn
       ON transcript_events (root_session_id, generation, turn_index, anchor_seq);

     CREATE TABLE IF NOT EXISTS active_dirty_sessions (
       root_session_id TEXT PRIMARY KEY,
       marked_at_ms    INTEGER NOT NULL
     );

     CREATE TABLE IF NOT EXISTS blobs (
       blob_id         TEXT PRIMARY KEY,
       root_session_id TEXT,
       media_type      TEXT NOT NULL,
       byte_len        INTEGER NOT NULL,
       sha256_hex      TEXT NOT NULL,
       is_ephemeral    INTEGER NOT NULL DEFAULT 0,
       expires_at_ms   INTEGER,
       created_at_ms   INTEGER NOT NULL
     );

     CREATE INDEX IF NOT EXISTS idx_blobs_session
       ON blobs (root_session_id);
     CREATE INDEX IF NOT EXISTS idx_blobs_ephemeral_expiry
       ON blobs (is_ephemeral, expires_at_ms);
     ```
3. **专用单写线程、时间窗合并与零阻塞缺口降级**：
   - `TranscriptStoreConfig`：配置 `queue_capacity`（默认 `1024`，测试可设为小值如 `2` 复现背压）、`flush_window`（默认 `50 ms`）、`max_batch_size`（默认 `64`）与测试故障注入选项（仅 `#[cfg(test)]` 或通过只读/不可写目录与显式配置构造的模拟失败）；
   - `TranscriptStore` 内部持有独立系统写线程 `auriga-transcript-writer` 接收有界 `mpsc::SyncSender<WriteCommand>`：
     - `AppendDelta(TranscriptDeltaEntry)`：调用方使用 `try_send` 非阻塞投递；一旦返回 `TrySendError::Full` 或 `Disconnected`，立即更新内存 `Arc<Mutex<HashMap<String, bool>>>` 缺口标记（并异步或尽力尝试标记写入缺口），**直接返回 `Ok(WriteAcceptance::DroppedWithWriteGap)` 绝不阻塞上游**；
     - 窗口合并算法：写线程收到首条增量后在 `flush_window`（或累积达 `max_batch_size`）内批量吸收队列消息；在内存批表按 `(root_session_id, generation, anchor_seq)` 合并：
       - 若批内该锚点尚无待写记录：直接插入（保留 `merge_mode` 与 `payload_json`）；
       - 若批内已有待写记录且新事件为 `DeltaMergeMode::Append`：将新文本内容顺序拼接到旧文本上，更新 `event_seq` 与 `is_complete`；若已有记录已经是 `DeltaMergeMode::Replace`，合并结果**必须粘滞保持 `DeltaMergeMode::Replace`**（与 `IndexedStreamCoalescer` 语义完全对齐）；
       - 若新事件为 `DeltaMergeMode::Replace`：直接覆盖载荷与 `merge_mode = Replace` 并更新 `event_seq`；
       - **跨代事件处理**：若同会话在库中或批中出现不同 `generation`，落盘时以新 `generation` 与最新水位覆盖 `transcript_sessions`，且写入 `transcript_events` 按 `(root_session_id, generation, anchor_seq)` 主键隔离不误覆盖旧代（或者在标准重放换代显式清理）；
     - 跨批次写库合并规则：在单事务内先查询 `(root_session_id, generation, anchor_seq)` 已有行：
       - 若库内尚无该行：直接插入；
       - 若新事件为 `DeltaMergeMode::Replace`：直接覆盖载荷与 `merge_mode = Replace` 并更新 `event_seq` / `is_complete`；
       - 若新事件为 `DeltaMergeMode::Append`：在 Rust 侧按载荷结构将新文本顺序追加拼接到库内已有载荷正文末尾（绝不覆盖已有正文），且遵循粘滞语义：**若库内原行已是 `DeltaMergeMode::Replace`，写回时必须继续保持 `DeltaMergeMode::Replace`，否则保持 `DeltaMergeMode::Append`**（确保无论是 `Append+Append` 还是 `Replace+Append` 跨批合并均不丢字且粘滞一致）；
     - 落盘事务若因 I/O 错误或注入的测试写失败（`fail_next_write` 测试故障点）失败：捕获错误记录内存会话级 `has_write_gap = true`（若连接仍可用则尽力将 `has_write_gap = 1` 写入会话表），不 panic、不阻塞后续操作；且同一代际内**禁止**由后续正常写操作将内存或库内的 `has_write_gap = true` 覆写回 `false`（仅换入新 `generation` 时重置缺口标记）；
   - **脏表与恢复水位查询（`recovery_state(&self, root_session_id)`）**：
     - `mark_session_active(root_session_id)`：通过有界通道同步或立即落入 `active_dirty_sessions`；
     - `flush_session_clean(root_session_id)` & `shutdown()`：排空当前会话/全部内存待写缓冲并落盘，同时把内存状态中已标记 `has_write_gap = true` 的会话同步持久化 `transcript_sessions.has_write_gap = 1`（即使其之前因队满整条被丢弃而从未进批表也要保证 `has_write_gap = 1` 落盘，防止停机重启后缺口丢失），随后在同一事务内从 `active_dirty_sessions` 删除对应会话行并提交；`shutdown()` 额外关闭通道并 `join()` 写线程；
     - 只读查询接口（使用独立只读短连接配合 `WAL` 快照读，不阻塞写线程，且严禁拉起任何进程）：
       - `recovery_snapshot(root_session_id) -> Result<TranscriptRecoverySnapshot, TranscriptError>`：读取 `transcript_sessions`（解码 `TimelineGeneration::decode_token`，结合 `has_write_gap` 与内存态 gap 标记汇总 `has_write_gap`）及 `active_dirty_sessions` 是否存在该会话；
       - `query_turns_page(root_session_id, generation, direction, cursor_turn, limit)`：支持 `TurnPageDirection::BackwardFromLatest` 与 `ForwardFromFirst`，返回按序排列的结构化条目（零进程启动）。
4. **`Blob` 安全存储与按会话硬删除空间回收**：
   - `validate_blob_id(blob_id: &str)`：仅允许长度 `16..=64` 的 `[a-z0-9-]` 字符集（如 `b-<uuid/sha256hex>`），严格拒绝 `.`、`..`、`/`、`\`、`:`、空字节与任何路径分隔符，从源头杜绝路径穿越；
   - 写入：`put_blob(root_session_id, media_type, bytes, ephemeral_ttl)` 计算 `sha256` 十六进制摘要，先写入 `blobs/.tmp-<boot/counter>-<rand>` 并执行 `file.sync_all()`，再原子 `fs::rename` 至最终安全路径（如 `blobs/<first2>/<blob_id>`），并在 `blobs` 表同事务登记；失败自动清理临时文件；
   - 读取：`read_blob_range(blob_id, offset, max_len)` 打开目标文件 `seek` + 精确上限读取并核验元信息；
   - 清理：
     - `purge_expired_ephemeral_blobs(now_ms)`：查出 `is_ephemeral = 1 AND expires_at_ms <= now_ms` 的 `blob_id`，删表并删磁盘文件；清理孤儿 `.tmp-*` 时通过写锁互斥（或仅清理修改时间早于安全宽限阈值的 `.tmp-*`，防止误删并发在途上传临时文件）；
     - `delete_session_hard(root_session_id)`：先排空批缓冲，在单事务删除该会话在 `transcript_events`、`transcript_sessions`、`active_dirty_sessions` 与 `blobs` 的全部记录，随后删除对应磁盘 `Blob` 文件，并执行 `PRAGMA incremental_vacuum` 归还空闲页。

### 4. `auriga-control-plane` 端口扩展与 `auriga-host` 双轨装配

1. **扩展 `crates/control-plane/src/ports/control_store.rs`（零 SQLite 依赖）**：
   - 保持既有 `StoreReadiness` 与 `ControlStore::readiness()` 兼容；
   - 新增领域记录结构与错误类型：
     - `WorkspaceRecord { workspace_id: String, canonical_path: String, display_name: String, created_at_ms: i64 }`
     - `SessionRecord { session_id: String, workspace_id: String, harness_id: String, native_session_id: Option<String>, title: Option<String>, archived: bool, created_at_ms: i64, updated_at_ms: i64 }`
     - `ControlStoreError`（`AlreadyExists`、`NotFound`、`InvalidInput`、`Unavailable`），统一实现 `From<ControlStoreError> for ContractErrorCategory`；
   - 扩展 `ControlStore` trait：
     - `register_workspace(&self, record: WorkspaceRecord) -> Result<WorkspaceRecord, ControlStoreError>`（按 `canonical_path` 唯一幂等或规范化冲突校验）；
     - `get_workspace(&self, workspace_id: &str) -> Result<Option<WorkspaceRecord>, ControlStoreError>`；
     - `list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError>`；
     - `create_session(&self, record: SessionRecord) -> Result<SessionRecord, ControlStoreError>`；
     - `get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, ControlStoreError>`；
     - `list_sessions(&self, include_archived: bool) -> Result<Vec<SessionRecord>, ControlStoreError>`；
     - `update_session_title(&self, session_id: &str, title: Option<String>, updated_at_ms: i64) -> Result<SessionRecord, ControlStoreError>`。
   - 在 `crates/control-plane/src/ports/control_store.rs`（或子模块）提供线程安全的纯内存参考实现 `InMemoryControlStore`（内部使用 `std::sync::Mutex`），供控制面及上层确定性测试使用。
2. **`auriga-host` 实现 `SqliteControlStore`（`crates/host/src/control_store.rs`）**：
   - **高版本零触碰打开检查（严格排序）**：
     1. 若 `control_db` 文件已存在且非空，首先以 `OpenFlags::SQLITE_OPEN_READ_ONLY` 打开，先执行 `PRAGMA busy_timeout = 0;` 后读取 `PRAGMA user_version`；若 `version > CURRENT_CONTROL_SCHEMA_VERSION`（当前定为 `1`），**立即关闭连接并返回 `ControlStoreInitError::IncompatibleNewerSchema`**，严禁在只读拒绝前设置 `WAL` 或任何写操作，保证原文件字节级零改动！
     2. 若未触发拒启，在专用系统写线程 `auriga-control-writer` 中以读写创建模式打开并**第一时间**配置锁与超时顺序：
        ```sql
        PRAGMA busy_timeout = 0; -- 先于 locking_mode 与 journal_mode 设置，确保争用立即报错而非默认等待 5s
        PRAGMA locking_mode = EXCLUSIVE;
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = FULL;
        PRAGMA foreign_keys = ON;
        ```
        并立即执行真实写事务 `BEGIN EXCLUSIVE; COMMIT;` 激活并持有 SQLite 的持久化 `EXCLUSIVE` 操作系统文件锁（绝不依赖空操作建表或只读语句，因为 WAL 模式下读或空操作只持 `SHARED` 锁而无法立即拦截并发写），确保外部并发连接在宿主存活期间任何写入均被立即拒绝；
   - **只前进版本化迁移框架**：
     - 当 `0 < existing_version < CURRENT_CONTROL_SCHEMA_VERSION` 时：先在同目录 `backups/`（或 `control.db.bak.<ts>`）使用 `rusqlite::backup::Backup::new(&conn, &mut dst_conn)` 执行在线备份，并按时间保留最近有界份数（默认 `5` 份）；
     - 随后在 `BEGIN IMMEDIATE` 单事务内按版本号逐级执行迁移 SQL 并更新 `PRAGMA user_version`；任何步骤失败自动回滚（绝不提交半吊子变更）、完整保留备份文件并返回 `ControlStoreInitError::MigrationFailed` 拒绝启动；
     - `control.db` 核心表结构（`user_version = 1`）：
       ```sql
       CREATE TABLE IF NOT EXISTS workspaces (
         workspace_id   TEXT PRIMARY KEY,
         canonical_path TEXT NOT NULL UNIQUE,
         display_name   TEXT NOT NULL,
         created_at_ms  INTEGER NOT NULL
       );

       CREATE TABLE IF NOT EXISTS sessions (
         session_id        TEXT PRIMARY KEY,
         workspace_id      TEXT NOT NULL REFERENCES workspaces(workspace_id) ON DELETE RESTRICT,
         harness_id        TEXT NOT NULL,
         native_session_id TEXT,
         title             TEXT,
         archived          INTEGER NOT NULL DEFAULT 0,
         created_at_ms     INTEGER NOT NULL,
         updated_at_ms     INTEGER NOT NULL
       );

       CREATE INDEX IF NOT EXISTS idx_sessions_workspace
         ON sessions (workspace_id, updated_at_ms DESC);
       ```
     - 为保证在首个正式版前也能真实测试“旧版本 → 在线备份 → 迁移成功 / 失败回滚”，`SqliteControlStore` 内部提供可注入测试迁移钩子（`#[cfg(test)]` 或受控迁移注册表参数 `open_with_migrations`），使得测试无需等待未来发布 v2 即可在 M1-2 真实验证全量升级、失败回滚与高版本零触碰分支；
   - **有界单写线程与有序关闭**：`SqliteControlStore` 持有有界 `SyncSender<ControlDbRequest>`（默认容量 `256`）与 `Option<JoinHandle<()>>`；`shutdown()` 发送停机指令排空在途请求并 `join()` 写线程，保证关闭连接与释放 `EXCLUSIVE` 锁后再返回。
3. **`auriga-host` 实现 `HostSnapshotRecoveryAdapter`**：
   - 适配 `Arc<TranscriptStore>` 实现 `auriga_control_plane::ports::snapshot::SnapshotRecoverySource`；
   - 当 `TranscriptStore::recovery_snapshot(root_session_id)` 返回 `Ok(snap)` 时映射为精确的 `SnapshotRecoveryState`（`SnapshotWatermark::continuous` 或 `with_write_gap` + `SessionDirtyState`）；一旦返回任何 `Err(...)` 或遇到未知/损坏异常，**绝不阻塞、绝不 panic**，记录脱敏警告并返回 `SnapshotRecoveryState::unavailable()`。

### 5. 依赖合规与 `deny.toml` 多版本协调

- 根 `Cargo.toml` 统一管理新增共享依赖：`tokio = "1"`、`tokio-util = "0.7"`、`rusqlite = { version = "...", default-features = false, features = ["bundled", "backup"] }`（显式启用 `"backup"` 以支撑 `rusqlite::backup::Backup` 在线备份）、`sha2 = "0.10"`（按 `crates.io` 最新兼容小版本锁入 `Cargo.lock`），`serde_json` 启用 `features = ["std", "raw_value"]`。
- 在 WP4 锁入 `Cargo.lock` 后验证 `cargo deny check`（重点关注 `deny.toml` 的 `multiple-versions = "deny"` 是否因 `tokio`/`windows-sys` 或 `rusqlite` 触发多版本传递依赖）；若存在第三方生态无法避免的传递同包异版本（仅限上游生态未统一场景，绝不放宽 `licenses` 或 `advisories`），按 `deny.toml` `[bans] skip` 记录最小必要豁免并同步说明。
- 同步更新 `docs/dependencies.md` 第 2.1 / 2.2 节实际启用状态与说明。

## Risks / Trade-offs

- **[Windows 匿名管道不支持 IOCP 与异步阻塞风险]** → 采用专用轻量同步 I/O 线程（每条活跃 ACP 连接 3 个受控线程）+ 有界通道桥接 `tokio`，不在 `tokio` worker 执行同步管道 `read`/`write`，关闭时先 drop `stdin` 写端并确定性 `join` 全部线程。
- **[Linux `PR_SET_PDEATHSIG` 绑创建线程导致临时线程池退出误杀子进程]** → 全部长生命周期受管 Harness 进程统一经单一常驻线程 `auriga-proc-spawner` 拉起，禁止从 `tokio::task::spawn_blocking` 直接 `spawn`。
- **[ACP 大报文或无换行恶意流诱导 OOM]** → `acp-stdout-reader` 采用固定 `16 KiB` 块读取与 `MAX_ACP_LINE_BYTES = 4 MiB` 硬上限拦截，超限立即中止连接，严禁无界 `read_line`。
- **[`transcript.db` 跨批 `Append` 误覆盖导致对话丢字]** → 批量窗口内部按 `(root_session_id, generation, anchor_seq)` 合并并保证 `Replace` 粘滞；落库时若目标锚点已存在记录，同事务按 `merge_mode` 顺序追加或覆盖，不直接无脑覆写已有 `Append` 文本。
- **[`control.db` 高版本检查误触发 SQLite 文件头改写（如设置 WAL）]** → 强制先以 `SQLITE_OPEN_READ_ONLY` 只读检查 `PRAGMA user_version`，版本超前即刻拒启关闭连接，随后才以独占读写模式打开并配置 `WAL` / `EXCLUSIVE`。
- **[Windows `locking_mode = EXCLUSIVE` 与 `rusqlite::backup::Backup` 同连接/跨文件句柄冲突]** → 在线备份作为单独目标连接写出至独立的 `backups/` 文件（源库为已持有连接的 `conn`，目标库为全新独立备份文件），测试实测备份完整性后立即释放目标文件句柄。
- **[本地运行环境为 Windows 11 导致 Unix / `cargo-deny` 校验限制]** → Windows 本地可全量实测平台、ACP 模拟子进程、SQLite 双库、独占锁与迁移回滚；Unix 原生分支（Linux `PR_SET_PDEATHSIG` / macOS 管道 EOF）与 `cargo-deny` 实测需同步结合 CI Runner 结果如实记账。

## Migration Plan

本项目尚处于首个正式版本发布前（`PROTOCOL_VERSION = 1`，ADR-0014），`transcript.db` 与 `control.db` 初始架构版本号均为 `1`。`control.db` 从本次落地即启用 `PRAGMA user_version` 版本检查、迁移前 `rusqlite` 在线备份、单事务只前进迁移与高版本零触碰拒启框架，为首个正式版发布后的平滑升级奠定基础设施。
