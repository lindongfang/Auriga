# Design

## Context

- 需求动机、成功判据（`SC1`~`SC6`）与非目标边界见 [proposal.md](proposal.md)，能力增量见 [desktop-shell/spec.md](specs/desktop-shell/spec.md) 与 [desktop-workbench/spec.md](specs/desktop-workbench/spec.md)。
- **工程基线**：
  - 后端 7-Crate 与控制面 17 类强类型指令已全部落地（`crates/control-plane/src/app/mod.rs`、`crates/contract/src/lib.rs`），其中 `host_status`、`host_doctor`、`host_shutdown`、`host_backup_create`、`external_sessions_list`、`external_session_preview`、`external_session_prompt` 已完备并受 `TrustGate` 能力令牌与 `TwoTierIdempotencyService` 保护。
  - M3-1 与 M3-2 已落地 `auri-desktop`、`AttachedOwnerClient`、`DesktopEventEmitter`、`forward_server_frame_to_main`、`desktop_stage_ephemeral_blob`（`InvokeBody::Raw`）、`TauriFrameTransport`、`DesktopWorkbenchApp`、`@kobalte/core` `ConfirmDialog`/`SelectField`、`security-boundaries.test.mjs` 与 Playwright Blink + WebKit 双内核框架。
  - **关键缺口**：`crates/host/src/bin/auri_desktop.rs` 当前在收到 `WindowEvent::CloseRequested` 时仅派发 `auriga://close-guard-active` 却**未调用 `api.prevent_close()`**，且缺少确认关窗命令与断连重连机制；前端工作台尚无外部原生会话面板、宿主运维/配置/诊断/备份向导面板、`RawInspector` 检查器、`local_admin` 兼容路由，以及桌面附着管道全链路与真实 Codex/Pi 联合验收探针。
- **平台与依赖约束**：
  - 全仓保持零新增 Rust/NPM 第三方依赖、零新增 Tauri 插件（不引入 `tauri-plugin-shell`/`fs`/`dialog`）、严禁在前端使用 `innerHTML` 或原生 `<select>`。
  - `clients/vitest.config.ts` 锁定 `environment: "node"` 且无 `jsdom`，纯 `.ts` 逻辑测试跑 Vitest Node，全部 `.tsx` 组件交互与防溢出回归跑 Playwright `chromium` + `webkit` 双内核。

## Goals / Non-Goals

**Goals:**
- 在 `crates/host` 落地可独立测试的 `DesktopCloseController` 与 `DesktopClientSlot` 抽象，严格绑定 `"main"` 窗口白名单与 `tauri-2.13.0` 原生 `api.prevent_close()` / `window.close()`，实现活跃任务关窗确认与安全受控重连。
- 在 `@auriga/desktop-workbench` 按 `styles → components → workbench` 单向分层落地外部原生会话面板、权限裁剪的宿主运维/预设配置/脱敏诊断/一致性备份与停机面板、受控 `RawInspector` 抽屉及生命周期关窗/断连前端闭环。
- 交付确定性 `AttachedOwnerPipe` 联合验收集成测试及独立 `#[ignore]` 真实 Codex / Pi L6 联合探针（缺失外部适配器/凭据时显式 `panic!` 拦截假阳性），并同步收口文档。

**Non-Goals:**
- 不修改 `crates/contract` 线协议或新增协议枚举/指令，不引入任何新的 `auriga-*` / `@auriga/*` 包。
- 不在桌面 WebView 开放替代 `auri backup restore` 的覆盖恢复按钮（严格遵守 `ADR-0016` 交互式终端真人确认红线）。
- 不实现 Milestone 4 的设备配对加密指纹验证、TPM/Keychain、WSS/TLS 远程接入或跨节点多连接树。

## Decisions

### §1 Rust 桌面壳关窗拦截、受控重连与最小权限白名单（WP1）

- **主窗口事件常量与断连状态查询（`crates/host/src/desktop/attached_pipe.rs`）**：
  - 冻结并导出 `CLOSE_GUARD_EVENT = "auriga://close-guard-active"` 与 `HOST_DISCONNECTED_EVENT = "auriga://host-disconnected"`。
  - 在 `AttachedOwnerClient` 新增公开只读方法 `pub fn is_disconnected(&self) -> bool { self.disconnected.load(Ordering::Acquire) }`。

