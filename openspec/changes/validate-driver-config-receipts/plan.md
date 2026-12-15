# Plan

## Execution Model

主执行者兼 coder，维护[设计](design.md)、本计划与[任务](tasks.md)。`receipts_tester` 独立设计[用例](tests.md)和验收，`receipts_tech` 与 `receipts_spec` 分别独立审查技术安全及规格验收。独立角色均不继承开发对话。遵守[变更流程](../../config.yaml)。

起点 `codex/backend-refactor-20261215` 的 `ae8c0201bb0ab5b3611cfb11bb1778659c79415c`，和第 2 批受测 `74b4adde` 仅差计划记录。前两批各自保留平台阻塞，`verify-transcript-real-environment` 冻结。保持 12 个 Rust 包。只在本地分支按批提交，不发布。新增规格和验收用例本批持有，待满足归档条件再同步。

## Parallel Assessment

WP1 先锁定异常与残留反例。WP2 与 WP3 按包可分开验证，共享受测路径由同一 coder 顺序实施。WP4 依赖两者，测试共用构建目录。独立检视与验收并行只读同一干净版本，运行记录分文件保存。跨平台结果分别登记。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 至 SC4 原始回执和恢复反例 | 编码前门禁通过 | coder | `crates/harness-runtime/src/harness_adapter/factory/`、`crates/node/src/tests.rs`、`crates/node/tests/` | 相同测试先在基线生产实现触发异常报告、状态污染、过期覆写以及真实桥接后合法非空错误与补丁两种格式的调试泄漏 | PV1、PV2、PV4 |
| WP2 | SC1、SC2 新旧句柄与内置适配器 | WP1 | coder | `crates/harness-api/src/session.rs`、`crates/harness-runtime/src/harness_adapter/kernel/`、`crates/harness-runtime/src/harness_adapter/factory/`、`crates/harness-runtime/src/harness_adapter/drivers/` | 共用纯校验、固定脱敏诊断、既有能力和透传行为、直接调用与失效测试和契约注释 | PV1、PV3、PV4 |
| WP3 | SC2、SC3、SC4 活跃更新和恢复 | WP1、WP2 | coder | `crates/node/src/ports/harness.rs`、`crates/node/src/domain/session_hub.rs`、`crates/node/src/domain/session_hub/binding.rs`、`crates/node/src/domain/session_config.rs`、`crates/node/src/tests.rs`、`crates/node/src/tests/`、`crates/node/tests/` | 复现后按键清理、失败关闭、快照及订阅验证，覆盖真实工厂与节点桥接。端口仅收紧补丁与嵌套错误的调试输出 | PV2、PV3、PV4 |
| WP4 | SC5 实际出站与兼容 | WP2、WP3 | coder | `crates/node/tests/`、`testing/guides/driver-conformance.md`、`docs/architecture/backend/harness.md` | 内置驱动受管验证、失败脱敏、缓存与回收对照、验证指南及权威文档 | PV3、PV4、PV5 |
| WP5 | 独立验收、检视和交付 | WP4 | receipts_tester、receipts_tech、receipts_spec、主执行者 | `testing/runs/validate-driver-config-receipts/`，轮次结束由主执行者写 `openspec/changes/validate-driver-config-receipts/plan.md` 与 `openspec/changes/validate-driver-config-receipts/tasks.md` | 干净提交、独立逐例报告、审查及复核证据，满足条件后归档 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先证明原故障，区分构建错误、未触发和失败断言 | 同测试核对开关、实参、调用数、目标与失败分类 |
| 2 | WP2、WP3 | 先确定受检结果，再让会话执行体按字段消费 | 新旧工厂、两条节点路径、持久性变化与恢复 |
| 3 | WP4、WP5 | 汇集受控进程与工程证据，提交后独立核验 | 原生帧、状态与错误、工作区外调用、三平台及双内核 |

## Project Verify

