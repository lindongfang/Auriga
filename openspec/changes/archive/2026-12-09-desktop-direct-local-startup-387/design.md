# Design

## Context

`auri-desktop` 与 `@auriga/desktop-workbench` 当前在冷启动时通过 `client_config.rs` 的 `resolve_initial_startup_mode` 判定 `PendingModeChoice` / `RemoteOnly` / `LocalHost` 三态：空数据目录进入 `pending_mode_choice` 并由前端渲染 `StartupModeDialog` 阻塞用户操作；同时围绕 `remote_only` 维护了 `OptionalLocalClientSlot`、`desktop_select_startup_mode`、`desktop_enable_local_host`、`--mode` 参数以及前端纯远程空态卡片。

根据 `proposal.md` 确定的目标与约束，本设计彻底移除首次启动模式选择引导与纯远程模式全链路，统一为「恒定直启本机宿主 + 并发管理多远程节点」，同时确保旧版 `desktop_client.json` 向后兼容、`auriga-contract` 与 `auriga-remote-gateway` 零改动，以及最小权限白名单收紧无死角。

## Goals / Non-Goals

- **Goals**：
  - 消除桌面冷启动前置模式判定分支，空目录与老目录统一直接初始化存储目录、附着/拉起本机 `auri daemon`（`LocalOwner`）、初始化桌面设备密钥并连接已配对远程节点。
  - 删除 `DesktopStartupMode`、`PersistedStartupMode`、`CliStartupModeOverride`、`OptionalLocalClientSlot`、`desktop_select_startup_mode`、`desktop_enable_local_host` 及前端 `StartupModeDialog.tsx` 与纯远程空态分支。
  - 保持旧版 `desktop_client.json`（含 `startupMode` 字段）反序列化兼容：静默忽略 `startupMode` 并完整保留 `remoteNodes`。
  - 同步收紧 `build.rs`、`capabilities/main.json`、`desktop/security.rs` 与集成测试中的白名单并新增防回流校验。
  - 保持多节点连接池、Direct TLS 1.3 SPKI 固定、2A 配对/审批/撤销、自连防环、`auriga-blob` 跨节点读写与方案 A+ 四源探活重连全部能力完整无损。

- **Non-Goals**：
  - 不改变 `auriga-contract` 线上控制帧或 `auriga-remote-gateway` 服务端逻辑。
  - 不改变无头 `auri` 二进制依赖边界（仍保持零 GUI 与零客户端传输依赖）。
  - 不修改 `@auriga/contract-client` 公共状态机与游标/投影契约（仅清理桌面工作台应用层对启动模式的依赖）。

## Decisions

### 1. ADR 演进策略（取代 `ADR-0010`，修订 `ADR-0022`）

- **决策**：实施时在 `docs/architecture/decisions.md` 登记 `ADR-0027`（桌面端移除首次启动模式引导与纯远程模式，统一默认直启本机宿主 + 多远程节点）：
  - 将 `ADR-0010`（桌面支持纯远程客户端模式）状态更新为「已被 `ADR-0027` 取代」；
  - 在 `ADR-0022` 中标注第 1 条（首次二选一引导、纯远程零本机残留与按需切回本机）已被 `ADR-0027` 修订移除，第 2/3/4 条（Rust 多节点 `RemoteNodePool`、方案 A+ 四源单飞探活与多节点前端内核）继续保持有效。
- **取舍**：相比在原 ADR 正文直接抹除历史，采用新 ADR 显式取代/修订可完整保留架构演进脉络并避免历史引用断链。

### 2. Rust 桌面壳、配置兼容与槽位简化契约（WP1 跨模块契约）

