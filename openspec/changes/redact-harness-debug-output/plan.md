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
| 并行复核 | `node testing/ci/client-consumers.mjs` 六组合通过。`cargo test --locked --offline -p auriga-platform --all-features --lib process::spawner::tests::plat_104_all_handoffs_failed_then_scoped_retry -- --ignored --exact --test-threads=1` 独占回收测试 1 通过。在 WP3 后以单独目标目录 `cargo build --locked --offline -j 3 --release -p auriga-node --bin auri` 成功，SHA-256 `46C881DF6897273C8DA62021D8DDEDC15F30689E3E609B6616BA328A9D433654`。生产依赖仅含 10 个内部包，无 Client 或桌面图形依赖。只作为第 8 批前置对照，尚未验收安装和附着 |
| 工作区外接口 | `9c0f72cf` 上另建三个临时 Cargo 工程，独立 `cargo run --offline` 和 `cargo tree --locked --offline --edges normal` 均通过。协议库 Hello 往返、空帧、超长及无效帧拒绝正常，无网络、异步、数据库或日志依赖。扩展默认仅接口和调用方，启用 `runtime` 后带 Tokio 及其工具包，重复注册被拒绝。仅为第 7 批前置对照，见 `testing/runs/backend-baseline/standalone-api-consumers.txt` |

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
| 集成交付门禁 | tech、spec、integration_r2_tech、integration_r2_spec | [Lens-Security] [Lens-Harness] [Lens-Contract] [Lens-Platform] 实际差异、错误链、原文、实例与回收、失败证据 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | blocked | R1 -> R2。R1 `b7e17a80` 发现两组验收缺口。原提出者在 `fad65756` 和 `fd86034a` 分别关闭，复核实现通过。两位新 R2 在 `fd86034a04fbccdff6e9bfd7a4e0d974f04da34b` 核对修复上下游、绑定风险、tester 逐例报告和证据，独立实现检视均 passed。Windows 公告库在线更新已由接替角色在原提交同轮复核通过。Linux、macOS 原生未执行，必验项未齐 |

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
| HD-T01 | 集成 R1 tech | blocker | b7e17a80281a80e2fda6474d082467c6959fe215 | 首个终态即返回，关闭时未排空，迟到事件可漏检 | fad65756e33217c76c8c1ae1348dae29f462d930 | closed | tech 核对 tester 新报告，确认有界排空、三项反例和两次独立故障对照通过 |
| HD-S02 | 集成 R1 spec | blocker | b7e17a80281a80e2fda6474d082467c6959fe215 | 与 HD-T01 同源。普通回复仅判断非空，未核对增量次序及唯一终态 | fad65756e33217c76c8c1ae1348dae29f462d930 | closed | spec 核实缺段、重复终态分别触发失败，四组对照均为 89 帧、回收 20 个进程 |
| HD-T02 | 集成 R1 tech | major | b7e17a80281a80e2fda6474d082467c6959fe215 | 复用的敏感断言失败时回显表达式或实收原值 | fd86034a04fbccdff6e9bfd7a4e0d974f04da34b | closed | tech 复核三次增量，CMUX-004 公共读取函数的意外字段及真实超时现仅报类别，正常响应和恢复、审批字节检查保留，独立复算 11 项哈希一致 |
| HD-S03 | 集成 R1 spec | major | b7e17a80281a80e2fda6474d082467c6959fe215 | 与 HD-T02 同源。ACP-006、031、授权和 Codex 错误映射需固定断言消息 | fd86034a04fbccdff6e9bfd7a4e0d974f04da34b | closed | spec 核对原两份临时编译日志已去除 41、4 行命中内容。故障对照和二进制复核通过，授权拒绝与超长地址均无左右值 |

## Verification Results

开发对照以 `bd324c762e250600efc0a985a7d2630fc758fb39` 的生产代码为准。Windows 执行 `cargo test --locked --offline -p auriga-harness-protocol -p auriga-harness-runtime --lib --no-fail-fast -- redact` 返回 101。协议 11 过、15 失败（14 处敏感字段和 1 处授权主机），运行库 2 过、启动命令与注册表 2 失败。提示、回合及内联审查独立字节对照通过。标准输出与错误未命中合成标记，证据 `testing/runs/redact-harness-debug-output/red.txt`。开发对照不替代独立验收。

