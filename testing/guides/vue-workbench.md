# Vue 工作台验证指南

这些场景用于验证[前端架构](../../docs/architecture/frontend/overview.md)。执行前按[重构方案](../../docs/plans/frontend-refactor/overview.md)确认入口和已接入能力。行为预期依据[桌面工作台规格](../../openspec/specs/desktop-workbench/spec.md)。未确认的[产品差异](../../docs/plans/frontend-refactor/differences.md)单列，不计为通过。

[工程检查](../../docs/architecture/frontend/coding.md#工程门禁与反例)先验证扫描范围和反例。性能测量同时记录平台、版本和入口，系统级目标见[质量基线](../../docs/architecture/operations.md#3-性能与资源质量基线)。

## 生产与预览构建隔离

从仓库根运行 `npm run check:web`，按受测提交记录工作区差异、平台、工具版本、用例发现与实际执行数。对照[桌面壳规格](../../openspec/specs/desktop-shell/spec.md#L78)核实下列条件。

| 检查 | 操作与通过条件 |
|---|---|
| 框架与类型 | 检查 Vue 模板、两种脚本块、样式、共享源码、协议包、预览和测试。用类型错误、漏扫组件、非法 HTML、跨层依赖与旧框架导入核对失败位置 |
| 构建目录 | 先构建正式再预览，另按相反顺序执行。比对另一目录的全部文件与摘要，预览不得生成或覆盖正式来源记录。Tauri 的 [frontendDist](../../clients/apps/desktop/src-tauri/tauri.conf.json) 固定指向 `../dist/web` |
| 运行隔离 | 在 Chromium、WebKit 检查首屏、键盘和卸载。生产无桥时拒绝使用示例，历史预览参数也不能改变此行为。独立预览不访问真实宿主，反复挂载与关闭后监听、订阅和快捷键回到初始数量 |
| 内容隔离 | 检查生产依赖图、HTML、静态资源与全部异步分块。用别名、转导出、延迟导入模拟越界，确认生产构建排除预览、测试数据、旧框架与兼容桥。另按[制品来源核验](windows-node-desktop.md#核验-vue-生产资源来源)排除安装包混装 |

### 本地运行

在根目录先执行 `npm ci`、`npm ci --prefix clients`，按 [README](../../README.md#快速开始) 准备两种浏览器。正式与预览都从 [vue/index.html](../../clients/apps/desktop/vue/index.html) 加载 [vue/main.ts](../../clients/apps/desktop/vue/main.ts)，共用同一工作树的协议包和 [Vite 配置](../../clients/apps/desktop/vite.config.ts)。运行结果查[整合记录](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md)。

| 入口 | 构建 | 输出（相对 `clients/apps/desktop`） | 用途 |
| --- | --- | --- | --- |
| Vue 生产 | `npm run build:web` | `dist/web`，来源记录为同级的 `dist/web-build.json` | 真实窗口、普通安装包。无宿主时明确提示不可用。浏览器联调用测试进程注入的受控对端 |
| Vue 只读预览 | `npm --prefix clients run build:preview` | `dist/vue-preview` | 仅合成数据。开发时用 `npm --prefix clients run dev:preview` 监听 [127.0.0.1:5175](http://127.0.0.1:5175/) |

运行 `npm run check:web` 核对严格类型、扫描边界、锁文件中运行依赖的许可证与完整性字段、单元、构建隔离和双内核。单独执行端到端回归前先构建上表两份产物，再运行 `npm --prefix clients run test:e2e`。[Playwright 配置](../../clients/playwright.config.ts)分别在回环端口 4175、4176、4177 启动生产、构建预览和开发预览服务，不复用已运行的服务。开发预览允许本机热更新连接，两个预览入口均不得读写原生桥。端口冲突时先核实占用者。真实宿主与浏览器专项另用 [4186](transcript-store.md#tsref-008-至-tsref-010-真实宿主与浏览器)。

macOS 上复验 WebKit 的 Tab 顺序时，先确认系统键盘导航允许 Tab 到达按钮。托管 macOS 作业用[键盘导航脚本](../ci/macos-keyboard.sh)临时设置并核对该项，命令退出时恢复原状。本地 `npm run check:web` 不修改系统设置。VAPP-002 缩至 390 像素时，等会话栏退出停靠、标题为“返回会话列表”的按钮可见，再检查列宽、草稿和溢出。

性能命令为 `npm --prefix clients run bench:timeline`、`npm --prefix clients run bench:workbench` 和 `npm --prefix clients run bench:soak`。后两项使用正式构建与回环端口 15175，顺序执行。浏览器数据不能证明原生窗口和真实驱动已验收。

### 独立节点与 Windows 实窗

在干净的受测提交中先依次安装根与 clients 锁。用绝对路径指定独占的 Cargo 输出和合成根。以下在 Windows 独立 pwsh 进程中运行。`$area` 为本次测试已创建的专用私有目录。命令失败时先停止这次验证，保留日志和摘要。

```powershell
. ./testing/ci/windows-owner.ps1
$qa = 'testing/suites/desktop-workbench'
pwsh -NoProfile -NonInteractive -File "$qa/vue-fixture-process-tests.ps1"
if ($LASTEXITCODE) { throw 'fixture output check failed' }
npm.cmd run build:web
if ($LASTEXITCODE) { throw 'desktop assets failed' }
$raw = node "$qa/vue-desktop.mjs" --release --target-dir "$area\desktop"
if ($LASTEXITCODE) { throw 'desktop build failed' }
$raw | Set-Content -LiteralPath "$area\desktop.json" -Encoding utf8NoBOM
$pair = $raw | ConvertFrom-Json
$build = cargo build --locked -p auriga-node --test mock_codex_app_server --message-format=json-render-diagnostics --target-dir "$area\fixture"
if ($LASTEXITCODE) { throw 'controlled driver failed' }
$drivers = @($build | ForEach-Object { ConvertFrom-Json -InputObject $_ } | Where-Object {
  $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'mock_codex_app_server' -and $_.executable
})
if ($drivers.Count -ne 1) { throw 'ambiguous driver' }
$driver = $drivers[0].executable
$hashes = @{ Node=$pair.cli.sha256; Desktop=$pair.desktop.sha256; Driver=(Get-FileHash -LiteralPath $driver).Hash }
$argsForTrial = @('-DesktopDir', (Split-Path -Parent $pair.cli.path), '-RunParent', $area, '-MockPath', $driver)
pwsh -NoProfile -File "$qa/vue-upgrade.ps1" @argsForTrial -ExpectedHashes ($hashes | ConvertTo-Json -Compress) -Mode Loop
if ($LASTEXITCODE) { throw 'native loop failed' }
```

可用 `node --experimental-sqlite --test testing/suites/desktop-workbench/vue-desktop.test.mjs` 单独验证参数隔离、缺件与来源错配。[构建器](../suites/desktop-workbench/vue-desktop.mjs)的普通程序读取默认 `../dist/web`，不覆盖壳配置。先单独执行 `npm run build:web`，同版未变时可复用本次网页构建。核对输出的 `web`、`webBuild` 和 `depInfo`。Windows x64 还需确认 `imageBytesChecked` 为真并核对 `embedded`。观察组各用独立的新 `--target-dir`，核对 `testOnly`、`observedWeb` 和 `observedWebSha256`，不混用普通程序。固定网页、程序及受控驱动的 SHA-256，复核 Cargo 构建产物与 `auri-desktop.d` 的资源依赖。复验使用预先留存并独立核对的哈希。运行根内有独立节点身份、测试浏览器数据、数据库和模拟驱动，需保持私有。设备可能使用硬件密钥，不清理用户身份或已有目录。驱动实收断言只用合成正文。不要在同一窗口并行运行、把真实会话或个人凭据带入实验，或在用户环境进行系统选择器和安装服务试验。

[原生入口](../suites/desktop-workbench/vue-upgrade.ps1)每次建立独立的 `vi-…` 根，限定窗口和进程，核对实际驱动来源，退出后只读校验合成双库。Windows UI 自动化需要交互图形会话。优先使用当前 pwsh 7.4 以上版本和仓库所需的 Node 版本。

| 模式 | 核对范围及额外输入 |
| --- | --- |
| `Empty` | 在全新空数据根只读切换目录、会话、归档，核对本机在线、管理入口和独立状态响应。关窗后同一节点仍在线，显式停机后核对受控驱动没有启动、双库中会话与展示内容均为空。见 [VSMS-008](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#vsms-008-windows-隔离空宿主只读验证) |
| `SharedQueue`、`SharedApproval` | 每次开启两扇普通 Vue 窗口，共用本轮独立节点，使用两个隔离的 WebView 配置目录。先让两端均取得可用操作，再用线程屏障同时调用窗口控件，必须实测两次调用重叠。队列争最后一格，检查接纳、明确拒绝、保留草稿和三项取消。审批同时选相反结果，检查两端收敛、审计、原生实收与零覆写。调用重叠只代表客户端竞争，节点按协议串行处理。见 [IVW-016](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-016-普通双进程的会话共享队列和审批闭环) |
| `SharedQuestions`、`SharedChild` | 使用上述两个窗口与屏障。多题给出冲突答案，核对去重后的选项、两端回看、实际答复及下一次审批取消。子代理一端接收实时事件，另一端重开后先按需展开子代理。检查两端子详情各有一张只读待办，主画布各有唯一操作，核对相反裁决和后续跳过。断言两种操作均保存正确来源 |
| `ExternalPreview`、`ExternalRegister`、`ExternalSend` | 分别用新根先建立一条普通对照会话，显式打开目录菜单，翻页预览第二个受控原生线程。依次在独立运行中退出、仅登记、带正文发送接管。停机后比较双库与原生实收，预览不写入、登记不发送、提交不附加预览正文。在 `clients` 目录先 `npm run build`，再用 `node node_modules/@playwright/test/cli.js test --config playwright.host-vue.config.ts tests/host/vue-external.spec.mjs` 跨内核验证[首次跟随后实际发送](../../clients/tests/host/vue-external.spec.mjs)。见 [VEXT-001 至 003](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#vext-001-目录入口分页与驱动切换) |
| `Loop` | 真实桌面启动独立节点，新建与冷读、普通与大文件、任务区、发送、允许一次、停止跟随、重开、中断。核对受控 Codex 的原文、覆写与审批响应 |
| `Config` | 使用相同的受控 Codex。验证设置、主题、冷热新建、已取消选择、两个工作区、未声明模型及按需探测，核对两次启动、每条连接的请求序号与 8 个回合的原生参数。失败时只附请求号数字或无效标识，不能输出请求内容 |
| `Acp` | 将 `MockPath` 与 `Driver` 摘要换成下述 Windows 静态 `mock_acp_harness`。验证首次发现、缓存、新建、连续多轮、数值审批选项、队列、中断及重启续聊。同一会话重启前后驱动复用请求号 9001，先选数字 `42`，再选字符串 `allow_once`，两张卡和两条审计必须各自匹配。停机后逐帧核对受控驱动实收和合成双库，结束项的合帧正文按存储约定核对空串，取消还要核对单独的原生请求与响应 |
| `Compose`、`Queue` | 既有会话收到多字节长文后重读预览和详情，确认编辑并回退重发，核查原文、工作区文件与裁决来源。挂起审批时三条入队、第四条保留草稿、停止和长文回填。各在独立的根执行 |
| `Frames` | 受控驱动按五个文件屏障暂停，真实主子各约 2 MiB，核对追加导致旧读取失效、UTF-8 边界、尾段和发送次数。256 KiB 封装边界另按 IVW-011 验证 |
| `Maintenance` | 在隐藏进程中也按严格 UTF-8 读取诊断 JSON，避免默认代码页损坏多字节字段。合成会话完成后归档，检查账单、停用测试驱动的增删、瘦身、诊断、备份摘要与同版 CLI 回读。仅展示恢复命令，不执行恢复 |
| `Compact` | [IVW-023](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-023-真实文件工作树和运维往返) 的非空瘦身分项。可用 `node --experimental-sqlite --test testing/suites/desktop-workbench/vue-compact.test.mjs` 复核 D-18 共享对象保留与全局零引用物理回收离线判据。实窗使用普通 Vue 程序、与 `Acp` 相同的 Windows 静态驱动及三项已核实摘要，Node 须提供 `node:zlib` 的 `zstdCompressSync`（离线反例）和 `zstdDecompressSync`。测试根独立启用受控 ACP v2，在窗口显式发送 `acp029-ansi-dup-delegation`，归档后停机，按合成输入核对 65536 与 18 字节的三类分段（展示 `text` 2 行、原文 `raw_message` 2 行、校验 `witness-raw_message-*` 2 行）、共享的 2 个 `tz-seg-*` 压缩对象、末段指针、原文清单哈希、引用和逐段解压原文。再启动，核对账单、取消零派发、首次确认瘦身、处理数、自动刷新及重复确认幂等。展示侧按原文与冷态预览的字节差（64620 字节）核对逻辑释放量；因共享的 2 个 `tz-seg-*` 仍被 D-18 原文与校验分段有效引用，真实物理释放为 0 个文件（0 B），账单外置与总文件字节按实保留且不虚报清零。第三次启动同根回读账单和主子历史，并在窗口通过新修订按 D-18 详情接口分两段（65536 + 18）完整读回 65554 字节原文。每轮退出后只读核对双库、受保护原文与终态、展示分段清除、原文/校验分段与共享对象留存及下行零新增实收。另保留全局零引用物理回收正对照（独立独占 `tz-*` 折叠或彻底硬删归零清理）与 `Maintenance` 零项对照 |
| `Approval`、`RestartApproval` | 两次显式裁决后在同一进程或节点重启后继续，逐件核对审批编号、选项、原生响应、卡片和来源审计 |
| `Files` | 先执行 `node --experimental-sqlite --test testing/suites/desktop-workbench/vue-files.test.mjs`。用 `--observe-files` 生成独立观察副本，核对 `testOnly=files`。使用静态 Codex 和预先核实的三项摘要，在全新仓库的同一路径提交两种内容并保留第三种工作区内容。实窗依次核对历史补丁原件、当前与基线跨段中文、反向选择、内存复制、行号引用及定位。检查实际下行仅有显式一轮，离线复核双库、压缩历史段与原文件。仅在测试副本内派发带 Shift 的单击事件并观察内存剪贴板，不覆盖系统剪贴板或物理按键 |
| `Workspace`、`Lifecycle` | 合成 Git 工程、文件与行内审阅，或目录创建、活动关窗、重附着和停机。另行运行 `Lifecycle -WindowButtons`，仅对本次普通程序的同一窗口检查三键、原生状态和 102 CSS 像素区域，关窗分支改用工作台关闭按钮。可选回环网关限隔离机器 |
| `Refresh` | 只用另一个独占目标，给前述构建器附加 `--observe-refresh`，复核清单中 `testOnly`、原网页与观察版双摘要，换用该对程序与对应哈希。见下文 |
| `Concurrent` | 复用 `--observe-refresh` 专用版本和同一受控 Codex，另给 `CounterProgram`（Node）和 `CounterFixture`（[声明式 ACP 测试驱动](../suites/desktop-workbench/vue-concurrent-acp.mjs)）两个文件摘要。保持一条审批挂起，另一条连续送达，十次真实刷新后核对完整输出、订阅和原始进程 |
| `Latency` | 单独构建 `--observe-latency`，使用 [Windows 静态受控驱动](windows-node-desktop.md#3-普通窗口与受控长回合)中的 `mock_acp_harness` 替换 `MockPath` 及 `Driver` 哈希。独占机器测量，方法见下 |
| `Handover` | 使用另一个独占输出和 `--observe-handover`。测试版在 Tauri 公共 API 调用处加计数及退订屏障，配合 `-Mode Handover` 复跑实际节点、真实窗口和新旧交叠。不得和 `--observe-refresh` 合用 |
| `Fresh` | 仅给同一 Vue 桌面、独立节点和受控静态驱动的三个可信摘要。`fresh` 在全新合成根创建会话，实测写入和偏好，停机核对释放、备份及离线副本。`reopen` 只使用同版程序，检查身份、历史、权限、三项偏好和未重复执行。不接入旧程序或旧数据。附件组单独核对。安装事务另验 |
| `Paste` | 先运行 `node --experimental-sqlite --test testing/suites/desktop-workbench/vue-paste.test.mjs testing/suites/desktop-workbench/vue-fresh.test.mjs`。另用 `--observe-paste` 与受控 Codex。测试副本显示四个合成文件按钮，UI 自动化逐次触发标准粘贴事件。核对超限未暂存、移除后释放和文本附件单发。在另一张图片已暂存但未发送时关闭窗口，保留原节点和驱动，重新附着后直接上传不同图片。核对旧临时图被回收、正式引用保留、图文和纯图片实际下行字节与零额外覆写。不访问系统剪贴板。再有序退出窗口与节点，核实可重获锁，在停机时由测试侧只读核实原根会话的 `session_blob_refs` 与 `blobs`，按发送记录及合成样本确认正式引用和内容摘要。用同一对程序、原隔离配置和原根冷启后，以原授权打开实际恢复的原会话，向隔离观察窗提供经核实的三项本机附件标识，经桌面正式旁路逐件读取，再次停机后复核归属，逐份对照输入字节、身份、历史与权限，确认没有新下行、重新上传或发送。历史帧不提供附件标识，不猜测字段或将数据库交给页面。不得以热附着、副本或直接读磁盘替代。受控写队列交叠另见 [IVW-018](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-018-br-02-同主体连接清理的三种顺序)。此项不覆盖原生文件选择器 |
| `Receipts` | `--observe-receipts` 和受控 Codex，两个真实窗口分别指向独立 WebView 目录。第一窗口改名的成功回执暂扣，第二窗口再次改名后放行。复验一次回执不可用，检查可见提示、历史、命令标识、两库实收及重启后的状态 |
| `Blob` | 在独立目录用 `--observe-blob` 构建 Vue 观察窗。采用受控 Codex 作启动反例。空根要求不拉起驱动，无资源或内容安全策略异常。实收 11 次本机读取，核对边界、共享删除、关库后清理与日志。过渡期旧入口的失败仅查[原始记录](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md)，不重跑或改判 |
| `Attachments`、`Resume` | 系统文件选择器、真实恢复需要独立环境。`-RealCodex` 另限事先授权、专用无个人记录的配置及独立核对的真实驱动与模型。不能以受控模拟替代 |

单独验证附件旁路时，使用上面的 `$qa`、`$area` 和已核实的受控 Codex 驱动 `$driver`。保留普通组，另建 `Blob` 观察组。核对网页来源及程序摘要后执行，`--observe-blob` 不带参数。

```powershell
$blobRaw = node "$qa/vue-desktop.mjs" --release --target-dir "$area\blob" --observe-blob
if ($LASTEXITCODE) { throw 'blob observation build failed' }
$blobPair = $blobRaw | ConvertFrom-Json
if ($blobPair.testOnly -ne 'blob' -or $blobPair.webSha256 -ne $pair.webSha256) { throw 'wrong observation assets' }
$blobHashes = @{ Node=$blobPair.cli.sha256; Desktop=$blobPair.desktop.sha256; Driver=$hashes.Driver }
$blobDir = Split-Path -Parent $blobPair.cli.path
pwsh -NoProfile -File "$qa/vue-upgrade.ps1" -DesktopDir $blobDir -MockPath $driver -RunParent $area -Mode Blob -ExpectedHashes ($blobHashes | ConvertTo-Json -Compress)
if ($LASTEXITCODE) { throw 'blob observation failed' }
```

执行 `Concurrent` 时使用 Node 可执行文件的真实路径，不接受重解析点。Node 版本管理器若使用符号链接，先核对实际文件与入口的 SHA-256 一致，在本次 pwsh 内将实际目录置于 PATH 首位，子进程仍使用隔离目录。核实两个文件后把以下键加到 `$hashes` 并传入当前观察版的程序对。脚本只把受控夹具复制到全新测试根的 bin，主机真实配置保持原样。

```powershell
$nodeFile = (Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$hashes.CounterProgram = (Get-FileHash -LiteralPath $nodeFile).Hash
$hashes.CounterFixture = (Get-FileHash -LiteralPath "$qa/vue-concurrent-acp.mjs").Hash
pwsh -NoProfile -File "$qa/vue-upgrade.ps1" @argsForTrial -Mode Concurrent -ExpectedHashes ($hashes | ConvertTo-Json -Compress)
if ($LASTEXITCODE) { throw 'concurrent refresh failed' }
```

普通窗口用 `vue-window-timing.ps1`，核对[热附着实测方法](windows-node-desktop.md#3-普通窗口与受控长回合)。每次冷启到可交互及热组初次附着的累计值分开保存。启用范围只限热组的桌面子进程，正常关闭后核实新增行。启动观察、冒烟读数、重复或缺失的行不能补作本轮计时。

延迟观察版在[单独网页](../suites/desktop-workbench/vue-latency.mjs)旁听既有事件。受控 ACP 输出微秒标记，预热一次后取二十次，从驱动写入至窗口收到增量，保留发送、接收与独立墙钟检查值。按最近秩统计第 95 百分位。丢失、重复、负值、换代、中断或不匹配的回执均不能报通过。首屏另从用户点击重开起计时，核对完整有效的历史与侧表、末轮正文在阅读区实际可见，使用下一次动画帧取保守上界。离线检查驱动进程及建会话、加载与发送次数、历史水位和轮次。`node --experimental-sqlite --test testing/suites/desktop-workbench/vue-latency.test.mjs` 可复核边界和拒绝反例。观察版对测量本身有开销，单列此结果，不用它替代普通 Vue 程序的启动测量。

这里的受控样本固定为 21 轮，每轮各有一条输入、输出和正常结束记录。按 [IVW-021](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-021-双内核工作台负载与阅读位置) 对账。实时终态为未合帧的显式 `null`，持久化终态为空串。前者在 `latency-samples.json` 中以 `endTypes` 的 21 个零记录，`identity` 在采样结束后按有序条目计算，离线从本轮停机副本独立复算。缺少任一字段、条目有误或计时异常均不能报通过，不从旧证据推算实时形态。只将预热轮排除在分位数统计外，仍核对全部 63 条。

复验两会话和交接同时发生时，换用 `--observe-handover` 的配套路径及摘要，传 `-Mode Concurrent -Overlap`。旧页先退出与旧退订延迟两种顺序交错执行。在最后一页，两会话都就绪后按流与代际确定共同起点。先处理审批，再结束另一路持续输出，最后送达上一页的原始退订。核对两路全部交叠事件序号、节点余量、旧标识清理和完整持久化。此前新页尚未打开的旧消息不在共同区间，全页仍检查重复与关闭后迟到帧。

刷新观察版在单独的网页副本中加入[订阅计数脚本](../suites/desktop-workbench/vue-refresh.mjs)。它对同一授权连接依次发出受控的本机状态订阅，直至收到节点的明确上限拒绝，再逐个退订并核实回执。以本次默认上限 16 减空位得已有订阅数，同时记录页面退出次数、页级标识变化和重复的状态通知。该版本只用于辅助观察，不能当作普通 Vue 程序、性能样本或打包输入。普通 Vue 程序仍要逐项按 IVS-010 核查，记录观察版本的局限。

`--observe-paste` 使用 [测试桥构建器](../suites/desktop-workbench/vue-handover-build.mjs)为独立网页副本增加[附件观察脚本](../suites/desktop-workbench/vue-paste.mjs)。核对 `testOnly=paste`、普通网页与观察版两个摘要。先对照发送与停机后的三条正式引用，再将标识通过本轮主窗控件一次性交接。冷启动从真实历史核对节点、会话、代次及三次输入，逐份从正式旁路读回，核对响应头和原始字节。只记录摘要、计数和结果，不输出标识或正文，不向页面提供存储路径、权限或连接。该副本不作普通窗口、性能或安装包样本。

`Handover` 对同一 Vue 源和生产模式配置[增加测试包装](../suites/desktop-workbench/vue-handover-build.mjs)，不改源码、原生程序逻辑或默认配置。每次只存合成窗口的旧订阅标识及计数，在奇数页退出时暂挂三个实际退订。新页打开同一会话后应先有六个已占名额，释放旧标识收到三个关闭确认后回到三个。最后一次在释放前完成真实审批，核查旧帧到达时的结果。偶数页退出直接退订。五个监听的注册和退订调用指节点目录四个通道及一个关闭确认，不包含测量脚本自身、窗口尺寸通道或 WebView 内部对象。各页都验证设置快捷键和原生关闭确认，离线复核交付次数。

`node --test testing/suites/desktop-workbench/vue-handover.test.mjs` 可单独检查观察脚本的正反例。交接副本另在正式客户端的状态、增量回调入口计数，找不到唯一插入点则构建失败。逐页保留 `TRACE route`。原始前缀数含旧页，已发起的本页前缀须恰好一个且未复用。即时退订的旧帧只按上一页实际退订的完整标识认定，分别记观察数与到桥数。所有帧原样转发。以容量探测开始时观察到的本页更新为界，探测结束时按标识和序号逐一比对两侧。每次同步分发时本页活动更新恰好进入业务一次，旧页零次。未知标识、重复、已收到关闭回执后的更新、旧帧进入业务、回调遗漏或重复都失败。这里只记录汇总数，不能代替节点余量、窗口动作、交叠序号及离线核对。

[窗口测量](../suites/desktop-workbench/vue-window-timing.ps1)使用[单包指南](windows-node-desktop.md#3-普通窗口与受控长回合)中的两份静态夹具和同版对端工具，先对程序、依赖、架构和哈希逐一核对。每次以独占的测试用户环境和新证据目录调用 `pwsh -NoProfile -File`。使用普通程序目录或经核验的解包程序对，保留相同的 `-ReleaseDir`、`-AcpMock`、`-CodexMock`、`-PeerTest` 和 `-EvidenceRoot` 参数格式。分别运行不带额外选项的五轮组、`-Recovery`、`-Scenario active` 和 `-Scenario approval`。`-Diagnostic` 只供单轮排障。另运行 `node testing/suites/desktop-workbench/vue-startup.mjs --target-dir "$area\desktop" --release` 观察自动退出启动组。两条测量链分开记录。普通窗口如无法直接测到附着时刻，保留未验。

DESK-003 用同版 `m3_desktop_shell` 的发行版测试程序。两种受控静态驱动放在测试程序旁，独立核对架构、哈希与依赖。将进程级 `AURIGA_TEST_DESK_RELEASE_DIR` 指向已核验的默认 Vue 程序对目录，避免测试构建覆盖被测程序。每次在单独进程运行，退出后检查节点、目录锁和端点释放。保留五轮数据及中位数，同时按 IVS-009 记录普通窗口逐轮实测。

### Vue 同版重开与副本恢复

[IVS-016](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#ivs-016-vue-首次使用与同版重开) 在 `Fresh` 两段实窗与有序停机后，再演练离线恢复。仅使用这一轮已核实、退出成功的合成根。先保留测试根名、预期输入哈希、同版成对程序与受测提交。`Paste` 使用同一受测提交，在单独目录构建观察版。核对两组的普通网页、节点程序和静态驱动摘要相同，桌面程序摘要须不同。若两组输入不匹配，保留原结果，按相同输入另跑受影响组，不能混搭程序。不得传入正在使用的根、个人目录、真实账号、登录配置或原生会话。

从仓库根打开独立 PowerShell 7.4 以上会话。`$target` 是隔离的 Cargo 目标绝对路径，`$build` 为全新、仅本用户可写的工具目录。只使用仓库指定工具链和本轮受信任的产物。`$parent`、`$fresh`、`$paste` 分别来自本轮专用父目录、首次使用记录和附件记录。`scope` 为对应私有根的 `vi-` 名称，`inputs` 沿用启动前独立核实的 `-ExpectedHashes` 对象。

```powershell
$dir = (Resolve-Path 'testing/suites/desktop-workbench/vue-restore').Path
$messages = cargo build --locked -p auriga-node --features test-support --lib --target-dir $target --message-format=json
if ($LASTEXITCODE) { throw 'test build failed' }
$libs = @($messages | ForEach-Object { $_ | ConvertFrom-Json } |
  Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'auriga_node' -and 'test-support' -in $_.features } |
  ForEach-Object filenames | Where-Object { $_ -like '*.rlib' })
if ($libs.Count -ne 1) { throw 'expected one test library' }
$deps = Join-Path (Split-Path -Parent $libs[0]) 'deps'
$worker = Join-Path $build 'fixture.exe'
if (Test-Path -LiteralPath $worker) { throw 'new path required' }
rustc --edition=2024 -L "dependency=$deps" --extern "auriga_node=$($libs[0])" "$dir/fixture.rs" -o $worker
if ($LASTEXITCODE) { throw 'fixture build failed' }
$argsForRestore = @{
  RunParent = $parent
  FreshScope = $fresh.scope
  ExpectedHashes = ($fresh.inputs | ConvertTo-Json -Compress)
  Worker = $worker
  WorkerSha256 = (Get-FileHash -LiteralPath $worker).Hash
}
if ($paste) {
  $argsForRestore.PasteScope = $paste.scope
  $argsForRestore.PasteHashes = ($paste.inputs | ConvertTo-Json -Compress)
}
. ./testing/ci/windows-owner.ps1
& "$dir/run.ps1" @argsForRestore
if ($LASTEXITCODE) { throw 'restore fixture failed' }
```

- 仅用 [私有根入口](../suites/desktop-workbench/vue-restore/run.ps1) 执行。它独占源锁、核对权限及 `bin/Desktop` 下的制品，创建全新 `ivr-` 同级目录。[比对脚本](../suites/desktop-workbench/vue-restore/restore.mjs) 只在副本打开数据库，结束前复核所用源文件摘要，不复制密钥或凭据。
- `fresh` 核实 Vue 首次使用后生成的原封包，`paste` 从附件组停机副本离线导出。均用同版受测 CLI 校验。[测试库](../suites/desktop-workbench/vue-restore/fixture.rs) 用内存终端在新根恢复控制库。预期轮换身份、清空旧回执、不保留设备与扩展授权。原根本无设备或扩展授权时，只能证明仍为空。非空清除分别核 DAEM-011、DAEM-016、ROEXT-013 的实际样本与适用版本。展示库、写前日志和对象必须从匹配副本另行还原。比对双库、外键、代次、水位、原生绑定、逐轮原文和终态。仅用同版 Vue 在副本重读并检查。偏好文件摘要只证明复制，三项实际偏好以同版重开实窗为准。
- 要求退出 0、`ok` 和 `sourcesUnchanged` 为真。附件另核三份正式引用、逐字节读取及三段范围。缺少 `Paste` 时保留 `not-run`。只保留阶段、摘要与计数，不归档测试私有根、原始输出和正文。此项不覆盖安装服务事务或本人终端恢复，禁止自动向 `auri backup restore` 输入确认。

## 原型与行为对照

按[功能对照表](../../docs/plans/frontend-refactor/mapping.md#逐项核销)选场景。同一数据、视口、缩放和主题下对比原型与 Vue 的视觉结果，再按现行或明确取代后的规格核对实际交互。记录差异原因与证据，不用外观相似代替行为验证。

- 覆盖三主题、批准断点两侧与临界值、窄窗抽屉、拖拽恢复、Esc 返回、焦点恢复及中文输入法。尚未批准的原型差异单列。
- 复用有效的协议与纯模型用例。旧组件测试按用户动作与可观察结果重建。已废弃能力验证入口、快捷键和命令均不可达。
- 对模拟传输、真实宿主与真实驱动分别记录环境、结果和限制。不得将旧版测试数量当作新入口验收标准。

## 性能验收场景

候选结构为条目映射、有序键分段、活跃条目集合及待决索引。评估时连同快照读取和订阅成本一起测量，避免每帧复制整张映射或在查询时重新展开全部历史。旧快照不可被后续更新改写。订阅建立时保证初始读取与后续变化衔接，检测到版本缺口时重新读取对应范围。

| 负载 | 记录指标和检查点 |
|---|---|
| 20 个会话持续输出，单会话 1 万条历史 | 首屏耗时、输入延迟、滚动帧间隔、后台订阅隔离 |
| 流式大型 Markdown 与动态高度列表 | 重复解析范围、布局抖动、历史前插后的锚点偏移 |
| 5 万条文件索引、真实大型差异计算 | 展开、搜索、切换耗时及主线程阻塞 |
| 长时间运行并反复淘汰历史页 | 回收后内存趋势、监听与缓存数量、审批计数、续接和阅读位置 |

性能预算在真实协议、渲染和宿主链路上测量后确定，记录平台、数据规模和采样条件。

**时间线投影验证**

1. 用同一组合成事件回放现有投影与候选实现，覆盖追加、替换、重复、同锚点插入、历史重叠、缺口、换代和嵌套待决项。分步比对顺序、结构化内容、水位与待决计数，保留旧快照检查不可变性。校验开销与性能采样分开。
2. 分别测量 100、1,000、10,000 条历史下的单会话更新，再测 20 会话并发，每会话每秒 100 个独立正文增量。记录实际帧数与展示批次。普通既有条目正文更新的全历史扫描、整表复制、全树待决重算均须为零，正常尾部追加的全表排序为零。单列历史合并和重建成本。
3. 单独记录投影处理耗时、通知数、受影响行数和解析范围。接入视图后再测首屏、输入到下一帧、帧间隔、锚点偏移及回收后内存。失焦、漏事件、无关会话正文刷新或资源随相同开关操作持续累积均须排查并修复。

**预算与记录**　在同一平台、内核和构建模式下固定数据、视口、采样时长和重复轮数，分别报告冷启动和稳定期。延迟记录中位数与 P95，内存记录峰值与回收后趋势。保存可复跑脚本、基线版本、候选版本及汇总数据，不记录真实路径、正文、凭据或原始请求。按指标登记基线、允许上限、测量环境和实际结果，超限须定位后复测。未建立数值预算的项目标为待定，不用选型实验代签性能验收。

## 并发与状态一致性测试

- 通过同一工厂分别装配模拟传输和真实宿主适配器，验证领域接口与事件归属一致。检查每窗只启动一次、首批事件不丢失、切换视图不撤销后台订阅、重复关闭安全且不误停宿主任务。
- 模拟附件上传后发送断连，验证同一操作下各命令的请求标识可区分，结果未知时不自动重发、不误释放附件。用合成敏感值检查错误和日志脱敏。
- 在模型测试中控制请求返回顺序，覆盖同游标合并、重连换代后旧页返回、删除后迟到响应、共享探测单方退出和重复关闭。断言旧请求无法清除新请求的加载状态。
- 通过类型检查、导入反例和行为测试验证只读接口，覆盖直接赋值、修改嵌套数组和绕过公开入口。验证发送期间切会话和编辑新草稿、结果未知、附件归属、审批重复提交及缓存淘汰后的主子待决计数。
- 双内核验证嵌套菜单与弹窗单次 Esc 仅关闭一层并恢复焦点，覆盖输入法组合、权限撤销、同路径跨轮次快照、通知定位和返回。验证 Reka UI 控件默认关闭与全局调度不会重复执行。
- 分别注入节点断连、单条消息解析异常和文件读取失败，确认其他节点、消息及主对话输入仍然可用。

骨架测试用事件序列断言每步的目标键、栈深、焦点和布局。双内核补测输入法组合中按 Esc、加载中连续返回和权限变化后返回。

## Harness 回归验收

真实会话验收须分别记录以下证据。使用合成输入进行精确比对，不把真实正文、凭据或附件内容写入日志和快照。

| 验证层次 | 必测场景与判据 |
|---|---|
| 前端出站载荷 | 在 `backend/api` 构造载荷后、协议客户端发送前的注入端口捕获命令，逐字段断言新建未改、选回默认、默认未知但列表非空、反复切换、恢复及重连后首发均无隐式覆写。分别只改模型、权限或推理强度，确认其他维度及其他会话不受影响 |
| 原生扩展选项 | 分别捕获新建、配置更新、普通发送与外部接管发送的载荷，核对显式键值及作用域。未改项和下一轮不得自动携带。未声明、未知作用域与错配均须显式反馈，不得跨域转发或静默丢弃 |
| 输入与原生操作 | 比对含缩进和首尾空白的正文、纯图片、纯附件、纯引用及外部接管，核对实际文本与附件标识。文本替代表达须逐字比对发送前可见内容与出站正文，确保无隐藏追加。恢复不拼接历史，不支持审查时既不发审查命令也不发送替代提示词 |
| 缓存与异常隔离 | 冷启动无批量拉起，同作用域并发探测合并、有效缓存复用、单方取消不影响其他调用方。主题、显示名称和无关偏好变更不重启或使探测失效。验证单节点断连隔离、静默不强杀、鉴权失败或限流不盲目重发或切换驱动 |
| 真实驱动链路 | 核对启动参数、原生恢复及常规回合实际下行字段，检查浏览历史、切换视图和回收缓存期间的进程驻留与线程复用。前端断言不能替代此项，未运行须明确记录。以上检查不能证明模型服务实际缓存命中 |

## 整合与发布证据

按 [D-13](../../docs/plans/frontend-integration-prep/decisions-needed.md#d-13-前端整合与正式发布分开验收) 与 [D-20](../../docs/plans/frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs) 在唯一 Vue 入口核实[整合验收](../../docs/plans/frontend-integration-prep/integration-plan.md#前端整合验收)。每个跨目标用例分开列受测提交、平台、依赖、实际命中、关键断言、结果和证据。用原编号指向[发布验收](../../docs/plans/product-release-acceptance/overview.md)。只确认实测范围，原未过项继续保留。[D-15、D-17、D-18 三项后端问题](../../docs/plans/frontend-integration-prep/backend-blockers.md)仍阻断整合放行，清退可先实施。

- Windows 用受核对的程序启动独立节点与真实窗口，覆盖可控下行、授权、租约、设置、会话及恢复。以实际启动参数和消息核对缓存边界。单列无账号可做的真实驱动验证。真实推理、本人确认配对和可还原环境实装须在对应条件具备后补验。
- 核对 Linux、macOS 的适用交叉编译、静态检查和依赖边界，分别记录真实平台、隔离客体及交叉目标。只编译不计运行。真实平台保留原交互和指标。
- 对比同工具、同输入和隔离条件下的受测提交与冻结基线。性能记录逐轮样本和原阈值，扫描保留全历史、增量与当前文件结果。实际新增回归、无法归因的影响及可完成而未执行的整合用例阻断整合放行。历史指标未达标也不得标绿。

### Windows 工作目录与数据根

按 [D-15 和 D-16](../../docs/plans/frontend-integration-prep/decisions-needed.md#d-15-保留-windows-超长工作目录的切换阻断) 分三组记录。每组用独立合成目录，保留原始退出、回执、进程数和清理结果。禁止改用户目录、映射盘符或替换工作目录。

1. 原样执行 [NPKG-005](../../openspec/changes/package-windows-node-desktop/tests.md#npkg-005-双库独占恢复与故障隔离) 的时限、强制结束、脏会话与健康会话恢复条件。单独查库或独立程序就绪均不足以代替原例。
2. 短数据根配不同长度的工作目录。在 Vue 普通窗口绑定项目并显式输入，对照同字节数的多字节路径，区分建会话、发送、驱动实际接收及回复。核对失败后输入保留和无重发。旧版对照仅查[历史记录](../../docs/plans/frontend-integration-prep/backend-blockers.md#windows-长路径)，独立工作目录探针只说明启动条件，不能充当产品错误码。
3. 长数据根配短工作目录。运行中用与启动时完全相同的写法查询附着。普通和扩展写法分别观察同时争锁、停机、换写法重开、两个库和载荷位置、身份与历史一致。停机重获锁后才可制作离线副本。跨写法查询的结果单列，不能因查不到状态就认定另一写法可以另起节点。

## 旧前端清退与首次使用

1. 从受测版本干净安装依赖并构建。核对工作区清单、锁文件及实际依赖树，追踪 `solid-js`、`@kobalte/core`、`vite-plugin-solid`、`eslint-plugin-solid` 的残留来源。检查旧 JSX 配置、样式、入口参数、预览脚本和兼容分支。区分历史记录与仍生效的工程引用。
2. 检查生产模块图及完整产物，包括懒加载分块、静态资源和实际安装包。启动正式根入口并尝试旧预览参数，确认只能进入正式 Vue 应用或受控拒绝，不能装配旧 UI 或模拟宿主。
3. 逐场景检查新实现、替代测试、旧源码和测试去向。核对 Windows 宿主的启动、重连、关窗与偏好恢复，交叉核验另外两个平台，按原口径移交两平台真机验证。独立记录性能、安全、驱动和验收证据，未执行的平台不能记为通过。
4. 从全新隔离根实际创建 Vue 会话，核对首次操作、有序退出和同版重开。检查历史、身份、权限、附件、偏好及副本恢复。按 [D-19](../../docs/plans/frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue) 只交付 Vue，不以旧数据迁移或前端回退作为验收条件。
