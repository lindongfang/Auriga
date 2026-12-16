# 前端资产清单、工程基线与视觉覆盖矩阵

> 本文为前端整合准备专项**交付 1**，随各批次推进原地更新实测状态，不以部分页面截图替代全局验收。

## 1. 前端工程与源码资产清单

前端工作区位于 `clients/`，收敛为两包结构（由 [workspace-boundaries.test.mjs](../../../clients/tests/workspace-boundaries.test.mjs) 与 [production-build.test.mjs](../../../clients/tests/production-build.test.mjs) 守护）：

| 工作区包 | 目录 | 源码文件数 | 核心职责 |
|---|---|---:|---|
| `@auriga/contract-client` | `clients/packages/contract-client/src/` | 7 | Rust 生成协议类型（`generated/contract.ts` 2279 行）、传输内核、恢复状态机、多节点协调、时间线投影与 `TimelineIndex`（零 DOM / Vue / Tauri） |
| `@auriga/desktop-workbench` | `clients/apps/desktop-workbench/` | 119 | Vue 3 + TypeScript 唯一生产桌面工作台（`vue/` 115 文件 + `code/` 2 文件 + `markdown/` 2 文件） |

### 1.1 `@auriga/desktop-workbench` 分层资产分布

| 模块层 | 目录 | 文件数 | 样式行数 | 代表大文件（按行数） |
|---|---|---:|---:|---|
| 应用入口与运行时 | `vue/main.ts`、`vue/App.vue`、`vue/app/runtime/` | 4 | 172 | `App.vue`（559 行） |
| 工作台壳层与布局 | `vue/shell/` | 7 | 2,429 | `SessionWorkspace.vue`（2,675 行，含 1,611 行样式）、`workbench.css`（492 行）、`CommandCenter.vue`（282 行）、`NodeSwitcher.vue`（275 行） |
| 功能：对话与输入 | `vue/features/conversation/` | 6 | 936 | `ComposerDock.vue`（711 行）、`ComposerSelect.vue`（257 行）、`RunOptions.vue`（257 行）、`ReviewDialog.vue`（157 行）、`AttachmentPreview.vue`（102 行） |
| 功能：时间线与卡片 | `vue/features/timeline/` | 10 | 2,188 | `MessageRow.vue`（930 行）、`TimelineReader.vue`（841 行）、`GateCard.vue`（433 行）、`QuestionForm.vue`（352 行）、`ToolCard.vue`（294 行）、`ChildTimeline.vue`（288 行）、`MessageActions.vue`（230 行） |
| 功能：会话管理 | `vue/features/sessions/` | 5 | 1,419 | `FolderPicker.vue`（860 行）、`SessionContext.vue`（481 行）、`ExternalBrowser.vue`（389 行）、`SessionEditor.vue`（325 行） |
| 功能：协作区 | `vue/features/stage/` | 8 | 2,135 | `FileBrowser.vue`（1,065 行）、`SessionStage.vue`（776 行）、`CodeReview.vue`（727 行）、`AgentBrowser.vue`（624 行）、`FileTreeNodes.vue`（282 行） |
| 功能：设置中心 | `vue/features/settings/` | 7 | 1,284 | `SettingsCenter.vue`（573 行）、`DriversPanel.vue`（325 行）、`GatewayPanel.vue`（316 行）、`AppearancePanel.vue`（261 行）、`NodesPanel.vue`（252 行）、`WorkbenchPanel.vue`（238 行） |
| 通用 UI 与样式 | `vue/ui/` | 10 | 957 | `theme.css`（675 行）、`WorkbenchIcon.vue`（356 行）、`CodeFence.vue`、`MarkdownText.vue`、`ModalFrame.vue`、`WindowControls.vue`、`HarnessIcon.vue`、`OptionPopover.vue`、`InlineText.vue`、`dom.ts` |
| 业务操作 / 状态 / 通信 / 共享 | `vue/actions/`、`models/`、`backend/`、`services/`、`shared/` | 58 | 0 | 11 个 action、16 个 model、9 个 backend、1 个 service、21 个 shared |
| 无框架纯算法引擎 | `code/`、`markdown/` | 4 | 0 | `diff-engine.ts`（856 行）、`parser.ts`（487 行）、`density.ts`（293 行）、`highlight.ts`（272 行） |

### 1.2 测试与质量资产盘点