根目录执行。DCR-001 至 DCR-010 全部必验，具体分组与结果见[独立用例](tests.md)。按 [README](../../../README.md#快速开始)准备工具，Windows 同进程加载 `testing/ci/windows-owner.ps1`，构建与夹具使用同一工作树的 `target`。Linux 按 CI 使用虚拟显示。每项检查实际命中、特性、版本、进程及退出码。合成夹具待机和零匹配不计入结果。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-harness-runtime --lib`，开发时过滤 `factory::tests` 及回执内核 | DCR-001、DCR-002、DCR-003。新旧注册、显式空声明、创建与恢复、逐键校验、转发与绑定失效均命中 |
| PV2 | `cargo test --locked -p auriga-node --lib`，另执行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch -- dcr_ --test-threads=1 --nocapture` | DCR-002 至 DCR-006、DCR-009。复跑原有 SESS-040、041、065、066 和初始易失对照，新增注册工厂通过两条连接核对命令、订阅、恢复和按键保留。直接句柄核对节点回执脱敏、类别与值的保真。过滤器还命中 DCR-007、008，须同次构建两个夹具 |
| PV3 | `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test codex_app_server_interop --test driver_conformance -- --test-threads=2` | DCR-007、DCR-008、DCR-009。实收启动参数、逐帧目标及内容、无额外调用、健康线程隔离、合成反例与回收 |
| PV4 | `cargo test --locked -p auriga-harness-api --test privacy`、`cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact`、`node testing/ci/harness-consumers.mjs`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered` | DCR-009、DCR-010。无配置及原文回显，六组外部编译、示例与公开签名兼容 |
| PV5 | `cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`、`node testing/suites/verify-suite.mjs --change validate-driver-config-receipts`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | DCR-010。分层、协议与结构、真实构建及三平台产品检查、Chromium 和 WebKit、供应链均通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 receipts_tech、receipts_spec，R2 receipts_pre_r2_tech、receipts_pre_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 实发判定、状态归属、恢复优先级、异常误报及验证可行性 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | `ae8c0201` 上 R1 -> R2。pre-code DCR-v1 两视角均阻断。DCR-v2 两项结构检查通过，原两位复核通过。全新 R2 两视角核实修复上下游及四标签 P0 均通过，无新增问题。两版七份哈希及结构记录见 `testing/runs/validate-driver-config-receipts/pre-v*-*.txt` |
| 集成交付门禁 | R1 receipts_tech、receipts_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 受测差异、兼容、发布时序、隔离、敏感输出、实际帧与进程 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | blocked | `c639a45a` 至 `1574ad19` 原 R1 两位均已核对独立复验及差异，检视通过。原提出者关闭 3 项 minor，无新增问题，无需集成 R2。DCR-IQA-01 仍缺 Linux 和 macOS 各十例原生证据 |

## Main E2E

```yaml
mode: required
```

两条本机所有者连接进入同一独立宿主，分别发命令和观察会话摘要。注册工厂实际经过运行库和节点桥接，内置驱动连接受管 ACP、Codex 测试进程。工作目录、数据、命令和记录按样本隔离。正常、失败、取消和超时均检查关闭与清理，不操作用户会话或真实账号。

## Risks

合法部分与混合错误易混淆，采用原始实参与补丁全等对照。区分错误导致的配置广播与无关生命周期事件。旧声明语义逐方法验证。受管对端不得先过滤再采集。平台或工具缺失如实记录，保持门禁未通过。真实厂商专项另记，禁用真实账号与付费调用。

## Handoff

按[提案](proposal.md)、[增量](specs/acp-driver/spec.md)、[设计](design.md)、[用例](tests.md)和[任务](tasks.md)交接。结构检查通过后交两视角独立审查。开发及自测完成后，产品、测试、文档和开发勾选一起提交，集成项留空。交接 `git rev-parse HEAD`、干净状态、差异、命令、证据与限制。tester 的逐例报告同时交两位 reviewer 及主执行者，审查者核对后再回传。有效高危项由原提出者复核关闭后安排一次全新独立 R2。受阻时保留原验收范围和回退单元。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DCR-T01 | R1 receipts_tech | major | pre-code DCR-v1 | 合法非空回执在节点端口派生调试中可能打印配置，原工作包未覆盖 | pre-code DCR-v2 | closed | 原提出者核实端口调试范围、真实桥接后的标记和保真对照，R2 通过 |
| DCR-S01 | R1 receipts_spec | major | pre-code DCR-v1 | 与 DCR-T01 同因，仅验接口类型及异常空错误会漏掉嵌套值 | pre-code DCR-v2 | closed | 原提出者核实 WP1、WP3、PV2 和 DCR-009 已覆盖两种格式的直接与嵌套错误，R2 通过 |
| DCR-S02 | R1 receipts_spec | minor | pre-code DCR-v1 | ACP 新建与恢复的空服务器列表要求未区分版本 | pre-code DCR-v2 | closed | 原提出者核实设计表及 DCR-007 限定 v1，v2 省略该字段，R2 通过 |
| DCR-IS01 | R1 receipts_spec | minor | c639a45a | 旧句柄的可选健康只断言了默认 `None`，漏转发时仍可通过 | 1574ad19 | closed | 原提出者核实旧创建、恢复均检查未知、断连、再未知及另一句柄，DCR-003 两项通过 |
| DCR-IS02 | R1 receipts_spec | minor | c639a45a | 宿主状态和会话摘要使用独立修订号，原关闭回调仅核对前者 | 1574ad19 | closed | 原提出者核实测试特性只读订阅，活跃命令及恢复关闭回调分别检查两路修订，异常和拒绝打开均零误推进 |
| DCR-IS03 | R1 receipts_spec | minor | c639a45a | 原 PV2 的过滤器会匹配受管测试，独立执行时没有明确编译夹具 | 1574ad19 | closed | 原提出者核实 PV2 补齐两个程序目标，开发及独立验收各在新目录实际执行 15 项，22 条计数一致 |

## Verification Results

### 开发验证

基线 `ae8c0201bb0ab5b3611cfb11bb1778659c79415c` 至规划提交 `4c042774591dbbced0ce923510404b65f9d0c96f` 仅有本批七份产物。以下为 coder 在 Windows x86_64 的开发证据，Rust 1.98.1、Node.js 22.20.0。记录均在 `testing/runs/validate-driver-config-receipts/`。独立结论单列。

- WP1 先在原生产代码上执行 `red-factory.txt`、`red-node-1.txt` 与 `red-bridge.txt`。新旧工厂的创建和恢复各 61 次，均误放行 26 份越界回执。两条节点路径各有 8 份错误报告污染状态，额外发布了会话摘要。5 组初始易失项被持久写入替换后均残留。两种工厂在恢复部分成功后都保留了已替换项，快照和下一次补发错误。节点端口派生调试输出暴露配置，两个样本中有 12 处格式化结果含标记。
- 用 `git archive` 独立导出 `ae8c0201`，仅复制 `base-final-files.txt` 所列 7 个最终测试文件，单独构建。`base-red-factory.txt` 与 `base-red-node.txt` 分别有 4 和 6 项命中目标失败。后者两项恢复在新增的暂存展示断言即失败。桥接补测合法全集与同键异值后，三个样本共 18 个格式化结果含标记。`base-wire-final.txt` 受管对照 4 项通过。`redaction-check.txt` 核对失败及成功输出未打印合成标记。
- WP2、WP3 已按实发键值校验，合法部分保留原错，混合错误不采信且不重试。节点端口 `Debug` 仅输出存在性和选项数，业务值不变。会话按已确认的原生持久项清除同键旧值。未修改节点桥接、订阅去重、协议或存储。暂存已展示同值时关闭前修订仍推进，无重复通知。另测可见值改变时的发布。
- `dev-pv-status.txt` 记录定向命令退出码。PV1 运行库 128、PV2 节点单元 270、节点专项 15 项通过。`pv2-e2e.txt` 含 20 组逐键保留、38 组失败打开、两条持久部分恢复的下一次实参和 3 份桥接样本，配置污染及调试命中均为零。PV3 的 `codex_app_server_interop`、`driver_conformance`、`driver_model_permission_switch` 分别 45、13、37 项通过，合计 9 项按原标记忽略，不计入通过数。与 PV2 的相同用例有重叠。夹具待机不计。
- WP4 在两版使用同一原生对照。两轨共 8 组、100 帧、12 个进程，启动参数、环境标记、调用次数、目标、输入字节及顺序符合预期。四组恢复各识别五种篡改，进程均回收。ACP 文本块顺序以实际编码为准，Codex 只在全部空闲后换代。PV4 隐私 2 项、两包脱敏 27 和 4 项、工作区外编译及依赖树 6 组、两示例通过。无公开签名或依赖变更。
- PV5 三项静态检查分别 14、7、18 项通过。`pv5-build.txt` 工作区实际构建通过。`pv5-web.txt` 辅助 14、单元 206、Chromium 与 WebKit 各 57 项通过。`pv5-deny.txt` 与 `pv5-deny-online.txt` 两次在线拉取连接失败。`pv5-deny-offline.txt` 使用本地公告库通过公告、禁用、许可证与来源检查，`deny-remote-head.txt` 经 RustSec 公开接口核对远端和本地均为 `65a1036c9f9dd0462391d097dc7c0933d33e7e65`。
- `cross-*.txt` 中驱动三包在 `x86_64-unknown-linux-gnu` 和 `aarch64-apple-darwin` 全目标全特性交叉检查通过。另试 Node，Linux 缺少目标 GCC，macOS 缺少目标 C 工具链及 SDK，原生依赖构建失败。当前无 Linux、macOS 原生执行环境，两平台逐例验收均为 not-run，不用交叉编译替代。HAPI-011 真实厂商专项另记 not-run，未使用账号或付费模型，不推断实际缓存命中率。
- `pv5-workspace.txt` 完整 `npm run check:rust` 退出码 0。`workspace-count.txt` 汇总标准测试 89 组累计 1818 项通过、40 项按原标记忽略，含脚本重叠入口。另 28 项自定义测试通过。`guide-*.txt` 复跑[验证指南](../../../testing/guides/driver-conformance.md#配置回执与恢复)，10、15、3 加 17 项通过，四组各 61 次交付误判均为 0。`dev-code-files.txt` 记录本批 16 个改动 Rust 文件的哈希。代码、测试与两份说明同批回退，不影响前两批的独立修复。

### 独立验收

R1 受测 `c639a45afb5f036e115acddc34b2dc415394203a`。以下为 `receipts_tester` 的 Windows 适用部分结论，详见 `tester-R1.md` 及 `tester-*`。两位审查者均核对了该报告。测试者复跑运行库 128、节点 270、专项 3 加 17、公共 13，另查隐私、分层、消费者、示例、结构和固定版本离线供应链。沙箱受限的初跑未计入。核实 16 个变更 Rust 文件及 7 个基线测试文件的哈希后，复用开发构建、全工作区及双内核证据。三项遗漏的复核见下。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DCR-001 | receipts_tester | c639a45a | passed | 四组共 244 次实际交付，异常误收各从 26 降为 0 |
| DCR-002 | receipts_tester | c639a45a | passed | 18 组消费与暂存样本，无隐式补发，空声明无非法交付 |
| DCR-003 | receipts_tester | c639a45a | passed | 旧句柄转发、独立会话、绑定失效与关闭。可选健康对照另见 DCR-IS01 |
| DCR-004 | receipts_tester | c639a45a | passed | 两类活跃路径各 9 次空或异常回执，误处理各从 8 降为 0。修订通道另见 DCR-IS02 |
| DCR-005 | receipts_tester | c639a45a | passed | 20 组持久性、失效与暂时未知的模型支持、重置和单轮选项 |
| DCR-006 | receipts_tester | c639a45a | passed | 38 组失败关闭，持久部分在下次仅发剩余项。关闭时序另见 DCR-IS02 |
| DCR-007 | receipts_tester | c639a45a | passed | ACP v1 分步与两种恢复，31 帧、7 个进程。本组未用 v2 |
| DCR-008 | receipts_tester | c639a45a | passed | Codex 原子拒绝、热复用与休眠恢复，69 帧、5 个进程 |
| DCR-009 | receipts_tester | c639a45a | passed | 桥接标记命中从 18 降为 0，100 帧、20 次篡改、12 个进程回收及公共正反例 |
| DCR-010 | receipts_tester | c639a45a | passed | Windows 六组外部消费者、分层、示例、构建及工程检查。PV2 复现另见 DCR-IS03 |

### R1 增量复验

干净受测提交 `1574ad19ed20de94a129f48c91a827cde99c60bf`。`receipts_tester` 的 `tester-R1-is.md`、`tester-is-*.txt` 及开发 `is-*.txt` 已由 `receipts_tech`、`receipts_spec` 核对。两处测试、`test-support` 只读摘要入口及本计划有变化，13 个 Rust 文件哈希不变。两位复核四项风险标签，技术安全、规格验收检视均通过。下表为独立复验结果。

| Case ID | Windows | Linux | macOS | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DCR-001 | passed | not-run | not-run | 244 次交付零误判 |
| DCR-002 | passed | not-run | not-run | 运行库三项和节点创建暂存一项 |
| DCR-003 | passed | not-run | not-run | 可选健康动态转发、旧绑定隔离 |
| DCR-004 | passed | not-run | not-run | 各 9 份异常或空回执双通道不变，合法变更各推进一次 |
| DCR-005 | passed | not-run | not-run | 20 组逐键恢复、重置及失效判断 |
| DCR-006 | passed | not-run | not-run | 38 组拒绝打开，持久部分在关闭回调内已发布 |
| DCR-007 | passed | not-run | not-run | ACP v1 两项 31 帧，沿用前次 SESS-041、ACP-043 |
| DCR-008 | passed | not-run | not-run | Codex 两项 69 帧，沿用前次休眠对照 |
| DCR-009 | passed | not-run | not-run | 桥接三组，20 次篡改检出，12 个进程回收。沿用前次公共、隐私与脱敏证据 |
| DCR-010 | passed | not-run | not-run | 全新目录 15 项、运行库 128、节点 270、分层 39、两项结构校验通过 |

外部消费者、示例、完整构建、工作区回归、协议、双内核及固定公告库的离线检查仅在未变范围继承 `c639a45a` 证据。当时未完成在线公告拉取，后续同版补验单列。HAPI-011 另记 not-run。

**DCR-IQA-01** 为独立验收环境阻塞。须在 `1574ad19` 上补 Linux 和 macOS 原生 PV1 至 PV5 和逐例证据。整体独立验收未通过，保留 5.1 未勾选，不归档。第 4 批按[联合方案](../../../docs/plans/backend-refactor/harness-protocol-runtime.md#42-编解码迁移清单)独立推进，保留本批校验及恢复约束。

### DCR-010 在线供应链补验

受测版本 `1574ad19ed20de94a129f48c91a827cde99c60bf`，仅补 Windows PV5 在线依赖检查。原会话因中断无法恢复，独立 tester `supply34_tester` 接替 `receipts_tester`，Tech/Sec `supply34_tech` 接替 `receipts_tech`，Spec/QA `supply34_spec` 接替 `receipts_spec`。三者在集成 R1 同轮重新核实，均为 `passed`，无新增问题。

2026-12-15 将原提交独立导出，1,705 份文件逐一与 Git 对象相符。主执行者和接替 tester 分别执行 `cargo deny --all-features --locked check`，各有一次退出 0，公告、禁用项、许可证和来源均通过。接替 tester 首次采集因刷新记录为空中断，未留 Cargo 退出值，不计通过。第二次同进程核实 Windows 所有者后于 17:19:14 至 17:19:16（UTC+8）执行，`FETCH_HEAD` 在 17:19:15.8257508 更新到 `e38d1f9528843c0beafa140dfd9f646e74728dec`。两位审查者各自复核源归档、原策略、摘要及 10 份报告。1,669 份公告库文件中 1,647 份只需归一化行尾，含 1,630 份公告，完整性检查通过。

证据位于 `testing/runs/validate-driver-config-receipts/`。开发记录见 `recover-command-1574ad19.ps1`、`recover-{manifest,online,db,fsck}-1574ad19.txt`。独立摘要 `tester-recover-1574ad19-summary.md` 的 SHA-256 为 `E736BFC7ED4116867F7FE56AEA257FF0624CECE87907B32F06C36DE5952BAAF9`。保留原在线失败和固定库离线结论。DCR-IQA-01、Linux 和 macOS 各十例及 HAPI-011 的缺项不变，集成交付仍为 `blocked`，5.1 未勾选，不归档。
