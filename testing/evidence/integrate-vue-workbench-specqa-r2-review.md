# Spec/QA R2 独立复核

## 45e51b3f 原轮复核

**退回 6.23，7.1 未通过。** 原 `specqa_reviewer_final` 的交回件 `testing/runs/integrate-vue-workbench/specqa-reviewer-final/45e51b3f-p2/review.md`，SHA-256 `9fe437c2a4129db7c90f6c38df98e16905e3e89bd249fe58039a7e7f114acbe9`。认定 [P2 正式逐例结果](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-45e51b3f) 有效。84 过、1 败、693 未齐、18 本栏无目标。VI-093 原四号分别转过。VSMS-007 的 15 条决定引用均实败。VI-094 为 P1，由原测和原 R2 复验。SQA-R1-10 更正维持关闭。

按现行条款判 PROT-014。TRNS-013 和 CSTR-006 的旧判据与已取代部分分列，仍有未验子项。VI-040/041 单场景过，IVW-011 未整案通过。未从组合、计时旧证或交叉构建扩大签收。

## bc37173a 原轮复核

**退回 6.22，7.1 未通过。** 原 `specqa_reviewer_final` 静态复核本轮原件，附记为 `testing/runs/integrate-vue-workbench/specqa-reviewer-final/bc37173a-recovery/review.md`，SHA-256 `ae62578bbe1c87a8c61d722af72b43b56a9e26553ed33cb9a35844142be22d83`。主执行者核 31 个链接可达。独立核 801 件清单、796 号合同和历史、854 份定义、3,532 条观察及 6,402 个引用。[正式逐例表](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-bc37173a)与封件一致。工作稿不独立签收。

- VI-091 保持关闭，VI-092 在两版 12 对及本版 32 次菜单撤空中通过，不因同号其他功能被重新打开。VI-093 是普通空闲发送与重读的 P1。原判据未改。六个时限号另列。
- SQA-R1-10 的归属更正不重开。VTLM-001、VPRD-004 分别有 9、6 条分项引用，RMTG-003 至 005 无原件引用，五项均不签整案。VI-040/041 连续场景在 `host-01.pw.jsonl` 的 30、62 行可核，IVW-011 仍有缺项。启动旧版对照及发布条件不抵销冷重开后的普通发送缺陷。

## d4da648e 同轮复核

**未放行。** 原 `specqa_reviewer_final` 在同一 R2 核对[原主测正式表](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-d4da648e)。附记为 `testing/runs/integrate-vue-workbench/specqa-reviewer-final/d4da648e/phase1.md`，SHA-256 为 `15ba58bf866f4ef7ee1744625f625e17fa269a04be43482640a0d16f819d71c6`。

- 354 份封件及 1,004 个树内原件摘要匹配。95 个树外输入按记录核实，其中 37 个在树内另有同源件。主执行者另行核查 95 个树外原件。IVS-001 追加 28 条引用及 21 个例外条目，EX-02、06 原窗口与 EX-08、15 同一提交内先后仍无充分证据。
- WKBN-036 的 VI-091 关闭，VI-092 交回。模型和权限名单撤空后须移除触发控件并收起已打开的菜单，保留只读信息和编辑焦点，名单恢复不得自动打开。按两核、两宽、两维度验证有值、仅默认、无值和交互恢复。
- IVW-012 依据操作和预期结果合读。普通与排队、四种引用、两内核共 16 次下行及请求对应可认。四组外部双图按两次上传、独立确认和业务号计。应省略的字段仅有逐项注入 `null` 对照，不计联合注入。两路仅文档和仅图还缺逐次上传标识与业务号的关联，不将旁路当作命令。SQA-R1-10 维持原轮关闭，7.1 未过。

## e9612d59 同轮复核

**未放行。** 原 `specqa_reviewer_final` 按[正式表](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-e9612d59)核对 648 件、997 个原件摘要和 5,870 个否定对照。记录在 `testing/runs/integrate-vue-workbench/specqa-reviewer-final/e9612d59/phase1.md`，SHA-256 为 `9b5356cb335f813344114ec839325803a37d06a7072e7516907e624913e6e2bf`。

- 直接受影响的 17 个旧通过号均已补本版证据。186 条自动化观察对照 551 个可重叠位置，另有 38 条视觉或实窗等原件。历史 SQA-R1-10 继续关闭。VI-040/041 的真实宿主组合在两核各 2,684 次零错误，IVW-011 接入通过。
- [6.19 六项修复](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-交互与历史重读复核-e9612d59)在原触发范围通过。VI-091 为另一个 major 时序缺陷。同代旧历史晚回会让已结束的任务进度重新出现。两核两宽均失败，两组对照共八项正常。修复后须复测历史返回顺序、新发言前后和当前轮仍在运行的全完成清单。
- 保留开发整版回焦超时、历史三项时限或资源失败以及换版未测。IVS-006 不以两份同输入开发回执代签独立在线。D-13、D-19/20、D-21 的范围未改变。

