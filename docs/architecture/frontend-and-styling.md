# 前端同核异构与跨端样式架构

本文定义 Auriga 前端工作区（`clients/`）的同核异构模块划分、SolidJS（TypeScript）工程约束、WebView 安全边界以及解决 Tauri v2 与移动/桌面浏览器跨端样式差异的五道工程防线。总体系统拓扑见 [Auriga 总体系统架构](overview.md)。

## 1. 同核异构设计定位

桌面端重度运维开发与手机/平板远程随身查看在屏幕尺寸、输入方式和安全暴露面上存在本质差异。Auriga 不采用“一套折中页面硬跑全端”，而是采用 **「共享通信内核、样式底座与安全消息卡片，分离双端应用外壳」** 的同核异构架构：

| 模块路径 | 层级定位 | 核心职责与裁剪边界 |
|---|---|---|
| [clients/packages/contract-client](../../clients/packages/contract-client/package.json) | **L1 契约与响应式传输内核** | 承载与 `auriga-contract` 对齐的强类型定义，提供 `SessionTransportPort`（屏蔽 Tauri 进程内 IPC、附着模式本机管道与浏览器 `WSS` 差异）与可选宿主增强接口 `HostPlatformPort`，将 `Watch` / `CursorStream` 映射为前端响应式状态。桌面端所有控制面请求同样统一经 `SessionTransportPort` 流转，不绕过共享通信层另建私有直调接口（支撑总体架构 §2.1 的进程内宿主与后台宿主管道附着双模式）。保持纯 TypeScript 零 DOM 绑定，支持在 Node Vitest 下秒级单测全部并发状态机。 |
| [clients/packages/ui-theme](../../clients/packages/ui-theme/package.json) | **L2 跨端样式与 Token 底座** | 维护现代 CSS Reset、三层设计变量（Primitive → Semantic → Component）、键鼠/触屏自适应指针密度变量、`100dvh` 动态视口与 `<html data-platform="...">` 宿主窗口安全区契约。 |
| [clients/packages/timeline-kit](../../clients/packages/timeline-kit/package.json) | **L3 共享安全渲染原语库** | 跨端唯一共享的 SolidJS 受控原子卡片库：覆盖单条对话消息、思考折叠块、工具调用原位更新、代码 Diff、父步骤内子 Agent 正序分页卡片及严格权限审批卡。不包含任何页面级路由或外框布局，确保双端消息顺序与防 XSS 安全转义 100% 单一真源。 |
| [clients/apps/desktop-workbench](../../clients/apps/desktop-workbench/package.json) | **L4-A Tauri 桌面全功能工作台** | 面向本机 Owner 的宽屏多栏生产力控制台：提供工作区/会话树常驻侧栏、分屏时间线与原始 ACP 载荷检查器（`RawInspector`）、系统原生文件夹选择器联动、可视化配对公钥指纹审批弹窗、Tailscale/TLS 远程热开关及一致性备份恢复向导。 |
| [clients/apps/remote-companion](../../clients/apps/remote-companion/package.json) | **L4-B 同源 Web 轻量伴侣端** | **零 `@tauri-apps/*` 依赖**的纯标准现代 Web 应用（编译内嵌至宿主 HTTPS 服务）：内置 IndexedDB WebCrypto 不可导出私钥保险库与配对引导，采用触屏友好的单列流式布局，仅聚焦 **浏览会话实时/分页历史、接管/释放 `controlEpoch`、管理输入队列、裁决待授权请求** 四类远程核心协同动作，物理裁剪本机可执行路径配置与底层备份等高危宿主面板。 |

## 2. SolidJS（TypeScript）工程与静态门禁规范

前端视图层统一采用 **SolidJS + 严格模式 TypeScript（`.ts` / `.tsx`）**：

