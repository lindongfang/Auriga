# 第 6 批切换与清退清单

**Vue 已是唯一生产工作台。** 过渡期清点始于 `1d4cb13e`，经 `6301e103` 和 `4477b1b0` 核对。以下盘点保留旧文件的位置、断言与清理依据，执行状态见[WP7 签收](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)。[后端专项](backend-blockers.md)保留修前判词。按 [整合验收](integration-plan.md#前端整合验收)核实 D-17、D-18 的组合复验及 D-21 的拒绝提示，NPKG-Q01 不再要求后端修复。以清退后的干净提交核对实际文件、锁、端口、命令、制品、逐例证据和独立门禁。

`b91ec869` 移除了旧桌面源码 124 件、入口及静态资源 2 件、专属单元测试 22 件、浏览器测试 12 件，另合并 5 份工程配置。客户端锁从 384 条减至 311 条。`1c8a41cd` 清除最后一个旧显示样例与候选组包方式，普通程序只接收 Vue 正式资源。40 份双内核脚本之外的 `dreg-composer.json` 由 Vue 和 Rust 共享。保留旧版本定位及禁止重新引入的反例。以下历史清点以各段注明的版本为准。

## 先核对行为

先按[原生产及候选对照](../frontend-refactor/mapping.md#原生产及候选对照)及[七项补充](../frontend-refactor/mapping.md#原套件中未单列映射的七个定义)逐条核销 56 个定义，再按[Vue 源用例去向](../frontend-refactor/mapping.md#vue-源用例去向)和[整合用例](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md)核对新增语义。每条保留旧编号、用户动作、可观察结果、适用的反例、替代依据和同版证据。只覆盖页面或截图，不能判定实收、无副作用或数据一致性。

| 用户动作 | 整合放行前需在唯一入口重新证明的结果 |
| --- | --- |
| 启动、切换节点、管理连接、重新附着 | 本机优先与离线管理、手动选择、主次窗口、授权范围不串用，断线不自动换节点 |
| 阅读长会话、切换分支、断流恢复、打开详情 | 按会话定序，未读与锚点稳定，稀疏轮号合法，缺口和读取失败可见。VI-040、041 必须由真实节点和展示库验证 |
| 输入、粘贴附件、排队、停止、审批与回答 | 身份和草稿分离，原始字节与实收一致，未知结果不重发。旧预热及转向不能经快捷键、命令或配置复活 |
| 切换驱动、模式、目录与权限 | 原生流程零隐式覆写，能力按节点与会话隔离，零额外启动。超长工作目录须通过 BR-05 原例 |
| 阅读代码、文件、Markdown、协作与审阅 | 结构化安全渲染、窄屏逐层返回、协作区上限和默认宽度、键盘焦点、外部打开边界和文件受限状态 |
| 主题、窗口、偏好与重开 | 保留主题标识和旧名称检索。确认从空白环境启用 Vue，三项偏好仅访问当前键，另用专用副本验证恢复 |

**逐项核对结果。** `6301e103` 上，[原工作台套件](../../../testing/suites/desktop-workbench/tests.md)对应长期规格的 37 项需求、54 个场景。按场景名及原编号配对，54 行均唯一匹配，涉及 49 个定义。补入单列的 7 个后共 52 个 WKBN 和 4 个 WHS，不按尾号推算。原 R1 涉及 30 个通过、2 个失败（WKBN-006、050）、24 个未完整执行。保留安全渲染、输入焦点、自定义驱动实收及工程断言，不能用清理旧测试消除失败。

按编号及系列展开，能定位 105 个现行整合定义。其余 45 个另查整合用例，其中 37 个涉及入口、工作台或租约，另有 VMSG 3 个、VSET 3 个、VPREF 2 个。下表的 22 个旧单测文件和 12 个旧浏览器测试文件各出现一次，直接指向 33 个 Vue 单测、37 个 Vue 浏览器测试文件。其余 12 个 Vue 单测和 3 个 Vue 浏览器测试文件仍保留。以上是定位关系，不能据此声称行为等价。逐行结果见本机开发底稿 `cutover-map-6301e103.json`，摘要前 16 位 `4b341cb27aedea2e`。

## 工程盘点

以 `git ls-files` 查受控文件，在干净副本用 `npm ci --prefix clients`、`npm --prefix clients ls --all` 和 `npm --prefix clients explain <包名>` 核对实际树。对照两份包清单、锁文件及[构建检查](../../../clients/tests/production-build.test.mjs)。本机开发底稿在 `testing/runs/integrate-vue-workbench/resume-3e6a/inventory-2.{mjs,json}`。同一脚本对 `6301e103` 重查的 `inventory-6301e103.json` 摘要前 16 位为 `91d4fcee743bc044`。新增 [FocusLoop.vue](../../../clients/apps/desktop/vue/ui/FocusLoop.vue) 使用已有 `reka-ui`。旧入口、依赖、两类测试文件归属、端口引用计数和 CI 未变。

- 在 `6301e103:clients/apps/desktop/` 下，旧 `index.html`、`public/favicon.svg`、`src/`（124 个，71 TSX、46 TS、7 CSS）及其入口、状态、样式、模拟传输和专属插件均需核销。按实际引用检查 `src/main.ts` 的导出及调用方。候选 `vue/` 130 个（46 Vue、81 TS、1 HTML、2 CSS）。单独隔离 `preview/bridge.ts`，禁止进入正式依赖图。
- 保留共享 `code/{density,diff-engine}.ts`、`markdown/{parser,highlight}.ts`、`clients/packages/contract-client/` 的实际调用及协议测试。桌面壳与传输、节点的责任和授权边界不变。
- 旧工作台直接依赖 `@kobalte/core` 0.13.15、`solid-js` 1.9.20，工作区开发依赖 `vite-plugin-solid` 2.11.17、`eslint-plugin-solid` 0.20.1。九类旧包还包括 Kobalte 同域包、`@solid-primitives/*`、`babel-preset-solid`、`solid-refresh`、`solid-presence`、`solid-prevent-scroll`，按构建检查的匹配口径共 20 项。
- 静态模拟撤掉四条直接边后，锁中可达项 384 → 311。73 个待查项含间接依赖和可选包，实际清退应由 npm 重算锁并逐项解释差异。共享的 `@floating-ui/dom`、`@internationalized/number`、`@babel/parser`、`@babel/types` 以及仍有引用的样式工具须查来源。复核许可证和前端依赖准入。禁止按名字批量删除。

**Vue 独立性核对。** 在 `6301e103` 的干净导出中，按 Git 对象核对 141 个文件。自 [vue/index.html](../../../clients/apps/desktop/vue/index.html) 出发，按别名、相对导入、再导出和类型引用可达 129 个 Vue 目录文件、4 个代码及 Markdown 模块、7 个协议客户端模块。剩余的 [ui/dom.ts](../../../clients/apps/desktop/vue/ui/dom.ts) 为 Vue 扩充 HTML 属性类型，当时由 `tsconfig.vue.json` 直接纳入，现由[应用类型配置](../../../clients/apps/desktop/tsconfig.json)覆盖。样式只在 Vue 内取材。共核对 528 处引入，未发现指向旧源码、Solid 包或预览桥的边。本机记录为 `cutover-closure.cjs` 与 `cutover-closure-6301e103.json`，结果摘要前 16 位 `50b5085b526f44d6`。包含类型的源码引用数不能推定运行时打包大小，实际模块与资源仍按构建检查核实。

## 测试文件去向

下表原文件以 `4477b1b0` 为准。U 为 `clients/tests/unit/<名字>.test.ts`，E 为 `clients/tests/e2e/<名字>.spec.ts`。右列文件统一补 `vue-` 前缀。列出的是对照入口。只有用户结果、失败路径和权限不变量均已验证，才能替换旧渲染及装配断言。

| 旧 U（22 个） | 旧 E（12 个） | Vue 复核入口及需保留的行为 |
| --- | --- | --- |
| code-diff-engine、markdown-renderer | markdown-table | U code-diff-engine、markdown-renderer，E files、table、timeline。差异行、长表、转义与复制 |
| components-model、timeline-cards-and-density、timeline-helpers、conversation-canvas | conversation-timeline、wkbn-004 | U cards、density-contract、reading-positions、timeline，E density-timing、tools、agents、gates、context。卡片、流式、定位和授权命中 |
| external-preview | — | U/E external。允许列表、拒绝与宿主实收 |
| workbench-blob-text-loader、workbench-inspector-model | workbench-inspector | U/E files、workspace-lists、references、stage。取消、边界与换代 |
| workbench-composer | workbench-composer | U attachments、receipts、prompts，E config、native-options、dreg、input-boundary。粘贴、发送与失败保稿 |
| workbench-session-recovery | workbench-session-recovery | U context、history-chain、history-detail-refill，E session-recovery、history-detail。重连、游标及详情 |
| workbench-session-review | workbench-session-review | U/E review、commands。审阅、跳转与只读限制 |
| workbench-settings-command、storage-helpers | workbench-settings-command | U/E system、settings、drivers、nodes、gateway、preferences。旧键不访问、敏感信息隔离 |
| workbench-sidebar-modals | workbench-sidebar | U/E sidebar、management、fork、folders。键盘、筛选、分叉和错误 |
| workbench-shell-foundation | workbench-shell、desktop-smoke | U/E appearance、layout-width，E production、layout-regressions。启动、主题、尺寸与首开 |
| workbench-store、workbench-multinode、workbench-ops-inspector、workbench-smoke、workbench-tauri-transport | desktop-workbench | U directory-remote、authorization、receipts，E directory、lifecycle、management。多节点隔离与真桥接线 |
| workbench-showcase-mock | — | E preview、production。隔离预览，旧参数不可进入生产 |

原 72 个单测文件中另有 45 个 Vue、4 个保留的共享文件（`contract-client-transport`、`history-wire`、`multinode-client`、`timeline-index`）和 1 个混合文件 `contract-client-timeline-recovery`。混合文件保留共享部分，末四例 IMB-QA-02、IMB-QA-03、IMB-TECH-02、IMB-QA-04 在[同文件](../../../clients/tests/unit/contract-client-timeline-recovery.test.ts)改验共享索引，按[测试边界](../frontend-refactor/mapping.md#清退前的测试边界)拆分核对。52 个 E2E 文件中另有 40 个 Vue。共享 `dreg-composer.json` 仍由 Rust `acp_subscriptions.rs` 引用，`display-boundary.ts` 仍有用例消费，不能按目录移除。保留真实宿主 `clients/tests/host/`，区分合成驱动实收与真实厂商运行。

### 混合文件的四项替代证据

`6301e103` 在隔离导出中只加载 Vue 使用的共享客户端，核对 7 份源码和 7 份编译模块。开发检查 `cutover-index-6301.mjs` 的 4 组均通过，`cutover-index-6301e103.json` 摘要前 16 位 `4a163367395a06ae`。下列现有检查证明相邻行为。现行回归须在共享索引中覆盖以下四项，保留共享文件其他用例。主子翻页的实际请求、失效及渲染仍由 Vue 和宿主联调覆盖。

| 原用例 | 转移到共享索引的断言 | 对应检查 |
| --- | --- | --- |
| IMB-QA-02 | 同名行交错追加、旧历史页再到达后，两锚点的正文和末事件序号均正确 | CTI-001、VTLM-006 |
| IMB-QA-03 | 主子续读位置互不覆盖，局部刷新不清标记，切回轮号 0 只清相应域续读标记 | IVW-008、VAGT-001 |
| IMB-TECH-02 | 主子域预览追加只换修订，未知总字节数为空，完整替换后才清正文引用 | DQA-02、TSREF-008 实际宿主追加与替换 |
| IMB-QA-04 | 换代后清空旧子域，迟到的两域旧页和旧代重读均不能复活数据 | CTI-002、VTLM-005 |

## 删除旧目录前要迁走的调用

以下按 `6301e103` 的实际引用定位。本次变更应先让替代断言覆盖同一用户行为，再删除专属代码。没有任何一项需要导入旧偏好或保留第二个前端。

| 过渡期调用 | 清退时的处理与验证 |
| --- | --- |
| `clients/tsconfig.json`、桌面 `tsconfig.json`、`tsconfig.app.json` 和 `clients/eslint.config.mjs` | 解除旧工程引用和 JSX 配置。保留协议包构建、`vue-tsc` 严格模板、共享代码、预览和测试检查。用故意破坏的模板与普通脚本确认检查仍会失败。 |
| [工作区边界检查](../../../clients/tests/workspace-boundaries.test.mjs)原先导入旧 `dist/main.js` | 保留协议版本、帧长、整数上限及旁路协议断言。用 [blob.ts](../../../clients/apps/desktop/vue/backend/blob.ts) 和 [vue-files.test.ts](../../../clients/tests/unit/vue-files.test.ts) 核三平台地址，`vue-directory-remote.test.ts` 和 `vue-settings.test.ts` 核壳实报平台。首帧由 [attached_pipe.rs](../../../clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs) 和 [blob_read.rs](../../../clients/apps/desktop/src-tauri/src/blob_read.rs) 发送，验证真实 `LocalWorkbench` 握手，避免为旧导出重造握手。 |
| [凭据隔离检查](../../../crates/node/tests/agy_acp_guardrails.rs) 的 `assert_zero_credential_touch_in_production_src` | `6301e103` 要求旧入口且未扫描 `.vue`。按 EX-17 核实 Vue 入口、单文件组件、共享及原生模块，缺失入口、组件漏扫与命中禁止项都须有反例。过渡期对 141 件文件的开发检查仅覆盖两条禁用字面量，不代替正式门禁。 |
| [分层扫描](../../../clients/tests/support/source-scan.mjs) 与 [历史扫描配置](../../../.gitleaks.toml) | 更新旧分层和演示文件识别，保留真实生产组件不被误略的负例。WKBN-017 的固定路径合成样本仍在历史中，须核对全历史结果，不可把旧例外改成 Vue 目录通配。 |
| [Windows 选包与嵌入核对](../../../testing/ci/windows/workbench.mjs)、`build-pair.mjs` 和 `package.mjs` | 在默认构建核对唯一入口、混装、Cargo 依赖文件、来源记录和实际嵌入字节。保留错网页、错目录、缺资源、旧标识和摘要不一致的拒绝。同步调整 `workbench.test.mjs` 和观察版构建器。原生配置仍指向 `../dist/web`。 |
| `testing/ci/windows/` 的 `workbench-controls.ps1`、`desktop-model.ps1`、`workbench-window-tests.ps1` 和 `desktop-continuity.ps1` | 核销 `awc-*` 旧样式定位，按实际可访问名称、控件类型、窗口身份定位 Vue。保留切换模型、停止、热附着、排队、审批、双进程和清理断言。普通窗口不能由测试观察窗代签。 |
| `4477b1b0:testing/suites/desktop-workbench/solid-display.spec.ts` 及旧框架专用旁路对照 | 保留 VI-043、044 原始结果。按 [Vue 实窗指南](../../../testing/guides/vue-workbench.md#独立节点与-windows-实窗)和 `Blob` 组核对拒绝提示、零额外启动、旁路响应和失权测试。只清退旧入口专属组，不能删共享夹具或把旧失败改判为通过。 |
| `testing/ai-qa/publish-issues.mjs`、配套测试和 `.github/ISSUE_TEMPLATE/ai-ui-qa-bug.yml` | 按[只读预览](../../../testing/ai-qa/README.md#3-启动独立的-vue-只读预览)核对 `http://127.0.0.1:5175/` 与 Vue 源码示例，核对实际预览地址及离线输出。不得在生产页开放测试参数。 |

### 清退前改指文档与用例

`6301e103` 时，先把 124 个旧源码、2 个旧根资源、22 个旧单测、12 个旧浏览器测试以及 1 个旧展示对照放入引用盘点，排除需拆分保留的混合文件。在 932 份受控 Markdown 中按直接路径核到 80 处链接，涉及 44 个不同目标。项目文档 47 处，其中[功能对照](../frontend-refactor/mapping.md)占 42 处。另有活动变更 2 处、测试指南 1 处、既往归档 30 处。位置和类别见本机 `cutover-references-6301e103.json`（摘要前 16 位 `3175536dee242b79`），同目录 `cutover-references.cjs` 按 Git 对象核对。此次只查直接链接，另有 14 处指向配置、测试等计划调整的文件，需逐条复核。上述数量不是删除指令。

- 先核 [DREG-012 的 Vue 对应检查](../../../clients/tests/e2e/vue-dreg.spec.ts)与 Rust 的 `acp_subscriptions.rs` 共用同一份 `dreg-composer.json`。核实取消、确认、下一轮与实收，再更新[驱动指南](../../../testing/guides/driver-conformance.md)和 `verify-independent-extension-lifecycles` 的原输入引用。保持 WKBN-036、037 和 DREG-006、012 分别可追溯。
- 将当前操作链接指向替代实现和实际测试。保留归档的原语义与原结论，历史路径按原版本和仓库相对位置追溯。清退当天重算引用，查 `src` 目录和测试文件的短名、别名与动态拼接，再执行全仓链接检查。

## 切换时要改的规格与断言

按 `6301e103` 在全部长期规格中查框架名、插件、旧弹窗库、三种预览参数、三栏和 Obsidian。匹配 29 行，涉及[桌面壳](../../../openspec/specs/desktop-shell/spec.md)与[工作台](../../../openspec/specs/desktop-workbench/spec.md)。去掉壳的目的说明和仅枚举三种主题的工作台第 250 行，需逐条处理 14 项需求，直接关联 DESK-006 和 16 个 WKBN 编号。行号用于定位原文。底稿 `cutover-specs-6301e103.json`（摘要前 16 位 `1c7b9a032e82f050`）含对象、标题与套件行。还要按上文全表核对语义和间接调用。下表按已归档的增量核对取代范围，长期规格与套件待获准归档时同步。

| 现行位置 | 取代范围和保留行为 | 直接对照 |
| --- | --- | --- |
| 壳 5、37 | 目的和工具链改为唯一 Vue。保留纯协议包、单向分层、可访问弹出控件、受控模板、五道样式防线与双内核。用缺失组件扫描、反向导入和原始 HTML 做反例 | DESK-006、IVS-002～005 |
| 工作台 32、55、334 | 根视图改接五区工作台。将 `?smoke=1` 定位和旧三栏装配改成隔离预览及正式根各自的断言。保留授权裁剪、冷历史零拉起、草稿、队列、关窗和断线管理 | WKBN-036、038、039，VPRD-003、004 |
| 工作台 123、132 | 按现行 Vue 场景改默认主题、栏宽和四个断点。保留三主题标识、旧名检索、安全区、调宽复位、逐层 Esc 及还焦。主题是本窗口的临时选择。旧主题别名和数据键分开核销 | WKBN-019、020，VAPP-001、VSTG-001、003、VPRD-002 |
| 工作台 159 | 正文与代码渲染改为受控 Vue 节点。保留换行归一、未闭合围栏、词法着色、复制与危险链接降级 | WKBN-023、VTLM-001 |
| 工作台 272、316、352 | 移除 Kobalte 绑定，核会话菜单及四类弹窗、能力选择与显式代码审查。用受控双内核测试承接原输入区预览的交互断言，保留权限、键盘、零预热与原生实收 | WKBN-030、036、041、044、046，VSMS、VPRM、VREV |
| 工作台 343、361 | 用隔离的授权多节点夹具替代 `?multinode=1`。保留目录浏览、新建校验、越权拒绝和嵌套还焦 | WKBN-043、045，VFLD-001～003 |
| 工作台 370、379 | 旧框架静态规则换为 Vue 类型、分层和安全检查。保留网页授权确认、未知请求脱敏、按能力展示图片和外部会话以及双核断言 | WKBN-047～050，VGAT-006、VPRM-006、VEXT |

同时处理本次[壳增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-shell/spec.md)中的三场景。结束旧生产隔离，改验 Vue 生产与独立预览双向隔离。保留无桥拒绝、首次使用、同版重开与副本、刷新和后台连续性。逐项核对[工作台增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-workbench/spec.md)第 3、307、530 行和自 544 行起的五项需求，将仅限候选的入口与归属约束接入正式入口。保留命令未知不重发、同代恢复、详情、历史和可用性判断。不得批量替换业务上的候选项、节点或模型名称。按实施时的归档状态确定增量基准，修订完整场景和套件的四列关联。

## 切换实施顺序

1. **先确定取代关系。** 在本次活动增量中逐项修订 [desktop-shell](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-shell/spec.md) 的 SolidJS 工具链约束和 [desktop-workbench](https://github.com/lindongfang/Auriga/blob/0d0b12824b5559e03007a483b6556e36b99bfe37/openspec/specs/desktop-workbench/spec.md) 的三栏根视图与 Markdown 节点要求。对照[壳增量](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/specs/desktop-shell/spec.md)结束双入口隔离，写明唯一生产 Vue、五区布局、保留纯协议包、五道样式防线、安全结构化渲染、作用域与双核门禁。同步核对 NPKG-006 标题、DREG-012、PROT-035 模拟传输、IMB-002 宿主平台及 VPREF-001、002 的 Vue 本机偏好断言，先审查再实施。禁止仅改框架名。
2. **固定壳的输入。** 根 `build:web` 经 `clients build` 进入桌面 `build`。从 `vue/index.html` 加载 `vue/main.ts`，壳只读 `../dist/web`。依据同级 `dist/web-build.json` 核对正式模块图、完整资源、动态导入和[安装包来源](../../../testing/guides/windows-node-desktop.md#核验-vue-生产资源来源)。仅独立开发预览使用模拟桥，禁止选包参数或运行时分流。涉及原生行为的改动须另行确认。
3. **先改断言再移除专属项。** 将 `clients/tests/{workspace-boundaries,security-boundaries,desktop-layout,client-licenses,vue-boundaries,production-build}.test.mjs`、`support/vue-boundaries.mjs` 的有效规则迁到真实生产路径。把对旧插件、旧 `main.js` 和隔离三产物的正断言改为唯一根、无旧依赖、预览互不污染、真实握手和二进制负载断言。用伪入口、懒加载夹带、注入替身与空扫描目录做失败反例。核对 `crates/node/tests/agy_acp_guardrails.rs` 的扫描根和扩展名，必须涵盖实际 Vue 单文件组件、共享模块，避免漏扫。复查 TypeScript 项目引用、JSX、ESLint、旧别名、样式入口、议题模板和扫描例外，历史证据不删。
4. **贯通持续集成。** [CI 工作流](../../../.github/workflows/ci.yml)中的安装、`build:web`、`check:web`、消费方、无桌面构建、三平台编译及双内核检查仍要运行。[Playwright 配置](../../../clients/playwright.config.ts)统一承接 `test:e2e`，生产 4175、构建预览 4176、开发预览测试 4177。另核真实宿主 4186、性能 15175、手工开发预览 5175 的回环地址与服务目录。检查端口独占、无复用、用例发现数及零跳过。
5. **干净检出复验。** 锁定提交、工具链、依赖来源和环境，使用无 `node_modules`、`dist`、`target` 的独立目录。根和 clients 分别 `npm ci`，检查清单、锁及实际依赖树。执行 `npm run check:spec`、`npm run check:web`、`npm run check:rust` 和适用安全、供应链检查。正反序构建正式与预览，检查安装包内全量资源和唯一根。按[验证指南](../../../testing/guides/vue-workbench.md#旧前端清退与首次使用)跑 Windows 成对程序、普通窗口、双进程、真实受控驱动、同版重开与性能，再由独立角色在同一干净版本验证。发布层后置项按[发布台账](../product-release-acceptance/ledger.md)追踪。
6. **交付只保留 Vue。** 按 [D-19](decisions-needed.md#d-19-仅交付-vue) 用全新合成根核对首次使用、同版重开、历史和附件可读及权限隔离。关键失败时停止放行，保留失败版本和证据，修复后重新核销受影响场景。不维护旧数据迁入、备用前端或降级路径。
