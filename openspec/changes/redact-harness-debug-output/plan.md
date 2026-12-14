# Plan

## Execution Model

主执行者兼 coder，维护本计划和任务。独立 tester `tester` 编写[验收用例](tests.md)并验收。`tech` 与 `spec` 分别承担技术与安全、规格与验收审查，均以独立上下文工作。按[流程](../../config.yaml)记录两道门禁。只在 `codex/backend-refactor-20261215` 常规提交。基线工作树干净，唯一已有变更 `verify-transcript-real-environment` 保持冻结。

### 阶段 0 对照

2026-12-15，`origin/main`、`main` 与起始提交均为 `08422674e58501ac63599b0e24ec42cbba7a865f`，已含 #593。Windows x86_64 MSVC，Rust/Cargo 1.98.1、Node 22.20.0、npm 10.9.3。使用仓库锁文件、默认特性和[联合方案](../../../docs/plans/backend-refactor/harness-protocol-runtime.md#执行入口)的根目录命令。可复现输入见[一致性夹具](../../../crates/node/tests/driver_conformance/fixtures.rs)，本地摘要在 `testing/runs/backend-baseline/`。这些均为主执行者基线，不代替独立验收。

| 检查 | 对照结果 |
| --- | --- |
| `cargo tree --workspace --locked --offline --edges normal --depth 1 --prefix depth` | 12 包。协议客户端仅依赖平台，运行库仅依赖接口、协议客户端与平台。Node 与 Client 生产依赖互不可达，普通桌面无 Node。依赖、分层、驱动静态测试分别 18、7、14 通过 |
| `privacy`、两包 `--lib redact`、`CMUX-004`、`supervision` | 2、9+2、1、6 通过。监督显式启用 `test-support`，另 1 个子进程入口忽略。两个独立示例均退出 0 |
| `driver_conformance` | 7 通过。ACP 零参数，续接、加载、拒绝合计回收 6 个进程，虚报组识别矛盾并回收 2 个。Codex 仅 `app-server --stdio`，恢复复用 1 个进程。每个成功组为创建、输入、原生恢复、再输入，无未改项覆写。两轨各两份审批回执、各回收 1 个进程。定向取消组兄弟回合完成，ACP 回收 2 个、Codex 1 个 |
| `cargo test --locked -p auriga-control-store -p auriga-transcript-store -p auriga-workspace -p auriga-extension --all-features --lib --tests -- --test-threads=2` | 99 通过，工作树真实期限 1 项默认忽略。当前无须改动这四个包 |
| [HDBG-009](tests.md#hdbg-009-宿主配置缓存与诊断回归) 五组宿主回归 | Codex 互操作 4、驱动切换 7、提问 2、驱动治理 2、标准 ACP 互操作 1，共 16 通过。独占 `target` 中另已编译一致性夹具与两种受管程序 |
| 驱动三个包 `cargo check --locked --offline --all-targets` 分别指定 `--target x86_64-unknown-linux-gnu` 与 `--target aarch64-apple-darwin` | 两目标静态编译检查通过，原生执行 not-run。既有用例没有直接覆盖全部敏感字段、未过滤的辅助帧及握手计数，WP1 在未改生产代码上补齐 |

## Parallel Assessment

WP1 先建立反向验证与正向对照。WP2 和 WP3 分包独立，串行落地以便定位差异。WP4 将同一工作树生成的程序用于跨包与工作区外验证。WP5 在干净受测提交上并行验收与检视，期间无人写受跟踪文件。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 两包泄漏复现、握手和字节对照 | 编码前通过 | coder | `crates/harness-protocol/src/`、`crates/harness-runtime/src/` 的测试，`crates/harness-protocol/tests/acp_driver_integration.rs`、`crates/node/tests/driver_conformance.rs`、`crates/node/tests/driver_conformance/`、`crates/node/tests/mock_acp_harness.rs` 和 `crates/node/tests/mock_codex_app_server.rs` | 合成输入及脱敏失败证据 | PV1、PV2 |
| WP2 | SC1 启动配置及嵌套容器 | WP1 | coder | `crates/harness-runtime/src/harness_adapter/mod.rs` | 只读计数、访问器不变 | PV1、PV2 |
| WP3 | SC2、SC3 两轨协议、交互与诊断 | WP1 | coder | `crates/harness-protocol/src/` | 安全摘要与原文正向断言 | PV1、PV2 |
| WP4 | SC3、SC4 消费者与资源 | WP2、WP3 | coder | `testing/ci/`、`testing/guides/driver-conformance.md`、本变更目录 | 独立消费者复现入口、开发验证 | PV1 至 PV5 |
| WP5 | 全部判据与回退核查 | WP4 | tester、tech、spec、主执行者 | `testing/runs/redact-harness-debug-output/`，轮次结束由主执行者更新本变更计划和任务 | 独立验收及检视结论 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先取证，测试不依赖新接口 | 核对预期失败类别及原始传输仍通过 |
| 2 | WP2、WP3 | 同一批次内收紧两包输出 | 复跑相同样本和受管链路 |
| 3 | WP4、WP5 | 锁定同一受测提交后验收 | 对照基线及全套证据，格式化、消费者和测试整体回退，禁止恢复泄漏路径 |

## Project Verify

以下均从根目录执行，HDBG-001 至 HDBG-010 全部必验。按 [README](../../../README.md#快速开始)及[用例](tests.md)准备锁定依赖、编译工具和浏览器。逐系统、逐例核对命中项及退出码。未覆盖、执行失败或只有交叉检查均不得放行。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact`，按 HDBG-002、004、005 单跑 `ACP-006`、`acp_url_empty_and_message_only_fallback`、`ACP-031` | HDBG-001 至 HDBG-005 两包先红后绿，原文、错误类别、脱敏及诊断有界 |
| PV2 | `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2 --nocapture`，另跑 `cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux -- CMUX-004` | HDBG-006 至 HDBG-008 原 7 项及新增样本，按实际进程核对启动、全序列、审批字节、取消与回收 |
| PV3 | 完整执行 [HDBG-009](tests.md#hdbg-009-宿主配置缓存与诊断回归) 的五个测试目标、两个受管程序与指定过滤词 | HDBG-009 核对每组实际用例，缓存、静默、权限、诊断及恢复隔离均符合预期 |
| PV4 | [HDBG-010](tests.md#hdbg-010-独立驱动旧消费者与工程边界) 的隐私、监督、两示例、三组静态测试及三个独立工作区双配置，另跑 `cargo test --locked -p auriga-protocol` | HDBG-010 原消费者实际编译，核对依赖树、公开接口和跨语言协议无漂移 |
| PV5 | `node testing/suites/verify-suite.mjs --change redact-harness-debug-output`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | HDBG-010 在 Windows、macOS、Linux 记录构建和测试，核对 Chromium、WebKit、Rust 全工作区及供应链。Windows 按 CI 使用 `testing/ci/windows-owner.ps1`，Linux 按 CI 准备显示环境 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | tech、spec、r2_tech、r2_spec | [Lens-Security] [Lens-Harness] [Lens-Contract] [Lens-Platform] 嵌套输出、实收对照、协议和执行前提 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | R1 -> R2。pre-code HDBG-v1 R1 tech 通过，spec 指出 HD-S01。HDBG-v2（设计 `28CDECF37B14`，用例 `CECAFA77B8FB`）两项结构校验及两人增量复核通过。两位新 R2 独立核对目标映射、内联原文及双格式断言，绑定风险未发现新增高危，均通过 |
| 集成交付门禁 | tech、spec | [Lens-Security] [Lens-Harness] [Lens-Contract] [Lens-Platform] 实际差异、错误链、原文、实例与回收、失败证据 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | pending | 待锁定受测提交 |

## Main E2E

```yaml
mode: required
```

宿主适配器经真实运行库、协议连接和受管管道到两个受控程序。另以 Node 会话回归核对观察、恢复与隔离。使用临时登录环境和工作目录，不访问个人数据与厂商账号。成功、失败和超时均由夹具释放句柄，核查受管登记和系统进程后清理。

## Risks

仅检查包装器会漏掉内层，过滤辅助方法会掩盖额外请求。按设计进行双向对照，记录测试名、数量与分类，不记录原文。当前主机只有 Windows 原生运行环境，Linux 和 macOS 原生证据缺失会阻断集成，不以交叉编译替代。真实厂商调用沿用独立专项，不运行未经授权的真实回合。

R2 另发现上游 `harness-api/src/model.rs` 与 `protocol/src/commands.rs` 的审查目标独立打印仍会展开分支、提交哈希及标题。列入接口与上行协议模块的后续复核。本批结论仅适用于运行库启动配置和下行协议客户端。

## Handoff

按[提案](proposal.md)、[设计](design.md)和[用例](tests.md)在同一分支执行。首轮审查覆盖全部绑定风险。发生有效高危时由原提出者复核，再启动一次全新 R2。以干净的 `git rev-parse HEAD` 交付，独立测试者同时把逐例证据交两位审查者与主执行者。后续批次不得将本批未验项视为通过。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| HD-S01 | R1 spec | major | pre-code HDBG-v1 | 单独打印 `CodexReviewTarget` 会暴露分支、提交哈希与标题，须独立验证四类目标及父请求 | pre-code HDBG-v2 | closed | spec 复核设计与 HDBG-003 已覆盖双格式、嵌套、标题缺省及完整字节，tech 核对原生映射、编码顺序与内联交付无额外请求 |

## Verification Results

尚未生成受测提交。阶段 0 结果仅用于对照，独立验收尚未启动。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HDBG-001 至 HDBG-010 | tester | 待交接 | not-run | 待开发、自测和提交 |
