# desktop-shell 长期验收套件

- 对应长期规格：openspec/specs/desktop-shell/spec.md
- Stable IDs: DESK-001, DESK-002, DESK-003, DESK-004, DESK-005, DESK-006, DESK-007, DESK-008, DESK-009, DESK-010, DESK-011, DESK-012, DESK-013, DESK-014, DESK-015, DESK-016, DESK-017, DESK-018, DESK-019, DESK-020, DESK-021, DESK-022, DCN-005, DCN-006, DCN-007, DCN-008, DCN-009
- Source definitions: openspec/changes/archive/2026-12-04-m3-client-kernel-and-workbench/tests.md, openspec/changes/archive/2026-12-04-m3-desktop-shell-and-foundation/tests.md, openspec/changes/archive/2026-12-04-m3-workbench-ops-and-verification/tests.md, openspec/changes/archive/2026-12-05-m4-desktop-multinode-and-remote-mode/tests.md, openspec/changes/archive/2026-12-09-desktop-direct-local-startup-387/tests.md, openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/tests.md, openspec/changes/archive/2026-12-13-separate-node-and-desktop/tests.md, openspec/changes/archive/2026-12-14-decouple-client-node/tests.md

## 共用执行条件与真实边界

- **隔离临时数据目录、日志目录与独立通道端点**：所有平台原语、无头守护进程、桌面壳自动拉起/附着及 `auriga-blob` / 上行旁路用例均必须在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、隔离临时工作区及由此派生的短路径 `LocalOwnerEndpoint` 与 `LocalBlobIngressEndpoint`）中执行，严禁读写用户真实本地应用数据目录、生产配置、真实 `control.db` / `transcript.db` 或原生会话历史。
- **受管进程树与临时资源回收**：每条用例结束、超时或断言失败中止时，均须按序关闭测试客户端连接与桌面窗口实例、触发守护停机或整树强杀回收全部受管 Harness 主进程及子孙进程、等待 `auri` / `auri-desktop` 及 SQLite 专用写线程彻底退出释放 `host.lock`，并删除所有临时目录与短路径 Unix Domain Socket 残留。
- **跨平台验证与物理硬件真实边界**：自动化闭环在 Windows 物理机本地与 GitHub Actions 三平台（`windows-latest`、`ubuntu-latest` 配合 `xvfb-run`、`macos-latest`）分别验证 Rust 跨平台原语、桌面特性隔离编译、双内核 Playwright（`chromium` + `webkit`）及受控模拟桌面/守护探针；由于当前仅拥有 Windows 物理设备，**Linux / macOS 真实物理屏幕人工视觉观感与真实 Apple/Windows 商业代码签名链在缺乏物理硬件或签名凭据时于 `plan.md` 中如实记为 `not-run`**，严禁降级为 `LX` 或凭推断代签。
- **Release 串行基准与运行日志存储边界**：`DESK-003`（冷启动 `≤ 1.5 s`、热附着 `≤ 300 ms`）为独立 `#[ignore]` Release 串行基准测试，仅在 `cargo build --release -p auriga-node -p auriga-desktop --all-features --locked` 后串行执行，不混入 Debug 并行测试集；原始日志、基准耗时采样序列及浏览器报错截图均保存至被 `.gitignore` 忽略的 `testing/runs/m3-desktop-shell-and-foundation/` 与 `testing/runs/m3-workbench-ops-and-verification/` 目录（本文档仅以行内反引号文本提及，禁止写入 Markdown 超链接或用例执行结果）。
- **L6 真实 Codex/Pi 桌面管道探针边界**：`DESK-009`（真实 Codex 原生 `AURIGA_CODEX_APP_SERVER_CMD` 与真实 Pi `AURIGA_PI_ACP_CMD`）与确定性模拟测试完全隔离，独立标注 `#[ignore]` 并在测试体首行校验对应环境变量及凭据存在（缺失即显式 `panic!` 拒绝假阳性）；本机或 CI 未配置对应外部适配器/凭据时不触发运行并如实记 `not-run`，不转 `LX`、不以模拟替身冒充通过。
- **多节点 Direct TLS 1.3 与半开断连模拟边界**：`DESK-010`~`DESK-013` 使用正式编译的 `auri-desktop`、`HeadlessHost` 与真实 Direct TLS 1.3 + `transport::remote` 环回无头远程节点运行端到端校验（半开丢包探测通过本机受控 TCP 中继丢包桩与显式时钟跳变/IPC 探活接口组合复现确定性超时），运行日志与脱敏采样统一存放在被 `.gitignore` 忽略的 `testing/runs/m4-desktop-multinode-and-remote-mode/` 下，禁止向日志或磁盘持久化私钥、`auriga-pair:v1:`、`pairingToken`、`pollToken` 与 ES256 JWS 原文。

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/desktop-shell/spec.md | Tauri v2 桌面壳分离构建与 `AttachedOwnerPipe` 自动附着 | 无头与桌面二进制特性隔离及自动拉起附着与重启连续性 | DESK-001、DESK-002、DESK-003、DESK-014、DESK-015、DESK-016、DESK-017、DESK-018、DESK-019、DESK-020、DESK-022、DCN-001、DCN-003、DCN-008、DCN-009 |
| openspec/specs/desktop-shell/spec.md | Tauri v2 桌面壳分离构建与 `AttachedOwnerPipe` 自动附着 | 全新空目录直启本机宿主、旧配置静默兼容与拒绝已移除模式参数 | DESK-010、DESK-021 |
| openspec/specs/desktop-shell/spec.md | 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路 | `auriga-blob` 严格 `Origin` 校验、分片读取、非安全格式降级与上行旁路 | DESK-004、DESK-005、DESK-014、DCN-005、DCN-006 |
| openspec/specs/desktop-shell/spec.md | 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路 | 桌面壳双向控制帧事件推送与预握手复用 | DESK-007、DESK-014 |
| openspec/specs/desktop-shell/spec.md | 桌面前端 SolidJS 工具链、五道样式防线与双内核自动化门禁 | 静态安全边界、五道样式防线与 Playwright 双内核回归通过 | DESK-006 |
| openspec/specs/desktop-shell/spec.md | 主窗口活跃任务关窗拦截确认、异常断连受控重连与桌面管道联合验收 | 活跃任务关窗拦截保留后台运行与断连受控重连不删锁 | DESK-008 |
| openspec/specs/desktop-shell/spec.md | 主窗口活跃任务关窗拦截确认、异常断连受控重连与桌面管道联合验收 | 经桌面附着管道的外部会话运维全链路与真实 Codex/Pi 联合验收 | DESK-008、DESK-009 |
| openspec/specs/desktop-shell/spec.md | 桌面端独立设备身份、2A 配对客户端与多节点 SPKI 固定接入及自连拦截 | 桌面同时接入多远程节点并存、2A 在线配对、撤销实时踢出与自连拦截 | DESK-011 |
| openspec/specs/desktop-shell/spec.md | 桌面多节点 `auriga-blob` 安全代理下行与上行附件按节点分流 | 跨本机与远程节点的 `auriga-blob` Range 代理、主动载荷降级与上行分流 | DESK-012、DCN-006、DCN-007、DCN-009 |
| openspec/specs/desktop-shell/spec.md | 桌面多节点休眠时钟跳变与网络路由变动快速探活重连 | 半开死连接探活触发秒级重连而健康连接零中断复用 | DESK-013 |

