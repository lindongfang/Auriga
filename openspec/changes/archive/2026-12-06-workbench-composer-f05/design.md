# Design: HarnessCapabilities 驱动的弹性输入坞、@文件引用浮层与排队/转向控制（F-05）

## Context

动机与验收标准见 [proposal.md](proposal.md)，对外行为契约见 [specs/desktop-workbench/spec.md](specs/desktop-workbench/spec.md)。当前仓库已完成 F-01（三主题令牌、`tokens.css`、预留 `composer.css`、受控矢量图标库与 `EscapeStackProvider`）及 F-02（多节点 `workbench-store.ts` 复合键草稿/引用芯片/附件租约隔离与 `mock-transport.ts` 全量契约响应）。为保障 Wave 2 四路前端并行零冲突，F-05 严格限制在独占目录 `src/workbench/composer/`、`src/styles/composer.css` 与独立验证路由 `/?composer-preview=1` 内完成，暂不修改旧 `DesktopWorkbenchApp.tsx`。

## Goals / Non-Goals

- **Goals**:
  - 构建可独立挂载及后续被 `#316 (I-01)` 无缝接入主工作台的 `ComposerDock` SolidJS 组件套件与纯 TS 逻辑模型。
  - 100% 由服务端 `HarnessCapabilities` 权威控制模型、推理强度、权限模式、原生分叉与实时转向显隐，零硬编码 CLI 参数、零原生 `<select>`、零 `innerHTML`。
  - 打通 `PlanChecklist` 状态栈、服务端只读排队摘要展示、冷会话非阻塞防抖预热、归档只读锁定与恢复、离线保护、`@` 工作区相对路径引用单源维护、`16 MiB` 附件租约校验及活跃回合停止/排队/`session_steer`。
- **Non-Goals**:
  - 不修改 Rust 后端（`crates/*`）与 `@auriga/contract-client`。
  - 不修改 `DesktopWorkbenchApp.tsx`、`workbench-store.ts`、`mock-transport.ts`、`icon-paths.ts` 或其他并行模块目录（`sidebar/`、`conversation/`、`inspector/`、`settings/`）。
  - 不实现代码审阅弹窗本体（点击 `@` 引用芯片仅派发 `onOpenFileRef(refPath)` 回调供 `#313 (F-06)` / `#316 (I-01)` 消费）。

## Decisions

### 1. 模块分层与防冲突文件布局

- **样式层（`src/styles/composer.css`）**：所有类采用 `.awc-*` 前缀，全部颜色与阴影消费 `tokens.css` 语义变量（严禁硬编码十六进制色值，严禁 `backdrop-filter` / `-webkit-backdrop-filter`）；全部 Flex/Grid 子容器显式设置 `min-width: 0`，滚动容器设置 `min-height: 0`，悬停状态限定在 `@media (hover: hover) and (pointer: fine)`。
- **纯逻辑模型与预热控制器（`src/workbench/composer/composer-model.ts`、`prewarm-controller.ts`）**：保持零 DOM 与零 `@tauri-apps/*` 绑定，便于在 Vitest `environment: "node"` 下完整覆盖所有状态机、正则表达式与边界分支。
- **SolidJS 组件层（`src/workbench/composer/*.tsx`）**：严格遵守 `eslint-plugin-solid`（绝不解构 `props`、使用 `<For>` / `<Show>`），且仅导入 `../../styles/theme.js`、`../../components/ui/index.js`、`../layout/index.js`、`../ops-helpers.js`、`../platform-port.js`、`../workbench-store.js` 与 `@auriga/contract-client`（遵守 `styles -> components -> workbench` 单向导入）。

### 2. `HarnessCapabilities`、配置默认值与服务端只读排队契约映射

