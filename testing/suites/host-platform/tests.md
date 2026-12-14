# host-platform 长期验收套件

- 对应长期规格：openspec/specs/host-platform/spec.md
- Stable IDs: PLAT-001, PLAT-002, PLAT-003, PLAT-004, PLAT-005, PLAT-006, PLAT-007, PLAT-008, PLAT-009, PLAT-010, PLAT-011, PLAT-012, PLAT-013, PLAT-014, PLAT-015, PLAT-016, PLAT-017, PLAT-018, PLAT-019, PLAT-020, PLAT-021, PLAT-022, PLAT-023, PLAT-025, PLAT-026, PLAT-027, PLAT-028, PLAT-029, PLAT-101, PLAT-102, PLAT-103, PLAT-104, PLAT-105, PLAT-106, PLAT-107, PLAT-108, PLAT-109, PLAT-110, PLAT-111, PLAT-112, PLAT-113, PLAT-114, PLAT-115
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-02-m1-platform-and-contract/tests.md, openspec/changes/archive/2026-12-04-m3-desktop-shell-and-foundation/tests.md, openspec/changes/archive/2026-12-04-m4-keyvault-trust-and-pairing/tests.md, openspec/changes/archive/2026-12-05-m4-desktop-multinode-and-remote-mode/tests.md, openspec/changes/archive/2026-12-05-transcript-tiered-compaction-and-storage-ops/tests.md, openspec/changes/archive/2026-12-06-git-worktree-isolation/tests.md, openspec/changes/archive/2026-12-13-narrow-platform-boundaries/tests.md, openspec/changes/archive/2026-12-14-harden-platform-capabilities/tests.md

