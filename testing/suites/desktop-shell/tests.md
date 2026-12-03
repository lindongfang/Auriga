# desktop-shell 长期验收套件

- 对应长期规格：openspec/specs/desktop-shell/spec.md
- Stable IDs: DESK-001, DESK-002, DESK-003, DESK-004, DESK-005, DESK-006
- Source definitions: openspec/changes/archive/2026-12-04-m3-desktop-shell-and-foundation/tests.md

## 共用执行条件与真实边界

- **隔离临时数据目录、日志目录与独立通道端点**：所有平台原语、无头守护进程、桌面壳自动拉起/附着及 `auriga-blob` / 上行旁路用例均必须在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、隔离临时工作区及由此派生的短路径 `LocalOwnerEndpoint` 与 `LocalBlobIngressEndpoint`）中执行，严禁读写用户真实本地应用数据目录、生产配置、真实 `control.db` / `transcript.db` 或原生会话历史。
- **受管进程树与临时资源回收**：每条用例结束、超时或断言失败中止时，均须按序关闭测试客户端连接与桌面窗口实例、触发守护停机或整树强杀回收全部受管 Harness 主进程及子孙进程、等待 `auri` / `auri-desktop` 及 SQLite 专用写线程彻底退出释放 `host.lock`，并删除所有临时目录与短路径 Unix Domain Socket 残留。
- **跨平台验证与物理硬件真实边界**：自动化闭环在 Windows 物理机本地与 GitHub Actions 三平台（`windows-latest`、`ubuntu-latest` 配合 `xvfb-run`、`macos-latest`）分别验证 Rust 跨平台原语、桌面特性隔离编译、双内核 Playwright（`chromium` + `webkit`）及受控模拟桌面/守护探针；由于当前仅拥有 Windows 物理设备，**Linux / macOS 真实物理屏幕人工视觉观感与真实 Apple/Windows 商业代码签名链在缺乏物理硬件或签名凭据时于 `plan.md` 中如实记为 `not-run`**，严禁降级为 `LX` 或凭推断代签。
- **Release 串行基准与运行日志存储边界**：`DESK-003`（冷启动 `≤ 1.5 s`、热附着 `≤ 300 ms`）为独立 `#[ignore]` Release 串行基准测试，仅在 `cargo build --release -p auriga-host --features desktop-shell --locked` 后串行执行，不混入 Debug 并行测试集；原始日志、基准耗时采样序列及浏览器报错截图均保存至被 `.gitignore` 忽略的 `testing/runs/m3-desktop-shell-and-foundation/` 目录（本文档仅以行内反引号文本提及，禁止写入 Markdown 超链接或用例执行结果）。

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/desktop-shell/spec.md | Tauri v2 桌面壳分离构建与 `AttachedOwnerPipe` 自动附着 | 无头与桌面二进制特性隔离及自动拉起附着与重启连续性 | DESK-001、DESK-002、DESK-003 |
| openspec/specs/desktop-shell/spec.md | 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路 | `auriga-blob` 严格 `Origin` 校验、分片读取、非安全格式降级与上行旁路 | DESK-004、DESK-005 |
| openspec/specs/desktop-shell/spec.md | 桌面前端 SolidJS 工具链、五道样式防线与双内核自动化门禁 | 静态安全边界、五道样式防线与 Playwright 双内核回归通过 | DESK-006 |

## Cases

### DESK-001 无头 `auri` 零 GUI 传递依赖检查与 `desktop-shell` 分离构建

- 用例级别：L1/L3（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行默认特性与 `desktop-shell` 可选特性隔离检查：① 在不启用任何额外特性下运行 `cargo tree -p auriga-host --bin auri --edges normal` 与 `cargo build -p auriga-host --bin auri --locked`（在 Linux 上额外对生成的 `auri` 二进制运行 `ldd` 检查动态库链接）；② 运行 `cargo build -p auriga-host --features desktop-shell --bin auri-desktop --locked` 与 `cargo test -p auriga-host --features desktop-shell --lib --locked`；③ 在 `crates/host/tests/` 下验证不启用 `desktop-shell` 时无头测试集（含 `InProcessHost` 通道测试）全量编译与运行不受影响。
- 预期结果：① 默认特性下 `auri` 二进制依赖树与动态库链接中**零出现 `tauri`、`wry`、`tao`、`libwebkit2gtk` 或 `gtk` 等桌面图形运行时依赖**；② 启用 `--features desktop-shell` 成功编译交付 `auri-desktop` 二进制并全绿通过桌面壳单元测试；③ 无头默认构建与 `InProcessHost` 通道保持全绿零回退。

