# Plan

## Execution Model

主执行者兼 coder，维护[设计](design.md)、计划及[任务](tasks.md)。`codec_tester` 独立设计[用例](tests.md)并验收。`codec_tech` 负责技术安全，`codec_spec` 负责规格与验收可行性，均为独立审查者。三者不继承开发对话，按[变更流程](../../config.yaml)交接。

基线为本地 `codex/backend-refactor-20261215` 的 `f3455e4717cc08bbf24bfea2f21bcf87d910c7be`。已含前序实现，前三批的跨平台缺口和冻结项各自保留。只使用[提案](proposal.md)和[增量](specs/acp-driver/spec.md)所列范围。协议与运行库两端、兼容消费者、验证资产及说明同批交付和回退。

## Parallel Assessment

按[迁移顺序](../../../docs/plans/backend-refactor/harness-protocol-runtime.md#2-实施顺序)串行实施四类切换。每类先做原实现对照，再切换生产、移除重复实现并回归，避免共用连接、会话映射和测试夹具互相覆盖。新旧基线分目录运行，禁止双发。两位审查者并行只读，集成时与独立测试者共用同一干净提交，分别保留证据。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 完整输入与预算 | 编码前门禁通过 | coder | `crates/harness-protocol/src/`、`crates/harness-protocol/tests/`、`crates/harness-runtime/src/harness_adapter/kernel/attachments.rs`、`crates/harness-runtime/src/harness_adapter/drivers/`、`crates/node/tests/`、`crates/node/src/harness_adapter/attachments.rs` | 先分别复现发起与追加少算、回合标识被裁剪和末块提前降级，再共用协议内容块、请求信封和完整参数计数，清退手写估算。分别验证节点未派发取消、已发待回执中断、配置采样和副本回收 | PV1 至 PV3 |
| WP2 | SC2 更新与预览 | WP1 | coder | `crates/harness-protocol/src/engines/`、`crates/harness-runtime/src/harness_adapter/drivers/`、`crates/node/tests/` | 以大帧、重复与转义键、状态、工具及计划对照快筛和完整语义。实时、预览、沙箱观测改用协议视图并清退旧解析 | PV1 至 PV3 |
| WP3 | SC3 审批与提问 | WP2 | coder | `crates/harness-protocol/src/engines/`、`crates/harness-protocol/tests/`、`crates/harness-runtime/src/harness_adapter/drivers/`、`crates/node/tests/` | 异常标签、决策、原文和提交时序对照。清退旧选项与决策解析，复用原生提问和回写，维持短号及授权范围 | PV1 至 PV3 |
| WP4 | SC4 单路和复用未知通知 | WP3 | coder | `crates/harness-protocol/src/`、`crates/harness-protocol/tests/`、`crates/node/tests/`、`testing/ci/harness-consumers.mjs` | 固定原语义无法区分的帧，接入显式原文读取、新旧消费者及反例，验证一份原文、单次路由、有界释放与默认零留存 | PV1 至 PV4 |
| WP5 | SC5 跨链对照与清退 | WP4 | coder | `crates/node/tests/`、`crates/harness-protocol/tests/`、`testing/ci/harness-consumers.mjs`、`testing/guides/driver-conformance.md`、`docs/architecture/backend/harness.md` | 两版实收、缓存、资源与敏感标记对照，校验生产路径、兼容和分层，更新说明并完成工程检查 | PV1 至 PV5 |
| WP6 | 独立验收、审查与交付 | WP5 | codec_tester、codec_tech、codec_spec、主执行者 | `testing/runs/centralize-native-driver-codecs/`，轮次结束由主执行者更新 `openspec/changes/centralize-native-driver-codecs/plan.md` 与 `openspec/changes/centralize-native-driver-codecs/tasks.md` | 逐例实证、两视角独立结论与复核，满足门禁才可归档 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定真实字节与发送次数 | 两版本、三种请求、预算、附件和泵 |
| 2 | WP2 | 同一会话入口接收更新 | 输入回归、预览、委派与终态 |
| 3 | WP3 | 审批依赖委派和读写顺序 | 根与子隔离、原文、两阶段提交 |
| 4 | WP4 | 收帧及分派同时经过交互入口 | 响应、反向请求、异常与路由有界性 |
| 5 | WP5、WP6 | 统一交付及复验 | 完整工程验证与独立逐例验收 |

## Project Verify

NDC-001 至 NDC-015 均必验。按[共用执行条件](tests.md#共用执行条件与真实边界)在 Windows、Linux、macOS 根目录各自执行。Windows 同进程先加载 `testing/ci/windows-owner.ps1`，Linux 按 CI 使用虚拟显示。原实现以 `git archive f3455e47` 导出，核对生产文件哈希，只复制兼容的测试和夹具。未改项也用相同预期判定。区分基线真实失败、接口新增和版本差异。每版的程序与测试共用该版构建目录。核对目标名、分支、计数、退出码与脱敏输出，待机、零匹配和忽略均不算通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib`、`cargo test --locked -p auriga-harness-protocol --test acp_driver_integration --test codex_app_server_mux --test event_stream_transport` | NDC-001 至 013。完整编码、视图、交互、原文及边界逐组对照。自定义程序新增用例登记入列表，按名称及数量验真，过滤用第一个子串参数 |
| PV2 | `cargo test --locked -p auriga-node --lib`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test standard_acp_interop --test codex_app_server_interop --test m2_lifecycle_external_backup --test elicitation_barrier_e2e --test m2_collab_approvals --test plan_checklist_dual_track -- --test-threads=2` | NDC-001 至 009、013、014。受控实收、会话可用、审批归属、取消、清理、两轨预览和展示，未向未授权会话投递 |
| PV3 | `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test driver_conformance --test harness_governance_d1_d11_e2e -- --test-threads=2` | NDC-002 至 009、013、014。结合 PV2 对照两版实际进程、握手、完整请求与回复，无额外调用、隐式覆写或恢复回环，负例和比较器变异均命中 |
| PV4 | `cargo test --locked -p auriga-harness-api --test privacy`、`cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact`、`node testing/ci/harness-consumers.mjs`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered` | NDC-010 至 015。检查调试、错误与上行隔离，两类特性下新旧独立消费者通过，反例按目标诊断失败 |
| PV5 | `cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`、`node testing/suites/verify-suite.mjs --change centralize-native-driver-codecs`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | NDC-015 及全批。生产路径逐类清退，依赖与协议契约不变，分层、构建、三平台测试、Chromium 与 WebKit 及供应链通过。安全、真实厂商和独立结论分开记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 codec_tech、codec_spec，R2 codec_pre_r2_tech、codec_pre_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 原生语义、预算、兼容、隔离、回收、验收可行性 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | `f3455e47` 上 R1 -> R2。pre-code NDC-v1 两视角 R1 阻断。NDC-v2 两项结构检查与原轮两视角复核通过，六项关闭。全新 R2 两视角确认修复上下游和四项标签的 P0 风险均通过，未发现新增问题。哈希及检查记录见 `testing/runs/centralize-native-driver-codecs/pre-*.txt` |
| 集成交付门禁 | R1 codec_tech、codec_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 新旧实际差异、运行时序、原文、资源、消费者和独立证据 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | pending | 待干净受测提交 |

## Main E2E

```yaml
mode: required
```

本机所有者经 `HeadlessHost`、会话执行体、真实运行库和协议客户端进入受管合成 ACP 或 Codex 进程。另用直接句柄验证超出上行限制的输入，工作区外协议消费者验证兼容。按样本隔离临时目录、用户配置、进程和端口，含取消、异常与超时，检查受管登记和进程清零。

## Risks

跨平台原生证据须单列，缺任一必验项即保留阻塞。夹具、交叉检查不能代替原生结果。真实厂商 HAPI-011 与冻结 TRNS-038、TSREF-006 分列，不访问真实账号。回退遵守[设计](design.md#Migration-Plan)的成对撤回和安全保护。

## Handoff

按[提案](proposal.md)、[规格](specs/acp-driver/spec.md)、[设计](design.md)、[用例](tests.md)、本计划及[任务](tasks.md)交接。结构通过后送两视角审查。开发任务及验收代码随实现提交，集成项留空。交接干净完整 SHA、差异、以上命令和证据。独立报告交两位审查者核对后再回填。有效高危由原提出者复核关闭后另交全新 R2。仅记录提交须核对与受测版本的实际差异。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| NDC-T01 | R1 codec_tech | major | pre-code NDC-v1 | 追加裁剪带空白的回合标识，目标、计长及副本归属可能错误 | pre-code NDC-v2 | closed | 原提出者核实 NDC-003 以原值核对三处及回执未知路径 |
| NDC-T02 | R1 codec_tech | major | pre-code NDC-v1 | 句柄入队后至泵取出前的取消无法靠原提交标志验证 | pre-code NDC-v2 | closed | 原提出者核实节点未派发、已发送待回执与独立配置屏障均可达 |
| NDC-T03 | R1 codec_tech | minor | pre-code NDC-v1 | 节点出口另扣原生会话标识开销 | pre-code NDC-v2 | closed | 原提出者核实 NDC-005、006 两层分别压边并核对原截断位 |
| NDC-S01 | R1 codec_spec | major | pre-code NDC-v1 | 客户端伪造选项与运行库直接收到非法短号的预期混用 | pre-code NDC-v2 | closed | 原提出者核实 NDC-007、008 两轨同卡合法重试与短号直接取消分开 |
| NDC-S02 | R1 codec_spec | major | pre-code NDC-v1 | 固定字节预留使恰好可内联的末块被提前降级 | pre-code NDC-v2 | closed | 原提出者核实 NDC-002、003 独立核算含逗号候选、两轨基线失败与降级边界 |
| NDC-S03 | R1 codec_spec | minor | pre-code NDC-v1 | 两层预览预算使用同一上限判断 | pre-code NDC-v2 | closed | 原提出者核实驱动数组与节点扣除完整标识后的预算、截断位独立验证 |

## Verification Results

Windows x64、Rust 1.98.1 的修改前基线 `f3455e47` 见 `testing/runs/centralize-native-driver-codecs/baseline-*.txt`。导出的 59 个文件与工作树哈希一致。协议 70、运行库 128、三个自定义入口 14、7、7 项通过。节点两夹具同次构建，`codex_app_server_interop`、`driver_conformance` 和 `driver_model_permission_switch` 分别 45、13、37 项通过，9 项按原标记忽略。两次命令均退出 0。上述结果仅为基线。

独立目录首次构建缺少仓库 `patches/dirs-sys`，补齐同一提交的补丁和资源后重新编译通过。`baseline-extra-node.txt` 的结构化提问、管控、协作审批、外部生命周期、两轨计划和标准 ACP 分别 7、9、3、10、3、23 项通过，另 2 项按原标记忽略。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NDC-001 至 NDC-015 | codec_tester | 待受测版本 | not-run | 尚未独立验收 |
