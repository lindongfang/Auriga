# 前端模块职责审查、架构调整方案与分批重构计划

> 本文为前端整合准备专项**交付 6（前端模块职责及架构调整方案）与交付 7（前端分批重构计划）**（第6批产出）。严格遵守专项授权边界：**本批仅完成全量架构审计、职责边界调整方案与低风险分批重构路线图编制，不实施任何大规模目录重构、状态流改造或插件化落地**。

---

## 第一部分：前端架构审查与模块职责梳理（交付 6）

### 1.1 现状目录规模与依赖拓扑实测

基于对 `clients/apps/desktop-workbench/vue/`（115 文件 / 23,551 行）与外部纯逻辑包（`code/`、`markdown/`、`@auriga/contract-client`）的全量静态扫描：

| 目录 / 层级 | 文件数 | 代码行数 | 当前实际职责 | 与[前端架构规范](../../architecture/frontend/overview.md)对比评估 |
|---|---:|---:|---|---|
| `(root)`（`App.vue`, `main.ts`） | 2 | 575 | 应用根挂载、全局生命周期、节点切换、横幅提示、**待机态五区壳模板** | 职责偏重：待机态手写了一整套与 `SessionWorkspace.vue` 重复的左/右轨按钮模板 |
| `shell/` + `shell/layout/` | 8 | 4,138 | 五区布局、`WorkbenchLayout`、节点切换、命令中心、**巨型 `SessionWorkspace.vue`（2,691 行）** | **最大架构偏离点**：`SessionWorkspace.vue` 跨层吞噬了会话侧栏、对话顶栏、缓存/密度浮层与菜单逻辑 |
| `features/timeline/` | 10 | 3,701 | 主/子时间线阅读器、80 条窗口、消息行、审批/提问/工具卡、消息编辑 | 窗口化与 `TimelineIndex` 配合出色，但 `MessageRow`（1,012 行）和 `TimelineReader`（843 行）职责过密 |
| `features/stage/` | 8 | 3,573 | 协作舞台（文件树、代码审阅、子代理列表/详情、任务清单、RawInspector） | 整体清晰，但 `FileBrowser`（1,056 行）混杂建树/补丁/审阅顶栏，`SessionStage`（777 行）内联任务进度面板 |
| `features/sessions/` | 5 | 2,057 | 会话编辑器、目录浏览器、外部会话接管、顶栏工作区上下文 | 模块内聚较好，`FolderPicker`（861 行）可按面板区拆薄 |
| `features/settings/` | 7 | 1,760 | 双栏设置中心及 5 类业务设置面板 | 第3批已收口样式原语，边界清晰；适合作为首屏懒加载第一候选 |
| `features/conversation/` | 6 | 1,504 | 弹性输入坞、运行选项、附件预览、原生代码审查弹窗 | 边界清晰，`ComposerDock`（717 行）中 `@` 候选与上下文环可下沉子组件 |
| `actions/` | 11 | 1,946 | 会话管理、发送队列、流跟随、审批、系统/驱动/网关/节点业务动作与状态机 | **事实上的核心业务编排层**（`management.ts` 418 行、`turn.ts` 355 行、`streams.ts` 270 行），通过 prop 树向下传递 |
| `models/` | 17 | 454 | Pinia 轻量外观/偏好/默认工作树状态，以及极薄的模型状态结构（大多 6~34 行） | 与 `actions/` 分界模糊：大量本属领域状态机的并发锁与缓存字段实际在 `actions/` 内部闭包维护 |
| `backend/` + `backend/api/` | 9 | 1,181 | Tauri 桌面桥接、目录与多节点传输管理、Blob 分片、6 组强类型命令 API | **分层最规范**：单向依赖 `shared/` 与 `@auriga/contract-client`，零 UI/Vue 组件耦合 |
| `shared/` | 19 | 1,108 | 纯 TS 领域格式化、校验、排序、工作树/耗时/缓存遥测计算 | 高度纯净、易单测（507 单测主力） |
| `ui/` | 10 | 1,802 | 全局主题令牌与原语 CSS、Reka Dialog/Popover 封装、Markdown/代码高亮、图标与窗口三键 | **原语薄弱**：仅封装 2 个 Reka 组件，缺失统一的 DropdownMenu/PopoverCard，导致 5 类自绘菜单散落业务层 |
| `app/runtime/` + `services/` | 3 | 152 | 目录启动、关窗守卫、Tauri 原生窗口三键 IPC | 轻量清晰，符合壳层隔离原则 |

