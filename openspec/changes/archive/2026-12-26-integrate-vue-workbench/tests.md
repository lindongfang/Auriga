# Vue 桌面工作台单入口集成验收用例

## 共用执行条件与真实边界

本轮按[验收范围决定 D-13](../../../../docs/plans/frontend-integration-prep/decisions-needed.md)、[首次使用决定 D-19](../../../../docs/plans/frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue)、[单入口决定 D-20](../../../../docs/plans/frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs)和[集成设计](design.md)核对第 0 至 6 批。分开判定当前整合和[独立发布验收](../../../../docs/plans/product-release-acceptance/overview.md)。未标发布的步骤与断言均为整合必验。跨目标沿用原编号，按下列规则和各例正文分别判断。

- **整合**　验证唯一 Vue 生产入口、隔离预览、协议、模型、权限、下行、双内核与 Windows 实机。按同一受测提交核对 Windows 本地构建与原生执行、Linux 和 macOS 适用的交叉编译和静态检查。两端可在本机、隔离客体或合成对端直接验证的关键行为照验。保留各平台的目标三元组、依赖和特性、构建目标、诊断与断言数。交叉编译不代替原生运行，模拟桥不代替真实壳或节点。
- **发布**　仅验实际交付的 Vue 入口及共享组件。保留原生平台、独立设备授权、可还原安装环境和专用驱动条件的原步骤和全部原阈值。仅在用例标明的范围内单列。发布承接记录须能按原编号追溯原版本、原失败与缺项、触发步骤、实际入口、风险、归属和复核责任。已有整合证据经复核适用时无需机械重跑，不能代签缺失身份、分支或平台。
- **判定**　同一编号需要多种条件时分别写整合结果、发布结果及每项证据，任一目标内发生实际失败记 `failed`，缺少任一必需条件记 `not-run`，全部有证方可记 `passed`。没有该目标的操作时写明适用性依据，不计入通过。原版台账不可覆盖。历史问题只有在同条件基线、源码或实测排除本次新增影响后才可按已授权范围交回原专项。任何新风险、核心业务错误、协议不兼容、权限或缓存越界、数据丢失、重复执行和未排除的明显退化均阻断整合。
- **复核**　逐项对照原受测版本与本轮版本的源码、配置、测试、输入、产物、执行环境和时效。改动命中、原断言不足或影响无法排除时，用当前入口复测原条件和必要反例。仅对未受影响且证据仍适用的分项注明原 SHA、入口、命中数、差异判断及复用边界。首次失败和补测单列。清退后必须在同一干净提交重新核实 Vue 正式入口、隔离预览、实际依赖、普通程序和交付包。不得用清退前装配结果替代。D-15、D-17、D-18 的原失败继续阻断整合，不以清退完成、换入口或缩短路径判定恢复，不移交发布。原专项完成修复前不重复已确认的同条件失败。

