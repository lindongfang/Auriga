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
| 集成交付门禁 | tech、qa | [Lens-Security] 失效及资源，[Lens-Contract] 双阶段、分页和逐例证据 | 全部必验通过、独立验收与审查通过且问题闭环 | passed | 14e01aaa00ec24aad2e1c1587a927a0884629c38。独立 tester 8/8 passed。R1 tech（技术安全）与 qa（规格验收）分别 passed，两人均核验逐例报告、55 份文件和 35 条执行记录，核实授权、存储隔离、双阶段红灯、回放与固定分页。无有效问题，无需 R2 |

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

基线隔离导出追加 boundary-probe.rs，见 `probe.diff` 与 `base-*.log`。四组各 24 次未遇重读，不代表内部时序通过。仅在基线上叠加测试与一次性同步点（`red.patch`），宿主命令追加 `-- hdc_002_ --nocapture --test-threads=1`，初读、交付重验各命中一次，水位 1 → 2，偏移 65536，第二段原字节一致却均返回 Restart，退出 101，2 failed、1 ignored（计量另跑），见 `red.log`。

### 开发验证

- 原因在两次快照间把根的最新水位相等当成目标未变的必要条件。verify 调用相同的 read_detail，因此交付前也会重现。两次内部定点失败只解释本例，不回推历史日志每次失败的位置。只读重验仍拒绝回退、换代、无效引用和缺口变化，检查物理段可读性、大小与修改时间，实际解压时核原文摘要。同一存储按内容寻址，未引入缓存或重试。
- 日志以本节注明的相对路径为准。`red.log` SHA-256 为 `3084632F725B98314F94CE714AAE3AF9B8C57735EDDF2C4E326BBD81837901FC`。修后同命令见 `final-green.log`，2/2。预算模块 `concurrency::hdc_002_budget` 独占 1/1，初读和交付卡点各 1，含重验各解压 131072。常规宿主 `host.log` 39/39，另 5 忽略项中的 4 项单独精确运行各 1/1，见 `final-*.log`，剩余 TRNS-038 Release 压测未跑。补验空修订与不可分页最小条目分别为 history_position_invalid、history_limit。
- `store-final.log` 展示库普通 72 项通过，跨版本互读 ignored 未运行。协议 45 项、三项规则测试 44 项通过。见 `protocol.log`、`rules.log`。格式、两包全目标全特性 Clippy 禁警告通过，见 `fmt.log`、`clippy2.log`。初版 SQL 参数类型编译错误和测试断言警告已修正。Windows 沙箱内首个分字段测试停在退出前，核身份后只结束本次测试批次。使用本机身份复跑，三种计量均正常退出。
- 候选导出树 `d99e19e58eef476238e0d1b8f5ac7ff915e59a77`，开发版产品、测试和构建配置与受测提交一致。原探针 `fixed-*.log` 4/4，各 24 次零重读。联合副本首次缺少同目标目录下的模拟驱动，保留失败日志。为每份导出各编译一对替身后 `joint2-*.log` 2/2、`diag2-*.log` 4/4。普通助手交叠采到水位变化，截断组外层未采到，另按 `forced.diff` 在双方第二段已读、尚未交付时插入四条事件。两组均确证 514 → 518，双方原段一致，512 + 4 逐帧相等，重连收 8 帧及终态，业务派发 1 次。见 `forced-*-overlap.log`。正式 HDC-007 与旧诊断断言分开记录。
- 未改动的 Vue 正式与预览均构建通过，仍提示大分块。四个文件 204 项单测通过。受控页面 Chromium、WebKit 各 14/14，见 `vue-unit.log`、`vue-controlled.log`。端口 4186 占用时推迟，空闲后原配置对接真实节点和受控驱动，Chromium、WebKit 各 19/19，无重试，见 `vue-bridge.log`。测试桥替代原生桌面壳。独立 auri 构建与 Node 文档测试 1 + 25 项通过。开发临时导出已清理。

### 独立验收

