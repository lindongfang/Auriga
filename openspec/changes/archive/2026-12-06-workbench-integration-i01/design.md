# Design: 三栏工作台根入口总装配、旧面板清退、探针新剧本与全栈联调收口（I-01）

## Context

动机、约束与成功判据详见 `proposal.md`。当前 `origin/main`（`c099437f`）已完整合入：
- 契约与后端轨：`C-01`（`#317`）、`C-02`（`#319`）、`B-01..B-08`（重命名、全局并发池 8、动态模型/权限切换、Git Worktree 隔离、单向 `PlanChecklist`、多题 `Elicitation` 屏障、工作区沙箱 `<=128 KiB` 内联 + `128..=512 KiB` `ws-*` Blob 旁路、2A 角色降级）；
- 前端独立模块轨：`F-01`（三主题令牌、`WorkbenchShell`、LIFO `EscapeStack`）、`F-02`（`workbench-store.ts`、`mock-transport.ts`）、`F-03`（`WorkbenchSidebar` 与四类生命周期弹窗）、`F-04`（`ConversationCanvas`、`TimelineView`、4 档密度与卡片套件）、`F-05`（`ComposerDock`）、`F-06`（`InspectorPanel`、`CodeReviewModal`、`SubagentWorkbenchModal`）及 `F-07`（`SettingsModal`、`CircuitBreakerBanner`、`CommandCenterModal`）。

`DesktopWorkbenchApp.tsx` 当前仍为旧版 M3/M4 布局（依赖待下线旧面板 `ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx`），而 `crates/host/src/probe_harness.rs` 尚缺 `PlanChecklist`、`Elicitation` 与能力声明剧本。本设计冻结全栈总装配架构与跨端验证矩阵。

## Goals / Non-Goals

**Goals:**
1. 保持 SolidJS + 严格模式 TypeScript + `@kobalte/core` + 纯本地分模块 CSS 架构不变，严格参照 `docs/prototypes/auriga_agent.html` 重写 `DesktopWorkbenchApp.tsx`，以单一根入口 `/` 串联 `F-01..F-07` 并 100% 贯通桌面生命周期守护（`StartupModeDialog`、`CloseGuard`、断连显式重连、`RawInspectorDrawer`、`RemoteNotifier` 受限分流）。
2. 物理删除 `ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx` 及废弃 CSS 选择器，保留 `src/app.tsx` 既有 7 个独立预览测试路由零退化。
3. 扩展 `ProbeHarnessPort` 与 `auri probe` 隔离工作区剧本，覆盖 `PlanChecklist`、多题 `Elicitation`、运行时模型/权限切换与 `<=128 KiB` 内联/`>128 KiB` `ws-*` Blob 旁路读取。
4. 完成 Playwright `chromium` + `webkit` 双内核（`1280×800` 与 `390×600`）全栈 E2E 升级与 `AttachedOwnerPipe` + 多节点模拟网关 Rust 全链路集成验收。

**Non-Goals:**
- 不改变后端 7-Crate 依赖边界、`auriga-contract` 线协议 DTO、SQLite Schema 或 Tauri Capabilities 白名单。
- 不引入任何外部 CDN 资源、React/Tailwind 运行时、原生 `<select>`、`innerHTML` 或大面积 `backdrop-filter: blur()`。
- 不在没有外部物理设备或真实 AI CLI 凭据时伪造 L6 真实模型/Linux/macOS 真机通过（缺失环境按规程记 `not-run`）。

## Decisions

