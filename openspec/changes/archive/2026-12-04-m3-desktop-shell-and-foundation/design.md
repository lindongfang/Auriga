# Design

## Context

本变更对应路线图 Milestone 3 的首个正式切片（M3-1），需求动机与范围约束见 `proposal.md`。

当前仓库基线（已合入 `main` 提交 `9c5d7c01`）：
1. **无头控制面已完备（M1 + M2-1/2/3）**：`auriga-platform`、`auriga-contract`、`auriga-harness-driver`、`auriga-transcript`、`auriga-control-plane`、`auriga-remote-gateway` 与 `auriga-host` 7-Crate 架构及 `workspace_dependency_rules.rs` 已闭环验收。
2. **S1 三平台原型证据已沉淀（`docs/s1-tauri-topology-evidence.md`）**：
   - 确立 M3 首选拓扑为 **「单一独立 `auri daemon` + 桌面自动拉起并经 `AttachedOwnerPipe` 附着」**，暂缓移除 `InProcessHost` 备选；
   - 锁定三平台 WebView 主窗口 `Origin`：Windows `http://tauri.localhost`、Linux `WebKitGTK` `tauri://localhost`、macOS `WKWebView` `tauri://localhost`；
   - 锁定 Linux 冷启动超时根因：`HeadlessHost::start` 在 `LocalOwnerListener::bind` 之前同步执行 `capture_login_shell_env`（约 `323ms` 至 `>1000ms`），阻塞了桌面冷启动 1 秒附着窗口；
   - 揭示 Tauri v2 依赖图引入了 4 个构建期 `MPL-2.0` 包（`cssparser`、`cssparser-macros`、`dtoa-short`、`selectors`）、`Zlib`（`foldhash`）、`Apache-2.0 WITH LLVM-exception`（`target-lexicon`）以及通过 `dirs-sys` 传递引入的运行时 `MPL-2.0` 包 `option-ext`。
3. **前端工作区当前基线约束**：`clients/package.json` 当前锁定 `typescript@7.0.2`（无 JS 编译器 API），`clients/apps/desktop-workbench/tsconfig.json` 将 `main.ts` 编译至 `dist/main.js` 供 `clients/tests/workspace-boundaries.test.mjs` 消费；尚未引入 SolidJS、`@kobalte/core`、`eslint-plugin-solid`、Vite 或 Playwright。

## Goals / Non-Goals

**Goals:**
- 将 S1 验证过的对端可执行文件路径查询、共享删除只读打开、桌面 `LocalOwner` 准入与 `auriga-blob` 协议产品化；
- 修复 `auri daemon` 冷启动监听阻塞（先绑定本机 Owner 通道，后台异步预热登录 Shell 环境并支持 `ControlPlaneApp::host_doctor` 与 `HarnessPort` 异步按需收敛及停机回收）；
- 通过 `crates/host` 可选特性 `desktop-shell` 交付正式 `auri-desktop` Tauri v2 桌面壳，实现无头 CLI 零 GUI 依赖与 `AttachedOwnerPipe` 自动拉起附着（保留 `InProcessHost` 备选）；
- 提供严格 CSP、最小 `capabilities`、三平台 `auriga-blob` 下行只读协议（对齐 `auriga-transcript` 两级分片规则与魔数 MIME 安全判定）、经 `TrustGate` 与 `ControlPlaneApp` 鉴权的专用本机 `Blob` 上行旁路及 Tauri IPC 协议帧桥接；
- 落地 A 方案守住全部桌面目标运行时零 `MPL-2.0`，升级 `deny.toml` 与 `workspace_dependency_rules.rs`，清理移除 `spikes/s1-tauri-prototype`、`.github/workflows/s1-tauri-probe.yml` 与 `s1-topology-probe` 实验特性；
- 在 `clients/` 落地 TS 5.x 兼容工具链（SolidJS + `@kobalte/core` + `eslint-plugin-solid` + Vitest + Playwright Blink/WebKit 双内核 + Vite 隔离 `dist/web` 输出）、五道样式防线基础与最小可运行桌面冒烟壳，并升级 `.github/workflows/ci.yml` 与根 `package.json`。

