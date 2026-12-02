# Tests

## 共用执行条件与真实边界

- **隔离数据目录与清理**：所有文件系统、目录锁与本机 Owner 通道用例均使用各自独立的临时测试根目录（如测试创建的临时目录及随机短命名子目录），禁止读写用户真实应用数据目录与系统配置；用例结束、失败或断言中止时必须清理临时目录、关闭文件锁与监听句柄，并回收全部测试创建的受管子进程树。
- **三平台真实原生边界**：`auriga-platform` 用例在 Windows、macOS、Linux 三平台真实操作系统环境运行（覆盖 Win32 API、macOS `xattr`/`getpeereid`/`LOCAL_PEERPID` 与 Linux `flock`/`SO_PEERCRED`/`prctl`）。在标准 CI 非特权 Runner 上，无法直接切换为真实 `root`/`SYSTEM` 或另一操作系统用户账号执行跨用户连接；因此普通用户正常通过路径走真实系统调用，而特权账户拒绝（`euid == 0` 及 `S-1-5-18`/`S-1-5-19`/`S-1-5-20`）与跨用户凭据拦截在真实身份核验路径上通过注入对端用户标识/身份判定输入进行补充验证（若于隔离特权容器运行则可直连真实系统调用）。
- **可控替身与非目标边界**：M1-1 阶段 `RemoteGateway::admit` 与 `TrustGate::admit_remote` 仍使用 `RejectAllDeviceSignatures` 或测试桩 `DeviceSignatureVerifier` / `RemoteBackend` 模拟已登记设备角色，以聚焦测试安全枚举 `Unknown` 的失败关闭边界；真实设备密码学签名、SQLite 持久化、ACP 子进程协议联调及 `tokio` 异步循环留待 M1-2/M1-3/M4 验证，不在本套件虚构覆盖。
- **运行日志留存**：本地执行详细日志保存于被 `.gitignore` 忽略的 `testing/runs/m1-platform-and-contract/`（本文档仅以反引号文本提及），不写入 `tests.md` 用例正文。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 标准用户目录解析与 macOS 云同步排除 | PLAT-001 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 拒绝超级用户与系统服务账户 | PLAT-002 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 跨平台工作区物理路径规范化 | PLAT-003 |
| specs/host-platform/spec.md | 非阻塞数据目录独占锁与真随机启动标识 | 并发非阻塞抢锁与释放后重抢 | PLAT-004 |
| specs/host-platform/spec.md | 非阻塞数据目录独占锁与真随机启动标识 | 宿主启动标识取自安全随机源 | PLAT-005 |
| specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 自动剥离本机通道环境变量并按受管进程树登记 | PLAT-006 |
| specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 确定性回收含子孙进程的受管进程树 | PLAT-007 |
| specs/host-platform/spec.md | 登录环境 PATH 快照采集与脱敏摘要 | Unix 登录环境安全采集与脱敏摘要 | PLAT-008 |
| specs/host-platform/spec.md | 登录环境 PATH 快照采集与脱敏摘要 | 登录 Shell 挂起超时有界返回 | PLAT-009 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 深层数据目录下仍生成合法短路径本机通道 | PLAT-010 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 拒绝受管子进程接入本机 Owner 通道 | PLAT-011 |
| specs/host-platform/spec.md | Rust 依赖许可证与供应链自动化门禁 | 自动化供应链合规校验通过 | PLAT-012 |
| specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 统一帧联合往返序列化与判别字段对齐 | PROT-001 |
| specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 长度头超过 256 KiB 硬上限或为零时拒绝分配内存 | PROT-002 |
| specs/client-protocol/spec.md | 首批强类型宿主管控与单会话指令契约 | 强类型指令与对应结果响应序列化校验 | PROT-003 |
| specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 含未知扩展字段与未知非安全枚举值的前向兼容解析 | PROT-004 |
| specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 未知客户端形态与未知权限范围失败关闭 | PROT-005 |
| specs/client-protocol/spec.md | 线上协议样本回归与跨端 TypeScript 契约同步 | v1 线上消息样本全量解析与 TypeScript 契约漂移检测 | PROT-006、PROT-007 |

## Cases