## Cases

### DESK-001 无头 `auri` 零 GUI 传递依赖检查与 `desktop-shell` 分离构建

- 用例级别：L1/L3（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行默认特性与 `desktop-shell` 可选特性隔离检查：① 在不启用任何额外特性下运行 `cargo tree -p auriga-node --bin auri --edges normal` 与 `cargo build -p auriga-node --bin auri --locked`（在 Linux 上额外对生成的 `auri` 二进制运行 `ldd` 检查动态库链接）；② 运行 `cargo build -p auriga-desktop --bin auri-desktop --locked` 与 `cargo test -p auriga-node -p auriga-desktop --all-features --lib --locked`；③ 在 `crates/node/tests/` 下验证不启用 `desktop-shell` 时无头测试集（含 `InProcessHost` 通道测试）全量编译与运行不受影响。
- 预期结果：① 默认特性下 `auri` 二进制依赖树与动态库链接中**零出现 `tauri`、`wry`、`tao`、`libwebkit2gtk` 或 `gtk` 等桌面图形运行时依赖**；② 单独构建 `-p auriga-desktop` 成功编译交付 `auri-desktop` 二进制并全绿通过桌面壳单元测试；③ 无头默认构建与 `InProcessHost` 通道保持全绿零回退。

### DESK-002 `AttachedOwnerPipe` 自动拉起附着、桌面重启连续性、异常失联提示与活跃任务钩子

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区中，使用 `auriga_node::desktop` 公共附着客户端模块及正式编译的 `auri-desktop`（传入 `--data-dir`、`--log-dir` 与受控无害退出标志 `--smoke-exit-after-ready` 验证真实窗口进程启动与退出）配合仓库内确定性模拟 ACP 子进程桩开展测试：① **自动拉起与有界退避附着**：确认无存活守护时启动桌面实例，观测其经 `LocalOwnerEndpoint::for_data_dir` 探测未存活后自动通过 `spawn_detached_daemon` 后台拉起同目录 `auri daemon` 并在 `50ms..1000ms` 退避窗口内完成 `Hello(LocalWorkbench)` 握手获取 `LocalOwner`（核对 `desktop_bootstrap_state`）；② **桌面退出并重启不中断后台 `Run`**：经已附着的桌面通道创建工作区/会话并发送长运行 `SessionPrompt` 使模拟 ACP 子进程进入持续输出与未完结 `Run` 状态（记录守护 PID、受管 ACP PID 与会话 `generation`），随后直接退出关闭桌面进程/客户端（不发送 `HostShutdown`），验证后台进程存活后立即重新启动第二轮 `auri-desktop` 实例（及附着客户端）热附着同一数据目录并恢复订阅该会话；③ **活跃任务关窗/停机提醒钩子**：保持存在活跃 `Run` 或待决权限审批时调用 `desktop_query_close_guard`，随后使运行与审批全部完结后再调用一次；④ **后台宿主意外退出与锁占位不可达**：强杀后台 `auri daemon` 进程（并另测锁定 `host.lock` 但不监听通道的孤立占位场景），观测桌面端 IPC 事件与状态回报，核查桌面退出与启动过程中 `host.lock` 文件存在性，最后执行 `auri stop` 清理全部进程树与临时目录。
- 预期结果：① 无存活守护时桌面自动后台拉起 `auri daemon` 并顺利附着获得 `LocalOwner`；② 桌面退出重启全过程中，后台 `auri daemon` PID、受管模拟 ACP 子进程 PID 与活跃会话代际 `generation` 均保持同一且持续流式推进（零中断、零重新拉起 ACP），重启后新桌面端无缝热附着并续接观测同一会话；③ 存在活跃任务或待决审批时 `desktop_query_close_guard` 精确返回对应非零活跃计数供关窗/停机提示钩子拦截确认，全空闲后计数归零；④ 后台宿主意外退出或通道不可达时，桌面端明确向前端派发宿主失联/异常退出错误通知，**绝不私自删除或覆写 `host.lock`**。

### DESK-003 Release 模式下 `auri-desktop` 冷启动 ≤ `1.5 s` 与热附着 ≤ `300 ms` 性能基准

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DESK-003: M3 desktop shell release startup/attach baseline"]` Release 串行基准测试，先执行 `npm run build:web && cargo build --release -p auriga-node -p auriga-desktop --all-features --locked`，再在隔离临时 `--data-dir` 与 `--log-dir` 中以 `cargo test --release -p auriga-desktop -- --ignored desk_003_ --test-threads=1 --nocapture` 实测两组指标（测试函数体内须首先断言真实图形窗口显示环境与已编译 Release `auri-desktop` 就绪，**缺失前提时必须显式 `panic!` 失败，严禁静默 `return` 报 `ok` 假阳性**；无头 CI 或缺少图形显示硬件的环境验收执行前**不触发运行并如实记为 `not-run`**；原始采样保存至 `testing/runs/m3-desktop-shell-and-foundation/`）：① **冷启动基准**：在无守护进程运行前提下连续测 5 轮，启动 Release `auri-desktop --data-dir <dir> --log-dir <dir> --smoke-exit-after-ready`，测量至完成自动拉起守护、`LocalOwner` 附着并触发前端可交互首屏就绪回执的挂钟耗时；② **热附着基准**：预启动 Release `auri daemon` 至就绪态后连续测 5 轮，测量启动附着至完成 `Hello`/`Welcome(LocalOwner)` 与 `desktop_bootstrap_state` 握手的挂钟耗时。
- 预期结果：在具备完整桌面窗口环境的 Windows 物理机 Release 串行实测中：① 冷启动到可交互就绪目标耗时满足 `≤ 1.5 s`；② 宿主已就绪时热附着握手耗时满足 `≤ 300 ms`；缺失图形显示硬件的环境不运行并严格记录 `not-run`（若误触发则 `panic!` 拦截假阳性）。