**Non-Goals:**
- 不在本变更实现 `@auriga/contract-client` 的完整 `CursorStream` 恢复状态机或 M3-2 多栏时间线业务 UI；
- 不在本变更实现 M3-3 的外部原生会话、`RawInspector`、备份向导与真实 Codex/Pi 联合验收；
- 不在本变更实现 Milestone 4 的设备密钥环/TPM、`p256`、WSS/TLS 与远程多节点，也不移除 `InProcessHost` 备选。

## Decisions

### 1. 宿主包特性隔离、二进制入口与桌面拓扑保留
- **决策**：维持 7-Crate Cargo Workspace 结构不变，在 `crates/host/Cargo.toml` 新增可选特性 `desktop-shell = ["dep:tauri", "dep:tauri-build"]`（默认不启用），将 `tauri`（`default-features = false`，仅启用平台所需最小特征如 `wry`、`custom-protocol`，Linux 按需启用 `x11`）与 `tauri-build`（`build-dependencies`，`optional = true`）隔离在该特性下；`crates/host/build.rs` 仅在 `#[cfg(feature = "desktop-shell")]` 下执行 `tauri_build::try_build`；新增独立二进制入口 `[[bin]] name = "auri-desktop"` 声明 `required-features = ["desktop-shell"]`。
- **理由**：保持无头服务器与 `auri` CLI 二进制完全零 `libwebkit2gtk` / `GTK` 动态链接依赖及零前端产物耦合，同时与 `auriga-host` 共享运行时装配逻辑与 `InProcessHost` 备选通道。
- **拓扑规则与 `auri-desktop` CLI 参数边界**：
  - 将 `AttachedOwnerPipe` 自动拉起/退避附着、断连重试与关闭守卫封装为 `auriga_host::desktop` 公共库模块（由 `auri-desktop` 与集成测试复用）；
  - `auri-desktop` 支持 `--data-dir <PATH>` 与 `--log-dir <PATH>` 隔离参数（未指定时回退 `HostPaths::resolve_default()`，测试一律传随机临时目录），以及用于 `ubuntu-latest` `xvfb-run` 与 `DESK-002` / `DESK-003` 真实窗口生命周期验证的受控只读自检标志（例如 `--smoke-exit-after-ready`，仅在页面完成 `desktop_bootstrap_state` 交互就绪汇报后优雅退出窗口循环，**绝不放宽 `TrustGate`、CSP 或 `Origin` 安全规则**）；
  - 默认执行 `AttachedOwnerPipe`（探测 `LocalOwnerEndpoint::for_data_dir` → 若未存活则拉起同目录 `auri daemon start --foreground` → 在有界指数退避窗口 `50ms..1000ms` 连通并完成 `Hello(ClientKind::LocalWorkbench)` 握手）；`InProcessHost` 通道接口与测试入口原样保留至 M3 全量完成并补齐 S1 复验指标后再评估去留（同步更新 `crates/host/src/lib.rs` 过期注释）。

