# Design

## Context

本变更对应 Milestone 3「S1 + 3 变更」的第 2 个正式变更（M3-2），需求动机与能力边界见 `proposal.md`。

当前工程基线（M3-1 合入 `3971cd72`）：
1. **后端控制面与桌面壳均已就绪**：`crates/control-plane/src/ingress/session.rs` 已实现 `Command` 两级幂等、`Watch`（`host_status`、`paired_devices`、`sessions_summary`）实时监听推送与 `CursorStream`（含游标续接、`StreamReset` 与 `StreamLagged`）；`crates/host` 已交付 `AttachedOwnerPipe`、`auri-desktop`、`auriga-blob` 下行及 `LocalBlobIngressEndpoint` 上行旁路。
2. **M3-1 预留与待收口的技术约束**：
   - `crates/host/src/desktop/attached_pipe.rs` 当前把服务端异步 `ServerFrame` 缓存在 `inbound_frames` 中仅提供同步 `drain_inbound_frames()`，尚未向 Tauri WebView 推送事件；`DesktopBootstrapState` 缺少 `WelcomeFrame` 的 `protocolVersion`、`productVersion` 与 `acceptedFeatures` 字段；
   - `crates/host/src/bin/auri_desktop.rs` 当前 `desktop_stage_ephemeral_blob` 接收 JSON `StageBlobCommandArgs { bytes: Vec<u8> }`，在前端 `Uint8Array` 直接 `invoke` 时会因 JSON 对象序列化失败或 `Array.from` 造成 `16 MiB` 附件 4× 膨胀；
   - `clients/vitest.config.ts` 固定 `environment: "node"` 且未引入 `jsdom`/`happy-dom` 或 JSX 编译（仅匹配 `tests/unit/**/*.test.ts`），实际 DOM 与 `.tsx` 组件渲染运行宿主为 Playwright `chromium` + `webkit` 双内核。

## Goals / Non-Goals

**Goals:**
- 补齐 `AttachedOwnerClient` 下行 `ServerFrame` 锁内原子排空回调与 `DesktopEventEmitter` 主窗口定向发射抽象，升级 `desktop_stage_ephemeral_blob` 为 Tauri 原始字节 IPC（零 JSON 膨胀），透传完整权威 `WelcomeFrame` 元数据供 `TauriFrameTransport` 复用免重复 `Hello`；
- 在 `@auriga/contract-client` 交付严格锁定 `"lib": ["ES2023"]`、`exactOptionalPropertyTypes: true`、零 DOM、零 `@tauri-apps/*` 耦合的完整传输内核、`StreamLagged` 多页恢复协调器与按 `(nodeId, sessionId)` 隔离的时间线归并投影引擎；
- 在 `@auriga/desktop-workbench` 交付基于 `@kobalte/core` 的无头控件、`components/timeline/` 全套受控安全时间线与严格审批原语、以及 `workbench/` SolidJS `createStore` 多栏核心对话工作台（含共享免顶号队列、附件上传/释放、零进程快照分页、归档与确认硬删除）；
- 保留 `?smoke=1` 纯冒烟入口确保既有 `desktop-smoke.spec.ts` 零破坏，同时通过 Vitest 纯逻辑单测与 Playwright `chromium` + `webkit` 双内核全交互端到端测试。

**Non-Goals:**
- 不改动 `auriga-contract` 线上线格式（`PROTOCOL_VERSION = 1`）及 `control.db` / `transcript.db` Schema；
- 不新增 `jsdom` / `happy-dom` 等依赖污染 `clients/package.json`；
- 不实现 M3-3 的外部原生会话 UI、`RawInspector`、工作区/Harness 启动配置与原生目录弹窗、备份恢复 UI、`host_doctor` 视图或真实 Codex/Pi 桌面联合验收；
- 不实现 Milestone 4 远程多节点、配对指纹审批、远程网关热开关或纯远程模式。

## Decisions

