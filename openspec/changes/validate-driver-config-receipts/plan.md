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
| PV2 | `cargo test --locked -p auriga-node --lib`，另执行 `cargo test --locked -p auriga-node --test driver_model_permission_switch -- dcr_ --test-threads=1` | DCR-002 至 DCR-006、DCR-009。复跑原有 SESS-040、041、065、066 和初始易失对照，新增注册工厂通过两条连接核对命令、订阅、恢复和按键保留。直接句柄核对节点回执脱敏、类别与值的保真 |
| PV3 | `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test codex_app_server_interop --test driver_conformance -- --test-threads=2` | DCR-007、DCR-008、DCR-009。实收启动参数、逐帧目标及内容、无额外调用、健康线程隔离、合成反例与回收 |
| PV4 | `cargo test --locked -p auriga-harness-api --test privacy`、`cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact`、`node testing/ci/harness-consumers.mjs`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered` | DCR-009、DCR-010。无配置及原文回显，六组外部编译、示例与公开签名兼容 |
| PV5 | `cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`、`node testing/suites/verify-suite.mjs --change validate-driver-config-receipts`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | DCR-010。分层、协议与结构、真实构建及三平台产品检查、Chromium 和 WebKit、供应链均通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 receipts_tech、receipts_spec，R2 receipts_pre_r2_tech、receipts_pre_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 实发判定、状态归属、恢复优先级、异常误报及验证可行性 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | `ae8c0201` 上 R1 -> R2。pre-code DCR-v1 两视角均阻断。DCR-v2 两项结构检查通过，原两位复核通过。全新 R2 两视角核实修复上下游及四标签 P0 均通过，无新增问题。两版七份哈希及结构记录见 `testing/runs/validate-driver-config-receipts/pre-v*-*.txt` |
| 集成交付门禁 | receipts_tech、receipts_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 受测差异、兼容、发布时序、隔离、敏感输出、实际帧与进程 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | pending | 等待受测提交 |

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

## Verification Results

尚未交接受测版本。开发基线见[设计](design.md)，不替代独立验收。逐例证据保存至 `testing/runs/validate-driver-config-receipts/`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