| 资产类别 | 位置 | 数量 | 基线实测结论（HEAD `e6dd9b72`） |
|---|---|---:|---|
| 静态边界与安全门禁 | `clients/tests/*-boundaries.test.mjs`、`production-build.test.mjs` | 4 文件（19 子测） | 全部通过（19/19） |
| 单元测试（Vitest） | `clients/tests/unit/*.test.ts` | 37 文件（507 用例） | 全部通过（507/507，3.56s） |
| 双内核 E2E 回归（Playwright） | `clients/tests/e2e/vue-*.spec.ts` | 30 文件（428 用例：Chromium 214 + WebKit 214） | 414 passed / 14 failed（`VPREF-001`×2、`VSET-001/003`×12 均因 `ISS-002` 超时） |
| 性能与浸泡基准 | `clients/tests/bench-*.{mjs,ts}`、`soak.config.ts` | 4 套件 | 待第5批评估与抽样 |
| OpenSpec 规范与套件映射 | `openspec/specs/desktop-workbench/spec.md`、`testing/suites/desktop-workbench/tests.md` | 1 长期规格 + 1 长期套件 | `check:spec` 失败 1 项（`ISS-001` 缺失场景映射） |
| 历史 AI QA 剧本 | `testing/ai-qa/scenarios/workbench-exploratory.md` | S1~S9 | 仍停留在 SolidJS 时代路径与三栏/转向假设，需在第4/5批同步更新或标注偏差 |

### 1.3 可达页面、功能区域、弹窗与浮层全清单（31 个视觉面）

