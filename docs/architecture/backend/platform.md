# 三平台原语与宿主生命周期

本文定义 Auriga 在 **Windows、macOS、Linux** 三大操作系统上的平台原语封装边界、宿主运行形态、异步任务所有权树与确定性停机顺序，以及远程网关的热插拔机制。总体结构见 [总体系统架构](../overview.md)，模块边界见 [后端模块职责](overview.md)，安全边界见 [安全与威胁模型](../security.md)，数据迁移与性能基线见 [运行与质量基线](../operations.md)。

## 1. 三平台系统原语矩阵

Auriga 的控制面与存储收敛于当前操作系统用户的单一宿主进程（禁止以系统 `root` / 服务账户运行），底层系统差异与 `unsafe` 边界统一收口于 `crates/platform`（包名 `auriga-platform`，启用 `unsafe_op_in_unsafe_fn = "deny"`）：

[系统目录解析](../../../crates/platform/src/paths.rs)提供各平台的默认数据和日志目录。[本机布局](../../../crates/node/src/host_paths.rs)在非特权身份下确定双库、锁与载荷路径，选择排除目标。平台只对传入路径执行排除操作。桌面与 CLI 基于相同根目录计算附着端点。桌面探锁后立即释放，运行期独占锁由节点持有。下表列出组合后的宿主行为。

