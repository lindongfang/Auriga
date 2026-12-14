# Tests

## 共用执行条件与真实边界

同一干净提交在 Windows、macOS、Linux 原生环境分别执行。以普通用户运行，隔离临时用户目录、数据根 A/B、测试密钥和回环动态端口。每例结束、取消或失败后停机并核对本例进程树、监听器与文件句柄已释放，仅清理本例资源。记录提交、平台、命令、命中数和脱敏证据至 `testing/runs/decouple-client-node/`，缺平台或入口记 not-run，零命中不算通过。

以 `npm run check` 和 `npm run build:rust` 为工程基线。L5 允许用可控流、时钟、密钥服务和依赖图夹具注入故障。L6 使用真实构建的 auri、桌面原生壳、Client、本机通道及本次启用的真实网关。前端接收与恢复另跑 Chromium 和 WebKit。仅用确定性替身产生会话事件，故障注入仅延迟或切断传输，不替换准入、签名、租约或存储。此处不验收真实 Harness 下行。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 标准用户目录解析与 macOS 云同步排除 | PLAT-001、PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 拒绝超级用户与系统服务账户 | PLAT-002、PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 跨平台工作区物理路径规范化 | PLAT-003、PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 同根附着与宿主布局隔离 | PLAT-025、PLAT-029、DCN-001、DCN-002、DCN-003、DCN-004、DCN-006 |

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/desktop-shell/spec.md | Tauri v2 桌面壳分离构建与 `AttachedOwnerPipe` 自动附着 | 无头与桌面二进制特性隔离及自动拉起附着与重启连续性 | DCN-001、DCN-003、DCN-008、DCN-009 |
| openspec/specs/desktop-shell/spec.md | 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路 | `auriga-blob` 严格 `Origin` 校验、分片读取、非安全格式降级与上行旁路 | DCN-005、DCN-006 |
| openspec/specs/desktop-shell/spec.md | 桌面多节点 `auriga-blob` 安全代理下行与上行附件按节点分流 | 跨本机与远程节点的 `auriga-blob` Range 代理、主动载荷降级与上行分流 | DCN-006、DCN-007、DCN-009 |
| openspec/specs/remote-gateway/spec.md | 设备 JWS 鉴权的大载荷上下行旁路流 | `RemoteClient` 经设备 JWS 流式上传与区间下载大载荷及安全拦截 | DCN-007 |

成功判据对照为 SC1 对应 DCN-001、002，SC2 对应 DCN-002，SC3 对应 DCN-003、004，SC4 对应 DCN-005 至 007，SC5 对应 DCN-007 至 009。

本次修订 host-platform 的 PLAT-001、PLAT-002、PLAT-025 与 PLAT-029，保留 PLAT-003 的规范化回归。

## Cases

### PLAT-001 标准用户目录解析与 macOS 云同步排除

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下执行 `cargo test -p auriga-node --lib host_paths --locked` 中针对 `HostPaths::resolve_default()` 与隔离临时目录 `HostPaths::from_data_dir(data_dir, log_dir)` 的测试；检查生成的 `data_dir`、`control_db`、`transcript_db`、`blobs_dir`、`lock_file` 与 `log_dir` 路径约定，并在调用云同步排除接口后，于 macOS 使用平台封装的 `read_cloud_backup_exclude_xattr` 读取 `transcript_db` 与 `blobs_dir` 的 `com.apple.metadata:com_apple_backup_excludeItem` 属性字节，于 Windows/Linux 验证该接口无副作用返回，测试结束后清理临时目录。
- 预期结果：三平台均返回符合各自标准约定（Windows `LocalAppData`、macOS `Library/Application Support` 与 `Library/Logs`、Linux `XDG` 规范或标准用户目录回退）的目录与双库文件路径；macOS 上 `transcript_db` 与 `blobs_dir` 均写入包含 `"com.apple.backupd"` 的二进制 plist 云同步排除属性，Windows 与 Linux 均返回 `Ok(())`。

### PLAT-002 拒绝超级用户与系统服务账户

- 用例级别：L3/L4
- 操作步骤：在普通操作系统用户下验证 `ensure_non_root_user()` 及 `Node 内部 HostPaths` 初始化路径正常通过；同时针对内部运行身份判定函数分别注入 Unix 超级用户 `euid == 0` 语义输入，以及 Windows 内置系统服务账户 SID `S-1-5-18`（`LocalSystem`）、`S-1-5-19`（`LocalService`）与 `S-1-5-20`（`NetworkService`）语义输入执行断言，核查错误类型与错误消息脱敏情况。
- 预期结果：普通用户身份通过校验并返回 `Ok(())`；当身份为 Unix 超级用户（`euid == 0`）或 Windows 内置系统服务账户（`S-1-5-18` `LocalSystem`、`S-1-5-19` `LocalService`、`S-1-5-20` `NetworkService`）时，系统立即拒绝继续初始化并返回明确的非特权运行错误 `PlatformError::RootUserForbidden`，不创建任何数据目录或锁文件。

