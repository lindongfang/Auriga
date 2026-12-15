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
| 集成交付门禁 | R1 codec_tech、codec_spec，R2 codec_int_r2_tech、codec_int_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 新旧实际差异、运行时序、原文、资源、消费者和独立证据 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | blocked | R1 首版 `893c7b2d` Windows 15 项通过，审查阻断。`2eee308f` 关闭六项，新增 IS04，Windows 11 项通过、4 项失败。`a325ab77` 原轮关闭 IS04，Windows 15 项最终通过，全新 R2 两视角检视均 passed。Linux 和 macOS 各 15 项原生执行 not-run，任务 6.1 保持未勾 |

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
| NDC-IS01 | R1 codec_spec | blocker | 893c7b2d | 数字与字符串、转义或重复标识可映射同一客户端选项号，选后项会回写首项 | 2eee308f | closed | 原 Spec/QA 核对旧版六组重合正反例、受测 12 组拒绝、无待决与审计和两组合法非首项词法 |
| NDC-IT01 | R1 codec_tech | major | 893c7b2d | 与 IS01 同一根因，异常标签回退后两项进入待决 | 2eee308f | closed | 原 Tech/Sec 核对同号或转义重合整组取消、异常展示回退及合法混排正反序 |
| NDC-IT02 | R1 codec_tech | major | 893c7b2d | 位置数组被反序列化为带命名标识的 ACP 选项 | 2eee308f | closed | 原 Tech/Sec 核对选项对象限定，位置数组、缺号与重复字段均未发布，原生只取消一次 |
| NDC-IT03 | R1 codec_tech | major | 893c7b2d | 兼容兜底的已知方法缺参或空参和位置数组信封可进入未知通知原文路径 | 2eee308f | closed | 原 Tech/Sec 核对单路和共享的非对象拒绝、17 个已知方法缺参和空参的兼容投影及零复制。保留字段缺失混同另记 IS04 |
| NDC-IS02 | R1 codec_spec | minor | 893c7b2d | 节点长回合标识探针仅在本地独立目录 | 2eee308f | closed | 原 Spec/QA 核对入库对照在批基线下行与回执失真，两版均按原锚点发送及回执一次 |
| NDC-IS03 | R1 codec_spec | minor | 893c7b2d | 缺少 ACP v1 二进制与文本和图片的同请求实收对照 | 2eee308f | closed | 原 Spec/QA 核对两代各一帧的正文、图片、文本资源和二进制链接，批基线与两版均通过 |
| NDC-IS04 | R1 codec_spec，codec_tech 同意 | major | 2eee308f | 信封保留字段的显式空值与缺失混同，畸形通知错误交付，合法转义版本被拒 | a325ab77 | closed | 原 Spec/QA 核对原探针 38/38、四入口畸形帧零复制、三种直接操作各七组及六种无效删除零归档，正式关闭。原 Tech/Sec 核实影响，全新 R2 双视角均确认 |

## Verification Results

Windows x64、Rust 1.98.1 的修改前基线 `f3455e47` 见 `testing/runs/centralize-native-driver-codecs/baseline-*.txt`。导出的 59 个文件与工作树哈希一致。协议 70、运行库 128、三个自定义入口 14、7、7 项通过。节点两夹具同次构建，`codex_app_server_interop`、`driver_conformance` 和 `driver_model_permission_switch` 分别 45、13、37 项通过，9 项按原标记忽略。两次命令均退出 0。上述结果仅为基线。

独立目录首次构建缺少仓库 `patches/dirs-sys`，补齐同一提交的补丁和资源后重新编译通过。`baseline-extra-node.txt` 的结构化提问、管控、协作审批、外部生命周期、两轨计划和标准 ACP 分别 7、9、3、10、3、23 项通过，另 2 项按原标记忽略。

### 开发对照与自测

Windows x64、Rust 1.98.1。以下文件均在 `testing/runs/centralize-native-driver-codecs/`。基线生产代码来自 `f3455e47`，测试与受管程序共用各自版本的构建目录。新实现以本节所在的实现提交为准。自测只计实际执行项，待机、忽略和筛选掉的用例不计入通过数。

