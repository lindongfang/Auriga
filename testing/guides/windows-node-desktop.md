# Windows 独立节点与桌面单包验收

适用于 x64 MSVC。组包、真实窗口和安装事务各自留证。正式候选需要干净提交、独立复验和安装现场。开发快照、受控回环和故障样本只能用于各自的对照。这里给出操作入口，判据见[桌面规格](../../openspec/specs/desktop-shell/spec.md)、[节点规格](../../openspec/specs/host-daemon/spec.md)、[平台职责](../../docs/architecture/backend/platform.md)和本次受测版本的 NPKG-001 至 013。

## 1. 从两个独立空目录组包

在[仓库根](../../README.md)准备固定版本的 Node.js、Rust、MSVC x64、Windows SDK、Git、系统 tar 和 PowerShell 7.4 或更新版本。确认工具链、用户和依赖来源可信。在工作树外短路径建立本用户私有的父目录，下面用 D 盘示例。每次都用不存在的子目录。不要在有用户数据的目录重试，也不要覆盖失败现场。

```powershell
$win = (Resolve-Path testing/ci/windows).Path
$area = 'D:\npkg-run'
pwsh -NoProfile -File "$win/private-root.ps1" -Create $area
git status --short
git rev-parse HEAD
npm run package:windows -- --out "$area\a" --samples --offline
npm run package:windows -- --out "$area\b" --samples --offline
```

每步确认成功才继续。离线模式需先有两层 npm 和 Cargo 锁定依赖缓存。可省略 `--offline` 使用已批准来源，`--jobs N` 仅约束本次 Cargo。日常普通打包省略 `--samples`。`--development` 仅用于本地自测，包含工作区变动，复读必须带同一选项，禁止用于独立交付。

[构建入口](../ci/windows/package.mjs)按提交从 Git 导出，逐项核对源码对象。先单独构建默认节点作运行库对照，再对交付节点的 x64 目标单独启用静态运行库。两者构建时都没有前端依赖和预制页面。随后按根目录和 clients 的锁文件安装构建工具，跳过安装脚本，运行 `build:web` 并构建普通桌面。保持 Tauri 原有链接方式。检查 DLL 只用系统 SDK、MSVC 和本次程序摘要。构建目录约定如下。

| 位置 | 核对内容 |
| --- | --- |
| `source.json`、`pair.json`、`logs` | 提交、源码、锁文件、工作台资源、工具版本、目标、编译参数、特性、依赖图、真实产物哈希 |
| `dist` | `Auriga-0.1.0-x64.msi` 及相邻清单。只交付一份 MSI，清单不参与安装 |
| `lab` | 可选 `0.0.1` 旧版和隔离故障样本。安装器版本不同，程序与本次普通候选相同 |
| `assembly.json`、`readback` | 各包和检查 DLL 的来源、表、嵌入流、解包文件和反例判据 |
| `guard-tests`、`model.json` | 进程私有注册表、标识和目录对照。登记布局与重启检查在模型中由测试替身提供 |

每次从**成功构建的受信输出**单独保存 `Assembly SHA-256`。独立测试者通过已核实的交接记录取得两值，设为 `$hashA`、`$hashB`。不能临时用待核目录自报摘要替换。保留两个原始构建位置，编译日志中有原始绝对路径。不要把原始日志、数据根、注册表文件或安装日志上传到报告。

```powershell
npm run check:package:windows -- --out "$area\a" --sha256 $hashA --scratch "$area\read" --repeat "$area\b" --repeat-sha256 $hashB
```

单包检查省略两个重复参数。独立读取 MSI 摘要、表结构和行、两种入口读出的嵌入 DLL、导出、CAB 成员及其实际字节。用 dumpbin 分别检查 x64 架构、子系统与导入，拒绝开发库、调试库和未知库。核验不运行待核程序。查看 `read\checked.json`、`read\repeat\checked.json`、两边的 `controls\rejections.json` 和 `read\comparison.json`。交叉核对相同来源、特性、版本、工具与资源，另列每次程序、各节、CAB、DLL、整包摘要、时间戳和 PackageCode。程序摘要有差异须定位并记录，不能用时间戳取代来源核验。每件实物必须与所属构建的输入字节相同。两次构建的文件不要混用。未完成检查的 `unverified` 不可作为候选。

### 单独核验 Vue 候选

