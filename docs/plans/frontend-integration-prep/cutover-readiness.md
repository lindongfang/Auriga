# 第 6 批切换准备与回退演练清单

**状态为准备中，禁止执行清退。** 快照为整合分支 `1d4cb13e`。本轮只盘点。SolidJS 继续作为正式入口，Vue 仍为隔离候选。待[整合验收](integration-plan.md#前端整合验收)同版必验、两道门禁和问题复核通过，并关闭[三个专项](backend-blockers.md)后，另按变更流程锁定清退前版本和全新受测版本。清单中的文件数、示例路径、端口和覆盖关系要在当时复核，不能直接作为删除依据。

## 先核对行为

先按[原生产及候选对照](../frontend-refactor/mapping.md#原生产及候选对照)及[七项补充](../frontend-refactor/mapping.md#原套件中未单列映射的七个定义)逐条核销 56 个定义，再按[Vue 源用例去向](../frontend-refactor/mapping.md#vue-源用例去向)和[整合用例](../../../openspec/changes/integrate-vue-workbench/tests.md)核对新增语义。每条保留旧编号、用户动作、可观察结果、适用的反例、替代依据和同版证据。只覆盖页面或截图，不能判定实收、无副作用或数据一致性。

| 用户动作 | 切换前需在唯一入口重新证明的结果 |
| --- | --- |
| 启动、切换节点、管理连接、重新附着 | 本机优先与离线管理、手动选择、主次窗口、授权范围不串用，断线不自动换节点 |
| 阅读长会话、切换分支、断流恢复、打开详情 | 按会话定序，未读与锚点稳定，稀疏轮号合法，缺口和读取失败可见。VI-040、041 必须由真实节点和展示库验证 |
| 输入、粘贴附件、排队、停止、审批与回答 | 身份和草稿分离，原始字节与实收一致，未知结果不重发。旧预热及转向不能经快捷键、命令或配置复活 |
| 切换驱动、模式、目录与权限 | 原生流程零隐式覆写，能力按节点与会话隔离，零额外启动。超长工作目录须通过 BR-05 原例 |
| 阅读代码、文件、Markdown、协作与审阅 | 结构化安全渲染、窄屏逐层返回、协作区上限和默认宽度、键盘焦点、外部打开边界和文件受限状态 |
| 主题、窗口、偏好、升级与回退 | 保留主题标识和旧名称检索，迁移幂等，旧版仍可打开允许回退的数据。专用副本验证恢复 |

## 工程盘点

以 `git ls-files` 查受控文件，在干净副本用 `npm ci --prefix clients`、`npm --prefix clients ls --all` 和 `npm --prefix clients explain <包名>` 核对实际树。对照两份包清单、锁文件及[构建检查](../../../clients/tests/production-build.test.mjs)。本机开发底稿在 `testing/runs/integrate-vue-workbench/resume-3e6a/inventory-2.{mjs,json}`。

- `clients/apps/desktop/` 下，旧 `index.html`、`public/favicon.svg`、`src/`（124 个，71 TSX、46 TS、7 CSS）及其入口、状态、样式、模拟传输和专属插件均需核销。按实际引用检查 `src/main.ts` 的导出及调用方。候选 `vue/` 129 个（45 Vue、81 TS、1 HTML、2 CSS）。单独隔离 `preview/bridge.ts`，禁止进入正式依赖图。
- 保留共享 `code/{density,diff-engine}.ts`、`markdown/{parser,highlight}.ts`、`clients/packages/contract-client/` 的实际调用及协议测试。桌面壳与传输、节点的责任和授权边界不变。
- 旧工作台直接依赖 `@kobalte/core` 0.13.15、`solid-js` 1.9.20，工作区开发依赖 `vite-plugin-solid` 2.11.17、`eslint-plugin-solid` 0.20.1。九类旧包还包括 Kobalte 同域包、`@solid-primitives/*`、`babel-preset-solid`、`solid-refresh`、`solid-presence`、`solid-prevent-scroll`，按构建检查的匹配口径共 20 项。
- 静态模拟撤掉四条直接边后，锁中可达项 384 → 311。73 个待查项含间接依赖和可选包，实际清退应由 npm 重算锁并逐项解释差异。共享的 `@floating-ui/dom`、`@internationalized/number`、`@babel/parser`、`@babel/types` 以及仍有引用的样式工具须查来源。复核许可证和前端依赖准入。禁止按名字批量删除。

## 测试文件去向

下表 U 为 `clients/tests/unit/<名字>.test.ts`，E 为 `clients/tests/e2e/<名字>.spec.ts`。右列文件统一补 `vue-` 前缀。列出的是对照入口。只有用户结果、失败路径和权限不变量均已验证，才能替换旧渲染及装配断言。

| 旧 U（22 个） | 旧 E（12 个） | Vue 复核入口及需保留的行为 |
| --- | --- | --- |
| code-diff-engine、markdown-renderer | markdown-table | U code-diff-engine、markdown-renderer，E files、table、timeline。差异行、长表、转义与复制 |
| components-model、timeline-cards-and-density、timeline-helpers、conversation-canvas | conversation-timeline、wkbn-004 | U cards、density-contract、reading-positions、timeline，E density-timing、tools、agents、gates、context。卡片、流式、定位和授权命中 |
| external-preview | — | U/E external。允许列表、拒绝与宿主实收 |
| workbench-blob-text-loader、workbench-inspector-model | workbench-inspector | U/E files、workspace-lists、references、stage。取消、边界与换代 |
| workbench-composer | workbench-composer | U attachments、receipts、prompts，E config、native-options、dreg、input-boundary。粘贴、发送与失败保稿 |
| workbench-session-recovery | workbench-session-recovery | U context、history-chain、history-detail-refill，E session-recovery、history-detail。重连、游标及详情 |
| workbench-session-review | workbench-session-review | U/E review、commands。审阅、跳转与只读限制 |
| workbench-settings-command、storage-helpers | workbench-settings-command | U/E system、settings、drivers、nodes、gateway、preferences。旧键迁移、秘密隔离 |
| workbench-sidebar-modals | workbench-sidebar | U/E sidebar、management、fork、folders。键盘、筛选、分叉和错误 |
| workbench-shell-foundation | workbench-shell、desktop-smoke | U/E appearance、layout-width，E production、layout-regressions。启动、主题、尺寸与首开 |
| workbench-store、workbench-multinode、workbench-ops-inspector、workbench-smoke、workbench-tauri-transport | desktop-workbench | U directory-remote、authorization、receipts，E directory、lifecycle、management。多节点隔离与真桥接线 |
| workbench-showcase-mock | — | E preview、production。隔离预览，旧参数不可进入生产 |

72 个单测文件中另有 45 个 Vue、4 个保留的共享文件（`contract-client-transport`、`history-wire`、`multinode-client`、`timeline-index`）和 1 个混合文件 `contract-client-timeline-recovery`。混合文件保留共享部分，末四例 IMB-QA-02、IMB-QA-03、IMB-TECH-02、IMB-QA-04 须按[测试边界](../frontend-refactor/mapping.md#清退前的测试边界)拆分核对。52 个 E2E 文件中另有 40 个 Vue。共享 `dreg-composer.json` 仍由 Rust `acp_subscriptions.rs` 引用，`display-boundary.ts` 仍有用例消费，不能按目录移除。保留真实宿主 `clients/tests/host/`，区分合成驱动实收与真实厂商运行。

## 切换实施顺序（尚未执行）

1. **先确定取代关系。** 在后续变更中逐项修改 [desktop-shell](../../../openspec/specs/desktop-shell/spec.md) 的 SolidJS 工具链约束和 [desktop-workbench](../../../openspec/specs/desktop-workbench/spec.md) 的三栏根视图与 Markdown 节点要求。对照[过渡规格](../../../openspec/changes/integrate-vue-workbench/specs/desktop-shell/spec.md)结束双入口隔离，写明唯一生产 Vue、五区布局、保留纯协议包、五道样式防线、安全结构化渲染、作用域与双核门禁。同步核对 NPKG-006 标题、DREG-012、PROT-035 模拟传输、IMB-002 宿主平台和偏好迁移的有效断言，先审查再实施。禁止仅改框架名。
2. **固定壳的输入。** 保持根 `build:web` → `clients build` → 桌面 `build`，将候选生产构建接至壳现有的 `../dist/web`，从正式根 HTML 只装配 Vue。去掉候选选择、旧参数与运行时分流。开发预览只在独立构建启用桥替身。核对正式模块图、动态导入、静态资源和安装包，禁止原生桥被替换。清理选包工具时核对 `testing/ci/windows/`、源码锁定和双构建对照，涉及原生行为的改动须另行确认。
3. **先改断言再移除专属项。** 将 `clients/tests/{workspace-boundaries,security-boundaries,desktop-layout,client-licenses,vue-boundaries,production-build}.test.mjs`、`support/vue-boundaries.mjs` 的有效规则迁到真实生产路径。把对旧插件、旧 `main.js` 和隔离三产物的正断言改为唯一根、无旧依赖、预览互不污染、真实握手和二进制负载断言。用伪入口、懒加载夹带、注入替身与空扫描目录做失败反例。核对 `crates/node/tests/agy_acp_guardrails.rs` 的扫描根和扩展名，必须涵盖实际 Vue 单文件组件、共享模块，避免漏扫。复查 TypeScript 项目引用、JSX、ESLint、旧别名、样式入口、议题模板和扫描例外，历史证据不删。
4. **贯通持续集成。** [CI 工作流](../../../.github/workflows/ci.yml)中的安装、`build:web`、`check:web`、消费方、无桌面构建、三平台编译及双内核检查仍要运行。更新 `clients/package.json` 的类型检查、构建、`test:e2e`、台架和持续运行入口。合并 Playwright 正式配置，逐项查旧 4173、候选 4175、预览 4176、真实宿主 4186、性能 15175 的地址与服务器目录，核对主机限定、无复用、用例发现数及零跳过。候选脚本不再写入另一份生产文件。
5. **干净检出复验。** 锁定提交、工具链、依赖来源和环境，使用无 `node_modules`、`dist`、`target` 的独立目录。根和 clients 分别 `npm ci`，检查清单、锁及实际依赖树。执行 `npm run check:spec`、`npm run check:web`、`npm run check:rust` 和适用安全、供应链检查。正反序构建正式与预览，检查安装包内全量资源和唯一根。按[验证指南](../../../testing/guides/vue-workbench.md#旧前端清退与版本回退)跑 Windows 成对程序、普通窗口、双进程、真实受控驱动、数据往返与性能，再由独立角色在同一干净版本验证。发布层后置项按[发布台账](../product-release-acceptance/ledger.md)追踪。
6. **失败时按整套版本回退。** 切换前保存已验证的旧制品及其摘要、配套节点和回退所需的隔离备份。在合成根有序停机，核对无锁占用，再走旧版 → 新版 → 旧版 → 新版。逐段核对握手、偏好、历史与附件可读、无重复迁移或隐式执行。不兼容时只在匹配旧版的备份副本恢复，经核验再给结论。任何关键失败均停止切换，保留失败版本和证据，重新核销受影响场景。禁止降级真实数据、混用两版程序或在新版内保留旧 UI 作为回退开关。
