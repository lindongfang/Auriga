# 前端重构方案

从 `4477b1b0` 的双框架阶段转到唯一的[Vue 工作台](../../architecture/frontend/overview.md)。[原型](../../prototypes/auriga_agent.html)用于视觉与交互对照，涉及行为变更时先核对[产品差异](differences.md)，通过 OpenSpec 明确取代关系。

本方案记录分阶段迁移与清退条件。[七批整合](../frontend-integration-prep/integration-plan.md)已完成。工作台行为见[长期规格](../../../openspec/specs/desktop-workbench/spec.md)，验收范围见[WP7 签收](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)。

**当前阶段**　按 [D-20](../frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs) 在 `integrate-vue-workbench` 内提前清退，Vue 为唯一生产入口。整合提交已通过 [#608](https://github.com/lindongfang/Auriga/pull/608) 合入主干，[发布验收](../product-release-acceptance/overview.md)单独跟踪。浏览器注入桥可以验证前端交互，不能证明真实桌面桥、节点、驱动或安装包的行为。实现与测试定位见[Vue 实现与验证入口](mapping.md#vue-实现与验证入口)。

## 重构目标与复用边界

交付目标是 Vue 3 成为桌面工作台唯一生产实现，彻底移除 SolidJS、Kobalte 和旧工作台专属代码。过渡期已结束，不保留运行时框架切换、兼容桥或长期备用入口。按 [D-19](../frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue) 从全新环境启用 Vue，无旧数据迁移或降级要求。

| 对象 | 迁移处理 |
|---|---|
| Tauri v2 宿主、生成的协议类型、`@auriga/contract-client` | 保留现有契约、传输、重连与时间线投影，核对新接线。工作区仍为两包 |
| 纯 TypeScript 逻辑 | 核对语义与测试后提取到目标模块。保留来源和用例关联，先解除旧框架、模块私有状态及全局副作用依赖 |
| 视图、组件、布局、导航、响应式绑定、样式与模拟环境 | 按 Vue 架构独立实现。禁止挂载旧组件、包装旧 Store 或整包复制旧样式。原型只提供视觉与交互参考 |
| 旧用例和产品行为 | 按[功能对照](mapping.md)逐项继承或明确取代。保留用户可观察的行为和安全断言，允许调整测试实现和选择器 |

## Desktop 工程迁移

按[桌面应用边界](../../architecture/frontend/overview.md#2-两包边界与目录)已单独归并桌面工程。以下保留当时的迁移范围与验收条件，当前 Vue 工作台沿用同一桌面工程。

1. 工作台位于 `clients/apps/desktop/`，原生壳位于其 `src-tauri/`。保留包名、二进制名称、应用标识和数据目录。
2. 同步更新 Cargo 与 npm 工作区、锁文件、Tauri 构建与资源路径、测试、打包脚本和持续集成配置。验证窗口权限、内容安全策略和附件来源校验不变。
   - 将 `clients/apps/desktop/src-tauri/**` 排除在 ESLint、TypeScript 的前端源码扫描和 Vite 的开发监听范围外。验证修改 Rust 文件或生成构建产物不会触发前端重复刷新，Tauri 自身的构建和监听仍然有效。
   - 检查[桌面集成测试](../../../clients/apps/desktop/src-tauri/tests/m3_desktop_shell.rs)、构建脚本和打包配置中的 `CARGO_MANIFEST_DIR`、`../../` 与逐级父目录定位。原生包到仓库根由两级变为四级，优先统一定位工作区根。分别从仓库根和应用目录验证资源、测试夹具及二进制路径。
3. 在 Windows、macOS、Linux 验证普通桌面不链接 Node、无头节点不引入图形库，显式进程内模式仍能构建。冷启动拉起、热启动附着，退出再打开后确认后台任务连续。用 Chromium 和 WebKit 复核工作台只建立一套连接与订阅。

若目录迁移失败，停止交付并检查路径与构建配置，保留用户数据。后续步骤见[三个模块的整合顺序](../backend-refactor/overview.md#三个模块的整合顺序)。

## 双入口期间的约束

过渡期列仅追溯 `4477b1b0:clients/apps/desktop/`。现行代码按[前端架构](../../architecture/frontend/overview.md#2-两包边界与目录)组织，由[统一 Vite 配置](../../../clients/apps/desktop/vite.config.ts)和[应用类型配置](../../../clients/apps/desktop/tsconfig.json)管理。

| 用途 | 过渡期 | 现行入口与构建 |
|---|---|---|
| 旧入口 | `index.html` → `src/app.tsx`，原脚本导出 `src/main.ts` | 清退源码、静态资源、专属控件与插件，不保留备用入口 |
| Vue 正式 | 独立候选输出 | [vue/index.html](../../../clients/apps/desktop/vue/index.html) → [vue/main.ts](../../../clients/apps/desktop/vue/main.ts)，默认输出 `dist/web/` 和同级来源记录 `dist/web-build.json` |
| Vue 预览 | 独立开发构建 | 同一 Vue 入口，仅预览构建替换为[合成数据桥](../../../clients/apps/desktop/preview/bridge.ts)，输出到 `dist/vue-preview/`，不进入生产图或安装包 |

Vue 生产和预览共享应用与纯协议包。生产不得反向引入预览、按参数切换实现、接入其他框架的插件或静态资源。用正反序构建、模块图和装包来源核实。

## 首批变更范围

首批只建立 Vue 工程基座。按[规格取代顺序](differences.md#规格取代顺序)隔离当时两种框架的入口、类型工程、样式和测试环境，保留了原生产职责。该阶段已由 D-20 结束，原验证结果仅供追溯。

现行检查覆盖实际用到的工具、组件与依赖，核对来源、许可、供应链和锁文件。Vue 模板与脚本用 `vue-tsc` 和 ESLint 检查，保留源码扫描、依赖及安全反例。按[生产与预览构建隔离](../../../testing/guides/vue-workbench.md#生产与预览构建隔离)复核挂载、交互、卸载与真实宿主边界。集成验收绑定干净的受测提交。

## 旧入口回归基线

2026-12-13 在 Windows 本机核对旧入口，仓库 HEAD 为 `1bba6602`，`clients/` 无源码差异，仓库另有未提交的文档与治理变更。`npm run check:web` 的静态检查、12 项边界测试、187 项单元测试和 Vite 构建通过。首次端到端测试因沙箱无法定位浏览器中断，使用本机匹配的浏览器单独重跑 `npm --prefix clients run test:e2e`，Chromium 与 WebKit 共 114 项通过。该记录只用于旧入口回归对照，未验证 Vue、三平台宿主或版本回退。

### 过渡期原有检查

原脚本检查限于旧源码及响应式框架，随框架专用测试一起移除。保留纯协议层与桌面分层、受控渲染、模板安全和可访问控件检查。

在实际 Vue 入口核验模板、普通脚本与样式。对照[Vue 工程门禁](../../architecture/frontend/coding.md#工程门禁与反例)，从[工作区脚本](../../../clients/package.json)、[ESLint 配置](../../../clients/eslint.config.mjs)、[源码边界与反例](../../../clients/tests/vue-boundaries.test.mjs)和[构建产物检查](../../../clients/tests/production-build.test.mjs)核对接线。工作区与持续集成的实跑结果仍按受测版本记录。

## 实施顺序

| 阶段 | 交付范围 | 进入下一阶段前的验证 |
|---|---|---|
| 1. 规则与工具链 | 按[首批变更范围](#首批变更范围)接通独立 Vue 预览、检查和 CI，同步仓库说明 | 双包隔离、模块单向导入、生产入口排除模拟代码，保留既有安全反例测试 |
| 2. 工作台骨架 | 建立窗口级 `backend` 和事件绑定，接入模拟传输，完成主题、基础控件、五区布局和浮层 | 验证通信接口、订阅释放及模型更新。同一视口与数据对照原型，覆盖三主题、平台安全区、断点两侧、拖拽、键盘及焦点 |
| 3. 真实会话闭环 | 装配宿主适配器，迁移会话导航、时间线、输入与审批 | 多节点同名会话隔离、重连续接、中文输入法、动态高度、历史锚点、附件释放和真实驱动零覆写 |
| 4. 协作与设置 | 文件、任务、子代理、设置、命令中心及可用统计 | 验证来源返回、大文件分段、权限降级、外部预览和数据缺失状态 |
| 5. 入口切换 | 以 Vue 替换正式入口，按[清退验收](#旧前端清退验收)移除全部旧前端及其专属依赖 | 对照原有预览和回归覆盖，完成 Chromium、WebKit 和三平台宿主验证，分别记录性能、安全、独立验收及未执行项 |

单个生产窗口只创建一套连接、订阅、快捷键和关闭守护。逐项核对[现行测试](../../../clients/tests)及[长期验收用例](../../../testing/suites/desktop-workbench/tests.md)。改动的行为和编号由[归档用例](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md)覆盖。步骤完成不能代替验收通过。

## 功能迁移与入口切换

阶段 1 以[功能迁移对照表](mapping.md)建立基线，各阶段按功能更新规格、测试和证据。阶段 2 先验证导航与资源释放，阶段 3 接入真实时间线前完成[性能验收](../../../testing/guides/vue-workbench.md#性能验收场景)中的投影验证。整合放行前逐项核销保留、重写、调整和废弃项，补齐共享路径的必要回归及 Vue 同版重开验证。产品差异未确认或缺少必要证据时不得放行。

## 偏好恢复验收

依据 [ADR-0047](../../architecture/decisions.md#adr-0047-桌面界面偏好由前端本地保存) 和 [D-19](../frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue)，直接在全新 Vue 环境操作。用[偏好单元测试](../../../clients/tests/unit/vue-preferences.test.ts)、[双内核测试](../../../clients/tests/e2e/vue-preferences.spec.ts)和同版实窗分别取证。

| 本机偏好 | 首次使用与同版重开 |
|---|---|
| 阅读宽度 | 初始默认，用户调整后可恢复，临时缩窗不覆盖 |
| 侧栏视图 | 层级树或状态优先级随显式设置保存，临时归档箱不覆盖普通视图 |
| 最近工作目录 | 只有当前连接成功创建的本机目录可保存，重开不恢复远程路径。远程目录只在各自有效连接的内存中使用 |

覆盖空存储、仅有旧入口键、当前值损坏、重复启动、迟到结果和读写失败。核对本机和两个远程节点，禁止访问旧入口记录。初始化和恢复不写回、不提交配置、不向宿主或远端请求偏好。不能把保存失败显示为成功。

## 原型与组件映射

工作台组合左右导航轨，任务由协作区展示。全局用量没有完整账本，不能汇总已加载的轮次或线程样本来补齐。

| 原型区域 | 装配位置 | 数据或操作来源 |
|---|---|---|
| `zone-rail` | [SessionWorkspace](../../../clients/apps/desktop/vue/shell/SessionWorkspace.vue) 与 [NodeSwitcher](../../../clients/apps/desktop/vue/shell/NodeSwitcher.vue) | 导航位置、节点连接摘要、待处理计数 |
| `zone-sidebar` | [侧栏](../../../clients/apps/desktop/vue/shell/sidebar.ts)与[会话功能](../../../clients/apps/desktop/vue/features/sessions/) | 节点和会话索引、筛选、按需加载的外部会话 |
| `zone-chat` | [时间线](../../../clients/apps/desktop/vue/features/timeline/)与[输入区](../../../clients/apps/desktop/vue/features/conversation/composer/) | 当前会话、待审批事项、草稿与能力 |
| `zone-stage` | [SessionStage](../../../clients/apps/desktop/vue/features/stage/SessionStage.vue) | 文件、审阅、任务、子代理和原始载荷检查 |
| `zone-right-rail` | [五区布局](../../../clients/apps/desktop/vue/shell/layout/WorkbenchLayout.vue)与工作台 | 切换协作区 |
| `zone-usage` | [设置中心](../../../clients/apps/desktop/vue/features/settings/SettingsCenter.vue) | 仅展示可核实的范围，缺少全局数据时提示不可用 |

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

按 [D-13 至 D-21](../frontend-integration-prep/decisions-needed.md) 执行。NPKG-Q01 按 Windows 系统限制处理，核拒绝提示、保稿和不重发。VI-040 的满环回放、VI-041 的历史详情仍须通过[原例及组合复验](../frontend-integration-prep/backend-blockers.md)。[前端整合验收](../frontend-integration-prep/integration-plan.md#前端整合验收)以第 6 批唯一入口为准，保留第 5 批原始记录。先按 D-20 实施清退，放行前仍须逐项确认行为覆盖、同版重开、两道门禁与问题复核。清退后从干净检出重新安装、构建与验收。按[清退验证方法](../../../testing/guides/vue-workbench.md#旧前端清退与首次使用)记录结果。

- **代码与入口**。生产只启动 Vue，移除旧组件、样式、状态装配、模拟传输、预览参数、临时目录和兼容分支。无旧入口可达路径。
- **依赖与产物**。包清单、锁文件和实际依赖树无旧框架专属依赖。删除旧 JSX、插件、类型配置和临时构建脚本。检查 HTML、静态与异步分块及 Tauri 打包目录，排除旧框架、旧实现和开发模拟模块。
- **验收与数据**。所有有效行为均有新入口证据，废弃项有生效的取代依据和不可达验证。完成偏好恢复、双内核、Windows 实壳与双进程、三平台适用编译和静态检查、制品与同版重开、安全、性能对照、下行与缓存保护及独立验收。按[产品发布计划](../product-release-acceptance/overview.md)逐项保留发布前的原生平台、驱动与安装等实测责任。失败、受阻与未执行项不得记为通过。
- **工程与文档**。同步长期规格、测试、CI、工作区说明、Agent 与审查规则。核查旧路径相关的 UI 验收指南、缺陷模板、技能示例及密钥扫描例外。移除失效例外，不扩大豁免范围。历史 ADR 和归档变更保留当时的技术背景。

## 专项结束条件

入口切换与清退验收完成后，将长期约束、行为变更与验证证据分别归入架构、规格和测试，将所有仍在使用的索引、审查与开发入口改指长期依据，核对引用后清理本目录。
