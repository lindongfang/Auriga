# 前端模块与跨平台样式架构

本文定义 Auriga 前端工作区（`clients/`，根工作区包名 `@auriga/clients-workspace`）面向 **Windows、macOS、Linux** 三平台 Tauri v2 桌面工作台的两包精简架构、模块边界、SolidJS（TypeScript）工程约束、跨系统 WebView 样式一致性防线以及 WebView 安全红线。总体系统拓扑见 [Auriga 总体系统架构](overview.md)，后端模块划分见 [后端模块职责](modules.md)。

## 1. 两包精简架构与模块职责

因本仓库不内置同源网页伴侣端（外部移动端项目独立维护自身原生界面），前端不存在多应用共享 UI 组件库的场景。为消除单应用过度分包带来的编译与跨包维护摩擦，前端工作区固定收敛为 **「1 个纯协议客户端内核包 + 1 个全功能桌面工作台应用」** 的单向两包结构（包名统一采用 `@auriga/*` 作用域，见 [ADR-0018](decisions.md)）：

| 模块路径（包名） | 层级定位 | 核心职责与内部边界 |
|---|---|---|
| [clients/packages/contract-client](../../clients/packages/contract-client/package.json)<br/>（`@auriga/contract-client`） | **L1 纯协议与响应式传输内核** | 承载由 Rust `auriga-contract` 自动导出的强类型定义、连接首帧 `Hello` 版本握手、连接状态机、`SessionTransportPort`（`CommandMap` 强类型映射、`Watch` 快照流、带 `(generation, lastEventSeq)` 水位续接、换代重置与 `StreamLagged` 降级通知的 `CursorStream`；本机节点与远程节点使用同一端口，按 `nodeId` 区分）以及零 DOM / 零 `@tauri-apps/*` 的纯协议多节点协调管理器 `MultiNodeSessionManager`（按 `(nodeId, sessionId)` 隔离调度与断线分类），并提供可选宿主增强端口 `HostPlatformPort`（本地目录选择、按 `nodeId` 分流的多节点 `auriga-blob` URL 构造、系统待批提醒）。TypeScript 编译配置显式限定 `"lib": ["ES2023"]`，保持零 DOM 与零 `@tauri-apps/*` 绑定，可在纯 Node 环境下执行完整并发单测，亦可作为外部客户端项目的标准协议参考。 |
| [clients/apps/desktop-workbench](../../clients/apps/desktop-workbench/package.json)<br/>（`@auriga/desktop-workbench`） | **L2 Tauri v2 桌面全功能工作台** | 面向三平台本机 Owner 与多远程节点协同的唯一界面应用（见 [ADR-0006](decisions.md)、[ADR-0022](decisions.md)、[ADR-0027](decisions.md)、[ADR-0028](decisions.md)），内部按 `styles → components/timeline → workbench` 严格单向分层（由静态门禁与 ESLint `no-restricted-imports` 阻断反向引用）：<br/>1. **`src/styles/`（跨 WebView 样式与三层语义 Token）**：现代 CSS Reset、设计变量、`<html data-platform="tauri-windows \| tauri-macos \| tauri-linux">` 安全区契约；<br/>2. **`src/components/timeline/`（受控安全消息与审批原语）**：单条对话消息、思考折叠块、按稳定条目键原位更新的工具调用卡（大型工具输出默认仅渲染高度封顶的首尾/尾部摘要预览，点击后经 `auriga-blob` 按需流式加载全文；连续只读探索工具调用自动折叠为摘要组，防止大体积日志或高频工具刷屏引发长列表卡顿）、代码 Diff、父步骤内子 Agent 正序分页卡片及严格权限审批卡（100% 动态保留原生 `availableDecisions` / `PermissionOption` 列表，按标准 `kind` 统一排位配色并在超 4 项时优雅收纳折叠、回传原始精确 `optionId`；不含页面布局，零 `innerHTML`）；<br/>3. **`src/workbench/`（三栏 IDE 根入口总装配与宿主管控）**：参照 `docs/prototypes/auriga_agent.html`（已同步移除下线的全局并发池、风控熔断横幅及单租户合规提醒区块）实现默认 `obsidian` 主题的精简三栏 IDE 工作台（`DesktopWorkbenchApp.tsx`，含左栏多节点三级会话树与垂直 Activity Bar 三视图（层级树 / 状态优先级 / 归档箱）、中栏对话时间线/内存态长静默软提示轻条/输入区、右栏文件与子 Agent 检视及 `topBanner` 断连/只读横幅槽；物理清退旧版独立运维、存储、配对与外部会话面板，同时保留既有 7 套独立预览与冒烟路由）：支持启动后直接进入本机与多节点主工作台（零前置启动模式引导弹窗）、按 `nodeId → workspacePath → session` 组织并显式懒加载外部原生会话只读预览/双路径接管、防令牌进 DOM 的远程配对抽屉、`NewSessionModal` 按 `(nodeId, harnessId)` 隔离读取 `HarnessCapabilities` 与观测默认态并严格遵守零隐式覆写（未主动修改或选回驱动默认项时 `model` 与 `permissionMode` 均传 `null`，冷态空模型表自然隐藏，默认不开启 Worktree）、能力矩阵与观测态分离的 `ComposerDock`（展示观测值绝不自动触发 `session_config_update`）与 4 档密度切换、通过 `blob-text-loader.ts` 进行多片 `206 Range` UTF-8 字节拼接解码的工作区双源 `CodeReviewModal`、子 Agent LIFO `EscapeStack` 弹窗栈与 `RawInspectorDrawer`、`⌘K/Ctrl+K` `CommandCenterModal`，以及六标签 `SettingsModal`（环境节点远程网关热开关与 SPKI 预检/短期配对码/2A 单向降级审批与分级撤销、支持按需声明式集成目录 `availableCatalog`、添加/移除 `declarative_acp` 与 `customArgs` 防注入、「重载环境并平滑重启」（`harness_reload_env`，远程隐藏/提示）的 Harness 页——零全局并发进程池、零风控熔断横幅/复位按钮、零合规说教卡片；会话与权限通用策略、外观与排版、快捷键、维护与诊断中的 `host_doctor`/冷态存储瘦身/物理绝对路径备份），叠加活跃 `CloseGuard` 关窗守护、断连显式重连、网络唤醒节流探活及 `RemoteNotifier` 受限只读分流。 |

