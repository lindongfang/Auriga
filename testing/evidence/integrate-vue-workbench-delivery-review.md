# WP7 交付门禁独立复核

## 45e51b3f 同轮交付复核

**退回 6.23，7.1 未通过。** 原 `techsec_reviewer_final` 核 P2 与增量。正式交回件 `testing/runs/integrate-vue-workbench/techsec-r2-45e51b3f53e2-p2/final-review.md`，SHA-256 `cc3c2762761bd9317179dedef05ac9b0d4a7b0503a6b6e55f4521cdb27fce3ec`。整合 84 过、1 败、693 未齐、18 本栏无目标。VI-093 按 22 次受控宿主实证和四号各自补验关闭。VI-091、092 以及 VI-040/041 连续场景维持有效。VSMS-007 的 15 条失败均指向 VI-094，主列表与侧栏取值时机不一致，major 退回。原时限失败保留，本版未测，普通节点两组预检尚未通过。

下一版由原测和原 R2 核实时委派去重、空索引、重读、双核先后次序及增量，继续核 [同版剩余证据](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#独验覆盖与未验范围-45e51b3f)。未授权发布或修改后端。

## 同版交付复核 bc37173a

**退回修复。** 原 `techsec_reviewer_final` 继续 R2。附记为 `testing/runs/integrate-vue-workbench/techsec-r2-bc37173a9d24/recovery-delivery-review.md`，SHA-256 `a049637860a4ab0644d72f887048636ba37973fedeaa1a06ba10d805a78c4439`。独立核 801 份树内封件、796 号、3,532 条观察和 6,402 个引用。未代签 193 份树外输入或副本。主执行者复核附记 28 处回链。清理前签字不继承。

- VI-091 原触发不复开。VI-092 的空名单、弹层收起、还焦和无额外配置通过，关闭该问题。SQA-R1-10 维持原更正。
- [VI-093 两段](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#冷会话先跟随后发送-vi-093)是 major / P1。空闲跟随不能等下一条正文才解除占位。仅对经核实的同一会话、连接和代际恢复提交。重读需协调退订与基线重建，不得改用摘要水位、放宽跨代失效或自动重发。
- 另六个时限号保留失败。BR-06 严格历史失败不抹除。IVW-008、009、011、016、018、023，IVL-002 与外部依赖、全历史等缺项按[同版表](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-bc37173a)分列。本次交付门禁未过。

## 同版交付复核 d4da648e

**未放行。** 原 `techsec_reviewer_final` 在同一 R2 复核。附记为 `testing/runs/integrate-vue-workbench/techsec-r2-d4da648e373a/delivery-review.md`，SHA-256 `e98649deff34bd0bde6cd5477155703dc939b25062ccf2a1a34ccebf1973c92f`。38 处回链、354 份封件及 1,004 件树内原件一致。审查者只比对 95 件树外的记录，其中 37 件在树内有同摘要源。主执行者另按原路径核对全部 95 件，结果见[逐例结论](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-d4da648e)。

- VI-091 原触发已关闭。VI-092 在模型或权限选项为空时仍显示禁用触发器，已展开的菜单失效并在名单恢复时自行展开。两内核两宽均复现。修后核零选择器、可见只读值、弹层消失、恢复不自开、编辑器与焦点、其他维度、显式选择及零额外写入。
- IVW-012 按上传标识、独立回执与业务命令号分开核对。纯图、纯附件仍缺逐次桥接标识，配置与权限组合未全。没有要求修改附件协议。保留 VI-022、BR-02 原有效范围，SQA-R1-10 不重开。
- [本轮交回](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-空枚举与菜单恢复复核-d4da648e)为 320 过、4 败、454 未齐、18 无整合目标。对本版未测时限及三项历史超限分别记账，未增加冷启动审查轮次。

## 同版交付复核 e9612d59

**未放行。** 原 `techsec_reviewer_final` 同一 R2 的正式附记见 `testing/runs/integrate-vue-workbench/techsec-r2-e9612d597817/delivery-phase1-review.md`，SHA-256 为 `bc069508163cbdf6a1ed5627dd148d365f89107e4b6d4ea3d18c329a685a6959`。58 份证据回链、648 件封存文件、997 项输入和 5,870 份否定对照均已核。[独立结果与交回范围](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-交互与历史重读复核-e9612d59)仍按原适用版本区分。

- VI-085 至 VI-090 的原触发已通过。运行摘要抢先、同代旧历史页后回的 VI-091 由独立测试及两审共同确认。输入区按对象引用判断新清单，重读会换对象。四组重现和八组对照均已核实。修复后复验两核两宽、主子和同锚更新、切换、重连、归档与撤权，核对零额外写入和新轮仍在运行的全完成状态。
- 原 VI-022 及 BR-02 在输入不变的组件范围沿用。SQA-R1-10 不重开。三项保留超限、换制品后缺计时、五项旧通过待重测和原专项未齐仍列账。没有启用第三轮审查。

## 同版交付复核 853d8a59

**交付未通过。** 受测 `853d8a59c18a01be1427418d16493758ddb23ef6`。原技术审查者 `techsec_reviewer_final` 按第二表、旧证范围附记和第三表复核。原件均在 `testing/runs/integrate-vue-workbench/techsec-r2-853d8a59c18a/`。前两份为 `delivery-phase2-review.md`、`history-scope-addendum.md`，第三表为 `delivery-phase3-addendum.md`（`e9db304b300443dc`）。两位原审均使用同一[第三表与真实复测](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-请求顺序与实窗交付复验-853d8a59)。

- VI-022 的入队顺序与 IVW-021 对账原失败已复核，IVW-023 的工具原问题可关闭，另有工作树、审查交互与远端身份未齐。IVW-011 分层验收可采，不扩展为 Vue 内部游标实测。IVW-013 的完整选项、继承、原生引用与恢复仍需补证。
- EX-21 中受影响的旧证按真实源码、调用关系及重挂记录复核。BR-02 修前另补对照，原日志缺失仍保留。性能和资源仅限已证的同条件旧问题按原专项承接，保留超限与失败。没有独立在线 npm 结果。
- VI-085 至 VI-089 待修。输入区应依照服务端更新，只读显示排队数与可折叠进度，按权限展示驱动和派生操作。新建默认首个可用驱动不附加可选覆写。7.1 不勾选，修复后按原判据复验。

主测同轮补件 `wp7-tester/tested-853d8a59c18a/br02-addendum/manifest.json`（`fb3bbe31fb14e2ae`）已获原两位审查者核对。仅 IVW-018 和 IVL-002 整合改过。原第三表保留，合计 298 过、11 败、469 未齐、18 无目标。原日志缺失与两端原生发布未验保留。

## 同版交付复核 854c65c8

**未放行。** 独立验收和两位原 R2 均依据同一干净版本及[第三版逐例表](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-854c65c8)。VI-084 在双内核受控浏览器范围内关闭。T7-R2-01、SQA-R2-01 与 SQA-R1-10 保持关闭。单一真实节点组合已通过，IVW-011 整例条件另核。

- VI-022 实窗原序两次失败，两条并发退订的受控对照在两端都可复现。IVW-021 和 IVW-023 的原件均不足以签过。前者计量 21 个异常，后者种子检查错误地要求单个外部对象。两项开发验证须在正式工具和新候选上独立复验。
- 两版的新根预算和九轮身份计数的同类超限仅在 `854c65c8` 已比对范围内按 BR-03、BR-06 分列。不能据此证明无泄漏，原失败保留。普通原根复启 1,750.787 ms 的对照仍缺，IVS-009 不整体转出。
- 以下路径相对 `testing/runs/integrate-vue-workbench/`。原 Tech/Sec R2 `techsec_reviewer_final` 的 `techsec-r2-854c65c8011b/delivery-phase3-review.md`（`bbc8d794197dcbd2`）和原 Spec/QA R2 `specqa_reviewer_final` 的 `specqa-reviewer-final/phase3-854c65c8.md`（`d6c3e9384cfc4180`）均为 blocked。各自回查 31、20 处原件。VI-084 在已核浏览器范围关闭。T7-R2-01、SQA-R2-01、SQA-R1-10 保持关闭。

## 两视角原轮复核 129a736d

**交付仍未通过。** 原 Tech/Sec 和 Spec/QA R2 在 `129a736d` 分别确认 T7-R2-01 和 SQA-R2-01 已修复。两者的修复提交均为 `9e9082b1`。同一真实节点的双核连续组合复验通过，远端回应使用受控替身。VI-082、083 在原实测范围关闭。详见[同轮证据](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-分组键盘与两视角原轮复核-129a736d)。

- 技术复核者单独导出复现，修前 6 败、38 过，修后 44/44，另 55 条不在筛选内。原件 `D:\a7check-a981\techsec-r2-129a736d-local\before.log` 和 `after.log` 摘要前 16 位为 `f9bacaacc73f37c6` 与 `f44abc83f4dc29a3`。仅对照原失败与邻项。原工作区遗留的 `0395c36f` 旧审查草稿不参与签署。
- 两位复核者均核对独立测试者的[阶段二表](integrate-vue-workbench-sqa-r1-10-correction.md#129a736d-修复后的阶段二)。VPRD-002 的 WebKit 真实点击加键盘切换失败归 VI-084。部分通过的其他条目仍缺完整证据。先前纠偏 SQA-R1-10 的关闭不代表整套验收通过。
- 复验期间适用的缺项继续保留，包括 IVS-006 两锁在线结果、严格资源判定、同版全套和实窗范围。修后只继续同一轮，不另开审查轮次。

## 原判更正与当前交接

`8849cf46` 的原 Spec/QA 审查者已核实[正式逐例纠偏](integrate-vue-workbench-sqa-r1-10-correction.md#8849cf46-同轮复核)。独立验收 243 条通过、3 条失败、532 条未验齐、18 条无目标。VI-082、083 对应三条失败。双核有效满环组合通过，交付仍为 `blocked`。详见[受测范围与后续工作](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-阅读位置与逐例纠偏-8849cf46)。

以下 `6a48f581` 记录是首次复核的历史快照。按 [Spec/QA R2 复核](integrate-vue-workbench-specqa-r2-review.md)，撤回五个用例可直接关闭和原夹具已覆盖满环的判断。可以复原的是 `974407c2` 的 796 行原判，缺失的是 `0af4afe2` 的交接原件。逐例结论按[更正记录](integrate-vue-workbench-sqa-r1-10-correction.md)跟踪。

`52707054` 首次完成单一连续满环、并读详情、实时衔接、重连及切换撤权的正式独立双核复验。见[活动计划](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-满环历史与独立验收补证-52707054)。各版结果不得跨版本合并计数。尚未签署 7.1。

## 历史受测点与证据边界

- 本段历史产品与测试候选为 `6a48f581b0401e793b46bc4a263b2cd5c22ba051`。组合夹具已经提交，验收文档可在后续纯记录提交中更新，不能把记录提交误写成产品变更。
- 本记录只作 PV1 至 PV8、SQA-R1-10 和 AT-R1-HINTG006 的独立交付复核，不修改产品代码，也不替代 tester、Tech/Sec 或 Spec/QA 的正式签字。
- 组合夹具 `vue-vi040-041-combo.spec.mjs` 已在该候选上由独立重放获得 Chromium 和 WebKit 各 1/1。它使用真实 Node、协议编解码和受控驱动，桌面壳 IPC 与远端节点响应为测试替身。SESS-005 满环、VI-040 节点原例、IMB-025 历史详情和 VI-041 原例已有同版独立分项证据，本夹具负责把主子详情并发、实时接缝、按已应用位置重连、节点切换撤权和单次发送串成一个 Vue 接入场景。
- `testing/evidence/integrate-vue-workbench-sqa-r1-10-correction.md` 关联了 `testing/runs/integrate-vue-workbench/` 下三组 SQA 原始日志。原 796 行 `formal-evaluation2` 表和运行索引在当前工作区及已知外部目录均缺失，该缺失仍保留为边界。

## 历史 PV1 至 PV8

| 门禁 | 当前判断 | 可继承范围 | 最小补证或限制 |
| --- | --- | --- | --- |
| PV1 | `partial` | 现有规格、映射和验证套件记录可复用 | 在最终干净提交上重新执行 `git status`、`git diff --check`、`node testing/suites/verify-suite.mjs --change integrate-vue-workbench` 和 `npm run check:spec`，记录退出码和摘要 |
| PV2 | `not-run`（用户拒绝外发） | 离线锁、Rust 供应链和本地脱敏记录可复用 | 两份锁的在线 `npm audit` 未授权，必须保留缺项，不能写成供应链全绿 |
| PV3 | `passed`（Vue 整合分项） | Vue 唯一入口、静态检查、构建、单元和 Chromium/WebKit 证据可继承 | 若组合夹具或构建配置在最终提交变化，需按受测 SHA 重跑受影响双核检查 |
| PV4 | `partial` | Windows、离线 Rust、协议合同和工作区消费者的已存证据 | Linux/macOS 原生与完整外部消费者矩阵未执行，不能把交叉检查当三平台全绿 |
| PV5 | `partial` | 真实宿主、受控驱动和 Vue 双核已有分项记录 | 实际外部驱动、真实设备授权及三平台实机仍缺，未覆盖项记 `not-run` |
| PV6 | `blocked` | 已有双核性能观察仅能证明局部行为和差异 | `bench:workbench`、`bench:soak`、原生启动/附着和资源严格门槛仍有缺项或历史失败，不能由中位数或旧记录替代 |
| PV7 | `partial` | Windows 两次组包、解包来源和 Vue 资源核对可复用 | 最终 SHA 的可信摘要需重读。安装、维护、升级、卸载、独立隔离机和实体授权仍属发布补验 |
| PV8 | `blocked` | 组合与 SQA 证据已补齐，尚待独立角色签字和有效问题归属 | 需要完成 Tech/Sec 与 Spec/QA R2，并逐项关闭仍适用的集成问题 |

## SQA-R1-10 首次判词（已撤回）

当前更正记录可将 `VPRD-004`、`VTLM-001`、`RMTG-003`、`RMTG-004`、`RMTG-005` 的直接断言更正为通过。三份 raw 日志已在 `6a48f581` 上重放并可回读，原 796 行表仍缺失，Linux/macOS 仍未执行。按 `openspec/config.yaml` 和 tester 规则，状态保持 `corrected / pending re-review`，等待独立 Spec/QA reviewer 对更正表和缺失边界签字。

本次独立重放补充了三组直接结果。`npm --prefix clients run test:unit -- tests/unit/vue-timeline.test.ts` 为 1 个文件、97/97 通过。`npm --prefix clients run test:e2e -- tests/e2e/vue-table.spec.ts tests/e2e/vue-session-recovery.spec.ts tests/e2e/vue-prompts.spec.ts tests/e2e/vue-gates.spec.ts --workers=1 --retries=0` 为 Chromium 与 WebKit 共 54/54 通过。`cargo test --locked --offline -p auriga-node --all-features --test m4_remote_gateway_and_tls rmtg_ -- --test-threads=1 --nocapture` 为 RMTG-001 至 RMTG-005 共 5/5 通过。上述结果只复核更正表列出的五项直接断言，未恢复 796 行逐例表，也未改变整条 SQA-R1-10 的 pending 状态。

## AT-R1-HINTG006 与 BR-06

两版九轮的线程和句柄序列一致，现有记录未观察到本候选新增差异，但严格脚本仍退出 1，且不能据此证明无泄漏。它在发布台账中归入 BR-06，同时整合计划和产品发布概览要求整合阶段先排除新增明显退化与新泄漏。当前证据不足以把该问题直接关闭或仅凭“无新增回归”移交发布。

最小补证为在最终干净候选上按原同构建脚本重跑九轮，保留逐轮线程身份、句柄、锁释放、进程退出和脚本退出码，并由 Tech/Sec 独立复核与基线逐项对照。若确认仅为两版共有的历史波动且无新增风险，主执行者需在 plan.md 明确记录该判定、范围和 reviewer 签字，随后才可按 BR-06 作为发布后置项跟踪。否则继续阻断整合。此前尚未取得该独立签字。`854c65c8` 已获同轮两视角对本版同型波动的确认。后续涉及驱动发送路径的版本须重新核验。

## 7.1 可勾选条件

7.1 只有在以下条件全部满足时才能勾选。

1. 最终受测 SHA 干净，PV1 至 PV8 的适用必验子项逐项有 `passed` 或有明确的、经规则允许的发布后置分项。任何 `failed`、`not-run` 或 partial 的整合必验仍阻断。
2. VI-040/VI-041 组合接入在同一候选上有单一连续场景证据。同一节点上的主子详情在途、满环 512 加实时 2、重连、切换撤权和单次发送已取得证据。存储并发、远端受控替身、写入缺口及附件归属各自分列。
3. SQA-R1-10 更正表由独立 Spec/QA reviewer 在同一干净提交上复核，raw 日志可回读，且状态为 `closed`。
4. Tech/Sec 和 Spec/QA 集成交付门禁均完成原轮问题复核并通过一次独立 R2。AT-R1-HINTG006 的 BR-06 归属必须有基线对照和 reviewer 的明确结论。
5. 主执行者更新 `plan.md`、`tasks.md` 和问题清单，逐项记录整合结论、发布分项、证据来源、未执行条件和相对当前受测 SHA 的差异。

在这些条件完成前，WP7 7.1 保持未勾选。本轮新增范围未修改后端产品代码。