- **公共可测关窗判定状态机 `DesktopCloseController`（`crates/host/src/desktop/attached_pipe.rs`）**：
  - 冻结枚举与结构体：
    ```rust
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum CloseRequestDecision {
        AllowClose,
        PreventAndWarn(CloseGuardSummary),
    }

    #[derive(Debug, Default)]
    pub struct DesktopCloseController {
        allow_close_once: AtomicBool,
    }
    ```
  - 行为不变量：
    1. `arm_allow_close_once(&self)` 置 `allow_close_once` 为 `true`。
    2. `evaluate_close_request(&self, client: &AttachedOwnerClient, timeout: Duration) -> CloseRequestDecision`：
       - 首先原子交换 `allow_close_once.swap(false, Ordering::AcqRel)`：若为 `true` → 返回 `AllowClose`；
       - 若 `client.is_disconnected()` → 返回 `AllowClose`（后台宿主失联/异常退出时绝不阻塞用户关窗）；
       - 调用 `client.query_close_guard(timeout)`：若 `Ok(summary)` 且 `summary.should_warn` → 返回 `PreventAndWarn(summary)`；若无活跃任务/审批或查询超时/失败 → 返回 `AllowClose`（避免通信死锁导致窗口永远无法关闭）。
  - 在 `auri_desktop.rs` `RunEvent::WindowEvent` 中：收到 `"main"` 窗口 `CloseRequested { api, .. }` 时，读取 `client_slot.current()` 调用 `close_ctrl.evaluate_close_request(&client, Duration::from_millis(300))`；若为 `PreventAndWarn(guard)` 则调用 `api.prevent_close()` 阻止立即关窗，并通过 `app_handle.emit_to(MAIN_WINDOW_LABEL, CLOSE_GUARD_EVENT, guard)` 通知前端弹窗。
  - `--smoke-exit-after-ready` 通过 `app_handle.exit(0)` 直接退出事件循环，不触发 `CloseRequested` 阻塞，保持 `DESK-002` / `DESK-003` 零退化。

- **并发安全的受控重连槽 `DesktopClientSlot`（`crates/host/src/desktop/attached_pipe.rs`）**：
  - 冻结结构体字段与并发守卫：
    - `attach_cfg: AttachedClientConfig`
    - `client: RwLock<Arc<AttachedOwnerClient>>`
    - `reconnect_lock: Mutex<()>`（串行化并发重连调用，避免同时多次重连产生孤立连接）
    - `frame_callback: Mutex<Option<ServerFrameCallback>>`（持久化主窗口 `TauriMainEmitter` 下行回调）
    - `on_disconnect: Option<DisconnectCallback>`（持久化 `auriga://host-disconnected` 通知回调）
  - 暴露接口：`new(config, initial_client, on_disconnect)`、`current(&self) -> Arc<AttachedOwnerClient>`、`attach_frame_callback_once(&self, cb: ServerFrameCallback)`、`reconnect(&self) -> Result<DesktopBootstrapState, String>`、`close_current(&self)`。
  - `reconnect()` 关键顺序不变量：
    1. 获取 `reconnect_lock`；
    2. 取出当前旧 `Arc<AttachedOwnerClient>` 并调用 `old.close_client()`（同时须在 `close_client()` 内同步将 `disconnected` 原子置 `true` 并写入默认断连说明，避免后续重连失败时留下“I/O 线程已停但 `connected == true`”的半死状态；绝不发送 `HostShutdown`）；
    3. 复制 `self.on_disconnect.clone()` 调用 `AttachedOwnerClient::connect_or_spawn(&self.attach_cfg, on_disconnect)`（其内部探测 `LocalOwnerEndpoint` / `host.lock`，仅在锁未被占用时后台拉起，**遇 `LockContention` 且通道不可达时绝不私自删锁并直接返回错误**）；
    4. 若 `self.frame_callback` 已存在，**在写入新槽位前**立即调用 `new_client.set_server_frame_callback(cb)`，保证重连初期 `inbound_frames` 单锁排空切直通零丢帧；
    5. 取 `self.client` 写锁替换新实例，返回 `Ok(new_client.bootstrap_state())`。
    - **幂等桥接与退场收尾**：将主窗口转发回调幂等标记收拢至 `DesktopClientSlot::attach_frame_callback_once`；`auri_desktop.rs` `RunEvent::Exit` 调用 `client_slot.close_current()`（而非仅持初始 client 引用）；若 `connect_or_spawn` 失败（如 `host.lock` 被占位），保持断开标记并在横幅展示可重试错误，不崩溃桌面进程。

