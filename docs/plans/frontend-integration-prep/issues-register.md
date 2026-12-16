# 视觉、样式与交互问题统一台账

> 本文为前端整合准备专项**交付 3**，按统一编号持续维护全部已证实问题。同一根因引起的多个页面表现合并为单条主记录并列明全部受影响页面。无客观证据的推测不入账。

## 状态统计

- **总计登记**：17 项（P0: 0 / P1: 10 / P2: 7）—— *截至第4批结束（公共样式治理 + 页面级修复 + 全量 432 项双内核 E2E 与 `round2` 视觉复审完成）*
- **当前打开**：0 项 | **已关闭（回归通过）**：16 项 | **留待架构重构规划**：1 项（`ISS-010` 局部无溢出/裁切缺陷，完整浮层栈与 Reka UI 统一纳入第6批分批重构规划；另有 3 项架构/命名取舍登记在 [decisions-needed.md](decisions-needed.md)）

---

## 问题明细

### ISS-001：长期规格新增场景缺少验收用例映射，导致 `npm run check:spec` 门禁失败

- **所属页面或模块**：`openspec/specs/desktop-workbench/spec.md` / `testing/suites/desktop-workbench/tests.md`（关联 `AttachmentPreview.vue`、`ComposerDock.vue`）
- **问题类别**：规范与测试资产一致性
- **严重程度**：P1（阻断仓库级 `npm run check:spec` 与 `npm run check`）
- **实际表现**：运行 `npm run check:spec` 报错退出（exit 1）：`testing/suites/desktop-workbench/tests.md: 长期规格场景缺少验收用例映射 -> openspec/specs/desktop-workbench/spec.md / Vue 普通会话输入、共享队列和停止 / 预览普通会话的草稿附件和引用`。
- **设计或行为依据**：[openspec/config.yaml](../../../openspec/config.yaml) 要求长期规格与 `testing/suites/` 100% 映射，`npm run check:spec` 为仓级强制门禁。
- **复现步骤**：在仓库根目录执行 `npm run check:spec`。
- **截图或其他证据**：基线命令实测输出（2026-12-15，HEAD `e6dd9b72`）：`openspec validate` 13 项规格与 133 项归档变更均通过，`verify-suite.mjs` 精确报缺失上述单条映射。
- **根因**：提交 `fa4286bf` 在长期规格中新增「预览普通会话的草稿附件和引用」场景并在 `vue-prompts.spec.ts` / `AttachmentPreview.vue` 实现了功能，但遗漏了同步更新 `testing/suites/desktop-workbench/tests.md` 中的需求关联映射与对应 `VPRM-*` 用例说明。
- **影响范围**：全仓 `npm run check:spec` 及 PR 合并前 `npm run check` 门禁。
- **修复建议**：核对 `clients/tests/e2e/vue-prompts.spec.ts` 与 `clients/tests/unit/vue-prompts.test.ts` 中草稿附件预览的实际用例覆盖，在 `testing/suites/desktop-workbench/tests.md` 补齐需求关联表映射与用例说明，重跑 `npm run check:spec` 验证全绿。
- **当前状态**：已关闭（第4批在 [testing/suites/desktop-workbench/tests.md](../../../testing/suites/desktop-workbench/tests.md) 需求关联表补齐 `预览普通会话的草稿附件和引用` → `VPRM-006` 映射，对应 `vue-prompts.spec.ts` 双内核 L6 附件预览测试）
- **回归验证结果**：`npm run check:spec` **通过**（13 规格 / 133 归档变更 / 13 长期套件 / 579 用例 / **415/415 场景全映射**）
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-002：节点切换浮层行内「设置」按钮在鼠键环境被隐藏并阻断指针事件，导致交互不可直达且 14 项双内核 E2E 超时

- **所属页面或模块**：`clients/apps/desktop-workbench/vue/shell/NodeSwitcher.vue`（受影响页面：常规工作台侧栏左上角节点切换浮层、待机态侧栏节点切换浮层、以及通过节点切换进入设置中心的全部路径）
- **问题类别**：交互阻断 / 样式防线与状态稳定性缺陷
- **严重程度**：P1（导致现有 14 项双内核 E2E 用例批量超时失败，并造成可发现性缺失与悬停布局跳动）
- **实际表现**：
  1. 在 `@media (hover: hover) and (pointer: fine)` 条件下，打开「切换节点」浮层时，每行右侧的设置按钮 `.node-cfg` 默认应用 `opacity: 0; pointer-events: none;`，且 `.node-pick` 的 `padding-right` 在非悬停时缩为 `9px`、悬停时突变为 `32px`。
  2. 直接点击设置按钮时（含 Playwright 自动化点击或未先悬停整行的指针操作），事件被 `pointer-events: none` 吞掉，导致 `vue-preferences.spec.ts`（`VPREF-001`）与 `vue-settings.spec.ts`（`VSET-001`、`VSET-003`）在 Chromium 与 WebKit 共 14 项全部 30 秒超时失败。
  3. 鼠标移入节点行时，右侧会话数量/状态文本因 `padding-right` 变化产生明显左移抖动。
