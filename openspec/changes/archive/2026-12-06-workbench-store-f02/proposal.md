# Proposal: 重构多节点会话 Store 状态机、草稿/租约隔离与子代理门禁冒泡（F-02）

## Why

承接协议契约单 `#299`（`C-01`）与 `#300`（`C-02`），作为 **Wave 1 前端状态与投影真源单（Track F 2/7，对应 GitHub Issue #309）**，需要在 `@auriga/contract-client` 一次性补齐全部历史与新增时间线结构化字段投影，完备化 `mock-transport.ts` 新契约确定性夹具，并在 `workbench-store.ts` 中收口活跃回合状态机闭环、当前会话防跳台守卫、按复合会话键隔离草稿/引用芯片/附件与四类 `blob_lease_release` 释放、主子会话树待决门禁聚合冒泡及零落库外部预览槽位，同时归口彻底解决历史缺陷 `#281` 与 `#283` 并为 Wave 2 四路并行前端模块提供零冲突状态真源。

## Success Criteria

- **SC1（`@auriga/contract-client` 全字段结构化投影与零耦合约束）**：在 `clients/packages/contract-client/src/timeline.ts` 的 `ProjectedTimelineItem`（及 `workbench-store.ts` 的 `MutableTimelineItem`）一次性补齐 `fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist`、`elicitationCard` 六个结构化字段，支持历史分页回读与实时 `append` / `replace` 增量归并（显式 `null` 不清空既有结构化元数据），并保持 `@auriga/contract-client` 严格零浏览器 DOM / 零 `@tauri-apps/*` 约束。
- **SC2（活跃回合状态机闭环与当前会话防跳台守卫）**：拆分 `hasLiveRunningWork` 与阻塞门禁判定 `isThreadBlockedOnUser`（涵盖待决 `approval_card` 与待决 `elicitation_card`），收敛 `computeThreadLifecycleStatus` 形成 `question -> running -> approval -> done` 确定性闭环，修复运行完结后无法回落 `done` 的死锁；实现 `canKeepActiveThreadPinned` 解耦用户主动筛选切换与活动会话状态流转，杜绝在「待介入 / 运行」筛选下操作卡片导致中间画布跳台。
- **SC3（复合键草稿/引用芯片/附件隔离与四类 `blob_lease_release`，原 `#283`）**：按复合会话键（`${nodeId}::${sessionId}` 与外部预览专用 `ext::${nodeId}::${harnessId}::${nativeSessionId}`）字典隔离维护各会话独立输入草稿文本、`@` 工作区相对路径引用芯片及待发 `pendingAttachments`（向下兼容 `state.pendingAttachments` 镜像供旧入口平滑过渡），发送时仅消费当前会话；在移除未发附件芯片、执行 `session_delete_hard`（`removeSessionLocally`）、断开/移除远程节点及离开未接管外部预览会话四类清理场景中主动按所属 `nodeId` 遍历待发 `blobId` 触发 `blob_lease_release`（单个释放异常隔离捕获）。
- **SC4（整棵主子会话树待决门禁聚合、零落库外部预览槽位与确定性 Mock 夹具，原 `#281`）**：在 `@auriga/contract-client` 与 `workbench-store.ts` 维护根会话及任意深度嵌套子会话（含二级嵌套孙会话）的待决 `approval_card` 与 `elicitation_card` 全树去重聚合及按子树祖先冒泡计数；修正 `mock-transport.ts` 子会话外层 `subagentSessionId` 夹具（补齐孙会话待决审批）并完备化全部 `C-01` / `C-02` 新指令（重命名、模型/权限切换、Worktree、任务清单、多题提问、工作区文件列表与内联+Blob 双源读取、2A 角色降级/防提级、全局进程池与远程节点等价能力）的确定性 Mock 响应；独立维护内存态 `externalPreviewThread` 槽位，确保点击外部历史只读预览绝不推入已登记会话列表、切走即销毁。
- **SC5（物理文件隔离边界、静态门禁与双内核零退化）**：严格限定仅修改 `clients/packages/contract-client`、`workbench-store.ts`、`mock-transport.ts`、必要的 `ProjectedTimelineItem` 手写字面量补齐及对应测试（同步调整 `WKBN-004` 在断言子会话审批前先展开 `sub-sec-1`），零修改 `crates/*` 与旧 `DesktopWorkbenchApp.tsx`；Vitest 单测全覆盖所有状态/投影/Mock 契约，全量 `check:static`、`vite build` 与 Playwright `chromium` + `webkit` 双内核全套既有回归保持全绿。

## What Changes

- **`@auriga/contract-client` 时间线投影与整树门禁聚合（`clients/packages/contract-client/src/timeline.ts`）**：
  - 扩展 `ProjectedTimelineItem` 补齐 `fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist`、`elicitationCard` 并在 `historyItemToProjected` / `mergeDeltaIntoList` 完整透传与单调保留；
  - 导出 `TreePendingApprovalEntry`、`TreePendingElicitationEntry`、`SessionTreePendingGates` 与 `collectSessionTreePendingGates(state)` 纯函数，支持任意深度主子会话树按 `lastItemEventSeq` 最新态去重聚合及祖先路径冒泡计数（带环引用防御）。
