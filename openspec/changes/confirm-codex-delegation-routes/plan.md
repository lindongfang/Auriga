# Plan

## Execution Model

主执行者兼 coder 负责实现和记录，`routes_tester` 独立编制用例并验收，`routes_tech`、`routes_spec` 分别独立审查技术安全、规格验收。按[变更流程](../../config.yaml)实施。在 `codex/backend-refactor-20261215` 按批次提交。起点 `c7caae438ec822607ef163d63ab18712916167e4`，与 `fd86034a` 仅差第 1 批验收记录。上批门禁保持 blocked，冻结的 `verify-transcript-real-environment` 不变。

Windows x86_64 MSVC，Rust/Cargo 1.98.1，Node 22.20.0，npm 10.9.3。`testing/runs/backend-baseline/batch2-before.txt` 的分流器 3、Codex 运行库 29、ACP-036、ACP-046 和子线程诊断各 1 通过。`batch2-legacy.txt` 的完整旧配置及回调在工作区外默认及关闭默认特性时均编译成功。对照缺少两棵业务树的混合委派，WP1 先补。并行复核的工作区外 [Node 示例](../../../crates/node/examples/embedded.rs) 在关闭默认特性且不带 `test-support` 时启动、握手、查询、停机重启通过，访问内部应用、控制库、信任闸门及测试入口的 4 项编译反例均被拒绝。见 `testing/runs/backend-baseline/standalone-node-*.txt`，仅为节点接口验证。

## Parallel Assessment

WP1 先在旧实现复现。WP2 与 WP3 同属一次切换，按接口依赖先后完成，期间只用受控程序。WP4 汇合受测差异。WP5 独立验收及检视并行，只读同一干净提交。原生测试使用本工作树专属 `target`，隔离副本单设构建目录。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC2 跨树红测及原生对照 | 编码前门禁通过 | coder | `crates/node/tests/mock_codex_app_server.rs`、`crates/node/tests/codex_app_server_interop.rs` 和 `crates/node/tests/codex_app_server_interop/` | 同进程 A、B 的委派、首次交互、两路查询和原始收发记录 | PV3、PV4 |
| WP2 | SC1、SC3、SC4 协议层一次判定 | WP1 | coder | `crates/harness-protocol/src/lib.rs`、`crates/harness-protocol/src/engines/codex_app_server/`、`crates/harness-protocol/tests/codex_app_server_mux.rs` 及其子目录 | 确认结果、绑定匹配、创建及恢复、生命周期与旧接口测试 | PV1、PV4 |
| WP3 | SC2、SC3 运行库双消费者切换 | WP2 | coder | `crates/harness-runtime/src/harness_adapter/drivers/codex/`、`crates/harness-runtime/src/harness_adapter/drivers/reverse_receipt_tests.rs` | 观察与消费统一，重用发布信号和回执，删除重复认领 | PV2、PV3 |
| WP4 | SC1 至 SC4 联调及旧消费者 | WP2、WP3 | coder | WP1 测试范围、`testing/ci/harness-consumers.mjs`、`testing/guides/driver-conformance.md`、本变更目录 | 多次委派、无效来源、恢复与取消、外部编译和复现说明 | PV1 至 PV5 |
| WP5 | 受测提交交付门禁 | WP4 | routes_tester、routes_tech、routes_spec、主执行者 | `testing/runs/confirm-codex-delegation-routes/`，轮次结束由主执行者维护本计划、任务 | 逐例证据、独立结论、问题闭环与保留风险 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先锁定触发条件及正常对照 | 旧实现 A 误发 Y，CMUX-004 同期通过，正常加载与进程回收有据 |
| 2 | WP2、WP3 | 协议与两个消费点原子交付，根同步登记先于任何子交互 | 重跑同输入和双入口，复核延迟、重入、拒绝及清理 |
| 3 | WP4、WP5 | 锁定受测版本后独立验收 | 按原有契约和真实输入核验，回退时一起撤回接口、消费和测试，保留第 1 批保护 |

## Project Verify

