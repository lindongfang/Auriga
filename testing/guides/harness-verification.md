# 真实 Codex 原生与标准 ACP 实机验收

日常三平台检查见 [跨驱动一致性测试](driver-conformance.md)。受控夹具与下列真实 CLI 分别记录验收结果。查看 [Windows 实测记录与 agy 恢复对照](../evidence/harness-verification.md)。

本文记录真实 Codex 原生（`codex app-server --stdio`）与通用标准 ACP 外部 Harness 的实机 L6 验收前置条件与运行命令；长期测试定义见 [ACP 驱动验收套件](../suites/acp-driver/tests.md)，管控边界见 [Harness 管控原则](../../docs/architecture/backend/harness.md)，脱敏与诊断基线见 [运行与质量基线](../../docs/architecture/operations.md)。

宿主采用「内置通用标准 ACP 默认引擎 + `DriverPluginRegistry` 逻辑插件注册中心」的静态绝对二分选路，严禁运行期静默切轨或暗中滑轨：

- **Codex 原生插件（`DriverTrack::Native`）**：`"codex"` 命中已注册原生插件，100% 直连官方 `codex app-server --stdio` 节点级共享守护进程（`NativeLifecycle::SharedServer`，仅传最小入口参数 `["app-server", "--stdio"]`，**严禁私加 `-c thread_unload_delay_secs=5` 等私有调优参数**，支持全路由空置默认 `1800s` 自动休眠回收）；可通过环境变量 `AURIGA_CODEX_APP_SERVER_CMD` 显式指定原生可执行文件绝对路径，否则从生效登录环境 `PATH` 静态发现 `codex`。原生二进制缺失或不可用时直接报错引导，**绝不滑轨回退至通用 ACP**（历史环境变量 `AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 已废止并忽略）。
- **通用标准 ACP 引擎（`DriverTrack::StandardAcp`）**：服务于未注册原生插件的内置或声明式 ACP 工具（如 `pi`、`agy` 及用户按需添加的 `declarative_acp` 驱动）。Auriga 连接时优先协商 ACP v2，回退支持 v1，版本不兼容或协议异常时直接拒绝并清理进程组。

## 1. 原生 `codex app-server` 实机 L6 验收

运行前确认已通过 `AURIGA_CODEX_APP_SERVER_CMD` 指定绝对路径（或本机 `PATH` 可见 `codex`）；回合探针额外要求 `codex login status` 已完成认证登录。缺少已认证的 CLI 或模型服务时，验收必须如实记录为 `not-run` 并注明原因（强行调用探针会触发 `panic!` 阻断假阳性）。

```sh
cargo test -p auriga-node --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_lifecycle_probe
cargo test -p auriga-node --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_turn_probe
cargo test -p auriga-node --locked --test headless_session_loop -- --ignored --exact daem_007_real_codex_app_server_e2e
cargo test -p auriga-node --locked --test headless_session_loop -- --ignored --exact acp_009_real_codex_subagent_tree
cargo test -p auriga-node --locked --test m2_subagent_pi_e2e -- --ignored --exact acp_009_real_codex_app_server_probe
```

分别核对官方 `codex app-server --stdio` 的启动参数纯洁性（严格仅 `app-server --stdio`）、常规回合零覆写、`thread/list`、`thread/start`、`thread/read`、`thread/delete` 生命周期闭环、已认证真实模型回合与子智能体流式输出，以及宿主机停机后受管进程树完全归零与日志零凭据泄漏。

## 2. 通用标准 ACP 的现有探针

使用隔离测试账号和工作区，按侧设置 `AURIGA_PI_ACP_CMD` 或 `AURIGA_AGY_ACP_CMD`。Pi 需要标准 ACP 适配器，普通 `pi --mode rpc` 使用另一种协议。若适配器是 Node 脚本，可指定 Node 可执行文件，另以 `AURIGA_PI_ACP_ARGS` 传入包含脚本绝对路径的 JSON 数组。

```sh
cargo test -p auriga-node --locked --test m2_subagent_pi_e2e -- --ignored --exact acp_009_real_pi_acp_probe
cargo test -p auriga-node --locked --test driver_model_permission_switch -- --ignored --exact acp_044_real_pi_acp_probe
cargo test -p auriga-node --locked --test driver_model_permission_switch -- --ignored --exact acp_044_real_agy_acp_probe
cargo test -p auriga-node --locked --test headless_session_loop -- --ignored --exact daem_025_real_agy_acp_e2e
```

- ACP-009 的 Pi 探针在当前目录直连、握手并关闭。ACP-044 使用临时工作区，检查握手、标准轨道及推理强度能力。三项均不发送首轮提示。
- DAEM-025 另外检查 `auri doctor`，经本机所有者通道提交真实首轮，检查增量、终态、受管进程及日志。该用例需要已登录环境，其进程断言要求同时观测到适配器与子进程。

## 3. 按工具复跑实机矩阵

[real_acp_matrix](../../crates/node/tests/real_acp_matrix.rs) 直接使用宿主驱动端口，覆盖配置、下行协议和进程生命周期。完整控制面与桌面链路另验。每次运行只测一种工具，先在隔离环境中记录公开发行版本。相同程序换 ID 不增加样本数。

以下 PowerShell 示例使用已安装的 OpenCode。将 ID 换为 `agy` 并指定 `agy.exe` 可测内置项。测试 Pi 时用 `pi`、`node.exe` 和上述脚本参数数组。Windows 只传实际可执行文件，参数不经过 Shell。

```powershell
$env:AURIGA_MATRIX_ID = 'matrix-acp'
$env:AURIGA_MATRIX_CMD = (Get-Command opencode.exe).Source
$env:AURIGA_MATRIX_ARGS = '["acp"]'
$env:AURIGA_MATRIX_TEST_LOGIN = '0'
$env:AURIGA_MATRIX_TURNS = '0'
$env:AURIGA_MATRIX_MODE = $null
cargo test -p auriga-node --locked --test real_acp_matrix -- --ignored --exact real_acp_matrix --nocapture
```

1. 默认使用空白临时用户目录、工作区、宿主数据和附件库。工具可能另用系统密钥库，无法确保隔离时停止该项。仅在专用测试账号中可显式设置 `AURIGA_MATRIX_TEST_LOGIN=1`，让工具继承该账号的登录环境。禁止复制个人配置或把认证值放入启动参数。
2. 确认配置返回的程序、参数、来源、可移除性和轨道。独立短连接只读 `initialize` 后关闭。随后宿主实际执行 `session/new`，以非空原生 ID 和本次连接的能力为准。要验证模式切换，单独设置 `AURIGA_MATRIX_MODE` 为已确认安全的非当前候选。分别核对设置回执和恢复后的观测值。
3. 可使用独立模型或免登录服务时另设 `AURIGA_MATRIX_TURNS=1`，这会发出可能计费的合成请求。首轮和续聊分别核对最后一行的指定应答和正常终态，允许工具先发启动说明。取消等到独立回合出现助手增量再发送，要求取消终态且连接健康。可恢复时在续聊后验证图片，否则在原连接验证。仅当当前连接声明支持图片时发送纯色 PNG 并核对颜色。超时、错误、提前结束或泛答均无法通过对应断言。
4. 回合内按消息标识处理追加与替换，不跨消息拼接。关闭旧句柄后检查列表第一页是否命中、预览的根助手条目中是否找到首轮应答、恢复是否沿用同一 ID。仅在对端不支持 `resume` 时以 `load` 恢复，预览单独依赖 `load`。不把空结果解释成读到了历史。关闭前后比对操作系统进程表，单进程工具也须实际观察到进程退出。

ACP-107 真实续聊在上述登录与计费前提下逐例运行。标准 ACP 额外设置 `AURIGA_MATRIX_AUDIT=1`，默认配置与已确认安全的非当前模式各跑一次。显式设置须恰好一次，恢复后值匹配且不得回写。Codex 使用同样的登录和回合开关，执行 `cargo test -p auriga-node --locked --test real_acp_matrix -- --ignored --exact real_codex_resume_matrix --nocapture`。运行前确认本机默认模型可用。两轮完成后关闭会话，以相同原生标识恢复并验证下一轮。核对 `wire=true`，预览的 session/load 不计作恢复，失败或未执行不能借用另一条轨道的结果。

ACP-107 共享取消使用相同的授权和计费前提，单独运行 `cargo test -p auriga-node --locked --test real_acp_matrix -- --ignored --exact real_codex_shared_cancel --nocapture`。应仅一次启动和双阶段握手，两个线程，三次提示，A 取消不影响 B 及其下一轮。核对 `shared step=4`、`invalid=0` 和 `wire=true`。

能力缓存使用同一测试二进制的 `real_capability_cache_matrix`，分别设置 `AURIGA_MATRIX_ID` 为 `pi` 和 `codex`，无需提示。Pi 还要将矩阵入口和参数同步给 `AURIGA_PI_ACP_CMD` 和 `AURIGA_PI_ACP_ARGS`，Codex 使用 `AURIGA_CODEX_APP_SERVER_CMD`。两个节点的启动次数依次为 1、2、2，只有原生轨道发送 model/list。

无登录的 Codex 缓存测试在本次私有临时根内新建空白 `CODEX_HOME`。两个节点和出站审计使用同一份隔离环境快照，各自保留独立的节点缓存。不得借用个人配置、设置模型或发出提示。实际清单为空时保留失败。此项只验证可观测的原生协商与缓存，不覆盖登录、推理、真实续聊或取消。

每次确认恰好执行一例。分别记录平台、版本、公开入口、阶段、协商能力、操作结果和退出码。缺少平台、程序、隔离环境或凭据的子项记 `not-run`。声明缺失、实际拒绝、调用失败及跳过分别记录。只保留脱敏摘要，禁止粘贴原始报文、诊断 JSON、私人路径、原生 ID 或对话。

要核对模式发现差异，沿用同一程序和参数，单独运行下列命令。它在另一临时工作区直连并新建一个空会话，只统计 `modes` 与 `configOptions` 中 `category=mode` 的选项，便于和宿主结果对照。它不发送提示，也不替代配置接入验证。

```sh
cargo test -p auriga-node --locked --test real_acp_matrix -- --ignored --exact real_acp_new_fields --nocapture
```

## 4. agy 空会话恢复对照

使用仓库 Node 环境和单独的 Cargo 输出目录。PowerShell 在仓库根目录执行，先核实 agy 版本、绝对入口及系统凭据隔离。探针在受管进程组内用 Node 转发标准输入输出，工具参数仅为 `acp`。每个样本独立临时目录，同一个样本重连时保留原工作区和登录环境。

```powershell
$env:AURIGA_MATRIX_ID = 'agy'
$env:AURIGA_MATRIX_CMD = (Get-Command agy.exe).Source
$env:AURIGA_MATRIX_ARGS = '["acp"]'
$env:AURIGA_MATRIX_MODE = 'plan'
$env:AURIGA_MATRIX_TEST_LOGIN = '0'
$env:AURIGA_MATRIX_TURNS = '0'
cargo test -p auriga-node --locked --test agy_mode_restore -- --test-threads=1
cargo test -p auriga-node --locked --test agy_mode_restore -- --ignored --exact agy_empty --nocapture
cargo test -p auriga-node --locked --test real_acp_matrix -- --ignored --exact real_acp_matrix --nocapture
```

第一条测试只用合成对端。第二条仅在新建双字段一致、当前为 `default`、候选集合相同且含 `plan` 时显式设置。只保留有限分类、计数和布尔值。对照 `before_close`、恢复方法、`echoed`、`matches_plan` 和 `raw_matches`。诊断成功允许恢复值与请求不同。第三条复核无夹具宿主结果，含列举与预览，单独解读。

仅在已隔离的专用测试账号且获准推理时，将 `AURIGA_MATRIX_TEST_LOGIN` 和 `AURIGA_MATRIX_TURNS` 同时设为 `1`，只运行第二条并把 `agy_empty` 改为 `agy_history`。这会继承测试账号环境，三条路径各发一次可能计费的合成请求。要求最后一行回答 OK 且终态为 `end_turn`。恢复阶段不重发提示或设置。受控历史样本只验证探针。

## Platform 变更的实机核验

在隔离工作区用单独的 Cargo 输出目录执行。每次仅选择一个实机样本。协议测试功能在写入成功后就地检查出站字段，只保留计数。检查失败时排查实际参数和方言，禁止打印原帧、绝对路径或认证环境。

- Pi 的普通命令入口可用 RPC 的 `get_state` 验证。Auriga 的标准 ACP 探针另需适配器。Windows 已验证 Node 直启 pi-acp 0.0.36 的 dist/index.js，按前文配置入口，并将 PI_CODING_AGENT_DIR 指向新建空目录。分别运行 ACP-009 与 ACP-044，后者核对探测只发送 initialize。
- Codex 运行 ACP-038 生命周期探针，检查 app-server --stdio 和 thread/start。只有使用独立账号且获准推理时才运行真实 turn 探针。前置检查可用 `cargo test -p auriga-node --locked --all-features --test real_acp_matrix harness_audit` 验证错误帧会被拒绝。
- 恢复路径分别检查 session/resume、session/load 的 sessionId 与 cwd，thread/resume 的 threadId。多轮、显式设置、取消及恢复按[ACP-107](../../openspec/changes/archive/2026-12-14-harden-platform-capabilities/tests.md)单列。握手、无提示空会话、替身和真实推理分别记录。

平台故障与交接竞争另运行 `cargo test -p auriga-platform --locked --all-features`，记录原生系统、执行用户、命令和受测提交。交叉编译只证明类型和条件编译分支。

### Windows 旧目录升级验证

仅在隔离临时目录操作。用 `git archive ea934a25 Cargo.toml Cargo.lock crates rust-toolchain.toml patches` 导出旧版并解包至全新的 `testing/runs/harden-platform-capabilities/legacy-ea934a25`。将[样本生成测试](legacy-sample.rs.in)追加至导出副本的 `crates/node/tests/harness_governance_d1_d11_e2e.rs`。不要修改旧版生产代码。设置 `AURI_SAMPLE` 为导出目录下 `sample` 的绝对路径。

1. 在导出目录设置独立的 `CARGO_TARGET_DIR`。运行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test harness_governance_d1_d11_e2e --no-run`，再执行 `cargo test --locked -p auriga-node --test harness_governance_d1_d11_e2e legacy_sample`。该测试保留一次性数据根和旧版只读孤儿，关停后重新取得实例锁。
2. 在样本 `data/runtime` 下按 D11 兼容夹具增加 `codex-attachments/unknown`。这一项是手工对照。记录旧目录、只读孤儿与对照文件的创建时间、属性、权限及合成文件摘要。仅在内存比对访问控制列表。
3. 保留 `AURI_SAMPLE`，切回新版及其独立构建目录。重新构建两个替身，运行 `cargo test --locked -p auriga-node --test harness_governance_d1_d11_e2e -- --ignored --exact upgrade_legacy_sample`。在 Windows 继承权限样本上，两次启动均须拒用不合规目录，允许清理已识别的只读孤儿，保留未知文件和正本。复测时剩余项目属性、身份与权限不变。对照新根须完成探测及可写副本交付。

