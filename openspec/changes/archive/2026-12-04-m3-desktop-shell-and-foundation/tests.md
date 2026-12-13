# Tests: M3-1 本机桌面程序身份核验、Tauri v2 桌面壳与前端工程基座

## 共用执行条件与真实边界

- **隔离临时数据目录、日志目录与独立通道端点**：所有平台原语、无头守护进程、桌面壳自动拉起/附着及 `auriga-blob` / 上行旁路用例均必须在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、隔离临时工作区及由此派生的短路径 `LocalOwnerEndpoint` 与 `LocalBlobIngressEndpoint`）中执行，严禁读写用户真实本地应用数据目录、生产配置、真实 `control.db` / `transcript.db` 或原生会话历史。
- **受管进程树与临时资源回收**：每条用例结束、超时或断言失败中止时，均须按序关闭测试客户端连接与桌面窗口实例、触发守护停机或整树强杀回收全部受管 Harness 主进程及子孙进程、等待 `auri` / `auri-desktop` 及 SQLite 专用写线程彻底退出释放 `host.lock`，并删除所有临时目录与短路径 Unix Domain Socket 残留。
- **跨平台验证与物理硬件真实边界**：自动化闭环在 Windows 物理机本地与 GitHub Actions 三平台（`windows-latest`、`ubuntu-latest` 配合 `xvfb-run`、`macos-latest`）分别验证 Rust 跨平台原语、桌面特性隔离编译、双内核 Playwright（`chromium` + `webkit`）及受控模拟桌面/守护探针；由于当前仅拥有 Windows 物理设备，**Linux / macOS 真实物理屏幕人工视觉观感与真实 Apple/Windows 商业代码签名链在缺乏物理硬件或签名凭据时于 `plan.md` 中如实记为 `not-run`**，严禁降级为 `LX` 或凭推断代签。
- **Release 串行基准与运行日志存储边界**：`DESK-003`（冷启动 `≤ 1.5 s`、热附着 `≤ 300 ms`）为独立 `#[ignore]` Release 串行基准测试，仅在 `cargo build --release -p auriga-node -p auriga-desktop --all-features --locked` 后串行执行，不混入 Debug 并行测试集；原始日志、基准耗时采样序列及浏览器报错截图均保存至被 `.gitignore` 忽略的 `testing/runs/m3-desktop-shell-and-foundation/` 目录（本文档仅以行内反引号文本提及，禁止写入 Markdown 超链接或用例执行结果）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 深层数据目录下仍生成合法短路径本机通道 | PLAT-010 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 拒绝受管子进程接入本机 Owner 通道 | PLAT-011 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 本机通道带超时读取与停机唤醒退出 | PLAT-014 |
| specs/host-platform/spec.md | 短路径本机 Owner 通道与对端用户及进程树核验 | 三平台对端可执行文件路径查询与文件共享删除读取 | PLAT-015 |
| specs/host-platform/spec.md | Rust 依赖许可证与供应链自动化门禁 | 自动化供应链合规校验通过 | PLAT-012、PLAT-016 |
| specs/host-daemon/spec.md | 无头守护启动、选主锁与确定性五步停机 | 守护启停选主互斥与停机后受管进程组归零 | DAEM-001 |
| specs/host-daemon/spec.md | 无头守护启动、选主锁与确定性五步停机 | 冷启动优先绑定监听并异步预热登录环境 | DAEM-013 |
| specs/host-daemon/spec.md | 本机 Owner 通道桌面程序核验准入与备选通道保留 | 本机通道按桌面路径核验区分 `LocalOwner` 与 `LocalAdmin` 并拒绝受管进程 | DAEM-014 |
| specs/desktop-shell/spec.md | Tauri v2 桌面壳分离构建与 `AttachedOwnerPipe` 自动附着 | 无头与桌面二进制特性隔离及自动拉起附着与重启连续性 | DESK-001、DESK-002、DESK-003 |
| specs/desktop-shell/spec.md | 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路 | `auriga-blob` 严格 `Origin` 校验、分片读取、非安全格式降级与上行旁路 | DESK-004、DESK-005 |
| specs/desktop-shell/spec.md | 桌面前端 SolidJS 工具链、五道样式防线与双内核自动化门禁 | 静态安全边界、五道样式防线与 Playwright 双内核回归通过 | DESK-006 |

## Cases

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