1. **`crates/host/src/desktop/client_config.rs`**：
   - 删除 `DesktopStartupMode`、`PersistedStartupMode`、`CliStartupModeOverride`、`resolve_initial_startup_mode` 与 `prepare_desktop_client_dirs`。
   - `DesktopClientConfig` 移除 `startup_mode` 字段，**严禁**添加 `#[serde(deny_unknown_fields)]`，确保旧版含有 `"startupMode": "remote_only"` 或 `"local_host"` 的 `desktop_client.json` 在 `load_desktop_client_config` 时静默忽略该未知字段并完整保留 `remote_nodes`；再次调用 `save_desktop_client_config_atomic` 时不再写入 `startupMode`。
2. **`crates/host/src/desktop/attached_pipe.rs`**：
   - 删除 `OptionalLocalClientSlot`；保留并强化 `DesktopClientSlot` 作为唯一本机槽位：
     - 新增 `pub fn current_local_node_id(&self) -> String`（返回 `self.current().node_id`）；
     - 新增 `pub fn blobs_dir(&self) -> &Path`（返回 `&self.attach_cfg.paths.blobs_dir`）。
   - `DesktopBootstrapState` 移除 `mode` 字段；`backing` 固定为 `"attached_owner_pipe"`，`local_host` 在正常已连接桌面引导状态中恒为 `Some(LocalBootstrapSummary)`。
   - **取舍对比（移除 `OptionalLocalClientSlot` vs 保留空外壳）**：直接删除 `OptionalLocalClientSlot` 并令 `RemoteNodePool` 与 `handle_multinode_blob_request` 接收 `Option<Arc<DesktopClientSlot>>` / `Option<&DesktopClientSlot>`，彻底消除 `non_local_bootstrap_state` 与运行期延迟激活锁等死状态分支，同时让 `m4_desktop_multinode_and_remote_mode` 中隔离测试纯远程连接池与远端 Blob 代理的用例仍可传入 `None`（生产二进制 `auri-desktop` 恒传 `Some(Arc::clone(&local_slot))`）。
3. **`crates/host/src/desktop/remote_pool.rs` & `crates/host/src/desktop/blob_protocol.rs`**：
   - 删除 `persist_startup_mode`。
   - `RemoteNodePool::new` 移除 `startup_mode: DesktopStartupMode` 参数，将 `local_slot` 类型改为 `Option<Arc<DesktopClientSlot>>`；构造时直接加载/初始化 `KeyPurpose::DesktopDevice` 设备密钥（失败时仍按非阻断原则写入 `device_key_error`）。
   - `RemoteNodePool::desktop_identity_snapshot(&self)` 移除 `init_if_missing: bool` 参数，直接返回已缓存或新初始化的 `(Option<DesktopDeviceIdentity>, Option<String>)`。
   - 自连拦截（`self.local_slot.as_ref().map(|s| s.current_local_node_id())`）语义保持不变：本机 `nodeId` 一律拒绝被配对或连接为远程节点。
   - `handle_multinode_blob_request` 将参数 `local_slot: &OptionalLocalClientSlot` 改为 `local_slot: Option<&DesktopClientSlot>`；`LegacyLocal` 在 `Some(slot)` 时直接读取 `slot.blobs_dir()`，在 `None` 时返回 `404`。
4. **`crates/host/src/bin/auri_desktop.rs`**：
   - 删除 `--mode` CLI 解析、`DesktopCliOptions.mode`、help 文本中的 `[--mode local-host|remote-only]`、`DesktopShellState.startup_mode`、`desktop_select_startup_mode`、`desktop_enable_local_host` 与 `activate_local_host_mode`。传入 `--mode` 统一落入 `ParseOutcome::Error` 并返回退出码 `2`。
   - `run_desktop_shell` 冷启动恒定流程：
     1. `paths.prepare_storage_dirs()` 并确保创建 `<data_dir>/webview-profile/`；
     2. 初始化日志与加载 `desktop_client.json`；
     3. 直接调用 `AttachedOwnerClient::connect_or_spawn` 构建 `DesktopClientSlot`；
     4. 构建 `RemoteNodePool`（传入 `Some(Arc::clone(&local_slot))`），非 `--smoke-exit-after-ready` 时调用 `remote_pool.connect_all_saved()`；
     5. `--smoke-exit-after-ready` 打印指标 JSON 时保留 `attachHandshakeMs` 与 `firstReadyMs` 字段（移除随 `DesktopStartupMode` 消失的 `mode` 字段；核对既有 `desk_002`/`desk_003` 不依赖该字段或同步检查调用方）。
   - `desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard` 直接使用 `state.local_slot.current()`（不再有“当前处于纯远程或未选择模式”分支）。