- **新增受控 Tauri 命令与四处同步白名单清单（`crates/host`）**：
  - `desktop_confirm_close_window(window: WebviewWindow, state: State<'_, DesktopShellState>) -> Result<(), String>`：
    - 校验 `window.label() == MAIN_WINDOW_LABEL`（否则拒错）；
    - 调用 `state.close_ctrl.arm_allow_close_once()` 后触发 `window.close().map_err(|e| e.to_string())`；若 `window.close()` 意外返回 `Err`，立即在 `DesktopCloseController` 复位 `allow_close_once`（防止后续关闭被误放行）；不触碰后台宿主（仅关窗）。
  - `desktop_reconnect_host(app: AppHandle, window: WebviewWindow, state: State<'_, DesktopShellState>) -> Result<DesktopBootstrapState, String>`：
    - 校验 `window.label() == MAIN_WINDOW_LABEL`（否则拒错）；
    - 确保 `frame_callback` 已按主窗口 `TauriMainEmitter` 经 `attach_frame_callback_once` 注册并执行 `state.client_slot.reconnect()`，返回新 `DesktopBootstrapState` 供前端重建传输并跳过重复 `Hello`。
  - **四处同步安全清单（禁缺一处）**：
    1. `crates/host/build.rs`：`AppManifest::new().commands(&[...])` 新增 `"desktop_reconnect_host"` 与 `"desktop_confirm_close_window"`；
    2. `crates/host/permissions/autogenerated/`：通过 `cargo build -p auriga-host --features desktop-shell` 生成 `desktop_reconnect_host.toml` 与 `desktop_confirm_close_window.toml` 并提交入库；
    3. `crates/host/capabilities/main.json`：`permissions` 数组追加 `"allow-desktop-reconnect-host"` 与 `"allow-desktop-confirm-close-window"`；
    4. `crates/host/src/desktop/security.rs`：`validate_capabilities_json` 必填白名单列表同步要求这两项权限，并同时拦截 `shell:`、`fs:` 与 `dialog:`（新增 `|| perm.contains("dialog:")` 检查）及仅 `"main"` 窗口限制（同步修订 `DESK-004` 校验断言）。

### §2 前端权限裁剪、纯 TS 逻辑模型与 `DesktopBridgePort` 扩展（WP2）

- **不改契约真源与 `@auriga/contract-client`**：
  - `@auriga/contract-client` 已导出现有全部 17 类强类型指令载荷与响应（`ExternalSessionsListParams`/`Result`、`ExternalSessionPreviewParams`/`Result`、`ExternalSessionPromptParams`/`Result`、`HostDoctorSummary`、`HostBackupCreatedResult`、`EmptyCommandAck`、`HostStatusSnapshot` 等），本变更零改动 `crates/contract` 与 `@auriga/contract-client`。