### PLAT-001 标准用户目录解析与 macOS 云同步排除

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下分别执行 `cargo test -p auriga-platform paths` 中针对 `HostPaths::resolve_default()` 与隔离临时目录 `HostPaths::from_data_dir(data_dir, log_dir)` 的测试；检查生成的 `data_dir`、`control_db`、`transcript_db`、`blobs_dir`、`lock_file` 与 `log_dir` 路径约定，并在调用云同步排除接口后，于 macOS 使用 `libc::getxattr` 读取 `transcript_db` 与 `blobs_dir` 的 `com.apple.metadata:com_apple_backup_excludeItem` 属性字节，于 Windows/Linux 验证该接口无副作用返回，测试结束后清理临时目录。
- 预期结果：三平台均返回符合各自标准约定（Windows `LocalAppData`、macOS `Library/Application Support` 与 `Library/Logs`、Linux `XDG` 规范或标准用户目录回退）的目录与双库文件路径；macOS 上 `transcript_db` 与 `blobs_dir` 均写入包含 `"com.apple.backupd"` 的二进制 plist 云同步排除属性，Windows 与 Linux 均返回 `Ok(())`。

### PLAT-002 拒绝超级用户与系统服务账户

- 用例级别：L3/L4
- 操作步骤：在普通操作系统用户下验证 `ensure_non_root_user()` 及 `HostPaths` 初始化路径正常通过；同时针对内部运行身份判定函数分别注入 Unix 超级用户 `euid == 0` 语义输入，以及 Windows 内置系统服务账户 SID `S-1-5-18`（`LocalSystem`）、`S-1-5-19`（`LocalService`）与 `S-1-5-20`（`NetworkService`）语义输入执行断言，核查错误类型与错误消息脱敏情况。
- 预期结果：普通用户身份通过校验并返回 `Ok(())`；当身份为 Unix 超级用户（`euid == 0`）或 Windows 内置系统服务账户（`S-1-5-18` `LocalSystem`、`S-1-5-19` `LocalService`、`S-1-5-20` `NetworkService`）时，系统立即拒绝继续初始化并返回明确的非特权运行错误 `PlatformError::RootUserForbidden`，不创建任何数据目录或锁文件。

