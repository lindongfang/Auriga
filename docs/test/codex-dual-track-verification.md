# 真实 Codex 原生与标准 ACP 实机验收

日常三平台检查见 [跨驱动一致性测试](driver-conformance.md)。受控夹具与下列真实 CLI 分别记录验收结果。

本文记录真实 Codex 原生（`codex app-server --stdio`）与通用标准 ACP 外部 Harness 的实机 L6 验收前置条件与运行命令；长期测试定义见 [ACP 驱动验收套件](../../testing/suites/acp-driver/tests.md)，管控边界见 [Harness 管控原则](../architecture/harness.md)，脱敏与诊断基线见 [运行与质量基线](../architecture/operations.md)。

宿主采用「内置通用标准 ACP 默认引擎 + `DriverPluginRegistry` 逻辑插件注册中心」的静态绝对二分选路，严禁运行期静默切轨或暗中滑轨：

- **Codex 原生插件（`DriverTrack::Native`）**：`"codex"` 命中已注册原生插件，100% 直连官方 `codex app-server --stdio` 节点级共享守护进程（`NativeLifecycle::SharedServer`，仅传最小入口参数 `["app-server", "--stdio"]`，**严禁私加 `-c thread_unload_delay_secs=5` 等私有调优参数**，支持全路由空置默认 `1800s` 自动休眠回收）；可通过环境变量 `AURIGA_CODEX_APP_SERVER_CMD` 显式指定原生可执行文件绝对路径，否则从生效登录环境 `PATH` 静态发现 `codex`。原生二进制缺失或不可用时直接报错引导，**绝不滑轨回退至通用 ACP**（历史环境变量 `AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 已废止并忽略）。
- **通用标准 ACP 引擎（`DriverTrack::StandardAcp`）**：服务于未注册原生插件的内置或声明式 ACP 工具（如 `pi`、`agy` 及用户按需添加的 `declarative_acp` 驱动）。Auriga 连接时优先协商 ACP v2，回退支持 v1，版本不兼容或协议异常时直接拒绝并清理进程组。

## 1. 原生 `codex app-server` 实机 L6 验收

运行前确认已通过 `AURIGA_CODEX_APP_SERVER_CMD` 指定绝对路径（或本机 `PATH` 可见 `codex`）；回合探针额外要求 `codex login status` 已完成认证登录。缺少已认证的 CLI 或模型服务时，验收必须如实记录为 `not-run` 并注明原因（强行调用探针会触发 `panic!` 阻断假阳性）。

```sh
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_lifecycle_probe
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_turn_probe
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_007_real_codex_app_server_e2e
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact acp_009_real_codex_subagent_tree
cargo test -p auriga-host --locked --test m2_subagent_pi_e2e -- --ignored --exact acp_009_real_codex_app_server_probe
```

分别核对官方 `codex app-server --stdio` 的启动参数纯洁性（严格仅 `app-server --stdio`）、常规回合零覆写、`thread/list`、`thread/start`、`thread/read`、`thread/delete` 生命周期闭环、已认证真实模型回合与子智能体流式输出，以及宿主机停机后受管进程树完全归零与日志零凭据泄漏。

## 2. 通用标准 ACP 的现有探针

使用隔离测试账号和工作区，按侧设置 `AURIGA_PI_ACP_CMD` 或 `AURIGA_AGY_ACP_CMD`。Pi 需要标准 ACP 适配器，普通 `pi --mode rpc` 使用另一种协议。若适配器是 Node 脚本，可指定 Node 可执行文件，另以 `AURIGA_PI_ACP_ARGS` 传入包含脚本绝对路径的 JSON 数组。

```sh
cargo test -p auriga-host --locked --test m2_subagent_pi_e2e -- --ignored --exact acp_009_real_pi_acp_probe
cargo test -p auriga-host --locked --test driver_model_permission_switch -- --ignored --exact acp_044_real_pi_acp_probe
cargo test -p auriga-host --locked --test driver_model_permission_switch -- --ignored --exact acp_044_real_agy_acp_probe
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_025_real_agy_acp_e2e
```

- ACP-009 的 Pi 探针在当前目录直连、握手并关闭。ACP-044 使用临时工作区，检查握手、标准轨道及推理强度能力。三项均不发送首轮提示。
- DAEM-025 另外检查 `auri doctor`，经本机所有者通道提交真实首轮，检查增量、终态、受管进程及日志。该用例需要已登录环境，其进程断言要求同时观测到适配器与子进程。

## 3. 按工具复跑实机矩阵

[real_acp_matrix](../../crates/host/tests/real_acp_matrix.rs) 直接使用宿主驱动端口，覆盖配置、下行协议和进程生命周期。完整控制面与桌面链路另验。每次运行只测一种工具，先在隔离环境中记录公开发行版本。相同程序换 ID 不增加样本数。

以下 PowerShell 示例使用已安装的 OpenCode。将 ID 换为 `agy` 并指定 `agy.exe` 可测内置项。测试 Pi 时用 `pi`、`node.exe` 和上述脚本参数数组。Windows 只传实际可执行文件，参数不经过 Shell。

```powershell
$env:AURIGA_MATRIX_ID = 'matrix-acp'
$env:AURIGA_MATRIX_CMD = (Get-Command opencode.exe).Source
$env:AURIGA_MATRIX_ARGS = '["acp"]'
$env:AURIGA_MATRIX_TEST_LOGIN = '0'
$env:AURIGA_MATRIX_TURNS = '0'
$env:AURIGA_MATRIX_MODE = $null
cargo test -p auriga-host --locked --test real_acp_matrix -- --ignored --exact real_acp_matrix --nocapture
```

1. 默认使用空白临时用户目录、工作区、宿主数据和附件库。工具可能另用系统密钥库，无法确保隔离时停止该项。仅在专用测试账号中可显式设置 `AURIGA_MATRIX_TEST_LOGIN=1`，让工具继承该账号的登录环境。禁止复制个人配置或把认证值放入启动参数。
2. 确认配置返回的程序、参数、来源、可移除性和轨道。独立短连接只读 `initialize` 后关闭。随后宿主实际执行 `session/new`，以非空原生 ID 和本次连接的能力为准。要验证模式切换，单独设置 `AURIGA_MATRIX_MODE` 为已确认安全的非当前候选。分别核对设置回执和恢复后的观测值。
3. 可使用独立模型或免登录服务时另设 `AURIGA_MATRIX_TURNS=1`，这会发出可能计费的合成请求。首轮和续聊分别核对最后一行的指定应答和正常终态，允许工具先发启动说明。取消等到独立回合出现助手增量再发送，要求取消终态且连接健康。可恢复时在续聊后验证图片，否则在原连接验证。仅当当前连接声明支持图片时发送纯色 PNG 并核对颜色。超时、错误、提前结束或泛答均无法通过对应断言。
4. 回合内按消息标识处理追加与替换，不跨消息拼接。关闭旧句柄后检查列表第一页是否命中、预览的根助手条目中是否找到首轮应答、恢复是否沿用同一 ID。仅在对端不支持 `resume` 时以 `load` 恢复，预览单独依赖 `load`。不把空结果解释成读到了历史。关闭前后比对操作系统进程表，单进程工具也须实际观察到进程退出。

每次确认恰好执行一例。分别记录平台、版本、公开入口、阶段、协商能力、操作结果和退出码。缺少平台、程序、隔离环境或凭据的子项记 `not-run`。声明缺失、实际拒绝、调用失败及跳过分别记录。只保留脱敏摘要，禁止粘贴原始报文、诊断 JSON、私人路径、原生 ID 或对话。

要核对模式发现差异，沿用同一程序和参数，单独运行下列命令。它在另一临时工作区直连并新建一个空会话，只统计 `modes` 与 `configOptions` 中 `category=mode` 的选项，便于和宿主结果对照。它不发送提示，也不替代配置接入验证。

```sh
cargo test -p auriga-host --locked --test real_acp_matrix -- --ignored --exact real_acp_new_fields --nocapture
```

## 4. Windows 实测记录（2026-12-12，#529）

**按配置可完成 agy 和 OpenCode 的建会话与同 ID 恢复，但模式发现有差异。** 以下是空白临时登录环境下的结果。三者均走 `standard_acp`，短连接协商到 ACP v1，均声明图片、列举和 `load`，初始化时均未发现模式。测试端没有传入个人认证。macOS 和 Linux 缺少实机环境，均为 `not-run`。

| 工具与实际入口 | 配置和建会话 | 模式观测与操作 | 关闭、列举、预览与恢复 |
| --- | --- | --- | --- |
| agy 1.5.25，`agy acp` | 内置、不可移除。新建成功 | 建会话后出现 4 个模式及当前值。显式请求 `plan` 获成功回执，恢复后当前值与请求不符 | 列表未命中空会话且无下一页，预览 0 条。声明 `resume`，旧进程退出后恢复同一 ID |
| OpenCode 1.19.6，`opencode acp` | 自定义 `matrix-acp`，`declarative_acp`、可移除。新建成功 | 宿主 0 个候选、无当前值。原始响应另有 2 个模式，宿主模式切换未执行 | 列表命中空会话，预览 0 条。声明 `resume`，旧进程退出后恢复同一 ID |
| Pi 1.6.0 + pi-acp 0.0.36，Node 22.20.0 直启适配器 `dist/index.js` | 内置、不可移除。握手成功，新建返回 `HarnessAuthRequired`，测试进程退出码 101 | 建连后模式及切换 `not-run` | 短连接关闭。未声明 `resume`，有 `load`。缺少独立认证，未获得目标 ID，后续操作 `not-run` |

非推理矩阵的 agy、OpenCode 各命中 1 例、退出码 0。两者的握手、新建和恢复连接关闭前各观测到 1 个受管进程，关闭后均为 0。Pi 的握手进程也从 1 降至 0。空预览只证明调用可返回。尚未取得同时缺少 `resume` 和 `load` 的真实样本。

### 真实模型回合

在空白配置下另行启用 OpenCode 默认服务，不指定模型。两轮独立实测均完成首轮应答、在途取消和关闭。首次在恢复前验证图片未通过，后续调整验证顺序，避免这一失败遮蔽历史操作。

| OpenCode 1.19.6 复验阶段 | 结果 | 可核对的证据 |
| --- | --- | --- |
| 首轮、取消 | passed | 首轮收到指定应答和正常终态。下一轮出现助手增量后发送取消，收到 `cancelled` 且连接仍健康 |
| 列举、预览、恢复和续聊 | passed | 列表命中原 ID，预览 6 条且含助手历史。恢复同一 ID，续聊收到独立指定应答和正常终态 |
| 图片 | failed | 当前连接声明图片能力，纯色 PNG 回合正常结束并有非空应答，但最后一行与预期颜色不符。进程回收后测试退出码 101 |

图片结果只说明该版本默认组合未通过严格的颜色断言，不能定位到传输、模型视觉能力或回答格式。agy 和 Pi 缺独立模型凭据，真实首轮、取消、识图和恢复后续聊均为 `not-run`。

### 受控对照

- **真实 Pi 与适配器，模拟模型。** 同一版本另以 `matrix-acp` 接入，使用独立临时配置和仅监听本机的流式应答服务。建会话后出现 1 个模式。4 次合成请求分别验证首轮应答、在途取消、恢复后续聊和图片。服务端观察到 1 次流被中断和 1 次 PNG 输入。列表命中，预览 4 条且有助手历史，同 ID 恢复，两次会话关闭的受管进程均由 4 降至 0。此项覆盖传输及终态，不证明真实推理、识图或已认证接入，也不另算一种工具。
- **模拟 ACP 与原生对端。** 定向运行 [ACP-085 等长期用例](../../testing/suites/acp-driver/tests.md) 对应的 17 项测试，覆盖声明式入口、建连后发现模式、无恢复、图片拒绝、取消及恢复不回写。启动参数和线缆 JSON 由受控进程实收验证，实机表没有使用这些结果代签。

### 对接判断

- **配置能解决的部分**包括原生可执行路径、协议子命令、Node 脚本入口和自定义来源。普通 Pi 需要独立 ACP 适配器，登录条件仍由工具管理。
- **#558 通用模式复验**。上表为 #529 原始权限视角。保留原字段探针和宿主矩阵作为对照，沿用相同隔离条件、程序路径和 ID，另运行下列命令。新入口固定使用 `["acp"]`，不继承登录、不发提示或设置。它从宿主会话建立事件中仅提取候选数和当前值是否存在，顺序为新建、同 ID 恢复。

```powershell
cargo test -p auriga-host --locked --test driver_model_permission_switch -- --ignored --exact real_acp_session_modes --nocapture
```

Windows 下 OpenCode 1.19.6 两次都读到 2 项及当前值，原权限列表均为 0。agy 1.5.25 两次都读到 4 项及当前值，原权限列表均为 4。两工具关闭后受管进程均归零。[标准 ACP v1 解析](../../crates/harness-driver/src/engines/acp/protocol/session_modes.rs) 适用于任意同形响应。其他版本应以该连接实际返回为准。读到当前值不证明可写或恢复前后值相同，未验证有真实历史时的模式持久性。
- **原生驱动评估**尚无足够依据。当前样本未证明认证限制或模式差异必须通过厂商专用驱动解决。

## 5. agy 空会话恢复对照（#559，Windows，2026-12-12）

**第一次可见差异出现在 agy 1.5.25 的原生恢复响应。** 在未含 #558 的 `34671b4c` 上，#529 无夹具宿主矩阵两次复现。下表使用[分段探针](../../crates/host/tests/agy_mode_restore.rs)，每行单独新建一个空会话。每次握手均为 ACP v1，声明支持两种恢复方法。新建时 `modes.currentModeId` 和 `configOptions` 中 `category=mode` 的 `currentValue` 均为 `default`，各有 4 个候选。

| 路径 | 实际请求 | 关闭前两条通知 | 原生响应的两组当前值 | 驱动或宿主观测 |
| --- | --- | --- | --- | --- |
| 直连 ACP | `session/resume` | plan、plan | default、default | default |
| 直连 ACP | `session/load` | plan、plan | default、default | default |
| HostHarnessAdapter | `session/resume`，未回退 | plan、plan | default、default | default |

每行仅一次 `session/set_mode`。成功回执本身没有当前值，随后依次收到 `current_mode_update` 和 `config_option_update`。两者是设置后至关闭前最后可见的模式证据。每次旧进程组退出后按原 ID 重连，响应显式返回相同 ID，仍各有 4 项。六次关闭均观测到转发器与工具从 2 个进程降至 0。全程无提示、列举、预览或恢复回写。

这组样本中宿主与同次原始值一致，直接调用也能复现。证据仅限此版本的空会话，无法区分未持久化、空会话特殊处理或恢复时重置。没有读取工具内部存储。缺少独立测试凭据，完成一轮后的三条路径均为 `not-run`。macOS、Linux 未执行。#558 修改解析后可原样复跑，分别检查通知顺序、两组原始值及 `raw_matches`，尤其注意区分上游返回值变动和宿主投影偏差。

### 复跑

使用仓库 Node 环境和单独的 Cargo 输出目录。PowerShell 在仓库根目录执行，先核实 agy 版本、绝对入口及系统凭据隔离。探针在受管进程组内用 Node 转发标准输入输出，工具参数仅为 `acp`。每个样本独立临时目录，同一个样本重连时保留原工作区和登录环境。

```powershell
$env:AURIGA_MATRIX_ID = 'agy'
$env:AURIGA_MATRIX_CMD = (Get-Command agy.exe).Source
$env:AURIGA_MATRIX_ARGS = '["acp"]'
$env:AURIGA_MATRIX_MODE = 'plan'
$env:AURIGA_MATRIX_TEST_LOGIN = '0'
$env:AURIGA_MATRIX_TURNS = '0'
cargo test -p auriga-host --locked --test agy_mode_restore -- --test-threads=1
cargo test -p auriga-host --locked --test agy_mode_restore -- --ignored --exact agy_empty --nocapture
cargo test -p auriga-host --locked --test real_acp_matrix -- --ignored --exact real_acp_matrix --nocapture
```

第一条测试只用合成对端。第二条仅在新建双字段一致、当前为 `default`、候选集合相同且含 `plan` 时显式设置。只保留有限分类、计数和布尔值。对照 `before_close`、恢复方法、`echoed`、`matches_plan` 和 `raw_matches`。诊断成功允许恢复值与请求不同。第三条复核无夹具宿主结果，含列举与预览，单独解读。

仅在已隔离的专用测试账号且获准推理时，将 `AURIGA_MATRIX_TEST_LOGIN` 和 `AURIGA_MATRIX_TURNS` 同时设为 `1`，只运行第二条并把 `agy_empty` 改为 `agy_history`。这会继承测试账号环境，三条路径各发一次可能计费的合成请求。要求最后一行回答 OK 且终态为 `end_turn`。恢复阶段不重发提示或设置。受控历史样本只验证探针。