### DAEM-001 无头守护选主互斥与确定性五步停机后受管进程组归零

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 下开展互斥与停机回归：① 启动首宿主 A 守护进程并确认 `host.lock` 与本机通道就绪，在 A 存活期间对同一 `--data-dir` 启动第二个宿主 B（同时由独立线程尝试直接打开同一 `control.db` 写入）；② 在宿主 A 上保持一条活跃订阅并拉起模拟 ACP 子进程验证两轮停机（可优雅退出子进程与派生常驻孙进程且忽略 `stdin` EOF 挂起的子进程），分别发送 `auri stop` 与 `HostShutdown` 停机信号，停机后核查进程表（宿主、主子进程及孙进程 PID）、`active_dirty_sessions`、`host.lock` 与新宿主 C 重启抢锁，最后清理临时目录。
- 预期结果：第二个宿主 B 与并发写 `control.db` 均立即因锁争用失败退出；宿主 A 严格按五步完成停机：停止受理新连接、活跃连接收到 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 后关闭、`SessionActor` 收敛且受管主子进程与孙进程 PID 在 OS 进程表全部退出归零、双轨写线程排空并清空脏表、释放 `host.lock` 且宿主 C 正常重启抢锁。

### DAEM-013 冷启动优先绑定本机监听与异步登录环境按需收敛

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中配置受控测试入口（`HeadlessHost` 装配可控延迟 `LoginEnvProvider` 并在 Unix 真实路径同时测试慢速/挂起采集脚本，记录详细时序到 `testing/runs/m3-desktop-shell-and-foundation/`）：① **慢速采集不阻塞握手**：注入模拟耗时 `1.2 s` 才返回完整 `PATH` 与测试标记的登录环境采集任务，拉起无头宿主并立即测量从启动开始经本机 Owner 通道完成建连、`Hello`/`Welcome` 握手与 `HostStatus` 查询的挂钟耗时；② **首发 Harness 与 `HostDoctor` 按需收敛**：在后台预热尚未返回或刚完成临界窗口内，立即发起 `SessionCreate` + `SessionPrompt` 拉起仓库内输出自身继承环境变量的模拟 ACP 探针，并经本机通道发送 `CommandPayload::HostDoctor` 查询 `HostDoctorSummary.path_entries_count`，核查后台采集调用总次数与 Harness 实得环境；③ **采集挂起超时兜底与停机回收**：分别验证两组边界——（a）将模拟登录环境采集设为挂起 `> 10 s` 触发内部 `Duration::from_secs(3)` 有界超时，随后发起 `SessionCreate` + `SessionPrompt` 与 `CommandPayload::HostDoctor` 验证回退至过滤后的当前进程环境且非零 `path_entries_count` 在有界窗口收敛返回（无 Tokio runtime 阻塞或 panic）；（b）在后台采集挂起期间立即触发宿主五步停机，核查采样进程组退出归零，停机后清理全部受管进程与临时目录。
- 预期结果：① 即使登录环境采集持续 `1.2 s` 以上，本机 Owner 通道仍在采集完成前（如 `≤ 500 ms`）完成监听绑定并正常响应握手与 `HostStatus`（不阻塞桌面冷启动附着）；② 后台登录环境采集全程仅执行 `1` 次（`OnceCell` 单次预热），首次拉起 Harness 按需等待该采集收敛后将完整登录 `PATH` 注入受管子进程，且 `CommandPayload::HostDoctor` 非阻塞返回更新后的 `HostDoctorSummary.path_entries_count`；③ 当登录 Shell 挂起时，宿主在约 `3 s` 有界超时后平稳回退至过滤后的当前进程环境继续拉起 Harness 与返回 `HostDoctorSummary` 摘要（不无限挂起、不崩溃、零泄漏敏感环境变量值），且采集期间触发停机时后台采样进程组彻底退出归零。