[节点](../../../crates/node/src/keyvault.rs)和[桌面](../../../clients/apps/desktop/src-tauri/src/keyvault_adapter.rs)在各自入口解析 Linux 密钥文件降级授权。显式开启参数优先，其次为 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK` 的有效布尔值，再读取数据目录中 `auriga.toml` 的 `[security]` 下 `allow_linux_keyfile_fallback`。未取得有效授权时默认拒绝降级。平台只执行传入的策略。

| 平台能力 | Windows | macOS | Linux |
|---|---|---|---|
| **宿主本地应用数据目录（双库物理分置）** | `%LOCALAPPDATA%\Auriga`（存放 `control.db`、`transcript.db`、`blobs/` 与隔离运行态目录 `runtime/staged-attachments/`，排除漫游配置） | `~/Library/Application Support/Auriga`（存放 `control.db`、`transcript.db`、`blobs/` 与 `runtime/staged-attachments/`；`transcript.db` 与 `blobs/` 标记 `com.apple.metadata:com_apple_backup_excludeItem` 排除系统云同步） | `$XDG_DATA_HOME/auriga`（存放 `control.db`、`transcript.db`、`blobs/` 与 `runtime/staged-attachments/`） |
| **节点与设备密钥保管** | DPAPI（当前用户范围，`CRYPTPROTECT_UI_FORBIDDEN`，严禁 `CRYPTPROTECT_LOCAL_MACHINE`；优先 TPM / CNG 不可导出密钥） | Keychain（优先 Secure Enclave 不可导出密钥） | Secret Service（无桌面密钥环环境**默认拒绝启动**；仅显式指定权限为 `0600` 且属主为当前用户的密钥文件时降级放行，并在节点状态与界面明确标记降级保护） |
| **本机 Owner 通道与短路径约束** | Named Pipe + 当前用户 SID 精确校验 + `GetNamedPipeClientProcessId` 对端进程核验 + `PeekNamedPipe` 非阻塞超时探测与唤醒停机 | 用户专属 `0700` 短临时目录 Unix Domain Socket（规避 `sun_path` **104 字节**内核上限，锁文件记录实际地址）+ `LOCAL_PEERCRED` / `getpeereid` 与 `LOCAL_PEERPID` 核验 + `poll` 中断受理（消除 `O_NONBLOCK` 继承） | `$XDG_RUNTIME_DIR/auriga/` 短路径 Unix Domain Socket（规避 108 字节上限）+ `SO_PEERCRED`（uid + pid）核验 + `poll` 中断受理 |
| **数据目录独占锁** | 操作系统文件独占锁（`LockFileEx`） | `flock` 文件独占锁 | `flock` 文件独占锁 |
| **受管子进程回收** | `CREATE_SUSPENDED \| CREATE_NO_WINDOW`（无控制台窗口）绑定 `KILL_ON_JOB_CLOSE` 作业对象（兼作 `IsProcessInJob` 进程树身份核对） | 标准 Unix 独立进程组（`process_group(0)` + 组长未 `wait` 前 `-pgid` `SIGTERM` → `SIGKILL` + `stdin` EOF） | 标准 Unix 独立进程组（同 macOS，额外挂载 `PR_SET_PDEATHSIG(SIGTERM)` 防宿主强杀孤儿化） |
| **本地网络与路由变动只读监听（`net_watch`）** | `NotifyIpInterfaceChange` + `NotifyRouteChange2`（退出严格先 `CancelMibChangeNotify2` 再停防抖线程与释放上下文，半初始化失败即撤销） | `PF_ROUTE` 原始监控套接字 + `pipe` + `fcntl(FD_CLOEXEC / O_NONBLOCK)` + `poll` | `AF_NETLINK` (`RTMGRP_LINK \| RTMGRP_IPV4_IFADDR \| ...`) + `pipe2` + `poll` |

- 拉起受管 Harness 子进程时严禁经过 Shell 字符串拼接，采用可执行文件绝对路径与显式 `stdio` 句柄白名单直接拉起，并清除指向本机 Owner 通道的环境变量（见 [ADR-0005](../decisions.md)）。
- Windows 分离启动守护进程时，子进程使用空标准流，并阻止继承调用方的标准流句柄，避免调用方等待管道关闭。构建登录环境快照时过滤含 `=` 的伪变量名，避免把盘符工作目录等内部状态传给子进程。
- **Windows 两阶段可执行发现与受限 npm `.cmd` shim 静态解析**：Windows 保持无 Shell 红线，严禁经 `cmd.exe` 或 PowerShell 拉起任意 `.cmd`/`.bat`/`.ps1` 或 POSIX `#!/bin/sh` 脚本；针对全球主流 Node.js CLI 在 Windows npm 全局目录仅生成 `<tool>.cmd` 与同目录无扩展名 `#!/bin/sh` 脚本的场景，[`crates/platform`](../../../crates/platform/src/cmd_shim.rs) 实施两阶段确定性发现与静态解包：
  1. **第一阶段全 `PATH` 原生二进制优先**：对不含扩展名的命令名，第一轮扫描全量 `PATH` 仅匹配原生 `.exe` / `.com`（移除空扩展名盲目命中），确保同目录 POSIX `#!/bin/sh` 脚本永不被误命中，且后序 `PATH` 中的原生 `.exe` 永不被前序 `.cmd` 遮蔽；
  2. **第二阶段受限 `.cmd` shim 静态解析**：仅当全量 `PATH` 未命中原生 `.exe` / `.com` 时，第二轮扫描 `PATH` 中首个 `<tool>.cmd`（及显式配置的 `.cmd`）执行只读静态解析（`<= 4 KiB` 上限、拒绝引号、尾点、NTFS ADS、控制字符、Shell 元字符、环境变量二次展开、UNC 前缀与危险 Node 标志，白名单标准现代/旧版 `cmd-shim` 模板、可选静态安全 Node 运行时标志、双端物理 `canonicalize` 兼容 `nvm-windows`/`fnm` Junction 并严格校验入口位于 shim 同目录或受控 `node_modules` 子树内、扩展名限定 `.js`/`.mjs`/`.cjs`）；
  3. **固定前缀分离与展示保留**：`node.exe` 优先定位 shim 同目录其次生效 `LoginEnvSnapshot` 的 `PATH`，`HarnessCommandSpec` 物理分离 `fixed_prefix_args`（Node 标志 + 规范化 JS 入口）与可被 `customArgs` 覆写的 `args`，始终无 Shell 直启 `node.exe` 并绑定 Job Object，同时保留原始 `.cmd` 路径供配置展示与 `auri doctor` 诊断；任意非标准 `.cmd`、可疑语法、越界逃逸、缺失原生 `node.exe` 及一切 `.bat`/`.ps1` 一律 Fail-Close 拦截。
