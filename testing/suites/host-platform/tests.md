# host-platform 长期验收套件

- 对应长期规格：openspec/specs/host-platform/spec.md
- Stable IDs: PLAT-001, PLAT-002, PLAT-003, PLAT-004, PLAT-005, PLAT-006, PLAT-007, PLAT-008, PLAT-009, PLAT-010, PLAT-011, PLAT-012, PLAT-013, PLAT-014, PLAT-015, PLAT-016
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-02-m1-platform-and-contract/tests.md, openspec/changes/archive/2026-12-04-m3-desktop-shell-and-foundation/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 标准用户目录解析与 macOS 云同步排除 | PLAT-001 |
| openspec/specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 拒绝超级用户与系统服务账户 | PLAT-002 |
| openspec/specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 跨平台工作区物理路径规范化 | PLAT-003 |
| openspec/specs/host-platform/spec.md | 非阻塞数据目录独占锁与真随机启动标识 | 并发非阻塞抢锁与释放后重抢 | PLAT-004 |
| openspec/specs/host-platform/spec.md | 非阻塞数据目录独占锁与真随机启动标识 | 宿主启动标识取自安全随机源 | PLAT-005 |
| openspec/specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 自动剥离本机通道环境变量并按受管进程树登记 | PLAT-006 |
| openspec/specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 标准输入管道双向通信与写端关闭投递 EOF | PLAT-013 |
| openspec/specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 确定性回收含子孙进程的受管进程树 | PLAT-007 |
| openspec/specs/host-platform/spec.md | 登录环境 PATH 快照采集与脱敏摘要 | Unix 登录环境安全采集与脱敏摘要 | PLAT-008 |
| openspec/specs/host-platform/spec.md | 登录环境 PATH 快照采集与脱敏摘要 | 登录 Shell 挂起超时有界返回 | PLAT-009 |
| openspec/specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 深层数据目录下仍生成合法短路径本机通道 | PLAT-010 |
| openspec/specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 拒绝受管子进程接入本机 Owner 通道 | PLAT-011 |
| openspec/specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 本机通道带超时读取与停机唤醒退出 | PLAT-014 |
| openspec/specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 三平台对端可执行文件路径查询与文件共享删除读取 | PLAT-015 |
| openspec/specs/host-platform/spec.md | Rust 依赖许可证与供应链自动化门禁 | 自动化供应链合规校验通过 | PLAT-012、PLAT-016 |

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
- 操作步骤：在仓库根目录依次执行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 与 `cargo deny check --locked`（覆盖 `advisories`、`licenses`、`bans`、`sources` 全部维度），并核查 `deny.toml`、`commitlint.config.mjs` 与 `.github/workflows/ci.yml` 配置。
- 预期结果：`workspace_dependency_rules` 全绿通过，确认 `auriga-platform` 零工作区依赖、`auriga-remote-gateway` 传递闭包仍严格只含 `auriga-contract`、`auriga-platform` 与 `auriga-contract` 零 `tokio`/`rusqlite`/`tracing` 传递依赖，且除 `auriga-platform` 外其余工作区成员均未直接依赖 `windows-sys` 或 `libc`；`clippy` 零警告通过；`cargo deny check --locked` 退出码为 `0`。

### PLAT-013 标准输入管道双向通信与写端关闭投递 EOF

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 集成测试中配置 `ManagedProcessSpec`（`stdin: ProcessStdio::Piped`、`stdout: ProcessStdio::Piped`、`stderr: ProcessStdio::Piped`），通过 `ManagedProcessRegistry::spawn_captured` 拉起读取标准输入至 EOF 并将每行回显至标准输出的受管测试子进程；分别验证：① 获取 `SpawnedManagedProcess.stdin`（`Some(File)`），写入多条请求行并 `flush()` 后从 `stdout` 读取响应；② 在子进程阻塞读取下一行期间 `drop(stdin)` 显式关闭父侧写端；③ 在 Windows 上核查父侧写端句柄不可继承（仅读端纳入 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 白名单）、在 Unix 上核查父侧写端带有 `FD_CLOEXEC`（若子进程继续派生孙进程，父侧关闭写端不会因孙进程继承写端而阻塞 EOF）。测试结束后等待子进程退出并清理进程组与临时资源。
- 预期结果：子进程完整收到全部请求行并按序通过 `stdout` 管道返回响应；父侧关闭 `stdin` 写端后，子进程标准输入在毫秒级立即收到 EOF（读返回 `0` 字节）并正常退出（退出码 `0`），不挂起等待超时；三平台均无句柄或文件描述符泄漏。