- **三元权限裁剪逻辑（`clients/apps/desktop-workbench/src/workbench/workbench-store.ts` & `ops-helpers.ts`）**：
  - 冻结清晰分离的三类权限判定函数：
    - `canReadSessions(scope: AccessScope): boolean`：`scope === "local_owner" || scope === "remote_client"`
    - `canWriteSessions(scope: AccessScope): boolean`：`scope === "local_owner" || scope === "remote_client"`
    - `canManageHost(scope: AccessScope): boolean`：`scope === "local_owner" || scope === "local_admin"`
  - **初始化容错、权限订阅裁剪与 `local_admin` 兼容规则**：`local_admin` 连接持有管理令牌但不具备 `ClientReadToken`，`remote_notifier` 仅具备推送令牌。前端握手后：
    1. **仅当 `canReadSessions(scope) || canManageHost(scope)` 时**订阅 `WatchTopic::HostStatus`（并在 `canManageHost(scope)` 时主动拉取 `host_status`）；`remote_notifier` 不订阅 `host_status` 与 `sessions_summary`；
    2. 若 `!canReadSessions(scope)`（包括 `local_admin` 与 `remote_notifier`）→ **跳过 `session_list` 与 `sessions_summary` 订阅**（避免 `Unauthorized` 阻塞面板或弹出错误横幅）；
    3. 当 `grantedScope === "local_admin"` 时，工作台默认自动切换到“宿主运维”视图，但**必须在工作台公共/运维可见区继续渲染 `data-testid="readonly-scope-notice"`**（说明当前范围仅开放宿主运维、已禁用会话读写与审批），确保既直达运维又 100% 兼容既有 `WKBN-005`（`/?scope=local_admin`）断言；`remote_notifier` 保留 `readonly-scope-notice` 只读最小提示；
    4. **严格 `exactOptionalPropertyTypes` 构造规范**：调用 `external_sessions_list` / `external_session_prompt` 时，可选属性 `cursor`、`title`、`text` 无值一律显式传 `null` 或省略键，严禁传 `undefined`。

- **纯 ES2023 可测辅助模块（Vitest `environment: "node"` 直接覆盖）**：
  - **`src/components/timeline/inspector-helpers.ts`**：
    - `formatTimelineItemRawJson(item: ProjectedTimelineItem): string`：按稳定字段序将 `itemKey`、`anchorSeq`、`lastItemEventSeq`、`turnIndex`、`kind`、`isComplete`、`subagentSessionId`、`delegation`、`approvalCard`、`text` 规范化输出为带 `2` 空格缩进的纯文本 JSON（严禁输出 HTML 片段或可执行链接）；同时提供长载荷摘要与字段统计辅助。
  - **`src/workbench/ops-helpers.ts`**：
    - 常用工作区/Harness 预设项结构 `WorkspacePreset { id, label, workspacePath, harnessId }`：支持新增（去重/校验非空路径与 Harness ID）、删除与序列化持久化辅助（`loadWorkspacePresets(storage)` / `saveWorkspacePresets(storage, presets)` 注入轻量 `StoragePort` 接口，无 `window.localStorage` 时优雅降级为内存默认预设）；
    - `formatDoctorReportText(summary: HostDoctorSummary): string` 与 `validateDoctorRedaction(summary: HostDoctorSummary): readonly string[]`：验证诊断输出仅包含 `os`、`arch`、`dataDirOk`、`pathEntriesCount`、`keyringAvailable`，绝不含敏感键或异常空字段；
    - `validateBackupOutputPath(rawPath: string): { ok: true; cleanPath: string } | { ok: false; message: string }` 与 `buildTerminalRestoreCommand(bundlePath: string): string`（固定返回 `auri backup restore --input ${quoted}` 交互式终端恢复提示文案）。

