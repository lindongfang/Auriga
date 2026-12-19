# 展示历史验收

每次在干净工作树记录 git rev-parse HEAD、git status --short、系统、存储类型、可用内存和缓存条件。所有命令从仓库根目录运行。测试进程独占临时目录，禁止使用日常数据根。

为避免不同工作树复用旧的 Cargo 本地产物，本次 Windows 复核在当前 PowerShell 进程中设置 `$env:CARGO_TARGET_DIR = Join-Path $PWD 'target/verify'`。

## TRNS-038

先在 SSD、至少 8 GB 内存、无其他高负载任务的机器上运行。可选样本为已脱敏的非空 UTF-8 纯文本长正文，路径必须是绝对路径。脚本只读取文件，不解析日志或原生会话格式，不发出网络请求，也不打印样本正文。样本内容由提供者在隔离环境确认。未设置路径只跑合成长文，不满足真实负载验收。

```powershell
$env:AURIGA_TRANSCRIPT_SAMPLE = '已脱敏样本绝对路径'
cargo test --release --locked -p auriga-node --features transcript-performance --test transcript_anti_bloat_host -- --ignored --exact trns_038_profile --test-threads=1 --nocapture
```

每轮按相同种子重放 8 MiB、16 MiB 和可选真实样本。每个样本使用新库，同一锚点每 64 KiB 强制刷新，保证跨批次；多字节字符只在有效编码边界切分。仅在测量特性开启时统计成功 write_all 的实际对象字节及区间解压量，检查封存段标识没有重复写入。按轮比较写量，16 MiB 不得超过 8 MiB 的 2.5 倍。记录五轮输出，SQLite 通过 dbstat 按表及索引统计，WAL 为关闭前读取的文件长度，对象按存储类型汇总，不在样本中的类型记为零。页累计解压不得超过 1 MiB，单次详情累计解压不得超过 128 KiB，校验每段回读与输入字节一致。

host_page_us 计时范围为重新打开有效库至宿主序列化首屏。需另用受测工作台对同一隔离负载记录点击打开至首屏绘制的时间，逐轮不超过 200 ms。记录宿主和渲染进程在分页、详情阶段的工作集峰值，与空闲基线对照，并确认实测驱动启动次数为零。不得将宿主计时、线缆字节或解压量充当界面计时和进程工作集。

## TSREF-005 至 TSREF-007

