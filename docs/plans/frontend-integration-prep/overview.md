# 前端整合准备专项总体计划与进度总控

> **专项定位**：在独立后端重构分支（`codex/backend-refactor-20261215`）完成之前，系统完成 Vue 3 桌面工作台（`codex/desktop-workbench-ui-20261214`）的资产盘点、设计系统审查、全量真实浏览器双内核视觉验收、公共样式与页面视觉修复、质量性能安全审查、架构分批重构规划及前后端整合准备。
> **当前入口（2026-12-16）**　准备专项已收口。后续整合从[整合方案第 0 批](integration-plan.md#三七批执行与验收)开始，先读[后端改动边界](integration-plan.md#后端改动须逐项说明原因)及[已确认决策](decisions-needed.md)。以下为准备阶段的历史记录，原批次号和旧候选方案仅供追溯。

## 1. 基线快照与边界约束

- **记录时间**：2026-12-15
- **前端工作分支**：`codex/desktop-workbench-ui-20261214`（基线 HEAD：`e6dd9b72`，领先远端 1 提交，开工前工作区干净）
- **后端重构分支（只读对照）**：`codex/backend-refactor-20261215`（位于独立 worktree，基线 HEAD：`b2b80bdb`，两分支最近公共祖先：`d8839e46`）
- **主干分支**：`main`（`8e94db30`）
- **活动 OpenSpec 变更**：当前 `openspec/changes/` 下无未归档活跃变更（已归档 133 项）
- **权威依据优先级**：[工作台长期规格](../../../openspec/specs/desktop-workbench/spec.md) 与 [设计系统](../../architecture/frontend/design-system.md) / [前端架构](../../architecture/frontend/overview.md) / [前端编码规范](../../architecture/frontend/coding.md) / [状态管理与数据流](../../architecture/frontend/state.md) 优先于通用设计建议；参考[工作台原型](../../prototypes/auriga_agent.html)及[产品差异](../../plans/frontend-refactor/differences.md)。
- **强制红线**：
  - 保护用户修改，不覆盖、不丢弃、不擅自 `git commit` / `push` / 建 PR / 改写历史；
  - 不修改后端重构分支及其他 worktree，不连接真实 Harness、不发真实模型请求；
  - 视觉验收一律使用独立预览端口（`14175`）与页面外注入的 Web Mock 模拟桥驱动真实构建产物 `dist/web`，不触碰 `4175` / `15175` 或污染生产入口（满足 `production-build.test.mjs` 门禁）；
  - 大规模模块重构、状态/协议/Tauri 壳改造、插件化、跨分支合并仅登记方案，不越权实施；
  - 临时截图与探索日志存入 Git 忽略目录 `testing/ai-qa/artifacts/frontend-integration-prep/`，文档内仅用反引号引用，不写超链接。

## 2. 交付文档导航

| 交付编号 | 交付物 | 落盘文档 | 状态 |
|---|---|---|---|
| 总控 | 总体计划、批次进度与中断恢复入口 | [overview.md](overview.md) | **已完成**（8/8 批次收口） |
| 交付 1 | 前端资产清单、工程基线与视觉覆盖矩阵 | [inventory-and-matrix.md](inventory-and-matrix.md) | **已完成**（第0批建档 + 第2批实测回填） |
| 交付 2 / 4 | 设计系统审查结论与公共组件/样式治理结果 | [design-system-audit.md](design-system-audit.md) | **已完成**（第1批审查 + 第3批治理结果） |
| 交付 3 | 视觉与交互问题统一台账及修复记录 | [issues-register.md](issues-register.md) | **已完成**（16/17 闭环通过，1 项转入架构重构规划） |
| 交付 5 | 前端工程质量、性能、安全及技术债报告 | [quality-and-tech-debt.md](quality-and-tech-debt.md) | **已完成**（第5批落盘） |
| 交付 6 / 7 | 前端模块职责审查、架构调整与分批重构计划 | [architecture-and-refactor-plan.md](architecture-and-refactor-plan.md) | **已完成**（第6批落盘，仅规划不实施） |
| 交付 8 / 9 | 前后端分支差异矩阵、整合实施与回退方案 | [integration-plan.md](integration-plan.md) | **已完成**（第7批落盘，仅规划不合并） |
| 交付 10 | 集中整理的人工决策清单 | [decisions-needed.md](decisions-needed.md) | **已完成**（集中汇总 `DEC-001`~`DEC-007`） |

## 3. 八批次执行路线与实时进度

| 批次 | 目标 | 退出条件 | 状态 | 备注 |
|---|---|---|---|---|
| **第0批** | 前端资产盘点、现状检查与基线建立 | 完成全仓资产盘点、基线测试实测、总体计划与视觉覆盖矩阵落盘 | **已完成** | 基线暴露 `check:spec` 缺映射与 14 项 E2E 同根因超时 |
| **第1批** | 设计系统完整性、一致性及可执行性审查 | 完成三层 Token、排版/间距/圆角/动效/阴影、原语复用、五道防线及规范-实现偏差审计 | **已完成** | 产出 [design-system-audit.md](design-system-audit.md)，新增登记 `ISS-003`~`ISS-010` 及 `DEC-002`~`DEC-003` |
| **第2批** | 全部页面、组件及交互状态的实际视觉核对 | 独立端口 `14175` 实跑 Chromium + WebKit 双内核全覆盖矩阵、多模态逐图审图并完成问题登记 | **已完成** | 双内核 142 次真实采集与全量审图，零 Console/溢出报错，新增实证缺陷 `ISS-011`~`ISS-017` |
| **第3批** | 公共组件、设计变量及基础样式治理 | 治理共性根因（语义变量、基础表单/复选/单选、公共卡片/提示/按钮、hover 防线、图标与命名统一），静态检查与单测全绿 | **已完成** | 23 文件治理完成，裸 `:hover`/直引 Lucide/`appearance: auto` 均归零，定向双内核 E2E 84/84 全绿（原 14 项超时全部转绿） |
| **第4批** | 页面级视觉缺陷及交互表现修复 | 闭环第2批登记的可自主修复页面级缺陷与回归基线缺陷，补齐确定性双内核回归用例并完成复验截图 | **已完成** | 16/17 项缺陷闭环，`check:spec`（415/415）、`check:static`、507 单测与 **432/432 双内核 E2E 全绿**，`round2` 实图复审通过 |
| **第5批** | 前端工程质量、性能、安全及可维护性检查 | 完成静态门禁、包体/分块分析、双内核性能与内存观测、无障碍与安全复查，产出技术债报告 | **已完成** | 产出 [quality-and-tech-debt.md](quality-and-tech-debt.md)，`bench:timeline` + `bench:workbench` 6/6 全绿并修复 3 处过时基准选择器，梳理 8 项技术债 `TD-01`~`TD-08` |
| **第6批** | 前端架构审查、模块职责梳理及分批重构规划 | 对照架构规范逐模块审计职责越界、巨型组件拆分方案、状态与事件流改进路线，产出分批重构计划 | **已完成** | 产出 [architecture-and-refactor-plan.md](architecture-and-refactor-plan.md)，定位 6 项结构偏差并制定 `RF-0`~`RF-5` 低风险分批重构路线 |
| **第7批** | 前后端分支差异分析及整合方案编制 | 对比 `codex/desktop-workbench-ui-20261214`、`codex/backend-refactor-20261215` 与 `main` 全量契约/文件/测试差异，编制整合与回退方案并汇总人工决策清单 | **已完成** | 产出 [integration-plan.md](integration-plan.md) 并收口 [decisions-needed.md](decisions-needed.md)（`DEC-001`~`DEC-007`），严格未执行跨分支合并 |

## 4. 批次检查点日志（中断恢复依据）

### 第0批检查点（2026-12-15）

- **已完成工作**：
  1. 核对 Git 分支拓扑（`codex/desktop-workbench-ui-20261214`、`codex/backend-refactor-20261215`、`main`）、worktree 列表、活跃 OpenSpec 变更（0 项）及本地端口占用（`4175` / `5173` / `14175` / `15175` 均空闲）。
  2. 精读全部前端权威文档（架构总览、设计系统、编码规范、状态管理、重构方案/差异/对照表、桌面工作台长期规格、验证指南、AI QA 指南与静态边界脚本）。
  3. 盘点全部 126 个前端核心源码文件、37 份单元测试文件、30 份 Playwright E2E 规格文件，并跑通设计系统定量初扫脚本。
  4. 建立总体计划、[前端资产清单与视觉覆盖矩阵](inventory-and-matrix.md)、[问题统一台账](issues-register.md)与[人工决策清单](decisions-needed.md)，同步登记至[文档索引](../../README.md)。
- **实际修改范围**：仅新增 `docs/plans/frontend-integration-prep/` 下 4 份计划/台账文档并更新 `docs/README.md`，尚未修改任何产品源码或测试代码。
- **测试结论（基线实测，HEAD `e6dd9b72`）**：
  - `npm run check:spec`：**失败**（1 项：`openspec/specs/desktop-workbench/spec.md` 场景「预览普通会话的草稿附件和引用」缺少 `testing/suites/desktop-workbench/tests.md` 映射，登记为 `ISS-001`）。
  - `npm --prefix clients run check:static`：**通过**（`tsc`、`eslint`、17 项边界/安全测试、`vue-tsc` 全绿）。
  - `npm --prefix clients run test:unit`：**通过**（37 文件 / 507 用例全绿）。
  - `npm --prefix clients run build` & `production-build.test.mjs`：**通过**（产物：`index.css` 207.05 kB gzip 31.99 kB；`index.js` 596.74 kB gzip 198.48 kB，触发 Vite > 500 kB 预警）。
  - `npm --prefix clients run test:e2e`：**414 passed / 14 failed**（双内核共 14 项超时失败，全因 `NodeSwitcher.vue` 中 `.node-cfg` 设为 `opacity: 0; pointer-events: none;` 导致节点行设置按钮不可直接点击，登记为 `ISS-002`）。
- **未完成与未验证项**：真实浏览器多主题/多视口/全状态视觉截图验收（安排在第2批）、性能压测（安排在第5批）、三平台原生 Tauri 实机宿主验证（不在本专项 Web Mock 范围内，单列登记）。
- **下一批入口**：进入**第1批（设计系统完整性、一致性及可执行性审查）**，结合定量扫描结果与全量组件源码，逐项审计三层 Token、尺度规范、基础控件、五道防线及文档-实现差距，产出 `docs/plans/frontend-integration-prep/design-system-audit.md`。

### 第1批检查点（2026-12-15）

- **已完成工作**：
  1. 对 115 个 Vue 源码文件（11,201 行 CSS）和 `dist/web` 产物完成全量定量审计，包括三套主题 78 组 WCAG AA 对比度计算（100% ≥ 4.5:1，零悬空/零孤儿变量）。
  2. 逐条核验五道跨桌面 WebView 样式一致性防线、基础控件复用度、图标体系、浮层原语及文档-实现差距。
  3. 产出 [design-system-audit.md](design-system-audit.md)，在 [issues-register.md](issues-register.md) 新增登记 8 条设计系统与公共样式根因问题（`ISS-003`~`ISS-010`），并将样式技术栈对齐（`DEC-002`）与主题中文名统一（`DEC-003`）纳入 [decisions-needed.md](decisions-needed.md)。
- **实际修改范围**：新增 `docs/plans/frontend-integration-prep/design-system-audit.md`，更新 `overview.md`、`issues-register.md` 与 `docs/README.md`，尚未修改产品源码。
- **测试结论**：本批为设计系统静态与对比度定量审查（无产品代码改动，沿用第0批基线实测结论；78 组 WCAG AA 对比度计算全通过）。
- **未完成与未验证项**：各组件在 Chromium / WebKit 双内核与三主题下的真实渲染外观、焦点可见性（`ISS-008`）、WebKit 滚动溢出（`ISS-009`）与浮层边缘裁切（`ISS-010`）须在第2批实机浏览器运行与截图审图确认。
- **下一批入口**：进入**第2批（全部页面、组件及交互状态的实际视觉核对）**，在独立端口 `14175` 启动 `vite preview`，通过页面外注入综合 Web Mock 模拟桥在 **Chromium + WebKit 双内核** 下实跑 `V01`~`V16` 全部视觉场景，采集全量 DOM 溢出/Console/焦点/样式度量与高清 PNG 截图至 `testing/ai-qa/artifacts/frontend-integration-prep/`，并亲自逐张进行多模态视觉审图、登记所有页面级与组件级视觉缺陷。

### 第2批检查点（2026-12-15）

- **已完成工作**：
  1. 在独立预览端口 `14175` 上托管真实生产构建 `dist/web`，通过页面外注入综合 Web Mock 桌面桥，在 **Chromium + WebKit 双内核** 下完整实跑 `V01`~`V16` 共 16 个场景组、31 个可达视觉面（3 主题 × 5 档视口/平台安全区 × 6 类数据与交互状态），累计采集 **142 次双内核快照**，保存高清 PNG 与结构化度量至忽略目录 `testing/ai-qa/artifacts/frontend-integration-prep/round1/`。
  2. 分 4 批（30+ 张核心全态/窄屏/暗色/弹窗实图）完成亲自多模态逐图审图与 DOM 几何指标交叉核验。
  3. 更新 [inventory-and-matrix.md](inventory-and-matrix.md) 全部 16 组覆盖状态，并在 [issues-register.md](issues-register.md) 新增登记 7 条实图证实的视觉与交互缺陷（`ISS-011`~`ISS-017`）。
- **实际修改范围**：更新 `inventory-and-matrix.md`、`issues-register.md` 与 `overview.md`，尚未修改产品源码。
- **测试结论**：
  - 双内核全部 142 次快照中：`console.error = 0`、`pageerror = 0`、根文档与 `.workbench` 水平/垂直溢出 `= 0`、原生 `<select> = 0`、`backdrop-filter = 0`。
  - 实图证实了第1批登记的 `ISS-002`（节点切换设置按钮不可见）、`ISS-003`（3 处原生 `appearance: auto` 复选/单选）、`ISS-006`（弹窗底栏与卡片漂移），并新发现 4 条 P1（`ISS-011` 一级弹窗遮罩被左轨穿透、`ISS-012` Windows 窄屏窗口三键压设置标签、`ISS-013` Windows `<1140px` 与外部预览右轨顶栏错位、`ISS-014` macOS 28px 顶白带与标题双重右移）及 3 条 P2（`ISS-015`~`ISS-017`）。
- **未完成与未验证项**：`NA-01`~`NA-03`（三平台真机原生壳与真实 Harness）按边界单列不执行。
- **下一批入口**：进入**第3批（公共组件、设计变量及基础样式治理）**，先治共性根因，重点收敛 `theme.css` 尺度与基础表单/卡片/提示原语、修复 `ModalFrame.vue` 遮罩穿透与 Windows 安全区、消除 3 处 `appearance: auto` 复选/单选框、收口 3 处 `@lucide/vue` 到 `WorkbenchIcon`、补齐悬停防线 2 与滚动容器 `min-height: 0` 防线 4，并修复 `NodeSwitcher.vue`（`ISS-002`）。

### 第3批检查点（2026-12-15）

- **已完成工作**：
  1. 补齐 `theme.css` 15 个尺度/字号/动效/安全区/层级语义令牌，并建立全站统一纯 CSS 自绘复选框/单选框及 `.ui-card`/`.ui-alert`/`.ui-status`/`.ui-danger`/`.ui-input`/`.ui-textarea`/`.ui-modal-foot` 公共原语。
  2. 修复 `ModalFrame.vue` 一级弹窗遮罩层级（`ISS-011`）与 Windows 顶部安全区避让（`ISS-012`，同步联动 `SettingsCenter.vue`、`FolderPicker.vue`），以及 `NodeSwitcher.vue` `.node-cfg` 不可点击故障（`ISS-002`）。
  3. 清除全部 3 处 `appearance: auto`（`ISS-003`）、3 处 `@lucide/vue` 直引（`ISS-007`）、25 处裸 `:hover` 文件（`ISS-004`）、5 组重复卡片与 6 组重复输入样式（`ISS-006`），加固 7 处滚动容器防线 4（`ISS-009`），并顺带修复 `DriversPanel` 高危权限行、`CommandCenter` 超长条目折行与 `QuestionForm` 补充框 `resize: none`。
  4. 回填交付 4 至 [design-system-audit.md](design-system-audit.md) 第 6 节。
- **实际修改范围**：23 个 `clients/apps/desktop-workbench/vue/` 下的 `.css`/`.vue` 文件与 `design-system-audit.md`、`overview.md`。
- **测试结论**：
  - `check:static`（`tsc` / `eslint` / 17 项边界与安全测试 / `vue-tsc`）：**全绿**；
  - `test:unit`：**37 文件 / 507 用例全绿**；
  - `build` & `production-build.test.mjs`：**全绿**（主包 JS 降至 `592.12 kB`）；
  - 定向双内核 Playwright E2E（7 份规格共 84 用例）：**84 passed / 0 failed**（第0批基线 14 项超时失败全部转绿）。
- **未完成与未验证项**：`round2` 真实浏览器双内核截图复审、剩余全部 23 份 E2E 规格全量回归及 `check:spec` 安排在第4批收尾一次性闭环验证。
- **下一批入口**：进入**第4批（页面级视觉缺陷及交互表现修复）**，修复 `ISS-013`（Windows `<1140px` 与外部预览右轨顶栏错位）、`ISS-014`（macOS 28px 顶白带与标题双重右移）、`ISS-015`（`TimelineReader`「回到最新」叠压底部审批/代码）、`ISS-017`（平台快捷键修饰符、左轨 Tooltip 滞留、390px 顶栏截断）、`ISS-008`（外部预览输入框焦点反馈）与 `ISS-001`（`check:spec` 缺映射），并补充确定性双内核回归用例、完成 `round2` 多模态复审与全量 428+ E2E + `check:spec` 验收。

### 第4批检查点（2026-12-15）

- **已完成工作**：
  1. 修复 `ISS-013`（`workbench.css` Windows `<1140px` 动态高度与抽屉态 45px 对齐 + `ExternalBrowser.vue` 安全区/高度同步与 `.adopt-box:focus-within` 闭环 `ISS-008`）、`ISS-014`（macOS 顶部背景延展消白带与去多余右偏）、`ISS-015`（`TimelineReader.vue` 底部留白 44px、吸附容差 28px 与右侧悬浮零遮挡）、`ISS-017`（`shared/settings.ts` 新增 `isMacPlatform()` 接入 3 处组件、`WorkbenchLayout.vue` Tooltip 失焦/按键/点击防滞留、`SessionWorkspace.vue` 390px 顶栏换行保底完整展示「支持原生续聊」）与 `ISS-001`（`testing/suites/desktop-workbench/tests.md` 补齐 `预览普通会话的草稿附件和引用` 映射）。
  2. 补充确定性回归测试：`clients/tests/unit/vue-settings.test.ts` 新增 `isMacPlatform` 4 组边界断言；`clients/tests/e2e/vue-production.spec.ts` 新增 2 项双内核（Chromium + WebKit 共 4 项）视觉与交互基线回归用例，固化 `ISS-003`/`ISS-011`/`ISS-012`/`ISS-013`/`ISS-014`/`ISS-017` 防线。
  3. 在独立端口 `14175` 上执行双内核 `round2` 视觉复验（164 次快照，16 张核心对比实图亲自逐张多模态复核），更新 [issues-register.md](issues-register.md)（16 项已关闭、1 项 `ISS-010` 留待第6批架构统一规划）。
- **实际修改范围**：`vue/shared/settings.ts`、`vue/App.vue`、`vue/features/settings/{SettingsCenter,WorkbenchPanel}.vue`、`vue/shell/SessionWorkspace.vue`、`vue/shell/layout/{workbench.css,WorkbenchLayout.vue}`、`vue/features/sessions/ExternalBrowser.vue`、`vue/features/timeline/TimelineReader.vue`、`testing/suites/desktop-workbench/tests.md`、`clients/tests/unit/vue-settings.test.ts`、`clients/tests/e2e/vue-production.spec.ts`、`issues-register.md`、`overview.md`。
- **测试结论**：
  - `npm run check:spec`：**PASS**（13 规格 / 133 归档变更 / 13 长期套件 / 579 用例 / **415/415 场景全映射**）；
  - `npm --prefix clients run check:static`：**PASS**（`tsc`、`eslint`、17/17 边界与安全门禁、`vue-tsc`）；
  - `npm --prefix clients run test:unit`：**PASS**（37 文件 / **507 用例全绿**）；
  - `npm --prefix clients run build` & `production-build.test.mjs`：**PASS**（`VPRD-001` 2/2）；
  - 全量双内核 Playwright E2E（30 份规格）：**432 passed / 0 failed**（Chromium 216 + WebKit 216 全部绿灯，原 14 项超时与新增 4 项基线回归全过）；
  - `round2` 视觉复审：0 溢出、0 Console/Page 错误、0 `appearance: auto`、全部修复项像素级达标。
- **未完成与未验证项**：`NA-01`~`NA-03`（真机三平台原生 Tauri 壳与真实 Harness）不在本专项范围内。
- **下一批入口**：进入**第5批（前端工程质量、性能、安全及可维护性检查）**，汇总静态门禁、包体与分块拆解、`bench:timeline` 与 `bench:workbench` 实测数据、内存生命周期审计、Tauri CSP/Capabilities 与安全边界核查及复杂度技术债报告，落盘 `docs/plans/frontend-integration-prep/quality-and-tech-debt.md`。

### 第5批检查点（2026-12-15）

- **已完成工作**：
  1. 实测并整理 `bench:timeline`（10k 历史单会话 `15.5 µs`、20 会话并发 `2.9 µs`，零全量重读/重排，较旧投影快 24~61 倍）与 `bench:workbench` 双内核 6 项浏览器性能基准（修复了 `bench-workbench.ts` 3 处因文件树重构导致的过时选择器，Chromium/WebKit 全部 6/6 通过）。
  2. 完成 126 文件复杂度扫描、生产产物分块分析（593 kB 主包 JS 零懒加载、209 kB CSS 含零消费 Tailwind、`@lucide/vue` 零引用）、生命周期监听器/定时器/Observer 对称性核查，以及 Tauri Strict CSP 与 25 条最小 Capabilities 白名单安全审计。
  3. 落盘交付 5 [quality-and-tech-debt.md](quality-and-tech-debt.md)，登记 8 项分级技术债 `TD-01`~`TD-08`，并同步登记至 [docs/README.md](../../README.md)。
- **实际修改范围**：新增 `docs/plans/frontend-integration-prep/quality-and-tech-debt.md`，修复 `clients/tests/bench-workbench.ts`（3 处过时文件树选择器），更新 `overview.md` 与 `docs/README.md`。
- **测试结论**：`bench:timeline` 全量通过；`bench:workbench` 双内核 **6 passed / 0 failed**；`bench:soak`（5~8 分钟长时内存浸泡）按专项范围记为 `not-run`，归入整合合入前专项门禁。
- **未完成与未验证项**：`bench:soak` 长时内存浸泡待前后端整合完成后执行。
- **下一批入口**：进入**第6批（前端架构审查、模块职责梳理及分批重构规划）**，逐层对照 `docs/architecture/frontend/{overview,state,coding}.md` 审计 `vue/` 实际分层偏差、状态/数据流结构、依赖边界与巨型组件拆分方案，产出交付 6 & 7 `docs/plans/frontend-integration-prep/architecture-and-refactor-plan.md`（严格只规划、不实施大规模重构）。

### 第6批检查点（2026-12-15）

- **已完成工作**：
  1. 扫描 `vue/` 全量 16 个目录、115 个文件、23,551 行代码及 28 组跨层依赖边，确认底层单向依赖清晰、零循环依赖。
  2. 逐项对照 `docs/architecture/frontend/{overview,state,coding}.md` 识别出 6 项核心架构偏差（`SessionWorkspace.vue` 上帝组件、`App.vue` 重复导航轨、浮层原语与互斥栈分散、零异步代码分割、4 个 >750 行混写 SFC、`models/` 与 `actions/` 分界及文档技术栈漂移）。
  3. 编制目标职责调整蓝图与 `RF-0`~`RF-5` 六阶段低风险分批重构计划（明确与前后端整合的先后节奏、单批验收门禁与回退机制），落盘交付 6 & 7 [architecture-and-refactor-plan.md](architecture-and-refactor-plan.md)。
- **实际修改范围**：仅新增 `docs/plans/frontend-integration-prep/architecture-and-refactor-plan.md` 并更新 `overview.md`，严格未实施任何架构级源码重构。
- **测试结论**：本批为纯架构审查与规划，无产品源码修改（沿用第4/5批全绿实测结果）。
- **未完成与未验证项**：`RF-0`~`RF-5` 重构实施按授权边界留待整合合入 `main` 后分批立项。
- **下一批入口**：进入**第7批（前后端分支差异分析及整合方案编制）**，深查前端分支（`codex/desktop-workbench-ui-20261214`）、后端重构分支（`codex/backend-refactor-20261215`）与 `main` 在目录拓扑、协议契约（`contract.ts` / `schemas`）、`contract-client` 内核、Rust 增量、Tauri 壳与文档/规格/测试套件的全量差异，编制整合与回退方案（`integration-plan.md`）并最终收口人工决策清单（`decisions-needed.md`）。

### 第7批检查点与专项收口（2026-12-16）

- **已完成工作**：
  1. 完成 `codex/desktop-workbench-ui-20261214`（前端分支）、`codex/backend-refactor-20261215`（后端重构分支 `64109ca8`）与 `main`（`8e94db30`）三分支只读全量差异取证：明确 `main` 与后端分支已迁入 `clients/apps/desktop/src-tauri/` 但前端仍为旧 SolidJS；核清 `generated/contract.ts` 73 行变更（4 项 Breaking Changes + 新增 `DisplayFacts`/`history_detail`/`changesAvailable`/新分页字段）；精确定位 `gateway.ts:74-75` 运行时强断言破坏点、`timeline.ts` 移除 `compareProjectedItems`/`mergeProjectedItem` 导出的隐藏编译陷阱、`recovery.ts` 327 行深度重构与前端 `streams.ts` 的适配边界、`desktop-layout.test.mjs` 与 `VPRD-001` 的路径冲突，以及 2 项前端分支独有 Rust 增量（`R-01` / `R-02`）。
  2. 落盘交付 8 & 9 [integration-plan.md](integration-plan.md)（含完整差异矩阵、基线移植法 6 步原子实施顺序、按步骤退出门禁与分钟级回退策略、5 项整合风险缓解表）。
  3. 集中收口交付 10 [decisions-needed.md](decisions-needed.md)，补充整合前置决策 `DEC-004`~`DEC-006` 与架构排期决策 `DEC-007`（累计 7 项），并同步更新 [docs/README.md](../../README.md) 全部交付物双向索引。
- **实际修改范围**：新增 `docs/plans/frontend-integration-prep/integration-plan.md`，更新 `decisions-needed.md`、`overview.md` 与 `docs/README.md`。严格遵守边界，未执行跨分支合并、未改动后端 worktree、未擅自提交或推送。
- **测试结论**：本批结束后复跑 `npm run check:spec`、`npm --prefix clients run check:static`、`npm --prefix clients run test:unit` 全绿确认工作区整体健康（连同第4/5批已验证的 `VPRD-001` 2/2、全量 432/432 双内核 E2E、`round2` 164 次双内核视觉复审、`bench:timeline` 与 `bench:workbench` 6/6 全绿）。
- **未完成与未验证项（单列登记）**：
  - `bench:soak`（5~8 分钟双内核长时内存浸泡）：`not-run`，已纳入整合方案 Step 5 合入前必跑门禁；
  - `NA-01`~`NA-03`（Windows/macOS/Linux 三平台真机原生 Tauri 壳、真实本地宿主附着与真实 Harness 实机闭环）：按本专项 Web Mock 边界不执行，已纳入整合方案 Step 5；
  - `ISS-010`（手写浮层统一收口）与 `RF-0`~`RF-5`（组件拆分、依赖清理、代码分割）：按授权边界仅规划不实施，留待整合合入 `main` 后分批立项。
- **专项收口状态**　准备阶段 8 批、10 项交付已落盘。后续决策以本页顶部的当前入口为准。