### DESK-004 桌面窗口严格 CSP、最小 `capabilities`、已移除模式权限防回流与外部导航阻断校验

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 桌面壳集成测试（`cargo test -p auriga-desktop --test m3_desktop_shell desk_004 --locked` 与 `cargo test -p auriga-node -p auriga-desktop --all-features --lib desktop::security --locked`）中执行四处同步最小权限与防回流校验：① **封闭 CSP 与前端产物路径校验**：加载 `clients/apps/desktop/src-tauri/tauri.conf.json`，调用 `validate_csp_policy` 核验 `default-src 'self'`、`script-src 'self'`、`style-src 'self'`、`object-src 'none'`、`frame-ancestors 'none'`、`base-uri 'self'` 及禁 `unsafe-inline` / `unsafe-eval` / `*` / 外部 HTTP(S) 源，并核对 `build.frontendDist` 指向 `../../clients/apps/desktop/dist/web`；② **现行最小命令白名单四处同步校验**：核对 `clients/apps/desktop/src-tauri/build.rs` 中 `AppManifest::new().commands(&[...])`、`clients/apps/desktop/src-tauri/capabilities/main.json`、`clients/apps/desktop/src-tauri/src/desktop/security.rs`（`validate_capabilities_json`）与 `clients/apps/desktop/src-tauri/permissions/autogenerated/` 仅登记且同步覆盖全部有效桌面命令（`desktop_bootstrap_state`、`desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard`、`desktop_pick_directory`、`desktop_confirm_close_window`、`desktop_reconnect_host`、`desktop_remote_send_frame`、`desktop_remote_nodes_list`、`desktop_preview_pairing_code`、`desktop_submit_pairing`、`desktop_poll_pairing`、`desktop_connect_remote_node`、`desktop_disconnect_remote_node`、`desktop_remove_remote_node`、`desktop_probe_remote_connections`、`desktop_inspect_tls_cert`）与 `core:event:allow-listen` / `core:event:allow-unlisten`，且 `crates/node/Cargo.toml` 不含 `tauri-plugin-shell` / `tauri-plugin-fs` / `tauri-plugin-dialog`；③ **已移除启动模式命令清理与防回流负向校验**：断言 `build.rs`、`capabilities/main.json` 与 `permissions/autogenerated/` 零残留 `desktop_select_startup_mode`、`desktop_enable_local_host`、`allow-desktop-select-startup-mode` 与 `allow-desktop-enable-local-host`；构造注入 `"allow-desktop-select-startup-mode"` 或 `"allow-desktop-enable-local-host"` 的非法 `capabilities` JSON 样本传入 `validate_capabilities_json`，同时测试缺现行白名单命令、出现 `shell:` / `fs:` / `dialog:` 宽泛权限或非 `["main"]` 窗口的篡改样本；④ **外部导航与新窗拦截校验**：对 `is_allowed_navigation_url` 传入平台本地源及 `https://example.com/`、`http://127.0.0.1:8080/`、`file:///etc/passwd`、`javascript:alert(1)`、`data:text/html,<script>alert(1)</script>` 样本验证判定结果。
- 预期结果：① `tauri.conf.json` CSP 完全封闭且 `frontendDist` 精确匹配；② `build.rs`、`capabilities/main.json`、`security.rs` 与 `permissions/autogenerated/` 四处白名单精确对齐当前 17 个有效桌面命令且无宽泛插件授权；③ 废弃命令 `desktop_select_startup_mode` 与 `desktop_enable_local_host` 及其对应 `.toml` / `allow-*` 权限已彻底清除，`validate_capabilities_json` 对任何尝试回流该两项旧权限的 JSON 均显式返回错误拒绝（与缺现行权限、宽泛插件或非 `"main"` 窗口负向样本一并拦截）；④ 仅允许平台本地主窗口源导航，所有外部或危险协议导航均被阻断。

### DESK-005 `auriga-blob` 严格 `Origin` 校验、`206 Range`、安全降级、路径防穿越与本机上行旁路

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 测试集（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）的隔离临时 `blobs_dir`（按 `auriga_transcript_store::blob_file_path` 生成合法 `16..=64` 位 `[a-z0-9-]` 无扩展名两级分片 `blobs_dir/<prefix>/<blob_id>`）与双通道环境下执行校验：① **三平台 `Origin` 与窗口标签校验**：验证 Windows `http://tauri.localhost`、Linux `tauri://localhost` 与 macOS `tauri://localhost` 各自平台主窗口（`webview_label == "main"`）合法 `blob_id` 请求放行，同时测试**缺失 `Origin`**、**多值 `Origin`**、**伪造外部 `Origin`（`https://evil.example`）**、**跨平台错配 `Origin`（如 Windows 下传 `tauri://localhost`）**、**非 `"main"` 子窗口标签**、**非 `GET` 方法（`POST`）**及**非法路径/含点号或穿越（`../secret`、`evil.svg`、`a/b`、`a\b`）**；② **`206 Range`、共享删读与三大安全响应头**：向合法分片写入 `3 MiB` 二进制载荷及 PNG 魔数样本，测试带 `Range: bytes=0-65535` 分片读取（含打开后删除磁盘路径仍读完剩余分片验证）、无 `Range` 请求 `3 MiB`（超过 `2 MiB` 单响应硬上限）载荷、以及非法越界 `Range: bytes=9999999-`，核查全部响应状态码与响应头；③ **基于内容魔数的非安全主动格式降级**：在合法无扩展名 `blob_id` 分片中分别写入 `<svg><script>alert(1)</script></svg>`、`<html><script>...</script></html>`、`<?xml ...?>` 主动文本载荷、任意非 UTF-8 未知二进制载荷，以及标准魔数头 PNG/JPEG/WebP/GIF 样本，核对响应 `Content-Type`；④ **经 `TrustGate` 鉴权的本机临时附件上行旁路与 `BlobLeaseRelease` 释放**：通过受托桌面通道连接 `LocalBlobIngressEndpoint`（同时测试在 JSON 元数据中伪造 `ownerClientId: "remote:spoofed"` 的情形），上行超过控制帧 `256 KiB` 上限的 `512 KiB` 临时附件，同时测试**超 `16 MiB` 分配前拒绝**、**超 `4096 B` 元数据头拒绝**、**慢速半开连接读超时**、**非受托程序及受管进程树连接被拒绝**，以及**守护五步停机后旁路监听退出与套接字清理**；确认上行租约经 `TrustGate` + `ControlPlaneApp` 落盘且归属固定为权威 `"local:owner"` 后，通过 `SessionPrompt` / `BlobLeaseRelease` 校验归属一致与释放彻底，最后清理全部进程与临时目录。
- 预期结果：① 合法平台主窗口 `Origin` 与合法无扩展名 `blobId` `GET` 请求正常定位两级分片放行；缺失/多值/伪造/错配 `Origin` 及非 `"main"` 窗口一律返回 `403`（零返回 `Access-Control-Allow-Origin` 且零泄漏内容），非 `GET` 返回 `405`，含 `.`/`..`/`/`/`\` 的非法路径在触及文件系统前立即拒绝；② 合法分片请求返回 `206` 与精确 `Content-Range`、无 `Range` 超 `2 MiB` 返回 `413`、非法 `Range` 返回 `416` 及 `Content-Range: bytes */<len>`，所有成功下行响应均固定附加 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`、`Access-Control-Allow-Origin: <MAIN_ORIGIN>` 与 `Vary: Origin`；③ 合法分片内含 `<svg>`/`<html>`/`<?xml>` 主动文本强制降级为 `text/plain; charset=utf-8`，未知二进制降级为 `application/octet-stream`，仅合法魔数位图返回对应 `image/*`；④ `512 KiB` 临时附件绕过 `256 KiB` 控制帧上限经 `TrustGate`（授 `LocalOwner`）与 `ControlPlaneApp::stage_ephemeral_blob` 落盘，伪造 `ownerClientId` 被服务端忽略、租约归属恒为 `"local:owner"`，超限/越权/受管/慢连接均被拦截，停机后旁路监听与短路径 UDS 归零清理，`BlobLeaseRelease` 执行后磁盘与库内临时租约彻底清除。