5. **最小命令白名单四处同步与防回流**：
   - `crates/host/build.rs`、`crates/host/capabilities/main.json`、`crates/host/src/desktop/security.rs`、`crates/host/tests/m3_desktop_shell.rs` 四处同步移除 `desktop_select_startup_mode` / `desktop_enable_local_host`（及对应 `allow-desktop-select-startup-mode` / `allow-desktop-enable-local-host`）。
   - 在 `security.rs::validate_capabilities_json` 中显式断言禁止 `allow-desktop-select-startup-mode` 与 `allow-desktop-enable-local-host` 出现在 `permissions` 中（防止后续变更误回流）。
   - 核查 `crates/host/permissions/autogenerated/`：`tauri_build` 在编译期清理/更新，若工作区存在已跟踪的旧 `.toml` 文件则同步处理（当前排查该目录不存在被跟踪残留文件，编译构建期再复核 `git status`）。

### 3. 桌面前端工作台（`@auriga/desktop-workbench`）简化契约（WP2 跨模块契约）

1. **删除文件与样式**：
   - 物理删除 `clients/apps/desktop-workbench/src/workbench/StartupModeDialog.tsx`。
   - 删除 `clients/apps/desktop-workbench/src/styles/tokens.css` 中的 `.wb-startup-dialog`、`.wb-mode-choice-grid`、`.wb-mode-card*` 及其 `@media (max-width: 560px)` 规则块。
2. **协议端口与状态存储**：
   - `platform-port.ts`：删除 `DesktopStartupMode`、`DesktopBootstrapState.mode`、`backing` 联合类型中的 `"remote_only" | "pending_mode_choice"`、`NonTauriBridgeTestControl` 中的 `onSelectStartupMode` / `onEnableLocalHost`，以及 `DesktopBridgePort` 中的 `selectStartupMode` / `enableLocalHost`。
   - `workbench-store.ts`：删除 `WorkbenchStoreState.startupMode`；`setStartupMeta` 仅保留 `desktopDeviceId`、`desktopKeyProtectionLevel`、`desktopKeyError`。
3. **纯逻辑与设置/输入模型**：
   - `settings-helpers.ts`：删除 `SettingsStartupMode`；`resolveEffectiveSettingsScope` 移除 `startupMode` 参数，改为：`localHostScope === "local_owner" || localHostScope === "local_admin"` 时返回 `localHostScope`，否则返回 `activeNodeScope`（确保切至远程节点时仍保留本机宿主管理权，单节点无本机宿主管理权预览时按 `activeNodeScope` 裁剪）。
   - `composer-model.ts`：
     - 检查第 639/649 行对 `startupMode === "local_host"` 的判定：改为直接使用本机节点存在性/连接态或移除无意义的 `startupMode` 字符串判断；
     - `resolveTopDisconnectBannerState` 移除 `startupMode` 参数，直接基于 `localNodeId !== null && !localConnected && localDisconnectReason !== null` 判定本机断连横幅。
