# 设计系统完整性、一致性及可执行性审查报告

> 本文为前端整合准备专项**交付 2**（第1批完成）与**交付 4**（第3批补充治理结果）。所有结论均基于对 `clients/apps/desktop-workbench/vue/` 全部 115 个源码文件（41 个 `.vue`、2 个 `.css`、72 个 `.ts`）及 `dist/web` 构建产物的定量静态审计与权威文档逐条对照。

## 1. 审查总览结论

| 维度 | 现状评级 | 核心结论 |
|---|---|---|
| **三主题语义色阶与 WCAG AA 对比度** | **优秀（通过）** | Daylight / Obsidian / Slate 94 个主题覆写变量完全对称、零悬空引用、零孤儿变量；78 组核心前景/背景对比度实测 **100% ≥ 4.5:1**（无失败项） |
| **安全与静态样式门禁** | **优秀（通过）** | `vue-boundaries.test.mjs` 静态守护全仓零硬编码色值、零硬编码 `z-index`、零 `:deep()`、零 `v-html`/`innerHTML`、零原生 `<select>`、零 `backdrop-filter` |
| **三层 Token 体系完整性** | **薄弱（需治理）** | 仅覆盖颜色、阴影、圆角（不完整）与层级；**完全缺失字号、字重、间距、动效时长与控件高度 Token**，硬编码魔法值极度碎片化 |
| **基础组件与样式复用度** | **薄弱（需治理）** | 全仓手写 **11,201 行 CSS（216 KB 源码 / 207 KB 构建产物）**；卡片、告警条、状态条、输入框、弹窗底栏在 6~13 个业务组件内反复复制粘贴 |
| **五道跨桌面 WebView 样式防线** | **部分破损（需修复）** | 防线 1 被 3 处 `appearance: auto` 复选/单选框击穿；防线 2 的 `@media (hover: hover) and (pointer: fine)` 在 25 个文件缺失；防线 4 有 7 处滚动子容器缺 `min-height: 0` |
| **文档与实际实现可执行性** | **存在明显断层（待决策）** | 文档宣称 `Tailwind + shadcn-vue + CVA + tailwind-merge + Lucide Vue`，实际 41 个组件中 **0 处真正消费 Tailwind 工具类**，98% 为手写 scoped CSS，图标呈三轨分裂 |

---

## 2. 三层 Token 体系与视觉尺度审计

### 2.1 色彩与三主题对比度审计（78 组全通过）

- `vue/ui/theme.css` 共定义 **134 个 CSS 变量**：40 个跨主题共享变量（字体族、阅读列宽、圆角、安全区、10 档 `--level-*` 层级、色卡预览等）+ **94 个三主题对称覆写变量**。
- 自动化校验结果：
  - 未定义但被消费的悬空变量：**0 个**（不含 Reka UI 运行时注入的 `--reka-*`）；
  - 定义但从未使用的孤儿变量：**0 个**；
  - 三主题键集合差异（Obsidian / Slate 相对 Daylight 漏定义或冗余）：**0 个**。
- WCAG 2.1 AA 对比度计算（覆盖正文/次要/弱文本、强调色按钮与柔底文本、成功/警告/危险状态色、Diff 增删色阶、5 类语法高亮、上下文占用警示色，共 26 组 × 3 主题 = 78 组）：**78/78 全部 ≥ 4.5:1**。
- **架构不足**：颜色直接以原始 `#hex` / `rgba(...)` 写入各主题语义变量，未区分 Primitive 色板层与 Semantic 语义层（短期可接受且维护清晰，但需如实同步设计系统文档）。

### 2.2 排版、圆角、字重与动效碎片化定量实测（入账 `ISS-005`）