### DAEM-014 本机 Owner 通道桌面路径核验准入矩阵、受管进程树拒绝与 `InProcessHost` 保留

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区启动 `HeadlessHost`（测试配置中将 `trusted_desktop_executables` 指向经编译的测试桌面客户端桩路径 A，另起一组不配置受托路径即白名单为空的对照组）：① **受托桌面 + `LocalWorkbench`**：由可执行文件 A 连接本机 Owner 通道发送 `Hello(ClientKind::LocalWorkbench)`，记录 `Welcome.grantedScope` 并执行 `SessionCreate`、`SessionPrompt` 与 `Subscribe(CursorStream)`；② **非受托同用户程序伪报 `LocalWorkbench`**：由另一不同路径的同用户可执行文件 B（以及向空白名单对照组连接）连接同一本机通道故意发送 `Hello(ClientKind::LocalWorkbench)`，记录 `Welcome.grantedScope` 并依次发送 `SessionCreate`、`SessionPrompt`、`ApprovalDecide` 与 `Subscribe(SessionsSummary)` / `Subscribe(CursorStream)`，同时尝试设置环境变量测试是否存在后门绕过；③ **受托路径但非桌面形态**：由可执行文件 A 发送 `Hello(ClientKind::LocalAdminCli)` 验证权限降级；④ **受管子进程树拦截**：由宿主通过 `ManagedProcessRegistry` 拉起受管模拟子进程（即使复制自路径 A 或其孙进程）尝试连接本机 Owner 通道；⑤ **`InProcessHost` 备选保留验证**：通过 `ControlPlaneApp::open_in_process_channel()`（`InProcessProtocolClient`）在同一宿主逻辑下验证进程内 `LocalOwner` 会话闭环并检查 `TrustGate` 已移除 `S1VerifiedDesktop`，最后停机清理进程树与临时目录。
- 预期结果：① 仅可执行文件 A 且自报 `ClientKind::LocalWorkbench` 精确获授 `AccessScope::LocalOwner`，可执行全部会话创建、输入与流式订阅；② 非受托程序 B（及空白名单下任意外连）即便伪报 `LocalWorkbench` 也严格最多获授 `AccessScope::LocalAdmin`（环境变量无法覆盖白名单），其全部会话读写与订阅请求均返回 `Unauthorized`；③ 可执行文件 A 自报 `LocalAdminCli` 同样仅获授 `AccessScope::LocalAdmin`；④ 受管子进程树连接在完成握手前即被 `LocalOwnerListener` 识别拒绝断开；⑤ `InProcessHost` 进程内通道仍完整可用且无 `S1VerifiedDesktop` 残留。

### DESK-001 无头 `auri` 零 GUI 传递依赖检查与 `desktop-shell` 分离构建

- 用例级别：L1/L3（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行默认特性与 `desktop-shell` 可选特性隔离检查：① 在不启用任何额外特性下运行 `cargo tree -p auriga-node --bin auri --edges normal` 与 `cargo build -p auriga-node --bin auri --locked`（在 Linux 上额外对生成的 `auri` 二进制运行 `ldd` 检查动态库链接）；② 运行 `cargo build -p auriga-desktop --bin auri-desktop --locked` 与 `cargo test -p auriga-node -p auriga-desktop --all-features --lib --locked`；③ 在 `crates/node/tests/` 下验证不启用 `desktop-shell` 时无头测试集（含 `InProcessHost` 通道测试）全量编译与运行不受影响。
- 预期结果：① 默认特性下 `auri` 二进制依赖树与动态库链接中**零出现 `tauri`、`wry`、`tao`、`libwebkit2gtk` 或 `gtk` 等桌面图形运行时依赖**；② 单独构建 `-p auriga-desktop` 成功编译交付 `auri-desktop` 二进制并全绿通过桌面壳单元测试；③ 无头默认构建与 `InProcessHost` 通道保持全绿零回退。

