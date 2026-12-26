# SQA-R1-10 逐例更正记录

## 45e51b3f 独验封表

原主测 `wp7_tester` 以 [P2 的 796 号](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-45e51b3f) 交回。逐例更正继续有效。854 个定义中保留 58 个重复编号的各自义务。复核 1,556 个输入、3,438 条观察、6,345 条引用及 1,500 个移除必要引用的拒绝对照。129 条未引用观察不计入通过。整合 84 过、1 败、693 未齐、18 本栏无目标。原 418 号中 17 过、383 未齐、18 本栏无目标。

VTLM-001 实测已过，VPRD-004 仍部分，RMTG-003 至 005 尚无引。VI-093 的四个原失败编号分别通过，新增 VSMS-007 失败退回 6.23。发布和专项分栏未清。更正维持关闭，7.1 保持未过。主测 [原件位置与摘要](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-45e51b3f) 按受测版本保留。

## bc37173a 清理后封表

原主测 `wp7_tester` 退回 6.22。7.1 未通过。沿用 SQA-R1-10 的逐例更正方法，回到[独立实测的有效范围](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-bc37173a)，不继承已缺失的签收依据。

| 范围 | 通过 | 失败 | 未齐 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 796 号 | 69 | 10 | 699 | 18 |
| 其中原分工 418 号 | 13 | 8 | 379 | 18 |