受测版本 `14e01aaa00ec24aad2e1c1587a927a0884629c38`，表内使用短号。2026-12-19，Windows，Rust 1.98.1，Node.js 22.20.0，npm 10.9.3。独立 tester 已在执行前后核实提交及干净状态，8/8 必验通过。日志相对 `testing/runs/fix-history-detail-concurrency/accept/`。主执行者重新核对 55/55 项摘要及 `execution.jsonl` 的 35 条命令与日志。4 次退出 101 均为基线预期失败，其余退出 0。独立报告 `summary.md` 的 SHA-256 为 `452A79DFE51EFB6A6A9C611B4B8265B60E6B0CFB6020EF0ABD86DBC3AD6D7D08`。开发证据另见上级目录 `developer.sha256`，92/92 匹配。测试结束独立临时根已移除，进程零残留。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HDC-001 | tester | 14e01aaa | passed | `probe-base-*.log` 两种顺序各 0/24、交叠各 2/24 重读。`probe-fix-*.log` 四组各 0/24，每组 25 次稳定与原字节复核 |
| HDC-002 | tester | 14e01aaa | passed | `red-read.log`、`red-delivery.log` 各命中 1 项且失败。修后 `main-ordinary.log` 同两项通过。`main-budget.log` 独占 1/1，初读和交付重验均跨 1 → 2，偏移 65536，各解压 131072 |
| HDC-003 | tester | 14e01aaa | passed | `main-ordinary.log` 同段字节不变但追加或替换使旧修订失效。删除、折叠、缺件、错配、跨节点、候选篡改均拒绝，其他共享引用保留 |
| HDC-004 | tester | 14e01aaa | passed | `main-ordinary.log`、`main-hseg_002_003_scoped_message_updates.log` 覆盖换代、快照释放、水位倒退、稳定及变化缺口、授权失效、同键等待者与取消 |
| HDC-005 | tester | 14e01aaa | passed | `main-imb_025_*.log` 两例、主子更新各 1/1，`foundation.log` 11/11。列表与页零解压，详情峰值 131072。Unknown 重开前后各 262141 字节，丢弃 437921 |
| HDC-006 | tester | 14e01aaa | passed | `main-ordinary.log` 39/39，含 TSREF-001/002/003、主子各万项固定分页和 IMB-019 对应工具字段路径、位置及最小条目超限。`protocol.log` 45/45 |
| HDC-007 | tester | 14e01aaa | passed | `joint-*.log` 2/2、`diag-*.log` 4/4、`forced-*-overlap.log` 2/2。助手双端及截断子域自然跨过 514 → 518，强制同步两组均双端在途。助手各 672096 字节，ToolCall、Unknown 各保留 104839 + 40 + 157262，丢弃 409995。217 暂停、512 + 4 逐帧、收 6 应用 5 续 8 及终态、派发一次全部符合 |
| HDC-008 | tester | 14e01aaa | passed | `vue-unit.log` 4 文件 204/204。独立验收限单测，双内核另列开发工程证据 |

### 复验入口和限制

从独立导出执行，命令附加参数与环境矩阵见 `accept/execution.jsonl`。基线 `2630944f` 仅叠加 `accept/red-only.patch` 重现红灯，修后直接运行下列命令。原探针和两种联合用例按[独立用例](tests.md)分别接线，运行前为每份联合导出单独预编译两种模拟驱动。基线、候选、联合接线和强制同步分别记录，不合并计算通过率。

```powershell
. ./testing/ci/windows-owner.ps1
cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host -- hdc_002_ --nocapture --test-threads=1
cargo test --locked --offline -p auriga-node --all-features --test transcript_anti_bloat_host -- --exact barriers::history_matrix::budget::concurrency::hdc_002_budget --ignored --test-threads=1 --nocapture
```

- 适用独立验收无 failed 或 not-run。问题关闭依据为无有效问题。
- 其他 not-run 项包括 Linux、macOS、原生实窗、完整全仓矩阵、跨版本互读、Release 压测、真实驱动与设备、在线供应链及整合发布。不对满队列撤权通知、其他节点和权限变化叠加在同一实窗的完整流程签字。接入时按 Handoff 在最终组合提交复验。