### PLAT-014 本机通道带超时读取、停机唤醒、分离启动与资源采样

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 与 `crates/host` IPC 桥接集成测试中执行四项验证：① 绑定 `LocalOwnerListener`，非受管客户端建连后静默不发送字节，服务端以 `Duration::from_millis(50)` 调用 `LocalOwnerStream::read_with_timeout` 记录返回时间与值并立即向同一流写出下行测试帧，随后客户端发包并断开验证 `Ok(Some(n))` 与 `Ok(Some(0))`，并在帧桥接侧验证 `262145` 长度头拒绝；② 后台线程阻塞于 `LocalOwnerListener::accept_interruptible(&stop)` 后调用 `wake_for_shutdown(&endpoint, &stop)` 并测量退出耗时；③ 启动中间父进程内部调用 `spawn_detached_daemon` 拉起长驻测试子进程将 PID 写入临时文件后立刻退出，观测中间父进程 `Command::output()` 返回时机与后台子进程存活状态（随后清理）；④ 对当前进程两次调用 `sample_process_metrics(pid)` 比对字段。
- 预期结果：① 静默连接下 `read_with_timeout` 在 `40 ms ~ 500 ms` 内返回 `Ok(None)` 且不阻塞下行写出，有数据返回 `Ok(Some(n))`，对端断开返回 `Ok(Some(0))`，`262145` 长度头在分配前拒绝；② `wake_for_shutdown` 触发后监听线程在 `< 500 ms` 内退出；③ `Command::output()` 立即返回且后台子进程保持存活、`is_pid_managed` 返回 `false`；④ `sample_process_metrics` 返回 `Ok`、`rss_bytes > 0` 且 `cpu_time` 单调非降。

### PLAT-015 三平台对端可执行文件路径查询、无效 PID 报错与文件共享删除读取

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 集成测试（`cargo test -p auriga-platform --locked`）的隔离临时目录下执行两组验证：① **对端可执行文件路径查询正负向**：绑定 `LocalOwnerListener` 并由独立的非受管子进程通过 `LocalOwnerStream::connect` 建立连接，服务端获取 `peer.pid` 后调用 `resolve_peer_executable_path(peer.pid)`，与该子进程自身的 `canonicalize_workspace_path(&std::env::current_exe()?)` 逐字比对；待该子进程退出并回收后，再次使用该已退出 `pid` 以及确定无效/不存在的 PID（如 `0` 与 `u32::MAX - 1`）调用 `resolve_peer_executable_path`；② **文件只读共享删除打开与删后续读**：在隔离临时目录写入大于 `128 KiB` 的已知伪随机字节样本文件，调用 `open_readonly_share_delete(&file_path)` 打开只读句柄，读取前 `32 KiB` 分片并校验内容，**在保持文件句柄打开期间执行 `std::fs::remove_file(&file_path)` 删除磁盘路径**，随后通过同一原句柄读取剩余全部字节至 EOF，并与原始字节样本比对，同时测试对不存在路径调用 `open_readonly_share_delete`，最后清理临时目录。
- 预期结果：① Windows、Linux 与 macOS 上对存活对端均精确返回规范化物理可执行文件路径（与对端自身规范化路径完全一致，Windows 不含 `\\?\` 前缀且盘符大写一致，Unix 消除符号链接差异）；已退出 PID 与无效 PID 均明确返回错误而非空路径或 panic；② `open_readonly_share_delete` 打开的句柄允许原磁盘路径在读取中途被成功删除（Windows 下无共享违例报错），且原句柄无阻塞继续读完剩余全部区间直至 EOF，拼接字节与原始样本 `100%` 一致；不存在路径明确返回 `io::ErrorKind::NotFound`。

### PLAT-016 六大桌面目标运行时零 `option-ext` / `MPL-2.0` 隔离门禁与 S1 实验清理检查

- 用例级别：L1/L3（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行供应链隔离与清理验收：① 核查根目录 `Cargo.toml`、`Cargo.lock`、`deny.toml` 与受控补丁目录（如 `patches/dirs-sys/`，若最小 Tauri 特性仍传递引入 `dirs-sys`）：验证 `deny.toml` 仅对构建期专用包（`cssparser`、`cssparser-macros`、`dtoa-short`、`selectors`）存在 `"MPL-2.0"` 例外且保留原宽松许可证声明；② 运行 `cargo deny check --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`（同时在启用 `--features desktop-shell` 条件下检验新增的多目标依赖闭包断言），验证对 `x86_64-pc-windows-msvc`、`aarch64-pc-windows-msvc`、`x86_64-apple-darwin`、`aarch64-apple-darwin`、`x86_64-unknown-linux-gnu`、`aarch64-unknown-linux-gnu` 全部 6 个桌面目标三元组执行 `cargo tree --locked --offline --target <triple> --edges normal,no-proc-macro`（启用 `--features desktop-shell`）的结果；③ 扫描仓库文件树与全部 `Cargo.toml` / `.rs` 源码及执行 `npm run check:spec`，检查 `spikes/s1-tauri-prototype/`、`.github/workflows/s1-tauri-probe.yml`、`crates/platform/src/s1_topology*`、`s1-topology-probe`、`S1VerifiedDesktop` 与 `--s1-desktop-exe` 是否已完全清除且无断链。
- 预期结果：① `cargo deny check --locked` 退出码为 `0` 且无任何运行时 `MPL-2.0` 例外；② 全部 6 个桌面目标的运行时正常非宏依赖闭包中均**零出现 `option-ext` 及任何构建期 `MPL-2.0` 例外包**，若存在 `patches/dirs-sys/` 则保持原有 `MIT / Apache-2.0` 版权声明且无 `option-ext` 依赖；③ S1 实验原型目录、临时 CI 工作流、`s1-topology-probe` 特性门、S1 模块源码与 CLI 探针选项在全仓均彻底归零，`npm run check:spec` 全绿无断链。