| 视觉维度 | 设计系统基准 | 源码实测离散值数量 | 高频碎片分布（前 8 项） | 影响 |
|---|---|---:|---|---|
| **字号 (`font-size`)** | 辅助 11–12px、控件 13px、正文 14px、局部标题 15px | **12 种 px 值** | `12px`(110)、`11.5px`(84)、`11px`(66)、`12.5px`(64)、`13px`(24)、`14px`(10)、`15px`(8)、`10.5px`(5)、`13.5px`(4) | 半像素（10.5/11.5/12.5/13.5/14.5px）在非 HiDPI 100% 缩放 Windows 屏下易发虚且同类控件字号参差 |
| **字重 (`font-weight`)** | 常规 400 / 中等 500 / 半粗 600 / 粗体 700 | **10 种值** | `600`(72)、`550`(56)、`500`(36)、`650`(23)、`400`(9)、`700`(6)、`450`(5)、`620`(4)、`560`(2)、`530`(2) | `450/530/550/560/620/650` 在 Windows `Microsoft YaHei` 等非可变中文字体上会退化到 400 或 700，导致三平台粗细不一致 |
| **圆角 (`border-radius`)** | `xs(5) / sm(8) / md(10) / lg(14) / xl(16) / pill` | **200+ 处硬编码** | `6px`(64)、`var(--radius-sm)`(41)、`7px`(31)、`5px`(24)、`var(--radius-md)`(17)、`8px`(17)、`10px`(16)、`4px`(12)、`9px`(7)、`999px/9999px`(9) | 缺失 `--radius-xs`（4–6px）导致小按钮/徽章/菜单项全部硬编码 |
| **动效时长 (`transition`)** | 参考原型 130–140ms，统一变量 | **11 种毫秒值** | `120ms`(98)、`110ms`(60)、`140ms`(15)、`100ms`(13)、`130ms`(5)、`180ms`(4)、`150ms`(2)、`115ms`(2) | 无 `--duration-fast` / `--duration-normal` 统一令牌 |

---

## 3. 五道跨桌面 WebView 样式一致性防线逐项审查

| 防线 | 权威要求 | 实测合规状态 | 具体缺口与对应问题编号 |
|---|---|---|---|
| **防线 1：基础控件接管与去网页违和感** | 全局 `appearance: none`；**禁止原生 `<select>`、原生复选框/单选框**；细滚动条；`overscroll-behavior: none`；默认 `user-select: none` 仅正文/代码/输入可选 | **部分破损** | ① 原生 `<select>` 为 0（通过）；② **`SessionEditor.vue:302`、`DriversPanel.vue:281`、`GatewayPanel.vue:304` 显式写回 `appearance: auto` 渲染原生 checkbox/radio**，击穿防线 1（`ISS-003`）；③ 滚动条、`overscroll-behavior`、19 处正文/代码区 `user-select: text` 合规 |
| **防线 2：三层语义 Token 与指针交互** | 严禁业务组件硬编码色值；默认紧凑高密度；保留 `pointer: coarse` 触控热区；**悬停高亮包裹在 `@media (hover: hover) and (pointer: fine)`** | **部分破损** | ① 硬编码色值为 0（由 `vue-boundaries.mjs` 拦截）；② **25 个文件（含 `theme.css`、`SessionWorkspace.vue` 27 处等）的 `:hover` 未包裹媒体查询**（`ISS-004`）；③ 缺少 `--control-height` 等控件高度与触控热区变量（`@media (pointer: coarse)` 仅覆盖 `.icon-btn`） |
| **防线 3：三桌面平台安全区属性契约** | `data-platform="tauri-windows\|macos\|linux"` 消费 `--safe-*` 避让 Windows 三键与 macOS 红绿灯；全屏 `100dvh` | **基本通过（待第2批实图核验）** | `App.vue` + `workbench.css` + `WindowControls.vue` 已实现三平台属性、`100dvh` 与 Windows 顶栏 `--chat-header-height` 联动；待第2批在 Chromium/WebKit 实图检查待机页、无侧栏态与窄屏衔接 |
| **防线 4：实色语义分层与 WebKit 溢出防御** | 零大面积 `backdrop-filter: blur()`；Flex/Grid 滚动子容器显式 `min-width: 0; min-height: 0`；`-webkit-font-smoothing: antialiased`；数字 `tabular-nums` | **基本通过，存在局部隐患** | ① 全仓零 `backdrop-filter`（通过）；② **7 处滚动容器缺显式 `min-height: 0`**（`ExternalBrowser .history`、`FolderPicker .ns-db-crumbs`、`SettingsCenter .st-nav`、`CodeReview .code`、`FileBrowser .files.compact`、`CodeFence pre`、`MarkdownText .table-wrap`，入账 `ISS-009`）；③ 7 个核心文件已应用 `tabular-nums` |
| **防线 5：Blink + WebKit 双内核门禁** | Playwright 同时跑 `chromium` 与 `webkit` | **机制完备，基线存在 14 项超时失败** | 428 项双内核 E2E 完整配置，但因 `ISS-002`（`NodeSwitcher.vue` `.node-cfg` `pointer-events: none`）当前有 14 项失败，须在第3/4批修复恢复 100% 绿灯 |