### 1.2 依赖方向守卫核查（优势与底线）

通过静态依赖图扫描确认，当前工作区在 `vue-boundaries.test.mjs` 守护下保持了非常健康的底层单向依赖：
- `backend -> shared`（12 边）、`models -> shared`（8 边）、`ui -> markdown`（3 边），**零反向回指、零循环依赖**；
- `features/` 与 `shell/` 从不直接越权调用 `@tauri-apps/*` 或 `backend/` 内部通道，所有宿主交互均收敛经由 `actions/` 或 `backend/api/`；
- **重构底线**：后续任何架构调整都必须维持 `vue-boundaries.test.mjs` 17 项门禁持续绿灯，不得放宽依赖方向检查。

### 1.3 六大核心架构问题诊断

1. **P0 — `SessionWorkspace.vue` 上帝组件职责越界（2,691 行 / 35 ref / 20 computed / 11 watch）**
   - 同时负责：① 左右活动轨；② 三模式会话侧栏（目录树、状态优先级流、归档箱、筛选、搜索、目录/会话右键菜单）；③ 主对话顶栏（标题、拓扑、缓存遥测卡、四档密度菜单、静默警告条）；④ 协作区开关/自动折叠左栏联动；⑤ 全局键盘快捷键；⑥ 弹窗挂载。
   - 后果：任一局部交互调整（如修改顶栏断行或侧栏菜单）都需在近 2,700 行上下文中排查 11 个 `watch` 的副作用，维护与评审成本极高。
2. **P1 — 待机壳与工作台壳重复维护导航轨（`App.vue` vs `SessionWorkspace.vue`）**
   - `App.vue` 在 `!active` 待机态复制了与 `SessionWorkspace.vue` 几乎一致的左轨（品牌标、目录/会话/归档、主题、设置）与右轨（文件/任务/子代理）模板和快捷键提示，形成双源维护隐患。
3. **P1 — 浮层原语与互斥调度碎片化（`ISS-010`）**
   - 仅 `ModalFrame` 与 `ComposerSelect` 复用 `reka-ui`；`NodeSwitcher`、目录/会话菜单、`SessionContext`、`chat-density-menu` 与 `@` 候选浮层各自手写 `position: absolute` + 全局 `pointerdown`/`keydown` 监听与焦点归还，缺乏统一碰撞反转、越界保护和互斥栈调度。
4. **P1 — 零业务级代码分割导致首屏主包臃肿（593 kB JS）**
   - 设置中心 5 个子面板、代码 Diff 引擎（947 行）、目录浏览器与外部会话接管全部静态打入主包入口，首屏加载即解析大量低频代码。
5. **P2 — `features/stage` 与 `features/timeline` 存在 4 个 >750 行多职责混写组件**
   - `FileBrowser.vue`（1,056 行）、`MessageRow.vue`（1,012 行）、`TimelineReader.vue`（843 行）、`SessionStage.vue`（777 行）内部同时包含算法/计时/滚动状态机与多形态模板，阻碍独立单测与局部增量优化。
6. **P2 — `models/` 与 `actions/` 状态归属双轨化及文档-实现技术栈漂移**
   - 文档声明 Tailwind + shadcn-vue + CVA + TanStack Virtual，而实际采用「语义 CSS 变量 + 轻 Reka UI + 自研 80 条窗口 + `TimelineIndex`」轻量路线（已汇总至 `DEC-002`）。从第5批实测性能看（10k 历史流式 `15.5 µs`、双内核 60 FPS、0.156px 锚点漂移），**当前自研轻量时间线窗口方案性能已大幅超越预期，无需为迎合旧文档强行引入 TanStack Virtual 或重型样式库**，更合理的方向是反向更新架构文档对齐实际优势架构。

---

### 1.4 目标模块职责调整蓝图

```mermaid
flowchart TD
  App["App.vue (纯应用装配 + 节点/关窗生命周期)"] --> Shell["shell/ (五区框架、轨栏复用、全局快捷键、浮层互斥栈)"]
  Shell --> Sidebar["features/sessions/SessionSidebar.vue (侧栏导航独立域)"]
  Shell --> ChatHeader["features/conversation/ChatHeader.vue (主对话顶栏 + 缓存/密度)"]
  Shell --> Timeline["features/timeline/ (拆薄的阅读器 + 独立卡片子组件)"]
  Shell --> Stage["features/stage/ (文件树 / 代码审阅 / 任务面板 / 子代理面板)"]
  Shell -. 异步懒加载 .-> Settings["features/settings/SettingsCenter.vue"]
  Shell -. 异步懒加载 .-> Command["shell/CommandCenter.vue"]
  Sidebar & ChatHeader & Timeline & Stage & Settings --> UI["ui/ (theme.css 原语 + Reka Dialog/Popover/DropdownMenu + 图标)"]
  Sidebar & ChatHeader & Timeline & Stage & Settings --> Actions["actions/ & models/ (清晰的命令动作与状态归属)"]
  Actions --> Backend["backend/api/ (@auriga/contract-client + Tauri Bridge)"]
```