- **登录环境 `PATH` 安全快照采集**：针对 macOS / Linux 下桌面双击启动或服务模式不加载用户 `.zshrc` / `.bashrc` 导致工具链（如 Homebrew、`cargo`、`node`、`pnpm`、`mise`）缺失的问题，`crates/platform` 在宿主启动后台异步预热（3 秒有界超时，不阻塞本机通道冷启动）及本机显式触发 `harness_reload_env` 重载时，以非拼接参数安全调用用户登录 Shell（先输出哨兵标记，Linux 通过 `/usr/bin/env -0`、macOS 通过 `/usr/bin/awk` 遍历 `ENVIRON` 输出 NUL 分隔变量，避开 macOS BSD `env` 不支持 `-0`）采集基础环境快照；常规读取零阻塞命中快照，拉起 Harness 时采用无 Shell 直接 `exec` 注入并支持启动配置按项覆盖（见 [ADR-0017](../decisions.md)、[ADR-0028](../decisions.md)）。
- **系统浏览器**。平台检查 Web 地址语法，拒绝非回环明文地址并无 Shell 调用系统浏览器。[ACP 授权解析](../../../crates/harness-protocol/src/engines/acp/external_auth.rs)负责授权白名单、原因码和脱敏展示。控制面只允许本机所有者操作待决授权，宿主调用系统前重新执行同一授权校验。
- **工作区路径规范化**：`crates/platform` 统一封装三平台物理路径规范化规则（消除 Windows 盘符大小写与 `\\?\` 扩展长路径前缀差异，解析 macOS `/var` → `/private/var` 等系统级符号链接），确保工作区注册与外部原生会话按同一物理目录准确归组。

### 启动监督与实例责任

`auriga-platform` 的进程级监督池在四条创建线程和一条回收线程都就绪后发布。初始化失败关闭并等待已创建的线程退出。每件启动同时占用一份启动许可和一个交接槽。排队与创建合计最多 64 件，交接表共 128 槽。创建结束归还启动许可，已取消的排队项实际离队才归还。只有整包接管、确认无资源或完成回收才释放交接槽。协议层通过版本变更唤醒异步等待者，只能重投尚未受理的请求。

票据按代次区分未启动、创建失败、已接管、已回收、回收失败与无法确认。未接管资源由回收线程先关管道再终止组。已接管组由连接持有，失败时保留登记、句柄与未收尾的读写线程。Windows 等待进程对象和作业归零。绑定作业失败时，主线程保持挂起，恢复只检查创建时保留的原进程句柄。已退出则跳过终止，否则请求终止并按剩余期限再确认。拒绝访问不代表进程已退出。查询失败或超时仍保留登记。Unix 在收割组长前检查存活管道和组成员。失去身份证据时禁止继续向旧组号发信号。本机连接无法排除受管来源时拒绝准入。

Node 为每个实例启动一个恢复线程。登记组归还失败和未接管组回收失败分别唤醒该线程，空闲时休眠。每轮每路最多重试 8 件，登记组共享 500 毫秒，未接管组仍由监督池回收。持续失败从 100 毫秒退避至 5 秒。停机唤醒同一线程，等待者超时不会撤销关停。快照分路记录尝试、成功、失败、身份不明、在途及剩余数。未确认身份的记录继续占用资源，不能自动重试或提前放锁。

平台进程票据以 `LaunchFault` 传递启动失败，区分范围关闭、待恢复、监督不可用、系统创建失败与目录错误。繁忙仅对尚未受理的请求等待通知。暂存和目录错误在驱动运行库保留阶段、类别、系统码、副作用和回滚结果，在宿主对外边界映射到原合同。

### 受控目录和暂存

运行库从注册插件确定准确的历史清理目录。宿主取得独占锁时冻结用途范围，普通锁不具备历史清理授权。平台每次核验锁、根、父子关系及实体身份。升级时若旧目录继承的权限不符合要求，探测和暂存拒用，不能退回工作区。先停机并备份，核实目录来源和权限后由所有者处理。不要递归放宽权限或删除正本。已确认的历史孤儿按单独的清理授权处理。

| 平台 | 内部操作 | 向外部进程交付 |
| --- | --- | --- |
| Windows | 目录句柄禁止共享删除，拒绝重解析点，核对卷和文件 ID，按句柄删除。私有目录和文件阻断继承，访问控制列表仅显式授予启动用户读写、属性及清理权限，目录另含遍历和枚举 | 交付前复核身份、权限与可写属性。不给管理员组、服务或 SYSTEM 附加授权，既有目录不自动修复 |
| Linux | 在固定父描述符下使用 openat、mkdirat、unlinkat，不跟随链接，比较设备与 inode，目录 0700、文件 0600 | 复核属主、类型、模式和链接数。删除前重验父与叶，同用户改名仍有窗口 |
| macOS | 与 Linux 同样相对父描述符执行，另检查扩展访问控制 | 路径交付前重验，拒绝无法核实的扩展授权 |

中立工作目录在实际启动前重验空状态。可信 Unix 共享临时根只允许在粘滞位保护下独占创建首层随机目录。外部进程重新解析路径时仍可能遇到同用户替换。暂存副本始终按宿主启动用户读写，远程客户端身份不参与系统授权。每次从正本独立复制，禁止把改写结果回存。

清理按批共享单调截止时间，最多 2 秒、8 次重试、累计等待 200 毫秒，流式遍历最多 32 层、10000 项。只重试有身份依据的暂时占用。结果区分删除、缺失、跳过、失败和未完成，枚举中断标记总量未知，最多保留 16 条无路径样本。等待超时不会中断已进入内核的调用。会话保留实例租约和排他访问，迟到结果归原执行者，关闭时停止接收新交付并等待实际完成。

## 2. 宿主运行形态与桌面接入模式

桌面端在三平台上统一通过同一套协议帧编解码接入宿主（优先采用“单一独立守护进程 + 桌面始终附着”拓扑，见 [ADR-0017](../decisions.md)）：

1. **无头守护进程与首选本地宿主形态（`auri daemon`）**：启动第一步对 `host.lock` 执行非阻塞 `try_lock_exclusive()`；抢锁成功说明无存活宿主（可安全清理残留短路径 UDS 文件），暴露本机 Owner 通道。该形态既支撑无图形界面服务器部署（会话交互由已配对远程客户端完成，本机 CLI 只做管理与应急，见 [ADR-0004](../decisions.md)），也是桌面端自动拉起并附着的首选本地宿主形态，使桌面界面升级、刷新或退出均不中断后台运行中的 `Run` 与受管子进程。
2. **本机通道附着模式（`AttachedOwnerPipe`）**：桌面端检测或拉起本地守护进程后，在有界指数退避窗口（总计 `500ms~1s`，规避守护进程刚抢到锁尚未完成 Socket `listen` 的冷启动竞态）连接本机 Owner 通道，核验对端身份、桌面程序身份与首帧 `Hello` 协议版本后以 `LocalOwner` 范围附着接入（保留 `InProcessHost` 进程内宿主作为特定平台核验受限时的备选回退）。`auriga-blob` 旁路读取不与控制流混用同一条管道连接，优先由同用户桌面壳凭只读定位元数据直接按 `Range` 只读打开宿主本地 `blobs/` 文件（Windows 启用 `FILE_SHARE_READ | FILE_SHARE_DELETE`）或走专用短连接旁路，根除大载荷队头阻塞。若附着期间后台宿主意外退出，桌面端明确提示原宿主已终止并由用户确认是否重新拉起；若内核锁确认被占且退避重试后通道仍不可达，则明确报错退出，不自动删除锁文件。
3. **桌面多节点连接池与探活**：`auri-desktop` 始终直启并附着本机宿主（详见 [ADR-0027](../decisions.md) 取代原纯远程与首次模式引导），同时经 Rust 侧 `RemoteNodePool` 在内存流式连接已配对远程节点（零本地远程会话落库），并自动拦截踢出同 `nodeId` 自连回环。`RemoteNodePool` 联动 `auriga-platform::net_watch`（受限容器初始化失败自动记脱敏告警降级不阻断主程）、墙钟跳变检查（含时间回拨守卫）、IPC 主动探活与常规心跳四路单飞触发 `2s` Ping 识别半开死连接（详见 [ADR-0017](../decisions.md)、[ADR-0022](../decisions.md)、[ADR-0027](../decisions.md)）。

## 3. 异步运行时、任务所有权与确定性停机

（决策背景见 [ADR-0012](../decisions.md)。）

- **运行时与线程边界**：宿主统一采用 `tokio` 多线程异步运行时；`control.db` 与 `transcript.db` 各由一个专用系统线程独占写入，经有界通道接收请求，异步任务内严禁直接执行阻塞文件或数据库 I/O。
- **等待与取消**。所有邮箱与连接缓冲均有界，不跨 `await` 持有标准库同步锁。写入确认通过异步通道返回，超时由调用侧处理。会话串行化与写入分工见[控制面](overview.md#25-node-内部控制面)。
- **结构化任务树与停机顺序**：所有长生命周期任务挂在宿主根任务下（分为连接受理、会话监督树、双轨存储写线程三支），每层父任务持有子任务的取消令牌与 `JoinSet`。宿主收到退出指令或系统信号时，严格按以下五步收敛：
  1. 关闭本实例启动范围，撤销未接管请求，停止网络与本机 Owner 通道的新连接受理；
  2. 向活跃连接下发停机 `Goodbye` 并排空客户端连接；
  3. 经监督者收敛全部 `SessionActor`，并按平台标准原语回收受管子进程组（Unix 严禁在完成 `-pgid` 信号发送与组排空前释放根子进程句柄，防止内核复用 PGID）；
     同时等待本实例暂存租约、待交付和未完成回收归零。超时返回计数，后续调用继续等待同一次关闭。启动回滚与异常析构同样保留目录锁，其他实例可继续工作。
  4. 等待双轨 SQLite 专用写线程完整 `join`，并清空 `transcript.db` 的 `active_dirty_sessions` 记录；
  5. 释放 `host.lock` 数据目录文件锁。

[启动监督池实例化](../../plans/backend-refactor/harness-protocol-runtime.md#31-常驻进程启动监督)后的回收归入第 3 步。运行库停止受理启动请求并收敛在途创建，待该池创建的受管进程组全部回收后，再等待监督线程退出。节点停机只关闭自身持有的运行库资源。

### 展示写入与排空

原生根线程明确带有不同回合标识的通知不投影到当前执行。子线程按自己的回合和已登记的委派处理。标准 ACP 在本地提示词之外产生的增量，包括下一条输入等待旧活动结束时收到的增量，仅实时展示。驱动在发布前标明来源，避免将其写入后续本地回合。

执行准入先在控制库登记未关闭的根、代际、运行标识和配对值。展示登记与其后的主子增量经过同一个有界队列，登记或写盘慢时实时输出、审批仍可进行。队列满立即拒收，禁止直投第二级。每条在途凭据在展示事务提交后确认；接收后失败或线程退出时合并缺口并唤醒控制面，通知被合并时仍可查询失败范围。

停机先封入口再按序排空，拒收缺口持久化后允许正常关闭。已接受写入失败保留脏态并返回未完成范围，等待超时撤销清理资格。展示清脏事务登记随机关闭凭据与水位，随后控制库按配对值确认。启动核对两库的根、代际、水位和关闭凭据，任一不符记未知缺口，其他根仍独立恢复。

## 4. 免配证书远程网关热插拔

远程网关（`transport::remote`）作为宿主内可动态启停的纯协议接入子服务运行，**不托管任何前端网页静态资源**：

- **纯本机模式（`LocalOnlyDisabled`）**：默认关闭，不绑定任何外部 TCP 端口；本机桌面工作台使用全部能力，CLI 使用管理与应急能力。
- **免配证书远程开启模式（`EnabledDirectTls`）**：外部接入端（远程桌面工作台、移动端、推送中继）均为原生进程，无浏览器 CA 证书限制。宿主默认使用节点身份自动生成自签名 TLS 凭证，并在配对码中内嵌访问地址与**节点公钥指纹（SPKI SHA-256）**供对端在 TLS 握手时执行公钥指纹固定（Public Key Pinning），零外部证书配置且无公网证书过期断连风险（同时支持可选配置自定义 TLS 证书）；关闭开关则优雅排空外部连接并释放端口。
- **网络可达性前提**：监听地址与端口可配置；Auriga 不提供中心中继或内网穿透，跨网段可达性由用户自备（局域网、VPN、Tailscale 等网络隧道或端口转发），网络隧道绝不替代应用层 SPKI 固定与设备签名准入（见 [ADR-0009](../decisions.md)）。

### 本机附件短连接

[客户端上传](../../../crates/client/src/blob_ingress.rs)和[宿主应答](../../../crates/node/src/blob_ingress.rs)通过平台有界写操作传输。每次发送的长度头和正文共用截止时间。Windows 字节管道分块发送，避免写请求大于可用窗口时一直零进展。正常结束直接关闭句柄，不等待对端同步刷新。提交前中断丢弃未完成请求，暂存成功后回写失败不撤销已有租约。
