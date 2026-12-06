# Design: 多节点会话 Store 状态机、草稿/租约隔离与子代理门禁冒泡（F-02）

## Context

动机、约束与并行隔离边界见 [proposal.md](proposal.md)。前置协议单 `C-01`（`#317`）与 `C-02`（`#319`）已合入 `origin/main` 并在 `clients/packages/contract-client/src/generated/contract.ts` 生成完整 TypeScript 契约类型，底座单 `F-01`（`#318`）也已建立三主题样式与壳层插槽。当前 `@auriga/contract-client/src/timeline.ts` 仅投影了部分旧字段且未提供主子会话树门禁聚合；`workbench-store.ts` 将 `pendingAttachments` 放在根级单一数组并在切换节点时直接清空却不释放租约、缺失活跃回合状态机与筛选防跳台守卫、缺失每会话草稿/引用芯片隔离与零落库外部预览槽位；`mock-transport.ts` 仍将 `alpha-appr-sub` 外层 `subagentSessionId` 设为 `null` 且未实现 `C-01`/`C-02` 新增指令。

## Goals / Non-Goals

**Goals:**
- 在 `timeline.ts` 一次性补齐全部新增与历史结构化字段投影，并建立任意深度主子会话树待决审批/提问去重聚合与祖先冒泡能力。
- 在 `workbench-store.ts` 落地活跃回合状态机、当前会话防跳台守卫、复合键草稿/引用/附件隔离与四类 `blob_lease_release` 清理、以及独立 `externalPreviewThread` 内存槽位，同时维持对旧 `DesktopWorkbenchApp.tsx` 的向后兼容。
- 在 `mock-transport.ts` 修正子会话审批归属、补充二级嵌套孙会话审批夹具，并完备化全部 `C-01`/`C-02` 新契约确定性 Mock 响应（覆盖本机与远程节点通道）。

**Non-Goals:**
- 不修改任何 `crates/*` Rust 源码与契约自动生成文件 `generated/contract.ts`。
- 不修改旧版 `DesktopWorkbenchApp.tsx`、`DesktopSmokeApp.tsx` 或 `RawInspectorDrawer.tsx`。
- 不在本变更中实现 `F-03..F-07` 的具体固体 UI 视图组件（仅在状态层与 Mock 夹具层打好真源与契约底座）。

## Decisions

### 1. `ProjectedTimelineItem` 全字段结构化投影与既有构造点兼容
- **字段建模**：在 `clients/packages/contract-client/src/timeline.ts` 的 `ProjectedTimelineItem`（及 `workbench-store.ts` 的 `MutableTimelineItem`）新增六个只读必填可空字段：
  - `fileDiff: FileDiffPayload | null`
  - `turnUsage: TurnUsagePayload | null`
  - `compactedAtMs: number | null`
  - `payloadRawBytes: number | null`
  - `planChecklist: PlanChecklistPayload | null`
  - `elicitationCard: ElicitationCardPayload | null`
  保持与既有的 `delegation`、`approvalCard`、`promptStatus` 一致的 `T | null` 风格，兼容 `tsconfig` 开启的 `exactOptionalPropertyTypes: true`。
- **单调覆盖与空值保护**：`historyItemToProjected` 完整透传上述六个字段（缺省转 `null`）；`mergeDeltaIntoList` 在新增条目时透传 `fileDiff`/`turnUsage`/`planChecklist`/`elicitationCard`（`compactedAtMs: null`、`payloadRawBytes: null`），在原位更新已有条目时仅当 `delta.xxx != null` 才覆盖更新结构化载荷（显式 `null` 不清零已有元数据），并原样保留 `current.compactedAtMs` 与 `current.payloadRawBytes`。`workbench-store.ts` 的 `mergeStreamDelta` 主时间线快路径同步更新上述字段。
- **既有手写字面量补齐**：同步为 `WorkbenchShellPreview.tsx`、`contract-client-timeline-recovery.test.ts`、`timeline-helpers.test.ts` 与 `workbench-ops-inspector.test.ts` 中手写构造 `ProjectedTimelineItem` 的静态样本补齐 6 个 `null` 字段，避免破坏类型检查。