### PLAT-003 跨平台工作区物理路径规范化

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下创建真实物理工作区目录后，分别构造同一物理路径的多种变体调用 `canonicalize_workspace_path`：在 Windows 上包含盘符大小写混写（`c:\...` 与 `C:\...`）、目录名大小写混写及 `\\?\` 扩展长路径前缀；在 macOS 与 Linux 上包含相对跳转段及指向同一物理目录的符号链接；另传入一个确定不存在的路径字符串，测试结束后删除临时目录与符号链接。
- 预期结果：同一物理工作区的所有合法变体均收敛为完全一致的规范 `PathBuf` 字符串（Windows 常规路径不含 `\\?\` 前缀且盘符大写一致，macOS/Linux 消除符号链接差异）；不存在的路径明确返回 `PlatformError::InvalidPath` 或 `PlatformError::Io` 错误。

### PLAT-025 本机附着与宿主布局隔离

- 用例级别：L4
- 操作步骤：运行 `cargo test -p auriga-node --lib host_paths --locked` 和 `cargo test -p auriga-platform paths`。对照 PLAT-001 至 003，在 Node 内部用默认目录及显式目录构造 HostPaths，重复准备含既有展示库的目录，检查属性与文件内容。记录平台排除调用顺序，再用 Client local 分别定位同根和异根端点，检查空根中是否产生宿主文件。分别传空路径，向平台身份判定注入 Unix root 和 Windows 三种系统服务账户，测试大小写、长路径、符号链接及不存在路径。
- 预期结果：默认路径符合各系统约定，显式数据目录下仍使用 control.db、transcript.db、blobs、host.lock，日志位于指定目录。仅 macOS 依次为 blobs 与 transcript.db 标记排除且可读回，原内容逐字节不变。附着端同根定位一致、异根隔离，不创建双库、锁或载荷目录。空路径与特权身份在写入前被拒，同一物理目录规范结果一致，不存在路径报错。

### PLAT-029 包依赖与职责回流检查

- 用例级别：L1
- 操作步骤：运行 `cargo test -p auriga-node --test workspace_dependency_rules`，结合 `cargo tree -p auriga-desktop -e normal` 核对默认依赖。分别编译 client 默认与 native、desktop 默认与 in-process。检查 platform 生产源码及门禁断言，追踪 CLI、桌面、节点、ACP 和工作树适配器的导入。
- 预期结果：各配置可编译，默认桌面不引入 node，platform 零工作区依赖，网关工作区传递依赖仅 protocol。平台保留系统目录、物理路径、底层排除、签名、标识派生、浏览器防护与进程原语。宿主布局由 Node 承接，远程断言由 Client 配合调用方签名，指纹分组由各展示入口承接，授权策略归 harness-protocol，Git 编排归 workspace，控制面保留权限与清理裁决，门禁可检出职责回流。

### DCN-001 同包二进制和生产依赖闭包

- 用例级别：L5
- 操作步骤：独立运行 `cargo build --locked -p auriga-node --lib --bin auri`、`cargo test --locked -p auriga-node --test workspace_dependency_rules`。用各平台 `cargo tree -e normal` 对照两包依赖，再分查开发边、test-support、全特性测试图。向检查夹具分别加入仅二进制使用的普通依赖、目标条件别名、经中间包到达对方或由 Client 到达任一存储包的路径和仅开发边对照组。
- 预期结果：无头构建无需桌面产物，允许网关服务端 TLS。两包生产闭包互不可达，Client 不达任一存储。所有违规图按路径失败，纯开发边单独核验且不污染生产。test-support 不引入普通 Client 边，原双库、网关、平台及桌面进程内例外检查仍通过。

### DCN-002 独立消费者与特性合并

- 用例级别：L5
- 操作步骤：在工作区外各建含空 `[workspace]` 的独立消费者，路径依赖 auriga-client，关闭默认特性分测空、local、remote、两者组合，另测默认和 native。逐个 `cargo build` 实调对应公开接口并查普通依赖树，再单独编译引用禁用接口的反例。对照全工作区全特性测试结果。
- 预期结果：各正例可独立构建，空集可用公共请求状态。纯本机不含客户端 TLS、WebSocket 依赖，纯远程可注入签名且无本机附着和宿主布局。反例因目标接口不可用失败。默认和组合可用两种传输，native 迁移样例可用原生工具，合并特性不掩盖缺失依赖。

### DCN-003 桌面与 CLI 跨进程争锁和重附着

- 用例级别：L6
- 操作步骤：分别在隔离默认根和显式根启动 Node，桌面与同包 auri 查询状态，比对节点身份。关闭桌面再附着，尝试启动第二宿主。另测冷启动、外部进程持有 host.lock 且无可达端点、等待期间释放锁、持续持锁至超时和根 B 并发启动。记录试锁、起进程及首帧顺序。
- 预期结果：同根同节点，异根隔离。CLI 经 LocalAdminCli 首帧 Hello，桌面经 LocalOwner。已连通不拉起，冷启动试锁成功先释放再拉起，持锁时仅退避，超时保留锁并报错。仅 Node 长持锁、准备数据库和附件布局、清理宿主资源，重复宿主被拒，关窗不关宿主。

### DCN-004 路径、密钥与日志兼容

- 用例级别：L5
- 操作步骤：用迁移前固定向量比对两入口指纹分组、keyvault 导出调用、保护等级和密钥服务不可用结果。交叉设置 Linux 命令行、环境、配置及缺省值。测空路径、特权检查和 macOS 备份排除。独立子进程分别启动两入口及已有订阅器的嵌入库，触发日志轮转并写入合成敏感标记。
- 预期结果：API 调用与展示兼容，显式降级按命令行、环境、配置取值，缺省拒绝。非法根或权限被拒，备份排除保持。入口按各自配置初始化和轮转，嵌入库不接管全局日志，日志及错误无敏感标记。平台未新增展示、日志配置或策略解析职责。

### DCN-005 本机上传边界与中断

- 用例级别：L5
- 操作步骤：以真实 Client 上传并用原始本机流补测长度头。核对 b- 加 16 位十六进制端点。发送 0、4096、4097 字节元数据（边界用合法填充），附件取 16 MiB 及多一字节，省略有效期。另测受管进程、伪报归属、半帧断开、停机取消和读停顿超过 5 秒。分别使 Node 拒读请求、Client 拒读响应，填满发送缓冲并注入刷新阻塞，在请求写入、暂存提交前和成功提交后响应回写时分别断开或停机，记录两端退出时间、文件和租约，再推进至到期清理并重试正常请求。
- 预期结果：合法边界成功，默认有效期 600 秒，租约仅归权威身份。受管进程被拒，非法或超限长度在按声明分配前失败。两端读、写满、刷新及取消停机均在 5 秒窗口内收回阻塞操作与流。提交前失败无残留文件或租约，成功暂存后回写失败保留原租约并按到期规则清理。重新启动或后续上传可用。

### DCN-006 读取实现归属与桌面只读协议

- 用例级别：L6
- 操作步骤：核对编译模块树、internal 重导出、网关与 harness_adapter 调用，执行迁入 Node 的读取测试。由 Node 真实落盘合法光栅图及大文件，桌面主窗口读取整件、首尾片段、超 2 MiB 请求，另测共享删除、越界、多区间、内部正文 ID、路径穿越、伪装 SVG、错误窗口和 Origin。
- 预期结果：Node 实际编译唯一服务端实现，失效副本与 Client 磁盘读取已移除。合法片段逐字节吻合，单响应不超过 2 MiB，读取不阻止共享删除。非法请求不泄露正文，主动内容不能伪装成图像，响应禁止缓存与嗅探。桌面只读且不创建宿主布局。

### DCN-007 远程配对与附件隔离

- 用例级别：L6
- 操作步骤：验证默认网关关闭，再显式启用。在桌面走 HTTPS 配对、待审轮询、本机批准和连接。向 B 上传并引用附件，以新鲜 blob 作用域断言下载全件及单区间。用独立 HTTPS 客户端直连真实网关测试待审、撤权、重放、错误作用域、通知设备、超限和越界。另在桌面代理测试错误指纹、远程 SVG、B 普通断开及已知撤权后读取，在 A 留同名不同内容对照。
- 预期结果：批准前无业务权限，合法远程租约按账本身份登记。网关直测分段返回 206 和正确字节，越界 416，超过 16 MiB 上传 413。未配对、撤权、重放及错作用域返回 401，通知设备 403。桌面代理在已知撤权时返回 403，普通断连返回 503，均无本机回落。指纹不符中止连接，远程 SVG 降为纯文本，保留三项安全响应头。

### DCN-008 每连接一次握手与节点隔离

- 用例级别：L6
- 操作步骤：桌面同时连接本机 A 与远程 B，统计两端 ingress 解码帧。并发发出相同请求编号的查询和订阅，交错响应、推送及取消。撤销 B，观察 A。另以受控对端分别返回错误版本、节点或授权的 Welcome，并测无 Hello 首帧。
- 预期结果：每条真实控制连接仅一次 Hello，前端挂接不重复握手，早到帧无丢失。远程使用固定指纹的 TLS 1.3 与 WSS。错误握手不进入业务，请求、订阅及取消仅影响对应节点，撤权断开 B 且 A 可继续使用。

### DCN-009 断线恢复与网络依赖清退

- 用例级别：L6
- 操作步骤：本机和远程各测一次。记录已应用位置 n，暂缓应用下一帧，在命令已由节点接收且确认尚未送达时断开，重连后释放旧连接回调。比较 Watch 快照、时间线游标、节点命令接收次数和用户可见状态。复测心跳失联。连接、附件及恢复通过后清退桌面冗余直接依赖，复查清单、锁文件和普通及开发依赖树，重新构建并复跑 DCN-007 至本例。
- 预期结果：旧代回调不改变新连接，Watch 重取快照，时间线从同节点同会话同流已应用位置 n 恢复，无缺口或重复展示。未确认命令显示结果未知且接收仅一次。桌面生产代码经 Client 完成传输，冗余直依赖已移除，测试依赖单列，清退后链路仍通过。