1. **端到端强类型**：所有包继承 [clients/tsconfig.base.json](../../clients/tsconfig.base.json)，开启 `strict`、`noUncheckedIndexedAccess`、`exactOptionalPropertyTypes` 与 `verbatimModuleSyntax`，通过 TypeScript Project References 强制单向包依赖。
2. **细粒度响应式直连**：依托 SolidJS 无虚拟 DOM 的编译期模板与路径级 `createStore`，`CursorStream` 流式增量与工具状态原位更新仅精确修改对应真实 DOM 文本或属性节点，组件函数仅在挂载时执行一次，从机制上根除流式输出导致的输入框失焦与长列表重渲染抖动。
3. **静态防误用门禁**：引入 SolidJS 运行时阶段同步启用 `eslint-plugin-solid`（将 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for` 设为错误级阻断），防止人工或编码 Agent 按 React 习惯解构 `props` 或误用 `.map()` 导致响应式静默丢失。
4. **能力倒置渐进增强**：共享组件不得硬编码 `window.__TAURI_INTERNALS__` 环境判断，统一通过 `HostPlatformPort` 可选方法是否存在（如 `pickLocalDirectory?`）渐进渲染本地增强入口。

## 3. 五道跨端 WebView 样式一致性防线

Tauri v2 在各操作系统复用系统原生 WebView（Windows `WebView2`/Blink、macOS/iOS `WKWebView`/WebKit、Linux `WebKitGTK`），同时 `remote-companion` 运行在外部移动与桌面浏览器中。所有界面开发必须遵守以下五道防线（基础变量已固化于 [tokens.css](../../clients/packages/ui-theme/src/tokens.css)）：

### 防线 1：基础控件接管与去“网页违和感”锁定
- 全局对 `button, input, textarea` 声明 `appearance: none`；**禁止使用跨平台外观分裂的原生 `<select>`、原生复选框或原生日期控件**，统一使用轻量无头可访问性原语（`@kobalte/core`）配合语义 Token 自绘弹出层，根除暗色模式下弹出系统白底菜单的问题。
- 同时配置 `scrollbar-width: thin` 与 `::-webkit-scrollbar` 统一窄滚动条；全局设置 `overscroll-behavior: none` 消除窗口边缘橡皮筋回弹白边；外壳默认 `user-select: none`，仅对 `.selectable-content`、代码块与输入控件开放文本选择。

### 防线 2：三层语义 Token 与指针设备自适应密度
- 严禁在业务组件内硬编码十六进制色值，统一按 `Primitive → Semantic → Component` 三层变量消费。
- 通过 `@media (pointer: fine)` 与 `@media (pointer: coarse)` 自动切换交互密度：键鼠桌面保持紧凑高信息密度（`--control-height: 34px`、`--font-size-input: 13px`）；触屏设备自动放大点击热区至 `44px`，并将 `--font-size-input` 提升至 **`16px`**，阻断 iOS WebKit 点击小字号输入框时强制放大页面的缺陷。
- 所有悬停高亮样式必须包裹在 `@media (hover: hover) and (pointer: fine)` 中，防止触屏点击后 `:hover` 状态粘滞。

### 防线 3：宿主安全区属性契约与 `100dvh` 动态视口
- 应用启动入口在根节点注入 `<html data-platform="tauri-windows | tauri-macos | tauri-linux | tauri-mobile | browser">`，布局层统一消费 `--safe-top / --safe-right / --safe-bottom / --safe-left` 自动避让系统标题栏控制区、macOS 红绿灯按钮及移动端刘海与底部手势横条。
- 全屏工作台容器**全面禁用 `100vh`，统一使用 `100dvh`**，并在移动端配置 `interactive-widget=resizes-content`，确保软键盘弹起或浏览器地址栏伸缩时底部输入框紧贴键盘不遮挡。

### 防线 4：实色语义分层与 WebKit 溢出防御
- 坚持高对比度实色语义分层面板（`--bg-canvas` / `--bg-surface` / `--bg-surface-subtle` + `1px` 细边框），不依赖跨系统透明窗口或大面积 `backdrop-filter: blur()`，规避 `WebKitGTK` 与部分核显驱动下的黑边、圆角裁切失效与滚动掉帧。
- 凡包含内部滚动区域（会话列表、消息时间线、子 Agent 展开区）的 Flex / Grid 子容器，必须显式声明 `min-width: 0; min-height: 0`（或挂载 `.scroll-region`），防止 WebKit 内核下子内容无限撑高父容器导致滚动失效。
- 暗色模式开启 `-webkit-font-smoothing: antialiased` 对齐跨系统字重，动态计数与耗时统一启用 `font-variant-numeric: tabular-nums`。

### 防线 5：Blink + WebKit 双内核自动化门禁
- 前端浏览器与视觉回归测试同时启用 Playwright 的 `chromium`（对应 Windows `WebView2` / Android）与 `webkit`（对应 macOS `WKWebView` / iOS Safari / Linux `WebKitGTK`）双引擎，在提交门禁自动拦截跨内核布局溢出与焦点异常。

## 4. WebView 与同源内容安全红线

1. **零原始 HTML 注入**：Harness 返回的任何正文、标题、工具参数/输出、文件路径、Diff 与未知协议扩展均视为不可信数据，在 `@auriga/timeline-kit` 与双端应用中严禁使用 `innerHTML` 等非转义注入手段，防止恶意输出通过 XSS 调用 `window.__TAURI_INTERNALS__` 逃逸提权。
2. **严格 CSP 与最小 Capabilities**：Tauri 桌面壳配置封闭 CSP（禁止 `unsafe-inline` / `unsafe-eval` 脚本与外部脚本源，禁止主窗口导航至外部 URL），`capabilities` 仅向本地主窗口开放显式定义的共享通信与宿主管控命令，不挂载开放任意路径或任意 Shell 执行的通用插件。
3. **可执行门禁**：引入 ESLint 之前，由 [security-boundaries.test.mjs](../../clients/tests/security-boundaries.test.mjs) 在 `npm run check:web` 中扫描全部前端源码（去除注释后），拦截原始 HTML 注入接口（含 SolidJS JSX 的 `innerHTML` 属性）、远程伴侣端及其传递依赖中的 `@tauri-apps/*` / `__TAURI*` 耦合，以及共享包依赖应用的反向引用。引入 `eslint-plugin-solid` 后应同时启用 `solid/no-innerhtml` 作为错误级规则。
