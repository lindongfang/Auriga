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
| 集成交付门禁 | binding_tech、binding_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 受检入口、原生差异、生命周期、候选与展示、独立证据 | 必验全通过，独立验收与检视通过，问题关闭 | pending | 待干净受测提交 |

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

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