| 界面能力 / 动作 | 控制源字段 | 下行指令 & 参数边界 |
| --- | --- | --- |
| 模型选择器 | `capabilities.models.length > 0`；默认回显 `summary.model ?? capabilities.defaultModel ?? capabilities.models[0]` | `session_config_update({ sessionId, model })` |
| 推理强度选择器 | `capabilities.supportsEffort && capabilities.supportedEfforts.length > 0`；不支持时隐藏 | 仅随 `session_prompt` / `external_session_prompt` 传 `effort`；不支持或外部仅登记（`text: null`）时必传 `null` |
| 权限模式选择器 | `capabilities.permissionModes.length > 0`；默认回显 `summary.permissionMode ?? capabilities.defaultPermissionMode ?? capabilities.permissionModes[0].id`（`dangerous: true` 高亮警示） | `session_config_update({ sessionId, permissionMode })` |
| 同驱动上下文分叉 | `capabilities.supportsFork && !isExternalPreview && !archived` | 派发 `onForkSameDriver(sessionId)` 回调 |
| 跨驱动新建 Worktree | `enabledHarnesses.filter(h => h.harnessId !== currentHarnessId)` | 派发 `onLaunchCrossDriverWorktree(targetHarnessId)` 回调 |
| 取消归档继续 | `summary.archived === true` | `session_archive({ sessionId, archived: false, cleanupWorktree: false })` |
| 实时转向纠偏 | `activeTurn && hasDraft && capabilities.supportsSteer` | `session_steer({ sessionId, text, attachmentBlobIds })` |
| 停止 / 取消本轮 | `activeTurn`（阻塞等待用户时文案“取消本轮”，其余“停止”） | `session_cancel({ sessionId })` |
| 外部预览接管 | `isExternalPreview === true` | 无草稿：`external_session_prompt({ ..., text: null, attachmentBlobIds: [], effort: null })`；有草稿：`text` 非空 |

- **服务端托管只读排队列表/摘要契约（`QueuedPromptDisplayItem`）**：
  - 核对 `contract.ts` 后确认当前协议仅下发 `SessionSummary.queuedInputs: number` 计数，尚未定义独立队列条目明细流；因此 `ComposerStatusStackProps` 与 `ComposerDockProps` 统一接收权威计数 `queuedCount: number`（取自 `summary.queuedInputs`）以及可选只读展示列表 `queuedItems?: readonly QueuedPromptDisplayItem[] | undefined`（`{ readonly id: string; readonly text: string; readonly refCount?: number; readonly attachmentCount?: number }`）。
  - 展示规则：当 `queuedItems` 非空时逐条只读渲染；当 `queuedItems` 为空但 `queuedCount > 0` 时渲染只读汇总条（如“已入队 N 条 · 排队等待中，本轮结束后由服务端按序自动执行”）；当 `queuedCount === 0` 且无外部传入明细时自动隐藏。组件内部绝不提供任何编辑、删除或 `splice` 按钮，且严禁在前端本地自造队列状态替代服务端计数。

### 3. 单一事实源 `@` 路径引用、二进制过滤、手打提取与纯附件发送

- **工作区候选文件类型与二进制过滤**：
  - 因 `contract.ts` 中 `WorkspaceFileEntryWire` 仅含 `{ path, changeKind?, additions?, deletions? }` 而不包含 `isBinary` 字段，前端定义兼容扩展类型 `WorkspaceFileCandidate = WorkspaceFileEntryWire & { readonly isBinary?: boolean | null | undefined }`；
  - `filterEligibleAtFiles` 先过滤 `file.isBinary === true` 或命中常见二进制/图片/归档扩展名（如 `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.ico`, `.pdf`, `.zip`, `.tar`, `.gz`, `.wasm`, `.exe`, `.dll`, `.so`, `.dylib`, `.bin`, `.db`, `.sqlite` 等）及 `file.changeKind === "deleted"` 的已删文件，再按路径与文件名子串不敏感匹配。
- **选中剥离**：`stripAtQueryOnSelect(text, startPos, cursorPos)` 移除文本内 `@query` 并归并多余空格，将完整工作区相对路径存入 `store.addMentionChip({ path, label, changeKind })`。
- **手打 `@path[:Lstart[-Lend]]` 提取与 Monorepo 消歧**：
  - 提交前扫描 `(^|\s)@([A-Za-z0-9_./-]+(?::L?\d+(?:-L?\d+)?)?)(?=\s|$)`，拒绝含 `..` 的路径穿越；
  - 首先精确匹配工作区相对路径 `f.path === parsed.path`；
  - 若无 `/` 的裸文件名在候选文件中**恰好唯一**（`byName.length === 1`）则自动补全其完整相对路径并剥离文本；若存在多个同名文件（`byName.length > 1`）则保留手打原文交模型或用户进一步明确路径，避免误归属到错误包。
- **出站文本构造（`buildOutboundPromptPayload`）与租约释放单点职责**：
  - 将结构化 `mentions` 序列化为前置引用行 `[引用工作区文件: @path1, @path2]` 并与清理后的正文拼接；
  - 当正文与 `mentions` 均为空、仅存在 `attachments` 时，生成非空白说明 `已附加 N 个附件：<文件名列表>`，保证纯图片/纯附件发送既在协议层（含 `external_session_prompt` 有附件时 `text` 须非空约束）合法，也在时间线中可读。
  - 移除待发附件统一仅通过 `workbench-store`（注入 `releaseBlobLease` 选项）或单点 `onRemoveAttachment` 回调派发一次 `blob_lease_release`，严禁在 Store 回调与组件回调双处重复发送。

