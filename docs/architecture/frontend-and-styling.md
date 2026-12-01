# 桌面前端与跨平台样式架构

本文定义 Auriga 前端工作区（`clients/`）面向 **Windows、macOS、Linux** 三平台 Tauri v2 桌面工作台的模块分层、纯协议客户端内核边界、SolidJS（TypeScript）工程约束、WebView 安全红线以及跨系统 WebView 样式一致性防线。总体系统拓扑见 [Auriga 总体系统架构](overview.md)。

## 1. 模块分层与边界定位

本仓库不再内置同源网页伴侣端（移动端 App 与独立外部客户端在外部项目通过公开客户端协议接入）。前端工作区聚焦交付唯一的跨平台生产力桌面工作台 `@app/desktop-workbench`，同时将底层协议客户端 `@app/contract-client` 保持为零 DOM、零 Tauri 耦合的纯 TypeScript 模块，既支撑桌面端“进程内宿主 + 本机 Owner 通道附着”双模式无感切换，也可作为对外客户端协议的标准类型与状态机参考：

| 模块路径 | 层级定位 | 核心职责与裁剪边界 |
|---|---|---|
| [clients/packages/contract-client](../../clients/packages/contract-client/package.json) | **L1 契约与响应式传输内核** | 承载由 Rust `contract` 自动导出的强类型定义、连接首帧 `Hello` 版本握手、连接生命周期状态机与 `SessionTransportPort`（支持 `CommandMap` 强类型映射、`Watch` 快照流、带 `(generation, lastEventSeq)` 水位续接与换代重置通知的 `CursorStream`），以及可选宿主增强端口 `HostPlatformPort`（本地目录选择、平台匹配的 `auriga-blob` URL 构造、系统待批提醒）。保持纯 TypeScript 零 DOM 与零 `@tauri-apps/*` 绑定，可在纯 Node 下执行完整并发与重连单测。 |
| [clients/packages/ui-theme](../../clients/packages/ui-theme/package.json) | **L2 跨平台 WebView 样式与 Token 底座** | 维护现代 CSS Reset、三层设计变量（Primitive → Semantic → Component）、交互密度变量、`100dvh` 视口与 `<html data-platform="tauri-windows | tauri-macos | tauri-linux">` 宿主窗口安全区契约，消除三大桌面系统原生 WebView 渲染差异。 |
| [clients/packages/timeline-kit](../../clients/packages/timeline-kit/package.json) | **L3 安全消息与时间线原语库** | 受控 SolidJS 原子卡片库：覆盖单条对话消息、思考折叠块、按稳定条目键原位更新的工具调用卡、代码 Diff、父步骤内子 Agent 正序分页卡片及严格权限审批卡。不包含页面级外框布局，确保防 XSS 安全转义单一真源。 |
| [clients/apps/desktop-workbench](../../clients/apps/desktop-workbench/package.json) | **L4 Tauri v2 桌面全功能工作台** | 面向三平台本机 Owner 的宽屏多栏控制台：提供工作区/会话树常驻侧栏、分屏时间线与原始 ACP 载荷检查器（`RawInspector`）、连接模式状态指示（进程内宿主或附着后台宿主）、系统原生目录选择联动、配对公钥指纹审批弹窗（涵盖 `RemoteClient` 与 `RemoteNotifier`）、远程协议网关热开关及一致性备份恢复向导。 |

> **Stage 0 骨架收敛说明**：当前工作区中的 [clients/apps/remote-companion](../../clients/apps/remote-companion/package.json) 为架构收敛前的 Stage 0 空占位包，随后续前端实现里程碑正式移除，不再投入业务开发。

## 2. SolidJS（TypeScript）工程与静态门禁规范

前端视图层统一采用 **SolidJS + 严格模式 TypeScript（`.ts` / `.tsx`）**：

1. **端到端强类型与契约自动生成**：所有包继承 [clients/tsconfig.base.json](../../clients/tsconfig.base.json)，开启 `strict`、`noUncheckedIndexedAccess`、`exactOptionalPropertyTypes` 与 `verbatimModuleSyntax`，通过 TypeScript Project References 强制单向包依赖；协议 DTO 由 Rust `contract` 经 `specta` 单一真源生成，消除手写漂移，64 位序号严格限定在 `Number.MAX_SAFE_INTEGER` 安全边界或字符串表示内。
2. **细粒度响应式直连**：依托 SolidJS 无虚拟 DOM 的编译期模板与路径级 `createStore`，`CursorStream` 流式增量（文本 `Append` 与状态 `Replace`）仅精确修改对应真实 DOM 文本或属性节点，组件函数仅在挂载时执行一次，从机制上根除流式输出导致的输入框失焦与长列表重渲染抖动。
3. **静态防误用门禁**：引入 SolidJS 运行时阶段同步启用 `eslint-plugin-solid`（将 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml` 设为错误级阻断），防止人工或编码 Agent 按 React 习惯解构 `props` 或误用 `.map()` 导致响应式静默丢失。
4. **能力倒置与平台 URL 解耦**：共享包不得硬编码 `window.__TAURI_INTERNALS__` 或写死自定义协议前缀（Tauri v2 在 Windows 上将自定义协议映射为 `http://auriga-blob.localhost/<id>`，而在 macOS / Linux 上映射为 `auriga-blob://localhost/<id>`），统一通过 `HostPlatformPort` 注入的适配器方法消费。

## 3. 五道跨桌面 WebView 样式一致性防线

Tauri v2 在三大桌面系统复用各自的原生 WebView 内核（Windows `WebView2`/Blink、macOS `WKWebView`/WebKit、Linux `WebKitGTK`/WebKit）。所有界面开发必须遵守以下五道防线（基础变量已固化于 [tokens.css](../../clients/packages/ui-theme/src/tokens.css)）：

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

1. **零原始 HTML 注入**：Harness 返回的任何正文、标题、工具参数/输出、文件路径、Diff 与未知协议扩展均视为不可信数据，在 `@app/timeline-kit` 与 `@app/desktop-workbench` 中严禁使用 `innerHTML` 等非转义注入手段，防止恶意输出通过 XSS 调用 Tauri IPC 逃逸提权。
2. **严格 CSP 与最小 Capabilities**：Tauri 桌面壳配置封闭 CSP（禁止 `unsafe-inline` / `unsafe-eval` 脚本与外部脚本源，禁止主窗口导航至外部 URL），`capabilities` 仅向本地主窗口开放显式定义的共享通信与宿主管控命令，不挂载开放任意路径或任意 Shell 执行的通用插件。
3. **可执行门禁**：由 [security-boundaries.test.mjs](../../clients/tests/security-boundaries.test.mjs) 在 `npm run check:web` 中扫描全部前端源码（去除注释后），拦截原始 HTML 注入接口（含 SolidJS JSX 的 `innerHTML` 属性）、`@app/contract-client` 中的 `@tauri-apps/*` / DOM 耦合，以及共享包依赖应用的反向引用。
