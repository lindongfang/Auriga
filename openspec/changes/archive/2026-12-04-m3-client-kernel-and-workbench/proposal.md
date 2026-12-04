# M3-2：客户端响应式传输内核与核心会话桌面工作台

## Why

M3-1 已交付 Tauri v2 分离桌面壳、`AttachedOwnerPipe` 附着、`auriga-blob` 安全协议与 SolidJS + Playwright 双内核工程基座。现在需要补齐桌面壳双向控制帧事件推送，在 `@auriga/contract-client` 落地完整的 `Command`/`Watch`/`CursorStream` 响应式传输内核，并在 `@auriga/desktop-workbench` 实现全部受控安全时间线原语与核心多栏会话工作台，交付日常可用的桌面会话与权限审批闭环。

## Success Criteria

- 已确认的范围与前置约束（对应用户选定的 Milestone 3「S1 + 3 变更」第 2 刀）：
  1. 严格维持 `auriga-contract` `PROTOCOL_VERSION = 1` 与既有线上帧线格式零破坏，不修改 `control.db` / `transcript.db` Schema；
  2. 保持 `@auriga/contract-client` `"lib": ["ES2023"]`、零 DOM 与零 `@tauri-apps/*` 耦合，保持 `@auriga/desktop-workbench` 内部 `styles → components → workbench` 单向分层与零 `innerHTML` 安全红线；
  3. 仅拥有 Windows 物理设备，前端安全与跨内核布局继续以本地与 CI 的 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核门禁验证，真机视觉外观缺口严禁凭推断代签；
  4. 不破坏 M3-1 已归档的 `DESK-001`~`DESK-006`（含 `desktop-smoke.spec.ts`）既有能力与用例。
- 可验证编号成功判据：
  - `SC1`（桌面壳双向控制帧推送与预握手复用）：`AttachedOwnerClient` 与 `auri-desktop` 将服务端异步下行 `ServerFrame` 实时定向转发至主窗口事件通道，并在 `DesktopBootstrapState` 透传权威 `WelcomeFrame` 协商元数据；前端 `DesktopBridgePort` 完整接入 `sendFrame`、`onServerFrame` 与 `stageEphemeralBlob`，桌面传输适配器复用已握手授权而不重复发送 `ClientFrame::Hello`。
  - `SC2`（`@auriga/contract-client` 纯协议响应式传输内核）：在零 DOM/零 `@tauri-apps/*` 前提下实现 `FrameSessionTransport`（标准首帧握手与预握手复用、强类型 `sendCommand` 与幂等 `requestId`、并发乱序响应、分类公开错误、`Watch` 状态缓存与幂等退订、`CursorStream` 游标续接 / `StreamReset` 换代通知 / `StreamLagged` 降级与分页补齐重续、`SubscriptionRejected` / `SubscriptionClosed` / `Goodbye` 清理在途命令）以及按 `(nodeId, sessionId)` 隔离的多节点状态模型。
  - `SC3`（时间线归并投影模型）：实现纯逻辑时间线投影引擎——按 `anchorSeq` 稳定键原位更新条目、严格区分 `Append` 拼接与 `Replace` 覆盖语义、隔离主会话与子 Agent 作用域（`subagentSessionId`）、支持主倒序 / 子正序分页与实时增量去重衔接、连续只读探索工具自动折叠为摘要组，以及结构化 Diff 解析与大输出预览/合法 `auriga-blob` 引用提取。
  - `SC4`（受控安全时间线原语 `components/timeline/`）：落地对话消息、思考折叠块、工具调用卡（大输出封顶高度摘要预览，支持原地展开长输出或经 `auriga-blob` `Range` 分片按需拉取全文；连续只读工具自动折叠组）、结构化代码 Diff 视图、父步骤内子 Agent 委派正序分页展开卡片，以及严格权限审批卡（原样渲染全部 `PermissionOptionWire` 选项并回传选定 `optionId` 或取消裁决，支持主/子会话审批状态同步）；全部组件零 `innerHTML`、零原生 `<select>`。
  - `SC5`（核心多栏工作台与共享队列输入 `workbench/`）：采用 SolidJS `createStore` 实现多栏工作台——左侧会话树侧栏（订阅 `WatchTopic::SessionsSummary` 与按需 `session_list`，支持按 `(nodeId, sessionId)` 隔离、按 `grantedScope` 控制交互入口、新建会话、点击切换零进程拉起加载首屏快照与向上倒序分页、归档筛选与带 `@kobalte/core` 二次确认弹窗的硬删除）；底部共享输入区支持运行中免顶号入队提示词、取消运行（`session_cancel`）、经本机旁路上传临时附件与取消移除时调用 `blob_lease_release` 释放租约，且高频增量更新期间输入框焦点稳定。
  - `SC6`（跨内核安全、样式与工程全绿）：通过 `npm run check:web`（含 TS 严格检查、ESLint `eslint-plugin-solid`、`security-boundaries.test.mjs`、`workspace-boundaries.test.mjs`、Vitest 并发单测及 Playwright `chromium` + `webkit` 双内核回归——覆盖恶意 XSS 载荷零脚本执行、高频流式输入聚焦、三平台 `data-platform` 安全区与 `.scroll-region` 零外溢），以及全仓 `npm run check`、`npm run build:rust` 与 `--features desktop-shell` 校验。