4. **组件与装配层**：
   - `WorkbenchShell.tsx` & `layout/index.ts`：移除 `StartupModeDialog` 导入与插槽、`ShellStartupModeSlotProps`（含 `layout/index.ts` 中的重导出）、`startupModeDialog` 属性与焦点阻塞条件。
   - `DesktopWorkbenchApp.tsx`：
     - 移除 `startupBusy`、`startupErr`、`handleSelectStartupMode`、`handleEnableLocalHost`、`remote-only-empty-view` 兜底块与 `startupModeDialog` 传参；
     - `applyBootstrapResult` 直接同步 `remoteNodes` 并恒定调用 `connectAndBootstrap(buildTransportFromRuntime())`；
     - 在 `syncRemoteNodeConnection` 中构造远端虚拟 `WelcomeFrame`（不再依赖 `backing: "remote_only"`，改为直接构造 `WelcomeFrame` 传给 `createTauriRemoteNodeChannel`）。
   - `EnvironmentsTab.tsx` & `SettingsModal.tsx`：移除 `startupMode` 与 `onEnableLocalHost` props 及 `env-enable-local-host-btn` 按钮，同步更新 `data-testid="env-empty-state"` 空态文案（移除「开启本机宿主」引导，改为仅提示筛选或「配对接入远程节点」）并清理文件头废弃 `remote_only` 注释；保留本机宿主停机/重连、远程节点配对/断开/移除与网关管控。
   - `mock-transport.ts`、`WorkbenchShellPreview.tsx`、`SettingsCenterPreview.tsx`、`ConversationPreview.tsx`、`InspectorPreview.tsx`：移除 `?mode=`、`startupMode`、`onSelectStartupMode`、`onEnableLocalHost` 及相关状态与测试桩，保留 `remoteNodes`、`remote_client`/`remote_notifier` 与零历史会话远程节点（`NewSessionModal` 异构节点能力隔离）场景。

## Risks / Trade-offs

- **[风险] 旧版 `desktop_client.json` 含 `startupMode` 字段导致反序列化失败** → **缓解**：保持 `DesktopClientConfig` 默认 `serde` 行为（不加 `deny_unknown_fields`），在 `client_config.rs` 新增单元回归用例显式验证包含 `"startupMode": "remote_only"` 与有效 `remoteNodes` 的 JSON 文件可无报错加载、完整保留 `remoteNodes` 且回写后不再产出 `startupMode`。
- **[风险] 删除 Tauri 命令与白名单后 `build.rs`、`capabilities/main.json`、`security.rs` 不同步或未来变更误回流** → **缓解**：四处同步删去旧命令，并在 `validate_capabilities_json` 中对 `allow-desktop-select-startup-mode` 与 `allow-desktop-enable-local-host` 增加显式黑名单拒绝断言。
- **[风险] 仅移除引导与 `remote_only` 后误伤远程节点（含无历史会话节点）新建会话或 `AccessScope` 权限裁剪** → **缓解**：保留 `resolveEffectiveSettingsScope` 中基于 `localHostScope` 与 `activeNodeScope` 的分离裁剪，以及 `mock-transport.ts` 中含空历史远程节点的多节点测试夹具。
- **[风险] 移除 `OptionalLocalClientSlot` 破坏既有纯远程连接池集成测试构建** → **缓解**：`RemoteNodePool::new` 与 `handle_multinode_blob_request` 接收 `Option<Arc<DesktopClientSlot>>` / `Option<&DesktopClientSlot>`，生产入口恒传 `Some`，纯远程连接池及远端代理回归测试可按需传 `None` 或 `Some`。

## Migration Plan

1. **老用户平滑升级**：工作目录已存在 `desktop_client.json`（含 `startupMode: "remote_only"` 或 `"local_host"`）的桌面用户升级后，首次启动自动忽略 `startupMode`、保留全部 `remoteNodes` 并拉起/附着本机 `auri daemon`，在下次配置保存时自动清理 `startupMode` 字段。
2. **外部脚本破坏性提示（BREAKING）**：此前调用 `auri-desktop --mode ...` 的脚本将收到参数错误与退出码 `2`，需移除 `--mode` 参数；若仅需无头或纯服务端运行，应使用无头 `auri` 二进制。