### 1. 桌面壳双向帧桥接、严格初始化时序与原始字节上行 IPC（`WP1` ↔ `WP4`）
- **问题 1（重复 `Hello` 与早期丢帧/断连假就绪竞态）**：`auri-desktop` 在 Rust 启动阶段已通过 `AttachedOwnerClient::connect_or_spawn` 完成 `Hello`/`Welcome` 握手。前端绝不能重发 `Hello`；同时若在 `.setup()` 就排空 `inbound_frames` 发射 Tauri 事件，JS 尚未注册 `listen("auriga://server-frame")` 时发射的事件会被静默丢弃。
- **问题 2（`auri_desktop.rs` 二进制不可测与 `Vec<u8>` JSON 膨胀）**：`crates/host/tests/` 无法直接调用 `[[bin]]` 内部函数验证双窗口不广播；`StageBlobCommandArgs { bytes: Vec<u8> }` 经过 JS `JSON.stringify(Uint8Array)` 会报 `invalid type: map` 或产生 64 MiB 膨胀。
- **冻结契约**：
  1. **`DesktopBootstrapState` 扩展字段**（`crates/host/src/desktop/attached_pipe.rs`）：保持已有 `connected`、`backing`、`nodeId`、`grantedScope`、`platform` 不变，新增 `protocolVersion: u32`、`productVersion: String`、`acceptedFeatures: Vec<String>`（由 `WelcomeFrame` 赋值）。
  2. **可测事件派发抽象（`crates/host/src/desktop/mod.rs` / `attached_pipe.rs`）**：定义常量 `pub const MAIN_WINDOW_LABEL: &str = "main"`、`pub const SERVER_FRAME_EVENT: &str = "auriga://server-frame"`、公开 trait `DesktopEventEmitter`（`fn emit_to_window(&self, label: &str, event: &str, payload: &ServerFrame) -> Result<(), String>`）及函数 `pub fn forward_server_frame_to_main(emitter: &dyn DesktopEventEmitter, frame: &ServerFrame) -> Result<(), String>`；`auri_desktop.rs` 绑定 `tauri::AppHandle::emit_to` 实现，集成测试用双窗口替身验证仅 `"main"` 收到事件，非主窗口零广播。
  3. **严格锁内排空与唯一初始化时序**：
     - `AttachedOwnerClient` 启动时保持异步帧回调为空，早期到达的异步帧安全滞留于 `inbound_frames`；保留 `connect_or_spawn` 与 `drain_inbound_frames` 兼容既有 M3-1 测试，新增 `set_server_frame_callback(&self, cb: ServerFrameCallback)`，**在同一把 `Mutex` 锁内先原子排空既有 `inbound_frames` 并转发回调，再写入回调槽位切入实时直通**，确保零丢帧、零乱序；
     - 同步消除 `on_disconnect` 早期失联丢通知窗口：若在前端调用 `desktop_bootstrap_state` 前守护已断开，`DesktopBootstrapState.connected` 精确返回 `false`；
     - 前端按唯一严格顺序初始化：**`1. await bridge.onServerFrame(...)` + `await bridge.onHostDisconnected(...)` → `2. await bridge.bootstrap()`（首次调用在 Rust `desktop_bootstrap_state` 内幂等触发 `set_server_frame_callback` 排空并开启转发，同时返回实时 `connected` 状态）→ `3. 校验 connected === true 后才开始发 Subscribe/Command`**；
     - `run_attached_io_loop` 仅对未被 Rust 内部 `pending_commands` 同步 waiter 消费的帧（`WatchUpdate`、`StreamDelta`、`StreamReset`、`StreamLagged`、`SubscriptionRejected`、`SubscriptionClosed`、`Goodbye` 及前端发起的 `CommandResult`）触发 `on_server_frame`；`capabilities/main.json` 保持最小权限不变（`core:event:allow-listen` / `allow-unlisten` 与 5 个 `allow-desktop-*`）。
  4. **原始字节上行 IPC 升级（`auri_desktop.rs`）**：
     - `desktop_stage_ephemeral_blob` 签名改为接收 `tauri::ipc::Request<'_>`（直接提取 `tauri::ipc::InvokeBody::Raw(bytes)`，从请求头读取 `x-auriga-blob-id`、`x-auriga-media-type` 与可选 `x-auriga-ttl-seconds`，且读取长度前硬校验 `bytes.len() <= DEFAULT_MAX_EPHEMERAL_BLOB_BYTES`（`16 MiB`），非 `Raw` 或缺头返回明确错误）；
     - 前端 `DesktopBridgePort.stageEphemeralBlob` 在读取本地 `<input type="file">` 前先强校验 `file.size <= 16 * 1024 * 1024`，Tauri 运行时直接执行 `invoke("desktop_stage_ephemeral_blob", uint8Array, { headers: { "x-auriga-blob-id": ..., "x-auriga-media-type": ..., "x-auriga-ttl-seconds": ... } })`，零依赖新增且彻底消除 4× JSON 膨胀与对象序列化失败。
  5. **`TauriFrameTransport` 预握手校验**：包装 `DesktopBridgePort` 实现 `SessionTransportPort`；`handshake()` 必须检查 `bootstrapState.connected`——**仅当 `connected === true` 时返回 `WelcomeFrame` 并进入 `ready`，`connected === false` 时立即置为 `disconnected` 并拒绝握手**，绝不进入假在线态，且永不重复发送 `ClientFrame::Hello`。