### 4. `PlanChecklist`、防抖预热与键盘焦点/权限协同

- **`PlanChecklist` 展示与复位**：从当前会话主时间线逆序查找最新 `planChecklist`，当 `items.length === 0` 或 `completed === total && !isActiveTurn` 时自动隐藏并复位 `expanded = false`；当切换到其他 `(nodeId, sessionId)` 时同样自动复位 `expanded = false`。
- **冷会话预热（连击首字不丢触发）**：
  - `createComposerPrewarmController` 复用 `ops-helpers.ts` 的 `shouldTriggerSessionPrewarm`，叠加 `archived || isExternalPreview` 硬拦截与可配置 `debounceMs`（生产 `120ms`），并在组件 `onCleanup` 中清理计时器；
  - 针对用户输入防抖窗口内连击第 2 个字符时 `prevDraftText` 已非空的竞态：首次符合 `composer_first_input` 或 `composer_focus` 条件时即登记 `pendingTrigger`，若在防抖窗口内再次输入不会覆盖清空已登记的待发触发，定时器到期时重新读取最新上下文并校验连通性、`canWrite`、`!isRunning`、`!archived`、`!isExternalPreview`、冷却期及当前草稿非空（针对输入触发）后再异步派发 `session_prewarm`。
- **键盘、`EscapeStack` 与 `Ctrl+C` 安全门控**：
  - `keydown` 首先拦截 IME 组词期（`e.isComposing || e.keyCode === 229`）；
  - `@` 浮层、分叉菜单、附件菜单等自绘浮层统一通过 `useEscapeHandler` 注册为 `tier: "floating_menu"`（注意精确字段名为 `tier`），接入 `ArrowUp` / `ArrowDown` / `Enter` / `Tab` 导航；
  - `Ctrl+C` 快捷中断严格施加全量安全与状态门控：`canWrite && nodeConnected && !archived && !isExternalPreview && activeTurn && !hasDraft && !hasSelection`（同时校验 `(window.getSelection()?.toString() ?? "") === ""` 与 `textarea.selectionStart === textarea.selectionEnd`），杜绝只读连接、存在草稿或用户复制选中文本时误触发 `session_cancel`。

### 5. 独立双内核预览沙盒（`/?composer-preview=1`）

- 为在不修改 `DesktopWorkbenchApp.tsx` 与 `mock-transport.ts` 的前提下支持真实交互验收，新增 `ComposerPreview.tsx` 挂载于 `/?composer-preview=1`，外层显式包裹 `<EscapeStackProvider>` 并注册与 `WorkbenchShell.tsx` 对齐的捕获阶段 `keydown` 分发逻辑（含 Kobalte `@kobalte/core/select` 弹出层展开时的放行协同），底层直接驱动真实 `createWorkbenchStore` 与 `createMockWorkbenchTransport`：
  - 支持切换能力预设（全能力 `codex`、真实 `agy`、无推理强度 `supportsEffort: false / supportedEfforts: []` 能力样本、`pi` 无推理+无权限、`archived`、`external_preview`、`offline`）、回合态（`idle` / `running` / `blocked`）、`PlanChecklist` 进行中/全部完成态、主题/平台与 `720px` 阅读列宽 / `390×600` 窄视口容器；
  - 在真实调用 `workspace_files_list` 的基础上支持切换/注入包含 Monorepo 同名文件（如 `packages/a/index.ts` 与 `packages/b/index.ts`）、`deleted` 已删文件及 `.png` 二进制文件的确定性工作区夹具；
  - 对外暴露只读命令观测面板，供 Playwright 验证真实协议动作（`session_prewarm`、`session_config_update`、`session_prompt`、`session_steer`、`session_cancel`、`session_archive`、`external_session_prompt`、`blob_lease_release`）及参数载荷。

## Risks / Trade-offs

- **旧 `DesktopWorkbenchApp.tsx` 与新组件未直连**：这是 Wave 2 四路并行故意采取的隔离折中（由 `#316 (I-01)` 统一装配） → 通过 `ComposerPreview` 直连真实 `workbench-store` 与 `createMockWorkbenchTransport` 确保组件边界、Store 复合键草稿隔离与协议调用真实闭环。
- **Clipboard `paste` 在无头浏览器构造差异**：Playwright 不同内核对合成 `ClipboardEvent` 的 `clipboardData` 构造细节存在差异 → 同时提供标准 `<input type="file" />` 上传入口、受控附件按钮菜单与可测试的 `paste` 事件处理器（支持 `clipboardData.files` 与 `clipboardData.items` 双通道读取）。
