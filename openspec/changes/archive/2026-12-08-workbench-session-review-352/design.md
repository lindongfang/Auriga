# Design

## Context

`auriga-contract`、`CodexAppServerBackend`、控制面 `SessionActor::handle_review` 与前端 `mock-transport.ts` 已完整实现 `session_review`（`review/start`）及四类 `ReviewTargetWire`（`uncommittedChanges`、`baseBranch`、`commit`、`custom`），但 `@auriga/desktop-workbench` 尚未提供任何用户交互入口。结合 `docs/architecture/frontend.md` 的分层与五道样式防线要求，本变更在纯前端工作台层补齐可控入口、表单校验模型与双内核回归测试。

## Goals / Non-Goals

**Goals:**
- 基于能力权威标记 `capabilities.supportsReview === true`（零驱动名硬编码）与会话状态机严格控制入口显隐及忙碌禁用提示。
- 通过 `InspectorPanel` 与 `CommandCenterModal` 双入口唤起受控 `SessionReviewModal`，支持四类 `ReviewTargetWire` 参数构造与错误提示。
- 提交后经共享 `SessionTransportPort.sendCommand(..., "session_review", ...)` 派发指令，时间线复用既有流式增量管道呈现审查结果与 `FileDiff`。

**Non-Goals:**
- 不修改 Rust 后端协议、控制面或数据库表结构。
- 不在旧版或外部只读预览会话中暴露写操作入口。
- 不将 `SessionReviewModal` 状态持久化到本地存储，避免跨会话误提交旧参数。

## Decisions

### 1. 门控状态机与控制面互斥规则 1:1 对齐（`session-review-model.ts`）

- 将门控拆分为两层返回结果 `{ visible, enabled, blockReason, disabledMessage }`：
  - **严格隐藏（`visible: false, enabled: false`）**：无选中会话、`!capabilities.supportsReview`、`!canWrite`（`remote_notifier` / `local_admin` / `unknown`）、`isExternalPreview === true`、`session.archived === true` 或 `!nodeConnected`。
  - **可见但禁用（`visible: true, enabled: false`）**：对照 `SessionActor::handle_review` 互斥条件，依次判定 `session.isRunning`（`turn_busy`）、`(session.queuedInputs ?? 0) > 0`（`queued_inputs`）、`(session.pendingApprovals ?? 0) > 0 || pendingElicitationsCount > 0`（`pending_gates`），提供明确中文提示与禁发保护。
- 表单构造 `buildReviewTargetPayload` 对 `baseBranch.branch`、`commit.sha` 与 `custom.instructions` 执行 `.trim()` 非空拦截，对 `commit.title` 做可选裁剪（仅非空时传入字符串），与 `ReviewTargetWire` TS 联合类型严格对齐。

### 2. 受控弹窗与五道样式防线（`SessionReviewModal.tsx`）

- 复用 `@kobalte/core/dialog` 与 `.aw-modal-*` 语义样式类，注册 `useEscapeHandler`（`id: "modal-session-review"`, `tier: "modal"`），在 `busy` 期间锁定关闭，避免请求在途误取消状态反馈。
- 使用 `role="radiogroup"` + `role="radio"` 按钮胶囊组切换四类目标，彻底避免原生 `<select>` 在 Windows / Linux 暗色模式下弹出白底系统菜单的问题。
- 在 `sidebar.css` 补充 `.aw-modal-textarea`（声明 `appearance: none`、消费 `--bg-surface` / `--border-subtle` / `--text-primary` 等三层变量、零十六进制硬编码色值、零 `backdrop-filter: blur()`）。
- 打开弹窗或切换 `sessionId` 时通过 `createEffect(on(...))` 重置表单至默认 `uncommittedChanges`，防止跨会话误带入上一次填写的分支名或提交哈希。

### 3. 双入口挂载策略（`InspectorPanel` + `CommandCenterModal`）

- 在 `InspectorPanel` 的 `files` 标签页筛选行下方挂载紧凑动作条 `.insp-review-bar`，仅当 `showCodeReviewAction === true` 时显示 `inspector-code-review-btn`，保持未选中或不支持审查的驱动界面零干扰，同时兼容独立预览路由 `InspectorPreview.tsx`（新增 Props 全部可选）。
- 在 `command-center-model.ts` 增加 `kind: "review_session"` 动作（条目 ID `act:review`），受 `caps.canAccessSessions && input.canReviewActiveSession === true` 控制，与现有 `act:fork` 保持完全一致的权限与可用性裁剪机制。

### 4. `mock-transport.ts` 互斥兼容策略

- 经核查 `clients/tests/unit/workbench-store.test.ts` 第 973 行对默认会话 `sess-alpha` 直接调用 `session_review`（此时 `sess-alpha` 的初始状态为 `isRunning: false, pendingApprovals: 4, queuedInputs: 0`）。
- 为保持已有单元测试兼容同时支撑前端互斥验证：`mock-transport.ts` 的 `case "session_review"` 新增归档检查、`isRunning || queuedInputs > 0` 忙碌检查与三类字段空串检查，并按实际提交的 `target` 发送 `user_prompt`、`assistant_message` 与 `file_diff` 三条时间线增量；`pendingApprovals > 0` 与 `pendingElicitations > 0` 的交互禁用保护由 `resolveSessionReviewGate` 与 `DesktopWorkbenchApp` UI 层严格承担（真实后端由 `SessionActor::handle_review` 兜底）。

## Risks / Trade-offs

- **[风险] 既有 `mock-transport` 中默认 `sess-alpha` 初始包含 4 条待决审批** → UI 端若选中 `sess-alpha` 时，待审批未全部裁决前审查按钮按预期处于「待决交互阻塞」禁用状态；E2E 测试中通过新建 Codex 会话（空闲无待决审批）或批准完成审批后测试完整审查流，同时单独验证 `sess-alpha` 待决审批下的互斥禁用提示，一举覆盖两条分支而不破坏已有单测。
- **[权衡] 入口置于右栏 `InspectorPanel` + `⌘K` 命令中心，而非继续堆叠在底部 `ComposerDock`** → `ComposerDock` 已承载模型/推理强度/权限/Worktree Fork/附件等高密度控件，代码审查属于针对工作区或历史提交的独立回合操作，置于文件检视栏与命令中心更契合心智模型且避免窄视口下底栏拥挤溢出。

## Open Questions

- 无（协议契约、互斥边界与测试桩兼容方案均已核实确定）。