### 2. `auri daemon` 冷启动去阻塞：先绑定监听，后台异步预热 `LoginEnvSnapshot`
- **决策**：重构 `auriga-platform` 登录环境采集原语、`crates/control-plane` 异步 `doctor` 探针与 `crates/host` 启动/驱动顺序：
  1. `auriga_platform::env` 新增受宿主进程树与取消信号托管的采集入口（`capture_login_shell_env_managed(shell, timeout, registry, cancel)`），使阻塞或耗时较长的登录 Shell 子进程纳入 `HeadlessHost.process_registry` 并在宿主停机时立即终止回收，绝不逃逸五步停机；
  2. `HeadlessHost::start` 构造共享 `LoginEnvProvider`（内部封装 `Arc<tokio::sync::OnceCell<LoginEnvSnapshot>>` + 共享初始化任务），将预热任务挂入 `HeadlessHost::bg_tasks`（绑定 `shutdown_token`），随即完成 `DirectoryLock`、存储、`TrustGate` 初始化并**立即调用 `LocalOwnerListener::bind` 开始受理本机 Owner 通道连接**；
  3. **修正 `HostDoctorSummary` 与 `HarnessPort` 异步路径**：
     - 将 `crates/control-plane/src/app/mod.rs` 中的 `doctor_probe` 升级为异步回调（返回 `BoxFuture<'_, HostDoctorSummary>`）或专用异步诊断端口，`ControlPlaneApp::host_doctor` 在异步上下文 `.await` `LoginEnvProvider`（带既有 `3s` 有界超时）后返回最新 `HostDoctorSummary.path_entries_count`（`HostStatusSnapshot` 保持不变，不含 `env_path_count`）；
     - 将 `HostHarnessAdapter` 中 `start_session`、`resume_session`、`list_external_sessions`、`preview_external_session`、`delete_native_session` 的环境配置构造移入 `Box::pin(async move { ... })`，首次需要时异步 `.await` `LoginEnvProvider::get_or_capture()`（若预热超时或失败则回退 `LoginEnvSnapshot::from_filtered_map`）；保留 `HostHarnessAdapter::with_env_and_timeout` 同步构造供既有测试零破坏复用。

### 3. 三平台对端可执行文件路径核验与 `TrustGate` 准入契约
- **平台原语（`auriga-platform`）与分片路径辅助（`auriga-transcript`）**：
  - 在 `crates/platform/src/ipc.rs` 正式公开 `resolve_peer_executable_path(pid: u32) -> Result<PathBuf, PlatformError>`（Windows `OpenProcess` + `QueryFullProcessImageNameW`、Linux `/proc/{pid}/exe`、macOS `libc::proc_pidpath`，统一经 `canonicalize_workspace_path` 规范化）；
  - 在 `crates/platform/src/fs.rs`（或 `ipc.rs`）正式公开 `open_readonly_share_delete(path: &Path) -> io::Result<File>`（Windows `FILE_SHARE_READ | FILE_SHARE_DELETE`，Unix 只读打开）；
  - 在 `crates/transcript/src/blob.rs`（`lib.rs` 导出）公开只读路径辅助 `pub fn blob_file_path(blobs_dir: &Path, blob_id: &str) -> Result<PathBuf, TranscriptError>`，与内部存储共享单一真源校验（`16..=64` 位 `[a-z0-9-]`，拒 `.` / `/` / `\`）与两级分片规则 `blobs_dir/<blob_id[..2]>/<blob_id>`。
- **控制面契约（`auriga-control-plane::domain::trust`）**：
  - 移除 `#[cfg(feature = "s1-topology-probe")] LocalPeerEvidence::S1VerifiedDesktop`；
  - 新增正式枚举变体 `LocalPeerEvidence::VerifiedDesktopPeer { user: OsUserId, peer_executable: PathBuf }`，并在 `ApprovalSourceChannel` 区分 `InProcess` 与 `LocalOwnerIpc`（同步确认对应字符串/存储映射一致性）；
  - `TrustGate` 持有 `trusted_desktop_executables: Vec<PathBuf>`，由 `TrustGate::admit_local` 统一执行规范化路径精确匹配与 `hello.client_kind == ClientKind::LocalWorkbench` 交叉校验：匹配且自报 `LocalWorkbench` 时授予 `LocalOwner`；不匹配、白名单为空或自报 `LocalAdminCli`（且 `user == owner`）时**自动降级授予 `LocalAdmin`**；受管子进程树在 `LocalOwnerListener::accept` 阶段直接拒绝；
  - 守护进程生产默认受托白名单先对 `std::env::current_exe()` 调用 `canonicalize_workspace_path` 解析软链后查找同目录 `auri-desktop`（Windows `auri-desktop.exe`、macOS/Linux 同级 `auri-desktop` 或 `.app` 规范入口）；不存在时白名单为空；严禁环境变量覆盖白名单，受控测试仅通过 `HeadlessHostConfig` Rust API 字段注入。