### D1. `DesktopWorkbenchApp.tsx` 参照 `auriga_agent.html` 的整页装配与状态流契约
- **默认主题与视觉基线**：默认主题从旧版 `"light"` 切换为 `"obsidian"`（对应原型 `<html data-theme="obsidian">`），并在 `createEffect` 中经 `applyDesktopThemeAttributes` 同步 `<html data-platform>` 与 `<html data-theme>`（支持 `"obsidian"` / `"slate"` / `"daylight"` 切换及 `"dark"`/`"light"` 别名归一化）。
- **壳层插槽（`WorkbenchShell`）绑定**：
  - 顶栏交由 `WorkbenchShell` 渲染（左侧折叠按钮 + Auriga 品牌徽标 + 居中 `⌘K` 全局搜索触发器 + 右侧面板开关），旧版自定义 `.desktop-topbar` / `wb-nav-tabs` 从 `DesktopWorkbenchApp` 移除；
  - `topBanner` 槽位按优先级叠加展示：
    1. 本机/当前远程节点断连横幅（含 `formatDisconnectCategoryLabel` 与显式重连按钮，对应 `host-disconnect-banner` / `remote-disconnect-banner`）；
    2. `CircuitBreakerBanner`（仅当 `canManage()` 且存在启用驱动 `circuitState === "open"` 时展示，点击打开设置或直接调用 `harness_circuit_reset`）；
    3. 只读授权提示（`!canWrite()` 时展示 `readonly-scope-notice`）与全局 `store.state.statusBanner` 可关闭横幅；
  - `sidebar` 槽位挂载 `WorkbenchSidebar`，对接 `store.state`、`onProbeNode`（同时覆盖本机断连重连与远程节点重连）、会话新建/重命名/Fork/归档/取消归档/彻底删除回调、`onListExternalSessions`（仅用户显式点击触发，按单驱动递增请求防乱序）、`onPreviewExternalSession`（拉取 `external_session_preview` 写入 `store.openExternalPreviewThread`，零落库）以及底部「设置」按钮（打开 `SettingsModal`）；
  - `hasRightPanel` 显式门控：`canReadSessions(activeScope) && !store.state.externalPreviewThread && Boolean(selectedSummary())`，防止无权限或外部预览/纯远程空态下触发右栏幽灵实例化；
  - `rightPanel` 槽位挂载 `InspectorPanel`，在当前活跃会话切换或用户点击刷新/回合作业完结时按需调用 `workspace_files_list` 拉取当前会话工作区文件，点击文件打开 `CodeReviewModal`，点击行尾 `@` 写入 `store.addMentionChip`，点击子 Agent 打开 `SubagentWorkbenchModal`；
  - `main` 槽位按三态分流：
    1. `startupMode === "remote_only" && !activeNodeId`：展示纯远程模式空态引导卡片（「配对并接入第一台远程节点」直达设置中心环境页抽屉 +「开启本机宿主」按钮）；
    2. `store.state.externalPreviewThread !== null`：中央呈现 `ExternalPreviewList` 只读外部原生历史预览与截断提示，底部挂载 `ComposerDock`（`isExternalPreview = true`，无草稿时「登记并接管」发 `external_session_prompt({ text: null })`，输入后「发送并接管」发非空接管并调用 `adoptExternalPreviewThread`）；
    3. 常规会话态：上方挂载 `ConversationCanvas`（支持 4 档 `ChatDisplayMode` 持久化/切换、`PendingAttentionBar`、`loadOlderTurns`、`onExpandSubagent`/`onLoadMoreSubagent`、`onDecideApproval`、`onRespondElicitation`、`onOpenFileDiff` 打开不可变轮次快照 `CodeReviewModal`、`onRevertMessage` 调用 `session_revert`、`onForkFromItem` 打开 `ForkSessionModal`、`onInspectRaw` 打开 `RawInspectorDrawer`），底部悬浮挂载 `ComposerDock`（双向绑定 `store.getComposerDraft()`，支持 `@` 浮层、16 MiB 附件上传 `bridge.stageEphemeralBlob` 与释放、`session_prewarm` 防抖、`session_config_update`、`session_prompt`/`session_steer`/`session_cancel`、`session_archive(archived: false)` 与同/跨驱动分叉引导）。
  - `modals` 槽位挂载全部受控弹窗（均接入 `WorkbenchShell` 内置 `EscapeStackProvider`）：
    - `NewSessionModal`（预设收集、Worktree 开关、离线引导至 `SettingsModal("environments")`）、`ForkSessionModal`、`RenameSessionModal`、`ArchiveDeleteSessionModal`；
    - `CodeReviewModal`（通过 `loadBlobText` 按分片读取 `ws-*` / `df-*` 大文本并拼接 UTF-8，支持 `onAttachReference` 回填 `@path:Lstart-Lend` 芯片到 Composer、`onAskSelection` 带选区提交或预填追问、`onBackToSubagent` 配合 `returnToSubagentId` 原路退回 `SubagentWorkbenchModal`）；
    - `SubagentWorkbenchModal`（`onOpenLinkedFile` 与 `onOpenLinkedSnapshot` 切入 `CodeReviewModal` 时记录 `returnToSubagentId`，按 `Escape` 先关闭 `CodeReviewModal` 并自动恢复打开原 `SubagentWorkbenchModal`）；
    - `SettingsModal`（统一管理 6 标签状态及全部异步命令：`host_status`/`remote_status`/`remote_enable`/`remote_disable`/`remote_pairing_code`/`pairing_requests_list`/`pairing_request_decide`/`device_list`/`device_revoke`/`harness_config_list`/`harness_config_update`/`host_concurrency_update`/`harness_circuit_reset`/`host_doctor`/`storage_stats`/`storage_compact_cold`/`host_backup_create`/`host_shutdown` 与多节点配对/重连/移除，以及主题与密度偏好联动）；
    - `CommandCenterModal`（响应顶栏触发器与 `⌘K`/`Ctrl+K`，支持跳转会话并在目标 `archived` 时自动切换侧栏筛选、跳转工作区文件含已删直达 `Split`、切换主题/密度、直达设置标签页）。
  - 外围守护槽位：完整传入 `startupModeDialog`、`closeGuard`、`rawInspector` 以及 `restrictedView`（`remote_notifier` 专用只读说明 + 受限设置入口）。