### DESK-002 `AttachedOwnerPipe` 自动拉起附着、桌面重启连续性、异常失联提示与活跃任务钩子

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区中，使用 `auriga_host::desktop` 公共附着客户端模块及正式编译的 `auri-desktop`（传入 `--data-dir`、`--log-dir` 与受控无害退出标志 `--smoke-exit-after-ready` 验证真实窗口进程启动与退出）配合仓库内确定性模拟 ACP 子进程桩开展测试：① **自动拉起与有界退避附着**：确认无存活守护时启动桌面实例，观测其经 `LocalOwnerEndpoint::for_data_dir` 探测未存活后自动通过 `spawn_detached_daemon` 后台拉起同目录 `auri daemon` 并在 `50ms..1000ms` 退避窗口内完成 `Hello(LocalWorkbench)` 握手获取 `LocalOwner`（核对 `desktop_bootstrap_state`）；② **桌面退出并重启不中断后台 `Run`**：经已附着的桌面通道创建工作区/会话并发送长运行 `SessionPrompt` 使模拟 ACP 子进程进入持续输出与未完结 `Run` 状态（记录守护 PID、受管 ACP PID 与会话 `generation`），随后直接退出关闭桌面进程/客户端（不发送 `HostShutdown`），验证后台进程存活后立即重新启动第二轮 `auri-desktop` 实例（及附着客户端）热附着同一数据目录并恢复订阅该会话；③ **活跃任务关窗/停机提醒钩子**：保持存在活跃 `Run` 或待决权限审批时调用 `desktop_query_close_guard`，随后使运行与审批全部完结后再调用一次；④ **后台宿主意外退出与锁占位不可达**：强杀后台 `auri daemon` 进程（并另测锁定 `host.lock` 但不监听通道的孤立占位场景），观测桌面端 IPC 事件与状态回报，核查桌面退出与启动过程中 `host.lock` 文件存在性，最后执行 `auri stop` 清理全部进程树与临时目录。
- 预期结果：① 无存活守护时桌面自动后台拉起 `auri daemon` 并顺利附着获得 `LocalOwner`；② 桌面退出重启全过程中，后台 `auri daemon` PID、受管模拟 ACP 子进程 PID 与活跃会话代际 `generation` 均保持同一且持续流式推进（零中断、零重新拉起 ACP），重启后新桌面端无缝热附着并续接观测同一会话；③ 存在活跃任务或待决审批时 `desktop_query_close_guard` 精确返回对应非零活跃计数供关窗/停机提示钩子拦截确认，全空闲后计数归零；④ 后台宿主意外退出或通道不可达时，桌面端明确向前端派发宿主失联/异常退出错误通知，**绝不私自删除或覆写 `host.lock`**。

### DESK-003 Release 模式下 `auri-desktop` 冷启动 ≤ `1.5 s` 与热附着 ≤ `300 ms` 性能基准

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DESK-003: M3 desktop shell release startup/attach baseline"]` Release 串行基准测试，先执行 `npm run build:web && cargo build --release -p auriga-host --features desktop-shell --locked`，再在隔离临时 `--data-dir` 与 `--log-dir` 中以 `--release --features desktop-shell -- --ignored desk_003_ --test-threads=1 --nocapture` 实测两组指标（测试函数体内须首先断言真实图形窗口显示环境与已编译 Release `auri-desktop` 就绪，**缺失前提时必须显式 `panic!` 失败，严禁静默 `return` 报 `ok` 假阳性**；无头 CI 或缺少图形显示硬件的环境验收执行前**不触发运行并如实记为 `not-run`**；原始采样保存至 `testing/runs/m3-desktop-shell-and-foundation/`）：① **冷启动基准**：在无守护进程运行前提下连续测 5 轮，启动 Release `auri-desktop --data-dir <dir> --log-dir <dir> --smoke-exit-after-ready`，测量至完成自动拉起守护、`LocalOwner` 附着并触发前端可交互首屏就绪回执的挂钟耗时；② **热附着基准**：预启动 Release `auri daemon` 至就绪态后连续测 5 轮，测量启动附着至完成 `Hello`/`Welcome(LocalOwner)` 与 `desktop_bootstrap_state` 握手的挂钟耗时。
- 预期结果：在具备完整桌面窗口环境的 Windows 物理机 Release 串行实测中：① 冷启动到可交互就绪目标耗时满足 `≤ 1.5 s`；② 宿主已就绪时热附着握手耗时满足 `≤ 300 ms`；缺失图形显示硬件的环境不运行并严格记录 `not-run`（若误触发则 `panic!` 拦截假阳性）。