### 4. `auriga-blob` 下行只读协议、Tauri IPC 桥接与经 `TrustGate` 鉴权的本机上行 `Blob` 旁路
- **下行 `auriga-blob` 安全契约（`crates/host/src/desktop/blob_protocol.rs`）**：
  - 精确主窗口 `Origin` 白名单：Windows 为 `http://tauri.localhost`，Linux / macOS 为 `tauri://localhost`；
  - 前置拦截：仅允许 `GET`（其余返回 `405`），必须为 `webview_label() == "main"` 且请求头存在单一 `Origin` 且精确等于当前平台主窗口 `Origin`（缺失、多值或不匹配立即返回 `403`，不返回 `Access-Control-Allow-Origin` 与文件内容）；
  - 路径校验与两级分片读取：剥离前导 `/` 后调用 `auriga_transcript::blob_file_path(&blobs_dir, raw_id)`（任何带 `.`、`..`、`/`、`\` 的非法路径如 `evil.svg` / `../secret` 在触及磁盘前直接返回 `400`/`403`/`404` 拒绝）；合法分片使用 `open_readonly_share_delete` 只读打开并支持 `Range: bytes=start-end`（单响应硬上限 `2 MiB`，无 `Range` 超限返回 `413`，非法 `Range` 返回 `416` + `Content-Range: bytes */<len>`）；
  - 安全响应头：固定返回 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`、`Access-Control-Allow-Origin: <MAIN_ORIGIN>`、`Vary: Origin`；
  - **无扩展名直读模式下的魔数 MIME 判定**：读取文件前 `64 B` 魔数头，仅对可验证的安全位图魔数（PNG `\x89PNG\r\n\x1a\n`、JPEG `\xFF\xD8\xFF`、GIF `GIF87a`/`GIF89a`、WebP `RIFF....WEBP`）放行对应 `image/*`；**其他所有内容（包括 `<svg` / `<html` / `<?xml` 等文本载荷及未知二进制）一律强制降级为 `text/plain; charset=utf-8`（合法 UTF-8）或 `application/octet-stream`**。
- **本机临时附件上行旁路（严格遵守 `TrustGate` 准入与 `SessionWriteToken`）**：
  - 在 `auri daemon` 与 `auri-desktop` 之间新增专用短路径本机旁路通道 `LocalBlobIngressEndpoint`：基于 `LocalOwnerEndpoint::from_tag(&format!("b-{hash:016x}"))` 派生（总长 `18 <= 24` 字符，防止 `.take(24)` 截断碰撞），并在 `HeadlessHost::shutdown` 第 1~2 步中随监听线程同步唤醒、`join` 与清理 UDS 文件；
  - **强制鉴权闭环（严禁客户端自报 `ownerClientId`）**：旁路连接受理时经 `LocalOwnerListener` 拒绝受管进程树并采集 `os_user_id` 与 `resolve_peer_executable_path(peer.pid)`，**必须调用 `TrustGate::admit_local(&HelloFrame::current(ClientKind::LocalWorkbench), &VerifiedDesktopPeer { .. })` 签发 `ConnectionGrant` 并提取 `grant.write_token()`**——未获 `LocalOwner` 授权或无 `SessionWriteToken` 时在读取任意正文前立即断开；随后的租约暂存必须通过 `ControlPlaneApp::stage_ephemeral_blob(&grant, write_token, ...)` 执行，租约归属由权威 `grant.client_id()`（`"local:owner"`）确定，彻底忽略客户端上报的任何客户端标识；
  - **内存与超时硬边界**：对头部与正文流实施 `read_with_timeout`（如 `5s` 读超时）；在分配任何切片前先读固定 4 字节长度头并校验元数据长度 `<= 4096 B`、解码 JSON 元数据校验 `blobId`（复用 `validate_blob_id`）、`mediaType` 与 `byteLen <= 16 MiB`；释放租约走现有控制帧 `BlobLeaseRelease`。