---

## 4. 公共组件复用、图标体系与浮层原语审查

### 4.1 高重复基础样式簇（入账 `ISS-006`）

在 41 个组件中，以下 5 类通用基础界面模式被反复复制粘贴（造成 11,201 行手写 CSS 与各页面视觉微差）：

1. **设置/信息分组卡片（6 处重复）**：`.st-card`（`SettingsCenter`）、`.drv-card`（`DriversPanel`）、`.gw-card`（`GatewayPanel`）、`.nd-card`（`NodesPanel`）、`.wb-card`（`WorkbenchPanel`）、`.app-card`（`AppearancePanel`）——完全相同的 `border-radius: var(--radius-md); background: var(--bg-surface-subtle); border: 1px solid var(--border-default);` 及头部栏。
2. **告警与状态轻条（13 处重复）**：`.st-alert/.drv-alert/.gw-alert/.nd-alert/.ed-alert/.ext-alert/.rev-alert/.app-alert/.side-alert/.stage-alert/.list-alert/.agent-alert/.cmd-alert` 以及对应的 `*-status` 条，各自写了一遍 `padding`、`border-radius`、`amber-text/soft/border`，且圆角在 `6px / 7px / var(--radius-sm)`、内边距在 `6px 8px / 8px 10px / 9px 12px` 间轻微漂移。
3. **文本输入框与文本域（9 处重复）**：`.st-input`、`.nd-input`、`.gw-input`、`.field-input`（重复定义于 `DriversPanel`/`SessionEditor`/`ReviewDialog`）、`.edit-textarea`、`.ns-db-create-input` 等，高度在 `32px / 34px / auto`、聚焦光圈在 `box-shadow: 0 0 0 2px var(--accent-soft)` 与仅变边框间不统一。
4. **弹窗确认底栏（6 处重复）**：`.guard-foot`（`App`）、`.confirm-foot`（`SettingsCenter`）、`.modal-foot`（`DriversPanel`/`NodesPanel`/`ExternalBrowser`）、`footer`（`SessionEditor`/`ReviewDialog`），间距和顶部分割线是否出现各不相同。
5. **可切换胶囊/芯片按钮**：`.drv-pill`、`.driver-pill`、`.target-btn`、`.effort-pill` 等在各表单中各自实现，边框与激活字重不完全统一。

### 4.2 图标体系三轨分裂（入账 `ISS-007`）

- 主干：`vue/ui/WorkbenchIcon.vue`（60 多个手写单色 SVG，统一 `stroke-width="1.85"`、`aria-hidden="true"`）与 `vue/ui/HarnessIcon.vue`（品牌 + 驱动图标）。
- 分裂点 1：`SettingsCenter.vue`（`X`）、`WorkbenchPanel.vue`（`Copy`）、`CommandCenter.vue`（`Search`）3 处绕开 `WorkbenchIcon` 直接导入 `@lucide/vue`，而 `WorkbenchIcon.vue` 已内置同名 `x`、`copy`、`search` 图标（描边粗细 `2` vs `1.85` 不一致，且仅 3 个图标引入整套 `@lucide/vue` 依赖）。
- 分裂点 2：`WindowControls.vue` 直接在模板内联手写 3 个 `<svg>`。

### 4.3 浮层与菜单原语分散（入账 `ISS-010`）