### DESK-002 `AttachedOwnerPipe` 自动拉起附着、桌面重启连续性、异常失联提示与活跃任务钩子

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区中，使用 `auriga_node::desktop` 公共附着客户端模块及正式编译的 `auri-desktop`（传入 `--data-dir`、`--log-dir` 与受控无害退出标志 `--smoke-exit-after-ready` 验证真实窗口进程启动与退出）配合仓库内确定性模拟 ACP 子进程桩开展测试：① **自动拉起与有界退避附着**：确认无存活守护时启动桌面实例，观测其经 `LocalOwnerEndpoint::for_data_dir` 探测未存活后自动通过 `spawn_detached_daemon` 后台拉起同目录 `auri daemon` 并在 `50ms..1000ms` 退避窗口内完成 `Hello(LocalWorkbench)` 握手获取 `LocalOwner`（核对 `desktop_bootstrap_state`）；② **桌面退出并重启不中断后台 `Run`**：经已附着的桌面通道创建工作区/会话并发送长运行 `SessionPrompt` 使模拟 ACP 子进程进入持续输出与未完结 `Run` 状态（记录守护 PID、受管 ACP PID 与会话 `generation`），随后直接退出关闭桌面进程/客户端（不发送 `HostShutdown`），验证后台进程存活后立即重新启动第二轮 `auri-desktop` 实例（及附着客户端）热附着同一数据目录并恢复订阅该会话；③ **活跃任务关窗/停机提醒钩子**：保持存在活跃 `Run` 或待决权限审批时调用 `desktop_query_close_guard`，随后使运行与审批全部完结后再调用一次；④ **后台宿主意外退出与锁占位不可达**：强杀后台 `auri daemon` 进程（并另测锁定 `host.lock` 但不监听通道的孤立占位场景），观测桌面端 IPC 事件与状态回报，核查桌面退出与启动过程中 `host.lock` 文件存在性，最后执行 `auri stop` 清理全部进程树与临时目录。
- 预期结果：① 无存活守护时桌面自动后台拉起 `auri daemon` 并顺利附着获得 `LocalOwner`；② 桌面退出重启全过程中，后台 `auri daemon` PID、受管模拟 ACP 子进程 PID 与活跃会话代际 `generation` 均保持同一且持续流式推进（零中断、零重新拉起 ACP），重启后新桌面端无缝热附着并续接观测同一会话；③ 存在活跃任务或待决审批时 `desktop_query_close_guard` 精确返回对应非零活跃计数供关窗/停机提示钩子拦截确认，全空闲后计数归零；④ 后台宿主意外退出或通道不可达时，桌面端明确向前端派发宿主失联/异常退出错误通知，**绝不私自删除或覆写 `host.lock`**。

### DESK-003 Release 模式下 `auri-desktop` 冷启动 ≤ `1.5 s` 与热附着 ≤ `300 ms` 性能基准

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DESK-003: M3 desktop shell release startup/attach baseline"]` Release 串行基准测试，先执行 `npm run build:web && cargo build --release -p auriga-node -p auriga-desktop --all-features --locked`，再在隔离临时 `--data-dir` 与 `--log-dir` 中以 `cargo test --release -p auriga-desktop -- --ignored desk_003_ --test-threads=1 --nocapture` 实测两组指标（测试函数体内须首先断言真实图形窗口显示环境与已编译 Release `auri-desktop` 就绪，**缺失前提时必须显式 `panic!` 失败，严禁静默 `return` 报 `ok` 假阳性**；无头 CI 或缺少图形显示硬件的环境验收执行前**不触发运行并如实记为 `not-run`**；原始采样保存至 `testing/runs/m3-desktop-shell-and-foundation/`）：① **冷启动基准**：在无守护进程运行前提下连续测 5 轮，启动 Release `auri-desktop --data-dir <dir> --log-dir <dir> --smoke-exit-after-ready`，测量至完成自动拉起守护、`LocalOwner` 附着并触发前端可交互首屏就绪回执的挂钟耗时；② **热附着基准**：预启动 Release `auri daemon` 至就绪态后连续测 5 轮，测量启动附着至完成 `Hello`/`Welcome(LocalOwner)` 与 `desktop_bootstrap_state` 握手的挂钟耗时。
- 预期结果：在具备完整桌面窗口环境的 Windows 物理机 Release 串行实测中：① 冷启动到可交互就绪目标耗时满足 `≤ 1.5 s`；② 宿主已就绪时热附着握手耗时满足 `≤ 300 ms`；缺失图形显示硬件的环境不运行并严格记录 `not-run`（若误触发则 `panic!` 拦截假阳性）。

