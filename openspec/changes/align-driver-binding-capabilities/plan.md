# Plan

## Execution Model

主执行者兼 coder，维护[设计](design.md)、计划和[任务](tasks.md)。`binding_tester` 独立设计[验收用例](tests.md)并验收，`binding_tech` 审查技术安全，`binding_spec` 审查规格与验收。集成 R1 第三次回修后，因原执行会话系统中断且原三位执行者均无法恢复，依次由 `binding_test_next`、`binding_tech_next`、`binding_spec_next` 同角色接替。原问题保留提出者，由接替者重新核实触发条件与修复。独立角色不继承开发对话，按[变更流程](../../config.yaml)交接同一快照和证据。基线 `f2f9c01e7c6ce982614270a5b644607b4ded0ac2`，沿用前序拒绝保护，冻结项不动。

## Parallel Assessment

绑定、受检调用与节点快照共享错误处理语义，按顺序切换。兼容和平台验证可在不改同一文件的情况下独立进行。开发自测完成后停止修改跟踪文件，独立测试者和两位审查者并行核对同一干净受测提交。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | DBND-001 至 006 固定差异与绑定规则 | 编码前通过 | coder | `crates/harness-api/src/session.rs`、`crates/harness-runtime/src/harness_adapter/spi.rs`、`crates/harness-runtime/src/harness_adapter/factory.rs`、`crates/harness-runtime/src/harness_adapter/factory/` | 先复现单项重复派发、查询不一致和组合误判，再接入共享否定、建连观测、当前租约核验、按绑定投影和受检调用。复用旧工厂及已正确的操作 | PV1、PV2 |
| WP2 | DBND-007、008 节点直接消费 | WP1 | coder | `crates/node/src/ports/harness.rs`、`crates/node/Cargo.toml` 与 `crates/transcript-store/Cargo.toml` 的测试特性、`crates/node/src/ports/blob.rs`、`crates/node/src/blob_adapter.rs`、`crates/node/src/blob_adapter/` 内测试、`crates/transcript-store/src/store.rs` 及同名目录内实现与测试、`crates/node/src/app/external.rs`、`crates/node/src/app/sessions.rs`、`crates/node/src/tests.rs`、`crates/node/src/tests/`、`crates/node/src/domain/session_config.rs`、`crates/node/src/domain/session_hub.rs`、`crates/node/src/domain/session_hub/`、`crates/node/src/harness_adapter/`、`crates/node/tests/` | 经真实所有者通道复现、修复并验证普通与外部入口的原作用域校验、目标能力、摘要及重绑。覆盖换代双否定和建连模型反证，保留配置回执、用户输入、候选与其他绑定。核对认领撤销、事务到期、提交边界和回执归属 | PV1 至 PV3 |
| WP3 | DBND-009、011 实例、兼容与进程证据 | WP1、WP2 | coder | `testing/ci/harness-consumers.mjs`、`crates/node/tests/`（含受管夹具和公共支持）、`crates/platform/src/process.rs`、`crates/harness-runtime/src/harness_adapter/`、`crates/harness-runtime/examples/` | 冻结兼容方法，检查生产路径、独立消费者、注册别名与关闭。保留实际系统退出检查，区分同编号的不同 Windows 进程 | PV1 至 PV4 |
| WP4 | DBND-010、012 跨链与说明 | WP3 | coder | `crates/harness-runtime/src/`、`crates/harness-protocol/src/`、`crates/node/tests/`、`docs/architecture/backend/harness.md`、`testing/guides/driver-conformance.md` | 复核错误分类与链接投影的既有边界，按证据整理，补对照、说明和全部开发验证 | PV1 至 PV5 |
| WP5 | DBND-001 至 012 独立集成交付门禁 | WP4 | binding_tester、binding_tech、binding_spec、主执行者 | `testing/runs/align-driver-binding-capabilities/`，轮次结束主执行者回填 `openspec/changes/align-driver-binding-capabilities/plan.md` 和 `openspec/changes/align-driver-binding-capabilities/tasks.md` | 独立证据、逐项摘要、审查与问题闭环，满足条件后交付 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 绑定为能力收窄的唯一依据 | 旧工厂、协商、配置回执、单项和组合 |
| 2 | WP2 | 上层只读目标绑定 | 活跃、排队、重绑、卸载及恢复 |
| 3 | WP3 | 复核各种调用方与实际进程 | 新旧消费者、生命周期和回收反例 |
| 4 | WP4、WP5 | 带完整入库用例交付 | 诊断、工程检查与独立验收 |

## Project Verify

[用例](tests.md)全部必验。执行前核对干净提交、工具链、操作系统及特性。三平台各自在根目录运行。Windows 同进程先将 `CARGO_TARGET_DIR` 设为该版独立构建目录，再加载 `testing/ci/windows-owner.ps1`，Linux 按 CI 使用虚拟显示。受管程序和测试共用同版构建目录。逐组记录命中、计数、版本、退出码和限制，忽略、待机或未匹配不能判通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-harness-runtime -p auriga-harness-protocol --lib`、`cargo test --locked -p auriga-harness-api --test privacy` | 声明、观测、派发、绑定与回执单测，真实错误分类、授权摘要和脱敏 |
| PV2 | `cargo test --locked -p auriga-node --lib`、`cargo test --locked -p auriga-transcript-store`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test workspace_fs_sandbox --test session_recovery --test storage_integration --test headless_session_loop -- --test-threads=1`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test driver_isolation_and_concurrency --test m2_lifecycle_external_backup -- --test-threads=2` | 注册表到节点端到端、实际输入、快照、取消、升级与回收，重复请求和越界回执零副作用。逐一核实认领资格、整批回滚和迟到成功或失败 |
| PV3 | `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance --test harness_governance_d1_d11_e2e --test standard_acp_interop --test codex_app_server_interop --test elicitation_barrier_e2e -- --test-threads=2`、`cargo test --locked -p auriga-platform --features test-support --test supervision` | 两轨实收、旧批差异、缓存、暂停与回收。进程身份复用与真实残留分别验证 |
| PV4 | `node testing/ci/harness-consumers.mjs`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules` | 新旧消费者及示例成功。依赖分层和裸入口调用约束及负例通过，12 包不变 |
| PV5 | `node testing/suites/verify-suite.mjs --change align-driver-binding-capabilities`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | 本批完整构建、三平台原生测试、协议契约、Chromium 与 WebKit、供应链分列。安全与独立结果另记 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 binding_tech、binding_spec，R2 binding_pre_r2_tech、binding_pre_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 单项归因、会话隔离、可执行对照与平台证据 | 两项结构检查与两视角独立审查通过，问题按轮次关闭 | passed | pre-code DBND-v1 两位 R1 阻断，v2 关闭 3 条，v3 余 2 条关闭，R1 两视角复核均通过。独立 R2 两视角均通过 v4。集成 R1 第四次回修的增量方案经 binding_tech_next、binding_spec_next 复核 passed，见下方复验记录。第五次回修增量经同两位复核 passed，以 pre-b 定稿为准。第六次回修认领和直接消费者增量经同两位审查 passed，未变部分保留原结论 |
| 集成交付门禁 | R1 binding_tech、binding_spec，接替 binding_tech_next、binding_spec_next，R2 binding_r2_tech、binding_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 受检入口、原生差异、生命周期、候选与展示、独立证据 | 必验全通过，独立验收与检视通过，问题关闭 | blocked | `ea64ddb9`、`88c63069`、`07721ed1` 三版独立验收 failed，两视角均 blocked。`3c2cd3c1` 第三次回修的 T09、S14 已复核，Q11/S15、Q12/T11 和 Q13/T10 在 a49ece5d 关闭。Q14、Q15 原条件已在 54fef1f4 关闭。Q16、Q17 在 62ad4e35 关闭。R1 两视角修复复核 passed，Windows 12 项 passed。同版独立 R2 两视角 passed，无新增有效高危。Linux、macOS 缺原生证据 |

## Main E2E

```yaml
mode: required
```

本机所有者经 `HeadlessHost`、节点唯一入口、会话执行体和工厂注册的受检句柄，核对命令、当前快照及订阅。ACP 和 Codex 另以真实受管夹具核对进程、请求和响应。按版本隔离目录、登录环境、端口、进程及原生会话，不把工厂调用计数当成协议实收。

## Risks