### DESK-006 前端两包边界、SolidJS 静态规则、五道样式防线与 Playwright Blink + WebKit 双内核回归

- 用例级别：L1/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：在仓库根目录与 `clients/` 执行全量前端静态门禁、单元测试及双内核 Playwright 端到端测试（`npm run check:web`）：① **两包与分层静态检查**：核查 `@auriga/contract-client` `tsconfig.json` 保持 `"lib": ["ES2023"]` 且全源码零 DOM 与零 `@tauri-apps/*` 引用；确认 `clients/package.json` 已切换至兼容 TS 编译器 API 的 `5.x` 稳定版本且 `vite build`（输出 `dist/web/`）与 `tsc --build`（`dist/main.js`）互不覆盖；运行 ESLint（`eslint-plugin-solid` 错误级开启 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml`）与 `clients/tests/security-boundaries.test.mjs`、`workspace-boundaries.test.mjs` 扫描全部源码，验证 `@auriga/desktop-workbench` 严格遵守 `styles → components/timeline → workbench` 单向导入及零原生 `<select>` / 零 `innerHTML` 等危险注入接口（含负向自检用例）；② **Playwright 双内核端到端渲染与交互回归**：同时在 `chromium`（Blink）与 `webkit`（WebKit）两个项目下加载由 Vite 构建至 `dist/web/` 并通过 `HostPlatformPort` 测试桩运行的 SolidJS 桌面冒烟壳页面，依次验证：a) 动态切换 `<html data-platform="tauri-windows">`、`tauri-macos`、`tauri-linux`，读取并断言 `--safe-top`、`--safe-right`、`--safe-bottom`、`--safe-left` 语义变量及顶栏避让计算几何值变化；b) 操作 `@kobalte/core` 弹出控件完成展开、选项切换与关闭（确认无原生 `<select>` DOM 节点）；c) 向 `.scroll-region` 注入超宽不可换行长字符串与长列表项，在窄视口下测量页面根节点与外层容器的 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight`；d) 在触发响应式状态高频更新期间向输入框连续键入字符验证 `document.activeElement` 聚焦稳定；e) 全程监听 `pageerror` 与 `console.error`；③ **三平台 CI 流水线检查**：核查 `.github/workflows/ci.yml` 已在 `windows-latest`、`ubuntu-latest`（配置 Node + `npm run build:web` + WebKitGTK 依赖 + `xvfb-run` 桌面探针）与 `macos-latest`（配置 Node + `npm run build:web`）全覆盖 `--all-features` 编译测试以及 Playwright `chromium` + `webkit` 检查（物理屏视觉与商业签名在无设备环境下如实记 `not-run`）。
- 预期结果：① `@auriga/contract-client` 零 DOM 与零 `@tauri-apps/*` 耦合，`vite build` 与 `tsc --build` 产物互不踩踏，`desktop-workbench` 反向分层导入与任意 `innerHTML` / `solid/no-innerhtml` / 响应式破坏写法均被静态门禁拦截报错，全仓正常源码通过零违规；② Playwright `chromium` 与 `webkit` 双内核全部用例全绿通过：三平台 `data-platform` 安全区变量准确生效、Kobalte 弹出控件可访问交互正常、`.scroll-region` 受限容器无任何水平或垂直外溢、高频更新下输入框焦点零丢失、全程零控制台报错与零未捕获脚本异常；③ `.github/workflows/ci.yml` 三平台干净环境 `--all-features` 与双内核门禁完整就位。

### DESK-007 桌面壳下行异步 `ServerFrame` 定向主窗口推送、原始字节上行与预握手授权复用

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中运行 `crates/node` 桌面附着集成测试（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）及前端 `TauriFrameTransport` 单元测试（`npm --prefix clients run test:unit`）：① **Rust 侧下行异步 `ServerFrame` 回调锁内原子排空与直通**：通过 `AttachedOwnerClient::connect_or_spawn` 附着受控守护进程（启动时保持回调为空），先制造早期到达并滞留于 `inbound_frames` 的异步帧（如 `WatchUpdate`），随后调用 `set_server_frame_callback` 验证在同一把锁内一次性原子排空历史帧再切换为直通转发；紧接发送 `Subscribe` 与前端路径的异步 `Command`（不经过 Rust 内部 `pending_commands` 同步 waiter），依次触发并核对 `CommandResult`、`WatchUpdate`、`StreamDelta`、`StreamLagged`、`SubscriptionClosed` 及守护停机 `Goodbye`；同时核对经 `send_command` 同步 waiter 消费的指令不重复下发给异步回调；② **`DesktopEventEmitter` 定向主窗口发射与非主窗口隔离**：向公共函数 `forward_server_frame_to_main` 注入同时注册了 `"main"` 主窗口与 `"secondary"` 非主窗口记录器的 `DesktopEventEmitter` 测试替身发射多类 `ServerFrame`，核查两窗口收到的事件与载荷，并静态核查 `auri_desktop.rs` 对 `emit_to` 与原始字节请求 `tauri::ipc::Request` 的绑定（含非法/超 `16 MiB` 原始字节上行与缺 `x-auriga-*` 头拒绝测试）；③ **`DesktopBootstrapState` 透传完整 `WelcomeFrame`、断连拒握手与前端严格初始化时序**：校验 `DesktopBootstrapState` 准确透传 `protocolVersion`、`productVersion`、`acceptedFeatures`、`nodeId`、`grantedScope`、`platform` 与 `connected`；驱动 `TauriFrameTransport` 在 `connected: true` 下严格按“先 `onServerFrame`/`onHostDisconnected` → 再 `bootstrap()` → 后 `Subscribe`/`Command`”复用预握手而不重复发送 `ClientFrame::Hello`（同时负向测试若向已握手连接再发 `Hello` 会触发 `DisconnectReason::Unauthorized` 断开），另测 `connected: false` 时 `TauriFrameTransport.handshake()` 立即拒绝进入 `ready`。
- 预期结果：① `AttachedOwnerClient` 回调注册前后无早期帧丢失或乱序，全部未由内部同步 waiter 消费的 `CommandResult`、`WatchUpdate`、`StreamDelta`、`StreamReset`、`StreamLagged`、`SubscriptionRejected`、`SubscriptionClosed` 与 `Goodbye` 实时送达异步回调；② `forward_server_frame_to_main` 仅向 `"main"` 发射 `"auriga://server-frame"`，非主窗口零接收广播；`desktop_stage_ephemeral_blob` 原始字节 IPC 正确校验 `x-auriga-*` 头与 `16 MiB` 硬限且 `capabilities/main.json` 未扩权；③ `DesktopBootstrapState` 完整透传权威 `WelcomeFrame` 字段，前端 `TauriFrameTransport` 复用预握手零重发 `ClientFrame::Hello`（且 `connected: false` 时拒绝假就绪），通道长连接稳定不断开。

