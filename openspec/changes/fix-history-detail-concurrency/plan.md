# Plan

## Execution Model

基线 `2630944fe4f3ce6c429d52af87b42ebc6e731078`，独立分支 `codex/fix-history-detail-concurrency`。主执行者兼 coder，统一维护记录。tester 设计用例并独立验收，tech、qa 分别独立审查技术安全、规格验收，均无开发对话。

## Parallel Assessment

先锁定失败断言，再改展示库与适配器，最后锁定干净提交。验收和审查并行且不动受测文件。专项独享临时根、测试库、端口、日志和编译目录，分进程独占计量。联调用例分别导出，禁止同名模块叠加。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–3 可控并发与负例 | 无 | coder | crates/node/src/snapshot_adapter.rs、crates/node/src/snapshot_adapter/history.rs、crates/node/tests/transcript_anti_bloat_host | 测试专用同步点、双阶段失败证据与回归 | PV2 |
| WP2 | SC1–4 重验目标并核对预算、消费者 | WP1 | coder | crates/transcript-store/src/store/view.rs、crates/node/src/snapshot_adapter/history.rs、docs/architecture/protocol.md、openspec/changes/fix-history-detail-concurrency | 只读修复、协议说明、工程验证 | PV1–5 |
| WP3 | 独立验收与双视角检视 | WP2 | tester、tech、qa、主执行者 | testing/runs/fix-history-detail-concurrency、openspec/changes/fix-history-detail-concurrency | 同版独立判定及问题复核 | PV1–5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 区分两个内部检查点 | 精确命中两个红灯 |
| 2 | WP2 | 共享读取路径，同一干净提交 | 全部专项用例 |
| 3 | WP3 | 仅提交结论与任务记录 | 核对受测差异和规格 |

## Project Verify

在 Windows 专项工作树根启动，同一进程先加载 `testing/ci/windows-owner.ps1`。Cargo 均加 `--locked --offline`，npm 按两份锁离线安装，禁用网络审计。必验为[用例](tests.md)的专项范围。只用合成输入。2026-12-19 核对只读交接包 `vi040-check-2630944f` 中 86/86 个文件摘要，原结果只用于定位。验收者另核原件和实际执行数。日志根为 `testing/runs/fix-history-detail-concurrency/`。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change fix-history-detail-concurrency`、`npm run check:spec`、`cargo fmt --all --check`、变动包全特性 Clippy 禁警告 | HDC-001 至 HDC-008 结构检查及工程验证 |
| PV2 | `cargo test -p auriga-node --all-features --test transcript_anti_bloat_host`，按用例用 `-- --exact <全名> --ignored --test-threads=1 --nocapture` 或 `-- hdc_ --test-threads=1 --nocapture` | HDC-001 至 HDC-005，原探针四组各命中一项，精确卡点、负例、计量分别核实 |
| PV3 | 同一宿主入口先以 `--no-run` 编译 mock_acp_harness、mock_codex_app_server 两个测试目标，普通宿主单线程运行，三个独占计量各跑一项。另跑协议、展示库全特性测试与 Node 分层、依赖、Harness 门禁 | HDC-003 至 HDC-006，检查实际字节、错误、固定分页及失效处理 |
| PV4 | PV2 的完整限定名后缀 `joint_4041::full_replay_two_scopes_and_resume`，按用例分别运行两份导出 | HDC-007，两种内容的回放交叠与稳定对照，逐帧、断线、派发断言齐全 |
| PV5 | `npm --prefix clients run build` 和 `npm --prefix clients run test:unit -- vue-history-detail.test.ts vue-timeline.test.ts contract-client-timeline-recovery.test.ts vue-history-chain.test.ts` | HDC-008，核详情失效与取消。额外工程检查用 clients 下 playwright.host-vue.config.ts 跑 vue-history、vue-edit 双内核，先确认 4186 空闲 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | tech、qa | [Lens-Security] 授权和只读边界，[Lens-Contract] 规格、时序、预算 | 两项结构校验及两视角独立审查通过，问题关闭 | passed | pre-code 2630944f，planning2.sha256 摘要 C55C7D78F328CB8C4D39C18005D6FCB8C687E7043BEA459203638ECB688BA52C。pre2 两校验通过。R1 tech、qa 分别 passed，核对双阶段、引用、权限与八例映射，均未提出有效问题，无需 R2 |
| 集成交付门禁 | tech、qa | [Lens-Security] 失效及资源，[Lens-Contract] 双阶段、分页和逐例证据 | 全部必验通过、独立验收与审查通过且问题闭环 | pending | 待干净受测提交 |

## Main E2E

```yaml
mode: required
```

用真实无头节点、展示库和两端协议客户端接入受控驱动。按 HDC-007 交叠写入、暂停回放、断开续订，检查宿主退出和临时数据清理。Vue 实测与原生实窗分列。

## Risks

外层并发可能未撞中内部窗口，必须有精确卡点。真实失效不能依靠重试掩盖。仅本地 Windows 专项，其他平台、原生实窗、全仓完整集成、真实驱动与在线供应链不以本次结果代签。

## Handoff

仅交接本目录产物、用户专项一、只读原件、入口和版本。接入前核对整合目标相对固定基线及本专项差异，复跑 PV1–5，另核同版切换节点、撤权与重连，不替整合更新台账。禁止推送、合并、归档或发布。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

独立验收尚未开始。基线隔离导出追加 boundary-probe.rs，见 `probe.diff` 与 `base-*.log`。四组各 24 次未遇重读，不代表内部时序通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