- **`DesktopBridgePort`、非 Tauri 测试桥接契约与断连重连重建时序（`platform-port.ts`、`tauri-transport.ts`、`mock-transport.ts`）**：
  - `DesktopBridgePort` 新增 3 个成员（全前端仅 `platform-port.ts` 引用 `@tauri-apps/api`）：
    - `onCloseGuardActive(handler: (summary: CloseGuardSummary) => void): Promise<() => void>`（监听 `"auriga://close-guard-active"`）
    - `confirmCloseWindow(): Promise<void>`（Tauri 运行时 `invoke("desktop_confirm_close_window")`）
    - `reconnectHost(): Promise<DesktopBootstrapState>`（Tauri 运行时 `invoke("desktop_reconnect_host")`）
  - **跨工作包冻结非 Tauri 测试桥接契约（解决 `WP2 → WP3 → WP4` 对接与编译依赖）**：
    - `WP2` 在 `src/workbench/platform-port.ts` 导出公共接口 `NonTauriBridgeTestControl` 并扩展 `createDesktopBridgePort(getPlatform, testControl?)`：
      ```ts
      export interface NonTauriBridgeTestControl {
        readonly subscribeCloseGuard?: (handler: (summary: CloseGuardSummary) => void) => () => void;
        readonly subscribeHostDisconnected?: (handler: (reason: string) => void) => () => void;
        readonly onConfirmCloseWindow?: () => void | Promise<void>;
        readonly onReconnectHost?: () => Promise<DesktopBootstrapState>;
      }
      ```
      当 `!tauriRuntime` 时，`platform-port.ts` 若收到 `testControl` 则将 `onCloseGuardActive`、`onHostDisconnected`、`confirmCloseWindow`、`reconnectHost` 分别委托给 `testControl`（未传入时保留无害默认行为）；
    - `WP2` 同步扩展 `src/workbench/mock-transport.ts` 的 `MockHostTestHandle`，冻结如下公开测试方法：`triggerCloseGuardWarning(summary)`、`triggerHostDisconnect(reason)`、`setNextReconnectOutcome(outcome)`、`getConfirmCloseWindowCalls()`、`getReconnectHostCalls()`、`setExternalListUnsupported(flag)`、`createBridgeTestControl(): NonTauriBridgeTestControl` 及 **`createTransport(): FrameSessionTransport`**（复用同一 `mock` 闭包内共享 `RawFrameChannel` 状态，在 `onReconnectHost` 成功时清理旧订阅映射并保留 `sessions`、`commandCalls`、`confirmCloseWindowCalls`/`reconnectHostCalls` 计数与 `window.__aurigaMockHost` 引用），并一并迁移至 `WP2` `Write Scope` 先行落地以解除 `WP3` 编译期依赖；
    - `WP3` 在 `DesktopWorkbenchApp.tsx` 组件初始化顶层阶段按 `!isTauri()` 先创建唯一 `mock` 实例，再将 `mock?.host.createBridgeTestControl()` 传入 `createDesktopBridgePort(platform, ...)`（`bridge` 与 `mock` 同源初始化），使 `DesktopWorkbenchApp` 仅通过标准 `DesktopBridgePort` 消费生命周期事件而不自建旁路分支。
  - **断连重连前端严格时序（`DesktopWorkbenchApp.tsx` / `workbench-store.ts` / `tauri-transport.ts`）**：
    1. 点击“重新连接宿主”后，前端立即置 `reconnecting = true` 锁定按钮防重；
    2. 先停止旧 `activeStream`、取消 `unsubSessionsWatch` / `unsubHostWatch` 并 `dispose` 旧传输实例；调用 `store.resetForReconnect()`（保留 `selectedSessionId` 与常用预设以恢复原选中会话，清空过期 `statusBanner` 与旧断连标记）；
    3. 经 `bridge.reconnectHost()` 发起重连（Rust 侧替换 `AttachedOwnerClient` 或测试桩模拟成功/返回 `host.lock` 错误；若失败则还原断连提示、保留错误横幅并解锁按钮允许重试）；
    4. 重建新 `FrameSessionTransport` 并执行 `handshake()`（先挂监听再 `bootstrap()` 校 `connected === true`：Tauri 运行时走 `createTauriFrameTransport(bridge)`，非 Tauri 模式调用 `mock.host.createTransport()` 复用同一 `mock` 状态而不覆写 `window.__aurigaMockHost`）、更新 `store.setConnected(welcome.nodeId, welcome.grantedScope)`、按权限重建 `Watch` 订阅、并恢复拉取/重续当前 `selectedSessionId` 快照与 `CursorStream`。

### §3 外部原生会话面板、宿主运维界面与受控检查器（WP3）