### DESK-008 `AttachedOwnerPipe` 确定性全链路联合验收、关窗拦截保留后台与受控重连不删锁

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在独立隔离临时 `--data-dir`、`--log-dir` 与临时工作区中，使用 `auriga_node::HeadlessHost`（`trusted_desktop_executables` 白名单启用当前测试可执行文件）、`AttachedOwnerClient`、`DesktopCloseController`、`DesktopClientSlot` 及仓库内 `mock_acp_harness`（注入 `AURIGA_MOCK_LOAD_UPDATE_COUNT` 等环境变量启用原生列表与非空重放）执行确定性桌面附着管道全链路联合验收（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）：① **外部原生会话零落库浏览与预览**：通过 `AttachedOwnerClient` 调用 `external_sessions_list` 与 `external_session_preview` 核对外部会话分页与只读预览条目，确认无登记期间经 `host` 或停机释放 `control.db` 独占锁（`PRAGMA locking_mode = EXCLUSIVE`）后直查 `control.db`（`sessions` 表）与 `transcript.db` 断言零新增会话记录与历史条目；② **自动登记流式续聊与重启一致重读**：注册 `ServerFrameCallback` 后经同一管道调用 `external_session_prompt` 自动登记并订阅 `CursorStream`，验证通过异步推帧回调实时收到 `StreamDelta` 至回合终态，关闭并重新附着后经 `session_history_page` 重读快照核对内容一致；③ **`host_doctor` 脱敏诊断与 `host_backup_create` 验包**：经 `AttachedOwnerClient` 执行 `host_doctor` 校验脱敏字段并扫描日志目录零密钥/Token 泄漏；执行 `host_backup_create` 生成备份封包，并调用 `auriga_node::backup::verify_backup` 校验结构、清单版本与 SHA-256 摘要完整性；④ **`DesktopCloseController` 活跃关窗拦截、断连放行与确认保留后台存活**：创建长运行 `[SLOW_CANCEL]` 会话使后台持有活跃 `Run`（并测试待决审批场景），调用 `DesktopCloseController::evaluate_close_request` 断言返回 `CloseRequestDecision::PreventAndWarn(summary)`（`summary.should_warn == true`）；随后调用 `arm_allow_close_once()` 再次执行 `evaluate_close_request` 断言返回 `AllowClose` 且一次性标记消费后自动复位；关闭桌面附着客户端后核对后台 `HeadlessHost` 活跃 `Run` 与受管 ACP PID 继续存活推进（绝不发送 `HostShutdown`）；另验证连接处于 `is_disconnected() == true` 或通道查询超时/失败时 `evaluate_close_request` 自动返回 `AllowClose`；⑤ **`DesktopClientSlot::reconnect()` 恢复与 `host.lock` 孤立占位拒绝删锁**：通过 `DesktopClientSlot` 挂载持久化 `ServerFrameCallback` 与 `on_disconnect`，先停机并重启同目录 `HeadlessHost` 后调用 `DesktopClientSlot::reconnect()`，验证先关闭旧客户端、成功获取新 `LocalOwner` 会话并在不丢失早期帧下挂载下行回调返回最新 `DesktopBootstrapState`；最后在独立子目录由外部句柄持有 `host.lock` 孤立占位且不监听 `LocalOwnerEndpoint` 时调用 `reconnect()`，核查返回值与 `host.lock` 磁盘文件存在性，结束前停机并清理全部进程树与临时目录。
- 预期结果：① 外部只读浏览/预览全阶段 `control.db` 与 `transcript.db` 保持零额外落库；② `external_session_prompt` 自动登记并实时经 `ServerFrameCallback` 收齐流式增量，冷重读快照与实时状态一致；③ `host_doctor` 输出完全脱敏且日志目录零敏感信息，生成的备份封包通过 `verify_backup` 校验；④ 活跃 `Run` 或待决审批期间首次关窗判定返回 `PreventAndWarn`；用户确认放行返回 `AllowClose` 且后台任务与受管 ACP 持续存活不被停机；断连或查询超时/失败时退化返回 `AllowClose` 不锁死窗口；⑤ 后台重启后 `DesktopClientSlot::reconnect()` 正常恢复连接与下行推帧回调；遇 `host.lock` 孤立占位不可达时明确报错且 `host.lock` 完好保留。

### DESK-009 L6 真实 Codex 原生 `app-server` 与真实 Pi ACP 经 `AttachedOwnerPipe` 的桌面管道联合验收探针

- 用例级别：L6（Windows/macOS/Linux）
- 操作步骤：在 `clients/apps/desktop/src-tauri/tests/m3_desktop_shell.rs` 中交付与确定性测试完全隔离的两个独立 `#[ignore]` 联合验收用例（同时跑通 `desk_008` 确定性活跃关窗拦截与断连重连回归；执行 L6 探针命令 `cargo test -p auriga-node -p auriga-desktop --all-features --locked --test m3_desktop_shell -- --ignored desk_009_ --test-threads=1 --nocapture`）：① **前置环境显式拒绝假阳性**：Codex 用例体首行即校验 **`AURIGA_CODEX_APP_SERVER_CMD`** 环境变量（不再使用已废止的 `AURIGA_CODEX_ACP_CMD`）与真实认证状态就绪，Pi 用例体首行即校验 `AURIGA_PI_ACP_CMD` 环境变量存在且可执行——任一前提缺失时立即 `panic!` 失败（严禁静默 `return`）；② **经真实 `AttachedOwnerPipe` 全链路执行与参数纯洁性检查**：在独立隔离临时 `--data-dir`、`--log-dir` 与临时工作区启动真实 `HeadlessHost`（开启 `trusted_desktop_executables`），通过 `AttachedOwnerClient::connect_or_spawn` 获取 `LocalOwner` 授权并绑定 `ServerFrameCallback`；经管道调用 `session_create`（默认不覆写传 `None`/`null`）、`Subscribe(CursorStream)` 与 `session_prompt` 发送无工具副作用只读提示词（如 `"Reply with OK only."`），同时在 Codex 侧核查真实 `codex app-server --stdio` 进程命令行绝不含私有 `-c thread_unload_delay_secs=5`；③ **实时推帧至唯一回合结束与停机清零**：等待异步推帧回调接收 `StreamDelta` 直至唯一回合完成态，随后执行宿主停机并核查本次启动的真实 Codex / Pi OS 进程树彻底清零、临时目录清理，以及扫描日志目录确认零凭据/敏感字段（如 `sk-`、`Bearer `）泄漏。
- 预期结果：① 具备有效适配器与凭据时，真实 Codex 原生 `app-server`（严格仅 `app-server --stdio`、零私加参数、零隐式覆写）与真实 Pi 标准 ACP 均能经 `HeadlessHost` + `AttachedOwnerClient(LocalOwner)` 完成会话建连、实时接收流式增量直至回合结束，停机后无残留 OS 进程且日志完全脱敏；② 缺少对应适配器或凭据时在未配置环境下不触发运行并如实记 `not-run`（若误触发则因首行 `panic!` 拦截而绝不产生假绿通过）；③ `desk_008` 确定性活跃关窗拦截与受控重连不删锁回归保持全绿。

