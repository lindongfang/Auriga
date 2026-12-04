# Tasks

## 1. 桌面壳双向帧事件桥接、原始字节上行与预握手复用（WP1）

- [x] 1.1 WP1 在 `crates/host/src/desktop/` 与 `crates/host/src/bin/auri_desktop.rs` 抽离 `DesktopEventEmitter` trait 与 `forward_server_frame_to_main`（固定 `MAIN_WINDOW_LABEL = "main"` / `"auriga://server-frame"`），在 `AttachedOwnerClient` 新增单锁内原子排空转直通的 `set_server_frame_callback` 并扩展 `DesktopBootstrapState` 透传完整 `WelcomeFrame` 字段与 `connected` 状态；在 `auri_desktop.rs` 绑定 `emit_to` 并于首次 `desktop_bootstrap_state` 幂等开启转发；将 `desktop_stage_ephemeral_blob` 升级为 `tauri::ipc::Request` 原始字节（`InvokeBody::Raw`）+ `x-auriga-*` 头校验（`<= 16 MiB`），补齐 `crates/host/tests/` 集成与单测；完成判据：`PV2`（`DESK-004`、`DESK-005`、`DESK-007`）全绿通过，零广播至非主窗口、零早期丢帧与零重复握手。

## 2. `@auriga/contract-client` 传输内核与纯逻辑投影引擎（WP2）

- [x] 2.1 WP2 在 `clients/packages/contract-client/src/` 实现 `transport.ts`（`RawFrameChannel`、`FrameSessionTransport` 完整状态机、预握手与 `connected` 校验、并发乱序 `Command`、`ContractCommandError` 分类、`Watch` 修订过滤、幂等退订与 `Goodbye`/断连清理）与 `recovery.ts`（`StreamReset` 与 `StreamLagged` 先退订再按 `minPageEventSeq <= localAppliedSeq + 1` 多页倒序补齐、`hasWriteGap` 兜底及刷新已展开子会话后重续），严格遵守 `"lib": ["ES2023"]`、`exactOptionalPropertyTypes: true`、零 DOM 与零 `@tauri-apps/*`（不用 `setTimeout`/`crypto`/`URL`/`AbortController`）；完成判据：`PV3` 全绿通过 `WKBN-001` 与 `WKBN-002` 传输/恢复并发单测及 `contract-types.test.ts`。
- [x] 2.2 WP2 在 `clients/packages/contract-client/src/timeline.ts`（及 `index.ts` 重导出）实现按 `(nodeId, sessionId)` 隔离的 `MultiNodeSessionStore` 与纯逻辑时间线归并投影（`applyHistoryPage` 条目级单调快照替换绝不误 `+=`、`lastEventSeq` 防子污染、`applyStreamDelta` 严格区分 `Append`/`Replace` 与 `anchorSeq` 原位更新、主子作用域隔离、连续只读探索工具折叠、结构化 Diff 解析与大输出/合法 `auriga-blob` 提取）；完成判据：`PV3` 全绿通过 `WKBN-002` 纯逻辑归并与边界单测。

## 3. 受控安全时间线原语与无头可访问性组件（WP3）

- [x] 3.1 WP3 在 `clients/apps/desktop-workbench/src/components/` 落地基于 `@kobalte/core` 的无头 `ConfirmDialog.tsx` 与 `SelectField.tsx`，以及 `src/components/timeline/` 全套安全原语（`MessageCard.tsx`、`ReasoningBlock.tsx`、`ToolCallCard.tsx`、`ReadOnlyToolGroup.tsx`、`DiffView.tsx`、`SubagentDelegationCard.tsx`、`ApprovalCard.tsx`、`TimelineView.tsx`），实现大输出摘要与可注入 `loadBlobRange` 按 HTTP `Range` 分片加载全文、连续只读工具折叠、父步骤内子会话正序分页展开、原样多选项审批按钮（非布尔开关）、危险 URL 降级纯文本与零 `innerHTML`，并在 Vitest Node 环境编写 `clients/tests/unit/{timeline,components}*.test.ts` 纯 `.ts` 逻辑与安全辅助单测（`.tsx` 真实渲染交互在 `WP4` 双内核验证）；完成判据：`PV3` 全绿通过组件纯 TS 逻辑单测及 `security-boundaries.test.mjs` 分层/零注入校验。

## 4. 核心多栏桌面工作台、Mock 驱动与双内核回归（WP4）

- [x] 4.1 WP4 扩展 `clients/apps/desktop-workbench/src/workbench/platform-port.ts` 接入 `desktop_send_frame`、`auriga://server-frame` 与 `desktop_stage_ephemeral_blob` 原始字节 IPC（前置校验 `<= 16 MiB`），实现 `TauriFrameTransport`（校验 `connected === true` 复用预握手免重发 `Hello`）与高保真独立 `MockWorkbenchTransport`，并在 `src/workbench/` 与 `src/styles/` 实现基于 SolidJS `createStore` 的 `DesktopWorkbenchApp.tsx` 多栏工作台与样式（`SessionsSummary` 实时订阅、按 `grantedScope` 隐藏越权入口、内置预设 Harness 新建会话、零进程首屏快照与倒序分页、归档筛选与二次确认硬删除、共享免顶号输入队列、`session_cancel`、临时附件上行与移除调用 `blob_lease_release` 释放租约）；在 `src/app.tsx` 锁定 `?smoke=1` 保留纯净 `DesktopSmokeApp` 而 `/` 挂载正式工作台，保留 `src/main.ts` 兼容并同步更新 `docs/roadmap.md`；完成判据：`PV3` 全绿通过。
- [x] 4.2 WP4 更新 `clients/tests/e2e/desktop-smoke.spec.ts` 指向 `/?smoke=1` 维持全部 `DESK-006` 冒烟断言，并编写 Playwright `chromium` + `webkit` 双内核全量端到端回归测试（在 `/` 完整验证 `WKBN-003`~`WKBN-006`：同源 `/__mock_blobs/` `206` 分片、子会话展开、多选项审批防重、队列输入/硬删除/附件租约释放、恶意 XSS 载荷零脚本执行、高频流式增量下输入框零失焦、三平台安全区与 `.scroll-region` 零溢出）；完成判据：`PV4`（`npm run check:web`）与 `PV5`（`npm run check && npm run build:rust`）全绿通过。

## 5. 集成验收与交付检视门禁（WP5）

- [x] 5.1 WP5 锁定本地功能分支干净集成 `commit SHA`（确保 `1.1`~`4.2` 已完成并提交，本项保持未勾选交接），由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `tests.md` 全量执行/环境边界记录及双视角受控两步收敛检视；完成判据：全部阻断问题闭环、精简实测摘要写入 `plan.md` `## Verification Results`，门禁全绿后在纯文档收尾 commit 勾选本项。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{desktop-shell,desktop-workbench}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m3-client-kernel-and-workbench/` 并补齐相对链接层级及文档引用 → ③ 合并新增/修订用例至主归属 `testing/suites/{desktop-shell,desktop-workbench}/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