- 原件在 `testing/runs/integrate-vue-workbench/wp7-tester/recover-bc37173a9d24-01/`。以 `stage-p4/summary.json`（`976e04f503b91b2c`）绑定的 `ledger-p4.jsonl`（`50e2cf87cb0957c3f32ddb45803549d22420d2f213553b1a1e1e64b2aaa09d5b`）为准。`ledger-p4.json` 仅用于过程汇总。801 件逐件核镜像，另对 854 份定义、691 处输入、3,532 条观察及 6,402 个引用核版本。程序清单与主测直接原件、独立补测、树外制品各按实际来源核，不把路径数当成用例数。
- [VI-093](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#冷会话先跟随后发送-vi-093) 在空闲发送和明确重读共影响四个编号。WKBN-036 已核实的 VI-092 不重开。另六个时限号的实际超限保留。699 个未齐中 465 个有部分直接引用，234 个无直接引用。发布 354 项及原责任人 131 项均未代判。

## d4da648e 第一次封表

**7.1 未通过。** 原主测 `wp7_tester` 的 796 号、854 份定义与[逐例结果](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-d4da648e)对应。SQA-R1-10 的既有更正维持关闭。执行目录为 `testing/runs/integrate-vue-workbench/wp7-tester/tested-d4da648e373a/phase1/`。

| 口径 | 通过 | 失败 | 未齐 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 | 320 | 4 | 454 | 18 |
| 其中原未决 | 109 | 3 | 288 | 18 |

- `corrected.jsonl` 为 `e0514502b43be7cae21ffcba05212fd0cc39044e6452b67837c730e810cf858a`，354 件清单 `manifest.json` 为 `757d08d6933cc741be691a10a0107897b2b5293bc645b7c57b630ce8c7508483`。主执行者复验 1,004 个树内和 95 个树外原件、2,969 条观察、2,984 处引用以及 3,550 个拒签对照。未齐项中 442 个有分项原件，IVS-007、IVS-009、IVW-003、IVW-022、ACP-041、ACP-044、ACP-053、DESK-003、DAEM-025、DAEM-028、DAEM-035、NPKG-009 无直接原件。两张进度表不累加。
- 相对 `e9612d59`，VSMS-006、VTLM-003、VPRD-003、PROT-052、SESS-062 由未齐转通过。WKBN-036 的 VI-091 关闭，另因 VI-092 失败。DAEM-006 和 HINTG-015 按同一批实测超限，HINTG-006 保留资源超限。整合、发布及原专项结论分列。

## e9612d59 第一次封表

**7.1 未通过。** 原主测 `wp7_tester` 交 796 号、854 份定义。原 SQA-R1-10 的逐例误判已纠正，维持关闭。[逐例结果](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-e9612d59)与以下清单对应。执行目录为 `testing/runs/integrate-vue-workbench/wp7-tester/tested-e9612d597817/phase1/`。

| 口径 | 通过 | 失败 | 未齐 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 | 315 | 4 | 459 | 18 |
| 其中原未决 | 107 | 3 | 290 | 18 |

- 正式 `corrected.jsonl` 为 `1d221caf1bb2a14deaa97c092c48aa0f08967c0c90ff6b3a7ba668ba869d2d11`，648 件清单 `manifest.json` 为 `56296f0735a44479a90938cd9e1bac0eb7d623c8eead94b0c89083d81e9eebcf`。997 件输入、2,738 条观察、2,789 处引用及 5,870 个拒签对照分别核对。初表 `progress-p1` 的 13 个无证项在封表时补回 PLAT-023 分项，保留整案未齐。12 个无原件编号为 ACP-003、ACP-012、ACP-041、ACP-044、ACP-053、DAEM-025、DAEM-028、DAEM-035、DESK-003、IVS-007、IVS-011、IVW-022。
- 与前版含 BR-02 增补的结果相比，19 项由未齐转通过，3 项原失败转通过。4 个旧失败在新制品或联合条件下仍未齐，5 项旧通过待本版实测。VI-091 是 WKBN-036 原故障已修后的新失败。DAEM-006、HINTG-015、HINTG-006 沿用 853d 独立超限原件。原专项 CSTR-010 第四分项仍未通过。以上均按来源版本分别记录。

## 853d8a59 第三次封表

**未放行**。独立验收 `wp7_tester` 对准 `853d8a59`，本轮逐例见[逐例结论](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-853d8a59)。原问题 SQA-R1-10 保持原轮关闭。按 796 个编号和 854 份定义对账。第一次封存 279 过、4 败、495 未齐、18 不适用，保留首表。第二次封表分布如下。

| 口径 | 通过 | 失败 | 尚未完全验证 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 796 号 | 294 | 7 | 477 | 18 |
| 其中原未决 418 号 | 93 | 7 | 300 | 18 |

- 在 `testing/runs/integrate-vue-workbench/wp7-tester/tested-853d8a59c18a/phase2/`，326 件清单的 SHA-256 为 `ca6ab51c8afe558db23924268f4bb9a757f994c1ea49d968ac391c3c798f3c9d`。更正表、定义、引用、观察四份 JSONL 摘要前 16 位依次为 `8a7757d9cb5ddc61`、`f0a4c63a602e01b5`、`2390b477f53a11d5`、`923d5e762f18cf89`。主执行者复核 2,217 处正式引用、2,488 处观察、365 个原始日志和 4,758 次缺证或错挂对照。保留首次材料找不到的限制。没有按观察数、引用数或测试输出行推算通过数。
- IVW-011 和 IVW-021 的独立分项已齐。VI-022 与 IVW-023 原触发可单独核销，IVW-013 和 IVW-023 完整场景仍未齐。新增 IVW-017 的 VI-085 为实际失败。DAEM-006、HINTG-015 本次有独立实测超限，原始失败保留。未将迟交的 WKBN 补件计入已封表。

**第三次封表及其同轮增补。** 原主测向两位原审同步交回同根 `phase3/`。技术审查提出的历史影响归属已复核，494 行相对版本的表述已修正。原通过的 134 个相关编号核 324 条观察，41 个涉及重新绑定，受控补测三组分别 30、34 和 6 项。不能将不同版本的计数相加。VPRM-001 由通过改失败，WKBN-005、036、048 由未齐改失败，WKBN-014、018、049 从未齐改通过。VI-086 至 VI-089 为四个新的前端问题，按编号间的交叉关系记录。

| 口径 | 通过 | 失败 | 尚未完全验证 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 796 号 | 296 | 11 | 471 | 18 |
| 其中原未决 418 号 | 96 | 8 | 296 | 18 |

第三表 369 件清单摘要 `91ab0c75dbc5246e223d11e038adc16247162aa7b62f7e622442a0926d8f4b62`。更正表、定义、引用、观察四份 JSONL 摘要前 16 位依次为 `e373a61377c6c22e`、`f0a4c63a602e01b5`、`98b250378e8a2745`、`086812a84a1f94e3`。主执行者 `wp7-qa-phase3-readback-853d8a59.log` 复核 2,278 处正式引用、2,534 处观察、381 个去重原始日志和 4,869 次删证或错挂对照。462 个未齐项有部分证据。SQA-R1-10 的逐例更正已完成，产品交付门禁仍未通过。

第三表冻结后，主测在同一轮对 IVW-018、IVL-002 作单独增补。`wp7-tester/tested-853d8a59c18a/br02-addendum/manifest.json`（`fb3bbe31fb14e2ae`）仅补两项整合通过。原日志未找回，另有修前误删硬断言失败及串行对照。与修后同序、重连、倒序、回执与跨目标证据合并核准。两端原生发布项不变。两位原审已复核。增补后整合为 **298 过、11 败、469 未齐、18 无目标**。其中 460 个未齐项有部分实证，9 项无可采引用。原未决 418 号为 98 过、8 败、294 未齐、18 无目标。保留第三表和 482 号索引的原始状态，减去上述两项即 480 个整合待办。

## 854c65c8 第三次封表

同一版本有三次阶段表，按最后一次封表签署。原问题 SQA-R1-10 在原轮关闭，原两位 R2 已核新版口径。用例清单及证据标识见[逐例结论](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#逐例结论-854c65c8)。

| 口径 | 通过 | 失败 | 尚未完全验证 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 796 号 | 276 | 7 | 495 | 18 |
| 其中原未决 418 号 | 87 | 6 | 307 | 18 |

- 在 `testing/runs/integrate-vue-workbench/wp7-tester/tested-854c65c8011b/phase3/`，逐例、定义、正式引用和观察四份 JSONL 的 SHA-256 前 16 位依次为 `640c69436b20ade6`、`04f1e5e6d70e9516`、`2ee7271a8b041ef5`、`a95d276429768b72`。封表 353 件，独立 4,191 次去证检查全部拒签。1,901 是引用数，不能作为用例数。
- 495 个证据未齐号中 409 个可回链原件，86 个缺直接引用。补验证据须与受测版本、实际运行、逐条断言、平台及负例关联。发布项 354 个未验，原专项 130 未验另有 CSTR-010 第④项失败。分项与整合可以重叠。
- 失败保留 IVS-008、009、IVW-013、021、023、NPKG-002、HINTG-006。技术复核同意将已证明同型的旧计时和资源波动分列。未执行的必要条件仍须补证。

## 129a736d 修复后的阶段二

本次独立验收在 `129a736d0a0bb0056fb805e15acb0fb2fa4d2cf9` 因 VI-084 失败而交回。SQA-R1-10 原轮关闭不变。下表只反映当时已复核的证据，未将非零的整套网页测试签过，也未将旧版本的通过数搬入本版。

| 口径 | 通过 | 失败 | 尚未完全验证 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 796 号 | 138 | 1 | 639 | 18 |
| 其中原未决 418 号 | 65 | 1 | 334 | 18 |

- 唯一明确失败是 VPRD-002 的键盘操作。639 项中 455 项有分项引用，184 项缺可用关联。部分验证不等于整例通过。发布 354 项和原专项 130 项另列。
- `wp7_tester` 的阶段二快照位于 `testing/runs/integrate-vue-workbench/wp7-tester/tested-129a736d0a0b/phase2/`。逐例表、清单与删换对照的 SHA-256 前 16 位分别为 `17da6c7ba13092d6`、`f4bc0fd4ccfa9b6a` 和 `a1c0743ce9a8f46e`。前一阶段只签四项，未并计。
- 同一 Tech/Sec 与 Spec/QA R2 已核 166 件、796 个唯一编号、854 份定义。四组原交接 214、148、111、115 共 588 项先验旧证据，47 行去掉 123 处整组网页检查引用。1,349 次删证、换号负对照全部拒签。IMB-025 另有直接原件。
- 主执行者复核见[本次检查](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-分组键盘与两视角原轮复核-129a736d)。VTLM-003、IVW-009 和 IVW-011 的直接子项支持问题复核，但整例仍待补齐。修复后按新受测版本重新核适用性。

## 8849cf46 同轮复核

**原问题已纠正，交付门禁仍未通过。** `wp7_tester` 在干净提交 `8849cf460cb0def9e99ab07e1caa189a8a4a027e` 重新逐例判断。原提出者 `spec_resume` 核实了纠偏。此前原件缺失的 `0af4afe2` 交接表不参与签署。修订版须重新核实受影响条件，旧结果不自动结转。

| 口径 | 通过 | 失败 | 尚未完全验证 | 本轮无目标 |
| --- | ---: | ---: | ---: | ---: |
| 整合 796 号 | 243 | 3 | 532 | 18 |
| 其中原未决 418 号 | 75 | 0 | 325 | 18 |

原判 378 通过、50 失败、368 未运行。原未决以外的用例也按当前定义重审。VAGT-003 和 WKBN-027 的位置未恢复同属 VI-082，VTLM-009 的滚动偏移累积归 VI-083。其余未齐的 532 号中，422 有分项原件，110 无可用关联。另有发布目标 354 和原专项目标 130 尚未签署，二者与整合分栏计数。

- 三稿隔离 VPRD-004、单条解析失败且邻项和待决仍可用 VTLM-001 已补直接证据。DAEM-004 仅确认 Windows。RMTG-003 至 005 按实际操作重新关联，仍未全验。
- 按真实触发路径撤去 7 号 20 处共 114 个未执行的 Rust 断言行。SESS-005 两个入口分挂源码。HINTG-015 核到 12 组事务交错，保留未验证部分。
- VAPP-001、002、VREV-002、VEXT-001 补证。VAPP-003、VEXT-003、VREV-001、003、VCTX-001 撤回整例通过。只认当前版本实际执行或逐项核过适用性的证据。

本地原件在 `testing/runs/integrate-vue-workbench/wp7-tester/tested-8849cf460cb0/`。下表为 SHA-256，脚本、合成数据及原始输出仅保存在本地。

| 文件 | 摘要 |
| --- | --- |
| `corrected.jsonl` | `fb4707f79e8b66a25e2f29e004d1cfd790915b231060ad442e6cf0049fc9223c` |
| `definitions.jsonl` | `aae7cdfcffd316e48145ccbbaccda22c27f6408e7432706586a381a963f8e078` |
| `observations.jsonl` | `855970ad2389b859503788818d3268c7e06fcf04bda240c562876e405f027214` |
| `references.jsonl` | `988cb563005b6a4ee80cdd68be5867bf67ca9e645bea44a8906c45ceabd1ebfd` |
| `programs/index.json` | `851a7c8149aa1d6245ddf008fb51e708815d227c85b84135545c53492a8c278e` |

原审查者核对 854 处定义、1,655 条观察、1,461 条引用、217 份执行记录和 105 个脚本摘要。`live-negative.json` 和 `live-negative-cases.jsonl` 以独立视图分别去掉必要引用、日志、明细、报告、源码或整个内核证据，另将其他编号的引用改挂并重算摘要。3,299 次全部拒签，含 87 个编号逐核撤证 174 次。原件保持不变。主执行者另在 `wp7-lead-phase-8849cf46.log` 核对 380 份文件、编号、版本、实际命中和摘要。

## 同轮更正底册

在 `52707054` 的独立验收中，`wp7_tester` 从原始 796 条判词、418 条移交和当前 854 处定义逐项建立关联。208 条增量含 58 条同号修订，另有 588 条未修订存量用例。同号重复定义核对差异，不重复计数。7 条纯发布的编号不免除关联的整合分项。底册文件位于 `testing/runs/integrate-vue-workbench/wp7-tester/tested-52707054f7f4/`，详见 `definitions.jsonl`、`corrected.jsonl`、`references.jsonl`、`evidence-check.json`。这批证据尚不足以签署整张表。

Spec/QA 原轮接替者 `sqa_r1_recheck` 已对照 9 条先行审签、225 个引用和 126 个观察。VPRD-004、VTLM-001 的直接断言及 DAEM-004 的 Windows 取消、干净重开、按原游标续读均有对应证据。RMTG 系列继续按正文分项。CPN-004 和 IMB-003 的两次原失败按 [EX-19](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#ex-19-仅修正-cpn-004-双向关闭的测试同步实施前记录) 复验。先行抽核不构成整表签字。

## 首次补测的适用范围

**当时待复核。** `specqa_reviewer_final` 核对 `9e66ccf4` 时撤回五项可关闭的旧意见。保留 `6a48f581` 实测计数，废止按函数同号、仅名称或局部命中判为整例通过的做法。`974407c2` 的 796 行原判仍在 [WP7 首轮独立验收](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-首轮独立验收)。缺少的是 `0af4afe2` 的 `formal-evaluation2.mjs`、`cases.jsonl` 及关联原件。

首次补测的原始输出位于 `testing/runs/integrate-vue-workbench/`，文件名和结果如下。

| 日志 | 命令结果 |
| --- | --- |
| `sqa-r1-10-vtlm-unit.log` | `npm --prefix clients run test:unit -- tests/unit/vue-timeline.test.ts`，1 个文件、97/97，通过，退出码 0 |
| `sqa-r1-10-vtlm-e2e.log` | `npm --prefix clients run test:e2e -- tests/e2e/vue-timeline.spec.ts --workers=1 --retries=0`，Chromium/WebKit 共 12/12，通过，退出码 0 |
| `sqa-r1-10-vprd-e2e.log` | `npm --prefix clients run test:e2e -- tests/e2e/vue-table.spec.ts tests/e2e/vue-session-recovery.spec.ts tests/e2e/vue-prompts.spec.ts tests/e2e/vue-gates.spec.ts --workers=1 --retries=0`，Chromium/WebKit 共 54/54，通过，退出码 0 |
| `sqa-r1-10-rmtg.log` | `cargo test --locked --offline -p auriga-node --all-features --test m4_remote_gateway_and_tls rmtg_ -- --test-threads=1 --nocapture`，`rmtg_001` 至 `rmtg_005` 共 5/5，通过，退出码 0 |

重放时的候选版本、工具版本、磁盘和工作树状态见 `sqa-r1-10-candidate.txt`、`sqa-r1-10-disk.txt` 和 `sqa-r1-10-worktree-status.txt`。三组日志均已在 combo 夹具提交 `6a48f581b0401e793b46bc4a263b2cd5c22ba051` 上重放。测试期间产品代码和 combo 资产均来自该提交，工作树只保留验收文档修改，未引入产品代码差异。

## 正式用例核对

| 正式编号 | 已核来源与需补条件 |
| --- | --- |
| VPRD-004 | 表格、恢复、审批等分项不能证明三份草稿、后台流、待审批与焦点同时隔离，需补直接组合。 |
| VTLM-001 | 单测返回空值和页面正常输入分别有证，仍需单条故障时同屏其他正文和待决卡保留。 |
| RMTG-003 | WSS 应核 `rmtg_002`、`rngw_005` 与传输单测等的实际条件。 |
| RMTG-004 | 文件旁路核 `rmtg_003` 的受控上传与读取。 |
| RMTG-005 | 配对核 `rmtg_004`。函数 `rmtg_005` 的 404/405 仅属正式 RMTG-002 分项。 |

[远程网关用例](../suites/remote-gateway/tests.md)以正文为准。另核 DAEM-004 的 `daem_002_in_process_session_loop_cancel_and_clean_resume`。按平台和条件分列。各补测组不能推导整表通过。