| 区域ID | 页面 / 功能区域 / 弹窗 / 浮层 | 主承载组件 | 交互与状态覆盖重点 |
|---|---|---|---|
| **Z1** | 左侧主导航轨（Activity Rail） | `WorkbenchLayout` + `SessionWorkspace` / `App` | 品牌锚点+在线圆点、目录/会话/归档三视图切换、待处理/运行中角标、主题轮换、设置入口、悬浮 Tooltip |
| **Z2** | 会话侧栏（目录 / 会话优先级 / 归档箱） | `SessionWorkspace` + `NodeSwitcher` | 节点切换器、收合/新建/折栏按钮、节点搜索+`Ctrl+K` 按钮、四态筛选胶囊、目录置顶/悬停动作、超3条折叠、空态、归档视图 |
| **Z3-H** | 对话顶栏与工作区详情弹层 | `SessionWorkspace` + `SessionContext` | 会话标题、拓扑胶囊（本地/远程/断连/+N/-M）、工作区详情弹层（同步模式/分支/路径复制/缓存指标/派生/显示模式）、四档过程下拉菜单、协作开关 |
| **Z3-B** | 对话主时间线与提醒条 | `TimelineReader` + `MessageRow` + `MessageActions` | 顶部待介入聚合提醒条、长静默软提示条、向上加载历史、11 类条目、Markdown 富文本/GFM 宽表/未闭合代码块/危险链接、回底胶囊、右键菜单、悬停消息操作栏与原地编辑 |
| **Z3-C1** | 过程卡片（思考/只读工具组/常规工具/分段输出） | `MessageRow` + `ToolCard` | 4 档密度切换（全部展开/标准/精简工作流折叠/专注保底）、运行中/完成/失败工具、步骤耗时、长输出截断与旁路分段读取 |
| **Z3-C2** | 结构化交互卡片（审批/多题提问/URL 授权/诊断/清单/变更/委派） | `GateCard` + `QuestionForm` + `MessageRow` | 命令与补丁双形态审批（≤4 项与 >4 项折叠）、多题 Tab 提问与终态对照回看、本机 vs 远端 URL 授权、只读清单、变更汇总、子代理委派冒泡 |
| **Z3-D** | 底部悬浮弹性输入坞 | `ComposerDock` + `ComposerSelect` + `RunOptions` | 顶部只读任务进度条/排队条/离线重连条/归档锁定条、`@` 文件引用浮层、引用与附件芯片、上下文占用环形指示、模型/推理/权限（含高危警示）浮层、单按钮发送/排队/停止 |
| **Z4-F** | 协作区：文件树与变更列表 | `SessionStage` + `FileBrowser` + `FileTreeNodes` | 全部文件/已变更筛选、搜索、目录折叠与变更色点、悬停 `@` 引用、截断提示、本轮补丁列表、空态/加载/错误态 |
| **Z4-R** | 协作区：只读源码与 Split Diff 审阅 | `FileBrowser` + `CodeReview` | 源码/Split 双视图、历史轮次快照横幅、增删统计 5 格条、变更块步进、上下文折叠、自动换行、页内搜索、新版行号区间连选胶囊、二进制/超限/已删拦截态 |
| **Z4-T** | 协作区：任务进度页 | `SessionStage` | 进度总览条、已完成/进行中/待处理只读列表、空清单态 |
| **Z4-A** | 协作区：子代理列表与详情 | `AgentBrowser` + `ChildTimeline` | 子代理状态列表（运行/待审/待答/失败/不可用）、子时间线 1:1 复用、正序加载更多、无独立停止提示、复制对话、关联文件往返返回 |
| **Z4-I** | 协作区：消息原始载荷检查器 | `SessionStage` | 顶部返回与复制 JSON、受控 `<pre><code>` 格式化展示、宽文本防溢出 |
| **Z5** | 右侧协作导航轨 | `WorkbenchLayout` + `SessionWorkspace` | 文件/任务/子代理图标入口、未读/待审红点与角标、Windows 顶栏三键安全区延伸衔接、`<640px` 隐藏降级 |
| **S0** | 待机态与异常横幅（无宿主/断连/关窗拦截） | `App.vue` + `WindowControls` | 桌面宿主不可用态、连接中/同步失败/受限待机画布、顶部断连重连/操作提示横幅、Windows 无边框右上角 102px 控制三键、关窗确认弹窗 |
| **M1** | 节点切换器下拉浮层 | `NodeSwitcher` | 本地/远端/断连/通知端多节点列表、状态计数、行内设置图标入口、远程列表失败告警 |
| **M2** | 目录更多菜单与会话右键/快捷菜单 | `SessionWorkspace` | 底部自动翻转（`.is-up`）、置顶/新建/浏览外部会话、重命名/派生/归档/删除、消息右键检查数据 |
| **M3** | 命令中心（`Ctrl+K` / `⌘K`） | `CommandCenter` | 模糊搜索、键盘上下选择、分页导航、归档/文件异步状态条、空结果态、禁用项（如审查受阻） |
| **M4** | 新建 / 派生 / 重命名 / 归档 / 恢复 / 彻底删除弹窗 | `SessionEditor` + `RunOptions` | 路径+最近目录、驱动网格、模型/权限选项（高危警示）、独立工作树复选与分支校验、清理受管工作树高危警告 |
| **M5** | 受控工作目录浏览器（含嵌套新建文件夹） | `FolderPicker` | 左侧快捷/盘符/最近目录、面包屑、过滤搜索、Git 标识、内联新建文件夹输入条与校验报错、不可达/空目录态 |
| **M6** | 外部原生会话浏览弹窗与全屏只读预览视图 | `ExternalBrowser` | 驱动能力标记、游标分页、已登记列表、不支持降级提示、只读预览画布+截断提示+接管输入区（登记 vs 发送接管） |
| **M7** | 原生代码审查弹窗 | `ReviewDialog` | 四类目标切换（未提交改动/基准分支/提交哈希/自定义指令）、表单校验错误、忙碌阻断提示 |
| **M8** | 草稿附件本地预览弹窗 | `AttachmentPreview` | 文本预览（含 128 KiB 截断提示）、图片 Canvas 预览、二进制/不支持格式提示 |
| **M9** | 设置中心（4 组 12 页 + 嵌套确认/编辑弹窗） | `SettingsCenter` + 5 个子面板 | 通用（工作树开关+防休眠不可用）、外观（3 主题色卡+3 阅读宽+4 密度卡）、通知、快捷键、节点连接（本机停机+远程配对码粘贴/预览确认/移除）、智能体驱动（已集成/目录/编辑弹窗/移除确认）、网关服务（热启确认/配对码倒计时/2A 审批与角色降级）、信任设备（分级撤销）、存储空间（账单+软水位+瘦身确认）、数据备份（绝对路径校验+恢复命令）、运行诊断（脱敏自检）、关于（版本复制）；覆盖 `local_owner` / `remote_client` / `remote_notifier` 权限裁剪 |

## 2. 视觉与交互覆盖矩阵（风险组合设计）

为兼顾全覆盖与执行效率，采用「正交基线 + 风险组合」矩阵（独立预览端口 `14175`，页面外注入 Mock 桌面桥，零生产入侵）：

### 2.1 覆盖维度

- **主题（3 套）**：`Daylight`（默认）、`Obsidian`、`Slate`
- **浏览器内核（2 种）**：`Chromium`（对应 Windows WebView2）、`WebKit`（对应 macOS WKWebView / Linux WebKitGTK）
- **窗口视口与平台安全区（5 档）**：
  - 大窗口：`1920×1080`
  - 常规窗口：`1440×900`（叠加 `tauri-windows` 与 `tauri-macos` 安全区专项核验）
  - 断点临界：`1140×800` / `1139×800`（协作区停靠↔抽屉）、`809×760` / `808×760`（侧栏停靠↔分显）
  - 小窗口/窄屏：`1024×700`（经典紧凑桌面）与 `390×600`（极限窄窗）