同版本执行 PV2 的 `driver_conformance` 与 PV1 的 ACP-006，分别 10 项和 1 项通过。按进程和原始输入核对，ACP 恢复三组共 16 帧，虚报 6，审批 6，取消 7。Codex 恢复 10 帧，审批 9，取消 11。每个 ACP 进程握手 1 次，Codex 各连接握手及确认各 1 次，创建和恢复后各 1 次模型列表，释放时按线程取消订阅。未格式化、先格式化两组默认 ACP 与声明式 ACP 各 3 帧，Codex 各 6 帧。声明式样本验证前缀及两参数、环境覆写和透传、内部通信线索剥离。记录见 `testing/runs/redact-harness-debug-output/red-wire.txt`、`red-acp006.txt`。

### 修复后开发验证

Windows，日志位于 `testing/runs/redact-harness-debug-output/`。生产差异限两包的格式化实现及说明。`RpcCorrelationId` 的 `Display` 与 `Debug` 同样只显示变体，原生关联与回复仍用原值。未改公开字段、序列化、启动逻辑、环境、锁文件或业务路由。回退单元包括本批两包差异、受管程序与断言、工作区外编译脚本和指南，保留失败证据，禁止重新交付原泄漏路径。

| 范围 | 主执行者结果及复现日志 |
| --- | --- |
| PV1 | `pv1-final.txt` 两包 `redact` 分别 26、4 通过，`pv1-acp006.txt`、`pv1-acp031.txt` 各 1 通过。原始扩展与大整数保留。最后收紧旧测试的失败提示后，`driver-libs-final.txt` 两包完整单测 63、116 通过，含授权链接、取消订阅及计划通知。格式和两包全目标 Clippy 通过 |
| PV2 | `pv2-wire.txt` 10 通过，`pv2-mux.txt` CMUX-004 实际执行 1 通过。逐帧、逐进程与修复前同一组断言一致，未增加额外请求。以上正反向测试日志未检出合成敏感标记 |
| PV3 | `pv3-host.txt` 五个宿主目标分别 4、7、2、2、1 通过，核对并发探测、配置、恢复、授权、静默和隔离 |
| PV4 | `pv4-*` 隐私 2、监督 6（另 1 个子进程入口忽略）、静态规则 14+7+18、公共协议 45 通过。两个示例退出 0，`node testing/ci/harness-consumers.mjs` 三个独立消费者双配置共 6 组通过 |
| PV5 | `pv5-spec.txt` 单变更 10 例及全局结构校验通过。`pv5-build.txt`、`pv5-rust.txt` 实际构建、格式、工作区 Clippy、测试与文档测试通过。Rust 标准测试输出累计 1751 次通过、40 次忽略（含重复运行），另有自定义入口 14+6+7 通过。全量检查后只调整旧测试失败提示，已按 PV1 复验。`pv5-web.txt` 前端单测 26 文件 206 通过，Chromium、WebKit 各 57 通过 |
| 平台 | `driver-cross.txt` 三个驱动包对 Linux x86_64 和 macOS arm64 目标静态检查通过。无对应原生执行环境，两个平台的 HDBG-001 至 HDBG-010 原生验收均为 not-run。真实厂商专项 not-run |
| 供应链 | `cargo deny --all-features --locked --offline check` 的公告、禁用项、许可证及来源检查通过，数据为 `9af89d8dc6de67777f9d58b78106c8add835ea2b`。`pv5-deny.txt` 与 `pv5-deny-retry.txt` 记录官方仓库连接超时及重置，公开接口所见 `65a1036c9f9dd0462391d097dc7c0933d33e7e65` 更新，旧缓存不作为在线检查通过依据 |

### 集成 R1 独立验收

