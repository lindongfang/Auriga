# 前端工程质量、性能、安全及技术债报告

> 本文为前端整合准备专项**交付 5**（第5批产出），全部数据基于当前工作区真实静态扫描、构建产物分析、Node 纯内核基准（`bench:timeline`）与 Chromium / WebKit 双内核真实浏览器性能基准（`bench:workbench`）实测，不含猜测或外推指标。

## 1. 综合结论摘要

| 评估维度 | 当前结论 | 核心实证 | 关键技术债 |
|---|---|---|---|
| **类型与静态门禁** | **优秀** | `tsc` + `vue-tsc`（含 `exactOptionalPropertyTypes: true`）+ ESLint + 17 项边界安全测试全绿；`check:spec` 415/415 场景全映射 | 无阻断项；建议将 `hoverWithoutMediaQuery` 与 `appearance: auto` 纳入长期静态扫描 |
| **自动化测试覆盖** | **优秀** | 37 份 Vitest 单测（507/507 通过）+ 30 份双内核 E2E（432/432 通过）+ 6/6 双内核性能基准通过 | 发现并修复了 `bench-workbench.ts` 文件树选择器失步（3 处）；缺独立长时间 `bench:soak`（本批未执行 5 分钟浸泡压测，单列说明） |
| **运行与流式性能** | **优秀** | 10,000 条历史下 `TimelineIndex` 流式更新中位数 `15.5 µs`（20 会话并发 `2.9 µs`）；双内核 100 Hz 流式输入延迟 5~13 ms、稳定 60 FPS、历史前插锚点漂移 `0.156 px` | 整合时必须保护 `timeline-index.ts` 不被后端旧分支覆盖（否则流式更新将退化 24~61 倍） |
| **产物与包体分块** | **待优化** | 主包 JS `593.05 kB`（gzip `197.47 kB`，触发 Vite `>500 kB` 预警）；CSS `208.91 kB`（gzip `32.64 kB`） | **0 处路由/弹窗懒加载**（设置中心、代码 Diff 引擎、目录浏览器全打入首屏）；Tailwind CSS 0 消费却占约 74 个 `--tw-*` 层体积；`@lucide/vue` 0 引用但仍留 `package.json` |
| **内存与生命周期安全** | **良好** | 全仓 7 处事件监听、9 处定时器、4 处 `ResizeObserver` 均有对称清理；零 `deep: true` watch | `SessionWorkspace.vue` 持有 11 个 `watch` 与 35 个响应式变量，状态流联动密集，存在未来演进误引入循环更新风险 |
| **前端与壳层安全** | **优秀** | 零 `v-html` / `innerHTML` / `eval` / 不安全 `target="_blank"`；Strict CSP（禁用 `unsafe-inline` / `unsafe-eval` / `frame-ancestors 'none'`）；最小 Capabilities 白名单（25 条精确命令）；`localStorage` 仅存非敏感偏好 | `crates/desktop/capabilities/main.json` 与后端分支 `clients/apps/desktop/src-tauri/capabilities/main.json` 整合时须逐条复核权限一致 |
| **代码复杂度与可维护性** | **需结构治理** | 全仓 126 个核心文件合计 32,224 行；前端两包边界清晰 | 存在显著超级组件热点：`SessionWorkspace.vue` 达 **2,691 行**（92.9 KB，占 `vue/` 总量 10%+），另有 7 个 `.vue` 文件超 700 行（详见第 5 节与第 6 批重构计划） |

---

## 2. 工程质量与静态门禁实测

### 2.1 全链路检查执行记录

| 检查命令 | 覆盖范围 | 实测结果 | 备注 |
|---|---|---|---|
| `npm run check:spec` | 13 份长期规格、133 项归档变更、13 份长期套件（579 用例） | **PASS**（415/415 场景全映射） | 第4批修复 `ISS-001` 后恢复全绿 |
| `npm --prefix clients run check:static` | `tsc --build`、`tsc tests`、`eslint`、17 项边界/安全门禁、`vue-tsc` | **PASS** | 含 `exactOptionalPropertyTypes: true` 严格模式 |
| `npm --prefix clients run test:unit` | `@auriga/contract-client` + `@auriga/desktop-workbench` 全部纯逻辑与模型单测 | **PASS**（37 文件 / 507 用例） | 耗时 `3.61s` |
| `npm --prefix clients run build` + `production-build.test.mjs` | 正式生产构建 + `VPRD-001` 反旧框架/反模拟桥校验 | **PASS**（2/2） | 构建耗时 `~4.0s` |
| `npm --prefix clients run test:e2e` | 30 份 Playwright 规格 × Chromium + WebKit 双内核 | **PASS**（432/432） | 含第4批新增 4 项双内核视觉基线回归 |
| `npm --prefix clients run bench:timeline` | Node v22 纯协议时间线投影对比压测（100 ~ 10,000 条 × 1/20 会话） | **PASS** | 耗时 `26s` |
| `npm --prefix clients run bench:workbench` | Chromium + WebKit 双内核真实工作台流式/50k 文件树/锚点基准 | **PASS**（6/6） | 修复 `bench-workbench.ts` 3 处过时树选择器后全绿 |
| `npm --prefix clients run bench:soak` | 长时间（30 区块 × 10s ≈ 5~8 分钟）双内核堆内存/WeakRef 浸泡测试 | **未执行（`not-run`）** | 耗时较长且更适合整合完成后作为合入前专项浸泡门禁执行；已审查脚本逻辑（`bench-soak.ts`）有效 |