- **版本与证据**。先核对受测提交、干净工作区、依赖锁、操作系统、浏览器与原生运行时版本。命令以仓库根为起点。按 ID 记实际命令、目标、命中数、关键断言、失败分支与清理结果。一次运行可支持多例，须能逐一定位。零命中、跳过、只有截图或进程已启动不能证明通过。逐项记 `passed`、`failed` 或 `not-run`，保留原失败。按目标核对所需平台、真实入口、授权和有效输入，部分未覆盖的目标不得放行。验收期间不改受跟踪文件。
- **隔离**。每组用独立的临时用户配置、端口、输出、工作区、节点数据和日志目录。合成两节点 A、B，含同名根会话、子会话及相同条目键，各用不同标记。用 G1、G2 表示两代会话，仅比较相等。C1、C2 分指同一远程节点换连前后的 `connectionGeneration`，与会话代际分开核对。构造在途结果时由测试桥或测试对端固定顺序、逐步放行，记录原目标、事件次序、已应用位置、订阅及业务调用次数。只在本轮合成根操作会话回退、删除、瘦身、备份或故障注入。正常、失败、超时及取消均按创建身份核对并收回本轮资源，先证明关窗后任务仍连续，再单独停止测试节点。
- **数据**。只用合成正文和附件。在进程内比较完整参数与字节，证据只留脱敏分类、计数、时长、布尔结果及制品摘要。不得保存真实正文、密钥、设备标识、配对码、原生帧或私人路径。详细记录置于本机 `testing/runs/integrate-vue-workbench/`。按[外部数据复用规则](../../../../docs/architecture/operations.md#4-验收中的外部数据复用)分别记录获取与执行，独立核实来源、版本、内容摘要、核实时间、平台、时效和工具实际读取的输入。固定文件可用 `node testing/ci/verify-input.mjs <文件> <可信摘要> fixed`。动态输入按计划与权威核实时间验证，失败不续期。暂时性获取故障同轮共享首次及最多两次追加尝试，禁止重放业务操作。
- **测试层次**。模型和传输测试用真实 TypeScript 模块与受控对端。浏览器端到端用例在 Chromium、WebKit 分别加载同版 Vue 生产资源，由页面外注入合成 Tauri 桥，覆盖 1280×800 与 390×600 的交互，另按用例检查断点和充足宽度。桥记录命令、事件、订阅、剪贴板与计时器，检查断言后清空。无桥、独立预览和原生实机分别运行。模拟桥只能证明前端行为，原生壳、真实节点、真实驱动、真实设备审批、安装服务和系统输入法有各自的用例。使用受控驱动时明确替换的只有下行程序或指定的故障点。
- **运行入口**　按 [README](../../../../README.md#快速开始) 安装锁定工具与浏览器。根目录执行 `npm run build:web` 和 `npm run check:web`。分项用 `npm --prefix clients run check:static`、`npm --prefix clients run test:unit -- <文件过滤词>`、`npm --prefix clients run test:e2e`。核对统一 `vite.config.ts`、`playwright.config.ts` 和 `tsconfig.json` 及实际测试文件、项目和服务根。单独运行端到端检查前先构建正式与预览两份产物。Playwright 在 `127.0.0.1` 分别启动正式页 4175、构建预览 4176 和开发预览 4177。前两者由 `vite preview` 提供，4177 使用 `vite --mode preview`。手工 `dev:preview` 仍用 5175，真实宿主和性能检查分别用 4186、15175。独占端口，不复用已有服务。核对原 4173 端口、`build:vue`、`test:e2e:vue` 和 `test:e2e:solid` 等专用接线均已移除。命令缺失、选择器无法定位或入口未加载均保留缺项。
- **跨能力复用**　IVS、DESK-004 和 DESK-006 主归属 desktop-shell，IVW、CTI、各 V 系列、WKBN 和 WHS 用例主归属 desktop-workbench，IVL 主归属 session-execution，HAPI-001 和 ACP-037、STAGE-001、STAGE-004、STAGE-005、ACP-102 主归属 acp-driver。保留 `fc0232cf` 中工作台的 106 个新增定义及原编号，源端 VPRD-001、006、007 的适用部分分别转到 IVS 的构建、原生和同版重开用例。没有存量数据，不测旧前端迁入、版本回退或再次升级。安装服务事务恢复、会话编辑回退和旧键禁止访问仍按专例执行。
- **范围统计**　`974407c2` 的 796 个原编号继续使用。本文件含 150 个增量编号、D-14 修订的 HAPI-001、[D-22](../../../../docs/plans/frontend-integration-prep/decisions-needed.md#d-22-windows-主窗口显式复制) 显式修订的 [DESK-004](../../../../testing/suites/desktop-shell/tests.md#desk-004-桌面窗口严格-csp最小-capabilities已移除模式权限防回流与外部导航阻断校验)、D-20 修订的 DESK-006、WKBN-001～014、017～054、WHS-001～004 和 D-18 显式修订的 [IMB-025](../../../../testing/suites/session-transcript/tests.md#imb-025-外置与预算)（主归属 session-transcript），以及按[附件交付与清理要求](../../../specs/acp-driver/spec.md)显式修订的 ACP-037、STAGE-001、STAGE-004、STAGE-005、ACP-102，共 215 份正文。与 646 份存量正文合计 861 份。65 个修订编号各有两份定义，按一个编号分列原结果和当前判据。原文、原失败与缺项保留，修订范围内以本次增量和本文件为准，未被取代的业务步骤、反例及阈值照验。旧框架、旧界面布局、旧专用控件和专用执行入口仅留历史，不能作为当前命令。IMB-002、PROT-035、WGIT-005 等跨能力用例仍以原编号和归属逐项核验，涉及旧前端的步骤按 IVS-004、IVW-004、IVW-005 改用共享层和 Vue。引用不改变主归属，不继承签字。
- **BR-02 取证**。在三平台隔离根分别记录 IVW-018 与 IVL 的实际覆盖。整合在 Windows 上完整执行，核对 Linux 和 macOS 对应实现与测试的目标编译、静态检查，保留可运行的隔离客体补证。发布另在 Linux 和 macOS 原生环境执行相同完整序列，原平台缺项保留。不得用交叉检查、客体运行或一组时序推断其他条件。复用 `crates/node/tests/driver_model_permission_switch/bindings/` 下的 `owner.rs`、`transactions.rs`、`closing.rs`，按 SESS-010、DAEM-009、TRNS-006/007 对照内存端口与真实展示库。核对本轮新增的测试屏障及实际用例命中。修复前以“新图记录和文件必须保留”的断言复现误删并保留失败证据，受测版按同序复验。屏障有期限，记录进入、排队、提交、返回和通道结束的实际顺序，超时或未命中不得按成功计。逐图核对原主体、期限、临时标志、目标根、`session_blob_refs`、文件字节和摘要，清理后独立查行与文件。除专测过期外租期覆盖全程。

### 回归入口

表内前端文件位于 `clients/tests`。同名 Vue 项优先核对 `unit/vue-*.test.ts` 与 `e2e/vue-*.spec.ts` 的实际断言。尖括号参数需替换为本轮隔离值。

| 用例组 | 主要入口或交叉验证 |
| --- | --- |
| CTI、VTLM、VSMS、VPRD | `unit/timeline-index.test.ts`、`unit/contract-client-timeline-recovery.test.ts`、`unit/contract-client-transport.test.ts`、`unit/multinode-client.test.ts`、`vue-timeline`、`vue-management`、`vue-directory`、`vue-production`、`vue-table`、`vue-markdown-renderer` |
| VPRM、VGAT、VCFG、VCTX、VMSG、VEXT | `vue-prompts`、`vue-gates`、`vue-config`、`vue-context`、`vue-messages`、`vue-external`，核对 `support/session-bridge.ts` 的帧及清理时序 |
| VSTG、VFIL、VAGT、VREF、VTOOL、VCARD | `vue-stage`、`vue-files`、`vue-code-diff-engine`、`vue-agents`、`vue-references`、`vue-tools`、`vue-cards` |
| VREV、VFRK、VSBR、VFLD、VCMD、VAPP、VPREF | `vue-review`、`vue-fork`、`vue-sidebar`、`vue-folders`、`vue-commands`、`vue-appearance`、`vue-preferences` |
| VSET、VSYS、VDRV、VGWY、VNOD、VWIN | `vue-settings`、`vue-system`、`vue-drivers`、`vue-gateway`、`vue-nodes`、`vue-lifecycle` |
| 真实进程、协议、性能和交付 | [Vue 验证](../../../../testing/guides/vue-workbench.md)、[驱动实机](../../../../testing/guides/harness-verification.md)、[双进程与安装](../../../../testing/guides/windows-node-desktop.md)、[协议用例](../../../../testing/suites/client-protocol/tests.md)、[桌面壳用例](../../../../testing/suites/desktop-shell/tests.md) |
| 组合反例 | `unit/vue-history-chain.test.ts`、`unit/vue-authorization.test.ts`、`unit/vue-receipts.test.ts`、`unit/vue-timeline.test.ts`、`unit/vue-management.test.ts`、`unit/vue-external.test.ts`、`unit/vue-prompts.test.ts`、`e2e/vue-lifecycle.spec.ts`、`e2e/vue-layout-regressions.spec.ts`、`host/vue-edit.spec.mjs`。检查真实断言，不按文件名或通过总数推断其他步骤 |
| 节点与展示库 | 先构建同版 `mock_acp_harness`、`mock_codex_app_server`，再分开运行 `auriga-node` 的库测试、`driver_model_permission_switch`、`m4_remote_gateway_and_tls`，以及 `auriga-transcript-store` 的库测试和 `transcript_integration`。逐目标核对 `ivl_`、`ivw_018`、`dreg_005_reconnecting`、`hintg_008`、`trns_006`、`trns_007`，跨目标过滤不可把零例算成功 |

按[功能对照表](../../../../docs/plans/frontend-refactor/mapping.md)和[清退检查](../../../../docs/plans/frontend-integration-prep/cutover-readiness.md)逐一核实生产根 `/` 的操作。WKBN 和 WHS 用例中的界面步骤在两个内核的宽窄视口分别执行。纯协议与算法分支使用共享客户端和当前 Vue 消费者，需真实节点、原生附件、窗口或下行的步骤另附相同提交的对应证据。证据索引须按断言反查原件，分别删去关键证据、错置编号或只留一个必需内核作对照，确认依赖的结果不能继续计为通过。每项保留动作、受权范围、实际派发和结果断言。反例须说明拒绝位置、可见提示及未发生的写入或派发。不得只按名称、页面可见、整套退出或模拟回执签署组合用例。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | 隔离构建与真实桥 | IVS-001、IVS-002、IVS-003、IVS-004、IVS-005、IVS-006、IVS-007、IVS-008、IVS-009、IVS-013、IVS-014、IVS-016、VPRD-003、DESK-004、DESK-006、WKBN-038、WKBN-039 |
| specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | 静态安全边界、五道样式防线与 Playwright 双内核回归通过 | DESK-006、IVS-002、IVS-003、IVS-004、WKBN-006、WKBN-019、WKBN-020、VPRD-002 |
| specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | Vue 首次使用与同版重开 | IVS-016 |
| specs/desktop-shell/spec.md | Vue 桌面单入口与跨平台工程边界 | 页面刷新与后台连续性 | IVS-004、IVS-005、IVS-008、IVS-009、IVS-010、IVS-011、IVS-012、IVS-013、IVS-014、IVS-015、IVS-016、VWIN-001、VWIN-002、VWIN-003、WKBN-001、WKBN-009 |
| specs/desktop-workbench/spec.md | 平台中立五区布局、窄视口自适应与逐层返回 | 分栏调宽、窄窗防溢出与逐层还焦 | VPRD-002、WKBN-020 |
| specs/desktop-workbench/spec.md | 时间线范围快照与增量订阅 | 历史与有序增量衔接 | CTI-001、CTI-002、CTI-003、IVW-004、IVW-006、IVW-007、IVW-008、CTI-004、VTLM-006、VTLM-009、VAGT-001、VSTG-003、VMSG-002、VMSG-003、WKBN-002、WKBN-021 |
| specs/desktop-workbench/spec.md | 时间线范围快照与增量订阅 | 订阅衔接与释放 | CTI-003、CTI-004、IVW-004、IVW-022、WKBN-002 |
| specs/desktop-workbench/spec.md | 时间线范围快照与增量订阅 | 大历史下的流式更新 | CTI-005、CTI-006、IVW-021、IVW-022、WKBN-021 |
| specs/desktop-workbench/spec.md | Vue 会话管理与历史快照 | 授权管理与危险操作确认 | VSMS-001、VSMS-002、VSMS-003、VSMS-006、VSMS-008、IVW-001、IVW-003、IVW-012、IVW-016、WKBN-005、WKBN-030 |
| specs/desktop-workbench/spec.md | Vue 会话管理与历史快照 | 历史与更早轮次 | VSMS-004、VSMS-005、VSMS-007、IVW-006、IVW-008、IVW-009、IVW-011、IVW-012、IVW-014、IVW-015、IVW-016、WKBN-002、WKBN-005 |
| specs/desktop-workbench/spec.md | Vue 会话管理与历史快照 | 断开与过期操作 | VSMS-001、VSMS-003、VSMS-005、VSMS-006、VSMS-007、IVW-001、IVW-003、IVW-007、IVW-009、WKBN-030、WKBN-054 |
| specs/desktop-workbench/spec.md | Vue 的安全消息与实时跟随 | 安全富文本与过程记录 | VTLM-001、VTLM-007、IVS-005、IVW-006、IVW-007、IVW-019、WKBN-003、WKBN-006、WKBN-023 |
| specs/desktop-workbench/spec.md | Vue 的安全消息与实时跟随 | 跟随与隔离 | VTLM-002、VTLM-003、VTLM-008、IVS-010、IVW-001、IVW-004、IVW-008、IVW-009、IVW-011、IVW-014、IVW-015、IVW-016、IVW-018、IVW-022、WKBN-002、WKBN-010 |
| specs/desktop-workbench/spec.md | Vue 的安全消息与实时跟随 | 滞后和换代 | VTLM-004、VTLM-005、IVW-007、IVW-008、IVW-009、IVW-011、WKBN-002 |
| specs/desktop-workbench/spec.md | Vue 的安全消息与实时跟随 | 长历史和流式更新 | VTLM-001、VTLM-006、VTLM-009、IVW-006、IVW-019、IVW-021、IVW-022、WKBN-006、WKBN-024 |
| specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 单按钮与零预热 | VPRM-001、VPRM-005、IVW-012、IVW-013、IVW-014、IVW-015、IVW-016、WKBN-036、WKBN-037、WKBN-046 |
| specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 引用与临时附件 | VPRM-002、VPRM-003、VPRM-006、IVW-005、IVW-012、IVW-016、IVW-017、IVW-018、WKBN-005、WKBN-022、WKBN-037 |
| specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 预览普通会话的草稿附件和引用 | VPRM-006、WKBN-022、WKBN-037 |
| specs/desktop-workbench/spec.md | Vue 普通会话输入、共享队列和停止 | 草稿隔离与结果核对 | VPRM-003、VPRM-004、VPRM-005、VPRM-006、IVW-003、IVW-016、IVW-017、IVW-018、IVW-021、IVW-022、WKBN-022、WKBN-040、WKBN-052、WKBN-054 |
| specs/desktop-workbench/spec.md | Vue 的显式审批与回答 | 精确审批与防重复 | VGAT-001、VGAT-002、VGAT-004、IVW-013、IVW-016、WKBN-004、WKBN-046 |
| specs/desktop-workbench/spec.md | Vue 的显式审批与回答 | 多题提交和回看 | VGAT-001、VGAT-002、VGAT-003、VGAT-005、IVW-013、IVW-016、WKBN-023、WKBN-024 |
| specs/desktop-workbench/spec.md | Vue 的显式审批与回答 | 本机授权与只读诊断 | VGAT-001、VGAT-002、VGAT-006、IVS-005、IVW-016、WKBN-047 |
| specs/desktop-workbench/spec.md | Vue 会话模型与权限配置 | 新建会话选择 | VCFG-001、IVW-012、IVW-013、IVW-014、IVW-015、WKBN-040、WKBN-041、WKBN-046、IVW-004 |
| specs/desktop-workbench/spec.md | Vue 会话模型与权限配置 | 已有会话运行配置 | VCFG-002、IVW-003、IVW-012、IVW-013、IVW-014、IVW-015、WKBN-036、WKBN-046 |
| specs/desktop-workbench/spec.md | Vue 会话模型与权限配置 | 发送时指定推理强度 | VCFG-003、IVW-012、IVW-013、IVW-014、IVW-015、WKBN-036、IVW-004 |
| specs/desktop-workbench/spec.md | Vue 五区布局与协作检查 | 布局与会话导航 | VSTG-001、IVW-020、IVW-021、WKBN-020、WKBN-039 |
| specs/desktop-workbench/spec.md | Vue 五区布局与协作检查 | 任务、文件变更和子代理 | VSTG-002、IVW-023、WKBN-027、WKBN-036 |
| specs/desktop-workbench/spec.md | Vue 五区布局与协作检查 | 显式检查与返回 | VSTG-003、WKBN-008 |
| specs/desktop-workbench/spec.md | Vue 协作区只读文件审阅 | 工作区清单和双源加载 | VFIL-001、IVS-005、IVW-005、IVW-021、IVW-023、WKBN-025、WKBN-026 |
| specs/desktop-workbench/spec.md | Vue 协作区只读文件审阅 | 快照与差异导航 | VFIL-002、IVW-005、IVW-006、IVW-021、IVW-023、WKBN-025、WKBN-027 |
| specs/desktop-workbench/spec.md | Vue 协作区只读文件审阅 | 新版行号引用和返回 | VFIL-003、IVW-023、WKBN-026 |
| specs/desktop-workbench/spec.md | Vue 子代理历史与协作往返 | 子历史分页与归属 | VAGT-001、IVW-006、IVW-007、IVW-008、IVW-009、IVW-011、IVW-016、WKBN-003、WKBN-027 |
| specs/desktop-workbench/spec.md | Vue 子代理历史与协作往返 | 子代理查看与消息密度 | VAGT-002、IVW-019、WKBN-027 |
| specs/desktop-workbench/spec.md | Vue 子代理历史与协作往返 | 子代理与关联文件返回 | VAGT-003、IVW-023、WKBN-027 |
| specs/desktop-workbench/spec.md | Vue 外部会话浏览与接管 | 按目录和驱动分页浏览 | VEXT-001、WKBN-007、WKBN-029、WKBN-049 |
| specs/desktop-workbench/spec.md | Vue 外部会话浏览与接管 | 只读预览与隔离 | VEXT-002、IVW-016、WKBN-007、WKBN-022、WKBN-029 |
| specs/desktop-workbench/spec.md | Vue 外部会话浏览与接管 | 登记与发送接管 | VEXT-003、IVW-012、IVW-013、IVW-016、IVW-017、WKBN-007、WKBN-029 |
| specs/desktop-workbench/spec.md | Vue 设置导航与系统运维 | 设置分组和权限裁剪 | VSYS-001、IVW-001、WKBN-031、WKBN-032 |
| specs/desktop-workbench/spec.md | Vue 设置导航与系统运维 | 存储账单与瘦身 | VSYS-002、IVW-023、WKBN-014 |
| specs/desktop-workbench/spec.md | Vue 设置导航与系统运维 | 诊断和备份 | VSYS-003、IVW-023、WKBN-008、WKBN-034 |
| specs/desktop-workbench/spec.md | Vue 本机智能体驱动设置 | 按权限展示集成与目录 | VDRV-001、IVW-023、IVW-012、IVW-013、WKBN-034、WKBN-042、WHS-004 |
| specs/desktop-workbench/spec.md | Vue 本机智能体驱动设置 | 目录添加、自定义和编辑 | VDRV-002、IVW-023、WKBN-034、WKBN-042、WHS-001、WHS-002、WHS-003 |
| specs/desktop-workbench/spec.md | Vue 本机智能体驱动设置 | 移除与环境重载 | VDRV-003、IVW-023、WKBN-034、WKBN-042、WKBN-046、WHS-002、WHS-003、WHS-004 |
| specs/desktop-workbench/spec.md | Vue 本机网关和信任设备管理 | 确认网关和签发短期配对码 | VGWY-001、WKBN-013、WKBN-033 |
| specs/desktop-workbench/spec.md | Vue 本机网关和信任设备管理 | 审批与单向降级 | VGWY-002、IVS-012、IVW-002、WKBN-013、WKBN-017、WKBN-033 |
| specs/desktop-workbench/spec.md | Vue 本机网关和信任设备管理 | 设备推送与撤销 | VGWY-003、IVS-005、IVS-012、IVW-002、WKBN-013、WKBN-017、WKBN-033 |
| specs/desktop-workbench/spec.md | Vue 桌面远程连接管理 | 粘贴与核对 | VNOD-001、IVS-012、WKBN-012、WKBN-031、WKBN-032 |
| specs/desktop-workbench/spec.md | Vue 桌面远程连接管理 | 待审跟进与批准 | VNOD-002、IVS-012、IVW-002、WKBN-012 |
| specs/desktop-workbench/spec.md | Vue 桌面远程连接管理 | 连接操作与恢复 | VNOD-003、IVS-012、IVW-001、IVW-004、VPRD-003、WKBN-010、WKBN-012、WKBN-054、WKBN-022、WKBN-032 |
| specs/desktop-workbench/spec.md | Vue 关窗和本机运维 | 活跃关窗 | VWIN-001、IVS-010、IVS-011、IVW-016、WKBN-009 |
| specs/desktop-workbench/spec.md | Vue 关窗和本机运维 | 本机失联恢复 | VWIN-002、IVS-010、IVS-011、IVW-016、IVW-018、WKBN-009、WKBN-054 |
| specs/desktop-workbench/spec.md | Vue 关窗和本机运维 | 显式停机 | VWIN-003、IVS-011、WKBN-008、WKBN-032 |
| specs/desktop-workbench/spec.md | Vue 窗口外观与过程密度 | 窗口主题一致 | VAPP-001、IVW-020、WKBN-019 |
| specs/desktop-workbench/spec.md | Vue 窗口外观与过程密度 | 阅读列宽与响应式恢复 | VAPP-002、WKBN-020 |
| specs/desktop-workbench/spec.md | Vue 窗口外观与过程密度 | 主子会话四档密度 | VAPP-003、IVW-019、WKBN-023、WKBN-024 |
| specs/desktop-workbench/spec.md | Vue 会话工作台命令中心 | 键盘导航与逐层还焦 | VCMD-001、IVW-020、WKBN-035 |
| specs/desktop-workbench/spec.md | Vue 会话工作台命令中心 | 当前节点会话检索与切换 | VCMD-002、WKBN-035 |
| specs/desktop-workbench/spec.md | Vue 会话工作台命令中心 | 工作区与窗口操作直达 | VCMD-003、IVW-005、IVW-020、WKBN-035 |
| specs/desktop-workbench/spec.md | Vue 会话原生代码审查 | 能力和忙闲门控 | VREV-001、IVW-012、IVW-023、WKBN-044 |
| specs/desktop-workbench/spec.md | Vue 会话原生代码审查 | 四类目标与键盘返回 | VREV-002、IVW-023、WKBN-044 |
| specs/desktop-workbench/spec.md | Vue 会话原生代码审查 | 原会话跟随与结果隔离 | VREV-003、IVW-023、WKBN-044 |
| specs/desktop-workbench/spec.md | Vue 会话派生与受管工作树 | 派生路径与回执归属 | VFRK-001、IVW-003、IVW-023、WKBN-030、WKBN-041 |
| specs/desktop-workbench/spec.md | Vue 会话派生与受管工作树 | 独立分支与新建目录 | VFRK-002、IVW-023、WKBN-030、WKBN-041 |
| specs/desktop-workbench/spec.md | Vue 会话派生与受管工作树 | 归档和删除工作树的选择 | VFRK-003、IVW-023、WKBN-030、WKBN-041 |
| specs/desktop-workbench/spec.md | Vue 节点会话侧栏导航 | 目录树、置顶与搜索 | VSBR-001、WKBN-028 |
| specs/desktop-workbench/spec.md | Vue 节点会话侧栏导航 | 状态筛选与会话稳定 | VSBR-002、IVW-020、WKBN-022、WKBN-028 |
| specs/desktop-workbench/spec.md | Vue 节点会话侧栏导航 | 视图与节点隔离 | VSBR-003、WKBN-011、WKBN-028 |
| specs/desktop-workbench/spec.md | Vue 受控工作目录选择 | 跨平台导航与选择 | VFLD-001、IVW-023、WKBN-043 |
| specs/desktop-workbench/spec.md | Vue 受控工作目录选择 | 创建与错误恢复 | VFLD-002、IVW-023、WKBN-045 |
| specs/desktop-workbench/spec.md | Vue 受控工作目录选择 | 嵌套焦点与节点隔离 | VFLD-003、IVW-023、WKBN-043、WKBN-045 |
| specs/desktop-workbench/spec.md | Vue 消息复制与历史编辑 | 正文复制与消息信息 | VMSG-001、IVW-006、IVW-007、IVW-016、WKBN-024 |
| specs/desktop-workbench/spec.md | Vue 消息复制与历史编辑 | 编辑权限和二次确认 | VMSG-002、IVW-010、IVW-006、IVW-007 |
| specs/desktop-workbench/spec.md | Vue 消息复制与历史编辑 | 回退换代与重新发送 | VMSG-003、IVW-010、IVW-016 |
| specs/desktop-workbench/spec.md | Vue 工作台通用设置与可用性 | 工作树偏好与表单隔离 | VSET-001、WKBN-041 |
| specs/desktop-workbench/spec.md | Vue 工作台通用设置与可用性 | 快捷键与面板切换 | VSET-002、WKBN-019、WKBN-035 |
| specs/desktop-workbench/spec.md | Vue 工作台通用设置与可用性 | 功能可用性与版本摘要 | VSET-003、WKBN-001 |
| specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 原生恢复与风险 | VCTX-001、IVW-012、IVW-013、IVW-014、IVW-015、WKBN-051、WKBN-052、WKBN-053、WKBN-054 |
| specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 静默提醒 | VCTX-002、IVW-013、IVW-016、WKBN-046 |
| specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 顶栏工作区 | VCTX-003、IVW-019、WKBN-024 |
| specs/desktop-workbench/spec.md | Vue 会话上下文与未发送输入 | 未发送消息 | VCTX-004、IVW-016、IVW-006、IVW-007、WKBN-018 |
| specs/desktop-workbench/spec.md | Vue 主会话用户消息的工作区引用 | 安全识别前置文件引用 | VREF-001、WKBN-037 |
| specs/desktop-workbench/spec.md | Vue 主会话用户消息的工作区引用 | 显式定位实时工作区 | VREF-002、IVW-023、WKBN-026 |
| specs/desktop-workbench/spec.md | Vue 主子时间线工具输出 | 工具摘要和内联原文 | VTOOL-001、IVW-006、WKBN-003 |
| specs/desktop-workbench/spec.md | Vue 主子时间线工具输出 | 显式分段与归属隔离 | VTOOL-002、IVW-006、IVW-023、WKBN-003 |
| specs/desktop-workbench/spec.md | Vue 时间线与协作区卡片联动 | 任务进度 | VCARD-001、WKBN-036 |
| specs/desktop-workbench/spec.md | Vue 时间线与协作区卡片联动 | 文件变更定位 | VCARD-002、IVW-006、IVW-023、WKBN-025、WKBN-027 |
| specs/desktop-workbench/spec.md | Vue 时间线与协作区卡片联动 | 子代理待办与跳转 | VCARD-003、IVW-019、IVW-022、WKBN-004、WKBN-027 |
| specs/desktop-workbench/spec.md | Vue 前端本机偏好恢复 | 恢复本机偏好与存储失败 | VPREF-001、IVS-016、IVW-020 |
| specs/desktop-workbench/spec.md | Vue 前端本机偏好恢复 | 按节点选择最近目录 | VPREF-002、IVS-016、IVW-003、WKBN-043 |
| specs/desktop-workbench/spec.md | Vue 五区生产工作台 | 真实桥接与节点摘要 | VPRD-003、VPRD-005、IVS-002、IVS-009、IVS-010、IVS-014、IVW-001、IVW-016、IVW-004、IVS-012、VNOD-003、WKBN-001、WKBN-010、WKBN-011、WKBN-038、WKBN-039、WKBN-050 |
| specs/desktop-workbench/spec.md | Vue 五区生产工作台 | 宽窄布局与业务交互 | VPRD-002、VPRD-004、VPRD-005、IVS-011、IVW-016、IVW-020、WKBN-005、WKBN-020、WKBN-039、WKBN-050 |
| specs/desktop-workbench/spec.md | Vue 工作台的启动选择与运行归属 | 目录就绪与手选竞争 | IVS-012、IVW-001、WKBN-010、WKBN-011 |
| specs/desktop-workbench/spec.md | Vue 工作台的启动选择与运行归属 | 运行中断线或节点替换 | IVS-010、IVS-012、IVW-001、IVW-018、WKBN-010、WKBN-054 |
| specs/desktop-workbench/spec.md | Vue 工作台的命令确认与可信状态 | 创建和变更的精简确认 | IVW-003、IVW-004、IVW-012、IVW-013、VCFG-001、VCFG-002、WKBN-030、WKBN-040、WKBN-041 |
| specs/desktop-workbench/spec.md | Vue 工作台的命令确认与可信状态 | 配对批准与可信设备复核 | IVS-012、IVW-002、IVW-004、VGWY-002、VGWY-003、WKBN-013、WKBN-033 |
| specs/desktop-workbench/spec.md | Vue 工作台的命令确认与可信状态 | 未知执行结果与已认领附件 | IVW-003、IVW-004、IVW-017、IVW-018、VPRM-004、WKBN-022、WKBN-052 |
| specs/desktop-workbench/spec.md | Vue 工作台的同代分页、补齐与编辑 | 轮内翻页与共同边界 | IVW-004、IVW-008、IVW-009、IVW-011、WKBN-002 |
| specs/desktop-workbench/spec.md | Vue 工作台的同代分页、补齐与编辑 | 重置、缺口和失效 | IVW-009、IVW-011、WKBN-002、WKBN-054 |
| specs/desktop-workbench/spec.md | Vue 工作台的同代分页、补齐与编辑 | 编辑重发前后核对 | IVW-010、VMSG-002、VMSG-003 |
| specs/desktop-workbench/spec.md | Vue 工作台的变更可用性与历史字段 | 文件变化范围 | IVW-004、IVW-005、IVW-023、WKBN-025、WKBN-026 |
| specs/desktop-workbench/spec.md | Vue 工作台的变更可用性与历史字段 | 按字段和修订读取详情 | IVW-004、IVW-006、IVW-007、IVW-011、VMSG-002、VMSG-001、VCTX-004、WKBN-003 |
| specs/desktop-workbench/spec.md | Vue 工作台的变更可用性与历史字段 | 过程展示与主题名称 | IVW-019、IVW-020、WKBN-019、WKBN-024 |
| specs/desktop-workbench/spec.md | 协作区子代理详情与 Esc 往返焦点栈 | 子代理详情、共用受控消息、四档密度与取消归属提示 | WKBN-027、VAGT-001、VAGT-002、VAPP-003 |
| specs/desktop-workbench/spec.md | 协作区子代理详情与 Esc 往返焦点栈 | 关联文件跳转代码审阅窗、「返回子 Agent」按钮与 `Esc` 往返栈及窄视口零溢出 | WKBN-027、VAGT-003、VSTG-003 |
| specs/desktop-workbench/spec.md | 单一事实源 @ 文件引用、附件租约与活跃回合排队停止 | 文件引用、16 MiB 附件校验、纯引用与纯图片、活跃回合排队和窄视口 | WKBN-037、VPRM-001、VPRM-002、VPRM-003、VPRM-005、VPRM-006、IVW-013、IVW-016 |
| specs/desktop-workbench/spec.md | 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦 | 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失 | WKBN-005、WKBN-006、WKBN-038、WKBN-039、VPRM-001、VPRM-003、VSMS-006、IVW-016 |
| specs/desktop-workbench/spec.md | 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦 | 新建会话、冷会话切换、聚焦输入框与键入草稿全程零预热脉冲 | WKBN-005、WKBN-036、WKBN-046、VCFG-001、IVW-013 |
| specs/desktop-workbench/spec.md | 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒 | 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector` | WKBN-008、WKBN-032、VSYS-003、VSTG-003、VWIN-003、IVW-023 |
| specs/desktop-workbench/spec.md | 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒 | 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化 | WKBN-009、WKBN-039、VWIN-001、VWIN-002、IVS-010、IVS-011 |
| specs/desktop-workbench/spec.md | 三主题语义设计令牌、分模块样式隔离与受控单色矢量图标体系 | 三套主题切换、旧别名兼容映射、三平台安全区与受控单色图标零模糊渲染 | WKBN-019、WKBN-035、VAPP-001、IVW-020、VPRD-002 |
| specs/desktop-workbench/spec.md | 多节点工作台活跃回合状态机、防跳台守卫、复合键草稿租约隔离与零落库外部预览槽位 | 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖 | WKBN-022、WKBN-040、WKBN-054、VPRM-004、VEXT-002、IVW-017、VNOD-003 |
| specs/desktop-workbench/spec.md | 零 innerHTML 块级 Markdown 与流式词法着色渲染器 | CRLF 归一化、流式未闭合代码块词法高亮与危险链接安全降级 | WKBN-023、WKBN-024、VTLM-001、VTLM-007 |
| specs/desktop-workbench/spec.md | 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件 | 4 档过程展示密度过滤与专注模式保底可见规则 | WKBN-023、WKBN-024、VAPP-003、VTOOL-001 |
| specs/desktop-workbench/spec.md | 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件 | 多题左右翻页 `ElicitationCard` 推荐预选计数隔离、自由取消与终态锁定回显 | WKBN-023、WKBN-024、VGAT-003、VGAT-005 |
| specs/desktop-workbench/spec.md | 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件 | 双形态 `ApprovalCard`、只读 `PlanChecklistCard`、`TurnFileChangesCard` 与气泡非对称操作 | WKBN-004、WKBN-024、WKBN-046、VGAT-004、VCARD-001、VCARD-002、VCARD-003、VMSG-001、VMSG-002、VCTX-004 |
| specs/desktop-workbench/spec.md | 会话顶栏工作区拓扑胶囊、顶部唯一待介入聚合提醒条与冷历史锚点分页画布 | 顶栏工作区拓扑与密度切换、顶部唯一提醒条定位与冷历史滚动锚点保真 | WKBN-024、WKBN-046、VCTX-002、VCTX-003、VTLM-009、VAPP-003 |
| specs/desktop-workbench/spec.md | 右侧工作区文件与子 Agent 检视面板 | 右侧文件标签页筛选、截断提示、刷新与目录变更色点聚合 | WKBN-025、WKBN-026、VFIL-001、IVW-005 |
| specs/desktop-workbench/spec.md | 右侧工作区文件与子 Agent 检视面板 | 单击文件行直达代码审阅窗与悬浮 `@` 一键加入输入框引用芯片 | WKBN-026、VFIL-003、VPRM-002 |
| specs/desktop-workbench/spec.md | 右侧工作区文件与子 Agent 检视面板 | 右侧子 Agent 标签页展示委派列表、状态圆点、驱动徽章与详情入口 | WKBN-026、WKBN-027、VAGT-002、VCARD-003 |
| specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 顶栏仅保留源码与 Split 双视图及变更导航、上下文折叠、换行、搜索与 `[`/`]` 切换 | WKBN-025、WKBN-026、VFIL-002 |
| specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 实时工作区双源透明加载、并发竞态隔离、安全拦截与已删文件引导 | WKBN-025、WKBN-026、VFIL-001 |
| specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 不可变轮次快照模式消费内联预览或 `diffBlobId` 并与实时工作区完全隔离 | WKBN-025、WKBN-027、VFIL-002、VCARD-002 |
| specs/desktop-workbench/spec.md | 双栏只读源码与 Split Diff 代码审阅工作台及双源加载 | 新版行号单击与 `Shift + 单击` 区间连选生成 `@relative/path:Lstart-Lend` 引用且禁止旧版坐标引用 | WKBN-025、WKBN-026、VFIL-003、IVW-013 |
| specs/desktop-workbench/spec.md | 左侧「节点-目录-会话」三级可折叠导航树、筛选与断连重连 | 三级导航树折叠、跨平台同名目录消歧、状态筛选、超 3 条折叠、断连探针与底部设置入口 | WKBN-028、VSBR-001、VSBR-002、VSBR-003 |
| specs/desktop-workbench/spec.md | 防脉冲单驱动外部原生会话按需懒加载与零落库双路径接管 | 零自动扫描、单驱动懒加载与不支持降级、零落库预览与双路径接管 | WKBN-007、WKBN-029、VEXT-001、VEXT-002、VEXT-003 |
| specs/desktop-workbench/spec.md | 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除） | 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出 | WKBN-030、WKBN-041、VSMS-002、VFRK-001、VFRK-002、VFRK-003、VCFG-001、IVW-012、IVW-004、IVW-013 |
| specs/desktop-workbench/spec.md | 分组设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理 | 四级 `AccessScope` 裁剪、环境节点启停与失败关闭配对码擦除 | WKBN-031、WKBN-032、WKBN-035、VSYS-001、VNOD-001、VNOD-003、VWIN-003、WKBN-022、WKBN-054、IVS-012 |
| specs/desktop-workbench/spec.md | 分组设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理 | 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销 | WKBN-013、WKBN-017、WKBN-033、VGWY-001、VGWY-002、VGWY-003 |
| specs/desktop-workbench/spec.md | 能力驱动的悬浮弹性输入坞、零预热状态栈与归档离线保护 | 能力组合动态显隐、配置更新、任务进度条状态、零预热脉冲及归档离线保护 | WKBN-036、WKBN-046、VCFG-001、VCFG-002、VCFG-003、VCARD-001、IVW-004、IVW-012、IVW-013 |
| specs/desktop-workbench/spec.md | 本机与远程节点统一受控目录浏览弹窗与假预设清理 | 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互 | WKBN-043、VFLD-001、VFLD-003 |
| specs/desktop-workbench/spec.md | Codex 超集原生内联代码审查（session_review）受控交互入口 | 能力权威门控、四类目标受控弹窗与双内核全链路交互闭环 | WKBN-044、VREV-001、VREV-002、VREV-003 |
| specs/desktop-workbench/spec.md | 目录浏览弹窗统一「新建文件夹」交互、前端预校验与嵌套焦点栈保护 | 新建文件夹纯模型校验、Mock 权限/冲突处理与双内核本机/远程创建交互闭环 | WKBN-045、VFLD-002、VFLD-003 |
| specs/desktop-workbench/spec.md | 桌面工作台 URL 模式网页授权安全确认卡与未知反向请求只读诊断提示卡 | 本机 URL 网页授权确认交互、远程只读引导隔离与 DiagnosticNoticeCard 只读防 XSS 渲染 | WKBN-047、VGAT-006 |
| specs/desktop-workbench/spec.md | 桌面工作台接入图像/外部会话能力边界并清除非图标领域硬编码 `"codex"` 特判 | 图像附件能力边界前端拦截、外部会话能力提示及全组件去 `"codex"` 特判验证 | WKBN-048、WKBN-049、WKBN-050、VPRM-003、VEXT-001、IVW-012 |
| specs/session-execution/spec.md | 同主体断开与重连时临时附件的归属和清理 | 最后断开与新暂存的三种时序 | IVW-018、IVL-001、IVL-002 |
| specs/session-execution/spec.md | 同主体断开与重连时临时附件的归属和清理 | 连续重连与迟到操作隔离 | IVW-018、IVL-002、IVL-003、IVL-004、IVL-005 |
| specs/session-execution/spec.md | 同主体断开与重连时临时附件的归属和清理 | 旁路先上传与已授权连接接手 | IVL-001、IVL-003、IVL-004、IVL-005 |
| specs/acp-driver/spec.md | 外部 Rust 驱动的源码迁移基准 | 迁移前后编译与运行时兼容 | HAPI-001、IVS-001 |
| specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | IMB-025 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 执行事实及公开块往返 | IMB-025、IVW-006 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 分段追加与独立读取预算 | IMB-025、IVW-006、IVW-007 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 共享对象与失效引用 | IMB-025、IVW-007 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 旧数据与来源可信度 | IMB-025、IVW-007 |

[wp7-d18]: ../../../../testing/fixtures/d18/fulltext-positive-v1.json
[wp7-adr-0049]: ../../../../docs/architecture/decisions.md#adr-0049-windows-主窗口剪贴板只写权限
[wp7-preview]: ../../../../clients/tests/e2e/vue-preview.spec.ts

## Cases

### IMB-025 外置与预算

- 用例级别：L5/L6（Windows 专项必验，展示库、独立节点、Vue 实窗分别判定）
- 操作步骤：显式修订 session-transcript 的原用例。对本版新收到的公开文本分别检查展示窗口和原文。只用全新隔离根，核对受测提交、二进制摘要、[固定样本][wp7-d18]及独立生成的预期字节。两条记录含四个不同字段，分别为 `tool_call` 的 `message`、`tool_input`、`tool_output` 和 `unknown` 的 `message`。仅监督端和写端可构造样本，读端不得从预期值补数据。
  - **批次与事务**　按 TRNS-002 走真实展示库写队列。对 ToolCall、Unknown 分别在同根、同代际、同作用域、同锚点连续投递 2 条及 65 条有效小增量。固定批量上限 64，用受控长窗口排除计时干扰，最后显式刷净。另在两条之间插入刷净作对照。独立用默认 50 毫秒、64 条实测连续输入及不足一批后静默。记录每批事件数、起止时间、触发原因和 SQLite 数据写事务的开启、提交与回滚次数。缺口登记等维护事务单列，不能从最终行数或总耗时推算。
  - **交错与确认**　同批及跨批交错多根、主子、普通消息和工具更新。依次追加、替换再追加，分次只给正文、输入、输出或状态，区分缺字段与显式空值。对照逐次刷净的结果，逐事件核对来源序号、修订、实收字节、提交回执和预算占用。另测同锚类型冲突、批内写失败及未参与失败批次的正常根。
  - **窗口与分段**　按 TRNS-013～016 和 IMB-024 对照单批、同锚跨批追加、替换、主子重复工具、消息、公开推理、差异、计划与关键状态。混入跨会话重复 PNG、伪装 SVG 和错误魔数。独占执行 `transcript_anti_bloat_host` 中显式忽略的 `imb_025_per_field_writes_list_page_and_detail` 和 `imb_025_unknown_before_reopen`。后者保持默认窗口、同一锚点两次各写入 `part-{seq}`、五万次 `界🌱`、`尾-{seq}`，逐次刷净。在原库和连接仍打开时先查列表、分页和全部详情，再停机重开对照。记录写入量、解压量、序号和缺口。
  - **边界与故障**　测 65535、65536、65537 字节及超展示上限一个字节。另在本版合成副本上压低还原限额，在节点和展示库两级队列核对 32 MiB 在途预算的共用、耗尽及释放，破坏或移除中段、模拟提交失败和刷盘前中断。按 IMB-026 对照冷态精简、分叉共享、回退、删除及末引用失效（核实冷态精简清除展示外置指针与 `text` 分段后仍保留 `raw_message` 原文分段、`witness` 校验分段与仍被有效引用的共享压缩对象，另留全局零引用时的物理回收正对照），按 IVW-007 取消续读、替换修订或撤权后放行迟到段。对缺源或仅余预览的条目核对状态。IMB-023 的旧数据迁移不在本次专项范围。
  - **展示库跨进程**　Windows 下将 `TEMP`、`TMP` 和 `CARGO_TARGET_DIR` 指向专用目录，执行 `node testing/d18/store.mjs`。写进程向真实展示库提交，刷净并正常退出后，才启动独立读进程。只传根会话、代际、条目键和修订，核实同一库、同一水位和无写入缺口，逐字段取到末段及流结束。
  - **节点重启与实窗**　在独立的 `d18*` 测试根使用其 `target` 作构建目录，离线构建正式 Vue 资源后执行 `node testing/d18/build.mjs`、`node testing/d18/node.mjs <测试根> --desktop`。核对生产节点、嵌入同版 Vue 资源的 Tauri 观测副本及独立 WebView 配置。仅替换下行程序为离线 ACP 驱动。主、对照会话各提交一次，核对实际启动参数和协议请求。待两轮结束，关窗并有序停止前台节点。确认退出后用同版新进程打开同一隔离根。从正常历史页取得实际引用，交错调用 `history_detail`。另请求错误会话、修订、字段及越界偏移。
  - **连续性**　在重启后的节点上连续两次新开实窗。先浏览，再交错点击四字段的展开及继续读取。逐段采集实际渲染文本，另核请求和回执。分别收起重展、切至对照会话再返回，重读两个正文首段。比对冷读前后两库业务记录、驱动活动和历史水位。按 VMSG-001 回归普通复制并检查未恢复 TXT 另存为。记录进程身份、时序和退出码，核验本轮资源回收。观测副本不得打包，不使用安装版、已有用户数据或真实模型。
- 预期结果：展示窗口仍受独立上限保护，按 UTF-8 字符边界保留首尾并精确统计窗口省略量。原例终序为 2，展示头尾分别为 104841、157260 字节，含标记共 262141 字节，省略 437921 字节。新写入的可用原文引用报告 700022 字节且无实际丢弃，重开前后均能完整读回。核心消息、公开推理、差异及关键事实保真，计划与审批保留原语义。合法图片去重、各自授权，伪装载荷不提取。压缩对象只复用一致内容，追加不重写已封存段。
  - 无超时、冲突或中途刷净时，2 条同批只提交 1 笔数据事务，65 条按 64、1 分两批提交 2 笔。中途刷净隔开前后两条。默认窗口从批首计时，后续更新不延长窗口，未满批静默后自动落盘。同锚仅留一条最新记录，追加有序、覆盖语义保持，未提供的字段不丢失，各根与主子互不串写。原文逐事件核验，事务提交后才确认成功并释放相应预算。冲突不覆盖已保存原文，失败事务无部分提交或虚假确认，失败后释放预算，缺口与水位按受影响的根和代际核对，正常对照根无缺口。
  - 正向样本列表和预览页零正文解压，详情每次返回 1～65536 字节，解压至多 131072 字节，读取不写对象。每段绑定同会话、代际、作用域、条目键、字段和修订。从偏移 0 按实际解码字节连续推进，末段恰达 700022 且无下一偏移。四字段分别逐字节和 SHA-256 一致，含跨段多字节字符、原换行、末尾标记、制表符和两个空格，总计 2800088 字节。展示库、节点、两轮实窗各自独立满足，不以摘要或预览代替正文。
  - 每轮实窗点击前零详情请求，四字段各 11 段共 44 段，另两次首段重读从零开始。控制帧不超过 256 KiB，每字段最多显示四段，末段后无续读，切换后不混用其他会话或字段的内容。实收启动参数与登记值一致，正文无注入，无额外配置覆写。冷读无新增驱动启动、探测、原生恢复、重发或业务写入。普通复制保留，无专用另存入口。正向样本读写进程均正常退出，强杀、超时或缺少清理证据不计通过。
  - 合法共享引用仍可读，失效、越权、错配和越界请求拒绝。缺源、损坏、写缺口、精简与读取失败可区分，无假完成或用预览补造丢失内容。超出在途预算时显式报缺口，提交后释放占用，不能以窗口代替原文。提交失败及中断不越过已提交水位，缺口重开后可辨。取消与迟到结果不污染新目标。冷态精简后仅移除展示侧外置指针与 `text` 分段，原文分段、校验分段及仍被有效引用的共享压缩对象完整留存；旧折叠前修订拒读，新修订在冷重开前后均完整读回本版保留的原文且重复精简严格幂等；仅当全部引用解除归零（如非共享独占 `tz-*` 折叠或彻底硬删）时物理对象才被清理回收。

### IVS-001 三方基线与逐批差异

- 用例级别：L5
- 操作步骤：核对 `d194c78e`、`fc0232cf`、`8e94db30`、清退前的 `4477b1b0` 及受测 SHA。比对入口、生产资源配置、清退清单、测试与各批差异，追溯已有基线记录和原失败。干净检出当前版本执行 `npm run check:spec`、`cargo check --workspace --locked`、`npm run build:web`。核对 #594 的角色、输入校验及测试。逐项比对 crates、src-tauri、Cargo 清单和锁、契约与生成物、构建和包装脚本，包括新增文件及生成差异。
  - 按相同输入复核已知失败和受影响的存量用例。对照 `d194c78e` 及当前分支的外部消费者、生成协议、事件、命令、特性和版本窗口，单列 HAPI-001 指定的冻结消费者与现行消费者。对已取代的局部分支附生效规格、版本和替代断言，核对旧拒绝路径。
  - 按 D-14 和 HAPI-001 对照 #582 前后的两份冻结源码、迁移说明和当前独立示例。分别检查旧工厂未声明能力时的原有调用、下行参数、配置与缓存行为，以及客户端帧与生成物。
- 预期结果：普通生产图由 `vue/index.html` 加载 `vue/main.ts`。无旧入口、专属实现、样式、模拟传输、插件、依赖、专用测试脚本或运行时分流。纯协议客户端、共享断言与原生核验仍可执行。保留 #594 和原工程门禁。后端默认零变动，任何例外均有先行的契约或复现、客户端方案不足、最小范围、独立提交、兼容与回退证据。按 [ADR-0049][wp7-adr-0049] 核对唯一新增的主窗口只写权限。不得扩大其他权限、按驱动批量回填会话能力或改变数据归属。既有失败保留原判据，单列新增退化。
  - 整合不得改变既有协议或扩大不兼容范围。旧消费者编译失败保留实际错误。仅凭旧基线也失败不能免除仍有效的兼容义务。无法确认适用性时保留待决，不能报通过。
  - `45d15eef` 只界定外部 Rust 源码迁移。R1-HAPI-01 保留迁移前示例在迁移后缺字段的编译失败。迁移后基准、旧驱动调用和运行时协议仍须验证。未说明的额外不兼容仍阻断。

### IVS-002 唯一生产构建与独立预览隔离

- 用例级别：L5
- 操作步骤：从干净检出仅执行 `npm run build:web`。另在两个独立根分别按生产→预览→生产、预览→生产→预览执行，预览用 `npm --prefix clients run build:preview`。每次核对两目录的相对路径、逐文件摘要、HTML、模块图、CSS、静态与异步块，抽查触发懒加载后的实际请求。另用 `npm --prefix clients run dev:preview` 在 5175 核对手工开发预览入口。在两内核访问生产 `/` 及历史参数与路径，如 `/?smoke=1`、`/?composer-preview=1`、`/vue.html?picker`。按 [Vue 预览用例][wp7-preview] 在两个内核分别加载 4176 的构建预览与 4177 的开发预览。页面脚本执行前为原生桥全局变量设置读写均计数并报错的观察点。记录模拟端口调用、请求和页面错误，打开只读会话并触发非缓存 `pagehide`，核对引导、监听、订阅与快捷键计数。构建预览另测宽窄窗重复装卸和缓存保留。正常观测结束后，分别在构建预览主动读取、开发预览主动写入测试观察点，核对拒绝及对应计数增量。生产另测无桥和 IVS-009 的真实桥。
- 预期结果：默认命令只构建 `clients/apps/desktop/dist/web` 正式 Vue，Tauri 的 `frontendDist` 仅指向 `../dist/web`。另行构建的预览仅写 `dist/vue-preview`，重建任一图不改另一图。两种预览均只用 `preview/bridge.ts` 的模拟端口。每次加载仅引导一次，只读内容可见，不显示原生窗口控制。从加载到卸载，原生桥读取和写入均为零，无页面或控制台错误。仅开发预览允许同一回环开发服务的热更新连接。缓存保留时计数不变，非缓存卸载后监听、订阅与快捷键归零。两组测试侧反向对照均须被拒绝，各自对应计数仅增一，与应用读写分列。生产图及其全部请求不含预览、示例数据、替身和旧框架，旧参数或路径不能打开这些功能。无桥明确不可用，真实主窗单次装配且功能可用。没有旧输出备选、双框架开关或备用启动路径。

### IVS-003 单入口静态检查与漏扫反例

- 用例级别：L5
- 操作步骤：执行 `npm --prefix clients run check:static` 和产物检查。按 DESK-006 核对 desktop-layout、workspace-boundaries、security-boundaries、vue-boundaries、client-licenses、production-build 与 `crates/node/tests/agy_acp_guardrails.rs` 实际扫描的文件集合。以独立合成副本逐一移除扫描入口、漏列组件、共享模块或协议与原生检查对象，或加入普通脚本、`script setup`、模板和测试类型错误，样式越界、原始 HTML、反向依赖、别名转导出、动态导入预览、纯协议包引入 DOM 或 Tauri、按厂商决定能力的反例。保留合法对照和单独改动无关原生目录的观察。
- 预期结果：每个反例必须被对应规则检出，记录目标文件及诊断，其他原因导致构建失败不算命中。正常图的两包结构、依赖方向、类型、受控组件、语义样式和图标合格。扫描覆盖入口、Vue 单文件组件、共享模块、协议和原生边界。前端编译与热更新排除原生目录。移除旧框架规则不减少当前适用文件或放宽危险调用检查。

### IVS-004 同版干净检出与生产回归

- 用例级别：L6
- 操作步骤：在 Windows、macOS 和 Linux 分别对同一干净 SHA 按两锁安装，运行 `npm run check:spec`、`npm run check:web`、`npm run build:rust`、`npm run check:rust`。核对 CI 实际调用和各平台桌面编译、双内核报告、过滤及跳过项。按 DESK-006、WKBN、WHS 及 DREG-012 对照逐项业务回归。IMB-002 继续核对工作区外客户端、单独建包与生产特性图、三平台触发条件和两核连接恢复，原框架动作改在 Vue 界面执行。
  - **整合**　在 Windows 完整执行以上各项，并按发布架构对 Linux、macOS 运行适用的目标检查。核实 `rustup target list --installed`、目标工具链和系统库，按目标执行 `cargo check --locked --workspace --all-targets --all-features --target <三元组>` 及相应 `cargo clippy` 静态检查，另核常规桌面、显式嵌入及无头依赖图。逐包列覆盖目标、特性、构建脚本和目标代码实际编译情况。**发布**　在 Linux 和 macOS 原生环境分别完整执行上述同版流程。
- 预期结果：唯一生产图通过编译、静态、单元和双内核回归，预览隔离。五区工作台、默认明亮白昼、快捷键、排队停止、工作区、设置、断线恢复和权限均按现行场景验证。Rust 层级、依赖、治理和协议漂移检查有效。分别给出平台与用例数，未执行的平台不能由交叉编译替代。
  - 整合需 Vue 生产及独立预览的全部适用检查、双内核结果与三个目标的有效覆盖。仅依赖图、仅已安装目标、缺 SDK 的未完成编译不得代签适用的目标编译。另两平台的原生运行结果独立判定。

### IVS-005 原生授权和敏感信息边界

- 用例级别：L5/L6
- 操作步骤：核对现行 src-tauri 的配置、命令登记、主窗白名单、CSP、导航限制与 DESK-004/005/007/012/022。用仅嵌入 Vue 生产图的真实壳和隔离节点检查本机及远程附件分段读取、非本窗与不匹配来源的拒绝、失权后下一段和同名跨节点文件。向可见文本、外链、诊断、通知、错误和拒绝回执加入合成敏感标记，核查 DOM、日志、持久化、测试快照和外发请求。 对照 043b2cae 逐项比较授权及 CSP，验证主窗口显式复制、非主窗口、失焦、超限、读取尝试和独立预览隔离。
  - **整合**　在 Windows 上实启正式桌面和独立节点，另以测试身份在隔离节点按既有准入经过受控加密连接，分开记录真实窗口请求、原生连接池、节点和替身的命中。**发布**　另按 IVS-012 在独立设备获授权后复验远端各项。
- 预期结果：仅原有窗口、授权来源和目标可读，分段及安全响应头正确，主动格式不执行，拒绝不泄漏内容。原生权限仅新增 `allow-desktop-write-clipboard-text`，18 个桌面命令与 DESK-004 精确一致。仅允许 Windows 本地前台主窗口显式写入至多 16 MiB 的 UTF-8 文本。无读取能力、宽泛插件授权、CSP 放宽、任意外部导航、原始 HTML 注入、凭据或敏感正文泄漏。远程会话不落客户端数据库。显式预览、复制只触及用户选择的内容。
  - 本地、远端、撤权及拒绝路径已有可执行验证均须完成，独立设备缺席仅保留其现场条件。不得以伪授权或绕过窗口检查补齐。

### IVS-006 依赖准入及供应链

- 用例级别：L5
- 操作步骤：核对 Vue 生产、独立预览及开发依赖、根与 clients 清单、锁和安装树、许可、三平台兼容及构建脚本。执行 npm audit --audit-level=high、npm --prefix clients audit --audit-level=high 和 npm run check:supply:rust。允许等价的 Rust 补验按 docs/architecture/dependencies.md 核实公告、索引和撤回状态后再运行 npm run check:supply:rust:offline，单列在线结果。
  - 按锁文件差异追溯到实际构建、运行及测试工具，核对两级清单、安装树、锁及交付闭包中框架、插件、组件库和间接依赖的实际消费者，另核外部驱动独立环境与安装包内容。保留原失败和本次有效输入下的复核。
- 预期结果：依赖有消费者且符合准入，不保留 SolidJS、其专属插件、组件或打包工具。两次 npm 审计均取得当前服务结果。Rust 公告、禁用项、许可证、来源和撤回检查覆盖本版锁与特性，离线输入距官方核实不超过 24 小时且满足更严时效。源不可信、内容变化或检查被跳过不能通过。正式在线要求不由缓存抵销。
  - **整合**　当前主仓、客户端及本次引入的直接与传递依赖符合准入，工具输入可信。**发布**　仅经锁、依赖链和制品比对证明独立且未由本次带入的外部环境审计问题交原专项。不得执行未获准入的外部程序。

### IVS-007 全历史敏感信息检查

- 用例级别：L5
- 操作步骤：按当前 CI 的 Gitleaks 配置在完整历史隔离检出核实历史范围、规则和例外，执行全历史扫描并确认包含受测提交。单独核对整合差异、迁移的样例、已撤销路径和忽略项，报告仅保留脱敏类别与数量。
  - 将完整历史基线和受测提交按同一规则复核。逐项确认首次引入、现版是否仍使用、是否迁移或扩大暴露，比较脱敏计数和判定依据。
- 预期结果：扫描覆盖完整历史且符合现行门禁，清退后无失效例外，未扩大白名单。基线 BR-07 与本次新增项分列，历史扫描失败不能用仅差异扫描覆盖，历史缺失不报通过。
  - **整合**　全量与差异均须取证，新增、扩大或无法排除的敏感信息风险一项即阻断。**发布**　仅已证实与整合无关的历史扫描治理保留原失败按原规则复验。不得忽略新发现、扩大例外或改写整仓扫描结果。

### IVS-008 无头节点、工作区外客户端及普通桌面

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。在三平台按 README 单独执行 cargo build --locked -p auriga-node --bin auri、cargo fetch --locked 和 node testing/ci/client-consumers.mjs。独立启动无头节点，分别运行普通桌面和明确启用 in-process 的独立构建。交叉核对生产依赖图、实启进程、握手与 m3_desktop_shell、m4_desktop_multinode_and_remote_mode。模拟锁被占、身份和协议不匹配、已连接后失联。另按 NPKG-002 第 4 步分开测 Release 基准和同版普通发行 `auri`。独立预热后依次用五个全新数据根，每轮从创建进程前开始连续计时，完成管理连接 `Hello`、`Welcome`，发出 `HostStatus` 并实收匹配响应才停表。保留每次重试、总时长、身份、状态匹配与退出证据。同根复启、已有节点管理附着另记。
  - **整合**　在 Windows 独占相同环境逐项执行，并与匹配旧版按同架构、相同数据规模、缓存冷热和采样口径对照。对照 NPKG-Q01 的常规与长目录记录，逐项核对程序位置、数据根、工作区、工作目录、错误与资源回收。Linux、macOS 核对适用目标编译、静态条件及能运行的分项。**发布**　另两平台原生环境按相同流程完整取样。
  - **D-15**　以下为原触发条件与修复后复验要求，修复前保留已知失败，不重复同条件专项。按 DAEM-005、NPKG-005 原时限和路径矩阵实测同根兼工作目录与分离工作区的强杀恢复。另固定短数据根，用普通 Windows 实窗和独立节点在 64、237、264、282 个 ASCII 字符的工作目录分别创建会话并发送，另对照同为 264、282 字节的多字节目录。核对实际路径、字节数与 UTF-16 单元数、受控 ACP 工作目录、实收输入、回执、历史、草稿和进程回收。独立进程创建诊断与产品结果分列。
  - **D-16**　对同一隔离数据根以常规和扩展写法分别启动。运行中用启动时的写法验证桌面附着与管理状态，另以另一写法查询并争锁，设异根对照。正常停止后交换写法重开，反向再测。对照既有端点标识、节点身份、锁、双库实际写入与读回、文件实体及旁文件状态。
- 预期结果：无头节点无图形依赖，工作区外客户端组合可用，普通桌面不链接 Node，独立运行的两程序各有明确身份。每连接只有一次准入，附着失败显示脱敏错误，无替代节点、删锁或自动嵌入。显式嵌入与普通版分别有证。管理连接获 `LocalAdmin`，五个新根每轮完整管理状态往返含等待和重试均 ≤500 ms。仅进程已起、端点可连、握手完成、个别快样本或分段诊断成功均不足以判定通过。
  - 整合保留原阈值、逐轮值和原失败。仅已证明同条件既有、与本次无关的启动或占用超限交原性能专项按原阈值复验。新退化、无法归因的明显差异和功能异常阻断整合。长目录失败属功能结果，单列是否改变支持范围、启动身份和数据安全，不得按耗时豁免。
  - **D-15 / D-21**　原同根组的 10 秒时限、工作目录矩阵、系统码 267 和数据保护证据继续保留，用于界定支持范围和复核实际拒绝分支。当前整合不要求通过所有超长工作目录。遇到系统无法确认驱动启动时，Vue 必须提示提交未完成，保留正文，要求重新选择附件，不自动重发，也不切换到短路径、别名目录或替代目录。原始失败不得改写成所有长路径均已通过，通用未知结果不得伪装成确定的系统拒绝。
  - **D-16**　保持端点标识规则，按启动写法附着与查询同一节点，异根隔离。运行中换写法查询的限制及原失败单列，不要求跨写法互通。两种写法均不得绕锁或产生第二写者。交叉重开仍用同一身份和同一份双库，内容无丢失或重复。文件查询失败或旁文件暂未出现须留证，不能代替实际同库、同锁与重开的核实。

### IVS-009 三平台 Vue 程序身份与冷启动、热附着

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。在三平台真实图形会话构建默认 Vue Release 桌面与独立节点，分列同源 Vue 普通构建、专用观测程序和 Windows IVS-013 核实的解包程序，各自保留独立来源，核对资源摘要、嵌入位置、窗口、两程序 SHA-256、进程号和创建时间。按 NPKG-007 第 1 至 3 步分组。另以同版专用观测程序逐轮记录三种启动条件下的业务响应与附着时序，交叉核对普通窗口。先按 DESK-003 串行测新根冷启、有合成历史的原根完全停机后复启、活节点热附着各五轮。每轮记从 `boot_t0` 到 `connect_or_spawn` 返回的 `attachHandshakeMs`、到主窗调用 `desktop_bootstrap_state` 的 `firstReadyMs`，父进程另计创建前到 `--smoke-exit-after-ready` 退出的总耗时。再去掉自动退出参数，按上述三组分别启动普通窗口，每组五轮。从进程创建前计到首个可见业务控件实际响应，另记从启动到活节点附着握手完成的累计时间，实收下行并完成授权操作。冷启前证明旧节点已退出、端点不可用且锁可重获，热组开始前证明节点已就绪，整组结束才停机。
  - 普通热附着组仅在其桌面进程启用独立诊断，记录启动前日志边界，正常退出后读取本轮新增的累计值，与两端进程身份和现场交互逐轮对齐。另验默认关闭、无记录、重复及错配。
  - **整合**　在 Windows 独占相同环境逐项执行，按架构、数据规模、缓存冷热和采样口径与适用的历史记录对照，不重启旧界面。分列本次正式构建与解包程序的冷启、原根复启、热附着样本及各自适用的基准。Linux、macOS 核对适用目标编译、静态条件及能运行的分项。**发布**　另两平台原生环境按相同流程完整取样。
- 预期结果：主窗仅显示本次生产资源，主窗获 `LocalOwner`，仅节点持有运行锁与双库。新根及已停原根仅拉起一个同目录同版节点，热附着复用原实例。DESK-003 新根五轮首次就绪及总时长中位数分别 ≤1500 ms，热附着累计耗时中位数 ≤300 ms。另按桌面规格逐轮核对普通窗口冷启至真实交互 ≤1500 ms、活节点热附着握手 ≤300 ms，新根及已有根复启分列留样。普通窗口、专用观测及解包程序的实测分列，不能相互代签。保留各轮原始值与失败，首屏回调不能证明可交互，中位数不能覆盖单轮超限。
  - 每轮有且仅有对应桌面进程从 boot_t0 到 connect_or_spawn 成功返回的有效累计值。缺失、重复、跨轮或异常结果不补值，不能以回调、进程退出时刻或其他样本替代。默认关闭无新增诊断，记录无敏感内容。
  - 整合保留原阈值、逐轮值和原失败。仅已证明同条件既有、与本次无关的启动或占用超限交原性能专项按原阈值复验。新退化、无法归因的明显差异和功能异常阻断整合。

### IVS-010 真实壳刷新十次和迟到退订

- 用例级别：L6
- 操作步骤：使用 IVS-009 的真实 Vue 桌面和独立节点，在持续输出、待审及另一会话并行时建立基准。记录页、连接、订阅、监听和关闭守护的实际计数及唯一事件交付数。连续刷新十次，每次重新打开并跟随同一会话，穿插 pagehide、卸载和新页先完成订阅再放行旧退订、旧帧。另验旧页先释放、正常关闭和重新打开。逐次通过窗口及节点侧独立观测订阅，检查订阅前缀、活动实例、同一快捷键和关窗动作的执行次数。
  - 再让旧页 `desktop_bootstrap_state` 延迟，在非缓存的 `pagehide` 和卸载后分别返回成功及错误，并让新页先完成初始化。对照浏览器前进后退缓存保留页的恢复。分开记录观察注册、释放和有效回调数。
- 预期结果：R-02 每次稳定后同等打开状态下有效订阅回到基线，退出后该页订阅全部回收。新页标识不与旧页冲突，旧帧无效，旧退订不能取消新订阅。每事件仅应用一次，无遗漏、跳台、额外 Hello、重复快捷键或关闭拦截。原任务、进程与代际连续。只看到随机前缀或页面无重复行不足以证明原生回收。
  - 销毁后回到旧页的启动结果不得新注册或恢复窗口观察。新页和合法恢复页每种观察至多一份，计数和实际交付均匹配。受控迟到试验不能替代十次真实壳刷新和交叠退订。

### IVS-011 原生窗口操作、关窗与重开

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。分别在三个系统的真实 Vue 桌面中检查系统输入法组合、剪贴板成功与拒绝、平台安全区、窗口缩放和设备恢复。Windows 另查 tauri-windows 的原生拖动、右上 102 像素区域、最小化、最大化与还原。用窗口关闭键和系统关闭分别在待审或后台任务尚未结束时请求关闭，先取消，后确认，保持真实节点运行再开窗。另在隔离空闲根确认显式停机、受理后延迟断连与手动重连。
  - **整合**　Windows 上用系统实际输入与窗口动作验证，核实窗口句柄、可见状态、焦点、回调次数与独立节点。**发布**　对照 macOS、Linux 的真实窗口和系统输入逐项复验。若个别场景确需独立物理或人工条件，逐项保留缺少条件和替代方式无法给出同等证据的原因。 在隔离桌面用合成哨兵验证短文、长文、外部进程持续独占、解锁后再次点击及失焦。对照系统序号、外部回读和界面反馈，覆盖消息、路径与版本复制，不记录正文。
- 预期结果：Windows 三键与拖动可实际改变原窗口，关闭走原生 close()，每次只出现一个确认。取消仍可处理待办。关窗后节点、原会话和后台任务继续，重开后按授权接回同一进度。显式停机独立确认，受理不冒充离线。重连不接受旧授权和迟到事件。其他平台使用各自原生窗口操作，组合输入与 Esc 不误提交或关窗。 正常复制回读一致，独占或失焦时哨兵和序号不变且无成功提示。解除占用后仅在重新点击时恢复。
  - Windows 可操作的系统交互、关窗连续性和失权重连不因其他平台或设备缺席而后置。系统输入结果与网页合成事件分列。

### IVS-012 真实远端配对与受限身份

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。按 Windows 双进程指南的独立客户端与本人授权步骤，在隔离环境从远程关闭开始，使用同版真实节点、Vue 生产版和独立客户端。设备所有者现场核对模式、分组指纹和权限后明确批准或拒绝。分组验证会话客户端和仅通知角色、授权降级、共享实时订阅、附件、网络中断、旧游标、重新授权、撤销和关闭远程。另让本机已有任务在此期间持续运行。对照 `m4_desktop_multinode_and_remote_mode` 的旧代退订回归，在受控断网后记录真实重连代次，核对 IVW-004 的上行实参和下行事件归属，比较 C1 迟到退订与 C2 正常订阅、退订在原生连接池及对端的实际结果。
  - **整合**　按原生多节点、远程网关和 TLS 测试入口，使用隔离测试设备身份和现行准入执行可控的加密传输、权限改变、重新连接和迟到事件顺序。逐方向核对真实前端、连接池和节点的请求、订阅、批准来源、拒绝次数及下行。另在获准的隔离合成节点上，按 VNOD-003 分别主动断开、重连与确认移除。逐步检查真实连接池和同一桌面数据根的保存记录，主动断开和确认移除后分别同根重开并读取保存的节点目录。另由合成对端独立核对原信任登记和会话。留存存在性、身份匹配、计数与授权范围的脱敏结果，不记录标识、配置或密钥。　**发布**　另用独立真实设备与本人现场授权完成上述全程。
- 预期结果：真实远程连接经既有握手与许可，批准后权限来自受信快照。仅通知身份无会话正文、附件或审批权限。切换、撤权后旧订阅和迟到响应失效，同节点有效订阅按已应用位置恢复，其他节点任务连续。不得预写信任或以模拟批准替代本人核对。原生回归中直送连接池的 C1 退订被拒，真实窗口即使提前拦下旧退订，也须证明 C2 未收到。C2 能收到目标事件并按需停止，其他连接保持。原生回归、真实窗口与浏览器替身证据分列。主动断开只关闭原连接，桌面仍保存该节点，允许手动重连。确认移除后同根不再列出该记录。两种操作均不撤销对端信任、不删除远端会话，不改变其他登记。不得仅凭页面消失、连接关闭或没有观察到撤销请求推定持久状态。
  - 能在本地完成的授权边界和断网恢复必须取证。两类身份不得互相代签。缺少现场授权时保留真实配对未验，不能擅自批准。

### IVS-013 Windows 默认安装包构建和来源回读

- 用例级别：L6
- 操作步骤：按 NPKG-009 和安装指南在干净 Windows x64 检出执行 `npm run package:windows -- --out <新目录>`，独立留存摘要，再执行 `npm run check:package:windows -- --out <同目录> --scratch <另一新目录> --sha256 <摘要>`。输出均在工作树外。核对被取用的提交、构建清单、两程序和资源身份。按指南复核摘要不符、文件缺失和来源不符的隔离样本。
  - **整合**　运行 `node --test testing/ci/windows/workbench.test.mjs`。默认入口用独立全新目录 A、B 分别构建，需要样本时加 `--samples`。对 A 的核验另加 `--repeat <B> --repeat-sha256 <B 的独立摘要>`。逐一回读 `pair.json`、`assembly.json`、相邻清单、`checked.json`、安装表、嵌入库、CAB 成员与程序架构。在本次 Vite 构建时把正式模块图及全部输出文件的相对路径、摘要保存在网页目录外，与组包记录关联。将本次 `dist/web` 的 HTML、JS、CSS、图标和异步块等完整文件集及原始字节与构建记录、Cargo 实际依赖文件列出的资源路径和嵌入产物核对，逐项确认位于同一正式根。另在独立样本中，利用两图共用 HTML 的条件，在 Vite 生成正式记录后、组包首次取证前，把同一正式输出根的内容换成预览资源，核对首次组包的来源判定。再分别混入旧图或预览、指向同名异根、增删或替换文件、错配程序与构建记录、使用旧清单或撤销的 `--vue-candidate` 参数。保留未改动的正例。
- 预期结果：构建和核验均不接受选包开关。干净提交的普通构建只嵌入本次 `dist/web` 全部资源，无预览、旧入口、候选备份或运行时配置覆写。逐文件来源、依赖闭包、摘要与解包字节相符。即使 HTML 入口和目录都匹配，首次取证前换入预览内容也必须由独立的正式构建记录检出，禁止用已更换的网页生成自证清单。来源不符、混装、遗漏、增件、错摘要或旧包均在指定阶段被拒绝，不能运行拒绝样本。两次构建各有独立身份记录，差异按 NPKG-009 明确归因。
  - 将核验后与解包原始字节一致的普通 `auri.exe` 和 `auri-desktop.exe` 置于同一干净目录，仅用该对程序执行冷启、真实业务交互、关闭和热附着。程序身份、窗口资源、握手和任务连续性与本次制品相符。禁止混入观察程序。安装服务的实装、升级、修复、还原和卸载按 IVS-014、015 另验。

### IVS-014 Windows 实装与 Vue 入口辨认

- 用例级别：L6
- 操作步骤：**发布**　按 IVS-013 核实实际交付的 Vue 安装包来源、程序与资源摘要。仅在可还原且未预装的授权 Windows x64 隔离机按 NPKG-010 和安装指南实际安装，从登记的快捷方式启动，核实进程、资源与握手，活跃时关窗重开。
- 预期结果：**发布**　一次安装后两程序同目录，实际加载 Vue，身份、资源、重开进度和数据均与受核实制品匹配。不替换包内文件，不据网页、解包或独立可执行程序宣称已安装。缺少实际交付包或实装环境时保留未验证，不得据此声明已安装或可发布。

### IVS-015 Windows 安装服务维护与恢复

- 用例级别：L6
- 操作步骤：**发布**　在独立可还原快照按 NPKG-011～013 和安装指南逐项执行活跃任务期间升级、修复、卸载和维护期间启动。另用指南的专门故障包测移除旧版前后中断、事务回滚与接手、恢复登记清理失败，再用普通包验证正常升级、卸载和重装。逐次核实安装服务返回值、两程序摘要、进程、节点身份、配置和合法数据。
- 预期结果：**发布**　不强停任务，不静默混版，不在维护未完成时启动不一致组合。失败保留或恢复可用旧组合，恢复状态可核实。正常升级、卸载与重装保护身份、数据和配置。按实测包种类分别报告，故障模型与实际安装服务不得互代。

### IVS-016 Vue 首次使用与同版重开

- 用例级别：L6
- 操作步骤：**整合**　在 Windows 核实 IVS-009 同一受测提交的 Vue 正式桌面与独立节点。用 `Fresh` 模式从全新合成根和空白 WebView2 配置启动真实窗口。`fresh` 阶段核对初始状态，明确创建本机会话、发送合成消息并等待终态，设置阅读宽度和普通侧栏视图，核对成功创建后记录的本机最近目录。有序关闭窗口并停止节点，确认进程退出、锁可重获。`reopen` 阶段用原根、原配置和同一对程序重开。
  - 按[验证指南](../../../../testing/guides/vue-workbench.md)另用 `Paste` 观察制品和不计费的受控驱动，保留原节点与驱动运行时的关窗、热附着和新图发送检查。三份合成附件均已转正后，核实历史及正式引用，有序关闭桌面并停止节点，确认两进程退出、锁可重获。
  - 原进程均已退出后，测试侧仅在隔离合成根只读查询展示库，按原根会话核对 `session_blob_refs JOIN blobs USING (root_session_id, blob_id)`。将三项正式引用与原发送记录和已知合成输入的长度、摘要逐件对应，确认每件仅有一项正式引用。关闭只读连接。
  - 用同一对已核验的 `Paste` 桌面和节点程序、原配置和原根冷启动，核实节点取锁、身份及权限，从实际恢复的历史确认打开的是原会话。通过隔离测试输入仅向受控 WebView2 主窗传入已核验的本机附件 ID，按原权限经正式 `auriga-blob` 旁路逐件读取并与合成输入逐字节比对。两进程再次有序退出后，按相同只读查询复核引用归属及数量。历史正文不提供附件 ID，禁止猜测历史字段、让 WebView 直接访问数据库或修改协议及生产程序。
  - 两组分别核实制品和输入，逐次核对程序摘要、进程、实际界面、节点与原生会话身份、权限、历史条目及下行调用次数。停机后另用 `FreshScope` 和 `PasteScope` 在隔离副本演练恢复，控制库备份与匹配的展示库、附件分开核验。
- 预期结果：首次使用无既有会话和最近目录，偏好采用默认值。原根重开后身份、权限和会话归属保持一致，历史无丢失或重复，三类偏好恢复为已确认值。启动和重开不隐式创建、重发、执行任务或回写配置。
  - `Paste` 冷启动后每份附件均按原权限可读，内容与发送时的合成输入逐字节一致，正式引用的归属和数量不变。重开及读取无重复上传、自动重发、隐式执行或新增业务写入。热附着、直读本地文件或离线副本均不能代替原根冷启动后的实际读取。观察制品结果与普通桌面、实装验证分列。
  - 副本恢复后双库完整，历史、附件正式引用和实际读取的字节与对应源一致，源文件未变。无原密钥的恢复根按[宿主备份规则](../../../specs/host-daemon/spec.md)轮换节点身份，不继承旧设备授权。只核对备份结构或偏好文件摘要不能证明恢复成功。安装服务事务恢复按 IVS-015 另验。

### IVW-001 启动选择、手选优先与断线归属

- 用例级别：L5/L6
- 操作步骤：固定目录为本机、远端 A、B，逆序放行摘要、授权和探活。分别让本机仍在加载、可用所有者、仅管理员、离线、失败或缺失，远端组合会话许可、仅通知、离线及全部不可用。同步期间手选 B 后放行本机和 A 的旧列表。运行中给 B 建立待确认发送、草稿和未发附件，断开 B、撤权、重连同标识或重新登记，交付旧请求与推送。核对当前目标、授权、请求及存储。再分别把 B 的 C1 写命令和退订挂在真正发送之前，待同节点切至 C2 再放行。另让 C1 写命令已送达但未回执时断连，保留 A 和本机作对照。
  - 分别先触发 `device_revoked` 或 `auth_rejected` 和短时 `network_unreachable` 或 `heartbeat_timeout`。重连中穿插同代撤权告别、迟到的在线快照与下代同节点同会话重新授权，核对原稿、提及、临时附件、待发请求和跟随意图。
- 预期结果：等待本机可用性可判定，首选获准可用本机，其次按目录顺序选择首个获准可用远端，不按回包速度选择。无会话节点时明示离线和连接管理，保留按权可用的运维入口。手选后不跳回，目标始终可辨。运行中断线不自动切换或重放，旧正文、旧租约、待发内容和回执不进入新连接或其他节点。尚未发送的命令可在前端中止，若进入原生壳只能带 C1，由连接池拒绝，C2 零实收，旧退订不影响 C2。严禁在等待后改取当前代次。已发未确认按 IVW-003 提示结果未知，两组均不重发。
  - 明确失权保留原因并清除原目标的草稿和跟随意图，旧在线事件或将来重新授权均不能恢复。仅短断且重新确认原目标有权时可以恢复允许保留的内容和意图，附件须重新选择，无旧请求重放或跨会话影响。

### IVW-002 精简配对回执与较新设备状态

- 用例级别：L5/L6
- 操作步骤：结合 VGWY-002/003，用批准、降级、拒绝三组分离待审刷新、决定回执、device_list 与 paired_devices 推送。批准设备仅给 deviceId、role 和 authGeneration，拒绝无批准设备。依次更改 requestId、结果、设备、实际角色、授权代际、指纹、过期时间或撤销状态，另测缺字段、刷新失败、提交后权限变化和新撤销推送先于旧设备列表。
- 预期结果：待审目标、指纹、期限和角色在提交前再次核对。精简回执无需 revoked 或指纹，拒绝携批准设备判错。只有请求、结果、实际授权和可信设备的新鲜快照相符才确认可信，发现差异或未确认不报可用。较旧回执不能恢复已撤销权限，按原请求核对，不自动重新裁决。

### IVW-003 精简会话确认、随机请求号与结果未知

- 用例级别：L5/L6
- 操作步骤：在两个窗口和实际桌面重启前后分别执行查询、创建、改名和单项配置。创建只给 sessionId、generation，改名和配置只给 sessionId。先交付较新摘要，再给旧确认。用同标识不同代际、空标识、错误标识、无能力名单、缺代际重测。在发送、审批、配置和创建分别注入明确拒绝、receipt_unavailable、错配、已发未回时断连。与 IMB-014 对照，逐次记录请求号唯一性与节点实际执行次数。
  - 对归档、恢复和彻底删除分别注入明确业务拒绝、摘要在先、回执丢失、错配及派发后失联。保持另一同名会话可用并在旧回执返回前开启不同的操作。
- 预期结果：查询与新操作的标识在页面、进程和重启之间均不重复。精简回执仅核对原目标，标题、配置、能力及最近目录只按有效确认和相应授权状态更新。迟到或错配不覆盖较新摘要。已发未确认与明确拒绝可区分，未知提示先核实原节点，不用新号重试、不跨节点续发、不把未知当成未执行或已成功。
  - 拒绝给出明确原因，派发后无可信回执提示先核实原节点。新摘要不代替命令确认，无重复请求、虚报成功或清空其他操作。迟到回执不改变新状态。

### IVW-004 P-01 至 P-07 的共享客户端与 Vue 协议消费者

- 用例级别：L5
- 操作步骤：不设置协议导出更新开关，运行 cargo test --locked -p auriga-protocol --all-features，核对生成 TypeScript、JSON Schema、IMB-013、PROT-035 及共享客户端与 Vue 的静态检查。以生成类型直接检查 contract-types.test.ts 以及管理、创建、派生、目录、设置和网关夹具。在独立合同样本中对 `session_create` 的 `model`、`permissionMode` 和 `session_prompt` 的 `effort` 分别构造省略、显式 `null` 与合法值，检查生成类型和实际编解码。构造错误字段类型、读取已移除回执字段与错误历史选择器的负例，确认失败落点。对真实 FrameSessionTransport 测试订阅发送成功、延期和失败，旧页与新页共用事件总线，延迟旧帧和退订。用 Vue 生产桥接模块捕获 Tauri `invoke` 实参及注册的事件处理器。远端依次发查询、写入、摘要与会话流订阅、退订，记录 `desktop_remote_send_frame`，用 `auriga://remote-server-frame` 回送响应和推送。分别从命令与事件中去掉 `nodeId`、`connectionGeneration` 或 `frame`，并给出错节点、过期代次、匹配代次及本机帧。按 WKBN-001 和 `vue-directory.test.ts` 的预握手与续订条件核对完整实参。PROT-035 的工作区命令、字段、错误、权限和字节限制在共享层及当前 Vue 调用处逐一比对。
- 预期结果：协议 v1 的 48 种请求与响应按实际契约对齐，类型负例能报错，无手改生成物、宽泛断言或旧夹具多余字段掩盖差异。上述三个可选可空字段在协议层均接受省略和 `null`，不表示显式覆写。按 IVW-012 和 IVW-013 分别核对 Vue 实际选用的形式与受控下行实收。保持 onSubscribeSend、可选订阅前缀、changesAvailable 严格校验、未确认断连提示及 timeline-index 导出。新旧页只持有各自订阅，旧帧不串入新页，发送失败不误报就绪。远端上行与事件均具备 `{ nodeId, connectionGeneration, frame }`，出站身份取自发送发起时获准的 `RemoteNodeSnapshot`。缺参上行拒绝、节点零实收，缺参或不匹配的事件不分派，不按当前连接补值。匹配事件仅交给对应传输实例一次。本机 `desktop_send_frame` 与 `auriga://server-frame` 保持原契约。

### IVW-005 可用、不可取得、未知和截断的文件变化

- 用例级别：L5/L6
- 操作步骤：按 WGIT-005/006 在共享客户端和 Vue 实际调用处检查全部文件和仅变更请求。对普通文件、空变更集、有变化但统计不全的清单分别组合 changesAvailable 为 true、false、缺省及独立的截断标记。传入 null、字符串和数字作为反例。切换文件页、刷新、换节点同名会话、撤权及卸载后逆序返回旧清单，核对输入引用和历史差异。
- 预期结果：仅明确可用、完整且当前范围确无变化时称无变化。false 提示无法取得，缺省保留未知，截断独立可见，缺失统计不伪造。合法普通文件仍可筛选、读取和引用。非法字段判格式错误，迟到响应不改变新视图或历史快照。

### IVW-006 结构化展示、原始字节续读与有界回看

- 用例级别：L5/L6
- 操作步骤：按 IMB-019、IMB-024 构造同域同键异锚、主子同键及不同节点的 message、reasoning、tool_input、tool_output、diff_text 及 display、details。用含跨段中文、四字节字符、空内容、超长单行及 HTML 字面的合成文本，覆盖 65535、65536、65537 字节和超过四段的全文。先只浏览，再依次展开、手动续读、完整展开、滚回已淘汰首段、收起并重开。让同键两锚各持不同修订与正文，交替展开，分别核对 history_detail 的字段、原始字节、偏移、末段与驻留窗口，并保留完整补丁及工具旁路作对照。
- 预期结果：未操作不读详情。请求只携当前 sessionId、generation、可选子域、itemKey、field、revision 和 offset，在本地冻结节点、连接、加载批次与锚点，不给线上请求增加锚点字段。两行都按各自修订取回，分段、进度及展开状态互相独立。各段解码后不超过 64 KiB，按原始字节连续推进，末段无下一位置，跨段无乱码、重复或缺失。整段遍历与合成原文相符，按约定窗口有界驻留，淘汰后按原修订重取。保留展示事实，明确公开推理等字段的来源。VTOOL-002 的旁路页内上限不截断 history_detail 全文，附件与 diffBlobId 继续独立授权。

### IVW-007 详情错段、缺失、修订与取消

- 用例级别：L5/L6
- 操作步骤：逐一注入 source_missing、write_gap、truncated、compacted、read_failed、未知状态和可读取的对照。改变 dataBase64、实际字节数、rawBytes、nextOffset、空段、重复段或末段边界，模拟中途读取失败、取消再显式重试。挂起同键第一锚的旧段，分别追加同锚点、完整替换、另选第二锚、换代、切根与子域、换连接、撤权及卸载后返回。另在第一锚续读中单独更新第二锚。用同修订跨目标和已失效引用做节点只读拒绝对照。
- 预期结果：缺源、写缺口、裁剪、精简、失败和未知分别可辨，无静默完成或循环。非法段不进入正文，保留已读位置且不自动推进，取消后不继续请求，重试先复核目标。追加保留预览、按新事件修订从零读，完整替换移除失效正文引用。无关锚点更新不重置原进度。旧缓存和迟到段无论成功或失败均不污染新目标的内容、进度、加载和错误状态，错配与无权时不显示旧详情。修订不是授权凭证，不能通过路径或附件标识请求详情。

### IVW-008 首屏拼接、三页暂停与共同边界提交

- 用例级别：L5/L6
- 操作步骤：在 VTLM-002/004、VAGT-001 基础上，分别用无展开域、展开空域、两子域同键且一个跨多页的历史。同域中令同键异锚条目跨页，重复其中一个锚点。拆开首屏单轮，先返回不完整片段，再给重叠旧页与较新实时替换。令已收 5、已应用 4，滞后目标 15，固定边界 18，持久水位更高。构造主子合计 3、4、7 页，检查每次请求与让出执行的时点。未完成前读取各域和待决计数，最后投递 18 的重复帧与 19。
  - 在普通历史写入有缺口时，分别按主域倒序、子域正序让一轮分跨多页。覆盖合法 `lastTurnComplete=false` 或 `firstTurnComplete=false`、错误接缝、完整轮后同时给 `nextCursorTurn` 和 `nextContinuation`。完整轮之后让短时令牌超过 30 秒或受压失效再点下一页。暂停同步时同时显式查看主、子历史。
- 预期结果：主倒序、子正序，轮内 continuation 与 cursorTurn 互斥。仅完整主链初始化已应用边界，向前翻页与子页不推进主流。重建时清除不能证明新边界的旧子页位置，不触发无关子页预取。补齐首请求带 recoveryAfterSeq=4、targetSeq=15、已冻结 expandedScopes，后续按同一 recoveryId、boundarySeq、requiredScopes 和完整轮接缝校验。无展开时允许空侧表，有展开时同域多页合法。每次最多三页，未完时提示进度并可处理其他输入。旧订阅只释放一次，全部域原子提交后从 18 续订，19 只应用一次，各域同键异锚分别保留，同键同锚不重复，显示事实、详情、待决和较新替换不丢失。
  - 同轮未完仅按对应续读令牌和方向接续，错误接缝拒绝。完整轮优先用下一轮游标，不依赖已到期的令牌，不混传位置。子历史始终可显式浏览，主子进度相互独立。浏览不抹掉已有缺口、不推进实时水位、不恢复写入。

### IVW-009 恢复反例、取消及迟到页隔离

- 用例级别：L5/L6
- 操作步骤：在 IVW-008 的首、中、末页分别错置根、子域、方向、代际、位置、恢复标识、必需范围、边界、首尾轮完整标志或锚点顺序，返回空域矛盾、重复位置、持久水位不足、错误侧表、缺页、写缺口以及 history_wait_timeout、history_restart_required、history_position_invalid。暂停时停止跟随、断连、换代、撤权或卸载，再放行旧页。另让 G2 重建时先产生有效增量并在新订阅后回放，保留另一正常订阅作对照。
  - 在固定恢复的完整轮边界同时返回下一轮位置和续读令牌，分别让下一页吻合、跳过所声明的轮或错域，另测未声明下一轮时的合法稀疏轮号。挂起 G1 的首次 `stream_lagged` 恢复，先送达 G2 摘要，再分别释放 G1 正常页和错误。
- 预期结果：无部分提交、越界推进或将恢复失败当作完整。可重建时从原已应用位置有界重取，无法证明衔接时停在未恢复提示并可显式重读，超时或写缺口不自动重试，不静默退回首页。换代清空旧位置和待合并项，迟到结果无效，新代有效事件逐一应用。停止后无后续读写或重订，其他订阅持续，无业务命令重发。
  - 固定恢复使用原令牌，另核对明确声明的下一轮。声明冲突即拒绝，未声明不要求轮号相邻。摘要先换代也取消旧读，对仍获授权的原目标按新代有界重建。旧正常页与错误均无权覆盖新状态、丢失选择或重订。

### IVW-010 编辑重发的完整帧和提交顺序

- 用例级别：L5/L6
- 操作步骤：以 VMSG-003 为底，固定实际请求号、目标、有效参数及带中文、引号、反斜线与换行的正文，使完整上行 JSON 编码分别为 262143、262144、262145 字节。先验证预算再确认回退。分别回退到第零轮空历史及跨页非空历史，挂起订阅发送，先交付订阅前的子索引，再释放发送并返回订阅后的索引。刷新期间另输入新稿，对照原先空稿、已有提及和附件。逐项注入发送失败、登记被拒、订阅已关闭、空代际、旧子表、首屏写缺口、未完轮、回退后重新忙碌、节点或连接更换。
  - 第零轮以空主表、零边界、零持久水位和订阅前后空子表为完整正例。依次只改变一项，分别注入旧主条目、非零边界、非零持久水位、订阅前非空子表、订阅后新出现子域和换代。
- 预期结果：超限零回退、零提示词派发。限内只在匹配回退确认、磁盘未改、同连接同代完整首屏、订阅发送成功且仍有效、订阅后取回的子表匹配且仍可写时按预检内容和请求号发一次。第零轮也要有可信的空历史证据。任一步失败不越过屏障，区分尚未回退、已回退未重发与重发未确认，刷新时可输入但禁止发送。仅确认已回退、确定尚未发送且目标仍有效时可将未发稿放回原会话空输入框。已有文字、提及或附件时另保留编辑正文供复制，不覆盖原稿。未确认时保留待核对正文，无自动补发。
  - 全部条件同代可信且订阅后复核完成才可重发一次。任一反例零重发，保留已回退和未发送的真实状态与草稿保护。

### IVW-011 真实节点大帧、双向分片与详情联调

- 用例级别：L6
- 操作步骤：使用真实 Vue 桌面、独立节点和可控下行程序，按 IMB-018～020 生成超大主子单轮、同锚点变更和长工具输出，保留同连接另一订阅。使目标增量加订阅封装分别恰好达到和超过 256 KiB。用隔离测试屏障分别令历史及时提交、等待超时、部分写入缺口或换代。实际按段读主子字段，并用独立客户端核对已应用位置、增量、执行次数与终态。
- 预期结果：等限可达，超限只使目标订阅收到滞后和关闭，原输入只受理一次。客户端仅在实际补齐同代范围后续订，原文可逐段还原，无静默截断或重复执行。超时、缺口、换代及断连符合 IVW-009，其他订阅和命令不受阻。真实帧、节点故障注入与浏览器替身结果分列。

### IVW-012 前端构造的实际命令与能力隔离

- 用例级别：L5
- 操作步骤：在真实 Vue 桌面的 backend/api 至合同客户端之间记录构造后命令，在桥发送处核对实际序列化帧。逐项检查创建时的 `model`、`permissionMode` 及普通发送时的 `effort` 是否在载荷中出现并比对取值。另在测试侧以 `null` 替代应省略的键作为反例，核对其通过协议兼容检查但不能通过 Vue 出站断言。用同驱动不同节点和目录、同节点两个名单互斥的已有会话、不同名称同能力、默认未知和空名单做交叉组。依次冷启动、浏览已纳管历史、聚焦、打开普通设置、切换、恢复、重连，分组显式打开驱动页和新建页，记录查询与前后两个已有会话的模型、权限、强度和扩展声明。按 VCFG、VPRM、VEXT、VREV 分别提交默认、选回默认、仅改一项、单轮强度和普通下一轮。对照用户可见的首尾空白、引用、纯图、纯附件与外部接管，核对每个上传和业务写入的独立请求号。仅用测试对端的能力快照与既有命令参数构造已声明、未声明、未知作用域及会话和单轮同名的 optionDescriptors，检查显式键、未改项、恢复和下一轮。
  - 外部会话接管前显式选多项，在提交前逐键撤销声明、修改默认值、改变适用范围或保持不变。对照未显式选择、仅登记和只重选一项。
  - 用户显式修改强度后在原会话继续普通输入，另组手动选回默认。逐轮检查编辑器选择、实际命令及跨会话对照。
  - 分别在无引用、选择文件、手打路径和行区间引用场景输入含首尾空白和换行的有效正文。普通及排队两路对照输入、前端发出、节点受理和受控下行实收的字节及独立引用字段。
- 预期结果：普通浏览无驱动目录查询，显式进入按权限查询。目录候选仅用于目标节点新建，既有会话的缺失或互斥声明不被查询结果或其他会话覆盖。未知不填假名单，不因浏览或缺名单唤醒驱动，不按名称特判。Vue 新建时省略未改、选默认或选回默认的 `model`、`permissionMode`。已有会话显式切回默认时只传目标维度的真实默认标识。普通发送仅携带当前会话仍有效的显式非默认 `effort`，其他情况省略。三处要求省略时，键存在但值为 `null` 判为不符。无观测回写、隐藏追加、恢复时拼接历史或降级成其他命令。普通附件所需说明与用户可见内容一致，外部接管不得自动补文。仅明确支持且用户显式指定的会话选项可进入创建或更新的 sessionOptions，单轮选项只能进入对应普通发送或带输入外部接管的 turnOptions。未知或错域不跨域转发、不静默丢弃，不因回显沿用上一轮参数。这里仅判前端出站，不据此推断驱动实收。
  - 只按最新有效声明下发用户明确请求的键。已失效的选择逐键提示并停止派发，仅部分重选不得提交。其余默认项不得回填，合理未选项不阻止提交。
  - 仍显式选择时按当前有效选择发送。手动回默认后不下发覆写，不能将手动重置记作自动清空。
  - 引用的识别与结构化传递不裁剪有效正文，首尾及换行均保真。各层按实际协议分别核对，前端命令不能代替驱动实收。

### IVW-013 受控驱动实收参数与协议报文

- 用例级别：L5/L6
- 操作步骤：按 IMB-010、驱动一致性指南及设计的出站表分三组记录。第 1、2 组用 Vue 生产版、真实壳、独立节点与 `mock_codex_app_server`、`mock_acp_harness`，同时核对进程及替身实收。第 3 组只在节点测试内使用声明扩展能力的受控驱动，单列驱动实收。三组与 IVW-012 的前端出站、IVW-014/015 的真实驱动分开。
  1. 先测启动、已纳管历史、主题和普通设置。再分别从冷态显式打开驱动页及新建表单，按 ACP-057 并发三次同作用域能力查询，另测取消一位、同代热读、禁用、失败与冷却。对照目录与同驱动两条已有会话的独立声明。
  2. 对两内置适配器核对 `optionDescriptors`，先记录探测后进程及报文基数。按 `codex_app_server_interop.rs` 与 `driver_model_permission_switch.rs` 的 ACP-061，用获准合同客户端分别给创建和冷态更新传未声明非空 `sessionOptions`，给冷态普通发送传未声明非空 `turnOptions`。另以原生支持项正常新建、显式设置单项和重置、普通及排队发送、仅本轮设置、停止、审批、外部登记并发送、卸载恢复和恢复后首发。仅在合同客户端对照分支中，另按 IVW-004 用省略与显式 `null` 的等价配置样本分别创建和普通发送，记录两适配器收到的实际配置。
    普通 Windows 生产版 Config 依次跑 config-choices、config-unknown。按进程及连接分别记录启动、逐帧实收和请求号原序。另用同一受控 Codex 连接做驱动层对照，串行及并发关闭两个已打开的线程。让一个请求停在内容准备阶段，另一个先准备完。再用可区分结果的两个在途请求逆序回应，其间投递非阻塞 turn/interrupt。分测入队前取消、入队后取消等待及迟到回应，保留编码失败、超限、满队和关闭的出错对照。驱动层与实窗分别取证。
    仅在受控连接的测试夹具设置下一请求号，分别用普通请求及非阻塞中断覆盖 9 到 10、跨 32 位和最大正安全整数附近。用可计次的参数准备及可控制的交错，让先开始者落在较长编号上。以含实际编号的紧凑 JSON 帧分别取 4194303、4194304、4194305 字节。对照入队失败后的独立合法请求、最后一号的并发竞争和耗尽后再次请求，核对实收、回应及剩余待决项。
  3. 对照 `crates/node/tests/driver_model_permission_switch/` 的 `bindings.rs` 与 `receipts.rs`，使用实际登记且声明会话与单轮选项的测试驱动。分别指定会话键和 `once=selected`，另对同名 `shared` 在两个作用域分别选择 `changed` 与默认 `base`。经节点命令创建、更新、发送两轮、卸载恢复再发。另测无输入登记、带输入外部接管、未声明、错域与撤下能力后的旧选择，逐项对照驱动接口实际收到的配置及每轮参数。
  - 分别在无引用、选择文件、手打路径和行区间引用场景输入含首尾空白和换行的有效正文。普通及排队两路对照输入、前端发出、节点受理和受控下行实收的字节及独立引用字段。
- 预期结果：观测、默认与显式选择可逐项追溯，三组各自满足对应断言。
  1. 启动和普通浏览下行零启动、零调用。仅对就绪目标按需探测，同作用域同代并发合并，取消一位不影响其余。每个就绪的冷态标准 ACP 按登记入口及显式 `customArgs` 在 `<data_dir>/runtime/acp-probe-cwd` 受控空目录只启动一次、只发 `initialize` 后回收，零 `session/new`。Codex 仅按 `app-server --stdio` 及原有能力流程查询 `model/list`，不创建线程。热缓存不重拉，禁用不启动，失败按既有冷却处理。目录结果不回填任何既有会话。
  2. 两适配器的 `option_descriptors` 均为空。非空未声明选项均返回 `CapabilityUnsupported`，无额外启动或原生出站，不降级执行。合法的 `thread/start` 或 `session/new` 仅在相应维度绑定工作目录和显式值。`turn/start`、`session/prompt` 的内容块、原文、次序及选项与用户意图相符，未改 `model`、`cwd`、`effort`、`approvalPolicy`、`sandboxPolicy` 为空或省略。合同层两种无覆写输入均不导致原生额外设置，分别与 Vue 的实际省略、显式单维更新及重置对照。恢复不注入历史，只有按契约已失效且仍由用户指定的会话设置才补回，观测值、已保存项和上轮选项不回环。审批传原始选项，未知扩展和大整数保真。无额外启动、路由变化或重启。
    两次启动各自只握手并按需探测一次。首进程两次 thread/start 后各另有一次 model/list，两会话分别 5、3 轮，逐帧核原参数、归属及历史，仅 1 轮显式力度。次进程仅握手和探测。每连接自 1 起，实际接收顺序的请求号为唯一、连续、严格递增的正安全整数，initialized 通知无号。首进程前 14 号之后只允许按停机时可发送条件对已打开线程各退订至多一次，线程先后不限。次进程为 1、2。不得排序后代验或遗漏尾帧。并发对照保持连接可用，先注销各自本地路由，两次退订各实收一次。先准备内容，再在本连接领号入队。准备未完不占号、不挡另一请求，领号顺序与成功入队及实收一致。等待回应不挡后续投递，中断共用同一序列且返回不等对端回应。回应按原号仅交付给对应等待者，取消等待清掉本项，迟回不串投、不重发。入队前已取消或投递失败不额外发帧、不留待决项，连接仍可用时后续实收连续。失败只留脱敏序号或无效标识。
    每个已进入准备的请求只序列化参数一次，跨位宽不重做，按最终十进制编号和完整帧实际字节判限，不含队列追加的换行。前两档正常入队，超限明确拒绝。入队失败不耗号、不留待决项。仅 Codex 本连接新发的请求号为 1 至 9007199254740991 的 JSON 整数。两个合法请求在可用队列上竞争最后一号，恰有一个成功。耗尽后两条路径均明确拒绝，不新增帧与待决项，不回绕或复用，已入队请求仍能正确配对。对端关联号、原始扩展字段及其大整数保持原样，通知不领号，不改变其他协议。
  3. 已声明的非默认会话选项按创建或更新的显式意图在开启会话或应用配置时实收。`shared=changed` 仅进入所选作用域，单轮键仅该轮普通发送或带输入接管实收。创建及单轮选回默认 `base` 时该键省略。核对具体键值与作用域，下一轮及恢复后不重放单轮选项，无输入登记不发提示词。未声明、错域或失效选择明确拒绝，不转交其他作用域或降级发送。
  - 引用的识别与结构化传递不裁剪有效正文，首尾及换行均保真。各层按实际协议分别核对，前端命令不能代替驱动实收。

### IVW-014 真实 Codex 的桌面往返和原生恢复

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。在隔离且获准使用的专用测试账号和模型环境，按实机指南运行真实 Codex 的 DESK-009、real_codex_resume_matrix、real_codex_shared_cancel 和 real_capability_cache_matrix，逐个核对实际命中。另从真实 Vue 桌面进入两条合法会话，分别走默认建会话、连续两轮、单项显式改动、释放后原生恢复与首发，检查浏览历史和取消一条会话时另一条的下一轮。按 IVW-013 的原生组核对实际进程、按需 `model/list`、启动与回合参数、原生恢复、扩展声明和终态。
  - **整合**　按驱动实机指南独立核实 Codex 真实入口、版本、准入和隔离配置。可在无专用账号、无计费条件下完成时，运行对应的 `real_capability_cache_matrix`，只探测按需 `model/list`、实收能力与观测缓存，检查冷态、并发单飞、热复用、跨节点隔离及零提示。另用同版受控下行完整核对桌面和独立节点的参数与报文。**发布**　按上述原流程完成需要专用环境、凭据、授权和推理的真实部分。
- 预期结果：真实模型返回可核实的目标结果，实际入口及协议报文符合 IVW-013 原生组，恢复沿用原线程，不额外注入历史、不把观测值写回。取消仅影响指定目标，另一会话可继续。当前扩展描述符为空，原生请求无额外扩展键，未声明选项的拒绝由 IVW-013 单独验证。逐列核对进程退出、加载、续聊与缓存边界，不用探针替代桌面操作，不推断服务端缓存命中。缺授权、登录、实际推理或出站证据时分列未验证。
  - 真实无计费探测、受控实收、真实推理分别判定。保留入口协商、能力或准入失败并查清来源。当前可做的无计费验证、因整合引起的拒绝或实际执行故障不可后置。仅已证明独立外部环境受限的分项交原专项，其他驱动或受控替身均不能代签 Codex。

### IVW-015 真实标准 ACP 的桌面往返和原生恢复

- 用例级别：L6
- 操作步骤：以下完整流程按本例所列整合和发布条件分项执行。使用实机指南的独立测试环境和已授权标准 ACP 实际入口，核对 Pi 的 DESK-009、real_acp_matrix 的默认与可安全选择的非默认模式、real_capability_cache_matrix。另在真实 Vue 桌面上按 IVW-014 的会话顺序操作，按当前协商能力核对按需 initialize、session/new、session/prompt、session/resume 或 session/load、显式设置及取消。区分预览读取与实际恢复，核对第一轮、续聊、进程资源与原生出站。
  - **整合**　按驱动实机指南独立核实 Pi 真实入口、版本、准入和隔离配置。可在无专用账号、无计费条件下完成时，运行对应的 `real_capability_cache_matrix`，只探测按需 `initialize`、实收能力与观测缓存，检查冷态、并发单飞、热复用、跨节点隔离及零提示。另用同版受控下行完整核对桌面和独立节点的参数与报文。**发布**　按上述原流程完成需要专用环境、凭据、授权和推理的真实部分。
- 预期结果：真实标准 ACP 而非其他协议，合成问题获得可核实回复。沿用原生会话身份，默认和单项设置、恢复及首发符合 IVW-013 原生组，不重复设置。当前扩展描述符为空，原生请求无额外扩展键，未声明选项的拒绝由 IVW-013 单独验证。浏览不唤醒，停止不影响旁路会话。未声明、不支持、被拒和缺少实机条件分别记录。需验证恢复时使用支持该路径的真实环境，另一轨道成功不能代替。
  - 真实无计费探测、受控实收、真实推理分别判定。保留入口协商、能力或准入失败并查清来源。当前可做的无计费验证、因整合引起的拒绝或实际执行故障不可后置。仅已证明独立外部环境受限的分项交原专项，其他驱动或受控替身均不能代签 Pi。

### IVW-016 普通双进程的会话、共享队列和审批闭环

- 用例级别：L6
- 操作步骤：用真实 Vue 桌面、独立节点、另一本机获准客户端及受控原生程序。在临时工作区新建、浏览、输入、显式跟随、排队到三条、从两端竞争末位、取消并回填未派发消息。使用超过 4096 字节、中段及末尾带合成标记的用户输入、已完成助手消息与已取消排队输入，在历史重读后确认 `message` 引用和不超过 1024 字节的预览，分别按 VMSG-001 复制及 VCTX-004 回填。驱动发主子审批和多题，分别从两端同时决定、取消和只查看来源。保持另一会话输出，切换、掉线、重开及恢复。用可丢弃外部会话比较浏览、仅登记、发送接管。再对合成会话编辑回退并检查文件。比对节点摘要、主子顺序、原生实收与重开历史。
  - 使用 Windows 真实 WebView2 与普通独立节点，按 `testing/guides/vue-workbench.md` 分开运行 `Compose`、`Queue`、`Frames`、`SharedQueue` 和 `SharedApproval`。逐入口对照受控下行实收、实际窗口动作、节点历史及回执。双窗组还要证实两次调用重叠。
- 预期结果：长消息复制和回填均与原文逐字节一致，未触发额外发送。宿主统一定序和裁决，队列不超限，失败保留草稿，不转向或自动打断。每项最多一次有效裁决，原生实收与确认一致，子视图无独立裁决。停止和关窗不株连另一任务。外部浏览在正式会话中零登记，接管仅按选择发生。编辑只裁剪对话、文件不变。重开后按授权和实际进度恢复，无重复、丢失、串会话或失焦。
  - 编辑与回填、长帧、双端竞争各有实证。单窗三条入队或第四条被拒不代替两端竞争，同一审批只裁决一次。未由这些入口覆盖的复制、迟到、外部接管及故障分支仍须另行实测。

### IVW-017 BR-01 认领后登记失败与正式引用保护

- 用例级别：L6
- 操作步骤：沿用 DBND-007 的真实节点与测试屏障，在隔离根向既有会话及已登记外部会话各送两张合成图。分别让认领前明确拒绝、两图认领已提交后执行登记失败、已交付后回执丢失。对照首次外部登记失败、已接纳队列出队失败和成功路径。用节点侧既有测试读口核对认领、引用、消息、取消、实发次数和重开结果，用 Vue 生产前端复现同类回执并检查提示和后续请求。
  - 让已派发的两次独立请求在认领前、认领后分别返回相同 `capability_unsupported`，另测派发前本地中止和切换后迟到拒绝。逐次核对节点临时行与正式引用、文件、客户端显示、重选、释放与下一次提交实参。
- 预期结果：认领前后和结果不明分开。已认领后登记失败的既有会话零实发、无对应新消息，重开仍保留两条受保护正式引用。界面不代删、不承诺自动释放、不以旧标识换号重发或误报成功，提示核对实际状态。首次登记补偿和已排队取消按各自宿主记录判读，缺回执不能推定未交付，不改既有补偿规则。
  - 拒绝本身不能证明旧租约能重用。归属未明的旧标识不得自动释放、重传或用于新请求。保留可核对的文字和确认有效的附件，明确提示需重选。仅能移除、释放或派发有证据有效的新租约。既有正式引用保持。

### IVW-018 BR-02 同主体连接清理的三种顺序

- 用例级别：L6
- 操作步骤：按 HINTG-008、DREG-005 在真实节点建立两个独立授权主体，各图使用不同合成内容。甲有两条控制连接、旧临时图及另一会话的正式引用，乙保有独立临时图。甲先关一条，再只关闭最后一条的发送端，保留读端。按 IVL-002 分组固定旧清理先、新暂存先及真正交叠。另设等旧通道完全结束后才重连的对照组。每组在旧清理返回且写线程排空后，先确认新图仍为有效临时项，再从新连接以 `SessionPrompt` 认领一次，放行旧释放或上传的迟到结果，断开并重开存储。另用真实 Vue 桌面和独立节点对照重连后上传、确认发送及旧结果处置。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：每组均有顺序证据。旧临时图行和文件已清，新图行和文件必须同时存在，原归属、期限及内容无误，认领前零引用。实际交付与历史输入各一次，按 IVW-013 比对原文、附件、启动与回合参数，无额外唤醒、覆写或重发。新图转正后期限清空，重开仍仅目标根一条引用，原正式图不变。乙的临时图在其有效期和连接内不受影响。旧结果不改新草稿，无跨组释放或按主体重复删除。分别记录受控交错与 Vue 生产版实测。新图行与文件同时缺失即失败。仅串行成功、先后不明或 IVS-010 页面刷新均不足以证明交叠组通过。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVW-019 四档过程的流式状态和步骤耗时

- 用例级别：L5/L6
- 操作步骤：用 vue-density-contract、vue-step-timing 和双内核实际主子视图，依次输入流式思考、工具、计划、委派、失败、诊断和待办，切换详尽、标准、精简与专注。固定观测时钟，起点 1000 ms、运行时 1600 ms、完成 2400 ms，再推进至 9000 ms。另给同轮同域后续时间戳、缺失、跨轮、跨域同键、倒序、不同代和无效值。检查折叠组、空终止标记与仅用量条目，取消或卸载后核对定时器。
- 预期结果：当前步骤在进行中可见。标准档按规则汇总，详尽保留步骤，精简先逐步再按完成区间折叠，专注保留对话、运行、失败、诊断和所有待办。真实观测样本先为 600 ms，完成后固定 1400 ms，旧记录仅在同轮同域有依据时推导，缺失不伪造。空终止标记不生成空卡，未完成占位不误删，独立用量不占消息行。密度不改数据、订阅或权限，结束后无计时器累积。

### IVW-020 统一主题名称、旧名命中与偏好隔离

- 用例级别：L6
- 操作步骤：在导航轨、外观页与命令中心对照 daylight、obsidian、slate。逐一按日光、黑曜石、岩灰和当前名称过滤，键盘选择后重开并切换节点、进入仅通知视图、刷新窗口。核对生产根的默认主题、本地存储读写及另一独立窗口。预置旧主题键并记录对所有旧键的读写删除与枚举。
- 预期结果：Vue 默认明亮白昼，另两项为深空黑、深海蓝灰，标识不变。旧名和新名均命中对应主题，所有可见入口使用统一新名。左轨主题位于设置上方，临时选择在同窗口生效且不覆盖既有长期偏好。旧键不读、不改、不删，主题和展示密度仅在本窗生效，受限身份不获会话权限。

### IVW-021 双内核工作台负载与阅读位置

- 用例级别：L6
- 操作步骤：运行 npm --prefix clients run bench:workbench，核实两内核载入 Vue 生产版。按源版同平台、视口和采样方式，分别记录 20 个各有一万条历史的会话、每会话 100 个独立正文增量、20 次输入、五万文件索引、真实大型差异计算、变高 Markdown 前插和滚动。区分浏览器冷启动、稳定期与真实壳。另在 IVS-009 原生环境实测命中快照的首屏和本机驱动输出至客户端收到增量。
  - **原生 Latency**　在独占 Windows 环境用同源观察版和受控 ACP，逐轮显式发送 `[MEASURE_CHUNK]0` 至 `[MEASURE_CHUNK]20`，每轮等终态再发下一轮。记录确认、实收、实时帧顺序、终态是否合并与正文类型、收发时间和墙钟。停止跟随，返回列表，点击原会话重开，核对历史页、侧表和末轮正文可见后的下一帧。有序停机后只读对照双库与驱动计数，逐轮核实输入、输出、终态和水位。另用合成对照分别改动实时终态及落库行，验证两侧各自能拒绝不符项。
- 预期结果：最终各会话的 100 个标记顺序完整，输入焦点和 20 次采样保留，监听释放，无无关正文刷新或页面错误。文件末端可检索、差异定位正确，前插锚点偏移绝对值不超过源脚本 1 像素。记录各组中位数、P95、帧与展示批次。单列原生有效快照首屏不超过 200 ms、本机增量 P95 不超过 50 ms 的基线核对，超限保留原结果，无既定预算的指标不虚设阈值。
  - **仅该正常结束样本**　同一主会话、同一代，21 次确认对应 21 个不同运行标识，驱动收到和执行提示各 21 次。每轮按输入、单个对应输出、独立终态顺序各一次，共 63 条，事件号递增。终态键严格为 `t{本轮序号}:turn_end`，类型为 `assistant_message`，`isComplete === true`。实时终态须 `coalesced === false` 且 `textDelta` 显式为 `null`。停机后该终态的 `textDelta` 须为空串，行完成位和载荷完成标志均为真。核对双方逐项轮次、键、事件号、锚点和输入输出原文，终态正文按各自形态判定。缺字段、错型、空串与 `null` 互换、意外合帧、额外或遗漏条目、错序、错配、缺口、换代、中断、超时或观测错误均不通过。重开命中已提交的完整快照，末轮实际可见，启动与下行计数不增。全部 21 轮无负时差且均须对账。第 0 轮仅剔出统计，余下 20 轮按最近秩第 19 项核对 50 ms 上限，重开点击至可见后下一帧核对 200 ms 上限。预算内不能抵消对账失败。

### IVW-022 双内核长时间回收与待决连续性

- 用例级别：L6
- 操作步骤：运行 npm --prefix clients run bench:soak，两内核按原脚本执行完整预热和 30 个测量区间，反复翻页、停止与重新跟随、变更阅读位置、切换会话和分离旧阅读器。核对窗口上限、弱引用、实际监听数、已应用游标、待办和未发输入。另按脚本执行 20 次持有及淘汰含审批的历史，最后退出详情。
- 预期结果：保持 80 行显示窗口，原脚本锚点漂移小于 2 像素。每轮当前跟随与历史读取次数符合实际切换，订阅回到基线，退出后归零。草稿与待办不丢，不复活已淘汰记录。按规定跨帧回收后旧样本无持续存活，记录可用的堆、DOM、监听与回收后趋势，不把引擎未提供的指标写成零。

### IVW-023 真实文件、工作树和运维往返

- 用例级别：L6
- 操作步骤：用独立合成仓库、两次不同内容的同路径提交、受控驱动和实际 Vue 生产版。创建子目录、派生工作树、对照原目录，执行受支持的结构化审查并从历史和实时区分别读取差异、选行、复制和引用。对照不支持、归档后恢复、清理取消及仅对本轮独有工作树明确清理。以有权身份在隔离根配置和移除测试驱动，查看账单、执行冷态瘦身、生成诊断和备份，使用匹配版本的 auri backup verify 复核。远程组只执行获准路径，并核对文件和工具分段读取。
  - **整合**　在 Windows 实窗上分开记录工作区与工作树、工作台设置、运维与备份操作的真实结果。用带合法可瘦身记录的非空副本核对处理数、受保护项和重开。另在受控加密连接核对可执行的远端分段和身份拒绝。**发布**　需要独立设备授权的现场远端组再按原步骤完整复验。
  - **整合中的非空瘦身**　普通 Windows 生产版在隔离根以受控 ACP 显式发送一次 `acp029-ansi-dup-delegation`。归档停机后只读核对双库、展示分段（`text`）、D-18 原文分段（`raw_message`）与校验分段（`witness-raw_message-*`）及共享压缩对象。第二次启动同根对账，先取消、再确认瘦身一次并核对自动刷新与真实逻辑/物理回执，复核重复瘦身的幂等性（实窗二次确认或同版对照）。第三次冷启动复查账单、主子历史，并核验折叠后通过新修订按 D-18 原文读取接口仍完整可读（旧折叠前修订拒读）。每次退出核对存储与下行实收；另保留无原文/他会话共享的全局零引用物理回收正对照（独立 `tz-*` 折叠或硬删归零清理）与 Maintenance 空数据对照。
- 预期结果：实际目录、分支、历史和实时内容与所选目标相符，查看不写磁盘或代发消息。审查仅走既有命令，未授权无写入。工作树清理由节点裁决，保留源目录和未选资源。配置保存、重载、实际生效和错误可区分。账单与宿主一致，瘦身不丢受保护内容，备份可核验，诊断脱敏，远端不获得本机路径或管理权限。
  - 空数据或仅确认工具已启动不证明运维生效。本机实收、受控远端和设备授权结果独立，不能根据本机成功推断远端权限。
  - **该非空样本**　同根、同代、同锚点的一条工具正文共 65554 字节，无截断。折叠前按偏移 0、65536 依次核对 65536、18 字节的三类分段：展示分段 `text`（2 行）、D-18 原文分段 `raw_message`（2 行）与校验分段 `witness-raw_message-*`（2 行），三类分段内容寻址共享 2 个 `tz-seg-*` 压缩对象（`blobs`、会话引用与磁盘 `blobs/tz/` 仅此 2 项），各自的摘要、引用、压缩文件和长度相符，`payload_blob_id` 指向 `text` 末段；逐段解压、按序拼接与样本逐字节一致。取消零派发、账单不变；确认只派发一次并自动刷新。处理 1 个会话、0 个子代理、1 条记录，跳过 0 个活跃会话；展示正文折叠为冷态预览，原始字节统计（65554）、首尾、冷态时间戳与原文索引/归属凭据完整保留。展示侧释放逻辑字节为原文减冷态预览的 UTF-8 字节数（64620），工具外置指针 `payload_blob_id` 与 2 行 `text` 展示分段彻底清除；因上述 2 个 `tz-seg-*` 对象仍被 `raw_message` 与 `witness-raw_message-*` 有效引用（未达全局零引用），本共享样本必须保留这 4 行原文/校验分段、2 条引用、2 条 `blobs` 及 2 个压缩文件，真实物理清理为 0 个文件、0 字节。可瘦身归档数由 1 变 0，已折叠数由 0 变 1，账单外置与总文件字节按实保留上述 2 个有效引用压缩对象之和（不虚报清零）。重复瘦身严格幂等（处理、逻辑与物理释放均为 0，原时间戳与原始字节不变）。主输入、主子答复与终态、委派关系及锚点保持，冷重开账单和折叠后历史不变，且折叠后旧修订拒读、新修订在重开前后均完整读回 65554 字节原文；浏览与冷读无新增启动、探测、恢复或发送。另须在全局零引用正对照（无有效原文或他会话引用的独占 `tz-*` 折叠或硬删归零）验证 `blobs` 行、引用与磁盘文件真实物理删除且 `freed_blob_files > 0`、`freed_blob_bytes > 0` 与账单扣减。

### IVL-001 控制连接并存与最后注销

- 用例级别：L5
- 操作步骤：通过普通入口和远程预认证入口分别核对授权复核、登记与对端收到 `Welcome` 的顺序。同一核验主体开两条连接，由一端上传，另一端分别认领、显式释放不同样本。另留未认领图，按两种顺序断开。分别在登记后令授权复核失败、欢迎帧发送失败，覆盖仍有同主体连接和只剩本条两种情况。以 HINTG-015 的宿主停机作对照。
  - 在远程授权复核完成与首帧发布之间设置屏障，分别并发撤销、重配对。控制两种先后，直接排空节点内部出站通道至结束，记录首帧、后续帧及注销次数，失效后用旧连接尝试发送命令。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：每条连接只握手一次，登记与复核均在欢迎帧可见前完成。并存连接共享有效租约。计数从 2 到 1 不清理，从 1 到 0 才封存并清理本组一次，失败路径不遗留登记或重复注销。普通断开待清理返回后才结束读端。仅宿主停机允许先结束通道，原任务仍等清理及已获提交资格的事务收尾。
  - 成功接入的首帧为唯一的 `Welcome`。若先发出 `Goodbye`，其后不得再发 `Welcome`。失效原因与操作一致，每条已登记连接恰好注销一次，旧授权不再受理命令。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-002 临时租约交接、连续重连和倒序清理

- 用例级别：L5
- 操作步骤：用独立执行线程和屏障控制最后注销与下一次同主体暂存。第一组先完成旧清理再暂存。第二组停在旧清理入队前，新连接先完成暂存并查实落盘。第三组让清理与暂存同时在途，分别阻塞先进入写线程的一方，确认另一方已提交给写队列再放行，交换先后。另连续两次归零重连，三批各留不同临时图，第三批另用第一批已主动释放的标识暂存新图，再倒序放行前两批清理。单独重放一次旧清理验证幂等。暂停期间查询登记、让另一主体建连，另测同毫秒操作。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：新连接无需等旧通道结束。登记与其他主体建连不被旧清理阻塞。交叠组有两个调用同时在途及写线程串行处理的证据。逐次只回收该次封存的旧临时项，重复处理无新增删除，异主体和正式引用不变。最后一批能正常认领，余下临时项仅在其自身最后断开时回收。排空后无已回收对象的历史清单残留。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-003 独立旁路的先行上传与迟到正文

- 用例级别：L5
- 操作步骤：沿 DESK-005、RMTG-004 分测本机旁路和远程 HTTPS。分别在无控制连接时合法上传、首条连接收到欢迎帧后立即上传，随后由同主体认领。在核权后读取正文前拦住旧上传，跨最后断开和重连后放行，另测新组先以相同标识上传不同正文。再在旧上传已进入写入时暂停，待重连后放行。远程另测提交前撤权、重配对与仅通知角色，本机核对无写权及自报其他归属。
  - 另设无同名项的排队组。待旧旁路读完正文、授权与前置检查均通过，将任务停在阻塞执行队列中、尚未送至单写线程时，允许本次旧组清理先执行并完整返回。核对同名行与文件均不存在后放行旧任务，等其返回并排空写线程，再让新组用同一标识暂存不同内容并认领。内存端口在实际写入前作同序对照。
  - 远程 HTTPS 另运行 `cargo test --locked -p auriga-node --all-features --test m4_remote_gateway_and_tls -- sideband::ivl_003_https_replace_same_device_authorization_before_body_commit --exact --test-threads=1`。在隔离测试身份实收 `100 Continue` 后、正文提交前做同设备重配对，保持同一宿主与网关。放行旧正文，新授权复用同一图片标识，继续两批认领、断开、重连和交付。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：授权先于读取正文，上传归属取自核验主体。先传后连及欢迎后立即上传均可正常认领一次。读正文前已固定归属，迟到正文不能转入新组或覆盖同标识新内容。旧组在途写入若成功且未转正则由旧组回收。无权或失效授权不产生新租约或引用，过期租约不可认领，拒绝不泄漏内容。旧回执不改变后续有效暂存。
  - 清理先完成的排队组中，旧任务不得成功发布。放行后至新组写入前，旧行、文件及内存租约均不得出现。新组同标识暂存成功，认领和交付仅一次且内容为新图。另在新组先写的对照组核实旧任务不能覆盖新图。
  - 必须命中该例。旧授权被拒且无行、文件或引用，新授权可重新暂存、认领并且只交付一次。控制连接重新授权或仅撤销不能证明这一旁路顺序。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-004 迟到释放、批量认领与已获提交资格的事务

- 用例级别：L5
- 操作步骤：对旧连接的释放、普通发言、排队输入、追加及外部接管，分别在异步任务已派发尚未执行、幂等检查、恢复或执行体等待时暂停。清理旧租约后，同主体以原标识合法暂存不同内容，再放行旧操作。另在原组内重复显式释放、用不同主体尝试释放与认领。将有效图与异组、过期或无效图混合提交。沿 DBND-007 在取得提交资格前撤回或超时，取得资格后另测断连、迟到提交成功和真实提交失败，保留已接纳队列项作对照。
  - 按 SESS-007 由受控协议对端在同一节点、同一有效授权主体下跨租约组复用 `(clientId, requestId)`。分别挂起已进入幂等处理的释放和带图发言，重连后提交同号同参，确认合并等待再放行。另在旧组成功释放 X 后重连，新组以 X 暂存新图，在原运行期缓存内重放原释放。对成功的普通发言、追加和外部接管按持久记录有效期重放。在途及已缓存两种情况下分别对照同号异参，再执行独立新操作。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：旧操作只作用于原组，不能删除、覆盖或转正同标识新图。重复合法释放幂等，越权及正式引用释放被拒。非法批次无部分转正、消息、入队或实发，新图可由新组正常使用。最早到期点及原五秒撤回窗口不延长。已取得资格的事务等待原结果，成功只认领一次，失败整批回滚，不因应答迟到重投。已排队正式引用仍保留，出队不二次认领。按 IVW-013 核实受控驱动实收与缓存边界。
  - 租约分组不改变去重键。在途同参合并并取得原结果。释放仅复用有效运行期缓存，发言、追加和外部接管按原持久规则复用成功结果。跨组重放均无第二次释放、认领、入队或下行，新图 X 完整可用。同号异参返回 `InvalidRequest` 且无副作用。新操作用新号，前端不自动重发。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### IVL-005 真实展示库重开与无标记临时项

- 用例级别：L5
- 操作步骤：保留合法旁路先传且未建连的临时图、已转正图、他人图和内部只读对象。排空写线程并关闭存储，重开同根。分组验证无进程内标记的旧行由原主体认领、释放、过期清理，另测越权、未清旧行碰撞、用无标记操作访问重开后新组。分别注入事务回滚和删除文件失败，解除故障后复查待回收及同标识重新登记的对象。
  - 重开后另留原主体未过期的无标记临时图 X。首组仅接入，不上传也不认领，最后断开后暂停其清理。第二组先暂存 Y，再分别尝试认领和释放 X，查验后才放行首组清理。另用独立样本按 IVL-002 再次归零重连，倒序放行第二组、首组清理。
  - **整合**　在 Windows 隔离根完整执行本例所有正反序列，逐项核对 Linux、macOS 目标编译和静态检查，在可执行的隔离客体另作补验。**发布**　在 Linux 和 macOS 原生环境各用独立根按相同顺序完整复验。
- 预期结果：重开仍按原归属、租期、临时态和引用判定，无标记不授予处理新组的权限。未合法释放前不覆盖，回滚不丢失原租约。成功释放、过期或转正后清除对应临时标记。待回收对象可重试，已有有效记录或引用的文件不被误删。正式引用、他人图及内部只读对象按原规则保留。协议、数据库结构、主体字段及日志不含租约组标识。
  - 首组即使没有上传也接手 X。其清理返回前，第二组不得认领或释放 X，操作后 X 仍为原临时项。首组清理后 X 行与文件均消失，仍在线的第二组 Y、他人图及正式引用不变。倒序组中 Y 由第二组清理，首组仅清 X，最新组仍可暂存、认领及正常释放未转正项。
  - 各平台按实际命中、顺序与状态变化独立判断。整合不允许缺少可执行的竞争顺序或以串行代替重叠，客体和交叉检查不得代签原生发布结果。

### CTI-001 重叠分页、稳定排序与全字段增量差分

- 用例级别：L5
- 操作步骤：从空表加载最新页，再前插重叠旧页和中间缺页。对同域同锚点同一键先收序号 10 的完整 append 历史、12 的正文追加，再收 11 的旧历史和重复的 12。交替输入 replace、空串、显式 null 与新增键，覆盖文件差异、用量、冷态元数据、提问、计划、提示词状态、诊断字段、display、details 以及主子域各自的续读位置。逆序插入同锚点不同轮次及同轮不同键，修改已有行的轮次后再新增，逐步差分并回读移动过的行。另按 `TSREF-004`、`IMB-QA-02` 在同一主域写入 `itemKey=shared` 的两行，`anchorSeq` 分别为 1、2，正文均为 `history`，水位为 2。按 `(eventSeq,anchorSeq)` 顺序 `(3,1)`、`(4,2)`、`(5,2)` 各追加 `x`，重放末帧和原历史页。最后以 `(6,1)` 完整替换第一锚正文为 `new`。
- 预期结果：历史按完整快照合并，12 只拼一次，旧历史不回滚。按现有 timeline.ts 比对每次变动。空串正文替换显式清空，不相关载荷保持原值，带预览的追加不误拼中间缺失的正文。排序与原函数逐步一致，新增时按锚点、轮次、键排序。同一作用域按 `(anchorSeq,itemKey)` 区分行，同键同锚只合并为一行，同键异锚各自保留。重放后两行的 `(anchorSeq,text,lastItemEventSeq)` 仍为 `(1,historyx,3)` 与 `(2,historyxx,5)`。替换后仅第一行变为 `(1,new,6)`。按完整身份读取、位置查询与范围读取一致。

### CTI-002 多实例、并发请求与换代隔离

- 用例级别：L5
- 操作步骤：建立 A/1、B/1、A/2 三个节点与根会话组合，在各自主会话和两个子会话按 CTI-001 写入同键双锚行，各域加不同正文标记，同域另放同锚异键行。向子页写入更高水位。对同一作用域并发申请两页并逆序完成，再取消第三页后交付结果，另交叉使用不同实例的请求标记。保留未完成的主页、子页和侧表请求，显式从 G1 换到 G2，先检查空态再复用原键写入小序号帧，最后送达 G1 的高序号帧和所有旧响应。
- 预期结果：同键异锚、同锚异键均各自可读，同键同锚不跨域或实例合并，通知和待决数据不串实例，子页不推进主水位。两份有效页均能合并，已取消、跨实例及旧代际结果不改变当前快照。换代通知可触发重读，旧行、侧表、水位和待决缓存清空，新代际相同键独立生效。

### CTI-003 嵌套待决、关系变化与终态一致发布

- 用例级别：L5
- 操作步骤：构造根、两个子会话和一个孙会话，在多层加入待审批和多题提问，重放重复卡片。通过侧表变更孙会话父级，另测环状关系。分别输入 approved、submitted、cancelled 终态，再补旧 pending 页。每次通知回调立即读取卡片、待决明细与祖先计数并和原聚合器比较。
- 预期结果：每个有效待决项只计一次，换父后旧路径扣减、新路径增加，环引用有界结束。终态退场且旧页不复活。无需再发正文即可读到同一版本的卡片、排序明细和计数。

### CTI-004 订阅初值、跳版重读与幂等释放

- 用例级别：L5
- 操作步骤：在已有三行且首行和中间行同键异锚时注册两位读者，保留初始范围、单行快照及深拷贝。订阅返回后立即更新中间行，再做尾部新增、区间内插入与历史前插。读者一故意跳过一次变化，在下一通知按版本检查并重读窗口，读者二连续读取。连续两次释放读者一，再发正文及重置，最后核对保存的旧快照。
- 预期结果：初值到首次更新无遗漏，回调内可读取对应版本。正文仅通知目标锚点对应行，其余行引用不变。结构变化以新增键和受影响区间或重置提示重读，跳版恢复后两位读者的相同窗口一致。释放无异常，只有读者二继续接收变化。所有旧快照内容与保存值一致。

### CTI-005 普通正文与尾部新增的操作计数

- 用例级别：L5
- 操作步骤：分别预置 100、1,000、10,000 行含嵌套待决项的历史，清零计数。对首、中、尾普通行分别追加、替换并按键读取，再顺序追加新键。对实际遍历、复制、排序、聚合及索引重建路径计数，另跑旧实现或强制走相应操作作阳性对照，再独立执行乱序插入、卡片变更和历史补页。
- 预期结果：阳性对照能检出相应操作。既有正文更新和按键读取均无整表扫描、整表复制、索引重建或全树待决重算，每次有效正文只影响一行。正常尾部新增无全表排序。乱序插入、卡片聚合、历史合并与索引重建各自报告成本。

### CTI-006 单会话与二十会话合成负载对照

- 用例级别：L5
- 操作步骤：运行 `npm --prefix clients run bench:timeline`，相同平台、Node 版本和构建模式下，原投影与共享索引分别使用相同初始历史及输入序列。单会话分别用 100、1,000、10,000 行，再用 20 个独立会话按同一时钟交错回放并注明每会话行数。稳态各组至少 3 轮，每轮 1 秒，每会话每秒 100 个独立正文帧，逐帧更新并按键读取。计时外比对结束状态。
- 预期结果：每轮单会话 100 帧、20 会话共 2,000 帧逐一处理，无跨会话刷新，最终状态一致。报告实际帧数、采样数、投影耗时中位数和 P95、通知及受影响行数、全量操作次数与独立冷路径成本。对照源版同机样本排查退化，不把历史微秒数当作跨平台预算。此项只计投影，展示批次、Markdown 解析、DOM 和界面帧率另测。

### VSMS-001 授权入口与普通目录创建

- 用例级别：L5
- 操作步骤：并列在线 local_owner、remote_client、remote_notifier、离线节点。先只看摘要和普通设置，再分别进入两个可管理节点的新建表单，返回禁用项、空集合及多个自定义启用项。试空目录、取消，再明确选择非首项，输入目录，分别带标题和不带标题提交。
- 预期结果：初始按授权订阅摘要并读取未归档列表，无管理页预取或写入。仅前两者有新建入口。本组只在打开新建时取目标节点 `harness_config_list`，仅启用项可选。无配置、无目录或取消均零写入。每次有效提交仅发一次 session_create，workspacePath、harnessId、title 与输入一致，无标题为 null，省略模型、权限、会话选项及工作树参数。确认后读取当前列表，无额外探测或预热。候选不回填已有会话，按需探测另按 IVW-013 核对。

### VSMS-002 改名、归档、恢复与删除

- 用例级别：L5
- 操作步骤：先以空白再以有效标题改名。对同名的不同会话分别取消和确认归档，按需切到归档列表，返回混合列表，恢复后切回。再取消和确认删除。每次提交均挂起回执并重复提交。刷新活动列表期间先推送新摘要，再返回旧列表。
- 预期结果：空白及取消零写入。有效操作各一次，session_rename 标题正确，session_archive 的 archived 依次为 true、false，session_delete_hard 只命中确认目标，均不清理工作树。归档和删除各有独立确认。归档视图重取 includeArchived=true 并只列归档项，恢复后活动列表可见，删除后详情清空。早发列表不能覆盖新推送。

### VSMS-003 失败、未知结果与连接替换

- 用例级别：L5
- 操作步骤：让写请求返回含私密标记的拒绝，再模拟已发未回时断开。同节点同会话重新连接，分别在确认前和发送后换连接。挂起配置、归档列表及写回执，切节点、降权、返回摘要或卸载后再交付旧成功和旧失败。
  - 对归档、恢复和彻底删除分别注入明确业务拒绝、摘要在先、回执丢失、错配及派发后失联。保持另一同名会话可用并在旧回执返回前开启不同的操作。
- 预期结果：拒绝给出脱敏反馈，失败和结果未知均不冒充成功、不自动重发。失效目标与弹窗消失，旧确认不能向新连接发命令，迟到结果不改变新目标的列表、表单及提示。其他节点保持可用，卸载后无新增业务命令或未处理异常。
  - 拒绝给出明确原因，派发后无可信回执提示先核实原节点。新摘要不代替命令确认，无重复请求、虚报成功或清空其他操作。迟到回执不改变新状态。

### VSMS-004 历史分页与结构保留

- 用例级别：L5
- 操作步骤：选择非运行的冷会话，反序返回同代主历史和子会话索引。提供超过十轮、含结构化工具内容、原始扩展和重复锚点的重叠页。连续请求更早轮次，直到无下一页。对比合并前后的条目、顺序及子会话数。
  - 在普通历史写入有缺口时，分别按主域倒序、子域正序让一轮分跨多页。覆盖合法 `lastTurnComplete=false` 或 `firstTurnComplete=false`、错误接缝、完整轮后同时给 `nextCursorTurn` 和 `nextContinuation`。完整轮之后让短时令牌超过 30 秒或受压失效再点下一页。暂停同步时同时显式查看主、子历史。
- 预期结果：选中后只新增 session_history_page 与 session_subagents_list。主历史 backward_from_latest 每页 10 轮，首读无有效旧位置，轮内只沿用 nextContinuation，完整轮结束后才使用 nextCursorTurn，相同在途页不重复请求，到头停止。按作用域去重，结构字段完整，主子不串项，无预热、探测、发送或实时流订阅。
  - 同轮未完仅按对应续读令牌和方向接续，错误接缝拒绝。完整轮优先用下一轮游标，不依赖已到期的令牌，不混传位置。子历史始终可显式浏览，主子进度相互独立。浏览不抹掉已有缺口、不推进实时水位、不恢复写入。

### VSMS-005 缺口、重读与过期历史

- 用例级别：L5
- 操作步骤：分别注入历史缺口、页失败、子索引失败、索引与首页代际不同及续页换代，主动重读。让旧页及旧索引在新基线建立、切至同节点另一会话、跨节点同键切换、摘要移除目标、断线或销毁后返回。
  - 在普通历史写入有缺口时，分别按主域倒序、子域正序让一轮分跨多页。覆盖合法 `lastTurnComplete=false` 或 `firstTurnComplete=false`、错误接缝、完整轮后同时给 `nextCursorTurn` 和 `nextContinuation`。完整轮之后让短时令牌超过 30 秒或受压失效再点下一页。暂停同步时同时显式查看主、子历史。
- 预期结果：缺口和读失败可识别，冲突数据不合并，重读能恢复一致快照。旧请求不能重置新基线、覆盖子索引或复活已移除详情。未发任何写入或驱动启动指令。
  - 同轮未完仅按对应续读令牌和方向接续，错误接缝拒绝。完整轮优先用下一轮游标，不依赖已到期的令牌，不混传位置。子历史始终可显式浏览，主子进度相互独立。浏览不抹掉已有缺口、不推进实时水位、不恢复写入。

### VSMS-006 双内核管理闭环

- 用例级别：L6
- 操作步骤：按 VPRD-003 分别以无桥、只读和可写状态进入 Vue 生产版。用合成桥进入授权节点，完成新建、改名、归档、查看归档、恢复和彻底删除。对归档和删除先按 Esc 再重开，检查目标、风险文案和焦点。延迟回执时双击，另在确认中撤销权限。
- 预期结果：无桥不回退示例，摘要页仅授权节点新增管理入口，初始调用不变。弹窗明确目标，删除说明不可撤销及原生记录风险。Esc 单次仅取消当前层并恢复焦点，撤权关闭弹窗，均无误发。成功操作各有唯一对应请求与列表变化。宽窄窗操作均可达，无页面溢出或未捕获异常。

### VSMS-007 双内核快照与阅读位置

- 用例级别：L6
- 操作步骤：合成桥为未跟随的冷会话返回含超长文本、HTML 标签、非文本条目及子会话的快照。记录可见条目和相对位置，前插更早轮次。注入缺口和失败后重读。切至另一节点同键会话后释放旧页，最后断开当前节点。
- 预期结果：明确标示快照，文本不生成标签或执行脚本，非文本显示类型，子会话数正确。前插后原阅读锚点保持，错误可见且重读恢复。窄窗可在列表和详情间返回，旧内容不串入，断开清空详情。核对新增请求仅为历史和索引读取，无页面溢出或控制台错误。

### VSMS-008 Windows 隔离空宿主只读验证

- 用例级别：L6
- 操作步骤：用 IVS-009 的正式 Release 与同版独立节点，指定本次新建的空数据和日志目录。核对握手、窗口可访问性树、节点选择器与会话列表，切换普通视图并关闭，不提交会话操作。关窗后先检查同一节点仍可应答，再正常停止本次节点。
- 预期结果：真实桥显示本机在线、摘要加载完成且为空，管理入口可达，普通视图均为空。无示例、驱动启动或会话写入，关闭桌面不停止节点，显式停机后才退出。只观察到启动日志不能判定页面通过。

### VTLM-001 跨块流式解析和安全降级

- 用例级别：L3
- 操作步骤：用含 CRLF、表格分隔行、空行、围栏内空行、跨片闭合围栏和链接的文本逐字符追加，记录稳定块引用与重解析范围。再跨块替换并清空，分别与一次完整解析深比较。通过工作台共用的 Markdown 解析器及 Vue 真实消息组件分别检查 Shell URL 片段、CSS 色值、Python、Rust 和 TypeScript 代码。单独让一条消息解析失败。
- 预期结果：换行归一化，稳定前缀复用，未闭合围栏内的空行不截断代码，闭合与替换后结构和词法结果与完整解析一致。Shell 片段和 CSS 色值不误作注释。解析失败只降级该条为安全原文，其他消息及待决卡仍可读。

### VTLM-002 从已应用快照开始跟随

- 用例级别：L5
- 操作步骤：先停留摘要，再进管理查看普通、归档、运行中未归档三类会话。普通会话手动开始，运行会话延迟返回首屏，摘要代际与历史不同。摘要与首屏一致的成功组实际为 G1/10，重放 10，追加两次 11，返回标有更高水位的旧分页，再替换 12。另测无持久化快照、首屏失败、错误根键或作用域。切换到另一节点同名会话，向后台追加后切回。
- 预期结果：摘要不订阅时间线，普通默认快照，归档不可跟随。运行会话首次打开自动跟随。仅代际核对且同代首屏完整应用后以 G1/10 续接一次，11 只拼接一次，12 生效，旧分页不推进流游标。缺完整证据的空快照不能凭摘要虚构游标，错误基线不订阅。后台数据更新，前台不显示后台内容，切回不重复订阅。

### VTLM-003 连接失效与主动释放

- 用例级别：L5
- 操作步骤：令两节点同时跟随，断开 A 并放行旧页、侧表及旧流。A 新连接先授权再下发含原键的摘要，延迟新首屏。分支重跑摘要缺键、拒绝、降为通知权限、停止、归档、删除、销毁窗口，在回补待决时重复释放，再放行响应并重放旧帧。
  - 分别先触发 `device_revoked` 或 `auth_rejected` 和短时 `network_unreachable` 或 `heartbeat_timeout`。重连中穿插同代撤权告别、迟到的在线快照与下代同节点同会话重新授权，核对原稿、提及、临时附件、待发请求和跟随意图。
- 预期结果：断开即清除 A 旧投影，B 仍可更新。只有同节点获权且摘要确认键后才重读，用新连接及新快照水位恢复。缺键不读，拒绝、撤权和删除不保留恢复意图。可用连接退订不重复，释放后旧结果不再更新或发请求，窗口销毁后监听回到初始数。
  - 明确失权保留原因并清除原目标的草稿和跟随意图，旧在线事件或将来重新授权均不能恢复。仅短断且重新确认原目标有权时可以恢复允许保留的内容和意图，附件须重新选择，无旧请求重放或跨会话影响。

### VTLM-004 分页回补与缺口判定

- 用例级别：L5
- 操作步骤：从 G1/5 发出滞后通知，目标为 15，按主域倒序回传覆盖 11 至 15、6 至 10 的同代完整片段，固定边界 15。另测有展开域时的子页和有效侧表，再投递 16。分别重跑缺少必要轮或轮内片段、尾页只到 14、写入缺口、错误根键或作用域、侧表代际冲突及回补失败。触发重新读取并返回完整历史。
  - 在固定恢复的完整轮边界同时返回下一轮位置和续读令牌，分别让下一页吻合、跳过所声明的轮或错域，另测未声明下一轮时的合法稀疏轮号。挂起 G1 的首次 `stream_lagged` 恢复，先送达 G2 摘要，再分别释放 G1 正常页和错误。
- 预期结果：旧流停止，不能因同条目合并后的事件号不连续就推断丢失。按必需范围核对，完整回补后按 G1/15 重订，16 只应用一次。异常数据不污染索引，无法证明完整时可见缺口或错误，不显示已完整恢复，不越过缺失区间续订。重新读取能建立有效基线。
  - 固定恢复使用原令牌，另核对明确声明的下一轮。声明冲突即拒绝，未声明不要求轮号相邻。摘要先换代也取消旧读，对仍获授权的原目标按新代有界重建。旧正常页与错误均无权覆盖新状态、丢失选择或重订。

### VTLM-005 换代重建窗口与异常中断

- 用例级别：L5
- 操作步骤：在 G1 旧页在途时发重置至 G2，延迟 G2 首屏，释放旧页和旧帧。首屏为 G2/3，在返回前让桥产生 4，收到续订后按请求游标回放，接着推送 5。另测重建失败、流拒绝、流关闭，错误中放入唯一合成标记，恢复权限后从界面或模型触发重读。
- 预期结果：重置即停旧流并清空旧行、侧表和游标，旧结果不能复活。重订使用 G2/3，4 和 5 有序且各出现一次。中断有脱敏提示及重读入口，不泄漏错误标记，不自动循环重试，合法重读恢复。

### VTLM-006 高频正文与结构变化分离

- 用例级别：L5
- 操作步骤：在主、子两个长历史视图分别回放 CTI-001 同键双锚序列，保留可见行与解析块引用，连续向同一行分片追加带稳定前缀的 Markdown，另向后台会话发不同正文。在显示帧刷新前插入新行和待决卡，再刷新并替换目标正文。记录历史规模、输入帧数、通知和刷新行数、解析复用量及最后序号。
- 预期结果：逐帧归并无丢失，正文只刷新目标行，同键另一个锚点及另一域不串用缓存或解析块，无关行引用稳定，后台不触发前台正文刷新，无逐帧全表重建。新增和待决不等待正文刷新。稳定块有复用，最终正文及结构与顺序完整处理一致。

### VTLM-007 双内核富文本、复制与只读过程

- 用例级别：L6
- 操作步骤：历史返回标题、列表、表格、引用、行内样式、脚本和事件属性文本、HTTP(S) 及 javascript、data、vbscript、file 链接。流式追加未闭合带语言代码，再补闭合。点击复制分别模拟成功和拒绝。展开和收起思考、工具，检查非文本结构、待决审批和提问。
- 预期结果：受控节点结构正确，危险文本无可执行元素或副作用，仅 HTTP(S) 可点击。代码有着色，闭合前有输出中提示，闭合后消失，复制值等于代码原文，成功与失败反馈有别。展开可读，非文本类型明确、原数据保留，待决可见且不发裁决。

### VTLM-008 双内核跟随与重新授权

- 用例级别：L6
- 操作步骤：从已获准节点的摘要列表选择会话，打开运行会话 A，切换到普通 B，向 A 发增量。点击跟随 B，返回 A。模拟远端断连、新连接、重新授权和摘要确认，分别检查桥请求与可见正文。恢复后点击停止，再投递旧帧。
- 预期结果：A 自动跟随，B 点击前为快照，后台增量仅回到对应会话时可见。断连后旧正文不可见，确认前不提前读历史，确认后从新基线接收增量。停止后不再刷新或取消宿主任务。

### VTLM-009 双内核长历史与阅读锚点

- 用例级别：L6
- 操作步骤：在主视图加入 CTI-001 的两次执行，连续加载多于展示窗口容量的变高消息，记录总行数、窗口上限和最大挂载行数。跟随到底追加，向上翻阅，使第二个同键条目位于首个可见位置，记录其锚点、条目键及相对滚动容器顶边的偏移。前插旧页，再追加尾行并改变锚点上方内容高度，布局稳定后复测。双向浏览至两端，再上翻并点击回到最新。
- 预期结果：挂载数不超过实现窗口上限且小于总数，两端可达。跟随到底时保持最新，上翻后不被拉回，前插和高度变化后仍定位到同键的原锚点并保持相对位置，记录实际像素偏移。回到最新后尾行可见，继续追加能跟底。

### VPRM-001 提交权限、共享队列与取消

- 用例级别：L5
- 操作步骤：对在线可写普通会话分别设空闲、运行且已排两条、已排三条、非运行但待审批或追问。提交正文，再清空草稿尝试停止运行。对只读、离线和归档分别重复提交和停止。
- 预期结果：空闲和运行未满时各发一次 session_prompt，没有额外配置时只需目标 sessionId、用户 text 和 attachmentBlobIds，Vue 省略未选的 `effort` 和未提供的单轮选项。满队及待决阻塞保留草稿，不提交。运行无草稿停止只发 session_cancel 和 sessionId，队列数跟随摘要，不自行出队。无写权限、离线或归档均无写命令。

### VPRM-002 选择和手打引用

- 用例级别：L5
- 操作步骤：提供 a/index.ts、b/index.ts、已删文件、显式二进制文件及图片。查询并选择首项，单独提交引用。另提交含 @b/index.ts:L1-L5 和 @index.ts 的正文。挂起 A 的文件查询，切换到 B 后返回结果。
- 预期结果：候选排除已删及二进制文件。选择只替换对应查询，纯引用提交含完整相对路径。手打引用保留路径和行号，同名歧义保留原文。迟到的 A 列表不进入 B。

### VPRM-003 附件边界与租约清理

- 用例级别：L5
- 操作步骤：向指定节点选择 16 MiB 与多一字节的文件。对已上传附件分别移除、删除会话、释放窗口或确认发送成功后释放窗口。另挂起上传，切换会话或断开并重新连接后再返回。
- 预期结果：仅合规文件按原始字节上传至所属节点，超限有提示。有效连接上丢弃未发附件各尝试一次 blob_lease_release，已发送附件不释放。回执不串会话，旧连接上传不挂入新草稿，也不借新连接释放。

### VPRM-004 在途锁定、拒绝与未知结果

- 用例级别：L5
- 操作步骤：在同节点不同会话及跨节点同会话 ID 写入不同草稿。延迟带附件提交，重复发送并尝试移除，切页后分别返回成功、明确拒绝、结果不明。再模拟断开重连、旧成功迟到及撤权或删除。
  - 分别先触发 `device_revoked` 或 `auth_rejected` 和短时 `network_unreachable` 或 `heartbeat_timeout`。重连中穿插同代撤权告别、迟到的在线快照与下代同节点同会话重新授权，核对原稿、提及、临时附件、待发请求和跟随意图。
  - 让已派发的两次独立请求在认领前、认领后分别返回相同 `capability_unsupported`，另测派发前本地中止和切换后迟到拒绝。逐次核对节点临时行与正式引用、文件、客户端显示、重选、释放与下一次提交实参。
- 预期结果：在途只提交一次且附件不变。成功只消费原稿并跟随原会话，拒绝保留文字和有效附件。未知结果提示核对，不自动重发、不重复提交或主动释放归属未明的租约。断开后仅重新授权并核对同一会话才恢复文字，附件需重选。旧回执不改变新状态，撤权与删除清除对应草稿。
  - 明确失权保留原因并清除原目标的草稿和跟随意图，旧在线事件或将来重新授权均不能恢复。仅短断且重新确认原目标有权时可以恢复允许保留的内容和意图，附件须重新选择，无旧请求重放或跨会话影响。
  - 拒绝本身不能证明旧租约能重用。归属未明的旧标识不得自动释放、重传或用于新请求。保留可核对的文字和确认有效的附件，明确提示需重选。仅能移除、释放或派发有证据有效的新租约。既有正式引用保持。

### VPRM-005 输入、排队和停止

- 用例级别：L6
- 操作步骤：选择冷会话，聚焦键入，推送连续正文增量。令节点声明支持转向，再分别模拟输入法组词回车、Shift/Ctrl/Meta 加回车，再以普通回车提交。推送运行摘要后输入并排队，模拟队满再次提交。测试有草稿、有选区和清空且无选区时的 Ctrl+C，另一次用按钮停止。
- 预期结果：流更新保持焦点和输入内容。仅一个主操作随状态切换，组词和组合键不提交，普通回车发送或排队各一次，满队保留原稿。仅运行且无草稿无选区时快捷停止，按钮停止同样各发一次取消。全程无预热、配置写入或转向命令。

### VPRM-006 引用、草稿附件预览与窄窗安全

- 用例级别：L6
- 操作步骤：键入 @，按 Esc 收起并重新打开，选长路径后纯引用发送。点击含行号引用，确认实时来源并返回。选择文本、带标签的长文本、损坏或不支持格式的文件，另粘贴合成图片。分别点击名称、关闭和移除。延迟本地读取，切至同节点另一会话及另一节点同名会话后放行，再回原会话只发图片。逐次记上传、本地读取、存储、发送和释放次数。注入含 HTML 标记与长连续字符的文件名或拒绝提示，检查节点、命令和元素边界。
- 预期结果：Esc 不提交。引用按原会话定位。仅点击附件名称后本地只读预览，文本和图像可辨，截断、读失败与不支持有明确提示。预览及关闭不额外上传、持久化、发送或释放，保留原稿和附件，旧读取不串页。移除与预览独立。两次提交分别携带引用文本和图片 ID，移除只释放一次，成功图片无释放。标记不生成可执行元素，页面与输入区无水平溢出，主操作完整可达，无未处理页面错误。

### VGAT-001 点击时复核权限与待决目标

- 用例级别：L5
- 操作步骤：对本机所有者和远程客户端分别裁决审批、提交表单及尝试网页打开、确认、取消。更换为管理员、通知端和未知权限。保留旧点击回调，分别在切会话、离线、撤权、归档、投影缺口或恢复中、条目与待决聚合不符、换代后触发。
- 预期结果：仅在线可写且目标仍有效的 local_owner 和 remote_client 可操作普通卡，网页操作仅限 local_owner。合法请求准确绑定连接、根会话和待决标识，其余零派发。

### VGAT-002 重复提交与乱序回执

- 用例级别：L5
- 操作步骤：挂起审批和回答，连点并切走再返回，对另一根会话、另一连接和不同卡种复用同一标识。依次模拟成功后延迟终态、明确拒绝、结果不明和目标错配，错误含敏感哨兵。删除会话、连接重建或换代后重建同名卡，再释放旧回执。
- 预期结果：各目标独立，处理中和成功待投影时每项仅发一次。只有宿主终态更新计数与结果。拒绝不伪造成功，结果不明时锁定并提示重新读取，无自动重试。旧或错配回执不改变新卡，错误提示和日志无哨兵。

### VGAT-003 结构化答案与字节边界

- 用例级别：L5
- 操作步骤：构造两张含推荐单选和多选的多题卡，分别打开和关闭卡片级 allowCustomInput。分别取消最后一项，尝试缺题、纯空白、越权补充、仅有效补充，以及首尾去空白后 UTF-8 长度为 16384 和 16385 字节的混合中文输入。检查提交与跳过命令。
- 预期结果：推荐预选不计作手动确认。缺答、空白独答与超限无法提交，禁填卡不携带补充正文。允许自填时有效说明可独立作答，恰好上限通过。提交逐题保留原题与选项标识，卡片级 decision.customNote 仅一份，跳过仅发取消决定。

### VGAT-004 审批选项展开与明确取消

- 用例级别：L6
- 操作步骤：回放命令审批和子代理冒泡的补丁审批，混入超过四项的乱序标准选项、同名异标识及未知选项。切换会话后返回，展开全部并选择未知项，另一张点击取消本轮。分别回放终态。
- 预期结果：来源、工具、原文预览可辨，按 kind 排列且所有候选可达。接收、切换与展开零裁决。两次点击各发一条 approval_decide，分别携带精确原 optionId 和取消决定，终态只读。

### VGAT-005 多题交互、跳过与终态回看

- 用例级别：L6
- 操作步骤：用题号与前后翻页切换推荐单选及多选，取消最后一项再补答，填写允许的说明并提交。回放与本地草稿不同的 submittedAnswer，切换逐题与全部视图。另开一张未答完的卡跳过并回放取消。
- 预期结果：确认进度与推荐分离，切题保留选中状态且不发命令。仅提交和跳过各发一次 elicitation_respond。回看完整展示宿主题干、答案和说明，跳过明确标记，终态不可编辑，草稿不持久化。

### VGAT-006 本机网页授权与异常卡安全呈现

- 用例级别：L6
- 操作步骤：本机先查看脱敏 urlAuth，再点击打开、完成授权，另一张直接取消。切换远程客户端重放。加入空卡、模式冲突、未知模式和含 HTML 事件属性文本的诊断，检查 DOM、导航、新窗口及命令记录。
- 预期结果：无自动操作或前端直开网页。打开仅发 elicitation_open_url，仍待确认。完成和取消分别经 elicitation_respond 发 url_auth_completed 和 cancelled。远程仅有本机引导，无网页授权按钮。异常与诊断卡只读，无脚本执行、原始授权地址泄漏或裁决命令。

### VCFG-001 新建会话的候选隔离与默认值

- 用例级别：L6
- 操作步骤：两节点提供同标识但名单不同的自定义驱动，另含禁用驱动。用键盘选择非默认模型和高危权限，切换驱动再返回，取消后重开。覆盖有、无权限枚举的驱动。分别不选、选声明默认项、先选非默认再选回默认、只改一项、同时改两项后提交。核对 `session_create` 序列化载荷中 `model` 和 `permissionMode` 的键及值。另在提交前撤下所选候选。
- 预期结果：候选只来自当前节点启用的目标驱动，高危项有文字警示。切换驱动和重开均清空旧选择，取消不建会话。每次提交只建一次，未选、选默认或选回默认的对应键必须不存在，不能用 `null` 代替。仅仍有效的显式非默认项传入对应标识，单项变化时另一维不跟随写入。撤下选择后不得按旧项创建。

### VCFG-002 运行配置的单项更新与异步隔离

- 用例级别：L6
- 操作步骤：回放观测值与声明默认值不同的会话，再回放空名单。在线可写、未归档且空闲时分别切换模型、高危权限，再各自从非默认值明确切回声明的默认项。记录原值、目标标识和每次出站字段。挂起更新，重复操作并尝试发送。分别模拟忙碌、离线、归档、撤权和切到另一会话，释放旧回执。另注入标识错配的成功回执和含敏感哨兵的失败回执。
- 预期结果：观测值只回显，空名单无虚构选项，高危权限有警示。每次有效变更只发一条 session_config_update，携带正确会话标识和单个变化字段，切回默认时也须显式传入真实默认标识，不能用 `null` 或省略代替，未变维度的键必须不存在。处理中无重复更新和消息发送，无权或不可写状态不派发。成功后刷新宿主摘要，错配不报成功，结果不明提示核对，旧回执不改变新会话，失败不自动重试，提示与日志不含哨兵。

### VCFG-003 推理强度仅随目标会话普通消息发送

- 用例级别：L6
- 操作步骤：在支持推理强度且名单非空的会话 A 选择非默认值，发送普通消息，再选回默认发送。重新选择后切到 B 发送。分别在选择后移除该档、清空名单或关闭支持标记，再发消息。核对各次 `session_prompt` 序列化字段和配置命令。
  - 用户显式修改强度后在原会话继续普通输入，另组手动选回默认。逐轮检查编辑器选择、实际命令及跨会话对照。
- 预期结果：仅目标会话发送时仍受支持的显式非默认选择进入 effort。Vue 未选、选回默认、失效或不支持时该键必须不存在，显式 `null` 不符合前端判据，B 不继承 A 的选择。无能力或名单为空时不提供可选强度，选择强度不触发 session_config_update。
  - 仍显式选择时按当前有效选择发送。手动回默认后不下发覆写，不能将手动重置记作自动清空。

### VSTG-001 节点内导航、断点与草稿保留

- 用例级别：L6
- 操作步骤：进入获准节点的会话列表，提供运行中和待审批会话及另一节点的同名会话。按标题搜索、清空，再打开会话输入草稿。切换明亮白昼、深空黑、深海蓝灰，在宽窗拖动左右分隔条。依次调整至 1140、1139、809、808 和 390 像素宽，窄窗返回列表再进入原会话，打开协作抽屉，按 Esc 关闭并恢复宽窗。记录焦点与桥上连接次数。
- 预期结果：搜索仅匹配当前节点摘要，状态与摘要一致。三主题实际变色，宽窗五区依次排列，拖动分别改变列表和协作区宽度。低于 1140 时协作区转抽屉，低于 809 时列表与详情可互返。抽屉打开时背景不可操作，Esc 关闭后焦点回到入口。全程保留原草稿，未重建连接。

### VSTG-002 当前主时间线的只读协作投影

- 用例级别：L6
- 操作步骤：会话 A 的主历史含两份不同计划、截断的文件差异和历史子代理，打开各协作页，再追加和替换条目。单测记录索引读取键和订阅数。关闭后重开，切至空会话 B，投递 A 的迟到事件，再让当前会话换代并复用旧条目键。
- 预期结果：按主时间线顺序显示最近计划、文件差异预览与历史子代理索引，明确截断与缺失，空态无示例内容。普通增量只读变动键，无全量回读或额外工作区读取。关闭释放协作订阅，后台跟随正常，重开显示最新内容。切换和换代后不显示旧数据。

### VSTG-003 显式检查、纯文本与逐层还焦

- 用例级别：L6
- 操作步骤：准备含 HTML 标签和唯一哨兵的消息及缺少原始字段的消息。另放两个同键异锚条目，检查第二行时更新第一行。右键打开菜单后按 Esc，再分别用上下文菜单和键盘选择检查，核对协作区文本、元素、日志与存储。分别点击返回、按 Esc，并在来源条目卸载后再关闭一次。检查期间触发换代。
- 预期结果：取消菜单只关闭当前层并还焦，显式选择后才展示选中锚点对应条目已投影的 JSON，更新另一行不改选中内容。标签按文本呈现，不生成对应元素、不执行脚本，缺失原始字段有提示，日志和持久化存储无哨兵。返回或 Esc 恢复来源焦点，来源卸载时聚焦当前详情。换代关闭旧检查。

### VFIL-001 按需读取、分段边界与过期回执

- 用例级别：L6
- 操作步骤：打开工作区文件页，筛选截断清单，分别加载含基线的内联文件和旁路文件。让新旧两侧内容不同，在分段处拆开中文字符，正文含 HTML 标签与唯一标记。测试每侧恰好 512 KiB、超出一字节、二进制、失败、路径穿越、重定向和错误分段范围。返回其他会话或路径的结果。延迟清单或正文，分别在切换文件、退出、切换节点、连接换代与撤权后释放，检查请求、界面和日志。
- 预期结果：仅在具备权限时按需请求当前会话，筛选结果准确，清单截断可见。按所属节点读取正确分段，限内两侧完整且无乱码。超限、二进制与读取失败有明确提示，非法路径、重定向、错误分段及错配回执均无法注入内容。失效读取中止或丢弃，迟到结果不覆盖新状态。标签仅作文本显示，日志和错误不含正文标记。

### VFIL-002 历史补丁隔离与只读导航

- 用例级别：L6
- 操作步骤：准备两个轮次及实时工作区的同路径不同内容，分别打开内联、旁路和缺失完整补丁的快照，变更实时数据并检查请求记录。进入实时审阅，在源码和 Split 间切换，用含两个变更块、长行及连续未改行的文件测试前后定位、折叠展开、换行与多处命中的页内搜索。切换文件，打开已删除文件并沿引导查看旧版。
- 预期结果：快照标明历史来源，仅展示所选条目的文件集和补丁内容，缺失时明确提示，不调用实时正文接口补齐。实时变动不改写快照。新旧行、变更块与搜索定位准确，折叠及换行可逆，切换文件不残留上个文件的命中。删除文件可从源码引导进入 Split 查看旧行，无写入入口。

### VFIL-003 新版选区、草稿归属与逐层还焦

- 用例级别：L6
- 操作步骤：保留已有草稿，在源码及 Split 新版点选第 5 行，再点该行取消。重选后按 Shift 反向扩选至第 2 行，再试选旧版删除行。记录区间与行数，分别复制、引用回对话、输入带首尾空格的单行问题并追问选区，再点草稿引用。各步核对正文、焦点、原会话及发送次数。尝试不安全路径、非正行号、归档会话及选中后切换会话或撤权。重选后对照打开与不打开搜索，在宽窗协作区与窄窗抽屉逐次按 Esc，记录各步的选区、文件和焦点。另在来源控件已卸载时退出。
- 预期结果：仅新版可选，单行引用为 `@src/a.ts:L5`，再次点击该行清空选区，反选得到 `@src/a.ts:L2-L5` 和 4 行。复制内容为新版第 2 至 5 行，草稿不变。引用和追问只向当前可编辑草稿追加规范引用及用户填写的问题，保留原稿及问题的首尾空格，成功后关闭协作区并聚焦主输入框，无自动发送或排队。非法、过期及只读操作不改草稿。点击草稿引用仅定位实时工作区，目标有效时高亮新版闭区间并滚动可见。搜索打开时 Esc 只关闭搜索并还焦审阅区，保留选区与文件。无搜索时有选区则只清除选区。再按 Esc 返回文件列表，退出协作区时恢复来源焦点，来源已卸载时落到可用的后备控件。

### VAGT-001 历史分页、实时合并与迟到回执

- 用例级别：L6
- 操作步骤：从协作区依次选择历史子代理 A 和带可靠标识的实时委派 B，另投递缺标识的同名委派。记录根游标，按 forward_from_first 正序续读同轮分片与后续子页，在根与两个子域分别放入 CTI-001 的同键双锚样本，先推送同键同锚的新版实时消息再回放旧页，切换子代理再返回。分别返回根会话、子标识、代际或条目归属错配的页、含正文标记的错误及写入缺口。延迟请求，分别在退出详情、切换子代理、切换根会话或节点、重置换代和撤权后释放。
  - 在普通历史写入有缺口时，分别按主域倒序、子域正序让一轮分跨多页。覆盖合法 `lastTurnComplete=false` 或 `firstTurnComplete=false`、错误接缝、完整轮后同时给 `nextCursorTurn` 和 `nextContinuation`。完整轮之后让短时令牌超过 30 秒或受压失效再点下一页。暂停同步时同时显式查看主、子历史。
- 预期结果：只按当前根会话和可靠子标识按需读取，不凭名称串联。主子视图逐行对照各域的两个锚点和末次事件号，正文和位置独立，同键同锚的旧页不新增行。子页按序合并且不重复、不回退实时版本、不推进根游标。错配及过期结果无法写入当前详情，失败与缺口有明确提示，错误和日志不回显正文标记。浏览不新增独立子会话控制通道。
  - 同轮未完仅按对应续读令牌和方向接续，错误接缝拒绝。完整轮优先用下一轮游标，不依赖已到期的令牌，不混传位置。子历史始终可显式浏览，主子进度相互独立。浏览不抹掉已有缺口、不推进实时水位、不恢复写入。

### VAGT-002 委派步进、四档密度与复制范围

- 用例级别：L6
- 操作步骤：让根会话与两个子代理各含唯一正文标记，目标子代理有未载入页。点击委派并用 `[`、`]` 前后切换。回放含标签的正文、连续已完成工具、运行中与失败工具、待决审批和提问、同轮多条回复。检查默认档，依次切换全展开、精简、专注，复制目标对话并核对剪贴板和桥调用。
- 预期结果：选中项、代理身份与状态一致，运行中提示随主回合统一取消，无独立停止入口。正文标签不会执行。初始继承主视图密度，全展开保留过程，精简合并已完成步骤，专注隐藏中间活动并保留最终回复、待决事项、运行中及失败工具。复制仅含目标已载入正文，不混入根或其他代理内容，缺页时不宣称完整。

### VAGT-003 历史文件快照与逐层还焦

- 用例级别：L6
- 操作步骤：在 1280×800 与 390×600 下覆盖 daylight、obsidian、slate 三主题。为子代理两个条目和实时工作区准备同路径不同内容及各自独有文件。记录原子代理、可见锚点及触发焦点，分别由子详情的关联文件与子时间线文件变更卡进入指定条目的协作区审阅，核对文件集与正文，选中新版行并打开搜索。逐次按 Esc，记录当前层和焦点。另测只带选区和无选区的返回，再重新进入后直接用返回按钮复测。
- 预期结果：仅展示所选条目的历史文件和补丁，不以实时内容补齐。有搜索时 Esc 只关闭搜索并还焦审阅区，保留选区与文件。有选区而无搜索时只清选区。都没有时按 Esc，或直接使用返回操作，均回原子代理，恢复原位置和触发焦点。再按 Esc 逐层回到子代理列表和会话。各层控件可达，根窗口无水平溢出。

### VEXT-001 目录入口、分页与驱动切换

- 用例级别：L6
- 操作步骤：启动、刷新、切换节点并仅展开菜单。分别从活动目录更多和右键菜单进入浏览，提供禁用首项及两个启用驱动，第二个未声明列举、预览和恢复能力。加载含重复原生标识和已登记项的下一页，切换驱动并返回不支持错误。关闭、切换目录或重连后释放旧页。用离线、无读权限和仅通知节点复测。另在宽窄窗打开浏览弹窗，焦点停在驱动按钮时按 Esc，核对当前层、返回焦点和派发次数。
- 预期结果：进入浏览前无 `external_sessions_list`。打开仅请求当前连接和目录的首个启用驱动，翻页沿用返回游标，追加时去重，从可接管列表过滤已登记项并单独展示已登记标识。切换只查询选中驱动，能力提示不阻断尝试，宿主不支持时可读提示且仍可切回。旧页不污染新列表，离线或未授权不发起查询。Esc 只关闭最上层浏览弹窗并还焦来源，退出不发登记、发送或接管请求。

### VEXT-002 只读预览、归属与附件回收

- 用例级别：L6
- 操作步骤：点击原生会话，返回含截断标志、脚本和事件属性标签的预览。检查常规列表、时间线和持久化状态。延迟另一预览，切换目标、退出或撤权后返回，另试目录、驱动或原生标识错配。分别移除附件、携附件退出、切换节点后完成旧上传。用 Esc 逐层退出并检查焦点。
- 预期结果：点击后浏览弹窗关闭，预览显示截断提示和字面文本，无标签执行。预览仅驻留独立内存，不改写常规会话，不派发建会话、预热或接管命令。旧结果与错配响应不能覆盖当前视图，未发送附件含迟到上传仅经原连接释放一次。Esc 每次退出一层并还焦。

### VEXT-003 显式登记、正文校验与主时间线跟随

- 用例级别：L6
- 操作步骤：只读与可写用户分别尝试空草稿登记、仅附件、附件加空白、补正文后发送。对照普通会话仅附件发送。尝试未声明图片支持的驱动、超限文件及显式选择推理强度。连击提交，分别返回成功、结果未知、成功后刷新失败。延迟回执期间切换节点或会话，另返回会话标识或代际错配的列表和首屏。
  - 让已派发的两次独立请求在认领前、认领后分别返回相同 `capability_unsupported`，另测派发前本地中止和切换后迟到拒绝。逐次核对节点临时行与正式引用、文件、客户端显示、重选、释放与下一次提交实参。
  - 外部会话接管前显式选多项，在提交前逐键撤销声明、修改默认值、改变适用范围或保持不变。对照未显式选择、仅登记和只重选一项。
- 预期结果：只读无写请求。仅登记的 `external_session_prompt` 携带 `text: null`、空附件，不能借登记丢弃草稿。仅附件或附空白不接管、不代填，提示补正文，补充后仅发一次用户正文与所属附件标识，普通会话仍可只发附件。不支持的图片和超限文件被拒绝，未显式选择的配置不覆写。结果未知不重试、不提前释放已派发附件，刷新失败单独提示且不重复接管，错误不泄漏正文。两条路径成功后刷新列表，仅同节点、会话和代际匹配时进入主时间线、加载首屏并跟随，迟到回执不抢回焦点。
  - 拒绝本身不能证明旧租约能重用。归属未明的旧标识不得自动释放、重传或用于新请求。保留可核对的文字和确认有效的附件，明确提示需重选。仅能移除、释放或派发有证据有效的新租约。既有正式引用保持。
  - 只按最新有效声明下发用户明确请求的键。已失效的选择逐键提示并停止派发，仅部分重选不得提交。其余默认项不得回填，合理未选项不阻止提交。

### VSYS-001 分组导航、授权与焦点恢复

- 用例级别：L6
- 操作步骤：以本机所有者打开设置并逐页切换，检查全局用量和桥接请求。在瘦身确认框连续分次按 Esc。以无会话读取权的本机管理员、远程客户端、仅通知节点复测。延迟运维响应，分别换页、换节点、断连重连或关闭设置后再返回。
- 预期结果：工作台含通用、外观、通知、快捷键，运行环境含节点连接、智能体驱动，远程接入含网关服务、信任设备，系统含存储空间、数据备份、运行诊断、关于。仍展示的未接入项明示状态。无完整全局用量数据源时不显示全局用量占位，不提供用量统计入口，不请求或推算全局用量。打开设置不预热驱动。管理员可使用本机运维且不请求会话列表。远程隐藏本机管理入口，仅通知角色还隐藏存储。旧响应不回填，旧确认不能操作新节点。Esc 逐层关闭并还焦。

### VSYS-002 节点账单与冷态瘦身

- 用例级别：L6
- 操作步骤：为本机所有者、管理员与远程客户端提供数值可区分的账单，分别返回正常和软水位预警。打开确认后取消，再打开并连续提交。模拟释放成功、结果未知和成功后刷新失败。以仅通知角色尝试读取与瘦身。
- 预期结果：按当前节点回显数据库、WAL、空闲页、子代理占比和附件占用，远程不露物理路径。预警不自动清理。确认标明目标及仅折叠冷态过程、保留主对话和图像附件。取消零派发，确认只向所属连接发送一次 `storage_compact_cold`，成功呈现释放统计并刷新账单。未知不报成功，刷新失败单独提示，均不自动重试写操作。仅通知角色无存储请求。

### VSYS-003 脱敏诊断与备份指引

- 用例级别：L6
- 操作步骤：以本机所有者和管理员分别触发诊断，向报告及错误注入未知字段和合成敏感值。尝试空值、相对路径、波浪号、目录结尾和非法文件名，再提交含空格及单引号的合法绝对文件路径，分别模拟成功及未知结果。两类远程角色尝试诊断和备份。
- 预期结果：仅显示允许的系统和驱动探测信息，页面和错误不泄漏敏感值。非法路径零派发。合法提交按原路径调用一次 `host_backup_create`，成功按回执展示路径、身份指纹及按平台安全引用路径的只读 `auri backup restore --input` 指引。页面无恢复入口或恢复请求，未知不报成功、不自动重试。远程无诊断和备份入口或请求。

### VDRV-001 本机授权与按需读取

- 用例级别：L6
- 操作步骤：分别以本机所有者、管理员、远程客户端和仅通知角色打开普通设置并切换偏好，再尝试访问驱动页。提供同轨道不同来源的集成与可用目录。延迟列表响应，分别在离页、换节点、断连重连后释放旧响应。
- 预期结果：普通设置零驱动查询。仅本机所有者和管理员进入驱动页时请求 `harness_config_list {}`。按宿主声明区分集成、声明式来源与可用目录，安装指引只读。远端无管理入口或管理请求。本次读取允许 IVW-013 的按需能力查询，浏览不触发写入、重载、会话创建或预热。离页清除草稿，旧结果不回填。

### VDRV-002 目录添加、自定义参数与权限

- 用例级别：L6
- 操作步骤：从目录添加，再自定义添加含空格及独立参数的驱动。分别尝试混合大小写的 .cmd 和 .bat 路径、控制字符、无效 JSON、非字符串项，以及 64 与 65 项、单项 1024 与 1025 字节、名称 128 与 129 字节的 UTF-8 样本。编辑不同来源和轨道的记录，覆盖缺少可选字段、无权限枚举及高危权限，分别修改启用状态、程序和权限，核对请求及成功回读。
- 预期结果：目录添加的 `harness_config_update` 仅带 harnessId、enabled。自定义显式声明 `declarative_acp`，保留显示名、程序和参数数组顺序及空格。合法上限可提交，非法或超限输入提示且零派发。按来源和轨道显示适用字段，仅提供真实权限选项并提示高危风险，不按厂商推断。未改参数及观测默认不写回，成功后按宿主回读展示。

### VDRV-003 移除确认、显式重载与失败反馈

- 用例级别：L6
- 操作步骤：尝试移除内置、未授权、缺少可移除标记及明确可移除的非内置项。取消确认，再分别在确认前切换节点和正常确认时连续提交。手动连续触发环境重载。针对写操作模拟成功、回执身份不符、断连、结果未知及成功后列表刷新失败，在错误中注入合成路径与参数。
- 预期结果：禁止移除的记录、取消和过期确认均零派发。复核授权后仅向所属连接发送一次 `harness_config_remove {harnessId}`，显式重载仅发一次 `harness_reload_env {}`。核对连接和回执后刷新，不把错配或未知结果当成功。未知与刷新失败分别提示，刷新前阻止重复提交，不自动重试写操作。提示与日志无路径、参数或原始错误。

### VGWY-001 本机权限、开关确认与短期配对码

- 用例级别：L6
- 操作步骤：以本机所有者、管理员、远程客户端和仅通知角色访问网关与信任设备页。模拟已关闭、已开启及缺少指纹的状态，分别取消、换节点后确认和正常确认开关。开启后申请配对码并点击复制，推进时钟至过期，另测关闭网关、离页和断连时仍有有效码或签发回执迟到。
- 预期结果：仅本机所有者和管理员可管理，远端无入口、管理查询、订阅或写入。读取 `remote_status` 和 `host_status` 不自动开启。确认框列出监听地址、TLS 模式与分组指纹，开启前核对宿主身份，开启后以实际 TLS 指纹为准。信息不足、取消和旧确认零派发，有效确认仅发一次对应的 `remote_enable` 或 `remote_disable`。仅按需发送 `remote_pairing_code`，`ttlSeconds` 为 300。展示倒计时和网络可达性提示，仅显式复制写入完整合成码。过期、关闭、离页或断连立即清除并禁止复制，迟到结果不回填，持久化与日志无原文。

### VGWY-002 待审刷新、角色限制与裁决回执

- 用例级别：L6
- 操作步骤：延迟 `pairing_requests_list` 跨过刷新周期。对 client 分别保留原角色、降至 notifier，对 notifier 尝试提级再按原角色批准，另测拒绝。确认期间模拟设备、指纹或角色变化、请求过期、未知角色和连续提交。返回匹配、错配回执或提交后断连，再离页。
- 预期结果：仅活动管理页刷新，同一时刻最多一次待审查询。核对请求标识、设备、期限、角色和分段的 64 位公钥指纹，批准仅通知角色前突出受限警示。提级、过期、未知及目标变化均零派发。每次有效裁决仅发一次 `pairing_request_decide`，携带所属 requestId、approve，仅批准时传入所选 grantedRole，拒绝时省略。回执匹配后刷新，错配不报成功，断连未确认时提示结果不明，不自动重试写入。离页停止轮询。

### VGWY-003 设备推送、绑定脱敏与分级撤销

- 用例级别：L6
- 操作步骤：挂起 `device_list`，先推送较新的 `paired_devices` 再释放旧查询。提供已绑定和未绑定 client、绑定多个目标的 notifier，注入合成公钥、路由标识与令牌，检查页面文本和属性。分别取消和确认两类撤销，确认前另测设备消失、角色或认证代次变化。模拟成功、断连与离页，再投递旧推送。
- 预期结果：旧查询不能覆盖新推送。显示角色、分组指纹、客户端绑定状态和通知设备绑定数，页面及错误反馈无原始 HPKE 公钥、完整路由标识或令牌。确认框按角色说明影响，撤销 notifier 提示关联客户端绑定受影响。取消或目标失效零派发，复核通过仅发一次 `device_revoke {deviceId}`，成功刷新设备和关联绑定。失联未确认时提示结果不明，不自动重发。断连或离页释放订阅与计时器，旧推送不污染新页面。

### VNOD-001 角色入口、粘贴校验与脱敏

- 用例级别：L6
- 操作步骤：分别选中本机、远程客户端和仅通知节点。粘贴格式损坏、地址非法、节点或令牌缺失、指纹异常、已过期和指向本机的码。再粘贴有效 v1 码，核对预览，分别取消或等到过期再提交。检查页面文本、表单值、属性、持久化和日志。
- 预期结果：本机和远程客户端可管理当前桌面节点，仅通知端无入口。无效码和自连显示明确原因，有效码展示节点标识、地址和每四位分组的公钥指纹。未确认、取消和提交时已过期均不调用 `desktop_submit_pairing`。原码和令牌均不出现在上述检查范围。

### VNOD-002 单次提交、串行待审与批准归属

- 用例级别：L6
- 操作步骤：分别带备注和不带备注确认，连续提交，关闭并重新打开设置。将轮询挂起跨过刷新周期，依次模拟待审后批准、拒绝、过期、超时、提交失联和标识错配，错误中夹带合成令牌。另测窗口释放后回执迟到。
- 预期结果：每次有效确认仅调用一次 `desktop_submit_pairing`，携带原码和可选备注。窗口内只保留一个待审操作，关闭设置不丢失进度。仅以返回的 pairingSessionId 串行调用 `desktop_poll_pairing`，核对会话、请求和目标节点。匹配批准后仅按宿主快照更新侧栏在线状态及权限。拒绝、过期、结果未知及错配可区分，不误报成功、不泄漏原始错误或自动重发写入。终态、期限到达或窗口释放后停止轮询，迟到结果无效。

### VNOD-003 已保存节点操作、旧事件隔离与恢复探活

- 用例级别：L6
- 操作步骤：提供本机和两个已保存的合成远程项，选其中一个在线远程节点。分别主动断开、手动重连、短暂掉线及恢复，交错投递旧代次回执与事件。另测证书、认证失败和其他错误。移除时依次试取消、确认前替换原登记或使权限失效、正常确认。另用失效的原目标检验断开和重连的派发前拦截。逐项核对桥的命令、目标与次数、附件及回执。按 IVS-012 另以同根读回核对持久记录和对端状态。推送已移除项的旧快照，再重新配对。密集触发上线、聚焦、恢复可见，跨过节流期再触发，释放窗口后重复。用 VPRD-003 的同号响应与订阅帧在 C2 上交叉回放，逐项核对节点连接状态、摘要、可见正文及监听数。
- 预期结果：只对当前有效的原 `nodeId` 派发。主动断开仅调用一次 `desktop_disconnect_remote_node`，按 `user_disconnected` 显示手动断开和重新连接入口，不误报认证失败，保留桌面记录且在本次运行中停止自动重连。手动重连只调用一次 `desktop_connect_remote_node`。网络短断和 `auth_rejected` 分别取证，不替代主动断开。移除须二次确认，说明目标、断开连接、清理对应草稿和暂存附件、删除本桌面记录的影响。仅有效确认后调用一次 `desktop_remove_remote_node`，成功后记录消失。断开和移除均不撤销对端信任或删除远端会话。取消或目标、授权失效时该操作零派发，不因失效的确认额外释放附件。错误分类明确。断连清除旧会话投影，旧事件不能覆盖新连接、恢复已删除项或影响其他节点，重新配对按批准快照接纳。每个节流期内窗口至多调用一次 `desktop_probe_remote_connections`，下期可再次触发，不探测模型。释放后监听与计时器均停止。同节点 C1 事件和缺代次事件均不能改变 C2，C2 的有效响应和推送仍能正常更新。

### VWIN-001 关窗摘要、取消、确认重试与监听释放

- 用例级别：L6
- 操作步骤：打开设置，重复注入 `auriga://close-guard-active`，分别提供运行中两项、待审一项和异常摘要。按 Esc、点击取消，再次触发后连续确认。挂起确认回执，模拟失败后重试。分别在监听注册完成前后卸载窗口组件，再投递事件。
- 预期结果：设置上方只出现一个确认框，准确显示运行和待审计数，异常摘要保守提醒。Esc 仅退一层，取消保留窗口，两者均无关窗请求。确认期间仅调用一次 `desktop_confirm_close_window`，失败提示不回显原始错误，重试可再次派发。始终不发停机请求。窗口仅有一个关窗监听，卸载及迟到注册均释放，后续事件无效。

### VWIN-002 失联后显式恢复、授权切换与旧响应隔离

- 用例级别：L6
- 操作步骤：本机所有者与远程节点同时在线时注入 `auriga://host-disconnected`。观察断连态，再点击“重新连接宿主”。依次模拟失败后重试、重连中再次断开后旧握手成功、非法远程授权、本机标识与已有远程冲突。分别以所有者和管理员成功恢复，交错投递旧状态、会话摘要与远程增量。
- 预期结果：失联明确提示并清除旧本机状态和订阅，仅显式操作才调用 `desktop_reconnect_host`。失败可重试，过期或非法握手不能恢复在线，冲突不得覆盖远程节点。仅按当前有效握手恢复本机身份及 `host_status` 订阅。所有者恢复 `sessions_summary` 订阅和摘要查询，管理员无会话读取且看不到旧投影。旧回执不能污染新连接，其他远程节点持续更新。

### VWIN-003 按当前节点权限确认停机与识别受理状态

- 用例级别：L6
- 操作步骤：以本机所有者、管理员、远程客户端和仅通知端分别进入设置的节点连接页。核对状态和目标，先取消停机，再于确认前切换节点、撤销授权或替换连接。有效确认时连续点击，先模拟拒绝，再模拟受理并延迟投递实际断连事件。
- 预期结果：仅当前本机 `local_owner` 或 `local_admin` 可见停机入口。确认框说明目标与影响，取消、目标变化、授权失效或连接换代均零派发。有效确认仅向对应本机连接发送一次 `host_shutdown`。拒绝不误报成功，受理时不宣称已离线，断连事件到达后才显示断开。全程不强杀、不关窗、不自动重连。

### VAPP-001 两处切换主题与窗口隔离

- 用例级别：L6
- 操作步骤：打开两个相同启动条件的窗口。在一处经设置外观页和工作台按钮分别切换 Obsidian、Slate、Daylight，用键盘退出并重开设置，切换节点和授权角色。对照另一窗口及重新加载后的启动状态。
- 预期结果：外观页明确说明主题仅当前窗口生效。两处选中态与根节点 `data-theme`、计算样式 `color-scheme` 一致，弹窗同步配色。退出设置后焦点返回触发处。切换节点和角色保留主题，受限角色不新增业务权限。另一窗口保持原样，重新加载沿用启动外观。主题切换不读写主题偏好或请求宿主保存。

### VAPP-002 阅读宽度、草稿和窄窗恢复

- 用例级别：L6
- 操作步骤：在主会话载入长消息并输入多行草稿。清空测试偏好后重新加载，检查默认列宽，依次选取 720、920、780 像素，每次测量主消息列与输入区的宽度，再缩至 390×600 并恢复原宽，重开设置核对选中项。最后选 920，缩窄后在同源新窗口核对恢复值。
- 预期结果：默认上限为 780 像素。空间充足时两列均按所选上限显示，窄窗随可用空间收缩，恢复后重新达到原上限。缩放与切换期间选择和草稿始终保留，切换宽度不重建输入框。新窗口恢复 920，未持久化草稿。

### VAPP-003 主子密度、待决定位与阅读锚点

- 用例级别：L6
- 操作步骤：注入超过一个显示窗口的历史，包含连续只读工具、思考、运行及失败工具、错误提示、待审、待答和带待决的子代理。记录可见消息键，离开底部切换四档，加载更早历史并定位待决项。打开子代理核对初始密度，再局部切换并返回主会话。对照原始条目、权限和订阅。
- 预期结果：默认标准合并连续只读工具，全展开逐项展示，精简汇总连续已完成步骤，专注隐藏普通中间过程，仍可查看运行、失败、错误及所有待决入口。折叠和前插历史后按稳定消息键定位准确，保留仍可见的阅读锚点。主子共用规则，子代理初始继承窗口选择，局部调整不改主会话，子代理待决只读。主会话保持有限窗口和分页，密度切换不改原始投影、授权或订阅。

### VCMD-001 键盘选择、互斥与取消

- 用例级别：L6
- 操作步骤：让主会话保持运行，输入多行草稿并唤起 @ 候选。分别用快捷键 Ctrl+K、⌘K 和顶栏按钮打开面板，输入无匹配词后按 Enter，再改用有多个结果的词，按上下键和 Enter。重开后按 Esc。已有设置弹窗及输入法合成期间分别尝试快捷键。切到无会话读取权的本机管理员和仅通知角色重试。
- 预期结果：打开后搜索框获焦，@ 候选关闭。无匹配时不执行，方向键移动高亮，Enter 只执行当前项一次。Esc 仅关闭顶层并还焦触发处，草稿和运行状态保留，无发送或停止调用。已有弹窗和合成输入不被抢占。受限角色无会话命令入口，快捷键不触发目录读取。

### VCMD-002 跨筛选查找与迟到应答

- 用例级别：L6
- 操作步骤：给两节点配置同名会话，当前节点包含活动、归档及两份清单重复的会话。按标题、目录和 gitBranch 分别检索，从活动切至归档，再切回活动。让归档读取失败，随后延迟读取，在关闭重开或切换节点后才返回旧清单。另在确认前撤销目标有效性。
- 预期结果：命令中心仅打开时按需读取，重复目标以活动为准。有效选择同步切换当前节点筛选和会话，不修改归档、不停止原回合。失败明确提示且活动目标仍可用。旧响应不能污染新面板或其他节点，失效目标不触发跳转。

### VCMD-003 文件定位与窗口命令

- 用例级别：L6
- 操作步骤：为当前主会话注入普通、已删、二进制文件及绝对路径、上级越界路径。搜索并打开可用文件，模拟清单截断、失败和切会话后迟到的清单。按不同权限搜索设置分组，切换主题、过程密度并对照另一窗口，再打开新建表单取消，切换协作区。
- 预期结果：普通文本进入源码，已删文本进入 Split。二进制与非法路径不可选、无读取，旧会话结果不生效，清单异常有提示且其他命令仍可用。设置只显示并直达获准分组。主题和密度与当前窗口既有控件同步，不改另一窗口或长期偏好。新建仅打开表单，无创建调用，协作区与原入口行为一致。

### VREV-001 双入口与派发前复核

- 用例级别：L6
- 操作步骤：在在线可写、未归档的空闲普通会话中分别从文件页与命令中心打开审查。固定驱动名称切换 supportsReview，再分别模拟无写权限、离线、归档及外部预览。恢复权限后依次注入运行、排队、待审批和待追问状态。另在表单已打开时改变忙闲、授权或当前会话，再尝试确认。
- 预期结果：仅声明支持且符合权限和会话条件时显示双入口。忙碌时入口禁用并说明相应原因，其他不符合条件时隐藏。派发前条件或归属失效均无审查调用。

### VREV-002 四种目标、取消和草稿保护

- 用例级别：L6
- 操作步骤：预置多行草稿和附件，从两入口打开表单，逐层按 Esc 检查焦点。重开后分别尝试空白分支、提交哈希和指令，再分轮提交未提交变更、基准分支、指定提交和自定义指令。输入值带首尾空白，自定义指令含多行缩进和末尾换行，提交标题分别留空和填写。等待回执时重复确认。
- 预期结果：Esc 仅关闭顶层并还焦，取消和空白必填项不派发，校验失败有提示。每次有效确认仅发送一次 `session_review`，参数仅含 `sessionId` 和 `target`。按类型分别为仅含类型的 `uncommittedChanges`、带 branch 的 `baseBranch`、带 sha 的 `commit`、带 instructions 的 `custom`，branch、sha、title 去首尾空白，非空提交标题才附 title。custom.instructions 仅用 trim 判空，有效指令保留原文缩进、首尾空白和换行。草稿与附件保留，无普通消息调用。

### VREV-003 审查跟随、拒绝和迟到回执

- 用例级别：L6
- 操作步骤：在会话 A 预置普通草稿和附件后提交审查，返回匹配会话和代际且有有效 runId 的确认，依次推送文本增量和文件差异。保持同一连接，分轮模拟拒绝、会话或代际不符及无效运行标识，错误中带合成指令标记。另在回执前分别断线并通过新连接重开 A、切至会话 B 或另一节点的同标识会话，再放行旧回执和事件。
- 预期结果：有效确认后 A 的时间线持续显示审查文本和结构化文件变更。无效回执不能启动跟随，拒绝与结果未知有明确提示，错误不回显标记，无自动重发。同一连接内拒绝或收到错误回执时保留普通草稿和附件。断线换连接后保留草稿文本和审查结果未知状态，旧连接的附件不可复用，需重新选择。旧响应和事件不改变新会话的时间线、忙闲、提示或草稿。

### VFRK-001 派生入口、能力复核与新会话归属

- 用例级别：L6
- 操作步骤：在在线可写的普通会话 A 预置历史和草稿，从会话操作、命令中心及已完成主助手消息进入派生，对照未完成消息。分别切换源会话 `supportsFork` 和目标驱动，另测离线、只读、归档和外部预览。开窗后分轮撤权、禁用驱动、改变能力或切换节点再确认。有效提交时重复确认，模拟成功、拒绝、错误源标识、新旧标识相同、列表缺失目标或代际不符，再让旧连接回执迟到。
- 预期结果：仅符合条件的普通会话可派生，消息入口仅对支持派生的已完成主助手消息出现，明确派生当前会话，不传消息截断点。失效或执行模式改变时不能沿用旧确认。仅同驱动且支持时发送一次指向 A 的 `session_fork`，否则事先说明不继承历史，确认后仅向所选驱动发送一次 `session_create`。拒绝或未知结果不自动重试或降级。原生回执须匹配 A，仅在同一连接刷新可见独立目标且代际匹配后进入，过期回执不抢占新视图，返回 A 后历史和草稿保留。

### VFRK-002 目录预填、分支校验与零隐式覆写

- 用例级别：L6
- 操作步骤：从已有目录打开新建，检查默认值并提交一次普通新建。再分别启用工作树、执行原生派生和空白派生。依次输入空白新分支、含 `..` 的非法分支、与基准同名及同目录已知分支，按目标平台检查大小写。用另一目录的同名分支作对照，分别留空基准或指定 `main`，填写合法新分支后检查请求，模拟宿主拒绝冲突。
- 预期结果：新建预填对应目录，默认不启用工作树。两条派生路径均锁定来源节点和目录，强制 `useWorktree: true`。无效或已知冲突输入有提示且不派发，其他目录不误拦。合法请求携带 `newBranch`，空基准沿用当前分支，指定时传 `baseBranch`，未改模型、权限等配置不覆写。宿主拒绝时不进入虚构会话，不重发。

### VFRK-003 清理选择重置与目标复核

- 用例级别：L6
- 操作步骤：对受管且未清理的工作树分别打开归档和彻底删除确认框，勾选后取消再重开，分轮按默认和勾选状态确认。另测恢复、普通目录和已清理工作树。勾选后分别模拟路径变化、目标消失或撤权再提交。返回仅确认会话操作的回执。
  - 延迟清理预检，替换同名工作树、权限或目标会话后再放行。相同目标不变作为正对照。
- 预期结果：仅归档或彻底删除符合条件的工作树时可选清理，展示目标、路径及不可逆风险，每次默认关闭。取消或目标失效无请求。仅主动勾选并确认才向匹配会话的 `session_archive` 或 `session_delete_hard` 传 `cleanupWorktree: true`，恢复永不请求清理。界面不从会话操作成功推断磁盘清理成功。
  - 失效组明确提示且零写入，选择不转移到新工作树，正对照仅提交已确认目标。

### VSBR-001 同名目录消歧、折叠搜索与原路径操作

- 用例级别：L6
- 操作步骤：同节点注入 `C:\work\app`、`D:\work\app`、`\\server\share\app`、`/a/sub/app`、`/b/sub/app`，分别准备恰好三条和四条会话。展开第四条、收起、置顶和取消置顶，单独折叠再全部收合。搜索第四条标题，改为无匹配再清空。从消歧后的目录打开新建并取消，再进入外部浏览。
- 预期结果：目录名能区分盘符、共享路径和深层父目录。四条默认只显示前三条，展开可见全部，三条无需展开。置顶目录排在普通目录前，取消后恢复普通排序。搜索可见全部命中项，清空后保留原折叠状态。新建预填和浏览目标均为原始完整路径，取消不创建会话。

### VSBR-002 优先级分组、筛选与当前会话保持

- 用例级别：L6
- 操作步骤：注入待审批、运行、已完成摘要及有效待回答投影，组合待回答与运行、运行与待审批，并对照未加载历史的会话。切换优先级视图，逐项检查全部、待介入、运行和已完成。选中运行中的 A，保留另一运行项 B，将 A 更新为完成，再显式切换到待介入。
- 预期结果：状态按已知待回答、运行、待审批、已完成依次判定，待回答与待审批归入待介入。优先级视图依次列出待介入、运行和已完成，显示节点、目录及驱动。筛选仅展示匹配项，唯一例外是状态更新后不再匹配的当前选中行。不为推断状态补拉历史。A 完成后保留其选中行并显示新状态，当前内容仍属于 A，不自动切到 B，显式改筛选后选中符合新条件的会话。

### VSBR-003 普通视图恢复、节点与授权隔离

- 用例级别：L6
- 操作步骤：在两个获准节点放入相同目录。宽窄窗口分别在首节点置顶并折叠，切换节点后返回，在树与优先级视图分别进入归档再返回。设置冲突筛选和搜索，通过命令中心跳转普通及归档目标。分别从两种普通视图进入归档后重载，再另开同源窗口并对照仅通知角色，检查模拟桥调用和浏览器存储。
- 预期结果：切换归档不覆盖普通视图选择，同路径目录状态不跨节点。命令跳转后目标在正确视图可见且被选中。仅通知角色无会话管理或命令跳转入口。重载和新窗口恢复最后选择的普通视图，归档、置顶、折叠、展开、搜索和筛选均未保存，不额外探测驱动。

### VFLD-001 跨平台目录导航和路径回填

- 用例级别：L6
- 操作步骤：在可写本机和远程新建会话中填入标题及不可达路径，打开浏览，模拟读取失败后返回主目录。分别用 `C:\work\app`、`\\server\share\work`、`/home/dev/app` 核对面包屑，切换盘符，进入子目录、返回上级并点击祖先。过滤到 Git 项、无匹配再清空，分别选中子项和当前目录。
- 预期结果：`host_list_directories` 发往所选节点，不可达时可回退。盘符根、共享根和 POSIX 根保持完整，父级、主目录、盘符和 Git 标识符合桥返回值。清空过滤恢复列表。两种选择均只回填对应完整路径，标题保留，路径仍可手输，不创建目录或会话。

### VFLD-002 创建单层目录与失败恢复

- 用例级别：L6
- 操作步骤：在本机和远程打开新建条。单测覆盖空白、`.`、`..`、两种路径分隔符、控制字符、非法符号、尾随点或空格和保留设备名。界面提交非法名，再用合法名称连续确认，延迟回执。分别模拟重名、拒写、创建成功但刷新失败，错误附带敏感标记。另在成功刷新后分别直接选中和进入再选择当前目录。
- 预期结果：非法名或未确认时无写入。每次有效确认只向当前节点发送一条 `host_create_directory`，参数为当前父目录和单段名称，等待中重复确认无效。错误显示固定中文提示，不含敏感标记，允许修正重试。成功刷新当前列表可见新目录，两种操作均回填新路径。刷新失败不自动重发创建。

### VFLD-003 嵌套退出、过期回执和权限隔离

- 用例级别：L6
- 操作步骤：宽窄窗口分别从新建会话打开目录浏览和新建条，连续逐次按 Esc 并检查焦点。延迟读取，关闭重开并先返回新结果再返回旧结果。延迟创建，关闭后切至另一节点再返回旧回执。另在浏览中撤销写授权，并以仅通知角色尝试进入。
- 预期结果：每次只退出一层，依次还焦新建文件夹、浏览文件夹和新建会话入口。前两次保留外层表单，取消输入无写入。迟到回执不覆盖新列表、不回填路径、不在新节点触发刷新或错误。失权后弹窗卸载，仅通知角色无入口且无目录读写命令。

### VMSG-001 原文复制和消息底栏

- 用例级别：L6
- 操作步骤：注入含首尾空白、换行、Markdown 和合成标记的用户输入、已完成与流式助手消息，分别检查提供和缺失时间、模型及用量的记录。用悬停、键盘聚焦和触屏查看底栏。用户与已完成助手各测无引用的短消息和 4096 字节行内正文、4097 字节及跨 64 KiB 的 `message` 引用。带引用时投影至多 1024 字节预览，中段和末段放不同标记，分段边界拆开多字节字符。同域另放同键异锚、同预览异原文的行。先浏览，再逐条显式复制。按 IVW-006/007 注入缺源、裁剪、错段、长度不符、非法 UTF-8、超时及读取失败。挂起末段，分别切节点、换连接、切会话或加载批次、换代、换域、撤权、替换条目键、锚点或修订后再放行。读取期间在输入区新增正文、提及和附件。另让剪贴板写入返回含敏感标记的拒绝。 在 Windows 另用合成正文核实 16 MiB 字节边界、超限拒绝、独占失败及解锁后的显式重试。
  - 固定本地时区和时钟，放入当天及跨本地午夜的已知时间，另验单位与时区偏移。
- 预期结果：桌面悬停或聚焦显示操作，触屏常显，流式助手无已完成消息操作。时间按本地 `MM-DD HH:mm` 显示，助手显示可用模型，缺失信息省略，不推算耗时或常驻展示用量。浏览零详情请求、零剪贴板写入。无引用的完整短消息可直接复制，带引用须按选中行与修订连续读取，核对状态、字节总量与末段，严格解码 UTF-8 后复核目标和授权，才向剪贴板写一次完整原文。逐字节核对首尾及中段，无预览替代、渲染标签或底栏信息。原文缺失、损坏、读取失败或身份失效时零写入，写入被拒不报成功。各组均完整保留输入区的新稿、提及及附件。反馈明确，提示和日志不泄漏正文或异常详情。 上限内完整写入才可报成功，超限不得截断或写入，宿主拒绝后不触发浏览器二次写入。
  - 当天也按本地 `MM-DD HH:mm` 显示，月、日、时、分均补齐，不影响原文复制。

### VMSG-002 编辑资格与确认前复核

- 用例级别：L6
- 操作步骤：在支持回退的可写主会话预置独立草稿、提及及附件，分别编辑两条跨轮同键异锚、保留首尾空白的已派发输入，令两条预览相同而原文末段不同。分别用无引用短消息和附 message 引用且预览不完整的消息。令原始字节为 262143、262144、262145，另测长度未知、状态不可读、位置跳跃或重复、缺段、短末段、总长不符、分段边界拆开多字节字符和无效 UTF-8。挂起中间段，在读取中或确认前逐一变更节点、连接、会话或加载批次、代际、作用域、轮次、条目键、锚点、修订或权限，最后才返回旧段。另在原文读取期间更新同键另一锚。有效组修改后进入确认并取消。对照未支持回退、只读、归档、子会话、外部预览、已取消未派发和无有效轮次。分别模拟运行、排队、审批、待回答、历史不完整及请求中，在确认前变更原消息、代际或撤销权限。
- 预期结果：只有符合资格的用户消息开放编辑。每次编辑只读选中锚点的原文，另一锚更新不串稿或改变目标。无引用的完整短消息直接填入编辑区，保留首尾空白。有引用的用户消息标明预览，须长度已知、可取且至多 256 KiB，按 IVW-006 逐段核对状态、连续字节位置和总长，严格 UTF-8 解码成功且全部身份仍一致才填入完整原文。恰好上限可读，额外一字节、缺失、损坏、失权或目标改变时提示并停止，不用预览、残段或替换字符填稿，原输入、提及和附件不被覆盖。确认明确说明从本轮起裁剪本轮及后续对话、磁盘文件不变、只重发新正文。取消、忙碌、数据不完整或目标失效时均无回退和发送命令，撤权后不可继续操作。

### VMSG-003 回退与重发顺序、失败恢复及迟到回执

- 用例级别：L6
- 操作步骤：预存独立草稿、引用和待发附件，在第 N 轮和第 N+1 轮各放入同键异锚输入，选择带历史附件的第 N 轮编辑并连续确认，延迟回退和重读。分别返回成功、拒绝、结果不明及会话、轮次、磁盘标志或代际错配。再模拟重读失败、换代不一致、重新忙碌、重发拒绝或结果不明。等待期间切换会话、切至另一节点同名标识会话或重连，再放行旧回执。对比显式选定的推理强度仍有效、失效和未选三种情况。
  - 第零轮以空主表、零边界、零持久水位和订阅前后空子表为完整正例。依次只改变一项，分别注入旧主条目、非零边界、非零持久水位、订阅前非空子表、订阅后新出现子域和换代。
- 预期结果：仅向原节点发送一次 `session_revert`，参数仅含原 `sessionId` 和 `beforeTurnIndex = N`，不能误选同键的后一轮。回执会话匹配、`revertedToTurnIndex = N`、`filesystemUnchanged = true` 且返回新代际后重读摘要、主历史及子会话索引。仅预检有效、原连接和选择仍有效、新代际完整无缺口且空闲、已发送订阅仍有效且订阅后子索引匹配时向原会话发一次 `session_prompt`，只含新正文和仍有效的显式选项，不复用历史附件，不消耗草稿、引用或待发附件。回退或重读未核实不得发送。失败或结果不明时在有效原上下文保留编辑文本供核对，不报成功、不自动重试。迟到回执不在新上下文触发写入或覆盖内容。
  - 全部条件同代可信且订阅后复核完成才可重发一次。任一反例零重发，保留已回退和未发送的真实状态与草稿保护。

### VSET-001 新建工作树按窗口、节点和登记身份隔离

- 用例级别：L6
- 操作步骤：核对初始新建表单，在通用页开启工作树预选，重开新建，分别留空分支、输入非法分支、取消表单、本次取消勾选后提交、填写合法分支后确认。对比派生和归档清理选项。切换节点、替换同一远程节点的登记身份、另开窗口及重载页面。
- 预期结果：初始关闭，仅显式开启后本窗口同节点同登记身份的后续新建表单预选。修改偏好不写宿主或持久存储，不触发探测。无效或取消不创建。本次取消勾选不影响下次，普通新建省略工作树参数。合法确认只向目标节点发送一次带 `useWorktree: true` 和对应 `newBranch` 的 `session_create`，未改配置保持省略。派生仍强制独立工作树，清理仍默认关闭。其他节点、登记身份、新窗口和重载后均不继承。

### VSET-002 快捷键权限、面板切换与返回

- 用例级别：L6
- 操作步骤：对照可读会话与仅通知角色的快捷键列表。在可读会话写草稿，用 Ctrl 和 Meta 分别配合 B、J 往返切换。折叠后离开会话，再检查窄窗返回列表。打开设置弹窗、模拟组合输入和重复按键时分别重试。
- 预期结果：列表仅含对应权限下已实现的操作，仅通知角色无法通过快捷键进入会话。宽窗 B 组合键切换停靠会话栏，J 组合键切换协作区，当前会话和草稿保留，离开及窄窗均可返回列表。弹窗内、组合输入中或重复按键不切换面板。

### VSET-003 未接入能力说明与版本复制边界

- 用例级别：L6
- 操作步骤：分别用本机和仅通知角色查看通用、通知和关于。注入已知宿主版本及缺失版本，核对前端包清单和项目许可。为节点、路径及异常消息放入不同的合成敏感标记，先只浏览，再显式复制，模拟剪贴板成功与拒绝。
- 预期结果：说明防休眠、桌面通知、系统权限及免打扰不可用，不请求系统授权。无完整全局用量数据源时不显示全局用量占位，不提供用量统计入口，不请求或从历史推算全局用量。仅通知角色无会话入口。前端版本及许可与项目一致，宿主版本按来源展示，缺失明确标示未提供。浏览不写剪贴板，每次复制只写一份版本与许可摘要，无节点身份、路径或异常详情。成功和失败提示可区分，提示和日志不泄漏敏感标记。

### VCTX-001 临时上下文与发送失败后的输入保护

- 用例级别：L6
- 操作步骤：打开新建并取消。让同工具另一会话支持恢复，当前会话的 `supportsNativeResume` 依次缺失、为假和为真。在可写会话输入正文并直接发送，分别注入明确结束、暂时失败、夹带合成敏感标记的异常和结果不明。切换节点后送达旧回执，再返回原会话检查草稿与调用记录。
- 预期结果：新建前说明临时上下文回收或退出后可能需要新建，历史仍可查看。仅当前明确为真时说明支持恢复，不保证成功。缺失或为假提示未知与风险，仍可发送。明确结束引导手动新建，暂时失败允许主动重试，未知错误仅给通用提示，页面与日志无敏感标记。结果不明提示先核对历史。原草稿和有效引用保留，其他会话不受影响，无自动重发、新建或额外探测。

### VCTX-002 静默提醒消退与手动中断

- 用例级别：L6
- 操作步骤：运行中保留未提交输入，先给另一会话推送 `idleWarning`，再给当前会话推送，分别清零和结束回合但保留旧警告。再次运行并告警，核对撤权时的操作，再在可写会话手动中断，回执到达前重复操作。
- 预期结果：仅当前运行会话有警告时显示软提示，清零或结束立即消退。提示本身和撤权后操作均不触发中断。手动中断只向当前授权目标发出一次请求，保留原输入。

### VCTX-003 工作区详情、派生与四档展示

- 用例级别：L6
- 操作步骤：在宽窄窗口打开顶栏详情，核对长路径、分支、工作树和模型。按 Esc，重新打开后切换至部分字段缺失的会话。逐档切换展示模式。对比具备派生能力与无权限的会话，从可用入口打开派生表单后取消。
- 预期结果：详情与当前摘要一致，缺失字段不猜测，切换后关闭旧详情。Esc 仅关闭当前弹层并还焦顶栏触发器。四档均可选且作用于画布，窄窗控件可达。派生仅对授权目标可用，表单来源正确，取消不发起派生。

### VCTX-004 取消排队后安全回填正文

- 用例级别：L6
- 操作步骤：在空闲可写主会话的空输入区，显式选择 `cancelled_queued` 的多行正文，含首尾空白和原附件记录。分别使用无引用短文本、超过 4096 字节仅预览至多 1024 字节的 `message` 引用和跨 64 KiB 的引用，在预览未覆盖的中段及原文末尾放不同标记。另放同键异锚的仍在排队消息。按 VMSG-001 重放分段损坏、缺源、裁剪、超时、解码失败、权限与身份变化。挂起末段，分别改变取消状态、修订、加载批次或会话代际，另在读取前和读取中分别输入文字、添加提及或仅添加附件。对照忙碌、只读、子会话和换节点。
- 预期结果：仅明确取消且未派发的原消息可回填。短文本直接取原文，带引用时按 IVW-006 连续取齐选中行的完整原文字节并严格解码。写入前再次核对原节点、连接、会话、加载批次、代际、作用域、轮次、条目键、锚点、修订、取消状态、可写与空闲，且输入仍空、无提及和附件，才原样填入并聚焦。失败或过期时提示且零回填，不用预览或残段，不重建历史附件，不覆盖新稿、提及或附件。历史不变，无自动发送或回退。

### VREF-001 前置引用识别与历史原文保护

- 用例级别：L6
- 操作步骤：用单测与模拟历史分别输入以 `[引用工作区文件: @src/a.ts:L8-L3, @src/a.ts:L3-L8]` 和 `@src/b.ts @src/a.ts:L4` 开头的多行正文。对照普通用户名、正文中途的引用、路径穿越、绝对路径、外部协议、控制符、零行号及超长歧义前缀。在已就绪主会话、归档、外部预览、只读子会话及助手消息中检查展示和桥调用。
- 预期结果：仅已就绪主会话的普通用户消息为有效前缀提供按钮。首例只有一个第 3 至 8 行按钮，次例分别提供整文件和第 4 行按钮。原文含前缀、换行与重复项完整保留。无效内容保持文本，不产生文件按钮或外链。显示历史不触发工作区清单或文件读取。

### VREF-002 实时文件定位、切换隔离与逐层返回

- 用例级别：L6
- 操作步骤：保留未发草稿，令实时文件、历史快照与其他目录同名文件内容不同。点击用户消息区间引用，核对请求、来源和新版行号，打开搜索后逐次按 Esc。分别模拟清单仅含同名异路径、读取失败和行号超出文件范围。延迟清单或文件回执，切换到另一节点同名会话后再释放旧回执，检查两处草稿和焦点。
- 预期结果：仅在显式点击后对当前授权主会话按实时清单精确匹配并读取目标，展示当前工作区来源，高亮新版闭区间并滚动可见。Esc 依次关闭搜索、清除选区、退出详情与协作区，恢复触发按钮或可用后备焦点。无精确匹配时不读文件，各类不可用均有明确提示，不误选其他行或文件。旧清单不触发跨会话读取，迟到结果不覆盖新视图或抢焦。草稿保持原样，无自动发送。

### VTOOL-001 主子工具卡的摘要、分组与展开

- 用例级别：L6
- 操作步骤：在主时间线和只读子时间线放入连续只读调用和独立工具调用，覆盖运行中、完成和失败。输出含超长行、多行、末尾标记、带事件属性的 HTML 和重复或畸形资源标识。切换四档密度，打开只读组，展开再收起工具原文，检查页面节点及桥调用。
- 预期结果：各档保持既有可见性与只读分组，组内各卡可区分名称、状态和有界摘要。展开可核对完整换行与末尾标记，收起恢复摘要。恶意内容只显示为文本，无注入节点或执行。每张卡仅为本条正文的合法资源提供去重入口。浏览、切换密度和展开内联正文均不读取旁路资源或执行工具。

### VTOOL-002 按字节续读与跨会话隔离

- 用例级别：L6
- 操作步骤：在主子卡分别点击资源及继续读取，核对请求。单测和模拟桥组合覆盖短文本完整响应、分段边界拆开中文字符、恰好及超过 256 KiB 的资源。依次模拟错位、总长变化、长度不符、续段返回完整响应、超大单段、非法 UTF-8 和含敏感标记的异常，再重试。延迟回执期间切换至另一节点同名会话、替换时间线或卸载子卡，随后释放旧响应。
- 预期结果：每次点击只向当前授权节点请求归属匹配的资源，从零起连续读取，每段最多 65536 字节。首段可接受有界完整文本，合法分段无乱码、遗漏或重复。未读完时提示可续读，恰好读完不报截断，超过 262144 字节时停读并明确提示上限。异常段不追加，错误不含敏感标记，可从零重试。上下文失效后旧请求不再续读，迟到结果不污染新卡。

### VCARD-001 主子清单进度与协作区任务页

- 用例级别：L6
- 操作步骤：依次载入两张主清单和一张不同进度的子清单。最新主清单含已完成、进行中、待处理各一项。展开各卡并查看任务页，更新最新主清单为全部完成，再替换为空清单。切换到无清单会话，检查可操作控件及桥调用。
- 预期结果：每张卡独立显示本条进度和中文状态，只有 `completed` 计入完成数。任务页跟随最新主清单从 1/3 更新到 3/3，不混入子清单或旧项。空清单不显示全部完成，无清单时不残留旧内容。无勾选、任务执行或写入请求。

### VCARD-002 从主子变更卡精确定位历史文件

- 用例级别：L6
- 操作步骤：在主时间线不同条目及子时间线放入同路径、内容不同的补丁，一条含多个文件。预览覆盖文件头、上下文、两增一删、截断和缺失。保留草稿，展开卡片并选择非首文件，核对快照和桥请求。分别从主卡和子卡进入，按 Esc 返回。覆盖来源卸载、索引替换和切换会话后才返回的旁路补丁。
- 预期结果：统计只计预览正文的 +2、−1，排除文件头与上下文，截断或缺失有明确提示。按当前条目和文件下标打开只读快照，仅使用该条目的预览或对应旁路补丁，无实时工作区读取。旧目标失效后不匹配其他同名文件，迟到内容不回填。直接进入时 Esc 返回来源，子卡进入时先退回子详情，焦点回到触发器或可用后备位置，草稿不变。

### VCARD-003 折叠委派待办与只读来源跳转

- 用例级别：L6
- 操作步骤：构造运行中的子代理及其下级，分别注入待审和待答各一条，另设同名兄弟代理。查看折叠委派，依次从主画布委派、审批和提问打开来源并按 Esc 返回。模拟终态更新、缺失或歧义标识，延迟子历史页至切换会话或换代后返回。核对详情正文、焦点、原待办操作和桥调用。
- 预期结果：折叠卡提示运行中，祖先显示待审、待答各一项，兄弟不串计，终态后对应计数消退。各入口按当前根会话和可靠子标识进入正确只读详情，返回时恢复来源或后备焦点。无可靠目标时明确提示不可用，不猜测或误发请求。旧页不污染新详情。查看行为不发起审批、答复或取消，详情无独立裁决和停止入口，原待办仍可在主画布处理。

### VPREF-001 本机偏好恢复与保存失败

- 用例级别：L5
- 操作步骤：记录存储读写、删除与桥调用。分别从空存储和已有 Vue 阅读宽度、普通侧栏视图及本机最近目录的存储启动。打开本机新建表单，先取消再成功创建，逐项修改偏好并重开两次。分别混入缺项、非法宽度、归档视图和损坏目录数据。另预置不同值的旧入口键，同时记录旧键访问和枚举，检查当前键缺失、损坏和有效时的访问记录。使获取存储、读键和写键分别抛出含合成路径的异常，检查窗口状态、提示及日志。
- 预期结果：空存储使用默认值。仅恢复有效 Vue 偏好，缺失、损坏或无效项使用对应默认值，不影响其他有效项。启动、恢复及取消无回写，无额外业务命令。显式更新仅写对应 Vue 键，旧入口键不读、不改、不删。存储受限仍可操作，保存失败保留窗口内选择并提示未保存，提示与日志不含路径或异常正文。

### VPREF-002 分节点最近目录与创建回执

- 用例级别：L6
- 操作步骤：为本机及两个可写远端在 `auriga.vue.recent.v1.<节点标识>` 预置不同合成记录，另在旧聚合键 `auriga.desktop.nodeRecentWorkspaces.v1` 放入可辨认的本机和远端路径作为反例，记录存储访问及桥调用。切换节点打开新建表单，在本机与远端成功创建，覆盖七条以上路径、重复路径和不同于提交值的返回目录，另验证空白记录过滤。选择最近目录后分别取消、提交失败和成功复用。保持连接切换节点再返回。分别在已有远程记录时断连重连、撤权再授权、移除重加、替换同节点连接和重载，连接失效后补送原请求成功回执。每步核对列表及存储。
- 预期结果：远端初始为空，远程目录操作不访问存储，旧聚合键和旧远端键不读、不改、不删。仅显示当前节点最多六条有效路径，选择只回填，不浏览、探测或创建。仅当前授权连接成功回执使提交路径去重置顶，超限淘汰最旧项。取消、失败和迟到回执无写入。同一有效连接可复用列表，各节点互不影响。连接失效或重载后远端列表为空，本机新值可恢复。除阅读宽度、普通侧栏视图和本机最近目录外不保存工作树预勾选、业务配置、草稿、正文、附件或认证信息。无新增宿主偏好调用，不向远端同步列表。

### VPRD-002 五区断点、样式与焦点

- 用例级别：L5
- 操作步骤：取 `fc0232cf:docs/plans/frontend-integration-prep/inventory-and-matrix.md` 第 83～102 行 V01～V16。隔离运行该提交的 Vue 基线与本次 Vue 生产版，在 Chromium 和 WebKit 分别逐项配对，对齐合成数据、权限、交互状态、主题、字体、缩放、像素比、视口与平台安全区。按各行组合覆盖 1440×900、1920×1080、1024×700、390×600 等尺寸。双内核从 1440 像素宽进入生产版会话，切换三主题、三平台安全区。扩大至 1920 像素宽，用指针和键盘分别把两栏推过两端，单独首次打开审阅。在左栏、普通协作区与审阅模式分别调到非默认值，依次双击各分隔条，记录本栏和另两种宽度。再设三个不同的非默认值，逐对经过 1140/1139、809/808、768/767、640/639，再测 390×600 并回宽窗。加载长代码和长列表，键盘打开叠层弹窗，输入法组合中及结束后分别按 Esc。在 390×600 切换设置分组与子页，展开审批所有选项后悬停消息操作条，并在列表底行打开右键菜单。逐项留脱敏对照图、关键元素边界、命中对象、焦点、操作结果与差异说明。
  - 双内核分别以长历史首次打开，未滚轮、未点回底时记录 300 ms 时和布局稳定后的 `scrollHeight - clientHeight - scrollTop`。在 1024×800 缩到 1024×700 及仅阅读区高度改变时分别检查自动跟随与手动上翻。记录实际高度、底距、可见锚点和控件命中。再让视口增高，浏览器自动收回滚距后在下一任务缩短，不合成滚动事件。检查底距与回到最新按钮，再用真实滚轮上翻、缩短、还原及点击回到最新。
- 预期结果：默认 Daylight，可切 Obsidian、Slate。初始五区宽 48、264、自适应、340、40 像素。可用空间足够时左栏限制在 240～360 像素，协作区限制在 260～700 像素，审阅默认 660 像素，依次双击只将目标宽度复位为 264、340、660 像素，切换审阅不重置普通值。空间不足时只按可用区临时钳位，不覆盖用户选择及复位值。越过各下限依次转协作抽屉、侧栏与阅读区分显、双轨 42/36、隐藏右轨且协作可达。回宽窗恢复调宽值。控件受控，无原生 select，三层变量、实色层次与安全区生效，仅指定容器滚动，外壳双轴无溢出。组合中不返回，结束后逐层关闭并还焦。窄窗设置导航和表单可见可达，悬浮条不遮挡审批按钮，底行菜单空间不足时上翻或避让且各项可操作。按 V01～V16 分内核列明一致、已批准的变化、既有问题与新增偏差，既有截图不替代同条件复测。
  - 首次跟随及跟随中缩窗后稳定底距绝对值小于 2 CSS 像素，不能靠手动回底校正。手动上翻保持原可见锚点。审批及菜单的可点击区域和高度均需独立核对。

### VPRD-003 桥接顺序、摘要竞态与关窗

- 用例级别：L5
- 操作步骤：先无桥访问 Vue 生产根路径，再记录测试桥监听、读取、发帧及释放顺序。依次延迟、返回空列表、失败、拒权。在较早列表完成前推送更新，切换节点并制造断线，显式重连后交付旧连接响应。有活跃任务时取消关窗，再确认关闭，检查卸载后计数。另起一组，同一远端从 C1 换到 C2，在新连接建立在途查询、摘要与会话流订阅，取其实际 `requestId`、`subscriptionId`。仅在测试桥构造同号事件，依次投递错节点、缺节点、缺代次和 C1 的命令回执、摘要和会话增量，再给出 C2 的正确对应帧。分别插入 C1 的 `goodbye`、订阅关闭及 `auriga://remote-node-state` 断线状态，最后令 C2 断线。
  - 再让旧页 `desktop_bootstrap_state` 延迟，在非缓存的 `pagehide` 和卸载后分别返回成功及错误，并让新页先完成初始化。对照浏览器前进后退缓存保留页的恢复。分开记录观察注册、释放和有效回调数。
- 预期结果：无桥显示不可用且无示例。先监听再读启动状态，复用握手，无重复 Hello。先呈现节点摘要，加载、空、失败、无权限可区分，未授权信息不可见。推送不被旧列表覆盖，失联可见，旧连接回执无效。取消保留工作台，确认后订阅、窗口事件与定时器回到基线，迟到消息无副作用。同号旧帧既不结清新请求，也不更新摘要、正文、已应用游标或关闭新订阅。仅匹配节点的 C2 正例各生效一次，C2 断线只影响该连接。本机与其他节点的同号对照仍独立可用。
  - 销毁后回到旧页的启动结果不得新注册或恢复窗口观察。新页和合法恢复页每种观察至多一份，计数和实际交付均匹配。受控迟到试验不能替代十次真实壳刷新和交叠退订。

### VPRD-004 生产工作台业务往返与内容安全

- 用例级别：L5
- 操作步骤：在两节点同名会话及同节点第二会话分别输入草稿，切换时推送后台流与待审批事件。发送文件引用，查看时间线，取消一次操作再按授权处理审批。注入带 HTML、危险链接及未闭合代码块的 Markdown。往返文件、审阅选行、子代理、任务、原始载荷与设置，复测只读角色和无正文外部接管。按 WKBN-054、VSBR-002、VSTG-001～003、VTLM-007/008、VGAT-004/006、VSYS-001、VEXT-003、VREF-002 和 VFIL-003 分别关联两个内核的交互、真实调用参数与取消后的零裁决记录。
- 预期结果：草稿按节点和会话隔离，后台更新不抢焦或跳台，引用回填当前会话，审批按服务端选项且取消不误批。正文与代码仅由受控 Vue 节点渲染，危险内容不执行。协作五类内容归属正确，设置四组十二页按权限可达，只读不越权。仅登记允许空正文和空附件，发送并接管要求非空白正文。

### VPRD-005 本机偏好与远程目录生命周期

- 用例级别：L5
- 操作步骤：预置有效的 Vue 本机偏好和独立的旧远程目录记录，监测存储访问及桥请求。分别在本机、两远程节点选择目录与工作树，切换节点、断开重连、开新窗并重复启动。另测损坏值、迟到旧值与保存失败。
- 预期结果：仅恢复有效的 Vue 本机偏好，不触发配置回写，不覆盖已确认的新值。损坏可恢复，保存失败不报成功。工作树预选限当前窗口且按节点隔离。远程目录仅当前连接内存有效，断开即失效，旧远程记录不读、不改、不删，无新增持久化或远程偏好请求。

### HAPI-001 冻结旧消费者和依赖边界

- 用例级别：L5
- 操作步骤：核对 #582 的外部 Rust 源码迁移说明。运行 `node testing/suites/acp-driver/hapi-compat.mjs`。取 `3150544e` 和 `45d15eef` 的 `crates/harness-api/examples/independent.rs` 为迁移前、后两个冻结样例。逐份核实 Git 对象，原样用作工作区外独立 Cargo 包的 `main.rs`，仅通过 path 引用对应版本的 `auriga-harness-api`。另以独立源码保留旧公开结构体字面量及旧事件穷举匹配检查。
  - 固定同一工具链和独立锁文件，各组用独立构建目录执行 `cargo run --locked`。旧样例先对 `45d15eef^`（`e20b27c2`）运行。再将两份样例分别对 `45d15eef`、`d194c78e` 和受测版运行。逐组记录源码与接口版本、实际编译结果及运行断言。核对迁移前后 `HarnessStreamEvent::Delta` 的构造和完整匹配。
  - 另在本树运行 `cargo run -p auriga-harness-api --example independent --locked` 和 `cargo test -p auriga-node --locked --test workspace_dependency_rules --test harness_governance_rules`。按 HAPI-002、HAPI-003 对照未提供声明的旧工厂及声明后的操作。
- 预期结果：旧样例在迁移前、迁移后样例在 #582 及后续各组、当前示例在受测版均须原样编译运行。导入、构造、匹配、对话、取消与清理断言通过。两个门禁均实际执行并通过。
  - 迁移点为 `45d15eef`。示例仅在 `Delta` 构造与匹配处补 `background: false` 和 `display: None`。迁移说明须区分这组样例值与实际事件值。旧源在迁移后因缺两字段产生的 E0063、E0027 保留原失败，单独列对照，不要求该旧源在迁移后原样通过。其他错误、漏跑或改写旧样例不能按该例外处理。
  - 旧工厂无需补实现新方法，缺省声明沿用原判断。既有调用、配置、权限、原生报文和缓存规则不变。源码迁移不扩大运行时协议或驱动能力。

### DESK-006 两包分层、Vue 静态边界、五道样式防线与双内核回归

- 用例级别：L1/L3/L5
- 操作步骤：按 IVS-002～004 从两锁干净安装。分开编译协议包和桌面，检查协议客户端 ES2023 环境、严格类型、编译器 API、应用构建与类型输出。列明 Vue 模板、脚本、样式、共享代码、测试及协议源码的实际扫描范围。依次加入漏扫、反向导入、原始 HTML、原生选择控件与预览混入的隔离样本。两核切换三平台标记，操作弹出框、嵌套焦点栈和长内容滚动区，在流式更新中持续输入。核对三平台工作流、桌面全特性编译和测试报告。
- 预期结果：协议包不依赖 DOM、Tauri 或桌面应用。构建输出互不覆盖，每项违规在目标检查上被检出，正常图通过。受控控件可由键盘与辅助技术操作，焦点逐层返回。三层语义变量、三平台安全区、实色分层与受限滚动生效。文档和外壳不溢出，无焦点丢失、控制台或脚本错误。Windows 实机与其他平台目标及原生运行按 IVS-004 分列。

### WHS-001 目录请求与自定义校验

- 用例级别：L5
- 操作步骤：分别为原生和标准 ACP 目录项提供非空推荐参数与无参数样本。核对条目标识、显示名、启用状态和未配置的路径及权限，捕获 Vue 实际发送的字段集合。自定义表单输入现有、保留、非法及合法 ID 和有序参数。
- 预期结果：目录模型保留真实显示信息，不虚构路径或权限。按 VDRV-002，目录添加只发 harnessId、enabled，不带显示名、路径、权限、source 或 customArgs。自定义重名、保留或非法 ID 拒绝，合法参数保序。

### WHS-002 来源、参数和移除资格独立判定

- 用例级别：L5
- 操作步骤：对同为标准 ACP 的内置 Pi 和声明式项分别省略参数，再测试原生无参数、仅有非空参数、缺少来源及移除字段的旧回包。交叉测试内置误报可移除、声明式可移除及禁用移除。
- 预期结果：仅声明式显示自定义标记。标准 ACP、声明式或带非空参数时提供参数编辑，原生无参数及缺少全部判断依据时隐藏。内置即使收到 true 也受保护，非内置须明确 `removable: true` 才具备移除资格，缺省不授权。

### WHS-003 本机设置实际操作和出站命令

- 用例级别：L6
- 操作步骤：两内核分别打开本机设置，从目录添加内置标准 ACP 项，展开卡片，普通保存、修改参数再清空保存。取消自定义添加后重新打开，提交合法 ID 与参数，再移除自定义项。逐步读取命令记录和回显。
- 预期结果：目录更新省略来源和参数，内置卡片无自定义标记及移除入口。参数可编辑，普通保存省略 `customArgs`，修改后传入对应数组，显式清空传空数组。取消无写入，自定义提交包含 `declarative_acp` 和输入参数，回显自定义标记，移除命令仅指向获授权的自定义 ID。

### WHS-004 远程与通知端配置隔离

- 用例级别：L6
- 操作步骤：两内核分别以远程客户端和通知端进入工作台，检查可达设置入口及标签，并比较交互前后的受控桥的命令记录。
- 预期结果：两种身份均无法进入本机 Harness 管理，无新增 `harness_config_update`、`harness_config_remove` 或 `harness_reload_env`。

### WKBN-001 协议握手、并发命令与订阅释放

- 用例级别：L2/L4
- 操作步骤：以普通通道和 Vue 预握手桥分别并发握手两次，核首帧、早到状态、未就绪发送、握手拒绝与掉线。对 3 条命令按逆序回复，覆盖各错误类别、重复请求号及错动作。Watch 依次投递修订 5、4、5，分测拒绝、远端关闭、连续退订三次和断开后再退。保留两个在途命令和两个订阅，分别断开通道或发送 Goodbye。在真实壳刷新前后按 IVS-010 对照连接、握手和订阅。
- 预期结果：普通通道只发一次 Hello，并发调用共用 Welcome。已握手通道不重发 Hello，已登记监听收到对应早帧。未就绪不派发，非法首帧被拒。结果按原请求号和动作交付，冲突拒绝，错误分类脱敏。修订只交付一次 5，拒绝与关闭分别通知并清映射。重复退订只发一次，失联后不再发送，连接状态不可逆。两命令均被拒绝，订阅及断连监听获准确通知。

### WKBN-002 跨轮恢复、游标和多节点时间线隔离

- 用例级别：L2/L4
- 操作步骤：在共享客户端注入多次滞后和换代，覆盖旧流退订、共同边界、多轮与已展开子域、写缺口、异步重置失败。按 IVW-008、009 检查前台与后台追页。用相同会话标识交错两节点，回放旧页。在共享索引重放 IMB-QA-02、03、IMB-TECH-02、IMB-QA-04，另核 Vue 实际下一请求。
- 预期结果：新流从已应用水位续接。缺口有界停止，失败走错误回调，子域水位独立。相同键的锚 1、2 依次追加 3→1、4→2、5→2，重放原页后正文分别追加一次、两次，末序 3 和 5。主子续读令牌各自保留，非翻页刷新不覆盖，无令牌时轮号 0 有效。截断预览追加只更新修订并清空旧长度，完整替换才去掉详情引用。主首屏换代清子域，旧代主子迟页不能恢复旧状态。

### WKBN-003 结构化消息、工具详情与子代理分页

- 用例级别：L3/L5
- 操作步骤：在主子时间线混排代码、思考、单条与连续只读工具、写工具、长输出、文件变更及嵌套委派。触发收展、分段读取和子域正序两页，核对三平台资源定位及当前作用域。
- 预期结果：全部按受控节点呈现。连续至少两条只读探索才自动成组，遇写操作分隔。长输出按需展开，外置详情按范围续读。差异增删与行号准确。委派可递归进入，子页有序、不重不串，读取失败与取消按 IVW-007 处理。

### WKBN-004 审批选项与跨域终态

- 用例级别：L3/L5
- 操作步骤：给主会话和子代理投递多项命令、补丁审批，包含不同 kind 和超过四项的选项。展开全部后选择、重复点击，再独立走取消和他端批准、回合取消，核实际命令与两处终态。
- 预期结果：按语义排序收纳，全部选项可达且保留原标识。选中只提交对应 optionId，取消不批准。处理期间不可双发。来源节点、会话和子代理可辨，终态含实际选择或取消原因，主子同步锁定。

### WKBN-005 会话生命周期、共享队列与临时附件

- 用例级别：L5
- 操作步骤：按授权订阅摘要，选择既有冷历史并上翻，另新建、筛选归档、取消与确认硬删除。聚焦和输入时记录预热与进程。运行中在另一客户端交错入队，停止并检查队列，上传、移除一件和提交另一件临时附件。
- 预期结果：权限裁剪正确。历史首屏及上翻不拉起下行，草稿不预热。取消不写，确认仅命中原会话。排队不抢占，停止及未派发状态可核对。移除释放临时租约，已转正附件在重开后可读，详情按 IVW-016～018 和 IVS-016 实证。

### WKBN-006 受控渲染、高频输入与样式安全

- 用例级别：L3/L5
- 操作步骤：在生产根和独立预览分别加载受控内容。按 DESK-006 切换三平台和长列表，在主子会话注入含标签、危险链接和长代码的合成文本，持续推送增量并键入，记录焦点、值、网络、桥和页面错误。
- 预期结果：内容不产生脚本执行、越权跳转或额外请求。高频更新不丢字、不移焦，弹层与滚动边界无外溢。仅独立预览提供模拟场景，历史预览参数在正式端无效。

### WKBN-007 外部会话浏览、只读预览与登记

- 用例级别：L2/L5
- 操作步骤：按 VEXT-001～003 用有权与无权节点分页，交错已登记标识、能力不支持和截断预览。分别退出、仅登记和以原文续聊，核对节点记录、执行进程及前端状态。
- 预期结果：浏览不驱动真实回合，不创建服务端会话或正式引用。预览受控只读，错误按能力分类，不能发普通命令。登记或续聊只在明确操作后执行一次，列表与授权首屏核实后切入。

### WKBN-008 运维权限、诊断、备份与原始数据检查

- 用例级别：L2/L5
- 操作步骤：在本机所有者、管理员、远程客户端与仅通知角色间切换。读取状态和目录，执行诊断，分别提交非法与合规物理绝对备份路径。查看条目原始数据，取消及确认停机。按 IVW-023 和 VWIN-003 确认真实效果。
- 预期结果：本机管理员无需会话权限即可操作，远端无本机管理入口。非法路径零命令，合规备份显示路径、指纹和只读终端恢复指引。诊断脱敏，原始检查器限授权条目且只用文本。无假预设，取消不关机，确认仅针对本机。

### WKBN-009 关窗确认、异常断连和显式重连

- 用例级别：L3/L5
- 操作步骤：两核覆盖主窗活跃关窗、取消、确认，断连后首次重连失败，再重试成功。打开面板、抽屉和原始检查器，测窄窗。IVS-010、011 另在普通桌面核实窗口与节点。
- 预期结果：取消保留窗口，确认只关闭对应窗口。失联状态明确可重试，成功后旧流清理、新桥和状态、会话摘要仅各一份有效订阅。窗口、滚动区无外溢与脚本错误。关窗不停止节点和后台任务。

### WKBN-010 多节点客户端独立连接与释放

- 用例级别：L1/L2/L4
- 操作步骤：在无 DOM 的协议环境并发接入三节点，使用相同会话标识，按节点交错命令、订阅、断连及重连，向被替换的连接投递迟到结果。
- 预期结果：连接状态、错误、请求和订阅逐节点隔离，单点异常不清理其余节点，旧连接不能向新连接交付或释放。纯客户端不引入桌面桥与页面类型。

### WKBN-011 默认直启、节点分组与附件定位

- 用例级别：L3/L5
- 操作步骤：从生产根进入全新环境，添加两节点同名历史及同名资源。按四类授权查看分组，访问本机和远端附件，切换及关闭后重新进入。
- 预期结果：默认可用本机优先，无过时启动选择或独立纯远程页面。节点分组和受限身份准确，附件按授权节点分流，无跨节点读取或名称碰撞。原生分段与拒绝另见 IVS-005。

### WKBN-012 远端节点配对、轮询与恢复

- 用例级别：L3/L5
- 操作步骤：按 VNOD-001～003 粘贴无效与有效合成码，核对指纹，等待本人核准，观察轮询和失联。交错探活通知，主动断开、手动重连，再取消和确认移除同一目标。
- 预期结果：无效输入零命令，配对信息及时擦除且不进入日志。待审单路串行，批准核对原节点，过期、拒绝和断连可辨。探活合并，按 VNOD-003 区分断开保留与移除删除本桌面记录，均不影响对端信任和其他节点，实体设备按 IVS-012 另验。

### WKBN-013 本机网关启停、签发与授权设备

- 用例级别：L3/L5
- 操作步骤：从无管理权和本机获授权界面尝试启停。确认默认本机随机端口和指定证书配置，生成短期配对码、复制并等待过期，分别操作批准、拒绝和取消撤销、确认撤销。
- 预期结果：无权者无入口。确认前不启停。临时代码只在允许时可见和复制，过期不可复用。审批按原对象和允许的角色执行，拒绝无设备。撤销只在明确确认后提交，实际授权状态按新设备快照核实。

### WKBN-014 存储账单、软水位和手动瘦身

- 用例级别：L3/L5
- 操作步骤：在授权本机、远程客户端与仅通知端核对账单。构造水位阈值两侧、统计不可用和切换节点，取消后再明确执行瘦身一次并刷新，并核对重复瘦身幂等及逻辑/物理账单口径。
- 预期结果：账单与当前节点对应，不把未知显示为零。水位提示不触发自动清理。仅获准角色可以确认瘦身，取消零派发，确认仅派发一次并刷新；远端按协议裁剪和脱敏，仅通知端无存储入口。真实逻辑与物理账单区分有效原文/共享引用保留（不虚报外置清零）与全局零引用物理扣减，重复瘦身严格幂等；冷态结果另与 IVW-023 真实非空共享样本及零引用回收正对照分别核对。

### WKBN-017 仅通知角色审批和推送绑定撤销

- 用例级别：L3/L5
- 操作步骤：本机所有者及管理员分别审批普通客户端和仅通知申请，核最小权限、警示与分组指纹。改变推送绑定，逐级取消和确认撤销。再在两种远程角色检查操作与页面内容。
- 预期结果：不能从仅通知提级，批准与拒绝回执区分。只显示授权摘要及绑定数，不暴露原始令牌、公钥和配对数据。撤销范围和确认对象精确，仅通知角色不获得会话或管理能力。

### WKBN-018 排队取消状态与安全回填

- 用例级别：L2/L3/L5
- 操作步骤：从历史页和实时追加、替换两条路径投递 promptStatus。运行中排队后取消，重读含合成标记的原始消息，选择可回填项并与已有草稿交错。
- 预期结果：共享模型和 Vue 均保留持久状态，未派发徽章可见。只回填授权的未发正文，不重复派发，已有草稿受保护，原始文本不执行。

### WKBN-019 三主题、语义样式、安全区与单色图标

- 用例级别：L1/L2/L3/L5
- 操作步骤：从空配置进入两窗口，经导航和外观页依次切换三主题，按新旧名称搜索。核对变量、差异与语法色、模态遮罩、内联图标和样式分层。切三平台标记，检查键提示、旧偏好读写和角色切换。
- 预期结果：初始 daylight。明亮白昼、深空黑、深海蓝灰与日光、黑曜石、岩灰均定位原标识。主题留在本窗且不越权。三层令牌和安全区随状态生效，模糊滤镜为 none，驱动和通用图标受控单色、无外部请求、默认对辅助技术隐藏。

### WKBN-020 五区独立调宽、临时钳位与逐层返回

- 用例级别：L2/L3/L5
- 操作步骤：按 VPRD-002 在宽窗用指针和键盘分别拖到两端，记录左栏、普通协作区、审阅区三种独立宽度。逐条双击分隔条，切换审阅，重新调宽后缩至 390×600，再回宽窗。依次打开抽屉、表单、受控下拉与确认层，组合输入中及结束后按 Esc。 对照无弹层时的输入焦点、本机活动会话关窗的忙碌态及仅通知身份，记录输入与关闭回调、页面尺寸和滚动范围。
- 预期结果：默认五区为 48、264、自适应、340、40 像素。空间足够时左栏 240～360，协作区 260～700，单独双击仅复位目标至 264、340、660。临时钳位和抽屉不覆盖原选择，受限身份无新入口。组合期间不抢按键，每次只关顶层且焦点回到触发者。 空栈下输入退出不误停运行回合。关窗忙碌时不被 Esc 或命令中心抢占。仅通知身份不能打开会话、协作或原始载荷。

### WKBN-021 共享投影全字段与主子孙待决聚合

- 用例级别：L2/L4
- 操作步骤：保留合同类型字面量、历史分页、实时追加和替换、显式 null、冷态元数据、主子孙复用标识和环引用样本。将结果与共享索引的逐键、范围、待决和事件通知比对，核旧锚与另一会话不变。
- 预期结果：结构化字段、计量、时间戳、诊断及网页授权按原协议保留。无效空值不误清已知载荷。待决按归属去重并向祖先聚合，终态退场，循环有界。索引与完整投影一致。

### WKBN-022 防跳台、复合键草稿、租约回收与外部预览

- 用例级别：L2/L5
- 操作步骤：在同节点两会话、跨节点同名会话和外部预览分别录入草稿、引用与附件，筛选期间交错待答、运行、待审、完成。分测移除单件、硬删除、主动断开和确认移除节点两个分支、离开未接管预览。令首件释放同步失败或异步拒绝。按 VNOD-003 另测取消移除、确认时目标失效、短暂掉线、撤权与接管成功。分别核对清理时的原连接是否可用、租约归属、逐件释放尝试和节点实际回收。
- 预期结果：非用户选择不换会话。仅消费所属草稿。四类清理只在原节点、原连接处理仍可释放的未发临时附件，逐件核对标识和次数，首件异常不阻止余件。断开与移除各自核实，连接已失效时另查宿主回收，不把尝试释放计为回收成功。短断保留原草稿文本，已失效附件需重选。撤权后不恢复旧授权内容，移除清除对应草稿。不得借新连接释放旧租约或误删正式引用。预览零落库，离开销毁，接管不残留预览键。按现行协议核主子孙审批、扩展结果和错误类别。

### WKBN-023 流式 Markdown、过程密度和多题模型

- 用例级别：L5
- 操作步骤：用共用解析器和 Vue 组件对照完整解析、逐字符流式追加、跨块替换与失败。核 CRLF、未闭合围栏、表格、Shell URL、CSS 色值、Python、Rust、TypeScript。分别驱动四档密度、多题与权限卡、锚点和滚动定位。
- 预期结果：既有稳定块不被重建，代码和正文按节点渲染，危险链接不可点击，单条失败只降级本条。密度不隐藏待决和失败。推荐不计已确认，单选多选可取消，自定义值受能力门控，提交或跳过后按实际结果锁定并回看。

### WKBN-024 双核阅读、过程密度与待决定位

- 用例级别：L6
- 操作步骤：用两核测试代码流式高亮和复制，打开顶栏拓扑，切换 expanded、all、compact、zen。注入长工具输出、成功与失败步骤、主子孙待审与待答，逐题翻页、提交或跳过。激活唯一提醒条，向前翻页，再回到最新。
- 预期结果：展开态显示各过程。全部态默认折叠连续探索组，普通工具预览封顶 196 像素并可续读。紧凑态聚合已完成步骤，专注态保留运行、失败、错误和待决。定位逐层展开祖先并滚至目标、突出显示，无盲批。多题可逐项和全部回看。锚点保持，回底恢复跟随。

### WKBN-025 只读差异引擎、双源加载与快照模型

- 用例级别：L1/L2
- 操作步骤：以空文件、纯增删、同名、词内变化及长上下文核对行匹配、词差异、折叠和新版坐标。交错语法、差异与搜索高亮。无基线和有基线时分别构造当前内容与可选基线合计 UTF-8 字节数为 128 KiB 减一、恰好上限及多一的文本，再测合计未超限但序列化后超过帧预算的样本。当前文件和基线各测单件恰好 512 KiB、超过一字节。分列真实宿主返回与 Vue 的消费行为，核三平台分片读取、二进制、删除、非成功响应、切走取消及历史补丁。
- 预期结果：结构化片段区间和搜索序号连续，非法或旧版坐标不能引用。只读模型无写入或原始 HTML 通路。合法文本仅在合计不超过 128 KiB 且序列化不超预算时由宿主内联，其他合规文本走旁路。Vue 按返回字段直接渲染内联内容或凭旁路标识向所属节点分片读取并逐字节核对，不自行按大小选源。终止后迟到结果无效。单件超过 512 KiB 时核实 `exceedsSizeLimit` 与只读拦截，不读取全文。已删、二进制和统计不完整均明确提示，历史不读当前文件补缺。

### WKBN-026 文件树、双源审阅及新版行号选择

- 用例级别：L6
- 操作步骤：按 IVW-005 切换文件清单、筛选、变更与普通文件，检查截断、目录色点、子代理状态和摘要。单击文件行直接打开协作区审阅，对照悬浮 @ 添加整文件引用。分别切换源码、Split，步进变更、折叠与展开上下文、切换换行。按 Ctrl+F 或 ⌘F 搜索，按 Enter、Shift+Enter 和 `[`、`]` 步进命中及切换文件。点新版行号、按 Shift 反向连选、取消，复制、引用与追问，再点旧版行号。
- 预期结果：按需加载且旧请求不覆盖当前文件。打开文件不需第二次确认，整文件引用只回填所属可编辑草稿。仅有源码和 Split，五格比例与行数准确。非搜索态连续未改超过五行可折叠，搜索支持前后定位，按 VFIL-003 核实有无搜索时的选区、审阅焦点及逐层退出。普通文件无变化时回源码，删除文件引导看旧版。引用与追问保留规范化新版闭区间，成功后回到当前草稿且不自动发送，旧版不可引用，无还原或写入口。

### WKBN-027 不可变轮次快照与子代理详情返回

- 用例级别：L6
- 操作步骤：打开内联及旁路历史补丁，改变实时工作区并切换会话。进入协作区子代理详情，切换主子密度，分页和复制已加载记录，核取消归属。按 VAGT-003 从关联文件与子时间线变更卡进入审阅，逐层用 Esc 和直接返回操作分别核宽窄窗位置及焦点。
- 预期结果：快照绑定原条目，实时变化不改历史。子域按正序独立分页，迟到结果不串域，缺页不称完整。复用受控消息及四档密度，取消目标明确。搜索和选区按顶层各自退出，返回原子代理时恢复原位置与焦点，继续退出逐层还焦，无溢出。

### WKBN-028 跨平台目录树、视图与节点选择

- 用例级别：L1/L2/L3/L5
- 操作步骤：构造盘符、UNC、POSIX 同名路径、多于三条会话与空目录。在默认 264 像素和窄窗，切换三种视图及四态筛选，展开、搜索折叠项、置顶和收合。模拟探活失联及重连，切换角色并重开。
- 预期结果：父路径消歧且不串节点。默认前三条、搜索与收合准确，状态视图待决优先。归档不作为下次启动视图，受限身份不暴露会话。断线保留选择和手动重连，恢复清提示，设置可达。

### WKBN-029 外部会话单驱动懒加载与双路径接管

- 用例级别：L2/L5
- 操作步骤：观察初启、切节点、打开列表与切换驱动的请求数，加载更多，令旧请求迟到或显式不支持。先按 VEXT-001 逐层退出，再打开含截断信息的预览，分别退出、仅登记、带正文及临时附件发送接管。
- 预期结果：初启与切节点零自动列表请求。显式操作一次仅查目标驱动，旧结果不覆盖，新旧能力都可辨。不支持时提示。Esc 每次只关闭最上层并还焦，不触发接管。预览只读且不落库，登记与续聊参数、主会话确认及失败处理分别符合 VEXT-003。

### WKBN-030 会话上下文菜单与四类受控表单

- 用例级别：L2/L3/L5
- 操作步骤：对同名会话从上下文菜单打开改名、新建、派生和归档或硬删除表单。逐层取消和确认，复测恢复、目标被替换、重复点击、非法分支、异构或不支持派生，切换清理选项后重开。
- 预期结果：焦点按层返回，取消零命令，精确参数仅发往原目标。新建按 VCFG-001 省略未选及默认的模型和权限，不支持原生分叉时按 VFRK 规则新建独立工作树。清理默认 false，显式选择才传 true。明确拒绝给出可信原因，未确认不自动重试。

### WKBN-031 设置、命令中心与权限的纯模型约束

- 用例级别：L1/L2/L4
- 操作步骤：按四类角色验证命令生成与过滤，检查错误及诊断脱敏、绝对备份路径、配对码格式、网关指纹和角色裁剪。含二进制、已删和普通文件，交错有效及无效来源。
- 预期结果：无效输入在派发前拒绝。普通文件打开源码，删除文件引导进入 Split，二进制不作可用源码。客户端可降为仅通知，反向提级或未知角色被拒。受限命令无会话敏感信息，设置无废弃组件及反向依赖。

### WKBN-032 分组设置、配对擦除与停机确认

- 用例级别：L3/L5
- 操作步骤：在宽窄窗按角色访问四组十二页，嵌套打开设置、连接、配对及确认层，运行中按 Esc。输入含合成端点、指纹和代码的合法或损坏配对信息，对照 VNOD-003 的断开、重连、移除取消、失效与有效确认，再取消或确认停机。
- 预期结果：授权页面可到达，窄窗可返回。Esc 不穿透或误停回合。只接受规定的 https 或 wss 无参数端点及 64 位十六进制指纹，敏感输入立即擦除且无持久化。断开保留桌面记录，只有有效的再次确认才移除原目标。取消和失效不派发。断开与移除均不撤销对端信任，重开后的节点目录须与操作结果一致。暂存租约和短断按 WKBN-022 分验，受限角色不能操作本机。

### WKBN-033 网关确认、短期配对与分级撤销

- 用例级别：L3/L5
- 操作步骤：两核按 VGWY 启停、生成、刷新并等待配对码过期。核对本人授权和两类角色，分别批准、拒绝、验证取消、撤销设备或绑定，交错较新推送和迟到回执。
- 预期结果：仅授权管理者可见，启用前确认，短期代码按时清除，不擅自复制。不能提升权限，拒绝不含设备。绑定只露脱敏数量，新快照优先。撤销不影响无关设备，DOM 无原始密钥和令牌。

### WKBN-034 本机驱动配置、环境重载与脱敏运维

- 用例级别：L3/L5
- 操作步骤：两核三主题切换本机与远程。编辑参数但只切启停，分测目录和自定义接入、非法 ID、控制字符、脚本后缀及移除，显式重载环境，另执行诊断与备份。
- 预期结果：启停不提交未保存参数，不可移除项无删除入口。参数按原边界传递，非法值零派发。确认后一次重载并显示脱敏摘要，远程无本机配置或重载入口。无并发池、熔断或干扰性横幅，运维受 VSYS 权限约束。

### WKBN-035 命令中心快捷键、跨筛选查找与文件定位

- 用例级别：L3/L5
- 操作步骤：按平台键提示打开命令中心，以键盘过滤并选择归档会话、文件、主题、密度和设置页。加入已删、二进制文件及迟到应答，核对叠层取消和不同身份。
- 预期结果：结果限当前授权范围，选中切换到正确视图，迟到结果不跳台。普通文件可定位，忽略二进制，已删使用旧差异。取消逐层还焦，不发送业务命令。主题旧中文名称仍可定位对应项。

### WKBN-036 能力门控、任务进度和输入零预热

- 用例级别：L2/L3/L5
- 操作步骤：交错冷态空列表、缺少权限枚举、启用和禁用强度支持、强度列表为空与完整能力。按 VCFG-002、003 分别切换模型、权限及强度再选回默认，检查普通发送。进入已有及新会话，程序聚焦、Tab、点击和输入。核任务折叠、运行队列、离线重连及取消归档，记录命令和真实下行启动。
- 预期结果：无模型或权限枚举时隐藏对应选择器，不支持或无档位时隐藏强度。观测不回写。运行时显式重置只写目标维度的声明默认标识。选强度不改配置，普通消息只带当前会话有效的显式非默认强度，其他情况省略该键。清单只读，结束及切换不残留进度，零队列不显示。聚焦、挂流与键入预热数为零，离线和归档禁止提交，恢复后重新按权限开放。

### WKBN-037 文件引用、附件、排队与单按钮停止

- 用例级别：L2/L3/L5
- 操作步骤：在共享模型和双内核切换节点与权限。键盘选择及手打 @ 路径与行号，交错同名歧义、二进制和已删项。单独以引用、图片发送，选择和粘贴恰好 16 MiB 与超一字节的附件，预览再移除。运行中分别测试有稿、空稿、满三条、只读、选区、组合输入和快捷键，另验仅登记及带正文接管。在三主题下分别用 720 像素阅读列和 390×600 窄窗核对输入、按钮和弹层边界。
- 预期结果：查询精确替换并保留相对路径与行号，不可引用项排除，歧义保留原文。合法纯引用或纯图片下行实际非空，超限零上传，预览不消费租约，移除仅释放原节点租约。Enter 有稿入队，满队保稿。仅在线可写且运行中、无草稿无选区时允许在输入框用 Ctrl+C 停止，只读零派发。组合及 Shift/Ctrl/⌘+Enter 不提交，不出现转向按钮或转向命令。仅登记传 text 为 null，续聊保留正文。三主题均无原生选择器、原始 HTML、模糊遮罩、溢出或裁剪。

### WKBN-038 单入口清退与有效回归完整性

- 用例级别：L1/L2/L4/L5
- 操作步骤：逐文件核对源图、类型与样式、锁和实际依赖、测试清单、CI 及原生入口。验证旧面板、启动模式、预热控制器与旧参数不可达。逐一映射原冒烟、安全、生命周期、会话、协作、输入、设置与恢复断言到生产及共享测试。
- 预期结果：仅 Vue 生产和独立预览按 IVS-002 隔离。旧装配、专属依赖、失效豁免和死引用清退。纯协议、混合文件末四项和真实桥验证仍命中。两核每个行为有实际断言，旧文件名和旧套件总数不作通过依据。

### WKBN-039 生产根启动与五区业务闭环

- 用例级别：L3/L5
- 操作步骤：两核从正式根进入主窗，串联节点选择、会话管理、外部预览接管、主子阅读、输入和排队、待审与待答、文件和设置。核静默提示、授权收缩、断线、重连和关窗，按 VPRD-004 再以同名节点会话验证隔离。
- 预期结果：五区、抽屉和分组设置按权限装配。无启动模式弹窗、隐式配置或预热。对话、协作和输入归属一致，待决按真实选项处理。仅通知和只读不越权。关闭与重连各只有一套有效守护及订阅。

### WKBN-040 默认权限、活跃状态机和会话隔离

- 用例级别：L1/L3/L5
- 操作步骤：切换不同节点同名驱动和权限集，比较目录默认、现有会话观测与未选项。按 WKBN-022 交错状态、筛选、四类清理和预览，核对受控桥的命令、扩展回执与主子孙归属。
- 预期结果：当前选择只来自获准会话或目标节点的新建声明。创建时未改、选默认或未知的配置不构造覆写。已有会话显式重置按 VCFG-002 单独判断。终态清除运行状态，筛选期间不跳台。跨域草稿与租约独立。不调用已移除的预热、并发或熔断入口。

### WKBN-041 跨节点新建、默认值与工作树保护

- 用例级别：L4/L5
- 操作步骤：以无历史节点、同名异能力驱动、空名单、全禁用和离线状态切换新建。分别不改、选默认、选回默认、显式改变一项或同时改变。对外部预览、异构与支持派生的会话重开表单，核对会话和归档命令。
- 预期结果：节点与驱动选择相互隔离。无声明不伪造。Vue 创建按 VCFG-001 逐键省略默认和未改项，非默认仅传当前合法的项。无权或离线不能创建。外部预览不能派生，降级路径按 VFRK 验证，重复分支与非法分支拒绝。归档或删除不默认清理工作树。

### WKBN-042 本机按需配置、环境重载和远程隐藏

- 用例级别：L1/L4/L5
- 操作步骤：按 VDRV-001～003 在本机打开普通设置、再进入驱动页，延迟响应并换页。三主题下核对目录添加、启停、程序和参数修改、权限风险、移除及环境重载。远端与仅通知复测入口。
- 预期结果：普通设置零目录探测。进入获准页面后按需读取，安装说明只读。启停不夹带草稿，参数与危险配置受控，移除及重载只在用户明确选择后发送，反馈按实际回读且不泄密。远端不能访问本机管理。

### WKBN-043 跨节点目录选择、面包屑与空预设

- 用例级别：L2/L3/L5
- 操作步骤：空存储打开新建表单并填写标题。在本机盘符、UNC 和远程 POSIX 目录间切换，浏览、过滤、返回父层、输入路径、确认与取消。先按 Esc 再重开，延迟节点响应并撤权。
- 预期结果：无预填假目录。本机最近目录只按 VPREF-002 读取。面包屑、过滤、权限和错误正确。选择层可操作，返回只收起当前层，标题不丢。只向原获准表单回填当前节点路径，不接受旧响应。

### WKBN-044 审查能力、四类目标和权限变化

- 用例级别：L2/L3/L5
- 操作步骤：按 VREV-001～003 从文件页和命令中心分别打开审查，不改驱动名，只改能力与授权。组合忙闲、排队、待决、只读、离线、已归档和外部预览。提交未提交变更、基线分支、指定提交及自定义指令；测试取消及回执前切换。
- 预期结果：不支持或无权时隐藏，忙时禁用并有原因。合法请求仅发一次，目标字段、标题及多行原文完整。跟随限于获确认的原会话和代际。拒绝、未知、取消及过期反馈不误清普通草稿，不自动重发。

### WKBN-045 本机与远端新建文件夹

- 用例级别：L2/L3/L5
- 操作步骤：按 VFLD-001～003 在目录浏览器内展开创建条，核空白、多层、保留名称、冲突、权限、重复提交和失败恢复。成功后核当前父目录及会话表单，另在返回前切节点或关闭。
- 预期结果：不合规名称不发命令。确认只建一层，受控冲突和无权提供脱敏中文反馈。成功刷新并回填真实路径，可据此明确新建会话。Esc 逐层处理，迟到结果不能污染另一表单。

### WKBN-046 零覆写、静默提醒、按需集成与审批收纳

- 用例级别：L2/L3/L5
- 操作步骤：在两核串联 D1、D2、D3、D8、D9、D10a。核对默认创建与显式配置，跨会话和断连恢复观察 idleWarning，再分别以新输出、待决、空值与手动中断结束。进入本机驱动页新增、配置、移除及重载。给出超过四个异序审批选项，逐个展开并提交。
- 预期结果：未改项无下行覆盖，静默提醒不结束任务，恢复后按有效状态呈现，手动中断才发 session_cancel。按需读取与明确写入分开，参数与授权边界不变。审批按 kind 排列、无丢项，逐次回送原 optionId，取消不批准。

### WKBN-047 网页授权和只读诊断

- 用例级别：L2/L3/L5
- 操作步骤：按 VGAT-006 以本机所有者和其他角色接收 URL 授权、未知模式及含合成标记的诊断通知。分别打开、取消、确认、等待他端处理，记录实际受控请求和 DOM。
- 预期结果：仅本机所有者在明确操作后按顺序请求打开和答复。其他角色仅见受限指引。无自动外发，来源与状态脱敏。未知和诊断只读，内容不能执行或裁决。

### WKBN-048 保守能力与非图标业务代码检查

- 用例级别：L2/L3
- 操作步骤：按相同标识不同能力、不同标识相同能力、空列表和仅自定义驱动构造正反对照。检查生产模块、纯函数与测试桥的显示名、默认选择、分支建议、图像及外部能力判断。
- 预期结果：不以厂商名决定支持，不回填固定驱动。缺失能力从严处理，明确拒图时仍保留合法文档。除获准图标映射外无 codex 专用业务分支。受控桥与当前能力契约一致。

### WKBN-049 图像选择、粘贴和外部能力提示

- 用例级别：L3/L5
- 操作步骤：从正式输入区在图片能力为假、缺失和明确为真时分别选择与粘贴图片，对照普通文档，记录接受类型、暂存与发送次数。另按 WKBN-029 切换支持列举、预览或不支持的驱动。
- 预期结果：不支持图片时无图片类型入口，尝试选择或粘贴均提示并且零上传。文档独立判定，获准图片可发送。外部能力标签和提示符合实际声明，不擅自扫描或接管。

### WKBN-050 仅自定义驱动的工作台端到端回归

- 用例级别：L1/L3/L5
- 操作步骤：两核仅配置不含 codex 的合成自定义驱动，从生产根进入新建、已有会话、文件检视、外部预览和设置。复测无启用驱动，并按 IVS-004 核对三项工程门禁。
- 预期结果：有条件自动选择时只使用当前节点真实启用的驱动。无数据时不构造虚假名称、分支、能力或厂家默认。可达流程通过，角色限制不变，静态、双核与 Rust 检查分列结果。

### WKBN-051 当前会话证据与取消新建

- 用例级别：L5
- 操作步骤：打开新建弹窗后取消。令目录和同工具另一会话声明支持恢复，当前摘要依次缺少能力、声明 `supportsNativeResume=false`、明确为真，再切回缺失。交叉设置有历史、运行中、已归档等条件。对可写且能力未知的新会话尝试首次发送。
- 预期结果：确认新建前可见临时上下文的有效期、空闲回收或退出风险和历史仍可查看的说明，取消不创建会话。仅当前明确为真时说明工具支持恢复，不保证本次成功。其余显示未知与条件式风险，不断言临时或已失效。正常首次发送可达，原有归档限制不变，提示不触发探测或预热。

### WKBN-052 直接输入的回执、重复提交与草稿归属

- 用例级别：L5
- 操作步骤：以文字和有效附件发起直接发送，延迟回执，尝试重复提交、编辑和移除附件。分别返回同属 `capability_unsupported` 的上下文结束与其他能力错误、暂时不可用、账号限制、非契约异常。再测试手动重试成功、非输入坞调用成功、原草稿版本已变更及作用域清理后迟到的成功和失败回执。
- 预期结果：未决期间同一输入仅发一次且不可改动。失败保留文字和有效引用，按本次脱敏消息分别给出手动新建、稍后重试或账号指引，不按类别或关键词锁定。结果不明时提醒先核对历史，不断言未发送，非契约异常不暴露原始内容。仅匹配原请求与草稿版本的直接发送成功消费相应输入并清除反馈，其他来源和过期回执不清空新草稿或重建已清理状态。

### WKBN-053 双内核宽窄屏下手动重试与手动新建

- 用例级别：L6
- 操作步骤：从 Vue 生产根按双内核宽窄视口矩阵打开新建弹窗并取消，依次查看能力缺失、为假和为真的会话。直接发送，模拟暂时失败并附带长串与 HTML 标记，检查输入区后主动重试成功。另一次返回明确上下文已结束的宿主指引，浏览旧历史后手动新建并切回。
- 预期结果：新建与状态符合 WKBN-051。错误按纯文本换行，无标记生成的元素。首次失败后无额外发送，手动重试仅增加一次发送，成功清除对应草稿和错误。结束提示引导手动新建，旧历史和失败草稿可回看，新建命令仅在确认时增加一次，新会话无旧草稿或自动输入。弹窗与输入区无横向溢出或遮挡，键盘焦点可达，无未处理异常。

### WKBN-054 双内核宽窄屏下断线重连与跨节点隔离

- 用例级别：L6
- 操作步骤：从 Vue 生产根按双内核宽窄视口矩阵准备两个节点的同 ID 会话及同节点另一会话，分别输入不同草稿。发送未决时切换再返回，模拟本机断线、首次重连失败和再次成功，编辑新输入后投递旧连接回执。另测远程短暂掉线与主动断开、移除节点、删除会话，检查附件租约。浏览历史及外部只读预览后退出。
- 预期结果：反馈和草稿仅属于原节点原会话。断线解除未决状态，保留短暂掉线期间的草稿，离线禁止发送，结果不明时提醒核对历史。重连恢复订阅，无重发、新建或失效判定，旧回执不影响新输入。主动断开、确认移除及撤权按 VNOD-003、WKBN-022 区分，不将短断当成主动动作。已释放租约不复活。历史读取无工具启动命令，外部预览可进退，无普通会话恢复提示或新增权限入口。重连控件和提示可见可操作，无横向溢出或未处理异常。

### ACP-037 原生附件安全透传

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node --locked --test codex_app_server_interop acp_037_codex_attachments_inline_temp_local_image_and_guards_e2e`。在隔离数据目录收集 Codex 收到的文本、内联图片和暂存图片，随后断开会话。验证合法大图之后追加非法附件所触发的部分构造失败。
- 预期结果：出站保留 text、image Data URL 与 localImage { path }。合法 UTF-8 主动文本可作为文本处理。大图以宿主启动普通用户私有可读写独立副本（Unix 为 0600）暂存在 runtime/staged-attachments/codex/，不得回写正本或跨交付复用，改写副本及清理后永久附件、工作区原件与其他交付副本仍逐字节一致。越权、未转正及内部标识在下行前拒绝，已经暂存的副本同步回滚，健康会话继续运行。

### STAGE-001 默认宽限、到期清理和重复清理

- 用例级别：L3
- 操作步骤：运行 `cargo test -p auriga-harness-runtime --locked --lib staged_attachment`（并核对 `auriga-node` 宿主默认装配向生产清理组件传入 30 秒）。用缩短时钟或有明确检查点的短延迟安排两批副本，分别覆盖相同 Blob 的两个副本、空批次和重复提交同一副本。同步确认批次登记，在各自到期前和第一批到期后分别检查磁盘。读取工作区原件和永久 Blob 的内容作对照。
- 预期结果：默认值为 30 秒。截止前副本保持宿主启动普通用户私有可读写（Unix 为 0600），第一批到期后只移除第一批的副本，第二批到自己的截止点才清理。空批次结束无任务，重复清理缺失副本可正常完成。工作区原件、永久 Blob 内容和暂存公共父目录均保留。

### STAGE-004 冷启动只清扫本实例受控孤儿

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node --locked --test harness_governance_d1_d11_e2e d11_startup_orphan_sweep_and_multi_instance_isolation_e2e` 与 `cargo test -p auriga-harness-runtime --locked --lib sweep_orphan_staged_attachments`。让实例 B 持有真实驱动发出的活跃 `localImage`，在实例 A 的 `runtime/staged-attachments/codex/` 与旧版 `runtime/codex-attachments/` 预置只读孤儿。用符号链接指向受控目录外的测试文件，并先确认链接创建成功以计入该断言。启动 A，核对 A、B、工作区原件、永久 Blob 和链接目标的磁盘内容。
- 预期结果：A 持 `host.lock` 启动后清除自身两个受控根目录内的孤儿。链接目标、工作区原件、A 和 B 的永久 Blob 以及 B 的活跃副本内容保持原样。平台不具备建立测试符号链接的能力时，该子项记 `not-run`。

### STAGE-005 附件归属、线缆形状与标准 ACP 直传

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node --locked --test codex_app_server_interop acp_037_codex_attachments_inline_temp_local_image_and_guards_e2e` 和 `cargo test -p auriga-node --locked --test standard_acp_interop -- acp_025_4b_staged_attachments_tiering_active_payloads_and_budget_e2e acp_030_cross_session_attachment_guard_e2e`。核对 Codex 子进程实收的文本、小图和大图输入项，检查大图临时副本路径、唯一文件名、安全扩展名、宿主启动普通用户私有可读写权限（Unix 为 0600）和内容，并核验改写副本不影响原件、永久 Blob 或其他交付。对照跨会话、未转正、保留前缀及伪造图像的输入，确认下行记录和后续健康回合。标准 ACP 分别触发内联、资源链接和明确拒绝，核对 `session/prompt` 请求及数据目录。
- 预期结果：Codex 下行保持 `text`、`image` Data URL 和 `localImage { path }` 结构。大图私有可读写独立副本（Unix 为 0600，禁止回写正本或跨交付复用）和源内容逐字节相同，位于本实例受控暂存根目录，改写副本与清理后原件和永久 Blob 内容仍一致。主动文本不以图像项下发，符合现有纯文本规则时按 `text` 传递。归属校验或保留前缀拒绝项无额外下行请求。标准 ACP 保持 `image`、`resource` 或 `resource_link` 的能力分级和归属限制，运行期间不产生回合暂存副本。
- 在同一批次先提交会产生暂存副本的已授权大图，随后放入越权附件使构造失败。确认上行保持现有拒绝语义，已暂存的副本全部回滚，子进程收到的回合请求数保持原样。

### ACP-102 附件权限和受限暂存

- 用例级别：L5
- 操作步骤：比较独立只读提供者与宿主授权引用，依次送入有效小图、大图、跨根引用、临时引用、类别错误、超读取预算及编码后超帧预算的输入。观察读取次数、出站内容和显式暂存根。交错取消、宽限清理与关闭，再持锁重启并检查隔离目录中的旧孤儿和链接目标。
- 预期结果：授权图片按协议内联或使用宿主启动普通用户私有可读写独立副本（Unix 为 0600，禁止回写正本或跨交付复用）。无权引用在读取前拒绝，超预算不发送越界帧。关闭等待进行中的操作，清理只影响受管副本，正本、其他实例和链接目标完整。日志、错误、通知及快照均无合成敏感标记。

### DESK-004 桌面窗口严格 CSP、最小 `capabilities`、已移除模式权限防回流与外部导航阻断校验

- 用例级别：L3/L5（Windows/macOS/Linux）
- 操作步骤：按 D-22 修订本例。相对 043b2cae 逐项比对，保留旧启动模式防回流、封闭 CSP、导航及窗口限制。在 `clients/apps/desktop/src-tauri` 桌面壳集成测试（`cargo test -p auriga-desktop --test m3_desktop_shell desk_004 --locked` 与 `cargo test -p auriga-node -p auriga-desktop --all-features --lib desktop::security --locked`）中执行四处同步最小权限与防回流校验：① **封闭 CSP 与前端产物路径校验**：加载 `clients/apps/desktop/src-tauri/tauri.conf.json`，调用 `validate_csp_policy` 核验 `default-src 'self'`、`script-src 'self'`、`style-src 'self'`、`object-src 'none'`、`frame-ancestors 'none'`、`base-uri 'self'` 及禁 `unsafe-inline` / `unsafe-eval` / `*` / 外部 HTTP(S) 源，并核对 `build.frontendDist` 指向 `../dist/web`；② **现行最小命令白名单四处同步校验**：核对 `clients/apps/desktop/src-tauri/build.rs` 中 `AppManifest::new().commands(&[...])`、`clients/apps/desktop/src-tauri/capabilities/main.json`、`clients/apps/desktop/src-tauri/src/desktop/security.rs`（`validate_capabilities_json`）与 `clients/apps/desktop/src-tauri/permissions/autogenerated/` 仅登记且同步覆盖全部有效桌面命令（`desktop_bootstrap_state`、`desktop_send_frame`、`desktop_stage_ephemeral_blob`、`desktop_query_close_guard`、`desktop_pick_directory`、`desktop_write_clipboard_text`、`desktop_confirm_close_window`、`desktop_reconnect_host`、`desktop_remote_send_frame`、`desktop_remote_nodes_list`、`desktop_preview_pairing_code`、`desktop_submit_pairing`、`desktop_poll_pairing`、`desktop_connect_remote_node`、`desktop_disconnect_remote_node`、`desktop_remove_remote_node`、`desktop_probe_remote_connections`、`desktop_inspect_tls_cert`）与 `core:event:allow-listen` / `core:event:allow-unlisten`，且 `clients/apps/desktop/src-tauri/Cargo.toml` 不含 `tauri-plugin-shell` / `tauri-plugin-fs` / `tauri-plugin-dialog` / `tauri-plugin-clipboard-manager`；③ **已移除启动模式命令清理与防回流负向校验**：断言 `build.rs`、`capabilities/main.json` 与 `permissions/autogenerated/` 零残留 `desktop_select_startup_mode`、`desktop_enable_local_host`、`allow-desktop-select-startup-mode` 与 `allow-desktop-enable-local-host`；构造注入 `"allow-desktop-select-startup-mode"` 或 `"allow-desktop-enable-local-host"` 的非法 `capabilities` JSON 样本传入 `validate_capabilities_json`，同时测试缺现行白名单命令、注入读取剪贴板或通用剪贴板插件权限、出现 `shell:` / `fs:` / `dialog:` 宽泛权限或非 `["main"]` 窗口的篡改样本；④ **外部导航与新窗拦截校验**：对 `is_allowed_navigation_url` 传入平台本地源及 `https://example.com/`、`http://127.0.0.1:8080/`、`file:///etc/passwd`、`javascript:alert(1)`、`data:text/html,<script>alert(1)</script>` 样本验证判定结果。
- 预期结果：① `tauri.conf.json` CSP 完全封闭且 `frontendDist` 精确匹配；② `build.rs`、`capabilities/main.json`、`security.rs` 与 `permissions/autogenerated/` 四处白名单精确对齐当前 18 个有效桌面命令。相对原 17 项仅新增主窗口 `allow-desktop-write-clipboard-text`，不含读取或宽泛插件授权；③ 废弃命令 `desktop_select_startup_mode` 与 `desktop_enable_local_host` 及其对应 `.toml` / `allow-*` 权限已彻底清除，`validate_capabilities_json` 对任何尝试回流该两项旧权限的 JSON 均显式返回错误拒绝（与缺现行权限、宽泛插件或非 `"main"` 窗口负向样本一并拦截）；④ 仅允许平台本地主窗口源导航，所有外部或危险协议导航均被阻断。 按 IVS-005、IVS-011、VMSG-001 核实唯一例外只允许 Windows 本地前台主窗口显式写入，其他平台拒绝该宿主命令。DESK-022 的最小权限以本例和 IVS-005 为当前基准。