### DESK-010 空目录冷启动直启本机宿主、旧版 `desktop_client.json` 静默兼容与拒绝 `--mode` 参数

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在独立隔离临时 `--data-dir`、`--log-dir` 中使用正式编译的 `auri-desktop` 二进制及 `crates/node` 集成/单元测试（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）依次验证五组正负向边界：① **全新空目录冷启动直启本机宿主与 `--smoke-exit-after-ready` 回归**：在完全空的 `data_dir`（无 `desktop_client.json`、无 `control.db`、无 `keys/`）直接执行 `auri-desktop --data-dir <empty> --log-dir <log> --smoke-exit-after-ready`，核查进程退出码、标准输出 JSON 指标（含 `attachHandshakeMs` 与 `firstReadyMs`，且不含已移除的 `mode` 字段）、`data_dir` 下自动初始化 `control.db` / `transcript.db` / `blobs/` / `webview-profile/` 与后台拉起的同目录 `auri daemon`（验证完成后停机清理），并检查 `DesktopClientSlot::bootstrap_state` / `DesktopBootstrapState` 恒为 `connected == true`、`backing == "attached_owner_pipe"`、`granted_scope == "local_owner"`、`local_host.is_some()` 且构造 `RemoteNodePool` 即完成桌面设备身份初始化（无 `pending_mode_choice` 状态）；② **旧版含 `startupMode` 的 `desktop_client.json` 静默兼容与写回清理**：在隔离目录预置旧版 JSON（`schemaVersion: 1`、`"startupMode": "remote_only"` 及包含 `nodeId`/`label`/`url`/`spkiSha256`/`addedAtMs` 的有效 `remoteNodes` 数组，同时测试 `"startupMode": "local_host"` 变体），调用 `load_desktop_client_config` 加载并校验序列化结果，随后调用 `save_desktop_client_config_atomic` 写回磁盘并读取原始文件内容（同时在完整 `auri-desktop --smoke-exit-after-ready` 启动链路验证加载该旧配置文件不报错）；③ **老用户历史 `control.db` 目录直启与连续性**：在预置既有 `control.db` 的目录启动状态机，验证直接附着同目录守护；④ **拒绝已移除 `--mode` CLI 参数**：分别使用 `auri-desktop --mode remote-only`、`auri-desktop --mode local-host`、`auri-desktop --mode`（缺值）与 `auri-desktop --mode invalid` 执行并检查退出码与帮助输出（`--help` 不得再包含 `--mode`）；⑤ **移除废弃符号后多节点池自连拦截与 2A 协同回归**：运行 `m4_desktop_multinode_and_remote_mode` 全套（含 `desk_011` 与 `desk_013`），确认删除 `OptionalLocalClientSlot` / `DesktopStartupMode` 后多节点并发、2A 配对、SPKI 固定、自连回环拦截、全链路日志脱敏及方案 A+ 探活重连零退化。
- 预期结果：① 全新空目录冷启动直接创建本机目录、自动拉起/附着 `auri daemon` 授予 `LocalOwner` 并初始化桌面设备身份，`--smoke-exit-after-ready` 输出合法指标 JSON 并正常退出码 `0`，`DesktopBootstrapState` 恒为 `"attached_owner_pipe"` 且零 `pending_mode_choice` / `mode` 字段；② 含有 `"startupMode": "remote_only"`（或 `"local_host"`）与有效 `remoteNodes` 的旧版 `desktop_client.json` 加载零报错、静默忽略 `startupMode` 且完整保留全部 `remoteNodes`（`spkiSha256` 仍规范化为小写），原子回写后文件中不再输出 `startupMode` 键；③ 既有 `control.db` 目录正常直启附着本机宿主；④ 任何传入 `--mode` 参数（含 `--mode remote-only` 与 `--mode local-host`）的调用均立即拒绝启动并返回错误退出码 `2`，`--help` 文本零残留 `--mode` 说明；⑤ `desk_011` 与 `desk_013` 全绿通过。

### DESK-011 独立桌面设备身份、2A 在线配对、多节点 Direct TLS 1.3 SPKI 固定接入、自连拦截与全链路脱敏

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录运行 `cargo test -p auriga-node -p auriga-desktop --all-features --locked` 多节点端到端测试：启动 1 个本机宿主（`local_host`）与 2 台独立无头远程节点（`HeadlessHost` A 与 B，分别开启 `remote_enable` 于 `127.0.0.1:0` Direct TLS 1.3 Only 并分别导出默认 **`https://` 配对码**与 **`wss://` 兼容配对码**）：① **独立桌面设备身份与 2A 在线配对全正负向**：核对 `KeyPurpose::DesktopDevice` 派生的 `desktopDeviceId` 与本机 `NodeIdentity` 相互独立；调用 `desktop_preview_pairing_code` 解析节点 A（`https://` 默认格式，含 IPv6 `[::1]` 解析对照测试）与节点 B（`wss://` 格式）配对码，并验证畸形/`http://`/`ws://`/非 64 位 hex SPKI/含 query 的配对码全部被拒；调用 `desktop_submit_pairing`（仅返回不透明 `pairingSessionId`，确认 `pollToken` 不透出到 IPC 返回值）发起严格符合 `RemotePairingSubmitInput` 契约的请求并经 `desktop_poll_pairing` 观测 `pending`，同时构造格式合法但错误 `pairingToken` 的提交请求确认远端返回 `401` 拒绝；分别在节点 A、B 执行 `pairing_request_decide(Approve)`（另测 `Reject` 与过期 `401`/`404`），观测轮询收敛为 `approved` 并仅持久非敏感元数据进 `desktop_client.json`；② **多节点并发接入与 `256 KiB` 帧限制**：同步接入本机宿主与远程节点 A、B（各自 TLS 1.3 Only + SPKI 恒定时间比对 + `sign_jws_es256` 现签 `scope = "ws"` JWS 单次 `Hello(RemoteSessionClient)`），核对 `Welcome.nodeId` 并向节点 A、B 分别创建同名工作区会话确认 `auriga://remote-server-frame` 按 `nodeId` 严格隔离，且验证客户端 WSS 拒绝 `> 256 KiB` 下行帧；③ **异常分类与停止自动重连计数断言**：分别验证 a) 篡改期望 SPKI 指纹拒连报告 `tls_spki_mismatch`；b) 将本机宿主自身配对码传入 `desktop_preview_pairing_code`/`desktop_submit_pairing` 及强行注入 `Welcome.nodeId == local_node_id` 验证拦截并发 WS Close 帧断开报告 `self_loopback`；c) 关闭节点 B 监听端口报告 `network_unreachable`；d) 节点 A 调用 `device_revoke` 踢出桌面设备转态 `auth_rejected`；对 `tls_spki_mismatch`、`self_loopback` 与 `auth_rejected` 连续等待若干退避周期断言后台自动重连尝试计数 **严格等于 `0`**，随后移除节点核对 `desktop_client.json` 清除；④ **全链路脱敏扫描（含 JSON 冒号形式）**：对桌面日志（含构造包含 `"pairingToken":"..."`、`pairingToken=...`、`"pollToken":"..."`、`"compactJws":"..."`、`auriga-pair:v1:...` 的模拟错误文本过 `redact_sensitive_text`）、`desktop_client.json` 与错误输出扫描验证零泄漏。
- 预期结果：① 桌面设备身份与本机 `NodeIdentity` 严格隔离；`https://` 与 `wss://` 配对码均正常解析，明文与格式错误被拒绝；错 `pairingToken` 被远端返 `401`，`pollToken` 绝不跨 IPC 返回；② 本机与两台远程节点同时在线隔离协同，WSS 帧严格限制 `256 KiB`；③ 错 SPKI、自连、不可达与撤销四类断连精准区分，`tls_spki_mismatch`、`self_loopback`、`auth_rejected` 后自动重连次数恒为 `0`；④ 全链路日志、`desktop_client.json` 与 JSON 冒号形式错误扫描均零泄漏私钥、`auriga-pair:v1:`、`pairingToken`、`pollToken` 与 JWS。