- **严格单向导入结构**：
  - `src/components/RawInspectorDrawer.tsx`（仅依赖 `styles/` 与 `timeline/inspector-helpers.ts` / `@auriga/contract-client`）：只读模态/侧抽屉视图，使用纯文本 `<pre><code>{formattedJson()}</code></pre>` 渲染原始载荷，支持“关闭”与键盘 `Escape` 关闭（含唯一 `data-testid="raw-inspector-drawer"`），严禁 `innerHTML`。
  - `src/components/ExternalPreviewList.tsx`（仅依赖 `styles/` 与 `@auriga/contract-client`）：按 `ExternalPreviewItem[]`（`kind`、`text`、`isComplete`、`subagentSessionId`）以纯文本节点安全展示只读预览条目，危险协议与 `<script>` 载荷一概按纯文本输出。
  - `src/components/timeline/TimelineView.tsx`：向每条时间线项传递可选 `onInspectRaw?: (item: ProjectedTimelineItem) => void`（或在卡片操作栏渲染紧凑“原始载荷”按钮触发），保持既有 `TimelineView` 对只读引用复用的渲染优化不受破坏。
  - `src/workbench/ExternalSessionsPanel.tsx`（仅依赖 `styles/`、`components/`、`@auriga/contract-client` 与同层辅助）：提供工作区路径输入、常用预设快捷填充、Harness 选择（`@kobalte/core` `SelectField`：`codex`、`pi`、`__custom__`）、查询/下一页游标分页列表（标注 `registeredSessionId` 已登记徽标）、`CapabilityUnsupported` 友好降级提示框、`ExternalPreviewList` 预览区，以及在 `canWriteSessions` 时开放的“登记并打开”与“提交首条消息并打开”动作。
  - `src/workbench/HostOpsPanel.tsx`（仅依赖 `styles/`、`components/`、`@auriga/contract-client` 与 `ops-helpers.ts`）：在 `canManageHost(grantedScope)` 下渲染：
    1. **实时宿主状态卡片**：展示 `nodeId`、`productVersion`、`protocolVersion`、`activeSessions`、`remoteGatewayEnabled`；
    2. **常用工作区 & Harness 预设管理**：新增、删除与快速应用至新建会话/外部会话入口；
    3. **环境脱敏诊断（`host_doctor`）**：按钮触发并格式化展示 OS、架构、数据目录状态、`PATH` 条目计数与密钥环状态；
    4. **一致性备份向导（`host_backup_create`）**：输入目标封包路径、执行备份、展示返回 `outputPath`、`nodeId`、`identityFingerprint`、`controlSchemaVersion`、`controlDbSha256`、`byteLen`，并用高亮只读指令框说明需在交互式终端运行 `auri backup restore --input <PATH>`（不开放直接恢复按钮）；
    5. **停机控制（`host_shutdown`）**：点击“停止后台宿主”时先查询活跃守卫（若有可用）并通过 `@kobalte/core` `ConfirmDialog` 二次确认（明确告警若存在活跃任务/审批将被终止）。
  - `src/workbench/DesktopWorkbenchApp.tsx` 与 `src/styles/`：
    - 顶栏右侧/左侧增加主视图导航栏（`对话工作台`、`外部原生会话`（仅 `canReadSessions` 可见）、`宿主运维`（仅 `canManageHost` 可见））；
    - 全应用统一挂载“关窗活跃任务确认弹窗（`ConfirmDialog`）”、“宿主异常断开显式重连横幅”与 `RawInspectorDrawer`；
    - 全新 CSS 类均遵循 `tokens.css` 三层语义变量、实色分层、`@kobalte/core` 弹出菜单样式与 `.scroll-region`（`min-width: 0; min-height: 0; overflow: auto`），确保三平台 `--safe-*` 安全区与窄视口零溢出；`/?smoke=1` 维持 `DesktopSmokeApp` 零入侵。

### §4 双轨联合验收与门禁覆盖策略（WP4）

- **确定性全链路联合验收（`DESK-008` in `crates/host/tests/`）**：
  - 使用独立临时目录与 `mock_acp_harness`（注入 `AURIGA_MOCK_LOAD_UPDATE_COUNT` 等环境变量启用原生历史列表与非空重放预览）启动真实 `HeadlessHost`（开启桌面程序白名单校验）+ `AttachedOwnerClient::connect_or_spawn`，验证：
    1. 经桌面附着管道执行 `external_sessions_list` 与 `external_session_preview`：因宿主对 `control.db` 持有 `PRAGMA locking_mode = EXCLUSIVE`，运行期直接通过 `ControlStore` 接口/测试句柄核查零登记，并在宿主确定性停机释放独占锁后只读直查磁盘 `control.db` 与 `transcript.db` **零新增会话记录与历史条目**；
    2. 经同一桌面管道执行 `external_session_prompt` 自动登记并先挂载 `set_server_frame_callback` 实时接收增量至终态，再断线重连后经快照零进程回读一致；
    3. 经桌面管道执行 `host_doctor` 与 `host_backup_create`，用 `auriga_host::backup::verify_backup` 校验生成的备份封包完整性；
    4. `DesktopCloseController` 在存在未完结 `Run` 或审批时返回 `PreventAndWarn`，模拟确认调用 `arm_allow_close_once` 后返回 `AllowClose` 且后台 `HeadlessHost` 活跃 `Run` 不中断；再测强杀或停机断开后的 `DesktopClientSlot::reconnect()` 恢复及 `host.lock` 孤立占位拒绝删锁。