### 2. `@auriga/contract-client` 响应式传输内核与恢复机制（`WP2`）
- **严守纯 `ES2023` 与严格模式**：`clients/packages/contract-client/tsconfig.json` 保持 `"lib": ["ES2023"]`、`strict`、`exactOptionalPropertyTypes: true`、`noUncheckedIndexedAccess: true`；源码**严禁引用** `setTimeout`、`crypto`、`URL`、`AbortController`、`console` 或任何 DOM / `@tauri-apps/*` 符号（请求 ID 使用单调递增计数器）。
- **保持既有 `SessionTransportPort` 向后兼容**：`subscribeWatch` 与 `subscribeStream` 原有签名保持 100% 兼容（`clients/tests/contract-types.test.ts` 零报错），仅允许在 `options` / 可选第 3 参数按 `exactOptionalPropertyTypes` 追加可选回调 `onError?: ((err: ContractSubscriptionError) => void) | undefined` 与 `onClose?: ((reason: SubscriptionCloseReason) => void) | undefined`。
- **模块契约**：
  1. `src/transport.ts`：
     - `RawFrameChannel` 抽象：`send(frame: ClientFrame): Promise<void>`、`onFrame(handler: (frame: ServerFrame) => void): () => void`、`onDisconnect?(handler: (reason: string) => void): () => void`、`preAuthorizedWelcome?: (() => Promise<WelcomeFrame | null>) | undefined`；
     - `FrameSessionTransport implements SessionTransportPort`：状态机 `idle → handshaking → ready → disconnected`；并发 `handshake()` 合流单次执行；`sendCommand` 关联 `pendingCommands`、校验 `response.action === action` 并映射 `ContractCommandError(category, message)`；`subscribeWatch` 校验 `topic` 并按单调 `revision` 过滤旧修订；`subscribeStream` 分发 `StreamDelta`/`StreamReset`/`StreamLagged` 并清理 `SubscriptionRejected`/`SubscriptionClosed`；退订函数幂等；收到 `Goodbye` 或 `onDisconnect` 时置 `disconnected` 并拒绝全部在途命令。
  2. `src/recovery.ts`（`recoverLaggedStream` 多页补齐修正）：
     - 核查后端 `crates/transcript/src/store.rs`：`session_history_page`（`subagentSessionId: null`）按 `backward_from_latest` 从最新轮次倒序翻页，只返回主会话条目，`persistedWatermarkSeq` 为当前代际全库已落盘全局最大 `eventSeq`（而非单页最大值）。
     - 因此收到 `StreamLagged { generation, watermarkEventSeq }` 时必须按以下严格步骤恢复：
       1. **先幂等退订旧滞后订阅**，防止补齐期间新增量交叉错序；
       2. **按页倒序循环调用 `session_history_page`**：记录本地滞后前最后应用的主流水位 `localAppliedSeq`。第一页校验全局水位（若遇 `hasWriteGap: true` 或无更多页直接终止补齐并如实标记缺口提示，防死循环），随后沿 `nextCursorTurn` 向更早轮次翻页，**直到同时满足：① 至少已拉取最新首页且全局 `persistedWatermarkSeq >= watermarkEventSeq`（或 `hasWriteGap` / `nextCursorTurn == null` 有界收敛），且 ② 当前页内最小主条目序号 `minPageEventSeq <= localAppliedSeq + 1` 或 `nextCursorTurn == null`**，方可将全部收集到的历史页按时间顺序应用至投影；
       3. 若恢复期间检测到 `generation` 已变化（等价换代），按 `StreamReset` 逻辑重置本地投影；
       4. 对当时已展开且处于活跃状态的每个 `subagentTimelines[subId]`，额外并发/串行刷新一次 `session_subagents_list` 与对应子历史 `session_history_page`（`subagentSessionId: subId`），弥补主查询不包含子条目 SQL 过滤带来的子面板盲区；
       5. 最后以 `{ generation, lastEventSeq: Math.max(localAppliedSeq, latestMainPersistedSeq) }` 重新订阅 `CursorStream`。