Windows x86_64 MSVC，Rust 1.98.1，干净受测提交 `b7e17a80281a80e2fda6474d082467c6959fe215`。下表 SHA 为该提交的缩写。证据位于 `testing/runs/redact-harness-debug-output/`，见 `r1-test-handoff.txt`、`r1-test-status.txt` 和 `r1-test-scan.txt`。tester 逐例交接给主执行者、tech 与 spec，结论 blocked。Linux、macOS 各例均为 not-run，厂商实机专项未运行。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HDBG-001 | tester | b7e17a80 | passed | 两包 `redact` 26+4，修复前 17 项失败均已实际命中 |
| HDBG-002 | tester | b7e17a80 | failed | ACP-006 正向保真通过，失败消息含标记，HD-T02、HD-S03 |
| HDBG-003 | tester | b7e17a80 | failed | 四类审查目标及 11 类条目通过，失败消息同上 |
| HDBG-004 | tester | b7e17a80 | failed | 授权展示和交互正常路径通过，失败消息同上 |
| HDBG-005 | tester | b7e17a80 | failed | 错误映射、诊断、ACP-031 正常路径通过，失败消息同上。证据 `r1-test-hdt02-compiler.txt` |
| HDBG-006 | tester | b7e17a80 | passed | 参数、环境、输入一致。PV2 沙箱进程清单受限退出 101，原生复跑 10 项通过，13 份摘要与基线一致，共 89 帧、回收 20 个进程 |
| HDBG-007 | tester | b7e17a80 | not-run | 恢复与报文核对通过。完整事件序列及终态唯一性缺口 HD-T01、HD-S02 |
| HDBG-008 | tester | b7e17a80 | not-run | 审批、取消、回收及 CMUX-004 通过，终态唯一性缺口同上 |
| HDBG-009 | tester | b7e17a80 | passed | PV3 沙箱首组退出 101，Windows 原生复跑 4+7+2+2+1 通过 |
| HDBG-010 | tester | b7e17a80 | not-run | PV4 全部通过，Windows 规格、双内核、构建通过。交接时全量 Rust 在跑，主执行者随后确认 `r1-pv5-status.txt` 退出 0，待 tester 补核。原生三平台未齐 |

在线 `cargo deny` 更新 Git 连接重置。通过官方 API 获取 `65a1036c9f9dd0462391d097dc7c0933d33e7e65` 快照，在本地隔离浅副本核对五份变动文件、目录树 `ead1dc585aea80e7ef229b52a158bf096af9931a`、提交号和干净检出。`cargo deny --config target/verified-rustsec/deny.toml --all-features --locked --offline check` 四类通过。tester 独立校验对象、完整性与配置仅增加 `db-path`，见 `r1-test-supply.txt`。保留在线拉取失败记录。

### R1 修复开发验证

- HD-T01、HD-S02。用 `git archive` 在 `target/hdbg-reference/` 隔离 `bd324c76` 的生产代码，配 `b7e17a80` 的测试。按 `r1-event-reference.txt` 逐类确认宿主事件。仅在对照副本去掉 ACP 默认回复第二段、在宿主转发后追加重复终态，旧恢复测试仍报 1 通过，见 `r1-events-negative-before.txt`。入库修复逐事件比对，并在释放句柄后有界排空。新断言在两版本均通过 10 项受管测试和 3 项负例，13 条进程摘要一致，见 `r1-fix-events*.txt`。再分别注入缺段和重复终态，各退出 101，分别命中增量顺序和尾随事件断言，见 `r1-fix-negative-missing.txt`、`r1-fix-negative-duplicate.txt`。
- HD-T02、HD-S03。仅调整测试断言。隔离副本将 ACP-006 扩展大整数的期望值替换为错误标记，实际退出 101。输出中固定错误类别 1 次、合成标记及左右值 0 次，见 `r1-fix-negative-diagnostic.txt`。协议单测 63、三个自定义入口 14+6+7 通过，含 ACP-006、ACP-031。格式、两条受影响的 Clippy 及驱动包双目标交叉静态检查通过。见 `r1-fix-pv1-final.txt`、`r1-fix-clippy-*` 和 `r1-fix-cross.txt`。
- 本次修复相对 `b7e17a80` 仅涉及测试、方案与验证记录，未改生产代码。集成任务保持未完成，独立复验时核对原提交证据适用范围。

### 集成 R1 第一次增量复验

`fad65756e33217c76c8c1ae1348dae29f462d930`，Windows，tester 独立复验，tech、spec 已核对 `r1-retest-handoff.txt`、`r1-retest-binaries.txt` 和 `r1-retest-diagnostic-controls.txt`。结论仍为 blocked。两位原提出者分别关闭 HD-T01、HD-S02。48 处断言独立故障对照全部通过，但默认及全特性二进制仍有三处带样本的失败消息，HD-T02、HD-S03 保持 open。Linux、macOS 各例仍为 not-run。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HDBG-001 | tester | fad65756 | passed | 两包 `redact` 26+4，修复前 17 个失败项均命中 |
| HDBG-002 | tester | fad65756 | failed | 运行库 ACP 预览的正文和合成凭据两项遗漏 |
| HDBG-003 | tester | fad65756 | failed | Codex 审批理由原文仍在一处失败表达式中 |
| HDBG-004 | tester | fad65756 | passed | 授权展示、提问、链接和原有标记对照通过 |
| HDBG-005 | tester | fad65756 | passed | ACP-031、错误映射及诊断故障对照通过 |
| HDBG-006 | tester | fad65756 | passed | 参数、环境、原始输入及 ACP-006 通过 |
| HDBG-007 | tester | fad65756 | passed | 恢复、拒绝、完整事件顺序、终态唯一和关闭排空通过 |
| HDBG-008 | tester | fad65756 | passed | 审批、取消、兄弟隔离、回收、三项反例和 CMUX-004 通过 |
| HDBG-009 | tester | fad65756 | passed | 未改生产和宿主目标，核对旧证据哈希后复用 `b7e17a80` 的 16 项 |
| HDBG-010 | tester | fad65756 | not-run | Windows 工程项通过。补核 `b7e17a80` 全量 Rust 1751 次标准通过、40 次忽略、另 27 个自定义用例通过。前端、构建与 PV4 未受影响。新提交全特性 Clippy、两包单测、关联集成测试、规格与已核公告快照离线检查通过。保留在线 Git 失败与两平台原生缺口 |