- **大文本分片解码 helper（`loadBlobText`）**：在 `DesktopWorkbenchApp.tsx`（及其配套可单测纯函数，不修改 `platform-port.ts`）实现 `loadBlobText(nodeId, blobId, signal)`：Tauri 下使用 `bridge.resolveBlobUrl(nodeId, blobId)`，非 Tauri 浏览器下使用 `/__mock_blobs/${encodeURIComponent(blobId)}${nodeId ? `?nodeId=${encodeURIComponent(nodeId)}` : ""}`，直接通过原生 `fetch(url, { headers: { Range }, signal })` + `response.arrayBuffer()` 读取 `Uint8Array`（而非调用仅返回已解码字符串的 `bridge.loadBlobRange`），按 `Content-Range` 的 `totalBytes` 分段续拉至完整后拼接 `Uint8Array` 并统一经 `new TextDecoder("utf-8", { fatal: false }).decode(merged)` 解码，杜绝多字节 UTF-8 跨片破坏，同时透传 `AbortSignal` 并在响应返回后核对模态框竞态令牌丢弃过期结果。

### D2. 旧文件物理清退与样式/测试保留边界
- **物理删除文件**：
  - `clients/apps/desktop-workbench/src/workbench/ExternalSessionsPanel.tsx`
  - `clients/apps/desktop-workbench/src/workbench/HostOpsPanel.tsx`
  - `clients/apps/desktop-workbench/src/workbench/NodeStoragePanel.tsx`
  - `clients/apps/desktop-workbench/src/workbench/RemotePairingModal.tsx`（全仓仅旧 `DesktopWorkbenchApp.tsx` 引用，已被 `SettingsModal` + `PairingDrawer` 完整替代，一并移除避免遗留死文件）
- **保留与检查项**：
  - `ExternalPreviewList.tsx`：继续供 `DesktopWorkbenchApp` 在外部原生会话只读预览主画布阶段渲染使用；
  - `src/app.tsx`：完整保留 `?smoke=1`、`?shell-preview=1`、`?sidebar-preview=1`、`?conversation-preview=1`、`?composer-preview=1`、`?inspector-preview=1`、`?settings-preview=1`；
  - `src/styles/tokens.css`：仅移除专属已删旧面板与旧布局的废弃选择器（`.ext-panel`、`.ext-toolbar-*`、`.ext-split-body`、`.ext-list-*`、`.ext-preview-pane`、`.ext-preview-wrapper`、`.ext-session-btn`、`.ext-field-*`、`.ext-path-text`、`.ops-*`、`.storage-*` 及废弃旧 `.wb-workspace` / `.wb-sidebar*` / `.wb-nav-tabs` / `.wb-node-*` / `.wb-composer*` / `.wb-session-*` / `.wb-pairing-*` 等）；**严格保留** `:root`/三主题令牌、`.selectable-content`、`.scroll-region`、`.desktop-*`（供 `DesktopSmokeApp`）、`.kobalte-*`（供 `ConfirmDialog`/`SelectField`/`PlatformSelect`/`StartupModeDialog`）、`.raw-inspector-*`（供 `RawInspectorDrawer`）、`.ext-preview-container` / `.ext-preview-header` / `.ext-preview-items`（供 `ExternalPreviewList`）、`.wb-pill` / `.wb-pill-run`（供 `WorkbenchShellPreview`）以及 `.wb-startup-dialog` / `.wb-mode-*`。