- **数据与交互状态（6 类）**：正常丰富态、空态、加载态、错误/断连态、禁用/只读/归档/受限权限态、极端数据态（超长无空格标题/路径、6 列 GFM 宽表、长工具输出、>4 项审批选项、大 JSON、多行撑高输入坞）

### 2.2 场景组合矩阵（共 16 个核心视觉场景组 `V01`~`V16`）

| 场景ID | 覆盖区域 | 主题组合 | 视口与平台 | 内核 | 状态与交互检查点 | 第2批状态 |
|---|---|---|---|---|---|---|
| **V01** | Z1 + Z2 + Z3-H/B/D + Z5（默认工作台全景） | Daylight / Obsidian / Slate | 1440×900 (`tauri-windows` & `tauri-macos`)、1920×1080、1024×700、390×600 | Chromium + WebKit | 五区比例、Windows 102px 窗口三键与顶栏底线对齐、macOS 72px/28px 安全区、三主题对比度、零溢出、鼠标悬停/Tooltip | **已实测**（发现 `ISS-013`/`ISS-014`/`ISS-017`） |
| **V02** | Z2 + M1 + M2（侧栏三模式、节点切换与上下文菜单） | Daylight / Obsidian | 1440×900、1024×700、390×600 | Chromium + WebKit | 目录/会话/归档切换、四态筛选不换行、超3条展开收起、长标题省略、节点切换浮层（含设置按钮可达性）、底行右键向上翻转 | **已实测**（实图证实 `ISS-002`） |
| **V03** | Z3-B + Z3-C1（时间线 4 档密度、Markdown 与工具输出） | Daylight / Obsidian / Slate | 1440×900、1024×700、390×600 | Chromium + WebKit | expanded/all/compact/zen 四档切换、GFM 6 列宽表局部滚、未闭合代码块高亮、危险链接降级、长工具日志与分段加载、悬停操作栏 | **已实测**（发现 `ISS-015`） |
| **V04** | Z3-C2（审批卡、多题提问卡、URL 授权、诊断卡、待介入提醒条） | Daylight / Obsidian / Slate | 1440×900、1024×700、390×600 | Chromium + WebKit | 命令审批（4 项与 >4 项收纳）、补丁审批内嵌 Diff、多题提问 Tab/取消选中/提交回看、本机 vs 远端 URL 授权、顶栏待介入条跳转、长静默提示条 | **已实测**（发现 `ISS-015` 叠压授权按钮、`QuestionForm` 原生 resize 句柄） |
| **V05** | Z3-D + M8（输入坞全状态、`@` 浮层、能力选择与附件预览） | Daylight / Obsidian / Slate | 1440×900、1024×700、390×600 | Chromium + WebKit | 多行撑高输入、上下文占用环、高危权限选择与浮层、运行中排队/停止、归档只读锁、离线锁定、`@` 引用浮层防遮挡、文本/图片/二进制附件预览弹窗 | **已实测**（附件预览触发 `ISS-011` 遮罩穿透，其余通过） |
| **V06** | Z4-F + Z4-R（协作区文件树与双栏 Split Diff 审阅） | Daylight / Obsidian / Slate | 1440×900、1139×800（抽屉）、1024×700、390×600 | Chromium + WebKit | 文件树筛选/折叠色点/截断提示、源码与 Split 视图、页内搜索、行号区间连选胶囊、历史轮次快照横幅、二进制/超限/已删拦截态 | **已实测**（1139 抽屉右上角触发 `ISS-013`） |
| **V07** | Z4-T + Z4-A + Z4-I（任务、子代理与原始载荷检查器） | Daylight / Obsidian | 1440×900、1024×700、390×600 | Chromium + WebKit | 任务进度卡与空态、子代理列表与子时间线复用、无独立停止提示、子代理→代码审阅→Esc 往返、宽 JSON 原始载荷检查器 | **已实测**（通过） |
| **V08** | M3（命令中心 `Ctrl+K`） | Daylight / Obsidian / Slate | 1440×900、390×600 | Chromium + WebKit | 键盘上下选中态、长路径提示截断、空搜索结果、禁用审查项、分页条、Esc 还焦 | **已实测**（发现 `ISS-011` 与 `ISS-016` 长标题撑高） |
| **V09** | M4 + M5（新建/派生/重命名/归档/删除 + 目录浏览器） | Daylight / Obsidian / Slate | 1440×900、1024×700、390×600 | Chromium + WebKit | 原生 checkbox 外观检查、工作树分支报错、清理高危警示、嵌套目录浏览器（盘符/面包屑/Git 标识/新建文件夹内联条与校验错）、Esc 逐层关闭 | **已实测**（实图证实 `ISS-003`、`ISS-011`） |
| **V10** | M6 + M7（外部会话浏览/预览接管 + 原生代码审查弹窗） | Daylight / Obsidian | 1440×900、1024×700、390×600 | Chromium + WebKit | 外部列表/能力标记/不支持降级、全屏只读预览+截断徽章+接管输入区、审查四类目标切换与报错/忙碌禁用 | **已实测**（发现 `ISS-011` 及外部预览顶栏 `ISS-013`） |
| **V11** | M9-A（设置中心：工作台四页——通用/外观/通知/快捷键） | Daylight / Obsidian / Slate | 1440×900、1024×700、390×600 | Chromium + WebKit | 左栏分组导航 vs 窄屏顶栏切换、主题微缩色卡、阅读宽分段控件、4 档密度卡片、开关控件、快捷键表格、关于页复制反馈 | **已实测**（发现 `ISS-011` 及 390×600 严重叠压 `ISS-012`） |
| **V12** | M9-B（设置中心：运行环境——节点连接/智能体驱动 + 嵌套弹窗） | Daylight / Obsidian / Slate | 1440×900、390×600 | Chromium + WebKit | 本机停机确认、配对码粘贴预览确认、远程节点列表、驱动列表/目录、编辑驱动弹窗（原生 checkbox/radio 跨内核实测！） | **已实测**（实图证实 `ISS-003` 与 `ISS-016` 权限行挤压） |
| **V13** | M9-C（设置中心：远程接入——网关服务/信任设备 + 2A 审批/撤销） | Daylight / Obsidian / Slate | 1440×900、390×600 | Chromium + WebKit | 网关开关确认、短期配对码倒计时、2A 待审列表与角色降级弹窗（原生 radio 实测）、信任设备与分级撤销弹窗 | **已实测**（实图证实 `ISS-003` 与底栏不统一 `ISS-006`） |
| **V14** | M9-D（设置中心：系统四页——存储/备份/诊断/关于 + 权限裁剪） | Daylight / Obsidian | 1440×900、390×600 | Chromium + WebKit | 存储账单/软水位警告/瘦身确认、备份路径校验与恢复命令、运行诊断报告、`remote_client` 与 `remote_notifier` 导航裁剪 | **已实测**（权限裁剪与内容通过，一级弹窗含 `ISS-011`） |
| **V15** | S0（待机态、空会话、断连横幅、无宿主错误、关窗拦截确认） | Daylight / Obsidian / Slate | 1440×900、390×600 | Chromium + WebKit | 桌面宿主不可用告警、连接中/同步失败待机页、本机离线横幅、关窗活跃任务确认弹窗 | **已实测**（关窗弹窗首现 `ISS-011` 左轨穿透遮罩） |
| **V16** | 全局键盘路径、焦点轮廓与减少动效（`prefers-reduced-motion`） | Daylight / Obsidian | 1440×900 | Chromium + WebKit | 纯 Tab 导航可见焦点环不被底色遮盖、多层浮层 Esc 退栈还焦、动效关闭态检查 | **已实测**（搜索框与按钮焦点清晰，原生 radio 焦点弱于自定义样式） |

## 3. 无法触达或超出本专项边界的未执行场景登记

| 编号 | 场景 | 原因与边界 | 后续承接 |
|---|---|---|---|
| **NA-01** | macOS `WKWebView` 与 Linux `WebKitGTK` 物理真机渲染、红绿灯与系统字体微调 | 当前环境为 Windows，本专项使用 Playwright `webkit` 引擎做布局/滚动/溢出等效仿真，无法代替真机窗口框架与系统字体光栅化 | GitHub Actions 三平台 CI 及发版前实机冒烟 |
| **NA-02** | Windows `WebView2` 原生无边框窗口拖拽、系统级快捷键冲突与安装器升级回退 | 本专项聚焦 Web Mock 隔离验收，不拉起真实宿主或修改 Tauri 壳 | 前后端整合后按 `testing/guides/vue-workbench.md` 执行 `vue-upgrade.ps1` 与 `vue-startup.mjs` |
| **NA-03** | 真实 Codex / Agy / Pi 驱动会话、真实 TLS 远程配对与真实系统剪贴板/输入法（IME）候选窗定位 | 明确授权边界禁止连接真实 Harness 或发送真实模型请求 | 整合完成后按 `testing/guides/harness-verification.md` 实机验收 |
