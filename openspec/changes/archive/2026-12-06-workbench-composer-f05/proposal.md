# Proposal: 实现 HarnessCapabilities 驱动的弹性输入坞、@文件引用浮层与排队/转向控制（F-05）

## Why

基于封板桌面工作台原型（`docs/prototypes/auriga_agent.html`），作为 **Wave 2 前端核心模块单（Track F 5/7，对应 GitHub Issue #311，并归口原 #288 前端部分）**，需要在既有的三栏壳层底座（F-01）与多节点会话状态机/草稿租约隔离底座（F-02）之上，建成独立的底部悬浮弹性输入坞（Composer Dock），使不同下行驱动（`codex` / `agy` / `pi` 等）的模型、推理强度、权限模式、分叉能力与实时转向操作完全由控制面 `HarnessCapabilities` 权威驱动，同时以单一事实源落地 `@` 工作区相对路径引用、截图/文件租约芯片与活跃回合排队/转向控制。

## Success Criteria

- **SC1（输入坞上方状态栈、按会话预热与归档/离线保护）**：输入坞上方按需挂载可原地展开的本轮只读任务进度条（关联 `PlanChecklist`，全部完成且回合结束时自动隐藏并复位折叠态）、只读服务端托管排队展示条（消费 `SessionSummary.queuedInputs` 计数及可选只读展示项，严禁前端私自撤回或 `splice` 队列）及远程节点断连重连横幅；继承并按当前组件生命周期复用冷会话主动聚焦/首字输入非阻塞防抖 `session_prewarm` 契约（程序自动聚焦、空白输入、冷却期、运行态、归档态与外部预览态零预热）；当 `archived === true` 时锁定禁用文本框及全部工具栏控件，右下角提供「取消归档后继续」快捷按钮经 `session_archive(archived=false)` 恢复。
- **SC2（会话锁定驱动 + `HarnessCapabilities` 动态受控选择器）**：展示当前会话已锁定驱动徽章；点击分叉入口弹出二级菜单，支持在 `supportsFork && !isExternalPreview` 时发起同驱动上下文分叉，并引导在新建独立 Worktree 中以其他已启用驱动启动全新空白会话（外部只读预览与归档态禁用分叉）；使用 `@kobalte/core/select` 动态渲染 `models`、`supportedEfforts`（仅 `supportsEffort && supportedEfforts.length > 0` 时显示，不支持或为空数组时自动隐藏）与 `permissionModes`（空数组如 `pi` 时自动隐藏，高危 `dangerous: true` 档位提供显式警示色，严禁硬编码 CLI 标志或使用原生 `<select>`），模型与权限模式切换对接 `session_config_update`，推理强度随 `session_prompt` / `external_session_prompt` 透传（仅登记 `text: null` 时传 `null`）。
- **SC3（单一事实源 `@` 工作区相对路径引用与 `16 MiB` 附件租约芯片）**：输入 `@` 或点击 `@` 按钮弹出锚定于输入坞上方的文件引用浮层，自动过滤二进制文件（显式 `isBinary` 标记或常见二进制扩展名）与 `changeKind === "deleted"` 已删文件，支持键盘 `↑/↓/Enter/Tab/Escape` 协同；选中后剥离文本框内 `@query`，统一存入结构化芯片（保留完整工作区相对路径与可选 `:Lstart-Lend`）；提交前解析手打 `@path:Lstart-Lend` 并对 Monorepo 同名文件严格消歧（存在同名歧义时保留原文不误吞）；支持本地文件选择与 `Ctrl+V`/`⌘V` 粘贴截图生成附件租约芯片（强制 `16 MiB` 单文件硬上限校验，移除芯片统一释放 `blob_lease_release`）；支持纯图片/纯附件或纯 `@` 引用芯片无正文发送。
- **SC4（活跃回合动态动作按钮组与快捷键控制）**：右下角动作按钮组按会话状态动态切换：空闲态「发送」、外部预览态「登记并接管（`text: null`）/ 发送并接管」、活跃回合无草稿「停止 / 取消本轮」（在具备写权限且在线、非归档/非预览、无草稿且无文本选区时支持 `Ctrl+C` 快捷中断）、活跃回合有草稿「停止 / 取消本轮 + 加入排队（`Enter`）+ 转向纠偏（仅 `supportsSteer === true` 时显示，`⌘Enter`/`Ctrl+Enter`）」。
- **SC5（Chromium + WebKit 双内核零溢出、安全性与防冲突边界）**：源码严格限定在独占目录 `src/workbench/composer/`、`src/styles/composer.css` 与 `src/app.tsx`（仅追加 `?composer-preview=1` 独立验证路由），不触碰旧 `DesktopWorkbenchApp.tsx`、`mock-transport.ts`、`workbench-store.ts`、`crates/*` 或 `@auriga/contract-client`；静态检查零原生 `<select>`、零 `innerHTML`、样式零硬编码 `#hex` 与 `backdrop-filter` / `-webkit-backdrop-filter`；Playwright 双内核验证 `720px` 阅读列宽与 `390×600` 窄视口下工具栏弹性换行零溢出及局部无裁剪。