| 范围 | 对照、实测与证据 |
| --- | --- |
| NDC-001 至 003 | `red-input-1.txt` 六个兼容用例在基线全部失败。ACP 图片和资源、Codex 图片按守界编号分别 837、736、828 字节，旧固定预留导致提前降级。1024 字节预算下，四组发起参数和一组追加的 1025 字节请求各误发一次。追加还裁剪了回合号，回执超时的副本未随原回合保留。`input-1.txt`、`input-3.txt` 和 `pv2-node.txt` 核对修复后临界内联、超限零发送、原目标、完整宽限、泵取出时配置、排队与已发两种取消。`pv1-interop.txt` 实收两代 ACP 和 Codex 发起、追加，验证 4 MiB 硬限和取号。`wp5-*-2m.txt` 在两版各核对两个 ACP 版本、单件及累计 2 MiB 恰好与超一字节共八组。 |
| NDC-004 至 006 | `base-preview-1.txt` 四项与 `wp2-node-1.txt`、`pv2-node.txt` 对照。两轨各 16 次预览，驱动数组 163840 字节，节点扣除标识后样本分别为 163820、163807 字节。另查 4 KiB、512 条、转义与重复键、大帧、工具状态、委派、两阶段回执和七组沙箱观测的创建、恢复与后续实收。静态检查在 `wp5-wire.txt` 发现恢复重放仍直读更新类型，切换同一协议视图，新增重放不消费停止原因的回归。 |
| NDC-007 至 009 | `base-approval-1.txt` 复现 ACP 展示标签类型异常导致有效选项被取消。`wp3-lib-1.txt`、`wp3-node-1.txt`、`wp3-barrier.txt`、`pv2-node.txt` 核对合法原始标识、词法、大整数、两轨伪造选择后仍能原卡确认、错号取消、提问和撤销。审批短号、提交状态与事件归属留在运行库。 |
| NDC-010 至 013 | `base-unknown.txt` 两条不同帧只得到一种旧结果。`wp4-ownership-1.txt`、`wp4-frames-2.txt`、`pv1-interop.txt` 覆盖显式单路及共享创建与恢复、接收和观察同一缓冲区、队列满、解绑重绑、释放、分帧与协议错误。未知反向请求逐个等到实收一次 `-32601`，未知通知不应答。`wp4-node.txt` 核对默认关闭，前后增量均到达，订阅、历史、日志、数据及重开后无原文。 |
| NDC-014 | `wp5-baseline.txt`、`wp5-baseline-serial.txt` 和 `pv2-node.txt`、`pv3-node.txt` 的配置组各版本均实收 100 帧，12 个进程回收，四组各检出五项变异。双树路由各版本两组各检出七项变异。新附件组五组各检出六项变异，另检出未知帧重编码。核对启动、握手、热绑定、恢复、只读浏览和定向取消。旧版双线程初跑 `ACP-057` 停机后的历史进程号仍在系统表，串行复跑 37、9、23 项均通过。现版两线程通过。`pid-isolation.txt` 在 96 次明确等待夹具退出后记录到一次系统查询进程复用旧编号，创建时间晚于原进程退出。已证实仅比较编号可误报，首次失败未留进程身份，具体成因仍未确定。第 5 批核查实例归属，保留真实泄漏的失败断言。 |
| NDC-015 | 清退手写信封、固定预留、运行库对更新、历史内容、原生沙箱与审批决策的重复解释。保留附件授权、读文件和暂存、配置采样、生命周期与展示职责。旧枚举与消费者签名不变，原文只在显式选择后借用。未修改清单、依赖锁、客户端协议、生成文件或存储结构。 |