- **多节点工作台状态控制器重构（`clients/apps/desktop-workbench/src/workbench/workbench-store.ts`）**：
  - 同步 `MutableTimelineItem` 及 `mergeStreamDelta` 热路径原位写字段；
  - 新增活跃回合状态机（`hasLiveRunningWork`、`isThreadBlockedOnUser`、`isThreadActiveTurn`、`computeThreadLifecycleStatus`）、侧栏筛选与防跳台守卫（`matchesSidebarFilter`、`canKeepActiveThreadPinned`、`applySidebarFilter`）；
  - 新增复合键草稿/引用/附件字典 `composerDraftsByKey`（保留 `state.pendingAttachments` 兼容镜像）、可选 `releaseBlobLease` 注入点与四类租约清理闭环；
  - 新增独立零落库外部预览槽位 `externalPreviewThread` 及 `openExternalPreviewThread` / `clearExternalPreviewThread` / `adoptExternalPreviewThread` 动作。
- **确定性 Mock 夹具升级与兼容字面量补齐（`mock-transport.ts`、`WorkbenchShellPreview.tsx` 及相关测试）**：
  - 修正 `mock-transport.ts` 中 `alpha-appr-sub`（`appr-sub-2`）所在作用域及外层 `subagentSessionId: "sub-sec-1"`，新增孙会话待决审批 `appr-grandchild-1`（`sub-nested-2`），并补齐本机与远程节点通道全部 `C-01`/`C-02` 指令的确定性响应与结构化载荷样本；
  - 补齐 `WorkbenchShellPreview.tsx`、`timeline-helpers.test.ts`、`workbench-ops-inspector.test.ts` 中既有 `ProjectedTimelineItem` 手写字面量的新增 `null` 字段；
  - 扩充 `contract-client-timeline-recovery.test.ts` 与 `workbench-store.test.ts` 单测，并在 `desktop-workbench.spec.ts` `WKBN-004` 中先展开 `sub-sec-1` 再断言 `appr-sub-2`。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 扩展 `@auriga/contract-client` 时间线全字段结构化投影与主子会话树待决门禁聚合冒泡契约，以及桌面工作台状态存储的活跃回合状态机、防跳台守卫、复合键草稿/引用/附件隔离与四类临时 `Blob` 租约释放、零落库外部预览槽位及确定性 Mock 契约覆盖行为。

## Impact

- 受影响前端包：`clients/packages/contract-client`（`src/timeline.ts`）。
- 受影响前端应用：`clients/apps/desktop-workbench`（`src/workbench/workbench-store.ts`、`src/workbench/mock-transport.ts`，以及 `src/workbench/layout/WorkbenchShellPreview.tsx` 样本字面量补齐）。
- 受影响测试资产：`clients/tests/unit/contract-client-timeline-recovery.test.ts`、`clients/tests/unit/workbench-store.test.ts`、`clients/tests/unit/timeline-helpers.test.ts`、`clients/tests/unit/workbench-ops-inspector.test.ts`、`clients/tests/e2e/desktop-workbench.spec.ts`（仅 `WKBN-004` 子会话展开前置点击）。
- 零修改边界：严禁修改 `crates/*` 与旧 `DesktopWorkbenchApp.tsx` / `DesktopSmokeApp.tsx` / `RawInspectorDrawer.tsx`，不新增第三方运行时或构建依赖。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#309`（`[F-02]`）与归口缺陷 `#281`、`#283`、封板原型 [auriga_agent.html](../../../../docs/prototypes/auriga_agent.html) 及已合入 `origin/main` 的前置契约 `C-01`（`#317`）、`F-01`（`#318`）、`C-02`（`#319`）；已确认 `origin/main` 完整包含全部新契约类型定义。
- **既有回归兼容性核查**：已核查 [desktop-workbench 长期规格](../../../../openspec/specs/desktop-workbench/spec.md)、[desktop-workbench 长期测试套件](../../../../testing/suites/desktop-workbench/tests.md)（现存 `WKBN-001..WKBN-020`，本次新用例从 `WKBN-021` 起编）及 `clients/tests/e2e/desktop-workbench.spec.ts`：`WKBN-004` 第 185 行直接断言 `approval-subagent-appr-sub-2` 可见，因修正 `alpha-appr-sub` 外层 `subagentSessionId` 为 `"sub-sec-1"` 后该卡片归属折叠子时间线，需在 `WKBN-004` 断言前先点击 `subagent-toggle-sub-sec-1` 展开以保持旧入口零改动且真实反映后端输出。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md)、[前端模块与样式架构](../../../../docs/architecture/frontend/overview.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有纯 `ES2023` 无 DOM 边界与 `styles -> components -> workbench` 单向分层，无需新增术语或 ADR。
