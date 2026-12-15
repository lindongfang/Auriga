# Plan

## Execution Model

主执行者兼 coder，维护[设计](design.md)、计划和[任务](tasks.md)。`binding_tester` 独立设计[验收用例](tests.md)并验收。`binding_tech` 审查技术安全，`binding_spec` 审查规格与验收。独立角色不继承开发对话，按[变更流程](../../config.yaml)交接同一快照和证据。基线 `f2f9c01e7c6ce982614270a5b644607b4ded0ac2`，沿用前序拒绝保护，冻结项不动。

## Parallel Assessment

绑定、受检调用与节点快照共享错误处理语义，按顺序切换。兼容和平台验证可在不改同一文件的情况下独立进行。开发自测完成后停止修改跟踪文件，独立测试者和两位审查者并行核对同一干净受测提交。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | DBND-001 至 006 固定差异与绑定规则 | 编码前通过 | coder | `crates/harness-api/src/session.rs`、`crates/harness-runtime/src/harness_adapter/factory.rs`、`crates/harness-runtime/src/harness_adapter/factory/` | 先复现单项重复派发、查询不一致和组合误判，再接入共享否定、建连观测、当前租约核验、按绑定投影和受检调用。复用旧工厂及已正确的操作 | PV1、PV2 |
| WP2 | DBND-007、008 节点直接消费 | WP1 | coder | `crates/node/src/ports/harness.rs`、`crates/node/src/app/external.rs`、`crates/node/src/domain/session_config.rs`、`crates/node/src/domain/session_hub.rs`、`crates/node/src/domain/session_hub/`、`crates/node/src/harness_adapter/`、`crates/node/tests/` | 经真实所有者通道复现、修复并验证普通与外部入口的原作用域校验、目标能力、摘要及重绑。覆盖换代双否定和建连模型反证，保留配置回执、用户输入、候选与其他绑定 | PV1 至 PV3 |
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
| PV2 | `cargo test --locked -p auriga-node --lib`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test driver_isolation_and_concurrency --test m2_lifecycle_external_backup -- --test-threads=2` | 注册表到节点端到端、实际输入、快照、取消、升级与回收，重复请求和越界回执零副作用 |
| PV3 | `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance --test harness_governance_d1_d11_e2e --test standard_acp_interop --test codex_app_server_interop --test elicitation_barrier_e2e -- --test-threads=2`、`cargo test --locked -p auriga-platform --features test-support --test supervision` | 两轨实收、旧批差异、缓存、暂停与回收。进程身份复用与真实残留分别验证 |
| PV4 | `node testing/ci/harness-consumers.mjs`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules` | 新旧消费者及示例成功。依赖分层和裸入口调用约束及负例通过，12 包不变 |
| PV5 | `node testing/suites/verify-suite.mjs --change align-driver-binding-capabilities`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | 本批完整构建、三平台原生测试、协议契约、Chromium 与 WebKit、供应链分列。安全与独立结果另记 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 binding_tech、binding_spec，R2 binding_pre_r2_tech、binding_pre_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 单项归因、会话隔离、可执行对照与平台证据 | 两项结构检查与两视角独立审查通过，问题按轮次关闭 | passed | pre-code DBND-v1 两位 R1 阻断，v2 关闭 3 条，v3 余 2 条关闭，R1 两视角复核均通过。独立 R2 两视角均通过 v4 |
| 集成交付门禁 | binding_tech、binding_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 受检入口、原生差异、生命周期、候选与展示、独立证据 | 必验全通过，独立验收与检视通过，问题关闭 | blocked | R1 `ea64ddb9` 独立验收 failed，两位原审查者核实同版证据后均 blocked，七类问题待回修。两平台缺原生证据 |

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
| DBND-T03 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S04、tester binding_tester DBND-Q01 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `session_hub.rs:3570,3638`、`denial.rs:61`、`input.rs:197` 卸载恢复或事件失败断连后用过滤投影决定首项作用域。错作用域默认值可能被当作纯文本接受，反向合法键又被误拒。跨卸载保留原描述并按新绑定复核 | 待修复 | open | `tester-R1-edge-node.txt`、`tester-R1-cold-node.txt`、`r1-red-node-extended.txt` |
| DBND-T04 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S05、tester binding_tester DBND-Q03 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `effective.rs:149`、`binding.rs:106`、`session.rs:110` 整项选项明确拒绝后仍发布描述并派发。按两种作用域限制受检入口，保留单键的局部性 | 待修复 | open | `tester-R1-edge-lib-rerun.txt`、`r1-red-runtime-extended.txt`。后者另证实审批开关仍为真 |
| DBND-T05 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S07、tester binding_tester DBND-Q04 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `binding.rs:34`、`session.rs:133,178` 模型和结构化入口在未知后获得显式肯定，句柄仍按旧值拒绝。统一读取绑定并核验真实入口 | 待修复 | open | `tester-R1-edge-lib-rerun.txt`、`r1-red-runtime-extended.txt` |
| DBND-T06 | R1 Tech/Sec binding_tech、Spec/QA binding_spec DBND-S08、tester binding_tester DBND-Q02 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `session_hub.rs:3205`、`denial.rs:17`、`factory.rs:121` 冷态源分叉的旧拒绝借换代后的空记录误改摘要。执行体发布时核实发起记录和明确拒绝 | 待修复 | open | `tester-R1-edge-node.txt`、`tester-R1-cold-node.txt`、`r1-red-node-extended.txt` |
| DBND-T07 | R1 Tech/Sec binding_tech（minor）、tester binding_tester DBND-Q05（major）、Spec/QA binding_spec 确认 | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `input.rs:132`、`denial.rs:102` 冷态强度拒绝只关闭开关，残留旧候选。与活跃输入共用投影 | 待修复 | open | `tester-R1-cold-node.txt`、`r1-red-node-extended.txt` |
| DBND-S06 | R1 Spec/QA binding_spec | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `factory/tests/denials.rs:58` 等入库测试忽略读取器，只对派发次数设防。补实际读取、授权、超限及拒绝后重试，核实多键和临时错误 | 待修复 | open | `tester-R1-reader.txt` 通过，尚需入库长期回归 |
| DBND-S09 | R1 Spec/QA binding_spec | major | ea64ddb983e3ba6df001943c29d59000dd0891ba | `factory/effective.rs:141,167` 固定恢复能力遇到实际反证，确认返回否但句柄和租约仍报告支持。记录反证并统一读口 | 待修复 | open | `r1-red-contradiction.txt` 已在受测版隔离副本复现 |
| DBND-S10 | R1 Spec/QA binding_spec、Tech/Sec binding_tech 确认 | minor | 规划调整 50702FF9 | 初验汇总误将失败事件反序列为已失败。限定为卸载两序与失败事件后会话首项，通道关闭及失败反序单列待补测 | 待提交 | open | 原提出者待复核初验汇总 |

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