各层职责收敛目标：
- **`App.vue`**：压至 `< 260 行`，仅做根装配、平台检测、多节点目录订阅、关窗守卫与全局横幅；移除内联待机轨栏模板，改复用 `shell/WorkbenchRail.vue`。
- **`shell/`**：仅承载五区框架（`WorkbenchLayout`）、共享左右轨（`WorkbenchRail`）、`SessionWorkspace`（精简为 `< 450 行` 的五区装配与快捷键编排器）、全局浮层互斥控制器（`useOverlayStack.ts`）、`NodeSwitcher` 与懒加载 `CommandCenter`。
- **`ui/`**：除现有 `ModalFrame`、`OptionPopover`、`WorkbenchIcon`、`HarnessIcon` 外，补齐 `PopoverCard.vue` 与 `DropdownMenu.vue`（均基于 `reka-ui`，自带 Portal、边缘避让、键盘循环与 Esc 还焦）。
- **`features/`**：各领域拆清展示与算法，单一 `.vue` 文件以 `<= 450 行` 为软治理红线，非首屏重型视图默认异步加载。
- **`models/` & `actions/`**：维持当前高内聚纯 TS 模型 + 显式 `dispose()` 资源回收优势，逐步收敛无意义的 6 行壳模型文件，明确「Pinia 管跨组件全局偏好/外观，领域 Controller（`actions/`）管带生命周期的会话/连接状态机」。

---

## 第二部分：低风险分批重构计划（交付 7）

> **执行原则**：先整合稳定、再渐进重构（或仅在主干整合后按 OpenSpec 变更分批推进）；每批严格限定单一结构主题、不混合产品行为变更、自带双内核门禁与单提交级回退能力。