## What Changes

- **独立样式边界（`clients/apps/desktop-workbench/src/styles/composer.css`）**：基于 `tokens.css` 三套主题语义变量落地 `.awc-*` 输入坞、状态栈、芯片栏、动态工具栏、高危权限警示及 `@`/分叉浮动层样式（零硬编码颜色与模糊滤镜）。
- **纯逻辑模型与预热控制器（`clients/apps/desktop-workbench/src/workbench/composer/`）**：
  - `composer-model.ts`：定义能力显隐门控计算、任务进度摘要、`@` 触发检测/选中剥离/手打 `@path:L1-L5` 提取与 Monorepo 同名消歧、二进制与已删文件过滤、`16 MiB` 附件校验、出站载荷构造（支持纯附件/纯芯片无正文发送）及动态动作按钮与快捷键解析纯函数；
  - `prewarm-controller.ts`：封装按 `(nodeId, sessionId)` 隔离的非阻塞防抖预热控制器（复用 `ops-helpers.ts` 门控并叠加归档/外部预览拦截、连击首字不丢触发与 `dispose` 清理）。
- **SolidJS 输入坞组件套件与独立双内核验证入口（`clients/apps/desktop-workbench/src/workbench/composer/` & `src/app.tsx`）**：
  - 新增 `ComposerStatusStack.tsx`、`CapabilitySelectors.tsx`、`DriverForkPopover.tsx`、`AtMentionPopover.tsx`、`ComposerChipsBar.tsx`、`ComposerActionGroup.tsx`、`ComposerDock.tsx`、`ComposerPreview.tsx` 与 `index.ts`；
  - 在 `src/app.tsx` 增加 `?composer-preview=1` 独立预览路由挂载 `ComposerPreview`（不影响 `/`、`?shell-preview=1`、`?smoke=1`）。
- **自动化验证资产（`clients/tests/`）**：
  - 新增 Vitest 单元测试 `clients/tests/unit/workbench-composer.test.ts` 与 Playwright 双内核 E2E 验收测试 `clients/tests/e2e/workbench-composer.spec.ts`。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 扩展桌面工作台的底部悬浮弹性输入坞能力，涵盖上方状态栈（只读任务进度条、只读排队摘要/列表、节点断连横幅）、冷会话防抖预热与归档/离线保护、会话锁定驱动徽章与跨 Worktree 分叉引导、`HarnessCapabilities` 驱动的模型/推理强度/权限模式 `@kobalte/core` 选择器、`@` 工作区相对路径引用浮层与 `16 MiB` 附件租约芯片，以及活跃回合排队/取消/`session_steer` 转向操控。

## Impact

- 受影响前端应用：`clients/apps/desktop-workbench`（仅修改 `src/styles/composer.css`、新建 `src/workbench/composer/*`、在 `src/app.tsx` 追加 `?composer-preview=1` 分支）。
- 受影响测试资产：`clients/tests/unit/workbench-composer.test.ts`、`clients/tests/e2e/workbench-composer.spec.ts`。
- 零触碰并发隔离边界：不修改 `DesktopWorkbenchApp.tsx`、`workbench-store.ts`、`mock-transport.ts`、`src/components/ui/icon-paths.ts`、`tsconfig.json`、`crates/*` 及 `clients/packages/contract-client/*`，不新增第三方运行时或构建依赖。

## Exploration

- **权威输入依据**：依据 GitHub Issue `#311`（`[F-05]`）、封板原型 [auriga_agent.html](../../../../docs/prototypes/auriga_agent.html) 及已合入的前置底座 `#308`（F-01）与 `#309`（F-02）；所有协议 DTO 字段已核对 [contract.ts](../../../../clients/packages/contract-client/src/generated/contract.ts)（确认取消归档协议为 `session_archive` 传 `archived: false`，`session_config_update` 仅负责 `model` 与 `permissionMode`，`effort` 随 `session_prompt`/`external_session_prompt` 传递；`SessionSummary` 仅下发 `queuedInputs: number` 计数，`WorkspaceFileEntryWire` 无 `isBinary` 字段）。
- **规格与用例编号核查**：已核查 [desktop-workbench 长期规格](../../../../openspec/specs/desktop-workbench/spec.md) 与 [desktop-workbench 长期测试套件](../../../../testing/suites/desktop-workbench/tests.md) 现存用例编号 `WKBN-001..WKBN-035`，本变更顺延使用 `WKBN-036` 与 `WKBN-037`。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md)、[前端模块与样式架构](../../../../docs/architecture/frontend/overview.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有两包单向架构、五道样式防线、零 `innerHTML` 与零原生 `<select>` 约束，无需新增术语或 ADR。