- **Tauri IPC 桥接与最小 `capabilities/main.json`**：
  - `capabilities/main.json` 限定 `windows: ["main"]`，仅授予最小核心事件/窗口权限（如 `core:event:allow-listen`、`core:event:allow-unlisten`）及显式注册的本应用命令：`desktop_bootstrap_state`、`desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard`、`desktop_pick_directory`；
  - 封闭 CSP 禁止 `unsafe-inline` / `unsafe-eval` / 外部脚本 / 外部 `connect-src`，`.on_navigation` 与 `.on_new_window` 仅放行平台本地主源。

### 5. 供应链合规 A 方案（零运行时 `MPL-2.0`）与 `frontendDist` / CI 一致性
- **A 方案供应链隔离**：
  1. 首先尝试裁剪 `tauri` 最小特性消除 `dirs-sys`；若仍通过 `tauri-utils` / `wry` 引入，则将保留原 `MIT / Apache-2.0` 许可声明并以 `std::env::var_os` 替换 `option-ext` 的最小补丁迁入工作区 `patches/dirs-sys/`，在根 `Cargo.toml` 声明 `[patch.crates-io] dirs-sys = { path = "patches/dirs-sys" }`；
  2. 根 `deny.toml` 放行 `"Zlib"` 与 `"Apache-2.0 WITH LLVM-exception"`，仅对 4 个构建期包添加 `MPL-2.0` 版本例外，补充锁定 `Cargo.lock` 所需的 Tauri 多版本 `skip`；
  3. `crates/host/tests/workspace_dependency_rules.rs` 对 6 大桌面目标三元组在 `--features desktop-shell` 下运行 `cargo tree --locked --offline --target <triple> --edges normal,no-proc-macro`，强制断言运行时正常非宏依赖闭包零 `option-ext` 与零构建期 `MPL-2.0` 包。
- **消除 `tsc`、`vite build` 与 `tauri-build` 编译冲突**：
  - 根 `package.json` 的 `check:rust` 前置（或确保）先有已构建的 `frontendDist`（例如将 `check:rust` 调整为 `npm run build:web && cargo fmt --all --check && cargo clippy ...` 或在 `ci.yml` `rust-unix` 安装 Node 并执行 `npm ci --prefix clients && npm run build:web`），使任何干净环境下运行 `npm run check` / `npm run check:rust` 都能满足 `tauri::generate_context!()` 编译期检查；
  - `clients/apps/desktop-workbench/vite.config.ts` 固定 `build.outDir = "dist/web"` 且 `emptyOutDir = true`（自动命中 `.gitignore` 的 `**/dist/`），`tauri.conf.json` `build.frontendDist` 指向 `../../clients/apps/desktop-workbench/dist/web`；
  - 保留 `clients/apps/desktop-workbench/src/main.ts` 为纯 TS 导出模块供 `tsc --build` 发射 `dist/main.js`（维持 `workspace-boundaries.test.mjs` 兼容），SolidJS + TSX 入口（`src/app.tsx` + `index.html`）由 `tsconfig.json`（含 `"jsx": "preserve"`, `"jsxImportSource": "solid-js"`, `"noEmit": true` 或独立 `tsconfig.typecheck.json`）做静态检查并交由 `vite build` 打包至 `dist/web/`；`clients/package.json` 的 `check` 与 `build` 均触发 `vite build`。
- **S1 清理**：删除 `spikes/s1-tauri-prototype/`、`.github/workflows/s1-tauri-probe.yml`、`crates/platform/src/s1_topology*`、各 Crate `s1-topology-probe` 特性及 `auri --s1-desktop-exe`；在 `WP5` 同步移除 `docs/dependencies.md` 第 40 行的 S1 相对链接，登记 **ADR-0019** 并更新 `docs/roadmap.md`。