### DESK-004 桌面窗口严格 CSP、最小 `capabilities` 与外部导航阻断校验

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：对 `crates/host` 中 Tauri 配置文件（`tauri.conf.json`）、`capabilities/main.json` 与窗口构建/导航守卫代码执行静态断言与集成测试（`cargo test -p auriga-host --features desktop-shell --locked`）：① 解析主窗口 CSP 字符串，断言包含 `default-src 'self'`、`script-src 'self'`、`style-src 'self'`、`object-src 'none'`、`frame-ancestors 'none'`、`base-uri 'self'`，且严格禁止出现 `unsafe-inline`、`unsafe-eval`、`*`、外部 HTTP(S) 脚本或外部 `connect-src`；② 解析 `capabilities/main.json` 与 `Cargo.toml`，核查 `windows` 仅限定 `["main"]`，`permissions` 仅含最小核心必需权限与显式注册的本应用命令（`desktop_bootstrap_state`、`desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard`、`desktop_pick_directory`），且依赖图未启用 `tauri-plugin-shell`、`tauri-plugin-fs` 或任何宽泛文件/进程执行插件；③ 对窗口 `.on_navigation` 与 `.on_new_window` 守卫函数传入本应用平台本地源 URL 以及 `https://example.com`、`http://127.0.0.1:9999`、`file:///etc/passwd`、`javascript:alert(1)` 等外部/危险 URL 验证拦截判定。
- 预期结果：① CSP 策略完全封闭，零放行内联脚本、`eval` 及任何外部连接源；② `capabilities` 严格遵循最小权限白名单，无任意 Shell 或全盘文件系统授权；③ 仅本应用平台本地源导航获准放行，所有外部 HTTP(S)/`file:`/`javascript:` 导航及新开窗口请求均被拦截返回阻止。

### DESK-005 `auriga-blob` 严格 `Origin` 校验、`206 Range`、安全降级、路径防穿越与本机上行旁路

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host` 测试集（`cargo test -p auriga-host --features desktop-shell --locked`）的隔离临时 `blobs_dir`（按 `auriga_transcript::blob_file_path` 生成合法 `16..=64` 位 `[a-z0-9-]` 无扩展名两级分片 `blobs_dir/<prefix>/<blob_id>`）与双通道环境下执行校验：① **三平台 `Origin` 与窗口标签校验**：验证 Windows `http://tauri.localhost`、Linux `tauri://localhost` 与 macOS `tauri://localhost` 各自平台主窗口（`webview_label == "main"`）合法 `blob_id` 请求放行，同时测试**缺失 `Origin`**、**多值 `Origin`**、**伪造外部 `Origin`（`https://evil.example`）**、**跨平台错配 `Origin`（如 Windows 下传 `tauri://localhost`）**、**非 `"main"` 子窗口标签**、**非 `GET` 方法（`POST`）**及**非法路径/含点号或穿越（`../secret`、`evil.svg`、`a/b`、`a\b`）**；② **`206 Range`、共享删读与三大安全响应头**：向合法分片写入 `3 MiB` 二进制载荷及 PNG 魔数样本，测试带 `Range: bytes=0-65535` 分片读取（含打开后删除磁盘路径仍读完剩余分片验证）、无 `Range` 请求 `3 MiB`（超过 `2 MiB` 单响应硬上限）载荷、以及非法越界 `Range: bytes=9999999-`，核查全部响应状态码与响应头；③ **基于内容魔数的非安全主动格式降级**：在合法无扩展名 `blob_id` 分片中分别写入 `<svg><script>alert(1)</script></svg>`、`<html><script>...</script></html>`、`<?xml ...?>` 主动文本载荷、任意非 UTF-8 未知二进制载荷，以及标准魔数头 PNG/JPEG/WebP/GIF 样本，核对响应 `Content-Type`；④ **经 `TrustGate` 鉴权的本机临时附件上行旁路与 `BlobLeaseRelease` 释放**：通过受托桌面通道连接 `LocalBlobIngressEndpoint`（同时测试在 JSON 元数据中伪造 `ownerClientId: "remote:spoofed"` 的情形），上行超过控制帧 `256 KiB` 上限的 `512 KiB` 临时附件，同时测试**超 `16 MiB` 分配前拒绝**、**超 `4096 B` 元数据头拒绝**、**慢速半开连接读超时**、**非受托程序及受管进程树连接被拒绝**，以及**守护五步停机后旁路监听退出与套接字清理**；确认上行租约经 `TrustGate` + `ControlPlaneApp` 落盘且归属固定为权威 `"local:owner"` 后，通过 `SessionPrompt` / `BlobLeaseRelease` 校验归属一致与释放彻底，最后清理全部进程与临时目录。
- 预期结果：① 合法平台主窗口 `Origin` 与合法无扩展名 `blobId` `GET` 请求正常定位两级分片放行；缺失/多值/伪造/错配 `Origin` 及非 `"main"` 窗口一律返回 `403`（零返回 `Access-Control-Allow-Origin` 且零泄漏内容），非 `GET` 返回 `405`，含 `.`/`..`/`/`/`\` 的非法路径在触及文件系统前立即拒绝；② 合法分片请求返回 `206` 与精确 `Content-Range`、无 `Range` 超 `2 MiB` 返回 `413`、非法 `Range` 返回 `416` 及 `Content-Range: bytes */<len>`，所有成功下行响应均固定附加 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`、`Access-Control-Allow-Origin: <MAIN_ORIGIN>` 与 `Vary: Origin`；③ 合法分片内含 `<svg>`/`<html>`/`<?xml>` 主动文本强制降级为 `text/plain; charset=utf-8`，未知二进制降级为 `application/octet-stream`，仅合法魔数位图返回对应 `image/*`；④ `512 KiB` 临时附件绕过 `256 KiB` 控制帧上限经 `TrustGate`（授 `LocalOwner`）与 `ControlPlaneApp::stage_ephemeral_blob` 落盘，伪造 `ownerClientId` 被服务端忽略、租约归属恒为 `"local:owner"`，超限/越权/受管/慢连接均被拦截，停机后旁路监听与短路径 UDS 归零清理，`BlobLeaseRelease` 执行后磁盘与库内临时租约彻底清除。