### 2. 主子会话树待决门禁聚合 `collectSessionTreePendingGates(state)`
- **全树拓扑构建与环防御**：结合 `state.subagentIndex` 与 `state.mainItems` 及全部 `state.subagentTimelines[*].items` 中 `kind === "subagent_delegation"` 条目的 `delegation` 元数据构建 `parentBySubagent: Map<string, string>`（显式忽略指向根 `state.sessionId` 的父边以及 `parentSessionId === subagentSessionId` 自环边）。从任意 `subagentSessionId` 沿 `parentBySubagent` 向上回溯生成从顶层直属子会话到当前节点的 `ancestryPath`（遇到 `visited` 已访问节点或超过安全深度阈值立即终止防死循环）。
- **条目全树去重与防僵尸计数**：同一条 `approval_card` 或 `elicitation_card` 可能因历史/兼容同时出现在父子投影或经历多次增量状态更新。聚合器扫描根 `mainItems` 与所有 `subagentTimelines[*].items`，按 `approvalId`（或 `elicitationId`）归并并始终取 `lastItemEventSeq` 最大（相等时取深度更深者）的最新记录作为权威当前态，最终仅保留 `status === "pending"` 的记录（终态 `approved`/`submitted`/`cancelled` 自动退场）。
- **向上冒泡汇总计数**：对每条活跃 `pending` 门禁，遍历其 `ancestryPath` 中每一个子会话节点（含自身及直接/间接祖先）累加 `pendingApprovalCountBySubagent[id]` 与 `pendingElicitationCountBySubagent[id]`，使父级及顶层折叠 `SubagentDelegationCard` 能直接读取到整棵子树（含孙会话）的待决角标总和。返回值按 `depth` 升序 → `anchorSeq` 升序 → `itemKey` 字典序排列。

### 3. `workbench-store.ts` 状态机、防跳台守卫、复合键草稿/租约与外部预览槽位
- **活跃回合生命周期状态机**：
  - `hasLiveRunningWork(summary, timeline)`：当且仅当 `summary?.isRunning === true`、或 `subagentIndex` / 委派卡片存在 `status === "running"` 的子代理、或主/子时间线中存在尚未定稿的非阻塞门禁条目（`!item.isComplete && item.kind !== "approval_card" && item.kind !== "elicitation_card"`）时返回 `true`；一旦回合完结、不再存在未完结正文/工具流且子代理全部收敛，返回 `false`（彻底消除卡在 `"running"` 无法回落 `"done"` 的死锁）。
  - `isThreadBlockedOnUser(summary, timeline)`：调用 `collectSessionTreePendingGates(timeline)` 判定是否存在待决审批或待决提问，或在时间线尚未载入时兜底参考 `(summary?.pendingApprovals ?? 0) > 0`。
  - `computeThreadLifecycleStatus(summary, timeline)`：按严格优先级 `"approval"`（全树待决审批 > 0 或摘要 `pendingApprovals > 0`）→ `"question"`（全树待决提问 > 0）→ `"running"`（`hasLiveRunningWork`）→ `"done"`（主时间线非空）→ `"idle"` 确定性归约。
- **解耦主动筛选与防跳台守卫**：
  - 将用户主动切换筛选保存于 `state.sidebarStatusFilter`（`"all" | "blocked" | "running" | "done" | "archived"`）与 `state.sidebarNodeScope`（`"all" | string`），以及当前锁定会话 `state.pinnedSessionKey`。
  - `canKeepActiveThreadPinned(summary, sessionNodeId, nodeConnected, statusFilter, nodeScope)` 显式接收会话所属 `sessionNodeId` 并仅验证目标会话所属节点存在且在线、符合 `nodeScope` 且归档态与 `statusFilter === "archived"` 一致——**故意不校验动态状态胶囊（`blocked`/`running`/`done`）**，从而确保用户打开会话后，即便卡片审批完成导致会话从 `approval` 转为 `running` 再到 `done`，画布仍牢牢固定原会话不发生跳台。仅当用户通过 `applySidebarFilter(...)` 主动点击侧栏筛选或范围开关时，才按 `matchesSidebarFilter(...)` 在不满足新条件时切换选中的会话。
