# 前后端整合与切换方案

按[整合决策 D-01 至 D-20](decisions-needed.md)执行。本文承接准备专项交付 8 和 9。保留 `fc0232cf` 的技术依据，验收分工按 2026-12-17 的 D-13 执行，清退时点按 D-20 执行。七批整合已通过 [#608](https://github.com/lindongfang/Auriga/pull/608) 合入主干。受测提交、复核结果与后续责任见[WP7 签收](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)。准备期测试结果仅作对照。

## 一、基线与改动边界

2026-12-16 核对的源码基线如下。开工时记录实际提交，包含本方案的后续文档提交单独标明。若源码有更新，先复核变化范围。

| 来源 | 提交 | 保留内容 |
|---|---|---|
| `codex/backend-refactor-20261215` | `d194c78e` | Rust 工作区、节点、最新协议、桌面壳、双进程及安装包、现有测试与审查要求 |
| `codex/desktop-workbench-ui-20261214` | `09eeef4e` | Vue 工作台、时间线增量索引、页面订阅标识、视觉与功能回归资产 |
| `main` | `8e94db30` | 主干独有的 #594 外部数据复用规则、输入时效校验与测试脚本 |

两分支共同祖先为 `d8839e46`。后端相对准备期基线 `64109ca8` 增加 22 个提交，`crates/protocol` 和 `clients/packages/contract-client` 无新增差异。桌面连接、启动与断开、输入区回归和 Windows 打包脚本有变化。保留新实现与测试，不将 Vue 源分支整体合并到后端。

### 后端改动须逐项说明原因

整合默认沿用后端原样。先在 Vue、TypeScript 客户端、测试数据和前端构建配置中解决适配问题。`vue/backend/` 是前端适配层。`crates/`、`clients/apps/desktop/src-tauri/`、Rust 工作区配置及锁文件、公开协议及生成物、原生权限和打包行为均纳入后端差异核对。共享客户端的改动要验证 Vue 生产和独立预览，禁止手改生成协议来消除类型错误。

1. **先验证必要性**。在指定基线上给出复现步骤或可核对的契约缺口，指出目标行为、实际结果和影响。说明已评估的客户端方案及其不足。旧测试数据不匹配、界面取值方便或历史分支有现成实现均不足以支持改后端。
2. **限定最小范围**。证据指向桌面壳时仅处理相应生命周期，不扩大到节点、驱动或存储。遵循现有变更流程。涉及产品行为、安全边界或数据权威的新取舍，先确认该项，继续无关工作。不用客户端伪造状态、绕过授权或自动重发来规避必要修复。
3. **可独立检查和回退**。在对应批次的计划或问题记录中先写原因和范围，必要修复与前端迁移分开提交。完成后补回归结果、未验证项和回退方式。每批比对整合基线及本批差异，核对新增文件和间接生成的改动，交接时明确有无后端变化。

每项例外使用一条记录，关联对应提交即可。

| 问题与证据 | 客户端为何无法解决 | 最小改动与影响 | 验证与回退 |
|---|---|---|---|
| 批次、基线、复现或规格、预期与实际 | 已评估的替代方案和限制 | 模块、文件、行为及兼容性 | 回归用例、结果、未测项、提交及撤回方式 |

## 二、差异矩阵

### 2.1 工程与入口

| 范围 | 整合处理 |
|---|---|
| 桌面目录 | Vue 源分支的 `clients/apps/desktop-workbench/vue/` 迁入 `clients/apps/desktop/vue/`。保留后端的 `src-tauri/`，按 D-20 清退旧工作台和专用工具 |
| 构建与加载 | 默认构建从 `vue/index.html` 加载 `vue/main.ts`，写 `dist/web` 和同级 `dist/web-build.json`。隔离预览单独写 `dist/vue-preview`。不得从参数启用模拟端。单窗只装配一套连接、订阅、快捷键和关闭守护 |
| 门禁 | 同步调整 `desktop-layout.test.mjs`、`vue-boundaries.test.mjs`、`production-build.test.mjs`（VPRD-001）及源码扫描。检查唯一生产入口、预览隔离和旧图不可达 |

### 2.2 协议适配（P-01 至 P-07）

以下源码路径及行号对应 Vue 源分支，迁入后按新目录定位。

| 序号 | 协议符号 / 字段 | 后端分支变更内容 | 破坏级别 | 前端精确受影响位置 | 整合改造要求 |
|---|---|---|---|---|---|
| **P-01** | `PairingRequestDecidedResult.approvedDevice` 与 `CommandResponse["device_approve"]` | 类型从 `PairedDeviceSummary` 精简为 **`DeviceApprovedResult`**（仅 `{ deviceId, role, authGeneration }`，**移除 `revoked`、`publicKeyFingerprint` 等字段**） | **Breaking（编译+运行时双破坏）** | 生产代码：`vue/backend/api/gateway.ts#L73-L75` 硬断言 `d.revoked === false` 与 `d.publicKeyFingerprint === p.fingerprint`；测试夹具：`tests/unit/vue-gateway.test.ts`、`tests/e2e/vue-gateway.spec.ts`、`tests/contract-types.test.ts` | 按精简回执核对设备、角色和授权代际，保留配对请求身份核对，从可信设备列表刷新指纹与撤销状态。更新成功与拒绝测试 |
| **P-02** | `SessionCreatedResult` (`session_create`) | **移除 `capabilities: HarnessCapabilities`**，仅留 `{ sessionId, generation }` | **Breaking（测试夹具破坏）** | 生产代码核查安全（`vue/actions/management.ts#L249-L259` 与 `L304` 仅读 `sessionId`/`generation`）；受影响为 `tests/unit/vue-{config,fork,management,context}.test.ts`、`tests/e2e/vue-{config,fork,management,folders,commands,external,preferences,settings,sidebar}.spec.ts`、`tests/support/settings-session.ts`、`tests/contract-types.test.ts` | 批量清理测试夹具中 `session_create` Mock 响应的多余 `capabilities` 字段并通过 `tsc` 严检 |
| **P-03** | `CommandResponse["session_rename"]` & `CommandResponse["session_config_update"]` | 返回值从 `SessionSummary` 精简为 **`SessionMutationAck`**（仅 `{ sessionId }`） | **Breaking（测试夹具破坏）** | 生产代码核查安全（`vue/backend/api/index.ts#L128-L129` 与 `vue/actions/management.ts#L311-L312` 均只读 `ack.sessionId === id`）；受影响为 `tests/unit/vue-{config,management}.test.ts`、`tests/e2e/vue-{config,management}.spec.ts`、`tests/contract-types.test.ts` | 批量将测试夹具中的 `session_rename` / `session_config_update` 响应改为 `{ sessionId }` |
| **P-04** | `ContractErrorCategory` | 新增枚举值 **`"receipt_unavailable"`**（控制面命令回执暂不可查） | **中（穷举/分类适配）** | `vue/backend/api/index.ts#L34-L36` 与 `L146-L151`（按白名单判定 `rejected`，其余落入 `unknown`，**天然安全不误判为拒绝**）；`tests/contract-types.test.ts` | 保持 `"receipt_unavailable"` 归入 `unknown`（符合「不可据此判定宿主拒绝」安全语义），补充单测覆盖并确认提示文案准确 |
| **P-05** | `WorkspaceFilesListResult.changesAvailable?: boolean` | 新增可选布尔字段（区分「无改动」与「无法取得变更清单」），且后端 `transport.ts` 新增格式严格校验 | **中（状态区分）** | `vue/actions/turn.ts#L30-L33`、`vue/actions/management.ts#L371-L380` 与 `FileBrowser.vue` | 第 2 批验证类型。`false` 提示无法取得变更，缺省为未知，只有已取得空清单才显示无变更 |
| **P-06** | `DisplayFacts`、`HistoryFieldRef`、`HistoryDetailParams/Result`、`history_detail` 指令及 `TimelineHistoryItem.display/details`、`TimelineDelta.display` | 后端 `transcript-store` 重构引入结构化展示事实与按需详情拉取（`history_detail`） | **低（后向兼容可选字段）** | `contract-client/src/{timeline,timeline-index}.ts`、`vue/features/timeline/*` | 第 2 批保留 `display` 和 `details`，第 4 批实现详情按需读取与缺失状态，增强卡片可后置 |
| **P-07** | `SessionHistoryPageParams`（`continuation` / `recoveryId` / `recoveryAfterSeq` / `targetSeq` / `expandedScopes`）与 `SessionHistoryPageResult`（`boundarySeq` / `recoveryId` / `requiredScopes` / `firstTurn` / `lastTurn` / `firstTurnComplete` / `lastTurnComplete` / `nextContinuation`） | 配合后端新版断流补齐与按 `continuation` 翻页 | **高（与 `recovery.ts` 强耦合）** | `contract-client/src/recovery.ts`、`vue/backend/api/index.ts#L154-L173`、`vue/actions/streams.ts#L49-L128` | 必须随 `contract-client/src/recovery.ts` 同步适配，详见第 2.3 节 |

### 2.3 `@auriga/contract-client` 双向演进合并清单（核心技术难点）

| 文件 | 前端分支独有资产（**必须保留**） | 后端分支独有演进（**必须吸收**） | 冲突与合并动作 |
|---|---|---|---|
| `src/generated/contract.ts` | 无独有变更 | 73 行新协议（`P-01`~`P-07`） | **沿用后端生成版本，不手工改动** |
| `src/index.ts` | 导出 `export * from "./timeline-index.js"` | `SessionTransportPort.subscribeStream` 增加 `onSubscribeSend` 选项 | **手工合并**：同时保留 `timeline-index.js` 导出与 `onSubscribeSend` 定义 |
| `src/transport.ts` | `RawFrameChannel.subscriptionPrefix?: string` 与 `nextSubscriptionId` 拼接前缀（防止 Tauri 复用事件总线时的迟到订阅帧串扰） | ① `onSubscribeSend` 进度回调；② `workspace_files_list.changesAvailable` 类型强校验；③ 断连报错前缀 `命令未收到确认，执行结果未知。` | **手工合并**：保留 `subscriptionPrefix` 并吸收全部 3 项后端加固，同步核查单测报错文案断言 |
| `src/timeline.ts` | 导出 `compareProjectedItems` 与 `mergeProjectedItem` 供 `timeline-index.ts` 复用 | 透传 `display`/`details`/`nextContinuation`/`mainNextContinuation`；新增 `applyInitialHistory`、`projectLiveText`、`historicalOnly` 选项；**移除上述两函数的 `export`** | **手工合并**：以**后端新版 `timeline.ts` 为底**，**恢复 `compareProjectedItems` 与 `mergeProjectedItem` 的 `export` 关键字** |
| `src/timeline-index.ts` | 288 行 O(1) 增量索引（`bench:timeline` 10k 历史 15.5 µs，性能提升 24~61 倍，前端 `vue/models/timeline.ts` 重度依赖） | **不存在**（后端仍用全量数组投影） | **保留并适配**：更新 `TimelineIndex` 中对 `Row` 的合并逻辑，复用后端 `projectLiveText` 并透传 `display`、`details`、`nextContinuation`、`mainNextContinuation`，跑通 `bench:timeline` 验证零回退 |
| `src/recovery.ts` | 含 `includeSubagentIndex` 与 `onLagged(notice, appliedSeq)` 回调，返回 `subagentIndexResult` | **327 行深度重构**：基于 `recoveryId` / `requiredScopes` / `nextContinuation` / `maxPages` 精确补齐；移除 `includeSubagentIndex` 与 `onLagged`；新增 `onGap`、`onRecoveryProgress`、支持 `outcome: "paused" \| "gap"` | **重点联调改造**：采用后端新版 `recovery.ts` 引擎，同步改造前端 `vue/backend/api/index.ts#L154-L173` 与 `vue/actions/streams.ts#L49-L128`（改用 `onGap` / `onRecoveryProgress` 与新版 `onRecovered` 返回结构，见 [D-05](decisions-needed.md)），并同步升级 `tests/unit/vue-streams.test.ts` 等单测 |

### 2.4 Vue 分支的两项 Rust 增量

| 编号 | 旧实现与风险 | 执行方案 |
|---|---|---|
| R-01 | `crates/control-plane/` 中的 `refresh_probed_harness_capabilities` 按驱动标识合并模型、默认值和推理强度，可能污染其他连接的会话能力 | 不移植。按 D-04 验证同驱动不同工作区能力隔离、空列表、历史零唤醒和恢复零覆写 |
| R-02 | `crates/desktop/` 的 `reset_active_subscriptions` 在页面重新附着时清理订阅。新壳缺少同名逻辑尚不足以证明泄漏 | 先核对 Vue 的 `pagehide`、组件卸载、退订与页面标识。真实壳连续刷新 10 次，观察订阅是否累积、重复派发、迟到帧及断流。验证旧连接清理与新连接重叠时不误退订、不终止任务。若客户端足以解决，保留原壳。仅在证据指向原生残留时按第一节记录原因并最小修复 |

### 2.5 规格、测试与持续集成

- 按整合工作区的 `openspec/config.yaml` 处理变更。对照两边 `desktop-workbench` 的规格、活动变更和 `testing/suites/desktop-workbench/`，逐项登记保留、迁移或取代关系。核对 D-07 节点选择、D-08 宽度、附件预览、Windows 窗口控制与关闭确认。
- 保留后端的消费者检查、工作区依赖与 Harness 门禁、桌面壳启动及断连测试、输入区回归。迁入 Vue 检查、原生壳脚本和性能基准，核对 CI、npm 脚本、路径与锁文件。源分支测试证据仅供追溯。
- 保留双进程的独立使用方式，验证纯后端运行不依赖图形环境，桌面安装包支持宿主和桌面端协作。除 [D-22](decisions-needed.md#d-22-windows-主窗口显式复制) 批准的 Windows 主窗口剪贴板只写命令外，不得为整合界面放宽原生权限。

## 三、七批执行与验收

第 0 批已从后端提交创建独立工作区和 `codex/integrate-vue-workbench`。不要求后端先合入主干。整合工作区须能读取本方案、决策和后端分支的 `docs/plans/backend-refactor/{integration-baseline,remaining-issues}.md`。遵循编码前门禁，按批记录受测提交、实际结果、待补证据与恢复入口。 批次 0 至 5 的双入口要求只作历史追溯。按 [D-20](decisions-needed.md#d-20-立即清退-solidjs)，第 6 批先执行，整合验收转到唯一入口。

| 批次 | 工作 | 进入下一阶段前检查 |
|---|---|---|
| 0 基线 | 固定三方提交和差异，吸收 #594，记录旧入口、现存失败与隔离条件，建立规格和用例对照 | 核对 `git status`、`npm run check:spec`、`cargo check --workspace` 和旧入口构建结果，区分原有问题与新增回归 |
| 1 工程 | 按 2.1 迁入 Vue，独立构建，保留 SolidJS | 两套入口隔离、布局与依赖检查。Vue 若暂缺新版客户端适配，明确记录未通过项，由第 2 批复验，不能伪造协议 |
| 2 协议与时间线 | 合并共享客户端，适配 P-01 至 P-07、新版恢复接口和夹具 | 两入口类型与单测、协议消费者、变更状态三种取值、历史分页和 `bench:timeline`。核对增量更新无全量读取、重建或排序 |
| 3 真实会话 | 接入真实宿主，验证发送、审批、队列、取消、主子会话恢复、R-01 与 R-02 | 主会话落后、子会话展开、写入缺口、暂停续读、按已应用位置恢复及多节点同名会话隔离。检查无重复、丢失或跨会话串扰 |
| 4 工作台 | 节点选择、远程授权、设置、文件审阅、附件、历史详情及四档展示 | 验证手选优先、断线不转移草稿，配对身份核对、未知回执不重发，详情分页和缺失提示，附件预览不产生额外上传 |
| 5 候选验收 | 构建隔离的 Vue 候选，验证桌面壳、双进程和安装包 | 运行适用的 `check:spec`、`check:web`、`check:rust`、双内核回归、`bench:workbench`、`bench:soak`、Windows 的 `package:windows` 与 `check:package:windows`。按下列整合条件保留候选的独立验收、审查和未决问题，转交唯一入口复核 |
| 6 切换与清退 | 按 D-20 在现有变更将 Vue 设为唯一生产入口，清退 SolidJS 及专属依赖 | 从干净检出重新安装、构建、回归并验证 Vue 首次使用与同版重开。更新文档、门禁和测试映射。按原轮复核和适用复审判定能否交付，暂不合入 `main` |

### 前端整合验收

`4477b1b0` 是双入口阶段最后的受测提交。其结果按实际证据保留。第 6 批从干净检出安装、构建和复测，按[清退验收](../frontend-refactor/overview.md#旧前端清退验收)核销旧入口。在唯一 Vue 版本核对下列条件。单次检查的通过条件仍以规格和用例正文为准。

1. Rust、TypeScript、Vue 的编译、静态检查和自动化测试，Chromium 与 WebKit 的页面、真实宿主和视觉回归。核对协议、生成物、跨语言消费者与数据模型，确认核心行为一致。
2. Windows 真实壳、独立无头节点及双进程。验证会话创建、输入与发送、队列、审批、附件、历史、断流补齐、重连、权限、工作区、设置及窗口生命周期。BR-02 复验三种先后、连续重连、迟到清理、主体隔离与正式引用。核对原生行为、实际受控下行报文、缓存保护及无额外启动。
3. Linux、macOS 适用交叉编译及静态检查。Windows 独立构建默认 Vue 安装包两次，按[来源记录](../../../testing/guides/windows-node-desktop.md#核验-vue-生产资源来源)解包、比对资源并启动所含程序。独立核验输入与制品，按 [D-19](decisions-needed.md#d-19-仅交付-vue) 从全新合成根验证 Vue 首次使用、同版重开和副本恢复，无需准备旧数据或回退版本。
4. 对照冻结基线排查新增安全、依赖、功能及明显性能退化。保留原性能预算和扫描出口。不能确认来源或影响时继续调查。独立测试与审查必须覆盖所有适用项，原轮复核问题并按规则完成第二轮审查。

按 [D-14 至 D-16、D-21](decisions-needed.md) 复核外部 Rust 消费者及 Windows 两类路径。旧样本跨迁移点的源码错误必须有双基准证据。NPKG-Q01 的超长工作目录拒绝已按 Windows 系统限制分类，本次整合不再要求后端代码修复。客户端须给出明确拒绝提示，保留草稿和数据，不自动重发或切换路径。原始失败证据和适用边界继续保留，不能把拒绝分支写成所有长路径均已通过。运行中按同一写法附着，换写法须保证同一物理库和锁。

按 [D-17、D-18](decisions-needed.md#d-17-保留满环续传的整合阻断)，满环续传截断 VI-040 和历史详情不可读 VI-041 只有在原例与独立组合复验均通过时才能解除对应阻断。两项修复已接入，`854c65c8` 的[同版交付复验](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同版交付复验-854c65c8)已核原例与单一连续组合场景。修订候选按受影响路径复验。原始失败、已证范围、分项交接见[后端专项交接](backend-blockers.md)，其他必验项见 WP7 逐项结论。D-20 允许清退先行，NPKG-Q01 的判定以 D-21 为准。

[产品发布计划](../product-release-acceptance/overview.md)单列两套非 Windows 真机、独立可还原环境实装、授权驱动推理、实体设备配对、已证实的历史指标与外部条件。混合用例保留同一编号，分开记录原始结果、整合结论与发布欠项。证据复用须核对受测版本、影响路径、输入时效和原始断言。未满足[整合决策](decisions-needed.md#d-13-前端整合与正式发布分开验收)的事项不得转移。

## 四、遗留问题与切换边界

- BR-01 按 D-12 保留附件保护。BR-02 在候选阶段独立修复和复验，保留修前失败。页面刷新 R-02 按客户端证据单独判定。启动性能、长路径、资源波动、历史扫描、Linux 初始化及其他真实环境缺口按后端原清单跟踪。
- 对阻塞项记录受影响的批次、用例、证据和恢复条件。能独立验证的工作继续推进。未取得必要证据时保留未通过状态，不以模拟结果、源分支通过数或环境受限代签正式验收。
- 分批保存可追溯的提交。发生严重回归时暂停放行，在隔离环境复现和修复，重新验证同一套 Vue 制品。切换后仅交付 Vue。不得重写共享历史、覆盖用户工作区或删除真实数据。
- 组件拆分与性能优化（`fc0232cf:docs/plans/frontend-integration-prep/architecture-and-refactor-plan.md`）、插件化和 Harness API 扩展另行推进。推送、合入与发布按授权和仓库流程单独处理。