### DESK-006 前端两包边界、SolidJS 静态规则、五道样式防线与 Playwright Blink + WebKit 双内核回归

- 用例级别：L1/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在仓库根目录与 `clients/` 执行全量前端静态门禁、单元测试及双内核 Playwright 端到端测试（`npm run check:web`）：① **两包与分层静态检查**：核查 `@auriga/contract-client` `tsconfig.json` 保持 `"lib": ["ES2023"]` 且全源码零 DOM 与零 `@tauri-apps/*` 引用；确认 `clients/package.json` 已切换至兼容 TS 编译器 API 的 `5.x` 稳定版本且 `vite build`（输出 `dist/web/`）与 `tsc --build`（`dist/main.js`）互不覆盖；运行 ESLint（`eslint-plugin-solid` 错误级开启 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml`）与 `clients/tests/security-boundaries.test.mjs`、`workspace-boundaries.test.mjs` 扫描全部源码，验证 `@auriga/desktop-workbench` 严格遵守 `styles → components/timeline → workbench` 单向导入及零原生 `<select>` / 零 `innerHTML` 等危险注入接口（含负向自检用例）；② **Playwright 双内核端到端渲染与交互回归**：同时在 `chromium`（Blink）与 `webkit`（WebKit）两个项目下加载由 Vite 构建至 `dist/web/` 并通过 `HostPlatformPort` 测试桩运行的 SolidJS 桌面冒烟壳页面，依次验证：a) 动态切换 `<html data-platform="tauri-windows">`、`tauri-macos`、`tauri-linux`，读取并断言 `--safe-top`、`--safe-right`、`--safe-bottom`、`--safe-left` 语义变量及顶栏避让计算几何值变化；b) 操作 `@kobalte/core` 弹出控件完成展开、选项切换与关闭（确认无原生 `<select>` DOM 节点）；c) 向 `.scroll-region` 注入超宽不可换行长字符串与长列表项，在窄视口下测量页面根节点与外层容器的 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`；d) 在触发响应式状态高频更新期间向输入框连续键入字符验证 `document.activeElement` 聚焦稳定；e) 全程监听 `pageerror` 与 `console.error`；③ **三平台 CI 流水线检查**：核查 `.github/workflows/ci.yml` 已在 `windows-latest`、`ubuntu-latest`（配置 Node + `npm run build:web` + WebKitGTK 依赖 + `xvfb-run` 桌面探针）与 `macos-latest`（配置 Node + `npm run build:web`）全覆盖 `--all-features` 编译测试以及 Playwright `chromium` + `webkit` 检查（物理屏视觉与商业签名在无设备环境下如实记 `not-run`）。
- 预期结果：① `@auriga/contract-client` 零 DOM 与零 `@tauri-apps/*` 耦合，`vite build` 与 `tsc --build` 产物互不踩踏，`desktop-workbench` 反向分层导入与任意 `innerHTML` / `solid/no-innerhtml` / 响应式破坏写法均被静态门禁拦截报错，全仓正常源码通过零违规；② Playwright `chromium` 与 `webkit` 双内核全部用例全绿通过：三平台 `data-platform` 安全区变量准确生效、Kobalte 弹出控件可访问交互正常、`.scroll-region` 受限容器无任何水平或垂直外溢、高频更新下输入框焦点零丢失、全程零控制台报错与零未捕获脚本异常；③ `.github/workflows/ci.yml` 三平台干净环境 `--all-features` 与双内核门禁完整就位。