- 仅 2 个组件封装了 Reka UI：`ModalFrame.vue`（`Dialog`）与 `OptionPopover.vue`（`Popover`，仅 `ComposerSelect.vue` 消费）。
- 以下 5 类弹出交互未复用统一浮层原语，各自手写全局 `pointerdown`/`keydown` 监听与绝对定位：
  - `NodeSwitcher.vue`（节点下拉浮层）
  - `SessionContext.vue`（顶栏工作区详情弹层）
  - `SessionWorkspace.vue`（目录更多菜单 `.dir-popover`、会话快捷菜单 `.session-popover`、过程密度菜单 `.chat-density-menu`）
  - `ComposerDock.vue`（`@` 文件引用候选列表 `.choices`、上下文占用悬浮提示）
- **风险**：缺乏统一碰撞翻转与焦点陷阱/还焦机制（第2批将重点在窄屏与边界位置实测是否被裁切或遮挡）。

### 4.4 无障碍焦点与键盘表现风险点（入账 `ISS-008`）

- 全仓发现 **26 处 `outline: none`**；其中多处模态容器/区域容器（`.modal`、`.panel`、`.reader`、`section.chat-pane`、`.browser`）用于编程聚焦（`tabindex="-1"`）本身合理，但多处真实输入控件（`CommandCenter input`、`.search-wrap input`、`.filter-input`、`.ns-db-filter`、`.composer-input:focus`）消除了浏览器原生焦点轮廓，依赖外框 `border-color` 或父容器 `:focus-within` 呈现焦点，需在第2批纯键盘 Tab 巡检中逐一验证是否清晰可辨。

---

## 5. 文档与实现不一致项汇总（移交待决策与同步维护）

1. **样式技术栈断层（[DEC-002](decisions-needed.md)）**：`docs/architecture/frontend/overview.md` 与 `design-system.md` 声称使用 Tailwind CSS + shadcn-vue + CVA + tailwind-merge + clsx + TanStack Virtual，实际生产代码 0 处使用 Tailwind 工具类，却因 `theme.css` 第 1 行 `@import "tailwindcss"` 将 Tailwind 层编入产物导致 CSS 达 207 KB。
2. **三套主题中文名分裂（[DEC-003](decisions-needed.md)）**：`App.vue` / `SessionWorkspace.vue` 用「明亮白昼 / 深空黑 / 深海蓝灰」，`AppearancePanel.vue` / `CommandCenter.vue` 用「日光 / 黑曜石 / 岩灰」。
3. **协作区最大宽度规格偏差（[DEC-001](decisions-needed.md)）**：规格限 `260~640px`，代码实现 `260~700px`（代码审阅默认 `660px`）。
4. **可执行性建议**：在未获决策变更技术栈前，第3批治理坚持在现有「`theme.css` 语义变量 + 轻量公共原语类/基础样式 + 统一 `WorkbenchIcon`」轨道上稳妥演进，不引入任何未经批准的新依赖，也不擅自删除 `tailwindcss` 依赖（仅清理重复样式与补全尺度令牌）。

---

## 6. 第3批公共组件与样式治理结果（待第3批完成后回填）

## 6. 公共组件与样式治理结果（第3批交付 4）

### 6.1 治理范围与实施清单

第3批严格围绕共性根因推进，不堆叠单页样式补丁，共治理 23 个前端核心文件：

1. **设计令牌补全与零孤儿收口**（[theme.css](../../../clients/apps/desktop-workbench/vue/ui/theme.css)、[ModalFrame.vue](../../../clients/apps/desktop-workbench/vue/ui/ModalFrame.vue)、[MarkdownText.vue](../../../clients/apps/desktop-workbench/vue/ui/MarkdownText.vue)）：
   - 增补尺度、字号、动效与安全区语义令牌：`--radius-xs`（`5px`）、`--radius-control`（`6px`）、`--control-height`（`34px`）、`--control-height-sm`（`30px`）、`--font-size-xs/sm/base/body/title/modal`、`--duration-fast`（`120ms`）、`--duration-normal`（`140ms`）、`--modal-safe-top`（`0px`，Windows 覆写 `40px`）与 `--level-modal-shade`（`55`）。
   - 全仓所有新增令牌均已被组件实际消费（`unusedThemeVars = 0`、`undefinedUsed = 0`）。