### 3. 纯逻辑时间线投影引擎与多节点容器（`WP2`，`src/timeline.ts`）
- **多节点命名空间容器**：`MultiNodeSessionStore` 以 `sessionKey = "${nodeId}::${sessionId}"` 隔离，会话 ID 与游标不跨节点比较。
- **单调快照与实时增量去重规则（修正 `applyHistoryPage` 覆盖竞态）**：
  - `ProjectedTimelineItem` 必须同时记录首次定位键 `anchorSeq` 与最近一次更新序号 `lastItemEventSeq`；
  - `TimelineHistoryItem.text` 在存储层已合并完整文本（哪怕其 `mergeMode` 标记为 `"append"`）。因此 **`applyHistoryPage` 对所有命中项一律执行整体快照替换，绝不执行 `+=` 拼接**；且仅当目标项尚不存在或 `historyItem.stamp.eventSeq >= existing.lastItemEventSeq` 时才写入/更新，防止异步翻页返回旧快照把更新的实时增量覆盖回退；
  - **子会话历史分页返回的是全局 `persistedWatermarkSeq`，绝不能用子会话分页的 `persistedWatermarkSeq` 去推进主会话 `CursorStream` 的 `lastEventSeq`**（`lastEventSeq` 仅由主会话增量与主会话恢复补齐推进）；
  - `applyStreamDelta`：仅在 `stamp.generation === currentGeneration` 且 `stamp.eventSeq > existing.lastItemEventSeq` 时对目标 `itemKey`（按 `delta.subagentSessionId` 分流至主列表或 `subagentTimelines[subId]`）执行原位更新（`mergeMode === "append"` 拼接文本，`mergeMode === "replace"` 覆盖正文与 `approvalCard`/`delegation`/`isComplete`）；不存在时按 `stamp.anchorSeq` 顺序插入。
- **块级投影与纯数据解析（`buildRenderBlocks`）**：
  - 连续 `>= 2` 条相邻只读探索工具（无审批/非只读打断）自动聚合为 `ReadOnlyToolGroupBlock`（单条保持独立卡片）；
  - 结构化 Diff 解析（提取 fenced `diff` / unified diff 片段为只读数据行，不生成 HTML 字符串）；
  - 大输出摘要截断（如 `> 24` 行或 `> 2000` 字符）与合法 `[a-z0-9-]{16,64}` `auriga-blob://localhost/<id>` 提取。

### 4. 受控安全时间线原语与无头控件（`WP3`，`clients/apps/desktop-workbench/src/components/`）
- **严格分层与 Vitest/Playwright 分工**：
  - 所有组件位于 `src/components/`，仅导入 `@auriga/contract-client` 与 `../styles/*`，绝不导入 `../workbench/*`；
  - **测试分工（不引入 `jsdom`）**：`WP3` 在 `clients/tests/unit/timeline*.test.ts` 与 `components*.test.ts` 中通过纯 Node Vitest 验证组件层导出的无 DOM 辅助模型（Diff 行解析、大输出截断、URL 协议安全过滤、`PermissionOptionWire` 映射）；所有 `.tsx` 真实渲染、Kobalte 交互、`Range` 按钮加载、防重禁用与防 XSS 断言由 `WP4` 在 Playwright `chromium` + `webkit` 双内核端到端实测验证。
- **`auriga-blob` `Range` 加载注入解耦（防跨内核拦截）**：
  - `ToolCallCard` 不直接构造或 `fetch` `auriga-blob://` 协议，而是消费通过上下文/props 注入的 `loadBlobRange(blobId: string, start: number, endInclusive: number): Promise<{ text: string; contentRange: string | null; status: number }>`；
  - 在 Tauri 运行时，由 `DesktopBridgePort` 经 `fetch(resolveBlobUrl(nodeId, blobId), { headers: { Range: "bytes=..." } })` 真实命中 `auriga_desktop` 的 `auriga-blob` 协议处理器；
  - 在 Vite 预览 / Playwright 双内核测试环境下，由 `HostPlatformPort` 测试桩映射到同源 HTTP 路径 `/__mock_blobs/<blobId>`（交由 Playwright `page.route` 返回真实 `206` 与安全头并断言 `Range` 请求头），彻底规避标准浏览器拒绝 `auriga-blob://` 自定义 scheme 的问题。