### 6. 前端工程基座、TS 5.x 兼容与双内核门禁
- **依赖与兼容对齐**：`clients/package.json` 将 `typescript` 从 `7.0.2` 调整为 `5.x` 稳定版本（如 `^5.8.3` 并锁定 `clients/package.json` / `clients/package-lock.json`），确保 `@typescript-eslint/parser`、`eslint-plugin-solid` 与 `vite-plugin-solid` 正常加载 TypeScript Compiler API；引入 `solid-js`、`@kobalte/core`、`@tauri-apps/api`、`vite`、`vite-plugin-solid`、`eslint`、`eslint-plugin-solid`、`vitest`、`@playwright/test`（`chromium` + `webkit`）。
- **静态门禁与五道样式防线**：配置 ESLint 9 flat config（`solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml` 设为 `error`），与 `clients/tests/security-boundaries.test.mjs` 共同纳入 `npm run check:web`；完善 `tokens.css` / `reset.css`（`appearance: none`、`scrollbar-width: thin`、`overscroll-behavior: none`、`user-select: none`/`.selectable-content`、三层 Token、`<html data-platform="tauri-windows | tauri-macos | tauri-linux">` 安全区、`100dvh` 与 `.scroll-region`）并实现 SolidJS + Kobalte 最小可交互冒烟壳；Playwright 配置同时启用 `chromium` + `webkit` 验证安全区变量、Kobalte 弹出层、`.scroll-region` 零溢出与聚焦稳定性。

### 7. 三平台 CI 升级（`.github/workflows/ci.yml`）
- `product`（`windows-latest`）：`npm ci`、`npm ci --prefix clients`、安装/复用 Playwright 浏览器后执行 `npm run check:web`（含 `vite build` 与双内核）与 `npm run check:rust`；
- `rust-unix`（`ubuntu-latest`、`macos-latest`）：配置 Node.js 并执行 `npm ci --prefix clients && npm run build:web` 准备 `frontendDist`；`ubuntu-latest` 安装 `libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libxdo-dev`、`xvfb`；三平台运行 `--all-features` Clippy/Tests 与默认无头 `auri` 零 GUI 依赖检查，`ubuntu-latest` 追加 `xvfb-run` 执行受控 `auri-desktop --smoke-exit-after-ready` 探针。

## Risks / Trade-offs

- **[Risk] 仅 Windows 物理机，缺乏 macOS / Linux 物理屏幕视觉与商业签名链** → **缓解**：Windows 本地运行 Playwright `chromium` + `webkit` 双内核，CI `ubuntu-latest`（`xvfb-run`）与 `macos-latest` 运行真实编译、路径核验、依赖隔离与受控探针；纯真机视觉或正式签名链按规程在 `plan.md` 记为 `not-run` 并明确标注受限条件。
- **[Risk] `LoginEnvSnapshot` 异步预热与关停竞争** → **缓解**：进程组纳入 `HeadlessHost.process_registry`、任务句柄纳入 `bg_tasks` 联动 `shutdown_token`，五步停机确定性终止采样进程。
- **[Risk] `typescript` 降回 5.x 影响现有 `clients/tsconfig.base.json` 配置项** → **缓解**：在 `WP4` 迁移后立即执行全量 `tsc --build`、`tests/contract-types.test.ts` 负向 `@ts-expect-error` 检查与 `security-boundaries.test.mjs`，确保所有严格选项（`exactOptionalPropertyTypes`、`noUncheckedIndexedAccess`、`verbatimModuleSyntax`）全部兼容通过。

## Migration Plan

1. 按 `WP1 → WP2 → WP4 → WP3 → WP5` 顺序在功能分支推进：先打通 `platform`/`transcript`/`control-plane` 与 `clients/`（含 `dist/web/` 构建），再落地 `crates/host` 桌面壳与根 `package.json`/`deny.toml`，最后清理 S1 残留并升级 CI 与文档。
2. 无数据库 Schema 变更（`control.db` v4、`transcript.db` v2 保持不变）。