组合错误没有逐项归因，保留不确定性。仅记录分类和脱敏计数。缺失任一必验环境保留阻塞，交叉编译不能替代原生测试。真实厂商、付费模型和冻结专项不在执行范围。回退按[设计](design.md#Migration-Plan)与前批保护一起核查。

## Handoff

按[提案](proposal.md)、[设计](design.md)、[用例](tests.md)、计划和[任务](tasks.md)交接。两项结构检查通过后交两位审查者。开发任务和验证资产随实现提交，集成项保持未勾。交接干净完整 SHA，独立测试者把逐例证据同时交主执行者和两位审查者。按规则由原提出者复核，有效高危闭环后另交全新 R2。仅记录提交须核对实际差异。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DBND-S01 | R1 Spec/QA binding_spec | major | pre-code DBND-v1 | 首条选项遭拒后另一作用域默认值可能变成可派发文本。节点先校验原描述后才剥默认 | pre-code DBND-v3 | closed | binding_spec 确认 v2 普通发言及配置已覆盖，v3 补齐外部同绑定双向重试、零误发、预检和补偿 |
| DBND-S02 | R1 Spec/QA binding_spec | major | pre-code DBND-v1 | 声明型打开先保存模型候选、后读协商反证，句柄与目标冲突。投影前统一读取 | pre-code DBND-v2 | closed | binding_spec 核实 DBND-004/008 创建与恢复读取一次，三处快照及订阅、真实观测、未知和空候选对照齐备 |
| DBND-S03 | R1 Spec/QA binding_spec | minor | pre-code DBND-v1 | 共用退出检查遗漏 Codex 身份来源。两轨分别提供启动身份并保守核对 | pre-code DBND-v2 | closed | binding_spec 已核 DBND-011 含 DCR-007 的 7 进程 31 帧、008 的 5 进程 69 帧和身份缺失反例 |
| DBND-T01 | R1 Tech/Sec binding_tech | major | pre-code DBND-v1 | 过滤首项可能扩大错作用域入口并绕过驱动复核。同 S01，分离准入与投影 | pre-code DBND-v3 | closed | binding_tech 复核 v3 目标校验前保留外部键值，DBND-007 忙闲、认领、健康默认及登记失败对照完整 |
| DBND-T02 | R1 Tech/Sec binding_tech | major | pre-code DBND-v1 | 换代后旧句柄和缺失目标冷态同时为否，可能误收窄。活跃请求按租约身份核实当前索引 | pre-code DBND-v2 | closed | binding_tech 核实完整目标和租约指针，DBND-007 双连接屏障、同号重绑及未换代阳性对照能检出原误判 |
| DBND-T03 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S04、tester binding_tester DBND-Q01 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `session_hub.rs:3570,3638`、`denial.rs:61`、`input.rs:197` 卸载恢复或事件失败断连后用过滤投影决定首项作用域。错作用域默认值可能被当作纯文本接受，反向合法键又被误拒。跨卸载保留原描述并按新绑定复核 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 原拒绝后卸载两序、失败事件、直接关闭及普通与外部交叉通过，错误作用域零恢复与派发。健康重绑另见 Q08 |
| DBND-T04 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S05、tester binding_tester DBND-Q03 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `effective.rs:149`、`binding.rs:106`、`session.rs:110` 整项选项明确拒绝后仍发布描述并派发。按两种作用域限制受检入口，保留单键的局部性 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 整项否定后三处描述清空，配置、普通及已借结构化入口零派发。单键隔离、四项开关分别复核通过 |
| DBND-T05 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S07、tester binding_tester DBND-Q04 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `binding.rs:34`、`session.rs:133,178` 模型和结构化入口在未知后获得显式肯定，句柄仍按旧值拒绝。统一读取绑定并核验真实入口 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 完成确认后原句柄可调用。真实入口缺失、明确否定和临时错误重试对照通过。确认中读写另见 S11 |
| DBND-T06 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S08、tester binding_tester DBND-Q02 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `session_hub.rs:3205`、`denial.rs:17`、`factory.rs:121` 冷态源分叉的旧拒绝借换代后的空记录误改摘要。执行体发布时核实发起记录和明确拒绝 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 冷态已派发的旧拒绝在换代和同号替换后不再改摘要，同代正确收窄。热态未派发另见 T08 |
| DBND-T07 | R1 Tech/Sec binding_tech（minor）、tester binding_tester DBND-Q05（major）、Spec/QA binding_spec 确认 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `input.rs:132`、`denial.rs:102` 冷态强度拒绝只关闭开关，残留旧候选。与活跃输入共用投影 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 强度开关和候选一起关闭，一次协商，零恢复和发言，兄弟保留候选 |
| DBND-S06 | R1 Spec/QA binding_spec | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `factory/tests/denials.rs:58` 等入库测试忽略读取器，只对派发次数设防。补实际读取、授权、超限及拒绝后重试，核实多键和临时错误 | 07721ed113bf67bcadcefcb3db1a16c17ca1fde2 | closed | `88c63069` 已核实际读取和跨入口零增量。`07721ed1` 原提出者核实逐笔实参、取消后换值、六种等次数差异及独立实收均通过 |
| DBND-S09 | R1 Spec/QA binding_spec | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `factory/effective.rs:141,167` 固定恢复能力遇到实际反证，确认返回否但句柄和租约仍报告支持。记录反证并统一读口 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 固定恢复遇反证后确认与三处投影一致，撤销反证仍拒绝，换代后允许健康恢复 |
| DBND-S10 | R1 Spec/QA binding_spec、Tech/Sec binding_tech 确认 | minor | 规划调整 50702FF9 | 初验汇总误将失败事件反序列为已失败。限定为卸载两序与失败事件后会话首项，通道关闭及失败反序单列待补测 | 88c63069199f99d17ede88f77673a2d0a9ea436e | closed | 两位确认初验已限定为卸载两序和失败事件后会话首项，新增两组覆盖单列于回修复验 |
| DBND-T08 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S12、tester binding_tester DBND-Q06 | major | 88c63069199f99d17ede88f77673a2d0a9ea436e | `factory.rs:409–450` 热态协商明确拒绝时未带回核验，节点仍显示支持。确认与分叉共用同一源租约 | 07721ed113bf67bcadcefcb3db1a16c17ca1fde2 | closed | 原三方核实 `tester-R1-retest2-replay-node.txt`，两种拒绝各一次协商、零分叉与恢复，四处读口和订阅同步，临时失败与换代对照通过 |
| DBND-S11 | R1 Spec/QA binding_spec、tester binding_tester DBND-Q07、Tech/Sec binding_tech 确认 | major | 88c63069199f99d17ede88f77673a2d0a9ea436e | `effective.rs:157–182` 在反证和入口核验前发布肯定，模型设置已经下行。合并请求先核验再发布 | 07721ed113bf67bcadcefcb3db1a16c17ca1fde2 | closed | 原提出者核实 `tester-R1-retest2-replay-lib.txt`，创建与恢复各一次协商，核验中未知、零设置，回调与另一线程均未见过早肯定 |
| DBND-Q08 | R1 tester binding_tester、两位原审查者确认 | major | 88c63069199f99d17ede88f77673a2d0a9ea436e | `session_hub/input.rs:200–211` 健康卸载与健康重绑再卸载后按旧描述剥默认。保留原始值至新握手，先校验再认领、写历史和派发 | 07721ed113bf67bcadcefcb3db1a16c17ca1fde2 | closed | 独立重放带附件 36 组、无附件 48 组及入库 96 组均通过。两名审查者确认原条件关闭，插入目录查询另记 S14 |
| DBND-T09 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S13、tester binding_tester DBND-Q09 | major | 07721ed113bf67bcadcefcb3db1a16c17ca1fde2 | `factory/effective.rs:161–177` 首个确认取消或临时失败，旧槽等待者在明确拒绝后再次协商。实际接手时及驱动调用前核实原记录与明确否定 | 3c2cd3c163b8b4deb9ba75f3f8da712a6fb80f5a | closed | 接替三方复核两版原样本，6/10 不符降至 0/10，另有回调换代 2 组通过。见 `tester-next-R1-replay3-3c2c-s13.txt` 及 `*-interval-lib.txt` |
| DBND-S14 | R1 Spec/QA binding_spec、tester binding_tester DBND-Q10、Tech/Sec binding_tech 确认 | major | 07721ed113bf67bcadcefcb3db1a16c17ca1fde2 | `session_hub.rs:1683–1705`、`input.rs:121–184`、`denial.rs:54–76` 冷态目录查询覆盖或绕开原描述。目录仅供本次校验，原始首项同时约束两种作用域 | 3c2cd3c163b8b4deb9ba75f3f8da712a6fb80f5a | closed | 接替三方核实旧版 68/128 不符，本版 0/128。另有间隔卸载 58 组及完整列表对照通过。见 `tester-next-R1-replay3-3c2c-s14.txt` 及 `*-interval-node.txt` |
| DBND-Q11 | R1 tester binding_tester、Spec/QA binding_spec DBND-S15（原测试报告关联） | major | 3c2cd3c163b8b4deb9ba75f3f8da712a6fb80f5a | `session_hub/input.rs:210–236,292–336` 与 `session_hub.rs:1524–1544` 在冷态预检后未按新握手复查强度或审查。须在认领、准入和实发前核验已接纳的投影 | a49ece5d86b7772c09ff8cead9636ca06e9fe4fa | closed | `tester-R1-retest3-s15-checked.txt`、`tester-R1-retest3-s15-adjacent.txt` 与接替测试者 `tester-next-R1-replay3-3c2c-s15.txt` 均实证 44/100 组不符。同轮三位接替者在 a49ece5d 核实 Q11/S15 原 100 组全符，44 处偏差归零，本项关闭。新触发条件另列 |
| DBND-Q12 | R1 Tech/Sec binding_tech_next DBND-T11、tester binding_test_next | major | 3c2cd3c163b8b4deb9ba75f3f8da712a6fb80f5a | `session_hub/input.rs:232–237,292–336` 冷态仅带附件时检查早于握手，声明型受检入口拒绝前已认领附件、写入历史，外部新登记补偿还会删除附件记录。应在取得当前绑定后用已有证据检查 | a49ece5d86b7772c09ff8cead9636ca06e9fe4fa | closed | `tester-next-R1-replay3-additional.txt`，同一错误码下对比有无回合键、调用次数、历史和附件引用。同轮三位接替者在 a49ece5d 核实 Q12/T11 原 80 组全部符合，40 组拒绝均保持临时归属，本项关闭。新触发条件另列 |
| DBND-T10 | R1 Tech/Sec binding_tech_next、tester binding_test_next DBND-Q13 | major | 3c2cd3c163b8b4deb9ba75f3f8da712a6fb80f5a | `factory/effective.rs:309–314`、`session_config.rs:186–192` 按首项通过校验后又用任意同名默认值剥离，可能漏交显式非默认设置。创建和权限延迟交付须使用首项 | a49ece5d86b7772c09ff8cead9636ca06e9fe4fa | closed | `tester-next-R1-replay3-additional.txt`，目录和握手均为会话项在前，后续回合项默认值与用户选择相同。同轮三位接替者在 a49ece5d 核实 Q13/T10 原 32 组及重置与恢复 48 组全符，本项关闭。新触发条件另列 |
| DBND-Q14 | R1 tester binding_test_next、Spec/QA binding_spec_next DBND-S16、S17、Tech/Sec binding_tech_next DBND-T12 | major | a49ece5d86b7772c09ff8cead9636ca06e9fe4fa | 换代后旧句柄仍派发却不能发布摘要。input.rs:218–248、session_hub.rs:1524–1534 仅凭展示值或当前索引判断，可能错误认领、排队、占序号或将已拒默认键剥为真实发言。改为用实际受检句柄先核实派发限制 | 54fef1f405af8e32410ef952f2b9783c41d087bd | closed | tester-next-R1-retest4-extra.txt，热态 19/58 不符。54fef1f4 同轮三方复核 58 组全部符合，摘要、序号和换代隔离保持 |
| DBND-Q15 | R1 tester binding_test_next、Tech/Sec binding_tech_next DBND-T13、Spec/QA binding_spec_next DBND-S18 | major | a49ece5d86b7772c09ff8cead9636ca06e9fe4fa | app/sessions.rs:170–184 在执行体核实实时追加能力、活跃回合与目标前已转正附件。由同一执行体按准入主体和实际句柄裁决后认领，已接手的未知结果不重投 | 54fef1f405af8e32410ef952f2b9783c41d087bd | closed | tester-next-R1-retest4-steer.txt，16/20 仅本地拒绝却转正，另 4 组真实送达。54fef1f4 同轮三方复核原 20 组全符，受理后慢写另列 |
| DBND-Q16 | R1 Spec/QA binding_spec_next DBND-S19、tester binding_test_next、Tech/Sec binding_tech_next DBND-T14 | major | 54fef1f405af8e32410ef952f2b9783c41d087bd | session_hub/input.rs:44–64、423 的 5 秒超时丢弃阻塞任务回执。展示库 store.rs:1530–1542、2287–2297、3599–3691 的待处理事务仍可转正未交付的附件。按每批独立资格在提交前原子裁决，保留不可撤销提交的原回执 | 62ad4e35 | closed | tester-next-R1-retest5-writer-{old,new}.txt，两次慢追加新回归，直发及忙时排队为同因既有问题，直发见同前缀 ttl 文件。第六次 writer、trace-checks、cancel 及迟到回执重验。四组超时均可释放，提交后按真实结果处理。S19、T14、Q16 已复核 |
| DBND-Q17 | R1 Tech/Sec binding_tech_next DBND-T15、tester binding_test_next、Spec/QA binding_spec_next DBND-S20 | major | 54fef1f405af8e32410ef952f2b9783c41d087bd | session_hub/input.rs:56 取排队前时间，store.rs:3645、3672 沿用，等待中到期的附件仍整批转正。按实际事务时钟及提交前有效期裁决，不影响旧显式时钟调用 | 62ad4e35 | closed | tester-next-R1-retest5-ttl-{old,new}.txt，跨版既有。3.4 秒阻塞未达认领超时，第二项到期后仍实发。第六次 ttl、trace-checks、cancel 三路逐项重验，整批跨期拒绝，已提交再过期按真实结果交付。T15、S20、Q17 已复核 |

## Verification Results

编码前 `testing/runs/align-driver-binding-capabilities/pre-v1-objects.txt` 六份对象清单 SHA-256 `70805B051FCA26BD1BE02647C26FC21E6D997381645AFD1F80699706F4593A76`。`pre-v1-suite.txt`、`pre-v1-spec.txt` 均通过。独立审查仅针对规划。

同目录 `pre-v2-objects.txt` 清单 SHA-256 `91CBE3529629887C8F673986DF712DF399A208E7D63FDD2EA5A8264E1BF0EB43`。两项结构检查通过。两位 R1 复核后仍阻断 S01/T01，补查外部续聊。

`pre-v3-objects.txt` 清单 SHA-256 `69E0F51D77AF6260F9E6D40405CF0E0460DC73062C4623F47F773499EE5C893C`。两项结构检查通过，两位 R1 核对 S01/T01、直接上下游和四个标签后通过。`base-external-object.txt` 核实隔离副本外部入口与本批基线相同。

`pre-v4-objects.txt` 清单 SHA-256 `FF0EE594152AB41262F85B789E18A9503E4C36F7D19891F27AAF8F70F30FDB81`。相对 v3 仅计划记录对象变更，早期规划未单独提交。两项结构检查通过。R1 → R2 两位全新审查者对 DBND-004/007/008 的原描述、外部入口、建连与换代反证，DBND-011 的逐轨身份、复用和真实存活以及绑定标签的 P0 风险均无新增问题。验收时检查附件释放前的临时状态和零引用，不能单靠释放成功。

隔离基线 `f2f9c01e` 的 `baseline-extra-objects.txt` 补核 7 个实际路径。`base-pv2.txt` 记录 Windows 运行同版两轨夹具及 `driver_model_permission_switch`、`m2_lifecycle_external_backup` 的 `--test-threads=2 dcr_007 dcr_008 acp_057 sess_016_external_sessions`，命中 5 加 1 项，均通过。旧版缺少身份反例。

正式开发基线 `f2f9c01e7c6ce982614270a5b644607b4ded0ac2`，Windows x64。`testing/runs/align-driver-binding-capabilities/baseline-objects.txt` 记录命令和 19 个关键路径对象。`baseline-factory.txt` 工厂 32 项、`baseline-display.txt` 错误分类和授权相关 9 项均通过，实际命中名称与 `893c7b2d` 逐项一致。`baseline-compatibility.txt` 全仓 Rust 代码只有裸实例方法声明和实现两处。现有用例通过不覆盖下文需补的反例。

开发前只读基线 `893c7b2d` 见 `testing/runs/backend-baseline/batch5-893c7b2d*.txt`。Windows x64 工厂 32 项、协议错误及授权相关 9 项通过。裸实例仅见 trait 声明和实现。受测前再核对文件哈希及实际变更。`2eee308f` 的 `SESS-016` 停机检查曾在模拟外部调用错误分支报告残留，见 `testing/runs/centralize-native-driver-codecs/tester-R1-retest-pv2-node.txt` 与 `tester-R1-retest-retry-codes.txt`。原记录缺创建身份，原因未定，不按重跑成功销项。

`testing/runs/backend-baseline/batch5-a325ab77-hashes.txt` 逐个比较工厂、绑定、协议错误、外部授权及节点测试支持等 12 份 Git 对象，均与首轮基线相同。`893c7b2d..a325ab77` 的变化涉及审批、Codex 信封分类与直接回归，完整联调仍按最终受测提交复测。

`a325ab77` 的 `testing/runs/centralize-native-driver-codecs/tester-R1-retest2-pv2-node.txt` 再次记录 `SESS-016` 在模拟外部调用错误后超时。事后进程号已经消失，仍缺采样时身份。`tester-R1-retest2-retry-codes.txt` 记录单例、原参数整组复跑通过，完整工程也通过。保留两个旧版的首次证据。另有 `ACP-022` 短超时与 `ACP-025_4a` 停机的首次波动，按原阈值和停机返回复测，驱动整体定位归第 6 批。

### 开发自测与差异

Windows x64 从本地规划提交 `8236ee353969ef589612147bccb98d7e54ea85cf` 开发。下列短文件名均在 `testing/runs/align-driver-binding-capabilities/`。检查结果仅代表开发自测，逐例独立结论另记。

- WP1、WP2 在隔离基线 `f2f9c01e` 上替换兼容测试，生产路径未替换。`red-runtime.txt` 的 6 项、`red-node-valid.txt` 的 7 项在业务断言处失败。早期节点夹具准备错误未计入反向验证。运行库此前按打开快照校验，单项拒绝后仍可派发，带附件追加又可能误封整项。节点过滤同名首项及提前剥默认还会改变准入结果。现按发起租约、原始描述和实际请求维度处理，外部登记前校验不丢键值，重绑与换代隔离旧结果。`wp2-lib.txt` 揭示后端直接分叉仍需端口证据，恢复端口路径并由工厂适配器核实活跃租约，`wp2-lib-fixed.txt`、`wp2-verified.txt` 对应 4 项和 8 项均通过。
- `red-model.txt`、`red-observation.txt` 分别记录开发中新增反例。运行期直调缺少建连已有的模型语法校验，非法值可能被驱动当作不支持而封住合法请求。结构化入口消失后直接读观测仍可能显示支持。修正后在派发前复用建连校验，读取结构化支持时核查实际入口。`final-pv1-lib.txt` 协议 89 项、运行库 147 项通过，含原 4 组各 61 次回执交付、结构化借用与先读取、模型和两种作用域选项限值。`verified-pv1-privacy.txt` 接口隐私 2 项通过。
- WP3 `red-pid.txt` 在隔离基线的两条旧检查上以测试进程自身和合成的先前创建时间复现同号误报。历史超时当时没有身份，仍无法据此归因。保留纯编号日志，Windows 另取 UTC 创建时间并核对系统快照。`wp3-reap.txt` 命中 15 加 7 项，挂起时受管登记与进程表都能检出活进程，停机后排空。`ACP-057` 挂起组原异步任务收到通道关闭时会 panic 并被忽略，现等待真实 `initialize` 并核实停机关闭通道。`SESS-016` 三个失败阶段累计身份分别为 5、7、9，恢复健康后 10。加入对应次数断言后 `final-pv2-node.txt` 6、46、11 项通过，5 项忽略。`verified-pv2-lib.txt` 节点 270 项通过。`DAEM-012` 忽略的发布构建专项归第 6 批。
- WP4 `wp3-reap.txt` 两轨原生回执分别 7 次启动 31 帧、5 次启动 69 帧，逐次有身份。四组恢复各检出五种报文改动。错误分类、协议兼容短标签、运行库提示及受控浏览器投影已有明确分工，保留既有实现。增加回环端口、长路径、查询和片段的授权、历史与落库对照。`verified-pv3-node.txt` 的 64、13、7、9、25 项通过，6 项忽略。`verified-pv3-platform.txt` 监督 6 项通过、1 项忽略。`verified-pv4-*` 两套默认特性组合下共 8 个外部检查和 6 次实际运行，两个示例及 43 项静态门禁均通过。裸实例旧接口仅用于隔离兼容验证。
- 首轮 `dev-pv3-node.txt` 有 3 个 ACP 一致性用例建连时返回 `InternalUnavailable`。`dev-pv3-overlap.txt` 记录另一轮开发构建在本组运行中重写了同目录的两个夹具，缺少当时的原生错误，不能确定唯一原因。程序稳定后哈希不变，`pv3-conformance-frozen.txt` 和原参数完整 PV3 均 13 项通过。受管运行期间不得在同一目标目录重建这些夹具。
- PV5 `verified-codes.txt`、`verified-pv5-*.txt` 记录结构、构建及 Windows 工程命令。单变更 12 项与全仓结构检查通过。`npm run build:rust`、`npm run check:rust` 均成功，工作区格式、严格静态检查、全特性测试与文档测试共输出 89 份测试结果，重复运行一并计入为 1929 次通过、40 次忽略。协议 TypeScript 类型、JSON Schema 及合法和非法样本均实际执行。`npm run check:web` 静态检查、26 个文件的 206 项单测、构建、Chromium 57 项及 WebKit 57 项均通过。
- 供应链 `cargo deny --all-features --locked check` 自动拉取公告时连接被重置，常规重试与临时 HTTP/1.1 重试均未完成刷新。`deny-upstream.txt`、`deny-comparison.txt`、`deny-fetch.txt` 和 `deny-db-verified.txt` 记录从 RustSec 公开主线单独拉取 `e38d1f9528843c0beafa140dfd9f646e74728dec`，文件树 `a8b0e2bb2f16b4ba26e01be85dc65d5298933d1b` 与上游一致，`git fsck --full` 通过，快照干净。与前批相比涉及的 5 个包均不在锁文件。临时配置仅指定已验证库的位置，按仓库原策略运行 `cargo deny --all-features --locked --offline --config target/dbnd-advisories-e38d1f95/deny.toml check`，公告、禁用依赖、许可证、来源均通过，见 `pv5-supply.txt`、`pv5-deny-e38d1f95.txt`。该结果限于指定快照，标准命令联网刷新仍失败。
- 本批按单元回退运行库、接口、节点、平台测试支持、消费者、验收资产及说明。保留前四批路由、回执、编解码与脱敏约束。无新增包、锁文件、厂商配置、线上协议或存储迁移。Linux、macOS 无原生执行环境，均 `not-run`。真实厂商及冻结专项未执行。

### 集成 R1 初验

独立测试者 `binding_tester` 在干净受测提交 `ea64ddb983e3ba6df001943c29d59000dd0891ba` 核对 `f2f9c01e` 基线，`binding_spec`、`binding_tech` 对 39 份差异文件、直接消费者和同版逐例证据独立审查，两视角均阻断。下表引用 `testing/runs/align-driver-binding-capabilities/tester-R1-summary.md`、`tester-R1-issues.md` 与 `tester-R1-codes.txt`。Windows 6 项通过、6 项失败。Linux、macOS 各 12 项 `not-run`，本机无对应原生执行环境。保留七类问题的全部原提出者，同根问题合并复核，等级不同取较高者。

| Case ID | Windows | Linux | macOS | 证据与限制 |
| --- | --- | --- | --- | --- |
| DBND-001 | failed | not-run | not-run | 旧工厂、固定和协商入口原有断言通过，补测整项选项拒绝及未知后肯定失败 |
| DBND-002 | passed | not-run | not-run | 创建和恢复各核越权、超限、成功读取、首次拒绝，三个入口重试零新增读取及派发。入库缺口另记 S06 |
| DBND-003 | failed | not-run | not-run | 结构化内容旧视图与块序通过，未知后肯定与实际入口不一致 |
| DBND-004 | failed | not-run | not-run | 声明式打开及单键通过。整项拒绝留下四条描述，模型显式肯定后仍零派发 |
| DBND-005 | passed | not-run | not-run | 组合、非空回执、越界、双会话键、参数、权限、临时错误与取消重试通过 |
| DBND-006 | failed | not-run | not-run | 原记录、同号重绑、换代与 1024 项闲置上限通过。冷态分叉换代后旧拒绝误改摘要 |
| DBND-007 | failed | not-run | not-run | 热态交叉重试、队列、附件、补偿及追加屏障通过。卸载两序、失败事件后会话首键、分叉旧拒绝与强度候选失败。失败事件反序与通道直接关闭待补测 |
| DBND-008 | failed | not-run | not-run | 模型三组、重置、部分成功及恢复失败通过。冷态原描述丢失。回执补测首次超时另记 |
| DBND-009 | passed | not-run | not-run | 12 包、8 个外部检查、6 次执行及两组各 6 个反例，别名、关闭去重和两个示例均通过 |
| DBND-010 | passed | not-run | not-run | ACP 7 次启动 31 帧、Codex 5 次启动 69 帧，四组恢复各拒绝 5 种改动。一致性 13 项通过 |
| DBND-011 | passed | not-run | not-run | 47 条采样逐次核实身份，含累计样本。复用、缺失、枚举失败及真实活进程对照通过。旧版两次超时无身份，原因不明 |
| DBND-012 | passed | not-run | not-run | 结构化分类、兼容标签、两轨错误、链接权限、历史与落库脱敏通过。未对厂商完成授权 |

`tester-R1-base-lib.txt`、`tester-R1-base-node.txt` 两组各 10 项，旧版各 9 项命中反例。`tester-R1-edge-*`、`tester-R1-cold-*` 另证同名键卸载与断连属于新增回归。主执行者从同一提交另取隔离副本，`r1-red-archive.txt`、`r1-red-current.txt` 核对 21 份对象和仅四份测试改动。`r1-red-runtime-extended.txt` 4 项、`r1-red-node-extended.txt` 5 项及 `r1-red-contradiction.txt` 1 项在预期业务断言失败。其中布尔项循环首次在审批处失败，其他三项须分别验证。

首次沙箱受限和 npm 包装解析错误分列。按 Windows 所有者脚本及直接 `npm.cmd` 重跑后 PV1 协议 89、运行库 147、隐私 2，PV2 节点 270、集成 63，PV3 节点 118、平台监督 6 项均通过。回执补录 `tester-R1-win-pv2-dcr-detail.txt` 中 DCR-004、005 各两条超过命令等待期限，同时有 Git 工作树采集取消或超时。四条单跑、原参数 9 项及完整 PV2 均通过，不据重跑推断首次原因。保留原阈值继续观察。工程全量 89 份 Rust 结果合计 1929 次通过、40 次忽略，辅助 14、前端单测 206、双内核各 57 项通过。供应链标准联网刷新失败，同日 `e38d1f95` 公告快照独立核验及原策略离线四项通过。真实厂商、冻结专项及 Release 性能专项未运行。

R1 修复沿用 WP1、WP2，WP1 加入 `crates/harness-runtime/src/harness_adapter/spi.rs` 的分叉回执默认适配。按[修复取舍](design.md#卸载断连与冷态分叉)和独立补测原地更新，两项结构检查与原审查者增量复核后实施。复验覆盖 PV1 至 PV5，先由原提出者逐项复核，再依规则交全新 R2。

两位原审查者 `binding_spec`、`binding_tech` 对 `r1-fix-pre-objects.txt`（SHA-256 `50702FF90946AB43745CC9FA71A31B06B072A3292EEBD51D82211AA063806B60`）对应的取舍、用例和修复范围完成 R1 增量复核，结论均为可实施。两项结构检查和 `git diff --check` 通过。测试者随后按审查建议限定协商次数的适用条件，`tests.md` 对象为 `9ba34683fc059ff3ec1897603e2d8b204e55d517`。集成问题仍须通过受测提交复核。

### 集成 R1 回修与开发验证

本次回修以 `ea64ddb9` 为起点。T04、T05、S09 将明确否定、未知后的协商结果和真实结构化入口统一到当前绑定。原始描述仍参与校验，单键与整组分开处理。S06 用真正交给驱动的读取器分别计数，四次尝试后跨四入口重试均未再读取或下行。组合失败、权限、参数、临时错误与取消各自复验。T03 只在节点内存快照保留原描述，先挡下错作用域和值，合法请求恢复后按新握手再核对。T06 使用派发租约的弱引用核实当前记录，过期、驱逐和同号替换均不写回。T07 同时收窄强度开关及会话候选。原公开分叉调用仍可使用，协议、数据库、厂商请求格式和依赖不变。回退以本次提交的生产代码与直接回归为一组，保留初验失败记录。

Windows 日志在 `testing/runs/align-driver-binding-capabilities/`。`r1-fix-node-2.txt` 首次补测路径解析失败。`r1-fix-node-3.txt` 至 `5` 先定位成功终态标识误写，再确认重订阅补发了旧 `t0:error`。修正测试后先匹配新用户消息，再要求随后第一个终态为 `:turn_end`。`r1-fix-node-7.txt` 九项通过，含卸载、忙闲失败和通道关闭、同号恢复、选项反序与删除、外部发言、临时附件零引用、队列和分叉换代。未改终态规则及超时。

`r1fix-codes.txt` 首次静态检查指出两条测试断言缺少说明。首次 PV1 有一条旧测试将建连记录丢弃并返回空租约，因去掉重复观测而读到 `Unknown`。保留原断言，按正常路径安装该记录，补充同号结构化重绑和整项肯定后单键拒绝。`r1recheck-codes.txt` 按原命令复跑格式、严格 Clippy 和 PV1 全通过。协议 89、运行库 157、隐私 2 项通过。PV2 节点库 270、集成 72 项通过，5 项忽略。PV3 集成 118、平台监督 6 项通过，分别忽略 6 和 1 项。PV4 外部构建 8 组、执行 6 次、两示例和三组静态门禁 43 项通过。

PV5 两项结构检查、完整构建、`npm run check:rust` 和 `npm run check:web` 通过。Rust 89 份结果合计 1,958 次通过、40 次忽略，含重复执行。辅助 14、单测 206、Chromium 与 WebKit 各 57 项通过。标准 `cargo deny` 刷新连接被重置，独立查上游也未连通。`r1fix-db.txt` 复核同日取回的 `e38d1f95` 快照与树对象、干净状态、完整性和仅调整公告目录的策略，`r1fix-deny-offline.txt` 四项通过。未确认该时点上游有无更新。Linux、macOS 原生验收未执行。真实厂商、冻结专项和 Release 专项未执行。待原轮独立复核，5.1 保持未勾选。

### 集成 R1 第一次回修复验

`binding_tester` 在干净提交 `88c63069199f99d17ede88f77673a2d0a9ea436e` 独立重跑 PV1 至 PV5。Windows 6 项通过、6 项失败，独立结论 `failed`。依据 `testing/runs/align-driver-binding-capabilities/` 内 `tester-R1-retest-summary.md`、`tester-R1-retest-issues.md`、`tester-R1-retest-codes.txt` 及 `tester-R1-retest-end.txt`。Linux、macOS 缺少原生执行环境，均未验收。下表仅适用于本次复验。

| Case ID | Windows | Linux | macOS | 证据与限制 |
| --- | --- | --- | --- | --- |
| DBND-001 | failed | not-run | not-run | 旧工厂、声明、缺入口、四项开关、固定恢复反证通过。热态分叉确认与模型反证时序失败 |
| DBND-002 | passed | not-run | not-run | 创建和恢复各四次受控打开、读取与目标调用，越权、超限、正常及明确拒绝后四入口零新增读取。普通文本只新增一次调用 |
| DBND-003 | passed | not-run | not-run | 结构化实入口、块序、增量、旧视图、同号重绑、未知后的确认及临时重试均通过。并发确认期间的入口可见性另补 |
| DBND-004 | failed | not-run | not-run | 整项选项与单键、同名两序、模型打开和恢复观测通过。协商后反证核实前已下行一次模型配置 |
| DBND-005 | failed | not-run | not-run | 回执与独立实收均正确，双键、组合及重试完整入参缺长期入库断言，S06 未关闭 |
| DBND-006 | failed | not-run | not-run | 目录隔离、匿名、过期打开、换代、闲置上限及旧冷态拒绝通过。热态协商拒绝未传回节点，未核实的模型肯定提前可见 |
| DBND-007 | failed | not-run | not-run | 卸载、两类断连、忙闲、交叉入口、队列、补偿、冷态强度与分叉原条件通过。热态分叉确认与健康重绑首次请求失败 |
| DBND-008 | failed | not-run | not-run | 配置、部分成功、恢复、重置及 DCR-004 至 006 通过。无待用拒绝描述时，回合选项按旧描述剥默认或在拒绝前已写历史 |
| DBND-009 | passed | not-run | not-run | 12 包、注册冲突、别名、静态正反例、取消和关闭、外部消费者与示例通过 |
| DBND-010 | passed | not-run | not-run | ACP 7 次启动 31 帧、Codex 5 次启动 69 帧，均回收。四组恢复各识别 5 种改动，13 项一致性通过 |
| DBND-011 | passed | not-run | not-run | 47 条进程身份采样均匹配，覆盖复用、缺失、存活及退出。历史两次超时仍无当时身份 |
| DBND-012 | passed | not-run | not-run | 错误分类、授权链接边界、接口隐私、两轨历史与落库脱敏通过，浏览器打开用受控替身 |

原 Q01 至 Q05 的触发条件均已通过。Q06 两种明确拒绝各自只协商一次且没有底层分叉，节点四个读口仍为真。Q07 两个并发确认最终为否，创建和恢复期间均已派发一次设置。Q08 在健康直接卸载或健康重绑再卸载时出现，带附件的 36 组中失败 16 组，纯正文的 48 组中失败 24 组。旧默认值误发，非默认值虽拒绝却已写入用户消息并认领附件，只切换默认值的请求发生相反的覆写。旧拒绝后直接恢复的对照通过。

旧测试陪套首次编译缺字段，补齐同版陪套后，原反例在当前生产对象上运行库和节点各 6 项通过。新增反例首次误用旧测试产物，零命中记 `not-run`，分离构建目录后逐项命中。主执行者另在原提交隔离副本用 `r1-recheck-red-archive.txt` 与 `r1-recheck-red-barrier-objects.txt` 核验 34 份对象，仅五份测试有差异。`r1-recheck-red-runtime-complete.txt` 中组合、重试与单项三组通过，反证回调中读到肯定而失败。`r1-recheck-red-node-barrier.txt` 中热态分叉与健康恢复首条请求均命中预期失败，换代及临时错误对照通过。

独立 PV1 协议 89、运行库 157、隐私 2，PV2 节点库 270、集成 72，PV3 集成 118、平台 6，PV4 外部检查 8 组、实际运行 6 次、两示例及静态 43 项均通过。原时限下的回执复测通过，保留首次超时记录。PV5 结构、构建、全量 Rust 89 份结果含重复执行共 1,958 次通过、40 次忽略。前端辅助 14、单测 206、Chromium 和 WebKit 各 57 项通过。标准公告更新连接超时 300 秒，退出 1。独立核对同日 `e38d1f95` 的 1,630 份公告、树及完整性，原策略离线四项通过，未确认执行时上游最新状态。真实厂商、冻结与 Release 专项未执行。

`binding_tech` 和 `binding_spec` 核对同版最终逐项证据、修复影响及两组各 16 份生产与构建对象后均 `blocked`。原触发条件由各提出者按上表关闭，依据 `tester-R1-retest-prior-lib-repeat.txt`、`tester-R1-retest-prior-node.txt`、`tester-R1-retest-pv1-details.txt`、`tester-R1-retest-pv2-details.txt` 和同版摘要。退出完整组 66 项通过、5 项忽略，明细 22 项通过。保留 S06 与新增三项，第二次回修沿用 WP1、WP2 和 WP4，按[协商与分叉](design.md#协商结果的发布时点与分叉确认)及[首条输入校验](design.md#自动恢复首条输入的选项校验)修复。仍属集成 R1，复核后再进入独立 R2。

原两位审查者增量复核 `r1fix2-pre-objects.txt`，六份对象清单 SHA-256 `4C5E8304D63FB724D0FE6E29866CFFBF9577D86FE3921C5EBCB1D31F246F36F7`。`r1fix2-pre-suite.txt`、`r1fix2-pre-spec.txt`、`git diff --check` 通过，四项取舍与补测可实施。该复核限于设计、用例及记录，四项问题等受测提交复验后再决定是否关闭。

### 集成 R1 第二次回修开发验证

从 `88c63069` 隔离导出生产树，`r1fix2-red-manifest.txt` 核对 32 份原对象并仅替换或新增七份测试。`r1fix2-red-runtime.txt` 命中 8 项，5 项通过、3 项失败。旧版会在反证核验中提前发布肯定、记录被替换后仍返回肯定、协商拒绝后缺源核验。`r1fix2-red-node.txt` 命中 4 项，换代及临时错误对照通过，热态拒绝未同步、健康重绑首项误发、错误作用域被强度确认抢先处理三项失败。两组均退出 101。对照的七份测试与本次开发提交逐项核对。

- WP1 合并请求核实当前记录、反证与真实入口后才发布，缓存肯定仍须有入口。分叉在首次确认前取得源租约，明确拒绝沿用同一份记录，临时失败、超时、取消与换代不收窄新记录。创建和恢复各自逐笔核对组合、原值重试、取消后换值和结构化增量。参数比较器检出六组同次数的实参差异。同步后端与节点端口注释，签名未变。
- WP2 有无历史拒绝均在恢复前校验原描述，合法键保留到当前握手确认后再剥默认。三种卸载历史、四种握手、两入口、有无附件与两个值共 96 组，核对临时状态、引用数、历史及真实下行。另验强度预检、缺少原描述时的冷态查询、原句柄重用、分叉四个读口与两类订阅。未改变协议、存储、权限或依赖。
- `r1fix2-codes.txt` 初次格式通过，严格静态检查发现一处相近变量名与三个过长函数。拆分预检和测试断言后，隔离检查另报一处尾部语句格式，按要求修正。`r1fix2-final-codes.txt` 以最终代码重跑工作区格式、严格 Clippy、PV1 和 PV2 均通过。协议 89、运行库 163、隐私 2、节点库 270 及集成 76 项通过，5 项忽略。`r1fix2-final-all-features-runtime.txt` 全特性运行库 163 项通过。PV3 节点 118 与平台 6 项通过，各忽略 6 与 1 项。PV4 外部消费者检查 8 组、执行 6 次、两示例和静态 43 项通过。
- PV5 结构、构建、`npm run check:rust` 和 `npm run check:web` 通过。`r1fix2-development-totals.txt` 汇总 89 份 Rust 报告，含重复执行共 1,973 次通过、40 次忽略。参数比较器反例在该命令的第二次工作区测试中命中，补入后已另跑上述最终单测和静态检查。辅助 14、前端单测 206、Chromium 与 WebKit 各 57 项通过。`r1fix2-tested-objects.txt` 记录涉及的 14 份实现、测试与指南对象。
- 标准 `cargo deny --all-features --locked check` 拉取公告时连接重置，单进程 HTTP/1.1 及同一上游补 `.git` 后缀的两次重试分别重置、连接失败。独立 `git ls-remote` 于 2026-12-15 11:26 至 11:27（上海时间）核实上游 `e38d1f9528843c0beafa140dfd9f646e74728dec` 与原快照一致。`r1fix2-db-upstream.txt`、`r1fix2-db.txt` 和 `r1fix2-deny-offline.txt` 核实 1,630 份公告、树、干净状态、完整性、原策略仅指定快照目录，离线四项通过。结论限于核实时点，联网刷新仍失败。

### 集成 R1 第二次回修复验

`binding_tester` 独立验收干净提交 `07721ed113bf67bcadcefcb3db1a16c17ca1fde2`。Windows 8 项通过、4 项失败，结论 `failed`。详见 `testing/runs/align-driver-binding-capabilities/` 中 `tester-R1-retest2-summary.md`、`tester-R1-retest2-issues.md`、`tester-R1-retest2-codes.txt` 和 `tester-R1-retest2-end.txt`。两份摘要的 SHA-256 前缀分别为 `F3F9803DB872D881`、`A7A3342D726EDA4E`。

| Case ID | Windows | Linux | macOS | 证据与限制 |
| --- | --- | --- | --- | --- |
| DBND-001 | failed | not-run | not-run | 固定恢复反证、旧工厂、缺入口、未知及单人取消通过。Q09 等待者在明确否定后重新协商 |
| DBND-002 | passed | not-run | not-run | 强度和图片分别收窄。四次实发、读取与打开，拒绝后四入口零增量，纯文本仍可用 |
| DBND-003 | passed | not-run | not-run | 结构化入口与有序增量、撤去入口和同号替换通过。后置核验期间回调和独立线程均不能借用 |
| DBND-004 | passed | not-run | not-run | 两种打开、同名首项、单键和整项拒绝、模型候选与权限通过。Q07 反证核实前零模型设置 |
| DBND-005 | passed | not-run | not-run | S06 完整参数比较能检出六种同次数差异。组合、临时错误、取消后换值与部分回执通过 |
| DBND-006 | failed | not-run | not-run | 目录、目标、容量、换代及分叉归属通过。Q09 取消或临时失败后旧槽等待者多探测一次 |
| DBND-007 | failed | not-run | not-run | 原两序、冷热分叉、强度拒绝及 Q08 通过。Q10 的冷态查询可导致额外恢复、误收和误拒，涉及附件与历史 |
| DBND-008 | failed | not-run | not-run | 原模型、权限、部分成功与恢复重置通过。Q10 的原错作用域键能进入暂存并阻塞后续普通输入或错误下发 |
| DBND-009 | passed | not-run | not-run | 12 包、外部新旧消费者、别名、关闭与生产入口静态反例通过。旧兼容方法两次调用共用一次构造 |
| DBND-010 | passed | not-run | not-run | ACP 7 进程 31 帧、Codex 5 进程 69 帧，四组各检出五类篡改，静默、恢复与共享取消隔离通过 |
| DBND-011 | passed | not-run | not-run | 47 条进程身份观测匹配，累计项去重。挂起与已退出、同号复用和身份不明对照通过，历史超时原因仍未定 |
| DBND-012 | passed | not-run | not-run | 分类、标签、链接拒绝及保留、未知反向请求、存储与诊断脱敏通过。浏览器授权采用受控端口 |

原独立测试重放 6 加 6 项、3 加 6 项全部通过。`tester-R1-retest2-verify-tests.patch` 和 `tester-R1-retest2-verify-manifest.txt` 只在导出的生产树内追加两份测试模块的断言。S13 首次辅助测试编译失败不作产品证据，改用标准库后实际命中。首次有效执行及完整补丁复跑的 138 行观测分别排序后逐行一致，见 `tester-R1-retest2-red-check.txt` 和 `r1fix3-evidence-map.txt`。

| 复现路径 | 不符组数 / 总组数 | 已确认的影响 |
| --- | --- | --- |
| Q09 等待者接手确认 | 6 / 10 | 首位取消或临时失败后再次协商，有时把临时错误返回给等待者 |
| Q10 A 静态权限或无关设置 | 42 / 70 | 12 组误收、6 组误拒，另有各 12 组多协商或多恢复。仅改模型及不改配置对照通过 |
| Q10 B 旧端口强度与分叉 | 16 / 24 | 前一请求已结束，下一条仍按目录的同名顺序处理 |
| Q10 C 空描述预检 | 6 / 24 | 回合选项越界后，旧工厂强度误收或误拒，后续暂存还可发布错误候选 |
| Q10 D 直接更新会话键 | 4 / 10 | 错作用域默认和非默认值都进入暂存。连续两轮普通输入均恢复失败，或在顺序改变后错误设置一次 |

PV1 协议 89、运行库 163、隐私 2、明细 35，PV2 节点库 270、集成 76、明细 55 通过。独立反例使两项范围结论均为 `failed`。PV3 联调 118、监督 6、退出完整组 70 通过。PV4 工作区外 8 组、实际执行 6 次、两个公开示例和 43 项静态检查通过。PV5 结构、构建、Rust 全检、前端及双内核通过。Rust 89 份报告计 1,974 次通过、40 次忽略，含重复执行。辅助 14、前端单测 206、Chromium 和 WebKit 各 57 项通过。19 个进程检查点均无残留。两份离线依赖审计各四项通过，同日快照为 `e38d1f95`。本轮独立测试未执行标准联网刷新，未确认执行时上游变化。真实厂商、冻结变更与 Release 专项未执行。

原审查者 `binding_tech` 和 `binding_spec` 核实同一逐例摘要、退出记录、原始观测及反例补丁，四项风险标签继续适用。两位均返回 `blocked`。T03 至 T07、S04、S05、S07 至 S10 与 Q01 至 Q05 的既有关闭依据仍成立。T08、S11、S12、S06 和 Q06 至 Q08 的原触发条件由提出者确认关闭。新增 T09、S13、Q09 和 S14、Q10 合并按两个根因回修。原轮复核闭环后进入独立 R2。5.1 保持未勾选。

两位原审查者已核实 `r1fix3-pre-objects.txt` 六份对象清单，SHA-256 为 `E9ADF3EE74450142FBD2F9AC8D64EEF6451D6D925C75E81AA945DF627C2095DC`。`r1fix3-pre-suite.txt`、`r1fix3-pre-spec.txt` 及 `git diff --check` 均通过。两人均确认并发接手与冷态查询的增量设计和独立用例可以实施，产品问题保持开放，等待同版复验。

### 集成 R1 第三次回修开发验证

本次以 `07721ed1` 为回退点，生产差异限运行库的 `factory/effective.rs` 及节点 `session_hub.rs`、`session_hub/denial.rs`、`session_hub/input.rs` 四处，新增 89 行、删除 91 行。公开协议、存储、注册、原生命令、权限与依赖未变。复核及回退时一起核对配套夹具、用例和两份指南。独立用例 `tests.md` 对象为 `a6a388e4761e8423210cca7df85a7102a000c1a3`。

- WP1 等待者可能持有被否定替换的旧槽。实际接手和入口回调返回后、发出协商前，先核对原记录身份再读明确否定。失效与已拒绝两类均无第二次协商。首个请求保留取消或原错误。健康等待者共用一次重试。覆盖原 10 组、双等待者 8 组、替换和换代 12 组以及入口回调期间变化 8 组。
- WP2 目录曾在冷态覆盖已有握手，还可绕过会话键的原首项。改为在当前请求内使用查询结果。原描述足以拒绝时不唤醒、不暂存。仅接纳新握手后才写入整份能力。`bindings/catalog.rs` 覆盖原 A 至 D 共 128 组，另核外部入口目录拒绝、再次卸载、审查恢复失败、空描述合法输入、隐藏与缺失描述、待确认权限、候选越界和重绑。直接更新同名键后逐次核对完整列表、两条普通消息和实际配置补丁。
- 隔离副本最初 612 份对象与旧提交相符。`r1fix3-both-final-manifest.txt` 核对 607 份未替换对象及 7 份最终测试文件，清单 SHA-256 `7992992C473CE78A6100DB8DD51C3A25AB6C15E6A5C6C414D1958A56614B5B0A`。`r1fix3-red-runtime-final.txt` 命中 4 项，3 项失败、1 项通过。`r1fix3-red-node-final.txt` 命中 9 项，8 项失败、1 项通过。`r1fix3-target-runtime-final.txt` 和 `r1fix3-target-node-final.txt` 同用例修复后全部通过。运行库首轮测试静态检查提示的断言写法等已修正。
- Windows 的 `r1fix3-codes.txt` 记录 18 条命令均退出 0。格式、全工作区全特性严格 Clippy 通过。PV1 协议 89、运行库 167、隐私 2 项通过。PV2 节点库 270 项通过，含旧端口成功唤醒和审查对照。节点集成 85 项通过、5 项忽略。PV3 两轨 118 项通过、6 项忽略，平台监督 6 项通过、1 项忽略。PV4 工作区外 8 组、实际执行 6 次，两个示例及 43 项静态测试通过。
- PV5 结构、构建与全检通过。Rust 89 份报告含重复执行共 1,991 次通过、40 次忽略。辅助 14、单测 206、Chromium 与 WebKit 各 57 项通过。标准 `cargo deny --all-features --locked check` 与原策略指定独立快照目录的离线检查均四项通过。`r1fix3-db-standard.txt`、`r1fix3-db.txt` 所见均为 `e38d1f95`，1,630 份公告，树相同，离线快照完整性通过。另一次 `git ls-remote` 独立查询上游超时，无法据此确认执行时上游版本。
- Linux、macOS 原生执行缺环境。真实厂商、冻结变更和 Release 专项未运行。以上为开发结果，T09、S13、Q09 及 S14、Q10 仍待原提出者核实，5.1 保持未勾选。

### 集成 R1 第三次回修复验与接替

受测提交 `3c2cd3c163b8b4deb9ba75f3f8da712a6fb80f5a`，Windows x64。原测试者 `binding_tester` 的 `testing/runs/align-driver-binding-capabilities/tester-R1-retest3-summary.md`、`tester-R1-retest3-issues.md`、`tester-R1-retest3-codes.txt` 及原始输出仍在。摘要与问题清单 SHA-256 分别以 `29393549`、`7F567631` 开头，与当时结束记录一致。原结论为 `failed`，Windows 通过 10 项、失败 2 项。原审查者未回填的结论不作推断。

| Case ID | Windows | Linux | macOS | 证据与限制 |
| --- | --- | --- | --- | --- |
| DBND-001 | passed | not-run | not-run | 旧工厂、空声明、固定与协商、接手及取消。已有否定仅协商一次，无否定取消后共两次 |
| DBND-002 | passed | not-run | not-run | 受检入口的强度、附件读取和跨入口重试。旧工厂节点准入见 007 |
| DBND-003 | passed | not-run | not-run | 结构块保真，已借视图、入口撤销、同号替换与换代 |
| DBND-004 | passed | not-run | not-run | 模型单次观测、首项作用域、权限与自定义候选，核验中零设置 |
| DBND-005 | passed | not-run | not-run | 组合请求和取消实参，DCR-001 四组各 61 次，等次数错参数反例命中 |
| DBND-006 | passed | not-run | not-run | 目录与目标、匿名、1024 上限、在途保护、分叉及接手换代 |
| DBND-007 | failed | not-run | not-run | Q10 A 至 C、分叉和换代通过。Q11 误发强度、误调审查，外部首次误报成功未触发补偿 |
| DBND-008 | failed | not-run | not-run | Q10 D 和原回执组通过。暂存模型成功交付一次后 4/8 组误发，含恢复失败重试 |
| DBND-009 | passed | not-run | not-run | 12 包、外部消费者、注册别名、兼容入口调用两次仅构造一次 |
| DBND-010 | passed | not-run | not-run | ACP 7 进程 31 帧、Codex 5 进程 69 帧，四组各识别五类差异，回收及共享隔离 |
| DBND-011 | passed | not-run | not-run | 47 条启动身份观测与登记匹配，退出、复用、未知身份等对照通过。历史超时未归因 |
| DBND-012 | passed | not-run | not-run | 分类与摘要、授权与诊断脱敏，浏览器为受控端口 |

原版 31 条命令中 27 条退出 0。PV1 协议 89、运行库 167、隐私 2 及明细 39 项通过。PV2 正式节点库 270、集成 85、带输出 64 项通过，但独立 S15 三次运行退出 101，范围判失败。PV3 两轨 118、监督 6、完整退出组 79 项通过。PV4 外部 8 组编译、6 次执行、两个示例与 43 项静态门禁通过。PV5 结构、构建、Rust 全检与双内核通过。Rust 89 份报告含重复执行 1,991 次通过、40 次忽略。辅助 14、单测 206、Chromium 和 WebKit 各 57 项通过。标准依赖审计刷新时连接重置退出 1，`e38d1f95` 同策略离线四项通过，不能替代标准命令。两平台缺原生环境，PV1 至 PV5 均为 `not-run`。未使用真实厂商、冻结专项或 Release 测量。

接替测试者 `binding_test_next` 重放 `07721ed1` 与 `3c2cd3c1`，见 `tester-next-R1-replay3-codes.txt` 及同前缀日志。首次选错隔离目标的零命中不计。两位接替审查者分别复核同一受测版本、独立逐例摘要和对应断言。原 138 个参数组逐项配对，Q09 由 6/10 不符降至零，Q10 A 至 D 分别由 42/70、16/24、6/24、4/10 降至零。原 Q01 至 Q08 复测证据仍适用。Q11 仅计修正预期后的 72 组强度、12 组审查及 16 组相邻对照。旧握手和目录各误放 16 组强度、各误调 2 组审查。首次普通建连、外部登记、模型暂存、恢复失败重试各误放 2 组。声明型固定支持且无反证时空候选仍支持，首次误判的 8 组已剔除。

接替测试者的逐例核验见 `tester-next-R1-replay3-summary.md` 和 `tester-next-R1-replay3-checks.txt`。`tester-next-R1-replay3-additional.patch` 与 `tester-next-R1-replay3-additional-manifest.txt` 核实隔离副本 647 项中仅两份测试变化，原始结果 `tester-next-R1-replay3-additional.txt` 退出 101。两位接替审查者 `binding_tech_next` 和 `binding_spec_next` 核对了重放及下列补测。原测试结论仍为 `failed`，R1 两视角 `blocked`，5.1 未勾选。三项 major 均待同轮复核，问题闭环后另交一次独立 R2。

- Q12/T11 仅影响 DBND-007 节点准入。80 组声明型附件对照中，缺项与协商关闭各有 4 组仅带附件时返回不支持且下行零次，却有 6 组新增用户消息和持久引用、2 组外部首次登记补偿后附件行消失。固定和协商支持、热态、带键或强度对照通过。未将这组数据算作旧工厂验证。
- Q13/T10 影响 DBND-008 初始设置。32 组中 8 组不同默认值时非默认选项消失，其中 6 组创建时遗漏，2 组权限待确认后遗漏。受测提交上的 DBND-004 既有断言仍通过，直接注册入口的新增对照需另测。

### 集成 R1 第四次回修的编码前复核

原方案编码前门禁仍适用。对 `3c2cd3c1` 上的增量，tester `binding_test_next` 修订 DBND-004、007、008，主执行者运行单变更套件（12 例）、`npm run check:spec` 和差异格式检查，全部退出 0。见 `r1fix4-pre-suite.txt`、`r1fix4-pre-spec.txt` 和 `r1fix4-pre-objects.txt`，后者 SHA-256 为 `CD2AB7BF3C2D311C5A54431F51E150EAA12D840E2C7E7DC3718D6005E9275D70`。两位接替者逐一核对 6 份对象。Tech/Sec `binding_tech_next` 核对调用边界、应用回执与拒绝时序，Spec/QA `binding_spec_next` 核对原 212 组及扩展对照、任务和规格，两者均为 `passed`。原越界 K 后重用同一图片的连续输入与拒绝后释放的对照分列。三项 major 仍须交回原轮次复验。

### 集成 R1 第四次回修开发验证

回退点 `3c2cd3c1`。产品差异限运行库 `factory/effective.rs` 与节点 `session_config.rs`、`session_hub.rs`、`session_hub/input.rs`，新增 36 行、删除 17 行。未修改驱动公开接口、启动环境、协议、持久化、认证、依赖或原生恢复。回退时同步回退配套测试和两份指南。独立用例对象 `b9e2108f21e4159cdad638ed18ae5939fe0f3565`。

- WP1、WP2 校验用首项，剥离时却曾匹配任一同名描述，导致不同默认值误删。注册表和权限延迟交付均改为沿用首项。DBND-004 经注册表直调检查同域及跨域重复、未给默认、两种应用回执、主动重置、旧工厂及不合法首项。DBND-008 分别显式打开与首条发言触发，各 32 组，另查同域重复、首项无默认及错误首项。核对创建、补交、列表、观测和下轮输入。
- WP2 旧端口的支持位或候选曾被误作最终授权。保留原范围、候选及明确否定预检。强度与审查在接纳本次握手后按有效能力复核，仅带附件也在认领前核对当前租约。拒绝不分配运行序号或登记执行。实际已生效的暂存设置在下一回合不重发。DBND-007、008 复核强度 72 组、审查 12 组、首次打开与暂存重试 16 组、图片 80 组，另查无声明兼容、原作用域、双越界、无附件、热态和忙时。外部首次失败后检查登记回滚、临时附件的原连接释放和随后重新登记。
- 修复前导出 `3c2cd3c1`，`r1fix4-red-manifest.txt` 核实 610 份原对象与 6 份最终测试，SHA-256 为 `85CB1C5B363A990FBAFAF3FE4DD3F3E6F54076B600BB7E3C0ED5AE92E1871636`。`r1fix4-red-{runtime,unit,node}.txt` 各退出 101，分别失败 1/2、1/1、7/10。命中同名值遗漏、错误登记、强度误放行、附件拒绝后仍有执行登记和审查多调用。早期测试曾直接读取独占控制库，已改为受控端口与执行体计数。早期编译、夹具修正和静态诊断均未当作产品复现。最终测试对象与 PV1、PV2 对照一致，13 项均通过。`r1fix4-recovery-map.txt` 核对前 100 组与接替者重放逐行一致，加 112 组补测共 60 组不符。`r1fix4-tested-objects.txt` 含本次产品、回归、指南及独立用例等 13 个受测对象。
- Windows x86_64 MSVC 结果见 `r1fix4-codes.txt` 及同前缀分项日志。格式和严格 Clippy 通过。PV1 协议 89、运行库 169、隐私 2 项通过。PV2 节点单测 271、集成组 95 项通过，忽略 5 项。PV3 受管驱动 118、平台监督 6 项通过，忽略 7 项。PV4 四类工作区外调用方各测两种特性，8 组编译通过，其中 6 组执行。另有两个示例和 43 项规则检查通过。
- Linux x86_64、macOS ARM64 各对驱动三包和平台执行全目标全特性交叉检查。`r1fix4-cross-codes.txt` 两项成功。节点初次缺目标 C 工具，补充仅本地使用的 Zig 0.17.1 并对齐编译目标写法后，`r1fix4-zig-b-cross-codes.txt` 两项目标的节点全特性及所有测试目标静态检查均通过。下载件与[官方校验值](https://ziglang.org/download/index.json)一致，详见 `r1fix4-tool-zig-0.17.1.txt`，未写入项目依赖。交叉检查没有执行目标系统二进制。
- PV5 单变更与全库结构、联编和全检通过。18 条开发命令均退出 0。全工作区 Rust 89 份标准报告含重复执行合计 2,007 次通过，40 次忽略。前端辅助测试 14、单元测试 206、Chromium 与 WebKit 各 57 项通过。标准在线与离线 `cargo deny` 四类均通过。`r1fix4-preflight-db.txt` 和 `r1fix4-standard-db.txt` 记录 `e38d1f95`、1,630 份公告及两次完整性检查。执行前独立查询上游 HEAD 与 main 均相同，标准命令期间 14:41:34（UTC+8）更新了 `FETCH_HEAD`。完成后两次独立查询上游遇连接重置或超时，保留原始错误，不以执行前的上游结果代签后验。
- 以上仅为开发验证。DBND-Q11/S15、Q12/T11、Q13/T10 均待原轮次独立复核。Linux、macOS 原生环境、真实厂商及 Release 专项未执行，冻结变更未动，5.1 未勾选。

### 集成 R1 第四次回修复验

受测干净提交 `a49ece5d86b7772c09ff8cead9636ca06e9fe4fa`，对照 `3c2cd3c1`。同轮接替 tester `binding_test_next` 独立结论 `failed`。两位接替审查者 `binding_tech_next`、`binding_spec_next` 分别核实原触发、新样本、摘要与实际证据，Tech/Sec 和 Spec/QA 均为 `blocked`。原 Q01 至 Q10 的闭环继续有效，Q11/S15、Q12/T11、Q13/T10 的原条件同轮复核关闭。新问题 Q14、Q15 均为 major，DBND-007 仍未通过，DBND-008 本轮在 Windows 通过。5.1 不勾选，R1 闭环后再进入一次独立集成 R2。

证据位于本批 `testing/runs/` 子目录，前缀 `tester-next-R1-retest4-`。主执行者核对 `end.txt`（SHA-256 `9A5CE327D131B2BB179EBDF1ABBA13455E456FB5E4E044D46E70892A84EC5E62`）所列 43 份记录的长度和哈希，包括 `summary.md`、`issues.md`、`codes.txt` 及原始结果。以下据独立测试者逐例摘要记录。

| 用例 | Windows | Linux | macOS | 本版独立核查与适用证据 |
| --- | --- | --- | --- | --- |
| DBND-001 | passed | not-run | not-run | PV1 声明、入口及取消接手，PV2 节点独立操作。Q09 的等待者与入口回调断言保留 |
| DBND-002 | passed | not-run | not-run | PV1 文本、结构化受检入口、单项与组合拒绝及真实调用计数。节点入口失效后副作用归 007 |
| DBND-003 | passed | not-run | not-run | PV1 已借用结构化视图、未知后确认、入口消失和发布时点 |
| DBND-004 | passed | not-run | not-run | PV1 模型、权限、作用域、未声明键及默认值。注册表新增 48 组合法创建、补交、主动重置和 2 组首项非法，Q13 直调通过 |
| DBND-005 | passed | not-run | not-run | PV1 组合失败、取消、部分及越界回执，四条 DCR-001 单测再通过。旧版每组 61 次比较的原明细保留作对照 |
| DBND-006 | passed | not-run | not-run | PV1、PV2 绑定容量、同号替换、分叉与过期结果隔离，Q09 原触发通过 |
| DBND-007 | failed | not-run | not-run | PV2 入库测试及原始 Q11、Q12 全符。换代旧热句柄 19/58 组异常，带图追加本地拒绝提前认领 16/20 组异常，见同前缀 `issues.md` |
| DBND-008 | passed | not-run | not-run | Q11 暂存和恢复 8 组、Q13 原 32 组、正式显式打开及首条发言各 32 组、另 12 组首项对照、重置卸载 48 组全符。换代后的回合输入失效归 007 |
| DBND-009 | passed | not-run | not-run | 独立 PV1 注册、别名与销毁，PV4 两个示例及静态规则。核对开发记录 8 次消费者编译、6 次执行，旧签名两次访问均仅构造一次 |
| DBND-010 | passed | not-run | not-run | PV2 ACP 7 个进程 31 帧、Codex 5 个进程 69 帧全部回收。四组输入对照各识别 5 处差异，PV3 受管互操作通过 |
| DBND-011 | passed | not-run | not-run | PV2 47 行非零启动与身份计数匹配，含累计样本。PV3 平台监督及真实受管进程存活、退出对照通过。专用临时目录处置见独立摘要 |
| DBND-012 | passed | not-run | not-run | PV1 至 PV3 错误、授权摘要与未知反向请求，DCR-009 真实调用 3、敏感格式暴露及错误报告均为 0 |

主执行者复查 `tester-next-R1-retest4-{s15,additional}.txt`。两份原始补丁隔离重放各 649 份对象，仅调整原两份测试。两位审查者按参数配对 212 组。强度 32/72、审查 4/12、相邻 8/16、图片 8/80、初始选项 8/32 的原偏差均归零。152 个原有正确对照未变。另在 `-extra.txt` 实测同名初始项的重置、卸载、部分回执、恢复失败和持久或易失设置，48 组均符合。

相邻对照另用第三份副本，仅 `bindings/initial.rs` 追加测试，另 648 份对象相同。`tester-next-R1-retest4-extra.txt`（SHA-256 `81F46D9EFF08BC58D25C0F052D327AD2AB229A923070F49E6FD52DB92711740B`）及 `-steer.txt`（`D3983B405C0C20CC58FF53C53498374AE4746D7454529027E7C26D6558F7B6ED`）均退出 101。参见同前缀的 `extra.inc.rs`、`extra-other.inc.rs`、`steer.inc.rs` 与两份清单。

- Q14 在同一热句柄上有 19/58 组偏差。图片 8/22、强度 2/6、审查 1/6、回合键 8/24。18 组多出用户消息，14 组临时附件转正，9 组误入队，4 组默认键被剥离后正文真实发出，计数有重叠。审查重试不增加实际调用但占用了序号，下一条合法请求为 3，预期为 2。摘要稳定且未重建句柄。
- Q15 的 20 组追加中，12 组明确不支持和 4 组空闲目标本地拒绝，均无实发、无排队和消息，却将临时附件转正。健康与实际送达后组合拒绝共 4 组各实发一次，原回合与后续请求未被中断。

独立正式回归 793 项通过、12 项忽略。Windows PV1、PV3、PV4 及 PV5 已核范围通过，PV2 两类隔离反例失败。工作区外消费者、工程联编、全检、双内核与在线依赖审计按同版本、对象及原始报告复核，事后上游查询失败的限制保留。五个专用临时目录最终为空。Linux 与 macOS 各 12 项、PV1 至 PV5 原生均 `not-run`。真实厂商与 Release 专项未执行。追加旧夹具只核对数量，组合实发后拒绝的引用仅作观测，本次须补齐实际附件标识、顺序及引用的强制断言。

### 集成 R1 第五次回修的编码前复核

本次仅对 `a49ece5d86b7772c09ff8cead9636ca06e9fe4fa` 上的方案、验收与任务增量复核。独立测试者 `binding_test_next` 定稿 DBND-001、002、007、008，明列空声明拒绝配置与恢复的负对照。`r1fix5-pre` 的首次清单早于用例定稿，采用主执行者重跑的 `r1fix5-pre-b-{suite,spec,objects}.txt`。单变更 12 例、全库结构及差异格式检查均通过。对象清单 SHA-256 为 `53AA3C724534B47D84FCF885A6D685C05B65C0AD4B8720E962EF904BD84020C3`，其中 `tests.md` 为 `50021518fa1fa07d2ee615be1918a252f39e2132`。

Tech/Sec `binding_tech_next` 与 Spec/QA `binding_spec_next` 均独立核对 6 份对象并返回 `passed`。前者核实三条打开路径的受检标记、实际接收者与发布权的区分、认领事务及接手时序。后者核实 58 组输入、20 组追加、48 组重置、双附件顺序与归属、恢复及同号请求。原编码前门禁其余部分仍有效。本次 Q14、Q15 保留 `major/open`，须按同一集成 R1 交回核验。

### 集成 R1 第五次回修开发验证

回退点 `a49ece5d86b7772c09ff8cead9636ca06e9fe4fa`。回退时一并回退运行库声明标记、Node 端口与桥接、应用和执行体、配套回归及两份指南。未扩充 `harness-api`，未改客户端协议、驱动启动、恢复载荷、信任签发、数据库事务或依赖。独立用例对象与编码前定稿一致。

- WP1、WP2 对应 Q14。重载清空索引后，原来仍会派发给旧热句柄，却只用已发布的摘要判断是否能发。改为同一后端在三条打开路径携带有无声明的标记。空声明也受检，旧工厂自报投影不改变旧语义。受检句柄按自身有效能力限制强度、回合键、图片和审查，发布仍须证明与当前绑定相同。先核对原始回合键再省略默认值，忙时在排队前检查，审查在分配序号前检查。复核原连接释放、重复键、同号换代、卸载和重绑。普通输入没有额外目录查询。
- WP2 对应 Q15。实时追加曾在入口先认领，再由执行体裁决。现在把准入身份交给同一执行体，在确认活跃目标、原生回合号和支持情况后按原事务认领。仅未接手且邮箱关闭可再投一次，接手后无应答返回结果未知，不重投。覆盖空闲、错目标、同号请求、混合租约、跨所有者、两条活跃会话和两份附件反序。实发后组合拒绝仍保有引用，原流和后续输入继续。只在测试中截取邮箱，分别核对接手前、接手后及实际交付后的认领和派发次数。
- `r1fix5-red-manifest.txt`（SHA-256 `49405A464216D6795D4070E508E4B90028B6788A354149D0A287F9A37E63A836`）核对 611 份原对象与 7 份最终测试。监督文件仅追加测试段。`r1fix5-red-node.txt` 退出 101，原版节点单测 2/2、集成 7/9 失败，两个合法对照通过。未接手就有认领，丢应答后含就绪对照共调用 3 次，期望 2 次。另有修订号 8 对 6、临时与持久引用数 (0,1) 对 (1,0) 等偏差。早期样本标识、就绪探测和恢复标记断言已修正。独占数据库不能旁路读取，改经受控恢复入口观测执行登记。夹具修正、静态检查诊断均未作为红灯证据。
- `r1fix5-tested-objects.txt`（SHA-256 `FA4ABE56A6FE096A756923E5864D2DF09C49555965BEC34E6E99A4AA22109391`）记录计划和勾选之外的 23 份对象。按 PV1、PV2 日志匹配 `dbnd_00[127]_dispatch_`，前述 11 项及新接口相关 4 项全部通过。新增对照覆盖受检标记、同号重绑、三路桥接和接手边界。
- WP4 的 Windows x86_64 MSVC 原始命令和退出状态见 `r1fix5-codes.txt`，原始报告同前缀。格式和严格 Clippy 通过。PV1 协议 89、运行库 171、隐私 2 项通过。PV2 节点单测 274、集成 105 项通过，忽略 5 项。PV3 受管驱动 118、平台监督 6 项通过，忽略 7 项。忽略项为真实驱动、Release 专项、隔离升级与子进程夹具，未计通过。PV4 四类工作区外调用方各两种特性，8 组编译、6 组执行，两个示例及 43 项规则检查通过。旧签名两次访问只构造一次。
- `r1fix5-zig-cross-codes.txt` 及两份目标报告记录 Linux x86_64、macOS ARM64 的驱动三包、平台和节点 `cargo check --locked --offline --all-targets --all-features` 均通过。使用上次校验的本地工具，未执行目标系统二进制。
- PV5 单变更、全库结构、工程联编与 Rust 全检通过。工作区 89 份标准报告含重复运行共 2,027 次通过、40 次忽略，`r1fix5-pv5-rust.txt` 的 SHA-256 为 `3DB6F6BD4565CC16FF779F7754C9C798BD061C51DC6D16D8822327B090E36528`。前端辅助 14 项、单元 206 项、Chromium 与 WebKit 各 57 项通过。18 条命令首次 17 条成功。标准在线依赖检查首次遇到连接重置，`r1fix5-online-b` 重试连接超时。`r1fix5-online-e` 仅为本进程选择 Git 协商版本 0，刷新再次遇到连接重置。`r1fix5-preflight-db.txt` 在 15:34:48（UTC+8）独立查询上游 HEAD、main 均为 `e38d1f9528843c0beafa140dfd9f646e74728dec`，与本地 1,630 份公告相符。该次及 `r1fix5-prev-d-db.txt` 的完整性与原策略离线四项均通过。失败拉取后 `FETCH_HEAD` 为空，首次读取空记录的辅助脚本中断。修正取证后记录空值，上游再次查询超时。在线刷新仍未通过，离线结果不代替该项。
- 以上仅为开发验证，Q14/T12/S16/S17、Q15/T13/S18 仍须同一集成 R1 的独立复验。Linux、macOS 原生、真实厂商及 Release 专项未执行，5.1 未勾选，冻结项未改。

### 集成 R1 第五次回修复验

受测干净提交 `54fef1f405af8e32410ef952f2b9783c41d087bd`，对照 `a49ece5d86b7772c09ff8cead9636ca06e9fe4fa`。本轮三位接替者沿用各自职责，核对测试、开发回归、原始记录与直接消费者。独立 tester `binding_test_next` 结论 `failed`，Tech/Sec `binding_tech_next` 与 Spec/QA `binding_spec_next` 均为 `blocked`。Q14/T12/S16/S17 和 Q15/T13/S18 在各自原条件上同轮复核关闭。新增慢写问题，DBND-007 仍为失败，5.1 不勾选。原生 Linux、macOS 的验收缺口仍在。

本批 `testing/runs/` 子目录的独立证据前缀为 `tester-next-R1-retest5-`。 `summary.md`、`issues.md` 和 `codes.txt` 分别记录逐例、偏差及命令。主执行者在受测树复核 `end.txt`（SHA-256 `A705C2B1FBAC526FC2AB8487C6BA8B0DDE47B3DDEE2E07FD127396552EC9F35A`）下 59 份文件的长度与散列、用例对象 `50021518fa1fa07d2ee615be1918a252f39e2132`。以下按同轮独立摘要登记。

| 用例 | Windows | Linux | macOS | 独立复核和证据范围 |
| --- | --- | --- | --- | --- |
| DBND-001 | passed | not-run | not-run | PV1 声明、协商和等待者接手。空声明及旧工厂有区分。PV2 三条桥接路径按实际打开身份校验 |
| DBND-002 | passed | not-run | not-run | PV1 强度、图片、借用入口、单项与组合拒绝，旧句柄限制在同号重绑后仍有效。节点认领另列 007 |
| DBND-003 | passed | not-run | not-run | PV1 结构化入口、已借用视图、未知后确认、入口消失及发布时间 |
| DBND-004 | passed | not-run | not-run | PV1 模型、权限、首个同名描述的作用域、默认和选择范围，Q13 两条运行库直调对照 |
| DBND-005 | passed | not-run | not-run | PV1 组合失败、部分及非法回执、取消与暂时错误。四条 DCR-001 正式测试重跑，历史逐条 61 次比较未重跑 |
| DBND-006 | passed | not-run | not-run | PV1、PV2 目录、实例容量、失效目标、分叉与迟到结果隔离 |
| DBND-007 | **failed** | not-run | not-run | PV2 正式项通过。原 58 组、20 组及新 32 组热态边缘、7 次端点对照符合。追加超时及事务前租约过期失败，详见 同前缀 `issues.md` |
| DBND-008 | passed | not-run | not-run | PV2 关闭重绑、权限待确认、暂存和非默认初始交付、主动重置，独立同名键重置与恢复 48 组通过 |
| DBND-009 | passed | not-run | not-run | PV1、PV4 注册别名、销毁、两个示例及静态规则。核对工作区外消费者 8 次编译、6 次运行、两组非法调用及旧签名一次构造 |
| DBND-010 | passed | not-run | not-run | PV2 ACP 7 个进程 31 帧、Codex 5 个进程 69 帧全部回收，四组配置对照各识别 5 处差异。PV3 受管互操作通过 |
| DBND-011 | passed | not-run | not-run | PV2 47 行非零启动数与身份数一致，含累计样本。PV3 平台监督、受管进程存活和退出对照通过 |
| DBND-012 | passed | not-run | not-run | PV1 至 PV3 错误类别、授权摘要及未知反向请求，DCR-009 实际调用 3，敏感格式暴露和错误报告均 0 |

- `manifest.txt`、`extra.txt`、`steer.txt` 及 `replay-*-objects.txt` 记录隔离副本 651 份对象。只在 `bindings/initial.rs` 追加探针，原追加数量断言改为核对确切标识。主执行者按原参数配对，`r1fix5-analysis-paired.txt` 的 SHA-256 为 `251C78A1BA14296E35E5902532C2CCBA4A0436A359C816274F95595E2B7B4F28`。图片 8/22、回合键 8/24、强度 2/6、审查 1/6、追加 16/20 的原偏差归零。其余 91 组逐行相同，含 48 组重置。两位独立审查者亦按原输入和逐项结果确认。
- `writer-manifest.txt` 对照两版 649、651 个原对象，两者只在同一测试文件追加 `writer.inc.rs`，补后对象均为 `e5113b3bc0f24ce5a60d6c300301ee411338f45d`。`writer-old.txt`（SHA-256 `C7A4A579D231C25BBEE1433F1156117F70C7A91BFC0A5239DD5F48C055E49C1A`）和 `writer-new.txt`（`4017D657B1A7A6DD7A2CE597052F14C7F0436F6BEB947D51E1879F66A176DE12`）均退出 101，各有 1/5、3/5 组异常。250 毫秒短阻塞下成功和真实拒绝两组都只交付一次，持久引用均保留。
- 长阻塞以 6,500 毫秒为自动放行上限，先收到响应就放行。原请求未取消。`a49ece5d` 两次追加至 5,250 毫秒仍待应答，分别于 6,520、6,513 毫秒成功，均交付一次。`54fef1f4` 于 5,006、5,001 毫秒返回不可用，响应时仍为临时，解除阻塞并排空后却转正，零实收、零消息、零入队，释放或换号复用均失败。原回合仍可继续。忙时排队同因，前后版均可复现，单列为同一函数既有问题。
- 标准 `cargo deny --all-features --locked check` 于 16:02:30 至 16:02:33（UTC+8）由 tester 在本次干净提交独立运行，退出 0，四项通过。见 `codes.txt`、`deny-online.txt` 与 `deny-db.txt`。前后版本 `e38d1f9528843c0beafa140dfd9f646e74728dec`、1,630 份公告、无改动、完整性检查通过。`FETCH_HEAD` 在命令期间由空变为该版本，更新于 16:02:33.1927619。两位审查者分别亲核，本版 Windows 在线项补验通过。保留开发阶段的刷新失败。
- `ttl-manifest.txt` 和 `ttl.inc.rs` 复用相同隔离方式，旧新测试对象均为 `56103b05a480b1f54089a1e462eb3b85e36db617`。`ttl-old.txt`（SHA-256 `123155459EC997D3787CADF9E696C29B1D9F18BFEF2AB29D530233CE532DFF93`）与 `ttl-new.txt`（`0D2EB57391EAC198BC8BB64E211DB6846AB4F576A72A2A0FB2A1499F87B9766B`）各退出 101。空闲发言的短等待正常，长等待与排队同因，两版均无实发却在排空后多出一条持久引用，下一次合法发言序号为 2。另以两张图片验证租约，全有效及请求前已过期对照符合。第二张在提交请求时分别还有 1,492、1,488 毫秒，写线程阻塞 3.4 秒，到期后 629、640 毫秒仍见两张临时、零引用。解阻时已经过期 1,908、1,911 毫秒，两版仍转正两张、实发及写入消息各一次。此时未触及 5 秒超时，单列 Q17。
- `edge.txt` 与 `edge-replay.patch` 核对四个测试文件的差异。32 组热态选项中 20 拒绝、12 接受，7 次记录实际目标句柄，含双活、反序两图与重绑，均符合。原始 15 项新断言和上轮 13 项回归均在开发及本次独立记录中命中。Q09、Q10 历史专项与上轮 212 个独立条件未按本次重算。
- Windows 独立 PV1、3、4 通过，PV2 失败。正式 Rust 共 808 通过、12 忽略，见 `formal-checks.txt`。两结构、示例重跑通过，工程联编、全检、前端和外部消费者按本版开发记录复核，PV5 在 Windows 已核范围通过。Linux、macOS 原生 PV1 至 PV5 均 not-run。交叉静态检查不计原生。真实厂商、Release 专项和隔离升级 not-run。临时目录核对见 `formal-temp.txt`，独立运行未改受测文件。

### 集成 R1 第六次回修的编码前复核

在 `54fef1f405af8e32410ef952f2b9783c41d087bd` 上增量复核认领路径。独立 tester `binding_test_next` 修订 DBND-007 步骤 25 至 31，用例对象 `62cf278c2ff70bff18d37cd4e1cea769978fab71`。主执行者执行单变更和全库结构检查，均通过。见 `r1fix6-pre-suite.txt`、`r1fix6-pre-spec.txt`。清单 `r1fix6-pre-objects.txt` 的 SHA-256 为 `397C030D5D9B9A99BF42CC9010202F1030D313EBC20119320E566B644B12C508`，六份对象在复核前后相符。

- Tech/Sec `binding_tech_next` 与 Spec/QA `binding_spec_next` 在原 R1 核实上述快照及四个既定审查领域，均为 `passed`，无新增阻断。两者仅认可增量方案和判据。此前未变的编码前结论保留。
- 同一提交资格在事务末尾裁决，证明迟到提交、实际提交失败和取消两序。受控路径在事务内复查整批租约，保留旧显式时间接口。按真实依赖树检查正常节点和桌面未引入测试控制。Q16/T14/S19 和 Q17/T15/S20 仍待实际修复与复验，集成交付仍为 `blocked`。

### 集成 R1 第六次回修开发验证

回退点 `54fef1f405af8e32410ef952f2b9783c41d087bd`。执行体、认领端口与适配器、展示库写线程、直接消费者、测试特性、回归和两份指南成组提交和回退。原有显式传入时间的存储入口保留。未改表结构、控制库事务、授权、客户端协议、驱动流程、`harness-api` 或外部依赖。用例与编码前定稿相同。

- WP2 对应 Q16。原先等待方超时后不再接收结果，队列和写线程仍可转正。现在从首次提交到阻塞线程起算同一个 5 秒期限。本批认领只有一次决定机会，执行体撤销或写方取得提交资格。撤销后已排队的命令不得提交。写方先到则取回同一实际结果，迟到不能触发第二次提交或第二次交付。满队列只在剩余期限内重试，尚未开始的阻塞任务可取消。客户端丢失应答不撤销已接手的操作。
- WP2 对应 Q17。原先传入排队前的时刻。现在在事务中核实标识、归属、状态、文件及租期，取得提交资格前再次检查最早到期项和等待期限。到期即拒绝，整批回滚。内存端口在同一锁内决定，旧端口未实现受控认领时按不可用处理。测试门闩与时钟只供测试使用，工作区依赖规则覆盖节点默认和桌面常规、嵌入构建。
- 修复前 `r1fix6-red-objects.txt`（SHA-256 `684B5D4C95A9DCA32E9A08637F9EFFFC26C68ACE4D56325610F7C40B2BA467DE`）仅列基线上五份变更文档及两份测试。原版 `r1fix6-red-node.txt`（`CCB774D3716EA5376844291A90FE56B2FB27B2A3F2EA9917F3D5566B3887BB23`）退出 101，六项全部命中。空闲发言、排队、追加分别在 5010、5003、5006 毫秒返回，临时项和持久引用由应答时的 (1,0) 变成排空后的 (0,1)。两图中的第二张还剩约 1.5 秒，阻塞 3.4 秒后两张均被接纳。未达 5 秒，单列租约问题。
- `r1fix6-green-a-node.txt`（`2AD50270A9E2EBDFD5837FEFAAAE0D3CE87DB050085B3EB01FF7307DB9929B78`）同一测试六项通过。三路超时后排空仍为 (1,0)，三路到期均为 `InvalidRequest` 且两张均为 (1,0)。原用例见 `r1fix6-red-claims.rs`，对象 `11685c9fd792b3a5a987472ea4d7756012bce4a4`。最终用例差异见 `r1fix6-red-to-final.patch`，新增子模块、调整等价分支与断言提示，`steering.rs` 对象仍为 `4aa90f86d8a6949302833bb6136cff98ea2c7078`。
- 最终 `r1fix6-tested-objects.txt`（SHA-256 `93194F2D4A30CB6D85A95FA431A42CD619CD7A5EC00C265114BC80B6015E365D`）列计划与任务勾选外的 26 份对象。按 `dbnd_007_claim_` 对照 PV2，节点库 5 项、展示库 3 项、集成 25 项均命中。调试中测试字段、SQLite 参数类型和 Clippy 诊断修正后再验，未用编译失败代替产品反例。
- WP4 的 Windows x86_64 MSVC 运行命令、起止时间与退出状态见 `r1fix6-codes.txt`。格式和严格 Clippy 通过。PV1 协议和运行库 260、隐私 2 项通过。PV2 节点单测 279、展示库 50、直接消费者 44、其余节点集成 130 项通过，忽略 4 和 5 项。PV3 受管驱动 118、平台监督 6 项通过，忽略 7 项。忽略的真实驱动、Release 专项、隔离升级与子进程夹具均未计通过。PV4 工作区外四类调用方两种特性，8 组编译与 6 组执行、两个示例、44 项分层与治理规则均通过。旧签名两次调用只构造一次。
- `r1fix6-trace-codes.txt` 对应最终对象的定向复跑。`r1fix6-trace-node.txt`（SHA-256 `37962811DE1F9647C20ECFF881E23EF4A4F8863F015EB95F137AC2EC39A9EC41`）25 项，`r1fix6-trace-units.txt`（`CE9693694479AEB1487737FB38C56C04F80C678F3945E0E707905ADFBCCFB37D`）5 加 3 项，全部通过，不与 PV2 数量相加。三路旧反例超时分别 5007、5008、5004 毫秒，排空无转正。整批到期均拒绝。阻塞池未受理时写线程零提交，写队列满后持续未接纳或中途腾出一个位置的六组均耗时 5001 至 5014 毫秒，未重置期限。
- 三路在接收、完成检查及事务暂写后分别撤销并重试原附件。提交胜出后，真实提交、延迟外键错误和已提交回执三组均延至 5.3 秒后，以同一实际结果定序。停机等待超时六组仍持锁，解阻后可重开，成功保留两条引用，提交失败均无引用。另查已接手后丢应答、取消、后续请求顺序、同一附件竞争、租约和实物、内存及旧显式时间接口。直接投递执行体的用例仅证明接手后的行为。
- 单项与最早到期项分别在两图首位、末位。按收到命令、提交前和已提交三阶段，在到期前一毫秒、等于和超过等适用边界共 54 组。另以过期、跨所有者、已转正、缺失记录和实物缺失做单项和混合 30 组。受控时钟用来固定边界，原 3.4 秒写阻塞另用真实时钟复现。
- 分列认领、执行登记和原生交付。实际交付后遭拒绝保留引用。另见 `registration_error=true` 两组，直发和已获接纳的排队项出队时，在认领完成后注入执行登记失败，未交给驱动，均保有两条引用。后者已进入排队终态处理，前者在用户消息之前失败。这条旧顺序与 Q16 的撤销后误提交不同，交独立角色单列核实，未跨库删除已转正引用。
- Linux x86_64 与 macOS ARM64 首次交叉检查直接使用 Zig 时编译器无法识别 Rust 目标名，`r1fix6-zig-cross-codes.txt` 两项退出 101。沿用已核对的目标名转换工具，`r1fix6-zig-b-cross-codes.txt` 及两份报告记录驱动三包、平台、节点和展示库的 `cargo check --locked --offline --all-features --all-targets` 两项成功。未在目标系统执行。
- PV5 单变更和全库结构、真实联编、Rust 全检通过。89 份标准 Rust 报告含重复运行，共 2,069 次通过、40 次忽略，`r1fix6-pv5-rust.txt` 的 SHA-256 为 `7149B00DFFEDE58CF5BA2B758458DE0AAD1401592716E61882A58C4EFA481396`。前端辅助 14 项、单测 206 项、Chromium 与 WebKit 各 57 项通过。
- 标准 `cargo deny --all-features --locked check` 于 17:32:46 至 17:32:49（UTC+8）完成，四类通过。`r1fix6-pv5-deny.txt` 与 `r1fix6-standard-db.txt` 核对 17:32:48.6853578 的刷新，公告库、远端 HEAD 与 main 同为 `e38d1f9528843c0beafa140dfd9f646e74728dec`。1,630 份公告，无更改，完整性及离线原策略均通过。原 20 条开发命令均退出 0。
- Linux、macOS 各 12 例和 PV1 至 PV5 原生执行仍为 `not-run`。真实厂商、Release 专项、隔离升级分列未执行。开发结果待原提出者独立验收、检视及后续复审。集成 5.1 未勾选。

### 集成 R1 第六次回修复验

受测 `62ad4e3533c70e2988e0a7f814c958f4126ce32a`，基线 `54fef1f4`，用例对象 `62cf278c2ff70bff18d37cd4e1cea769978fab71`。本节独立记录在 `testing/runs/align-driver-binding-capabilities/` 下，文件名均以 `tester-next-R1-retest6-` 开头。主执行者核对 `end.txt`（SHA-256 `4786A51C0EF654C565E97BB1F9A5A8BFB5711BD0EC643539B21EE1910A1A31BE`）中 76 份文件的字节数与摘要，分支与受测对象相符，工作树干净。见 `summary.md`、`issues.md`、`codes.txt` 及同前缀原始报告。

独立 tester `binding_test_next` 逐例结果如下。Windows 12 例均为 `passed`。Linux、macOS 缺原生环境，每平台 12 例和 PV1 至 PV5 都为 `not-run`。真实厂商、隔离升级和发布性能专项未计入本次通过项。

| 用例 | Windows | Linux | macOS | 本次确认的依据 |
| --- | --- | --- | --- | --- |
| DBND-001 | passed | not-run | not-run | PV1 声明和确认、未知状态与等待者接手。PV2 三种打开入口按真实接收者绑定，旧工厂另验 |
| DBND-002 | passed | not-run | not-run | PV1 借用视图、强度和图片的单项与组合限制，旧句柄不改写新一代 |
| DBND-003 | passed | not-run | not-run | PV1 结构化入口、未知后确认、入口消失和发布顺序 |
| DBND-004 | passed | not-run | not-run | PV1 模型、权限、同名首项作用域和候选，含 Q13 初始默认项与错误选择拒绝 |
| DBND-005 | passed | not-run | not-run | PV1 部分或非法回执、组合拒绝和暂时错误，DCR-001 建立及恢复四组 |
| DBND-006 | passed | not-run | not-run | PV1、PV2 绑定容量、候选、已失效目标、迟到结果、分叉和重绑的隔离 |
| DBND-007 | passed | not-run | not-run | PV2 三入口的权限、租约、交付和提交两序，热态与冷态回归、取消等待和真实迟回执分列如下 |
| DBND-008 | passed | not-run | not-run | PV2 初始增量、待确认权限、卸载及重绑。48 组同名键重置与恢复逐项一致 |
| DBND-009 | passed | not-run | not-run | PV1、PV4 注册、实际关闭、旧接口、示例和生产依赖。外部调用方核实本版开发记录 |
| DBND-010 | passed | not-run | not-run | PV2 ACP 7 个进程 31 帧，Codex 5 个进程 69 帧，均回收。四组各识别 5 个变化，PV3 互操作 |
| DBND-011 | passed | not-run | not-run | PV2 包括累计样本的 47 行启动和非零身份记录逐一对应，PV3 监督与外部进程关闭 |
| DBND-012 | passed | not-run | not-run | PV1 至 PV3 未知反向请求、授权与错误，DCR-009 三次实际调用未见格式泄露或错误报告 |

- `writer.txt`、`ttl.txt` 各 5 组。两次慢追加、忙时排队和直接发言分别在 5007、5003、5002、5003 毫秒得到不可用错误。受控写线程在应答后才解阻，排空仍一张临时、零引用，原主体可释放，未交付。两图等待中跨期组在 3414 毫秒拒绝，两张均可释放。有效、事先过期、实收后被拒对照符合预期。
- `trace-checks.txt` 对照认领相关 33 项，101 行记录仅归一时刻后无差异。九组提交前各阶段撤销可再提交，取得资格或实际提交后等待的六组成功和三组延迟外键失败按真实结果处理。54 个时钟边界共 27 个提交和 27 个拒绝。另 30 个无效单图和混合条件由逐项断言及测试结果核实。`cancel.txt` 对实际等待任务在提交前、取得资格后成功和失败、已提交四个位置直接取消，重开状态相符。另在三路实际提交后等到超过租期再送回执，均只交付一次，未减引用。
- `replay.txt` 的 58 组热态与其他条件、48 组重置、20 组追加共 126 组，`edge-b.txt` 的 32 组热态选项和 7 次真实端点，均与上轮逐行一致。历史 212 组未重计。首次 `edge.txt` 虽退出 0，但补丁未生效，新增对照零命中，不计通过。重建前先核实四份测试对象。`observe-new.txt` 首次补充夹具引用类型不符，编译退出 101，修正后用新旧两份隔离副本执行。
- `observe-b-old.txt`、`observe-b-new.txt` 两版各四条登记观察逐字一致，真实触发执行登记失败且均未交付。既有会话直接发言和已登记外部会话各保留两张已认领图片，零消息。原主体尝试释放及换号复用均返回 `InvalidRequest`，重开后仍有两条引用。已获接纳的排队项出队登记失败后写一条 `cancelled_queued`，两图保留。首次登记外部会话由原补偿清理，重开后无映射、附件或引用。与届满撤销后迟到转正分列。
- 原[排队取舍](../archive/2026-12-06-fix-queued-prompt-lifecycle/design.md#L68)区分驱动准备、认领、标活和实际调用。[会话执行](../../specs/session-execution/spec.md#L61)明确的拒绝条件和[正式引用](../../specs/session-transcript/spec.md#L194)的保护继续适用。保留既有会话直接发言在登记失败后有附件、无正文的限制，不引入逆转认领的跨库操作。
- DAEM-005-R1-WIN-LONG 独立观察 `failed`。首轮 `pv2-store-consumers.txt` 在 DAEM-005 等待就绪 10 秒超时，退出 101，后续目标尚未执行。保持程序摘要、单线程和原 120 字节以上门限不变，约 237 字节数据根全组重跑 44 过、4 忽略。另查 `daem005-state.txt` 和 `daem005-workers.txt`，282 字节数据根下原模拟程序、`54fef1f4`、`62ad4e35` 的工作进程均在 `mock_acp_harness.rs:116` 启动时因控制库报错退出 101。此时控制库尚未打开，未进入认领。相关临时目录与进程均归零。第 8 批启动路径接续，不能推断精确的系统阈值。
- `formal-checks.txt`、`dev-checks.txt` 和原始报告对照 PV1 至 PV4 的 27 份 Rust 结果。有效组 933 通过、16 忽略，949 个名称与开发原版逐项一致。两示例、两结构独立复跑通过。工作区外消费者、工程联编、协议和双内核由 tester 核对同版开发记录。
- 供应链原命令在线成功及上游对应关系见本版开发记录。独立 tester 按同一策略离线执行四项通过，前后核实 1,630 份公告与 Git 对象、完整性检查。另两次公开引用查询各退出 128，附加独立 `cargo deny --all-features --locked check` 于 18:03:24（UTC+8）因 Git 连接超时 300057 毫秒退出 1，未成功刷新。详见 `deny-{offline,online,db}.txt`，与同版开发在线结果分列。

原提出者 `binding_spec_next`（Spec/QA）复核 DBND-S19、S20，`binding_tech_next`（Tech/Sec）复核 DBND-T14、T15，`binding_test_next` 复测 DBND-Q16、Q17。两视角在本版各自核对六项红绿对照、三入口的时序和授权、接口及消费者、生产特性和独立证据。两组 major 均已关闭，无新增本轮阻断。两位 reviewer 对 R1 修复影响均给出 `passed`，均保留跨库残留、Windows 长路径与在线补充失败。R1 有有效高危，按[审查轮次](../../role/reviewer.md#每道门禁的审查轮次)进入独立 R2。

### 集成 R2 独立复审

`binding_r2_tech` 和 `binding_r2_spec` 在干净受测提交 `62ad4e3533c70e2988e0a7f814c958f4126ce32a` 上分别开展一次新的独立复审，不继承 R1 对话和签字。复审沿用 [Lens-Harness]、[Lens-Contract]、[Lens-Security]、[Lens-Platform]，只追踪修复影响的上下游和这些视角的 P0 风险。通过条件为原高危触发已被阻断，回归能识别原错，独立验收证据与提交相符，无新增有效高危。

- Tech/Sec `binding_r2_tech` 独立检视 `passed`。按四个绑定标签核实修复影响的上下游和 P0 风险，未发现新增有效高危或结构性问题。逐一核对描述保留、单项和整项否定、协商确认前零发布、派发前复核、同号替换、四个读口、初始默认项、旧句柄、追加接手、认领时序以及整批提交。独立重算 76 份证据、28 个变化路径、933 次通过和 16 次忽略，复查 47 行进程身份与实际线缆。最近十组原探针在 `54fef1f4` 的五处偏差在本版归零。回退时执行体、认领端口及适配器、展示库的提交检查与配套回归保持成组。
- Spec/QA `binding_r2_spec` 独立检视 `passed`。复核 76 份文件和 32 条 Git 对象。对照六轮修复前日志中分别 10、6、11、9、9、6 个失败名称，当前独立日志 51 项均同名通过。另核对真实入参、竞态断言、慢写与跨期原始记录，不将只读审查计为再次执行。未发现新增有效高危。

两位审查者从 R1 初验 `ea64ddb9` 至本次 R2 逐段核实原问题与修复，编号沿用 DBND 前缀。

| 修复版本 | 问题 | 原触发复核 |
| --- | --- | --- |
| `88c63069` | Q01–05、T03–07、S04–05、S07–09 | 卸载断开后原描述保留，拒绝范围、模型和结构化入口的观测、分叉归属与候选清理符合预期 |
| `07721ed1` | S06、T08、S11–12、Q06–08 | 协商肯定经入口和反证核验后才发布。热态分叉同一租约及四个读口一致，重绑按新握手，六类等次数实参变异可识别 |
| `3c2cd3c1` | T09、S13–14、Q09–10 | 等待接手和回调后复查记录及否定，冷态目录不覆盖既有握手，两组原 6/10、68/128 处偏差归零 |
| `a49ece5d` | Q11–13、S15、T10–11 | 强度、审查和图片在准入和认领前复查，同名首项决定默认值。212 组中原 60 处偏差归零 |
| `54fef1f4` | Q14–15、T12–13、S16–18 | 热态句柄限制实发，旧租约不发布。追加在执行体核实主体和活跃回合后认领。126 组重放及 39 组补充均相符 |
| `62ad4e35` | Q16–17、T14–15、S19–20 | 超时撤销及提交资格只有一种结果。复核整批期限，直发、排队、追加按真实事务处理。六项修前失败、当前通过 |

R1 → R2 已完成，两个视角均无新增 Findings。保留登记失败后的正式引用、Windows 长路径和独立附加联网超时。不得因回退删除既有引用或重放结果未知的命令。本批 Windows 12 项独立验收通过，Linux、macOS 各 12 项及 PV1 至 PV5 原生执行缺失。集成交付门禁仍为 `blocked`，5.1 未勾选，未归档。

### 集成 R1 第六次回修独立联网补验

原 tester `binding_test_next` 在原受测提交 `62ad4e3533c70e2988e0a7f814c958f4126ce32a` 的独立导出上，于 2026-12-15 20:46:54 至 20:46:57（UTC+8）执行 `cargo deny --all-features --locked check` 一次，退出 0。公告、禁用项、许可证和来源均通过。前后 1759 个文件逐一匹配原树，原策略、特性及锁文件未改。RustSec 公告库在本次命令窗口内刷新，提交仍为 `e38d1f9528843c0beafa140dfd9f646e74728dec`，1630 份公告匹配原对象，完整性检查通过。

证据位于 `testing/runs/align-driver-binding-capabilities/tester-next-R1-supply-62ad-2046-*`。主执行者按 `end.txt` 逐一核实原始命令、前后清单、来源和摘要等六件的长度与 SHA-256。两份源对象清单的摘要均为 `B0F6CF47A2FF91B7B9C5907D3E1C52DA58138DB54DC0EA9BA9992FC376CDF219`。原独立联网超时和 19:33 重试受阻记录保留。只补 PV5 的原版本独立联网检查，其他平台、真实厂商及集成交付门禁状态不变。

### 第 8 批对照复核（2026-12-16）

原独立测试者 `binding_test_next` 复核 [NPKG-005](../package-windows-node-desktop/tests.md) 的后续提交 `e7c99551ef71fbd196a7b88895e46b3f12047963`。证据为本变更运行目录的 `tester-next-batch8-e7c9-{summary.md,checks.txt}`，以及第 8 批 `tester-R1c-{chain-debug,debug-store,debug-distinct,node-roots,q01-direct}.txt`。本轮检查同版源对象、五件调试程序及独立实测记录，未重复执行。本批受测提交及 R2 结论不变。

原同根纯英文 264、282 字节分别在 333、325 毫秒以 101 退出，均未就绪。十根双库与独立工作区五根恢复对照通过，工作目录对照仍报 267。对照不能替代原例。DAEM-005-R1-WIN-LONG 继续保留，与第 8 批 NPKG-Q01 同查。未修改 DBND-007、008 既有逐例结论、跨平台和真实驱动缺项。

### Linux 客体重连补证（2026-12-16）

原独立测试者 `binding_test_next` 在干净提交 `e641738c69c4dc7df8decc5550f5d5a023ca8d72` 复核 `8f24bc94d8d862eb2d9da31b661ea41879b54498` 的受控 Linux x64 客体记录，两者仅第 8 批计划有差异。见本变更运行目录 `tester-linux-addendum-summary.md`（SHA-256 `EE36F224E2DE03E2C155994AD0616EB88D34863D4873B1B12951619BEB9A33DA`）及 `tester-linux-addendum-checks.txt`。构建、程序和精确回放的来源见[第 8 批跨批补证](../package-windows-node-desktop/plan.md#跨批-linux-补充对照)。

- 默认特性 Release 的 `driver_model_permission_switch` 119 过、4 忽略。`session_recovery` 8 过。Q11 关联的三项入库回归均逐名命中，源码覆盖强度 72 组、审查 12 组，首发与暂存分别对应 DBND-007、008 各 8 组。未在本客体重跑原独立补丁。保留原失败版本 `3c2cd3c1` 和原轮回修的对照及 Q11、S15 关闭结论。
- `e7c99551` 全特性调试版的 `r1c-clean-linux-node-a.txt` 另有 293 项通过，其中 `dbnd_007_unavailable_at_open_never_admits_execution` 核实初开拒绝后执行登记和增量写入均为零，下一次合法执行的序号仍为 1。到本次复核版本的核心源、锁文件及构建配置未变。原构建日志未列逐件摘要，后续 `r2-linux-retained-a.txt` 将留存程序与客体输入匹配。此项仍归属原版本，不加到 Release 组。

本次只复核合成环境的增量证据。Linux、macOS 各 12 项及 PV1 至 PV5 原生执行、真实驱动及手工缺口保留。原 Windows 验收与两轮检视不变，5.1 未勾选，集成交付仍为 `blocked`。
