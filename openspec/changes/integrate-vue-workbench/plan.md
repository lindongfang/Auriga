# Plan

## Execution Model

- 主执行者负责工作包、受测版本、依赖与此处记录，兼任 coder。独立 tester（acceptance）编写[用例](tests.md)并验收。技术与安全、规格与验收分别由两名 reviewer 在无开发对话的新会话审查。两道门禁与问题复核遵循[变更流程](../../config.yaml)及[角色分工](../../role/reviewer.md)。仅保存本地提交。
- [七批方案](../../../docs/plans/frontend-integration-prep/integration-plan.md)与 [D-01 至 D-13](../../../docs/plans/frontend-integration-prep/decisions-needed.md)是已确认范围。候选覆盖批次 0 至 5。第 6 批另须全部[切换条件](../../../docs/plans/frontend-refactor/overview.md#旧前端清退验收)成立，才按入口与依赖变化建增量，保留切换后的干净检出、全量复验和整套回退要求。
- 编码前校验全部产物并审查，开发阶段按依赖分批自测。只在同一干净受测提交开展集成交付验收和审查，tester 逐例向主执行者及两位 reviewer 交接后，后者核实再各自下结论。有效重大问题由原轮次核实修复并另作一次独立复审。2026-12-17 用户授权分开验收。用例按[前端整合验收](../../../docs/plans/frontend-integration-prep/integration-plan.md#前端整合验收)与[发布验收计划](../../../docs/plans/product-release-acceptance/overview.md)分别核实。保留原始失败与未执行，发布条件不冒充整合证据。

## Parallel Assessment

- 规则核验、用例设计和旧版制品准备可分开。WP2 与 WP3 共享类型和夹具，依次合入。WP4 确定会话和资源所有权后，WP5 可按设置、审阅、附件拆给不同执行者。入口装配和锁文件仅由主执行者整合。共用目录不并行写文件。
- 重编译、双内核、持续性能与真实窗口分时运行。每次独占数据根、端口和进程，候选与回退程序分构建目录。不得混用开发和独立验收的可写环境。WP7 两视角与验收可在同一受测树只读并行，测试独占执行环境。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 批 0，SC1 基线、差异与回退 | none | lead、tester | #594 原文件、docs、openspec/changes/integrate-vue-workbench | 受审快照、用例和双向映射 | PV1、PV2 |
| WP2 | 批 1，旧生产与两个 Vue 构建隔离 | WP1 | coder | clients/apps/desktop、clients 配置、锁与 tests、前端约束 | 构建、类型、负例、两套回归资产 | PV2、PV3 |
| WP3 | 批 2，P-01 至 P-07 共享客户端与投影 | WP2 | coder | clients/packages/contract-client、clients/apps/desktop/vue、clients/tests、前端状态文档 | 真实类型、索引、分页、恢复和精简回执 | PV3、PV4、PV6 |
| WP4 | 批 3，会话全链路、R-01 与 R-02 | WP3 | coder | clients/apps/desktop/vue、clients/tests、testing/suites/desktop-workbench、testing/guides | 实际装配、恢复和重发保护、驱动与生命周期回归 | PV3、PV4、PV5、PV7 |
| WP5 | 批 4，协作、设置、身份、附件、四档 | WP4 | coder | clients/apps/desktop/vue、clients/tests、testing/suites/desktop-workbench、docs/plans/frontend-refactor | 功能对照与异常处理证据 | PV3、PV5、PV6、PV7 |
| WP6 | 批 5，候选、双进程与交付回退 | WP5 | coder | 测试与文档、testing/ci/windows 的隔离候选路径、EX-06 既有桌面计时输出 | 候选复现方法、打包及回退证据、干净受测提交 | PV1 至 PV8 |
| WP8 | 批 5 追加 BR-02，附属 SC4 | WP4、WP5 | lead、coder | crates/node、crates/transcript-store 的临时租约及相关测试，见 EX-04 | 重叠与迟到操作隔离、授权继承、交付与回收证据 | PV1、PV4、PV5、PV7、PV8 |
| WP7 | 同一版本的集成核验及切换判定 | WP6、WP8 | tester、reviewer、lead | tester 与 reviewer 仅写忽略的各自报告，由 lead 更新 plan.md 和 tasks.md | 逐例状态、检视问题与门禁结论 | PV1 至 PV8 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 后端为底，先吸收主干规则与审查依据 | 差异、双校验及编码前独立结论 |
| 2 | WP2 | 逐路径迁入，生产图不变 | 两种顺序构建，单记待适配错误 |
| 3 | WP3 | 共享类型与内核先稳定 | 两入口、公共消费者、时间线预算 |
| 4 | WP4 | 会话与连接是工作台数据归属依据 | 真实壳、订阅、驱动、负例 |
| 5 | WP5 | 补全各域并比对原交互 | 双内核、授权边界、详情、视觉与资源 |
| 6 | WP6 | 固定可辨认的完整候选 | 工程全量及独立程序、包、回退 |
| 6a | WP8 | 补充用户授权的后端缺陷修复，与前端长测互不依赖，最终组包使用修后版本 | IVW-018、节点并发、旁路、正式引用、停机及重开 |
| 7 | WP7 | 所有独立证据绑定同一提交 | 复核差异与必验结果，未通过时禁止切换和归档 |

## Project Verify

默认在仓库根目录执行。逐项区分整合、发布及与本次交付无关的原专项。全部增量用例及受影响的既有工作台、桌面壳、协议、驱动与交付回归均按[验收指南](../../../testing/README.md)核对真实覆盖，保留原编号与原断言。PV 分组用于定位入口，逐例完整标准见 [tests.md](tests.md)。任何必验子项缺失须标明，不能按整组推定通过。

D-13 的判定顺序如下。

1. 核对旧表 796 个编号、适用变更与受影响路径。保留 `974407c2` 原受测版本、全量统计及原 R1 的阻断结论。新验收另列受测提交、每个适用编号的整合分项、发布分项、证据来源和缺项。冻结专项和风险抽查不能自动扩大适用范围，受影响的直接消费者不得遗漏。
2. 分开核实 Windows 实壳、受控下行、无计费真实验证、编译目标、离线输入和需额外条件的发布行为。对比 `d194c78e` 及 `fc0232cf` 同条件结果。原始预算和失败出口均保留。排除历史指标前须证明没有新增实质性风险或明显退化。VI-023 同时查增量与当前文件，不能仅据历史命中定性。
3. NPKG-Q01 复核原长根、分离工作区、同拼写及异拼写、锁和附着阶段。R1-HAPI-01 复现冻结消费者编译，分开查现用 API、公开协议及实际下行。AT-R1-HINTG006 复核逐轮释放、线程及基线差异。原始失败保持，逐项核实适用依据和实际影响，由原提出者裁定复核，未经解决的适用协议或核心执行问题不得放行。
4. 发布项分配见[逐组承接表](../../../docs/plans/product-release-acceptance/ledger.md)。若前提已具备或问题实为本次引入，重新纳入当前验收。WP7 须将新逐例证据交原轮审查者，关闭有效问题后另交独立 R2。只有本次必验项都有通过证据且问题依规则闭环，才可签署 7.1。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `git status --short`、`git diff --check`、`git diff --stat d194c78e`、`node testing/suites/verify-suite.mjs --change integrate-vue-workbench`、`npm run check:spec` | IVS-001、所有场景及旧新映射，三方依据、流程和套件校验通过，逐批审查后端、权限和生成物差异 |
| PV2 | 根和 clients 各 `npm ci`、在线 `npm audit`，根 `npm run check:supply:rust`、CI 同版 Gitleaks 全历史与增量脱敏检查 | IVS-005 至 007，核验锁、准入、原生最小权限和敏感信息。全历史与本次新增分别记录 |
| PV3 | `npm run build:web`、`npm --prefix clients run build:preview`、`npm --prefix clients run build:vue`、`npm run check:web`，另核对逆序构建 | IVS-002 至 005、全部旧新前端 L1 至 L5 与适用 L6。两套类型、有效反例、单元、Chromium 与 WebKit、产物隔离均通过，原生和实测另验 |
| PV4 | `cargo check --workspace --locked`、`npm run check:rust`、`node testing/ci/client-consumers.mjs`，按 CI 运行节点及驱动消费者 | IVW-001 至 018、IVL-001 至 005、共享协议、生成物、边界与控制面实收。Windows 实测与 Linux、macOS 适用交叉编译、静态检查及协议合同全绿，原 Rust、协议、Tauri 差异逐项复核 |
| PV5 | 依[工作台指南](../../../testing/guides/vue-workbench.md)用候选壳及独立节点操作真实入口，核实受控下行与可做的无计费真实测试，授权推理另列发布 | IVS-008 至 012、IVW-001 至 018、023 与所有关联 Vue 行为用例。合成可控驱动和已授权真实 Codex、标准 ACP 分列，核对下行启动及原生报文、零覆写、无注入、缓存隔离、重连、十次刷新及清理 |
| PV6 | `npm --prefix clients run bench:timeline`、`bench:workbench`、`bench:soak`（后二者同目录同前缀），另测 Windows 原生并对照基线，其他真机交发布验收 | IVW-019 至 022、IVS-009 与时间线、主题、协作和性能场景。VPRD-002 对照 `fc0232cf` 的 `docs/plans/frontend-integration-prep/inventory-and-matrix.md` V01 至 V16，同数据、主题、缩放、视口与内核留图对比并记录差异与依据。逐内核核对四档、更新量、无全量排序、P95 和回收趋势。按[运行基线](../../../docs/architecture/operations.md#3-性能与资源质量基线)判定冷启动 1.5 s、附着 300 ms、节点 500 ms。保留 DESK-003 原五轮中位数，同时按 NPKG-002 独立预热后五新根逐轮计至管理状态实收，NPKG-007 分旧生产与候选、新根及已有根逐轮核页面真实可交互与活节点附着，超限单列。未定预算无通过结论。仅已证实的历史指标治理可转发布，新增明显退化阻断 |
| PV7 | [Windows 单包指南](../../../testing/guides/windows-node-desktop.md)的 `npm run package:windows` 与 `npm run check:package:windows`，以独立可信摘要回读 | IVS-008 至 016、IVW-023。两次独立构建，普通与候选可区分，核对解包、资源与程序实启。合成授权、无头与双进程、同数据根旧→候选→旧→再升级逐项复核。本人授权、实体配对和独立隔离机实装维护另交发布 |
| PV8 | `git rev-parse HEAD`、`git status --porcelain`、逐例复验与受审版本差异 | 对照所有增量和有效存量用例、独立审查与验收、问题复核，缺一不可。受测提交后仅记录性变动按流程核实继承资格 |

外部输入遵循 [#594](../../../docs/architecture/operations.md#4-验收中的外部数据复用)。固定依赖依两锁、Cargo.lock 和 Playwright 指定浏览器修订，工具与包依官方可信记录独立核对版本、平台、摘要。动态 RustSec 和含撤回状态的索引以官方核实后 24 小时内为限，撤回、缺失、变更立即失效。仅准备数据可复用只读副本，每人核实范围、时间、实际读入和独立执行结果。仅当[依赖规则](../../../docs/architecture/dependencies.md)四项齐备时可在本地使用 `npm run check:supply:rust:offline`，在线原失败另记。npm 审计、授权服务、真实驱动、实机、正式 CI 及发布的在线要求不能替换。相同来源的失败与重试跨执行者合计。

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 Tech/Sec | tech、tech_r2、brtech_r2、split_tech | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 传输、窗口、身份与原生行为 | 双校验与技术方案独立通过，问题关闭 | passed | EX-06 R1 split_tech `43b8fa9d`，`ex06-pre1` 双校验通过，核对两组缺测、原计时起止点、退出记录及进程隔离，原视角无新增问题。D-13 编码前 R1 split_tech 复核 `d1256f45`，`d13-pre1` 双校验通过。五个视角、制品分层、缓存与原生边界、租约、协议及原始判据通过，未见新增问题，本次调整未触发编码前 R2。BR-02 追加 R1 `0f0ce2c7`，BRT-01、02 在 `b6690172` 由原提出者复核关闭，wp8-pre2 双校验通过，R1 -> R2 brtech_r2 在 `0e0a465a` 核对 wp8-prer2 双校验、首帧和失效定序、写入点、幂等与旧行隔离，无新增高危或遗漏。原范围 passed。R1 tech 在 394bff9c 提出 T1-01 至 03，fa127a96 原提出者逐项复核关闭。R1 -> R2 tech_r2 于 bca00730 核实桥接代次、双锚、原文、驱动与逐轮计时，无新增高危或遗漏 |
| 编码前门禁 Spec/QA | specqa、qa_r2、brqa_r2、split_sqa | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] [Lens-Security] 场景、退路、交付边界及 BR-02 身份隔离 | 双校验与覆盖独立通过，问题关闭 | passed | EX-06 R1 split_sqa `43b8fa9d`，`ex06-pre1` 双校验通过，核对原 0/10、进程身份、日志边界、负例和逐轮判据，原视角无新增问题。D-13 编码前 R1 split_sqa 复核 `d1256f45`，`d13-pre1` 双校验通过。五个视角、150 项与 22 份定义、原 796 行及 418 个未过项承接无误，无新增问题，本次调整未触发编码前 R2。BR-02 追加 R1 `0f0ce2c7`，BRQ-01 至 03 在 `b6690172` 由原提出者复核关闭，wp8-pre2 双校验通过，R1 -> R2 brqa_r2 在 `0e0a465a` 核对 wp8-prer2 双校验、三序反例、失效、迟到、同号在途与重放、重开及单次实收，无新增高危或遗漏。原范围 passed。R1 specqa 在 394bff9c 提出 Q1-01 至 06，fa127a96 原提出者逐项复核关闭。R1 -> R2 qa_r2 于 bca00730 核实覆盖、声明与原生分层、双核和实机阈值，无新增高危或遗漏 |
| 集成交付门禁 Tech/Sec | tech_gate | [Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Harness] [Lens-Frontend] 实际差异和原生证据、BR-02 租约交接及写线程定序 | 必验项全过、独立验收与审查通过、问题关闭 | blocked | `974407c2d362eda6992742759153f4c44de6cd60` R1，同版独立逐例表、修前证据、输入与调用路径已查。T7-01 至 05 均 open，含 4 项 major。需原提出者复核和独立 R2。Windows 租约实证通过，两原生平台、实装、授权与其他门槛未齐 |
| 集成交付门禁 Spec/QA | spec_gate | [Lens-Governance] [Lens-Frontend] [Lens-Harness] [Lens-Contract] [Lens-Security] 逐例证据和有效存量回归、BR-02 时序及失败证据 | 必验项全过、独立验收与审查通过、问题关闭 | blocked | `974407c2d362eda6992742759153f4c44de6cd60` R1，对齐 22 份用例正文的 796 项编号及标题、独立执行索引和实际断言。增量 108 过、28 败、14 未完整执行。SQA-R1-01 至 09 均 open，含 8 项 major，05 的 Windows 独立补验通过，仅待入库复核。R1-VIS-01 已复现。须原轮复核与一次 R2 |

## Main E2E

```yaml
mode: required
```

先在可控的隔离数据下从旧桌面、Vue 候选壳分别连接真实独立 `auri`，以启动、打开、新建、发送、暂停、审批与取消、断流恢复、查看详情、编辑确认、设置及关闭为主链。按用例分开核对无计费真实驱动、合成远端与制品内程序，交接真实授权和已安装入口的原断言。每次使用新建测试根、合成工程和独占端口，仅在回退序列复用同一合成数据。退出后检查属主 PID、子进程、端口、订阅、临时引用、租约、日志脱敏和用户数据隔离。仅回收本轮资源，保留脱敏证据。浏览器替身、受控进程、普通授权客户端与实装各自记账。

## Risks

[后端遗留台账](../../../docs/plans/backend-refactor/remaining-issues.md)保留 BR 原号，复现条件与剩余验证见原条目。新发现按下表记录，不改变正式阈值。

| 编号 | 现象、归因及影响 | 已查与待验 |
| --- | --- | --- |
| VI-001 | 首次从干净导出仅安装 clients 时，根包 prepare 找不到 Husky，属安装顺序 | 重以根和 clients 两层锁顺序安装成功。PV2、PV3 在隔离检出验证两层安装，见 `wp6-ci1-*.log` |
| VI-002 | 三平台、原生窗口、性能与十次刷新不能从 Windows 浏览器外推。关联 BR-02 至 06、08、09 | Windows 原生与 R-02 交叠结果见下。交叉检查及 Linux 仿真另列。macOS、Linux 原生未验，实装与原生逐轮指标未过 |
| VI-003 | 真实驱动、普通设备与实装需隔离授权与干净机器。关联 BR-01、11、12、15、16 | 先验证独立节点、受控驱动和程序回读。PV5、PV7 分开核实前提，不借用个人数据或凭据 |
| VI-004 | BR-07 原有全历史扫描与本增量结论分开 | PV2 核验两种范围，仅记录规则、数量及覆盖，不输出命中正文 |
| VI-005 | 仅测试目录的 pi-acp 0.0.36 在线审计报告两项 high，当前版本无兼容修复，未运行该适配器。无项目依赖变动 | 官方注册表完整性与版本匹配，见 `pi-{source,latest,audit}.json`。Pi 保留未验，其他真实标准 ACP 分开记录 |
| VI-006 | 原版 `fc0232cf` 的回到最新浮条遮住网页授权操作。390×600 下 Chromium 和 WebKit 中点击中心均落在浮条 | 视觉专项在本机 `testing/ai-qa/artifacts/20261216-2015/baseline/` 留证，WP5 定向回归 VPRD-002，保留外观及阅读锚点 |
| VI-007 | 原版任务抽屉由 1440×900 调宽后缩至 1024×700，焦点落回 BODY，Esc 无效 | 两内核 `escape.json`。WP5 保护还焦与最上层退出 |
| VI-008 | 原版首个列表未到时，节点菜单定位到窗口底边之外 | 两内核 `status.json`。WP5 覆盖加载中菜单，核对根无溢出 |
| VI-009 | 原版 Windows 平台 390×600 的断线重连与窗口控件重叠 | 见 `guard-offline.png`，WP5 复核命中目标及安全区 |
| VI-010 | 迁入版严格类型检查 19 处错误。旧 API 读取已移除的授权字段、依赖旧恢复选项，后端客户端未带时间线索引 | 见 `wp2-vue-red.log`、`wp2-candidate-red.log`。WP3 适配后 Vue、预览、原生产和测试严格类型均通过，未恢复删除字段 |
| VI-011 | VSMS-007 两核共四项失败。缺口状态禁用了只读向前分页，历史快照提示与缺口警报又同时朗读 | `wp4-web-e2e.log` 464/468。已允许有缺口的历史只读分页，仍禁追随与写入，合并提示。`wp5-ui1.log` 双核专项 60/60，`wp6-final-web2-full.log` 复核四项通过，另见 VI-024 |
| VI-012 | 仅校验应用类型无法发现测试夹具依赖的旧全局声明、CSS 类型和 Node 类型缺失 | `wp4-types-5.log`、`wp4-static-5.log`。扩展测试类型检查，新增开发期声明包，线上双审计 0 项 |
| VI-013 | 原版与候选正常历史的 VI-007 已修复。历史未就绪时窄窗挂载备用面板缺少初始焦点，按 Esc 无效。旧封装还缺 P-05 文件清单截断标记 | Vue 候选配对视觉报告。补挂起与失败两种回归，按实际字段补正普通测试数据 |
| VI-014 | 子代理面板激活时，万行主时间线的 100 次正文更新会触发 8000 次范围读取，首次挂载重复建表 | 轮次投影按复合定位订阅，正常同场景只读 100 个变化行，初订仅构建一次。见 `agent-turns-{red,green,eslint}.log`，双核专项与工作台 6/6 见 PV6 |
| VI-015 | **`48c5aefa` 已修复，Windows 候选重连开发验证通过。首轮独立验收已确认 Windows 通过，两项原生平台仍缺。D-13 另列发布原生分项。原 R1 结论保留，待同版复验和审查。** 同一主体的连接数归零后，新连接在旧清理前已经成功暂存，新租约和文件仍被旧清理一起删除。影响重连后的附件认领 | IVW-018 原失败。`wp6-lease-3.log` 的 DREG-005 固定先后，`survived=false file=false`。HINTG-008 等待 EOF 的串行对照存活。旧测试只判文件与记录一致，退出 0 不代表满足本次标准。收紧后 `wp8-red1.log` 退出 101，EX-04 修复后三序、真正交叠、连续重连及迟到操作的开发回归通过。独立验收与实机证据分列 |
| VI-016 | Windows 独立节点新根逐轮（关联 BR 启动基线）与普通窗口逐轮超限，两个入口都出现 | `wp6-node-{legacy,vue}-{1,2}.log`、`wp6-window-{legacy,vue}-1.jsonl`。指定阈值原样，汇总见下。产品无启动优化，保留完整样本交独立性能专项 |
| VI-017 | 普通窗口无公开的精确握手耗时，现有 DESK-003 在自动退出条件下另行测量 | 两套窗口不注入调试参数。普通窗口不以首次回调或窗口出现上界代签握手。macOS、Linux 原生未验 |
| VI-018 | 原生 `wp6-Latency-2.log`。历史与侧表约 33 ms 到达，最后一条正文实际在阅读区下方 521 px，五秒仍未可见。静态快照初始没有定位到尾部，卸载组件也丢失滚动锚点 | `77b8441e` 限 Vue 阅读区。`wp6-host-view-before2.log` Chromium 三例失败（末轮超出 587.78 px，前插后切回偏移 320.125 px，跟随切回锚点不可见），修复后同组 `wp6-host-view-after1.log` 双核 6/6，位置偏移容差 1 px。两个新单元、类型和专项 ESLint 通过。原生首屏复核 47.2 ms |
| VI-019 | 已有会话点击模型或权限菜单触发额外列表请求，错误共享驱动探测结果的风险。D-04 要求沿用会话能力 | `wp6-model-red1.log` 四例均多发 `session_list`，`6c0e1f70` 去除菜单探测与跨会话探测标记。首轮 19/20 中 WebKit 等待弹层超时，统一按原 15 秒就绪窗口复核 `wp6-no-probe-verify2.log` 20/20。新建仍按需读驱动目录，不移植 R-01 |
| VI-020 | 协议已有 `optionDescriptors`，原 Vue 未提供声明驱动的会话及单轮选项。`wp6-opts-red-ui1.log` 和 `wp6-options-red1.log` 分别复现缺少控件和未核对声明 | `6812505f` 仅 Vue，按操作与当前主体区分观测和选择。`wp6-opt-keys-red.log` 还原一项变动后重选被另一项的旧声明阻塞，改为逐键核对。内置驱动未声明时不添加选择，不为验证扩展下行能力 |
| VI-021 | V04 同条件 390×600 窄窗在 `77b8441e` 复测仍有 3 项原始失败。停止跟随后最新浮条占 40 px，原点击中心 472.75 超出可读底边 457。WebKit 未裁剪几何有 1212 平方像素相交 | 见下方 77b8441e 报告。裁剪后相交为 0，滚动目标到可视区后的悬停与点击独立记录，不能替换原始失败。后续收紧首滚命中、半个按钮的安全距离与原始未裁剪判据，`5d72d325` 按原动作在两核均通过，见下方 VI-021。保留此前失败 |
| VI-022 | `wp6-Config-1.log` 在两进程、8 轮之后首次请求号断言失败。临时原始帧按约清除，未能复原序列，原因待查 | 保留连续性、唯一性、顺序、类型和逐帧校验，补两组纯数字序号。`wp6-Config-{2,3}.log` 两次通过。首轮原因不明，留独立验证核对 |
| VI-023 | Gitleaks 8.30.1 将合成用量行的 `itemKey` 当作通用 API 密钥。迁入提交 `fb30c0c7` 对应 `vue-density-contract.test.ts` 第 265 行，`fc0232cf` 中同一行和断言完全相同，后续移至第 289 行。该常量仅构造 `turn_usage` 测试行并核对其不出现在四档展示，无身份或授权用途 | `wp6-f4-scan-{delta,all,class,file,file2}.log`。替换为直接表达行用途的测试标识，保留全部断言，文件复查 0 告警，`wp6-f4-density.log` 6/6。既往 20 项之外，本次提交历史仍新增 1 项告警，增量历史与全历史均失败。未改规则、白名单或历史，须另按 BR-07 核验，当前文件结果不抵扣历史扫描 |
| VI-024 | `wp6-final-web1-full.log` 的 VSMS-007 宽窄两窗、两内核共 4 项失败。`77b8441e` 使快照先显示末轮，旧测试取了视区外第 10 条的坐标。`wp6-sms007-diagnose.log` 记录点击事件触发前浏览器自动把滚动量从 616 或 1453 改为 0 | 补真实滚轮和按钮、首尾条目可见性检查，在第 10 条可见后再按原有 2 px 限制测量前插。`wp6-sms007-verify1.log` 4/4，`wp6-sms007-verify2.log` 管理整组 14/14，类型和 ESLint 通过。没有改变阅读组件、跳过样本或放大容差 |
| VI-025 | `wp6-Lifecycle-2.log` 最小化后 `MainWindowHandle` 重新枚举到另一句柄，错误清理未能有序完成，已核实本次测试无残留进程 | `wp6-Lifecycle-3.log` 绑定原进程对象、进程号、窗口句柄与创建线程，离屏时只读原窗口状态。最小化时 `mainMatch=False`，原窗口 `IsIconic=True`，自动化身份仍完全一致。恢复后再次严查主窗口及位置，失败也先按原身份恢复窗口。真实三键和有序退出通过，仅改测试 |
| VI-026 | 无登录的 Codex CLI 0.172.0 在共享能力探针 `real_capability_cache_matrix` 未取得有效模型列表，退出 101。不能证明真实缓存隔离通过 | `wp6-real1-real_capability_cache_matrix.json`，首次未存失败阶段，`wp6-real2-real_capability_cache_matrix.json` 仅提取固定错误类别，定位至 `missing negotiated capabilities`。在缓存计数前即返回，不据此推断缓存有错。保留受控对照，待隔离授权环境补验，不读取用户配置、注入模型或额外预热 |
| VI-027 | `wp6-soak1.log` 完成后外层摘录命令的正则转义错误，外层退出 1，未保留内部 pwsh 退出码 | 重新只读解析原始日志，4 个通过、两核各 31 点、WebKit 31 个进程样本齐全，无测试脚本异常。保留原始测试和外层返回值，`wp8-seat-soak1-rc.json` 在阅读区修订后独立保存内部退出码 0，详见下方。集成验收仍由 tester 另执行 |
| VI-028 | 双窗队列脚本过早定位，还假设草稿未被接纳时仍显示停止。实际满队时已有草稿应保留，排队入口禁用。首次未核准服务端拒绝的提示 | `wp6-SharedQueue-{1,2,3}.log`。按实际队满返回和现有提示核对。第四次检查败方有“提交提示词失败”、未清空草稿、排队不可用，胜方停止后两端三项均未派发，回填仅在编辑器为空时可用。无产品改动 |
| VI-029 | `wp6-SharedQuestions-1.log` 的离线检查将展示库主域假定为 null，实际主域列写空字符串 | 保留内层可空来源和行级精确值分别校验。第二次通过，双端选项、主域、后续审批取消和原生答复一致 |
| VI-030 | `wp6-SharedChild-{1,2}.log` 中重开主域的窗口初始没有子域待办，测试误假设自动读取折叠子页 | 见[按需读取规则](../../../docs/architecture/frontend/state.md#L100)。第三次由用户动作展开子代理后验证，两个主画布均可操作，详情无独立裁决。随后收紧到两个详情都必须查到只读待审批的实际内容。未加入预取 |
| VI-031 | `wp6-ExternalPreview-1.log` 假设退出外部预览后恢复前一次会话，现有浏览动作已明确清空选择 | 离线确认只有原对照会话。返回列表后显式点击原会话，`wp6-ExternalPreview-2.log` 单次初始输入、两页、一次预览、零恢复、零新登记。无产品改动 |
| VI-032 | 仅登记外部会话成功仍停在预览。`wp6-ExternalRegister-{1,2}.log` 两份不同构建的 Windows 候选均复现。运行代际和列表相符，尚无持久消息，客户端把回执代际当作已写入的快照 | `wp6-vext-probe1.log` 的同宿主对照。指定代际读取主历史和子表均被拒绝，按实际历史读取均为空、无代际。仅登记改用按实际历史初始化，在真实空快照及匹配回执和列表下不带游标跟随。带消息接管仍强制代际。拒绝迟到、异代和不完整结果。`8ab6e363` 实包原失败与两种对照通过，见下方验证 |
| VI-033 | `wp6-vext-e2e1.log` 62 项中 61 项通过。WebKit 1280 的 VEXT-002 在附件暂存后未在 5 秒内看到补充正文提示，失败快照中提示、附件和禁用的接管按钮已出现。未能定位首次等待超时的具体原因 | `wp6-vext-exit2.log` 同一断言单进程三次均通过，`wp6-vext-exit3.log` 原两进程下 VEXT-001 与 002 两种宽度 4/4，退出后释放一次且未创建会话。保留首轮失败，未改变产品、时限和断言，独立验收另查 |
| VI-034 | 九轮释放后的线程身份波动，`wp6-cycles1.log` 严格检查退出 1。后端基线已记录同类 HINTG-Q02（BR-06），本次不能排除改动影响 | 核对逐轮线程数量、身份替换及锁证据，未见六条共享线程更换或逐轮单向增长。不以复用运行时解释代替标准。保留原测试交资源专项，未扩大优化范围 |
| VI-035 | `wp7-host-vue-r1-b.log` 在合用 Windows 编译目录时前三项超时，已中止。全工作区和单独编译生成了两套带哈希的模拟驱动，测试宿主按时间选取的驱动与 Cargo 单独编译回执不符，启动断言在发出工作区信息前退出 101 | `lead-r1-fixed/mock-probe.json` 中相同二进制独占目录启动为 0。只复用原回执选定且摘要一致的一对程序，`wp7-host-*-r1-c.log` 46+8+4 均通过。后续给宿主回归分配专用构建目录，不改产品或断言。终止后核对并回收本次遗留 Vite 进程与 4186 端口 |
| VI-036 | Linux 交叉构建沿用通用检查的 `link.exe` 名称时，Rust 将 `--as-needed` 直接传给 clang，未链接成程序。后续镜像组装误用失败轮的清单名，也未启动 | 切回已验证的同摘要 `linux-gcc.exe`，`wp8-guest-r1new-elf2.log` 成功。引用实际的 `elf2.json` 清单，验证内核、运行时、脚本与程序摘要，`wp8-guest-r1new-run.log` 的三个旁路用例通过。只改工作树外的试验配置 |

本轮 Rust 产品修改限 EX-02 与 EX-04。EX-04 仅改变临时租约的接入、传递和展示库写线程处理。Tauri 壳、公开协议、Rust 工作区配置、数据库结构、权限与驱动行为保持原样。原生程序使用真实候选构建，默认入口不变。

### EX-01 Windows 测试包选择候选（实施前记录）

- **现象与根因**　`node testing/ci/windows/package.mjs build --vue-candidate` 退出 1，`ERR_PARSE_ARGS_UNKNOWN_OPTION`（`wp6-opt-in-before.log`）。`build-pair.mjs` 从干净提交另行导出，先造两个节点，再强制运行 `build:web`。`verify-pair.mjs` 唯一读入 `dist/web`。`toolEnvironment` 有意排除外部 Tauri 构建参数，已有候选可执行文件无法用这套链条组包核验。
- **为何需要例外**　Vue 客户端无法决定组包选用哪套内嵌资源。覆盖默认目录、修改默认 Tauri 配置会提前切换。使用现成二进制或人工交换资源会断开源码与制品证明。直接跳过候选包无法覆盖 IVS-013 至 016 的适用部分。
- **限定范围**　只改 `testing/ci/windows` 中的构建、验包与相应验证资产，补指南。显式选择时构建独立的 `dist/vue-candidate`，只给桌面这次 Cargo 调用指定该目录。打上候选标记并在回读中核对标记、源码、资源及嵌入路径。未指定时沿用旧生产和原有输入检验。保持原锁、编译特性、MSI 产品身份、安装表、保护措施、文件与默认命令不变。
- **兼容性与风险**　主要风险为错认入口、旧制品不兼容、误将候选当作正式包。同版本应各用独立输出与可信摘要，核验命令拒绝混用。候选仅在本地验证，不能装入现有用户环境或发布。
- **验证及回退**　加入正反例。分别验证默认及候选的两次独立构建、可信摘要回读、反向拒绝，保留已有负例及命令。核查普通二进制、运行交互与受限实装条件。回退可停止选择候选并重新构建普通版，或对独立变更建立反向提交，保留全部旧制品和测试数据。
- **自测**　候选开关、错验、嵌入依赖和混入资源的五组 Node 回归通过（`wp6-pack-optin-tests.log`）。另核对 `wp6-candidate2.json` 对应的 release 桌面 Cargo 依赖清单确实内嵌六件候选资产（`wp6-current-assets.json`）。待同提交双构建及真实回读，未安装。

### EX-02 重启后同一会话的新审批复用旧编号（实施前记录）

- **现象与复现**　`11dff9dc` 对应网页的发布候选，Rust 与 `d194c78e` 相同。`vue-upgrade.ps1 -Mode Approval` 下真实桌面、节点和受控 Codex 连做三次审批通过。`-Mode RestartApproval` 前两次相同，停掉节点和驱动再打开同一会话，第三次选择允许后等不到裁决完成。两次关停后分别以只读方式核对双库，三次请求均已到达。三张卡的编号按首次出现排号，连续时为 0、1、2，审计三行，重启时为 0、1、0，审计仍为前两行。见 `wp6-{Approval,RestartApproval}-1.log` 与 `wp6-ap-{regular,restart}-1.json`。
- **根因**　`auriga-harness-runtime` 中 [Codex](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs) 和 [ACP](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/approvals.rs) 为审批分配从 1 开始的进程内序号。恢复原生线程不会恢复此计数。[控制存储](../../../crates/control-store/src/lib.rs) 必须拒绝同一会话、同一审批的重复审计。Codex 已实测，ACP 同构，另补验证。与用户点击次数或 Vue 行键无关。
- **客户端边界与取舍**　审批编号由驱动适配层分配，客户端只能按卡片原值回传。改请求号或重试无法令同一编号变成新审批。禁止删审计、放宽防重复约束或另建会话。引入持久序列、改变协议、把标识生成迁到上层均超出必要范围。
- **最小范围**　仅在 `auriga-harness-runtime` 现有反向请求公共模块和两轨分配点使用现有 `auriga-platform` 系统随机源区分新旧审批，保留轨道前缀、局部序号及原生选项，取不到随机值按现行不可交付路径取消。只处理审批编号。补内部回归，重跑同根停止再开。无新依赖、表结构、审计写法、授权模型、公开字段、Prompt、Harness API 或启动参数变化。
- **兼容与风险**　编号原为不透明字符串，旧卡与旧审计原样保留。新编号较长，须验证契约、原样回传、反向路由、撤销及存储。核对普通路径无额外命令和配置。极低概率重复仍按原审计规则拒绝。验证含模拟同序号、两轨原生适配、审批与同会话重启、治理门禁和工作区回归。回退以独立提交做反向提交并重建匹配节点，保留双库，新产生的编号仍能读取，旧问题会恢复。
- **自测**　`wp6-id-red.log` 原逻辑复用进程初始序号断言失败。修复后 `wp6-id-{green,clippy,governance,node,native}.log` 分别为运行时库 172/172、Clippy 零告警、两套门禁 18+19、审批单测 5 和节点端到端 3 通过。重建 Windows 发布模式（`wp6-candidate2.json`），`wp6-RestartApproval-2.log` 原路径重测完成。同一会话三卡编号序为 0、1、2，三行审计，原线程恢复、原生选项与三次发送核对通过，见 `wp6-ap-restart-2.json`。非真实收费服务，ACP 重启及三平台独立验证另列。

### EX-03 仅补节点集成测试（实施前记录）

- **证据与根因**　IVW-017 要求在两图已认领且登记失败时核对重开前后的记录。既有 [DBND-007](../align-driver-binding-capabilities/plan.md#L422) 的登记失败实验主要保留于隔离导出，原测试集合未含完整的两条既有会话路径。IVW-018 的 [DREG-005](../../../crates/node/tests/driver_model_permission_switch/bindings/owner.rs) 记录两种结局，已存放的新图与文件同时消失也能通过一致性断言。按原样重跑，分别记录测试退出码与业务预期。
- **边界与替代**　前端只能观察命令结果，不能确定存储提交点、特殊调度先后或驱动实收次数。只引用旧实验不构成本版证据。禁用生产故障开关及公开新增读口。只允许在 `crates/node/tests/driver_model_permission_switch/bindings` 复用已有测试设施追加断言和独立观察场景。不改 `src`、SQL 结构、包、特性、授权或原断言。无法通过现有设施观测的组保留未验，不用模拟结局补全。
- **风险及回退**　影响仅限测试时间和测试夹具，使用独立合成根、定向低并行命令、格式与 Clippy，回归原测试。保留不符合业务预期的独立记录，不能让既有问题在报告中消失。必要时单独反向提交测试补充，不涉及产品数据与程序回退。

验证结果见 `wp6-lease-{3,fmt,clippy1,web1}.log`。完整命令按 `cargo test --locked -p auriga-node --test driver_model_permission_switch -- ivw_017_ dbnd_007_ hintg_008_owner_eof_precedes_reconnect_after_cleanup dreg_005_reconnecting_before_cleanup_returns_is_separate --test-threads=1 --nocapture` 筛选，其中本轮 DBND-007 定向执行四组。两项新增测试覆盖两类已有会话认领前拒绝、认领后登记失败、成功与回执丢失、首次登记失败及队列对照。认领后登记失败两组重开仍各保留两项正式引用，均零实发、零新增消息。首次登记执行补偿，队列保留已接纳记录与取消。含原回归共 8/8、格式与定向 Clippy 通过。两条客户端路径各补五个双图片断言，含文本对照共 40/40。IVW-018 单独判失败，见 VI-015。

### EX-04 同主体重连误删临时附件（BR-02，实施前记录）

- **授权与复现**　用户在 2026-12-16 追加授权，仅处理本缺陷及其直接同源路径。`46d1d668` 保存的原裁决由此取代。`wp6-lease-3.log` 中 DREG-005 已在旧通道未退出、清理仍排队时完成新暂存。放行后行和文件同时消失。旧测试只核对两者一致。先把新图存活、可认领、只交付一次和重开保留改为硬断言，以未修的实现重跑保留失败。
- **根因**　`3be20591` 的 `ingress/session.rs` 最后注销仅交出 `client_id`，`app/workspace.rs` 在阻塞线程池排队，`transcript-store/src/store.rs` 到单写线程实际执行时才按该主体搜索和删除全部临时项。内存端口也按主体扫描。登记晚于欢迎帧，授权二次复核失败还丢弃最后注销结果。旁路在读正文后才暂存，命令可在断开后继续。单独修复批删不足以隔离迟到上传、显式释放与认领。
- **替代与边界**　客户端看不到旧写入任务和事务提交点，同一主体可有多个独立调用方。等待 EOF、固定等待、补传或重发不能覆盖所有入口。二次查活跃数会漏收且仍有时序窗口，按时间戳无法处理同毫秒、时钟回拨和迟到写。禁止以关闭清理、改变身份字段、全局排队或更改 SQL 结构规避问题。
- **最小范围**　按 [设计](design.md#同主体重连时的临时附件交接)，仅 `crates/node` 的接入、应用、临时附件端口和相关认领上下文、`crates/transcript-store` 的写入与清理及二者测试。现有原始身份、信任账本、首帧准入、协议及生成物、双库结构、权限、运行时进程、驱动参数和缓存不变。不改 Vue 重连时机或 Tauri。
- **风险与验证**　登记和锁顺序、滞后操作混用新旧租约、旧行兼容、重复释放、内存滞留、原子提交和宿主停机是主要风险。用 IVW-018 及 IVL-001 至 005核对实际交叠、反向顺序与重开，用 SESS-010、TRNS-007、DAEM-009、DBND-007、HINTG-008/015、DREG-005、IVW-017、远程预检、本机旁路和停机回归覆盖直接上下游。格式、Clippy、受影响编译、相关单元与集成测试、依赖边界、普通双进程和候选制品按修后版本验证。沿用未受影响的既有前端自测。
- **回退**　独立提交修复。需要回退时用反向提交重建同版程序对，保留正式和临时数据、协议、原目录与所有证据。无需数据库迁移。回退即恢复 VI-015 阻断，不能依靠补发弥补附件丢失。

**实施与复核**　按 `89702aa0` 已复审的方案完成。试验失败、修复后节点和展示库回归、命令及未验边界见下方 EX-04 证据。测试屏障和测试授权认领入口仅在测试构建可用。没有数据库迁移，`owner_client_id` 仍为真实核验主体。新旧组沿用原幂等键，客户端不改接线。正式候选和独立验收结果继续单列。

### EX-05 仅补 IVL-003 的 HTTPS 重配对回归（实施前记录）

- **原因与证据**　SQA-R1-05 在 `974407c2` 发现远程测试覆盖了撤权、通知身份、最后断连和控制连接重新配对，未验证同一设备换发授权时在途正文能否落库。独立测试者在 2224 个原对象逐一核对的隔离导出，仅增加测试入口，`tester-r1-974407c2/br02-https-wire.log` 精确命中 1 项通过，13 项过滤。补证显示原后端能拒绝旧请求，未见该路径的产品回归。
- **根因与替代**　原用例未把 HTTPS 读正文前的授权和提交前再次核验分开断言。Vue 无法确定服务端读取时点、信任记录和写库结果。复用普通断连、仅撤权或客户端模拟都不能证明已重新获权的同一主体仍能区分两次授权。只保留隔离导出的外部脚本又不能随仓回归。
- **范围与风险**　仅限 `crates/node/tests/m4_remote_gateway_and_tls` 一组集成测试，使用现有合成设备、临时目录和回环入口。复用原始请求与存储夹具。不改 Rust 产品源码、特性、依赖、协议、权限、驱动或真实配对。主要风险是测试超时和资源残留，沿用有界等待与主动停机。
- **验证与回退**　先核旧授权已获准接收，再在正文提交前重新配对。断言旧请求被拒、无正文回显、不新增行、文件或引用，新授权按原主链实收，逐件核对归属和唯一正式引用。单独运行新增项及原节点远程集成组，复核格式与静态检查。只反向提交本次测试可回退，不涉及产品或数据迁移。

### EX-06 普通窗口热附着计时（实施前记录）

- **现象与复现**　IVS-009、NPKG-007 要求普通窗口热附着逐轮核对 300 ms。`wp6-window-{legacy,vue}-1.jsonl` 的活节点组各 5 个窗口均实测交互，`wp7-ex06-red.json` 明确握手值共 0/10。原独立验收也保留该缺项。普通窗口首屏、控件可用、用户操作、握手各有独立时钟。
- **根因与替代**　`auri_desktop.rs` 已在初次 `connect_or_spawn` 返回后保存从 `boot_t0` 起算的 `attach_handshake_ms`，只在自动退出分支输出。值产生在 WebView 构建前，普通页面启动快照没有这个字段。Vue、浏览器和窗口观察只能得到上界。修改客户端协议、加启动参数、开调试端口均无必要。自动退出窗口、额外构建和其他进程的测量无法证明同一普通窗口实际值。BR-02 的登记先于 Welcome，须核对修后的实际时间。
- **最小范围**　按 D-13 和原整合方案的必要例外条款，在 Tauri 入口 `run_desktop_shell` 的事件循环正常返回后仅为普通窗口增加一条现有 `tracing` 的 DEBUG 记录，包含进程号和已有毫秒值。默认级别不输出。测试脚本仅在已验证活节点的热组对该桌面子进程选择此日志目标，不更改节点、下行程序或全局环境。不涉及后端服务、握手顺序、权限、协议、数据库、依赖、包行为或性能优化。
- **风险与验证**　保留默认与冒烟行为。两入口按隔离根、进程与创建时间核实本轮新增行，缺失、错位、重复、截断和非法值均不得放行，不摘录其他日志内容。原始轮值和阈值分开留存，超限不冒充通过。复核日志过滤、退出、命令、Rust 格式及静态门禁、三平台适用编译、两组制品、实窗和回退。冻结版本按原脚本保留未测项，禁止逆填。
- **回退**　反向提交本次独立诊断及其测试，重建对应成对程序，保留旧版和日志。计时点、数据、授权和运行时处理不变，恢复 VI-017 缺项。

### EX-07 仅补连接池及远端实收的集成测试（实施前记录）

- **缺口**　D-13 要求 IVS-005 与 IVS-012 在受控设备上独立核对。`0c9f4ec5` 的 `m4_desktop_multinode_and_remote_mode.rs` 中 DESK-012 在撤销、断开后只检查整件的 403、503。DESK-013 只检查 C1 迟到退订在池内返回错误。DCN-009 覆盖重放，不统计用户正常退订与另一健康连接的实际下行。原 R1 的 `rust-full.log` 有命中，不能推出下一段或同号订阅的结果。
- **原因与替代**　浏览器替身只能观察桥边界，独立设备本人配对也无法稳定精确安排旧代迟到。复用原生层既有受控 TLS 对端、测试宿主及其现行授权入口。按分层实收核对同一资源的下一段、不同节点的归属、迟到清理、有效新订阅和正常关闭。不得绕过窗口、签发授权或在客户端补发。
- **范围与风险**　仅在 `auriga-desktop` 测试目标内补验，必要时拆出同目录测试子模块。复用已登记测试身份和回环临时节点，不改桌面壳生产代码、Rust 后端、协议、依赖、权限、数据或打包。用有界同步信号控制时序，避免过时回复、零命中、并行端口冲突或把受控对端当实机。
- **验证与回退**　核对格式、全特性检查和 Clippy、原生连接池原组和新增组、相关节点网关及客户端回归。按受影响范围复核两平台交叉检查。保留原用例、加密链路与真实设备各自的限制。反向提交独立测试即可回退，无运行时或数据迁移。

### EX-08 独立测试工具演练合成副本恢复（入库前记录）

- **缺口**　IVS-016 的同根版本往返已能导出、校验和重开，`vue-upgrade.ps1` 未把封包恢复到全新副本并原样比较。普通命令的恢复有本人终端确认，不能脚本代输。演练不得操作真实目录或把控制备份当作整套数据。开发侧临时实验见 `wp9-restore-pre1.log`，该两组无附件。
- **方法与范围**　在 `testing/suites/desktop-workbench` 下单独保存 Windows 测试程序及脚本。只有本次通过的合成根、已核实程序及现有 `auriga-node/test-support` 才能使用。测试库用内存输入执行恢复，新旧发行 CLI 只负责离线备份和校验。外置文件、展示库与偏好分别对照，不将权限、密钥或真实用户文件拷入。无产品构建入口、工作区或后端变更。
- **替代、风险与验证**　单验清单不证明能恢复。复用现有私有目录与制品校验，锁住已关闭的源根，拒绝重定向、旧目标、错摘要和非测试输入。检查恢复前后的控制与展示库、身份轮换、回执失效、正式附件原字节和分段，另验来源未变。保护普通恢复的本人与终端要求，实装另测。删除本次独立测试提交的改动即可回退，不需要回滚源数据。

### EX-09 仅补受控加密链路的文件及工具回归（实施前记录）

- **缺口**　IVW-023。`tsref_007_two_hosts_signed_recovery` 对远端真实文件只读首 256 字节后撤权，`daem_033_workbench_full_stack_multinode_workbench_closed_loops` 分段限本机。EX-07 可验证下一段拒绝，没有验证远程两侧完整续读和实际工具文本中的显式资源。`mock_acp_harness` 的现成长工具输出走历史详情，不能据此推断通过工具链接取件。
- **原因及替代**　浏览器桩、只读压缩原文或只上传同名件都无法证明受控驱动发出的工具链接在本次配对主体下可读。经测试宿主正常审批，在现有原生池测试中选择两侧均大于 256 KiB 的 Git 文件。再以同一获准客户暂存合成文本，使用现有测试驱动的独立显式测试分支回送对应的工具链接，按实收引用验证 64 KiB 分段和跨段字符。不得把内部压缩编号发布给客户端。
- **范围及风险**　仅新增 `auriga-desktop` 测试资产、必要时在 `crates/node/tests/mock_acp_harness.rs` 增加固定合成输入对应的独立返回，不改产品、Harness 进程或提示、协议、权限、打包和数据库。不得从真实数据或配置生成内容。核对原模拟驱动未指定该场景时行为不变。
- **验证与回退**　运行新增测试、原生组、受控驱动相关回归、格式与静态检查。分列原生受控链路、页面、真实授权及物理设备结果。按独立测试提交反向恢复，无数据迁移。

## Handoff

- 本地 `codex/integrate-vue-workbench`，工作树 `C:\Users\jack\.codex\worktrees\integrate-vue-workbench\Auriga`。进度以本节、[任务](tasks.md)与 Git 历史共同恢复。原工作树原样保留。详细运行记录在本机 `testing/runs/integrate-vue-workbench/`，制品隔离目录 `D:\auri-vi-20261216`。不在仓库保存原始请求、凭据或会话数据。
- 2026-12-16 核对本地与 origin 同名尖端一致，整合分支起点为后端 `d194c78e0c7833b77e5f92d00fa525caafc313b5`，Vue `fc0232cf11edccd4426a8fdd8d88170558a67bb4`，main `8e94db301fe05ffe6d02cb93ca17340f08b22fa1`。两功能分支共同基点 `d8839e46aae7a6dce413f770f66662cb1737d25e`。Vue 从旧记录 `09eeef4e` 至采用版本只更新索引和三份准备资料。六份原始准备资料可在 Vue 上述提交的 `docs/plans/frontend-integration-prep/` 追溯。
- **当前恢复点**　D-13 已确认。`05022782` 补入真实 HTTPS 迟到上传回归。`96b8ae1b`、`cd8bba22`、`32e1fab1`、`18b4ae3b` 修复 R1 的前端问题。以上 R1 修复未改后端、桌面壳及公开合同。`0c9f4ec5` 单独加入 EX-06 桌面诊断，`95fa0eb2`、`c29c132c`、`74534fd7`、`b7c3a17f` 为新增的实窗、连接池及副本测试。`wp9-pair-a-c29c132c` 的产品归属已作废，用 `wp9-pair-b-c29c132c` 取代。原轮次结论及修前证据见下。`d1256f45` 的验收调整已通过两位独立审查者的编码前复核。按 6.10 继续实窗、受控下行、基线对比及受影响的回归，再交原轮复核与独立复审。保留旧生产，不推送。
- 原范围编码前门禁已通过（`fa127a96`、`bca00730` 的 `pre-fix-snapshot-*.log` 和 `pre-r2-*.log`）。WP3/4 已完成首轮适配及单元验证，WP5 已进行视觉与双内核专项对照，WP6 已验证 Windows 候选和独立进程。R-02 交叠与连续传输验证完成，尚无原生修改依据。Windows 全量 Rust 回归通过。VI-024 后两入口回归均通过。2026-12-17 本地时间已完成前端长测取样。WP8 增量编码前门禁已通过，已收紧 DREG-005 复现故障并实施 EX-04。节点、写线程、受控驱动与重开回归通过。`48c5aefa` 后旧上传回执与新草稿、Windows 候选重连上传的开发验证通过。`1407b066` 的默认和候选 MSI 各两套已从干净提交构建并按独立摘要回读。受控实测补齐空宿主与双窗竞争，`8ab6e363` 修复外部仅登记（VI-032），实际解包及无头回归通过。`5d72d325` 已按原动作验证 VI-021，完成受影响的节点、阅读区与候选包开发复核。`974407c2` 的 WP7 独立验收和两视角 R1 均未放行。`tester-r1-974407c2/index.md` 及下表为首轮独立证据。按 `tasks.md` 6.4 至 6.9 补入回归并修复候选，先走原轮次复核，再单次 R2。保留 SolidJS，不归档。恢复时先对照 `git status --short`、`git log --oneline d194c78e..HEAD`、门禁和本地日志，避免重复迁入。

| 批次 | 范围与状态 | 本地提交与证据 | 后端变化及原因 |
| --- | --- | --- | --- |
| 0 | 基线已核对，编码前两轮通过 | `3de3d9b3` 定向吸收 #594，`394bff9c` 规划与用例，`e28ae70f` 保存通过的编码前复审和基线自测 | 无，仅主干验收规则、文档和检查 |
| 1 | 迁入完成，三种构建均已复验 | `fb30c0c7`，见 VI-010 | 无，旧壳仍使用 dist/web |
| 2 | 索引与协议已接入，已核对同条件性能 | `1276e28c` 内核与隔离，`77b8441e` 阅读位置，`ec704cff` 前插回归，`d0965fdf`、`wp3-rows2.log` 同名行窗口、待办与协作区六项 | 无，共享 TypeScript 客户端适配 |
| 3 | 恢复与编辑已接入，Windows 已验受控主链和重连，真实驱动只做不推理的探测 | `99b0850c`、`fa739884`、`02297e9e`、`3cbdb200`、`6c0e1f70`、`6812505f` | `3a538731` EX-02，跨进程审批序号重复，R-01 不移植，R-02 取证后未改原生 |
| 4 | 已接入清单、远端首选与窄窗修复，双内核开发回归通过，待独立验收 | `777aa753`、`932b1bb0`、`11dff9dc`、`9b17d3d4`、`1ac904f6`，VI-006 至 009 双核专项复核通过 | 无，Vue 与验证资产 |
| 5 | 候选开发完成，Windows 二进制、回退与生命周期已实测。待独立复核，发布实装及真机证据另列 | `wp6-candidate4.json`，`898e219c` 候选打包入口，`46d1d668` 附件测试与原裁决记录，`48c5aefa` 见 EX-04，`1407b066` 粘贴和草稿反例，`8ab6e363` 实包仅登记通过，`5d72d325` 复核 VI-021 及受影响回归 | EX-01 仅打包显式选项，EX-03 仅节点测试。EX-04 修复最后注销时未按组区分的旧临时附件清理，保留原授权与正式引用 |
| 6 | 已清点，未切换。VI-015 本机原测已实证，待 D-13 同版复核。另列发布真机、实装、历史指标与真实授权 | `wp6-cut-03.json` 完成清退前清点，补充原七个未单列的用例，未清退 | 无 |

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| T1-01 | tech Tech/Sec R1 | major | pre-code 394bff9c | 远程桥缺少收发快照的连接代次校验与迟到帧反例 | fa127a96 | closed | tech 核对双向代次、缺参与跨换连同号正反例（IVS-012、VPRD-003） |
| T1-02 | tech Tech/Sec R1 | major | pre-code 394bff9c | 原生空描述符无法证明扩展键的正向实收，须分层验收 | fa127a96 | closed | tech 核对声明驱动实收、内置两轨拒绝及真实回合分列（IVW-012 至 015） |
| T1-03 | tech Tech/Sec R1 | minor | pre-code 394bff9c | 普通设置与按需探测须分开，区分冷、热与已有会话 | fa127a96 | closed | tech 核对冷态单飞、零建会话、热缓存与无回填（VDRV-001） |
| Q1-01 | specqa Spec/QA R1 | major | pre-code 394bff9c | 同域同键不同锚不得合并，索引、视图、详情与编辑须对照 | fa127a96 | closed | specqa 核对双锚读写通知、主子行与详情编辑定位（CTI、VMSG） |
| Q1-02 | specqa Spec/QA R1 | major | pre-code 394bff9c | 与 T1-02 同因，声明能力的测试驱动与原生拒绝须分别取证 | fa127a96 | closed | specqa 核对 IVW-012 至 015 与两轨空描述符、绑定测试 |
| Q1-03 | specqa Spec/QA R1 | major | pre-code 394bff9c | 中位数不能代替逐轮无头管理状态、首个可交互与热附着 | fa127a96 | closed | specqa 核对 IVS-008、009 原中位数与逐轮门槛并存 |
| Q1-04 | specqa Spec/QA R1 | minor | pre-code 394bff9c | 需以相同条件留存 Vue 原版视觉对照 | fa127a96 | closed | specqa 核对 VPRD-002 同条件双内核视觉与三个遮挡反例 |
| Q1-05 | specqa Spec/QA R1 | minor | pre-code 394bff9c | 与 T1-03 同因，显式目录读取允许按需探测 | fa127a96 | closed | specqa 核对普通偏好零探测及显式目录冷、热路径 |
| Q1-06 | specqa Spec/QA R1 | major | pre-code 394bff9c | 正文引用可能仅预览，复制和已取消队列回填须完整取回并保护期间新输入 | fa127a96 | closed | specqa 核对 VMSG-001、VCTX-004、IVW-016 完整原文及期间新稿保护 |
| BRT-01 | tech Tech/Sec R1 | major | pre-code 0f0ce2c7 | 旧上传通过前置检查后尚在排队，可能等旧清理后才写入 | `b6690172` | closed | tech 复核写线程及内存写入点检查和 IVL-003 排队反例，含同标识新图单次交付 |
| BRT-02 | tech Tech/Sec R1 | minor | pre-code 0f0ce2c7 | 复核和首帧发布间的撤权可能使结束在欢迎之前 | `b6690172` | closed | tech 复核登记锁内首帧定序与 IVL-001 撤权及重配对的通道直读、唯一注销 |
| BRQ-01 | specqa Spec/QA R1 | major | pre-code 0f0ce2c7 | 缺同请求号跨组在途合并与回执重放控制组 | `b6690172` | closed | specqa 按 domain/ops.rs 复核 IVL-004 在途合并、重复回执及同号异参拒绝 |
| BRQ-02 | specqa Spec/QA R1 | major | pre-code 0f0ce2c7 | 重开无标记临时项缺首组无上传归零及次组隔离 | `b6690172` | closed | specqa 复核 IVL-005 首组接手、封存及倒序清理，保护新组、异主体与正式引用 |
| BRQ-03 | specqa Spec/QA R1 | minor | pre-code 0f0ce2c7 | 两道规格审查未列 BR-02 的安全视角 | `b6690172` | closed | specqa 复核两道规格门禁的 [Lens-Security] 绑定 |
| SQA-R1-01 | spec_gate Spec/QA R1 | major | 974407c2 | 写入缺口和轮内分片并存时，主历史读下一段误判首尾接缝，子域同样须核对。VSMS-004/005、VAGT-001、IVW-008。 9 例中 2 个无缺口对照通过、7 例失败。主子缺口后段不完整，双位置以无效令牌取代轮游标，主缺口子页 0 请求。普通完整轮和固定恢复分开判断。 | 32e1fab1 | open | 主倒序、子正序合法缺口拆轮及首段、续段错误接缝验证。读到所有可用段，明确缺口，不写入、不订阅、不推进游标。 tester-r1-974407c2/history.r1.test.ts、gap-main.log |
| T7-01 | tech_gate Tech/Sec R1 | major | 974407c2 | 普通跨页轮结束时两字段均有效，继续翻页优先使用已过期 continuation 而忽略完轮游标。VSMS-004、VAGT-001。 9 例中 2 个无缺口对照通过、7 例失败。主子缺口后段不完整，双位置以无效令牌取代轮游标，主缺口子页 0 请求。普通完整轮和固定恢复分开判断。 | 32e1fab1 | open | 只在普通完整轮边界使用 cursorTurn，轮内使用 continuation，固定恢复的请求保持不变，验证主子双字段与过期或压力。 tester-r1-974407c2/history.r1.test.ts、gap-main.log |
| SQA-R1-02 | spec_gate Spec/QA R1 | major | 974407c2 | G1 补齐已退订，G2 摘要早于旧页的恢复答复。更新行时中断继续跟随，清除选区，新代未重建且无错误提示。IVW-009。 正常换代和零轮通过。滞后补齐中摘要先至，旧页成功或令牌失效均丢选区。冲突空历史 5 组均误派发 1 次，模拟回执后无稿，无真实写入。 | 32e1fab1 | open | 模拟恢复页或 history_restart_required 迟到，切换次序，保留选区，有界重建 G2，按新游标只接收一次有效事件，提示失败可重读，不干扰其他订阅，不重播写入。 tester-r1-974407c2/{reset-issue.log,reset.r1.test.ts,zero.r1.test.ts,resets.config.mjs} |
| T7-02 | tech_gate Tech/Sec R1 | major | 974407c2 | 零轮回退后空主页与非零持久水位、边界或非空子表冲突时，仍可能继续发送。IVW-010、VMSG-003。 正常换代和零轮通过。滞后补齐中摘要先至，旧页成功或令牌失效均丢选区。冲突空历史 5 组均误派发 1 次，模拟回执后无稿，无真实写入。 | 32e1fab1 | open | 受控回退到零核对空页、零边界和水位、订阅前后可信空子表。冲突保稿、零派发，正常和非零不变。 tester-r1-974407c2/{reset-issue.log,reset.r1.test.ts,zero.r1.test.ts,resets.config.mjs} |
| T7-03 | tech_gate Tech/Sec R1 | minor | 974407c2 | IVS-010。挂起 Windows 平台 bootstrap，pagehide(persisted=false) 卸载后迟到的 setPlatform 可注册新窗口大小监听。尚未证实真实刷新泄漏。 双核页面和计数桥。pagehide 非持久卸载时 5/5 已关，迟到 bootstrap 各新增 1 观察并改平台，终态 6/5。正常和 persisted 为 6/6。4 过 2 败，无 JS 错误。 | cd8bba22 | open | 客户端在卸载后屏蔽平台副作用。受控桥计数，迟到返回无属性更新、无新增观察，正常初始化与重新挂载不变。 tester-r1-974407c2/{window-late.json,late-pagehide.log} |
| SQA-R1-03 | spec_gate Spec/QA R1 | major | 974407c2 | VTLM-004、IVW-009。固定恢复的完整轮换页同时给出令牌和下轮号，客户端未核实下页是否覆盖明确指定的轮。主域 11..15 后遗漏游标 10 直接到 6..9，子域对称。 4 个连续与稀疏正例通过。主明确 10 实 9、子明确 4 实 5 均误提交至 15 并重订。 | 32e1fab1 | open | 固定恢复继续首选令牌，同时按明确下一轮证据核对主子页相接。错位不提交、不重订，原游标保留，能显式重读。不能推定所有轮号及事件都连续。 tester-r1-974407c2/{recovery-issue.log,recovery.r1.test.ts} |
| SQA-R1-04 | spec_gate Spec/QA R1 | major | 974407c2 | VSMS-003、IVW-003。归档、恢复、删除时明确拒绝和回执未知都提示操作未获确认。 改名可区分，归档、恢复及删除相同提示。能力拒绝后移除发释放一次，重提同标识，内部故障对照两者都无。 | cd8bba22 | open | 归档、恢复和彻底删除在原目标一致时区分确定拒绝、回执未知和预检失败，不重试、不泄漏，旧目标迟到不影响新目标。 tester-r1-974407c2/{receipt-issue.log,receipt.r1.test.ts} |
| SQA-R1-05 | spec_gate Spec/QA R1 | major | 974407c2 | IVL-003 缺 HTTPS 提交前同设备重配对的专用证据。仅通知、撤权、旧正文跨最后断开与控制连接重配对均不等同。仅判覆盖缺口。 974407c2 导出 2224 项逐对象匹配。仅加测试，精确 1 过 13 过滤。收到 100 Continue 后正文提交前同设备重配对，旧 401、行/引用/文件 0。新 4 件、4 引用、2 回合、拒重复 2，逐字节一致。缺入库回归。 | 05022782 | open | 独立合成环境验证授权后、正文提交前重配对。旧回执无暂存行、文件和引用，无正文泄露，新授权可正常唯一暂存与认领，不改协议或策略。 tester-r1-974407c2/{exports.json,ivl-003.rs.in,br02-https-wire.log} |
| T7-04 | tech_gate Tech/Sec R1 | major | 974407c2 | D-12、VPRM-004、IVW-017。相同 capability_unsupported 回执可能来自认领后，不能仅按错误类别推论租约仍有效，旧 ID 可能被复用或尝试释放。 改名可区分，归档、恢复及删除相同提示。能力拒绝后移除发释放一次，重提同标识，内部故障对照两者都无。 | 18b4ae3b | open | 只在客户端区分确定拒绝与租约归属不明。无临时证据时核对原节点，旧 ID 不重发、不释放，保护原文和可恢复选择。保留可确定拒绝分支。 tester-r1-974407c2/{receipt-issue.log,receipt.r1.test.ts} |
| SQA-R1-06 | spec_gate Spec/QA R1 | major | 974407c2 | VTLM-003、VPRM-004。已知 device_revoked 告别后连接池送 disconnected/auth_rejected，可能当作普通离线保留跟随意图和草稿。 短断线恢复和权限受限清除对照通过。仅告别、仅状态、两种先后共四组仍保留旧文字，重读及重订各一次。无旧附件、无重发。 | cd8bba22 | open | 按实际告别及状态顺序核对。撤权或授权失效清除旧授权意图、草稿与附件，普通网络故障继续保护原稿并须重新核对授权和会话。不改权限模型。 tester-r1-974407c2/{revocation-issue.log,revocation.r1.test.ts} |
| T7-05 | tech_gate Tech/Sec R1 | major | 974407c2 | 同 SQA-R1-06。VPRM-004、VTLM-008、VNOD-003。失权告别按普通断线处理，可能保留文字与恢复意图。 短断线恢复和权限受限清除对照通过。仅告别、仅状态、两种先后共四组仍保留旧文字，重读及重订各一次。无旧附件、无重发。 | cd8bba22 | open | 同时核验失权告别、迟到状态及短时断网三种序列。保持 disconnected 提示和正常原目标重连的保护。 tester-r1-974407c2/{revocation-issue.log,revocation.r1.test.ts} |
| SQA-R1-07 | spec_gate Spec/QA R1 | major | 974407c2 | IVW-012。外部接管以同一旧快照校验显式选项，无法识别选择后撤键、作用域、默认值或候选变化。 撤键、改作用域、改默认和移除候选均派发旧值，未改和无选项对照通过。外部接管能力拒绝后关闭也会释放一次。 | 18b4ae3b | open | 仅显式修改时按已授权入口核验原声明和当前声明，冲突阻止发送保留附件和正文，不暗选、不启动无关探测，不增加内置驱动支持。 tester-r1-974407c2/external-issue.log |
| SQA-R1-08 | spec_gate Spec/QA R1 | minor | 974407c2 | VMSG-001 当天底栏只显示 HH:mm，现行用例和原用例要求 MM-DD HH:mm，固定测试日期未覆盖当天。 固定当天不含月日，对照前一天正常。普通和排队各四组，纯文本 30/30 字节。选择、手输提及 55/62。行引用问题 61/68。VCFG-003 同会话显式强度两轮保留，手动重置后与另一会话无此项。 | 96b8ae1b | open | 当天、跨日本地日期、缺失值和两类底栏显示按规格核对，不改时间线内容。 tester-r1-974407c2/text-issue.log |
| SQA-R1-09 | spec_gate Spec/QA R1 | major | 974407c2 | IVW-012/013。文件提及和行引用问题将有效正文 trim 后写回或发送，丢失缩进及换行。 固定当天不含月日，对照前一天正常。普通和排队各四组，纯文本 30/30 字节。选择、手输提及 55/62。行引用问题 61/68。VCFG-003 同会话显式强度两轮保留，手动重置后与另一会话无此项。 | 18b4ae3b | open | 仅判空，保留有效正文和问题字节，保留引用规则和空输入行为，验证直接及排队的真实出站。 tester-r1-974407c2/text-issue.log |
| AT-R1-HINTG006 | acceptance QA R1 | major | 974407c2 | 存量门槛 VI-034 / BR-06。九轮均排空、锁释放，底层 1/1，独立基线轮 143 句柄。3–6 轮 +1，7–8 轮 −1，8 轮新增 1 未命名线程身份，严格退出 1。 d194c78e 同一判据独立对照九轮句柄 141/143/143/144/144/145/144/142/142，两个额外线程身份，同样底层成功、严格退出 1。未归因为本次新引入。 | 待复核 | open | 按原判据独占复验和基准对照，保留原失败，不扩展资源治理或调整阈值。 tester-r1-974407c2/{baseline-cycles2.log,release-cycles.log,resource-cycles.json} |
| NPKG-Q01 | acceptance QA R1 | major | 974407c2 | 存量 BR-05。264/282 与扩展 268/286 根在 CreateProcessW 返回 OS 267，短根 111/129 成功，237、238 同根恢复、独立长工作区和两库各长写读通过。 | 待复核 | open | 保留原例与关联项 DAEM-005-R1-WIN-LONG、HINTG-Q03、DREG-013。路径专项另验，不作路径别名或截短处理。 tester-r1-974407c2/{npkg-cwd-264-1.log,npkg-cwd-282-1.log}、crates/node/tests/headless_session_loop.rs:1211 |
| R1-VIS-01 | acceptance QA R1 | minor | 974407c2 | VPRD-002。多卡会话初开 457/1539/1082 变到 400/1495/1082，5 s 底距 13 px，最后文字可见、底内距被裁。路由 5 组、真实时钟 1/5。原 266 对 908 帧控件检查无候选命中失败。 Chromium 两种视口 1440×900、1024×700，三主题 DPR=1。wall 4/6 首检失败、2/6 首次为零后仍差13px，moving 6/6 失败。全部12组人工滚动后准确实收一次，未削弱 <2px 判据。VPRD-002 失败。 | 96b8ae1b | open | 初始跟随期间布局完成应抵达底部，保留首次手动滚动及命中、阅读位置和键盘判据。 tester-r1-974407c2/{R1-VIS-01.md,v04-repro.mjs}，仓库根 node <脚本> wall 1 / moving 1 |
| R1-HAPI-01 | acceptance QA R1 | major | 974407c2 | 存量 HAPI-001。冻结旧消费者对 Delta 的构造和穷举缺 background、display 字段，E0063/E0027，退出 101。现有示例成功，原变化来自 45d15eef（#582）。 | 待复核 | open | 旧消费者按原例保留失败，不修改 Harness API 或旧代码。由原专项核对兼容义务与取代依据。 tester-r1-974407c2/{frozen-run2.log,current-api-example.log}。3150544e independent.rs:100,149。d194c78e 和 974407c2 的 crates/harness-api 树 817083185a82 |

首轮按 `974407c2` 锁定。原始位置、反例与复核约定在本机 `testing/runs/integrate-vue-workbench/lead-wp7-974407c2.json`。T7-05 与 SQA-R1-06 共用修复并分别复核。SQA-R1-05 仅缺入库覆盖。T7-04 的认领时点不能从错误分类反推，即便是 InvalidRequest、Unauthorized 或 HarnessAuthRequired 也须核对租约证据。SQA-R1-02 的实宿主旧用例将丢选区作为预期，须同步改以换代后保留选区、重建及拒收旧页为准。外部存量问题保持原编号和失败状态，不在本轮改动后端规则。

## Verification Results

- 受测版本待锁定。以下是主执行者的基线核验，不计为独立验收。Windows，Node 22.20.0、npm 10.9.3、Cargo 1.98.1。
- `d194c78e` 的 `npm run check:spec`、`npm run build:web`、`cargo check --workspace --locked` 退出 0。吸收 #594 后 `npm run check:spec` 退出 0，原 clients 树 `npm run check:web` 退出 0，静态 14、单元 206、双内核各 58。见 `base-*.log` 与 `main-594.log`。网页原有大分块告警保留。
- `fc0232cf` 的独立网页构建退出 0，`ui-assets.json` 固定比较制品。按 `npm.cmd --prefix clients run test:e2e` 在该导出目录运行两内核 432 项全过（`ui-dual.log`）。原版 `bench:timeline` 三轮，100、1000、10000 条及 20×10000 条每次更新读取 P95（微秒）依次为 28.5、21.5、18.9、5.5，操作计数对照见 `ui-timeline.log`，不覆盖 DOM 或真机。根、原后端 clients、Vue clients 各自在线 `npm audit` 退出 0，均为 0 项，见 `audit-0-*.json`。合并后的依赖及安全结论待检。
- 旧版 `d194c78e` 独立干净导出。两层安装、网页及两程序发布构建退出 0。`base-programs.json` 记录 `target-baseline/release` 的 SHA-256，`auri.exe` 为 `CEF5CC57A5A8282A88E52CEFE00632746817DA04154F06103CE0C79285B0E14A`，`auri-desktop.exe` 为 `70C6EB24E07B5B4F3A58FDCC58F298737F4BBB953AB6B58187B62EDBE8286F59`。在私有新根 `daemon start --foreground`、`status --json`、`stop` 的旧节点独立实测退出 0（`base-node-smoke.json`），不计时。无数据迁移，回退以匹配旧桌面与同版节点、隔离合成根通过前后读写为条件。
- 规划 `394bff9c` 的两项结构检查退出 0（`pre1-{suite,spec}.log`，145 个增量用例）。`node testing/ci/client-consumers.mjs` 六种组合通过。2026-12-16 20:14 +08:00 在线 `npm run check:supply:rust` 退出 0（cargo-deny 0.22.3，四项均通过，`base-supply*.{txt,log}`，核验时效与锁变动后须重查）。Gitleaks 8.30.1 由官方 GitHub Release 资产记录和校验清单双重核对，2026-12-16 20:09 +08:00 核实，Windows x64 压缩包 SHA-256 `d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e`。原规则全遮蔽扫描 `d194c78e..394bff9c` 两提交退出 0，完整可达历史 677 个提交，工具报告扫描 668 个，20 条告警，退出 1（VI-004，`base-scan-*.log`）。不对历史命中自行分类。
- 原后端实测使用隔离临时用户目录和合成工程。Codex CLI 0.172.0 的 ACP-038 生命周期、agy 的 ACP-044 initialize、real_acp_new_fields 和 real_acp_matrix 空会话分别退出 0（`base-codex-lifecycle.json`、`base-agy-*.json`）。关闭测试登录及推理开关，不能证明真实回合、个人授权、恢复或桌面 UI。
- WP2 从 Vue 定向迁入 199 个视图、辅助和测试文件，保留同名旧测试。`npm ci --prefix clients --offline` 成功，锁新增 97 个条目，未改变原已解析的包版本。未引入无消费者的 @lucide/vue。两层在线审计、运行许可与摘要检查通过。原 ESLint 9.39.5 有弃用提示。旧生产构建、原 206 个单元与迁入时 ESLint 通过，双内核清单 116 和 432（只列举）。候选构建与类型尚未过，详见 VI-010 与 `wp2-*.log`。
- WP2 预览双内核 4/4，含浏览与卸载。三种构建隔离和负例 3/3，边界、许可与布局等 26/26（`wp3-pre-ui.log`、`wp3-iso.log`、`wp3-iso-static2.log`）。这些检查不替代候选的严格类型检查。WP3 同名双锚主子域、按页退订与原传输及投影 61/61，共享包构建通过（`wp3-before-recovery.log`、`wp3-build-core.log`）。VAPP-003 复现特殊子会话名错误计数，修正计数表与子作用域读取后局部 28/28。`wp3-bench-cti.log` 无整表读、重建、排序与待办扫描，首轮延迟高于原观测，PV6 待同条件复测。
- WP3 `777aa753` 的 P-01 与远端通道改用真实的连接代次和精简回执，复核设备清单。新反例 4 项从失败转为通过，五组单测共 119/119（`remote-{order-red,order-green,combined}.log`）。真实授权设备与远端回归仍待验。
- WP3 `99b0850c` 普通首屏、展开子域、补齐与退订：首轮 `wp3-recovery-red.log` 42 处失败，其中持久化 22 误作已应用 10。修正后共享包、Vue 严格类型通过，投影与主子恢复 92/92（`wp3-recovery2.log`），增补 3/4/7 页、无效重建、缺口与跨页同键后单套 61/61（`wp3-recovery3.log`）。历史夹具迁移 11 套 211 项通过，20×10000 项按每页千项走真实索引，单帧至多 183427 字节。浏览器与原生另验。当时正文回填两个失败项见下轮复核。
- WP3 `fa739884` 详情分段、正文完整读取和草稿保护：VCTX-004 起初立即写入 1024 字符预览，接入后连同跨段 UTF-8、回看与取消 53/53。合计 63 套 813 例通过（`wp3-tests2.log`）。客户端 `check:static` 退出 0（`wp3-check3.log`），修正许可测试缺少 Node URL 导入。候选完整构建和双核待复核，WP4 继续补编辑回退后发送顺序。
- WP3 P-02 至 P-05 核对成功回执和授权摘要，保持相同请求号的未知结果保护。创建与改名、合同夹具 108/108（`remote-ack-order-green.log`）。P-05 文件可用性、详情、原文动作三组两核 32/32（`details-2055-c-e2e.log`）。首次 WebKit 长单行展开超时（`details-2051-a-e2e.log`），限制长行排版、仅最后滚动时读布局后通过。`cargo test --locked -p auriga-protocol --all-features` 45/45，六个客户端消费者通过，调试与测试配置关闭调试信息、增量编译，Windows 同用户所有权（`wp3-contract.log`、`wp3-consumers.log`）。
- WP4 编辑额外反例从 17 项失败至限内、限外与订阅屏障均通过，普通发送、配置共 89/89（`wp4-revision-{red,1}.log`）。先用同一请求号预检显式档位及其失效时的无覆写内容，确认后按仍有效的选项选择一份执行。附件未知不代删，释放失败不保证清理，纯附件提交前展示随附摘要。本轮单元总计 863/863（`wp4-unit4.log`），候选构建已过。测试目录额外严格检查发现浏览器与 Node 环境声明差异，正在复核。
- WP5 D-07 本机就绪优先、否则首个可用远端、手选不被抢占。相关单测 127/127、双内核 38/38（`remote-selection-*.log`）。VI-006 至 009 双内核新增 10/10，加上调整首次目标前提的时间线 12/12，跨宽度锚点偏移两核均小于 1 px。全量双核在复验。
- WP5 主题旧名、列宽 700/660 px、主子步骤计时与四档失败状态。单测从 7 项失败修至 93/93（`details-wp5-2104-{red,unit}.log`），双核专项含 VI-011 60/60。扩展静态检查及类型环境后，clients 锁离线重装成功、根和 clients 线上审计均 0，独立预览和顺逆序隔离构建通过（`wp5-ci1.log`、`audit-wp5-*.json`、`wp5-preview1.log`、`wp5-iso1.log`）。
- WP6 初版 Windows 发布模式候选构建，Vue 网页 SHA-256 `820794adb63d3f113cfc7c961e55ae54271716f63d73e6dde657937b7f37212c`，程序哈希见 `wp5-candidate1.json`。本次仅为测试实例指定独立的网页目录和 Cargo 输出目录，未修改默认打包与 Tauri 配置。原生交互、同根回退与性能另验。
- WP5 `11dff9dc` 同条件视觉对照与 `e11869d6` 架构、状态和映射。`testing/ai-qa/artifacts/20261216-2015/candidate-2111/report.md` 有 133 对图，原动作断言 271/274，3 项滚动裁切偏差保留，补测每核 11/11，VI-006 至 009 原故障未再现。旧协议桥反例单列。VI-013 初始四项失败，聚焦备用面板并修正夹具后，含 VI-014 的静态、构建和双内核专项 86/86 通过（`wp6-stage-*.log`、`wp6-standby-{red,green}.log`）。后一次修订未纳入上述图片。
- WP6 Windows 受控 Codex 实测。`wp6-Loop-3.log` 核对真实窗口、独立节点与驱动身份，创建、文件和大文件、任务区、审批、中止跟随、重开和中断，两次原文及未覆写配置、卡片终态、来源审计、退场均通过。首两轮脚本改正展开控件操作和会话停止导致自动关闭卡片的判定，保留显式裁决来源及两次原生响应断言。连续三次审批通过，重启问题见 EX-02。R-02 原样窗口未提供可用的 WebView2 调试监听，四次准备诊断未取得刷新结论。改用本地隔离的观察页，生产壳不开放调试权限。
- WP6 EX-01 显式候选与生产的资源、摘要和反例测试已通过 5/5。默认入口、Tauri 配置和权限未变，实际 MSI 尚待验。
- WP6 EX-02 后续实测用发行模式普通候选 `wp6-candidate2.json`。`wp6-Upgrade-3.log` 在同一合成根按 d194c78e → Vue → 旧 → Vue 检查新旧会话、历史、实体摘要、两套偏好与可操作窗口，事件数 3 → 6 → 6 → 6。`wp6-Workspace-2.log` 验证真实合成 Git 工程、文件引用、变更、归档、恢复和显式清理。`wp6-Lifecycle-1.log` 验证重复打开、待审批关窗取消与确认、原节点和驱动继续、手动重连及浏览历史无额外驱动。均用真实 WebView2、独立节点、可控驱动。升级组未覆盖安装器、其他平台或真实授权服务。
- WP6 `wp6-Loop-4.log`、`wp6-Approval-2.log` 复验普通候选及三次连续裁决。`wp6-Upgrade-4.log` 同根新旧四阶段，旧记录及受保护数据摘要匹配。事件仍为 3 → 6 → 6 → 6，历史可见 270、178 ms，第一轮超过 200 ms，未证明命中快照且同机有构建负载，不代签 IVW-021。
- WP6 `wp6-Compose-3.log` 6287 与 6290 字节两轮，重读历史预览 1023、1024 字节，编辑完整回填、返回编辑、二次确认、原生回退及实际顺序、见证文件哈希、审计双记录、展示历史只余新轮。首轮离线断言漏计 `turn/completed` 的独立空标记，已改成正文加空标记的精确序列，第二次预检脚本语法失败已修正。`wp6-Queue-1.log` 待审批时三条排入，第四条草稿保留，停止后完整回填，实收仅第一条，三条已取消。上述均用普通候选，未操作系统剪贴板。
- WP6 R-02 `wp6-Refresh-5.log` 使用 `wp6-r02-assets1.json`，普通候选 Web SHA-256 `9050ef7b79be173b3aef713432d64108bd4bdf838db9beb0157ba5dca1a74c8d` 的网页副本仅加独立观测脚本。实际窗口首次及十次刷新后逐次回到三项活动订阅，余十三项每次确认可订可退。旧页退出次数 0 至 10，各页有不同前缀，重复状态更新为零。同一窗口、节点与受控驱动，单次发送和单次审批。交叠、另一会话持续输出另验。未修改原生层。
- WP6 `wp6-Handover-2.log` 交叠页使用专用包装和真实 Tauri 调用。首测 `wp6-Handover-1.log` 将前页实际迟到的更新误记为本页第二个前缀，补实收序号及关闭后帧判定。复跑时五次先释放、五次延迟释放均由新页回到 3/16，延迟组释放前实测 6/16。最后一组旧页有五帧，其中三条会话增量与新页逐序号相符，无重复和释放后新到的旧帧。每页业务监听五个，前页注销调用五次，关窗守护一次，设置快捷键打开一次，审批一次。未核内部监听对象计数或另一会话持续输出，不把观测版当作普通候选。
- WP6 `wp6-Frames-4.log` 真实候选、独立节点与受控下行一轮，追加使已开详情失效。实际重开主、子各 2097188 和 2097191 字节，分段偏移 65535、131071，跨段汉字和尾串齐全。前三次子代理选择控件不稳，改为等待唯一的可操作代理列表行再触发。精确下行边界另以 `wp6-host-frames2.log` 的 4/4 记测试宿主证据，含实时和旧游标 262143、262144、262145 字节、转义标识、同连接旁路与单次交付。
- WP6 `wp6-Maintenance-1.log` 普通候选停用测试驱动的增删与取消、十二项账单、归档后冷态瘦身零候选、诊断、拒绝无效路径、真实备份与同版 CLI 校验、重开查历史和离线账一致。无实际空间回收样本，不执行数据恢复。
- WP6 `wp6-recover-{vue-2,legacy-1}.log` 两套普通窗口分别停机后关闭和明确重连，保持原身份且 ACP 成功。`wp6-{busy,guard}-vue-2.jsonl` 运行中和待审批各一次关窗取消及确认、重开接续，同一节点、驱动、模型和回合，没有新建或恢复驱动，结束锁释放。首轮工具把折叠为文本的会话标题和只带可访问名的选中模型误判为缺失。改为标题与工作区入口相对位置和模型触发器名称精确匹配，有子控件时同时核对。`wp6-attach-{vue,legacy}-1.log` 普通窗口及自动退出的锁、身份和协议三类拒绝各 6/6。均非安装器入口。
- WP6 Windows x64 发行版，默认 `wp6-timing-prod2.json`、候选 `wp6-candidate2.json`，静态模拟驱动 `wp6-timing-drivers1.json` 与测试程序 `wp6-timing-peer1.json`。以 Cargo 实际输出核验架构和导入。测试对端构建会重写同名桌面二进制，已重新构建默认程序对并独立取摘要。首轮 DESK-003 同目录缺历史准备夹具，在独立目录按 SHA-256 配齐三件测试程序后，以 `AURIGA_TEST_DESK_RELEASE_DIR` 指向预先核验的不同程序对，同一套测试分别执行。
- DESK-003（`wp6-desk-{legacy,vue}-2.log`）真实新根、含合成历史重启和活节点热附着各五轮，中位数按旧生产 / Vue 列。首次就绪 973.48 / 958.74 ms，至进程退出 1061.77 / 1042.10 ms，原根重启就绪 477.65 / 441.71 ms，热附着握手 5.83 / 5.85 ms，逐轮最大 7.06 / 6.09 ms 以内。自动退出预算达标。
- IVS-009 普通窗口用 `wp6-window-{legacy,vue}-1.jsonl`。新根旧 1584.0、1571.0、1532.0、1478.0、1457.0 ms，Vue 1503.1、1372.0、1490.6、1608.3、1405.5 ms，逐轮阈值分别三轮、两轮未达，判失败。已有根冷启动旧 751.0 至 945.0、Vue 688.3 至 754.1 ms。热组同一节点，每套普通窗口三组十五次均实收下行，11 次节点退出均确认端点和锁释放。旧脚本只记录数值而退出 0，Vue 脚本在全组后按超限退出 1。普通窗口握手时长见 VI-017。
- NPKG-002 原 CLI 的 500 ms 标准逐轮执行。`wp6-node-{legacy,vue}-1.log` 新根分别 2/5 与 4/5 超限。已单独预热后重测的 `-2.log` 新根旧 539.876、523.864、547.503、586.465、544.759 ms，Vue 554.888、1296.218、473.592、497.791、455.530 ms，仍然失败。重测有历史的原根重启最长 99.867 ms，活连接最长 16.375 ms。两对 CLI 由不同的构建目标目录产生，Rust 源相同。不能把既有波动归因于网页。
- R-02 并发增强 `wp6-Concurrent-4.log`，专用 `wp6-retain-refresh2.json`。第一条受控 Codex 审批未裁决，第二条声明式 ACP 受控输出。首帧出现后十次真实刷新，每页收新片段并返回审批，均为 4 已占、12 空位、12 退订成功，重复通知为零。相同节点和两条驱动未替换，分别只接收一条，最后共 199 段全部按序写入、审批可继续并终结。预检首次遇到 Node 目录链接，改用同哈希的真实路径。另两次在发送前找不到进程，改为先核对隔离程序与环境，首条发出后再检查必有唯一同源进程。此前失败保留。无额外预热、无原生壳修改。
- IVW-021 原生测量独占 Windows x64，使用受控 ACP 及另行构建的监听版。`wp6-Latency-1.log` 初版误按 null 判断合帧后的空终态正文，改核对空串、事件、结束标志、实际轮次和持久化。`-2.log` 收到全部事件但首屏真实失败，详 VI-018。`77b8441e` 后 `wp6-lat-assets3.json` 对应普通网页 SHA-256 为 `d41ad7034138d65919a2b9db4e113e8ace84f64b72609910cec3f92df697a26f`。`wp6-Latency-3.log` 剔除一次预热，20 个样本第 95 百分位 7.003 ms（限 50 ms），零缺失、重复、负时差，21 条回执。重开后历史与侧表 38.2 / 38.4 ms，末轮文字可见 45.0 ms，下一帧 47.2 ms（限 200 ms），水位与边界同为 63。重开前后进程及调用计数相同。该版不作为普通程序、外部驱动或安装包的证据。
- WP4 `3cbdb200` 真实无头宿主和 Vue。`wp6-host-frames3.log` 脚本直测 4/4，`wp6-host-all1.log` Chromium 与 WebKit 共 44/44。含 TSREF-008 主子各约 2 MiB、009 至 010 边界与 7 种受控异常，VTLM-009 首屏和阅读位置恢复。主程序口径另计。
- WP4 `6812505f` 补 IVW-012、013 会话与单轮声明。`wp6-opt-allUnit3.log` 6 个文件 195/195，边界检查 19/19，类型、ESLint、Vue 构建退出 0。`wp6-opts-ui1.log` 14/16，接管夹具生成新代却回冷态历史，客户端正确拒绝切换。按同一代修正主子页，补唯一游标、空草稿、精确带空白正文与请求数。`wp6-opts-ui2.log` 双核 16/16。声明覆盖采用受控合同数据。
- WP5 视觉复跑 `testing/ai-qa/artifacts/20261216-2015/rerun-77b8441e-1797431624409/report.md`。与 `fc0232cf` 分别配对 63 张主图，两内核各 21 组、88 状态。与 `11dff9dc` 同场景操作、边界、焦点与命中一致，无控制台、请求或页面异常。Chromium 136/137、WebKit 135/137，补测对齐后操作另为 11/11、8/8，原失败见 VI-021。
- WP6 `wp6-candidate3.json` 对应 `77b8441e` 网页，Windows x64 发行普通候选桌面 SHA-256 `6e5d94ebe263a382f20de4604fbdd0694ff9a440681bf7f9c91bedaef1c5486a`、节点 `49bcb19273b046a8cb794a2239e95367b04eb195dd5e201496e9cb3f1dff6112`，`wp6-pair-cli3.json` 双文件保留。`wp6-lat-unit1.log` 与 `wp6-lat-read1.log` 补时序变造反例和原始水位、逐帧时间复核。
- R-02 `wp6-overlap3.json` 同源独立观察版。`wp6-Concurrent-5.log` 在驱动摘要变动时中止，重新核对构建来源并冻结受控程序。`wp6-Concurrent-6.log` 10 次刷新，挂起审批与 450 ms 连续流并发。偶数页延后 4 次退订至新页已订阅，使用量 8 回到 4，稳定后空闲 12，监听 5、关闭守卫 1、前缀 1，重复与错误均 0。末次旧页 34 帧，共同区间新旧各 18 个增量标记一致，离线核对 347 段及两驱动各一次发送。无需修壳。
- WP6 `wp6-Acp-1.log` 修正编辑器控件定位，`-2.log` 误将实时结束的可空值套到合帧存储。修正后每轮核对唯一完整空串结束，另核对取消实收。`wp6-Acp-3.log` 冷读零启动、2 次按需发现、6 轮、3 条设置、1 审批、1 中断和 1 重启续聊，队列与审计正常。`wp6-Config-2.log` 两组请求号 1 至 16 及 1 至 2，2 个工作区，8 轮，1 次显式推理参数，未支持时无静默回退。二者为普通壳与受控驱动。
- PV7 `wp6-external-clients1.log` 仓外构建本机与远程最小消费者，`wp6-outside-cli1.log` 从独立普通双文件目录启动，本机通道、同根去重、异根隔离、非交互拒绝和停机通过。`wp6-outside-channel1-{build,shared,ordinary}.log` 重建受控依赖，`external_client::shared::npkg_007_shared_remote_confirms_turns` 与 `external_client::npkg_003_004_standalone_remote_receives_authorized_frames` 各 1/1。未代替实体授权设备和真实安装。
- PV6 `wp6-bench-timeline-{source,vue}1.log` 串行原版 `fc0232cf` 与候选 `6812505f`。四组各三轮，逐帧结果与无索引实现一致。20 个一万条会话中共 6000 帧，索引更新并读取中位数及第 95 百分位分别为 2.3 / 7.3 与 3.3 / 9.9 微秒，候选无索引为 117.6 / 280.2 微秒。索引冷建中位数 1217.2 与 3334.3 微秒。整读、重建、全排、移位与门禁扫描均零，局部变更与通知各 6000 次。保留增量成本变化，不虚设阈值。
- PV6 `wp6-bench-workbench-{source,vue}1.log` 原版和候选各 6/6。两核均完成每会话 100 个标记、5 万文件末端检索、差异定位与变高历史前插，锚点漂移均为 0.15625 px。Chromium 原版与候选冷切换、热切换、输入、帧间隔、文件搜索 P95 依次为 50.6 / 50.3、33.9 / 33.9、9.1 / 5.4、18 / 17.9、35 / 34.5 ms，展示批次 60 / 60。WebKit 对应为 94 / 78、62 / 62、16 / 14、18 / 18、32 / 32 ms，批次 58 / 59，未提供长任务指标。
- PV7 `6812505f` 的 Windows x64 普通发行版 `wp6-candidate4.json` 和独立副本 `wp6-pair-cli4.json`，网页 SHA-256 `c84359594fe4a13c4a6e23c5c54320f7f84bc385157b0cc949fec655821f92e2`，桌面 `2f44d56378c45d0d3c67adf93f781bdf01225dca8c34b71a3f5f86c6e68f3443`，CLI 与上一版一致。`wp6-Upgrade-5.log` 本分支默认 SolidJS 版写入、Vue 写入、默认版回读和再次升级，各阶段数据与身份校验通过，事件依次为 3、6、6、6，候选可见历史 161 / 146 ms。已写入的合成根停机后两版各自动重开 5 次。默认版首次就绪和总耗时中位数 433.64 / 521.68 ms，候选为 401.01 / 477.46 ms。自动退出结果与普通窗口逐轮交互分列。
- VI-021 进一步用 `vue-layout-regressions.spec.ts` 在 390×600 从跟随底部开始以真实滚轮首次上滚，记录按钮与滚动区域、浮条的可见交集。鼠标分支滚至可见区域中心，键盘分支通过定位待办和 Tab 聚焦，不再以鼠标修正后按 Enter。两条路径均恰一次网页确认，保持阅读位置与焦点。`wp6-v04-actions1.log` 初版 4/4，`wp6-v04-actions2.log` 加强后整组 18/18，类型与 ESLint 通过。保留首滚可读高度变化和原脚本失败，不用补测代签。
- PV5 `wp6-paste-assets1.json` 同源网页、独立测试按钮和受控 Codex。`wp6-Paste-1.log` 移除后检查工具条自身仍含合成样本名，改为只排除面板的同名固定按钮。`wp6-Paste-2.log` Windows WebView 用合成粘贴事件提交。16 MiB 加 1 字节被拒绝且无暂存文件，移除后文件数 1 回 0，随后纯文本附件、带正文图片、纯图片三轮，逐字节核对真实驱动输入、摘要、大小和同一会话的正式引用。`wp6-test-probes1.log` 测量与粘贴控制脚本 5/5。此项不操作系统剪贴板，不覆盖原生选择器、真实模型或 BR-02。
- IVS-009 以 `wp6-pair-cli4.json` 固定的普通候选运行 `wp6-desk-vue-3.log`，DESK-003 新根五轮就绪、总时长和热附着握手中位数为 961.37 / 1049.96 / 5.74 ms，停机后已有根就绪中位数 372.24 ms，通过。`wp6-vue-start1.log` 独立重建使用同一网页和 CLI，桌面 SHA-256 `fa831e24fed99d16fc8f94a47d95117aa38c6d65e32a7ceba8bf226c45a10b68`，自动退出组为 1043.86 / 1141.48 / 5.74 ms。重建后 `wp6-candidate4.json` 的原目录已变，使用验过哈希的保留副本复验。
- `wp6-window-vue-2.jsonl` 普通窗口仍使用保留副本。新根实际交互 1508.53、1430.77、1423.49、1468.10、1434.00 ms，首轮超限，整组失败。已有根 750.56、686.77、687.92、693.33、705.71 ms。热组实际业务交互 604.11 至 636.94 ms，精确握手不可取得，VI-016、017 保留。未改变 1500 / 300 毫秒预算。
- PV1 `wp6-framework1-{suite,spec}.log` 活动变更结构 145 例和全库校验通过。原版 11 个原生测试入口全部定向迁入，保留回收脚本并适配其余十个，另补本机试验与校验工具。`wp6-v04-type1.log`、`wp6-v04-lint1.log` 通过。原生脚本语法及空白检查另行执行。
- PV2 `f4dd4e66` 根与 clients 实时 `npm audit --audit-level=high` 均 0 项（`audit-wp6-f4-{root,clients}.json`），`wp6-f4-supply.log` 在线 cargo-deny 对公告、禁用、许可证、来源全部通过。完整 Git 仓库 `--root --diff-merges=separate`，增量 25 个提交 1 项，全历史范围 700 个提交，工具报告扫描 691 个、21 项。扫描失败详 VI-023、VI-004。
- PV5 `wp6-pair-cli4.json` 复验 `wp6-Config-3.log`，两进程序号连续，8 轮中仅显式选择的一轮带推理参数。`wp6-Acp-4.log` 2 次发现、6 个提示、3 条设置、1 次审批、中止和跨重启恢复全部通过。两个组均走 Windows 真实双进程和受控驱动。VI-022 首轮数据已清除且无法重建，保留原结果。
- PV1 至 PV3 `fc8034a1` 干净检出对应工作树，避免改共享 Git 钩子，以 `HUSKY=0` 在根与 clients 两层分别 `npm ci --prefer-offline --no-audit`（`wp6-ci1-*.log`，129 与 304 包）。锁无差异，在线审计另行执行。`wp6-final1-{suite,spec}.log` 145 例映射与全库结构均通过。`wp6-final-web1-full.log` 静态 26/26、单元 936/936、构建隔离 3/3、SolidJS 双核 116/116。Vue 498/502，退出非零。问题详 VI-024。`wp6-final-web1-{preview,vue,iso}.log` 另行构建和隔离校验通过。
- `wp6-origin2.log` 重新只读核对，三方远端仍为冻结版本，未推送整合分支。`wp6-Loop-5.log`、`wp6-RestartApproval-3.log` 使用 `wp6-pair-cli4.json`，实测真实窗口和节点，受控 Codex 小文件与大文件读取、任务、审批、停止跟随、重开与中断、重启裁决均通过。
- IVS-011 Windows 缩放 150% 的 `Lifecycle -WindowButtons`，普通及最大化均为 153 物理像素（102 CSS 像素），距文档右边和上边各 0，三个操作区排列、最大化、还原、最小化和复位成功。工作台关闭按钮两次均出现唯一确认，取消保留待办，确认后重附着同一节点与驱动，随后明确停机、重连、冷读。系统关闭见 `wp6-Lifecycle-1.log`。系统拖动、平台输入法、真实剪贴板、原生选择器和其他操作系统另列未验。
- PV4 `d10df356` 的 Windows MSVC x64。独立 `target-final` 使用 CI 的 `windows-owner.ps1`、rust-lld、调试符号与增量关闭。`wp6-final-rust1-{fetch,cli,consumers,check,build,proto,full}.log` 对应锁定拉取、仅节点、仓外客户端 6/6、整个工作区检查、`npm run build:rust`、协议库 45/45 和 `npm run check:rust` 均退出 0。后者包含旧页面、格式、全特性 Clippy 和各层测试。`wp6-final-rust1-totals.json` 汇总 89 条标准结果，2,180 次通过、50 次忽略、无失败，按目标及用例名去重 1,392 项通过、46 项忽略，另 3 个自带运行器的程序 34 项通过。单独运行的协议库不累加，忽略项与 IVW-018 业务失败不计通过。运行后段仅编辑 ACP 测试脚本与测试指南，未修改 Rust、网页、构建和锁文件。
- PV2 `audit-wp6-done-{clients,root}.json` 实时审计均 0 项，`wp6-done-supply.log` 的 cargo-deny 四项全通过。`wp6-d1-scan.json` 逐个核对 `d194c78e` 的提交、规则、文件、行号，17 项通用密钥和 3 项私钥分类均在整合历史中。`wp6-final-scan-{delta,all}.log` 记录 `d10df356` 增量 1、全历史 21，两者退出 1，见 VI-023。`wp6-done-isolated.log` 组包选择、延迟、合成粘贴的脚本回归 10/10。
- PV5 `wp6-Acp-5.log` 普通 Windows 候选 `wp6-pair-cli4.json` 和独立受控 ACP。保留原 6 轮并在同一会话恢复后新增一次审批。两进程各自使用请求号 9001，第一次选择数字 42，再选字符串 `allow_once`，逐帧实收、选项类型、两张不同编号的卡和两条对应审计均相符。合计 2 个探测进程、7 个提示、3 次显式设置、2 次裁决、1 次中断、1 次恢复，重启查看历史不唤醒，结束时 4 个驱动进程均退出。EX-02 的双轨跨重启验证完成。只扩测试与指南，未改后端。
- `3be20591` 的 `wp6-final-web2-{full,preview,vue,iso}.log` 已依次通过 `check:web`、两项构建和逆序隔离。静态 26/26，69 个文件 936/936，构建隔离两次各 3/3，旧生产 116/116，Vue 502/502。Chromium 和 WebKit 各含旧 58、Vue 251，VSMS-007 的四处已复验。`wp6-final-web2-anchors.json` 仅索引行号。Vue 入口主脚本 636.70 kB，保留分块提示。`wp6-source-compare1.json` 对照源端 115 个 Vue 文件，69 项相同，46 项适配，未缺文件，新增 14 项。旧生产源码 124/124 未改。两端 `clients/tests` 原有 88 和 48 条路径均在。
- `wp6-extra1-{desk002,plat104,plat111,wgit,two-nodes,retain}.log` 追加运行的默认忽略项均命中一例且通过。涵盖前台节点断连、进程交接、句柄与内存、真实 Git 截止、双宿主签名恢复 TSREF-007 和受控 NPKG-013。末项是外部独立客户端，同一设备身份与历史，范围 206，撤权成功。没有操作安装服务或真实授权设备。
- PV5 `wp6-real1-*.json` 复用本次 Cargo 构建的真实节点测试程序，使用新建空用户目录、关闭登录及推理。Codex CLI 0.172.0 的 ACP-038 生命周期通过，缓存测试失败见 VI-026。agy 1.5.25 的 ACP-044、`real_acp_new_fields`、`real_acp_matrix`、`real_acp_session_modes`、`agy_empty` 各命中一例并通过诊断。新建和恢复各四个模式。直接 Resume、Load 与宿主三组关闭前均为 plan，同一原生 ID 恢复均为 default，实际原生值匹配，不得视为设置保持或真实推理成功。
- PV6 `wp6-soak1.log` 运行 5.9 分钟，IVW-022 Chromium 159.0.8154.6、WebKit 27.2 各 30 区间加起点。分别完成 662、508 个循环，读取历史页 6,630、5,090，最大漂移均 0 px，规定重测后旧样本存活均为 0，各释放 21 份历史，Playwright 4/4。Chromium 回收后堆从 11,749 到 13,183 KiB（最高 13,275）。WebKit 未提供堆，网页进程专用内存从 505,944 到 532,504 KiB，区间 436,012 至 834,396。见 VI-027，不推定未设的内存预算。
- VI-021 `wp6-matrix3.log` 和 `testing/ai-qa/artifacts/20261216-2015/rerun-0f0ce2c7-1797437313970`。同条件 V04 的原点击坐标仍在两核落空，WebKit 未裁剪矩形仍有 1212 平方像素相交，原组退出 1。调整至可见中心后，原 Vue 两内核在 390 和 1024 仍有遮挡，390 未触发单次操作且跳底。候选在两核的 align390、align1024、hover 均无失败。两组保留各自结论。
- WP8 编码前在 `b6690172` 的 R1 五项复核关闭，`0e0a465a` 的两位独立 R2 均通过。`wp8-prer2-{suite,spec}.log` 150 例、本仓 376/376 场景映射。尚无产品验收结论。
- EX-04 `89702aa0` 后先只收紧 `driver_model_permission_switch/bindings/owner.rs`。`wp8-red1.log` 的 DREG-005 已在旧连接归零且旧通道仍开时查实新图写入，清理后 `survived=false file=false`，硬断言失败。HINTG-008 等通道结束后重连成功。修后 `wp8-loop1.log` 两者都存活，驱动实收各一次，重开后两份正式引用保留，未认领余项由当前组回收。
- EX-04 编译轨迹。`wp8-{side1,lib1}` 发现未启用语句缓存，改为事务内一次预编译、逐标识绑定。`store1` 与 `side2` 的 SQLite 夹具改用 i64，修正 WebSocket 结束接口。`lib2` 原执行体夹具改传携带归属的提交上下文。`storelint1`、`clib1`、`lintall1` 的断言、分号、默认值和调试输出问题已修正，失败时不打印附件数据。`wp8-cdef1.log` 默认节点库通过，`wp8-lintall2.log` 两个 Rust 包全目标全特性 Clippy 通过。
- EX-04 `wp8-storeall3.log` 展示库全部 61 项通过。IVL-002 在写线程内暂停第一项，确认第二项成功入队，交换次序后重复旧清理均为 0。包含同毫秒、同标识、先行上传、提交资格与撤回、倒序清理、无标记旧行、失败回滚、过期与文件删除重试。`wp8-layer1.log` 节点分层 7 项、依赖规则 19 项通过。
- EX-04 `wp8-loop2.log` 56 项。DBND-007 原五秒窗口、阻塞池、有界队列、撤回、提交、停机和最早过期；另含旧清理已提交但回调未返回时重连，以及正文已到、旧清理先完成后才执行的排队上传。`wp8-loop3.log` 端到端 IVW-018 的双向真实交叠均通过，新增的三条 IVL-004 在途用例因测试标识不足 16 字符而未进入屏障。保留原协议校验，改用合法合成标识后 `wp8-loop4.log` 3 项 10 组均通过，覆盖释放、直接发言、排队、追加、外部接管与冷恢复。每组两个同参等待者、一个同号异参和一个独立新请求，旧请求无迟到交付。
- EX-04 `wp8-routes1.log` 定向筛选 54 项，包含 IVL-001 至 004、IVW-017/018 和 DREG-005。授权被撤销与重配对分别在登记及有效性复核后停住，直接读通道到结束并核对唯一注销。欢迎发送失败也核对有无存活对端。真实本机 IPC 与回环 HTTPS 都先于控制连接上传，并在旧正文到达前断连。新旧同标识与空档两种分支均核实旧任务被拒绝、受控 ACP 实收正确图片且只能认领一次。单写线程双向交叠由两项调用同时在途、第一项持有写线程、第二项确已入队证明。另一主体保持在线，另一会话正式图不变，每次均核对实际提示、启动和单轮选项、重开后引用。
- EX-04 `wp8-drivers1.log` 37 项通过。覆盖 Codex 与标准 ACP 附件、内嵌与独立停机、下行预算、队列取消与孤儿回收。两个仅供发布构建诊断的 HINTG-015 忽略项未计入。重放夹具中用测试授权在当前组转正，不再用无分组的存储入口处理已分组的新图。`wp8-internal1.log` 四项另含内存写入点及首次轮询前已断开的命令。各筛选范围有重合，不跨日志相加。
- EX-04 `wp8-reopen1.log` 的 IVL-005 从授权旁路先传、节点无控制连接关停、原目录重开开始。首组只建连并退出，第二组及连续重连的第三组均无法认领或释放原图，按序和倒序都准确回收，最终保留两项正式引用与异主体图。IVL-002 连续 32 次验证首组未完成时隔离及全部完成后无历史清单。HINTG-015 在主线程停机时覆盖直接发言、队列、追加各自提交成功与失败以及对端恢复/阻塞的 12 个组合。`wp8-lintall3.log`、`wp8-fmt1.log` 全目标 Clippy 和工作区格式通过。复跑用 `cargo test --locked -p auriga-node --all-features --lib --test driver_model_permission_switch --test m4_remote_gateway_and_tls -- ivl_ ivw_018_ dreg_005_reconnecting hintg_008_owner hintg_015_stalled_admin --test-threads=1 --nocapture` 与 `cargo test --locked -p auriga-transcript-store --all-features`。Windows 需先按仓库准备独立测试目录和同构建受控驱动。
- `48c5aefa` 修后 `wp8-draft1.log` 的 85 项通过。IVW-018 模拟迟到的旧上传成功、失败及释放应答，新草稿复用同一标识仍保留新正文和新附件，只有用户明确提交才有一次新指令。`wp8-draft-{lint,type}.log` 与 `wp8-pscheck.log` 验证类型、静态约束和桌面用例语法。仅补验证，无前端产品、原生或后端改动。
- 同版 Windows `wp6-rel1-{perfbuild,daem,sess,idle,stream}.log`。DAEM-006 失败，五个新根启动依次 516.72、655.35、510.67、521.35、440.57 ms，四轮超过 500 ms（VI-016）。正常停机 62.13 至 90.60 ms，空闲常驻内存 17,313,792 字节，CPU 0.000%。首段失败后单独执行 HINTG-015，下行 P95 3.044 ms，强制回收 553.41、556.10、576.29 ms，均排空，保留 DAEM-006 失败。SESS-013 冷快照首屏 7 ms，DAEM-012 两组各五次独立启动，运行锁保持，空闲回收与排空通过。均为发布配置的节点测试，非安装程序。
- `wp6-install-check1.log` 的 `testing/ci/windows/check-installation-state.ps1` 通过。仅核对合成安装记录、维护拒绝与脱敏，不涉及真实安装事务。
- IVW-018 `wp8-paste-assets1.json`、`wp8-retain-paste1.json`、`wp6-Paste-3.log`。Windows 发布构建，修后节点 `d2278fc1…`。Vue 原始资源 `c8435959…` 和仅供测试的粘贴副本 `5a332c32…` 与修前逐份匹配。真实 WebView2 窗口暂存后退出，原节点和受控驱动持续运行。新窗口不等待清理直接上传另一张图片，正式文件仍在、旧暂存文件消失，新图认领成功。文本附件、图文、纯图三次实收均按原字节，无额外唤醒、恢复、覆写或重发，离线复核临时记录归零。此项在真实窗口内由合成粘贴事件输入，不接触系统剪贴板，不代替物理选择器与安装态。受控并发定序和旧应答对新草稿的反例另见 EX-04 及 `wp8-draft1.log`。
- `wp6-origin2.log` 复核 origin 三个分支与 Handoff 中的采用值一致。`1407b066` 为附件客户端反例与 Windows 重测脚本，不改产品。以下普通供试程序由同一干净提交 `1407b0668f89713c2f4681ebff8a4b8aad2c62ff` 导出。测试副本只引入运行器，不替换程序内资源。
- PV7 按[打包指南](../../../testing/guides/windows-node-desktop.md)在工作树外 `msi1` 的独立目录构建，参数 `--samples --offline --jobs 8`，仅候选另加 `--vue-candidate`。`pkg-vue-{a,b}.log` 的可信 assembly SHA-256 依次为 `a128486576744821340ad350236896d2c8296b0ed4aa16ec0a8ac4d098d3fc6d` 和 `4d9c243e725f5e604db9214969738efa6c5ee2138e6b60e0239f1b38c89094d7`。`pkg-verify-read-vue.log` 和 `pkg-read-vue-{summary,bytes}.json`，两次网页同 `c8435959…`。节点 23 字节、桌面 24 字节不同，均限文件头和三项调试目录时间戳、符号文件标识，代码节相同。原始程序和 MSI 摘要分别保留，未宣称二进制相同。
- 默认 `pkg-solid-{a,b}.log` 的可信 assembly SHA-256 依次为 `fee24f2b4a1c4a5f0b5a206ad816fb599e56ee7392a3076eac32f5a3538f8dae` 和 `a98ca82d8df0f9100383dad7102c595a578e308594d22213840cf17323a77a7e`。`pkg-verify-read-solid.log` 和 `pkg-read-solid-{summary,bytes}.json`，两次网页同 `26f5d464…`。节点和桌面分别有 24 字节不同，均限相同位置的时间戳与调试标识。`wp6-entry-guard-solid-1.log` 与候选相同条件，活动入口、冲突、关窗与进程存活检查通过。
- 四次均按构建记录在独立目录核验，每次各 15 个 MSI、27 个输入反例、9 个表结构反例，另有 11 种模拟事务和 10 种事务日志故障。`pkg-{solid,vue}-facts.json` 核对每个入口两轮 30 个不同包标识、解包字节与对应来源、替换和缺失程序、异源提交拒绝。`pkg-{solid,vue}-wrong-anchor.log` 分别用另一构建的摘要核验，均被 `assembly-anchor` 拒绝。`pkg-verify-reject-{old-as-vue,vue-as-old}.log` 双向均按 `wrong-workbench` 拒绝。没有在本机实际安装或修改已装产品，IVS-014、015 保留未验。
- 候选 A 的普通样本 MSI `eac67e6321d150258da4f2f2034e9c9683fe7d7d3a5e5b05c3c0ed66c64b464b`，实际解包仅 DesktopExe 与 NodeExe，分别与同一对输入 `210a1f1d…`、`c400e451…` 一致。`trial-vue-a.json` 是解包后独立同目录双文件的清单。`wp6-entry-guard-vue-1.log` 开发布局的活跃入口冲突、存活和关窗后单一节点通过。`wp6-Lifecycle-4.log` 和 `wp6-Loop-6.log` 由普通 WebView2 复核取消关窗、重新附着、停机后显式重连、历史回读、文件、两轮实收、审批及中断。下行程序受控。
- VSMS-008 `wp6-Empty-{1,2}.log` 在原候选、修后实际解包程序各一次，全新空根。切换目录、会话、归档和设置后仍无会话、工作区、历史或附件。关闭窗口后同一节点应答，停机后无驱动启动记录。`wp6-empty-controls1.json` 两个已有数据根均被空库检查拒绝。
- IVW-016 `wp6-SharedQueue-4.log`、`wp6-SharedApproval-1.log`、`wp6-SharedQuestions-2.log` 与 `wp6-SharedChild-3.log`。四个独立根，每根同节点两扇窗口，各自使用独立配置。自动化调用均实测交叠，开始间隔依次为 0.035、0.136、0.007、0.011 ms。服务端串行处理，核对双端结果、停机后双库和原生报文。末位只接收一个，取消三项均未下发。主子审批各一个有效结果，多题保留重复标识区分，另核对取消和跳过。详见 VI-028 至 030。
- `wp6-SharedChild-4.log` 在第二次构建的候选 B 加严核对后，两端详情各有 1 个实际待审批标记、0 个裁决动作，主画布各 1 个允许操作。两项调用交叠，开始间隔 0.011 ms。子审批与跳过结果和单次实收通过。
- VEXT-001 至 003、IVW-016。`wp6-ExternalSend-1.log` 受控 Codex 读两页、预览一次、恢复一次，含对照会话共两轮，没有预览正文回灌。仅登记有 VI-032。`wp6-vext-probe1.log` 用已有的 `target-final` 无头测试程序和隔离根定位，不作为修后验收。在 `1407b066` 干净导出目录按原锁离线安装，`wp6-vext-red1.log` 新测 11 例中 10 例不符，其中两个有效空首屏未打开，其余为请求断言。`wp6-vext-{green,cross,strict}1.log` 修正后 4 文件 181 例、其余 9 文件 169 例。收紧空游标为显式 null 后 11 例通过，不重复计数。`wp6-vext-{type,lint,build}1.log` 通过。只改 Vue 动作与验证资产，不改协议、原生或后端。
- `wp6-vext-cross-host1.log` 单独导出修复后的候选，复用已核对摘要的 `target-final` 测试对端和受控驱动。Chromium 和 WebKit 各一次真实宿主仅登记、空页无游标订阅、首条消息的实际收取与落库核对通过。既往测试对端不能替代修后节点的同版复验。
- `wp6-vext-main{,-types,-lint,-stat}.log` 本树候选、测试类型、定向 ESLint 和 Vue 边界 7/7。`wp6-source2-links.json` 在入库前核对 31 份文档内 1143 处本地目标，未发现缺失或锚点失效。分批记录以 `git log --oneline d194c78e..HEAD` 和本节为准。
- `8ab6e363` 关闭客户端仅登记问题的双核路径，并纳入双窗口、空宿主和原生接管验证。`wp8-candidate-web1.json` 的六份候选资源与预先导出验证的一致，SHA-256 `9a2cfe9a612729eeac09db0e22a8801cc53982e471b267bfb64a4c0998852292`。`wp6-actual-links.json` 在该提交核对 31 个变更文档中 1145 个本地目标，未发现缺失。
- `wp8-host-all.log` 由本树 Cargo 离线构建实际无头宿主和驱动夹具，测试替代原生壳，加载真实候选。`playwright.host-vue.config.ts` Chromium 与 WebKit 各 23 项，共 46/46。包括原文与上行帧、撤回、历史换代、阅读位置以及 VI-032 无游标订阅后第一条真实消息的单次交付和落库。`wp8-direct.log` 由 `playwright.host.config.ts` 直接核对含封装 262143、262144、262145 字节的实时与旧游标回放，及转义后订阅标识的最大滞后通知，共 4/4。
- `wp6-cut-03.json` 仅用于清退准备。源分支工作台 160 个用例编号在现有 56 个与本变更 150 个定义中均可定位。原对照未单列的 7 项已补齐，56 项均可追溯。旧生产目录 124 个文件，Vue 129 个，共享客户端 9 个。69 个单测文件中 23 个依赖旧实现，4 个独立，42 个面向 Vue。旧端与 Vue 端到端文件分别 11、37 个。实际安装与锁中仍有 `solid-js` 1.9.20、`@kobalte/core` 0.13.15、`vite-plugin-solid` 2.11.17、`eslint-plugin-solid` 0.20.1。静态解析另有两处测试模块引用编译产物，已核实两份生成文件存在。未删除旧断言或切换默认入口。
- `wp8final-scan-{delta,all}.log` 在 `8ab6e363` 按原规则只提取计数。Gitleaks 8.30.1 对 36 个增量提交与包含旧历史的整段分别报告 1、21 项，均退出 1，数量与 VI-023 相同。没有重写历史或调整豁免。
- PV6 Windows 资源严格验证 `wp6-cycles1.log`、`wp6-cycles1-summary.json`（`8ab6e363`）。Release 九轮都完成并释放锁，底层 Rust 用例 1 个通过、152.99 秒。预热后编号 2 的基线为 13 条线程和 143 个句柄，编号 3 至 8 的线程数为 13、15、15、13、12、13，句柄数相对变化 +1、+3、+3、+1、−1、−1。固定的六条共享线程身份未变，但编号 4、5 各多两条运行时线程，末轮出现一条替换旧线程的无名线程。按存量 HINTG-Q02 的严格资源判据脚本退出 1。不能将底层退出 0 当作资源通过，也不足以判定持续泄漏，见 VI-034。
- PV6 `wp8-desktop-tools1.json` 固定重建的 Release m3_desktop_shell 和两件驱动夹具。用 `trial-solid-a.json` 所指已核对的旧入口实际解包对，`wp8-solid-run1-desk.log` 的 DESK-003 通过，冷启首次就绪与总耗时中位数为 1034.35 和 1129.47 ms，热附着握手中位数 5.75 ms。`wp8-solid-run1-window.log` 去掉自动退出后，新根 1439、1401、1379、1384、1385 ms，原根冷启 824、803、713、810、706 ms，热组业务交互 705 至 829 ms，首两组本轮逐项通过。15 次实际操作和 11 次退出锁及端点已核，普通窗口的精确热握手仍未取得。保留 VI-016 原失败。
- IVS-008 `wp8-solid-run1-node.log` 首个独立组按 NPKG-002 实收管理状态，五个新根 506.622、536.979、505.195、490.574、552.676 ms。脚本只测量，退出 0 但有四轮超过原 500 ms 硬门槛。原根复启 71.189 至 90.119 ms，活节点管理附着 10.684 至 16.031 ms。
- VI-021 `wp8-seat-install1.log` 在 `8ab6e363` 的隔离导出按 clients 锁离线安装，原候选六个静态文件摘要与 `wp8-candidate-web1.json` 逐件一致。`wp8-seat-red1.log` 两核鼠标及键盘共 4 例均显示首次上滚使阅读区底边从 497 降至 457 px。先仅固定留白时原点击恢复，`wp8-seat-trial-v04.log` 中 WebKit 在 95% 滚距仍有一个未裁剪按钮矩形与浮条相交 1212 平方像素。按钮中心在 456.8，仍可操作，但下方只距浮条 2 px，点原按钮下半部可能跳底。`wp8-seat-red2.log` 校验半个操作高度，四项均为 2 < 17 px。
- VI-021 仅有待办时按控件高度预留按钮下半部。保持浮条的尺寸、位置与出现条件，其他会话无留白变动。鼠标环境下，相对已显示的旧浮条，阅读区少 17 px，去掉原底内边距 4 px。`wp8-seat-green-{vue,tests,lint,layout}2.log` 构建、测试类型、ESLint、双核布局 18/18 均通过。保留原始点击和未裁剪判据，鼠标新回归首滚即按原坐标点击，键盘仍用定位和 Tab，实收都只有一次。`wp8-seat-trial-v04-2.log`、`testing/ai-qa/artifacts/20261216-2015/trial-seat-8ab6e363-1797444785734/` 中原动作只另指定试验资源路径和输出目录，脚本和合成输入哈希经复核。每核 hit 1/1、gates 14/14。390×600 首滚后阅读区底边 440、按钮中心 415.8、浮条上边 459 px，命中自身，矩形无相交。原 Vue 同条件对照的问题继续保留。
- WP6 `pkg-vue2-a.log` 在 `8ab6e363` 从干净提交验证中间版，独立 assembly SHA-256 `3667150289817c0f6cbd6e4ed55c6aa0d6f07e4e650f723ad155d3e68630211a`，15 个 MSI、27 个输入反例和 9 个表结构反例通过，网页同 `wp8-candidate-web1.json`。从普通 MSI `0140b1cec8205693af4fd3e7d73845bdecb5e9ce9611a8650180ea6bd0f1b11b` 核对实物 `trial-vue2-a.json`，独立节点 `248a9421…`、桌面 `87dd5fbe…`。
- `wp6-External{Register-3,Send-2,Preview-3}.log` 对上列实物使用三个隔离根，普通 WebView2 双进程和受控下行。均读取两页且预览一次，恢复数 1、1、0，含对照的总回合数 1、2、1，会话数 2、2、1。VI-032 原两次失败路径的实际回归通过。仅登记未发新回合，带消息接管只发一次，纯预览未登记。未代签已授权厂商账号。当前批无后端、协议或打包改动。
- VI-021 合回本树，组件与用例逐字核对隔离试验，`wp8-seat-confirm-{vue,preview,types,lint,guards}.log` 候选、预览、测试类型、ESLint 与 7 项边界检查均通过。后续仅复核受影响路径。
- `5d72d325` 仅调整 Vue 阅读区有待办时的留白并强化回归，不改后端。`wp8-candidate-web2.json` 的 6 个文件与隔离试验逐一一致，网页摘要 `8acecaf12eb4022e17d35db35bedf60f5a25c6ba041f167b890ae3f85b8cf011`。`wp8-seat-replay.log` 在干净提交按原动作重放 V04，`testing/ai-qa/artifacts/20261216-2015/rerun-5d72d325-1797445147586/` 的 hit、gates 及对齐、悬停对照在两核均无候选失败，保留原版反例。`wp8-seat-both1.log` 布局、列宽、时间线、审批和子代理 60/60。VI-021 的开发修复已按原判据复核。
- `trial-vue3-a.json` 从干净构建的普通样本 MSI `a51a79e3f477e831d825be91a0b901fa6eb5519ae626d2e7c2baa9fdd71e7a6a` 提取，节点 `808ed876…`、桌面 `d11e41e5…`。`wp8-entry-guard-current.log` 活跃占用和退出后唯一节点通过。`wp6-SharedApproval-2.log`、`wp6-SharedQuestions-3.log`、`wp6-SharedChild-5.log` 在此对二进制上复核与待办相关的双窗口操作。调用交叠，分别相差 0.003、0.021、0.014 ms。两端裁决一致、重开历史与下行一次性实收通过。子域详情只读，主画布可操作。
- PV4 跨平台补证（`5d72d325` 主执行者，2026-12-16 18:21 至 18:33 UTC）。`wp8-available-platforms.json`，本机为 Windows x64，无已装 WSL 发行版、Windows Sandbox 或本轮专用可回退安装机。Linux x64、macOS ARM64 已有 Rust 1.98.1 标准库。按 #594 仅复用后端专项保留的固定版本发行输入，在 `D:\auri-vi-20261216` 下隔离复制、解压、编译与执行。独立结果不可继承。
- `wp8-zig-verified.json` 对照 ziglang.org 官方索引核验 Zig 0.17.1 Windows x64，`wp8-guest-fetch.jsonl` 记录各权威下载地址、时间和文件摘要。以 Debian 官方发布密钥和归档密钥核验 trixie 13.8 固定发行的 InRelease，三签均有效。初次使用 Windows 绝对密钥路径被 Git gpgv 拒绝，改相对路径。通过签名索引验证 Packages、内核清单及 258 个原始包。`wp8-guest-{signatures.log,debs.json,pcs.json}` 分项保留。Windows 同名目录和符号链接解压失败改用独立子目录及同源目标的实际内容。pkgconf 3.0.11 对照 MSYS2 1~3.0.11-2 发布摘要和包内硬链接目标，重建 172 个目标配置，未设空库或绕过库版本检查。
- `wp8-cross-dev1-{backend,desktop,default}-{linux,mac}.{json,jsonl,log}` 与 `wp8-cross-inputs.json`。按 `cargo check --locked --offline --target <target> --all-targets`，11 个后端包启用全部特性，`auriga-desktop` 分默认和全部特性。每平台后端 78 目标，两次桌面各 22 个本地目标，其中桌面包各 9 个。6 组退出 0，默认无 in-process，全特性才含。核对当前工作树、编译器输入、Linux WebKitGTK 2.52.6 和 GTK 3.24.49 的实际查询目录。交叉检查没有在目标平台运行桌面。
- 交叉检查的 ts-rs 仍提示一项 `deserialize_with` 属性无法解析，未编辑生成物。`wp8-guest-elf1.log` 首轮以 link.exe 命名的适配器被 rustc 当作直接链接器，Zig 无法解析 `--as-needed`。核对程序摘要，沿用同一适配器的 linux-gcc.exe 名称，按编译器调用。`wp8-guest-elf2-args.json`、`wp8-guest-elf2.json` 记录原依赖锁、7 个 Linux 可执行文件及摘要。QEMU Windows 20260811 安装文件经 qemu.weilnetz.de 所列 SHA-512，解压工具 7-Zip 26.06 经发布方 GitHub 记录核验，只解压运行，无安装。
- `wp8-guest-probe-run.log` 中 BusyBox 的 ps 不支持 -p，改用包内 /usr/bin/ps。`probe2` 通过。`wp8-guest-lease{1,2}-{manifest.json,run.json,run.log}`，QEMU TCG Debian 6.12.117+deb13-amd64，仅回环，无磁盘挂载和宿主目录，普通用户，内存环境随关机销毁。第一组 IVL 展示库 10 项、节点库 5 项、远程和本机旁路 2 项通过。另 15 项均未启动宿主，退出 101。`lease-diag{,2}` 确认 `receipts.rs:512` 平台密钥保管，客体无桌面密钥环。只在一次性来宾采用[Linux CI 测试配置](../../../.github/workflows/ci.yml#L144)，15 项原样复验全过，分组为 5、3、5、2，含 DREG-005、HINTG-008、IVW-017/018、迟到事务与正式引用。合计覆盖 32 项。未变更产品或宿主用户环境，仿真不计 Linux 原生通过。VI-015 后续仍按三平台和独立证据判定。
- `wp6-Upgrade-6.log` 使用上述普通 MSI 的解包对和独立保留的 `d194c78e` 成对程序，在同一隔离根完成旧→候选→旧→候选。实际 UI、身份、历史、备份和受控下行均通过，四段分别保留 3、6、6、6 个事件。两次进入候选时 147、167 ms 可见历史。自动退出条件下既有根各五次，基线与候选首次就绪中位数分别为 537.79 和 431.36 ms，不代替安装事务或普通窗口实测。
- PV6 `wp8-solid-run2-node.log` 与 `wp8-vue-run1-node.log`。另组预热后普通独立节点新根原入口 555.846、534.524、522.298、536.955、527.875 ms，候选 532.490、501.423、524.103、595.393、484.003 ms。分别 5/5、4/5 超过 500 ms。两套入口的 Rust 源相同。脚本退出 0，逐轮指标失败，VI-016 继续保留。未转换保护方式，也未修改启动逻辑。
- `wp8-vue-run1-{desk,window,recover,active,approval}.log`，候选 DESK-003 五轮冷启首次就绪及总耗时中位数 1021.94、1106.45 ms，热附着握手 5.94 ms。普通窗口新根分别 1570.70、1447.29、1576.03、1406.30、1423.49 ms，2 轮超限，原脚本退出 1。原根冷启 720.00 至 790.86 ms，热组只复用一个节点，实际交互 636.40 至 661.87 ms。三组共 15 次可交互，11 次退出均确认端点关闭和锁释放。VI-017 普通窗口精确握手仍未知。手动重连与离线关闭、任务进行及审批中的重开和驱动退出均通过。
- `wp8-cross-clippy-1-{x86_64-unknown-linux-gnu,aarch64-apple-darwin}.log` 全工作区、目标、特性与 `-D warnings` 两项通过。`wp8-guest-plain1.log` 按 `cargo build --locked --offline --target x86_64-unknown-linux-gnu -p auriga-node --lib --bin auri` 单独编译，正常特性图无桌面依赖和 test-support。`wp8-guest-cli1-run.log` 仿真客体仅携带该版 auri 程序，未装 GTK 或 WebKit。仅回环，按上述 Linux CI 的一次性密钥配置，无图形会话。先后两次前台启动进程不同，独立 CLI 管理状态实收版本 0.1.0、协议 1、无会话、远程关闭，身份和指纹不变。每次停机均确认进程退出、端点离线、两库仍在。没有在客体尝试绕过 BR-08 的原生图形门禁。
- PV4 `wp8-workspace.log`、`wp8-build.log` 的 Windows `cargo check --locked --workspace` 和 `npm run build:rust` 通过。`wp8-affected.log` 按 `cargo test --locked --offline -p auriga-node --all-features --lib` 并显式选择 embedded_lifecycle、headless_session_loop、m2_lifecycle_external_backup、m3_daemon_startup_and_trust、m4_keyvault_trust_and_pairing、m4_remote_gateway_and_tls、m5_remote_notifier_and_hpke、process_recovery、queued_prompt_lifecycle、session_recovery、storage_integration 两线程回归。12 个目标共 413 过、12 忽略，真实账号、授权设备、专项性能及资源、管道子进程未在本命令中执行。与定向命中重叠，不能累加为新增用例。`wp8-consumers-outside.log` 独立 Cargo 根的 DREG-003/014 正反例通过。
- `wp8-special1-*.log` 在 Windows 先独立构建 auri，再分别构建普通桌面和显式 in-process。正常依赖和特性树只有显式版含节点，两版均无测试特性。DESK-018 再握手与权限检查通过。`wp8-special1.json` 核验成对程序，`{ordinary,explicit}-path-1` 两种二进制各走三个实窗诊断组，启动、原根重开与热附着路径均使用独立节点，三项独占文件受保护，驱动退出。诊断每组仅一轮，不作性能或显式内嵌通道的通过依据。
- `wp6-Queue-2.log`、`wp6-Compose-4.log` 与 `wp6-Frames-5.log`，用同一解包版本、不同 Windows 隔离根。待审批三条排入、第四条保留未送，取消后 6290 字节完整回填。编辑回退核对两轮 6287、6290 字节与 1023、1024 字节预览、确认后实际下行与文件不变。主子详情 2097188、2097191 字节，动态追加失效、UTF-8 分界和末尾一致，只有一次受控输入。
- PV2 `wp8-current-scan-{delta,all}.log` 保持 Gitleaks 8.30.1、全量脱敏及原豁免。`5d72d325` 增量 37 个提交报告 1 项，含旧历史范围报告 21 项，均退出 1。`git rev-list` 该范围 712 个提交，扫描器自报扫描 703 个，`wp8-current-scan-coverage.json` 另列文件变动统计，不对计数差作未证实的归因。VI-023 与后端 BR-07 保留，不清洗历史。`wp8-portable-inputs.json` 留存本轮交叉和仿真工具、入口与来源记录的 37 份摘要，供另验时复核原始输入。
- PV1 `wp8-locked-ref.log` 于 2026-12-16 18:54:47 UTC 再查 origin，三方与上列提交一致，整合分支仅本地。`d194c78e..5d72d325` 共 390 文件、增 60848 行、删 631 行。仓库与各包的 Cargo 配置及锁、公开协议、Harness API 和 Tauri 目录无差异。`wp8-seat-links-links.json` 复核 31 份文档中 1145 个本地链接与锚点，无缺失或失效。
- R-02 `wp8-overlap1.json`、`wp8-retain-overlap.json`、`wp6-Concurrent-7.log`。`5d72d325` 的 Release 测试观察版，原网页摘要同 `wp8-candidate-web2.json`，仅测试版加入交接观测后为 `f95425a7ba9daa332c3941133db1d6a2bc7b2f37153d6dc24400118a77a0ca2c`。WebView2、独立节点与受控 Codex 和 ACP 双流。连续刷新十次，五次延迟旧页退订，交叠时旧页分别收到 25、25、24、24、34 帧。11 页逐页均有 4 个活跃、12 个空闲和 12 个释放标记，1 个有效订阅、1 个作用域、0 重复。另一流结束前累计 349 块，原审批可继续，单次交付和离线完整历史通过。保留原 Tauri 实现。
- PV7 `5d72d325` 的两份干净导出在隔离目录分别构建。`pkg-vue3-{a,b}.log` 的 assembly SHA-256 依次为 `2c14be7b5e55a6077864c0c3783f099763f4533a08a70d853bc60dfaf5052f58`、`41320731bf688dd19ac8430e409a1feab47c43085ec0cf9bf9f3731f228950ea`。每份均核对 15 个 MSI、27 个输入反例、9 个表结构反例、11 个事务模型和 10 个日志故障。`pkg-verify-read-vue3.log` 的独立摘要回读退出 0。`pkg-vue3-facts.json` 另核对 30 个 PackageCode 互异、程序各自匹配、反例集合相同。`pkg-vue3-wrong-anchor.log` 和 `pkg-verify-reject-seat-as-old.log` 分别核对串用另一套摘要与误作旧入口的拒绝。未执行真实安装维护。
- `pkg-read-vue3-{summary,bytes}.json`。两套普通样本 MSI 摘要依次为 `a51a79e3f477e831d825be91a0b901fa6eb5519ae626d2e7c2baa9fdd71e7a6a`、`3e0cd20cb8d6fb04d134ba39f6094a23ed0de41988068331478bbc7e46d0e462`。两套网页各自与 `wp8-candidate-web2.json` 一致。节点、桌面全文件各有 24 字节差异，均为 COFF 及 3 个调试记录的时间戳各 2 字节和 PDB 标识 16 字节。两组 `.text` 分别相同，无其他字节差异。未宣称位级复现。
- IVW-022 `wp8-seat-soak1.log`、`wp8-seat-soak1-{rc,summary}.json`，`5d72d325` 上独占执行 `pwsh -NoProfile -File testing/suites/desktop-workbench/vue-soak.ps1`，先保存内部命令退出码 0 再提取摘要，日志摘要相符。4/4 通过。Chromium 159.0.8154.6 与 WebKit 27.2 各采集 31 点，586、460 轮，5870、4610 次历史分页，逐点各一个活动跟随，最大漂移与回收后旧样本存活均为 0，各释放 21 份历史。
- Chromium 文档、节点、监听数逐点为 2、5490、495。回收后堆从 11714 到 13150 KiB，峰值 13152。WebKit 同一网页进程专用内存从 408552 到 717988 KiB，区间 379308 至 732952，期间多次回落。未提供堆、DOM 与监听细项，不补零或折算为增长预算。VI-027 旧记录不改。此次补验和交接仅更新计划与任务，无新增后端、原生或打包行为变更。

### 首轮问题开发复核

- `03a0cf7f` 登记 EX-05 和 6.4 至 6.9，不改产品、规格和原验收标准。`wp7-r1-ledger-{suite,spec}.log` 双校验通过。
- EX-05 只在 `crates/node/tests/m4_remote_gateway_and_tls` 增加合成 HTTPS 重配对回归。先由原设备收到正文准入，再在同一宿主同一设备换授权，核实旧响应 401 且无正文回显，无临时行、文件或引用。以原标识重新暂存，复用既有完整交接验证 4 项唯一认领、重复拒绝和两次受控下行实收。无新增后端产品改动。
- Windows `wp7-ex05-https1.log` 的 `sideband::ivl_003_https_replace_same_device_authorization_before_body_commit` 精确 1 项、过滤 13 项。`wp7-ex05-group1.log` 全组 14/14，`wp7-ex05-fmt1.log`、`wp7-ex05-clippy1.log` 的工作区格式与该目标全部特性 Clippy 无告警。SQA-R1-05 交原 reviewer 验收后再关闭。

- `05022782` 保存 EX-05。后续 6.5 至 6.8 是并行客户端修复，不改后端、原生壳或公开合同。以下为开发结果，独立复核前问题仍为 open。
- 6.8 对照 VMSG-001、VPRD-002。当天不再省略本地月日。初开会话后的工具栏、窗口等可只改变阅读区高度，现同一观察器兼顾容器与内容，手动上滚仍按锚点。修前 `wp7-ui-r1-red2.log` 两内核共 4 败 2 过，底距 100 px，当天仅有时分。`red1` 启动命令的筛选表达式被误拆，未计用例。`05022782` 隔离客户端加本组及引用正文修复，`wp7-{vue,preview,tt,ui}-r1-green1.log` 两次构建、测试类型及两内核 44/44。
- 原 R1-VIS-01 的静态回放脚本和原包摘要只读复制到 `lead-r1-fixed/`，开发联编的候选与旧摘要不同。`wp7-v04-{wall,moving}-r1-a.log` 在 Chromium 的两档宽度、三主题，各 6/6。首次和稳定底距均为 0，首次滚动后授权控件命中、重叠 0，每次单次送达。

- 6.6 在 `96b8ae1b` 上分别校验目录、跟随与草稿的失权处理，以及平台启动结束后的窗口生命周期。T7-03、05 和 SQA-R1-04、06 均只改客户端。归档、恢复及删除在同一连接区分预检失败、拒绝和未知，保留推送先于回执的成功与原生删除失败提示。换代或换目标后忽略旧结果。
- `fix-identity/red-*.log` 保留失败。`complete-*.log` 入库 185/185，原失权 6/6、管理回执 4/4，另 6 项附件交 6.7。`wp7-auth-stage-{types,unit}.log` 按本次暂存区隔离核对类型和 103/103。`wp7-lateexternal-r1-a.log` 中间候选的窗口生命周期及外部接管两内核共 42/42，含卸载后迟到平台、正常启动和保留页。终版构建另查。

- 6.5 接续 `cd8bba22` 的连接与选区隔离，按 SQA-R1-01 至 03、T7-01、02 校验主子域带缺口拆轮、完轮双位置、固定补齐、换代与零轮。已有缺口重复暂停曾使并行子页失效，`fix-history/red-overlap-*.log` 单独复现，显式浏览同一缺口不重复中断。超过换代预算后等用户重读。无重放，未改后端。
- `fix-history/` 保留各阶段失败与开发复核。`wp7-history-stage-{types,unit}.log` 暂存快照测试类型通过，5 文件 178/178。`wp7-prb-{history,resets,recovery}-dev1.log` 原反例共 24/24。`wp7-host-gen-r1-a.log` 真实 HeadlessHost、受控驱动，两内核断线与换代 4/4。挂起旧页时，新代按零位订阅，控制端只写一次全新输入，释放旧页后内容不回退。订阅计数为断线 3、换代 4。

- 6.7 接续 `32e1fab1`。T7-04、SQA-R1-07、09 只改客户端。业务拒绝后缺乏租约时点的旧附件可见且不可再提交或释放，未派发的暂存仍可释放。外部接管仅为显式扩展键复核声明，逐键重选或清除。预检中的预览关闭释放原连接暂存，不能锁住新预览。提及只提取匹配的路径，保留分隔空格、缩进和尾部换行，选区追问仅用 trim 判空。
- `fix-lease/` 8 个入库文件 221/221，最终再核对外部与回执 70+20。`wp7-text-r1-red1.log` 输入 6 败，`wp7-text-r1-green1.log` 隔离复测 47/47。`wp7-host-text-r1-a.log` 真实节点加受控驱动，两内核 8/8，纯文本 30 字节、选择与手输各 62、行引用 68，界面、出站与驱动摘要相符。未使用真实用户正文、付费推理或额外预热。
- `wp7-{types,static,build-vue}-r1-a.log` 中间版接管的可选回执类型收窄失败，改为先判拒绝和未知再用成功回执，`wp7-{static,build-vue}-r1-b.log` 构建与静态 26/26。`wp7-prb-*-dev1.log` 原 7 组共 57/57（含先后阶段）。`wp7-r1-product-unit-a.log` 合并后 71 文件 1081/1081。全量与独立复核另列。

- `18b4ae3b2941bf671e642ad9093a7af89547b2c2` 冻结本轮受影响的产品和入库测试。相对首轮提交共 6 个提交、44 个文件，产品仅涉及 Vue 和共享恢复。`wp7-impact-fix.json` 对照 15 处未变的依据与构建输入，Rust 仅新增 EX-05 测试。`wp7-current-refs.json` 于 2026-12-16 23:57 UTC 核对三方远程分支仍同冻结值，远端无整合分支。
- Windows x64 独占执行 `npm run check:rust`，`wp7-full-rust-fix1.log` 退出 0。格式和全特性 Clippy 通过，库与程序 803 过 4 忽略，测试阶段 1387 过 46 忽略，文档 34/34，另有自定义协议 33 项。按命令计次，含重复，分阶段按 `wp7-full-rust-fix1-report.json` 与 3 个 test profile 边界互核。原始分组脚本误将无标准测试行的自定义目标排队，旧 JSON 已标废弃。生成宏的既有 ts-rs 属性解析提示仍在。原 R1 失败的 agy 恢复 2 项在同一次全量中通过，保留首轮失败。
- IVL-001 至 005 在上述 Windows 日志的不同用例数为 3、5、7、9、4，另命中 IVW-018、DREG-005 同主体重连、HINTG-008、TRNS-006/007、IVW-017，全部通过。IVL-003 包含新增 EX-05。`wp8-cross-r1fixed-*.json` 和 `wp7-cross-lint-*.log` 的 Linux x64、macOS arm64 后端 11 包与桌面默认、全特性检查及工作区 Clippy 均通过。另在仅回环、内存盘、UID 1000 的 Debian x64 QEMU 客体补入 IPC、HTTPS 迟到上传和同设备重配对实测，3 过 11 过滤，见 VI-036。均不能代签两原生平台，VI-015 未解除。
- `wp7-full-web-fix1.log` 的 `npm run check:web` 退出 0。静态和工程约束 26/26、单元 1081/1081、构建隔离 3/3，SolidJS 与 Vue 在 Chromium、WebKit 各 58、257 项，合计 116、514，全过。三份资源摘要在 `wp7-{solid,candidate,preview}-web1.json`。`wp7-late-window-r1-b.log` 的正常启动、保留页面和迟到结果双核 6/6，结束时监听均为 0。`wp7-v04-{wall,moving}-r1-c.log` 的最终资源重放 12/12。
- VI-035 隔离后，`wp7-host-vue-r1-c.log` 的真实 HeadlessHost 加合成驱动、双核候选 46/46，`wp7-host-text-r1-c.log` 的受控驱动原始字节 8/8，`wp7-host-real-r1-c.log` 的底层帧 4/4。只替代指定驱动及浏览器桥。未据此认定真实账户、输入法、设备或安装服务通过。
- `wp7-cut-04.json` 用与上次一致的清点脚本。原 Vue 160 个编号无遗漏，旧工作台 56 项无漏映射，本变更 150 项。仍有旧入口及 4 个直接专属依赖，旧源码外两处框架导入在构建、扫描配置，未清退。`wp7-scan-product.json` 复核同版 Gitleaks 8.30.1 与未改规则，本轮 6 提交 0 命中，全整合 44 提交 1 命中，全历史 21 命中。后两项返回 1，VI-023 未解除。
- `wp7-package-summary.json`（SHA-256 `134dec2a4271b24e84008bc995ca6115a05765010c9975e40ea4195f7f9e682d`）。以干净 `18b4ae3b` 分两次独立构建普通桌面和候选，各次分别回读 15 个 MSI、27 个输入和 9 项表检查，60 个制品与产品码均唯一，程序、网页与清单摘要一致。两次构建的网页分别一致。`lead-r1-fixed/pe-compare.json` 记录两套入口的节点、桌面及跨入口节点五组比较，每对可执行文件原始 23 或 24 字节不同，扣除时间戳与调试标识等构建信息后无其他差异，不宣称逐字节可复现。`pkg-verify-reject-{vue4-as-old,solid2-as-vue}.log` 两个异入口回读均以 `wrong-workbench` 拒绝。未实装。

- 原 tester 独立校准记录 `tester-split/scope-map.json`（SHA-256 `0f353dbe8a3a4ba8c4d359a625119c66e2734e060a686795e17b613bff7cefec`）。796 个原编号中，431 个仅核对适用整合分项，358 个另有待举证的发布条件，7 个仅有实装或受限真实矩阵（IVS-014、015，NPKG-010 至 013，HINTG-018）。全部原失败仍有整合核查。按受影响路径选择执行，区分原专项责任，不将适用性判断计为验收结果。`073e6a54` 记录 D-13 编码前核验。`43b8fa9d` 补 EX-06 及原 tester 的两条 IVS-009 断言，原两位审查者复核通过，无新增高危，未触发本次规划 R2。
- D-13 规划快照 `d1256f45d3e01ec2c555bfe60050c399d56ff3b5`。`d13-pre1-{suite,spec}.log` 的 150 项增量、全仓 114 项归档及 376/376 长期场景映射均通过。`d13-pre1-links.json` 的 33 个文件、1224 个引用未发现丢失或失效锚点。split_tech、split_sqa 分别核对 `18b4ae3b` 至该版本 14 份规划、文档与用例。两人均独立确认原 796 行未变，承接 50 个失败与 368 个未完整执行的编号无重漏。首轮集成交付结论不变，R1-HAPI-01、NPKG-Q01、VI-017 须继续按实际适用范围核实，不能凭基线同样失败或缺测放行。本次调整未更改后端或工程规则。

- EX-06 独立提交 `0c9f4ec5`。`wp7-ex06-{check,lint,logging,fmt,desktop-attach-metrics-tests,workbench-navigation-tests,workbench-window-tests}.log`。桌面全目标全特性 check、Clippy（告警视错）、日志单测 1/1、格式、计时及控件检查通过。只调整桌面普通窗口的可选诊断，未改 Rust 后端。普通窗口每组逐轮重建实测另记。
- R1-HAPI-01 用 `wp7-frozen-c.json` 在仓库指定的 Rust 1.98.1、同一离线锁、独立消费者工程及原独立检查源下交叉构建并执行。`3150544e` 样例原 blob `6f55accc` 在 `e20b27c2` 成功，`45d15eef`（#582）、`d194c78e` 和 `18b4ae3b` 均在第 100、149 行缺 `background`、`display`，E0063、E0027，退出 101。后端基线样例在后三版均退出 0。前两轮 a、b 分别因导出换行和目录外工具链未固定未成测。旧 Rust 调用方源兼容问题确认先于整合，保留失败，不能从当前样例推断原例通过。未修改 Harness。
- `wp7-native-*-1.json` 和同名日志。成对 `18b4ae3b` 候选包内程序在 Windows 实窗 21/21 组通过，每组一个新隔离根、命中一次、退出 0、未见本轮活动进程。含真实独立节点、实收、双窗、两类审批及重启、工作树、配置与 `d194c78e` 同根四步版本往返。`wp9-restore-pre1.log` 另对首次旧版与往返后的合成副本使用测试库恢复，成对 CLI 校验、重开，主记录 1/2 个会话、3/6 事件，原文及身份轮换符合预期，源摘要未变。该两份无附件，未代签带附件恢复、本人终端恢复或实装。

- IVW-023 非空瘦身。`wp7-native-Compact-b.log` 以 `18b4ae3b` 普通候选实窗、独立节点和既有静态 ACP 驱动实跑 3 轮，1 份归档、工具原文 65554 字节。取消保持，确认后仅 1 项，逻辑 64620、外置 37 字节。重开仍有首条输入、主子各一条回复及终态，未多发。空集对照见 `wp7-native-Maintenance-1.log`。首轮 a 因专用脚本路径衍生的前置校验未成测，b 核实了实际计数脚本。只加入独立验收资产，未改壳或 Rust 后端。

- EX-07 仅新增桌面 Rust 集成测试。`wp9-m4-first.log` 两项增量通过，初版整组 11/11，Clippy 首轮因 4 个断言形式失败，补充脱敏分项提示后 `wp9-m4-{fmt2,lint2,check,full2}.log` 全过。真实回环 TLS、宿主测试授权、原生连接池和本机附着槽下，三节点同标识不同内容。远端首段 206，撤权和断开后下一段分别为 403、503 且空体，本机同段 206。A 断线时 B 继续收到更新，A 新代同号订阅在旧代退订被拒后继续收到真实改名，合法退订有关闭回执，另一订阅和 B 仍实收。按顺序核对列表、回执及队列，无多余帧。窗口接收端、断网中继和冷驱动为替身。不改壳生产代码和后端，不抵扣独立设备与实窗证据。
- EX-06 在 `95fa0eb2` 重新核对 `wp9d-{candidate,solid,preview}-web1.json`，6、4、6 个文件及总摘要与 `18b4ae3b` 一致。`wp9d-obs-normal.json` 为无观察脚本的本地 release，`wp9d-timing-p1-local-window.jsonl` 单轮诊断普通热握手 5.7167 ms，新根对话 1649.9614 ms 超限，保留失败，不作正式五轮。VI-026 的 `wp9-probe-a.json` 在全新根用原验签 Codex 0.172.0，零登录零推理，单次原生握手 400.5 ms，首屏 2.5 ms、11 个有效模型；仅说明独立协议输入，不能代替宿主矩阵。

- EX-08 测试源码单独入库。`wp9-restore-build-b.json` 固定来自同节点树的 `test-support` 和独立工具，未改 Rust 后端、正式 CLI、壳、工作区或依赖。`wp9-restore-tracked1.log` 用 `18b4ae3b` 候选的四段往返根复验两份合成副本，原文、1/2 组关闭凭据、身份轮换和重开符合预期，源哈希不变，无附件。`wp9-restore-reject-{input-upgrade,worker}.log` 对伪预期摘要均在创建目标前退出 2。只走测试接口，本人终端未执行。`wp9-restore-links.json` 核 1231 个链接通过。
- **勘误，第二次运行的版本归属失效，保留原记录。** VI-026 在 `d194c78e` 与 `c29c132c` 分别从独立 Git 导出、同锁同工具链生成测试目标（`wp9-pair-a-*.json`）。`wp9-real-*-a.json` 以同一原生程序和独立空根执行，ACP-038 各过，原 `real_capability_cache_matrix` 各 1 项失败、退出 101，用时 2.99、2.91 秒，均在谈妥能力检查处返回 `missing negotiated capabilities`。没有登录或推理。首个失败发生在检查缓存计数之前，不推断缓存命中。
- **勘误，D 组复用了旧版，保留原记录。** NPKG-Q01。`new-path/Deep-{C,D}.jsonl` 按上述两构建单独复测，各 5 组。DAEM-005 同根兼工作区在 237、238 字节各过，264、282 各在就绪前退出 101。各自工作目录独立探针均为短根成功、普通与扩展长根分别 267。分离工作区另过 264、282、1060、1120 和 Unicode 480 单元 / 1264 字节组。未据此逆推原专项早期失败的唯一原因。首轮 A 的末个子进程退出可见性检查中止，补本作业内进程句柄的有界退出等待后两轮均无残留。
- `new-path/Release-{E,F}.jsonl` 采用 `d194c78e` 和 `95fa0eb2` 普通 release 节点、相同工作目录长度。各 13 根两种表示，合计 52 次。与启动参数相同写法的状态、身份、冲突锁、停止、下线和释放各 52/52。跨普通和扩展数据目录的 status 各 0/26，改变日志表示不触发同类失败。Win32 文件实体分项各 8/26，包括长根普通名未取到与首启控制库共享内存文件未见。两份严格全断言均 0/26，保留失败。

- **取证更正**　版本标识以独立制品为准。初次两版导出复用了 Cargo 目标路径，`wp9-pair-a-c29c132c.jsonl` 显示 4 个程序和宿主、节点均为 fresh，4 个二进制与旧版一致。作废 `wp9-real-c29c132c-a.json` 和 `new-path/Deep-D.jsonl` 的新版归属；保留全新目录构建的 `wp9-pair-a-d194c78e.json` 及旧版结果。重新导出并强制全新目标目录，`wp9-pair-b-c29c132c.jsonl` 中上述 6 项 fresh 均为 false，4 个摘要与旧版均不同。`wp9-real-c29c132c-b.json` 生命周期通过，矩阵失败 101、2.89 秒。`new-path/Deep-I.jsonl` 同根 237、238 通过，264、282 就绪前失败且旁证 267，分离工作区 5 组均通过，残留为零。Release-E、F 使用各自产物，无上述复用。
- VI-026。`wp9-mux-run-{a,b}.json` 使用工作区多路协议客户端、已验签同版原生程序和全新隔离目录，分别显式指定空 Codex 测试目录、按原矩阵使用隔离 HOME 对应的默认目录。前者 2572 微秒 11 个有效模型，后者能握手但 `model/list` 本地两秒超时。均只启动 1 次，三帧、零提示、零路由、注册表排空且进程退出。没有改变运行时配置或阈值。该对照用于定位原失败，不代签缓存测试。
- IVW-023 文件组。`wp9f-obs-files.json` 对应 `b7c3a17f` 专用观察副本，原网页资源摘要未变。首两次实窗交互均完成，离线检查分别漏计历史段与误用普通外置文本前缀，保留失败。按 `segments.rs` 核实两个独立引用、`diff_text` 锚点、`tz-seg-` 压缩段与 `df-` 可见差异原件。`wp9f-native-Files-3.json` 记录修后的离线脚本摘要，全组通过。独立仓库两个提交、第三份实时内容，20001 字节历史原件、当前和基线各两段 206、字节与跨段中文一致。反向选行、内存复制、两个草稿引用和定位后无额外下行，只有 1 次显式输入。`wp9-files-pure2.log` 3 组正反例。Shift 单击为程序事件，未读写系统剪贴板。本次只改验收资产，未改后端。

- `wp9-probe-c.json` 仅独立观察同一份首屏直到返回，478 ms 完成握手，列表 2834.5 ms 才收到，9 条有效，超过产品原限；保留失败。未发提示、登录请求或其它请求，未保存模型或原始响应。两个未显式指定驱动目录的测试根未见默认 `.codex` 子目录，不能据此证明原生程序实际选取的配置来源。停止未显式隔离的原生调用，禁止检查用户目录。后续仅在明确隔离的驱动目录或独立账户下做补充，不把显式隔离对照替代原用例。

### WP7 首轮独立验收

受测提交 `974407c2d362eda6992742759153f4c44de6cd60`。acceptance 在 Windows x64 的干净工作树独立执行。详细证据在 `testing/runs/integrate-vue-workbench/tester-r1-974407c2/`。下表文件名均相对于该目录。`index.md` 汇总，`recheck.md` 提供定向命令，`scope-platform.json` 分列平台，`retention.json` 记录隔离根。`cases.json` 的 SHA-256 为 `957b45864abe6bb2aed370b52c228af47cbd44d42ef9cc9b4ae2d7eb142e216c`。复核其 796 个编号全部唯一，与仓内定义逐项匹配。独立验收阻断。受测提交相对 `5d72d325` 仅更新计划与任务。

| 受测范围 | passed | failed | not-run |
| --- | ---: | ---: | ---: |
| 本次增量 150 | 108 | 28 | 14 |
| 主归属工作台 56 | 30 | 2 | 24 |
| 其他对照及关联 590 | 240 | 20 | 330 |
| 全部记录 796 | 378 | 50 | 368 |

其他对照含历史规则及扩展项。按具体影响分别判定，未将其他专项的所有项目设成新增工作包。`not-run` 包括只完成一部分前提的项目。已执行失败优先列 `failed`。独立 R1 台账保留此前失败，后续按修复版本复验。

- 后端 `d194c78e`、Vue `fc0232cf` 和主干 `8e94db30` 均经 `refs.log` 与远程只读核对，整合分支仅本地。主执行者的 `lead-provenance-974407c2.json`（同级上层，摘要 `0edf55ce502c6296b2effa3d10df512750e7d1367fac7956ae29ace6991d69ec`）记录 38 个线性提交、390 条差异、473 个不同证据路径及三次视觉取样目录的文件摘要。#594 两个 Git 补丁指纹因 AGENTS.md 既有推送与 PR 约定的上下文不同，12 个文件剔除上下文的增删行和路径完全相同。原 Vue 115 个文件中 69 个原样、46 个适配、无缺失，另增 14 个。仅留摘要不能证明检查通过。
- `web-full.log` 静态 26、单元 950、构建隔离 3。独占双核复核旧生产 116、候选 502、真实宿主帧 4 及 Vue 宿主 46 项均通过。两核各 30 个测量区间和起点，714、558 轮，锚点最大漂移 0，回收后无存活样本。266 组视觉配对、908 帧同条件对照，另有首开 13 px 底距失败。独立 57 项补充模型测试有 37 败、20 过。真实宿主与受控驱动补充出站核对 6 败、2 过。迟到启动回调双核各 1 败。不能由原始回归成功替代。
- `rust-full.log` 原始全量 1452 过、2 败、13 忽略。与前端有并行负载，分时重测 agy_mode_restore 两个失败项均过，补跑未及分组 543 过、33 忽略，文档 34 过。保留原退出 101。Linux x64、macOS ARM64 交叉检查和 Clippy 通过，Linux 仿真协议 45、租约及存储 34、平台 41 项通过。原生跨平台未完成。
- BR-02 在 `89702aa0` 还原行和文件同失。`974407c2` 的 Windows 三序、迟到、跨主体、正式引用、重开和真实壳重连均通过，IVL-003 远程补验证据见 EX-05。VI-015 的原故障在本机已消失，IVW-018、IVL-001 至 005 因两原生平台缺失总体仍为 `not-run`。保留正式切换阻断。无新的后端产品修复依据。
- 普通候选 20 组 Windows 实窗、观察版 6 组。普通 Concurrent 200 块，另组 Overlap 348 块，10 次刷新中五次延迟退订，共收旧帧 132、旧增量 116，无重复，未覆盖 T7-03 的卸载后迟到回调。旧→候选→旧→候选四段历史 3、6、6、6，重新进入候选 168、166 ms。两入口各两组 MSI，60 份样本、900 张表、68 份映像。核对代码段和各自摘要，双份二进制差异只在时间戳与调试标识。无安装事务实测。
- 原阈值下普通新根独立节点旧入口超 5/5、候选 4/5，窗口交互超 3/5、4/5。普通窗口热握手未取到。两版本资源外层、长根进程和冻结旧 Harness 示例仍有失败。真实 Codex 0.172.0 生命周期通过，能力协商失败。agy 1.5.25 无登录探测通过，另备 Pi 适配器有 2 条 high 未运行。项目 npm 审计与 Rust 供应链通过。历史扫描 21 个告警包含基线 20 及本次区间 1，均保留。真实授权、真人配对、付费回合、系统输入与安装条件未齐。未动用户数据或改写历史。


| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| IVS-001 | acceptance | 974407c2 | passed | revision.json、exports.json、refs.log、baseline-check-spec.log、baseline-check.log、baseline-web.log、source-web.log、web-full.log。完整三方与 HEAD 文件数为 1911/1776/1670/2224，38 个增量提交。Solid app.tsx 仍装配，Tauri 默认 ../dist/web。#594 输入与门禁保留。例外见 plan.md 的 EX-01～04，含另行授权的 BR-02。公开协议、Cargo 锁与清单、签发、旧入口无变化。修前断言、兼容和范围见 br02-pre2.json、IVL-001～005 与原始差异表。 |
| IVS-002 | acceptance | 974407c2 | passed | web-full.log:55-66 生产、预览、候选逐一正反序，另外两份清单和摘要均不变。dual-vue.log:70/188/191/323/445/447 双核旧参数、无桥隔离和预览哨兵，dual-solid.log 116 项，native-Empty.log、native-Loop.log 实桥两程序启动。 |
| IVS-003 | acceptance | 974407c2 | passed | web-full.log 的 check:static 26/26、check:builds 3/3，核对 desktop-layout、security-boundaries、vue-boundaries、production-build 的真实编译反例、别名/转导出/动态导入、Solid 规则、目录隔离及新三份图。 |
| IVS-004 | acceptance | 974407c2 | failed | spec.log、web-full.log 均成功。rust-full.log 的 npm run check:rust 在 agy_mode_restore 两例失败，退出101。执行时有负载，后续分时补验另列，不覆盖首次全量失败。三平台原生全量未齐。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| IVS-005 | acceptance | 974407c2 | not-run | revision.json 与 web-full.log 覆盖配置差异和受控端。缺两套实窗远程分段、失权、非本窗来源与全链路敏感标记实测。 |
| IVS-006 | acceptance | 974407c2 | passed | inputs.json、platform.json、root-audit.log、clients-audit.log、supply.log、web-full.log。两层锁与许可、在线 npm 审计均零已知漏洞，cargo-deny 的公告、禁用、许可证、来源均通过。 |
| IVS-007 | acceptance | 974407c2 | failed | scan.json。在线核对并执行 Gitleaks 8.30.1，全历史命中21，d194c78e 仍有20，38项整合提交新增1，三轮均返回1。 |
| IVS-008 | acceptance | 974407c2 | failed | Windows 发行节点，五新根逐轮含重试到 HostStatus 实收需 ≤500 ms。npkg-node-s-complete.log 628/551/558/549/524 ms 全超，npkg-node-v.log 502/506/525/455/535 ms 超 4 轮。首轮 npkg-node-s.log 漏留首样，保留其余 4 样与原退出。独立 Release 基准另计。 |
| IVS-009 | acceptance | 974407c2 | failed | Windows 普通发行窗口 timing-s.json 与 timing-v.json，各三组五轮均可交互，新根冷启动 ≤1500 ms 分别超 3/5、4/5，原根复启均达标。普通窗口热附着累计握手缺逐轮独立计时，自动退出中位数另见 desk-s.json、desk-v.json。未测另两平台原生。 |
| IVS-010 | acceptance | 974407c2 | failed | T7-03，双核真实候选配计数桥在卸载后收到迟到 bootstrap，各保留 1 个观察，见 window-late.json。原生十次刷新与并行订阅单列，桥缺陷不能推定已观察到原生订阅泄漏。native-Refresh/Concurrent/Handover/Overlap.log 各 10 次刷新。两并行组分别 200/348 个分片。Overlap 五轮延迟各 4 个订阅，旧帧 132、旧增量 116，错误和重复均为零。 |
| IVS-011 | acceptance | 974407c2 | not-run | native-Lifecycle.log 与 native-Buttons.log。Windows 普通候选三键、102 CSS px、取消后审批保留、关窗同节点同驱动重开、停机和手动重连通过。未验真实拖动、系统输入法与剪贴板、其他两平台真实桌面。 |
| IVS-012 | acceptance | 974407c2 | not-run | 无获准独立设备、真实授权与人工配对。合成回环与桥层测试未覆盖该前提。 |
| IVS-013 | acceptance | 974407c2 | passed | pkg-{sa,sb,va,vb}.log、pkg-check-{s,v}.log、packages.json、pe-compare.json、pkg-controls.json、msi-counts.json、msi.json。60 份 MSI 只读核对 900 张表、68 份映像，缺件、错误来源/架构/运行库、错入口和错摘要均拒绝。入口、installation.rs、guard.c、guard-record.c 与动作序核对。原始 PE 哈希不同，差异仅时间和调试 GUID。未作安装事务判定。 |
| IVS-014 | acceptance | 974407c2 | not-run | 当前无授权的可恢复安装机，未调用安装服务。程序解包、故障样本或维护模型均不能替代安装事务。 |
| IVS-015 | acceptance | 974407c2 | not-run | 当前无授权的可恢复安装机，未调用安装服务。程序解包、故障样本或维护模型均不能替代安装事务。 |
| IVS-016 | acceptance | 974407c2 | passed | exports.json、build-baseline-node.json、build-baseline-desktop.json、packages.json 与 native-Upgrade.log。Windows 真实双进程同根 d194c78e→974407c2→d194c78e→同组 974407c2，旧偏好与新值回读、身份、备份通过，事件数 3→6→6→6。两次候选历史可见 168/166 ms。两个版本各 5 轮已有根另测。未涉及安装服务。 |
| IVW-001 | acceptance | 974407c2 | failed | revocation-issue.log。真实格式 device_revoked 或 auth_rejected 后由同目标第二代重新授权，旧稿与跟随意图仍恢复。短时中断、受限角色为对照。SQA-R1-06 / T7-05。 |
| IVW-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gateway 与 vue-receipts 的角色降级、精简确认、误配和推送优先。 |
| IVW-003 | acceptance | 974407c2 | failed | receipt-issue.log。明确拒绝与回执未知在改名对照可区分，归档、恢复、删除却使用同一提示。SQA-R1-04。 |
| IVW-004 | acceptance | 974407c2 | passed | rust-proto.log 合同 45 项、web-full.log 两入口类型及单元、type-negatives.json 内存覆盖 13 处按预期精确报错。vue-directory-remote、workbench-tauri-transport、contract-client-transport 覆盖实参、匹配代次、缺键、旧帧、延迟发送及订阅结束，采用测试桥，非远端真机。 |
| IVW-005 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-workspace-lists、vue-history-detail、vue-history-detail-refill 与 vue-tools 的变化三态及截断、异锚、分段解码和失效处理。 |
| IVW-006 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-workspace-lists、vue-history-detail、vue-history-detail-refill 与 vue-tools 的变化三态及截断、异锚、分段解码和失效处理。 |
| IVW-007 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-workspace-lists、vue-history-detail、vue-history-detail-refill 与 vue-tools 的变化三态及截断、异锚、分段解码和失效处理。 |
| IVW-008 | acceptance | 974407c2 | failed | gap-main.log。缺口下主域倒序及子域正序的合法跨页不完整轮被拒，普通翻页同时给出下一轮和旧续页令牌时仍使用失效令牌。SQA-R1-01 / T7-01。 |
| IVW-009 | acceptance | 974407c2 | failed | reset-issue.log、recovery-issue.log。G2 摘要先于 G1 的过期恢复响应或重启错误，选中和跟随丢失。固定恢复同时声明下轮与续页时跳过指明轮仍提交。SQA-R1-02/03。dual-host-vue.log:19、42 为实机宿主旧预期下的对应换代现场。 |
| IVW-010 | acceptance | 974407c2 | failed | reset-issue.log。回退至零轮，空主表在非零持久化水位、非零边界、订阅前或后子表非空时仍发送一次并清空草稿。T7-02。 |
| IVW-011 | acceptance | 974407c2 | failed | SQA-R1-02。dual-host-vue.log:19、42 真实宿主页面在旧恢复页挂起时先到新代，vue-edit.spec.mjs:269–296 的旧断言明确要求丢选择、仅 3 次订阅，未按 IVW-009 重建。reset-issue.log 计数桥亦复现。dual-host.log:5–8 实时及回放 262143/262144/262145 字节，原生 native-Frames.log 读回主子 2097188/2097191 字节、追加失效与一次实收。 |
| IVW-012 | acceptance | 974407c2 | failed | external-issue.log、text-issue.log。选择后撤销选项、改有效值或作用域仍发旧参数。文件引用与行引用的普通和排队正文丢失首尾空白，纯文本保持。SQA-R1-07/09。 |
| IVW-013 | acceptance | 974407c2 | failed | SQA-R1-09，dual-outbound.log、outbound.spec.mjs。真实双核候选、HeadlessHost、受控驱动实收摘要显示每核无引用 30/30 字节，选择及手打引用 55/62，行引用 61/68，六次原文缺失均等于前端去首尾空白后的指令，受控原生端未二次修改。非真实模型，其他作用域与窗口分列。 |
| IVW-014 | acceptance | 974407c2 | not-run | 真实 Codex 的专用授权账号、实际推理和恢复后首发不在许可范围，禁止拿受控替身、无登录握手抵充真实回合。real-codex.json 0.172.0 无登录生命周期通过，但缓存前置探测 101，missing negotiated capabilities，VI-026。 |
| IVW-015 | acceptance | 974407c2 | not-run | pi-input.json 与 pi-admission.log，指定 Pi ACP 0.0.36 九个锁包核验后在线独立审计仍有两项 high，未启动。另无获准的隔离计费登录与回合，其他 ACP 诊断不能替代。 |
| IVW-016 | acceptance | 974407c2 | passed | native-{Loop,SharedQueue,SharedApproval,SharedQuestions,SharedChild,ExternalPreview,ExternalRegister,ExternalSend,Compose,Queue,RestartApproval,Lifecycle}.log 普通 Windows 双进程，同步竞争、回执、回退、关窗重开和实收均对齐。copy-real.log 双核 4/4，真实 HeadlessHost，用户/已完成助手/已取消输入 132239/133352/132596 字节各三段，预览均 919，故障与新草稿不写。copy-fixture.json 仅导出替身改动，剪贴板使用单页计数端口。native-Queue.log 三排队一拒、预览 1024/原文 6290，native-Compose.log 另见 1023/6287、编辑重发文件保留，native-Frames.log 实收主子历史。复制端只验证页面实收字节，未读写用户系统剪贴板。 |
| IVW-017 | acceptance | 974407c2 | failed | receipt-issue.log、external-issue.log。能力拒绝可能发生在认领后，前端仍复用或释放该附件，未可靠区分。明确拒绝与结果未知对照在日志内。T7-04。 |
| IVW-018 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。Linux RAM 客体仅作补证。guest-lease-run.log 重连三序组 3 项通过，未测 Linux 实窗。br02-pre2.json 旧版修前失败，rust-remaining.log:188–192 与 IVL-001～005 的同代并存、两种先后、真实单写线程双向交叠、持续换代、迟到、不同主体和引用重开按序断言。br02-https-wire.log 另补同设备换代。native-Paste.log 的 Windows 候选、独立节点和受控下行在原进程上传、认领一次，旧临时图已清、正式图保留。输入为观察版合成粘贴，web-full.log 另核对迟到结果不碰新稿。 |
| IVW-019 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-density-contract、vue-step-timing、vue-density-timing、vue-appearance、vue-commands 的四档过程、时钟和主题别名。旧默认以 desktop-workbench 为对照。 |
| IVW-020 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-density-contract、vue-step-timing、vue-density-timing、vue-appearance、vue-commands 的四档过程、时钟和主题别名。旧默认以 desktop-workbench 为对照。 |
| IVW-021 | acceptance | 974407c2 | passed | benchmark-pairs.json、source-workbench.log 和 vue-workbench.log，双核两版各 6 通过，万条会话、输入、五万文件与大差异，前插漂移均 0.15625 px。native-Latency.log 同机实测有效快照可见 38.5 ms，20 个增量样本 P95 为 9.085 ms，未丢失、重复或出现负值。 |
| IVW-022 | acceptance | 974407c2 | passed | vue-soak.log、soak-summary.json，双核各 1 轮预热及 30 个区间，累计 714/558 轮，测量期弱引用样本 2073/1620，无持续存活，最大漂移均 0。各 21 次历史释放，测中订阅 1，退出 0。Chromium 监听495，WebKit 只核独立进程私有内存，不虚构堆或 DOM。 |
| IVW-023 | acceptance | 974407c2 | not-run | native-Workspace.log、native-Maintenance.log，真实隔离工作树、审查、归档恢复及清理，驱动设置、12 项存储指标、诊断与同版备份验证通过。可瘦身项为零。真实获权远程、非空回收实效、历史和实时选行复制对照未齐。 |
| IVL-001 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。Linux RAM 客体仅作补证。guest-lease-run.log 对应前缀 3 项通过。rust-full.log:437、439 与 rust-remaining.log:187。普通/预认证、登记/授权复核后、撤销/重配对、单独/并存共 16 组交错，未发布欢迎、失败注销及共享租约的两种断序。 |
| IVL-002 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。Linux RAM 客体仅作补证。guest-lease-run.log 对应前缀 5 项通过。rust-full.log:356、814、821，rust-remaining.log:185、188–192。含旧清理先、新暂存先、同写线程双向在途屏障、三组同毫秒、同标识复用及倒序清理。修前失败另见 br02-pre2.json。 |
| IVL-003 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。Linux RAM 客体仅作补证。guest-lease-run.log 对应前缀 6 项通过，未补跑 Windows 导出的独立 HTTPS 换钥项。rust-full.log:440、806、809 和 rust-remaining.log:191、398–399。内存、写线程及排队、IPC/HTTPS。另以 exports.json 所列两个纯测试文件补旧正文前同设备换钥，br02-https-wire.log 独立命中 1 例。旧 HTTP 401、零行/文件/引用，新 4 次认领及逐字节一致。HEAD 无该单独回归。 |
| IVL-004 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。Linux RAM 客体仅作补证。guest-lease-run.log 对应前缀 9 项通过。rust-full.log:445、810、813、816，rust-remaining.log:193–197。直接、队列、追加、接管的撤回、迟到、原号重放和冲突，双组在途同参加入，已释放同号不动新图，驱动发送次数、认领和引用复核。前端无自动重发与用户手动再次操作分列。 |
| IVL-005 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。Linux RAM 客体仅作补证。guest-lease-run.log 对应前缀 4 项通过。rust-full.log:815、817、822 与 rust-remaining.log:186。宿主重开首组不上传、同名碰撞、逆序清理、回滚/删除待重试及已引用保护。生产差异未新增协议、持久字段、日志组号。 |
| CTI-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。timeline-index、contract-client-timeline-recovery 与 vue-timeline。双锚、稳定排序、主子索引、换代通知、增量计数及退订。受测 974407c2 的 contract-client-timeline-recovery.test.ts:1725–1759 实跑 TSREF-004 与 IMB-QA-02，分别在合同及工作台实收 historyx@3、historyxx@5，见 unit-inventory.json、web-full.log:46 的 950/950。仅作历史对照，a8ab35d1 补入其直接子提交 b983f2a9 的一条原样测试后误得 historyxxx，b983f2a9 原测试全符。二者非受测版祖先，受测线从 0a35c160 引入该期望。anchors-export.json、anchor-red.log、anchor-green.log 不参与受测版判分。 |
| CTI-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。timeline-index、contract-client-timeline-recovery 与 vue-timeline。双锚、稳定排序、主子索引、换代通知、增量计数及退订。 |
| CTI-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。timeline-index、contract-client-timeline-recovery 与 vue-timeline。双锚、稳定排序、主子索引、换代通知、增量计数及退订。 |
| CTI-004 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。timeline-index、contract-client-timeline-recovery 与 vue-timeline。双锚、稳定排序、主子索引、换代通知、增量计数及退订。 |
| CTI-005 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。timeline-index、contract-client-timeline-recovery 与 vue-timeline。双锚、稳定排序、主子索引、换代通知、增量计数及退订。 |
| CTI-006 | acceptance | 974407c2 | passed | 同机 Node 22.20.0 对照，benchmark-pairs.json、source-timeline.log、vue-timeline.log。每个提交的原始与索引投影各处理 6900 帧，索引通知及变更各 6900，稳态全量操作 0，结束态逐轮一致。20×万行索引更新中位数/P95 从 1.6/5.8 到 2.4/8.0 微秒，冷建中位从 984.8 到 3051.9 微秒。原投影冷建也上升，单次样本不作因果解释。 |
| VSMS-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-management 的角色、创建、成功确认与去重，宽窄管理和快照。异常回执及跨页缺口另见 VSMS-003至005。 |
| VSMS-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-management 的角色、创建、成功确认与去重，宽窄管理和快照。异常回执及跨页缺口另见 VSMS-003至005。 |
| VSMS-003 | acceptance | 974407c2 | failed | receipt-issue.log。明确拒绝与回执未知在改名对照可区分，归档、恢复、删除却使用同一提示。SQA-R1-04。 |
| VSMS-004 | acceptance | 974407c2 | failed | gap-main.log。缺口下主域倒序及子域正序的合法跨页不完整轮被拒，普通翻页同时给出下一轮和旧续页令牌时仍使用失效令牌。SQA-R1-01 / T7-01。 |
| VSMS-005 | acceptance | 974407c2 | failed | gap-main.log。缺口下主域倒序及子域正序的合法跨页不完整轮被拒，普通翻页同时给出下一轮和旧续页令牌时仍使用失效令牌。SQA-R1-01 / T7-01。 |
| VSMS-006 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-management 的角色、创建、成功确认与去重，宽窄管理和快照。异常回执及跨页缺口另见 VSMS-003至005。 |
| VSMS-007 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-management 的角色、创建、成功确认与去重，宽窄管理和快照。异常回执及跨页缺口另见 VSMS-003至005。 |
| VSMS-008 | acceptance | 974407c2 | passed | native-Empty.log，独立空根候选与同版节点，真实本地在线和四视图，关窗同节点响应，明确停机，驱动会话正文资源均为空。 |
| VTLM-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-timeline 与 vue-reading-positions 覆盖安全 Markdown、起订游标、常规重置、局部渲染和阅读位置。滞后恢复并发换代另见 IVW-009。 |
| VTLM-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-timeline 与 vue-reading-positions 覆盖安全 Markdown、起订游标、常规重置、局部渲染和阅读位置。滞后恢复并发换代另见 IVW-009。 |
| VTLM-003 | acceptance | 974407c2 | failed | revocation-issue.log。真实格式 device_revoked 或 auth_rejected 后由同目标第二代重新授权，旧稿与跟随意图仍恢复。短时中断、受限角色为对照。SQA-R1-06 / T7-05。 |
| VTLM-004 | acceptance | 974407c2 | failed | reset-issue.log、recovery-issue.log。G2 摘要先于 G1 的过期恢复响应或重启错误，选中和跟随丢失。固定恢复同时声明下轮与续页时跳过指明轮仍提交。SQA-R1-02/03。 |
| VTLM-005 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-timeline 与 vue-reading-positions 覆盖安全 Markdown、起订游标、常规重置、局部渲染和阅读位置。滞后恢复并发换代另见 IVW-009。 |
| VTLM-006 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-timeline 与 vue-reading-positions 覆盖安全 Markdown、起订游标、常规重置、局部渲染和阅读位置。滞后恢复并发换代另见 IVW-009。 |
| VTLM-007 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-timeline 与 vue-reading-positions 覆盖安全 Markdown、起订游标、常规重置、局部渲染和阅读位置。滞后恢复并发换代另见 IVW-009。 |
| VTLM-008 | acceptance | 974407c2 | failed | revocation-issue.log。真实格式 device_revoked 或 auth_rejected 后由同目标第二代重新授权，旧稿与跟随意图仍恢复。短时中断、受限角色为对照。SQA-R1-06 / T7-05。 |
| VTLM-009 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-timeline 与 vue-reading-positions 覆盖安全 Markdown、起订游标、常规重置、局部渲染和阅读位置。滞后恢复并发换代另见 IVW-009。 |
| VPRM-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-prompts、vue-files 覆盖队列边界、停止、输入法、引用选择及附件生命周期。带引用时首尾空白保真另见 IVW-012。 |
| VPRM-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-prompts、vue-files 覆盖队列边界、停止、输入法、引用选择及附件生命周期。带引用时首尾空白保真另见 IVW-012。 |
| VPRM-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-prompts、vue-files 覆盖队列边界、停止、输入法、引用选择及附件生命周期。带引用时首尾空白保真另见 IVW-012。 |
| VPRM-004 | acceptance | 974407c2 | failed | receipt-issue.log、external-issue.log。能力拒绝可能发生在认领后，前端仍复用或释放该附件，未可靠区分。明确拒绝与结果未知对照在日志内。T7-04。 |
| VPRM-005 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-prompts、vue-files 覆盖队列边界、停止、输入法、引用选择及附件生命周期。带引用时首尾空白保真另见 IVW-012。 |
| VPRM-006 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-prompts、vue-files 覆盖队列边界、停止、输入法、引用选择及附件生命周期。带引用时首尾空白保真另见 IVW-012。 |
| VGAT-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gates 的待决复核、乱序终态、结构化多题、展开、取消、网页授权与只读角色。 |
| VGAT-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gates 的待决复核、乱序终态、结构化多题、展开、取消、网页授权与只读角色。 |
| VGAT-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gates 的待决复核、乱序终态、结构化多题、展开、取消、网页授权与只读角色。 |
| VGAT-004 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gates 的待决复核、乱序终态、结构化多题、展开、取消、网页授权与只读角色。 |
| VGAT-005 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gates 的待决复核、乱序终态、结构化多题、展开、取消、网页授权与只读角色。 |
| VGAT-006 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gates 的待决复核、乱序终态、结构化多题、展开、取消、网页授权与只读角色。 |
| VCFG-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-config 的按目标选择、单项更新和异步隔离。text-issue.log 附加强度实参，保留选择时后续普通消息仍显式携带，手工选回默认后省略，零配置回写。 |
| VCFG-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-config 的按目标选择、单项更新和异步隔离。text-issue.log 附加强度实参，保留选择时后续普通消息仍显式携带，手工选回默认后省略，零配置回写。 |
| VCFG-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-config 的按目标选择、单项更新和异步隔离。text-issue.log 附加强度实参，保留选择时后续普通消息仍显式携带，手工选回默认后省略，零配置回写。 |
| VSTG-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-stage、vue-agent-turns 的协作投影、只读检查、焦点还原及订阅。 |
| VSTG-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-stage、vue-agent-turns 的协作投影、只读检查、焦点还原及订阅。 |
| VSTG-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-stage、vue-agent-turns 的协作投影、只读检查、焦点还原及订阅。 |
| VFIL-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-files、vue-workspace-lists 的受控文件、分片、历史补丁、过期结果及选区还焦。 |
| VFIL-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-files、vue-workspace-lists 的受控文件、分片、历史补丁、过期结果及选区还焦。 |
| VFIL-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-files、vue-workspace-lists 的受控文件、分片、历史补丁、过期结果及选区还焦。 |
| VAGT-001 | acceptance | 974407c2 | failed | gap-main.log。缺口下主域倒序及子域正序的合法跨页不完整轮被拒，普通翻页同时给出下一轮和旧续页令牌时仍使用失效令牌。SQA-R1-01 / T7-01。 |
| VAGT-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-agents 主子密度、步进、只读复制与三主题快照退栈。主子分页及写缺口独立见 VAGT-001。 |
| VAGT-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-agents 主子密度、步进、只读复制与三主题快照退栈。主子分页及写缺口独立见 VAGT-001。 |
| VEXT-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-external 菜单显式加载、只读预览、无写入与未发送附件回收。接管写后见 VEXT-003。 |
| VEXT-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-external 菜单显式加载、只读预览、无写入与未发送附件回收。接管写后见 VEXT-003。 |
| VEXT-003 | acceptance | 974407c2 | failed | external-issue.log。外部接管携附件遭 capability_unsupported，关闭仍释放一次。不能凭该类别认定未认领。变更后的选项未复核另见 IVW-012，T7-04。 |
| VSYS-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-system 的分级菜单、账单、压缩、备份与诊断。 |
| VSYS-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-system 的分级菜单、账单、压缩、备份与诊断。 |
| VSYS-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-system 的分级菜单、账单、压缩、备份与诊断。 |
| VDRV-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-drivers 的权限、来源、UTF-8 上限、参数、移除和回读。宽窄三主题组同一脚本覆盖001至003。 |
| VDRV-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-drivers 的权限、来源、UTF-8 上限、参数、移除和回读。宽窄三主题组同一脚本覆盖001至003。 |
| VDRV-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-drivers 的权限、来源、UTF-8 上限、参数、移除和回读。宽窄三主题组同一脚本覆盖001至003。 |
| VGWY-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gateway 仅合成网关与角色输入。覆盖码显示、决定回执、推送与撤销次序，未实际批准设备。 |
| VGWY-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gateway 仅合成网关与角色输入。覆盖码显示、决定回执、推送与撤销次序，未实际批准设备。 |
| VGWY-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-gateway 仅合成网关与角色输入。覆盖码显示、决定回执、推送与撤销次序，未实际批准设备。 |
| VNOD-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-nodes 含 VNOD-001、002 联合脚本。校验、轮询、迟到与批准归属均为测试桥数据。 |
| VNOD-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-nodes 含 VNOD-001、002 联合脚本。校验、轮询、迟到与批准归属均为测试桥数据。 |
| VNOD-003 | acceptance | 974407c2 | failed | revocation-issue.log。真实格式 device_revoked 或 auth_rejected 后由同目标第二代重新授权，旧稿与跟随意图仍恢复。短时中断、受限角色为对照。SQA-R1-06 / T7-05。 |
| VWIN-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-lifecycle 关窗确认监听、显式本机重连、停机与受理回执。迟到窗口尺寸监听另见 IVS-010。 |
| VWIN-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-lifecycle 关窗确认监听、显式本机重连、停机与受理回执。迟到窗口尺寸监听另见 IVS-010。 |
| VWIN-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-lifecycle 关窗确认监听、显式本机重连、停机与受理回执。迟到窗口尺寸监听另见 IVS-010。 |
| VAPP-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-appearance、vue-density-timing 的窗口偏好、阅读宽度、草稿及四档过程。 |
| VAPP-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-appearance、vue-density-timing 的窗口偏好、阅读宽度、草稿及四档过程。 |
| VAPP-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-appearance、vue-density-timing 的窗口偏好、阅读宽度、草稿及四档过程。 |
| VCMD-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-commands 键盘焦点、命令检索、文件定位与迟到响应。 |
| VCMD-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-commands 键盘焦点、命令检索、文件定位与迟到响应。 |
| VCMD-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-commands 键盘焦点、命令检索、文件定位与迟到响应。 |
| VREV-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-review 受控入口能力、四类目标、只读/忙碌、迟到与跟随。 |
| VREV-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-review 受控入口能力、四类目标、只读/忙碌、迟到与跟随。 |
| VREV-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-review 受控入口能力、四类目标、只读/忙碌、迟到与跟随。 |
| VFRK-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-fork 目标和取值复核、派生工作树与取消、清理重置。 |
| VFRK-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-fork 目标和取值复核、派生工作树与取消、清理重置。 |
| VFRK-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-fork 目标和取值复核、派生工作树与取消、清理重置。 |
| VSBR-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-sidebar 目录消歧、折叠与搜索、摘要排序及授权隔离。 |
| VSBR-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-sidebar 目录消歧、折叠与搜索、摘要排序及授权隔离。 |
| VSBR-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-sidebar 目录消歧、折叠与搜索、摘要排序及授权隔离。 |
| VFLD-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-folders 的精确路径、创建校验、合成远端与焦点恢复。 |
| VFLD-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-folders 的精确路径、创建校验、合成远端与焦点恢复。 |
| VFLD-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-folders 的精确路径、创建校验、合成远端与焦点恢复。 |
| VMSG-001 | acceptance | 974407c2 | failed | text-issue.log。固定本地时间，同日未显示 MM-DD，前一日对照符合。复制正文与日期为独立断言。SQA-R1-08。 |
| VMSG-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-messages、vue-history-detail 的完整原文、解码上限、定位与确认复核。回退后零轮问题另见 VMSG-003。 |
| VMSG-003 | acceptance | 974407c2 | failed | reset-issue.log。回退至零轮，空主表在非零持久化水位、非零边界、订阅前或后子表非空时仍发送一次并清空草稿。T7-02。 |
| VSET-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-settings 含独立窗口偏好、快捷键、权限和版本复制。 |
| VSET-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-settings 含独立窗口偏好、快捷键、权限和版本复制。 |
| VSET-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-settings 含独立窗口偏好、快捷键、权限和版本复制。 |
| VCTX-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-context、vue-history-detail-refill、vue-prompts 覆盖临时上下文、静默、详情、显式取消后的完整读取与草稿保护。 |
| VCTX-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-context、vue-history-detail-refill、vue-prompts 覆盖临时上下文、静默、详情、显式取消后的完整读取与草稿保护。 |
| VCTX-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-context、vue-history-detail-refill、vue-prompts 覆盖临时上下文、静默、详情、显式取消后的完整读取与草稿保护。 |
| VCTX-004 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-context、vue-history-detail-refill、vue-prompts 覆盖临时上下文、静默、详情、显式取消后的完整读取与草稿保护。 |
| VREF-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-references 的历史引用解析、同名隔离、当前文件定位与回退。 |
| VREF-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-references 的历史引用解析、同名隔离、当前文件定位与回退。 |
| VTOOL-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-tools 的分组、增量、按字节续读及跨会话隔离。 |
| VTOOL-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-tools 的分组、增量、按字节续读及跨会话隔离。 |
| VCARD-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-cards、vue-agents 的计划、历史补丁、嵌套来源和待办定位。 |
| VCARD-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-cards、vue-agents 的计划、历史补丁、嵌套来源和待办定位。 |
| VCARD-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-cards、vue-agents 的计划、历史补丁、嵌套来源和待办定位。 |
| VPREF-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-preferences、vue-settings、vue-directory-remote 的本机继承和损坏降级、登记身份与窗口偏好、远程最近目录仅驻内存。 |
| VPREF-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-preferences、vue-settings、vue-directory-remote 的本机继承和损坏降级、登记身份与窗口偏好、远程最近目录仅驻内存。 |
| VPRD-002 | acceptance | 974407c2 | failed | R1-VIS-01。visual-summary.md、visual-controls.json、v-pair-matrix-quick-supp-wall.json 共两核 266 组 908 帧。窄窗设置、底行菜单、授权中心命中和次数通过。Chromium production 1024×700 Slate 首开初始底距 13px 超过 <2px 断言，手动滚动后才复核命中，详 R1-VIS-01.md。原双核入口通过，不能覆盖额外首开失败。 |
| VPRD-003 | acceptance | 974407c2 | failed | T7-03，window-late.json / late-pagehide.log。候选双核测试桥中非持久 pagehide 先卸载，随后 bootstrap 才完成，各新增 1 个 resize 观察未回收并改平台。正常与持久对照每核 6 开 6 关，其余窗口链见 dual-vue.log。 |
| VPRD-004 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-production 的业务入口及跨节点，结合 vue-prompts、vue-gates、vue-stage 和 vue-system 只读与内容安全。 |
| VPRD-005 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-vue.log。vue-preferences、vue-settings、vue-directory-remote 的本机继承和损坏降级、登记身份与窗口偏好、远程最近目录仅驻内存。 |
| ACP-001 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的 acp_driver_integration 共 15 项，Windows 受控生命周期、模拟 Pi 与行限。缺三原生平台，未执行有高危告警的第三方测试程序。 |
| ACP-002 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-003 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-004 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-005 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-006 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-007 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-008 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的 acp_driver_integration 共 15 项，Windows 受控生命周期、模拟 Pi 与行限。缺三原生平台，未执行有高危告警的第三方测试程序。 |
| ACP-009 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACP-010 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-011 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-012 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-013 | acceptance | 974407c2 | passed | rust-remaining.log:517–523 的 standard_acp_interop，rust-protocol-runners.log 受控连接。核对确认先后、投递与取消、旧连接、失效回合隔离。 |
| ACP-014 | acceptance | 974407c2 | passed | rust-remaining.log:517–523 的 standard_acp_interop，rust-protocol-runners.log 受控连接。核对确认先后、投递与取消、旧连接、失效回合隔离。 |
| ACP-015 | acceptance | 974407c2 | passed | rust-remaining.log:517–523 的 standard_acp_interop，rust-protocol-runners.log 受控连接。核对确认先后、投递与取消、旧连接、失效回合隔离。 |
| ACP-016 | acceptance | 974407c2 | passed | rust-remaining.log:517–523 的 standard_acp_interop，rust-protocol-runners.log 受控连接。核对确认先后、投递与取消、旧连接、失效回合隔离。 |
| ACP-017 | acceptance | 974407c2 | passed | rust-remaining.log:517–523 的 standard_acp_interop，rust-protocol-runners.log 受控连接。核对确认先后、投递与取消、旧连接、失效回合隔离。 |
| ACP-018 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-019 | acceptance | 974407c2 | passed | rust-protocol-runners.log 中 acp_driver_integration 的注册清单全部 15 项命中。版本协商、行限、会话与反向审批、超时、未知字段、大整数、脱敏及进程回收。 |
| ACP-020 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACP-021 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的三程序与 rust-remaining.log 的 standard_acp_interop、ACP-024、025。Windows 受控互操作，缺三平台原生结果。 |
| ACP-022 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的三程序与 rust-remaining.log 的 standard_acp_interop、ACP-024、025。Windows 受控互操作，缺三平台原生结果。 |
| ACP-023 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的三程序与 rust-remaining.log 的 standard_acp_interop、ACP-024、025。Windows 受控互操作，缺三平台原生结果。 |
| ACP-024 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的三程序与 rust-remaining.log 的 standard_acp_interop、ACP-024、025。Windows 受控互操作，缺三平台原生结果。 |
| ACP-025 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的三程序与 rust-remaining.log 的 standard_acp_interop、ACP-024、025。Windows 受控互操作，缺三平台原生结果。 |
| ACP-026 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的三程序与 rust-remaining.log 的 standard_acp_interop、ACP-024、025。Windows 受控互操作，缺三平台原生结果。 |
| ACP-027 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-028 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-029 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-030 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-031 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-032 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-033 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log，注册、静默、委派、附件、驱动设置、风险通知，当前 Windows 受控样本。原套件三平台未齐。 |
| ACP-034 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 Codex 多路、取消、显式配置与受控跨轨校验，rust-protocol-runners.log 协议 12 项。原套件三平台未齐。 |
| ACP-035 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 Codex 多路、取消、显式配置与受控跨轨校验，rust-protocol-runners.log 协议 12 项。原套件三平台未齐。 |
| ACP-036 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 Codex 多路、取消、显式配置与受控跨轨校验，rust-protocol-runners.log 协议 12 项。原套件三平台未齐。 |
| ACP-037 | acceptance | 974407c2 | passed | rust-full.log 的 acp_037_codex_inputs 与 rust-remaining.log 的 acp_037_codex_attachments。小图直传、大图受控临时副本及主动内容拒绝。 |
| ACP-038 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 Codex 多路、取消、显式配置与受控跨轨校验，rust-protocol-runners.log 协议 12 项。原套件三平台未齐。 |
| ACP-039 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 Codex 多路、取消、显式配置与受控跨轨校验，rust-protocol-runners.log 协议 12 项。原套件三平台未齐。 |
| ACP-040 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 Codex 多路、取消、显式配置与受控跨轨校验，rust-protocol-runners.log 协议 12 项。原套件三平台未齐。 |
| ACP-041 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACP-042 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-043 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-044 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACP-045 | acceptance | 974407c2 | passed | rust-full.log 与 rust-remaining.log 的 acp_045、046 和 elicitation_barrier_e2e 对照，结构化请求、回执与静默暂停。 |
| ACP-046 | acceptance | 974407c2 | passed | rust-full.log 与 rust-remaining.log 的 acp_045、046 和 elicitation_barrier_e2e 对照，结构化请求、回执与静默暂停。 |
| ACP-049 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-050 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-051 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-052 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-053 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACP-054 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-055 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-056 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-057 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-058 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-059 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-060 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-061 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log:94–125、265–275，含冷态、同代能力、显式设置、审批静默、共享进程与重绑，原套件三平台未齐。 |
| ACP-062 | acceptance | 974407c2 | passed | rust-full.log 的 acp_062 单来源，rust-remaining.log 的工作区与治理门禁，spec.log 与实际 harness.md、ADR-0030。 |
| ACP-063 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-064 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-065 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-066 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-067 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-068 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-069 | acceptance | 974407c2 | passed | rust-full.log 的 registry、独立工厂、前缀保留/冲突与 longest_prefix，rust-remaining.log:94–98、265–275 的跨轨隔离与真实受控双轨回归，工作区及治理门禁。 |
| ACP-070 | acceptance | 974407c2 | passed | rust-full.log 的 codex_subagent_diagnostic，rust-remaining.log:57–68、elicitation_barrier_e2e 与 codex_app_server_interop。委派、即时首个交互及恢复。 |
| ACP-071 | acceptance | 974407c2 | passed | rust-full.log 的 codex_subagent_diagnostic，rust-remaining.log:57–68、elicitation_barrier_e2e 与 codex_app_server_interop。委派、即时首个交互及恢复。 |
| ACP-072 | acceptance | 974407c2 | passed | rust-full.log 的 codex_subagent_diagnostic，rust-remaining.log:57–68、elicitation_barrier_e2e 与 codex_app_server_interop。委派、即时首个交互及恢复。 |
| ACP-073 | acceptance | 974407c2 | passed | rust-full.log 中 reverse_receipt、交互及 agy_acp_guardrails，rust-protocol-runners.log、rust-remaining.log 的双轨审批、取消和阻塞下回执。 |
| ACP-074 | acceptance | 974407c2 | passed | rust-full.log 中 reverse_receipt、交互及 agy_acp_guardrails，rust-protocol-runners.log、rust-remaining.log 的双轨审批、取消和阻塞下回执。 |
| ACP-075 | acceptance | 974407c2 | passed | rust-full.log 中 reverse_receipt、交互及 agy_acp_guardrails，rust-protocol-runners.log、rust-remaining.log 的双轨审批、取消和阻塞下回执。 |
| ACP-076 | acceptance | 974407c2 | passed | rust-full.log 中 reverse_receipt、交互及 agy_acp_guardrails，rust-protocol-runners.log、rust-remaining.log 的双轨审批、取消和阻塞下回执。 |
| ACP-077 | acceptance | 974407c2 | passed | rust-full.log 中 reverse_receipt、交互及 agy_acp_guardrails，rust-protocol-runners.log、rust-remaining.log 的双轨审批、取消和阻塞下回执。 |
| ACP-078 | acceptance | 974407c2 | passed | rust-full.log 的 optional_session_operations 与宿主控制端，rust-remaining.log 的 acp_061、035、051、d1_plugin、d2_d3。默认拒绝、目录能力、归档/删除及零覆写。 |
| ACP-079 | acceptance | 974407c2 | passed | rust-full.log 的 optional_session_operations 与宿主控制端，rust-remaining.log 的 acp_061、035、051、d1_plugin、d2_d3。默认拒绝、目录能力、归档/删除及零覆写。 |
| ACP-080 | acceptance | 974407c2 | passed | rust-full.log 的 optional_session_operations 与宿主控制端，rust-remaining.log 的 acp_061、035、051、d1_plugin、d2_d3。默认拒绝、目录能力、归档/删除及零覆写。 |
| ACP-081 | acceptance | 974407c2 | passed | rust-full.log 的 optional_session_operations 与宿主控制端，rust-remaining.log 的 acp_061、035、051、d1_plugin、d2_d3。默认拒绝、目录能力、归档/删除及零覆写。 |
| ACP-082 | acceptance | 974407c2 | passed | rust-full.log 的 harness_adapter、CLI 与 agy_acp_guardrails，rust-remaining.log:265–275、Codex 跨轨、真实受控入口与旧配置。 |
| ACP-083 | acceptance | 974407c2 | passed | rust-full.log 的 harness_adapter、CLI 与 agy_acp_guardrails，rust-remaining.log:265–275、Codex 跨轨、真实受控入口与旧配置。 |
| ACP-084 | acceptance | 974407c2 | passed | rust-full.log 的 harness_adapter、CLI 与 agy_acp_guardrails，rust-remaining.log:265–275、Codex 跨轨、真实受控入口与旧配置。 |
| ACP-085 | acceptance | 974407c2 | passed | rust-full.log 的 harness_adapter、CLI 与 agy_acp_guardrails，rust-remaining.log:265–275、Codex 跨轨、真实受控入口与旧配置。 |
| ACP-086 | acceptance | 974407c2 | not-run | real-codex.json 的签名 0.172.0 生命周期 1 项通过，real-agy.json 的签名 1.5.25 握手和新字段等 6 项通过，doctor-agy.json 确认实际探测 1 个标准 ACP 端。Pi 未通过独立输入审计，授权登录回合未执行。 |
| ACP-087 | acceptance | 974407c2 | passed | rust-remaining.log:50–58。issue514 并发同代列表、到期前活动、停机、连接保活、错误/超时与取消共 8 项。 |
| ACP-088 | acceptance | 974407c2 | passed | rust-remaining.log:50–58。issue514 并发同代列表、到期前活动、停机、连接保活、错误/超时与取消共 8 项。 |
| ACP-089 | acceptance | 974407c2 | passed | rust-remaining.log:50–58。issue514 并发同代列表、到期前活动、停机、连接保活、错误/超时与取消共 8 项。 |
| STAGE-001 | acceptance | 974407c2 | passed | rust-full.log 的 staged_attachment、rust-remaining.log 的 staged_attachment_windows_sharing_violation、正常与取消、迟到追加、停机与断连清理。 |
| STAGE-002 | acceptance | 974407c2 | passed | rust-full.log 的 staged_attachment、rust-remaining.log 的 staged_attachment_windows_sharing_violation、正常与取消、迟到追加、停机与断连清理。 |
| STAGE-003 | acceptance | 974407c2 | passed | rust-full.log 的 staged_attachment、rust-remaining.log 的 staged_attachment_windows_sharing_violation、正常与取消、迟到追加、停机与断连清理。 |
| STAGE-004 | acceptance | 974407c2 | passed | rust-remaining.log:267–269、acp_025 和 acp_037，rust-full.log 清扫边界与符号链接隔离。持锁孤儿、跨根归属及受控双轨正常恢复。 |
| STAGE-005 | acceptance | 974407c2 | passed | rust-remaining.log:267–269、acp_025 和 acp_037，rust-full.log 清扫边界与符号链接隔离。持锁孤儿、跨根归属及受控双轨正常恢复。 |
| STAGE-006 | acceptance | 974407c2 | passed | rust-remaining.log:267–269、acp_025 和 acp_037，rust-full.log 清扫边界与符号链接隔离。持锁孤儿、跨根归属及受控双轨正常恢复。 |
| ACPMAT-001 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACPMAT-002 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACPMAT-003 | acceptance | 974407c2 | passed | rust-remaining.log 的 standard_acp_interop、驱动参数、错误回执和受控恢复，rust-protocol-runners.log 版本及事件。 |
| ACPMAT-004 | acceptance | 974407c2 | not-run | 实机矩阵仅能按未运行条件与受控诊断分列，缺指定工具和授权的多账户原生逐阶段证据。 |
| ACP-090 | acceptance | 974407c2 | passed | rust-full.log 中 acp_090 至 092，rust-remaining.log 的 acp_093_session_modes、ACP 及治理测试，双源联合、去重、未知选项及无默认值回填。 |
| ACP-091 | acceptance | 974407c2 | passed | rust-full.log 中 acp_090 至 092，rust-remaining.log 的 acp_093_session_modes、ACP 及治理测试，双源联合、去重、未知选项及无默认值回填。 |
| ACP-092 | acceptance | 974407c2 | passed | rust-full.log 中 acp_090 至 092，rust-remaining.log 的 acp_093_session_modes、ACP 及治理测试，双源联合、去重、未知选项及无默认值回填。 |
| ACP-093 | acceptance | 974407c2 | passed | rust-full.log 中 acp_090 至 092，rust-remaining.log 的 acp_093_session_modes、ACP 及治理测试，双源联合、去重、未知选项及无默认值回填。 |
| ACP-094 | acceptance | 974407c2 | passed | rust-full.log 中 acp_090 至 092，rust-remaining.log 的 acp_093_session_modes、ACP 及治理测试，双源联合、去重、未知选项及无默认值回填。 |
| ACP-095 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| ACP-096 | acceptance | 974407c2 | passed | rust-protocol-runners.log 的 15、12、7 项，rust-full.log 解析与错误映射，rust-remaining.log:78–90、268–269 的参数、恢复、路由及取消。 |
| ACP-097 | acceptance | 974407c2 | passed | rust-protocol-runners.log 的 15、12、7 项，rust-full.log 解析与错误映射，rust-remaining.log:78–90、268–269 的参数、恢复、路由及取消。 |
| ACP-098 | acceptance | 974407c2 | passed | rust-protocol-runners.log 的 15、12、7 项，rust-full.log 解析与错误映射，rust-remaining.log:78–90、268–269 的参数、恢复、路由及取消。 |
| ACP-099 | acceptance | 974407c2 | not-run | harness-consumers.log、rust-remaining.log 的工作区与治理、注册冲突。缺独立工作区单程序完整图片、交互、别名及最长前缀组合证据。 |
| ACP-100 | acceptance | 974407c2 | passed | rust-protocol-runners.log、rust-full.log 的 strict_lf、registry、attachments 与 rust-remaining.log 的 D1、ACP-025、037。独立错误分类与受控附件路径。 |
| ACP-101 | acceptance | 974407c2 | passed | rust-protocol-runners.log、rust-full.log 的 strict_lf、registry、attachments 与 rust-remaining.log 的 D1、ACP-025、037。独立错误分类与受控附件路径。 |
| ACP-102 | acceptance | 974407c2 | passed | rust-protocol-runners.log、rust-full.log 的 strict_lf、registry、attachments 与 rust-remaining.log 的 D1、ACP-025、037。独立错误分类与受控附件路径。 |
| ACP-103 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 probe、issue514、d1、d9 与 daem_039。缺操作表逐请求号的完整保存、应用及实例启动证据。 |
| ACP-104 | acceptance | 974407c2 | passed | rust-remaining.log:78–90。driver_conformance 共 13 项含双轨真实子进程、启动/环境、恢复、回合、审批与定向取消，三个事件破坏对照和虚报恢复。 |
| ACP-105 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| HAPI-001 | acceptance | 974407c2 | failed | R1-HAPI-01。按旧断言。frozen-run2.log，3150544e 原样独立消费者在 100、149 行因 Delta 增加 background、display 而报 E0063、E0027。旧外部锁已在指定 1.98.1 生成。current-api-example.log 与两道架构门禁通过。d194c78e 和 974407c2 的 harness-api 树同为 817083185a82，追溯到 #582，属旧版兼容问题。 |
| HAPI-002 | acceptance | 974407c2 | passed | rust-full.log 的 negotiated_fork、snapshots_are_lazy、independent_handles 与 dbnd_006。rust-remaining.log:94–98 的受控并发与代际。 |
| HAPI-003 | acceptance | 974407c2 | passed | rust-full.log 的 negotiated_fork、snapshots_are_lazy、independent_handles 与 dbnd_006。rust-remaining.log:94–98 的受控并发与代际。 |
| HAPI-004 | acceptance | 974407c2 | passed | rust-full.log、rust-remaining.log 的 both_open_paths、dcr_001 至 008 与 dbnd_008。创建消费状态、显式值和恢复补交。 |
| HAPI-005 | acceptance | 974407c2 | passed | rust-full.log、rust-remaining.log 的 both_open_paths、dcr_001 至 008 与 dbnd_008。创建消费状态、显式值和恢复补交。 |
| HAPI-006 | acceptance | 974407c2 | passed | rust-full.log 独立工厂、受限入口、旧消费者及 interaction，rust-remaining.log 的配置、并发、定向取消、委派与大整数原帧。 |
| HAPI-007 | acceptance | 974407c2 | passed | rust-full.log 独立工厂、受限入口、旧消费者及 interaction，rust-remaining.log 的配置、并发、定向取消、委派与大整数原帧。 |
| HAPI-008 | acceptance | 974407c2 | passed | rust-full.log 独立工厂、受限入口、旧消费者及 interaction，rust-remaining.log 的配置、并发、定向取消、委派与大整数原帧。 |
| HAPI-009 | acceptance | 974407c2 | passed | rust-full.log 独立工厂、受限入口、旧消费者及 interaction，rust-remaining.log 的配置、并发、定向取消、委派与大整数原帧。 |
| HAPI-010 | acceptance | 974407c2 | passed | rust-remaining.log:78–90。driver_conformance 共 13 项含双轨真实子进程、启动/环境、恢复、回合、审批与定向取消，三个事件破坏对照和虚报恢复。 |
| HAPI-011 | acceptance | 974407c2 | not-run | 缺获准的隔离登录、真实双轨推理或指定工具实收，未运行收费轮次。pi-input.json 中测试目录两项高危阻止执行。受控进程和零轮诊断不替代。 |
| HAPI-012 | acceptance | 974407c2 | passed | rust-full.log 的 attachments、privacy、dbnd_004、005，rust-remaining.log 的 ACP-025、037、061，错误分类、归属、大小及诊断脱敏。 |
| IMB-012 | acceptance | 974407c2 | not-run | rust-remaining.log 中 D11、暂存清扫与真实受控 Codex 子进程，native-Paste.log、br02-https-wire.log、guest-lease.log、legacy.json 另核实暂存、断连、正式引用和旧孤儿。未在所有实机实测每轮 30 秒及长占用矩阵。 |
| PROT-001 | acceptance | 974407c2 | passed | rust-proto.log 的 45 项。主从帧与 Watch 双向往返、旧样本、未知字段和开放枚举、指令参数反例、零长及 256 KiB 临界和超限。 |
| PROT-002 | acceptance | 974407c2 | passed | rust-proto.log 的 45 项。主从帧与 Watch 双向往返、旧样本、未知字段和开放枚举、指令参数反例、零长及 256 KiB 临界和超限。 |
| PROT-003 | acceptance | 974407c2 | passed | rust-proto.log 的 45 项。主从帧与 Watch 双向往返、旧样本、未知字段和开放枚举、指令参数反例、零长及 256 KiB 临界和超限。 |
| PROT-004 | acceptance | 974407c2 | passed | rust-proto.log 的 45 项。主从帧与 Watch 双向往返、旧样本、未知字段和开放枚举、指令参数反例、零长及 256 KiB 临界和超限。 |
| PROT-005 | acceptance | 974407c2 | passed | rust-proto.log 的 remote_roles 与 forward_compatible，rust-full.log 的 rejects_backend_role_that_contradicts_hello_claim、rejects_local_only_kinds_and_incompatible_versions_before_backend、assembled_gateway_admits_remote_peers_only_through_trust_gate_registry。 |
| PROT-006 | acceptance | 974407c2 | passed | rust-proto.log 的 45 项。主从帧与 Watch 双向往返、旧样本、未知字段和开放枚举、指令参数反例、零长及 256 KiB 临界和超限。 |
| PROT-007 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-008 | acceptance | 974407c2 | passed | codec.in、codec2.log 外部消费者以两种错误分类逐字节回读 subscription_rejected。rust-proto.log、web-full.log 校验样本和 TS 分支。首轮 codec.log 外部默认工具链缺失，按项目固定版本补验。 |
| PROT-009 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-010 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-011 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-012 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-013 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-014 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-015 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-016 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-017 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-018 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-020 | acceptance | 974407c2 | not-run | 原 HarnessCircuitReset 及熔断枚举已被 PROT-038 的清退要求取代，原三指令矩阵不再适用。rust-proto.log 现行 prot_020_harness_guardrail_contracts_roundtrip_and_compat 与 rust-full.log 的 harness_config_commands_enforce_scope_and_redact_remote_paths 通过。 |
| PROT-021 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-022 | acceptance | 974407c2 | passed | rust-proto.log 对应用例编号的协议往返、旧样本、缺字段及脱敏断言。web-full.log、contract-dist.json 对应正负类型。crates/protocol/Cargo.toml 常规仅 serde、serde_json。 |
| PROT-023 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-024 | acceptance | 974407c2 | passed | rust-proto.log 默认模式校验 45/45。schema-export 纯导出启用两种更新开关，generate-mode.log 2/2、generate.json 双生成物字节相同。protocol-tree.json 正常依赖守恒，schema 指南五处核对，supply.log 与 workspace_dependency_rules 通过。 |
| PROT-025 | acceptance | 974407c2 | passed | rust-proto.log 的 timeline、capabilities、v1 样本及默认生成校验，web-full.log、contract-dist.json。核对能力与选项旧值、空项、未知、脱敏与跨端合同。 |
| PROT-026 | acceptance | 974407c2 | passed | rust-proto.log 的 timeline、capabilities、v1 样本及默认生成校验，web-full.log、contract-dist.json。核对能力与选项旧值、空项、未知、脱敏与跨端合同。 |
| PROT-027 | acceptance | 974407c2 | passed | rust-proto.log 的 timeline、capabilities、v1 样本及默认生成校验，web-full.log、contract-dist.json。核对能力与选项旧值、空项、未知、脱敏与跨端合同。 |
| PROT-028 | acceptance | 974407c2 | passed | rust-proto.log 的 timeline、capabilities、v1 样本及默认生成校验，web-full.log、contract-dist.json。核对能力与选项旧值、空项、未知、脱敏与跨端合同。 |
| PROT-029 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-030 | acceptance | 974407c2 | passed | rust-proto.log workbench c01/c02 双向兼容，rust-full.log 中 c01/c02 控制面拒绝、幂等与权限，prot_033_034 的清单/征询帧合并。web-full.log、contract-dist.json。 |
| PROT-032 | acceptance | 974407c2 | not-run | rust-proto.log workbench 编解码，rust-full.log 控制面和 web-full.log 类型回归。Linux、macOS 两个原生平台实测未齐。 |
| PROT-033 | acceptance | 974407c2 | passed | rust-proto.log workbench c01/c02 双向兼容，rust-full.log 中 c01/c02 控制面拒绝、幂等与权限，prot_033_034 的清单/征询帧合并。web-full.log、contract-dist.json。 |
| PROT-034 | acceptance | 974407c2 | passed | rust-proto.log workbench c01/c02 双向兼容，rust-full.log 中 c01/c02 控制面拒绝、幂等与权限，prot_033_034 的清单/征询帧合并。web-full.log、contract-dist.json。 |
| PROT-035 | acceptance | 974407c2 | not-run | rust-proto.log workbench 编解码，rust-full.log 控制面和 web-full.log 类型回归。Linux、macOS 两个原生平台实测未齐。 |
| PROT-036 | acceptance | 974407c2 | failed | rust-full.log 中控制面相关断言、web-full.log、spec.log 有结果，首轮 npm run check:rust 在 agy_mode_restore 两项失败，返回101。按原用例的全量命令要求记失败，不归因于协议。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| PROT-037 | acceptance | 974407c2 | failed | rust-full.log 中控制面相关断言、web-full.log、spec.log 有结果，首轮 npm run check:rust 在 agy_mode_restore 两项失败，返回101。按原用例的全量命令要求记失败，不归因于协议。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| PROT-038 | acceptance | 974407c2 | not-run | retired-refs2.json。当前动作与返回 48/48，等同 d194c78e，旧版 41 已被新增指令取代。当前无生产废弃符号，type-negatives.json 的 13 个负向断言通过，生成物同源。原条目要求归档后所有符号字面量为零，长期套件仍有旧操作步骤和负例，不能以现状签通过。 |
| PROT-039 | acceptance | 974407c2 | passed | rust-full.log:1477、1480，rust-remaining.log:619、620、621、622、623、624。工作区端口与真实客户端读取、内联与旁路及角色裁剪。rust-proto.log、web-full.log、retired-refs2.json 现行动作及返回 48/48 同基线，原用例的历史 41 已由后续协议新增动作取代。 |
| PROT-040 | acceptance | 974407c2 | passed | rust-proto.log 的 workbench 与 capabilities，rust-full.log 的 host_list_directories、host_create_directory、d10b_elicitation 及 web-full.log。权限、重复请求、错误映射和脱敏按现行协议。 |
| PROT-041 | acceptance | 974407c2 | passed | rust-proto.log 的 workbench 与 capabilities，rust-full.log 的 host_list_directories、host_create_directory、d10b_elicitation 及 web-full.log。权限、重复请求、错误映射和脱敏按现行协议。 |
| PROT-042 | acceptance | 974407c2 | passed | rust-proto.log 的 workbench 与 capabilities，rust-full.log 的 host_list_directories、host_create_directory、d10b_elicitation 及 web-full.log。权限、重复请求、错误映射和脱敏按现行协议。 |
| PROT-043 | acceptance | 974407c2 | passed | rust-proto.log 的 prot_042_to_044、rust-full.log 的 p3_cp1_d9_ops_metadata_and_harness_reload_env_rbac_and_passthrough 与 probe_stubs、web-full.log 类型回归。 |
| PROT-044 | acceptance | 974407c2 | failed | rust-full.log 中控制面相关断言、web-full.log、spec.log 有结果，首轮 npm run check:rust 在 agy_mode_restore 两项失败，返回101。按原用例的全量命令要求记失败，不归因于协议。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| PROT-045 | acceptance | 974407c2 | passed | rust-proto.log 的 workbench 与 capabilities，rust-full.log 的 host_list_directories、host_create_directory、d10b_elicitation 及 web-full.log。权限、重复请求、错误映射和脱敏按现行协议。 |
| PROT-046 | acceptance | 974407c2 | passed | rust-proto.log 的 timeline、capabilities、v1 样本及默认生成校验，web-full.log、contract-dist.json。核对能力与选项旧值、空项、未知、脱敏与跨端合同。 |
| PROT-047 | acceptance | 974407c2 | passed | rust-proto.log 默认生成逐字校验、web-full.log 类型、单测和构建通过。contract-dist.json 的 74 项负类型标注均无 TS2578，合同及桌面产物无测试文件。沿用现行协议的变体集与桌面双入口。 |
| PROT-048 | acceptance | 974407c2 | failed | rust-full.log 中控制面相关断言、web-full.log、spec.log 有结果，首轮 npm run check:rust 在 agy_mode_restore 两项失败，返回101。按原用例的全量命令要求记失败，不归因于协议。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| PROT-049 | acceptance | 974407c2 | not-run | 原迁包历史不是本次整合基线。仅核验 d194c78e 到受测提交的三份现行合同对象与默认生成命令，rust-proto.log。未将旧历史迁包比较推定通过。 |
| PROT-050 | acceptance | 974407c2 | passed | 工作区外 consumer-codec，引入真实 auriga-protocol，codec.in → codec2.log 2/2，含 Unicode、长度头、空帧、超限、单字节 JSON、截断。首次默认工具链未启动，显式 1.98.1 复核。 |
| PROT-051 | acceptance | 974407c2 | passed | rust-proto.log 的 timeline、capabilities、v1 样本及默认生成校验，web-full.log、contract-dist.json。核对能力与选项旧值、空项、未知、脱敏与跨端合同。 |
| PROT-052 | acceptance | 974407c2 | passed | protocol-tree.json 现行命令与包名符合，7 处旧称命中为样本、断言、迁移说明及测试步骤。retired-refs2.json 实际检查 474 个相对引用，0 缺失，首版 5 条为非文件协议样本。spec.log 通过。 |
| PROT-053 | acceptance | 974407c2 | passed | rust-proto.log 的 pairing_token_is_wire_only、future_extensions_normalize_inside_whole_frames、roext_003_extension_wire，web-full.log 的 contract-client-transport 与类型回归。 |
| PROT-054 | acceptance | 974407c2 | passed | rust-proto.log 的 pairing_token_is_wire_only、future_extensions_normalize_inside_whole_frames、roext_003_extension_wire，web-full.log 的 contract-client-transport 与类型回归。 |
| PROT-055 | acceptance | 974407c2 | passed | rust-remaining.log:466、467、468、469、470、471、472、473。本机协商只读扩展，请求标识重放、非法请求、失权后不投递及关闭。 |
| PROT-056 | acceptance | 974407c2 | passed | rust-full.log:1351、1362、1497、1544，rust-remaining.log:437、613。以现行 Node 私有网关的模块依赖为准。账本角色、身份错配、中继无会话以及信任签发可见性通过。 |
| PROT-057 | acceptance | 974407c2 | passed | rust-full.log:1333，rust-proto.log:8、26，rust-remaining.log:394、692。协议默认及显式 TTL、16MiB 边界和小容量实例、网关拒绝，另见 cno-remote-only.log:7、guest-lease.log 的 trns 组。 |
| PROT-058 | acceptance | 974407c2 | passed | rust-check.log、rust-proto.log、codec2.log、rust-full.log、wgit-client.log。协议拆分与重导出、外部消费者、v1 样本、帧长度空与超限及完整帧边界通过，protocol-tree.json 无受测版协议差异。 |
| PROT-059 | acceptance | 974407c2 | passed | rust-proto.log 的 pairing_token_is_wire_only、future_extensions_normalize_inside_whole_frames、roext_003_extension_wire，web-full.log 的 contract-client-transport 与类型回归。 |
| PROT-060 | acceptance | 974407c2 | passed | protocol-compile.json、protocol-recheck.json、rust-proto.log、generate.json、protocol-tree.json。空目标编译记录两条警告行，复核为 workspace.rs:86 的 deserialize_with，非 serde(other)，无 no-serde-warnings。受测版原执行 45 项通过，未知枚举、转码及生成物与 d194c78e 保持一致。 |
| CRT-001 | acceptance | 974407c2 | passed | rust-fetch.log、consumers.log。工作区外六组特性正反编译及依赖树通过，远程裸流编译拒绝。d194c78e 至本次 Cargo.toml、Cargo.lock、crates/client 无差异。 |
| CRT-002 | acceptance | 974407c2 | passed | rust-full.log 中 m4 的 crt_002_wss_frame_limit_ping_and_protocol_failure 和 crt_002_wss_handshake_deadline_and_cancelled_read，客户端 blocked_close、idle_sdk。真实回环，非外部节点。 |
| CRT-003 | acceptance | 974407c2 | passed | rust-full.log 的 remote::pump、remote::tests、peer::stopped_reader_cannot_hold_cancelled_writer、oversized_command、malformed_reply、cursor 与 interleaved。受控时钟、阻塞、分类和取消回执。 |
| CRT-004 | acceptance | 974407c2 | passed | rust-full.log 的 remote::pump、remote::tests、peer::stopped_reader_cannot_hold_cancelled_writer、oversized_command、malformed_reply、cursor 与 interleaved。受控时钟、阻塞、分类和取消回执。 |
| CRT-005 | acceptance | 974407c2 | passed | rust-full.log 的 recovery_over_real_frames、independent_applied_positions、shared_budget、reconnect_preflights、reduced_scope、long_connection_counts 与 dcn_009_wss。范围为独立客户端和连接泵。Vue 失权后的本地意图另列。 |
| CRT-006 | acceptance | 974407c2 | passed | rust-full.log 的 recovery_over_real_frames、independent_applied_positions、shared_budget、reconnect_preflights、reduced_scope、long_connection_counts 与 dcn_009_wss。范围为独立客户端和连接泵。Vue 失权后的本地意图另列。 |
| CRT-007 | acceptance | 974407c2 | passed | rust-full.log 的 recovery_over_real_frames、independent_applied_positions、shared_budget、reconnect_preflights、reduced_scope、long_connection_counts 与 dcn_009_wss。范围为独立客户端和连接泵。Vue 失权后的本地意图另列。 |
| CNO-001 | acceptance | 974407c2 | passed | rust-fetch.log、consumers.log。工作区外六组特性正反编译及依赖树通过，远程裸流编译拒绝。d194c78e 至本次 Cargo.toml、Cargo.lock、crates/client 无差异。 |
| CNO-002 | acceptance | 974407c2 | passed | cno-remote-only.log:9 pairing_single_request_and_cancellation，纯 remote。配对页合成提交、单查、拒绝、超时及取消。未实际批准配对。 |
| CNO-003 | acceptance | 974407c2 | passed | rust-full.log:871。兼容 native 向量及纯 remote 回调，cno-remote-only.log:8 测试签名向量、作用域、时效、标识与失败回传。 |
| CNO-004 | acceptance | 974407c2 | passed | cno-remote-only.log:7 attachment_request_limits_and_receipts，纯 remote。Range、2/16 MiB 两侧、异常与拒绝状态、回执摘要及不重试。 |
| CNO-005 | acceptance | 974407c2 | passed | rust-full.log 的 M4 desk_011、desk_012 和 desk_011_012 三项，真实无头节点和同机合成对端。m4_desktop_multinode_and_remote_mode.rs:1886–2027 双节点旧下载、暂存、401/403、每次唯一请求。未审批真实配对。 |
| CNO-006 | acceptance | 974407c2 | passed | rust-full.log 的 M4 desk_011、desk_012 和 desk_011_012 三项，真实无头节点和同机合成对端。m4_desktop_multinode_and_remote_mode.rs:1886–2027 双节点旧下载、暂存、401/403、每次唯一请求。未审批真实配对。 |
| WGIT-005 | acceptance | 974407c2 | passed | rust-full.log:1279，rust-proto.log:31，rust-remaining.log:624。wgit-client.log 在真实宿主和合同客户端间送达新旧和截断载荷。type-negatives.json、web-full.log、rust-proto.log 涵盖 null 与错型、完整帧预算及裁剪。 |
| WGIT-006 | acceptance | 974407c2 | passed | web-full.log 与 dual-vue.log 的 vue-workspace-lists 单元和双核实测，文件三态、截断、普通文件预览与引用和逆序返回，旧响应不得改当前结果。dual-solid.log 核实旧版入口回归。 |
| IMB-013 | acceptance | 974407c2 | passed | rust-proto.log 45 项，协议 json_schema.rs:566/579 的指令/响应各 48 项，rust-protocol-runners.log 15/12/7，web-full.log 契约与旧样本，revision.json 表明受保护协议未混入 Vue 侧生成件。 |
| IMB-014 | acceptance | 974407c2 | not-run | rust-full.log、web-full.log 分层覆盖命令幂等与晚到回执。缺双真实窗口并发节点上重启同号、ReceiptUnavailable 和先后改名全序实证。 |
| IMB-018 | acceptance | 974407c2 | passed | 受测提交 974407c2，rust-remaining.log、tsref-007.log、web-full.log:46、unit-inventory.json。真实恢复和投影 TSREF-004 及 IMB-QA-02 均命中，historyx@3、historyxx@5。旧反例 a8ab35d1 仅移入其子 b983f2a9 的 TSREF-004 后误得 historyxxx，后者原版通过，二者均不在受测版祖先链。期望由 0a35c160 进入受测线，见 anchors-export.json、anchor-red.log、anchor-green.log。另见 11e02c3b 同名索引对照，Vue 翻页故障另计。 |
| IMB-019 | acceptance | 974407c2 | not-run | rust-full.log:818、1093，rust-proto.log:47、48，rust-remaining.log:407、589、590、591。跨节点、主子推理、消息、历史差异分段，修订、撤权、重试与错误位置有命中。双核见 dual-host-vue.log。缺同一组真实工具输入及输出逐段还原并在解除引用时复验。 |
| IMB-020 | acceptance | 974407c2 | passed | dual-host.log:5–8 真实 HeadlessHost 控制连接等限、超限和另订阅，dual-host-vue.log:12–19、35–42 两内核与独立宿主超时、缺口、断连、换代及同代续订，旧页被丢弃。此项检查同代补齐与实收次数，新代丢失选择和跟随另按 IVW-011 判失败。 |
| CSTR-001 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-002 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-003 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-004 | acceptance | 974407c2 | passed | rust-remaining.log 的 cstr_004_parity 与 cstr_006_persistent，rust-full.log 的内存对照。SQLite 与内存恢复降级、幂等裁剪和审批冲突。 |
| CSTR-005 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-006 | acceptance | 974407c2 | passed | rust-remaining.log 的 cstr_004_parity 与 cstr_006_persistent，rust-full.log 的内存对照。SQLite 与内存恢复降级、幂等裁剪和审批冲突。 |
| CSTR-007 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-008 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-009 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| CSTR-010 | acceptance | 974407c2 | not-run | Windows 上按 storage_integration、control-store 与 node 对应编号核对锁、备份、迁移及授权交易，见 rust-full.log、rust-remaining.log。未完成 macOS、Linux 原生同版本。 |
| IMB-015 | acceptance | 974407c2 | passed | rust-full.log:1287、1289、1290、1291、1301、1420，rust-remaining.log:552。DREG-008 中内存与磁盘键交叉冲突、损坏行、加入与取消、精确淘汰，并核对双端并发和写锁约束。 |
| IMB-017 | acceptance | 974407c2 | passed | rust-full.log:897、904，rust-remaining.log:350、423、428、475、552、554。真实临时 SQLite 和内存对照，旧库升级、拒绝新库或损坏库、恢复、回执事务与删除重放。时钟与容量另见 IMB-015。 |
| DESK-001 | acceptance | 974407c2 | not-run | Windows 无头构建与默认桌面、受控程序核验见 rust-cli.log、rust-build.log、rust-full.log。旧 desktop-shell 特性已按 DESK-015 分包。未在 macOS 原生启动并独立复跑。 |
| DESK-002 | acceptance | 974407c2 | not-run | rust-full.log:936，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-003 | acceptance | 974407c2 | not-run | Windows 双入口 Release 串行，desk-s.json、desk-v.json 五样中位数首次就绪/总时长/热握手分别 1052/1139/5.83 和 962/1047/5.83 ms，符合此判据。另两平台原生未测。逐次窗口交互另见 IVS-009。 |
| DESK-004 | acceptance | 974407c2 | not-run | rust-full.log:933，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-005 | acceptance | 974407c2 | not-run | rust-full.log:934，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-006 | acceptance | 974407c2 | not-run | rust-full.log:933，rust-remaining.log:615。web-full.log 与 dual-solid.log 116/116，双核默认 Solid 布局及边界验证。缺各原生目标系统执行。 |
| DESK-007 | acceptance | 974407c2 | not-run | rust-full.log:935，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-008 | acceptance | 974407c2 | not-run | rust-full.log:951，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-009 | acceptance | 974407c2 | not-run | 真实账号、专用计费授权和推理条件未具备，未访问个人账号。独立探测与合成原生协议仅作分列证据，不计入真实推理。Pi 另受 pi-admission.log 限制。 |
| DESK-010 | acceptance | 974407c2 | not-run | rust-full.log:956，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-011 | acceptance | 974407c2 | not-run | rust-full.log:958、960，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-012 | acceptance | 974407c2 | not-run | rust-full.log:959，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-013 | acceptance | 974407c2 | not-run | rust-full.log:962，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DESK-014 | acceptance | 974407c2 | failed | rust-full.log 的 M3、M4、窗口权限和桥接测试通过，整套 npm run check:rust 在 agy_mode_restore 两项失败，分时 rust-agy-failed-only.log 已恢复。受全量口径约束，不把重试覆盖为通过。 |
| DESK-015 | acceptance | 974407c2 | not-run | 受测 Cargo.toml 的成员数已由后续拆分与合并调整至 12 个。rust-cli.log、rust-build.log 和启动组验证 Windows 默认构建及命令。无迁移前版本全量帮助文本、错误参数和运行时依赖同条件比对。 |
| DESK-016 | acceptance | 974407c2 | not-run | sdk-life.in、sdk-life.log、sdk-guards.json。外部消费者在无 test-support 条件下完成真实节点生命周期，12 组反例均在目标公开接口处编译拒绝。节点公开层与测试层另见 node-consumers.log、rust-doc.log。此记录仅覆盖现有环境，缺按原套件要求的三原生平台对照。 |
| DESK-017 | acceptance | 974407c2 | not-run | sdk-life.log、sdk-life.in。持锁后控制库故障、竞争拒绝、受控进程运行与挂起审批各 1，停机后同根同身份重开、恢复 1、运行 0、批准与总裁决均 0。此记录仅覆盖现有环境，缺按原套件要求的三原生平台对照。 |
| DESK-018 | acceptance | 974407c2 | not-run | desktop-tree.json、channel-raw-2.log 与 channel-desktop-2.log 外部实际每项首帧、版本、作用域、异节点各拒 1，所有者成功 1，无变更。两种普通入口及显式备选真实 Windows 重附着见 timing-s.json、timing-v.json、timing-explicit.json。初次通道测试参数展开错误已更正，缺另两原生平台。 |
| DESK-019 | acceptance | 974407c2 | failed | Windows 普通发行窗口 timing-s.json 与 timing-v.json，各三组五轮均可交互，新根冷启动 ≤1500 ms 分别超 3/5、4/5，原根复启均达标。普通窗口热附着累计握手缺逐轮独立计时，自动退出中位数另见 desk-s.json、desk-v.json。未测另两平台原生。 |
| DESK-020 | acceptance | 974407c2 | not-run | Windows rust-full.log:936、947，desk-002.log、guard-s.log、guard-v.log、attach-s.json、attach-v.json 以及 native-Approval.log 和 native-Lifecycle.log。有锁等待、取消、重附着、失联及待决审批对照，macOS、Linux 原生未齐。 |
| DESK-021 | acceptance | 974407c2 | not-run | Windows rust-full.log:956、961 的旧配置兼容、参数拒绝和新根身份，native-Empty.log、desk-s.json、desk-v.json 与普通启动时序均有实窗。未齐两地原生平台。 |
| DESK-022 | acceptance | 974407c2 | failed | rust-full.log 的 M3、M4、窗口权限和桥接测试通过，整套 npm run check:rust 在 agy_mode_restore 两项失败，分时 rust-agy-failed-only.log 已恢复。受全量口径约束，不把重试覆盖为通过。 |
| DCN-005 | acceptance | 974407c2 | not-run | rust-full.log:880、882、1333、1337，rust-remaining.log:399。本机流断开、上传提交后回写失败与到期、客户端限制均有命中。欠元数据 0/4096/4097 全部临界与双方刷新、取消精确时序联合证据。 |
| DCN-006 | acceptance | 974407c2 | not-run | rust-full.log:665、913、934、959，rust-remaining.log:572。分层核对读取范围、主动内容、共享删除与节点旁路。缺真实主窗口同时读写和删除大附件的同一次记录。 |
| DCN-007 | acceptance | 974407c2 | not-run | rust-full.log:958、959、960，rust-remaining.log:394、396、398。合成回环、真实 TLS 和两端互证，欠正式窗口同轮代理撤权 403、断连 503、无本地回落及内容头完整链实测。 |
| DCN-008 | acceptance | 974407c2 | not-run | rust-full.log:877、889、890、958、959、960、1427、1503。合成双节点同号与错误握手、撤销窗口见上述和 web-full.log。欠同一试验中受控错握手、双节点交错查询和撤权的逐连接实收计数。 |
| DCN-009 | acceptance | 974407c2 | failed | rust-full.log:872、878、955。底层回放和应用位置通过。receipt-issue.log 的 Vue 归档/恢复/删除对未知结果不作区分，SQA-R1-04 直接违背未确认命令须显示未知。未在真实远端重现。 |
| WKBN-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。contract-client-transport 的握手、断连、请求路由与静态工作区边界。 |
| WKBN-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。contract-client-timeline-recovery、multinode-client 和 timeline-helpers 的恢复、排序及隔离。 |
| WKBN-003 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。时间线、检视器和 Markdown 回归覆盖渲染与危险链接。缺逐层子委派递归分页原例的独立证据。 |
| WKBN-004 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。conversation-timeline 的待审批与终态同步已有覆盖。未逐项证明原审批卡的每种旧状态迁移。 |
| WKBN-005 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。desktop-workbench 场景2、3及 workbench-composer 覆盖生命周期、队列和附件。缺旧界面全部角色切换及释放时序证据。 |
| WKBN-006 | acceptance | 974407c2 | failed | spec.log、web-full.log 均成功。rust-full.log 的 npm run check:rust 在 agy_mode_restore 两例失败，退出101。执行时有负载，后续分时补验另列，不覆盖首次全量失败。三平台原生全量未齐。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| WKBN-007 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。external-preview、workbench-sidebar 和 desktop-workbench 场景2、9覆盖按需加载和双路径。未直接核实原对话库条目数。 |
| WKBN-008 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-ops-inspector、desktop-workbench 场景1、5及新设置覆盖脱敏、运维与检查器。缺旧面板全路径对照。 |
| WKBN-009 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。场景1、6与 desktop-smoke 覆盖关窗、失联、窄窗。未分别逐件复验所有原面板与三平台安全区。 |
| WKBN-010 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。multinode-client 与 workbench-multinode 的并行路由、隔离和类型边界。 |
| WKBN-011 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。场景1、2、8、10与 workbench-multinode 覆盖直启与跨节点。关联 WKBN-003 至009 证据不齐。 |
| WKBN-012 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-multinode 含配对文本与错误校验。缺两内核完整四类断连、轮询节流、操作和窄窗组合的原用例。 |
| WKBN-013 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。新设置 WKBN-033 及场景5有对照，缺原 HostOpsPanel 全组合回归。 |
| WKBN-014 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。storage-helpers 与场景5覆盖账单和瘦身。缺每种本机、远端授权与窄窗组合。 |
| WKBN-017 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-multinode 与场景1、5、WHS-004 包含仅通知角色和分级授权。旧 HostOpsPanel 全路径未齐。 |
| WKBN-018 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。合同与时间线已执行。该项关联 WKBN-003 至006 原回归不全。 |
| WKBN-019 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-shell、workbench-shell-foundation 与静态边界。含三主题、安全区、分隔条钳位、Esc 和窄窗。 |
| WKBN-020 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-shell、workbench-shell-foundation 与静态边界。含三主题、安全区、分隔条钳位、Esc 和窄窗。 |
| WKBN-021 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。合同时间线恢复与 workbench-store，多节点复合键、预览、草稿切换与释放。 |
| WKBN-022 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。合同时间线恢复与 workbench-store，多节点复合键、预览、草稿切换与释放。 |
| WKBN-023 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。conversation-canvas、markdown-renderer、conversation-timeline、markdown-table 的安全渲染、门禁与过程密度。 |
| WKBN-024 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。conversation-canvas、markdown-renderer、conversation-timeline、markdown-table 的安全渲染、门禁与过程密度。 |
| WKBN-025 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。code-diff-engine、workbench-inspector-model 与 workbench-inspector 的双源、快照、主子审阅和还焦。 |
| WKBN-026 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。code-diff-engine、workbench-inspector-model 与 workbench-inspector 的双源、快照、主子审阅和还焦。 |
| WKBN-027 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。code-diff-engine、workbench-inspector-model 与 workbench-inspector 的双源、快照、主子审阅和还焦。 |
| WKBN-028 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals、workbench-sidebar 同名目录、外部预览、上下文菜单及重排。 |
| WKBN-029 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals、workbench-sidebar 同名目录、外部预览、上下文菜单及重排。 |
| WKBN-030 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals、workbench-sidebar 同名目录、外部预览、上下文菜单及重排。 |
| WKBN-031 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 单元及双核、静态边界、六标签、权限分级、网关与命令中心。 |
| WKBN-032 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 单元及双核、静态边界、六标签、权限分级、网关与命令中心。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-033 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 单元及双核、静态边界、六标签、权限分级、网关与命令中心。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-034 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 单元及双核、静态边界、六标签、权限分级、网关与命令中心。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-035 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 单元及双核、静态边界、六标签、权限分级、网关与命令中心。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-036 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-composer 单元与双核，能力显隐、临时附件、输入意图与文件引用。 |
| WKBN-037 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-composer 单元与双核，能力显隐、临时附件、输入意图与文件引用。 |
| WKBN-038 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。静态边界、desktop-workbench 场景1至12、desktop-smoke 两内核覆盖默认旧生产和预览。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-039 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。静态边界、desktop-workbench 场景1至12、desktop-smoke 两内核覆盖默认旧生产和预览。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-040 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals、desktop-workbench 场景7、12与 #395/#402。模型、权限、新建和异构切换。 |
| WKBN-041 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals、desktop-workbench 场景7、12与 #395/#402。模型、权限、新建和异构切换。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-042 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command、场景5、12、WHS-003/004，显式参数与本机入口隔离。 |
| WKBN-043 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals 与 desktop-workbench 场景12、WKBN-045，目录导航及新建子目录。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-044 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-session-review 单元与双核的能力门控、四目标与焦点。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-045 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-sidebar-modals 与 desktop-workbench 场景12、WKBN-045，目录导航及新建子目录。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-046 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。desktop-workbench #404 及 #427 双核联动与相关单元。 |
| WKBN-047 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。conversation-timeline #420 和受控模型，URL 授权及只读引导。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-048 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-composer 动态图像前置、workbench-sidebar 外部会话能力标记与缺省处理。 |
| WKBN-049 | acceptance | 974407c2 | not-run | web-full.log、unit-inventory.json、dual-solid.log。workbench-composer 动态图像前置、workbench-sidebar 外部会话能力标记与缺省处理。Windows 本地回归与双内核单列，缺本提交三平台 CI。 |
| WKBN-050 | acceptance | 974407c2 | failed | spec.log、web-full.log 均成功。rust-full.log 的 npm run check:rust 在 agy_mode_restore 两例失败，退出101。执行时有负载，后续分时补验另列，不覆盖首次全量失败。三平台原生全量未齐。rust-agy-failed-only.log 分时仅补失败两项，2/2。 |
| WHS-001 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 的来源与参数、desktop-workbench #508 本机和两远程角色。 |
| WHS-002 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 的来源与参数、desktop-workbench #508 本机和两远程角色。 |
| WHS-003 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 的来源与参数、desktop-workbench #508 本机和两远程角色。 |
| WHS-004 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-settings-command 的来源与参数、desktop-workbench #508 本机和两远程角色。 |
| WKBN-051 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-session-recovery 单元及双核，原会话、待回执、人为重试和跨节点隔离。 |
| WKBN-052 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-session-recovery 单元及双核，原会话、待回执、人为重试和跨节点隔离。 |
| WKBN-053 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-session-recovery 单元及双核，原会话、待回执、人为重试和跨节点隔离。 |
| WKBN-054 | acceptance | 974407c2 | passed | web-full.log、unit-inventory.json、dual-solid.log。workbench-session-recovery 单元及双核，原会话、待回执、人为重试和跨节点隔离。 |
| TRST-001 | acceptance | 974407c2 | not-run | rust-full.log 的信任域和合成账本测试。真实账户及设备未用，三平台原生同提交未齐。 |
| TRST-002 | acceptance | 974407c2 | not-run | rust-full.log 的信任域和合成账本测试。真实账户及设备未用，三平台原生同提交未齐。 |
| TRST-003 | acceptance | 974407c2 | passed | rust-full.log 对应 trst_003、trst_004、trst_009，rust-remaining.log 的 M4 真实节点合成客户端握手及角色降级，rust-doc.log 编译期反例。未操作真实设备。 |
| TRST-004 | acceptance | 974407c2 | passed | rust-full.log 对应 trst_003、trst_004、trst_009，rust-remaining.log 的 M4 真实节点合成客户端握手及角色降级，rust-doc.log 编译期反例。未操作真实设备。 |
| TRST-005 | acceptance | 974407c2 | not-run | rust-full.log 的信任域和合成账本测试。真实账户及设备未用，三平台原生同提交未齐。 |
| TRST-006 | acceptance | 974407c2 | not-run | rust-full.log 的信任域和合成账本测试。真实账户及设备未用，三平台原生同提交未齐。 |
| TRST-007 | acceptance | 974407c2 | not-run | rust-full.log 的信任域和合成账本测试。真实账户及设备未用，三平台原生同提交未齐。 |
| TRST-008 | acceptance | 974407c2 | not-run | rust-full.log 的信任域和合成账本测试。真实账户及设备未用，三平台原生同提交未齐。 |
| TRST-009 | acceptance | 974407c2 | passed | rust-full.log 对应 trst_003、trst_004、trst_009，rust-remaining.log 的 M4 真实节点合成客户端握手及角色降级，rust-doc.log 编译期反例。未操作真实设备。 |
| DAEM-001 | acceptance | 974407c2 | not-run | rust-remaining.log:308，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-002 | acceptance | 974407c2 | not-run | rust-remaining.log:306、307，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-003 | acceptance | 974407c2 | not-run | rust-remaining.log:309，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-004 | acceptance | 974407c2 | not-run | rust-remaining.log:314，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-005 | acceptance | 974407c2 | failed | 通常根和分离工作区成功，rust-remaining.log:310/339。原 DAEM-005 同路径兼工作区复核见 NPKG-005，实测 237/238 字节通过，264/282 不通过（OS 267）。其他原生平台未齐。 |
| DAEM-006 | acceptance | 974407c2 | failed | perf-perf-src-006.log。Windows Release 候选闲置 17563648 B、0% CPU，5 次启动 552.960/489.067/452.981/479.687/473.721ms，首轮 >500ms，exit101。clean_stop 均 <84ms。perf-perf-src-006-tail.log 仅诊断，补回收 554/571/575ms、清零重获锁，不替代原失败。作为另案性能问题保留原门槛，本轮未更改。 |
| DAEM-007 | acceptance | 974407c2 | not-run | 真实账号、专用计费授权和推理条件未具备，未访问个人账号。独立探测与合成原生协议仅作分列证据，不计入真实推理。Pi 另受 pi-admission.log 限制。 |
| DAEM-008 | acceptance | 974407c2 | not-run | rust-remaining.log:343、344，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-009 | acceptance | 974407c2 | not-run | rust-remaining.log:345，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-010 | acceptance | 974407c2 | not-run | rust-remaining.log:349，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-011 | acceptance | 974407c2 | not-run | rust-remaining.log:353，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-013 | acceptance | 974407c2 | not-run | rust-remaining.log:376、377，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。perf-perf-src-013.log，受测版独占 Release 忽略项 1/1。 |
| DAEM-014 | acceptance | 974407c2 | not-run | rust-remaining.log:378，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-015 | acceptance | 974407c2 | not-run | rust-remaining.log:383，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。perf-perf-src-015.log，受测版独占 Release 忽略项 1/1。 |
| DAEM-016 | acceptance | 974407c2 | not-run | rust-remaining.log:385，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-017 | acceptance | 974407c2 | not-run | rust-remaining.log:389，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-018 | acceptance | 974407c2 | not-run | rust-remaining.log:391，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-019 | acceptance | 974407c2 | not-run | rust-remaining.log:571，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-020 | acceptance | 974407c2 | not-run | rust-remaining.log:572，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-021 | acceptance | 974407c2 | not-run | rust-remaining.log:563，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-022 | acceptance | 974407c2 | not-run | rust-remaining.log:564，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-023 | acceptance | 974407c2 | not-run | rust-remaining.log:565，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-024 | acceptance | 974407c2 | not-run | rust-full.log:1568，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-025 | acceptance | 974407c2 | not-run | headless_session_loop.rs:2151–2158 核实显式入口和文件校验。缺获准专用认证与计费条件，未执行 daem_025_real_agy_acp_e2e，绝不以替身或独立握手代替。 |
| DAEM-026 | acceptance | 974407c2 | not-run | rust-remaining.log:412，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-027 | acceptance | 974407c2 | not-run | rust-remaining.log:413，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-028 | acceptance | 974407c2 | not-run | rust-remaining.log:408，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-029 | acceptance | 974407c2 | not-run | rust-remaining.log:405，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-030 | acceptance | 974407c2 | not-run | rust-remaining.log:619，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-031 | acceptance | 974407c2 | not-run | rust-remaining.log:623，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-032 | acceptance | 974407c2 | not-run | rust-remaining.log:620，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-033 | acceptance | 974407c2 | not-run | rust-full.log:924、925，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-034 | acceptance | 974407c2 | not-run | rust-full.log:1463、1512、1523，rust-remaining.log:335。宿主配置和诊断、目录与按需探测有 Windows 结果，三原生平台未齐。 |
| DAEM-035 | acceptance | 974407c2 | not-run | headless_session_loop.rs:2151–2158 核实显式入口和文件校验。缺获准专用认证与计费条件，未执行 daem_025_real_agy_acp_e2e，绝不以替身或独立握手代替。 |
| DAEM-036 | acceptance | 974407c2 | not-run | rust-full.log:681、1478、1479，rust-remaining.log:621、622。受控工作区目录边界、拒绝及本机/合成远端分类在 Windows 通过，缺其他原生系统。 |
| DAEM-037 | acceptance | 974407c2 | not-run | rust-full.log:681、1478、1479，rust-remaining.log:621、622。受控工作区目录边界、拒绝及本机/合成远端分类在 Windows 通过，缺其他原生系统。 |
| DAEM-038 | acceptance | 974407c2 | not-run | rust-full.log:1311，rust-remaining.log:267。孤立附件清理、延迟回收和多实例隔离已验证 Windows，三原生平台未齐。 |
| DAEM-039 | acceptance | 974407c2 | passed | rust-full.log:1346、1566，rust-remaining.log:272。缺失和无效驱动配置、兼容读取、配置换代失败与旧值隔离。 |
| DAEM-040 | acceptance | 974407c2 | passed | rust-full.log:1346、1566，rust-remaining.log:272。缺失和无效驱动配置、兼容读取、配置换代失败与旧值隔离。 |
| WGIT-001 | acceptance | 974407c2 | passed | rust-full.log:835、849、851、853、856，rust-remaining.log:597、598、599。Windows 独立命令、双流上限、路径和环境过滤、非法分支无启动。 |
| WGIT-002 | acceptance | 974407c2 | not-run | Windows rust-full.log:716 及管道/回收测试。wgit-002.log 的默认文件与工作树截止实测 5.031s、30.003s。guest-platform-run.log 的 output、supervision 与 guest-workspace-run.log 的 Unix 等待通过。缺全平台原生，Linux 客体未跑实时 Git 代理的双流全矩阵。 |
| WGIT-003 | acceptance | 974407c2 | not-run | rust-full.log:843、845、846、847，rust-remaining.log:624。Windows 真实本机连接下受管 Git 与子进程、关闭时排空。缺 Unix 身份发布前注册窗口与完整关停实测。 |
| WGIT-004 | acceptance | 974407c2 | passed | rust-full.log:833、838、854、863，rust-remaining.log:619、620、623。真实和受控仓库两种列表、前缀与边界、不可用与截断、统计缺失及读取权限均覆盖。 |
| IMB-003 | acceptance | 974407c2 | not-run | rust-full.log:928、958、960、1365、1369、1448、1546，rust-remaining.log:393。临时测试宿主与独立节点按层验握手、权限和审批争用。native-Shared*.log 见真正双窗结果。未覆盖获批真实远程窗口、全过期配对 404 和本机足迹联合实测。 |
| IMB-006 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 中的双实例停机、延迟回收、失败再试、实例锁与作用域隔离，plat-104.log 和 guest-platform-run.log 补交接。缺三原生平台同组实测，故障并行收尾未逐一追踪资源身份。 |
| IMB-028 | acceptance | 974407c2 | not-run | Windows 的 Git 沙箱、组清理和跨端预算见 wgit-client.log、wgit-002.log、rust-remaining.log、type-negatives.json。guest-workspace-run.log 的 Unix 组等待与真实 Git，原环境一项失败，guest-workspaceps-run.log 仅补失败项。原生平台未齐。guest-workspaceps.log 记录 BusyBox ps 对必需参数不兼容和 procps 正常。 |
| PLAT-001 | acceptance | 974407c2 | not-run | rust-full.log 平台 paths、lock、random 模块及节点 resolves_default_and_isolated_host_paths 通过。缺三原生系统，macOS 排除云同步与 Unix 路径/锁未在目标机复验。 |
| PLAT-002 | acceptance | 974407c2 | passed | rust-full.log 的 paths::rejects_root_and_windows_service_accounts 和节点 resolves_default_and_isolated_host_paths。普通用户及模拟 Unix 超级用户、Windows 系统账户边界。 |
| PLAT-003 | acceptance | 974407c2 | not-run | rust-full.log 平台 paths、lock、random 模块及节点 resolves_default_and_isolated_host_paths 通过。缺三原生系统，macOS 排除云同步与 Unix 路径/锁未在目标机复验。 |
| PLAT-004 | acceptance | 974407c2 | not-run | rust-full.log 平台 paths、lock、random 模块及节点 resolves_default_and_isolated_host_paths 通过。缺三原生系统，macOS 排除云同步与 Unix 路径/锁未在目标机复验。 |
| PLAT-005 | acceptance | 974407c2 | not-run | rust-full.log 平台 paths、lock、random 模块及节点 resolves_default_and_isolated_host_paths 通过。缺三原生系统，macOS 排除云同步与 Unix 路径/锁未在目标机复验。 |
| PLAT-006 | acceptance | 974407c2 | not-run | rust-full.log 的 process::tests、ipc::tests。Windows 去本机环境、进程树及孙进程、双向管道及 EOF、读取超时、停机、分离启动和对端路径通过。未获三原生平台完整结果。 |
| PLAT-007 | acceptance | 974407c2 | not-run | rust-full.log 的 process::tests、ipc::tests。Windows 去本机环境、进程树及孙进程、双向管道及 EOF、读取超时、停机、分离启动和对端路径通过。未获三原生平台完整结果。 |
| PLAT-008 | acceptance | 974407c2 | not-run | rust-full.log 的 env::tests 验证 Windows 环境采集和合成敏感值脱敏。其余登录 shell 与挂起回收须原生 macOS/Linux，未齐。 |
| PLAT-009 | acceptance | 974407c2 | not-run | rust-full.log 的 env::tests 验证 Windows 环境采集和合成敏感值脱敏。其余登录 shell 与挂起回收须原生 macOS/Linux，未齐。 |
| PLAT-010 | acceptance | 974407c2 | not-run | rust-full.log 的 IPC 深层目录、字节往返、拒绝跨身份及受管树。Windows 路径已测，Unix 实机未齐。 |
| PLAT-011 | acceptance | 974407c2 | not-run | rust-full.log 的 IPC 深层目录、字节往返、拒绝跨身份及受管树。Windows 路径已测，Unix 实机未齐。 |
| PLAT-012 | acceptance | 974407c2 | passed | rust-remaining.log:434、435、436、437、438、439、440、597。CI 与 commitlint 配置复核。rust-full.log 的全目标 Clippy 无警告，supply.log 全特性 cargo deny 锁定源、许可、禁用和公告四类均通过。 |
| PLAT-013 | acceptance | 974407c2 | not-run | rust-full.log 的 process::tests、ipc::tests。Windows 去本机环境、进程树及孙进程、双向管道及 EOF、读取超时、停机、分离启动和对端路径通过。未获三原生平台完整结果。 |
| PLAT-014 | acceptance | 974407c2 | not-run | rust-full.log 的 process::tests、ipc::tests。Windows 去本机环境、进程树及孙进程、双向管道及 EOF、读取超时、停机、分离启动和对端路径通过。未获三原生平台完整结果。 |
| PLAT-015 | acceptance | 974407c2 | not-run | rust-full.log 的 process::tests、ipc::tests。Windows 去本机环境、进程树及孙进程、双向管道及 EOF、读取超时、停机、分离启动和对端路径通过。未获三原生平台完整结果。 |
| PLAT-016 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。tree-proof.json 六目标依赖和 cross-* 交叉编译只能补证。rust-remaining.log 的 desktop_shell_runtime_closure_forbids_option_ext_and_build_only_mpl_across_all_six_targets，六目标非宏闭包实际守护通过。tree-proof.json 含宏的展开仅作对照。补丁保留 LICENSE-MIT 与 LICENSE-APACHE，锁中无 option-ext，S1 探针代码未残留，supply.log、spec.log 通过。 |
| PLAT-017 | acceptance | 974407c2 | not-run | rust-full.log:735，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| PLAT-018 | acceptance | 974407c2 | not-run | Windows 不具备 Linux 原生密钥环环境。合成来宾的特定回退配置不可充抵真实密钥环及桌面会话。 |
| PLAT-019 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。tree-proof.json 六目标依赖和 cross-* 交叉编译只能补证。tree-proof.json 六目标图及重复依赖，Cargo.lock 无 aws-lc-rs、aws-lc-sys、openssl、openssl-sys。supply.log 公告、许可、禁项和源均通过。rust-remaining.log 和 rust-full.log 的依赖方向、节点四层、纯平台和远端模块隔离均通过，rust-check.log 与两交叉 clippy 通过。 |
| PLAT-020 | acceptance | 974407c2 | not-run | rust-full.log 平台 net_watch 模块的四项 Windows 初始化、去抖、失败及幂等回收通过。缺其余原生系统。 |
| PLAT-021 | acceptance | 974407c2 | not-run | rust-full.log:664，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| PLAT-022 | acceptance | 974407c2 | not-run | rust-full.log 与 rust-remaining.log 的 workspace、process 和 WGIT，真实本机 Git 工具及合成仓库有覆盖。macOS/Linux 原生矩阵未齐。 |
| PLAT-023 | acceptance | 974407c2 | passed | rust-full.log:858、861、865，rust-remaining.log:258、259、260、261。Windows 真实 Git 与节点的创建、主仓库清理、冲突、分叉补偿、重启、拒绝越界和回收。 |
| PLAT-025 | acceptance | 974407c2 | not-run | Windows 的 host_paths、CLI、节点启动与隔离根见 rust-full.log、rust-remaining.log、native-Empty.log。guest-platform-run.log、guest-cli.log 补 Linux RAM 客体及临时密钥。未执行 macOS 备份排除与原生三方密钥回读。 |
| PLAT-026 | acceptance | 974407c2 | passed | rust-full.log:668、698、735、871、916、1327、1444、1447。另见 guest-platform-run.log 的 Linux 临时密钥及签名、cno-remote-only.log 的互操作。所测均用隔离测试材料。 |
| PLAT-027 | acceptance | 974407c2 | not-run | rust-full.log:858、861、865，rust-remaining.log:258、259、260、261。Windows 真实 Git 与节点的创建、主仓库清理、冲突、分叉补偿、重启、拒绝越界和回收。Linux 客体 guest-workspace-run.log 中 SESS-028 首次失败。/bin/ps 对要求参数不兼容，仅将客体 ps 指向原受核验的 procps 后在 guest-workspaceps-run.log 目标 1/1 通过。不推定唯一原因。 |
| PLAT-028 | acceptance | 974407c2 | passed | rust-full.log:657、808、995、1082、1506，rust-proto.log:22，rust-remaining.log:244、268、269。合成链接与计数端口，ACP 解析、平台复核、只允许 LocalOwner，取消和摘要脱敏。harness_governance_d1_d11_e2e、受控驱动真实传参另见 IMB-010。 |
| PLAT-029 | acceptance | 974407c2 | passed | rust-remaining.log:600、607、608、613、614。desktop-tree.json 普通包与显式备选工作区闭包不同，显式才有 node。运行时和测试特性界线及模块分层通过。 |
| DCN-001 | acceptance | 974407c2 | passed | rust-build.log、rust-check.log、rust-remaining.log。库与 auri 无头同源，workspace_dependency_rules 的 19 项及 node_layer_rules 的 7 项命中，默认生产图无反向依赖，双库隔离，desktop-tree.json 无 test-support，guest-tree.json 独立 CLI 无 GUI。 |
| DCN-002 | acceptance | 974407c2 | passed | rust-remaining.log:597、609、612。consumers.log 工作区外 6 组独立消费，含 local、remote、组合、native 及指定缺口负例。 |
| DCN-003 | acceptance | 974407c2 | not-run | Windows guard-s.log、guard-v.log、attach-s.json、attach-v.json、timing-explicit.json、sdk-life.log 真实普通及备选入口的附着、等待与争锁。guest-cli.log 两次同根重开。未覆盖全部默认及显式根组合、原生三端的相同重试时序。 |
| DCN-004 | acceptance | 974407c2 | not-run | Windows 的 host_paths、CLI、节点启动与隔离根见 rust-full.log、rust-remaining.log、native-Empty.log。guest-platform-run.log、guest-cli.log 补 Linux RAM 客体及临时密钥。未执行 macOS 备份排除与原生三方密钥回读。 |
| IMB-002 | acceptance | 974407c2 | failed | consumers.log、rust-build.log、dual-solid.log 见外部消费、真实构建与双核。组合全量的 Rust 阶段 rust-full.log 在 agy_mode_restore 两项失败，分时 rust-agy-failed-only.log 两项成功，原命令未通过。 |
| IMB-004 | acceptance | 974407c2 | passed | rust-full.log:684，rust-remaining.log:645、646、647、649。创建线程部分失败回收、单线程阻塞与异常、64 许可满载、取消与恢复、128 个待接管跨批。 |
| IMB-005 | acceptance | 974407c2 | not-run | Windows plat-104.log、rust-full.log:707、rust-remaining.log 含接管、取消、失败槽与保留责任。guest-platform-run.log 另补 Linux 101～105，guest-workspace-run.log 的 Unix 整组等待。未在三平台原生分别执行并保留每阶段 128 槽原始计数。 |
| IMB-007 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的普通用户受控根与隔离、替换、权限和碰撞，legacy.json 改前改后 ACL 对比。guest-platform-run.log Linux 受控目录 7/7。未齐多身份及 macOS 原生权限检查。 |
| IMB-008 | acceptance | 974407c2 | not-run | Windows plat-111.log，rust-full.log 与 rust-remaining.log 的授权回收、失败及迟到，guest-platform-run.log 对 109～111 的 Linux 复核。未齐所有原生平台的范围、故障预算及迟到对照。 |
| IMB-009 | acceptance | 974407c2 | passed | rust-full.log:679、834、836、960，rust-remaining.log:633、638、639、640。进程和文件故障代码分列，Debug/Display、跨层包装、配对和轮询脱敏，rust-doc.log 负例编译。 |
| ELP-001 | acceptance | 974407c2 | passed | rust-remaining.log:597、609、612。consumers.log 工作区外 6 组独立消费，含 local、remote、组合、native 及指定缺口负例。 |
| ELP-002 | acceptance | 974407c2 | passed | rust-full.log:914、1450、1451、1452、1455。日志入口、过滤、敏感字段、轮转和关闭后迟到写入。 |
| ELP-003 | acceptance | 974407c2 | passed | rust-full.log:916、921、1327。两端的显式开关、环境及本地合成配置分类。 |
| ELP-004 | acceptance | 974407c2 | not-run | rust-full.log:735。隔离 Windows DPAPI 已核。Linux 不同密钥环条件及 macOS 原生验证未齐。 |
| ELP-005 | acceptance | 974407c2 | passed | rust-full.log:910。同一组合法及越界区间与主动内容分类。 |
| ELP-006 | acceptance | 974407c2 | passed | rust-full.log:665、934、959。桌面读取端的来源、范围、权限及共享删除后句柄读取。 |
| APPR-001 | acceptance | 974407c2 | passed | rust-full.log 对应 appr_001 至 appr_004，分别实测并发首个裁决、取消/断开/关闭、先写审计及写失败、子域零等待。原生受控审批实收另记。 |
| APPR-002 | acceptance | 974407c2 | passed | rust-full.log 对应 appr_001 至 appr_004，分别实测并发首个裁决、取消/断开/关闭、先写审计及写失败、子域零等待。原生受控审批实收另记。 |
| APPR-003 | acceptance | 974407c2 | passed | rust-full.log 对应 appr_001 至 appr_004，分别实测并发首个裁决、取消/断开/关闭、先写审计及写失败、子域零等待。原生受控审批实收另记。 |
| APPR-004 | acceptance | 974407c2 | passed | rust-full.log 对应 appr_001 至 appr_004，分别实测并发首个裁决、取消/断开/关闭、先写审计及写失败、子域零等待。原生受控审批实收另记。 |
| APPR-005 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的迁移、审批与双轨原生协议替身。未完成 macOS、Linux 原生同提交。 |
| APPR-006 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的迁移、审批与双轨原生协议替身。未完成 macOS、Linux 原生同提交。 |
| ROEXT-001 | acceptance | 974407c2 | not-run | extension-consumers.log、rust-full.log、rust-remaining.log。工作区外编译、事件发件箱、授权和扩展接收测试有 Windows 证据，未齐三原生平台及完整交叉恢复。 |
| ROEXT-002 | acceptance | 974407c2 | not-run | rust-full.log:968，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-003 | acceptance | 974407c2 | not-run | rust-proto.log:10，rust-remaining.log:476，Windows 命中 2 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-004 | acceptance | 974407c2 | not-run | rust-full.log:898，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-005 | acceptance | 974407c2 | not-run | rust-full.log:899、969，rust-remaining.log:477、478，Windows 命中 4 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-006 | acceptance | 974407c2 | not-run | rust-full.log:1419，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-007 | acceptance | 974407c2 | not-run | extension-consumers.log、rust-full.log、rust-remaining.log。工作区外编译、事件发件箱、授权和扩展接收测试有 Windows 证据，未齐三原生平台及完整交叉恢复。 |
| ROEXT-008 | acceptance | 974407c2 | not-run | extension-consumers.log、rust-full.log、rust-remaining.log。工作区外编译、事件发件箱、授权和扩展接收测试有 Windows 证据，未齐三原生平台及完整交叉恢复。 |
| ROEXT-009 | acceptance | 974407c2 | not-run | rust-remaining.log:480，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-010 | acceptance | 974407c2 | not-run | rust-remaining.log:483，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-011 | acceptance | 974407c2 | not-run | rust-remaining.log:482，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-012 | acceptance | 974407c2 | not-run | rust-remaining.log:485，Windows 命中 1 个同编号测试通过。按本套件共用执行条件须三原生平台同 SHA 各验证。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| ROEXT-013 | acceptance | 974407c2 | not-run | extension-consumers.log、rust-full.log、rust-remaining.log。工作区外编译、事件发件箱、授权和扩展接收测试有 Windows 证据，未齐三原生平台及完整交叉恢复。 |
| ROEXT-014 | acceptance | 974407c2 | not-run | extension-consumers.log、rust-full.log、rust-remaining.log。工作区外编译、事件发件箱、授权和扩展接收测试有 Windows 证据，未齐三原生平台及完整交叉恢复。 |
| RMTG-001 | acceptance | 974407c2 | not-run | rust-full.log:1365，rust-remaining.log:393，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| RMTG-002 | acceptance | 974407c2 | not-run | rust-full.log:1360，rust-remaining.log:392，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| RMTG-003 | acceptance | 974407c2 | not-run | rust-remaining.log:394，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| RMTG-004 | acceptance | 974407c2 | not-run | rust-remaining.log:396，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| RMTG-005 | acceptance | 974407c2 | not-run | rust-remaining.log:395，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| RMTG-006 | acceptance | 974407c2 | not-run | 总体 not-run。Windows 本机 passed，Linux 原生 not-run，macOS 原生 not-run。tree-proof.json 六目标依赖和 cross-* 交叉编译只能补证。tree-proof.json 六目标图及重复依赖，Cargo.lock 无 aws-lc-rs、aws-lc-sys、openssl、openssl-sys。supply.log 公告、许可、禁项和源均通过。rust-remaining.log 和 rust-full.log 的依赖方向、节点四层、纯平台和远端模块隔离均通过，rust-check.log 与两交叉 clippy 通过。 |
| SESS-001 | acceptance | 974407c2 | passed | rust-full.log:1486，rust-remaining.log:434、435、436、437、438、439、440。控制面内部单向、工作区传递依赖与两个节点入口的分层门禁。 |
| SESS-002 | acceptance | 974407c2 | passed | rust-full.log:1526。三种权限经统一握手，管理、业务、订阅拒绝和授权成功对照。 |
| SESS-003 | acceptance | 974407c2 | not-run | rust-full.log:1546。静默、非首帧、版本不兼容三类已核，自动化容差实际 4.8–7 秒。缺原用例所列 5.0–5.5 秒和逐路独立健康连接时间记录。 |
| SESS-004 | acceptance | 974407c2 | passed | rust-full.log:1062、1483、1528。协议超限判定及第 17 个订阅/在途命令拒绝、释放再申请。双核节点边界另见 dual-host.log。 |
| SESS-005 | acceptance | 974407c2 | not-run | rust-full.log:1529，rust-remaining.log:512。受阻写入、回放环、续传与代际重置有覆盖。未取得 2 次同根并发输入配实际写线程阻塞下全部 20 次增量逐次亚秒记录。 |
| SESS-006 | acceptance | 974407c2 | passed | rust-full.log:1483、1530，rust-remaining.log:372。慢端与正常端、取消、追赶、关闭及停机广播，另见 dual-host.log。 |
| SESS-007 | acceptance | 974407c2 | passed | rust-full.log:1420，rust-remaining.log:195、197。在途合并与分层幂等、异主体和冲突，跨组回执另见 IVL-004。 |
| SESS-008 | acceptance | 974407c2 | passed | br02-https-wire.log:8，rust-full.log:1375、1421。撤权、重配对、首帧发布和同设备 HTTPS。补证见 br02-https-wire.log。 |
| SESS-009 | acceptance | 974407c2 | passed | rust-full.log:1424，rust-remaining.log:344。同一根多端入队、容量、先进先出和连续摘要修订。 |
| SESS-010 | acceptance | 974407c2 | passed | rust-full.log:810、813、816、821、1423，rust-remaining.log:194、197。租约校验、转正、末连接清理和原会话所有权，按 IVL-001 至 005 补断开换组。 |
| SESS-011 | acceptance | 974407c2 | passed | rust-full.log:1427，rust-remaining.log:368。主子树共用事件序列，交错合并，委派无伪造，按域快照查询。 |
| SESS-012 | acceptance | 974407c2 | passed | rust-full.log:1425，rust-remaining.log:370、372。树取消、子回合隔离、中途滞后排空仍保脏、零进程快照。 |
| SESS-013 | acceptance | 974407c2 | not-run | rust-full.log:1426，rust-remaining.log:372，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-014 | acceptance | 974407c2 | passed | rust-full.log:1381，rust-remaining.log:273、354。默认阈值及禁用、执行和待办保护、共享容量分别在节点与受控驱动验证。 |
| SESS-015 | acceptance | 974407c2 | passed | rust-full.log:1382，rust-remaining.log:355。缩时回收、连续轮次、并发卸载与旧执行体关闭边界。 |
| SESS-016 | acceptance | 974407c2 | not-run | rust-full.log:1097、1096、1383，rust-remaining.log:357，Windows 命中 4 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-017 | acceptance | 974407c2 | not-run | rust-full.log:1384，rust-remaining.log:356，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-018 | acceptance | 974407c2 | not-run | rust-full.log:1385，rust-remaining.log:359，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| DAEM-012 | acceptance | 974407c2 | not-run | Windows perf-perf-src-012.json/.log，空闲及活跃 RSS 中位数分别 14487552 和 20443136 B，每会话增量 1191116 B，五会话缩时卸载 268ms，10 次拉起、10 个身份，停机排空。perf-base5-012.log 旧版也通过。缺其余两原生平台。原始采样存本轮专用目录。 |
| SESS-020 | acceptance | 974407c2 | not-run | rust-full.log:1531，rust-remaining.log:69、462，Windows 命中 3 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-021 | acceptance | 974407c2 | not-run | rust-full.log:1532，rust-remaining.log:461，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-022 | acceptance | 974407c2 | not-run | rust-full.log:1538、1540，rust-remaining.log:12、69、672。Windows 活跃写入、分叉、回退及差异/用量边界有覆盖。缺原用例指定的 macOS 和 Linux 原生结果。 |
| SESS-023 | acceptance | 974407c2 | not-run | rust-full.log:1538、1540，rust-remaining.log:12、69、672。Windows 活跃写入、分叉、回退及差异/用量边界有覆盖。缺原用例指定的 macOS 和 Linux 原生结果。 |
| SESS-024 | acceptance | 974407c2 | not-run | rust-full.log:1538、1540，rust-remaining.log:12、69、672。Windows 活跃写入、分叉、回退及差异/用量边界有覆盖。缺原用例指定的 macOS 和 Linux 原生结果。 |
| SESS-025 | acceptance | 974407c2 | passed | rust-full.log:1474、1475、1536、1537。改名授权、标题规范、回执与零唤醒。 |
| SESS-026 | acceptance | 974407c2 | passed | rust-full.log:1438、1537，rust-remaining.log:107。跨连接通知、持久回执重放及重启。 |
| SESS-027 | acceptance | 974407c2 | not-run | rust-remaining.log:259，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-028 | acceptance | 974407c2 | not-run | rust-remaining.log:260，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。Linux 客体 guest-workspace-run.log 中 SESS-028 首次失败。/bin/ps 对要求参数不兼容，仅将客体 ps 指向原受核验的 procps 后在 guest-workspaceps-run.log 目标 1/1 通过。不推定唯一原因。 |
| SESS-029 | acceptance | 974407c2 | not-run | rust-full.log:1486、1489、1536，rust-remaining.log:107。冷态权限、回执、切换及运行时实收有 Windows 结果。未齐三原生系统。 |
| SESS-030 | acceptance | 974407c2 | not-run | rust-full.log:1486、1489、1536，rust-remaining.log:107。冷态权限、回执、切换及运行时实收有 Windows 结果。未齐三原生系统。 |
| SESS-031 | acceptance | 974407c2 | passed | rust-remaining.log:245。提问、合法性、并发抢答及历史还原。 |
| SESS-032 | acceptance | 974407c2 | passed | rust-remaining.log:247。自动取消、关闭、回收与脱敏。 |
| SESS-033 | acceptance | 974407c2 | passed | rust-full.log:1489。创建和配置的冷态权限、去重和原样绑定。 |
| SESS-034 | acceptance | 974407c2 | passed | rust-full.log:1490。唤醒时更新配置、协商复核和失败清理。 |
| SESS-035 | acceptance | 974407c2 | not-run | rust-full.log:1510，rust-remaining.log:273。独立与共享进程分级、卸载及满容量的受控驱动已验，三原生平台未齐。 |
| SESS-036 | acceptance | 974407c2 | passed | rust-full.log:1388、1392、1398、1399，rust-remaining.log:273。满守护、受保护项、冷观察/退订/断开和首次输入在 d4_d5_d7 与 SESS-063..066 分段核对。 |
| SESS-037 | acceptance | 974407c2 | not-run | rust-full.log:1511，rust-remaining.log:270。静默提示、重新订阅、活动清除及零落盘已在 Windows 核对，三原生平台未齐。 |
| SESS-038 | acceptance | 974407c2 | not-run | rust-full.log:1512，rust-remaining.log:271。重载、权限及代际切换有 Windows 结果，三原生平台未齐。 |
| SESS-039 | acceptance | 974407c2 | passed | rust-full.log:1255，rust-remaining.log:244。身份、访问授权、只读对照和脱敏。展示库版本采用 #582 当前 v7，Tauri 能力文件与 d194c78e 相同。 |
| SESS-040 | acceptance | 974407c2 | passed | rust-full.log:1269、1270、1513。扩展选项边界、默认裁剪和两作用域，另见 DBND 测试。 |
| SESS-041 | acceptance | 974407c2 | not-run | rust-full.log:1514，rust-remaining.log:233，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| SESS-042 | acceptance | 974407c2 | passed | rust-full.log:1412。慢快照不阻塞其他根订阅、取消与恢复。 |
| SESS-043 | acceptance | 974407c2 | passed | rust-full.log:1413。同根共享，首位取消后继续，最后一位释放。 |
| SESS-044 | acceptance | 974407c2 | passed | rust-full.log:1414、1415。存储失败共享及重试、快照与锚点错误分层。 |
| SESS-045 | acceptance | 974407c2 | passed | rust-full.log:1403、1404、1405、1406、1407。创建、派生、并发归档、补偿与已有记录保护。 |
| SESS-046 | acceptance | 974407c2 | passed | rust-full.log:1416。删除或清理使对应旧读取失效。 |
| SESS-047 | acceptance | 974407c2 | passed | rust-full.log:1408、1409、1410、1417、1515。迟到快照、归档旧覆写、共享守护与卸载重建。 |
| SESS-048 | acceptance | 974407c2 | passed | rust-full.log:1411。停机唤醒、关准入及排空退出实例。 |
| SESS-049 | acceptance | 974407c2 | passed | rust-full.log:1418。保代水位续接，子审批串行裁决。 |
| SESS-050 | acceptance | 974407c2 | not-run | rust-remaining.log:127、268、269、273、538。同版双协议替身、启动和恢复实收通过。采用原 Rust 全量的两线程，未另跑指定单线程 D1 至 D7 矩阵，按用户要求保留已过结果。 |
| SESS-051 | acceptance | 974407c2 | passed | rust-full.log:1433、1434。读首值、阻塞首帧及唯一变化。 |
| SESS-052 | acceptance | 974407c2 | passed | rust-full.log:1429、1435、1436。背压下收敛、取消、撤销及退订。 |
| SESS-053 | acceptance | 974407c2 | passed | rust-full.log:1432、1436。同可见范围共享查询与重新计量。 |
| SESS-054 | acceptance | 974407c2 | passed | rust-full.log:1296、1431。双存储目录修订、错误和无版本回退。 |
| SESS-055 | acceptance | 974407c2 | passed | rust-full.log:1430、1437。缓存命中时仍按会话和实时权限核对。 |
| SESS-056 | acceptance | 974407c2 | passed | rust-remaining.log:390。真实本机 IPC 与合成授权回环 WSS 的摘要更新。 |
| SESS-057 | acceptance | 974407c2 | passed | rust-full.log:1491。能力来源约束创建与冷更新。 |
| SESS-058 | acceptance | 974407c2 | passed | rust-remaining.log:234。仅原生新建返回候选的受控驱动。 |
| SESS-059 | acceptance | 974407c2 | passed | rust-remaining.log:235。无效首开及同范围重试。 |
| SESS-060 | acceptance | 974407c2 | passed | rust-full.log:1492、1493。新连接未提供会话快照时拒绝套用目录及历史值。 |
| SESS-061 | acceptance | 974407c2 | passed | rust-full.log:1091，rust-remaining.log:236。路径、工作树、配置代际隔离。 |
| SESS-062 | acceptance | 974407c2 | passed | rust-full.log:1563，rust-remaining.log:20、49、50、108、109、122、127。双轨探测、取消、能力与真实受控报文，生成物见 rust-proto.log、web-full.log。 |
| SESS-063 | acceptance | 974407c2 | passed | rust-full.log:1271、1272、1273、1388。冷订阅不造成额外驱动启动，首次输入才淘汰。绑定复核。 |
| SESS-064 | acceptance | 974407c2 | passed | rust-full.log:1396、1397、1398、1399、1400、1401、1402、1505。并发订阅、断开、取消和旧接收端保护。 |
| SESS-065 | acceptance | 974407c2 | passed | rust-full.log:1389、1390、1391、1494。打开失败、断开、拒绝配置、删除与回收。 |
| SESS-066 | acceptance | 974407c2 | passed | rust-full.log:1392、1393、1394、1495。保护、超限、真实活动改变顺序及已应用配置。 |
| SESS-067 | acceptance | 974407c2 | passed | rust-full.log:1388、1392、1398、1399，rust-remaining.log:273。满守护、受保护项、冷观察/退订/断开和首次输入在 d4_d5_d7 与 SESS-063..066 分段核对。 |
| SESS-068 | acceptance | 974407c2 | passed | rust-full.log:1496、1498、1527，rust-remaining.log:506。首次发送与连续绑定、作用域过期、重连。 |
| SESS-069 | acceptance | 974407c2 | passed | rust-remaining.log:507。受控恢复方法、已保存字段与配置回环。 |
| SESS-070 | acceptance | 974407c2 | passed | rust-full.log:1395，rust-remaining.log:508、509、510、511。错误分类、附件、恢复重试与冷态协商。 |
| SESS-071 | acceptance | 974407c2 | not-run | rust-full.log:1281 和 rust-remaining.log 的 queued_creation_stops、routed_idle_cancel、sess_020。响应断开、排队取消、旧绑定释放及脏水位有覆盖，未核全候选安装前取消与迟到清理、已下行中断和兄弟路由组合。 |
| WGIT-007 | acceptance | 974407c2 | passed | rust-full.log:841、857、861、862、864、865、866，rust-remaining.log:261。真实仓库和受控 Git，首次抢建、缺归属证明、交叉登记、重启同名、保留旁树与缺证失败。 |
| WGIT-008 | acceptance | 974407c2 | passed | rust-full.log:670、692、708、710、850、858、861、862、866。受控替换、占用、预算耗尽与真实 remove 复核，保留不属于本轮对象和旁树，按现行只读 prune 检查。 |
| WGIT-009 | acceptance | 974407c2 | passed | rust-full.log:1545、1548，rust-remaining.log:17、259、260、261。Windows 两棵独立工作树和原生派生、重启归属、补偿及持续阻塞、删除与排空。native-Workspace.log 另核原生审阅、归档和清理。 |
| IMB-010 | acceptance | 974407c2 | passed | rust-full.log:1086、1117、1221，rust-remaining.log:107、122、127、128、135、269、489、491、538。受控子进程真实线缆，配置发出、恢复、取消和按需单飞。另有 native-Config.log、native-Acp.log 实际 8/7 个回合、2/2 次探测与重启恢复。均非外部付费推理。 |
| IMB-011 | acceptance | 974407c2 | not-run | 真实账号、专用计费授权和推理条件未具备，未访问个人账号。独立探测与合成原生协议仅作分列证据，不计入真实推理。Pi 另受 pi-admission.log 限制。 |
| IMB-016 | acceptance | 974407c2 | passed | rust-full.log:1288、1438、1474、1475、1536、1537，rust-remaining.log:107。Windows 真实节点加受控驱动，标题边界与权限、重启同键重放、双连接摘要、配置变更失败与显式传参、冷态零拉起。 |
| IMB-027 | acceptance | 974407c2 | passed | rust-full.log:1545、1548，rust-remaining.log:17、259、260、261。Windows 两棵独立工作树和原生派生、重启归属、补偿及持续阻塞、删除与排空。native-Workspace.log 另核原生审阅、归档和清理。 |
| CPN-001 | acceptance | 974407c2 | passed | rust-build.log、rust-check.log、rust-remaining.log。库与 auri 无头同源，workspace_dependency_rules 的 19 项及 node_layer_rules 的 7 项命中，默认生产图无反向依赖，双库隔离，desktop-tree.json 无 test-support，guest-tree.json 独立 CLI 无 GUI。 |
| CPN-002 | acceptance | 974407c2 | passed | rust-doc.log、node-consumers.log、sdk-guards.json，合法嵌入及错误编译隔离、授权不可伪造、生产目录规则及 trust_minting_is_not_crate_visible 等 7 个节点层次门禁通过。 |
| CPN-003 | acceptance | 974407c2 | passed | rust-full.log:1497，rust-remaining.log:412、434。加密与测试解密目录边界、受准许及被拒绝的通知角色，日志脱敏。 |
| CPN-004 | acceptance | 974407c2 | not-run | 外部进程内两入口首帧及版本拒绝、合法握手见 channel-raw-2.log 与 channel-desktop-2.log。sess_003 超时及非法首帧，m4_remote_gateway_and_tls、Owner IPC 及账本角色见 rust-full.log、rust-remaining.log。未独立记录三通道各自的首帧非法业务和注册数。 |
| CPN-005 | acceptance | 974407c2 | passed | rust-full.log:1375、1421、1517，rust-remaining.log:390。旧授权失效、主动通知、撤销后重连与本机对照，补充 npkg-remote.log 合成授权撤销、重配及停机。 |
| CPN-006 | acceptance | 974407c2 | passed | rust-full.log:1367、1368、1369、1371，rust-remaining.log:367。同根主子审批的并发唯一终态、原样回传、取消与审计。 |
| CPN-007 | acceptance | 974407c2 | passed | rust-full.log:1280、1538、1540，rust-remaining.log:12、69、213、214。受控写入、忙碌或冷态、轮次绑定、回退与审查。 |
| TRNS-001 | acceptance | 974407c2 | not-run | rust-remaining.log:685，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-002 | acceptance | 974407c2 | passed | rust-remaining.log:687，transcript_integration.rs:161。同轮和跨批追加、粘滞替换、跨代隔离、正反两向翻页。后锚实际采用序号 13。 |
| TRNS-003 | acceptance | 974407c2 | passed | rust-remaining.log:688。trns-y.log 补满队列逐次拒绝计时，拒绝无阻塞，首个写失败返回 4700ns，重开双缺口不消失，健康对照无误。trns-x 在外部默认工具链未启动，已按固定 1.98.1 补跑。 |
| TRNS-004 | acceptance | 974407c2 | passed | rust-remaining.log:690。trns-y.log。崩溃脏表与冷会话隔离通过，追加缺失与损坏恢复查询各报一次错误，用时 16μs 与 324μs，保留完整对照。 |
| TRNS-005 | acceptance | 974407c2 | not-run | rust-remaining.log:691，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-006 | acceptance | 974407c2 | not-run | rust-remaining.log:692。Windows 上限、覆盖保护、整组认领与失败回滚通过，异组约束见 IVL-004。未齐三原生平台。附 guest-lease-run.log，隔离 Linux 客体所选 34/34，含三序 3/3。只保留测试计数，不替代原生平台。 |
| TRNS-007 | acceptance | 974407c2 | not-run | rust-remaining.log:693。Windows 幂等释放、断连清理、到期及正式附件保护通过，重开和倒序见 IVL-005。未齐三原生平台。附 guest-lease-run.log，隔离 Linux 客体所选 34/34，含三序 3/3。只保留测试计数，不替代原生平台。 |
| TRNS-008 | acceptance | 974407c2 | not-run | rust-remaining.log:696，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-009 | acceptance | 974407c2 | not-run | rust-remaining.log:694，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-010 | acceptance | 974407c2 | not-run | rust-remaining.log:695，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-011 | acceptance | 974407c2 | not-run | rust-remaining.log:657，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-012 | acceptance | 974407c2 | not-run | rust-remaining.log:656，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-013 | acceptance | 974407c2 | not-run | rust-remaining.log:658，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-014 | acceptance | 974407c2 | not-run | rust-remaining.log:659，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-015 | acceptance | 974407c2 | not-run | rust-remaining.log:660，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-016 | acceptance | 974407c2 | not-run | rust-remaining.log:661，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-017 | acceptance | 974407c2 | not-run | rust-remaining.log:662，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-018 | acceptance | 974407c2 | not-run | rust-remaining.log:584、664，Windows 命中 2 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-019 | acceptance | 974407c2 | not-run | rust-remaining.log:681，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-020 | acceptance | 974407c2 | not-run | rust-remaining.log:679，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-021 | acceptance | 974407c2 | not-run | rust-remaining.log:680，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-022 | acceptance | 974407c2 | not-run | rust-remaining.log:673，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-023 | acceptance | 974407c2 | not-run | rust-remaining.log:672，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-024 | acceptance | 974407c2 | not-run | rust-remaining.log:668，Windows 命中 1 个同编号测试通过。原用例要求 Windows、macOS、Linux 分列。缺其余原生平台，跨编译或隔离来宾不能代替。 |
| TRNS-025 | acceptance | 974407c2 | passed | rust-full.log:802、1295，rust-remaining.log:657、673、674、681、685、696。按现行 #582 升 v7 并拒 v8。新建、旧库迁移、回滚、未来库原字节、创建时间及 Diff/Usage 保留。原条目关于拒绝 v7 的历史预期已由后续迁移取代。 |
| TRNS-026 | acceptance | 974407c2 | passed | rust-full.log:820。v6-export.json、v6-old-y.log、v6-new-y.log。757d6903 旧外部写入，受测版外部原位重开，一库一图三条，双向历史及水位和附件无损。按 #582 经 v6→v7，原条目要求继续留 v6 已被取代。初次 x 默认工具链无法解析元数据，已固定 1.98.1。 |
| TRNS-027 | acceptance | 974407c2 | passed | rust-remaining.log:672–675，superset_v5_and_revert。受保护 df 前缀、已保留和裁剪的独占与共享引用、排空异常及创建时间在新代保留。 |
| TRNS-028 | acceptance | 974407c2 | not-run | revision.json、rust-build.log、rust-remaining.log 与工作区门禁记录当前 12 包，不将早期七包两次更名的历史检查伪作本次执行，未重演当年两个中间提交。 |
| IMB-021 | acceptance | 974407c2 | not-run | rust-remaining.log:512–513、570、585–586、688–690，授权、登记、两级拒收与回报、迟到排空及异常退出有断言。未确认写线程退出及缺口登记本身失败时的全部序列归属。 |
| IMB-022 | acceptance | 974407c2 | not-run | rust-remaining.log:587、672、675，四种缺口在重开前后、代际封闭与重复事件、排空错误有覆盖。未单独证明前缀提交阶段故障与删除后复用索引的完整交叉。 |
| IMB-023 | acceptance | 974407c2 | not-run | rust-full.log:48、802、820，rust-remaining.log:672–675、687、694，备份来源、旧版迁移、v6 回滚和回退时间戳有覆盖。未核全同一备份上缺创建时间、来源、未完成与仅预览组合。 |
| IMB-024 | acceptance | 974407c2 | not-run | rust-full.log:176、211、795 与 rust-remaining.log:687 及 trns_024。工具窗口、公开块、覆盖与提问、计划预算和冷折叠各自验证，未核全主子重复及观测值逐字段同库往返。 |
| IMB-025 | acceptance | 974407c2 | not-run | rust-full.log:804 与 rust-remaining.log:663，TRNS-013 至 016 含 UTF-8、压缩、图片和损坏测试。原文与损坏分段已有覆盖，未逐类核全列表、分页、分段读取并计量落盘写入。 |
| IMB-026 | acceptance | 974407c2 | not-run | rust-remaining.log:672、697–698，trns_020、IVL-002 至 005。物理回收重试、同名保护、转正、回退及重复折叠有覆盖。未在同一复合夹具核全分叉和运行中子域。 |
| DBND-001 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 对应 dbnd_001 至 006。声明与旧入口、换代与单项否定、结构化只读、作用域、组合及并发目录校验。缺旧工厂修复前全量对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-002 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 对应 dbnd_001 至 006。声明与旧入口、换代与单项否定、结构化只读、作用域、组合及并发目录校验。缺旧工厂修复前全量对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-003 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 对应 dbnd_001 至 006。声明与旧入口、换代与单项否定、结构化只读、作用域、组合及并发目录校验。缺旧工厂修复前全量对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-004 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 对应 dbnd_001 至 006。声明与旧入口、换代与单项否定、结构化只读、作用域、组合及并发目录校验。缺旧工厂修复前全量对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-005 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 对应 dbnd_001 至 006。声明与旧入口、换代与单项否定、结构化只读、作用域、组合及并发目录校验。缺旧工厂修复前全量对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-006 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 对应 dbnd_001 至 006。声明与旧入口、换代与单项否定、结构化只读、作用域、组合及并发目录校验。缺旧工厂修复前全量对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-007 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 67 个不重复 dbnd_007 用例名。控制面输入、忙时队列、追加、认领可撤与获准后的真实提交。原需求所有旧版反例未逐组重演。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-008 | acceptance | 974407c2 | not-run | rust-remaining.log 的 dbnd_008 七个目标及 dcr_005/006。握手、配置、已确认及过期项、补交与保留。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-009 | acceptance | 974407c2 | not-run | harness-consumers.log、rust-full.log 及 rust-remaining.log 的 dbnd_009。新旧工厂、别名及生产调用边界。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-010 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90 受控 ACP、Codex 实收与事件反例，DCR-007/008、ACP-061、原生协议及共享进程。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-011 | acceptance | 974407c2 | not-run | rust-remaining.log 的 dbnd_011_probe_checks_process_identity 和 external 对照。未按进程号单独推断回收。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DBND-012 | acceptance | 974407c2 | not-run | rust-full.log 的 dbnd_012、d10b、审批与错误分类，rust-remaining.log 的反向调用和 URL 授权对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-001 | acceptance | 974407c2 | not-run | rust-protocol-runners.log。NDC-001 两组 ACP 预算 453，各 3 个提示及 1 项越界，Codex 4 请求、2 项越界。未重建 f3455e47 旧反例。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-002 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-003 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-004 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-005 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-006 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-007 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-008 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 ndc_002 至 008。两轨图片、分级、追加、委派、预览、审批，旧版逐项字节对照未齐。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-009 | acceptance | 974407c2 | not-run | rust-full.log 转换与验证，rust-remaining.log 的 elicitation_barrier_e2e、审批和双轨回复。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-010 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的 distinct_frames 2、旧结果 1，rust-full.log、rust-remaining.log 的 ndc_010 至 013 原始帧选择、路由、隔离与诊断。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-011 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的 distinct_frames 2、旧结果 1，rust-full.log、rust-remaining.log 的 ndc_010 至 013 原始帧选择、路由、隔离与诊断。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-012 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的 distinct_frames 2、旧结果 1，rust-full.log、rust-remaining.log 的 ndc_010 至 013 原始帧选择、路由、隔离与诊断。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-013 | acceptance | 974407c2 | not-run | rust-protocol-runners.log 的 distinct_frames 2、旧结果 1，rust-full.log、rust-remaining.log 的 ndc_010 至 013 原始帧选择、路由、隔离与诊断。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-014 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90、dcr_、acp_043 和 routed_。缺 f3455e47 同输入前后采样。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NDC-015 | acceptance | 974407c2 | not-run | harness-consumers.log、rust-remaining.log 三项依赖与治理门禁、源代码调用边界。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-001 | acceptance | 974407c2 | not-run | rust-full.log 的 cmux_003、routed_confirmed、routed_observer、pending_requests，rust-protocol-runners.log。未重建原始改动前各路由。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-002 | acceptance | 974407c2 | not-run | rust-full.log 的 cmux_003、routed_confirmed、routed_observer、pending_requests，rust-protocol-runners.log。未重建原始改动前各路由。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-003 | acceptance | 974407c2 | not-run | rust-full.log 的 cmux_003、routed_confirmed、routed_observer、pending_requests，rust-protocol-runners.log。未重建原始改动前各路由。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-004 | acceptance | 974407c2 | not-run | rust-full.log 的 cmux_003、routed_confirmed、routed_observer、pending_requests，rust-protocol-runners.log。未重建原始改动前各路由。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-005 | acceptance | 974407c2 | not-run | rust-remaining.log 中 routed_mixed/routed_spaced_first_approval、子会话审批与 Codex 恢复取消。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-006 | acceptance | 974407c2 | not-run | rust-remaining.log 中 routed_mixed/routed_spaced_first_approval、子会话审批与 Codex 恢复取消。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-007 | acceptance | 974407c2 | not-run | rust-remaining.log 中 routed_mixed/routed_spaced_first_approval、子会话审批与 Codex 恢复取消。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-008 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90 的 driver_conformance 与原生协议，rust-full.log 的审批数据及错误脱敏。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| CDRT-009 | acceptance | 974407c2 | not-run | harness-consumers.log、rust-remaining.log 外部消费者、依赖、治理，web-full.log 及双核复核。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| NPKG-001 | acceptance | 974407c2 | not-run | packages.json、msi-counts.json、pe-compare.json 与 consumers.log 核实两版 Windows 普通构建、PE 导入、包内身份、外部消费，npkg-wire.log 两种受控下行实际收发。未齐无图形依赖原生环境独立发行、NPKG-005 三历史版本同策略对照。 |
| NPKG-002 | acceptance | 974407c2 | failed | Windows 发行节点，五新根逐轮含重试到 HostStatus 实收需 ≤500 ms。npkg-node-s-complete.log 628/551/558/549/524 ms 全超，npkg-node-v.log 502/506/525/455/535 ms 超 4 轮。首轮 npkg-node-s.log 漏留首样，保留其余 4 样与原退出。独立 Release 基准另计。 |
| NPKG-003 | acceptance | 974407c2 | not-run | node-consumers.log、npkg-ordinary-s.log、npkg-remote.log、br02-https-wire.log。工作区外消费、同名伪装、非交互拒绝、合成授权回环、撤权及重配对通过。真人配对审批及普通发行节点连接真实设备未获授权。 |
| NPKG-004 | acceptance | 974407c2 | not-run | node-consumers.log、npkg-ordinary-s.log、npkg-remote.log、br02-https-wire.log。工作区外消费、同名伪装、非交互拒绝、合成授权回环、撤权及重配对通过。真人配对审批及普通发行节点连接真实设备未获授权。 |
| NPKG-005 | acceptance | 974407c2 | failed | BR-05 / NPKG-Q01。rust-remaining.log:310、339、555、559，普通和分离工作区及两库长根通过。npkg-deep-237-1.log、238 成功，npkg-cwd-264-1.log、282 实测同根兼工作区及扩展形式 CreateProcessW 均 OS 267，exit=101。发行节点 40 次同路径状态成功，跨路径表示的附加 status 失败见 npkg-length-v-fix1.jsonl。无实装恢复。 |
| NPKG-006 | acceptance | 974407c2 | failed | spec.log、web-full.log 和 dual-solid.log/dual-vue.log 构建及双核通过。rust-full.log 整体退出 101，分时仅补原失败与未运行。scan.json 全仓、基版和 38 提交增量 Gitleaks 非零，分别 21/20/1。 |
| NPKG-007 | acceptance | 974407c2 | failed | Windows 普通发行窗口 timing-s.json 与 timing-v.json，各三组五轮均可交互，新根冷启动 ≤1500 ms 分别超 3/5、4/5，原根复启均达标。普通窗口热附着累计握手缺逐轮独立计时，自动退出中位数另见 desk-s.json、desk-v.json。未测另两平台原生。 |
| NPKG-008 | acceptance | 974407c2 | not-run | attach-s.json、attach-v.json、recovery-s/v.json 和 npkg-cleanup、npkg-procs、npkg-observer、npkg-nav、npkg-window 日志，附着错误、重连、取消、关窗和残留回收分层通过。缺同类修前版本与受信安装目录实窗拒绝对照、每次握手累计到截止的正式端点记录。 |
| NPKG-009 | acceptance | 974407c2 | passed | pkg-{sa,sb,va,vb}.log、pkg-check-{s,v}.log、packages.json、pe-compare.json、pkg-controls.json、msi-counts.json、msi.json。60 份 MSI 只读核对 900 张表、68 份映像，缺件、错误来源/架构/运行库、错入口和错摘要均拒绝。入口、installation.rs、guard.c、guard-record.c 与动作序核对。原始 PE 哈希不同，差异仅时间和调试 GUID。未作安装事务判定。 |
| NPKG-010 | acceptance | 974407c2 | not-run | 当前无授权的可恢复安装机，未调用安装服务。程序解包、故障样本或维护模型均不能替代安装事务。 |
| NPKG-011 | acceptance | 974407c2 | not-run | 当前无授权的可恢复安装机，未调用安装服务。程序解包、故障样本或维护模型均不能替代安装事务。 |
| NPKG-012 | acceptance | 974407c2 | not-run | 当前无授权的可恢复安装机，未调用安装服务。程序解包、故障样本或维护模型均不能替代安装事务。 |
| NPKG-013 | acceptance | 974407c2 | not-run | npkg-remote.log 中同设备重启、历史、206 及撤销通过。install-state.log 为合成状态机。真实 MSI 卸载重装及登记恢复未授权。 |
| HDBG-001 | acceptance | 974407c2 | not-run | rust-full.log 的 privacy、redact、prompt_bytes_are_lossless、raw_frames_and_correlation 等。未重建原泄漏版本。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-002 | acceptance | 974407c2 | not-run | rust-full.log 的 privacy、redact、prompt_bytes_are_lossless、raw_frames_and_correlation 等。未重建原泄漏版本。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-003 | acceptance | 974407c2 | not-run | rust-full.log 的 privacy、redact、prompt_bytes_are_lossless、raw_frames_and_correlation 等。未重建原泄漏版本。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-004 | acceptance | 974407c2 | not-run | rust-full.log 的 privacy、redact、prompt_bytes_are_lossless、raw_frames_and_correlation 等。未重建原泄漏版本。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-005 | acceptance | 974407c2 | not-run | rust-full.log 的 privacy、redact、prompt_bytes_are_lossless、raw_frames_and_correlation 等。未重建原泄漏版本。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-006 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90。普通启动、格式化、两轨恢复、取消、审批及三种事件负例。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-007 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90。普通启动、格式化、两轨恢复、取消、审批及三种事件负例。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-008 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90。普通启动、格式化、两轨恢复、取消、审批及三种事件负例。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-009 | acceptance | 974407c2 | not-run | rust-remaining.log 的 driver_model_permission_switch、standard_acp_interop、codex_app_server_interop 和 driver_isolation。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HDBG-010 | acceptance | 974407c2 | not-run | harness-consumers.log、extension-consumers.log。外部调用、独立工厂及旧接口正反编译。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-001 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001 至 dcr_006。返回字段越界、部分成功、旧/新工厂、恢复后保留与不重发。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-002 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001 至 dcr_006。返回字段越界、部分成功、旧/新工厂、恢复后保留与不重发。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-003 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001 至 dcr_006。返回字段越界、部分成功、旧/新工厂、恢复后保留与不重发。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-004 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001 至 dcr_006。返回字段越界、部分成功、旧/新工厂、恢复后保留与不重发。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-005 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001 至 dcr_006。返回字段越界、部分成功、旧/新工厂、恢复后保留与不重发。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-006 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001 至 dcr_006。返回字段越界、部分成功、旧/新工厂、恢复后保留与不重发。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-007 | acceptance | 974407c2 | not-run | rust-remaining.log 的 dcr_007、008。ACP 模式与模型顺序、Codex 显式值和默认值、失败恢复隔离。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-008 | acceptance | 974407c2 | not-run | rust-remaining.log 的 dcr_007、008。ACP 模式与模型顺序、Codex 显式值和默认值、失败恢复隔离。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-009 | acceptance | 974407c2 | not-run | rust-full.log 的 dcr_009_bridged_error_keeps_values_out_of_debug，rust-remaining.log 的驱动契约与真实节点。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DCR-010 | acceptance | 974407c2 | not-run | harness-consumers.log、rust-full.log 与 web-full.log。外部调用、节点桥与双核，原始失败另见 IVS-004。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-001 | acceptance | 974407c2 | not-run | harness-consumers.log 的四类外部 Cargo 项目，各自启用和停用默认特性。extension-consumers.log 另含编译拒绝对照。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-002 | acceptance | 974407c2 | not-run | 36 个特性组合去重后 24 个构建检查全部通过，见 feature-*.log、tree-proof.json、desktop-tree.json。rust-remaining.log 的架构、Harness 与运行时分层守护通过。此记录仅覆盖现有环境，缺按原套件要求的三原生平台对照。 |
| HINTG-003 | acceptance | 974407c2 | not-run | rust-remaining.log 的监督用例 hintg_003_saturated_close_preserves_both_the_live_pipe_and_the_returned_request、plat_101 至 plat_103，rust-full.log 工作线程故障与抢占。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-004 | acceptance | 974407c2 | not-run | rust-remaining.log 的监督用例 hintg_003_saturated_close_preserves_both_the_live_pipe_and_the_returned_request、plat_101 至 plat_103，rust-full.log 工作线程故障与抢占。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-005 | acceptance | 974407c2 | not-run | Windows plat-104.log、rust-full.log:707、rust-remaining.log 含接管、取消、失败槽与保留责任。guest-platform-run.log 另补 Linux 101～105，guest-workspace-run.log 的 Unix 整组等待。未在三平台原生分别执行并保留每阶段 128 槽原始计数。 |
| HINTG-006 | acceptance | 974407c2 | failed | VI-034 / HINTG-Q02，release-cycles.log、resource-cycles.json。严格外层退出 1。9 轮排空和重获锁，6 条共享身份固定，内层 Rust 1 过。第 2 轮基线 143 句柄，第 3 至 6 轮各 +1，第 8 轮 1 个新未命名线程，即使总数下降仍未满足门槛。 |
| HINTG-007 | acceptance | 974407c2 | not-run | rust-remaining.log 的 controlled、acp_057、目录预检。未创建异系统属主或核验 macOS 扩展授权。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-008 | acceptance | 974407c2 | not-run | rust-remaining.log:189、192、驱动提交与收尾，rust-full.log 的 staging、claim 测试。清理正常完成才重连的顺序和仍在途交错分开。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。附 guest-lease-run.log，隔离 Linux 客体所选 34/34，含三序 3/3。只保留测试计数，不替代原生平台。 |
| HINTG-009 | acceptance | 974407c2 | not-run | legacy-source.json、oldsample-case.log、oldsample-upgrade.log、legacy.json。ea934a25 原来源恢复指南样本，Windows 两启动，仅 1 个已确认只读孤儿消失，另外 5 项含未知项及源文件属性与 ACL 均相同。plat-111.log、guest-platform-run.log 支持边界。未齐三原生平台。 |
| HINTG-010 | acceptance | 974407c2 | not-run | rust-remaining.log:78–90 的 13 条驱动契约及 separate_samples、harness_audit 受控正反，rust-protocol-runners.log 的三程序。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-011 | acceptance | 974407c2 | not-run | rust-remaining.log 的双轨冷态探测、同代隔离、D2/D3、DBND 目标校验、目录和状态对照。未宣称真实驱动已有会话可补探。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-012 | acceptance | 974407c2 | not-run | rust-full.log、rust-remaining.log 的 dcr_001–009、dbnd_004、008、sess_041。有效补丁、组合错误、原标识恢复与重复输入分开。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-013 | acceptance | 974407c2 | not-run | rust-protocol-runners.log、rust-full.log、rust-remaining.log 中 routed_*、ndc_*、流式受管程序和原帧边界。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-014 | acceptance | 974407c2 | not-run | rust-remaining.log 的两轨静默、取消、换代及治理相关测试。原先后交错和跨批对照未全部独立还原。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-015 | acceptance | 974407c2 | failed | perf-base5-006.log、perf-perf-src-006.log，62ad4e35 同口径 5 轮中 4 轮 >500ms，本版 1/5 超，均 exit101。首段断言后同一入口剩余项未运行。两版 012 及候选 006-tail、013、015 诊断通过不改变结论。作为另案性能问题保留原门槛，本轮未更改。 |
| HINTG-016 | acceptance | 974407c2 | not-run | rust-full.log 的 privacy、redact，rust-remaining.log 的审批、诊断、NDC-013、DREG，核对受控原生实收。未逐一复测所有外发端。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| HINTG-017 | acceptance | 974407c2 | not-run | 归档 refine-harness-api/plan.md 第123行的两次真实历史错误缺当时隔离证据。当前未获真实隔离账户及付费轮次授权。零登录与零轮诊断不抵真实矩阵。 |
| HINTG-018 | acceptance | 974407c2 | not-run | 归档 refine-harness-api/plan.md 第123行的两次真实历史错误缺当时隔离证据。当前未获真实隔离账户及付费轮次授权。零登录与零轮诊断不抵真实矩阵。 |
| HINTG-019 | acceptance | 974407c2 | failed | rust-full.log 首轮全量在 agy_mode_restore 失败，分时 rust-agy-failed-only.log 两项通过，rust-remaining.log 543/0/33、rust-doc.log 34/0，三原生平台未齐。 |
| HINTG-020 | acceptance | 974407c2 | failed | supply.log 与两层在线 npm 审计通过，scan.json 的 Gitleaks 历史及增量均非零。 |
| DREG-001 | acceptance | 974407c2 | not-run | rust-remaining.log:418、466–481 与 188–192。注册顺序、角色、授权、接收故障与未确认、重启、断连及真实受控驱动回收。扩展关闭和旧租约收尾分别核对。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-002 | acceptance | 974407c2 | not-run | rust-remaining.log:418、466–481 与 188–192。注册顺序、角色、授权、接收故障与未确认、重启、断连及真实受控驱动回收。扩展关闭和旧租约收尾分别核对。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-003 | acceptance | 974407c2 | not-run | rust-remaining.log:418、466–481 与 188–192。注册顺序、角色、授权、接收故障与未确认、重启、断连及真实受控驱动回收。扩展关闭和旧租约收尾分别核对。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-004 | acceptance | 974407c2 | not-run | rust-remaining.log:418、466–481 与 188–192。注册顺序、角色、授权、接收故障与未确认、重启、断连及真实受控驱动回收。扩展关闭和旧租约收尾分别核对。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-005 | acceptance | 974407c2 | not-run | rust-remaining.log:418、466–481 与 188–192。注册顺序、角色、授权、接收故障与未确认、重启、断连及真实受控驱动回收。扩展关闭和旧租约收尾分别核对。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。附 guest-lease-run.log，隔离 Linux 客体所选 34/34，含三序 3/3。只保留测试计数，不替代原生平台。 |
| DREG-006 | acceptance | 974407c2 | not-run | rust-full.log 的 dreg_006，rust-remaining.log:125、129、275。同源别名、订阅前后原文、恢复及共享守护空闲期限。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-007 | acceptance | 974407c2 | not-run | rust-full.log 的 dreg_007、008、009、cstr_013，rust-remaining.log:475。两控制端口的请求分类、写入、损坏键及扩展策略回滚重放。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-008 | acceptance | 974407c2 | not-run | rust-full.log 的 dreg_007、008、009、cstr_013，rust-remaining.log:475。两控制端口的请求分类、写入、损坏键及扩展策略回滚重放。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-009 | acceptance | 974407c2 | not-run | rust-full.log 的 dreg_007、008、009、cstr_013，rust-remaining.log:475。两控制端口的请求分类、写入、损坏键及扩展策略回滚重放。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-010 | acceptance | 974407c2 | not-run | rust-full.log 的 dreg_010 与控制库恢复测试，rust-remaining.log:423–428、cstr_002–003。旧库升级、来源/权限复核、失败拒装与恢复。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-011 | acceptance | 974407c2 | not-run | rust-full.log 的 dreg_010 与控制库恢复测试，rust-remaining.log:423–428、cstr_002–003。旧库升级、来源/权限复核、失败拒装与恢复。Windows 受测路径通过，缺原套件规定的三平台原生覆盖。 |
| DREG-012 | acceptance | 974407c2 | not-run | rust-remaining.log:125、425，dual-solid.log 的 WKBN-036/037 两核各命中两项。独立客户端不自动重发、预览取消和手输对照。Vue 文件引用另见 SQA-R1-09。主体为 Windows 受控样本，缺该套件要求的三平台原生证据。 |
| DREG-013 | acceptance | 974407c2 | not-run | rust-remaining.log 的监督、双库、隔离工作树和恢复。Windows 缺独立系统属主与完整原生平台证据。路径扩展对照 npkg-deep-264-1.log、npkg-deep-282-1.log 的同根作工作目录失败见 BR-05。 |
| DREG-014 | acceptance | 974407c2 | not-run | rust-cli.log、rust-remaining.log、consumers.log、extension-consumers.log，独立生产 CLI 与外部消费者通过。缺三原生平台完整交付证据。 |