### D3. `ProbeHarnessPort` 与 `auri probe` 扩展契约
- **`crates/host/src/probe_harness.rs` 新增常量与能力**：
  - `pub const PROBE_TRIGGER_PLAN_CHECKLIST: &str = "[PROBE_PLAN_CHECKLIST]";`
  - `pub const PROBE_TRIGGER_ELICITATION: &str = "[PROBE_ELICITATION]";`
  - `pub const PROBE_TRIGGER_STEER: &str = "[PROBE_STEER]";`（用于确定性在途 `session_steer` 窗口验证）
  - 能力声明（`build_probe_capabilities(harness_id)`）：
    - `"codex"`：`driver_track: DriverTrackWire::Native`、`supports_effort: true`、`supported_efforts: ["low", "medium", "high"]`、`supports_steer: true`、`supports_fork: true`、`supports_revert: true`、`supports_structured_diff: true`、`supports_usage_telemetry: true`、`models: ["gpt-5.3-codex", "gpt-5.4-codex"]`、`default_model: Some("gpt-5.3-codex")`、`permission_modes` 包含标准工作区写（`workspace-write`, `dangerous: false`）与高危档（`danger-full-access`, `dangerous: true`）及 `default_permission_mode: Some("workspace-write")`；
    - `"pi"`：精简能力（`driver_track: DriverTrackWire::StandardAcp`、`supports_effort: false`、`supports_steer: false`、`models: ["pi-default"]`、`default_model: Some("pi-default")`、`permission_modes: []`），形成对照；
  - **`HarnessPort::capabilities` 覆写与 `OpenedHarnessSession` 填充**：
    - `impl HarnessPort for ProbeHarnessPort` **必须覆写 `fn capabilities(&self, harness_id: &str) -> HarnessCapabilities`** 返回 `build_probe_capabilities(harness_id)`，确保控制面在 `SessionCreate`、恢复会话及冷态 `session_config_update` 均获取完整探针能力；
    - `start_session` 与 `resume_session` 返回 `session_capabilities: Some(build_probe_capabilities(&spec.harness_id))`、`initial_model: caps.default_model.clone()`、`initial_permission_mode: caps.default_permission_mode.clone()`；
  - 运行时状态：`ProbeHarnessSession` 持有 `harness_id`、`capabilities`、`active_model`、`active_permission_mode` 与活跃 `steer` 通知槽，实现：
    - `set_session_config`：校验请求 `model`/`permission_mode` 是否属于该 `harness_id` 能力集合（支持则更新状态返回 `Ok(())`，不支持返回 `InvalidRequest`）；
    - `prompt_with_effort`：仅在 `capabilities.supports_effort` 为真或 `effort.is_none()` 时执行并校验有效 `effort`，否则返回 `CapabilityUnsupported`；
    - `steer`：仅在 `capabilities.supports_steer` 为真且存在等待转向的活跃回合时接收插话并唤醒输出转向摘要（返回原生回合 ID），否则返回 `CapabilityUnsupported` 或 `InvalidRequest`；
  - **统一发射 `TurnStarted`**：所有回合（含标准回合、`[PROBE_PLAN_CHECKLIST]`、`[PROBE_ELICITATION]`、`[PROBE_SUBAGENT_APPROVAL]`、`[PROBE_STEER]`）在产生正文增量前先发射 `HarnessStreamEvent::TurnStarted { native_turn_id: format!("probe-turn-{turn}") }`，使控制面 `SessionActor.current_turn_native_id` 准确就绪；
  - `[PROBE_PLAN_CHECKLIST]` 剧本：在同一回合按序发送两次 `HarnessStreamEvent::PlanChecklist`（第一次 2 项分别为 `InProgress` 与 `Pending`；第二次全部 `Completed`），随后输出 `AssistantMessage` 摘要并发送唯一 `TurnFinished { stop_reason: "end_turn" }`；
  - `[PROBE_ELICITATION]` 剧本：发送 `HarnessStreamEvent::ElicitationRequested`（包含 `q1` 单选 `recommended: true` 选项 + `q2` 多选选项，`allow_custom_input: true`），挂起等待 `oneshot` 裁决：
    - `Ok(HarnessElicitationDecision::Submit { answers, .. })`：先检查 `is_cancelled(&shutdown)` 并回执 `commit_tx.send(!aborted)`，非取消时输出含回答数摘要的 `AssistantMessage` 并以 `end_turn` 结束；
    - `Ok(HarnessElicitationDecision::Cancelled)`：回执 `commit_tx.send(!aborted)` 并以 `cancelled` 结束；
    - `Err(_)`：回执 `commit_tx.send(false)`、发射 `ElicitationCancelled` 并以 `cancelled` 结束；
    - 与 `cancel()` 竞态严格复用 `ActiveTurnState::emit_turn_finished_once` 确保只发 1 次 `TurnFinished`；
  - `[PROBE_STEER]` 剧本：发射 `TurnStarted` 与初始 `ReasoningBlock` 后通过 `oneshot` 挂起等待 `steer()` 或 `cancel()`，收到 `steer` 后输出含 steer 内容摘要的 `AssistantMessage` 并以 `end_turn` 收口。
