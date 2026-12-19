# Plan

## Execution Model

基线 `2630944fe4f3ce6c429d52af87b42ebc6e731078`，分支 `codex/fix-revoke-goodbye`，独立工作树。主执行者兼 coder，独立 tester 负责用例与验收，两名 reviewer 分别审查技术安全和规格验收。各角色不继承开发对话，主执行者统一记录。仅本地提交，不接入整合分支。

## Parallel Assessment

接入、网络和测试共享同一终止接口，串行实施。两视角只读审查可并行，集成时与 tester 同时核对同一干净提交。Windows 临时根及构建目录独享，验收另用独立子目录与构建产物。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–4 授权失效、有界终止及回归 | 无 | coder | crates/node/src/ingress/、crates/node/src/remote_gateway_adapter.rs、crates/node/src/transport/remote/、crates/node/src/tests/、crates/node/tests/、openspec/changes/fix-revoke-goodbye/ | 实现、用例与设计依据 | PV1–4 |
| WP2 | 独立验收及双视角审查 | WP1 | tester、reviewer、主执行者 | openspec/changes/fix-revoke-goodbye/plan.md、openspec/changes/fix-revoke-goodbye/tasks.md | 两道门禁及证据 | PV1–4 及逐例核对 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 同一连接生命周期 | 重跑容量、加密回环与邻接回归 |
| 2 | WP2 | 固定受测提交 | 核对仅计划与任务记录变化，复验结构 |

## Project Verify

在仓库根执行。Windows 先在当前进程加载 `testing/ci/windows-owner.ps1`，Cargo 加 `--locked --offline`。使用合成设备、临时目录及回环动态端口。固定原件取自 2026-12-19 的 `vi040-check-2630944f`，按 sha256.txt 逐项核实，不依赖线上输入。主执行者和 tester 各自运行，不用既有结论代替复验。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change fix-revoke-goodbye` 和 `npm run check:spec` | 两项均退出 0，只证结构 |
| PV2 | `cargo test -p auriga-node --all-features --lib rvgb_ -- --test-threads=1 --nocapture` 及 [tests.md](tests.md) 的原始诊断 | RVGB-001 至 RVGB-004 必验。区分队列容量与传输阻塞，核对旧授权拒绝、原因、关闭、注销与释放 |
| PV3 | `cargo test -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run`，按 [tests.md](tests.md) 运行原例、两组回环、库测、m4、m5 与背压回归 | RVGB-005 至 RVGB-007 必验。所有指定筛选非空，校验实收序列和连接回收 |
| PV4 | `cargo fmt --all --check`、`cargo clippy -p auriga-node --all-targets --all-features -- -D warnings`、`cargo build -p auriga-node --bin auri`、`cargo test -p auriga-protocol`、Node 分层、依赖及 Harness 规则、`git diff --check` | 工程检查须通过。附加记录可用平台检查、离线供应链与双内核桌面回归，区分环境限制和本专项必验结果 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | tech、spec | [Lens-Security] [Lens-Platform] [Lens-Contract] 授权即时失效、边界、终止时序及用例有效性 | 结构与双视角审查通过，问题闭环 | passed | pre-code 6eabc934cc4210b75ac59c05eec5f8ab45ed7d38。PV1 两项退出 0，7 例、376/376。R1 tech 与 spec 分别通过，均核实基线失败、可写对照、授权边界、500 ms 总额及可观测验收，无问题，无须 R2 |
| 集成交付门禁 | tech、spec | [Lens-Security] [Lens-Platform] [Lens-Contract] 实现差异、并发、超时、真实收件与独立证据 | 全部必验、独立验收和双视角审查通过，问题闭环 | pending | 等待受测提交 |

## Main E2E

```yaml
mode: required
```

在隔离导出中将原始观察段插入 DAEM-029。真实节点、同版受控驱动、临时设备、本机加密 WebSocket。客户端实收首帧后从所有者发起撤销，观察唯一原因与关闭，核对注销、所有者读取和停机。自然调度下容量以采样为准，四线程组控制第 3 个候选。不得将请求或候选计作已撤权或已送达。

## Risks

业务队列满不代表传输不可写。传输停读不保证接收。以确定性容量对照、写阻塞及双节奏回环分别核实。开发测试与独立验收使用不同临时数据，不动实际设备和配置。

## Handoff

仅交付本分支。交接依据为用户专项提示、此目录产物、受审 SHA 和隔离测试入口。复现原件按 `sha256.txt` 核对，使用 `notice-probe.rs` 追加至 m2_tests/mod.rs 末尾（基线无同名测试），`remote-revoke-diagnostic.rs` 接入 m5_probe_and_cross_client_e2e.rs 的 mobile.push_target_configured 断言后。详细日志在 `testing/runs/fix-revoke-goodbye/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

基线 Windows 反向验证。两个模拟驱动同版离线构建。独立导出的 `m2_tests::review_revoke_queue_control` 命中 1，剩一格 true、满队列 false，活动数均归零，退出 101。DAEM-029 观察段两次各命中 1，自然组取消时 0/64 空位，实收 448 帧及 0 告别，退出 101。可写组 63/64 空位，实收 2 帧及 1 告别，退出 0。两组均实收 Close，连接 2 降 1，所有者可用。详见 `dev/red-*.log`。原始严格摘要顺序只作对照。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| RVGB-001 | tester | 待锁定 | not-run | 待独立验收 |
| RVGB-002 | tester | 待锁定 | not-run | 待独立验收 |
| RVGB-003 | tester | 待锁定 | not-run | 待独立验收 |
| RVGB-004 | tester | 待锁定 | not-run | 待独立验收 |
| RVGB-005 | tester | 待锁定 | not-run | 待独立验收 |
| RVGB-006 | tester | 待锁定 | not-run | 待独立验收 |
| RVGB-007 | tester | 待锁定 | not-run | 待独立验收 |