### DESK-004 桌面窗口严格 CSP、最小 `capabilities` 与外部导航阻断校验

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：对 `crates/node` 中 Tauri 配置文件（`tauri.conf.json`）、`capabilities/main.json` 与窗口构建/导航守卫代码执行静态断言与集成测试（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）：① 解析主窗口 CSP 字符串，断言包含 `default-src 'self'`、`script-src 'self'`、`style-src 'self'`、`object-src 'none'`、`frame-ancestors 'none'`、`base-uri 'self'`，且严格禁止出现 `unsafe-inline`、`unsafe-eval`、`*`、外部 HTTP(S) 脚本或外部 `connect-src`；② 解析 `capabilities/main.json` 与 `Cargo.toml`，核查 `windows` 仅限定 `["main"]`，`permissions` 仅含最小核心必需权限与显式注册的本应用命令（`desktop_bootstrap_state`、`desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard`、`desktop_pick_directory`），且依赖图未启用 `tauri-plugin-shell`、`tauri-plugin-fs` 或任何宽泛文件/进程执行插件；③ 对窗口 `.on_navigation` 与 `.on_new_window` 守卫函数传入本应用平台本地源 URL 以及 `https://example.com`、`http://127.0.0.1:9999`、`file:///etc/passwd`、`javascript:alert(1)` 等外部/危险 URL 验证拦截判定。
- 预期结果：① CSP 策略完全封闭，零放行内联脚本、`eval` 及任何外部连接源；② `capabilities` 严格遵循最小权限白名单，无任意 Shell 或全盘文件系统授权；③ 仅本应用平台本地源导航获准放行，所有外部 HTTP(S)/`file:`/`javascript:` 导航及新开窗口请求均被拦截返回阻止。

### DESK-005 `auriga-blob` 严格 `Origin` 校验、`206 Range`、安全降级、路径防穿越与本机上行旁路

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 测试集（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）的隔离临时 `blobs_dir`（按 `auriga_transcript_store::blob_file_path` 生成合法 `16..=64` 位 `[a-z0-9-]` 无扩展名两级分片 `blobs_dir/<prefix>/<blob_id>`）与双通道环境下执行校验：① **三平台 `Origin` 与窗口标签校验**：验证 Windows `http://tauri.localhost`、Linux `tauri://localhost` 与 macOS `tauri://localhost` 各自平台主窗口（`webview_label == "main"`）合法 `blob_id` 请求放行，同时测试**缺失 `Origin`**、**多值 `Origin`**、**伪造外部 `Origin`（`https://evil.example`）**、**跨平台错配 `Origin`（如 Windows 下传 `tauri://localhost`）**、**非 `"main"` 子窗口标签**、**非 `GET` 方法（`POST`）**及**非法路径/含点号或穿越（`../secret`、`evil.svg`、`a/b`、`a\b`）**；② **`206 Range`、共享删读与三大安全响应头**：向合法分片写入 `3 MiB` 二进制载荷及 PNG 魔数样本，测试带 `Range: bytes=0-65535` 分片读取（含打开后删除磁盘路径仍读完剩余分片验证）、无 `Range` 请求 `3 MiB`（超过 `2 MiB` 单响应硬上限）载荷、以及非法越界 `Range: bytes=9999999-`，核查全部响应状态码与响应头；③ **基于内容魔数的非安全主动格式降级**：在合法无扩展名 `blob_id` 分片中分别写入 `<svg><script>alert(1)</script></svg>`、`<html><script>...</script></html>`、`<?xml ...?>` 主动文本载荷、任意非 UTF-8 未知二进制载荷，以及标准魔数头 PNG/JPEG/WebP/GIF 样本，核对响应 `Content-Type`；④ **经 `TrustGate` 鉴权的本机临时附件上行旁路与 `BlobLeaseRelease` 释放**：通过受托桌面通道连接 `LocalBlobIngressEndpoint`（同时测试在 JSON 元数据中伪造 `ownerClientId: "remote:spoofed"` 的情形），上行超过控制帧 `256 KiB` 上限的 `512 KiB` 临时附件，同时测试**超 `16 MiB` 分配前拒绝**、**超 `4096 B` 元数据头拒绝**、**慢速半开连接读超时**、**非受托程序及受管进程树连接被拒绝**，以及**守护五步停机后旁路监听退出与套接字清理**；确认上行租约经 `TrustGate` + `ControlPlaneApp` 落盘且归属固定为权威 `"local:owner"` 后，通过 `SessionPrompt` / `BlobLeaseRelease` 校验归属一致与释放彻底，最后清理全部进程与临时目录。
- 预期结果：① 合法平台主窗口 `Origin` 与合法无扩展名 `blobId` `GET` 请求正常定位两级分片放行；缺失/多值/伪造/错配 `Origin` 及非 `"main"` 窗口一律返回 `403`（零返回 `Access-Control-Allow-Origin` 且零泄漏内容），非 `GET` 返回 `405`，含 `.`/`..`/`/`/`\` 的非法路径在触及文件系统前立即拒绝；② 合法分片请求返回 `206` 与精确 `Content-Range`、无 `Range` 超 `2 MiB` 返回 `413`、非法 `Range` 返回 `416` 及 `Content-Range: bytes */<len>`，所有成功下行响应均固定附加 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`、`Access-Control-Allow-Origin: <MAIN_ORIGIN>` 与 `Vary: Origin`；③ 合法分片内含 `<svg>`/`<html>`/`<?xml>` 主动文本强制降级为 `text/plain; charset=utf-8`，未知二进制降级为 `application/octet-stream`，仅合法魔数位图返回对应 `image/*`；④ `512 KiB` 临时附件绕过 `256 KiB` 控制帧上限经 `TrustGate`（授 `LocalOwner`）与 `ControlPlaneApp::stage_ephemeral_blob` 落盘，伪造 `ownerClientId` 被服务端忽略、租约归属恒为 `"local:owner"`，超限/越权/受管/慢连接均被拦截，停机后旁路监听与短路径 UDS 归零清理，`BlobLeaseRelease` 执行后磁盘与库内临时租约彻底清除。