- **`crates/host/src/bin/auri.rs` 探针工作区夹具与 `scenarios`**：
  - `ProbeTempDirGuard::prepare` **仅在默认自动创建的隔离临时工作区（`opts.workspace_dir.is_none()`）下**自动写入确定性示例文件：`README.md`（`<= 128 KiB`）、`src/probe_sample.rs`（`<= 128 KiB`）与 `docs/probe_large.txt`（约 `160 KiB > 128 KiB`，触发 `ws-*` 短期 Blob 旁路）；严禁改写用户显式传入的 `--workspace-dir` 目录；
  - `ProbeReadyOutput.scenarios` 扩展为 8 项：`["standard", "subagent_approval", "fail", "lag", "external_sessions", "plan_checklist", "elicitation", "workspace_fs"]`。

### D4. 全栈联合验证矩阵
- **Rust 集成测试**：在 `crates/host/tests/m5_probe_and_cross_client_e2e.rs` 更新 `DAEM-028` 覆盖扩展探针剧本，并新增 `crates/host/tests/i01_workbench_full_stack_e2e.rs` 通过真实 `AttachedOwnerClient`（`AttachedOwnerPipe`）与多节点模拟网关（`RemoteNodePool` + Direct TLS 1.3 `RemoteGateway`）端到端串联验证 8 项核心后台闭环（重命名、Worktree 创建/Fork/回收、动态模型与权限切换、`PlanChecklist`、多题 `Elicitation`、工作区文件/源码 `<=128 KiB` 内联与 `>128 KiB` Blob 旁路、2A 角色降级与防提级、节点级全局并发进程池 8 与动态调参/驱逐）。
- **前端 Playwright 双内核 E2E**：升级 `clients/tests/e2e/desktop-workbench.spec.ts`，在 `chromium` + `webkit` 双内核（`1280×800` 与 `390×600`）对正式根入口 `/` 完整执行跨模块端到端验收，并连同全部 7 个已有独立 spec 文件全绿通过。

## Risks / Trade-offs

- `[mock-transport.ts` 需支持更丰富的总装配 E2E 触发而不影响既有 7 个独立 E2E] → 仅向 `MockHostTestHandle` 追加可选增量注入方法与工作区大文件测试夹具，不改变已有默认会话、节点、外部会话与能力预设的初始序列，且跑全套 8 个 Playwright E2E spec 验证零回归。
- [清理 `tokens.css` 遗留样式时可能误删 `DesktopSmokeApp` 或通用组件样式] → 清理前对照 D2 保留清单（`.ext-preview-*`、`.wb-pill*`、`.desktop-*`、`.kobalte-*`、`.raw-inspector-*`、`.wb-startup-dialog`、`.wb-mode-*`）逐条核对，仅删废弃旧面板与旧布局选择器，并全量运行 `desktop-smoke.spec.ts` 与全部 E2E 实测确认样式零退化。
- [Windows 上多 worktree 占用 Playwright 默认端口 `4173`] → 验收命令或测试配置遵循隔离端口规范（仅当端口冲突时使用环境变量或隔离运行器端口，不在仓库提交临时配置）。