根目录运行，CDRT-001 至 CDRT-009 全部必验，实际过滤与逐项预期见[用例](tests.md)。按 [README](../../../README.md#快速开始)准备依赖，Windows 同进程载入 `testing/ci/windows-owner.ps1`，Linux 按 CI 使用虚拟显示。检查逐项非零命中，确认终态和释放，失败及未运行分别记录。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-harness-protocol --lib codex_app_server::mux::tests`、`cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux`，另以 `-- CMUX-004` 过滤 | CDRT-001 至 003。两种入口、全拒和无路由、来源、原文和确认顺序、错误回滚、重绑、慢消费及交互隔离 |
| PV2 | `cargo test --locked -p auriga-harness-runtime --lib ::drivers::codex::`，另以 `--lib reverse_receipt` 过滤 | CDRT-004。登记和异步转换一致，首次发布、撤销、关闭和超时有界，原始接收者不再参与判断 |
| PV3 | `cargo test --locked -p auriga-node --test mock_codex_app_server --test codex_app_server_interop --test elicitation_barrier_e2e -- routed_ acp_035_ acp_036_ acp_046_codex_ acp_052_ issue_426_ codex_subagent_diagnostic --test-threads=1`，另跑 `cargo test --locked -p auriga-node --lib sess_011_` | CDRT-004 至 007。双树、子查询、审批、提问、嵌套与多次委派、退订恢复、定向取消与换代。修复前后从同一入口取证 |
| PV4 | 按 CDRT-008 执行 `driver_conformance`、`issue461_codex_risk_errors`、`d4_d5_d7_` 和两包 `--lib redact`，同目录构建两种测试驱动 | CDRT-008。逐帧、进程、环境及恢复与缓存对照，合成内容保真且失败输出安全 |
| PV5 | `node testing/ci/harness-consumers.mjs`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`、`node testing/suites/verify-suite.mjs --change confirm-codex-delegation-routes`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | CDRT-009。独立旧、新入口编译与公开边界、跨语言协议、依赖方向、三平台原生产品检查、Chromium 和 WebKit、供应链均有实际结果 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 routes_tech、routes_spec，R2 routes_pre_r2_tech、routes_pre_r2_spec | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 归属、回调与等待、旧入口和对照有效性 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | `c7caae43` 上 R1 -> R2。pre-code CDRT-v1 技术安全 blocked，规格验收 passed。CDRT-v2 两项结构校验通过，原两人复核 passed。全新独立 R2 核对修复上下游及四标签 P0 均 passed，无新增问题。见 `testing/runs/confirm-codex-delegation-routes/` 下两版 `snapshot`、`pre`、`spec` 记录 |
| 集成交付门禁 | routes_tech、routes_spec | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 锁、绑定、跨树负例、时序、缓存和释放 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | pending | 待干净受测提交与 tester 逐例报告 |

## Main E2E

```yaml
mode: required
```

进程内协议客户端与真实 Node 两个根会话，经共享守护、真实运行库和协议分流器连接受管测试程序。临时数据、登录环境和工作目录只用合成输入。先收齐审批和提问、委派、诊断和终态再核对各树；异常及超时也须释放句柄、关闭宿主并核对进程。

## Risks

只测分流器可能漏掉运行库认领，查当前路由表可能把迟到结果交给新绑定。核对协议结果、发布信号与客户端实际观察三层。同一业务键允许多帧更新，校验唯一委派键、对应父级及终态次数。无 Linux、macOS 原生环境时保留 not-run，交叉检查不替代原生结果。真实厂商专项独立记载，不使用真实账号或付费模型。

## Handoff

按[提案](proposal.md)、[设计](design.md)、[用例](tests.md)和[任务](tasks.md)交接。主执行者先做结构检查，交独立审查。实施后提交产品、消费者、测试和开发勾选，记录 `git rev-parse HEAD` 及干净状态。tester 逐例摘要同时交两位审查者与主执行者，原提出者确认关闭后按规则触发一次独立 R2。未完成验收时保留门禁及本批范围。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CR-T01 | R1 routes_tech | major | pre-code CDRT-v1 | 原生线程号首尾空白不一致时，运行库可能找不到协议已确认的发布信号或丢弃事件 | pre-code CDRT-v2 | closed | 设计统一线程查找键，独立 tester 补充 CDRT-004、005 的混合空白、原文及旧回合对照。原提出者 routes_tech 确认关闭，routes_spec 复核通过，R2 两视角通过 |

## Verification Results

上述起点检查仅为开发对照。集成结果待受测提交，详细证据仅保存于 `testing/runs/confirm-codex-delegation-routes/`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
