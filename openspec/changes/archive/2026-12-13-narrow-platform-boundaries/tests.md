# Tests

## 共用执行条件与真实边界

在 Windows、macOS、Linux 普通用户下分列结果。默认路径只解析，写入使用独立临时目录、测试密钥、回环随机端口与受管子进程，结束或取消时释放句柄、回收进程树并清理本次资源。核对每组实际命中测试及断言，平台缺失、跳过或零命中记 not-run。授权请求使用合成数据与可记录的浏览器端口，不打开用户浏览器，不据此宣称真实驱动或浏览器启动通过。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 标准用户目录解析与 macOS 云同步排除 | PLAT-001、PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 拒绝超级用户与系统服务账户 | PLAT-002、PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 跨平台工作区物理路径规范化 | PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | Windows 与 macOS 数据目录隔离密钥生成、重载与指纹稳定性 | PLAT-026、PLAT-029 |
| specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | Linux 无桌面密钥环默认拒启与显式 0600 文件安全校验 | PLAT-026、PLAT-029 |
| specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | 密钥保护级别报告与私钥零泄漏包装 | PLAT-026、PLAT-029 |
| specs/host-platform/spec.md | 无 Shell Git Worktree 隔离管理与严格 Ref 白名单原语 | 严格拦截非法分支名与无 Shell 超时强杀 | PLAT-027、PLAT-029 |
| specs/host-platform/spec.md | 无 Shell Git Worktree 隔离管理与严格 Ref 白名单原语 | 受控隔离目录创建、冲突检测与受限目录边界清理 | PLAT-023、PLAT-027、PLAT-029 |

### 跨能力回归

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-execution/spec.md | URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射 | URL 模式授权仅限 LocalOwner 打开系统浏览器与完成确认，完整 URL 零落库零日志零外发 | PLAT-028 |

## Cases

### PLAT-001 标准用户目录解析与 macOS 云同步排除

- 用例级别：L4（Windows/macOS/Linux）
- 操作步骤：在普通操作系统用户下执行 `cargo test -p auriga-client --features native host_paths --locked` 中针对 `HostPaths::resolve_default()` 与隔离临时目录 `HostPaths::from_data_dir(data_dir, log_dir)` 的测试；检查生成的 `data_dir`、`control_db`、`transcript_db`、`blobs_dir`、`lock_file` 与 `log_dir` 路径约定，并在调用云同步排除接口后，于 macOS 使用平台封装的 `read_cloud_backup_exclude_xattr` 读取 `transcript_db` 与 `blobs_dir` 的 `com.apple.metadata:com_apple_backup_excludeItem` 属性字节，于 Windows/Linux 验证该接口无副作用返回，测试结束后清理临时目录。
- 预期结果：三平台均返回符合各自标准约定（Windows `LocalAppData`、macOS `Library/Application Support` 与 `Library/Logs`、Linux `XDG` 规范或标准用户目录回退）的目录与双库文件路径；macOS 上 `transcript_db` 与 `blobs_dir` 均写入包含 `"com.apple.backupd"` 的二进制 plist 云同步排除属性，Windows 与 Linux 均返回 `Ok(())`。

### PLAT-002 拒绝超级用户与系统服务账户

- 用例级别：L3/L4
- 操作步骤：在普通操作系统用户下验证 `ensure_non_root_user()` 及 `auriga_client::host_paths::HostPaths` 初始化路径正常通过；同时针对内部运行身份判定函数分别注入 Unix 超级用户 `euid == 0` 语义输入，以及 Windows 内置系统服务账户 SID `S-1-5-18`（`LocalSystem`）、`S-1-5-19`（`LocalService`）与 `S-1-5-20`（`NetworkService`）语义输入执行断言，核查错误类型与错误消息脱敏情况。
- 预期结果：普通用户身份通过校验并返回 `Ok(())`；当身份为 Unix 超级用户（`euid == 0`）或 Windows 内置系统服务账户（`S-1-5-18` `LocalSystem`、`S-1-5-19` `LocalService`、`S-1-5-20` `NetworkService`）时，系统立即拒绝继续初始化并返回明确的非特权运行错误 `PlatformError::RootUserForbidden`，不创建任何数据目录或锁文件。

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