2. **基础表单防线 1 全面闭环（`ISS-003`）**：
   - 在 [theme.css](../../../clients/apps/desktop-workbench/vue/ui/theme.css) 建立纯 CSS 语义自绘 `input[type="checkbox"]` / `input[type="radio"]`，保留原生角色、键盘 Space/Tab 语义与跨内核一致性；
   - 彻底清除 [SessionEditor.vue](../../../clients/apps/desktop-workbench/vue/features/sessions/SessionEditor.vue)、[DriversPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/DriversPanel.vue) 与 [GatewayPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/GatewayPanel.vue) 中全部 3 处 `appearance: auto` 覆写。
3. **弹窗层级遮罩与 Windows 安全区根治（`ISS-011`、`ISS-012`）**：
   - [ModalFrame.vue](../../../clients/apps/desktop-workbench/vue/ui/ModalFrame.vue) 一级遮罩 `.backdrop` 升级至 `--level-modal-shade`（`55`，高于左轨 `--level-rail: 45`），彻底杜绝左侧导航轨穿透弹窗遮罩；
   - `.modal` 纵向居中与最大高度接入 `--modal-safe-top`（`top: calc(50% + var(--modal-safe-top) / 2)`、`max-height: calc(100dvh - var(--modal-safe-top) - 24px)`），同步更新 [SettingsCenter.vue](../../../clients/apps/desktop-workbench/vue/features/settings/SettingsCenter.vue) 与 [FolderPicker.vue](../../../clients/apps/desktop-workbench/vue/features/sessions/FolderPicker.vue) 弹窗高度约束。
4. **公共表面/反馈/表单/弹窗底栏原语收敛（`ISS-006`）**：
   - 在 [theme.css](../../../clients/apps/desktop-workbench/vue/ui/theme.css) 沉淀 `.ui-card`、`.ui-card-head`、`.ui-alert`、`.ui-status`、`.ui-danger`、`.ui-input`、`.ui-textarea`、`.ui-modal-foot`；
   - 完成 [SettingsCenter.vue](../../../clients/apps/desktop-workbench/vue/features/settings/SettingsCenter.vue)、[DriversPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/DriversPanel.vue)、[GatewayPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/GatewayPanel.vue)、[NodesPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/NodesPanel.vue)、[WorkbenchPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/WorkbenchPanel.vue)、[AppearancePanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/AppearancePanel.vue)、[SessionEditor.vue](../../../clients/apps/desktop-workbench/vue/features/sessions/SessionEditor.vue) 与 [ReviewDialog.vue](../../../clients/apps/desktop-workbench/vue/features/conversation/ReviewDialog.vue) 的样式收敛与去重。
5. **图标体系收口（`ISS-007`）**：
   - 清除 [CommandCenter.vue](../../../clients/apps/desktop-workbench/vue/shell/CommandCenter.vue)、[WorkbenchPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/WorkbenchPanel.vue) 与 [SettingsCenter.vue](../../../clients/apps/desktop-workbench/vue/features/settings/SettingsCenter.vue) 全部 3 处 `@lucide/vue` 直引，统一收口至 `WorkbenchIcon`。
6. **悬停与触控防线 2 全面闭环（`ISS-004`）**：
   - 将全仓全部 25 个样式/组件文件的 `:hover` 规则收口至 `@media (hover: hover) and (pointer: fine)`；扩展 [theme.css](../../../clients/apps/desktop-workbench/vue/ui/theme.css) 的 `@media (pointer: coarse)` 触控热区，并为 [SessionWorkspace.vue](../../../clients/apps/desktop-workbench/vue/shell/SessionWorkspace.vue) 的 `@media (hover: none)` 补全 `.node-plus-btn` / `.row-more-btn` 显式可见。
