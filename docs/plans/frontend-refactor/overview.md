# 前端重构方案

从[现有 SolidJS 入口](../../../clients/apps/desktop/src/workbench/DesktopWorkbenchApp.tsx)迁入[Vue 工作台](../../architecture/frontend/overview.md)。[原型](../../prototypes/auriga_agent.html)用于视觉与交互对照，涉及行为变更时先核对[产品差异](differences.md)，通过 OpenSpec 明确取代关系。

本方案记录分阶段迁移与清退条件。当前整合依[七批方案](../frontend-integration-prep/integration-plan.md)推进，候选行为和实施状态分别查[增量规格](../../../openspec/changes/integrate-vue-workbench/specs/desktop-workbench/spec.md)和[执行记录](../../../openspec/changes/integrate-vue-workbench/plan.md)。

**当前阶段**　`integrate-vue-workbench` 已将 Vue 源码接入独立候选构建，普通桌面和默认安装包继续使用旧生产入口。切换取决于下列整合验收与独立门禁，实机发布欠项另行跟踪。浏览器注入桥可以验证前端交互，不能证明真实桌面桥、节点、驱动或安装包的行为。实现与测试定位见[候选实现与验证入口](mapping.md#候选实现与验证入口)。

## 重构目标与复用边界

交付目标是 Vue 3 成为桌面工作台唯一生产实现，彻底移除 SolidJS、Kobalte 和旧工作台专属代码。旧入口只在过渡期承担生产服务、行为对照和回归验证，不保留运行时框架切换、兼容桥或长期备用入口。切换后的回退使用经过验证的旧版本。

| 对象 | 迁移处理 |
|---|---|
| Tauri v2 宿主、生成的协议类型、`@auriga/contract-client` | 保留现有契约、传输、重连与时间线投影，核对新接线。工作区仍为两包 |
| 纯 TypeScript 逻辑 | 核对语义与测试后提取到目标模块。保留来源和用例关联，先解除旧框架、模块私有状态及全局副作用依赖 |
| 视图、组件、布局、导航、响应式绑定、样式与模拟环境 | 按 Vue 架构独立实现。禁止挂载旧组件、包装旧 Store 或整包复制旧样式。原型只提供视觉与交互参考 |
| 旧用例和产品行为 | 按[功能对照](mapping.md)逐项继承或明确取代。保留用户可观察的行为和安全断言，允许调整测试实现和选择器 |

## Desktop 工程迁移

按[桌面应用边界](../../architecture/frontend/overview.md#2-两包边界与目录)已单独归并桌面工程。以下保留当时的迁移范围与验收条件，当前候选复用同一桌面工程。

1. 工作台位于 `clients/apps/desktop/`，原生壳位于其 `src-tauri/`。保留包名、二进制名称、应用标识和数据目录。
2. 同步更新 Cargo 与 npm 工作区、锁文件、Tauri 构建与资源路径、测试、打包脚本和持续集成配置。验证窗口权限、内容安全策略和附件来源校验不变。
   - 将 `clients/apps/desktop/src-tauri/**` 排除在 ESLint、TypeScript 的前端源码扫描和 Vite 的开发监听范围外。验证修改 Rust 文件或生成构建产物不会触发前端重复刷新，Tauri 自身的构建和监听仍然有效。
   - 检查[桌面集成测试](../../../clients/apps/desktop/src-tauri/tests/m3_desktop_shell.rs)、构建脚本和打包配置中的 `CARGO_MANIFEST_DIR`、`../../` 与逐级父目录定位。原生包到仓库根由两级变为四级，优先统一定位工作区根。分别从仓库根和应用目录验证资源、测试夹具及二进制路径。
3. 在 Windows、macOS、Linux 验证普通桌面不链接 Node、无头节点不引入图形库，显式进程内模式仍能构建。冷启动拉起、热启动附着，退出再打开后确认后台任务连续。用 Chromium 和 WebKit 复核工作台只建立一套连接与订阅。

若目录迁移失败，成组回退路径和构建配置，保留用户数据与原入口。后续步骤见[三个模块的整合顺序](../backend-refactor/overview.md#三个模块的整合顺序)。

## 双入口期间的约束

在 `clients/apps/desktop/` 内隔离建设。原方案预留的 `vue.html`、`vue/dev/` 现由 [Vue 构建配置](../../../clients/apps/desktop/vite.vue.config.ts)选择预览适配器。下表区分当前路径与正式切换后的目标，最终目录见[前端架构](../../architecture/frontend/overview.md#2-两包边界与目录)。

| 用途 | 过渡期 | 正式切换后 |
|---|---|---|
| 旧生产 | [index.html](../../../clients/apps/desktop/index.html) → `src/app.tsx` → `dist/web/`。现有 `src/main.ts` 仍用于旧模块导出 | `index.html` → `src/main.ts` → `App.vue`，统一采用 Vue |
| Vue 候选 | [vue/index.html](../../../clients/apps/desktop/vue/index.html) → `vue/main.ts` → `dist/vue-candidate/`。装配桌面桥，供隔离候选验证 | 旧源码退役后将 Vue 源码根归位到 `src/`，清除临时别名与过渡目录 |
| Vue 预览 | 共用 Vue 入口，仅预览构建将指定的 Tauri 模块替换为[合成数据桥](../../../clients/apps/desktop/preview/bridge.ts)，输出到 `dist/vue-preview/` | 移除过渡入口。仍需的开发预览从 `src/dev/` 独立构建，不进入生产依赖图与安装包 |

Vue 与旧工作台之间禁止直接导入、转导出、别名绕行或动态加载。两套入口可各自使用协议内核。在每次构建中只加载本入口的框架插件、样式和运行时。旧生产构建中的存量预览按现行规格维护，不向其中接入 Vue 模拟传输。

## 首批变更范围

首批只解决 Vue 工程基座，按[仓库流程](../../../openspec/config.yaml)准备变更制品与编码前审查。将[规格取代顺序](differences.md#规格取代顺序)中的首批要求写入对应增量，保留旧入口的生产职责。此阶段不改变用户默认主题、布局、快捷键、宿主接口或持久化行为。

1. 核对工具链兼容性、许可证、供应链和锁文件。先引入编译、类型检查、组件测试与基础样式所需依赖。组件源码及其依赖按实际使用引入，核对来源与许可，不预装全部控件。
2. 隔离 Vite 入口、TypeScript 工程、框架插件、样式入口和测试环境。保留既有 SolidJS 检查。Vue 模板与脚本通过 `vue-tsc` 和 ESLint 检查，补齐源码扫描、依赖及安全反例。
3. 用最小 Vue 预览验证组件挂载、样式、交互与卸载，无真实宿主副作用。接入工作区和 CI，核对生产产物与预览产物隔离。验收按[双入口验证](../../../testing/guides/vue-workbench.md#双入口与构建隔离)执行。
4. 开工前记录旧入口受测版本与工作区差异，固定可回退的构建和数据兼容条件。集成验收绑定实际受测提交，不能用之前的本地结果代签。

## 旧入口回归基线

2026-12-13 在 Windows 本机核对旧入口，仓库 HEAD 为 `1bba6602`，`clients/` 无源码差异，仓库另有未提交的文档与治理变更。`npm run check:web` 的静态检查、12 项边界测试、187 项单元测试和 Vite 构建通过。首次端到端测试因沙箱无法定位浏览器中断，使用本机匹配的浏览器单独重跑 `npm --prefix clients run test:e2e`，Chromium 与 WebKit 共 114 项通过。该记录只用于旧入口回归对照，未验证 Vue、三平台宿主或版本回退。

### 过渡期原有检查

**静态防误用与内部单向分层门禁**：源码门禁与 `eslint-plugin-solid` 强制校验 `src/styles/ → src/components/timeline/ → src/workbench/` 单向导入，并将 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml` 设为错误级阻断。 现有 `createStore` 细粒度更新和 Kobalte 控件在旧入口退役前继续维护。

旧基线的源码扫描和 ESLint 尚未覆盖 Vue 单文件组件。整合期保留 SolidJS 原检查，按入口隔离框架规则。对照[Vue 工程门禁](../../architecture/frontend/coding.md#工程门禁与反例)，从[工作区脚本](../../../clients/package.json)、[ESLint 配置](../../../clients/eslint.config.mjs)、[源码边界与反例](../../../clients/tests/vue-boundaries.test.mjs)和[构建产物检查](../../../clients/tests/production-build.test.mjs)核对接线。工作区与持续集成的实跑结果仍按受测版本记录。

## 实施顺序

| 阶段 | 交付范围 | 进入下一阶段前的验证 |
|---|---|---|
| 1. 规则与工具链 | 按[首批变更范围](#首批变更范围)接通独立 Vue 预览、检查和 CI，同步仓库说明 | 双包隔离、模块单向导入、生产入口排除模拟代码，保留既有安全反例测试 |
| 2. 工作台骨架 | 建立窗口级 `backend` 和事件绑定，接入模拟传输，完成主题、基础控件、五区布局和浮层 | 验证通信接口、订阅释放及模型更新。同一视口与数据对照原型，覆盖三主题、平台安全区、断点两侧、拖拽、键盘及焦点 |
| 3. 真实会话闭环 | 装配宿主适配器，迁移会话导航、时间线、输入与审批 | 多节点同名会话隔离、重连续接、中文输入法、动态高度、历史锚点、附件释放和真实驱动零覆写 |
| 4. 协作与设置 | 文件、任务、子代理、设置、命令中心及可用统计 | 验证来源返回、大文件分段、权限降级、外部预览和数据缺失状态 |
| 5. 入口切换 | 以 Vue 替换正式入口，按[清退验收](#旧前端清退验收)移除全部旧前端及其专属依赖 | 对照原有预览和回归覆盖，完成 Chromium、WebKit 和三平台宿主验证，分别记录性能、安全、独立验收及未执行项 |

迁移期间使用独立预览入口。真实接入后、正式切换前，另行构建不含模拟模块的 Vue 候选产物，在隔离环境验证真实宿主。候选产物与预览产物分目录，不覆盖旧生产目录。单个生产窗口只创建一套连接、订阅、快捷键和关闭守护。视图切换前核对[既有测试](../../../clients/tests)及[长期验收用例](../../../testing/suites/desktop-workbench/tests.md)，保留可回退的旧入口直到新入口满足验收。阶段顺序是实施建议，不代表已通过相应门禁。

## 功能迁移与入口切换

阶段 1 以[功能迁移对照表](mapping.md)建立基线，各阶段按功能更新规格、测试和证据。阶段 2 先验证导航与资源释放，阶段 3 接入真实时间线前完成[性能验收](../../../testing/guides/vue-workbench.md#性能验收场景)中的投影验证。正式切换前逐项核销保留、重写、调整和废弃项，补齐新旧入口共用的回归及回退验证。产品差异未确认或缺少必要证据时保留旧入口。

## 偏好迁移验收

切换正式入口前，核对[旧入口](../../../clients/apps/desktop/src/workbench/DesktopWorkbenchApp.tsx#L279)的三类本地数据。以下测试用于确认原有行为，偏好归属见 [ADR-0047](../../architecture/decisions.md#adr-0047-桌面界面偏好由前端本地保存)，重启与版本回退另行验证。

| 已有数据 | 迁移检查 |
|---|---|
| [阅读宽度](../../../clients/tests/unit/workbench-settings-command.test.ts#L672) | 恢复有效宽度，临时缩窗后再放大仍保留原选择 |
| [侧栏视图](../../../clients/tests/unit/workbench-sidebar-modals.test.ts#L463) | 保留层级树或状态优先级偏好，临时进入归档箱不覆盖常用视图 |
| [各节点最近工作目录](../../../clients/tests/unit/workbench-ops-inspector.test.ts#L162) | 按[节点间的数据边界](../../architecture/overview.md#节点间的数据边界)，仅迁移可确认属于本机的目录。远程目录只在内存中按节点隔离，不同步偏好记录 |

[旧入口建会话后](../../../clients/apps/desktop/src/workbench/DesktopWorkbenchApp.tsx#L1617)仍将各节点路径写入 `localStorage`。验收时用本机与两个远程节点分别建会话，检查Vue 新写入的浏览器存储无远程路径，宿主无偏好请求。重启后只恢复本机目录。旧记录中远程及归属不明的路径不得导入，保留旧键以供回退。

覆盖首次迁移、重复启动、旧值损坏、读取迟到和保存失败。验证已确认的新值不会被旧数据再次覆盖，未保存的修改不显示为成功。检查恢复过程没有触发偏好回写、会话配置更新或远程偏好请求。

## 原型与组件映射

以下保留原型的目标分工。候选当前由工作台组合左右导航轨，任务由协作区展示。全局用量没有对应的完整账本，不能通过汇总已加载的轮次或线程样本补齐。

| 原型区域 | 装配位置 | 数据或操作来源 |
|---|---|---|
| `zone-rail` | `shell/layout/ActivityRail` | 导航位置、节点连接摘要、待处理计数 |
| `zone-sidebar` | `features/sidebar` | 节点和会话索引、筛选、按需加载的外部会话 |
| `zone-chat` | `features/conversation` 组合 `timeline` 和 `composer` | 当前会话、待审批事项、草稿与能力 |
| `zone-stage` | `features/stage` 组合文件、审阅、任务、子代理和原始载荷检查器 | 导航位置、工作区数据和时间线派生结果 |
| `zone-right-rail` | `shell/layout/RightRail` | 通过导航操作切换协作区 |
| `zone-usage` | `features/usage` | 独立主视图，按真实可用统计范围展示 |

## 框架对照实验

2026-12-12 在基线 `dc6388c1` 的 Windows 本机使用 Vite 生产构建和 Playwright 无头浏览器，视口 1440 × 900。两版共享简化五区布局、原型 CSS 和固定行高的列表窗口。每种组合交替执行 4 轮，下表为每轮 P95 的中位数。P95 表示该轮 95% 的样本不超过该值，单位为毫秒。

| 内核 | 框架 | 帧间隔 | 输入事件到下一动画帧回调 | 会话与列表切换到读取布局 |
|---|---|---:|---:|---:|
| Chromium | Vue 3 | 16.75 | 14.95 | 1.45 |
| Chromium | SolidJS | 16.70 | 15.60 | 1.30 |
| WebKit | Vue 3 | 17 | 15 | 3.5 |
| WebKit | SolidJS | 17 | 15 | 3 |

每轮 5 秒，20 个会话各有 1 万条历史记录，每个会话每秒生成 100 个字符增量，允许同批提交。核对最终正文、输入焦点、5 万条文件列表和 1 万行预生成差异的末尾。Vue 与 SolidJS 样例的 gzip 脚本分别约 28 KB 和 6 KB。两者在稳定交互上的差距很小，选择 Vue 主要基于维护与协作取舍。

WebKit 启动阶段出现约 2.7 秒的动画帧等待，无框架对照页也有相近停顿。表中单独剔除了启动阶段。结果不涵盖实际 Tauri 启动、中文输入法组合、动态高度 Markdown、真实差异计算或 macOS/Linux 真机。两版样例截图一致只说明输入画面可比。原始数据与脚本位于本机忽略目录 `testing/runs/ui-stack-probe/`，未随仓库分发。

## 旧前端清退验收

按 [D-13 至 D-18](../frontend-integration-prep/decisions-needed.md) 执行。NPKG-Q01 的超长工作目录发送与原条件恢复、VI-040 的满环回放、VI-041 的历史详情在[专项修复和原例复验](../frontend-integration-prep/backend-blockers.md)通过前均阻断切换。[前端整合验收](../frontend-integration-prep/integration-plan.md#前端整合验收)覆盖第 5 批候选和第 6 批唯一入口。候选同版必验项、两道门禁及问题复核全部通过后，按变更流程启动唯一入口实施。正式切换前逐项确认行为覆盖和版本回退可行。清退后从干净检出重新安装、构建与验收。按[清退验证方法](../../../testing/guides/vue-workbench.md#旧前端清退与版本回退)记录结果。

- **代码与入口**。生产只启动 Vue，移除旧组件、样式、状态装配、模拟传输、预览参数、临时目录和兼容分支。无旧入口可达路径。
- **依赖与产物**。包清单、锁文件和实际依赖树无旧框架专属依赖。删除旧 JSX、插件、类型配置和临时构建脚本。检查 HTML、静态与异步分块及 Tauri 打包目录，排除旧框架、旧实现和开发模拟模块。
- **验收与数据**。所有有效行为均有新入口证据，废弃项有生效的取代依据和不可达验证。完成偏好迁移、双内核、Windows 实壳与双进程、三平台适用编译和静态检查、制品与数据往返、安全、性能对照、下行与缓存保护及独立验收。按[产品发布计划](../product-release-acceptance/overview.md)逐项保留发布前的原生平台、驱动与安装等实测责任。失败、受阻与未执行项不得记为通过。
- **工程与文档**。同步长期规格、测试、CI、工作区说明、Agent 与审查规则。核查旧路径相关的 UI 验收指南、缺陷模板、技能示例及密钥扫描例外。移除失效例外，不扩大豁免范围。历史 ADR 和归档变更保留当时的技术背景。

## 专项结束条件

入口切换与回退验收完成后，将长期约束、行为变更与验证证据分别归入架构、规格和测试，将所有仍在使用的索引、审查与开发入口改指长期依据，核对引用后清理本目录。
