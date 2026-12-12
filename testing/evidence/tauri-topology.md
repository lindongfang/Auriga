# S1 三平台 Tauri v2 桌面拓扑验证

## M3 拓扑裁决

**继续以单一独立 `auri daemon`、桌面自动拉起并经 `AttachedOwnerPipe` 附着为 M3 首选，暂缓移除 `InProcessHost` 备选。** 三平台验证了就绪后附着、桌面重启期间的任务连续性、可执行文件路径核验和严格内容安全策略（CSP）下的附件旁路读取。自动拉起与窗口冷启动仍有未达标样本，macOS 的 WebKit 辅助进程内存也未覆盖。S1 实验原型作为 M3 的验证参考，产品验收条件见路线图。 [M3 路线图](https://github.com/lindongfang/Auriga/blob/1bba6602b9892d7f8780f807bef446611061b2b6/docs/roadmap.md#L71-L76) · [S1 原型 PR #257](https://github.com/lindongfang/Auriga/pull/257)

## 测量口径

- 使用隔离的临时数据目录、release 构建和真实 `auri daemon`。任务连续性使用保持运行的模拟 ACP（Agent Client Protocol）子进程。窗口探针在两次桌面进程中执行，第二次附着后用 12,000 个 DOM 节点及附件样本进行关窗和重建采样。
- 桌面从 Rust 入口开始计时。附着时延截至收到 `Welcome`，首次可交互时延截至 WebView 上报页面就绪。S1 给自动拉起与握手设定 1,000 ms 探针窗口。架构目标分别为无头宿主启动到 Owner 通道可连接 ≤ 500 ms、宿主已就绪时附着 ≤ 300 ms、桌面冷启动到可交互 ≤ 1,500 ms。表中的冷握手包含 `Hello` / `Welcome`，无法据此单独拆出 Owner 通道就绪时延。 [运行与质量基线](../../docs/architecture/operations.md#3-性能与资源质量基线)
- CI 失败后以新临时目录单独预启动守护进程，再测窗口与已就绪附着。补测保留原始失败，并使用独立 JSON。Windows CI 使用 Windows Server，Linux CI 通过 Xvfb 驱动 WebKitGTK，macOS CI 使用 arm64 Runner。表中均为单次实测或分轮列出的样本。 [实验工作流](https://github.com/lindongfang/Auriga/blob/c34121625ca2fc057a75a8508111506c126cabfb/.github/workflows/s1-tauri-probe.yml)

## A · 自动拉起、附着与桌面重启

窗口探针时延单位均为 ms，数值四舍五入到小数点后两位。

| 环境与轮次 | 自动拉起到 `Welcome` | 首次窗口可交互 | 热附着到 `Welcome` |
|---|---:|---:|---:|
| Windows 11 本机 | 122.61 | 665.29 | 21.86 |
| Windows CI 第 1 轮 | 1,000 ms 内通道未连通 | — | — |
| Windows CI 第 2 轮 | 189.46 | 9,895.95 | 21.44 |
| Windows CI 第 3 轮 | 1,000 ms 内通道未连通 | — | — |
| Windows CI 第 3 轮，预启动 | — | 23,909.09 | 5.58 |
| Windows CI 第 4 轮 | 182.63 | 7,498.19 | 21.46 |
| Linux CI 第 1 轮 | 20 s 子进程超时，阶段未定位 | — | — |
| Linux CI 第 2 轮 | 1,000 ms 内通道未连通 | — | — |
| Linux CI 第 3 轮 | 1,000 ms 内通道未连通 | — | — |
| Linux CI 第 3 轮，预启动 | — | 27,087.71 | 19.46 |
| Linux CI 第 4 轮 | 417.52 | 27,842.80 | 19.34 |
| macOS CI 第 1 轮 | 286.50 | 5,222.69 | 22.95 |
| macOS CI 第 2 轮 | 219.50 | 3,853.78 | 22.43 |
| macOS CI 第 3 轮 | 354.53 | 4,348.98 | 25.81 |
| macOS CI 第 4 轮 | 241.04 | 5,114.82 | 21.42 |

第 3 轮独立原生探针的冷握手、热附着分别为 Windows **181.69 / 21.46 ms**、Linux **335.63 / 19.26 ms**、macOS **225.43 / 20.43 ms**。同轮 GUI 补测从预启动守护进程到 `daemon status` 成功，Windows 为 **1,094.00 ms**，Linux 为 **244.14 ms**。这些观测覆盖不同进程和启动路径，现有证据无法确定 GUI 作业自动拉起超时的根因。 [第 1 轮](https://github.com/lindongfang/Auriga/actions/runs/47101332975) · [第 2 轮](https://github.com/lindongfang/Auriga/actions/runs/47102930394) · [第 3 轮](https://github.com/lindongfang/Auriga/actions/runs/47104286899)

第 4 轮在原 1,000 ms 窗口内完成三平台自动拉起，三个 WebView 作业及原生探针均通过。登录环境采集在当轮 Linux 样本中耗时 **323.20 ms**，Windows 样本则主要耗在监听前的双库与节点身份初始化阶段。三个 CI 窗口冷启动样本均超过 **1,500 ms**。 [第 4 轮诊断运行](https://github.com/lindongfang/Auriga/actions/runs/47108539615)

第 5 轮 Linux 的原生与 GUI 自动拉起均再次超时。守护进程分别在宿主启动后 **5.35 ms** 和 **4.24 ms** 进入登录环境采集，到 1,000 ms 截止前均未完成该阶段，也未开始 Owner 监听。GUI 使用独立预启动复测通过，首次可交互 **26,967.72 ms**。这两份失败报告把阻塞定位到登录环境采集，下一级原因仍需定位。同期 Windows 与 macOS 的原生及窗口探针均通过，仓库常规 PR CI 全部通过。 [第 5 轮实验运行](https://github.com/lindongfang/Auriga/actions/runs/47110597501) · [同期常规 CI](https://github.com/lindongfang/Auriga/actions/runs/47110602679)

三平台原生探针和完成的窗口探针均确认桌面重启前后守护进程 PID、模拟 ACP 子进程 PID、会话代次相同。本机两次桌面进程 PID 为 `37508` 和 `17632`，守护进程 PID 同为 `23012`，断开期间仍有一个活跃会话，第二次附着成功取消原任务。当前证据覆盖模拟任务持续运行，真实 Codex / Pi 联合验收仍属于 M3。 [三平台原生报告](https://github.com/lindongfang/Auriga/actions/runs/47104286899#artifacts)

## B · 本机对端程序身份

| 平台 | 对端 PID 与规范化可执行文件路径 | 合法桌面 | 普通非桌面程序 | 受管子进程树 |
|---|---|---|---|---|
| Windows | `GetNamedPipeClientProcessId` + `QueryFullProcessImageNameW` | `LocalOwner` | `LocalAdmin` | `IsProcessInJob` 拒绝，未收到 `Welcome` |
| Linux | `SO_PEERCRED` + `/proc/<pid>/exe` | `LocalOwner` | `LocalAdmin` | 拒绝，未收到 `Welcome` |
| macOS | `LOCAL_PEERPID` + `proc_pidpath` | `LocalOwner` | `LocalAdmin` | 拒绝，连接在写入 `Hello` 前已关闭 |

macOS 样本的链接产物签名验证、ad-hoc 签名和 ad-hoc 验证均返回 `0`，要求 Apple 签名链锚点的检查返回 `3`。CI 可在没有商业证书的条件下完成路径核验。正式签名链，以及产品安装路径的所有权与写权限，仍需按发布形态验收。 [Windows 原生 JSON](https://github.com/lindongfang/Auriga/actions/runs/47104286899/artifacts/15718660603) · [Linux 原生 JSON](https://github.com/lindongfang/Auriga/actions/runs/47104286899/artifacts/15716947456) · [macOS 原生 JSON](https://github.com/lindongfang/Auriga/actions/runs/47104286899/artifacts/15718552145)

## C · 严格 CSP 下的 `auriga-blob`

| WebView | 实测 `Origin` | 页面请求 URL | Rust 处理器收到的 URI |
|---|---|---|---|
| Windows WebView2 | `http://tauri.localhost` | `http://auriga-blob.localhost/<id>` | `auriga-blob://localhost/<id>` |
| Linux WebKitGTK | `tauri://localhost` | `auriga-blob://localhost/<id>` | `auriga-blob://localhost/<id>` |
| macOS WKWebView | `tauri://localhost` | `auriga-blob://localhost/<id>` | `auriga-blob://localhost/<id>` |

- 三个引擎均通过最小窗口能力配置与 CSP 下的分片测试。合法主窗口请求读取 8 个 1 MiB 分片，均返回 `206`。首片 `Content-Range` 为 `bytes 0-1048575/8388608`。响应均包含 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`。
- SVG、HTML 均返回 `text/plain; charset=utf-8`，页面未观察到样本脚本执行，外部主窗口导航被拦截。真实 WebView 缺失 `Origin` 的请求返回 `403`。显式不匹配的 `Origin` 和非主窗口身份的 `403` 由 Rust 协议测试构造并验证。 [协议测试](https://github.com/lindongfang/Auriga/blob/c34121625ca2fc057a75a8508111506c126cabfb/spikes/s1-tauri-prototype/src/blob_protocol.rs#L118-L140)
- Windows 本机用 `FILE_SHARE_READ | FILE_SHARE_DELETE` 只读打开文件，在句柄存续时移除路径，随后从原句柄读完分片。共校验 `25165824` 字节。控制查询耗时 `26.941 ms`，与文件读取重叠 `4.8478 ms`，证明本次采样中两者可同时推进。Linux 与 macOS 末轮报告也记录到重叠，分别为 `4.76164 ms` 和 `10.057791 ms`。 [第 3 轮窗口报告](https://github.com/lindongfang/Auriga/actions/runs/47104286899#artifacts)

## D · `destroy()` 前后内存

统计桌面壳及可追踪后代的常驻内存（RSS，Windows 使用 Working Set）之和。`destroy()` 后等待 2,000 ms，采样后以同一桌面壳重建窗口。表中保留报告的字节值。

| 环境 | 关闭前，字节 | 关闭后，字节 | 重建后，字节 | 关闭差值，字节 | 采样 PID 数 |
|---|---:|---:|---:|---:|---|
| Windows 11 本机 | 530,358,272 | 39,825,408 | 529,768,448 | −490,532,864 | 7 → 1 → 7 |
| Windows CI 第 2 轮 | 396,828,672 | 27,889,664 | 409,985,024 | −368,939,008 | 7 → 1 → 7 |
| Windows CI 第 3 轮，预启动 | 400,211,968 | 27,869,184 | 414,773,248 | −372,342,784 | 7 → 1 → 7 |
| Windows CI 第 4 轮 | 432,705,536 | 27,959,296 | 434,016,256 | −404,746,240 | 8 → 1 → 8 |
| Linux CI 第 3 轮，预启动 | 623,165,440 | 253,267,968 | 620,228,608 | −369,897,472 | 3 → 2 → 3 |
| Linux CI 第 4 轮 | 619,274,240 | 252,305,408 | 616,800,256 | −366,968,832 | 3 → 2 → 3 |
| macOS CI 第 1 轮 | 99,581,952 | 99,794,944 | 100,761,600 | +212,992 | 1 → 1 → 1 |
| macOS CI 第 2 轮 | 99,221,504 | 99,483,648 | 100,450,304 | +262,144 | 1 → 1 → 1 |
| macOS CI 第 3 轮 | 99,041,280 | 99,385,344 | 100,270,080 | +344,064 | 1 → 1 → 1 |
| macOS CI 第 4 轮 | 99,467,264 | 99,827,712 | 100,630,528 | +360,448 | 1 → 1 → 1 |

Windows 本机关闭后下降约 468 MiB，Linux 补测下降约 353 MiB，重建后均回升。macOS 仅采到桌面壳 PID，系统托管的 WebKit 辅助进程在可追踪后代之外。因此 macOS 的每组三次 RSS 仅代表桌面壳，WKWebView 的总内存回收量仍未知。 [Windows 第 4 轮窗口 JSON](https://github.com/lindongfang/Auriga/actions/runs/47108539615/artifacts/15721896280) · [Linux 第 4 轮窗口 JSON](https://github.com/lindongfang/Auriga/actions/runs/47108539615/artifacts/15722020588) · [macOS 第 4 轮窗口 JSON](https://github.com/lindongfang/Auriga/actions/runs/47108539615/artifacts/15719274409)

## 验证状态与复验条件

- Windows 本机通过 `npm run check`、原型 release 构建、格式与 Clippy 检查、真实窗口探针以及预启动补测。本机原始窗口报告位于实验工作区 `target/s1-report/gui-windows.json`，本页固化用于裁决的指标。第 3 轮 CI 三平台均完成 release 构建，三项原生作业、依赖审计和 macOS GUI 通过。Windows 与 Linux GUI 作业保留自动拉起失败，两个预启动补测均通过。 [第 3 轮作业与报告](https://github.com/lindongfang/Auriga/actions/runs/47104286899)
- 实验 GUI 使用 `tauri 2.13.0` 与构建依赖 `tauri-build 2.8.0`（均为 Apache-2.0 或 MIT），未引入 Shell 或宽泛文件系统插件。实验专用 `cargo-deny` 配置对 `cssparser`、`cssparser-macros`、`dtoa-short`、`selectors` 的特定版本允许 MPL-2.0，并逐平台检查这些包只在构建依赖侧。该审计覆盖 Rust 依赖图，正式分发的系统 WebView 与打包依赖仍需按主线政策审查。 [实验审计配置](https://github.com/lindongfang/Auriga/blob/c34121625ca2fc057a75a8508111506c126cabfb/spikes/s1-tauri-prototype/gui/audit-config.py) · [依赖准入政策](../../docs/architecture/dependencies.md)
- 重新裁决 `InProcessHost` 前，在代表性三平台桌面环境分段采集守护进程拉起、Owner 通道就绪、`Welcome` 和 WebView 首次交互时延，复验自动拉起窗口及 1.5 s / 300 ms 基线，并补采 macOS 系统托管的 WebKit 辅助进程内存。M3 产品验收同时覆盖真实 Codex / Pi 运行连续性、正式安装路径身份核验及分发依赖合规。 [M3 验收判据](https://github.com/lindongfang/Auriga/blob/1bba6602b9892d7f8780f807bef446611061b2b6/docs/roadmap.md#L71-L76)