依原问题继续修复三处遗漏和相关授权地址、原文比较、协议集成断言。`r1-label-tests.txt` 两包单测 63+116、协议集成 14+6+7 通过，`r1-label-clippy.txt` 两包严格静态检查通过。隔离副本分别反转审批理由、授权域名、预览正文及合成凭据断言，四处均按预期失败，固定类别合计 4 次、标记和左右值均为 0，见 `r1-label-controls.txt`。以上为开发对照，等待独立复验。

### 集成 R1 第二次增量复验

受测提交 `9c0f72cf3bf105f7863e306dddb55c213725170e`，Windows。tester、tech、spec 均核对 `r1-label-retest-handoff.txt`、`r1-label-retest-binaries.txt` 和 `r1-label-retest-controls.txt`。51 项故障对照均检出固定提示，敏感标记 0 次，13 个测试程序未命中原先识别的敏感诊断。HD-T01、HD-S02 维持关闭，HD-T02、HD-S03 保持 open。两平台原生各例仍为 not-run。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HDBG-001 | tester | 9c0f72cf | passed | 两包 `redact` 26+4，修复前失败的 17 项全部命中 |
| HDBG-002 | tester | 9c0f72cf | passed | ACP-006、预览正文和合成凭据正反向通过 |
| HDBG-003 | tester | 9c0f72cf | passed | 审批理由、原生决策、目标与嵌套检查通过 |
| HDBG-004 | tester | 9c0f72cf | failed | 第 7 个故障对照打印两行枚举比较值。无敏感内容，仍违反断言格式，spec 确认同一用例的超长地址断言也需处理 |
| HDBG-005 | tester | 9c0f72cf | passed | ACP-031、错误分类和事件流通过 |
| HDBG-006 | tester | 9c0f72cf | passed | ACP-006 重跑，参数及环境核对后沿用 `fad65756` |
| HDBG-007 | tester | 9c0f72cf | passed | 核对 `fad65756` 的恢复、完整序列和关闭排空 |
| HDBG-008 | tester | 9c0f72cf | passed | 沿用同版 89 帧及 20 个进程，重跑 CMUX-004。tech 另确认公共读取函数在意外字段和超时时可输出整帧与编号，原 51 项未覆盖，交付仍阻断 |
| HDBG-009 | tester | 9c0f72cf | passed | 复核 `b7e17a80` 的 16 项宿主证据 |
| HDBG-010 | tester | 9c0f72cf | not-run | Windows 两包默认及全特性各 63+116，集成三种特性各 14+6+7。全工作区严格 Clippy、格式、规格通过，复核旧版构建、双内核、Rust、独立消费者和供应链快照。保留在线拉取失败及两平台缺口 |

开发者对照 `9c0f72cf` 和修复后隔离副本，以含意外 `jsonrpc` 字段的报文经过模拟桩读入、指定响应超时、反转授权拒绝类别和超长地址判定分别触发故障。原版前两项各输出标记一次，后两项各输出两行左右值。修复后四次均退出 101、固定类别各一次，标记及左右值均为零，见 `r1-wire-controls.txt`。同一测试文件的实收字段、审批、配置和增量断言一并使用固定提示。协议单测 63 和共享连接集成 6 通过，拆出恢复结果比对后严格 Clippy 通过，见 `r1-wire-check-final.txt`、`r1-wire-clippy-final.txt`。未改生产。

### 集成 R1 第三次增量复验及 R2