### DESK-006 前端两包边界、SolidJS 静态规则、五道样式防线与 Playwright Blink + WebKit 双内核回归

- 用例级别：L1/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在仓库根目录与 `clients/` 执行全量前端静态门禁、单元测试及双内核 Playwright 端到端测试（`npm run check:web`）：① **两包与分层静态检查**：核查 `@auriga/contract-client` `tsconfig.json` 保持 `"lib": ["ES2023"]` 且全源码零 DOM 与零 `@tauri-apps/*` 引用；确认 `clients/package.json` 已切换至兼容 TS 编译器 API 的 `5.x` 稳定版本且 `vite build`（输出 `dist/web/`）与 `tsc --build`（`dist/main.js`）互不覆盖；运行 ESLint（`eslint-plugin-solid` 错误级开启 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml`）与 `clients/tests/security-boundaries.test.mjs`、`workspace-boundaries.test.mjs` 扫描全部源码，验证 `@auriga/desktop-workbench` 严格遵守 `styles → components/timeline → workbench` 单向导入及零原生 `<select>` / 零 `innerHTML` 等危险注入接口（含负向自检用例）；② **Playwright 双内核端到端渲染与交互回归**：同时在 `chromium`（Blink）与 `webkit`（WebKit）两个项目下加载由 Vite 构建至 `dist/web/` 并通过 `HostPlatformPort` 测试桩运行的 SolidJS 桌面冒烟壳页面，依次验证：a) 动态切换 `<html data-platform="tauri-windows">`、`tauri-macos`、`tauri-linux`，读取并断言 `--safe-top`、`--safe-right`、`--safe-bottom`、`--safe-left` 语义变量及顶栏避让计算几何值变化；b) 操作 `@kobalte/core` 弹出控件完成展开、选项切换与关闭（确认无原生 `<select>` DOM 节点）；c) 向 `.scroll-region` 注入超宽不可换行长字符串与长列表项，在窄视口下测量页面根节点与外层容器的 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`；d) 在触发响应式状态高频更新期间向输入框连续键入字符验证 `document.activeElement` 聚焦稳定；e) 全程监听 `pageerror` 与 `console.error`；③ **三平台 CI 流水线检查**：核查 `.github/workflows/ci.yml` 已在 `windows-latest`、`ubuntu-latest`（配置 Node + `npm run build:web` + WebKitGTK 依赖 + `xvfb-run` 桌面探针）与 `macos-latest`（配置 Node + `npm run build:web`）全覆盖 `--all-features` 编译测试以及 Playwright `chromium` + `webkit` 检查（物理屏视觉与商业签名在无设备环境下如实记 `not-run`）。
- 预期结果：① `@auriga/contract-client` 零 DOM 与零 `@tauri-apps/*` 耦合，`vite build` 与 `tsc --build` 产物互不踩踏，`desktop-workbench` 反向分层导入与任意 `innerHTML` / `solid/no-innerhtml` / 响应式破坏写法均被静态门禁拦截报错，全仓正常源码通过零违规；② Playwright `chromium` 与 `webkit` 双内核全部用例全绿通过：三平台 `data-platform` 安全区变量准确生效、Kobalte 弹出控件可访问交互正常、`.scroll-region` 受限容器无任何水平或垂直外溢、高频更新下输入框焦点零丢失、全程零控制台报错与零未捕获脚本异常；③ `.github/workflows/ci.yml` 三平台干净环境 `--all-features` 与双内核门禁完整就位。