- 非目标（明确排除）：
  - 不包含 M3-3 的外部原生会话只读浏览与自动登记恢复 UI、`RawInspector` 原始载荷检查器、工作区/Harness 启动配置管理与原生目录弹窗、`host_backup_create` 备份恢复 UI、`host_doctor` 诊断视图，以及真实 Codex / Pi 全链路桌面联合验收；
  - 不包含 Milestone 4 的远程多节点网络接入、设备配对指纹审批弹窗、远程网关热开关与纯远程客户端模式。

## What Changes

- **桌面壳双向事件桥接（`desktop-shell`）**：
  - `crates/host/src/desktop/attached_pipe.rs` 与 `crates/host/src/bin/auri_desktop.rs` 新增服务端异步 `ServerFrame` 回调并定向推送主窗口 `auriga://server-frame` 事件（不向非主窗口广播，保持最小 `capabilities`）；`DesktopBootstrapState` 增补权威 `WelcomeFrame` 元数据（`protocolVersion`、`productVersion`、`acceptedFeatures`），避免前端重连重复握手。
- **纯协议传输内核与多栏桌面工作台（新增能力 `desktop-workbench`）**：
  - `clients/packages/contract-client/` 新增传输层 `FrameSessionTransport`、`StreamLagged` 恢复协调器与纯逻辑时间线归并投影模型（含 `(nodeId, sessionId)` 多节点状态容器、只读探索工具折叠、Diff 解析、大输出与 `auriga-blob` 提取）；
  - `clients/apps/desktop-workbench/` 新增基于 `@kobalte/core` 的无头确认弹窗/选择器组件、`src/components/timeline/` 全套受控安全时间线与严格审批原语、`src/workbench/` SolidJS `createStore` 多栏会话工作台、Tauri 传输桥接与独立预览 Mock 传输驱动，并补全 Vitest 单测与 Playwright Blink + WebKit 双内核端到端回归测试。

## Capabilities

### New Capabilities
- `desktop-workbench`: 定义 `@auriga/contract-client` 纯协议响应式传输与时间线投影内核，以及 `@auriga/desktop-workbench` 受控安全时间线原语、严格权限审批、多栏会话工作台、共享免顶号队列输入、临时附件管理与跨内核防 XSS/防溢出门禁的对外可观察行为。

### Modified Capabilities
- `desktop-shell`: 补充桌面壳向主窗口定向实时推送异步控制帧事件、透传预握手权威元信息，以及前端桌面桥接复用已有握手授权而免重复 `Hello` 握手的双向桥接行为。

## Impact

- **后端宿主模块**：`crates/host/src/desktop/attached_pipe.rs`、`crates/host/src/bin/auri_desktop.rs`、`crates/host/tests/`（`auriga-contract` 线上格式零变更，数据库 Schema 零变更）。
- **前端工作区**：`clients/packages/contract-client/src/`、`clients/apps/desktop-workbench/src/`、`clients/tests/`（维持 `@auriga/contract-client` `"lib": ["ES2023"]` 与零 DOM/Tauri 边界，保持 `workspace-boundaries.test.mjs` 与 `desktop-smoke.spec.ts` 兼容）。
- **文档与后续变更**：`docs/roadmap.md`（按需更新基线进度）；为后续 M3-3（外部原生会话、配置/备份/诊断运维视图与真实 Codex/Pi 全链路桌面联调）铺平会话工作台主界面。

## Exploration

- **确认依据与基线核对**：
  - 本变更为用户确认的 Milestone 3「S1 + 3 变更」第 2 个正式变更（继 PR #262 归档 M3-1 后顺延推进）。
  - 已核查仓库当前代码：`crates/control-plane/src/ingress/session.rs` 已完整实现 `WatchTopic::HostStatus` / `WatchTopic::SessionsSummary` 实时广播与 `CursorStream` 游标/`StreamReset`/`StreamLagged` 协议流，`crates/contract` 已导出全部 17 类指令至 `contract.ts`；仅 `crates/host/src/bin/auri_desktop.rs` 缺下行 `ServerFrame` 推送至 WebView 的事件桥接，已在本变更 `WP1` 覆盖。
- **术语与 ADR 核查**：
  - 复核 `docs/glossary.md`（无阻断性未定义新术语）；
  - 本变更完全落实既有 ADR-0006、ADR-0011、ADR-0017、ADR-0018 与 ADR-0019，不引入新的架构级分歧，无需新增 ADR。