## 853d8a59 同一轮次复核

**交付未通过。** 原 `specqa_reviewer_final` 的本轮记录见 `testing/runs/integrate-vue-workbench/specqa-reviewer-final/` 下 `phase2-853d8a59.md`、`phase2-853d8a59-scope.md` 及 `phase3-853d8a59.md`（`7a3ac06ebe817db7`）。按[同版第三表](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-853d8a59)核验 796 号、854 份定义、369 件和 4,869 次删证与错挂对照。历史 494 行中的相对版本已更正，EX-21 影响证据按实际调用关系重新绑定。核实 324 条旧观察对应的 127 份来源、76 份日志。54 处新挂记录中，40 处关联原通过项并影响 41 个编号，其余 14 处对应未齐项。SQA-R1-10 和 SQA-R2-01 保持关闭。

VI-085 至 VI-089 依据原判据交回开发。新建会话选择默认启用驱动，与模型、权限和强度未选时禁止覆写分别验证。工具栏的驱动与分叉入口和标题区的操作也分开验收。首次表和后续表、实测失败和缺少证据均分列。

主测同轮补件 `wp7-tester/tested-853d8a59c18a/br02-addendum/manifest.json`（`fb3bbe31fb14e2ae`）已获原两位审查者核对。仅 IVW-018 和 IVL-002 整合改过。原第三表保留，合计 298 过、11 败、469 未齐、18 无目标。原日志缺失与两端原生发布未验保留。

## 854c65c8 同一轮次复核

原 `specqa_reviewer_final` 已核 353 件、796 号及 58 份附加定义、4,191 次删换对照。签署记录在 `testing/runs/integrate-vue-workbench/specqa-reviewer-final/phase3-854c65c8.md`，SHA-256 前 16 位 `d6c3e9384cfc4180`。详见[同版复验](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同版交付复验-854c65c8)。

SQA-R2-01、SQA-R1-10 保持关闭，VI-084 在核过的范围关闭。VI-022 不后置，IVW-021、023 保留失败，旧资源与计时的发布归属仅限本版已证同类部分。CSTR-010 旧专项第④条失败，整合未签。**交付仍未通过。**

## 129a736d 同轮增量

原审查者 `specqa_reviewer_final` 在 `129a736d0a0bb0056fb805e15acb0fb2fa4d2cf9` 复核。**SQA-R2-01 已关闭，交付仍为 blocked。** 主执行者据原审查者回传整理。

- 原反例见 `9e66ccf4`，修于 `9e9082b1`。已释放旧投影后，完整主链边界从 5 降至 3 时应用 4、5、6，升至 8 时拒绝旧输入。旧订阅、换代、撤权、迟到页、切换与卸载的隔离成立。独立单测 978/978，IVW-009 补测 80/80。
- 真实宿主双核第 29、61 例同场覆盖 512 条回放、2 条实时增量、主子两份详情、取消、单次发送，重连后按新快照单根续订。核实远端更新正对照和撤权后迟到隔离。延迟仅证明前端请求在途，存储层并读另据 `52707054` 原专项证据。
- 已核[阶段二更正表](integrate-vue-workbench-sqa-r1-10-correction.md#129a736d-修复后的阶段二)。VI-084 导致 VPRD-002 失败。IVW-011 还缺线协议与正文，VTLM-003、IVW-009 还有未验证条件。SQA-R1-10 更正的关闭保持，旧五例不得从本次局部签字推定整例通过。IVS-006 两份在线审计未授权。修后仍须同版复核。

## 首次判定与更正

`specqa_reviewer_final` 同轮复核 `9e66ccf41d6d299ff7ffa82456698e7e21a922f1`，结论为 **blocked**。主执行者据审查者回传整理。先前 `0395c36f` 草稿保全于本地 `testing/runs/integrate-vue-workbench/specqa-0395-before-correction.md`，SHA-256 前 16 位 `EBF11D039C9A8709`。下列更正取代先前误判。

- 主子共享根流。撤回要求两个独立订阅的意见。双核 2/2 只证明当时的正常路径，重连应截取本次新增订阅，先核实能收到有效的远端更新，再无条件交付撤权后迟到事件。
- SQA-R2-01 为 major。旧投影已释放，旧位置 5 覆盖新快照 3 会丢失 4、5。须检查缺帧补全与超前快照去重。
- SQA-R1-10 为 blocker。撤回五项可限定关闭的意见。RMTG-003、004、005 分别核对 WSS、文件旁路与配对。VPRD-004 要三份草稿、后台审批及焦点同时有证。VTLM-001 要单条解析失败后其他正文及待决卡仍可读。按正式定义逐项核对并拒绝错挂、缺件和空断言。
- `974407c2` 的 796 项原判底册可读。缺少的是 `0af4afe2` 的首版逐行交接文件，不能重用已撤销的统计。受影响的用例要在新候选重新验收。
- 门禁和未测项以[整合记录](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#handoff)及最终独立反馈为准。后续只进行原 R2 增量复核。