本机受控链路使用仓库夹具。运行前确认未设置指向真实账号或真实数据目录的测试覆盖项。桌面和浏览器检查按[快速开始](../../README.md#快速开始)准备前端产物、守护命令及双内核浏览器。

```powershell
cargo test --locked -p auriga-node --test mock_codex_app_server --test mock_acp_harness
cargo test --locked -p auriga-node --test transcript_anti_bloat_host --test m5_probe_and_cross_client_e2e --test session_recovery --test codex_app_server_interop --test harness_governance_d1_d11_e2e -- --test-threads=2
cargo test --locked -p auriga-desktop --test m4_desktop_multinode_and_remote_mode desk_012
npm run check:web
```

真实线缆需另按[实机指南](harness-verification.md)在明确获准的临时账号、原生数据根及消费额度内运行。默认不运行 ignored 实机探针。逐帧核对实际入口、默认建会话、常规回合、卸载后恢复及下一轮的原生参数，按驱动能力记录不支持的分支。只留差异项名称和调用次数。不得保留环境变量值、提示词正文、密钥或未脱敏管道内容。

双节点单独采用不同隔离数据根、身份和监听端口，主机运行受控驱动，访问端使用已配对受限客户端。各创建同名会话，验证本地与远程订阅、主子分页、断网退订后重连、回退换代、重启缺口和撤权拒读。按[归档用例 TSREF-007](../../openspec/changes/archive/2026-12-14-refactor-transcript-store/tests.md#tsref-007-双节点真实宿主恢复闭环) 核对 SQL 计数、对象目录、未登记外部预览和驱动调用计数。保留无敏感数据的实测结果。单宿主夹具、模拟传输或跨节点拒读负测均不能替代这一项。

本机可同时启动两个隔离的真实宿主。先构建协议客户端，再显式运行依赖 Node.js 的受控测试。它不调用个人账号或真实模型。测试通过展示库故障接口注入一次未知缺口，再关闭并重启远端宿主，核实持久化与签名重连后的可见性。强杀窗口另见恢复测试。

```powershell
npm --prefix clients run build
cargo test --locked -p auriga-node --all-features --test m5_probe_and_cross_client_e2e tsref_007 -- --ignored --nocapture
```

## TSREF-009 与 TSREF-010 节点回归

以下命令分别验证跨存储边界的用户输入详情长度、订阅关闭帧与合帧超限隔离。离线运行前先准备 Cargo 缓存。

```powershell
cargo test --locked -p auriga-node --test m5_probe_and_cross_client_e2e tsref_009
cargo test --locked --offline -p auriga-node --lib tsref_010
```

## Vue 工作台专项复验

下列内存宿主条件沿用[历史验收记录](../evidence/transcript-store.md)。Vue 工作台另有可运行的真实宿主专项，命令见下文。对合成传输、真实宿主、原生双进程和外部驱动分别记账。节点回归和常规 `npm run check:web` 均不能单独证明这些专项场景通过。

### TSREF-008

使用受控内存宿主和真实客户端帧传输。预先安装客户端依赖及匹配的 Playwright 浏览器。按[本地运行](vue-workbench.md#本地运行)构建生产与预览，独占本机 4175、4176 和 4177 端口。从仓库根执行 `npm --prefix clients run test:e2e -- vue-history-detail.spec.ts vue-messages.spec.ts`，核对两个内核的分段与消息行为。这组受控页面不覆盖完整的 2 MiB 主子历史和实际传输，以下原条件另按[真实宿主专项](#tsref-008-至-tsref-010-真实宿主与浏览器)核实。

两端使用独立生成的 2 MiB 夹具，先断开再重建连接，子会话先展开。浏览器测试直接读取打开中的检查器，逐段滚动遍历窗口，与宿主之外生成的预期字节比对。迟到交付计数、暂停时的非零位置、完整状态和回看请求均须命中断言。该用例不访问真实账号或调用模型。

### TSREF-009

复用上节内存宿主及前置环境。新用例检查所有连接的命令记录，覆盖重新编辑前的读取、确认前失效和整帧大小边界。双内核复测含完整短消息和 Vue 消息卡。VMSG-003 同时验证回退回执、断线、预置草稿及发送结果未知。DTL-02 同时检查回退成功后首次加载失败、订阅失败、未发稿隔离和第 0 轮空历史。

### TSREF-008 至 TSREF-010 真实宿主与浏览器

使用独立功能工作树，预先安装锁定依赖、Chromium 与 WebKit，准备 Cargo 离线缓存，空出本机回环地址 4186。两组专用 Playwright 配置独立于常规内存宿主套件。先在仓库根安装两份锁定依赖。在独占的 Windows 测试进程按仓库测试环境要求加载 `testing/ci/windows-owner.ps1`。从仓库根按下列顺序运行，保留每条命令的退出码。

```powershell
npm.cmd run build:web
if ($LASTEXITCODE) { throw 'build failed' }
Push-Location clients
try {
  foreach ($config in 'playwright.host.config.ts','playwright.host-vue.config.ts') {
    node node_modules/@playwright/test/cli.js test --config $config --workers=1 --reporter=list
    if ($LASTEXITCODE) { throw "failed $config" }
  }
} finally { Pop-Location }
```

[直连配置](../../clients/playwright.host.config.ts)只测实际控制通道的帧预算。[界面配置](../../clients/playwright.host-vue.config.ts)使用 `dist/web` 正式资源和 Chromium、WebKit。分别核对[主子详情](../../clients/tests/host/vue-history.spec.mjs)、[编辑与恢复](../../clients/tests/host/vue-edit.spec.mjs)、[阅读位置](../../clients/tests/host/vue-viewport.spec.mjs)。后者用文字范围的实际几何位置检查首屏、历史前插、跟随、切回和再发送，不靠点击或滚动目标元素使其可见。在线程内测试宿主之外，还需按[独立节点与 Windows 实窗](vue-workbench.md#独立节点与-windows-实窗)复验原生链路。

- 配置自动离线编译两个测试程序并核对绝对路径。每例在临时目录隔离用户环境、工作区、控制库和展示库，标准输入输出传帧。Playwright 仅绑定本机测试页面的桌面壳调用和事件。真实 HeadlessHost 本机 Owner 完成 Hello、命令和订阅，帧经过协议编解码器。驱动仅为仓库 mock_codex_app_server 子进程，不启动真实模型。完成时检查子进程退出并清理临时目录。
- TSREF-008 用两套独立正文，离线补最后 1 字节，重连后主子各 2 MiB。宿主的头尾预览最多 1024 字节，原前端夹具的 4 KiB 预览不用于宿主断言。真实存储按 UTF-8 边界分段，跨 64 KiB 位置的字符完整保留。旧成功由桥暂存真实响应，旧失败由桥延迟转发旧请求后由真实宿主拒绝。当前读取失败与 TSREF-009 畸形响应明确由测试端注入。原前端夹具继续验证任意切字节和同名节点等故障组合。
- Vue 工作台使用实际 UUID。TSREF-010 中上行 262138、262143、262144 字节分别对应降级前候选 262338、262343、262344 字节。上行 262145 字节不得回退。对照组还直接测量恰好位于下行上限前、上限处与超限一字节的实发及回放。
- TSREF-009 核验取全、二次确认、取消、短输入、超限、失败与驱动拒绝。TSREF-010 检查实时与旧游标回放、合帧、并行会话、暂停展示写入时的命令与摘要订阅、成功恢复、超时、缺口、断开和换代。换代分支用一条独立的测试控制回退推进代际，工作台编辑请求与控制动作分开计数。输出仅含阶段、字节数、游标、查询时刻和次数，正文按字节或 SHA-256 摘要核对。不得在验收中开启跟踪、快照或打印完整帧。

复验 HOST-TECH-01、HOST-QA-01、HOST-QA-02 时，保留上面的完整套件。单独检查可在专用 Playwright 命令后追加 `-g '真实帧大小边界|转义订阅'`。候选长度直接取自控制面最终封装、降级前的序列化，按订阅摘要和目标事件号关联。成功、断开和换代组在首次 Pending 后才通知驱动生成等待期标记。桥暂缓第二次低水位读返回，等旁观订阅收到标记，再放行并排空先后两笔展示写入。这一步只控制时序，不构造恢复页。检查补页中的实际内容、续订命令发出时的页面以及后续实时帧，防止回放掩盖漏读。HOST-R2-QA-01 要求断开和换代组在旧页投递前核对原恢复请求 ID 及页内唯一一份等待期标记。投递前后页面均不应含此标记，工作台也不能续订。超时和缺口不等待该测试屏障。
