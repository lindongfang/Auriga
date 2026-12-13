# 桌面工作台接入 Codex 超集 `session_review` 原生内联代码审查交互入口

## Why

在 Codex 混合双轨控制面 Phase 2B-1 落地后，后端契约（`auriga-contract` 的 `SessionReviewParams` 与四类 `ReviewTargetWire`）、`CodexAppServerBackend`、控制面 `SessionActor::handle_review` 与前端测试桩 `mock-transport.ts` 均已完整支持 `session_review`（原生内联代码审查）。然而正式桌面工作台 `@auriga/desktop-workbench` 尚未在界面暴露任何触发入口，导致用户无法在 UI 中选择审查目标并发起原生内联代码审查。

## Success Criteria

- **用户原始要求与范围（Issue #352）**：
  - **能力权威门控（`capabilities.supportsReview === true`）**：仅当当前活跃会话所属驱动声明 `supportsReview: true`、连接具备会话写权限（`LocalOwner` 或 `RemoteClient`）、节点在线、会话未归档且非外部只读预览态时展示触发入口；对 `pi`、`agy` 等 `supportsReview: false` 驱动、只读 `RemoteNotifier`、离线节点、已归档会话及外部只读预览严格隐藏（零 CLI 硬编码）。
  - **受控审查目标选择交互**：在右栏检视面板（`InspectorPanel`）文件视图与 `⌘K` 命令中心提供「启动代码审查（Code Review）」入口，打开基于 `@kobalte/core/dialog` 与全局 LIFO `EscapeStack` 的受控弹窗（严禁原生 `<select>`），支持四类标准 `ReviewTargetWire`（`uncommittedChanges`、`baseBranch`、`commit`、`custom`）；活跃回合运行中、存在排队输入或待决审批/追问时按控制面互斥规则禁用并给出明确中文提示；提交后派发 `sendCommand(requestId, "session_review", { sessionId, target })`，在主时间线实时呈现审查流输出与结构化 `FileDiff` 结果。
  - **规格与测试同步**：同步更新 `openspec/specs/desktop-workbench/spec.md` 与 `testing/suites/desktop-workbench/tests.md`。
- **可验证成功判据**：
  - `SC1`：纯模型门控与负载校验（`resolveSessionReviewGate`、`buildReviewTargetPayload`）及命令中心 `act:review` 显隐逻辑 100% 覆盖四级 `AccessScope`、能力标记、互斥态与四类 `ReviewTargetWire` 合法/空值拦截。
  - `SC2`：桌面工作台接入 `InspectorPanel` 右栏按钮与 `⌘K` 命令中心双入口、`SessionReviewModal` 受控弹窗及 `DesktopWorkbenchApp` 调度闭环，遵守五道跨 WebView 样式防线（零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零硬编码色值、接入 LIFO `EscapeStack`）。
  - `SC3`：`mock-transport` 补齐 `session_review` 的归档/忙碌/空参数互斥校验与合成流式输出（`user_prompt` + `assistant_message` + `file_diff`），兼容既有全量单测。
  - `SC4`：Vitest 单元测试、全仓静态门禁、`vite build` 与 Playwright `chromium` + `webkit` 双内核（`1280×800` 与 `390×600` 双视口）全交互 E2E 全绿通过。

## What Changes

- **模态纯模型与组件（`clients/apps/desktop-workbench/src/workbench/modals/`）**：新增 `clients/apps/desktop-workbench/src/workbench/modals/session-review-model.ts` 与 `clients/apps/desktop-workbench/src/workbench/modals/SessionReviewModal.tsx`，并在 [index.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/index.ts) 统一导出；扩展 [command-center-model.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/command-center-model.ts) 与 [CommandCenterModal.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/CommandCenterModal.tsx) 增加 `act:review` 命令项。
- **右栏检视面板与根工作台装配**：在 [InspectorPanel.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/inspector/InspectorPanel.tsx) 增加条件显示的「启动代码审查」入口行；在 [DesktopWorkbenchApp.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx) 串联 `activeReviewGate`、弹窗状态与 `session_review` 指令派发。
- **样式层**：在 [inspector.css](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/styles/inspector.css) 与 [sidebar.css](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/styles/sidebar.css) 补充 `.insp-review-bar` 与 `.aw-modal-textarea` 等语义样式，严格消费 `tokens.css` 变量。
- **测试桩与自动化测试**：完善 [mock-transport.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/mock-transport.ts) `case "session_review"`，新增单测 `clients/tests/unit/workbench-session-review.test.ts` 与双内核 E2E `clients/tests/e2e/workbench-session-review.spec.ts`。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `desktop-workbench`: 新增 Codex 超集 `session_review` 原生内联代码审查能力门控、右栏与 `⌘K` 双入口、四类 `ReviewTargetWire` 受控弹窗及时间线流式渲染闭环。

## Impact

- 仅修改 `@auriga/desktop-workbench` 前端源码、样式、Mock 传输桩及前端单测/E2E 测试；不改动 Rust 后端、不修改 SQLite Schema、不新增第三方 NPM/Rust 依赖、不放宽 CSP 或安全边界。

## Exploration

- **需求确认依据**：GitHub Issue #352 正文明确要求在 `@auriga/desktop-workbench` 暴露 `session_review` 交互入口，复用已有后端 `SessionReviewParams` 与四类 `ReviewTargetWire` 契约，并按 `supportsReview` 能力门控及五道样式防线完成验收。
- **既有契约与状态基线核查**：已在 `origin/main`（`06714df9`）核实 `clients/packages/contract-client/src/generated/contract.ts` 已包含完整的 `ReviewTargetWire`（`uncommittedChanges`、`baseBranch`、`commit`（`sha` + `title?: string | null`）、`custom`）、`SessionReviewParams` 与 `SessionReviewStartedResult`；核实控制面 `crates/control-plane/src/domain/session_hub.rs` `handle_review` 互斥条件为 `supports_review == true`、无活跃回合、无排队提示词、无待决审批与追问且参数非空白。