### 2.2 本批顺手修复的基准资产缺陷

- **文件**：[bench-workbench.ts](../../../clients/tests/bench-workbench.ts#L118-L130)
- **现象**：首次执行 `bench:workbench` 时，`Vue file index and diff` 在 Chromium 与 WebKit 双内核均 10s 超时（`File view timeout`）。
- **根因**：UI 演进将文件列表升级为带折叠目录和悬浮 `@` 按钮的树视图（`FileTreeNodes.vue`），默认首屏上限调整为 `120` 项，而基准脚本仍沿用旧平铺选择器 `.files button`（断言 `length === 101`）、比对纯 `textContent` 及 `textContent === "Split"`（按钮现显示 `"Diff"`、`aria-label="Split"`）。
- **修复与复测**：同步更新为 `.files .ft-file-row`（`length === 120`）、`getAttribute("aria-label")` 与 `aria-label === "Split"` 后，Chromium `1.6s`、WebKit `4.4s` 双内核一次通过。

---

## 3. 性能实测与产物分块分析

### 3.1 纯协议时间线索引内核基准（`bench:timeline`）

测试环境：Node `v22.20.0` / Windows x64，每组 3 轮、100 Hz 推送节奏，直接对比传统投影（`original`）与当前 Vue 前端分支引入的 `TimelineIndex`（`indexed`）：

| 规模 | `original` 增量中位数 / P95 | `indexed` 增量中位数 / P95 | 增量加速比 | `indexed` 全量重读 / 重排 / 全扫描次数 |
|---|---:|---:|---:|---:|
| 1 会话 × 100 条历史 | `16.2 µs` / `36.9 µs` | `14.4 µs` / `40.2 µs` | 1.1× | `0 / 0 / 0` |
| 1 会话 × 1,000 条历史 | `65.7 µs` / `145.0 µs` | `18.2 µs` / `35.6 µs` | **3.6×** | `0 / 0 / 0` |
| 1 会话 × 10,000 条历史 | `373.4 µs` / `722.0 µs` | **`15.5 µs`** / `37.5 µs` | **24.1×** | `0 / 0 / 0` |
| 20 会话 × 10,000 条历史（6,000 帧） | `178.6 µs` / `452.8 µs` | **`2.9 µs`** / `9.2 µs` | **61.6×** | `0 / 0 / 0` |

> [!IMPORTANT]
> **整合红线发现**：`packages/contract-client/src/timeline-index.ts`（288 行）仅存在于当前 Vue 前端分支，后端重构分支（`codex/backend-refactor-20261215`）尚未合入。跨分支整合时**必须完整保留 `timeline-index.ts` 及其导出**，否则长历史高并发流式性能将倒退 **24~61 倍**。

### 3.2 真实双内核工作台交互性能基准（`bench:workbench`）

| 基准项 | 关键指标 | Chromium `159.0` | WebKit `27.2` | 评价 |
|---|---|---:|---:|---|
| **20 会话 × 10k 历史切换 + 100 Hz 流式键入** | 冷切首屏渲染（P50 / P95） | `33.5 ms` / `51.8 ms` | `63 ms` / `79 ms` | 远优于 100ms 交互门槛 |
| | 热切渲染（P50 / P95） | `32.9 ms` / `33.6 ms` | `48 ms` / `64 ms` | 稳定流畅 |
| | 100 Hz 流式推送中键入响应（P50 / P95） | **`5.0 ms`** / `6.3 ms` | **`13 ms`** / `17 ms` | 零失焦、无卡顿 |
| | 主线程渲染帧间隔（P50 / P95） | `16.6 ms` / `18.1 ms` | `15 ms` / `17 ms` | 稳定 60 FPS |
| **50,000 文件索引树展开、搜索与 Diff** | 首次展开 120 项文件树 | `67.2 ms`（1 次 `56ms` longTask） | `91 ms` | 略高于 50ms 帧预算，可在第6批进一步优化建树 |
| | 50,000 文件全量过滤搜索（P50 / P95） | `33.1 ms` / `34.4 ms` | `31 ms` / `32 ms` | 优秀（30ms 级响应） |
| | 打开源码文件 / 切换 Split Diff | `33.3 ms` / `33.4 ms` | `76 ms` / `62 ms` | 流畅 |
| **冷历史前插与 120 帧往返滚动（4,775 px）** | 滚动锚点像素漂移 | **`0.156 px`** | **`0.156 px`** | 严格 `< 1 px`，视觉零跳动 |
| | 连续滚动帧间隔（P50 / P95） | `16.7 ms` / `16.8 ms` | `16 ms` / `16 ms` | 满帧 60 FPS |

### 3.3 生产构建产物与代码分割诊断

当前 `dist/web/assets/` 实测产物清单：

| 产物文件 | 原始体积 | Gzip 体积 | 构成与诊断 |
|---|---:|---:|---|
| `index-*.js` | **593.05 kB** | 197.47 kB | 触发 Vite `>500 kB` 预警；包含全部业务页面、Pinia、Reka Dialog、`diff-engine.ts`（947 行）、`markdown/parser.ts`（538 行）、`SettingsCenter` 全部 5 面板、`FolderPicker`、`ExternalBrowser` 与 `CommandCenter` |
| `index-*.css` | **208.91 kB** | 32.64 kB | 包含 `@import "tailwindcss"` 编译出的 Preflight / `@layer` 及 74 处 `--tw-*` 变量，而 41 个组件 **0 处使用 Tailwind 工具类**（见 `DEC-002`） |
| `PopoverContentImpl-*.js` | 31.01 kB | 11.27 kB | Reka UI 内部动态拆出的 Popover 分块 |
| `PopoverContentModal-*.js` | 2.21 kB | 0.98 kB | Reka UI 内部动态拆块 |
| `PopoverContentNonModal-*.js` | 2.20 kB | 0.92 kB | Reka UI 内部动态拆块 |

**明确优化机会（归入第6批重构规划与 `DEC-002`）**：
1. **零业务级代码分割（`dynamicImports = 0`）**：将低频或弹窗触发的重型模块改为 `defineAsyncComponent` 按需懒加载（优先级：`SettingsCenter` + 5 个子面板 → `CodeReview` + `diff-engine.ts` → `FolderPicker` / `ExternalBrowser` / `CommandCenter` / `ReviewDialog`），预计可将首屏主包 JS 压至 `< 400 kB`（彻底消除 Vite 预警并缩短冷启动脚本解析时间）。
2. **零消费依赖清理（需审批 `DEC-002`）**：
   - 运行时依赖 `@lucide/vue`：经第3批图标统一收口至 `WorkbenchIcon.vue` 后，全仓引用次数已降为 **0**（产物 `hasLucide = false`），可在确认 `DEC-002` 后直接从 `package.json` 移除；
   - 构建期依赖 `tailwindcss` / `@tailwindcss/vite` / `postcss`：41 个组件 0 处使用工具类，却在 `index.css` 注入 Preflight 与 74 处 `--tw-*` 变量；是否清退或真正启用须通过 `DEC-002` 拍板。

---

## 4. 安全边界、内存生命周期与无障碍审查

### 4.1 前端与 Tauri 桌面壳安全基线

| 安全项 | 审查位置 | 实测结论 |
|---|---|---|
| **XSS / 原始 HTML 注入零容忍** | 全仓 126 文件静态扫描 + `security-boundaries.test.mjs` | `v-html = 0`、`innerHTML = 0`、`eval / new Function = 0`、`dangerouslySetInnerHTML = 0`；Markdown 渲染器采用纯 AST 节点组件化渲染并降级 `javascript:` 等危险协议 |
| **Tauri 严格 CSP** | [tauri.conf.json](../../../crates/desktop/tauri.conf.json#L13) | `default-src 'self'; script-src 'self'; style-src 'self'; ... form-action 'none'; frame-ancestors 'none'; object-src 'none'`，`withGlobalTauri: false`，严格无 `unsafe-inline` / `unsafe-eval` |
| **最小 Capabilities 白名单** | [main.json](../../../crates/desktop/capabilities/main.json) | 仅向 `main` 窗口开放 8 项窗口/事件基础能力与 17 项受控桌面命令，无通配符文件/Shell 放行 |
| **协议包纯净度** | `@auriga/contract-client` | 严格锁定 `ES2023`、零 DOM 与零 `@tauri-apps/*` 依赖，通过 `workspace-boundaries.test.mjs` |
| **无硬编码模型名单** | 全仓生产代码 | `security-boundaries.test.mjs` 扫描通过，模型列表完全驱动自宿主按需探测 |
| **本地持久化边界** | `App.vue` + `models/preferences.ts` | 全仓仅 `App.vue` 注入 `window.localStorage`，且仅存阅读宽度与侧栏目录折叠/置顶偏好，不落盘令牌、密钥或会话正文 |
| **外部链接安全** | `InlineText.vue` 等全仓扫描 | `target="_blank"` 缺失 `noopener` 计数为 **0** |

### 4.2 内存与生命周期审计

对全仓事件监听器、定时器、观察器与响应式监听逐一核对：

- **DOM / Window 事件监听（7 文件）**：`App.vue`（5/5）、`SessionWorkspace.vue`（3/3）、`WorkbenchLayout.vue`（2/2）、`NodeSwitcher.vue`（1/1）、`child-page.ts`（1/1）、`main.ts`（1/1）与 `SessionContext.vue`（2 注册 / 4 清理，在关闭浮层与卸载时双重清理）——**零失配泄漏**。
- **定时器（9 文件）**：`gateway.ts`（`setInterval` 1/1）、`ChildTimeline.vue`（1/1）、`TimelineReader.vue`（`setInterval` 1/1 + `setTimeout` 1/2）、`nodes.ts`、`SessionContext.vue`、`FileBrowser.vue`、`SessionStage.vue`、`MessageActions.vue`、`WorkbenchLayout.vue`——均在 `onBeforeUnmount` / `dispose` 中显式清理。
- **Observer（4 文件）**：`ComposerDock.vue`、`ExternalBrowser.vue`、`TimelineReader.vue`、`SessionWorkspace.vue` 全部 `ResizeObserver` 均有精确 `disconnect()`。
- **Deep Watch 扫描**：全仓 `deep: true` 计数为 **0**（符合编码规范零深度监听要求）。

### 4.3 无障碍（A11y）现状摘要

- **已达标项**：三主题 78 组文字/前景/控件对比度 100% ≥ WCAG AA 4.5:1；`ModalFrame` 基于 Reka UI `DialogRoot` 自动提供 `aria-modal`、背景 `aria-hidden`、焦点陷阱、IME 组词保护与关闭还焦；全站复选/单选保留原生 `<input>` 语义角色与 Space/Tab 键盘操作；`prefers-reduced-motion: reduce` 全局生效。
- **待完善项（非阻断，归入第6批重构）**：
  1. 5 类自绘弹层/菜单（`NodeSwitcher`、目录/会话菜单、`SessionContext`、`chat-density-menu`、`@` 候选）未统一走 Reka UI 浮层原语，键盘箭头循环与边缘碰撞仍靠组件分散手工维护（对应 `ISS-010`）；
  2. `WorkbenchLayout.vue` 悬浮提示 `.rail-tooltip` 仅绑定指针 `mouseover`，纯键盘 Tab 聚焦左右导航轨图标时无对应的 `:focus-visible` 气泡提示（仅依赖 `aria-label` 供读屏器播报）。

---

## 5. 代码复杂度与可维护性技术债清单

全仓 126 个核心文件（共 **32,224 行**，其中 `vue/` 115 文件占 23,551 行）中，复杂度高度集中在以下 Top 10 业务文件：

| 排名 | 文件 | 总行数 | 脚本行数 | 样式行数 | 响应式密度（ref / computed / watch） | 技术债定性 |
|---:|---|---:|---:|---:|---|---|
| 1 | [SessionWorkspace.vue](../../../clients/apps/desktop-workbench/vue/shell/SessionWorkspace.vue) | **2,691** | 540 | 1,623 | 35 / 20 / **11** | **P0 级巨型超级组件**：同时承担左轨、三级目录/会话/归档侧栏、搜索与菜单、主对话顶栏、缓存/密度浮层、协作区编排与全局快捷键，是全仓最大维护瓶颈 |
| 2 | [FileBrowser.vue](../../../clients/apps/desktop-workbench/vue/features/stage/FileBrowser.vue) | **1,056** | 359 | 562 | 15 / 8 / 1 | 混合目录树构建（含递归扁平化）、文件过滤分页、本轮补丁快照展示与代码审阅顶栏切换 |
| 3 | [MessageRow.vue](../../../clients/apps/desktop-workbench/vue/features/timeline/MessageRow.vue) | **1,012** | 108 | 664 | 5 / 9 / 2 | 单组件承载全部 9 类时间线条目（消息、思考块、工具、Diff、子代理委派、审批、提问、计划清单、诊断卡）的样式与分支布局 |
| 4 | [FolderPicker.vue](../../../clients/apps/desktop-workbench/vue/features/sessions/FolderPicker.vue) | **861** | 152 | 548 | 11 / 7 / 1 | 目录浏览、面包屑导航、侧栏快捷入口与内联新建文件夹全揉于单一 SFC |
| 5 | [TimelineReader.vue](../../../clients/apps/desktop-workbench/vue/features/timeline/TimelineReader.vue) | **843** | 406 | 317 | 7 / 10 / **5** | 同时耦合滚动锚点恢复、窗口化分页、四档过程折叠/耗时计时、待决门禁聚合导航与「回到最新」浮层 |
| 6 | [SessionStage.vue](../../../clients/apps/desktop-workbench/vue/features/stage/SessionStage.vue) | **777** | 122 | 526 | 10 / 4 / 1 | 任务进度时间线渲染（约 260 行样式）直接内联在 Stage 容器内，未拆出 `TaskProgressPanel.vue` |
| 7 | [CodeReview.vue](../../../clients/apps/desktop-workbench/vue/features/stage/CodeReview.vue) | **726** | 201 | 399 | 14 / 13 / 2 | 源码/Diff 渲染、页内搜索、变更块导航、行号连选引用与追问卡片集中在单一组件 |
| 8 | [ComposerDock.vue](../../../clients/apps/desktop-workbench/vue/features/conversation/composer/ComposerDock.vue) | **717** | 140 | 463 | 7 / 9 / 2 | 文本域伸缩、`@` 候选、附件/引用芯片、修订备份与右下角上下文环形指标内联在同一 SFC |
| 9 | [AgentBrowser.vue](../../../clients/apps/desktop-workbench/vue/features/stage/AgentBrowser.vue) | **628** | 167 | 355 | 8 / 6 / 2 | 子代理列表与子代理详情双视图合体 |
| 10 | [App.vue](../../../clients/apps/desktop-workbench/vue/App.vue) | **560** | 259 | 172 | 11 / 5 / 3 | 同时承担应用装配、节点生命周期监听、待机态壳层模板（与 `SessionWorkspace.vue` 左/右轨重复编写）与全局横幅/弹窗调度 |

### 技术债优先级汇总

| 编号 | 技术债项 | 严重度 | 建议处理阶段 |
|---|---|---|---|
| **TD-01** | `SessionWorkspace.vue`（2,691 行、11 个 watch）超级组件耦合严重 | **P1** | 第6批规划（拆分阶段 1：优先拆出侧栏、对话顶栏与轨栏复用壳） |
| **TD-02** | 生产首屏主包 JS `593 kB`（零 `defineAsyncComponent` 懒加载） | **P1** | 第6批规划（拆出 `SettingsCenter` / `CodeReview` / `FolderPicker` 异步分块） |
| **TD-03** | Tailwind 4 零消费却入包 `209 kB` CSS + `@lucide/vue` 零引用残留 | **P1** | 人工决策 `DEC-002` 后一次性清理或真正启用 |
| **TD-04** | `MessageRow` / `FileBrowser` / `TimelineReader` / `SessionStage` 超 750 行多职责混写 | **P2** | 第6批规划（拆分阶段 2~3，按领域内聚度逐批拆薄） |
| **TD-05** | 5 类菜单/浮层自绘绝对定位，未统一复用 Reka UI Popover/Menu（`ISS-010`） | **P2** | 第6批规划（与壳层浮层栈收敛一并实施） |
| **TD-06** | `App.vue` 待机态与 `SessionWorkspace.vue` 正常态重复维护左/右轨按钮模板 | **P2** | 第6批规划（抽离统一 `WorkbenchRail.vue`） |
| **TD-07** | 跨平台静态门禁尚未覆盖裸 `:hover` 与 `appearance: auto` 回归拦截 | **P2** | 整合稳定后将两项规则并入 `clients/tests/support/vue-boundaries.mjs` |
| **TD-08** | 缺少整合后 5 分钟双内核内存浸泡证据（`bench:soak`） | **P2** | 前后端正式整合合入前作为准入验证项执行 |