7. **滚动容器防线 4 加固（`ISS-009`）与节点设置按钮修复（`ISS-002`）**：
   - 为全仓 7 处滚动容器补全 `min-width: 0; min-height: 0;`（含 `ExternalBrowser .history`、`FolderPicker .ns-db-crumbs`、`SettingsCenter .st-nav`、`CodeReview .code`、`FileBrowser .files.compact`、`CodeFence pre`、`MarkdownText .table-wrap`）；
   - 修复 [NodeSwitcher.vue](../../../clients/apps/desktop-workbench/vue/shell/NodeSwitcher.vue) `.node-cfg` 默认 `opacity: 0; pointer-events: none;` 导致的节点行设置入口不可直接点击与 14 项 E2E 超时故障；
   - 顺带收敛 [DriversPanel.vue](../../../clients/apps/desktop-workbench/vue/features/settings/DriversPanel.vue) 高危权限单选分层排版、[CommandCenter.vue](../../../clients/apps/desktop-workbench/vue/shell/CommandCenter.vue) 超长条目单行省略与 [QuestionForm.vue](../../../clients/apps/desktop-workbench/vue/features/timeline/QuestionForm.vue) 补充框 `resize: none`（部分提前闭环 `ISS-016` / `ISS-017`）。

### 6.2 治理前后量化对照

| 指标 | 第1批基线 | 第3批治理后 | 变化 |
|---|---:|---:|---|
| 样式总行数（41 `.vue` + 2 `.css`） | 11,201 行 | 11,164 行 | 净减 37 行（新增自绘表单 + 8 公共原语 + 媒体查询包裹的同时净裁去 260+ 行重复面板样式） |
| 生产构建 JS 主包体积（`dist/web/assets/index-*.js`） | 596.74 kB（gzip 198.48 kB） | 592.12 kB（gzip 197.11 kB） | **-4.62 kB**（移除 3 处 `@lucide/vue` 散引与重复节点） |
| 生产构建 CSS 体积（`dist/web/assets/index-*.css`） | 207.05 kB（gzip 31.99 kB） | 207.92 kB（gzip 32.57 kB） | +0.87 kB（主要来自新增 `@media` 封装与全站自绘复选/单选） |
| 语义令牌总数（Daylight / Obsidian / Slate） | 133 / 94 / 94 | 148 / 94 / 94 | +15 个尺度/动效/安全区/层级令牌，0 悬空、0 孤儿 |
| 绕开 `WorkbenchIcon` 直引 `@lucide/vue` 文件数 | 3 | **0** | 100% 收口 |
| 裸 `appearance: auto` 复选/单选覆写数 | 3 | **0** | 100% 清除 |
| 未包裹 `@media (hover: hover)` 的裸 `:hover` 文件数 | 25 | **0** | 100% 收口 |
| 重复面板卡片模式（`.st-card` / `.drv-card` / `.gw-card` / `.nd-card` / `.wb-card`） | 6 | **1**（仅保留带独立 `<fieldset>` 的 `.app-card`） | 5 组完全收敛至 `.ui-card` |
| 重复文本输入模式（`.st-input` / `.gw-input` / `.nd-input` / `.field-input` 等） | 9 | **3**（仅保留 `.dock` / 30px 紧凑创建框 / `.edit-textarea`） | 6 组完全收敛至 `.ui-input` / `.ui-textarea` |
| 三主题 WCAG AA 对比度失败项 | 0 / 78 | **0 / 78** | 保持 100% ≥ 4.5:1 |

### 6.3 第3批验证结论

- `npm --prefix clients run check:static`：**通过**（`tsc`、`eslint`、17/17 边界与安全门禁、`vue-tsc` 全绿）。
- `npm --prefix clients run test:unit`：**通过**（37 文件 / 507 用例全绿）。
- `npm --prefix clients run build` & `production-build.test.mjs`：**通过**（`VPRD-001` 2/2 全绿）。
- 定向双内核 Playwright E2E（`vue-settings` / `vue-drivers` / `vue-gateway` / `vue-preferences` / `vue-nodes` / `vue-production` / `vue-commands`）：**84 passed / 0 failed**（基线 14 项超时失败全部转绿）。
- 视觉多模态前后复核（`round2` 截图）：统一在第4批页面级修复完成后随全量 428+ 项双内核 E2E 一并执行。