- **复合键草稿/引用芯片/附件隔离与四类租约释放（原 `#283`）**：
  - 通过 `makeSessionKey(nodeId, sessionId)` 与 `makeExternalPreviewKey(nodeId, harnessId, nativeSessionId)` 在 `state.composerDraftsByKey` 字典中独立维护 `{ text, mentions, pendingAttachments }`（保留当前活动作用域缺省键兜底以兼容未选中会话时直接调用 `addPendingAttachment` 的旧调用模式）；
  - 为保持与旧 `DesktopWorkbenchApp.tsx` 及既有单测 100% 兼容，Store 仍暴露同步投影数组 `state.pendingAttachments`，但任何节点/会话切换（`switchActiveNode`、`selectNodeAndSession`、`selectSession`）与外部预览打开/关闭均只更新指针并重新投影目标作用域的 `pendingAttachments`，**严禁清空原会话草稿与附件**；
  - `createWorkbenchStore(options?: WorkbenchStoreOptions)` 支持注入可选回调 `releaseBlobLease?: (nodeId: string, blobId: string, reason: BlobLeaseReleaseReason) => void | Promise<void>`（未传入时仅完成本地隔离清理并记录释放事件，绝不让旧 `DesktopWorkbenchApp.tsx` 在未切走前重复发指令）。在四类清理路径调用对应租约释放：① `removePendingAttachment`（`"remove_attachment"`）；② `removeSessionLocally`（`"session_delete_hard"`）；③ `disconnectRemoteNode` / `removeRemoteNode`（`"remote_node_disconnect"` / `"remote_node_remove"`，清扫该节点所有常规与外部预览草稿键，并同步置空归属于该 `nodeId` 的 `externalPreviewThread`）；④ 离开未接管的 `externalPreviewThread`（`"leave_external_preview"`）。单次释放回调若抛出或返回 Rejected Promise，通过 `try/catch` 与 `.catch()` 孤立吸收以保证其余 `blobId` 释放与状态清理不受阻断。
- **零落库外部预览槽位**：
  - `state.externalPreviewThread` 保存 `{ key, nodeId, harnessId, nativeSessionId, workspacePath, title, items, truncated }`；
  - `openExternalPreviewThread` 绝不将条目推入 `state.sessions` 或 `nodesById[*].sessions` 或 `timelinesByKey`；切回普通会话、切换节点、点击归档筛选或调用 `clearExternalPreviewThread` 时销毁该槽位并释放其未发附件租约；调用 `adoptExternalPreviewThread(registeredSessionId)` 时销毁 `externalPreviewThread`，若 `ext::...` 键存在非空草稿/引用/附件且目标 `makeSessionKey(preview.nodeId, registeredSessionId)` 尚无内容，则将其迁入目标会话键后再删除 `ext::...` 僵尸键（否则仅删除 `ext::...` 键），激活目标 `registeredSessionId` 并全程不误发 `releaseBlobLease`。