- **独立 `#[ignore]` 真实 Codex / Pi 桌面管道 L6 联合验收（`DESK-009` in `crates/host/tests/`）**：
  - 按 `README.md` 与 `openspec/config.yaml` 规范，与确定性测试完全隔离：两个独立 `#[ignore]` 用例（`desk_009_real_codex_attached_pipe_e2e` 与 `desk_009_real_pi_attached_pipe_e2e`）。
  - 用例体内第一行即显式断言对应环境变量（`AURIGA_CODEX_ACP_CMD` / `AURIGA_PI_ACP_CMD`）存在且可执行，**缺失即 `panic!` 防止 `return` 假阳性通过**；连接真实 `HeadlessHost` + `AttachedOwnerClient(LocalOwner)` 创建会话、提交无副作用提示词并实时通过推帧回调收集流式文本直至唯一回合结束、校验日志脱敏与停机后 OS 进程树彻底清零。本机/CI 未配置对应适配器或模型凭据时不触发运行，并在 `plan.md` 如实记 `not-run`。
- **Playwright Blink + WebKit 双内核全量回归（`WKBN-007`~`WKBN-009`，Mock 驱动归属 `WP2`，E2E 回归归属 `WP4`）**：
  - `MockWorkbenchTransport`（`WP2`）新增对应控制指令状态模拟（并按 `crates/control-plane/src/app/mod.rs` 规则强制校对全部管理/读指令与 `Watch` 订阅的 `grantedScope` 权限，拒绝越权请求），并通过 `MockHostTestHandle` 冻结实现外部原生会话分页与 `CapabilityUnsupported` 开关、`host_doctor`、`host_backup_create`、`host_shutdown`、`triggerCloseGuardWarning`、`triggerHostDisconnect`、`setNextReconnectOutcome`、`createBridgeTestControl()` 与 `createTransport()`。
  - `WP4` 在 `clients/tests/e2e/desktop-workbench.spec.ts` 新增覆盖并在 `chromium` + `webkit` 双内核全量运行，保持 `/?smoke=1` 与既有 `/` 用例（含 `WKBN-005` `local_admin` 断言）零退化。

## Risks / Trade-offs

- **[`CloseRequested` 阻塞查询 `query_close_guard` 时后台通道正好阻塞或半开] → 缓解措施**：`evaluate_close_request` 显式限定短超时（如 `300 ms`）且当 `client.is_disconnected()` 或 `query_close_guard` 返回错误/超时时一律退化为 `AllowClose`，保障任何异常态下都不会把桌面窗口卡死在“点关闭无反应”。
- **[重连瞬间的增量事件竞态或旧连接延迟回调污染新 UI 状态] → 缓解措施**：Rust 侧 `DesktopClientSlot::reconnect` 在全局 `reconnect_lock` 内先 `old.close_client()` 停止旧 I/O 线程、后 `connect_or_spawn`、再在新连接入槽前绑定回调；前端在调起重连前先 `stopActiveStream()` 并 `dispose()` 旧 `FrameSessionTransport`，彻底隔绝旧连接迟到帧对新 Store 状态的影响。
- **[缺少物理 Linux/macOS 设备与真实 Codex/Pi 运行时凭据] → 缓解措施**：不把 `#[ignore]` L6 伪装为 `ok` 或 `LX`，缺失凭据时显式 `panic!` 保护并在验收记录 `not-run`；三平台桌面壳构建、特权门禁与双内核渲染继续依托本地 Windows Playwright `chromium` + `webkit` 与 GitHub Actions 三平台 CI 矩阵守护。
