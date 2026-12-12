# Plan

## Execution Model

从 `origin/main` 的 `acf80f73` 创建干净本地功能分支。主执行者整合，独立 tester 设计用例，独立 reviewer 审阅。各写入范围分离，编译与联调统一由主执行者安排。

## Parallel Assessment

WP1 与 WP2 可分别实现，WP3 复用宿主端的现有通道夹具，不并行编辑同一文件。完成开发后再锁定同一提交并行验收和检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 首帧、撤销及主题 | 无 | coder | `crates/control-plane/src/ingress/`、`crates/control-plane/src/domain/`、`crates/control-plane/src/app/mod.rs` | 首读前监听、取消与主题回归 | PV1 |
| WP2 | SC2 查询复用 | 无 | coder | `crates/control-plane/src/app/`、`crates/control-plane/src/ports/control_store.rs`、`crates/host/src/control_store.rs`、`crates/control-plane/src/m2_tests.rs` | 版本、索引、计数及失效验证 | PV1、PV2 |
| WP3 | SC3 真实通道 | WP1、WP2 | coder | `crates/host/tests/m4_remote_gateway_and_tls.rs` | 限内端到端回归 | PV2 |
| WP4 | SC1–SC3 集成验收 | WP1、WP2、WP3 | tester、reviewer | `openspec/changes/fix-watch-summary-refresh/` | 同一提交的门禁结论 | PV1–PV3 |

## Merge Order

主执行者串行整合 WP1 与 WP2 对应用层的改动，合入 WP3 后重跑控制面和宿主测试，最后交接 WP4。其他工作树共用系统构建目录，以下 Cargo 验证统一使用本工作树的 `--target-dir target`。首次运行宿主测试前先执行 `cargo test --locked --target-dir target -p auriga-host --test mock_acp_harness --no-run` 准备夹具。

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo test --locked -p auriga-control-plane` | SESS-051、SESS-052、SESS-053、SESS-054、SESS-055 及控制面回归通过 |
| PV2 | 根目录 `cargo test --locked -p auriga-host --lib --test m4_remote_gateway_and_tls issue_532` | SESS-054、SESS-056 实际执行通过 |
| PV3 | 根目录 `cargo fmt --all --check`、`cargo clippy --locked -p auriga-control-plane -p auriga-host --lib --tests -- -D warnings`、`npm run check:spec` | 格式、静态检查与全仓规格通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] [Lens-Security] 首帧、覆盖、授权和版本边界 | 双校验通过且独立审查收敛 | passed | R1 审阅基线 `acf80f73` 与六份产物，双校验通过。核对首读前监听、慢端取消和授权复核、目录失效、实时能力优先级及 SESS-051 至 SESS-056 断言，0 findings。 |
| 集成交付门禁 | 独立 reviewer 与 tester | [Lens-Contract] [Lens-Security] 发送前复核、存储失效、真实断言 | 同一干净提交验收及审查通过 | passed | `8b2f7f63a7a32c757ba847353c7f10d48d449079` 独立验收全过，R1 核对真实差异、红绿测试、持久化与权限边界，0 findings。 |

## Main E2E

```yaml
mode: required
```

以临时宿主目录、独立本机管道和回环地址端口，走真实 Hello 与远程设备授权，多端核对摘要后关闭连接和宿主。

## Risks

大帧风险独立跟进。测试使用受控阻塞和计数，防止额外写入掩盖丢失窗口。无下行请求，不涉及真实厂商账号。

## Handoff

在 `codex/issue-532-watch-summary` 的干净开发提交上，按本目录产物独立检视与验收。日志保存在 `testing/runs/fix-watch-summary-refresh/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

开发阶段在旧的首帧和查询实现上复现 SESS-051 仅一次写入后等待超时，SESS-053 两个观察者加一次默认列表读取会话表 3 次。原始证据见 `testing/runs/fix-watch-summary-refresh/red.log`。

受测提交为 `8b2f7f63a7a32c757ba847353c7f10d48d449079`，独立 tester 在 Windows 干净工作树执行 PV1（135 个单元测试及 14 个文档测试）、定向重测（9 项）及 PV2（1 个存储测试和 1 个跨通道集成测试），退出码均为 0。主执行者复核 PV3 全过。日志在 `testing/runs/fix-watch-summary-refresh/`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SESS-051 | tester | 8b2f7f63 | passed | 三主题首帧背压与摘要首读中一次写入，修订号从 1 到 2。 |
| SESS-052 | tester | 8b2f7f63 | passed | 快端三帧与慢端两帧最终一致。取消、撤销、退订与同名重订通过。 |
| SESS-053 | tester | 8b2f7f63 | passed | 两端加默认列表各表读一次，含归档另读一次，设备与网关无摘要唤醒，改名后各补读一次。首帧单端 1569、双端共 3138 字节，更新单端 1573、双端共 3146 字节，均按 JSON 计量。 |
| SESS-054 | tester | 8b2f7f63 | passed | 两库七类目录写入失效，跨版本读取不污染缓存，故障后可重试，无版本逐次读。 |
| SESS-055 | tester | 8b2f7f63 | passed | 保留与实时能力不被默认值覆盖，读取零启动和恢复，管理端与中继均遭拒。 |
| SESS-056 | tester | 8b2f7f63 | passed | Windows 管道与固定公钥的 TLS 1.3 WSS 快照一致，重订从 1 开始，撤销后远端 Goodbye 关闭，本机继续到 3。 |

无未关闭问题。真实 SQLite、临时目录和测试密钥，使用模拟驱动。未验证其他平台、真实模型、前端和超限帧解决方案。