- **组件清单**：`ConfirmDialog.tsx`（`@kobalte/core` `AlertDialog`）、`SelectField.tsx`（`@kobalte/core` `Select`）、`MessageCard.tsx`、`ReasoningBlock.tsx`、`ToolCallCard.tsx`、`ReadOnlyToolGroup.tsx`、`DiffView.tsx`、`SubagentDelegationCard.tsx`、`ApprovalCard.tsx`、`TimelineView.tsx`。全部严格零 `innerHTML`，任何未知/危险协议链接（`javascript:` / `data:` / `vbscript:`）一律降级为纯文本 `<span>`。

### 5. 核心多栏桌面工作台、`?smoke=1` 兼容入口与 Mock 驱动（`WP4`）
- **样式写范围**：`WP4` 拥有 `clients/apps/desktop-workbench/src/styles/` 写权限（因 `WP4` 强依赖 `WP3`，合并顺序串行推进无并发写冲突），补齐三栏工作台、侧栏列表、队列角标、附件芯片与弹窗样式。
- **与 M3-1 `desktop-smoke.spec.ts` 干净隔离兼容**：
  - 在 `clients/apps/desktop-workbench/src/app.tsx` 锁定唯一机制：**`location.search` 含 `?smoke=1` 时挂载纯净的 `DesktopSmokeApp`，默认 `/` 路径干净挂载正式 `DesktopWorkbenchApp`**（绝不向生产工作台顶栏塞入 `Inject Wide Row` / `Start Burst` 测试按钮）；
  - 同步在 `WP4` 将 `clients/tests/e2e/desktop-smoke.spec.ts` 的访问路径改为 `await page.goto("/?smoke=1")`，完整保留 M3-1 `DESK-006` 全部冒烟回归断言；新工作台全部 E2E 测试（`WKBN-003`~`WKBN-006`）在 `/` 路径下运行。
- **SolidJS `createStore` 路径级状态与功能链路**：
  - 使用 `createStore` 按 `sessionsByKey["${nodeId}::${sessionId}"]` 组织状态，收到 `StreamDelta` 时按条目索引定点更新 `text` / `isComplete` / `approvalCard`，不在增量刷新时替换外层组件树，确保输入框聚焦稳定；
  - 新建会话表单的 Harness 选择 `SelectField` 在 M3-2 提供内置预设选项（`codex`、`pi`）并支持输入自定义 ID（不越界依赖 M3-3 的动态 Harness 配置接口）；
  - 按 `WelcomeFrame.grantedScope` 精确裁剪（`local_admin` / `remote_notifier` / `unknown` 隐藏新建会话、输入区与审批交互）；
  - 浏览历史仅用 `session_history_page` + `session_subagents_list`（零拉起底层进程）；运行中支持继续入队、取消运行（`session_cancel`）、`<input type="file">` 前置校验 `<= 16 MiB` 经原始字节 IPC 暂存并显示待发芯片，移除时调用 `blob_lease_release`；彻底删除先弹出 `ConfirmDialog` 再发 `session_delete_hard`。
- **`MockWorkbenchTransport`**：独立于 Tauri 运行时的内存传输桩，支持构造多会话多页快照、流式 `Append`/`Replace`、跨多轮 `StreamLagged`、`StreamReset`、连续只读工具、大输出同源 `/__mock_blobs/` 分片、子 Agent 嵌套分页、多选项审批、恶意 XSS 载荷注入与 `grantedScope` 切换。

## Risks / Trade-offs

- **[Risk] 高频流式 `StreamDelta` 下 `createStore` 局部刷新在 WebKit 下引发输入法/焦点抖动** → **缓解**：路径级更新仅触及目标消息条目节点，并以 Playwright `webkit` + `chromium` 连续打字断言直接实测守门。
- **[Risk] `tauri::ipc::Request` 原始字节上传与前端 `headers` 编码** → **缓解**：在 `WP1` 补充 `auri_desktop` 头部解析与 `16 MiB` 超限校验单测，确保中文或特殊 `mediaType` 头合法校验、非法 `blobId`（复用 `validate_blob_id`）即时拒绝。
- **[Risk] 无物理 macOS / Linux 机器真机视觉验收** → **缓解**：依靠 Playwright 本地与 CI `webkit` + `chromium` 双内核测试覆盖跨内核渲染与安全区几何，真机屏幕观感如实记 `not-run`。

## Migration Plan

1. 严格按 `WP1` → `WP2` → `WP3` → `WP4`（先 `WP1`/`WP2`，再 `WP3`，最后 `WP4`）合并顺序实施；
2. 零数据库 Schema 迁移、零 `auriga-contract` 线上线格式变更。