### PLAT-003 跨平台工作区物理路径规范化

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下创建真实物理工作区目录后，分别构造同一物理路径的多种变体调用 `canonicalize_workspace_path`：在 Windows 上包含盘符大小写混写（`c:\...` 与 `C:\...`）、目录名大小写混写及 `\\?\` 扩展长路径前缀；在 macOS 与 Linux 上包含相对跳转段及指向同一物理目录的符号链接；另传入一个确定不存在的路径字符串，测试结束后删除临时目录与符号链接。
- 预期结果：同一物理工作区的所有合法变体均收敛为完全一致的规范 `PathBuf` 字符串（Windows 常规路径不含 `\\?\` 前缀且盘符大写一致，macOS/Linux 消除符号链接差异）；不存在的路径明确返回 `PlatformError::InvalidPath` 或 `PlatformError::Io` 错误。

### PLAT-004 并发非阻塞抢锁与释放后重抢

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时数据目录下先由持有进程（测试主进程或首个测试子进程）调用 `DirectoryLock::try_acquire(&lock_path, Some("host-a"))` 获取独占锁并核对伴随元数据文件内容；在持锁期间，拉起第二个独立操作系统子进程对同一 `lock_path` 执行 `DirectoryLock::try_acquire(&lock_path, Some("host-b"))`；随后首个持锁者 `Drop` 释放锁（并另测持锁进程异常退出场景），再由第二个独立子进程重新执行 `DirectoryLock::try_acquire(&lock_path, Some("host-b"))` 并读取元数据，结束后清理全部子进程与临时目录。
- 预期结果：首个持有者抢锁成功且伴随元数据写入 `"host-a"`；持锁期间第二个独立进程的非阻塞抢锁在毫秒级内立即失败并返回 `PlatformError::LockContention`，且原有元数据仍保持 `"host-a"` 不被破坏；锁被主动释放或持锁进程退出后，第二个进程重抢成功并更新元数据为 `"host-b"`。

### PLAT-005 宿主启动标识取自安全随机源

- 用例级别：L2/L4
- 操作步骤：在 Windows、macOS、Linux 上执行 `random::generate_host_boot_id()` 单元测试，连续调用 1024 次收集全部 64 位启动标识，校验全零拦截（包括对全零回退重试路径的内部单测）及输出分布特性。
- 预期结果：1024 次调用全部返回 `Ok(id)` 且所有 `id != 0`；全部 1024 个返回值互不重复，且不存在递增、固定差值或可预测规律。

### PLAT-006 自动剥离本机通道环境变量并按受管进程树登记

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在测试进程环境中预设 `AURIGA_LOCAL_IPC_ENDPOINT`、`AURIGA_LOCAL_IPC_TOKEN` 与 `AURIGA_OWNER_CHANNEL` 等本机通道线索变量，构造包含 Shell 元字符参数（如 `"; echo injected"` 与 `"%PATH%"`）的 `ManagedProcessSpec` 并通过 `ManagedProcessRegistry` 拉起跨平台测试子进程（子进程向临时文件回写其接收到的完整参数列表与环境变量键名后等待通知或短暂停留），在子进程存活期间调用 `registry.is_pid_managed(child_pid)` 与对无关父/兄弟 PID 的查询，待子进程结束后清理临时文件。
- 预期结果：子进程按字面量原样收到全部参数（未经 Shell 解释展开）；子进程继承的环境变量中完全不存在任何本机通道线索变量；子进程存活期间 `registry.is_pid_managed(child_pid)` 返回 `true`，而父进程及非受管进程 PID 返回 `false`。

### PLAT-007 确定性回收含子孙进程的受管进程树

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：通过 `ManagedProcessSpec` 与 `ManagedProcessRegistry` 拉起测试受管子进程，由该子进程继续派生至少一层常驻孙进程并将子进程 PID 与孙进程 PID 写入隔离临时文件；确认 `is_pid_managed` 对子进程与孙进程均返回 `true` 后，调用 `ManagedProcessGroup::terminate_and_wait(Duration::from_secs(2))` 执行确定性回收，回收返回后核查操作系统进程表中子进程与孙进程是否仍存活以及 `is_pid_managed` 状态，最后清理临时文件。
- 预期结果：`terminate_and_wait` 在宽限窗口内完成返回；子进程与全部派生的孙进程均已被操作系统彻底终止并完成等待（Windows Job Object 与 Unix `-pgid` 均无残留孤儿进程），且 `is_pid_managed` 对原主进程及孙进程 PID 均返回 `false`。

### PLAT-008 Unix 登录环境安全采集与脱敏摘要

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在测试环境中注入示例敏感变量（如 `AURIGA_TEST_API_KEY=secret-do-not-leak`）、包含换行符的环境变量（如 `AURIGA_TEST_MULTILINE` 值为 `"line1\nline2"`）及本机通道线索变量（如 `AURIGA_LOCAL_IPC_ENDPOINT`），配置一个必定存在的可执行文件与一个不存在的可执行文件名（如 `auri-missing-test-bin`），调用 `capture_login_shell_env(Duration::from_secs(2))`（固定 `stdin(Stdio::null())` 并按平台分派哨兵 + NUL 采样：Linux 走 `[shell, "-ilc", "printf '__AURIGA_ENV_START__\\0'; /usr/bin/env -0"]`，macOS 走 `[shell, "-ilc", "printf '__AURIGA_ENV_START__\\0'; /usr/bin/awk 'BEGIN { for (k in ENVIRON) printf \"%s=%s%c\", k, ENVIRON[k], 0 }'"]` 以避开 macOS BSD `env` 不支持 `-0`，Windows 走当前环境安全回退与过滤）获得 `LoginEnvSnapshot`；通过内部白名单注入测试或安全测试辅助验证多行变量解析完整性，再调用 `snapshot.probe_paths(&[existing_bin, "auri-missing-test-bin"])` 生成 `PathProbeSummary`，同时检查两者的 `Debug` 输出与结构体字段。
- 预期结果：三平台均成功采集并跳过哨兵前初始化输出，本机通道线索变量已被剥离；含换行符的变量值 `"line1\nline2"` 在内部完整无损解析还原；`PathProbeSummary` 准确包含 `path_entries` 与两项可执行文件的探测结果（存在为 `Some(PathBuf)`、不存在为 `None`）；`LoginEnvSnapshot` 与 `PathProbeSummary` 的公开结构及 `Debug` 字符串中均绝不包含 `secret-do-not-leak`、`line1\nline2` 或本机通道线索的值。

### PLAT-009 登录 Shell 挂起超时有界返回

- 用例级别：L4/L5（macOS/Linux，Windows 回退验证）
- 操作步骤：在 macOS 与 Linux 测试用例中将登录 Shell 采集路径指向模拟阻塞挂起（内部调用 `sleep 30` 并尝试派生阻塞子进程）的测试 Shell 脚本，以 `Duration::from_millis(200)` 超时调用 `capture_login_shell_env` 并记录耗时与残留采样进程状态；在 Windows 上验证环境采集同步回退路径的有界执行，结束后清理测试脚本与临时资源。
- 预期结果：Unix 采集在配置的超时阈值附近（显著小于阻塞时长，如 `< 1500 ms`）终止阻塞采样进程组并返回 `PlatformError::EnvCaptureTimeout`，无挂起进程残留且错误信息不暴露环境变量内容；Windows 正常有界返回。

### PLAT-010 深层数据目录下仍生成合法短路径本机通道

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下构造字符长度超过 `120` 字节的深层 `data_dir` 并构建 `LocalOwnerEndpoint`，调用 `LocalOwnerListener::bind(endpoint, registry)`；在 Unix 上读取实际绑定的套接字路径字节长度以及其父目录与套接字文件的 POSIX 权限位，在 Windows 上核验具名管道绑定与安全描述符仅授权当前用户 SID；随后由同用户非受管客户端进程调用 `LocalOwnerStream::connect` 建立连接并完成请求/响应双向字节收发，测试结束后关闭流与监听器并清理套接字短目录与深层临时目录。
- 预期结果：在 `data_dir` 超过 `120` 字节条件下本机 Owner 通道仍成功绑定并完成双向字节收发；Unix 实际绑定套接字路径字节数严格 `< 104` 字节、目录权限为 `0700`、套接字文件权限为 `0600`；Windows 具名管道建连与读写正常。

### PLAT-011 拒绝受管子进程接入本机 Owner 通道

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：绑定 `LocalOwnerListener` 并关联 `ManagedProcessRegistry`，依次验证：① 通过 `ManagedProcessSpec` 拉起受管子进程及受管孙进程，令二者主动调用 `LocalOwnerStream::connect` 连接同一端点，记录服务端 `accept()` 结果与客户端连接结果；② 对对端操作系统用户核验函数注入与当前进程不同的用户 `uid`/SID 测试其拦截逻辑；③ 由非受管的同用户普通客户端连接同一端点并收发数据，结束后回收全部受管进程组、关闭监听器并清理临时资源。
- 预期结果：受管子进程及其孙进程的连接均被受理端识别属于受管进程树而立即拒绝（返回 `PlatformError::PeerRejected`，客户端侧建连或首读被关闭）；非同用户对端身份同样被拒绝；非受管的同用户客户端连接正常获准并完成双向收发。

### PLAT-012 自动化供应链合规与 7-Crate 依赖方向门禁校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录依次执行 `cargo test -p auriga-host --test workspace_dependency_rules`（验证 `workspace_dependency_rules.rs` 去掉 `--no-deps`、保持 `--offline` 解析全工作区传递依赖图）、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 与 `cargo deny check`（覆盖 `advisories`、`licenses`、`bans`、`sources` 全部维度），并核查 `deny.toml`、`commitlint.config.mjs` 与 `.github/workflows/ci.yml` 配置。
- 预期结果：`workspace_dependency_rules` 全绿通过，确认 `auriga-platform` 零工作区依赖、`auriga-remote-gateway` 传递闭包仍严格只含 `auriga-contract`、`auriga-platform` 与 `auriga-contract` 零 `tokio`/`rusqlite`/`tracing` 传递依赖，且除 `auriga-platform` 外其余工作区成员均未直接依赖 `windows-sys` 或 `libc`；`clippy` 零警告通过；`cargo deny check` 退出码为 `0`（全部直接与传递依赖满足宽松许可证白名单、无未处理漏洞且来源仅限官方 crates.io 索引）；`.github/workflows/ci.yml` 包含完整的 `cargo-deny` 门禁步骤。

### PROT-001 统一帧联合往返序列化与判别字段对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 单元测试中构造全部 `ClientFrame` 变体（`Hello`（含与不含 `DeviceAssertion`）、`Command`、`Subscribe`（含 `Watch` 与 `CursorStream` 两种 `SubscriptionTarget`）、`Unsubscribe`）及全部 `ServerFrame` 变体（`Welcome`、`CommandResult`、`WatchUpdate`（含全部 `WatchState` 变体）、`StreamDelta`、`StreamReset`、`StreamLagged`、`SubscriptionClosed`、`Goodbye`），执行 `serde_json::to_value`、`to_string` 与 `from_str` 往返测试，并校验顶层 `type` 与属性键格式。
- 预期结果：全部上下行帧序列化结果均携带 `snake_case` 的 `type` 判别字段（如 `"hello"`、`"command"`、`"command_result"`、`"watch_update"`、`"stream_delta"`、`"stream_reset"`、`"stream_lagged"`、`"subscription_closed"`、`"goodbye"`）与 `camelCase` 属性键，反序列化无损还原并与原值完全相等。

### PROT-002 长度头超过 256 KiB 硬上限或为零时拒绝分配内存

- 用例级别：L2/L3/L5
- 操作步骤：在 `crates/contract` `codec` 单元测试中执行：① 对最小有效帧及序列化后恰好等于 `MAX_CONTROL_FRAME_BYTES`（`262144` 字节）的边界帧调用 `write_frame` 与 `read_frame` 验证正常收发；② 向 `read_frame` 喂入仅含 4 字节大端头 `0x0000_0000`（长度 `0`）、`0x0004_0001`（`262145` 字节）及 `0xFFFF_FFFF` 且后面无任何后续载荷字节的切片输入；③ 构造序列化后超过 `262144` 字节的帧调用 `encode_frame_bytes` / `write_frame`。
- 预期结果：合法帧（含 `262144` 字节上限帧）编码解码全绿；对于长度头为 `0`、`262145` 及 `0xFFFF_FFFF` 的短输入流，`read_frame` 在分配载荷缓冲或读取载荷字节之前即刻返回 `FrameCodecError::EmptyFrame` 或 `FrameCodecError::FrameTooLarge`（不会因缺载荷报 `UnexpectedEof`，也不触发大内存分配）；发送侧超限同样返回 `FrameCodecError::FrameTooLarge`。

### PROT-003 强类型指令与对应结果响应序列化校验

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 单元测试中构造首批全部 6 类强类型指令（`host_status`、`host_shutdown`、`host_doctor`、`session_create`、`session_prompt`、`session_cancel`）及其 `ClientFrame::Command` / `CommandPayload`、`ServerFrame::CommandResult` 中的 `CommandOutcome::Ok(CommandResponse)` 与 `CommandOutcome::Err` 进行 JSON 编码与解码；随后输入未知 `action`（如 `"unknown_action"`）、参数字段缺失（如 `session_prompt` 缺少 `sessionId`）或类型不匹配的 JSON 样本测试反序列化。
- 预期结果：6 类指令与结果响应均精确携带 `snake_case` `action` 判别字段与对应的强类型结构载荷，往返无损一致，且线上 JSON 不含客户端声明的 `durability` 或 `controlEpoch` 字段；未知 `action` 字符串或非法参数结构在反序列化阶段立即返回错误被拒绝。

### PROT-004 含未知扩展字段与未知非安全枚举值的前向兼容解析

- 用例级别：L2/L3
- 操作步骤：构造附带未知扩展 JSON 字段（含嵌套未知对象）以及包含未知非安全枚举字符串 `"future_unknown_variant"`（分别覆盖 `PrimitiveKind`、`DeltaMergeMode`、`AttentionUrgency`、`ContractErrorCategory`、`TimelineItemKind`、`WatchTopic`、`DisconnectReason` 与 `SubscriptionCloseReason`）的完整协议帧与独立对象 JSON，分别通过 `serde_json::from_str` 与 `codec::read_frame` 解码。
- 预期结果：全部 JSON 帧均成功解析而不报错崩溃，未知扩展字段被透明忽略，上述非安全枚举全部确定性解析为各自的 `Unknown` 兜底分支，同帧内其他合法业务字段完整保留。

### PROT-005 未知客户端形态与未知权限范围失败关闭

- 用例级别：L3/L5
- 操作步骤：分别将含 `"clientKind":"future_client"`、`"role":"future_role"` 与 `"grantedScope":"future_scope"` 的 JSON 反序列化为 `ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown`，校验 `ClientKind::Unknown.is_local_only()` 与 `is_known_remote()` 均为 `false`；随后在 `crates/control-plane` 与 `crates/remote-gateway` 测试中验证：① 将 `HelloFrame { client_kind: ClientKind::Unknown, .. }` 分别提交至 `TrustGate::admit_local`（覆盖 `InProcessChannel` 与匹配同用户 `OsPeerCredential` 两种证据）及 `TrustGate::admit_remote`（即使设备已配对且签名校验桩返回 `true`）；② 将 `ClientKind::Unknown` 以及构造返回 `RemotePeerRole::Unknown` 的后端测试桩传入 `RemoteGateway::admit`；③ 核验 `AccessScope::Unknown` 不具备任何读写、管理或中继能力映射。
- 预期结果：`ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown` 均安全解析为 `Unknown` 变体且永不映射为任何合法本地或远程权限；`TrustGate::admit_local`、`TrustGate::admit_remote` 与 `RemoteGateway::admit` 面对 `Unknown` 客户端形态或 `Unknown` 角色一律执行失败关闭，拒绝授予任何会话读写、管理或监听令牌并返回 `Err(ContractErrorCategory::Unauthorized)`。

### PROT-006 v1 线上消息样本全量解析回归

- 用例级别：L2/L3
- 操作步骤：执行 `cargo test -p auriga-contract`，运行内嵌的 v1 典型线上 JSON 消息样本集合回归测试，逐一校验标准上下行帧样本（含 `Hello`、`Welcome`、首批 6 类强类型 `Command` 与 `CommandResult`、`Subscribe`/`WatchUpdate`/`StreamDelta`/`StreamReset`/`StreamLagged`/`SubscriptionClosed`/`Goodbye`）及带未知字段/未知枚举值的前向兼容样本。
- 预期结果：全部标准 v1 样本与前向兼容样本均按预期结构与语义成功解码并断言通过，无未覆盖变体或反序列化回归失败。

### PROT-007 Rust 与 TypeScript 契约漂移检测及强类型端口静态检查

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract ts_bindings`，核对 Rust 真源渲染输出与 `clients/packages/contract-client/src/generated/contract.ts`；随后执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 严格类型检查与 `clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs`），在位于 `clients/tests/` 独立 `tsconfig.json`（`noEmit: true`，不向应用 `dist/` 产生任何构建产物）的 `.ts` 类型测试文件中，同时覆盖 `SessionTransportPort.sendCommand` 与基于 `KnownWatchTopic` 推导 `WatchState` 的 `SessionTransportPort.subscribeWatch` 的正向匹配调用，以及各自至少一组带有 `// @ts-expect-error` 负向类型断言的不匹配调用（`sendCommand` 错误 `(action, payload)` 或错误响应类型；`subscribeWatch` 传入 `"unknown"` 或不匹配主题的 `WatchState` 快照类型）。
- 预期结果：`ts_bindings` 漂移检测测试通过，确认 `contract.ts` 与 Rust 真源逐字一致；`npm run check:web`（含 `tsc --build tsconfig.json --pretty false` 与 `tsc --noEmit -p tests/tsconfig.json`）全量退出码为 `0`（若 `sendCommand` 或 `subscribeWatch` 未在编译期对不匹配参数或响应/快照类型报错则 `// @ts-expect-error` 触发 TS2578 unused directive 编译失败），且应用生产构建 `dist/` 不包含任何测试文件，证实 `@auriga/contract-client`、`@auriga/desktop-workbench` 及强类型 `SessionTransportPort` 正反双向类型约束均严格生效。