- [平台能力共用执行条件与真实边界](../../../openspec/changes/archive/2026-12-14-harden-platform-capabilities/tests.md#共用执行条件与真实边界)

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 标准用户目录解析与 macOS 云同步排除 | PLAT-001、PLAT-025、PLAT-029 |
| openspec/specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 拒绝超级用户与系统服务账户 | PLAT-002、PLAT-025、PLAT-029 |
| openspec/specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 跨平台工作区物理路径规范化 | PLAT-003、PLAT-025、PLAT-029 |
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
| openspec/specs/host-platform/spec.md | Rust 依赖许可证与供应链自动化门禁 | 自动化供应链合规校验通过 | PLAT-012、PLAT-016、PLAT-019、PLAT-020、RMTG-006 |
| openspec/specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | Windows 与 macOS 数据目录隔离密钥生成、重载与指纹稳定性 | PLAT-017、PLAT-026、PLAT-029 |
| openspec/specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | Linux 无桌面密钥环默认拒启与显式 0600 文件安全校验 | PLAT-018、PLAT-026、PLAT-029 |
| openspec/specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | 密钥保护级别报告与私钥零泄漏包装 | PLAT-017、PLAT-018、PLAT-026、PLAT-029 |
| openspec/specs/host-platform/spec.md | 三平台本地网络接口与路由变动只读监听与优雅降级 | 三平台路由变动监听句柄初始化、事件唤醒、安全关闭与受限失败返回 | PLAT-020 |
| openspec/specs/host-platform/spec.md | 三平台数据目录所在卷可用磁盘空间探测 | 三平台可用磁盘空间探测、未建子目录回溯与非法路径报错 | PLAT-021 |
| openspec/specs/host-platform/spec.md | 无 Shell Git Worktree 隔离管理与严格 Ref 白名单原语 | 严格拦截非法分支名与无 Shell 超时强杀 | PLAT-022、PLAT-027、PLAT-029 |
| openspec/specs/host-platform/spec.md | 无 Shell Git Worktree 隔离管理与严格 Ref 白名单原语 | 受控隔离目录创建、冲突检测与受限目录边界清理 | PLAT-023、PLAT-027、PLAT-029 |
| openspec/specs/host-platform/spec.md | 有界启动监督和明确接管 | 部分初始化和创建异常 | PLAT-101、PLAT-102 |
| openspec/specs/host-platform/spec.md | 有界启动监督和明确接管 | 启动饱和与竞争唤醒 | PLAT-102 |
| openspec/specs/host-platform/spec.md | 有界启动监督和明确接管 | 投递与接管竞争 | PLAT-103、PLAT-104 |
| openspec/specs/host-platform/spec.md | 有界启动监督和明确接管 | 交接预算与回收故障 | PLAT-104 |
| openspec/specs/host-platform/spec.md | 进程组回收证据与责任 | 组长退出和终止失败 | PLAT-105 |
| openspec/specs/host-platform/spec.md | 受控资源创建与交付 | 路径与独占冲突 | PLAT-106、PLAT-107 |
| openspec/specs/host-platform/spec.md | 受控资源创建与交付 | 中立目录与附件复核 | PLAT-107、PLAT-108、PLAT-109、DAEM-102 |
| openspec/specs/host-platform/spec.md | 受控资源创建与交付 | 私有权限与失败回滚 | PLAT-108、PLAT-109、DAEM-102 |
| openspec/specs/host-platform/spec.md | 授权清理与迟到副作用 | 递归范围和身份保护 | PLAT-110、DAEM-102 |
| openspec/specs/host-platform/spec.md | 授权清理与迟到副作用 | 占用和部分完成 | PLAT-110、PLAT-111 |
| openspec/specs/host-platform/spec.md | 授权清理与迟到副作用 | 同步调用超过等待期限 | PLAT-112 |
| openspec/specs/host-platform/spec.md | 平台错误与敏感输出 | 结构化处置与嵌套诊断 | PLAT-113、PLAT-114 |
| openspec/specs/host-platform/spec.md | 平台错误与敏感输出 | 敏感包装与桌面传参 | PLAT-115 |

## Cases

### PLAT-001 标准用户目录解析与 macOS 云同步排除

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下执行 `cargo test -p auriga-client --features native host_paths --locked` 中针对 `HostPaths::resolve_default()` 与隔离临时目录 `HostPaths::from_data_dir(data_dir, log_dir)` 的测试；检查生成的 `data_dir`、`control_db`、`transcript_db`、`blobs_dir`、`lock_file` 与 `log_dir` 路径约定，并在调用云同步排除接口后，于 macOS 使用平台封装的 `read_cloud_backup_exclude_xattr` 读取 `transcript_db` 与 `blobs_dir` 的 `com.apple.metadata:com_apple_backup_excludeItem` 属性字节，于 Windows/Linux 验证该接口无副作用返回，测试结束后清理临时目录。
- 预期结果：三平台均返回符合各自标准约定（Windows `LocalAppData`、macOS `Library/Application Support` 与 `Library/Logs`、Linux `XDG` 规范或标准用户目录回退）的目录与双库文件路径；macOS 上 `transcript_db` 与 `blobs_dir` 均写入包含 `"com.apple.backupd"` 的二进制 plist 云同步排除属性，Windows 与 Linux 均返回 `Ok(())`。

### PLAT-002 拒绝超级用户与系统服务账户

- 用例级别：L3/L4
- 操作步骤：在普通操作系统用户下验证 `ensure_non_root_user()` 及 `auriga_client::host_paths::HostPaths` 初始化路径正常通过；同时针对内部运行身份判定函数分别注入 Unix 超级用户 `euid == 0` 语义输入，以及 Windows 内置系统服务账户 SID `S-1-5-18`（`LocalSystem`）、`S-1-5-19`（`LocalService`）与 `S-1-5-20`（`NetworkService`）语义输入执行断言，核查错误类型与错误消息脱敏情况。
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
- 操作步骤：在仓库根目录依次执行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 与 `cargo deny check --locked`（覆盖 `advisories`、`licenses`、`bans`、`sources` 全部维度），并核查 `deny.toml`、`commitlint.config.mjs` 与 `.github/workflows/ci.yml` 配置。
- 预期结果：`workspace_dependency_rules` 全绿通过，确认 `auriga-platform` 零工作区依赖、`auriga-remote-gateway` 传递闭包仍严格只含 `auriga-protocol`、`auriga-platform` 与 `auriga-protocol` 零 `tokio`/`rusqlite`/`tracing` 传递依赖，且除 `auriga-platform` 外其余工作区成员均未直接依赖 `windows-sys` 或 `libc`；`clippy` 零警告通过；`cargo deny check --locked` 退出码为 `0`。

### PLAT-013 标准输入管道双向通信与写端关闭投递 EOF

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 集成测试中配置 `ManagedProcessSpec`（`stdin: ProcessStdio::Piped`、`stdout: ProcessStdio::Piped`、`stderr: ProcessStdio::Piped`），通过 `ManagedProcessRegistry::spawn_captured` 拉起读取标准输入至 EOF 并将每行回显至标准输出的受管测试子进程；分别验证：① 获取 `SpawnedManagedProcess.stdin`（`Some(File)`），写入多条请求行并 `flush()` 后从 `stdout` 读取响应；② 在子进程阻塞读取下一行期间 `drop(stdin)` 显式关闭父侧写端；③ 在 Windows 上核查父侧写端句柄不可继承（仅读端纳入 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 白名单）、在 Unix 上核查父侧写端带有 `FD_CLOEXEC`（若子进程继续派生孙进程，父侧关闭写端不会因孙进程继承写端而阻塞 EOF）。测试结束后等待子进程退出并清理进程组与临时资源。
- 预期结果：子进程完整收到全部请求行并按序通过 `stdout` 管道返回响应；父侧关闭 `stdin` 写端后，子进程标准输入在毫秒级立即收到 EOF（读返回 `0` 字节）并正常退出（退出码 `0`），不挂起等待超时；三平台均无句柄或文件描述符泄漏。

### PLAT-014 本机通道带超时读取、停机唤醒、分离启动与资源采样

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 与 `crates/node` IPC 桥接集成测试中执行四项验证：① 绑定 `LocalOwnerListener`，非受管客户端建连后静默不发送字节，服务端以 `Duration::from_millis(50)` 调用 `LocalOwnerStream::read_with_timeout` 记录返回时间与值并立即向同一流写出下行测试帧，随后客户端发包并断开验证 `Ok(Some(n))` 与 `Ok(Some(0))`，并在帧桥接侧验证 `262145` 长度头拒绝；② 后台线程阻塞于 `LocalOwnerListener::accept_interruptible(&stop)` 后调用 `wake_for_shutdown(&endpoint, &stop)` 并测量退出耗时；③ 启动中间父进程内部调用 `spawn_detached_daemon` 拉起长驻测试子进程将 PID 写入临时文件后立刻退出，观测中间父进程 `Command::output()` 返回时机与后台子进程存活状态（随后清理）；④ 对当前进程两次调用 `sample_process_metrics(pid)` 比对字段。
- 预期结果：① 静默连接下 `read_with_timeout` 在 `40 ms ~ 500 ms` 内返回 `Ok(None)` 且不阻塞下行写出，有数据返回 `Ok(Some(n))`，对端断开返回 `Ok(Some(0))`，`262145` 长度头在分配前拒绝；② `wake_for_shutdown` 触发后监听线程在 `< 500 ms` 内退出；③ `Command::output()` 立即返回且后台子进程保持存活、`is_pid_managed` 返回 `false`；④ `sample_process_metrics` 返回 `Ok`、`rss_bytes > 0` 且 `cpu_time` 单调非降。

### PLAT-015 三平台对端可执行文件路径查询、无效 PID 报错与文件共享删除读取

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 集成测试（`cargo test -p auriga-platform --locked`）的隔离临时目录下执行两组验证：① **对端可执行文件路径查询正负向**：绑定 `LocalOwnerListener` 并由独立的非受管子进程通过 `LocalOwnerStream::connect` 建立连接，服务端获取 `peer.pid` 后调用 `resolve_peer_executable_path(peer.pid)`，与该子进程自身的 `canonicalize_workspace_path(&std::env::current_exe()?)` 逐字比对；待该子进程退出并回收后，再次使用该已退出 `pid` 以及确定无效/不存在的 PID（如 `0` 与 `u32::MAX - 1`）调用 `resolve_peer_executable_path`；② **文件只读共享删除打开与删后续读**：在隔离临时目录写入大于 `128 KiB` 的已知伪随机字节样本文件，调用 `open_readonly_share_delete(&file_path)` 打开只读句柄，读取前 `32 KiB` 分片并校验内容，**在保持文件句柄打开期间执行 `std::fs::remove_file(&file_path)` 删除磁盘路径**，随后通过同一原句柄读取剩余全部字节至 EOF，并与原始字节样本比对，同时测试对不存在路径调用 `open_readonly_share_delete`，最后清理临时目录。
- 预期结果：① Windows、Linux 与 macOS 上对存活对端均精确返回规范化物理可执行文件路径（与对端自身规范化路径完全一致，Windows 不含 `\\?\` 前缀且盘符大写一致，Unix 消除符号链接差异）；已退出 PID 与无效 PID 均明确返回错误而非空路径或 panic；② `open_readonly_share_delete` 打开的句柄允许原磁盘路径在读取中途被成功删除（Windows 下无共享违例报错），且原句柄无阻塞继续读完剩余全部区间直至 EOF，拼接字节与原始样本 `100%` 一致；不存在路径明确返回 `io::ErrorKind::NotFound`。

### PLAT-016 六大桌面目标运行时零 `option-ext` / `MPL-2.0` 隔离门禁与 S1 实验清理检查

- 用例级别：L1/L3（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行供应链隔离与清理验收：① 核查根目录 `Cargo.toml`、`Cargo.lock`、`deny.toml` 与受控补丁目录（如 `patches/dirs-sys/`，若最小 Tauri 特性仍传递引入 `dirs-sys`）：验证 `deny.toml` 仅对构建期专用包（`cssparser`、`cssparser-macros`、`dtoa-short`、`selectors`）存在 `"MPL-2.0"` 例外且保留原宽松许可证声明；② 运行 `cargo deny check --locked` 与 `cargo test -p auriga-node --test workspace_dependency_rules --locked`（同时在单独构建 `-p auriga-desktop` 条件下检验新增的多目标依赖闭包断言），验证对 `x86_64-pc-windows-msvc`、`aarch64-pc-windows-msvc`、`x86_64-apple-darwin`、`aarch64-apple-darwin`、`x86_64-unknown-linux-gnu`、`aarch64-unknown-linux-gnu` 全部 6 个桌面目标三元组执行 `cargo tree --locked --offline --target <triple> --edges normal,no-proc-macro`（单独构建 `-p auriga-desktop`）的结果；③ 扫描仓库文件树与全部 `Cargo.toml` / `.rs` 源码及执行 `npm run check:spec`，检查 `spikes/s1-tauri-prototype/`、`.github/workflows/s1-tauri-probe.yml`、`crates/platform/src/s1_topology*`、`s1-topology-probe`、`S1VerifiedDesktop` 与 `--s1-desktop-exe` 是否已完全清除且无断链。
- 预期结果：① `cargo deny check --locked` 退出码为 `0` 且无任何运行时 `MPL-2.0` 例外；② 全部 6 个桌面目标的运行时正常非宏依赖闭包中均**零出现 `option-ext` 及任何构建期 `MPL-2.0` 例外包**，若存在 `patches/dirs-sys/` 则保持原有 `MIT / Apache-2.0` 版权声明且无 `option-ext` 依赖；③ S1 实验原型目录、临时 CI 工作流、`s1-topology-probe` 特性门、S1 模块源码与 CLI 探针选项在全仓均彻底归零，`npm run check:spec` 全绿无断链。

### PLAT-017 三平台数据目录隔离 P-256 密钥保管、SPKI 派生稳定性、硬件探针边界与内存清零

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 集成测试中针对隔离临时目录 `dir_a` 与 `dir_b` 配置 `KeyVaultPolicy { prefer_hardware: false, allow_linux_keyfile_fallback: true（仅 Linux 无桌面密钥环隔离测试或搭配 secret_tool_override 桩）, .. }` 执行以下验证：① **跨目录与跨用途隔离**：在 `dir_a` 与 `dir_b` 分别初始化 `KeyPurpose::NodeIdentity` 与 `KeyPurpose::DesktopDevice` 密钥（共 4 个独立槽位），各自签出测试载荷 `b"auriga-keyvault-check"` 的 64 字节 ES256 签名并以 `p256` 验证，随后释放句柄并重新加载 4 个槽位比对 `spki_der`、`spki_b64`、`fingerprint_sha256`（64 位小写 hex）与 `derived_node_id`（`node_<fp[0..32]>`）；② **平台保护语义核查**：在 Windows 上检查 `<dir_a>/keys/node_identity.dpapi` 存在、验证 DPAPI 绑定了 `CRYPTPROTECT_UI_FORBIDDEN` 与目录/用途熵（跨目录移植 `.dpapi` 文件加载必须解密失败）且保护级别上报 `OsProtectedUserStore`；在 macOS 上校验 `isolated_namespace` / `prefer_hardware = false` 隔离文件加载一致与保护级别精确上报（真实 Keychain/Secure Enclave 留待物理探针）；③ **密钥轮转原子性**：对 `dir_a` 调用 `rotate_node_key` 验证生成全新密钥与新 `nodeId`，并对注入失败回调/只读目标的场景验证原槽位密钥完整不受破坏；④ **内存清零与脱敏检查**：对临时 `Zeroizing<Vec<u8>>` 私钥缓冲检查 `Drop` 后零化逻辑，校验 `format!("{signing_key:?}")`、`StoredKeyMetadata` 与错误输出文本；⑤ **物理硬件探针说明**：针对绑定真实 Windows CNG TPM（`MS_PLATFORM_CRYPTO_PROVIDER`）与 macOS Secure Enclave（`kSecAttrTokenIDSecureEnclave`）的 `#[ignore]` 硬件探针，仅在真实物理安全硬件主机上显式按需执行，无硬件时记录 `not-run`；结束后清理所有临时目录与测试密钥串项。
- 预期结果：① `dir_a`、`dir_b` 与 `NodeIdentity`/`DesktopDevice` 4 个槽位的 SPKI 公钥、指纹与派生 `nodeId` 彼此互不相同；同一槽位重载前后三项指标 100% 一致，且全部签名通过各自 SPKI 公钥 ES256 验签；② Windows 跨目录篡改/移植 DPAPI 密文立即解密失败；`rotate_node_key` 失败时原密钥完好保留；③ `PlatformSigningKey` 的 `Debug`、元数据与错误信息中仅输出脱敏占位符、公开指纹与保护级别枚举，绝不含任何原始私钥字节或 PEM/PKCS#8 密文；④ 软件路径三平台全绿通过（物理硬件探针在有硬件环境时验证 `HardwareNonExportable` 不可导出属性，无硬件记 `not-run`）。

### PLAT-018 Linux 无桌面密钥环默认拒启、模拟 `secret-tool` 无 Shell 管道及显式 `0600` 降级校验

- 用例级别：L4/L5（Linux 实跑；Windows/macOS 核验策略逻辑与条件编译）
- 操作步骤：在 Linux 隔离临时目录构造模拟环境并执行 5 组白盒与集成测试：① **无桌面密钥环默认拒启**：清空或置无效 `DBUS_SESSION_BUS_ADDRESS` 且禁用标准路径 `secret-tool`，以默认策略 `KeyVaultPolicy { allow_linux_keyfile_fallback: false, .. }`（以及未传入 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 与 `--allow-linux-keyfile-fallback` 的无头启动检查）调用 `load_or_init_node_key`；② **无 Shell 模拟 `secret-tool` 管道与超时回收**：通过 `secret_tool_override` 注入记录命令行参数与 `stdin` 字节的模拟 `secret-tool` 可执行桩，分别验证正常读写（`stdin` 传密、`argv` 中零密钥泄漏、写毕立即闭合 EOF、保护级别上报 `OsProtectedUserStore`）与模拟挂起 `sleep 10` 触发 3 秒有界超时后受管子进程被彻底回收；③ **宽松权限与符号链接拒载**：在 `allow_linux_keyfile_fallback = true` 下，分别预置权限为 `0644` 的密钥文件以及指向合法密钥文件的符号链接，调用 `load_or_init_node_key`；④ **合法显式 `0600` 降级与跨重启一致**：在干净隔离目录启用 `allow_linux_keyfile_fallback = true` 初始化并重载密钥，检查文件权限位 `mode & 0o777 == 0o600`、非符号链接、属主匹配与保护级别，同时校验格式化输出零私钥泄漏；结束后清理所有模拟桩、子进程与临时目录。
- 预期结果：① 无桌面 Secret Service 且未显式授权降级时，立即拒绝启动并返回明确 `PlatformError`（不隐式创建明文或 `0600` 文件）；② 模拟 `secret-tool` 测试中所有密钥材料仅经 `stdin` 传递、命令行参数零泄漏，挂起场景在有界超时返回错误且进程树退出归零；③ `0644` 宽松权限文件与符号链接文件（`O_NOFOLLOW` + `fstat` 核验）均立即被安全拒绝；④ 显式 `0600` 文件跨重启加载一致、保持相同公钥指纹与 `nodeId` 并持续上报 `KeyProtectionLevel::DegradedKeyFile`，且调试/错误输出零泄漏私钥字节。

### PLAT-019 新增密码学依赖后的供应链合规与工作区依赖隔离门禁

- 用例级别：L1/L3（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行完整供应链与工作区边界门禁校验：① 检查根 `Cargo.toml`、`Cargo.lock` 与 `crates/platform/Cargo.toml`、`crates/control-plane/Cargo.toml`、`crates/node/Cargo.toml`、`crates/remote-gateway/Cargo.toml` 的依赖声明（核对 `p256`、`zeroize`、`base64`、`windows-sys` 版本与特征集）；② 执行 `cargo tree --workspace --duplicates --locked`（检查是否引入新增多版本冲突，特别是 `base64` 与 `sha2`/`digest`）；③ 执行 `cargo deny check --locked`（全量校验 `advisories`、`licenses`、`bans`、`sources`）；④ 执行 `cargo test -p auriga-node --test workspace_dependency_rules --locked` 与 `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`。
- 预期结果：① 未新增 `deny.toml` 既有白名单之外的多版本分叉（`base64` 复用 `0.23.1`，`p256 0.14.0` 复用 `deny.toml` 已豁免的 `sha2 0.11`/`digest 0.11` 代次），所有新增依赖均为 `Apache-2.0 OR MIT` 宽松开源许可；② `cargo deny check --locked` 退出码为 `0`；③ `workspace_dependency_rules` 全绿通过，证实 `auriga-platform` 保持零工作区依赖与零 `tokio`/`rusqlite`/`tracing` 传递依赖、`auriga-remote-gateway` 传递闭包仍严格仅含 `auriga-protocol`、除 `auriga-platform` 外无其他成员直接依赖 `windows-sys` 或 `libc`；④ `clippy` 零警告通过。

### PLAT-020 三平台网络接口与路由变动监听、确定性停机防 UAF、受限降级与供应链门禁

- 用例级别：L3/L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下执行 `cargo test -p auriga-platform --locked`、供应链合规与依赖隔离门禁校验：① **三平台非特权监听初始化、事件防抖合并与幂等顺序注销**：调用 `NetworkChangeWatcher::start(Duration::from_millis(300), sink)`（Windows 使用 `NotifyIpInterfaceChange` + `NotifyRouteChange2`；Linux 使用 `AF_NETLINK` + `pipe2` + `poll`；macOS 使用 `PF_ROUTE` + `pipe` + `fcntl(O_NONBLOCK/FD_CLOEXEC)`），通过可控测试唤醒桩连续注入高频变动脉冲验证 `300 ms` 防抖合并次数；随后在高频事件并发在途期间连续启停多轮并验证幂等 `shutdown(self)` / `Drop` 严格遵循“先撤销系统注册 / 写自管道等待回调与 `join()` 线程退出 → 再释放上下文”，另测试 Windows 半初始化（首个句柄成功、第二个句柄失败）先 `CancelMibChangeNotify2` 再释放上下文不泄漏；② **受限操作系统失败降级返回**：通过 `start_with_backend_for_test`（模拟禁用 `AF_NETLINK` / 系统注册报错）触发初始化失败，校验返回结构化 `PlatformError` 且无 panic/泄漏；③ **供应链合规与工作区隔离门禁**：检查根 `Cargo.toml`（仅 `windows-sys` 补充 `Win32_NetworkManagement_IpHelper`/`Ndis`/`WinSock` 同版本特性，零新增外部 crate）与 `crates/node/Cargo.toml`（客户端网络栈仅 `optional = true` 挂载于 `desktop-shell`），运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`、`cargo test -p auriga-node -p auriga-desktop --all-features --test workspace_dependency_rules --locked`、`cargo deny check --locked`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`，并对全部 6 个桌面目标运行 `cargo tree --locked --offline --target <triple> --edges normal,no-proc-macro` 对照无头 `auri` 与 `-p auriga-desktop`。
- 预期结果：① 三平台非特权用户下均安全初始化，Windows/Unix 句柄严格带 `FD_CLOEXEC`/`O_NONBLOCK` 且防抖合并有效；并发启停及半初始化失败零悬空回调、零 UAF 与零句柄泄漏；② 受限底层错误精确返回结构化 `PlatformError` 供降级；③ `workspace_dependency_rules`、`cargo deny check --locked` 与 `clippy` 全绿通过，仅 `auriga-platform` 直接依赖 `windows-sys`/`libc`、`auriga-remote-gateway` 仍仅依赖 `auriga-protocol`、无头 `auri` 零 GUI/远程客户端传递依赖，全部 6 个桌面目标零 `option-ext` 与运行时 `MPL-2.0` 依赖。

### PLAT-021 三平台 `available_disk_space_bytes` 卷可用空间探测、未建子目录回溯与非法路径报错

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下运行 `cargo test -p auriga-platform --locked`，针对 `auriga_platform::fs::available_disk_space_bytes(path)` 执行四项验证：① **已存在目录探测**：传入隔离临时已存在目录 `&existing_dir`，检查返回值；② **未建叶子子目录沿祖先回溯**：构造尚未落盘的多级子目录路径 `existing_dir.join("uncreated-level-1").join("uncreated-level-2")`，确保其磁盘路径不存在，调用 `available_disk_space_bytes` 后检查返回值及文件系统是否意外新建了该路径；③ **非法与无可达祖先路径负向验证**：分别传入空路径 `Path::new("")`、Unix 下含 `\0` 空字节路径（若适用）以及无存在根前缀的孤立路径（如 Windows 上确定未挂载的不存在盘符 `Z:\auriga-missing-vol\sub` 或跨平台不存在的孤立不可达路径）调用 `available_disk_space_bytes`；④ **零新依赖与边界检查**：核查 `crates/platform/Cargo.toml` 未新增任何第三方磁盘探测依赖（仅使用既有 Windows `windows-sys` `Win32_Storage_FileSystem` `GetDiskFreeSpaceExW` 与 Unix `libc::statvfs`），并运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`，最后清理临时目录。
- 预期结果：① 已存在目录返回 `Ok(bytes)` 且 `bytes > 0`，与所在卷当前可用空间量级吻合；② 未创建叶子子目录经 `ancestors()` 自动回溯至存在的父目录并返回与步骤①同卷量级的非零 `Ok(bytes)`，且未在磁盘上创建多余空目录；③ 空路径及无任何可达存在祖先的路径均确定返回结构化 `Err(PlatformError)`（不 panic、不返回伪造 `Ok(0)`）；④ `auriga-platform` 保持零新增外部依赖且工作区单向依赖门禁全绿。

### PLAT-022 无 Shell `git` 执行器、严格 Git Ref 白名单全集拦截与超时进程树强杀

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/workspace`（执行 `cargo test -p auriga-workspace worktree --locked`）中对 `auriga_workspace::worktree` 与 `auriga_platform::process` 开展五组验证：① **无 Shell 可执行解析与参数环境注入验证**：构建仅含可控记录型假 `git`（Windows `git.exe` / Unix `git`，将收到的 `argv`、当前 `GIT_TERMINAL_PROMPT`、`GIT_OPTIONAL_LOCKS`、`LC_ALL` 环境变量键名与值及是否收到 `stdin` 写入临时结果文件）的隔离 `PATH` 目录，调用 `resolve_git_executable`（含 Windows 下大小写混合 `Path`/`PATH` 检索）并经受管进程执行器传递含特殊字符参数的测试调用，核查外部二进制绝对路径解析、零 `sh -c`/`cmd.exe /c` 拼接及环境变量注入；② **`ManagedProcessSpec::build_clean_env` 净化与大小写单键覆盖**：向 `base_env` 与 `env_overrides` 故意注入含 `=` 的隐藏键（如 `"=C:"`、`"=ExitCode"`）、空键及含 `\0` 键，同时在 Windows 上测试父进程已有 `"Path"` 时经 `base_env`/`env_overrides` 注入 `"PATH"`，校验构造出的环境映射与最终子进程环境；③ **非法分支名全集拦截与防假阳性零进程断言**：配置可统计启动次数的记录型假 `git`（启动即递增计数文件），先后向 `validate_git_branch_name`、`validate_new_branch_name` 及所有接受分支参数的 Worktree 入口传入全集非法输入——空字符串、`256` 字节超长串、前导 `-`（`"-u"`, `"--upload-pack=evil"`）、空白符（`"feat branch"`, `"feat\tbranch"`, `"feat\nbranch"`）、ASCII 控制字符（`"\x00"`, `"\x1b"`, `"\x7f"`）、路径穿越 `..`（`"a..b"`, `"a/../b"`）、首尾 `/` 或 `.`（`"/feat"`, `"feat/"`, `".feat"`, `"feat."`）、连续斜杠或点段（`"a//b"`, `"a/./b"`, `"a/.hidden"`）、`.lock` 后缀（`"feat.lock"`, `"feat.lock/sub"`）、全部 Shell 元字符与 Git 通配符（`; & | $ ( ) < > ' " \` \ ! % # ~ ^ : ? * [ ] { } @`），并向 `validate_new_branch_name` 传入字面量 `"HEAD"`，同时对照验证 `"main"`、`"feat/issue-304_test.1"` 等合法分支名；④ **超 `1 MiB` 管道读空与挂起超时/残余孙进程强杀**：分别构造（a）主进程向 `stdout`/`stderr` 各自连续写入超过 `1 MiB`（如 `2 MiB`）数据后正常退出的测试桩，验证是否顺利写完退出而非阻塞写满管道；（b）派生常驻孙进程（写明子/孙 PID 後阻塞 `sleep 30` 且握持管道写端）的测试桩，既测有界短超时（`200 ms`）强杀，也测主进程立刻退出而残余孙进程仍握持管道写端超过宽限（`200 ms`）时的兜底整树强杀与读线程 `join()` 完成耗时；⑤ **静态依赖与零 Shell 审计**：核查 `crates/platform/Cargo.toml` 无新增第三方或工作区依赖且 `crates/workspace/src/worktree.rs` 中零 `sh` / `cmd` Shell 调用构造，测试结束后清理全部临时文件与进程。
- 预期结果：① `resolve_git_executable` 精确解析隔离目录中的可执行文件绝对路径，子进程收到的参数列表按字面原样透传且未经过任何 Shell 解释展开，固定注入 `GIT_TERMINAL_PROMPT=0`、`GIT_OPTIONAL_LOCKS=0` 与 `LC_ALL=C`；② `build_clean_env` 彻底滤除 `base_env` 与 `env_overrides` 中的 `=` 键（如 `=C:`）、空键与 `\0` 键（Windows 下不触发环境块构造失败），且大小写混合的 `Path`/`PATH` 覆盖仅保留唯一生效键，绝不产生大小写双键；③ 全部非法分支名（含前导 `-` 参数注入、`..`、空白、控制字符、`.lock`、全部 Shell/Git 元字符及新建分支 `HEAD`）`100%` 被确定性拒绝并返回结构化 `PlatformError`，记录型假 `git` 启动计数严格保持 `0`（防假阳性确认校验拦截发生在任何外部进程拉起前），而合法分支名通过校验；④ 超 `1 MiB` 输出时，读线程在保留有界前 `1 MiB` 并标截断后持续读空抛弃至 `EOF`，子进程不因管道缓冲满而死锁；超时挂起及“主进程退出但孙进程仍握持管道写端”两种场景均在有限宽限内经 Windows Job Object / Unix `-pgid` 彻底强杀全部子/孙进程（OS 进程表 PID 归零、`is_pid_managed` 返回 `false`），读线程安全 `join()` 无卡死泄漏；⑤ `auriga-platform` 保持零工作区依赖与零 `tokio`/`rusqlite`/`tracing` 传递依赖。

### PLAT-023 受控隔离 Worktree 创建、冲突检测、主仓库 `cwd` 移除与防越界清理

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下准备三类真实路径：`non_git_dir`（空目录）、`repo_root`（使用真实 `git init` 建立含至少 2 个初始分支提交与测试文件的独立本地 Git 仓库）与受控隔离根目录 `managed_root`（`<temp_data_dir>/worktrees`），在 `crates/workspace` 工作树测试中依次执行：① **仓库探测与非 Git 对照**：对 `non_git_dir` 与 `repo_root`（及其子目录）调用 `probe_git_repo` 及分支列表探测；② **受控隔离路径生成、显式 `--` 创建与 `gitdir`/`commondir` 结构检查**：传入 `repo_root`、有效 `base_branch` 与合法 `new_branch` 调用受控隔离路径派生及 `create_git_worktree`（核对传给 `git` 的命令行在路径参数前显式带 `--` 分隔符），核查生成的两级物理路径 `<managed_root>/<repo_hash>/<slug>-<branch_hash>`、脱敏相对展示标识 `worktrees/<repo_hash>/<slug>-<branch_hash>`、`<wt>/.git` 文件内 `gitdir:` 指向与 `<gitdir>/commondir` 指针，以及新目录内独立工作树文件；③ **冲突与非法基准负向检查**：先后传入不存在的 `base_branch`、已被占用的同名 `new_branch` 以及已存在非空目标目录触发创建；④ **严格两级防越界清理拦截（负向安全边界）**：先后以 `non_git_dir`、`repo_root`（主仓库根目录）、`managed_root` 自身、单级聚合父目录 `<managed_root>/<repo_hash>`、与 `managed_root` 同级的未受管兄弟目录、含 `..` 路径穿越段指向 `managed_root` 外部的路径以及指向 `managed_root` 外部的目录连接/符号链接（在适用平台）调用 `remove_git_worktree`，检查返回值及上述目录磁盘内容是否受损；⑤ **主仓库 `cwd` 移除、`commondir` 定位、残缺目录兜底与确定性 `~120ms` 占锁重试计数断言**：向合法受管 Worktree 目录写入未跟踪文件与嵌套子目录，先后验证：（a）正常清理经 `<wt>/.git` `gitdir:` + `commondir` 精确定位 `repo_root` 作为子进程 `cwd`（测试中确保不以待删 `wt_path` 作为当前进程 `cwd`），并带 `--` 执行 `git worktree remove --force -- <wt>` 与 `git worktree prune`；（b）针对无 `.git` 文件的半残缺受管两级目录调用 `remove_git_worktree` 验证安全兜底清除；（c）构造后台占用线程/子进程持目标 Worktree 内文件锁约 `120 ms` 后释放的确定性窗口，调用 `remove_git_worktree` 并读取内部短重试原子计数器（防假阳性），同时对照持续不释放锁时如实返回错误；最后检查磁盘目录、在 `repo_root` 运行 `git worktree list --porcelain` 输出及本地分支保留状态，清理临时目录。
- 预期结果：① `non_git_dir` 探测返回无 Git 仓库结果（`Ok(None)`）；`repo_root` 及其子目录均准确解析并规范化为 `repo_root` 物理根路径及正确分支列表；② 首次 `create_git_worktree`（经显式 `--` 参数分隔）在 `<managed_root>/<repo_hash>/<slug>-<branch_hash>` 下成功创建独立工作树并返回规范化 `canonical_worktree_path`，主仓库与 Worktree 可分别独立编辑互不干扰；③ 不存在的基准分支、同分支重复创建及同目录占用均返回明确结构化错误且不破坏已存在的工作树；④ 任何越界删除企图（包括 `managed_root` 自身、单级 `<repo_hash>` 目录、普通非受管目录、主仓库根目录 `repo_root`、`..` 穿越与外部符号链接）均被 `ensure_path_within_managed_root` 严格两级校验在入口立即拦截拒绝，外部及主仓库磁盘文件 `100%` 零改动；⑤ 合法受管 Worktree 移除经 `<wt>/.git` `gitdir:` + `commondir` 定位 `repo_root` 作为 `cwd` 并带 `--` 完成 `git worktree remove --force` 与 `git worktree prune`（半残缺受管两级目录亦安全清理），受管目录从磁盘彻底清除、`git worktree list` 不再包含该条目且用户本地分支未遭强制删除；`~120 ms` 占锁窗口触发有界短重试并实测内部重试计数器 `>= 1` 后成功清理，持续占锁场景仍明确报错不掩盖失败。

### PLAT-025 本机附着与宿主共享布局

- 用例级别：L4
- 操作步骤：运行 `cargo test -p auriga-client --features native` 和 `cargo test -p auriga-platform paths`。对照 PLAT-001 至 003，在 native 层用默认目录及显式目录构造 HostPaths，重复准备含既有展示库的目录，检查属性与文件内容。分别传空路径，向平台身份判定注入 Unix root 和 Windows 三种系统服务账户，测试大小写、长路径、符号链接及不存在路径。
- 预期结果：默认路径符合各系统约定，显式数据目录下仍使用 control.db、transcript.db、blobs、host.lock，日志位于指定目录。仅 macOS 依次为 blobs 与 transcript.db 标记排除且可读回，原内容不变。空路径与特权身份在写入前被拒，同一物理目录规范结果一致，不存在路径报错。

### PLAT-026 设备认证断言与底层密钥隔离

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-platform keyvault`、`cargo test -p auriga-client`、`cargo test -p auriga-control-plane trst_003`。按 PLAT-017、018 重载两目录两用途的真实测试密钥，检查保护级别、清零守卫与调试输出。客户端用固定时间和含引号、反斜线、控制字符的样本生成断言，解码比对前两段，用对应公钥验签并篡改输入重验。独立运行服务端重放与错误受众用例。
- 预期结果：同目录同用途重启公钥稳定，跨目录、用途隔离。Linux 缺密钥环默认拒绝，显式降级仅允许当前属主的非链接 0600 文件并持续报告降级，私钥受清零保护且不外泄。SPKI 指纹为 64 位小写十六进制，nodeId 为 node_ 加前 32 位，展示去首尾空白后每四字符用短横线分组。三段均为无填充 Base64URL，头为 ES256 和 auriga-device+jwt，载荷依次为 iss、aud、spki、iat、exp、jti、scope 且转义不变，原文验签通过，篡改、重放及错误受众被拒。

### PLAT-027 工作树执行与清理裁决

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-workspace`、`cargo test -p auriga-control-plane worktree` 与 `cargo test -p auriga-node --test git_worktree_isolation`。按 PLAT-022、023 在 workspace 入口用挂起替身测试超时，用真实临时仓库及非仓库验证探测、分支、创建、冲突、越界与清理，沿节点、控制面、宿主适配器至 Git 核对绑定、失败补偿与共享引用保护。驱动用测试替身。
- 预期结果：非法 Ref 在启动前拒绝，合法操作直调绝对路径 Git，参数分离且 GIT_TERMINAL_PROMPT、GIT_OPTIONAL_LOCKS 均为 0，超时回收整树。非仓库返回空，仓库根与分支正确，隔离路径及展示稳定。基准缺失、占用、越界均安全失败。仅补偿本次新建资源，共享引用未解除或进程未退出不清理，合法移除从主仓库执行 remove 和 prune，保留分支。

### PLAT-028 外部授权解析、打开复核与取消

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-harness-protocol`、`cargo test -p auriga-platform browser`、`cargo test -p auriga-node --test elicitation_barrier_e2e d10b_url` 与 `cargo test -p auriga-control-plane url`。对 ACP 解析与宿主打开前校验传入带查询和片段的 HTTPS、回环 HTTP、非回环 HTTP、伪协议、凭据、控制字符、超长及非法主机端口。执行 `cargo test -p auriga-node --test harness_governance_d1_d11_e2e --locked`，以真实受管进程与模拟驱动记录的 argv 和标准输入输出 JSON 帧比对启动、新建、turn/start 及 resume/load 后首轮。分别以四类主体打开、完成或取消待决请求并重试终态，检查无浏览器端口情形及私密哨兵泄漏。
- 预期结果：启动无额外非入口参数，常规新建与 turn/start 未改项为 null 或省略，resume/load 观测值不回写为覆写，无额外重启、探测或改写提示前缀破坏缓存，回复关联保持一致。两处一致放行合法输入，授权提示与原因码保持原义，展示去查询与片段，危险输入不启动浏览器，平台仍拒绝非回环明文并禁止 Shell。仅 LocalOwner 能打开及裁决，无端口返回 CapabilityUnsupported，其他主体返回 Unauthorized，均保留待决。成功打开标记 browserOpened，完成或取消仅生效一次。完整地址与私密参数不进入日志、错误、数据库、广播或历史。

### PLAT-029 包依赖与职责回流检查

- 用例级别：L1
- 操作步骤：运行 `cargo test -p auriga-node --test workspace_dependency_rules`，结合 `cargo tree -p auriga-desktop -e normal` 核对默认依赖。分别编译 client 默认与 native、desktop 默认与 in-process。检查 platform 生产源码及门禁断言，追踪 CLI、桌面、节点、ACP 和工作树适配器的导入。
- 预期结果：各配置可编译，默认桌面不引入 node，platform 零工作区依赖，网关工作区传递依赖仅 protocol。平台保留系统目录、物理路径、底层排除、签名、标识派生、浏览器防护与进程原语。布局、断言及分组由 client 承接，授权策略归 harness-protocol，Git 编排归 workspace，控制面保留权限与清理裁决，门禁可检出职责回流。

### PLAT-101 常驻线程与初始化回滚

- 用例级别：L5
- 操作步骤：P01、P09、P10。T04-G 隔离并发首次提交，分别令回收设施初始化失败、前两线程就绪后第三条失败。T03 在成功池由临时线程启动并接管子进程，退出调用线程，再令同一创建者的后续投递异常。
- 预期结果：失败不接件，全部调用返回监督不可用，所有已建线程收到退出并被 join，槽、队列及许可无残留。成功只发布一池四线程，异常后原线程仍取件、旧进程可交互，Linux 父线程退出信号未误触发。

### PLAT-102 启动许可与唤醒

- 用例级别：L5
- 操作步骤：T01，P02、P03、P04、P05、P06、P13。T01-A 卡一线程让其余三条各推进。T01-B 清场留足交接槽，屏障卡四条创建、排队 60 件，再提交第 65 件。T01-C 分别取消排队者、容量等待者和使等待超时。T01-D 在检查与订阅间释放一位，首个醒者取得许可前取消，放行另一人。
- 预期结果：第 65 件立即原样退回，无入队或创建。排队取消离队前仍计数，出队跳过，创建结束或实际离队仅还一次，未获许可取消不还，峰值 64。无丢失通知，按原期限仅有效未接收者重提，实启一次。

### PLAT-103 取消与唯一接管

- 用例级别：L5
- 操作步骤：T02，P07、P08、P11、P12、P16。按代次阻塞并分别在提交前、排队、创建、待投递取消，模拟无资源失败及部分创建失败。T02-A 投递后阻止取件并取消或丢弃票据。T02-B 销毁等待运行时，另让接管和取消轮流先胜，复用槽后重放旧票据。接管后注入握手失败。R06。通过两种协议的真实连接入口重放容量等待、唤醒、已受理后取消和异步运行时退出，核对平台接件、创建、接管和回收计数。
- 预期结果：逐阶段核账。无资源才直接结束，未领组和标准流由槽持有，转独立回收一次，先闭管再核整组，异常由存活方读取，未确认不报取消完成。接管一次取整包，旧票、原取消者无权关闭，握手失败仅关本连接。私有异步适配层仅负责等待通知、持有票据及转交结果。只有未受理的暂忙请求可按原期限重提，其他准入错误直接传回，已受理者不重复创建，取消或运行时退出不丢失处置责任。

### PLAT-104 交接容量与回收隔离

- 用例级别：L5
- 操作步骤：T04，P14、P17。T04-E 同时令四条投递失败，卡回收线程、接收端和握手，观察新件与异步心跳。T04-F 分别冻结接管、回收排队及执行，分批占满 128 槽；逐个接管或确认回收，再累计接管超过 128 组。反向占满启动许可验证回收。最后让全部槽转失败未确认，查询两范围并取消等待。
- 预期结果：移交不执行任意回调、不阻塞创建或异步线程，四条均继续取件。槽满即使启动许可空闲也拒收，移交不还槽，接管、无资源或确认才还，已接管数独立。回收无需启动许可。恢复及零空位故障转换均唤醒，分段计数守恒，跨范围仅固定汇总与原因，持续故障不自动清零。

### PLAT-105 进程组证据与失败保留

- 用例级别：L5
- 操作步骤：P15。池内外分别走 try_wait、wait_timeout、terminate_and_wait、terminate_inner、Drop 及协议关闭。T04-A 首次终止失败再显式关或析构。T04-B 组长先退、后代提前关管仍活。T04-C 注入等待、终止和排空查询失败。T04-D 模拟 A 的组身份失效和编号复用，让存活后代连接本机 Owner 通道，另注入对端归属查询失败。用可可靠判定的非受管客户端及独立实例 B 对照，记录准入结果和信号目标。R07。用受管子进程建立两条独立的真实协议连接，分别覆盖标准 ACP 和原生 Codex。屏障卡住 A 的关闭执行，多个调用者并发关闭 A，确认首个等待者已启动关闭后取消该等待者。分别放行成功、终止失败与排空失败，比较其余等待者和随后重入的回执。同期 B 继续交互并独立关闭。不得仅向模拟回执通道写入预期值。
- 预期结果：区分活动、处理中、失败、未确认、确认。Windows 挂起绑定 Job 再恢复，核继承白名单，主进程等待与 Job 活动数均确认后才注销关柄。Unix 先非消费观察，组长未收割前完成组信号，管道和成员交叉核验后再等待注销。失败保留有效注册、句柄和责任，身份失效保留未确认记录，不再使用不可靠编号核验或发信号。存活后代和归属无法确认的连接均被拒绝，不签发授权。可可靠判定的非受管对照按原身份规则准入，独立 B 正常。存活监督者可查，进程组确认回收后才可幂等返回成功。A 只有一次实际关闭，取消等待不取消收束，结果未定时其余调用者不提前成功。每位存活等待者及重入调用均取得该连接同一成功或失败结果，失败不因资源已移交而丢失。B 不读到 A 的结果，不被误关，独立回收。

### PLAT-106 受控范围与不可伪造凭据

- 用例级别：L5
- 操作步骤：T05，D01、D02、D03、D04、D05、D06、D08、D11、D12、D14、D16。绑定物理根并发逐层创建，可复用与独占分别碰撞。输入空、点、父、绝对、前缀、混合分隔、设备名、备用流、中间及末层链接、联接、未知重解析点、管道、设备及规范化失败。外部编译伪造身份、克隆独占权和凭导出路径清理。
- 预期结果：只允许复用重新验权后成功，单名文件独占不覆盖，冲突不授删除权。非法目标拒绝且无范围外变化，编译失败原因分别为字段私有、无克隆能力、缺授权类型。

### PLAT-107 逐平台身份与启动边界

- 用例级别：L5
- 操作步骤：T06、T07，D07、D09、D10、D13、D15。无持久根时注入系统随机失败、连续 8 次撞名与先撞后成功。Unix 分别在可信系统或当前用户拥有的 01777 共享临时根制造先撞后成功，保留碰撞项与邻项作为对照。另测非粘滞的宽松可写根及非可信属主的粘滞根。逐次在创建、读取、写入、改权、删除前及重试间替换根、祖先或目标。在 ACP 探针与 Codex 守护创建前污染、替换或禁止枚举各自中立目录，再测空目录和带活跃项的共享暂存根。
- 预期结果：随机失败即止，撞名有限，可信 01777 根下可独占创建 0700 子目录，危险根拒绝创建。清理仅删除本次创建且身份复核一致的私有子目录，根、碰撞项、邻项及替换项不变。Windows 核禁止共享删除的祖先柄、卷与文件 ID，Linux 核 openat 禁跟随和相对删除，macOS 核物理临时根与逐级相对描述符，Unix 比设备及 inode。替换被阻止或操作拒绝，不能保证即停。空目录可启动，非空和枚举错分报，不清空或回退工作区。暂存按驱动分层、会话独占。记录 Unix 名称操作及外部路径交付后的同用户窗口。

### PLAT-108 普通用户创建与有效权限矩阵

- 用例级别：L5
- 操作步骤：T08，F01、F02、F03、F04、F05、F07。对比带宽松可继承访问控制列表（ACL）但无法由非授权主体替换目标的父目录，以及允许非授权主体替换目标的危险父目录。在前者从创建瞬间、写入、刷新至关闭写柄后交付，分别核本地及远程请求的属主、权限和属性。Windows 检查访问控制列表，实际遍历、枚举、建子项、读写追加、刷新、读写属性、查安全描述符及删除，普通非属主复测。复用宽松或缺权目录，注入不支持和查询失败。
- 预期结果：安全父目录的宽松继承项未带入，危险父目录即使可设置私有子项 ACL 也拒绝创建和交付。Unix 目录 0700、文件始终 0600，无额外授权含 macOS 继承项。Windows 每项受保护、不继承不传播，仅启动用户具所需权限，SYSTEM、管理员、服务账户、其他用户无额外允许，无冲突拒绝项，非属主普通访问失败。只读属性未设，启动用户可重开改写，不切换身份。既有与历史不改权限，能力不足、查询错、权限不足独立拒绝。

### PLAT-109 交付复核与失败补偿

- 用例级别：L5
- 操作步骤：T06、T08，F06、F08、F09、F10、F11、F12。创建后分别注入设置、写入、刷新、验证与回滚失败。交付前替换文件、撤销写权或设置只读。改内容、权限和共享属性前加入外部硬链接或使链接数未知。清理旧只读项时注入删除及恢复失败。
- 预期结果：失败零交付，按阶段分报原错和回滚结果，只回收本次身份确认的新对象。共享影响未知时拒改，独立判断有权删除的目录项，外部引用内容属性不变。Unix 优先直接删，Windows 必要时仅对核实句柄最小解除，失败恢复并单报恢复错误，绝不全员放权。

### PLAT-110 授权清理与部分结果

- 用例级别：L5
- 操作步骤：T09，C01、C02、C03、C04、C05、C06、C07、C11、C12、C13、C14。分别删指定文件、空及非空目录、根、空名及根别名。对独占树与历史树分别用正确凭据、错父、错用途、裸路径、父访问权和布尔开关尝试递归。混入未知项、活动文件、链接和旧只读项，途中替换、拒访、中断枚举并重复删除。R02。保留 TEST-110 外部编译反例，仅持 Directory::root 时尝试直接递归。检查平台层不含驱动名、暂存布局或历史命名规则。经运行库分别提交当前及兼容布局、仿冒目录、未知驱动和正本分片。另测无锁、异根锁、过期或替换锁、授权后父或目标替换、凭据伪造和跨范围复用。外部编译反例还覆盖克隆清扫凭据、凭据晚于锁存活、仅借锁签发及以相对路径或回调扩权。
- 预期结果：仅匹配根父目标范围和归属才处置，非空不升级，根不删，不跟随或改链接目标，未知及活动项保留，替换即停。只对确认不存在计缺失，逐项对账删除、缺失、跳过、失败和已知未完成，中断标总量未知。外部无凭据调用因缺少访问权或授权类型编译失败，合法调用正例可编译。布局识别只由运行库负责，持锁也不授权无关布局。平台核实不可伪造的授权、锁及根父目标身份与作用范围，失败时拒绝越权处置，逐项核对受保护对象身份、内容和权限不变。

### PLAT-111 批次预算和有界遍历

- 用例级别：L5
- 操作步骤：T09、T10，C08、C09、C10、C15、C16、C17。可控时钟下多文件混合临时占用、永久拒绝与重试间替换。逐一在枚举、核验、改权、删除、重试和等待边界消耗余额。独立构造超深、超宽、持续新增及长名大量失败，测峰值与刚好达限、越限分支。
- 预期结果：只重试可证瞬态且复核原身份，永久错误即停。共享截止为调用方期限与 2 秒较早者，最多 8 次重试、累计等待 200 ms，截到余额，子项不重置。流式遍历深度 32、96 句柄、10000 项、附加缓冲 1 MiB 任一耗尽即停且不跳核验。样本最多 16 条各 128 字节，报告至多 4 KiB，无绝对路径，保留分类计数、已知剩余、未知总量及截断标记。

### PLAT-112 同步操作迟到与责任移交

- 用例级别：L5
- 操作步骤：T10。分别暂停创建、写入、改权、删除直到外层超时或等待任务退出，同目标再请求操作、清理及停机，分别放行成功、失败和结果不明，检查执行记录、句柄和锁。
- 预期结果：停止后续正常调度，进行中调用不假作撤销，原执行者保留资源至明确移交，未确认不重做、不并发清理、不放锁。存活方取得最终状态，迟到创建有接收者或另授预算回滚，未决不能移作冷启动垃圾。

### PLAT-113 类型化错误与依赖方向

- 用例级别：L5
- 操作步骤：T12。运行 `cargo test --locked -p auriga-node --test workspace_dependency_rules`、`cargo tree --locked -p auriga-platform`、`cargo check --locked --workspace --all-targets`。遍历公开枚举匹配，对上述故障交换文案并观测消费分支。R03。在中立目录、暂存交付、历史清扫和回收入口逐层比对原始错误、平台转换、运行库处置及宿主结果。组合无副作用失败、已创建后写入或验证失败、补偿成功、补偿失败、部分删除和结果未知。分别触发启动关闭、恢复故障、暂忙和监督不可用，并对比文件占用、权限失败和身份不明。R03。沿平台进程入口、协议适配、运行库和宿主逐层匹配四类准入错误 Busy、RecoveryFault、Closed、Unavailable，另测接件后中立目录复核失败和系统创建失败。通过进程接口消费 auriga_platform::process::LaunchFault，检查启动返回类型及各层依赖。R06。对比修订前后的 cargo metadata --locked --no-deps 和依赖树，外部编译样本分别调用合法连接入口和私有异步适配模块。
- 预期结果：同步平台无工作区依赖，闭包无 Tokio、tracing、rusqlite，无新包。E01 监督与单次失败分离，E02 暂忙、持续故障、关闭分离，不重启或重投已接件，E03 未启动取消、回收后取消、回收错可辨。E04 越界、E05 链接重定向或类型、E06 非空与读取错、E07 身份、E08 设置验证恢复、E09 占用、E10 耗尽各可判定。阶段、必要系统码、责任、副作用无或已发生或可能或未知、完成度及重试依据不随文案改变。内部保留原始类别、阶段、系统码、副作用、回滚结果及其独立错误、责任方和重试依据。补偿不覆盖原错，未确认不得报告无副作用或成功。消费者按结构分支，权限或身份故障不得按占用重试。公开响应沿用既有分类与固定安全提示。四类准入结果、目录复核故障与系统创建失败可独立判断。暂忙在适配器等待，关闭后不再提交，持续回收故障交宿主处理，监督不可用单独上报。LaunchFault 不向协议消费者暴露 fs 类型，进程边界映射保留阶段、类别、必要系统码、副作用与回滚结果，不从文案恢复语义。process_adapter 在现有包内私有，其他协议模块仅依赖异步启动入口，外部无法直接调用或通过重导出访问，不增工作区 crate 或反向依赖。

### PLAT-114 嵌套诊断与错误链

- 用例级别：L5
- 操作步骤：T12，S01、S02、S03、S04、S05、S06。合成独立标记注入命令、参数、工作目录、基础继承覆写环境、凭据、正文、文件授权、清理样本、自由文本与底层错误。检查普通和美化 Debug、Display、外层派生、容器、转换、逐层 source、诊断日志、通知、快照及断言失败输出。R03。分别向原错和回滚错注入不同标记，同步检查内部结构化判定与客户端响应、事件、通知及诊断输出。R05。对成功与失败的观测样本分别在参数、环境、提示、原生标识和错误中加入合成标记，复核测试输出、断言失败、日志和落盘证据。
- 预期结果：标记命中数为零，仅输出安全计数、开关、流策略与允许的错误分类，程序仍可判断副作用、处置责任与重试。断言只报类别和命中数。两层内部错误仍可独立判定，公开面及错误链不暴露原始文本、路径、命令、凭据或敏感正文。观测器及验收判定只在内存比较原始数据，落盘仅有脱敏分类、计数与结论，不保存完整帧、环境快照或原生标识。

### PLAT-115 敏感包装编译边界与桌面消费

- 用例级别：L5
- 操作步骤：T13，S07、S08。平台和 client 旧路径分别测 T13-1 普通 Debug、T13-2 美化 Debug、T13-3 Display、T13-4 嵌套容器、T13-5 无格式化实现的内部值。T13-6 外部 crate 逐个编译 new 后读 .0、直接构造、解构、自动解引用、明文转换和序列化，配合法正例。T13-7 比较 expose_secret 引用身份。T13-8 运行桌面配对与轮询，检查接收端及日志。
- 预期结果：前三种和无格式化类型均精确为 `[REDACTED]`，嵌套无泄漏。前三个负例因字段私有失败，其余因无对应隐式能力失败。引用同址，Clone、Eq、PartialEq 保持条件约束。旧导入兼容，配对和轮询仅必要传参显式取值，失败断言及日志无原文。