### 4. `mock-transport.ts` 夹具对齐与全量新契约响应
- **修正子/孙会话审批真实帧结构**：
  - 将 `alpha-appr-sub`（`appr-sub-2`）移至 `sub1Page0` 且外层 `subagentSessionId: "sub-sec-1"`；在 `nestedSubPage0` 新增孙会话待决审批 `nested-appr-grandchild`（`approvalId: "appr-grandchild-1"`，外层与内层 `subagentSessionId: "sub-nested-2"`）；`subagentsBySession` 补齐 `sub-nested-2`（`parentSessionId: "sub-sec-1"`）并支持 `session_subagents_list` 按 `parentSessionId` 精确过滤；`approval_decide` 与 `resolveApprovalRemotely` 按实际卡片归属透传外层 `subagentSessionId` 并同步回写对应历史页条目终态。
  - 为不改写旧 `DesktopWorkbenchApp.tsx` 而保持双内核回归 `WKBN-004` 通过，仅在 `clients/tests/e2e/desktop-workbench.spec.ts` `WKBN-004` 第 185 行前加 1 行展开 `subagent-toggle-sub-sec-1`（恰好真实验证了子会话展开后呈现审批卡的行为）。
- **完备化新契约响应与严格权限矩阵**：
  - **会话与工作区新契约**（本机 `local_owner` 与远程 `remote_client` 通道通过；`local_admin` 与 `remote_notifier` 返回 `unauthorized`，同时同步为 `handleRemoteNodeFrame` 的 `session_history_page` 与 `session_subagents_list` 补齐 `canReadRemote` 守卫）：支持 `session_rename`、`session_config_update`（含 `codex`/`agy`/`pi` 差异化 `models` 与 `permissionModes`）、Worktree 创建/Fork/归档清理、`elicitation_respond`、`workspace_files_list`、`workspace_read_file`（精确遵循 `WorkspaceReadFileResult` 协议：相对路径穿越 `../` 或绝对路径返回 `invalid_request`；单文件 `> 524288` 字节超限返回成功响应 `{ exceedsSizeLimit: true, isBinary: false, content: null, baseContent: null, contentBlobId: null, baseContentBlobId: null, byteLen }`；二进制返回 `isBinary: true` 与 `content: null`；`includeBase` 下 `content + baseContent` 合计 UTF-8 字节 `<= 131072` 时内联返回，超出 `131072` 且单文件 `<= 524288` 时置空内联并通过 `contentBlobId` / `baseContentBlobId` 走 Blob 旁路读取）、`blob_lease_release` 以及 `planChecklist` / `fileDiff` / `turnUsage` / `compactedAtMs` / `payloadRawBytes` / `elicitationCard` 确定性样本；
  - **本机管理新契约**（仅本机 `local_owner` / `local_admin` 通道允许；远程 `remote_client` 含 `handleRemoteNodeFrame` 与 `remote_notifier` 调用一律返回 `unauthorized`）：支持 `pairing_request_decide` 角色降级/防越权提级与 `host_concurrency_update`（`1..=16` 范围）。

## Risks / Trade-offs

- **修改 `ProjectedTimelineItem` 必选字段触发既有测试字面量编译错误** → 已在规划阶段全仓检索全部 4 处手写字面量位置（`WorkbenchShellPreview.tsx`、`contract-client-timeline-recovery.test.ts`、`timeline-helpers.test.ts`、`workbench-ops-inspector.test.ts`），在 `WP1` 一并补齐 `null` 并运行 `check:static` 全量验证。
- **修正 `mock-transport.ts` `alpha-appr-sub` 外层 `subagentSessionId` 对既有 `WKBN-004` E2E 的影响** → 在 `WKBN-004` 断言 `approval-subagent-appr-sub-2` 前先展开 `subagent-toggle-sub-sec-1`，不改动旧版 `DesktopWorkbenchApp.tsx` 并真实消除假阳性夹具问题（彻底的顶部冒泡横幅 UI 交由 `F-04` `#312` 与 `I-01` `#316` 落地）。
- **旧 `DesktopWorkbenchApp.tsx` 仍自带 `handleRemoveAttachment` 发送 `blob_lease_release` 逻辑** → Store 的 `releaseBlobLease` 采用显式可选回调注入（默认不自行发送网络命令），避免未注入的旧入口重复发包，同时新接入的消费者或单测可注入真实传输调度完成四类场景全覆盖。