### DESK-012 桌面多节点 `auriga-blob` 安全代理下行、主动载荷降级与上行按 `x-auriga-node-id` 分流

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在同时挂载本机宿主（`DesktopClientSlot`）与远程无头节点 R（Direct TLS 1.3 SPKI 固定）的隔离集成测试集（`cargo test -p auriga-desktop --test m4_desktop_multinode_and_remote_mode desk_012 --locked`）执行校验：① **本机兼容路径、本地节点别名与远端全量/`Range` 代理**：以主窗口（`"main"` + 平台 `MAIN_ORIGIN`）依次调用 `handle_multinode_blob_request(Some(&local_slot), &pool, ...)` 请求 `/<local_blob_id>`、`/nodes/<local_node_id>/<local_blob_id>`、远端全量 `/nodes/<remote_id>/<remote_png_id>`、起始偏移 `0` 分片（`Range: bytes=0-63`）、非 `0` 偏移分片（`Range: bytes=8-127`，确认不被魔数嗅探误降级）、以及远端超 `2 MiB` 流式超限载荷与越界 `Range`；另对照验证单元测试传 `local_slot = None` 时请求本机兼容路径安全返回 `404`；② **远端主动载荷强降级与 `Content-Type` 白名单过滤**：在远端预置无扩展名 `<svg>` 与 `<html>` 载荷，验证桌面本地重新校验后强制降级为 `text/plain; charset=utf-8` 并附带全部安全响应头，同时扫描桌面 `data_dir` 与 `log_dir` 确认零明文缓存落盘；③ **越权/穿越/未知节点及断连撤销即时拒拉**：测试非 `"main"` 窗口与错 `Origin` 返 `403`、`..` 路径穿越返 `400`、未知 `<nodeId>` 返 `404`、以及节点 R 被 `DeviceRevoke` 撤销后返 `403` 与 `disconnect_node` 断连后返 `503`；④ **上行附件按 `x-auriga-node-id` 分流（含省略头直通本机）**：在 `auri_desktop` / `AttachedClientConfig` 与 `RemoteNodePool` 链路中分别验证：省略 `x-auriga-node-id` 或指定本机 `local_node_id` 时上行至本机 `blobs/` 并生成归属 `"local:owner"` 的租约；指定远程 `remote_id` 时分流至远程节点设备 JWS 上传流（`owner_client_id` 含桌面设备 ID）并在超 `16 MiB` 时拒绝；⑤ **自定义 PEM 证书只读预检**：验证合法自定义证书提取 64 位叶 SPKI 指纹，坏 PEM 脱敏报错不泄露私钥片段。
- 预期结果：① 本机兼容路径、`/nodes/<local_node_id>/<id>`、远端全量、offset-0 `Range` 与非 0 offset `206` PNG 分片均返回准确状态与 `image/png`（`local_slot = None` 防御对照返 `404`）；超 `2 MiB` 返 `413`、越界返 `416`；② 远端 `<svg>` 与 `<html>` 全部强制降级为 `text/plain; charset=utf-8` 并附带 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site` 与 `Access-Control-Allow-Origin`，桌面本地零缓存落盘；③ 非主窗口/错 `Origin` 返 `403`、穿越返 `400`、未知节点返 `404`、撤销后返 `403`、断连后返 `503`；④ 省略 `x-auriga-node-id` 与指定本机节点 ID 均直通本机旁路存储，指定远程节点 ID 准确分流至对应远程节点，超 `16 MiB` 被拒绝；⑤ 自定义 PEM 预检成功提取 SPKI 且错误输出完全脱敏。

### DESK-013 方案 A+ 四源单飞探活、半开死连接秒级重连、健康连接复用与降级容错

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离测试集（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）启动桌面 `RemoteNodePool` 并同时经 Direct TLS 1.3 SPKI 固定连接 2 台真实无头远程节点（节点 A 经受控 TCP 中继代理转发以便静默切断流量制造真实半开连接；节点 B 直连无头节点保持健康并挂活跃流）：① **三路触发源各自独立校验与单飞节流防风暴**：在保持节点 B 正常收发、静默切断节点 A 代理流量形成半开死连接下，依次独立验证：a) 注入 `> 5s` 墙钟前进跳变探测（并对照注入 `SystemTime` 向后回拨 `10s` 验证不误踢也不下溢 panic），待恢复/重置后在距上次探测超过 `1s` 抑制窗外独立验证；b) 调用 `desktop_probe_remote_connections`（并在 `200ms` 窗口内连续高频调用 `5` 次，断言对节点 B 仅实际下发 `1` 次 WebSocket `Ping`）；c) 在超过抑制窗且重建单侧半开态下经 `NetworkChangeSink` 触发路由变更脉冲；② **半开秒级断连快连与健康零中断**：观测节点 B 连接代数/流句柄保持不变且零断连，节点 A 在 `2s` 单飞 Ping 超时后立即触发 `network_unreachable` 并闭合旧 TLS/TCP 句柄，恢复代理后有界指数退避自动重连；③ **路由监听初始化失败静默降级**：注入失败版 `NetworkChangeWatcher` 测试桩构造桌面连接管理器与状态，校验记脱敏 `WARN` 日志而其余探活与连接功能正常。
- 预期结果：① 墙钟前进跳变、IPC 主动探测与路由变动脉冲三路各自独立验证均可在 `~2s` 内准确识别半开死连接，而墙钟回拨绝不引发下溢或误踢；② 高频重复调用与并发在途请求受 single-flight 严格钳制（5 次连调仅发 `1` 次 Ping）；健康节点 B 全程零中断复用，半开节点 A 超时断开并在恢复后自动重连；③ 路由监听失败降级输出脱敏警告而不阻塞启动与其余探活通路。

### DESK-014 无头/桌面二进制特性隔离、`AttachedOwnerPipe` 连续性与双向帧预握手复用回归

- 用例级别：L1/L3/L5（Windows/macOS/Linux）
- 操作步骤：在仓库根目录执行无头特性隔离与 `crates/node` 桌面壳完整回归：① **无头零 GUI 依赖与特性分离编译**：执行 `cargo tree -p auriga-node --bin auri --edges normal` 与 `cargo build -p auriga-node --bin auri --locked`，校验 `auri` 二进制依赖树零引入 `tauri`、`wry`、`tao`、`gtk` 或 `webkit`；执行 `cargo build -p auriga-desktop --bin auri-desktop --locked` 与 `cargo test -p auriga-node -p auriga-desktop --all-features --lib --locked`；② **`AttachedOwnerPipe` 自动拉起附着、重启连续性、双向控制帧定向推送、本机 `auriga-blob` 旁路与全栈回归**：执行 `cargo test -p auriga-desktop --test m3_desktop_shell --locked` 与 `cargo test -p auriga-desktop --test i01_workbench_full_stack_e2e --locked`（含 `desk_002`、`desk_005`、`desk_007`、`desk_008` 与 `i01` 全栈测试，不含 `#[ignore]` 的 `desk_003` / `desk_009` 基准/真实探针）；③ **全工作区静态与多端检查**：执行 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`。
- 预期结果：① 无头 `auri` 二进制保持零 GUI 运行时传递依赖，桌面壳特性下 `auri-desktop` 编译与全部单元测试通过；② `AttachedOwnerPipe` 自动拉起与重连热附着保持同一守护 PID / ACP PID / `generation`，守护意外失联不私自删锁，关窗守卫准确汇报活跃任务；`auriga-blob` 本机 `Origin` / `206 Range` / 降级 / 旁路租约与 `forward_server_frame_to_main` 仅向 `"main"` 推送、`DesktopBootstrapState` 预握手透传复用全部全绿通过；③ `npm run check:rust` 格式化、Clippy 与全工作区测试全绿退出码 `0`。