`fd86034a04fbccdff6e9bfd7a4e0d974f04da34b`，Windows x86_64 MSVC，Rust 1.98.1。tester 与两轮审查者共同核对 `r1-wire-retest-handoff.txt`、`r1-wire-retest-controls.txt` 和 `r1-wire-retest-binaries.txt`。两位原提出者各自关闭剩余问题。两名全新 R2 审查者复核事件核对、回收和诊断修复上下游，核对 23+17+6 份日志及完整 Rust 日志哈希，未发现新增有效高危。生产实现自 `b7e17a80` 未变。下表为 tester 独立结论，未变部分列出复用来源。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HDBG-001 | tester | fd86034a | passed | 复核 `9c0f72cf` 启动命令、注册表与嵌套断言 |
| HDBG-002 | tester | fd86034a | passed | 重跑协议单测，ACP-006、运行库预览正反对照沿用 `9c0f72cf` |
| HDBG-003 | tester | fd86034a | passed | 协议单测与共享连接重跑，原生条目、审查目标与审批断言保留 |
| HDBG-004 | tester | fd86034a | passed | 授权拒绝、超长地址分别引入错误，两条均只印类别或样本序号。授权、提问、回退正常路径通过 |
| HDBG-005 | tester | fd86034a | passed | 错误和诊断单测通过。ACP-031 及事件流沿用 `9c0f72cf` |
| HDBG-006 | tester | fd86034a | passed | `fad65756` 实收参数、环境与输入，`9c0f72cf` 的 ACP-006 |
| HDBG-007 | tester | fd86034a | passed | `fad65756` 恢复、能力拒绝、完整事件次序、终态唯一与关闭排空 |
| HDBG-008 | tester | fd86034a | passed | 共享连接整组和 CMUX-004 单跑，意外字段、超时及正常编号匹配对照通过。`fad65756` 受管 10 项及事件负例 3 项，89 帧、回收 20 个进程 |
| HDBG-009 | tester | fd86034a | passed | `b7e17a80` 五组 16 项，宿主路径无改动 |
| HDBG-010 | tester | fd86034a | not-run | Windows 默认、全特性各 63+6，工作区全特性共享连接 6，五个程序旧模板零命中。复核 `b7e17a80` 的 PV4、PV5 与增量覆盖。Linux、macOS 原生未执行，在线 RustSec 更新失败 |

两平台各自 HDBG-001 至 HDBG-010 均为 not-run。主执行者在此提交重跑三包两目标交叉静态检查通过，编译缓存无法硬链接时使用复制。已核快照 `65a1036c` 离线四类通过。保留在线失败与真实厂商专项 not-run。补齐环境后按原用例及受测版本独立补验，不勾选集成任务，不归档。下一批按独立调用路径推进共享连接归属，回退时与本批分开。

### HDBG-010 在线供应链补验

受测版本仍为 `fd86034a04fbccdff6e9bfd7a4e0d974f04da34b`。原会话因系统中断不可恢复，原 tester `tester` 由 `hdbg_supply` 接替，原 R2 Tech/Sec `integration_r2_tech` 由 `hdbg_supply_review` 接替，原 R2 Spec/QA `integration_r2_spec` 由 `hdbg_supply_spec` 接替。三者同轮独立核实版本、原要求与新证据，只对该子项给出结论。

2026-12-15 在 Windows x86_64 MSVC 上从原提交隔离导出，复查 1683 个文件与提交对象一致。主执行者和接替 tester 分别执行 `cargo deny --all-features --locked check`，两次退出 0，公告、禁用项、许可证、来源四类均通过。tester 在 14:06:35 至 14:06:37（UTC+8）复验，公告库的 `FETCH_HEAD` 于该区间更新，工作副本、远端 HEAD 和 main 均为 `e38d1f9528843c0beafa140dfd9f646e74728dec`，完整性检查通过。两位接替 reviewer 独立核对原始归档、清单和日志，均确认本项 `passed`。

证据位于 `testing/runs/redact-harness-debug-output/` 的 `recover-manifest-fd86034a.txt`、`recover-online-fd86034a.txt`、`recover-db-fd86034a.txt` 和 `tester-recover-hdbg010-fd86034a.txt`。最后一份 SHA-256 为 `C0B17A90AD2954C26F94E3390C37B66BE48CEBD059029B2D9FBC77B9DA6EE277`。原在线失败与离线结果按原时点保留。只解除 RustSec 在线更新阻塞。Linux、macOS 各 10 项原生执行和跨平台 HDBG-010 仍为 `not-run`，集成交付 `blocked`，5.1 未勾选，未归档。