| 批次 | 主题与目标 | 核心改动清单 | 前置依赖 | 验收门禁 | 风险与回退方案 |
|---|---|---|---|---|---|
| **RF-0** | 依赖与门禁收口（前置清理） | 1. 按 `DEC-002` 结论移除零引用 `@lucide/vue` 与（若批准）清退零消费 Tailwind 层，更新[前端架构](../../architecture/frontend/overview.md)与[设计系统](../../architecture/frontend/design-system.md)；<br>2. 将 `hoverWithoutMediaQuery` 与 `appearance: auto` 规则固化进 `vue-boundaries.mjs`；<br>3. 按 `DEC-001` / `DEC-003` 对齐协作区最大宽度与主题中文名 | 人工拍板 `DEC-001`~`DEC-003`；建议在前后端整合之后或同步窗口执行 | `check:static`、`test:unit`、`build`、`VPRD-001`、CSS 体积显著下降、全量 E2E 全绿 | 风险低；如移除 Tailwind 触发浏览器默认边距差异，单次 revert 并补充显式 reset 规则 |
| **RF-1** | 拆解 `SessionWorkspace.vue` 与统一导航轨 | 1. 抽离 `shell/WorkbenchRail.vue`，统一 `App.vue` 待机态与正常态左右轨；<br>2. 抽离 `features/sessions/SessionSidebar.vue`（含目录树/状态流/归档与上下文菜单）；<br>3. 抽离 `features/conversation/ChatHeader.vue`（标题、拓扑、`SessionContext`、缓存遥测卡与密度菜单）；<br>4. 抽离 `shell/useWorkbenchShortcuts.ts` | 建议在**前后端正式整合完成后**启动，避免整合期间产生大面积文件冲突 | `SessionWorkspace.vue < 500 行`；`vue-boundaries.test.mjs` 全绿；`vue-sidebar` / `vue-context` / `vue-production` / `vue-settings` 双内核 E2E 与截图零回归 | 风险中（事件冒泡与焦点引用易断）；严格保持全部 `aria-label`、类名与 `returnTo` 焦点引用不变，按子组件 3 次小提交拆分，任一步骤可独立回退 |
| **RF-2** | 拆薄 `features/stage` 与 `features/timeline` 重型 SFC | 1. 从 `SessionStage.vue` 拆出 `TaskProgressPanel.vue`；<br>2. 从 `FileBrowser.vue` 拆出纯算法 `file-tree.ts`（含单测）与 `TurnDiffSnapshots.vue`；<br>3. 从 `MessageRow.vue` 拆出 `ReasoningCard.vue`、`PlanChecklistCard.vue`、`TurnFileChangesCard.vue`、`DelegationCard.vue`；<br>4. 从 `TimelineReader.vue` 拆出 `useTimelineAnchor.ts` 与 `useStepTiming.ts` | `RF-1` 完成（或与 `RF-1` 无文件重叠并行） | 全仓无单文件 `> 600 行`（`contract.ts` 除外）；`bench:timeline` 与 `bench:workbench` 6/6 性能零退化；`vue-timeline` / `vue-cards` / `vue-files` / `vue-agents` 全绿 | 风险低-中（`TimelineReader` 锚点漂移敏感）；必须实跑 `bench:workbench` 校验锚点漂移 `<= 0.5 px`，不达标即回退该子提交 |
| **RF-3** | 首屏按需异步分块与加载优化 | 1. 对 `SettingsCenter`（及 5 个面板）、`CodeReview`（连带 `diff-engine.ts`）、`FolderPicker`、`ExternalBrowser`、`CommandCenter`、`ReviewDialog` 使用 `defineAsyncComponent`；<br>2. 配置可控轻量加载占位避免弹窗首开闪烁；<br>3. 复核 `production-build.test.mjs` 对所有异步分块的反旧框架/反模拟桥全量扫描 | `RF-1` / `RF-2` 完成 | 首屏 `index-*.js < 400 kB`（消除 Vite >500 kB 警告）；`VPRD-001` 全分块校验通过；首次打开设置/代码审阅时焦点陷阱与 Esc 还焦无竞态（全量 E2E + 双内核实测） | 风险低-中（异步加载延迟可能影响立即触发的焦点捕获或测试时序）；通过 E2E 双内核压测确认 `DialogRoot` 自动聚焦时机，有问题可逐个恢复同步导入 |
| **RF-4** | Reka UI 浮层统一与 Shell 浮层栈收敛（闭环 `ISS-010`） | 1. 在 `vue/ui/` 封装 `PopoverCard.vue` 与 `DropdownMenu.vue`（基于 `reka-ui`）；<br>2. 迁移 `NodeSwitcher`、目录/会话菜单、`SessionContext` 与 `chat-density-menu` 消除 5 处自绘绝对定位与全局 `pointerdown`；<br>3. 统一 `shell/useOverlayStack.ts` 管理浮层互斥与 `Esc` 栈；<br>4. 补齐左/右轨键盘 `:focus-visible` Tooltip 提示 | `RF-1` 完成 | 5 类菜单在 `390×600` / `1024×700` 四边边缘自动反转零裁切；键盘方向键与 Esc 还焦完整通过 `vue-sidebar` / `vue-commands` / `vue-context` / `vue-production` | 风险中（Reka Portal 可能改变 DOM 层级影响依赖父子选择器的局部样式）；逐个菜单迁移并做双内核截图比对，单组件独立回退 |
| **RF-5** | 状态层边界清晰化与扩展点预留（远期） | 1. 清理 `models/` 中无状态的空壳封装，明确 Pinia Store 与领域 Controller 分工；<br>2. 按实际需要为协作区右侧标签页、设置中心分组预留声明式注册表接口（服务只读扩展与未来模块，不构建重型第三方插件运行时） | 前后端整合稳定运行且 `RF-1`~`RF-4` 完成 | 全部 507+ 单测、432+ E2E 与 `bench:soak` 浸泡测试通过 | 风险低；严格按需演进，拒绝过度抽象 |

### 推荐执行节奏（与前后端整合协同）

1. **当前至整合完成前**：**暂停一切大结构重构**（仅保留本专项第3/4批已落地的样式、视觉与确定性缺陷修复），避免在 `codex/desktop-workbench-ui-20261214` 制造额外的合并/移植冲突。
2. **前后端整合合入 `main` 后**：按 `RF-0 → RF-1 → RF-2 → RF-3 → RF-4 → RF-5` 顺序，每批作为独立的 OpenSpec 变更在功能分支推进、过 CI 三平台门禁后合入。