### DESK-015 无头包、命令与工作区边界

- 用例级别：L5
- 操作步骤：在 PV1 通过 Cargo 元数据枚举工作区成员，独立构建默认 `auri`，检查 `cargo tree -p auriga-node -e normal --locked` 和产物的运行时依赖。比较迁移前后帮助、无效参数退出码，在隔离目录执行守护启动、状态、重复启动与停机。
- 预期结果：工作区共 13 包，旧宿主包退出，工作空间、存储、驱动和客户端无反向节点依赖。节点无桌面、Tauri、Wry、Tao、GTK 或 WebKit 依赖。管理命令名、参数和退出语义保持，重复启动不接管原实例，停机后可再启动。

### DESK-016 外部嵌入与公开接口限制

- 用例级别：L5
- 操作步骤：PV1 在工作区外用普通路径依赖编译最小应用，构造 NodeConfig、启动 Node、读取身份与连接信息、打开协议通道并关闭节点。以成功编译为对照，逐个尝试导入内部运行时、注入验证器、提取控制面、两库、信任闸门、执行体、审批裁决器、进程注册表或打开预授权通道。核对公开签名、重导出和测试入口的参数与返回值。
- 预期结果：正例无需测试特性即可运行，库不接管调用方的全局日志、信号或进程退出。每个反例均因目标接口不可访问或不存在而编译失败。无间接泄漏，测试入口不能从生产 Node 提取内部对象。

### DESK-017 节点独占、启动失败回收与停机

- 用例级别：L6
- 操作步骤：PV1 用外部应用启动节点，另起进程争用同目录，验证原连接仍可操作。停机后在隔离目录设置可恢复的初始化故障，确认失败点在获得锁之后，移除故障立即重启。带活动请求、待决审批和受管子进程执行 shutdown，核对退出顺序并用同目录重新启动。
- 预期结果：争锁快速失败且不删锁。失败启动不遗留占用的锁、监听器或子进程。停机停止接入、取消并排空任务，待决审批未自动批准，受管进程退出，存储关闭后目录可复用，节点身份保持。此例不要求单进程并行运行多节点。

### DESK-018 进程内协议与显式桌面备选

- 用例级别：L6
- 操作步骤：PV1 从外部应用逐条新建通道，分别首发业务帧、发送不兼容 Hello、执行合法握手后经 client 查询授权范围内的工作空间，并尝试越权操作。PV2 分别独立构建普通桌面和启用 `in-process` 的桌面，检查各自正常依赖与特性树，在备选装配上复测握手和授权，核查两种二进制的默认启动路径。
- 预期结果：普通桌面仅直接依赖工作区的 client、platform、protocol，传递闭包无 node。仅显式备选可调用节点 SDK，两者均不启用测试入口，默认仍附着守护进程。每条通道独立经过 ingress 与 TrustGate，错误首帧或版本不能分发，合法查询成功，越权无业务副作用。

### DESK-019 正式桌面冷启动、热附着与持续运行

- 用例级别：L6
- 操作步骤：PV2 使用普通 Release 桌面与配套 Release 守护，单独执行被忽略的 `desk_003` 基准，记录空目录进程启动至页面可交互、守护已就绪至热附着握手的耗时。结合 `desk_002`、`desk_007`、`desk_008`，在长任务期间退出桌面再启动，逐连接计数 Hello、Watch 与事件投递，比较前后守护 PID、子进程 PID 和会话代际。
- 预期结果：冷启动自动拉起且 ≤ 1.5 s，热附着 ≤ 300 ms，两次均取得 LocalOwner。三个标识不变，任务不中断。单连接只握手一次，预握手结果在原连接复用，重连重新授权并恢复订阅，完整快照与后续增量无重复应用。

### DESK-020 关窗取消、失联与锁冲突

- 用例级别：L5
- 操作步骤：PV2 在空闲、运行中和待决审批状态分别触发关窗与停机检查，取消关闭后继续操作。模拟守护抢锁后延迟监听、持锁且持续不可达、附着后守护意外退出，观察重试、用户提示、进程数及锁文件。
- 预期结果：检查准确反映任务与审批，取消关闭不影响任务。短暂竞态在有界指数退避窗口内恢复，持续不可达明确报错，意外退出提示失联，未经确认不重启，不删锁或启动竞争实例。

### DESK-021 空目录直启和旧配置兼容

- 用例级别：L6
- 操作步骤：PV2 分别用新空目录交互启动和运行 `auri-desktop --smoke-exit-after-ready`。再用含 `startupMode: "remote_only"` 和多条有效 `remoteNodes` 的旧配置启动并写回，逐项比较元数据。单独传入 `--mode remote-only`。
- 预期结果：前两次直接初始化本地目录和桌面身份，返回本机已连接的 LocalOwner 状态，无模式选择，交互态进入工作台。旧字段静默忽略且写回消失，所有配对元数据保留。已移除参数立即以退出码 2 拒绝启动。

### DESK-022 桌面安全与迁移后检查覆盖

- 用例级别：L5
- 操作步骤：PV2 运行窗口权限、导航、帧转发、本机与多节点附件测试，对照合法 Range、错误 Origin、路径穿越、主动内容、跨节点路由与证书公钥不匹配。PV3 执行全特性与全仓检查，对照迁移清单核查扫描器实际命中的源码、配置、权限文件及 CI 构建目标，检查日志与错误。
- 预期结果：仅主窗口接收帧，内容安全策略和最小权限未放宽。合法范围读取返回 206，主动内容安全降级，非法访问拒绝，附件旁路不阻塞控制帧，无跨节点串读。直接连接保持 TLS 1.3 与公钥固定校验，错证拒绝且无密钥泄漏。检查通过并实际覆盖新路径，现行工具无旧包目标，历史记录不计作残留。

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
