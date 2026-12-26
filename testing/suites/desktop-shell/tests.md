# desktop-shell 长期验收套件

- 对应长期规格：openspec/specs/desktop-shell/spec.md
- Stable IDs: DESK-001, DESK-002, DESK-003, DESK-004, DESK-005, DESK-006, DESK-007, DESK-008, DESK-009, DESK-010, DESK-011, DESK-012, DESK-013, DESK-014, DESK-015, DESK-016, DESK-017, DESK-018, DESK-019, DESK-020, DESK-021, DESK-022, DCN-005, DCN-006, DCN-007, DCN-008, DCN-009, IVS-001, IVS-002, IVS-003, IVS-004, IVS-005, IVS-006, IVS-007, IVS-008, IVS-009, IVS-010, IVS-011, IVS-012, IVS-013, IVS-014, IVS-015, IVS-016
- Source definitions: openspec/changes/archive/2026-12-04-m3-client-kernel-and-workbench/tests.md, openspec/changes/archive/2026-12-04-m3-desktop-shell-and-foundation/tests.md, openspec/changes/archive/2026-12-04-m3-workbench-ops-and-verification/tests.md, openspec/changes/archive/2026-12-05-m4-desktop-multinode-and-remote-mode/tests.md, openspec/changes/archive/2026-12-09-desktop-direct-local-startup-387/tests.md, openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/tests.md, openspec/changes/archive/2026-12-13-separate-node-and-desktop/tests.md, openspec/changes/archive/2026-12-14-decouple-client-node/tests.md, openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md
- [IVS、DESK-004 和 DESK-006 的共用执行条件与真实边界](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#共用执行条件与真实边界)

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
| openspec/specs/desktop-shell/spec.md | 主窗口活跃任务关窗拦截确认、异常断连受控重连与桌面管道联合验收 | 活跃任务关窗拦截保留后台运行与断连受控重连不删锁 | DESK-008 |
| openspec/specs/desktop-shell/spec.md | 主窗口活跃任务关窗拦截确认、异常断连受控重连与桌面管道联合验收 | 经桌面附着管道的外部会话运维全链路与真实 Codex/Pi 联合验收 | DESK-008、DESK-009 |
| openspec/specs/desktop-shell/spec.md | 桌面端独立设备身份、2A 配对客户端与多节点 SPKI 固定接入及自连拦截 | 桌面同时接入多远程节点并存、2A 在线配对、撤销实时踢出与自连拦截 | DESK-011 |
| openspec/specs/desktop-shell/spec.md | 桌面多节点 `auriga-blob` 安全代理下行与上行附件按节点分流 | 跨本机与远程节点的 `auriga-blob` Range 代理、主动载荷降级与上行分流 | DESK-012、DCN-006、DCN-007、DCN-009 |
| openspec/specs/desktop-shell/spec.md | 桌面多节点休眠时钟跳变与网络路由变动快速探活重连 | 半开死连接探活触发秒级重连而健康连接零中断复用 | DESK-013 |
| openspec/specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | 隔离构建与真实桥 | IVS-001、IVS-002、IVS-003、IVS-004、IVS-005、IVS-006、IVS-007、IVS-008、IVS-009、IVS-013、IVS-014、IVS-016、VPRD-003、DESK-004、DESK-006、WKBN-038、WKBN-039 |
| openspec/specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | 静态安全边界、五道样式防线与 Playwright 双内核回归通过 | DESK-006、IVS-002、IVS-003、IVS-004、WKBN-006、WKBN-019、WKBN-020、VPRD-002 |
| openspec/specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | Vue 首次使用与同版重开 | IVS-016 |
| openspec/specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | 页面刷新与后台连续性 | IVS-004、IVS-005、IVS-008、IVS-009、IVS-010、IVS-011、IVS-012、IVS-013、IVS-014、IVS-015、IVS-016、VWIN-001、VWIN-002、VWIN-003、WKBN-001、WKBN-009 |

[wp7-adr-0049]: ../../../docs/architecture/decisions.md#adr-0049-windows-主窗口剪贴板只写权限
[wp7-preview]: ../../../clients/tests/e2e/vue-preview.spec.ts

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
- 操作步骤：按 D-22 修订本例。相对 043b2cae 逐项比对，保留旧启动模式防回流、封闭 CSP、导航及窗口限制。在 `clients/apps/desktop/src-tauri` 桌面壳集成测试（`cargo test -p auriga-desktop --test m3_desktop_shell desk_004 --locked` 与 `cargo test -p auriga-node -p auriga-desktop --all-features --lib desktop::security --locked`）中执行四处同步最小权限与防回流校验：① **封闭 CSP 与前端产物路径校验**：加载 `clients/apps/desktop/src-tauri/tauri.conf.json`，调用 `validate_csp_policy` 核验 `default-src 'self'`、`script-src 'self'`、`style-src 'self'`、`object-src 'none'`、`frame-ancestors 'none'`、`base-uri 'self'` 及禁 `unsafe-inline` / `unsafe-eval` / `*` / 外部 HTTP(S) 源，并核对 `build.frontendDist` 指向 `../dist/web`；② **现行最小命令白名单四处同步校验**：核对 `clients/apps/desktop/src-tauri/build.rs` 中 `AppManifest::new().commands(&[...])`、`clients/apps/desktop/src-tauri/capabilities/main.json`、`clients/apps/desktop/src-tauri/src/desktop/security.rs`（`validate_capabilities_json`）与 `clients/apps/desktop/src-tauri/permissions/autogenerated/` 仅登记且同步覆盖全部有效桌面命令（`desktop_bootstrap_state`、`desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard`、`desktop_pick_directory`、`desktop_write_clipboard_text`、`desktop_confirm_close_window`、`desktop_reconnect_host`、`desktop_remote_send_frame`、`desktop_remote_nodes_list`、`desktop_preview_pairing_code`、`desktop_submit_pairing`、`desktop_poll_pairing`、`desktop_connect_remote_node`、`desktop_disconnect_remote_node`、`desktop_remove_remote_node`、`desktop_probe_remote_connections`、`desktop_inspect_tls_cert`）与 `core:event:allow-listen` / `core:event:allow-unlisten`，且 `clients/apps/desktop/src-tauri/Cargo.toml` 不含 `tauri-plugin-shell` / `tauri-plugin-fs` / `tauri-plugin-dialog` / `tauri-plugin-clipboard-manager`；③ **已移除启动模式命令清理与防回流负向校验**：断言 `build.rs`、`capabilities/main.json` 与 `permissions/autogenerated/` 零残留 `desktop_select_startup_mode`、`desktop_enable_local_host`、`allow-desktop-select-startup-mode` 与 `allow-desktop-enable-local-host`；构造注入 `"allow-desktop-select-startup-mode"` 或 `"allow-desktop-enable-local-host"` 的非法 `capabilities` JSON 样本传入 `validate_capabilities_json`，同时测试缺现行白名单命令、注入读取剪贴板或通用剪贴板插件权限、出现 `shell:` / `fs:` / `dialog:` 宽泛权限或非 `["main"]` 窗口的篡改样本；④ **外部导航与新窗拦截校验**：对 `is_allowed_navigation_url` 传入平台本地源及 `https://example.com/`、`http://127.0.0.1:8080/`、`file:///etc/passwd`、`javascript:alert(1)`、`data:text/html,<script>alert(1)</script>` 样本验证判定结果。
- 预期结果：① `tauri.conf.json` CSP 完全封闭且 `frontendDist` 精确匹配；② `build.rs`、`capabilities/main.json`、`security.rs` 与 `permissions/autogenerated/` 四处白名单精确对齐当前 18 个有效桌面命令。相对原 17 项仅新增主窗口 `allow-desktop-write-clipboard-text`，不含读取或宽泛插件授权；③ 废弃命令 `desktop_select_startup_mode` 与 `desktop_enable_local_host` 及其对应 `.toml` / `allow-*` 权限已彻底清除，`validate_capabilities_json` 对任何尝试回流该两项旧权限的 JSON 均显式返回错误拒绝（与缺现行权限、宽泛插件或非 `"main"` 窗口负向样本一并拦截）；④ 仅允许平台本地主窗口源导航，所有外部或危险协议导航均被阻断。 按 IVS-005、IVS-011、VMSG-001 核实唯一例外只允许 Windows 本地前台主窗口显式写入，其他平台拒绝该宿主命令。DESK-022 的最小权限以本例和 IVS-005 为当前基准。

### DESK-005 `auriga-blob` 严格 `Origin` 校验、`206 Range`、安全降级、路径防穿越与本机上行旁路

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/node` 测试集（`cargo test -p auriga-node -p auriga-desktop --all-features --locked`）的隔离临时 `blobs_dir`（按 `auriga_transcript_store::blob_file_path` 生成合法 `16..=64` 位 `[a-z0-9-]` 无扩展名两级分片 `blobs_dir/<prefix>/<blob_id>`）与双通道环境下执行校验：① **三平台 `Origin` 与窗口标签校验**：验证 Windows `http://tauri.localhost`、Linux `tauri://localhost` 与 macOS `tauri://localhost` 各自平台主窗口（`webview_label == "main"`）合法 `blob_id` 请求放行，同时测试**缺失 `Origin`**、**多值 `Origin`**、**伪造外部 `Origin`（`https://evil.example`）**、**跨平台错配 `Origin`（如 Windows 下传 `tauri://localhost`）**、**非 `"main"` 子窗口标签**、**非 `GET` 方法（`POST`）**及**非法路径/含点号或穿越（`../secret`、`evil.svg`、`a/b`、`a\b`）**；② **`206 Range`、共享删读与三大安全响应头**：向合法分片写入 `3 MiB` 二进制载荷及 PNG 魔数样本，测试带 `Range: bytes=0-65535` 分片读取（含打开后删除磁盘路径仍读完剩余分片验证）、无 `Range` 请求 `3 MiB`（超过 `2 MiB` 单响应硬上限）载荷、以及非法越界 `Range: bytes=9999999-`，核查全部响应状态码与响应头；③ **基于内容魔数的非安全主动格式降级**：在合法无扩展名 `blob_id` 分片中分别写入 `<svg><script>alert(1)</script></svg>`、`<html><script>...</script></html>`、`<?xml ...?>` 主动文本载荷、任意非 UTF-8 未知二进制载荷，以及标准魔数头 PNG/JPEG/WebP/GIF 样本，核对响应 `Content-Type`；④ **经 `TrustGate` 鉴权的本机临时附件上行旁路与 `BlobLeaseRelease` 释放**：通过受托桌面通道连接 `LocalBlobIngressEndpoint`（同时测试在 JSON 元数据中伪造 `ownerClientId: "remote:spoofed"` 的情形），上行超过控制帧 `256 KiB` 上限的 `512 KiB` 临时附件，同时测试**超 `16 MiB` 分配前拒绝**、**超 `4096 B` 元数据头拒绝**、**慢速半开连接读超时**、**非受托程序及受管进程树连接被拒绝**，以及**守护五步停机后旁路监听退出与套接字清理**；确认上行租约经 `TrustGate` + `ControlPlaneApp` 落盘且归属固定为权威 `"local:owner"` 后，通过 `SessionPrompt` / `BlobLeaseRelease` 校验归属一致与释放彻底，最后清理全部进程与临时目录。
- 预期结果：① 合法平台主窗口 `Origin` 与合法无扩展名 `blobId` `GET` 请求正常定位两级分片放行；缺失/多值/伪造/错配 `Origin` 及非 `"main"` 窗口一律返回 `403`（零返回 `Access-Control-Allow-Origin` 且零泄漏内容），非 `GET` 返回 `405`，含 `.`/`..`/`/`/`\` 的非法路径在触及文件系统前立即拒绝；② 合法分片请求返回 `206` 与精确 `Content-Range`、无 `Range` 超 `2 MiB` 返回 `413`、非法 `Range` 返回 `416` 及 `Content-Range: bytes */<len>`，所有成功下行响应均固定附加 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`、`Access-Control-Allow-Origin: <MAIN_ORIGIN>` 与 `Vary: Origin`；③ 合法分片内含 `<svg>`/`<html>`/`<?xml>` 主动文本强制降级为 `text/plain; charset=utf-8`，未知二进制降级为 `application/octet-stream`，仅合法魔数位图返回对应 `image/*`；④ `512 KiB` 临时附件绕过 `256 KiB` 控制帧上限经 `TrustGate`（授 `LocalOwner`）与 `ControlPlaneApp::stage_ephemeral_blob` 落盘，伪造 `ownerClientId` 被服务端忽略、租约归属恒为 `"local:owner"`，超限/越权/受管/慢连接均被拦截，停机后旁路监听与短路径 UDS 归零清理，`BlobLeaseRelease` 执行后磁盘与库内临时租约彻底清除。

### DESK-006 两包分层、Vue 静态边界、五道样式防线与双内核回归

- 用例级别：L1/L3/L5
- 操作步骤：按 IVS-002～004 从两锁干净安装。分开编译协议包和桌面，检查协议客户端 ES2023 环境、严格类型、编译器 API、应用构建与类型输出。列明 Vue 模板、脚本、样式、共享代码、测试及协议源码的实际扫描范围。依次加入漏扫、反向导入、原始 HTML、原生选择控件与预览混入的隔离样本。两核切换三平台标记，操作弹出框、嵌套焦点栈和长内容滚动区，在流式更新中持续输入。核对三平台工作流、桌面全特性编译和测试报告。
- 预期结果：协议包不依赖 DOM、Tauri 或桌面应用。构建输出互不覆盖，每项违规在目标检查上被检出，正常图通过。受控控件可由键盘与辅助技术操作，焦点逐层返回。三层语义变量、三平台安全区、实色分层与受限滚动生效。文档和外壳不溢出，无焦点丢失、控制台或脚本错误。Windows 实机与其他平台目标及原生运行按 IVS-004 分列。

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

### IVS-001 三方基线与逐批差异

- 用例级别：L5
- 操作步骤：核对 `d194c78e`、`fc0232cf`、`8e94db30`、清退前的 `4477b1b0` 及受测 SHA。比对入口、生产资源配置、清退清单、测试与各批差异，追溯已有基线记录和原失败。干净检出当前版本执行 `npm run check:spec`、`cargo check --workspace --locked`、`npm run build:web`。核对 #594 的角色、输入校验及测试。逐项比对 crates、src-tauri、Cargo 清单和锁、契约与生成物、构建和包装脚本，包括新增文件及生成差异。
  - 按相同输入复核已知失败和受影响的存量用例。对照 `d194c78e` 及当前分支的外部消费者、生成协议、事件、命令、特性和版本窗口，单列 HAPI-001 指定的冻结消费者与现行消费者。对已取代的局部分支附生效规格、版本和替代断言，核对旧拒绝路径。
  - 按 D-14 和 HAPI-001 对照 #582 前后的两份冻结源码、迁移说明和当前独立示例。分别检查旧工厂未声明能力时的原有调用、下行参数、配置与缓存行为，以及客户端帧与生成物。
- 预期结果：普通生产图由 `vue/index.html` 加载 `vue/main.ts`。无旧入口、专属实现、样式、模拟传输、插件、依赖、专用测试脚本或运行时分流。纯协议客户端、共享断言与原生核验仍可执行。保留 #594 和原工程门禁。后端默认零变动，任何例外均有先行的契约或复现、客户端方案不足、最小范围、独立提交、兼容与回退证据。按 [ADR-0049][wp7-adr-0049] 核对唯一新增的主窗口只写权限。不得扩大其他权限、按驱动批量回填会话能力或改变数据归属。既有失败保留原判据，单列新增退化。
  - 整合不得改变既有协议或扩大不兼容范围。旧消费者编译失败保留实际错误。仅凭旧基线也失败不能免除仍有效的兼容义务。无法确认适用性时保留待决，不能报通过。
  - `45d15eef` 只界定外部 Rust 源码迁移。R1-HAPI-01 保留迁移前示例在迁移后缺字段的编译失败。迁移后基准、旧驱动调用和运行时协议仍须验证。未说明的额外不兼容仍阻断。

### IVS-002 唯一生产构建与独立预览隔离

- 用例级别：L5
- 操作步骤：从干净检出仅执行 `npm run build:web`。另在两个独立根分别按生产→预览→生产、预览→生产→预览执行，预览用 `npm --prefix clients run build:preview`。每次核对两目录的相对路径、逐文件摘要、HTML、模块图、CSS、静态与异步块，抽查触发懒加载后的实际请求。另用 `npm --prefix clients run dev:preview` 在 5175 核对手工开发预览入口。在两内核访问生产 `/` 及历史参数与路径，如 `/?smoke=1`、`/?composer-preview=1`、`/vue.html?picker`。按 [Vue 预览用例][wp7-preview] 在两个内核分别加载 4176 的构建预览与 4177 的开发预览。页面脚本执行前为原生桥全局变量设置读写均计数并报错的观察点。记录模拟端口调用、请求和页面错误，打开只读会话并触发非缓存 `pagehide`，核对引导、监听、订阅与快捷键计数。构建预览另测宽窄窗重复装卸和缓存保留。正常观测结束后，分别在构建预览主动读取、开发预览主动写入测试观察点，核对拒绝及对应计数增量。生产另测无桥和 IVS-009 的真实桥。
- 预期结果：默认命令只构建 `clients/apps/desktop/dist/web` 正式 Vue，Tauri 的 `frontendDist` 仅指向 `../dist/web`。另行构建的预览仅写 `dist/vue-preview`，重建任一图不改另一图。两种预览均只用 `preview/bridge.ts` 的模拟端口。每次加载仅引导一次，只读内容可见，不显示原生窗口控制。从加载到卸载，原生桥读取和写入均为零，无页面或控制台错误。仅开发预览允许同一回环开发服务的热更新连接。缓存保留时计数不变，非缓存卸载后监听、订阅与快捷键归零。两组测试侧反向对照均须被拒绝，各自对应计数仅增一，与应用读写分列。生产图及其全部请求不含预览、示例数据、替身和旧框架，旧参数或路径不能打开这些功能。无桥明确不可用，真实主窗单次装配且功能可用。没有旧输出备选、双框架开关或备用启动路径。

### IVS-003 单入口静态检查与漏扫反例

- 用例级别：L5
- 操作步骤：执行 `npm --prefix clients run check:static` 和产物检查。按 DESK-006 核对 desktop-layout、workspace-boundaries、security-boundaries、vue-boundaries、client-licenses、production-build 与 `crates/node/tests/agy_acp_guardrails.rs` 实际扫描的文件集合。以独立合成副本逐一移除扫描入口、漏列组件、共享模块或协议与原生检查对象，或加入普通脚本、`script setup`、模板和测试类型错误，样式越界、原始 HTML、反向依赖、别名转导出、动态导入预览、纯协议包引入 DOM 或 Tauri、按厂商决定能力的反例。保留合法对照和单独改动无关原生目录的观察。
- 预期结果：每个反例必须被对应规则检出，记录目标文件及诊断，其他原因导致构建失败不算命中。正常图的两包结构、依赖方向、类型、受控组件、语义样式和图标合格。扫描覆盖入口、Vue 单文件组件、共享模块、协议和原生边界。前端编译与热更新排除原生目录。移除旧框架规则不减少当前适用文件或放宽危险调用检查。

### IVS-004 同版干净检出与生产回归

- 用例级别：L6
- 操作步骤：在 Windows、macOS 和 Linux 分别对同一干净 SHA 按两锁安装，运行 `npm run check:spec`、`npm run check:web`、`npm run build:rust`、`npm run check:rust`。核对 CI 实际调用和各平台桌面编译、双内核报告、过滤及跳过项。按 DESK-006、WKBN、WHS 及 DREG-012 对照逐项业务回归。IMB-002 继续核对工作区外客户端、单独建包与生产特性图、三平台触发条件和两核连接恢复，原框架动作改在 Vue 界面执行。
  - **整合**　在 Windows 完整执行以上各项，并按发布架构对 Linux、macOS 运行适用的目标检查。核实 `rustup target list --installed`、目标工具链和系统库，按目标执行 `cargo check --locked --workspace --all-targets --all-features --target <三元组>` 及相应 `cargo clippy` 静态检查，另核常规桌面、显式嵌入及无头依赖图。逐包列覆盖目标、特性、构建脚本和目标代码实际编译情况。**发布**　在 Linux 和 macOS 原生环境分别完整执行上述同版流程。
- 预期结果：唯一生产图通过编译、静态、单元和双内核回归，预览隔离。五区工作台、默认明亮白昼、快捷键、排队停止、工作区、设置、断线恢复和权限均按现行场景验证。Rust 层级、依赖、治理和协议漂移检查有效。分别给出平台与用例数，未执行的平台不能由交叉编译替代。
  - 整合需 Vue 生产及独立预览的全部适用检查、双内核结果与三个目标的有效覆盖。仅依赖图、仅已安装目标、缺 SDK 的未完成编译不得代签适用的目标编译。另两平台的原生运行结果独立判定。

### IVS-005 原生授权和敏感信息边界

- 用例级别：L5/L6
- 操作步骤：核对现行 src-tauri 的配置、命令登记、主窗白名单、CSP、导航限制与 DESK-004/005/007/012/022。用仅嵌入 Vue 生产图的真实壳和隔离节点检查本机及远程附件分段读取、非本窗与不匹配来源的拒绝、失权后下一段和同名跨节点文件。向可见文本、外链、诊断、通知、错误和拒绝回执加入合成敏感标记，核查 DOM、日志、持久化、测试快照和外发请求。 对照 043b2cae 逐项比较授权及 CSP，验证主窗口显式复制、非主窗口、失焦、超限、读取尝试和独立预览隔离。
  - **整合**　在 Windows 上实启正式桌面和独立节点，另以测试身份在隔离节点按既有准入经过受控加密连接，分开记录真实窗口请求、原生连接池、节点和替身的命中。**发布**　另按 IVS-012 在独立设备获授权后复验远端各项。
- 预期结果：仅原有窗口、授权来源和目标可读，分段及安全响应头正确，主动格式不执行，拒绝不泄漏内容。原生权限仅新增 `allow-desktop-write-clipboard-text`，18 个桌面命令与 DESK-004 精确一致。仅允许 Windows 本地前台主窗口显式写入至多 16 MiB 的 UTF-8 文本。无读取能力、宽泛插件授权、CSP 放宽、任意外部导航、原始 HTML 注入、凭据或敏感正文泄漏。远程会话不落客户端数据库。显式预览、复制只触及用户选择的内容。
  - 本地、远端、撤权及拒绝路径已有可执行验证均须完成，独立设备缺席仅保留其现场条件。不得以伪授权或绕过窗口检查补齐。

### IVS-006 依赖准入及供应链

- 用例级别：L5
- 操作步骤：核对 Vue 生产、独立预览及开发依赖、根与 clients 清单、锁和安装树、许可、三平台兼容及构建脚本。执行 npm audit --audit-level=high、npm --prefix clients audit --audit-level=high 和 npm run check:supply:rust。允许等价的 Rust 补验按 docs/architecture/dependencies.md 核实公告、索引和撤回状态后再运行 npm run check:supply:rust:offline，单列在线结果。
  - 按锁文件差异追溯到实际构建、运行及测试工具，核对两级清单、安装树、锁及交付闭包中框架、插件、组件库和间接依赖的实际消费者，另核外部驱动独立环境与安装包内容。保留原失败和本次有效输入下的复核。
- 预期结果：依赖有消费者且符合准入，不保留 SolidJS、其专属插件、组件或打包工具。两次 npm 审计均取得当前服务结果。Rust 公告、禁用项、许可证、来源和撤回检查覆盖本版锁与特性，离线输入距官方核实不超过 24 小时且满足更严时效。源不可信、内容变化或检查被跳过不能通过。正式在线要求不由缓存抵销。
  - **整合**　当前主仓、客户端及本次引入的直接与传递依赖符合准入，工具输入可信。**发布**　仅经锁、依赖链和制品比对证明独立且未由本次带入的外部环境审计问题交原专项。不得执行未获准入的外部程序。

### IVS-007 全历史敏感信息检查

- 用例级别：L5
- 操作步骤：按当前 CI 的 Gitleaks 配置在完整历史隔离检出核实历史范围、规则和例外，执行全历史扫描并确认包含受测提交。单独核对整合差异、迁移的样例、已撤销路径和忽略项，报告仅保留脱敏类别与数量。
  - 将完整历史基线和受测提交按同一规则复核。逐项确认首次引入、现版是否仍使用、是否迁移或扩大暴露，比较脱敏计数和判定依据。
- 预期结果：扫描覆盖完整历史且符合现行门禁，清退后无失效例外，未扩大白名单。基线 BR-07 与本次新增项分列，历史扫描失败不能用仅差异扫描覆盖，历史缺失不报通过。
  - **整合**　全量与差异均须取证，新增、扩大或无法排除的敏感信息风险一项即阻断。**发布**　仅已证实与整合无关的历史扫描治理保留原失败按原规则复验。不得忽略新发现、扩大例外或改写整仓扫描结果。

### IVS-008 无头节点、工作区外客户端及普通桌面

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。在三平台按 README 单独执行 cargo build --locked -p auriga-node --bin auri、cargo fetch --locked 和 node testing/ci/client-consumers.mjs。独立启动无头节点，分别运行普通桌面和明确启用 in-process 的独立构建。交叉核对生产依赖图、实启进程、握手与 m3_desktop_shell、m4_desktop_multinode_and_remote_mode。模拟锁被占、身份和协议不匹配、已连接后失联。另按 NPKG-002 第 4 步分开测 Release 基准和同版普通发行 `auri`。独立预热后依次用五个全新数据根，每轮从创建进程前开始连续计时，完成管理连接 `Hello`、`Welcome`，发出 `HostStatus` 并实收匹配响应才停表。保留每次重试、总时长、身份、状态匹配与退出证据。同根复启、已有节点管理附着另记。
  - **整合**　在 Windows 独占相同环境逐项执行，并与匹配旧版按同架构、相同数据规模、缓存冷热和采样口径对照。对照 NPKG-Q01 的常规与长目录记录，逐项核对程序位置、数据根、工作区、工作目录、错误与资源回收。Linux、macOS 核对适用目标编译、静态条件及能运行的分项。**发布**　另两平台原生环境按相同流程完整取样。
  - **D-15**　以下为原触发条件与修复后复验要求，修复前保留已知失败，不重复同条件专项。按 DAEM-005、NPKG-005 原时限和路径矩阵实测同根兼工作目录与分离工作区的强杀恢复。另固定短数据根，用普通 Windows 实窗和独立节点在 64、237、264、282 个 ASCII 字符的工作目录分别创建会话并发送，另对照同为 264、282 字节的多字节目录。核对实际路径、字节数与 UTF-16 单元数、受控 ACP 工作目录、实收输入、回执、历史、草稿和进程回收。独立进程创建诊断与产品结果分列。
  - **D-16**　对同一隔离数据根以常规和扩展写法分别启动。运行中用启动时的写法验证桌面附着与管理状态，另以另一写法查询并争锁，设异根对照。正常停止后交换写法重开，反向再测。对照既有端点标识、节点身份、锁、双库实际写入与读回、文件实体及旁文件状态。
- 预期结果：无头节点无图形依赖，工作区外客户端组合可用，普通桌面不链接 Node，独立运行的两程序各有明确身份。每连接只有一次准入，附着失败显示脱敏错误，无替代节点、删锁或自动嵌入。显式嵌入与普通版分别有证。管理连接获 `LocalAdmin`，五个新根每轮完整管理状态往返含等待和重试均 ≤500 ms。仅进程已起、端点可连、握手完成、个别快样本或分段诊断成功均不足以判定通过。
  - 整合保留原阈值、逐轮值和原失败。仅已证明同条件既有、与本次无关的启动或占用超限交原性能专项按原阈值复验。新退化、无法归因的明显差异和功能异常阻断整合。长目录失败属功能结果，单列是否改变支持范围、启动身份和数据安全，不得按耗时豁免。
  - **D-15 / D-21**　原同根组的 10 秒时限、工作目录矩阵、系统码 267 和数据保护证据继续保留，用于界定支持范围和复核实际拒绝分支。当前整合不要求通过所有超长工作目录。遇到系统无法确认驱动启动时，Vue 必须提示提交未完成，保留正文，要求重新选择附件，不自动重发，也不切换到短路径、别名目录或替代目录。原始失败不得改写成所有长路径均已通过，通用未知结果不得伪装成确定的系统拒绝。
  - **D-16**　保持端点标识规则，按启动写法附着与查询同一节点，异根隔离。运行中换写法查询的限制及原失败单列，不要求跨写法互通。两种写法均不得绕锁或产生第二写者。交叉重开仍用同一身份和同一份双库，内容无丢失或重复。文件查询失败或旁文件暂未出现须留证，不能代替实际同库、同锁与重开的核实。

### IVS-009 三平台 Vue 程序身份与冷启动、热附着

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。在三平台真实图形会话构建默认 Vue Release 桌面与独立节点，分列同源 Vue 普通构建、专用观测程序和 Windows IVS-013 核实的解包程序，各自保留独立来源，核对资源摘要、嵌入位置、窗口、两程序 SHA-256、进程号和创建时间。按 NPKG-007 第 1 至 3 步分组。另以同版专用观测程序逐轮记录三种启动条件下的业务响应与附着时序，交叉核对普通窗口。先按 DESK-003 串行测新根冷启、有合成历史的原根完全停机后复启、活节点热附着各五轮。每轮记从 `boot_t0` 到 `connect_or_spawn` 返回的 `attachHandshakeMs`、到主窗调用 `desktop_bootstrap_state` 的 `firstReadyMs`，父进程另计创建前到 `--smoke-exit-after-ready` 退出的总耗时。再去掉自动退出参数，按上述三组分别启动普通窗口，每组五轮。从进程创建前计到首个可见业务控件实际响应，另记从启动到活节点附着握手完成的累计时间，实收下行并完成授权操作。冷启前证明旧节点已退出、端点不可用且锁可重获，热组开始前证明节点已就绪，整组结束才停机。
  - 普通热附着组仅在其桌面进程启用独立诊断，记录启动前日志边界，正常退出后读取本轮新增的累计值，与两端进程身份和现场交互逐轮对齐。另验默认关闭、无记录、重复及错配。
  - **整合**　在 Windows 独占相同环境逐项执行，按架构、数据规模、缓存冷热和采样口径与适用的历史记录对照，不重启旧界面。分列本次正式构建与解包程序的冷启、原根复启、热附着样本及各自适用的基准。Linux、macOS 核对适用目标编译、静态条件及能运行的分项。**发布**　另两平台原生环境按相同流程完整取样。
- 预期结果：主窗仅显示本次生产资源，主窗获 `LocalOwner`，仅节点持有运行锁与双库。新根及已停原根仅拉起一个同目录同版节点，热附着复用原实例。DESK-003 新根五轮首次就绪及总时长中位数分别 ≤1500 ms，热附着累计耗时中位数 ≤300 ms。另按桌面规格逐轮核对普通窗口冷启至真实交互 ≤1500 ms、活节点热附着握手 ≤300 ms，新根及已有根复启分列留样。普通窗口、专用观测及解包程序的实测分列，不能相互代签。保留各轮原始值与失败，首屏回调不能证明可交互，中位数不能覆盖单轮超限。
  - 每轮有且仅有对应桌面进程从 boot_t0 到 connect_or_spawn 成功返回的有效累计值。缺失、重复、跨轮或异常结果不补值，不能以回调、进程退出时刻或其他样本替代。默认关闭无新增诊断，记录无敏感内容。
  - 整合保留原阈值、逐轮值和原失败。仅已证明同条件既有、与本次无关的启动或占用超限交原性能专项按原阈值复验。新退化、无法归因的明显差异和功能异常阻断整合。

### IVS-010 真实壳刷新十次和迟到退订

- 用例级别：L6
- 操作步骤：使用 IVS-009 的真实 Vue 桌面和独立节点，在持续输出、待审及另一会话并行时建立基准。记录页、连接、订阅、监听和关闭守护的实际计数及唯一事件交付数。连续刷新十次，每次重新打开并跟随同一会话，穿插 pagehide、卸载和新页先完成订阅再放行旧退订、旧帧。另验旧页先释放、正常关闭和重新打开。逐次通过窗口及节点侧独立观测订阅，检查订阅前缀、活动实例、同一快捷键和关窗动作的执行次数。
  - 再让旧页 `desktop_bootstrap_state` 延迟，在非缓存的 `pagehide` 和卸载后分别返回成功及错误，并让新页先完成初始化。对照浏览器前进后退缓存保留页的恢复。分开记录观察注册、释放和有效回调数。
- 预期结果：R-02 每次稳定后同等打开状态下有效订阅回到基线，退出后该页订阅全部回收。新页标识不与旧页冲突，旧帧无效，旧退订不能取消新订阅。每事件仅应用一次，无遗漏、跳台、额外 Hello、重复快捷键或关闭拦截。原任务、进程与代际连续。只看到随机前缀或页面无重复行不足以证明原生回收。
  - 销毁后回到旧页的启动结果不得新注册或恢复窗口观察。新页和合法恢复页每种观察至多一份，计数和实际交付均匹配。受控迟到试验不能替代十次真实壳刷新和交叠退订。

### IVS-011 原生窗口操作、关窗与重开

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。分别在三个系统的真实 Vue 桌面中检查系统输入法组合、剪贴板成功与拒绝、平台安全区、窗口缩放和设备恢复。Windows 另查 tauri-windows 的原生拖动、右上 102 像素区域、最小化、最大化与还原。用窗口关闭键和系统关闭分别在待审或后台任务尚未结束时请求关闭，先取消，后确认，保持真实节点运行再开窗。另在隔离空闲根确认显式停机、受理后延迟断连与手动重连。
  - **整合**　Windows 上用系统实际输入与窗口动作验证，核实窗口句柄、可见状态、焦点、回调次数与独立节点。**发布**　对照 macOS、Linux 的真实窗口和系统输入逐项复验。若个别场景确需独立物理或人工条件，逐项保留缺少条件和替代方式无法给出同等证据的原因。 在隔离桌面用合成哨兵验证短文、长文、外部进程持续独占、解锁后再次点击及失焦。对照系统序号、外部回读和界面反馈，覆盖消息、路径与版本复制，不记录正文。
- 预期结果：Windows 三键与拖动可实际改变原窗口，关闭走原生 close()，每次只出现一个确认。取消仍可处理待办。关窗后节点、原会话和后台任务继续，重开后按授权接回同一进度。显式停机独立确认，受理不冒充离线。重连不接受旧授权和迟到事件。其他平台使用各自原生窗口操作，组合输入与 Esc 不误提交或关窗。 正常复制回读一致，独占或失焦时哨兵和序号不变且无成功提示。解除占用后仅在重新点击时恢复。
  - Windows 可操作的系统交互、关窗连续性和失权重连不因其他平台或设备缺席而后置。系统输入结果与网页合成事件分列。

### IVS-012 真实远端配对与受限身份

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。按 Windows 双进程指南的独立客户端与本人授权步骤，在隔离环境从远程关闭开始，使用同版真实节点、Vue 生产版和独立客户端。设备所有者现场核对模式、分组指纹和权限后明确批准或拒绝。分组验证会话客户端和仅通知角色、授权降级、共享实时订阅、附件、网络中断、旧游标、重新授权、撤销和关闭远程。另让本机已有任务在此期间持续运行。对照 `m4_desktop_multinode_and_remote_mode` 的旧代退订回归，在受控断网后记录真实重连代次，核对 IVW-004 的上行实参和下行事件归属，比较 C1 迟到退订与 C2 正常订阅、退订在原生连接池及对端的实际结果。
  - **整合**　按原生多节点、远程网关和 TLS 测试入口，使用隔离测试设备身份和现行准入执行可控的加密传输、权限改变、重新连接和迟到事件顺序。逐方向核对真实前端、连接池和节点的请求、订阅、批准来源、拒绝次数及下行。另在获准的隔离合成节点上，按 VNOD-003 分别主动断开、重连与确认移除。逐步检查真实连接池和同一桌面数据根的保存记录，主动断开和确认移除后分别同根重开并读取保存的节点目录。另由合成对端独立核对原信任登记和会话。留存存在性、身份匹配、计数与授权范围的脱敏结果，不记录标识、配置或密钥。　**发布**　另用独立真实设备与本人现场授权完成上述全程。
- 预期结果：真实远程连接经既有握手与许可，批准后权限来自受信快照。仅通知身份无会话正文、附件或审批权限。切换、撤权后旧订阅和迟到响应失效，同节点有效订阅按已应用位置恢复，其他节点任务连续。不得预写信任或以模拟批准替代本人核对。原生回归中直送连接池的 C1 退订被拒，真实窗口即使提前拦下旧退订，也须证明 C2 未收到。C2 能收到目标事件并按需停止，其他连接保持。原生回归、真实窗口与浏览器替身证据分列。主动断开只关闭原连接，桌面仍保存该节点，允许手动重连。确认移除后同根不再列出该记录。两种操作均不撤销对端信任、不删除远端会话，不改变其他登记。不得仅凭页面消失、连接关闭或没有观察到撤销请求推定持久状态。
  - 能在本地完成的授权边界和断网恢复必须取证。两类身份不得互相代签。缺少现场授权时保留真实配对未验，不能擅自批准。

### IVS-013 Windows 默认安装包构建和来源回读

- 用例级别：L6
- 操作步骤：按 NPKG-009 和安装指南在干净 Windows x64 检出执行 `npm run package:windows -- --out <新目录>`，独立留存摘要，再执行 `npm run check:package:windows -- --out <同目录> --scratch <另一新目录> --sha256 <摘要>`。输出均在工作树外。核对被取用的提交、构建清单、两程序和资源身份。按指南复核摘要不符、文件缺失和来源不符的隔离样本。
  - **整合**　运行 `node --test testing/ci/windows/workbench.test.mjs`。默认入口用独立全新目录 A、B 分别构建，需要样本时加 `--samples`。对 A 的核验另加 `--repeat <B> --repeat-sha256 <B 的独立摘要>`。逐一回读 `pair.json`、`assembly.json`、相邻清单、`checked.json`、安装表、嵌入库、CAB 成员与程序架构。在本次 Vite 构建时把正式模块图及全部输出文件的相对路径、摘要保存在网页目录外，与组包记录关联。将本次 `dist/web` 的 HTML、JS、CSS、图标和异步块等完整文件集及原始字节与构建记录、Cargo 实际依赖文件列出的资源路径和嵌入产物核对，逐项确认位于同一正式根。另在独立样本中，利用两图共用 HTML 的条件，在 Vite 生成正式记录后、组包首次取证前，把同一正式输出根的内容换成预览资源，核对首次组包的来源判定。再分别混入旧图或预览、指向同名异根、增删或替换文件、错配程序与构建记录、使用旧清单或撤销的 `--vue-candidate` 参数。保留未改动的正例。
- 预期结果：构建和核验均不接受选包开关。干净提交的普通构建只嵌入本次 `dist/web` 全部资源，无预览、旧入口、候选备份或运行时配置覆写。逐文件来源、依赖闭包、摘要与解包字节相符。即使 HTML 入口和目录都匹配，首次取证前换入预览内容也必须由独立的正式构建记录检出，禁止用已更换的网页生成自证清单。来源不符、混装、遗漏、增件、错摘要或旧包均在指定阶段被拒绝，不能运行拒绝样本。两次构建各有独立身份记录，差异按 NPKG-009 明确归因。
  - 将核验后与解包原始字节一致的普通 `auri.exe` 和 `auri-desktop.exe` 置于同一干净目录，仅用该对程序执行冷启、真实业务交互、关闭和热附着。程序身份、窗口资源、握手和任务连续性与本次制品相符。禁止混入观察程序。安装服务的实装、升级、修复、还原和卸载按 IVS-014、015 另验。

### IVS-014 Windows 实装与 Vue 入口辨认

- 用例级别：L6
- 操作步骤：**发布**　按 IVS-013 核实实际交付的 Vue 安装包来源、程序与资源摘要。仅在可还原且未预装的授权 Windows x64 隔离机按 NPKG-010 和安装指南实际安装，从登记的快捷方式启动，核实进程、资源与握手，活跃时关窗重开。
- 预期结果：**发布**　一次安装后两程序同目录，实际加载 Vue，身份、资源、重开进度和数据均与受核实制品匹配。不替换包内文件，不据网页、解包或独立可执行程序宣称已安装。缺少实际交付包或实装环境时保留未验证，不得据此声明已安装或可发布。

### IVS-015 Windows 安装服务维护与恢复

- 用例级别：L6
- 操作步骤：**发布**　在独立可还原快照按 NPKG-011～013 和安装指南逐项执行活跃任务期间升级、修复、卸载和维护期间启动。另用指南的专门故障包测移除旧版前后中断、事务回滚与接手、恢复登记清理失败，再用普通包验证正常升级、卸载和重装。逐次核实安装服务返回值、两程序摘要、进程、节点身份、配置和合法数据。
- 预期结果：**发布**　不强停任务，不静默混版，不在维护未完成时启动不一致组合。失败保留或恢复可用旧组合，恢复状态可核实。正常升级、卸载与重装保护身份、数据和配置。按实测包种类分别报告，故障模型与实际安装服务不得互代。

### IVS-016 Vue 首次使用与同版重开

- 用例级别：L6
- 操作步骤：**整合**　在 Windows 核实 IVS-009 同一受测提交的 Vue 正式桌面与独立节点。用 `Fresh` 模式从全新合成根和空白 WebView2 配置启动真实窗口。`fresh` 阶段核对初始状态，明确创建本机会话、发送合成消息并等待终态，设置阅读宽度和普通侧栏视图，核对成功创建后记录的本机最近目录。有序关闭窗口并停止节点，确认进程退出、锁可重获。`reopen` 阶段用原根、原配置和同一对程序重开。
  - 按[验证指南](../../guides/vue-workbench.md)另用 `Paste` 观察制品和不计费的受控驱动，保留原节点与驱动运行时的关窗、热附着和新图发送检查。三份合成附件均已转正后，核实历史及正式引用，有序关闭桌面并停止节点，确认两进程退出、锁可重获。
  - 原进程均已退出后，测试侧仅在隔离合成根只读查询展示库，按原根会话核对 `session_blob_refs JOIN blobs USING (root_session_id, blob_id)`。将三项正式引用与原发送记录和已知合成输入的长度、摘要逐件对应，确认每件仅有一项正式引用。关闭只读连接。
  - 用同一对已核验的 `Paste` 桌面和节点程序、原配置和原根冷启动，核实节点取锁、身份及权限，从实际恢复的历史确认打开的是原会话。通过隔离测试输入仅向受控 WebView2 主窗传入已核验的本机附件 ID，按原权限经正式 `auriga-blob` 旁路逐件读取并与合成输入逐字节比对。两进程再次有序退出后，按相同只读查询复核引用归属及数量。历史正文不提供附件 ID，禁止猜测历史字段、让 WebView 直接访问数据库或修改协议及生产程序。
  - 两组分别核实制品和输入，逐次核对程序摘要、进程、实际界面、节点与原生会话身份、权限、历史条目及下行调用次数。停机后另用 `FreshScope` 和 `PasteScope` 在隔离副本演练恢复，控制库备份与匹配的展示库、附件分开核验。
- 预期结果：首次使用无既有会话和最近目录，偏好采用默认值。原根重开后身份、权限和会话归属保持一致，历史无丢失或重复，三类偏好恢复为已确认值。启动和重开不隐式创建、重发、执行任务或回写配置。
  - `Paste` 冷启动后每份附件均按原权限可读，内容与发送时的合成输入逐字节一致，正式引用的归属和数量不变。重开及读取无重复上传、自动重发、隐式执行或新增业务写入。热附着、直读本地文件或离线副本均不能代替原根冷启动后的实际读取。观察制品结果与普通桌面、实装验证分列。
  - 副本恢复后双库完整，历史、附件正式引用和实际读取的字节与对应源一致，源文件未变。无原密钥的恢复根按[宿主备份规则](../../../openspec/specs/host-daemon/spec.md)轮换节点身份，不继承旧设备授权。只核对备份结构或偏好文件摘要不能证明恢复成功。安装服务事务恢复按 IVS-015 另验。
