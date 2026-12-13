# Tests

## 共用执行条件与真实边界

在 Windows、macOS、Linux 普通用户下分列结果。默认路径只解析，写入使用独立临时目录、测试密钥、回环随机端口与受管子进程，结束或取消时释放句柄、回收进程树并清理本次资源。核对每组实际命中测试及断言，平台缺失、跳过或零命中记 not-run。授权请求使用合成数据与可记录的浏览器端口，不打开用户浏览器，不据此宣称真实驱动或浏览器启动通过。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 标准用户目录解析与 macOS 云同步排除 | PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 拒绝超级用户与系统服务账户 | PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 跨平台宿主本地目录解析与路径规范化 | 跨平台工作区物理路径规范化 | PLAT-025、PLAT-029 |
| specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | Windows 与 macOS 数据目录隔离密钥生成、重载与指纹稳定性 | PLAT-026、PLAT-029 |
| specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | Linux 无桌面密钥环默认拒启与显式 0600 文件安全校验 | PLAT-026、PLAT-029 |
| specs/host-platform/spec.md | 三平台节点与设备密钥保管、指纹派生与显式降级 | 密钥保护级别报告与私钥零泄漏包装 | PLAT-026、PLAT-029 |
| specs/host-platform/spec.md | 无 Shell Git Worktree 隔离管理与严格 Ref 白名单原语 | 严格拦截非法分支名与无 Shell 超时强杀 | PLAT-027、PLAT-029 |
| specs/host-platform/spec.md | 无 Shell Git Worktree 隔离管理与严格 Ref 白名单原语 | 受控隔离目录创建、冲突检测与受限目录边界清理 | PLAT-027、PLAT-029 |

### 跨能力回归

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-execution/spec.md | URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射 | URL 模式授权仅限 LocalOwner 打开系统浏览器与完成确认，完整 URL 零落库零日志零外发 | PLAT-028 |

## Cases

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