- **设计或行为依据**：
  - [设计系统](../../architecture/frontend/design-system.md#组件与交互)：「默认、悬停与按下：保持尺寸稳定。」
  - [工作台长期规格](../../../openspec/specs/desktop-workbench/spec.md#L954) 及既有双内核用例 `VPREF-001`、`VSET-001`、`VSET-003`：节点切换浮层内的节点设置入口须直接可见、可点击。
- **复现步骤**：
  1. 启动工作台并点击侧栏顶部的「切换节点」按钮打开 `.node-popover`；
  2. 观察各节点行右侧默认不显示设置齿轮图标；将鼠标移入某节点行，观察右侧状态文字向左跳动；
  3. 运行 `npm --prefix clients run test:e2e -- vue-preferences vue-settings` 复现 14 项 30s 超时。
- **截图或其他证据**：基线全量 E2E 运行日志（414 passed / 14 failed）及 `clients/test-results/vue-preferences-.../error-context.md`（快照中 `button "设置"` 缺失 `[cursor=pointer]` 与可点击状态）；源码定位 [NodeSwitcher.vue](../../../clients/apps/desktop-workbench/vue/shell/NodeSwitcher.vue#L265-L274)。
- **根因**：`NodeSwitcher.vue` 第 269-273 行使用 `opacity: 0; pointer-events: none;` 彻底禁用了非悬停态 `.node-cfg` 的指针命中，并动态切换 `.node-pick` 右内边距。
- **影响范围**：所有包含「切换节点 → 节点设置」的交互场景及双内核 E2E 门禁（14 项）。
- **修复建议**：取消对 `.node-cfg` 的 `pointer-events: none` 封锁并固定 `.node-pick` 右内边距（`padding-right: 32px`）保持尺寸稳定；默认可保持较低对比度（如 `opacity: 0.65`）并在行悬停/聚焦时提亮至 `1`，既保持视觉克制又确保始终可发现、可直接点击且零布局抖动。
- **当前状态**：已关闭（第3批修复 [NodeSwitcher.vue](../../../clients/apps/desktop-workbench/vue/shell/NodeSwitcher.vue)，移除 `.node-cfg` 的 `opacity: 0; pointer-events: none;` 并固定 `.node-pick` `padding-right: 32px`，默认柔灰常驻、悬停/聚焦提亮）
- **回归验证结果**：原基线 14 项超时 E2E（`vue-preferences`、`vue-settings`）及全量 432 项双内核 E2E **100% 通过**；`round2/chromium-V02-node-switcher-popover.png` 实图复核通过
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-003：三处业务弹窗绕过防线 1 强制恢复原生 `appearance: auto` 复选框/单选框

- **所属页面或模块**：`vue/features/sessions/SessionEditor.vue`、`vue/features/settings/DriversPanel.vue`、`vue/features/settings/GatewayPanel.vue`（影响新建/归档/删除弹窗的工作树复选框、驱动编辑弹窗的启用/默认权限单选、2A 配对审批弹窗的角色单选）
- **问题类别**：设计系统合规 / 跨平台样式一致性
- **严重程度**：P1（直接违反五道跨桌面 WebView 样式防线第 1 条）
- **实际表现**：3 处业务组件在 scoped CSS 中显式写入 `appearance: auto; -webkit-appearance: auto;`，将全局 `theme.css` 的 `appearance: none` 重置推翻，在 Windows / macOS / Linux 三平台及三套主题下呈现外观分裂的系统原生复选框与单选框。
- **设计或行为依据**：[设计系统防线 1](../../architecture/frontend/design-system.md#防线-1基础控件接管与去网页违和感锁定) 明确禁止使用跨平台外观分裂的原生复选框/单选框。
- **复现步骤**：打开「新建会话」弹窗查看「使用独立工作树」、打开「设置 → 智能体驱动 → 编辑」查看「启用驱动」与「默认权限」、打开「设置 → 网关服务 → 审批 2A 请求」查看角色单选，对比 Chromium 与 WebKit 及三套主题外观。
- **截图或其他证据**：静态扫描定位 `SessionEditor.vue:302-304`、`DriversPanel.vue:281-284`、`GatewayPanel.vue:304-306`（第2批补充双内核实图）。
- **根因**：`theme.css` 未提供统一的自定义语义复选框/单选框公共样式原语，各组件开发者为让控件可见临时用 `appearance: auto` 兜底。
- **影响范围**：所有包含复选框/单选框的会话管理与设置中心嵌套弹窗（3 个组件、5 组控件）。
- **修复建议**：在 `theme.css` 提供保留完整原生 `<input type="checkbox">` / `<input type="radio">` 键盘与无障碍语义（确保 `getByRole('checkbox'/'radio')` 零破坏）的纯语义变量自绘原语样式（`appearance: none` + 语义边框/选中态/对勾与圆点 + 可见焦点环），移除 3 处 `appearance: auto`。
- **当前状态**：已关闭（第3批在 [theme.css](../../../clients/apps/desktop-workbench/vue/ui/theme.css) 建立纯 CSS 语义自绘 `checkbox`/`radio` 原语，移除 `SessionEditor`/`DriversPanel`/`GatewayPanel` 全部 3 处 `appearance: auto`）
- **回归验证结果**：`round2` 全部 164 次采集 `nativeInputs = 0`；新增双内核回归断言（`vue-production.spec.ts`）校验 `appearance === "none"` 通过；`round2/chromium-V12-driver-edit-obsidian.png`、`webkit-V12-driver-edit-daylight.png`、`webkit-V13-gateway-2a-approve-obsidian.png` 实图跨内核像素一致
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-004：悬停高亮未按防线 2 包裹 `@media (hover: hover) and (pointer: fine)` 且触控热区变量覆盖不完整

- **所属页面或模块**：`vue/ui/theme.css` 及 24 个 `.vue` 组件（重点：`SessionWorkspace.vue` 27 处、`FileBrowser.vue` 9 处、`ComposerDock.vue` 7 处、`GateCard.vue` 7 处、`TimelineReader.vue` 6 处等）
- **问题类别**：设计系统防线合规 / 交互状态一致性
- **严重程度**：P1（全仓范围违背防线 2）
- **实际表现**：25 个样式文件中的 `:hover` 规则直接写在顶层媒体作用域，未包裹在 `@media (hover: hover) and (pointer: fine)` 内（在触控屏 Windows 笔记本上点击后会残留悬停态黏滞）；同时 `@media (pointer: coarse)` 仅调整了 `.icon-btn`，未为常规紧凑按钮提供触控自适应热区。
- **设计或行为依据**：[设计系统防线 2](../../architecture/frontend/design-system.md#防线-2三层语义-token-与指针交互规范)。
- **复现步骤**：审阅 `audit-design.mjs` 输出及 `theme.css:547-633`、`SessionWorkspace.vue` 样式块。
- **截图或其他证据**：`audit-design.mjs` 扫描结果清单（见 [design-system-audit.md](design-system-audit.md#3-五道跨桌面-webview-样式一致性防线逐项审查)）。
- **根因**：迁移期间各模块独立补充样式时未建立统一规范与检查约束。
- **影响范围**：全工作台 25 个组件/样式文件的按钮、列表项与卡片交互。
- **修复建议**：第3批先统一修复 `theme.css` 公共原语（`.btn-*`、`.icon-btn`、`.st-seg-btn`）与高频核心壳层/面板组件的 `@media (hover: hover) and (pointer: fine)` 包裹及 `--control-height` / `@media (pointer: coarse)` 热区变量，其余非核心组件同步收敛。
- **当前状态**：已关闭（第3批将全仓 25 个样式/组件文件全部 `:hover` 收口至 `@media (hover: hover) and (pointer: fine)`，扩展 `theme.css` `@media (pointer: coarse)` 触控热区并补齐 `SessionWorkspace.vue` `@media (hover: none)` 按钮可见性）
- **回归验证结果**：`audit-design.mjs` 复扫 `hoverWithoutMediaQuery = 0`；`check:static`、`test:unit` 与全量 432 项双内核 E2E 全部通过
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-005：设计系统缺失尺度 Token（字号/字重/圆角/动效/控件高度），导致样式魔法值高度碎片化

- **所属页面或模块**：`vue/ui/theme.css` 及全部 41 个 `.vue` 组件
- **问题类别**：设计变量体系完整性
- **严重程度**：P1（导致跨组件视觉节奏不一致、半像素发虚与非可变中文字体字重退化）
- **实际表现**：全仓硬编码 12 种字号（含 `10.5/11.5/12.5/13.5/14.5px` 半像素）、10 种字重（含 `450/530/550/560/620/650` 非标准字重）、200+ 处硬编码圆角（缺 `--radius-xs`，混用 `4/5/5.5/6/7/8/9/10px`）与 11 种过渡毫秒值（`80~220ms`）。
- **设计或行为依据**：[设计系统排版、间距和图标](../../architecture/frontend/design-system.md#排版间距和图标) 与 [防线 2](../../architecture/frontend/design-system.md#防线-2三层语义-token-与指针交互规范)。
- **复现步骤**：运行设计系统变量扫描脚本统计 `font-size`、`font-weight`、`border-radius` 与 `transition` 分布。
- **截图或其他证据**：定量审计数据已完整记录于 [design-system-audit.md](design-system-audit.md#22-排版圆角字重与动效碎片化定量实测入账-iss-005)。
- **根因**：`theme.css` 仅沉淀了颜色与层级变量，未建立圆角 `--radius-xs`、字号/字重/动效/控件高度语义变量供业务组件消费。
- **影响范围**：全工作台 41 个组件。
- **修复建议**：第3批在 `theme.css` 补齐 `--radius-xs`（`5px`）、`--radius-control`（`6px`）、`--control-height`、`--duration-fast`（`120ms`）、`--duration-normal`（`140ms`）及标准字号/字重语义 Token，优先收口公共原语与设置中心/弹窗类组件的非标准值。
- **当前状态**：已关闭（第3批在 `theme.css` 补齐 `--radius-xs`、`--radius-control`、`--control-height`、`--control-height-sm`、`--font-size-xs/sm/base/body/title/modal`、`--duration-fast`、`--duration-normal`、`--modal-safe-top`、`--level-modal-shade` 共 15 项语义令牌并在公共原语与治理组件中落地消费）
- **回归验证结果**：`audit-design.mjs` 复扫 `unusedThemeVars = 0`、`undefinedUsed = 0`，三主题 78 组 WCAG AA 对比度 100% ≥ 4.5:1；`check:static` 与全量 E2E 通过（历史业务组件剩余微字号魔法值随第6批重构持续渐进替换）
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-006：卡片、告警条、状态条、输入框与弹窗底栏在多个业务组件中重复编写，导致样式膨胀与细部漂移

- **所属页面或模块**：`SettingsCenter.vue`、`DriversPanel.vue`、`GatewayPanel.vue`、`NodesPanel.vue`、`WorkbenchPanel.vue`、`AppearancePanel.vue`、`SessionEditor.vue`、`ReviewDialog.vue`、`ExternalBrowser.vue`、`App.vue` 等 13 个组件
- **问题类别**：公共组件与基础样式治理
- **严重程度**：P1（导致 CSS 源码膨胀至 11,201 行 / 产物 207 KB，且同类型弹窗和设置页存在内边距、圆角、边框与底栏分割线差异）
- **实际表现**：6 个设置子页分别手写了 6 套几乎相同的 `.xx-card` / `.xx-head`；13 处组件各自编写 `.xx-alert` / `.xx-status`；9 处组件各自编写 `.xx-input`；6 处弹窗各自编写底栏样式，部分有顶部分割线、部分无分割线，输入框高度在 `32px / 34px / padding 8px 10px` 间漂移。
- **设计或行为依据**：[设计系统组件与交互](../../architecture/frontend/design-system.md#组件与交互) 与本专项「优先解决共性根因，避免逐页面堆叠样式补丁」原则。
- **复现步骤**：对照审计报告中 `repeatedCardPatterns`、`repeatedAlertPatterns`、`repeatedInputPatterns` 清单及对应组件 `<style scoped>`。
- **截图或其他证据**：[design-system-audit.md](design-system-audit.md#41-高重复基础样式簇入账-iss-006)（第2批补充各设置页与弹窗横向截图对照）。
- **根因**：`vue/ui/theme.css` 仅抽离了 `.btn-*`/`.st-seg`/`.st-badge`，未抽离公共表单输入（`.ui-input` / `.ui-textarea`）、表面卡片（`.ui-card`）、内联告警/状态轻条（`.ui-alert` / `.ui-status`）与弹窗底栏（`.ui-modal-foot`）。
- **影响范围**：全部设置中心页面与业务表单弹窗（13 个组件）。
- **修复建议**：第3批在 `theme.css` 沉淀一套简洁稳定的语义原语类（`.ui-card`、`.ui-alert`、`.ui-status`、`.ui-input`、`.ui-modal-foot` 及自定义 `.ui-check`/`.ui-radio`），逐一迁移设置中心各面板与业务弹窗复用并删除冗余重复 CSS。
- **当前状态**：已关闭（第3批在 `theme.css` 沉淀 `.ui-card`/`.ui-card-head`/`.ui-alert`/`.ui-status`/`.ui-danger`/`.ui-input`/`.ui-textarea`/`.ui-modal-foot`，完成 `SettingsCenter`、`DriversPanel`、`GatewayPanel`、`NodesPanel`、`WorkbenchPanel`、`AppearancePanel`、`SessionEditor`、`ReviewDialog` 迁移去重）
- **回归验证结果**：`audit-design-deep.mjs` 复扫重复卡片模式由 6 降至 1、重复输入模式由 9 降至 3；净削减 260+ 行重复面板 CSS；全量 E2E 与 `round2` 实图核验一致
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-007：图标系统三轨分裂（`WorkbenchIcon`、`@lucide/vue` 与内联 `<svg>` 并存）

- **所属页面或模块**：`SettingsCenter.vue`、`WorkbenchPanel.vue`、`CommandCenter.vue`、`WindowControls.vue`、`vue/ui/WorkbenchIcon.vue`
- **问题类别**：公共组件一致性 / 依赖冗余
- **严重程度**：P2
- **实际表现**：3 个组件直接从 `@lucide/vue` 引入 `X`、`Copy`、`Search`（均已在 `WorkbenchIcon.vue` 中存在），导致描边宽度（`2` vs `1.85`）与类名契约不一致，同时额外将 `@lucide/vue` runtime 编入主包；`WindowControls.vue` 另行内联手写 3 个窗口控制 `<svg>`。
- **设计或行为依据**：[设计系统图标约定](../../architecture/frontend/design-system.md#排版间距和图标)（「`ui/icons` 统一尺寸和描边，颜色跟随文字」）。
- **复现步骤**：检查 `audit-design.mjs` 输出的 `lucideUsers` 列表与 `WorkbenchIcon.vue` 图标清单。
- **截图或其他证据**：`SettingsCenter.vue:3`、`WorkbenchPanel.vue:3`、`CommandCenter.vue:3` 分别导入 `X`/`Copy`/`Search`，而 `WorkbenchIcon.vue:18,19,37` 已完整内置 `search`/`x`/`copy`。
- **根因**：迁移阶段前后写法未统一收口。
- **影响范围**：设置中心关闭按钮、关于页复制按钮、命令中心搜索图标与主包体积。
- **修复建议**：第3批将上述 3 处统一收口为 `WorkbenchIcon`（保持完全一致的尺寸、描边与 `aria-hidden="true"`）；`WindowControls.vue` 可保留精确的 Windows 原生窗口三键几何或并入 `WorkbenchIcon`；`@lucide/vue` 依赖移除纳入 [DEC-002](decisions-needed.md) 与第5批技术债评估，不擅自改锁文件。
- **当前状态**：已关闭（第3批将 `CommandCenter.vue`、`WorkbenchPanel.vue`、`SettingsCenter.vue` 3 处 `@lucide/vue` 直引全部收口至 `WorkbenchIcon`；卸载未使用依赖纳入 `DEC-002`）
- **回归验证结果**：`audit-design.mjs` 复扫 `lucideUsers = []`；`audit-quality.mjs` 证实生产产物 `hasLucide = false`，主包 JS 缩减 4.6 kB；全量 E2E 与 `round2` 实图通过
- **是否需要用户决策**：否（代码消费收口无需决策；是否删 `package.json` 依赖留待 `DEC-002`）
- **是否留待前后端整合处理**：否

---

### ISS-008：多处文本输入控件声明 `outline: none` 需核验键盘可见焦点环

- **所属页面或模块**：`CommandCenter.vue`、`SessionWorkspace.vue`（`.search-wrap input`）、`FileBrowser.vue`（`.filter-input`）、`FolderPicker.vue`（`.ns-db-filter`）、`ComposerDock.vue`（`.composer-input:focus`）等
- **问题类别**：无障碍与键盘焦点表现
- **严重程度**：P2（若第2批实测存在焦点不可见则升为 P1）
- **实际表现**：26 处样式声明了 `outline: none`，其中多处搜索框与输入框依赖父容器或边框变化提示聚焦，需逐项核查在三套主题下（特别是 Obsidian/Slate 暗色模式）键盘 Tab 聚焦轮廓是否清晰可辨且不被选中底色遮盖。
- **设计或行为依据**：[设计系统交互反馈与无障碍](../../architecture/frontend/design-system.md#变量与工具类)（「焦点轮廓独立表现，不能被选中底色遮盖；保留可见焦点」）。
- **复现步骤**：第2批 `V16` 场景使用纯 Tab 键巡检全工作台输入控件、搜索框与浮层，截取焦点态实图核验。
- **截图或其他证据**：`audit-design-deep.mjs` 命中的 26 处 `outline: none` 清单（待第2批补充焦点态实测截图）。
- **根因**：输入框统一清除了默认 outline，但未统一通过公共输入原语或 `:focus-within` 保证一致的高对比焦点环。
- **影响范围**：全工作台搜索输入、命令中心、目录过滤、代码搜索与主输入区。
- **修复建议**：第2批逐项实测定位真实焦点缺失点，第3批通过统一输入原语（`:focus-visible` / `:focus-within` 清晰高对比环）一并修复。
- **当前状态**：已关闭（第2批 `V16` 实测确认现有聚焦输入均有边框/阴影焦点提示；第3/4批进一步统一 `.ui-input`/`.ui-textarea` 聚焦环，并为 `CommandCenter.vue` `.cmd-search:focus-within` 与 `ExternalBrowser.vue` `.adopt-box:focus-within` 补齐显式聚焦高亮）
- **回归验证结果**：`round2/chromium-V16-focus-sidebar-search.png`、`chromium-V16-focus-command-center-obsidian.png` 实图核验焦点环清晰可见；全量双内核 E2E 全部通过
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-009：7 处 Flex/Grid 内部滚动子容器缺失显式 `min-height: 0`（WebKit 溢出风险）

- **所属页面或模块**：`ExternalBrowser.vue`（`.history`）、`FolderPicker.vue`（`.ns-db-crumbs`）、`SettingsCenter.vue`（`.st-nav`）、`CodeReview.vue`（`.code`）、`FileBrowser.vue`（`.files.compact`）、`CodeFence.vue`（`pre`）、`MarkdownText.vue`（`.table-wrap`）
- **问题类别**：跨内核布局防御（防线 4）
- **严重程度**：P2（若第2批 WebKit 实测触发溢出则升为 P1）
- **实际表现**：上述 7 处滚动容器规则声明了 `overflow: auto/scroll`，但未同块显式声明 `min-width: 0; min-height: 0;`，在 `WebKit` 引擎窄屏或长内容条件下存在撑高父容器导致滚动失效或外溢风险。
- **设计或行为依据**：[设计系统防线 4](../../architecture/frontend/design-system.md#防线-4实色语义分层与-webkit-溢出防御)。
- **复现步骤**：第2批在 WebKit `1024×700` 与 `390×600` 窄屏下分别加载长历史外部预览、深层面包屑、窄屏设置页、宽 GFM 表格与长代码审查文件进行实测。
- **截图或其他证据**：`audit-design-deep.mjs` 静态检测定位清单（待第2批 WebKit 实测补充证据）。
- **根因**：局部样式遗漏显式 `min-width: 0; min-height: 0;`。
- **影响范围**：外部预览历史区、目录面包屑、设置导航、代码审阅与 Markdown 表格/代码块。
- **修复建议**：第2批实测确认影响并在第3批统一补齐 `min-width: 0; min-height: 0;` 防御。
- **当前状态**：已关闭（第3批为全部 7 处滚动容器补齐显式 `min-width: 0; min-height: 0;`：`ExternalBrowser .history`、`FolderPicker .ns-db-crumbs`、`SettingsCenter .st-nav`、`CodeReview .code`、`FileBrowser .files.compact`、`CodeFence pre`、`MarkdownText .table-wrap`）
- **回归验证结果**：`round2` 全部 164 次 Chromium + WebKit 采集根文档与 `.workbench` 水平/垂直溢出 `= 0`；全量 432 项双内核 E2E 通过
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-010：弹出菜单与浮层未统一复用 Reka UI Popover/Menu 原语，依赖局部绝对定位与全局监听器

- **所属页面或模块**：`NodeSwitcher.vue`、`SessionContext.vue`、`SessionWorkspace.vue`（`.dir-popover`、`.session-popover`、`.chat-density-menu`）、`ComposerDock.vue`（`.choices`）
- **问题类别**：公共原语复用 / 浮层边界稳定性
- **严重程度**：P2（如第2批实测某菜单在窄屏/边缘被裁切则对应具体项升为 P1）
- **实际表现**：仅 `ComposerSelect.vue` 复用 Reka UI `OptionPopover.vue`；其余 5 类菜单/弹层各自手写 `position: absolute` + `document.addEventListener("pointerdown")` + `window.addEventListener("keydown")`，缺乏统一的碰撞检测、Portal 越界保护与焦点循环管理。
- **设计或行为依据**：[前端架构浮层与焦点调度](../../architecture/frontend/overview.md#33-浮层与焦点调度) 与 [设计系统防线 1](../../architecture/frontend/design-system.md#防线-1基础控件接管与去网页违和感锁定)。
- **复现步骤**：核对 `reka-ui` 全仓引用列表及各组件 `<script>` 与 `<style>`；第2批在 `1024×700` 与 `390×600` 边界位置实测各弹层与菜单的定位裁切与 Esc 还焦。
- **截图或其他证据**：`audit-design.mjs` 实测 `rekaUsers` 仅 2 文件；`task-119` 扫描显示 4 处 `role="menu"` 与 1 处 `aria-modal="false"` 均自绘绝对定位。
- **根因**：迁移迭代过程中为快速对齐原型采用了局部绝对定位实现。
- **影响范围**：节点切换、工作区详情、目录/会话右键菜单、显示模式菜单与 `@` 浮层。
- **修复建议**：第2批实测发现的裁切/遮挡问题在第3/4批做确定性修复；完整的浮层原语与 Shell 浮层栈收敛作为结构性改造纳入第6批分批重构规划。
- **当前状态**：留待架构重构规划（第2批双内核全视口实测未发现局部浮层裁切或溢出的硬缺陷；统一收口 5 类自绘弹层/菜单至 Reka UI 与 Shell 浮层栈属结构性改造，已按授权边界纳入第6批分批重构规划）
- **回归验证结果**：第2批与第4批双内核 `1024×700` / `390×600` 弹层实测无越界裁切（架构级统一待第6批实施）
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否（架构统一归前端后续重构批次）

---

### ISS-011：全部一级模态框打开时，左侧 48px 导航轨 `.rail` 穿透暗色遮罩

- **所属页面或模块**：`vue/ui/ModalFrame.vue`、`vue/ui/theme.css`（波及全部一级弹窗：设置中心、命令中心、新建/派生/重命名/归档/删除弹窗、外部会话弹窗、代码审查弹窗、附件预览弹窗、关窗确认弹窗）
- **问题类别**：层级遮罩 / 全局视觉缺陷
- **严重程度**：P1（全工作台全部一级模态框均受影响，视觉割裂且弱化模态焦点隔离感）
- **实际表现**：打开任何一级 `ModalFrame` 弹窗时，右侧/中部/侧栏均被半透明暗色遮罩覆盖，但最左侧 48px 宽的 `.rail` 主导航轨完全穿透遮罩暴露在最上层（呈亮白/亮色未遮罩状态）。仅当打开二级嵌套弹窗（`.backdrop.nested` 使用 `--level-modal: 60`）时左轨才被遮盖。
- **设计或行为依据**：[前端架构浮层与焦点调度](../../architecture/frontend/overview.md#33-浮层与焦点调度) 与 [设计系统层级规范](../../architecture/frontend/design-system.md#组件与交互)。
- **复现步骤**：在任意主题与视口下点击左下角「设置」或按 `Ctrl+K` 打开命令中心，观察屏幕最左侧 48px 活动轨。
- **截图或其他证据**：`testing/ai-qa/artifacts/frontend-integration-prep/round1/chromium-V15-offline-and-close-guard.png`、`chromium-V08-command-center-daylight.png`、`chromium-V11-settings-appearance-daylight.png`、`chromium-V09-new-session-daylight.png`（Chromium 与 WebKit 双内核复现）。
- **根因**：`ModalFrame.vue:52` 一级 `.backdrop` 复用了抽屉遮罩层级 `z-index: var(--level-shade)`（值为 `40`），低于 `workbench.css:53` 左侧 `.rail` 的 `z-index: var(--level-rail)`（值为 `45`）。
- **影响范围**：全站所有一级模态框（8 类弹窗）。
- **修复建议**：在 `theme.css` 新增语义层级变量 `--level-modal-shade: 55`（介于 `--level-popover: 50` 与 `--level-modal: 60` 之间），将 `ModalFrame.vue` `.backdrop` 改为 `z-index: var(--level-modal-shade)`。
- **当前状态**：已关闭（第3批在 `theme.css` 新增 `--level-modal-shade: 55` 并将 `ModalFrame.vue` `.backdrop` 升级至 `var(--level-modal-shade)`，严格高于左轨 `--level-rail: 45`）
- **回归验证结果**：新增双内核 E2E 回归断言（`vue-production.spec.ts`）校验 `backdrop zIndex > rail zIndex` 通过；`round2/chromium-V09-new-session-modal-daylight.png`、`webkit-V08-command-center-daylight.png`、`chromium-V11-settings-appearance-daylight.png` 实图证实左轨零穿透
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-012：Windows 窄屏下右上角窗口控制三键（`— □ ×`）叠压设置中心等高弹窗的顶部标签栏

- **所属页面或模块**：`vue/ui/ModalFrame.vue`、`vue/ui/WindowControls.vue`（重点影响 `SettingsCenter.vue` 在 `390×600` 或高度 ≤ 680px 的 Windows 无边框窗口）
- **问题类别**：布局遮挡 / 高危误操作缺陷
- **严重程度**：P1（直接遮挡「运行环境」「节点连接」导航标签，且点击标签时极易误触右上角窗口关闭按钮 `×`）
- **实际表现**：在 `data-platform="tauri-windows"` 与 `390×600` 窄屏下打开设置中心，弹窗顶部位于 `y=16px`，而固定在右上角 `top: 0; right: 0; height: 38px; z-index: 70` 的窗口三键（`— □ ×`）直接覆盖在设置中心顶部横向标签栏之上。
- **设计或行为依据**：[设计系统防线 3](../../architecture/frontend/design-system.md#防线-3三桌面平台安全区属性契约)（「自动避让 Windows 标题栏控制区」）。
- **复现步骤**：在 `data-platform="tauri-windows"` 下将窗口缩至 `390×600`，点击左下角「设置」打开设置中心弹窗，观察弹窗右上角区域。
- **截图或其他证据**：`testing/ai-qa/artifacts/frontend-integration-prep/round1/webkit-V11-settings-narrow-390x600.png`、`chromium-V11-settings-narrow-390x600.png` 及 `metrics-part2.json`。
- **根因**：`ModalFrame.vue` `.modal` 使用固定 `top: 50%; max-height: calc(100dvh - 32px)`，未针对 `tauri-windows` 的 `38px` 顶部窗口控制区设置安全上边距。
- **影响范围**：所有在 Windows 无边框低高度/窄窗口打开的高弹窗（设置中心、目录浏览器、新建会话、附件预览等）。
- **修复建议**：在 `theme.css` / `ModalFrame.vue` 中对 `[data-platform="tauri-windows"]` 定义模态顶部安全区避让（确保弹窗上边缘始终 `>= 42px`，例如 `top: calc(50% + 19px); max-height: calc(100dvh - 64px)`），彻底消除与窗口三键的重叠碰撞。
- **当前状态**：已关闭（第3批在 `theme.css` 新增 `--modal-safe-top` 并在 `[data-platform="tauri-windows"]` 设 `40px`，同步更新 `ModalFrame.vue`、`SettingsCenter.vue`、`FolderPicker.vue` 顶部居中与高度约束）
- **回归验证结果**：新增双内核 E2E 回归断言（`vue-production.spec.ts`）校验 Windows `390×600` 设置弹窗顶边 `y >= 窗口三键底边` 通过；`round2` 实测 `y = 52px`（距 38px 窗口三键留白 14px），`chromium/webkit-V11-settings-narrow-390x600.png` 实图复核通过
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-013：Windows 平台在 `< 1140px` 视口及外部只读预览视图下，右轨窗口控制区延伸底线与相邻顶栏错位

- **所属页面或模块**：`vue/shell/layout/workbench.css`、`vue/features/sessions/ExternalBrowser.vue`（影响 `1024×700`、`1139×800` 协作抽屉与 `1440×900` 外部会话只读预览）
- **问题类别**：平台安全区对齐 / 布局错位
- **严重程度**：P1（右轨分割线与对话顶栏底线错位约 50px，抽屉与外部预览顶栏衔接断裂）
- **实际表现**：
  1. 在 `data-platform="tauri-windows"` 的 `1024×700` 下，`.chat-header` 加了 `padding-top: 38px` 令底线位于 `y≈94px`，而 `.right-rail` 的 `::after` 盖帽和 `::before` 起始点仍停在 `--header-height: 45px`，左右底线错位近 50px；
  2. 在 `1139×800` 打开协作抽屉时，右上角窗口三键横跨抽屉右上角与右轨，底色和边线割裂；
  3. 在 `1440×900` 进入外部会话只读预览时，`.ext-header` 高度（~44px）与右轨延伸盖帽（58px）底线错位约 14px，且无右侧安全区避让。
- **设计或行为依据**：[设计系统防线 3](../../architecture/frontend/design-system.md#防线-3三桌面平台安全区属性契约) 与 `VPRD-002` 顶栏衔接约束。
- **复现步骤**：在 `tauri-windows` 下分别切换视口至 `1024×700`、`1139×800`（打开文件抽屉）以及在 `1440×900` 打开外部会话只读预览，观察右上角窗口三键与底栏线。
- **截图或其他证据**：`testing/ai-qa/artifacts/frontend-integration-prep/round1/chromium-V01-compact-1024x700.png`、`chromium-V06-drawer-1139x800.png`、`chromium-V10-external-readonly-preview.png`。
- **根因**：`workbench.css:415-449` 仅在 `@media (min-width: 1140px)` 绑定了 `--chat-header-height`，`<1140px` 回落至写死的 `45px`；`ExternalBrowser.vue` 的 `.ext-header` 未适配 `tauri-windows` 安全区高度与右内边距。
- **影响范围**：Windows 端所有 `<1140px` 窗口及外部只读预览页面。
- **修复建议**：第4批精准修复 `workbench.css` 在 `<1140px` 下 `.right-rail` 的盖帽高度与分割线（与 38px 顶部标题带对齐，消除悬空错位线），并为 `ExternalBrowser.vue` 的 `.ext-header` 补齐 `tauri-windows` 的 `min-height: var(--chat-header-height, 58px)` 与安全区避让，确保不破坏既有 `VPRD-002` `1440×900` 断言。
- **当前状态**：已关闭（第4批在 `workbench.css` 为 Windows `<1140px` 动态绑定 `--header-height: var(--chat-header-height, 89px)` 并在 `.stage.drawer` 态对齐 `45px`，同时为 `ExternalBrowser.vue` `.ext-header` 补齐 Windows 顶部安全区、右避让与 `ResizeObserver` 高度同步）
- **回归验证结果**：`VPRD-002`（1440×900）与新增 Windows `1024×700` 回归断言在双内核均通过；`round2/chromium-V01-compact-1024x700.png`、`chromium-V06-drawer-1139x800.png`、`chromium-V10-external-readonly-preview.png` 实图证实底边线严丝合缝
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-014：macOS 安全区顶部 28px 截断左轨与侧栏底色形成白带，且侧栏标题重复右偏

- **所属页面或模块**：`vue/shell/layout/workbench.css`
- **问题类别**：跨平台安全区视觉一致性
- **严重程度**：P1（macOS 下全屏顶部出现 28px 贯穿白带且侧栏标题与搜索框失齐）
- **实际表现**：在 `data-platform="tauri-macos"` 下，`.workbench` 顶部的 `padding-block: var(--safe-top)` 令整个五区容器整体下移 28px，顶部露出 28px 纯白 `--bg-canvas` 带，把左轨（`--bg-rail`）与侧栏（`--bg-sidebar`）灰底生硬截断；同时 `.sidebar-top` 又额外加了 `padding-left: calc(var(--safe-left) - var(--rail) + 8px)`，导致「目录」标题已经躲开红绿灯高度后仍然向右多缩进 32px，与下方搜索框左边缘不齐。
- **设计或行为依据**：[设计系统防线 3](../../architecture/frontend/design-system.md#防线-3三桌面平台安全区属性契约)。
- **复现步骤**：设置 `data-platform="tauri-macos"` 在 `1440×900` 打开工作台，观察顶部 28px 区域与左侧栏标题对齐。
- **截图或其他证据**：`testing/ai-qa/artifacts/frontend-integration-prep/round1/chromium-V01-macos-safearea-1440.png`、`webkit-V01-macos-safearea-1440.png`。
- **根因**：`workbench.css:25` 将 `--safe-top` 放在父级 `.workbench`（白底）而不是各列内部顶内边距；第 458 行叠加了冗余的水平避让。
- **影响范围**：macOS 全部工作台视图。
- **修复建议**：保持 `VPRD-002` 的 `--safe-top: 28px; --safe-left: 72px` 属性契约不变，将 macOS 顶安全区移至左轨/侧栏/对话区/协作区/右轨的各自 `padding-top`（使各列底色连贯通顶），并移除已下移 28px 后 `.sidebar-top` 多余的水平右推（确保标题与搜索框严格左对齐）。
- **当前状态**：已关闭（第4批在保持 `:root[data-platform="tauri-macos"]` `--safe-top: 28px; --safe-left: 72px` 属性契约不变的前提下，将 macOS 顶安全区下沉至 `.rail`/`.sidebar`/`.stage`/`.chat` 内部 `padding-top` 并取消 `.workbench` 外层顶留白与冗余 `.sidebar-top` 右推）
- **回归验证结果**：`VPRD-002` macOS 断言与新增双内核回归断言（`wbPadTop === 0 && railTop === 0 && sidebarTop === 0`）均通过；`round2/chromium-V01-macos-safearea-1440.png` 实图证实顶白带消失、底色贯通、标题左对齐
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-015：主时间线「↓ 回到最新」悬浮胶囊在审批/授权卡片与近底部处叠压操作按钮和正文

- **所属页面或模块**：`vue/features/timeline/TimelineReader.vue`
- **问题类别**：局部元素遮挡 / 滚动体验
- **严重程度**：P2
- **实际表现**：向上微滚或在时间线 95% 接近底部位置时，「↓ 回到最新」悬浮按钮居中悬浮，直接盖住下方卡片的主操作按钮（如「完成授权」）或代码块末行文本。
- **设计或行为依据**：[AI 视觉验收全局不变量](../../../testing/ai-qa/scenarios/workbench-exploratory.md#全局不变量任一剧本触发即判失败)（「元素不得重叠遮挡可点击按钮」）。
- **复现步骤**：在包含审批/网页授权卡与代码块的会话中，滚动至中间卡片或滚至 95% 位置观察底部悬浮胶囊。
- **截图或其他证据**：`testing/ai-qa/artifacts/frontend-integration-prep/round1/chromium-V04-timeline-gates-approvals.png`、`chromium-V03-timeline-bottom-gfm-table-code.png`。
- **根因**：贴底判定阈值偏小，且居中悬浮位置直接与卡片底行三等分按钮的中按钮重合。
- **影响范围**：所有长对话与带底部操作按钮的审批/授权卡片。
- **修复建议**：将悬浮胶囊贴底隐藏阈值适度放宽（确保滚到底部最后一段可见时自动隐去），增大 `.reader` 底部内边距并优化悬浮胶囊的视觉偏移与尺寸，减少对居中主按钮的遮挡概率。
- **当前状态**：已关闭（第4批在 `TimelineReader.vue` 将 `.reader` 底部内边距增至 `44px`、贴底容差由 `4px` 放宽至 `28px`，并将「↓ 回到最新」胶囊调整至右侧轻盈悬浮且将底部渐变收敛至 `34px`）
- **回归验证结果**：`vue-timeline.spec.ts` / `vue-appearance.spec.ts` 双内核锚点与跟底 E2E 全部通过；`round2/chromium-V04-timeline-gates-approvals.png`、`chromium-V03-timeline-bottom-gfm-table-code.png` 实图证实零遮挡审批按钮与代码块正文
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-016：驱动编辑弹窗高危权限单选项挤压错行，且命令中心超长无空格标题撑高行项

- **所属页面或模块**：`vue/features/settings/DriversPanel.vue`、`vue/shell/CommandCenter.vue`
- **问题类别**：文本排版与极端数据截断
- **严重程度**：P2
- **实际表现**：
  1. 在「设置 → 智能体驱动 → 编辑驱动」弹窗中，高危权限选项把 `label + description` 与红色警示语 `高危，可能免确认执行操作` 横向并排在 flex 行内，导致文字挤成左右不齐的两段折行；
  2. 在 `CommandCenter` 中，超长无空格会话标题硬折成 3 行撑高命令项，导致底部最后可见条目被半裁。
- **设计或行为依据**：[AI 视觉验收剧本 S8](../../../testing/ai-qa/scenarios/workbench-exploratory.md#s8归档只读锁极端文案压力与误操作幂等性)（超长标题省略截断，排版清晰）。
- **复现步骤**：打开「编辑 codex」查看「完全访问」行；按 `Ctrl+K` 查看含 90 字符无空格标题的会话项。
- **截图或其他证据**：`testing/ai-qa/artifacts/frontend-integration-prep/round1/chromium-V12-driver-edit-obsidian.png`、`webkit-V12-driver-edit-obsidian.png`、`chromium-V08-command-center-daylight.png`。
- **根因**：`DriversPanel.vue:110-114` 未将名称、说明和高危提示分层块级排版；`CommandCenter.vue:225-230` `.cmd-label` 未加单行省略（`overflow: hidden; text-overflow: ellipsis; white-space: nowrap;`）。
- **影响范围**：驱动编辑弹窗与命令中心搜索结果列表。
- **修复建议**：重构 `DriversPanel.vue` 权限单选项为上下两行清晰层级（首行名称+高危徽章、次行说明文字）；给 `CommandCenter.vue` `.cmd-label` 增加单行省略与 `title` 悬浮全文。
- **当前状态**：已关闭（第3批将 `DriversPanel.vue` 权限单选重构为「名称+高危徽章 / 说明」两行清晰层级，并为 `CommandCenter.vue` `.cmd-label` 增加单行省略与 `title` 悬浮全文）
- **回归验证结果**：`vue-drivers.spec.ts` / `vue-commands.spec.ts` 双内核全绿；`round2/chromium-V12-driver-edit-obsidian.png`、`webkit-V12-driver-edit-daylight.png`、`webkit-V08-command-center-daylight.png` 实图证实排版清爽单行齐整
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否

---

### ISS-017：快捷键提示未按 `data-platform` 归一化、左轨 Tooltip 点击后易滞留、窄屏顶栏状态词截断与提问框原生 resize 角标

- **所属页面或模块**：`vue/App.vue`、`vue/shell/SessionWorkspace.vue`、`vue/features/settings/WorkbenchPanel.vue`、`vue/shell/layout/WorkbenchLayout.vue`、`vue/features/timeline/QuestionForm.vue`
- **问题类别**：跨平台与交互细节一致性
- **严重程度**：P2
- **实际表现**：
  1. 在 WebKit 下模拟 `data-platform="tauri-windows"` 时，侧栏搜索框仍显示 `⌘K` 而非 `Ctrl+K`（代码只读 `navigator.userAgent` 而忽略 `data-platform`）；
  2. 点击左轨「切换主题」按钮后，左下角 `切换主题 · ...` Tooltip 容易在后续滚动/操作时滞留显示；
  3. `390×600` 窄屏对话顶栏第二行「支持原生续聊」被裁为无意义的 `支持…`；
  4. `QuestionForm.vue` 底部「补充说明（选填）」文本域显示突兀的浏览器原生右下角 resize 斜线角标。
- **设计或行为依据**：[工作台长期规格](../../../openspec/specs/desktop-workbench/spec.md#L130)（「三平台安全区变量与顶栏快捷键提示（`⌘K`/`⌘J` vs `Ctrl+K`/`Ctrl+J`）MUST 准确切换」）与极简留白视觉基线。
- **复现步骤**：对照 `webkit-V01-daylight-1440-win.png`、`chromium-V04-timeline-gates-approvals.png`、`chromium-V01-narrow-390x600-chat.png`。
- **截图或其他证据**：上述三张双内核截图实证。
- **根因**：多处重复写 `/Macintosh|Mac OS X/.test(navigator.userAgent)` 未优先消费 `document.documentElement.dataset.platform`；`WorkbenchLayout.vue` 未在 `click`/`blur`/`scroll` 时隐藏 `railTip`；超窄屏顶栏未折叠辅助文字；`.q-custom-note` 未设置 `resize: none`。
- **影响范围**：全工作台快捷键提示、左右导航轨 Tooltip、超窄屏对话顶栏与提问卡补充输入框。
- **修复建议**：在 `shared/` 提供平台修饰符判定工具（优先依据 `data-platform`）；增强 `WorkbenchLayout.vue` `hideTip` 监听（`click`/`blur`/`keydown`）；在 `@media (max-width: 480px)` 隐藏顶栏辅助「支持原生续聊」；为 `.q-custom-note` 设置 `resize: none`。
- **当前状态**：已关闭（第4批在 `shared/settings.ts` 抽离 `isMacPlatform()` 优先依据 `data-platform` 判定并接入 `App.vue`/`SessionWorkspace.vue`/`WorkbenchPanel.vue`；在 `WorkbenchLayout.vue` 增加 `click`/`focusout`/`blur`/`keydown` 清理 `railTip`；在 `SessionWorkspace.vue` 窄容器允许 `.chat-meta-line` 优雅换行保底完整展示「支持原生续聊」且不破坏 15 处 E2E 可见断言；在 `QuestionForm.vue` 设置 `.q-custom-note { resize: none; }`）
- **回归验证结果**：新增 `isMacPlatform` 单元测试（`vue-settings.test.ts`）与双内核 Windows/macOS 快捷键断言（`vue-production.spec.ts`）全部通过；`round2/webkit-V01-daylight-1440-win.png`、`webkit-V11-settings-shortcuts.png`、`webkit-V01-narrow-390x600-chat.png`、`chromium-V04-timeline-gates-approvals.png` 实图逐项复核通过
- **是否需要用户决策**：否
- **是否留待前后端整合处理**：否