仅按[集成变更的 EX-01](../../openspec/changes/integrate-vue-workbench/plan.md#ex-01-windows-测试包选择候选实施前记录)在隔离环境使用。上面的两次默认组包与复核照常执行。候选与默认包的文件名、版本和安装身份相同，务必另用两个尚不存在的输出目录和两份可信摘要，禁止覆盖原包、装入现有用户环境或发布。

```powershell
node --test testing/ci/windows/workbench.test.mjs
npm run package:windows -- --vue-candidate --out "$area\vue-a" --samples --offline
npm run package:windows -- --vue-candidate --out "$area\vue-b" --samples --offline
```

按前述方式单独交接两次成功输出的 `Assembly SHA-256`，分别设为 `$vueHashA`、`$vueHashB`。同一条复核命令的两个制品必须对应同一入口。

```powershell
npm run check:package:windows -- --vue-candidate --out "$area\vue-a" --sha256 $vueHashA --scratch "$area\vue-read" --repeat "$area\vue-b" --repeat-sha256 $vueHashB
```

候选通过 `npm --prefix clients run build:vue` 生成独立的 `dist/vue-candidate`，只在桌面 Cargo 构建时传入对应的 `TAURI_CONFIG`。核对 `pair.json`、`assembly.json`、每份 MSI 相邻清单和 `checked.json` 的 `workbench` 均为 `vue-candidate`。核验器将 `pair.json` 的 `desktop.frontendDist`、`desktop.depInfo` 与发行目标 `auri-desktop.d` 中的实际程序路径和资源逐项核对，保留原构建目录供复读。默认包沿用原清单，不补标记。

再分别执行以下反例，各自应以 `wrong-workbench` 拒绝。使用正确交接的摘要，避免因其他原因失败而误判。

```powershell
npm run check:package:windows -- --out "$area\vue-a" --sha256 $vueHashA --scratch "$area\reject-vue"
npm run check:package:windows -- --vue-candidate --out "$area\a" --sha256 $hashA --scratch "$area\reject-default"
```

按[IVS-013 至 016](../../openspec/changes/integrate-vue-workbench/tests.md#ivs-013-windows-默认安装包构建和来源回读)分列默认与候选证据。来源核验后，候选实际装载、安装及维护仍须在独立的授权可还原快照上验证。

## 2. 独立客户端与本人授权

把 A 的 `pair.json` 中 `node.file`、`desktop.file` 对应文件复制到干净的同一私有目录 `$pair`，保留原程序名。逐个反查 SHA-256。确认只有这两个程序，系统已具备 WebView2。`$auri` 指向其中的 `auri.exe`。普通本机组由程序新建私有测试根。

```powershell
node testing/ci/node-clients.mjs "$area\outside" both
node testing/ci/node-clients/ordinary.mjs $auri "$area\outside"
```

查 `outside\clients.json` 及两份依赖图。两个工作区外程序分别只启用 local 或 remote。确认同根选主、异根隔离、本机授权范围及非交互拒绝。受控回环另在同版测试宿主执行，限专用进程内设置 `AURIGA_TEST_EXTERNAL_CLIENTS` 指向该 outside 目录，按 [README](../../README.md) 先构建两件模拟程序并核实无历史残留。

```powershell
cargo test --locked -p auriga-node --all-features --test m5_remote_notifier_and_hpke -- --ignored --exact external_client::npkg_003_004_standalone_remote_receives_authorized_frames --test-threads=1 --nocapture
```

使用同版工作区外客户端与受控宿主另跑 Windows 共享取消。先在同一个测试目标目录构建唯一一份 `mock_codex_app_server` 和 `m5_remote_notifier_and_hpke`，从本次 Cargo 的 `compiler-artifact` 条目独立核定该替身的摘要 `$mockDigest`。两个工作区各自发一条输入，本机从发起前订阅，独立远端在两个回合均活跃时订阅。另核对授权的完成计数器在取消第一条后仍为零、第二条正常完成后为一，撤销该设备并核实断线。

```powershell
$env:AURIGA_TEST_NPKG_CODEX_SHA256 = $mockDigest
cargo test --locked -p auriga-node --test m5_remote_notifier_and_hpke -- --ignored --exact external_client::shared::npkg_007_shared_remote_confirms_turns --test-threads=1 --nocapture
```

按 NPKG-002 另测普通发行节点。使用另一专用构建目录，在仓库根新开专用 pwsh，核实两个模拟程序在该目标的 release/deps 中各只有本次一件。此处不用第 3 节 x64 外置目录。`$nodeSha256` 为前面独立核定的 node.sha256。记录测试程序和发行程序各自的摘要。

```powershell
$env:CARGO_TARGET_DIR = "$area\node-timing"
. ./testing/ci/windows-owner.ps1
cargo test --locked --release -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run
$env:AURIGA_TEST_NPKG_NODE = $auri
$env:AURIGA_TEST_NPKG_NODE_SHA256 = $nodeSha256
cargo test --locked --release -p auriga-desktop --test m3_desktop_shell -- --ignored --exact startup::standalone::npkg_002_standalone_node_startup --nocapture --test-threads=1
```

分别保留五个新根、最后一根写入已完成的合成回合并完全退出后五次冷起、每次另开一条活节点管理连接的原值。首两组从创建前计至实收管理状态，第三组单计新连接至实收。映像、身份、端点和锁另验。保持默认保护，预置历史只在计时外使用受控宿主。此组不替代 DAEM-006 或桌面时限。

**真人分支**须使用隔离用户的全新根 `$data` 和绝对路径合成工作区 `$workspace`。只在该根的 `harness-config.json` 指定外置 ACP 替身。沿用[桌面测试配置](../ci/windows/desktop-drivers.ps1)中的版本 1 与 agy 的声明式配置，customProgram 指向下节原名的 `mock_acp_harness` 实物，不带长回合标识。禁用其他入口。确保实际入口为 `acp`、原程序和摘要一致，不能回退至厂商账号。前台运行 `& $auri daemon start --foreground --data-dir $data --log-dir "$data\logs"`。另开两个真实受信终端，以下每次 CLI 都带 `--data-dir $data`。

1. 本人运行 `remote enable --listen 127.0.0.1:0`，核对监听、模式、指纹并按终端要求本人确认。查 `remote status --json`。禁止脚本代输或预写账本。
2. 将一次性配对信息直接通过本机管道交给本版独立程序。不要记录管道或打印配对码。
   ```powershell
   & $auri remote pairing-code --data-dir $data --json | & "$area\outside\npkg-remote.exe" --pair $workspace
   ```
3. 另一终端通过 `device pending --json` 及 `device approve --request-id <本次请求>` 逐项核对节点、设备、角色和程序显示的公钥指纹，本人完成批准。等待独立程序实收会话、附件区间和断线后的续订，再按提示核对并执行 `device revoke --device-id <本次设备>`。须见终止原因、重连和附件拒绝。不要复用上次密钥。
4. 用 `remote disable` 和 `stop` 有序结束，确认进程退出与锁可重获。其他角色、重配、禁用、过期与停机并发按 NPKG-003、004 分支另验。未获操作者、环境或设备条件的分支各记 `not-run`。

## 3. 普通窗口与受控长回合

在构建机取两份外置夹具。用专用新 pwsh 进程与独立输出，先确认未继承 RUSTFLAGS 或 CARGO_ENCODED_RUSTFLAGS。仅在这个进程指定下列设置，结束即退出，不写入用户环境。

```powershell
$env:CARGO_TARGET_DIR = "$area\drivers"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-Ctarget-feature=+crt-static'
cargo test --locked --release --target x86_64-pc-windows-msvc -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run --message-format=json-render-diagnostics
```

从本次 Cargo 的 `compiler-artifact` 精确取两个 executable，分别记为 `$acp`、`$codex`。另在无上述设置的构建进程按 README 准备工作台和同目录节点，用 `cargo test --locked --release -p auriga-desktop --test m3_desktop_shell --no-run --message-format=json-render-diagnostics` 取 `$peer`。逐一用 `dumpbin /headers`、`dumpbin /imports` 和 `Get-FileHash` 核实架构、依赖及来源。任何测试工具缺运行库都要单列，不能把依赖复制到安装目录。夹具、进程观察器、证据和安装目录保持分离。

在无人使用的交互桌面运行，每次新起 pwsh，不与其他 UI 测试或真人操作并行。脚本只控制自己启动并核实的窗口。每个 EvidenceRoot 要求是绝对路径且尚未创建。Node.js 只供测试工具分段审计替身和停机后只读对账。`$nodejs` 用挂载的 x64 `node.exe` 绝对路径，`$nodejsSha` 和 `$nodejsVersion` 从受信构建机独立留存的清单取对应 SHA-256 及带 `v` 的精确版本，例如 `v22.20.0`。每次调用都重新验摘要与版本。不可改全局 PATH 或由待验文件自报摘要。正式启动门禁另运行 `cargo test --locked --release -p auriga-desktop --test m3_desktop_shell desk_003_ -- --ignored --test-threads=1`，每轮先保留独立结果。

```powershell
$common = @('-ReleaseDir',$pair,'-AcpMock',$acp,'-CodexMock',$codex)
$observer = @('-NodeJs',$nodejs,'-NodeJsSha256',$nodejsSha,'-NodeJsVersion',$nodejsVersion)
pwsh -NoProfile -File "$win/verify-desktop-observer.ps1" @observer
if ($LASTEXITCODE) { throw 'Unverified observer' }
pwsh -NoProfile -File "$win/desktop-cleanup-tests.ps1" -Node $auri -EvidenceRoot "$area\cleanup"
if ($LASTEXITCODE) { throw 'Cleanup checks failed' }
pwsh -NoProfile -File "$win/desktop-driver-process-tests.ps1" -Node $auri -AcpMock $acp -CodexMock $codex -EvidenceRoot "$area\processes"
if ($LASTEXITCODE) { throw 'Driver process checks failed' }
pwsh -NoProfile -File "$win/workbench-navigation-tests.ps1"
if ($LASTEXITCODE) { throw 'Navigation checks failed' }
pwsh -NoProfile -File "$win/workbench-window-tests.ps1"
if ($LASTEXITCODE) { throw 'Window identity checks failed' }
& $nodejs "$win/verify-desktop-drivers.mjs" $area $acp $codex
pwsh -NoProfile -File "$win/desktop-startup.ps1" @common -PeerTest $peer -EvidenceRoot "$area\boot"
pwsh -NoProfile -File "$win/desktop-startup.ps1" @common -PeerTest $peer -EvidenceRoot "$area\loss" -Recovery
pwsh -NoProfile -File "$win/desktop-attach.ps1" -ReleaseDir $pair -PeerTest $peer -EvidenceRoot "$area\reject"
foreach ($scenario in 'active','approval','shared') {
    pwsh -NoProfile -File "$win/desktop-continuity.ps1" @common @observer -EvidenceRoot "$area\$scenario" -Scenario $scenario
    if ($LASTEXITCODE) { throw 'Incomplete window run' }
}
```

- 普通窗口热组复用已核实的节点，仅给本轮桌面进程设置 `RUST_LOG=info,auriga_desktop::startup=debug`。正常退出后，在本轮隔离日志的新增内容中核对唯一桌面进程号及其初次附着累计值。校验程序、创建时间、窗口身份和原节点，逐轮判断 300 ms。禁止用普通窗口出现时间或自动退出组数据替代。初次冷启和同根复启保持默认日志，核对该目标无输出。运行 `pwsh -NoProfile -File testing/ci/windows/desktop-attach-metrics-tests.ps1` 验证缺失、重复、替换、错位与阈值。原来没有该观测的制品仍保留缺项。
- 首次初始化、同根有历史且原进程已退、附着已有节点各留五轮原始值。记录创建身份、保护级别、文件占用、锁、端点和实际退出。`attachHandshakeMs` 与 `firstReadyMs` 从同一入口起算，外部计时、窗口可操作、交互完成另列。保留 DESK-003 冷启 1.5 秒、热附着 300 毫秒及第 6 批 500 毫秒各自的原判据。`-Diagnostic` 只做一轮定位。不要用跳过安全初始化、预启动或缩减采样代替。
- [进程反例](../ci/windows/desktop-driver-process-tests.ps1)在单独的测试进程中运行。两份副本各用空参、错误参数对照，要求零日志也能识别额外启动。另在真实测试节点停止后保持替身输入打开，首次停机与恢复后须分别拒绝一件、两件已发终态但仍存活的替身。核对异常和取消时保留失败、原进程退出及同名异根进程连续。两件替身各另测延迟 650 毫秒释放输入与首次停机后额外启动又退出。首次查到仍活跃就必须失败，即使后来退出也不能通过或重新拉起节点。最终清理独立核实，确认已知进程全部退出。此处故意保活，不计为产品泄漏。
- [导航对照](../ci/windows/workbench-navigation-tests.ps1)只验证自动选回、控件替换、重复标题、错误窗口与按钮判别。普通窗口复测必须在原进程和窗口中看见唯一实际会话标题。侧栏定位共用七秒预算，只可调用一次导航。标题、按钮或调用对象在截止后才返回时，必须拒绝且不能再点击。同步查询自身可能超时返回，保留实际耗时。
- [窗口身份对照](../ci/windows/workbench-window-tests.ps1)在取控件和调用对象期间改变窗口、进程或会话。只允许本次启动时记录的进程对象、进程号、窗口句柄和控件树。查询返回、接受计时或选中值以及写入和点击前重新核对。实际输入、发送、审批和停止须核对目标会话，不重发。
- 三组窗口计时沿用创建进程前的同一起点。分别保留首次识别主窗口 `windowMs`、取得自动化根控件 `automationMs`、“新建”可用 `enabledMs` 与对话框实收 `dialogMs`。前两项只定位等待阶段，不能替代可操作判据或已有节点握手。
- 每阶段将[匿名作业的内核通知](../ci/windows/driver-processes.cs)与累计创建数对账。要求 `jobObserved` 等于 `jobTotal`，`checkedLaunches` 与专用映像、摘要、进程号、系统创建时间及全部启动记录逐件对应。停机、再启前和结束时 `liveDrivers` 为零，最终核实 `driverExitConfirmed`。通知丢失、无法读取身份、异常收尾或强制清理都不能通过。观察范围只包含专用验收进程及其本轮后代。
- 关窗前后核实 `progress.jsonl`、两份进程实收及停机后两库对账。active 与 approval 走 ACP，shared 要在同一 Codex 进程有两个独立回合。核实关窗取消与确认、窗口关闭期间的新增进度、原生代际、重开后无重复发送、只取消第一轮与另一轮最终完成。恢复单测两类原生入口和未改项，配置不得变化。
- 按节点启动、首次配置、活跃、关窗、重开、完成、停机、再启、重载、恢复及结束分段核实两份替身的完整记录，包含无会话号的探测。核对共享进程的空目录、每个工作区、两种原生参数、非敏感环境字段和宿主私有通道隔离。每次只读取本窗口当前会话的模型触发器值，核对共享会话间隔离及恢复新值。多进程、多探测、观测歧义、无结果和错误绑定均不能通过。
- 启动、失败退出和停止均限时核实。核对进程号和系统创建标识，遇到同号替换、身份未知、未清端点或持锁都须留证。清理仅允许使用本轮保留的进程句柄或已核实作业与端点的同一节点，禁止按名称终止。
- 失联分列关闭及同窗显式重连。持锁无监听、身份不符及协议不符各核一次可见提示与独立冒烟错误，不能出现替代节点、业务库或残留。独立部署时使用新建的图形快捷方式。实装入口见下一节。

### 普通与实装共享会话的实时对照

上一组保持远程关闭，进度文件中 `witness` 为 `not-run`。另在有真人和受信终端的隔离用户下运行下例。实装组按第 4 节追加三个实装参数，另用全新根。第 5 节的共享组另加同一组观察参数，只在维护已经拒绝且工作台重新就绪后开始实时核对。维护和批准共用原生回合的总时限。`$remote` 是第 2 节的独立 `npkg-remote.exe` 绝对路径，`$remoteSha` 来自受信构建的 `clients.json`。只在提示的等待期间操作单独终端，不操作被测窗口。

```powershell
pwsh -NoProfile -File "$win/desktop-continuity.ps1" @common @observer -Scenario shared -EvidenceRoot "$area\live" -SharedObserver $remote -SharedObserverSha256 $remoteSha
```

1. 见到 `await-manual-loopback` 后，确认本次证据根下仅有一个新的 `npkg-*` 目录。只在它的 `data` 子目录按第 2 节本人启用 `127.0.0.1:0`。脚本按进程、锁、身份、保护和监听检查，配对码直接经匿名管道传给已校验的观察程序。核实申请设备、角色和公钥指纹后本人批准。启用及批准各限 85、90 秒，原生任务从发起起最多等待 240 秒。
2. `shared-ready` 必须先实收两个不同会话相符的输入、工作区、代际及关窗和重开进度。窗口取消第一条，核实同一原生会话和回合仅一次中断、该轮仅一个完成锚点，摘要第一条空闲、第二条仍活跃，才能见到 `shared-first`。随后第二条产生新增进度，收到 `shared-progress` 才放行正常结束。任一错序、重复终态、换代、滞后或丢失均不通过。
3. 观察程序提示后本人撤销本次设备，见 `closed DeviceRevoked` 后关闭该隔离根的网关。停机后对齐两个会话、代际的摘要、轮次和终态序号，见 `matched` 后再核恢复。任一步中断，核对本轮设备与网关状态，按第 2 节撤权、关闭并隔离现场。不得沿用上一次授权。
4. 对外时间线会把两类空终态文本合并为同一种表示。须结合实收的定向中断、另一条回合放行前的进度和正常完成来区分。离线合并行、窗口空闲或仅驱动发送均不能单独证明终态。未做真人审批时本组保持 `not-run`。

## 4. 隔离机新装和实际入口

**NPKG-010 至 013 只允许独立测试者在获准、可还原的 Windows x64 隔离机执行。** 禁止在用户机器试装。无授权、无法还原、缺少真实入口或目标时点时分别记 `not-run`。已经执行但违反判据记 `failed`。不能用部署目录副本、解包、手工补救或模型通过代签。

1. 以无开发工具、无额外运行库、无旧版、无预启动节点、无 PATH 同名程序的新用户快照为起点。记录 Windows 和 WebView2 版本、时间、当前用户范围、是否需要重启、服务及进程变化。先仅带入已核验的一个 MSI，校对外部留存的大小与摘要，断开外网。交互与静默分别从原快照开始，保存调用方式、返回码与私有详细日志。另开分支试改 ALLUSERS、载荷位置、禁用回滚和占用提示，核对执行阶段拒绝及无越界残留。
2. 验证实际新装、首次用户桌面启动和可加载性之后，再带入独立证据工具和清单。工具须离开程序目录。用系统 x64 Windows PowerShell 或 pwsh 运行[只读观察器](../ci/windows/installation-observation.ps1)。输出目录只供隔离用户访问。
   ```powershell
   powershell.exe -NoProfile -File "$win/installation-observation.ps1" -DisposableVm
   ```
   在每个稳定时点保存 JSON。比对 `family`、`old`、`candidate` 与 `maintenance`。已装一方仅 user 为 5，路径正确、组件状态 3，两个当前用户注册表值各自指向已核实路径。程序和快捷方式有实际文件标识，目标、参数和工作目录正确。另一方不应再有登记、组件值、两件实物和可用入口。单独检查维护记录、标识实体、待替换和系统状态。读取不全则保留现场，不推断缺席。
3. 实际双击开始菜单项，另从同版安装目录直接启动。核对 `%LOCALAPPDATA%\Programs\Auriga\<版本>` 下的两件程序及加载模块、两端版本、实际运行路径、进程号和创建时间。用同目录 `auri status --json` 查默认根。本机 `Hello`、`LocalOwner`、工作台授权操作及事件都要实见。关窗后检查原节点仍在，重开附着该节点。应用和安装不得另装依赖、增设服务、联网拉取、提权或注册自启。
4. 安装实际运行验证与带观察工具的复测分列。后者可在独立快照挂载仅供观察的 pwsh、同版 Node.js、测试文件和外置程序，不改 PATH，不向安装目录补 DLL。重新设置 `$pair` 为安装目录并重建 `$common` 和 `$observer`。连同 `testing/ci/windows/` 内相邻脚本、模块、C# 辅助文件和上层 `windows-owner.ps1` 一起带入。按可信构建记录逐件复核 pwsh、独立观察器、Node.js、夹具及脚本摘要。按第 3 节重跑三组计时、失联与活动任务。连续性脚本再带 `-DisposableVm -RegisteredManifest $manifest -ManifestSha256 $digest`，其中 `$manifest` 是当前安装包的相邻 JSON，`$digest` 从已验证的 assembly 对应 `manifest.sha256` 取得。
5. 对实际开始菜单的三种附着拒绝，各从已装但**未启动过**的全新隔离用户快照开始。下面以身份组为例，另外两次分别改为 lock 和 protocol。
   ```powershell
   pwsh -NoProfile -File "$win/desktop-attach.ps1" -ReleaseDir $pair -PeerTest $peer -EvidenceRoot "$area\identity" -Cases identity -DisposableVm -RegisteredManifest $manifest -ManifestSha256 $digest
   ```
   脚本使用未改参数的已登记快捷方式。身份组仅将对端节点复制到另一位置，实际启动的仍是安装桌面。普通图形分支使用从未创建的默认数据根，冒烟另用新根。逐一确认实际可见一次脱敏提示、退出 1、无新节点或业务进入，原锁未删换且可重获。

## 5. 任务在先与维护拒绝

用普通旧版已装快照重做升级、修复、卸载。普通新版另做修复、卸载。每个请求、交互模式和任务各自还原快照。先运行下例，`$e` 是新的私有证据位置。下例核对关窗时的维护拒绝。共享组另按第 3 节带 `-SharedObserver $remote -SharedObserverSha256 $remoteSha` 重做，才能核对维护后定向取消和唯一终态。

```powershell
pwsh -NoProfile -File "$win/desktop-continuity.ps1" @common @observer -EvidenceRoot $e -Scenario shared -DisposableVm -RegisteredManifest $manifest -ManifestSha256 $digest -Maintenance upgrade -MaintenanceUi silent
```

- `-Scenario` 依次为 active、approval、shared，`-Maintenance` 为 upgrade、repair、remove，`-MaintenanceUi` 为 interactive 或 silent。参数仅作等待与证据标签。脚本不调用安装器。
- 看见 `awaiting-maintenance` 才在另一终端发起**对应的一次**真实维护。记下受测包与来源、实际参数和调用方返回码。升级用新版普通包 `/i`，修复用当前原包 `/fa`，卸载用当前原包 `/x`。交互和静默分开，静默加 `/qn`。逐次加 `/norestart` 和 `/L*v! "$e\maintenance\installer.log"`。等待该次安装进程结束，将**实际** ExitCode 按十进制先写入同目录的全新临时文件，关闭后用 `[IO.File]::Move` 原子改名为 `installer.exit`。脚本等待上限 150 秒。不能预写返回码或拿旧日志重放。
- 观察器核对占用前后的登记、实物、快捷入口、标识、锁、节点身份和原生进程。当前关窗留节点组必须退出 1603，`AuCheck` 唯一失败前收到 `Auriga preflight blocked: node-busy. Maintenance cancelled.`，不能进入安装事务。只有重启管理器明确列出占用且完成会话，或打开对应映像出现共享冲突才属于占用。仅桌面占用另须 `desktop-busy`。`identity`、`paths`、`restart`、`registration`、`unknown`、通用拒绝、矛盾原因或时序不符都不能作为命中。原始日志只留在隔离机。脱敏摘要仅识别规定的英文和中文动作行，遇其他格式人工逐项复核。必须另查实际调用与请求相符，并有交互提示或静默报告。关窗后原任务不能自然结束，重开须继续直到指定放行和唯一终态。
- 另以空闲节点、仅桌面、分别占用一个文件、不同目录同名进程、未知或不一致登记、并发维护和正常修复交叉验证。分别核实 Restart Manager 只登记本产品两件路径，会话均结束，没有停进程或安排替换。占用后先完成任务和正常停机，再在单独可还原分支重启复验。禁用回滚、未决替换、无法判断重启状态都不应提交。

## 6. 维护在先、故障和接手

每次用同一已核验的普通旧版快照。先完成合成任务，关窗、有序 stop，确认进程已退、端点消失、锁可再取并释放、映像占用解除。保留正常升级和两类故障的独立现场，不能混用另一次构建的旧版、故障包与普通包。用隔离机私有详细日志及第 4 节现场观测两条独立证据核对事务动作。

| lab 样本后缀 | 观察时点及目的 |
| --- | --- |
| observe-upgrade | 预检后未建立维护目录、两版共存、旧版实退而外层未提交，各处可停顿。分别让应用先进入、维护先进入 |
| before-removal | 新版已实写，旧版完整。停顿放行后，类型 19 在移除前失败 |
| after-removal | 先观察共存，再确认旧版已实退。放行后，类型 19 在提交前失败 |
| child-failure | 创建共同目录后模拟本次外层子目录创建失败，验证仅创建者清理刚建的空目录 |
| commit-retain、rollback-retain | 分别在外层记下提交和回滚后模拟标识清理失败 |
| commit-pause、rollback-pause | 分别在两种完成方向持久化后、首次删除前停顿，按获准的隔离机故障注入流程中断原执行者 |
| partial-release | 记录首项已清而其余待清的状态，做相符与不相符两组接手 |
| commit-root-gap、rollback-root-gap | 共同目录刚删且尚未回写剩余集合。确认原登记仍指向最后一个待删项，未获准启动 |
| commit-clear-failure、rollback-clear-failure | 剩余集合已归零，清除恢复登记前故障。确认没有维护目录时仍因登记拒绝两程序及快捷入口 |

以上两类末步故障分别在提交和回滚方向取证。新外层用原包按第 6 步接手。确认清理前始终没有打开业务根，独立部署对照可用，清理后从保留版本冷起、重开并附着。普通父安装的子会话和升级移除的内层都需独立拒绝恢复，核对登记和目录实体不变。

停顿只在相应隔离样本中。先核实本包 `kind.code`，确认 `HKCU\Software\Auriga\PackageTrials\{PackageCode}` 下无旧放行值，详细日志须实见 `Auriga trial ready` 和本次阶段。独立观察、核对后，只在**该包**的上述专用测试键设置该阶段同名 DWORD 为 1。每处等候上限 180 秒，超时退出或取消不能计为类型 19 命中。不要改产品登记或维护状态。新一组还原快照。

1. `BeforeEnter` 位于准备完成和开启事务之间。交叉组让原程序先进入工作并持有映像，放行后须见维护重新检查并拒绝，任务仍在。同名异目录对照须不受影响。
2. `BeforeRetire` 位于 InstallExecute 和 AuWritten 成功后。检查新旧两版登记、组件键、两件实物、快捷入口和外层标识。分别和并发从两版安装目录直接运行 `auri daemon start --foreground`、普通 `auri-desktop`，再启动各自**实际**登记入口。空根、含合成历史的默认根分别留证。核对快速失败、退出码、原锁、无新端点或握手、无身份初始化、无工作台、无读写及无额外业务进程。不应出现等待点击的附着提示。时点以进程起止和安装动作交错为准。
3. `BeforeCommit` 先由事务记录和现场同时证明 RemoveExistingProducts 成功，旧文件、组件、产品、旧入口均已撤走，内层标识释放但外层仍在，InstallFinalize 未开始。单独重测新版和快捷入口，旧版缺席不算曾经拒启。缺此证据，晚期故障不得签通过。
4. 早晚两组分别核实类型 19、非成功返回、逆序回滚、旧版完全恢复、新版无残留、无未决替换、外层最后释放。用旧快捷方式实际重开，核对原身份和历史。重启后再测。另从原快照用未经改变的普通新版升级，核实仅新版成套可用、冷启动与活附着、数据一致和降级拒绝。
5. `BeforeCleanup` 和清理失败组分别记录原操作、外层完成方向、本用户、原包、两版摘要、随机标识、卷与文件标识、实际剩余集合。观察器只报用户是否一致，不转储用户标识或登记原文。`journal.Phase` 依次 1 至 7 表示进行中、待内层、已加入、已退出、已终检、已提交、已回滚。`Remaining` 的 1、2、4 位对应共同目录、外层、内层，`Deleting` 是正在清除的一项。先实测仍被阻止的三个入口。
6. 仅在核准隔离机上、原执行者已经退出、系统恢复已经结束后，用新进程执行 `msiexec /i "<原包绝对路径>" AURIGARECOVER=1`。核实新的外层执行序列在业务文件变更和新事务之前完成核对，只逐项清理吻合的空标识及其登记，明确结束，不转入普通安装。按原方向核对保留版本、实际冷起、重开附着及全部数据。另测重复、错包、在途、内层、未知内容、同名换目录、错误标识、占用、未决重启以及清理一半的两种现场。不得手删、替换、覆盖安装或让应用自行清理。

## 7. 卸载、重装与交接

准备已配对的合成设备、会话、展示、正式附件、用户配置和工作区对照。另在版本目录放入非组件文件 `auriga-unmanaged-test.txt`，独立快照留空目录组。记录公开身份比对、保护、授权范围、合成记录及附件区间读取。不得读取、哈希或导出私钥。正常停机后卸载，重装前核对每件受管文件、组件值、产品、快捷入口和标识均消失。空目录应移除，含非组件文件的目录及其内容保留。检查数据根及工作区不受影响。

同一用户、同一普通 MSI 和原数据根重装。观察新的登记、实际启动路径与两进程，再次冷起和活附着。用原设备实签握手，读取原会话、展示、附件区间及拒绝对照。验证原设备时，用另一份全新快照按第 2 节本人批准一次，将 `--pair $workspace` 换成 `--retain $workspace $signal`。`$signal` 是另一个私有目录中尚不存在的绝对文件路径。外部程序只在内存持有这一把临时设备密钥，保持该进程运行。出现 `ready-for-stop` 后按上文正常关窗停机，等待 `stopped waiting-for-port`。30 分钟内完成卸载、取证和重装，实际重新启动节点。本人查实原公开身份、原证书指纹和实际监听地址，需再次启用回环时仍须本人在真实终端确认。仅将新监听端口的十进制数字以 ASCII 写入旁边临时文件，关闭后原子改名为 `$signal`。程序只换回环端口，按原节点和证书固定值签名重连，核对同会话同代历史页、附件区间及越权管理拒绝。实见 `retained` 后再按提示撤权并检查拒绝。不能用重新配对、重建同名会话或还原快照充当恢复。

在开发机另以受控宿主核对同一外部程序，沿用第 2 节的独立构建与测试环境，把受控用例全名换为 `external_client::npkg_013_original_device_reads_persisted_session_after_restart`。这一路只覆盖宿主重启。

报告逐例记录提交、受测程序与包摘要、环境前提、操作者、时间、实际到达的动作和复核结论。对失败记录触发条件、两侧证据与残留，对未运行项列明所欠条件。无可还原隔离系统时只运行组包检查、`check-installation-state.ps1 -EvidenceRoot <全新绝对路径>`、`entry-guard.ps1 -ReleaseDir <独立程序目录> -EvidenceRoot <全新绝对路径>` 与获准的开发对照。两者分别验证合成报告和独立布局，不具备真实安装结论。