独立复验必须生成新样本。可将上文导出父目录替换为本轮独有的证据目录，保留 `legacy-ea934a25/sample` 后缀。不要复用已经清扫过的根。分别清点旧版孤儿、正本、未知文件及各自父目录。以首次升级前的对象身份、属性和权限对照第二次启动后的同一对象，文件另核摘要。只记录布尔结果和数量，不保留权限主体或绝对路径。一般用户身份不同、临时占用、继承权限过宽和物理对象替换分别判断。无法构造的环境保留为未执行。

#### Windows 普通消息在启动执行器前失败

按[受控目录和暂存](../../docs/architecture/backend/platform.md#受控目录和暂存)区分工作区和宿主的启动目录。新建逻辑会话成功后，首条普通消息仍须打开原生线程。旧版留下的 `runtime` 即使只含空目录，也可能因继承上级访问权限而被拒用。重装同一版本会保留数据根。界面显示结果未知时，保留草稿并先核对历史，不自动重发。

1. 在隔离根运行下方回归。它通过本机所有者协议发送合成消息，先验证未观察到成功启动的驱动且模拟服务无请求记录，停机后确认旧 `runtime` 的平台错误为 `Permission / Validate` 且无副作用。只有目录权限、对象身份和调用阶段都对得上，才适用这一定位。父目录创建失败、目录非空、重解析点、握手异常须分别调查。
2. 现场处理限所有者授权的停机维护。先核实宿主已退出、独占锁可得、目录归属和来源可信。仅当 `runtime` 恰好包含 `codex-empty-cwd`、`acp-probe-cwd` 两个无重解析点的空目录时，才按本例在持锁期间将整个目录原样备份到同级未占用名称。发现任何额外对象、暂存文件、链接或身份变化即停止。保留备份，不删除或递归改权限。
3. 让平台按原规则创建并复核私有目录。用新会话显式发送全新的合成消息，核对一次 `turn/start`、非空回复和结束标记。另在安装版核对流式更新、输入框复位、关窗重开、续聊和冷读。核对存档时，`assistant_message` 中的 `:turn_end` 是回合结束标记，须与正文分开计数。

```powershell
cargo test --locked -p auriga-node --test mock_codex_app_server --test codex_app_server_interop -- codex_prompt_after_offline_runtime_backup --test-threads=1
```