工作台接入驱动能力时遵守[驱动能力的前后端分工](harness.md#驱动能力的前后端分工)。新增驱动沿用已有能力语义时，界面直接复用对应控件和操作入口。

## 2. SolidJS（TypeScript）工程与静态门禁规范

前端视图层统一采用 **SolidJS + 严格模式 TypeScript（`.ts` / `.tsx`）**：

1. **端到端强类型与契约自动生成**：所有包继承 [clients/tsconfig.base.json](../../clients/tsconfig.base.json)，开启 `strict`、`noUncheckedIndexedAccess`、`exactOptionalPropertyTypes` 与 `verbatimModuleSyntax`；协议常量与 DTO 由 Rust `auriga-contract` 经 `ts-rs` 单一真源生成到 [contract.ts](../../clients/packages/contract-client/src/generated/contract.ts)（`cargo test` 逐字比对防漂移，禁止手写重复协议类型），64 位序号在定序源头严格收紧于 `MAX_SAFE_TIMELINE_SEQ`（`2^53 - 1`）内以天然对齐 JS `number`。
2. **细粒度响应式直连**：依托 SolidJS 无虚拟 DOM 的编译期模板与路径级 `createStore`，`CursorStream` 流式增量（文本 `Append` 与状态 `Replace`）仅精确修改对应真实 DOM 文本或属性节点，组件函数仅在挂载时执行一次，从机制上根除流式输出导致的输入框失焦与长列表重渲染抖动。
3. **静态防误用与内部单向分层门禁**：源码门禁与 `eslint-plugin-solid` 强制校验 `src/styles/ → src/components/timeline/ → src/workbench/` 单向导入，并将 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml` 设为错误级阻断。
4. **能力倒置与平台 URL 解耦**：业务组件不得硬编码 `window.__TAURI_INTERNALS__` 或写死自定义协议前缀（Tauri v2 在 Windows 上将自定义协议映射为 `http://auriga-blob.localhost/<id>`，而在 macOS / Linux 上映射为 `auriga-blob://localhost/<id>`），统一通过 `HostPlatformPort` 注入的适配器方法消费。

## 3. 五道跨桌面 WebView 样式一致性防线

Tauri v2 在三大桌面系统复用各自的原生 WebView 内核（Windows `WebView2`/Blink、macOS `WKWebView`/WebKit、Linux `WebKitGTK`/WebKit）。所有界面开发必须遵守以下五道防线（基础变量定义于 [tokens.css](../../clients/apps/desktop-workbench/src/styles/tokens.css)）：

### 防线 1：基础控件接管与去“网页违和感”锁定
- 全局对 `button, input, textarea` 声明 `appearance: none`；**禁止使用跨平台外观分裂的原生 `<select>`、原生复选框或原生日期控件**，统一使用轻量无头可访问性原语（`@kobalte/core`）配合语义 Token 自绘弹出层，根除 Windows / Linux 暗色模式下弹出系统白底菜单的问题。
- 同时配置 `scrollbar-width: thin` 与 `::-webkit-scrollbar` 统一窄滚动条；全局设置 `overscroll-behavior: none` 消除 macOS 触控板边缘橡皮筋回弹白边；外壳默认 `user-select: none`，仅对 `.selectable-content`、代码块与输入控件开放文本选择。

### 防线 2：三层语义 Token 与指针交互规范
- 严禁在业务组件内硬编码十六进制色值，统一按 `Primitive → Semantic → Component` 三层变量消费。
- 桌面键鼠默认采用紧凑高信息密度（`--control-height: 34px`、`--font-size-input: 13px`），同时保留 `@media (pointer: coarse)` 触控屏笔记本自适应热区变量，悬停高亮包裹在 `@media (hover: hover) and (pointer: fine)` 中。

### 防线 3：三桌面平台安全区属性契约
- 桌面启动入口在根节点注入 `<html data-platform="tauri-windows | tauri-macos | tauri-linux">`，布局层统一消费 `--safe-top / --safe-right / --safe-bottom / --safe-left` 自动避让 Windows 标题栏控制区与 macOS 左上角红绿灯窗口按钮；全屏工作台容器统一使用 `100dvh`。

### 防线 4：实色语义分层与 WebKit 溢出防御
- 坚持高对比度实色语义分层面板（`--bg-canvas` / `--bg-surface` / `--bg-surface-subtle` + `1px` 细边框），不依赖跨系统透明窗口或大面积 `backdrop-filter: blur()`，规避 Linux `WebKitGTK` 与部分核显驱动下的黑边、圆角裁切失效与滚动掉帧。
- 凡包含内部滚动区域（会话列表、消息时间线、子 Agent 展开区）的 Flex / Grid 子容器，必须显式声明 `min-width: 0; min-height: 0`（或挂载 `.scroll-region`），防止 `WKWebView` / `WebKitGTK` 内核下子内容无限撑高父容器导致滚动失效。
- 暗色模式开启 `-webkit-font-smoothing: antialiased` 对齐跨系统字重，动态计数与耗时统一启用 `font-variant-numeric: tabular-nums`。

### 防线 5：Blink + WebKit 双内核自动化门禁
- 前端浏览器与布局回归测试同时启用 Playwright 的 `chromium`（对应 Windows `WebView2`）与 `webkit`（对应 macOS `WKWebView` 与 Linux `WebKitGTK`）双引擎，在提交门禁自动拦截跨桌面内核布局溢出与焦点异常。

## 4. WebView 安全红线

1. **零原始 HTML 注入**：Harness 返回的任何正文、标题、工具参数/输出、文件路径、Diff 与未知协议扩展均视为不可信数据，严禁使用 `innerHTML` 等非转义注入手段，防止恶意输出通过 XSS 调用 Tauri IPC 逃逸提权。
2. **严格 CSP、最小 Capabilities 与 `auriga-blob` 强校验**：Tauri 桌面壳配置封闭 CSP（禁止 `unsafe-inline` / `unsafe-eval` 脚本与外部脚本源，禁止主窗口导航至外部 URL；`connect-src` 不放开任何外部来源，远程节点连接一律由 Rust 侧建立后经进程内通道转交，见 [ADR-0006](decisions.md)），`capabilities` 仅向本地主窗口开放显式定义的共享通信与宿主管控命令，不挂载开放任意路径或任意 Shell 执行的通用插件；宿主内 `auriga-blob` 处理器强制核验请求 `Origin` 精确等于桌面主窗口 Origin，并固定返回 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`（非安全位图格式一律以 `text/plain` 或 `application/octet-stream` 下发，阻断 SVG/HTML 脚本执行，详见 [安全与威胁模型](security.md)）。
3. **可执行门禁**：由 [security-boundaries.test.mjs](../../clients/tests/security-boundaries.test.mjs) 在 `npm run check:web` 中扫描全部前端源码（去除注释后），拦截原始 HTML 注入接口（含 SolidJS JSX 的 `innerHTML` 属性）、`@auriga/contract-client` 的 `@tauri-apps/*` 耦合，以及 `@auriga/desktop-workbench` 内部目录（`styles → components/timeline → workbench`）的反向导入。