- PV1 至 PV3 默认特性退出 0，见 `pv-codes.txt`。协议和运行库单测 81、130 项，三个自定义入口 15、12、7 项。节点单测 270 项，互操作、提问、协作、生命周期、计划、标准 ACP 分别 62、7、3、10、3、23 项，另补上述 2 MiB 用例。公共、配置与管控 13、37、9 项。PV2、PV3 合计 11 项沿原标记忽略。`ACP-057` 挂起探测关停时测试客户端任务报告命令通道关闭，主用例断言与进程回收通过，该任务输出不作成功证据。
- PV4 隐私 2 项、协议与运行库脱敏 27、4 项，独立和注册示例均退出 0。`pv4-consumers.txt` 在工作区外默认和关闭默认特性下共六个正例通过，两组各六个反例只命中预期诊断。
- PV5 `pv5-rules.txt` 管控、节点、工作区依赖检查 16、7、18 项。`pv5-suite.txt` 与 `pv5-spec.txt` 结构校验通过。`pv5-build.txt` 工作区构建通过，`pv5-web.txt` 辅助检查 14、单元 206、Chromium 与 WebKit 各 57 项通过。`pv5-rust.txt` 与 `engineering-codes.txt` 记录 `npm run check:rust` 全流程退出 0，其中标准 ACP 编译时尚未加入 2 MiB 用例。补测后以 `pv5-final-fmt.txt`、`pv5-final-clippy.txt` 与 `pv2-final-acp.txt` 核对格式、全工作区全特性静态检查和标准 ACP 全组 24 项，均通过。
- 供应链单列。`pv5-deny.txt` 和 `pv5-deny-http11.txt` 两次在线拉取被重置。`pv5-deny-offline.txt` 原本地库通过，公开库另有一条提交。以隔离副本补齐四份新增公告，逐文件核验 Git 哈希，完整树 `b10fafa194bbe4cbeacd94faea87d4f2a292ddf5` 与 RustSec 公开提交 `7cd1422bbafa6933e799b7fe817d744cbf946ead` 相同。`pv5-deny-verified.txt`、`pv5-deny-updated.txt` 记录仅改变数据库路径后按原准入策略 `cargo deny --all-features --locked --offline check` 四类通过，四个包均未进入锁文件。
- 两个 `cross-*.txt` 记录驱动三包 `x86_64-unknown-linux-gnu`、`aarch64-apple-darwin` 全目标全特性交叉检查通过。缺少 Linux、macOS 原生执行环境，两平台必验均为 not-run。真实厂商 HAPI-011、TRNS-038 和 TSREF-006 分列 not-run，未使用账号或付费调用，不判断真实缓存命中率。回退遵循[成对撤回与保留拒绝保护](design.md#Migration-Plan)。

### 独立验收

`codec_tester` 在 Windows x64、Rust 1.98.1、Node.js 22.20.0、npm 10.9.3 对干净提交 `893c7b2dc9e04f8dd5b7187b772ddb7acd565d14` 执行 R1。原始报告和逐组退出码见 `testing/runs/centralize-native-driver-codecs/tester-R1.md`、同目录 `tester-R1-*.txt`。受测 54 个路径、基线 209 个生产和清单路径逐项核对无差异。两版本隔离构建，实收来自受管合成对端，未接触真实厂商。以下结果由该执行者提供。

| Case ID | Windows | Linux | macOS | R1 Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NDC-001 | passed | not-run | not-run | ACP 每代 3 条、Codex 共 4 条，4 MiB 上界按实收核对，拒绝无额外帧 |
| NDC-002 | passed | not-run | not-run | 旧版两类误降级。受测版 4 组完整信封及 8 组单件、累计 2 MiB 边界 |
| NDC-003 | passed | not-run | not-run | 旧版 4 组发起与 1 组追加误发。新版 1024 字节各一次，超一零发送，回执未知、取消与回收通过。补测 L6 的锚点、原目标、回执与终态 |
| NDC-004 | passed | not-run | not-run | 64、128、512 KiB 普通帧不深解，转义候选、父子和双树归属正确 |
| NDC-005 | passed | not-run | not-run | ACP 各版预览 16 次，驱动与节点分别压至 163840、163820 字节，条数、字符、截断和重放通过 |
| NDC-006 | passed | not-run | not-run | Codex 各版预览 16 次，上限分别为 163840、163807 字节。14 次后续请求无隐式配置，握手一次 |
| NDC-007 | passed | not-run | not-run | ACP 显示字段异常保留合法选项，伪造选择未消费，原卡确认只回一次 |
| NDC-008 | passed | not-run | not-run | Codex 四个并行请求逆序裁决，错短号与客户端错选分开，大整数保真 |
| NDC-009 | passed | not-run | not-run | 结构化提问、交互发布、撤销、补偿与停机。节点回执屏障 7 项 |
| NDC-010 | passed | not-run | not-run | 旧通知无法区分原文。新旧单路各收 23 条未知及 1 条已知，重编码变异检出 |
| NDC-011 | passed | not-run | not-run | 共享创建和恢复交换显式选择，观察者同一缓冲区，重绑、背压与释放通过 |
| NDC-012 | passed | not-run | not-run | 单路和共享各 10 种分帧或异常样本。未知请求逐编号只回一次 `-32601` |
| NDC-013 | passed | not-run | not-run | 隐私 2、脱敏 27 和 4 项，内置路径前后增量有序，重开、历史、数据与日志均无原文 |
| NDC-014 | passed | not-run | not-run | 每版实收配置 100 帧、12 个进程回收。配置、双树与附件变异全部识别 |
| NDC-015 | passed | not-run | not-run | 外部两种特性共 6 个正例、各 6 个反例、2 个示例、分层 16、7、18 项，构建、Rust 全流程、前端与离线准入通过 |

上述为首版独立测试者的执行结果。`tester-R1.md` SHA-256 为 `8C6E79250B3588F27B2428E8A0D4E70253B21103FD760B179C50781205C3C5F6`。旧版 10 项对照按预期失败，受测版通过。另补的长标识独立探针在旧版退出 101，在受测版退出 0。受测完整 Rust 流程含 2 MiB 样本。前端单测 206、双内核各 57 项。固定公告库重算 1668 个对象及树，离线四项通过，未独立在线刷新。两位审查者核对了同一份报告，确认首版证据未覆盖上述全部反例。`NDC-R1-ENV-01` 为两平台必验缺口。HAPI-011、TRNS-038、TSREF-006 分别为 not-run。

### R1 修复与开发复验

保持原规格和 15 个用例编号。独立测试者补充反例，未改变必验范围。本轮按[审批与提问契约](design.md#审批与提问契约)和[原文交付](design.md#未知通知原文与兼容)修复。以下文件均在 `testing/runs/centralize-native-driver-codecs/`。修复前以 `893c7b2d` 生产文件实测，修复后以 `r1-fix-dev-hashes.txt` 记录十份 Rust 文件的内容。

| 问题 | 复现与修复 | 开发复验 |
| --- | --- | --- |
| NDC-IS01、IT01 | 两种原生值可能投影成相同客户端选项号。`r1-fix-red-lib.txt`、`r1-fix-red-callback-2.txt` 和 `r1-fix-red-node-2.txt` 分别复现组内同号、错误发布统一请求和节点错误出卡，退出 101。运行库在发布前校验整组投影唯一性，冲突直接返回取消 | `fix1-pv1-lib.txt`、`fix1-pv2-node.txt` 覆盖不同类型、转义、重复标识、异常标签和逆序。无效组不发布、无历史卡、待决或审批审计，仅一次原生取消。两种合法顺序均可选中非首项，词法、客户端回执与审计一致 |
| NDC-IT02 | 结构体解码也接受按字段位置构造的数组，旧单项解析错误接纳。`r1-fix-red-lib.txt` 断言失败。协议层先限定选项为对象 | 同上两组日志。位置数组、标量、空值、缺号、重复字段与合法项混排均取消整组，不改变有效对象的展示回退 |
| NDC-IT03 | `r1-fix-red-lib.txt` 复现位置数组信封被接纳及已知方法缺参错误复制。`r1-fix-red-wire.txt` 实收错误原文。协议限定对象信封，解码与复制判断共用 17 个已知方法的分派 | `fix1-pv1-lib.txt` 和 `fix1-pv1-interop.txt` 验证各已知方法省略与显式空参保留兼容投影、零复制。单路新旧入口、共享创建与恢复交错，未知方法位置参数、解码后方法名、连续帧、错误与释放均通过。单路与共享各 14 种分帧或异常样本，四类非对象另测旧接收入口 |
| NDC-IS02、IS03 | `r1-fix-base-node.txt` 在 `f3455e47` 生产文件上使用相同入库断言。长标识原锚点正确，实收目标及回执分别错误，退出 101。两代混排均通过 | `fix1-pv2-node.txt` 实测锚点、追加目标和回执与原值相同，发起、追加各一次，正常终态和停机。两代各实收一次正文、图片、文本资源和二进制链接，核对会话号、请求号、原件与顺序 |

首轮补测曾缺少测试导入及传入错误通道类型，首次方法分派编译缺分隔符。修正后分别执行上述用例。静态检查指出的断言、函数长度及异步回执写法已修正，均未将编译失败算作反向验证。

`fix1-dev-codes.txt` 逐组记录命令与退出码。Windows x64 协议、运行库单测 85、133 项，协议自定义入口 15、12、7 项。节点单测 270 项，联调 64、7、3、10、3、25 项，一致性、配置、治理分别 13、37、9 项，PV2 与 PV3 按原标记忽略 11 项。隐私 2 项、脱敏 27、4 项、两个示例、外部消费者 6 个正例、两组各 6 个反例和分层 16、7、18 项均通过。`fix1-db.txt` 复核 RustSec 公开提交及完整树与上述离线库相同，`fix1-deny.txt` 原准入策略四类通过。驱动三包两目标全特性全目标交叉检查通过。

`testing/runs/backend-baseline/batch6-daem012-run.txt` 为单独启用的 Windows Release 资源基线，DAEM-012 实际执行 1 项。受管夹具五会话均摊增量 1178828 字节，缩时空闲回收 281 毫秒。本机同期执行工作区回归，只测宿主进程自身。原始样本见 `testing/runs/backend-baseline/batch6-daem012-893c7b2d-fix1.json`。未代替三平台或真实厂商验收。

`npm run build:rust`、`npm run check:rust`、`npm run check:web` 均退出 0，前端单测 206 项，Chromium 和 WebKit 各 57 项通过。复核十份 Rust 路径的 Git 对象哈希均与开跑时一致。以上为开发证据。六项问题仍待原轮独立复核，集成任务 6.1 未勾选。Linux、macOS 原生执行仍为 not-run，交叉检查不替代原生验证。HAPI-011、TRNS-038 和 TSREF-006 仍各记 not-run。

### R1 首次增量复验与原轮复核

`codec_tester` 在干净提交 `2eee308fdd93126b9a142ecf51b29142fe678feb` 重跑 Windows PV1 至 PV5。`codec_spec`、`codec_tech` 分别核对同版逐例结果与原始证据，关闭各自原三项，均因 IS04 和两平台缺口保留 blocked。复验报告 `testing/runs/centralize-native-driver-codecs/tester-R1-retest.md` 的 SHA-256 为 `D7EE7946502044F7C53730782131C19EFBFBDA04ACAFE0F0825DED7507318E6A`。下文沿用同目录前缀 `tester-R1-retest-`。批基线 `f3455e47` 仅沿用不变的历史差异，核对 278 个对象。上版 `893c7b2d` 的隔离对照核对 393 个对象，旧实现反例退出 101。

| Case ID | Windows | Linux | macOS | 独立证据和限制 |
| --- | --- | --- | --- | --- |
| NDC-001 | passed | not-run | not-run | 两轨原生输入及 4 MiB 边界命中 |
| NDC-002 | passed | not-run | not-run | 完整信封及单件和累计 2 MiB 边界，IS03 的两代混排均入库执行 |
| NDC-003 | passed | not-run | not-run | 发起与追加 1024、1025 字节及错误收束，IS02 的长标识经节点闭环 |
| NDC-004 | passed | not-run | not-run | 两个大帧与转义用例、双树和即时审批 |
| NDC-005 | passed | not-run | not-run | 16 次预览，预算 163840 和 163820 字节。首次停机检查异常见下 |
| NDC-006 | passed | not-run | not-run | 16 次读取，预算 163840 和 163807 字节，历史及观测隔离 |
| NDC-007 | passed | not-run | not-run | IS01、IT01、IT02 原触发条件和取消、竞争与停机 |
| NDC-008 | passed | not-run | not-run | 并发审批、错号取消和原卡仅回一次 |
| NDC-009 | passed | not-run | not-run | 提问与提交回执，屏障 7 项及双树交错 |
| NDC-010 | failed | not-run | not-run | 旧断言通过。IS04 在新旧单路误投或拒绝合法转义版本 |
| NDC-011 | failed | not-run | not-run | 旧绑定和队列隔离通过。IS04 两个已绑定共享入口均误投 |
| NDC-012 | failed | not-run | not-run | 单路和共享各 14 种边界及旧入口 4 类非对象通过。IS04 显式空值冲突进入通知 |
| NDC-013 | failed | not-run | not-run | 隐私 2、脱敏 27 和 4 项及节点无上行检查通过。IS04 畸形通知在两个显式入口产生原文副本 |
| NDC-014 | passed | not-run | not-run | 实收 100 帧，12 个进程均回收，配置、双树和附件变异均命中 |
| NDC-015 | passed | not-run | not-run | 工作区外正例 6、每种特性各 6 个反例、示例 2、分层 16 和 7 和 18 项，工程检查均退出 0 |

`is04.ps1` 和 `is04.rs` 在两个提交隔离执行 38 项，每版 18 项通过、20 项失败，命令退出 101。四种空值分别误投到四个入口共 16 次，其中 8 次取到完整原文，四个入口另各拒绝一次合法转义版本。`is04-probe-2eee308f.txt`（无前缀）为开发者对公开解析入口的补测，确认同源问题还影响冲突响应、反向调用与位置数组错误对象。两位审查者核对删除、归档及等待响应中断的实际消费者，均认同保留单独空结果的原有拒绝行为。

`pv2-node.txt` 首次 SESS-016 在模拟外部请求错误后报告一个进程号仍存活，单例、整组及完整工程复跑通过。缺少首次进程创建身份，尚无法区分回收延迟和同号复用。保留原门槛，由第 5 批核实。Rust 全量、构建、前端辅助 14、单测 206、双内核各 57 均通过。独立重算固定公告库 1668 个对象与完整树，离线四项通过，未在线刷新。`NDC-R1-ENV-01` 持续，HAPI-011、TRNS-038 和 TSREF-006 分列 not-run。

### IS04 修复与开发复验

`2eee308f` 的 `RawEnvelope` 用相同值表示缺字段和显式空值，分类时丢失冲突信息。借用字符串还会拒绝需要解码的合法版本。`is04-red-unit.txt` 两项失败，`is04-red-wire.txt` 复现合法转义版本在传输中被拒，`is04-red-deletion-matrix.txt` 实测两组畸形响应误报删除成功、三组误发归档，单独空结果仍被拒。三条命令均退出 101。证据路径沿用 `testing/runs/centralize-native-driver-codecs/`，本节的文件名不加独立测试前缀。

按[原文交付](design.md#未知通知原文与兼容)在协议层区分保留字段是否出现，解码版本并要求错误体为对象。单独空结果仍拒绝。未修改请求参数、正常降级条件、旧接收接口或运行库成功判据。独立测试者更新 NDC-010 至 013，保留原 15 个编号。

| 入口 | 开发复验 |
| --- | --- |
| 分类与原文 | `is04-green-lib.txt` 两项、`is04-raw-counts.txt` 九项通过。经实际接收分派，单路与共享的新旧四入口各对 21 个非法样本核对拒绝与零复制，对四组合法头部核对投递次数、字节和释放次数 |
| 分帧与响应 | `is04-green-frames.txt` 和 `is04-transport-matrix.txt` 通过。显式单路和共享各 28 种边界，旧单路和共享各复测其中 19 种。核对待决列表请求、观察器与队列、实收请求无误回复和进程登记回收。删除、归档及等待响应中断各测五组 |
| 节点删除 | `is04-green-node.txt` 两项通过。`acp_035` 的六组畸形响应各返回 `InvalidRequest`，原生实收一次删除、零归档。合法不支持、普通错误及正常删除保留原断言 |

`fix4-dev-codes.txt` 记录 Windows x64 开发验证。Clippy 指出的测试断言和语句结尾已修正。协议、运行库单测 89、133 项，协议独立入口 15、12、7 项，节点单测 270 项，联调 64、7、3、10、3、25 项，一致性、配置、治理 13、37、9 项，隐私 2 项，脱敏 27、4 项，工作区外消费者、两个示例及分层 16、7、18 项均通过。PV2 和 PV3 沿用原忽略项 11 项。`fix4-db.txt` 核对公告库公开提交及完整树与前述快照一致，`fix4-deny.txt` 离线四项通过。两目标驱动三包交叉检查通过。Linux、macOS 原生执行和单列的 HAPI-011、TRNS-038、TSREF-006 仍为 not-run。

`npm run build:rust`、`npm run check:rust`、`npm run check:web` 均退出 0。前端辅助 14 项、单测 206 项、Chromium 和 WebKit 各 57 项通过。七个 Rust 文件的 Git 对象均与开跑前 `is04-dev-hashes.txt` 相同。开发自测未关闭 IS04，独立结论见下。

### R1 第二次增量复验与原轮关闭

原测试者 `codec_tester` 在干净受测提交 `a325ab77a69b06c7c0aea8584c4cfb9e5b6c20c9` 独立执行 Windows PV1 至 PV5。`codec_spec`、`codec_tech` 均复核逐例报告和原始证据，原提出者 `codec_spec` 正式关闭 IS04。报告 `testing/runs/centralize-native-driver-codecs/tester-R1-retest2.md` 的 SHA-256 为 `C50EF1B684A39121523C0600E1A6B6086EF77E1D1525813F6D20CAAB39B8038B`。下文短文件名使用同目录前缀 `tester-R1-retest2-`，旧探针保留 `tester-R1-retest-is04-` 前缀。

| Case ID | Windows | Linux | macOS | 独立证据和限制 |
| --- | --- | --- | --- | --- |
| NDC-001 | passed | not-run | not-run | 两代 ACP 各 3 条、Codex 4 条实收。四项 4 MiB 边界与相应拒绝路径 |
| NDC-002 | passed | not-run | not-run | 837、736 字节整帧边界、超一、续用、两代各四块混排，单件与累计 2 MiB。首次停机异常见下 |
| NDC-003 | passed | not-run | not-run | 828 字节整帧边界，发起和追加的 1024、1025 字节对照，长号锚点、回执、取消和未知结果宽限 |
| NDC-004 | passed | not-run | not-run | 大帧和转义、两树、旧别名、即时子请求 |
| NDC-005 | passed | not-run | not-run | 实时、重放与 16 次预览，数组和节点上限分别 163840、163820 字节。首次超时及进程检查异常见下 |
| NDC-006 | passed | not-run | not-run | Codex 16 次读取，数组和节点上限分别 163840、163807 字节，摘要、过滤与观测隔离 |
| NDC-007 | passed | not-run | not-run | 歧义与非法组取消，无可裁决卡或审计，合法非首项及词法保真 |
| NDC-008 | passed | not-run | not-run | 动态选项按请求隔离，错选不消费，合法重选仅一次，原决策保持 |
| NDC-009 | passed | not-run | not-run | 反向提交回执、提问屏障 7 项、双树归属、取消和补偿 |
| NDC-010 | passed | not-run | not-run | 单路新旧入口原探针同样本复测，非法通知零投递，转义版本和空扩展合法 |
| NDC-011 | passed | not-run | not-run | 两个共享入口完成创建、恢复、观察器与接收端一致、未归属不广播、重绑和满队列隔离 |
| NDC-012 | passed | not-run | not-run | 显式单路及共享各 28 组，默认入口各 19 组。三种直接操作及六组节点删除见下 |
| NDC-013 | passed | not-run | not-run | 四入口原文计数、隐私 2 项、脱敏 27 与 4 项，内置路径不传原文给客户端或存储 |
| NDC-014 | passed | not-run | not-run | 100 帧、12 个进程均回收。配置 4 组各 5 种、双树 2 组各 7 种、附件 5 组各 6 种变异均检出 |
| NDC-015 | passed | not-run | not-run | 外部正例 6 个、两组各 6 个反例、示例 2 个，分层 16、7、18 项。12 包、依赖和生成物未变 |

`hashes.txt` 和 `case-counts.txt` 分列各版差异、探针哈希及执行数。旧探针两版输入标签逐项一致，上一版 18/38，本版 38/38。16 次误投、其中 8 次原文误交付和 4 次误拒均归零。四入口各 21 个非法信封零复制、零释放，四个合法样本在显式入口各复制、释放 4 次，默认入口均为零。`observe-lib.txt` 和 `observe-wire.txt` 只在隔离测试内增加观测与反例，生产文件和清单 288 个对象核对一致。

删除、归档、等待响应的中断各 7 组直接调用中只有有效空对象成功。`old-delete.txt` 对照 `delete.txt`、`controls.txt`，六组非法删除每组只发一次、零归档，全部返回 `InvalidRequest`。合法 `-32601` 降级、单独空结果拒绝及非阻塞取消隔离仍符合原约束。

`pv2-node.txt` 首次退出 101。SESS-016 在模拟外部调用错误后仍观察到进程号，事后该编号已消失。ACP-022 缺回执终态耗时 4.38 秒，超过 2.8 秒断言。ACP-025 4a 在健康回合后关闭返回 `InternalUnavailable`。`retry-codes.txt`、`pv2-repeat.txt` 和 `check-rust.txt` 记录三项各自单跑、相同双线程组及完整工程均通过，未改变任何断言。首次原因未确定，缺创建身份，不能断言是编号复用或并行负载。进程身份由第 5 批核实，后两项时序和关闭由第 6 批跟踪。

`engineering-codes.txt`、`extra-codes.txt` 记录构建、Rust 全量、规格和前端均退出 0。辅助 14 项、单测 206 项、双内核各 57 项通过。独立重算固定公告库 1668 个对象和完整树，原策略离线四项通过，未独立在线刷新。构建的前端包体积和类型生成器属性提示保留。真实 HAPI-011、冻结 TRNS-038、TSREF-006 仍分列 not-run。

### 集成 R1 → R2 及后续归属

原轮从 `893c7b2d` 发现六项，经 `2eee308f` 修复并复核，新增 IS04 在 `a325ab77` 修复并由原提出者关闭。两位全新独立审查者在同一干净提交 `a325ab77a69b06c7c0aea8584c4cfb9e5b6c20c9` 复核修复上下游及四个绑定视角的 P0 风险，核实报告哈希及独立原始记录。仅此一次 R2，无新增正式问题。

| 视角 | 独立结论 | 核实范围 |
| --- | --- | --- |
| Tech/Sec `codec_int_r2_tech` | passed | 对照批基线 56 个路径，核对审批对象与投影唯一性、原始词法、内置路径零原文、绑定隔离、帧分类、原文复制与释放、回收和首次异常复跑 |
| Spec/QA `codec_int_r2_spec` | passed | 复核原审批同号和位置数组、12 组取消与正常非首项、长号回执、两代混排、38 组原探针、删除与归档和等待中断的实收、原始日志和 15 项结果 |

本批规划 `486bd5ea`、实现 `893c7b2d` 与两次修复组成同一交付单元，实际产品和测试差异截至受测版共 56 个文件、增加 6382 行、删除 1020 行，含规划与验证文档。回退按[迁移计划](design.md#Migration-Plan)保持前批路由、配置及脱敏保护。`NDC-R1-ENV-01` 持续阻断集成和归档。Linux、macOS 须在同一受测版补齐 PV1 至 PV5，再由独立角色复核。后续按第 5 批复核有效能力、实例及进程身份，不以该批结果代替本批门禁。

### NDC-015 在线供应链补验

原受测版本 `a325ab77a69b06c7c0aea8584c4cfb9e5b6c20c9`。原会话中断后无法恢复，独立 tester `supply34_tester` 接替 `codec_tester`，Tech/Sec `supply34_tech` 接替 `codec_int_r2_tech`，Spec/QA `supply34_spec` 接替 `codec_int_r2_spec`。接替者在原集成 R1 → R2 同轮只复核 Windows PV5 在线依赖检查。原产品检视保持不变，无新产品问题。

- 2026-12-15 将原提交隔离导出，核对全部 1,729 份文件及 16 份依赖输入。开发执行 `cargo deny --all-features --locked check` 于 17:15:27 至 17:15:29（UTC+8）退出 0，四类通过，`FETCH_HEAD` 在 17:15:29.5854032 更新。此次仅查依赖，未加载 Windows 新建对象所有者预检。命令与数据见 `testing/runs/centralize-native-driver-codecs/recover-command-a325ab77.ps1`、同目录 `recover-{manifest,online,db,fsck}-a325ab77.txt`。
- 17:19:26 至 17:25:41 独立 tester 六次同进程预检并逐次比对前后源文件。四次默认、两次仅在当前进程分别指定 Git 版本 0 和 HTTP/1.1，策略和命令不变。公告库拉取三次重置、三次超时，均退出 1，无有效刷新记录，独立重跑 `failed`。两位接替审查者分别核对 `tester-recover-a325ab77-summary.md`（SHA-256 `9B7AAE504962A7241E48D65DEA844DE7EA05CBB7175900691CC2E565DACABD15`）及其中 34 份材料，均判该增量验收 `blocked`。公开 API、本地库完整性和 1,630 份公告与 `e38d1f9528843c0beafa140dfd9f646e74728dec` 相符。原在线失败与离线 `7cd1422b` 证据保留，均不替代本次独立执行。
- 网络恢复后由原接替者同轮续验。第七次使用默认 Git 传输和原命令，同进程预检通过，1,729 份源文件前后及 19 项构建和前置输入相符。17:33:20.2915494 至 17:33:22.4533285，`FETCH_HEAD` 于 17:33:22.0878634 刷新到 `e38d1f9528843c0beafa140dfd9f646e74728dec`，四类执行和完整性检查均退出 0。独立 tester、Tech/Sec、Spec/QA 均核实本项 `passed`。续验摘要 `tester-recover-a325ab77-attempt7-summary.md` 的 SHA-256 为 `BC99173BA1BF212464861994FD36AACF36A4F0713B04E336112E9BEEB87E8A49`，同前缀 `-hashes.sha256` 为 `29B194D3817E9BF6531F4F5A55CC5C7F9068355DC9BBA003FEB50BBB8C7BDF32`。清单 6 项均相符。

NDC-R1-ENV-01 持续。Linux 和 macOS 原生各 15 例、HAPI-011、TRNS-038、TSREF-006 缺项保留，集成交付 `blocked`，6.1 未勾选，不归档。
