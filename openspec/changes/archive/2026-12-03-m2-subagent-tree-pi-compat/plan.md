# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包顺序推进并完成各子包自测与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：`tests.md` 已由不继承开发对话的独立 `openspec-tester` 子会话起草；编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP5` 在本地功能分支 `feat/m2-subagent-tree-pi-compat` 上串行推进以避免跨包接口写冲突。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m2-subagent-tree-pi-compat` 与 `npm run check:spec` 通过后，独立 `reviewer` 双视角 Tech/Sec + Spec/QA 按绑定 `[Lens-*]` 靶点审阅 6 份产物并完成受控两步收敛，在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定同一受测 `commit SHA`，由独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视）。

## Parallel Assessment

- `WP1`（`crates/contract` + `clients/`）被后续 `WP3`、`WP4`、`WP5` 消费，`WP2`（`crates/harness-driver`）与 `WP3`（`crates/transcript`）被 `WP5`（`crates/host`）装配消费，且 `WP4`（`crates/control-plane`）定义窄端口供 `WP5` 实现；因此按 `WP1 → WP2 → WP3 → WP4 → WP5 → WP6` 在单一工作区串行推进，确保每步编译与测试门禁清晰可测。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `auriga-contract` 扩展 `TimelineDelta`/`ApprovalCardPayload`、新增 `SubagentStatus`/`SubagentDelegationPayload`/`TurnPageDirectionWire`/`SubagentIndexEntry`/`TimelineHistoryItem`/`SessionHistoryPage`/`SessionSubagentsList`，同步 `wire_samples.json` 与 `contract.ts` 及前端正反类型测试（`PROT-011`、`PROT-012`、`SC1`） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `clients/tests/contract-types.test.ts` | 主子会话树结构化模型、只读分页强类型指令、样本前向兼容回归与 TS 零漂移（`auriga-contract` 零新增外部依赖） | `cargo test -p auriga-contract --locked && npm run check:web` |
| WP2 | 在 `auriga-harness-driver` 扩展 `InitializeResult.agent_info`（专用可扩展 `AgentInfo`）与协商摘要 `AcpNegotiatedInfo`，保障多 `sessionId` 通知/审批无损透传及 Pi 外部标准 ACP 无版本绑定兼容、未知委托 `-32601` 隔离与非 ACP 进程树回收（`ACP-007`、`ACP-008`、`SC5`） | none | coder | `crates/harness-driver/src/protocol.rs`, `crates/harness-driver/src/connection.rs`, `crates/harness-driver/src/lib.rs`, `crates/harness-driver/tests/acp_driver_integration.rs` | `AgentInfo`/能力保留、多 `sessionId` 透传、未知委托 `-32601` 隔离、非 ACP 快败回收及集成单测（保持零 `auriga-contract` 依赖） | `cargo test -p auriga-harness-driver --locked` |
| WP3 | 将 `auriga-transcript` 升级至 Schema v2（平滑迁移 v1、高版本只读拒启），落地 `session_subagents` 侧表、带 `subagent_session_id`/`delegation_json` 的 `transcript_events` 与复合索引、同事务更新与保留脏标的队列排空屏障 `flush_pending_keep_dirty`、`query_turns_page_scoped` / `list_subagents` 只读分页检索及硬删除回收（`TRNS-008`、`TRNS-009`、`SC3`） | WP1 | coder | `crates/transcript/src/schema.rs`, `crates/transcript/src/store.rs`, `crates/transcript/src/lib.rs`, `crates/transcript/tests/transcript_integration.rs` | `transcript.db` v2 迁移与侧表读写引擎、保留脏标预刷、主倒序/子正序隔离分页、嵌套检索、`has_history` 判定与硬删除清理测试 | `cargo test -p auriga-transcript --locked` |
| WP4 | 在 `auriga-control-plane` 新增 `ports::snapshot::SnapshotReadSource` 与 `SnapshotWriteSink::flush_pending_keep_dirty`，扩展 `ports::harness` 与 `ApprovalAuditRecord`，实现唯一根 `SessionActor` 主子定序与 `0ms` 子审批登记/按子隔离 fail-close、可靠身份防伪造守卫、`ingress::session` `AnchorMeta` 元数据合并保真，以及 `app`/`ops`（`CommandDurability::Ephemeral`）只读分页编排与越权拦截，并同步更新 `tests.rs`（`SESS-011`、`SESS-012`、`SESS-013`、`APPR-004`、`SC2`、`SC4`） | WP1, WP3 | coder | `crates/control-plane/src/ports/snapshot.rs`, `crates/control-plane/src/ports/harness.rs`, `crates/control-plane/src/ports/control_store.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/ingress/session.rs`, `crates/control-plane/src/tests.rs`, `crates/control-plane/src/m2_tests.rs` | 控制面主子树统一执行体、`0ms` 子审批、`SnapshotReadSource` 只读端口、交错合并保真、四层单向依赖零退化测试与 `tests.rs` 契约更新 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| WP5 | 在 `auriga-host` 落地 `control.db` v2→v3 迁移（`approval_audit.subagent_session_id`）、`HostSnapshotRecoveryAdapter` 实现 `SnapshotReadSource`、`HostHarnessAdapter` 主/子事件与 `AURIGA_PI_ACP_CMD` 映射、升级 `mock_acp_harness` 并落地 `m2_subagent_pi_e2e.rs`（含 `0ms` 子审批、`StreamLagged` 补齐重续、脱敏审计、Release `<= 200 ms` 零进程首屏基准与 L6 探针）（`ACP-008`、`ACP-009`、`SESS-011`~`SESS-013`、`APPR-004`、`APPR-005`、`SC2`~`SC5`） | WP2, WP3, WP4 | coder | `crates/host/src/control_store.rs`, `crates/host/src/snapshot_adapter.rs`, `crates/host/src/harness_adapter.rs`, `crates/host/src/runtime.rs`, `crates/host/tests/mock_acp_harness.rs`, `crates/host/tests/storage_integration.rs`, `crates/host/tests/m2_collab_approvals.rs`, `crates/host/tests/m2_subagent_pi_e2e.rs` | 宿主端到端闭环、v2→v3 在线备份迁移、跨进程多子/Pi 模拟闭环、Release 200ms 基准与 L6 探针 | `npm run check && npm run build:rust` 与 Release 基准 `PV6` |
| WP6 | 锁定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与双视角检视，闭环全部发现并回填摘要收口（`PROT-011`~`PROT-012`、`ACP-007`~`ACP-009`、`TRNS-008`~`TRNS-009`、`SESS-011`~`SESS-013`、`APPR-004`~`APPR-005`） | WP1, WP2, WP3, WP4, WP5 | tester & reviewer | `openspec/changes/m2-subagent-tree-pi-compat/plan.md`, `openspec/changes/m2-subagent-tree-pi-compat/tasks.md` | 绑定受测 `commit SHA` 的 `Verification Results` 摘要、问题闭环及集成交付门禁 `passed` | `npm run check:spec && npm run check && npm run build:rust` 与 `PV6` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先冻结 `auriga-contract` 与 `contract.ts` 主子结构与只读指令真源 | `cargo test -p auriga-contract --locked && npm run check:web` |
| 2 | WP2 | 在保持零 `auriga-contract` 依赖前提下完成 `auriga-harness-driver` 协议透传与 Pi 兼容增强 | `cargo test -p auriga-harness-driver --locked` |
| 3 | WP3 | 基于 WP1 类型模型交付 `transcript.db` v2 侧表与主/子隔离只读分页引擎 | `cargo test -p auriga-transcript --locked` |
| 4 | WP4 | 基于 WP1/WP3 契约在 `auriga-control-plane` 交付唯一根 `SessionActor`、`0ms` 子审批与 `SnapshotReadSource` 编排 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 5 | WP5 | 在 `auriga-host` 装配全部适配器、升级跨进程模拟桩并运行端到端闭环、Release 基准与 L6 探针 | `npm run check && npm run build:rust` 与 `PV6` |
| 6 | WP6 | 锁定集成 `commit SHA` 交独立 `tester` 与 `reviewer` 并行执行集成交付门禁 | `npm run check:spec && npm run check && npm run build:rust` 与 `PV6` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 规范、增量格式、四列映射覆盖率、相对链接与计划/任务双向绑定 0 错误通过 |
| PV2 | `cargo test -p auriga-contract --locked && npm run check:web`（仓库根目录） | `PROT-011`、`PROT-012`、`ts_bindings` 契约零漂移与前端正反类型及边界扫描全绿 |
| PV3 | `cargo test -p auriga-harness-driver --locked`（仓库根目录） | `ACP-007`、`ACP-008` 下行驱动协商、未知委托 `-32601` 隔离、4 MiB 防 OOM 与非 ACP 进程树回收全绿 |
| PV4 | `cargo test -p auriga-transcript --locked`（仓库根目录） | `TRNS-008`、`TRNS-009`（v2 迁移、高版本拒启、`session_subagents` 侧表、主倒序/子正序隔离分页、硬删除）及既有 `TRNS-001`~`007` 全绿 |
| PV5 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked`（仓库根目录） | `SESS-011`~`SESS-013`（控制面范围）、`APPR-004`、`compile_fail` doctests 及四层单向目录静态门禁全绿 |
| PV6 | `cargo build --release -p auriga-host --locked && cargo test --release -p auriga-host -- --ignored sess_013_ --test-threads=1 --nocapture`（仓库根目录） | `SESS-013` Release 串行实测：跨重启零活跃进程下命中有效快照首屏 `SessionHistoryPage` + `SessionSubagentsList` 延迟 `<= 200 ms` 且 Harness 进程启动数 `== 0` |
| PV7 | `cargo test -p auriga-host -- --ignored acp_009_real_codex_acp_probe --locked` 与 `cargo test -p auriga-host -- --ignored acp_009_real_pi_acp_probe --locked`（仓库根目录，按环境） | `ACP-009`：Codex 侧需 `AURIGA_CODEX_ACP_CMD` + 认证，Pi 侧需 `AURIGA_PI_ACP_CMD`；各自缺失时显式 `panic!` 防假阳性并严格记 `not-run` |
| PV8 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、7-Crate 依赖方向门禁、全量单测/文档测试及二进制构建通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 reviewer（Tech/Sec `f920882e` + Spec/QA `c33d92e2` + R2 冷启动 `a3e8f766`） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]` 主子定序与可靠身份红线、`0ms` 子审批内存同步路由、`AnchorMeta` 合并保真、`transcript.db` v2 & `control.db` v3 只前进迁移与高版本零字节拒启、零进程快照读取边界、`auriga-harness-driver` 零 `auriga-contract` 依赖与 Pi 外部 ACP `-32601` 隔离、`tests.md` 覆盖与防假阳性 | `node testing/suites/verify-suite.mjs --change m2-subagent-tree-pi-compat` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 (f920882e, c33d92e2) -> R2 (a3e8f766, clean-pass)`: R1 全部 10 项发现均已修复并经原审阅者核销关闭，冷启动 R2 裁定出口 ① `0 findings / clean-pass` 放行编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（R1 Tech/Sec `314a23e0` + R1 Spec/QA `7047b1bb` + R2 冷启动 `67f71b98`） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]` 受测集成 `commit SHA` 全量 `git diff`、依赖方向与 `compile_fail` 边界、`0ms` 子审批与 `StreamLagged` 闭环断言真实性、敏感正文脱敏、Release 200ms 基准与 `Verification Results` 真实性 | 全部有效高危问题在新 commit 达成两步收敛闭环 | passed | `R1 (314a23e0 clean-pass; 7047b1bb 8 findings closed) -> R2 (67f71b98, clean-pass)`: 在提交 `699604895d8778e030f62238ed700de4b98a3263` 上完成 R1 全量核销闭环及冷启动 R2 `0 blocker / 0 major / 0 minor` Clean-Pass |

## Main E2E

```yaml
mode: required
```

- **真实入口**：`InProcessProtocolClient`（`LocalOwner`）与经 `TrustGate` 预授权的 `RemoteClient` 接入装配真实 `SqliteControlStore`（v3）、`TranscriptStore`（v2）、`HostSnapshotRecoveryAdapter` 与 `HostHarnessAdapter` 的 `HeadlessHost`，拉起仓库内确定性跨进程模拟 ACP stdio 子进程桩（覆盖主子并发交错、`0ms` 子审批、嵌套二级子委派、无身份工具结果与 Pi 风格受限 ACP `-32601` 模式），端到端验证主子会话树定序、跨连接抢批、`StreamLagged → SessionHistoryPage → Subscribe` 恢复及跨重启零进程 ≤ 200 ms 首屏；`ACP-009` 提供可配置真实 Codex / Pi ACP L6 探针。
- **数据隔离与清理验证**：所有测试均在独立随机临时 `--data-dir`、`--log-dir` 与工作区目录执行，绝不触碰用户真实本地目录或 `~/.codex`/`~/.pi` 数据；用例结束或异常退出时确认全部连接断开、受管进程及孙进程 PID 归零、双轨 SQLite 写线程退出与 `host.lock` 释放后再清理临时目录。

## Risks

- **`IndexedStreamCoalescer` 跨多子交错合并与游标补齐顺序边界**：若 `AnchorMeta` 未随合并槽位正确保留 `subagent_session_id` 与 `delegation`，合并帧可能丢失子会话归属；针对 `StreamLagged` 后只读 `SessionHistoryPage` 与重续 `Subscribe` 游标之间存在 `50 ms` 批量落盘窗口的问题，已冻结在 `SessionHistoryPage` 内置保留脏标的预刷屏障 `flush_pending_keep_dirty` 并返回 `persistedWatermarkSeq` 对齐衔接。
- **Pi 外部标准 ACP 适配器差异与本地环境变量缺失**：Pi 的外部 ACP 服务端形态随外部适配器演进，严禁硬编码 Pi 版本或回退到 Pi RPC；本地 Windows 11 未配置 `AURIGA_CODEX_ACP_CMD` / `AURIGA_PI_ACP_CMD` 时，`ACP-009` 须如实记 `not-run` 而不冒充通过。
- **Windows 环境无法执行 `#[cfg(unix)]` 原生路径**：`auriga-platform` 的 Unix 分支不在本机运行，继续由远端 GitHub Actions `ubuntu-latest` / `macos-latest` CI 核验。

## Handoff

- **功能分支**：`feat/m2-subagent-tree-pi-compat`（基线自 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m2-subagent-tree-pi-compat/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：编码前门禁在 `## Code Review` 标 `passed` 后方允许启动编码；`coder` 完成 `WP1`~`WP5` 并勾选 `1.x`~`5.x` 任务后，提交干净受测集成 `commit SHA`（保持 `6.1 WP6` 为 `- [ ]`），随即将同一 `commit SHA` 交接给不继承开发对话的独立 `tester` 与独立 `reviewer` 并行执行集成交付门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-TS-01 | R1 Tech/Sec（`f920882e`） | major | pre-code | `InitializeResult.agent_info` 复用 `ClientInfo` 会丢失 `title` 与扩展字段并在缺省 `version` 时误拒连 | pre-code（改用可扩展 `AgentInfo` 并重导出） | closed | 原 R1 Tech/Sec（`f920882e`）核销关闭 |
| R1-TS-02 | R1 Tech/Sec（`f920882e`） | major | pre-code | `SessionHistoryPageParams` / `SessionSubagentsListParams` 及 `Result` 缺 `#[serde(default)]` 导致省略键失配 | pre-code（统一补齐 `#[serde(default, skip_serializing_if = "Option::is_none")]`） | closed | 原 R1 Tech/Sec（`f920882e`）核销关闭 |
| R1-TS-03 | R1 Tech/Sec（`f920882e`） | minor | pre-code | 空串 `subagent_session_id`/`parent_session_id` 防混淆守卫与子轮次归属需定案 | pre-code（补入 `design.md` §1.3/§2.1/§3.2） | closed | 原 R1 Tech/Sec（`f920882e`）核销关闭 |
| R1-TS-04 | R1 Tech/Sec（`f920882e`） | minor | pre-code | `HostHarnessAdapter` 反向审批共享 `root_native_session_id` 时序与 `CommandDurability` 枚举名对齐 | pre-code（明确 `Arc<OnceLock<String>>` 与 `Ephemeral`） | closed | 原 R1 Tech/Sec（`f920882e`）核销关闭 |
| R1-SQA-01 | R1 Spec/QA（`c33d92e2`） | blocker | pre-code | `WP4` 写范围遗漏 `crates/control-plane/src/tests.rs` 导致 `schema_version` 与 `Delta` 字段必编译失败 | pre-code（纳入 `WP4` Write Scope 与 `tasks.md`） | closed | 原 R1 Spec/QA（`c33d92e2`）核销关闭 |
| R1-SQA-02 | R1 Spec/QA（`c33d92e2`） | blocker | pre-code | `SESS-012` 存在 `50ms` 异步批量落盘窗口丢帧与假阳性竞态 | pre-code（新增 `flush_pending_keep_dirty` 非清脏预刷屏障与 `persistedWatermarkSeq` 并在 mid-turn 触发） | closed | 原 R1 Spec/QA（`c33d92e2`）核销关闭 |
| R1-SQA-03 | R1 Spec/QA（`c33d92e2`） | blocker | pre-code | `ACP-009` 单函数“与/或”前提存在半边静默跳过风险 | pre-code（拆分为独立 `acp_009_real_codex_acp_probe` 与 `acp_009_real_pi_acp_probe`） | closed | 原 R1 Spec/QA（`c33d92e2`）核销关闭 |
| R1-SQA-04 | R1 Spec/QA（`c33d92e2`） | major | pre-code | 根 `parent_session_id` 归一化、`HarnessStreamEvent` 签名与 `validate_approval_audit_record` 空串语义未冻结 | pre-code（在 `design.md` §2.2/§3.2 全部冻结） | closed | 原 R1 Spec/QA（`c33d92e2`）核销关闭 |
| R1-SQA-05 | R1 Spec/QA（`c33d92e2`） | major | pre-code | `SESS-011` 合并断言、`SESS-013` `resume_calls`/冷首屏界定与 `APPR-004` 按子裁剪审批缺失防假阳性条款 | pre-code（在 `design.md` §3.2 与 `tests.md` 补齐） | closed | 原 R1 Spec/QA（`c33d92e2`）核销关闭 |
| R1-SQA-06 | R1 Spec/QA（`c33d92e2`） | minor | pre-code | `CommandDurability::Ephemeral` 对齐、`AURIGA_PI_ACP_ARGS` 切分、`Unavailable` 降级与 `PendingAnchor` 粘滞保留 | pre-code（在 `proposal.md`、`design.md` 与 `tests.md` 补齐） | closed | 原 R1 Spec/QA（`c33d92e2`）核销关闭 |
| RV-WP6-A-01 | R1 Tech/Sec（`314a23e0`） | minor | `38ae5e6` | `control-plane` `session_history_page` 的 `turns_per_page` 上限未按 `design.md` 钳位至 `50` | `6996048`（在 `control-plane/src/app/mod.rs` 与 `snapshot_adapter.rs` 统一 `clamp(1, 50)`） | closed | 原 R1 Tech/Sec（`314a23e0`）核销关闭 |
| RV-WP6-A-02 | R1 Tech/Sec（`314a23e0`） | minor | `38ae5e6` | `handle_cursor_stream_delta` 中先插 `meta_by_anchor` 再 `GenerationReset` 或先插入可能引发旧代际元数据微扰 | `6996048`（调整顺序为先 `coalescer.push` 命中重置即清空 `meta_by_anchor` 后插入，并过滤空白 `subagent_session_id`） | closed | 原 R1 Tech/Sec（`314a23e0`）核销关闭 |
| R1-SQA-DEL-01 | R1 Spec/QA（`7047b1bb`） | major | `38ae5e6` | `turns_per_page` 上限未在控制面 `app/mod.rs` 按 `[1, 50]` 钳位并缺少边界单测 | `6996048`（统一 `.clamp(1, 50)` 并于 `m2_tests.rs` 断言 `None -> 10`、`Some(999) -> 50`） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-02 | R1 Spec/QA（`7047b1bb`） | major | `38ae5e6` | `session_history_page` 与 `session_subagents_list` 对不存在 `session_id` 未检 `control_store.get_session` 返回 `InvalidRequest` | `6996048`（在 `app/mod.rs` 补齐 `get_session` 存在性校验与 `m2_tests.rs` 断言） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-03 | R1 Spec/QA（`7047b1bb`） | major | `38ae5e6` | `sess_013_mid_turn` 缺 `StreamLagged -> SessionHistoryPage -> Subscribe(persistedWatermarkSeq)` 完结回合验证及 `HostSnapshotReadAdapter::unavailable()` 单测 | `6996048`（补齐完整 mid-turn 重续链路校验及 `trns_host_read_adapter_unavailable_fails_closed`） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-04 | R1 Spec/QA（`7047b1bb`） | minor | `38ae5e6` | `sess_011` 合并断言缺少 `SubagentDelegation` 载体与 `Replace` 粘滞验证 | `6996048`（在 `m2_tests.rs` `sess_011` 补入 `SubagentDelegation` 交错合并验证） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-05 | R1 Spec/QA（`7047b1bb`） | minor | `38ae5e6` | `PV6` 基准用例缺少子委派/子历史种子及 `HostStatus.active_sessions == 0` 断言 | `6996048`（补入 `del-pv6`/`sub-pv6` 种子及 `HostStatus` 断言） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-06 | R1 Spec/QA（`7047b1bb`） | minor | `38ae5e6` | `acp_009_real_codex_acp_probe` 缺少 `~/.codex/auth.json`、`HeadlessHost` 短回合与日志脱敏断言 | `6996048`（补齐 `~/.codex/auth.json` 校验、`HeadlessHost` 回合及日志脱敏） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-07 | R1 Spec/QA（`7047b1bb`） | minor | `38ae5e6` | `ACP-008` PID 文件断言存在缺失文件或不足两 PID 时的跳过退路 | `6996048`（改为读取失败立即 `panic!` 且强制 `nums.len() == 2`） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |
| R1-SQA-DEL-08 | R1 Spec/QA（`7047b1bb`） | minor | `38ae5e6` | 顶部文档注释、`proposal.md`/`design.md` 适配器命名与 `contract-types.test.ts` 字段引用未同步 | `6996048`（全量对齐并同步修正 `ACP-007` 并发序 flakiness） | closed | 原 R1 Spec/QA（`7047b1bb`）核销关闭 |

## Verification Results

- 受测版本：`699604895d8778e030f62238ed700de4b98a3263`（分支 `feat/m2-subagent-tree-pi-compat`）
- 执行者与环境：独立 `openspec-tester`（`e138fa42-8244-45de-9f34-2b1a0da5f1cc`），Windows 11（本机未设置 `AURIGA_CODEX_ACP_CMD` 与 `AURIGA_PI_ACP_CMD`）；原始日志文件位于被 `.gitignore` 忽略的 `testing/runs/m2-subagent-tree-pi-compat/` 目录。
- 验证命令及退出码：
  - `npm run check`：退出码 `0`（含 `check:spec` 通过、`check:web` 8/8 通过、`rustfmt`、`clippy -D warnings`、Rust 全工作区单元与集成测试 125 passed / 0 failed / 5 ignored、doctests 14 passed）
  - `npm run build:rust`：退出码 `0`
  - `cargo build --release -p auriga-host --locked` 与 `cargo test --release -p auriga-host --no-run --locked`：退出码 `0`
  - `cargo test --release -p auriga-host -- --ignored sess_013_ --test-threads=1 --nocapture`：退出码 `0`（`PV6_COLD_FIRST_SCREEN_MS=2` ms，满足 `<= 200 ms` 红线）
  - `cargo test -p auriga-harness-driver --test acp_driver_integration --locked -- ACP-007` 连续 3 次复测均以退出码 `0` 通过

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-011 | e138fa42 | `6996048` | pass | `auriga-contract` 16 passed（含 `prot_011`、v1 `wire_samples.json` 回归与 `Unknown` 兜底） |
| PROT-012 | e138fa42 | `6996048` | pass | `ts_bindings` 零漂移通过，`npm run check:web` 8 passed（含 `contract-types.test.ts` 正反类型断言） |
| ACP-007 | e138fa42 | `6996048` | pass | `acp_driver_integration` `ACP-007` 全通过且连续 3 次复测稳定（`auriga-harness-driver` 零 `auriga-contract` 依赖） |
| ACP-008 | e138fa42 | `6996048` | pass | `acp_driver_integration` `ACP-008` 与 `m2_subagent_pi_e2e` `acp_007_008_*` 通过（Windows 11 实测；`#[cfg(unix)]` 分支待 Linux/macOS CI 验证） |
| ACP-009 | e138fa42 | `6996048` | not-run | 本机未配置 `AURIGA_CODEX_ACP_CMD` 与 `AURIGA_PI_ACP_CMD`，两独立 `#[ignore]` 探针内置缺失显式 `panic!` 防假阳性 |
| TRNS-008 | e138fa42 | `6996048` | pass | `transcript_integration` `TRNS-008` 通过（v2 建库、v1→v2 单事务迁移、`user_version=99` 零字节 SHA-256 拒启） |
| TRNS-009 | e138fa42 | `6996048` | pass | `transcript_integration` `TRNS-009` 通过（`session_subagents` 同事务多次委派、主倒/子正分页、`has_history`、硬删除与零子进程） |
| SESS-011 | e138fa42 | `6996048` | pass | `control-plane::m2_tests` `sess_011`（2 帧 `coalesced == true`、粘滞 `Replace`）与 `m2_subagent_pi_e2e::sess_011` 全通 |
| SESS-012 | e138fa42 | `6996048` | pass | `control-plane::m2_tests` `sess_012` 与 `m2_subagent_pi_e2e::sess_013_mid_turn_*` 通过（保留脏标刷盘、`StreamLagged` 连续重续） |
| SESS-013 | e138fa42 | `6996048` | pass | `control-plane::m2_tests` `sess_013`、不可用 fail-closed 与 Release `PV6`（实测 `PV6_COLD_FIRST_SCREEN_MS=2` ms，`active_sessions=0`，零子进程）全通 |
| APPR-004 | e138fa42 | `6996048` | pass | `control-plane::m2_tests` `appr_004` 与 `m2_subagent_pi_e2e::sess_011/sess_012` 通过（`0ms` 子审批登记、先到唯一裁决、按子/父隔离关闭） |
| APPR-005 | e138fa42 | `6996048` | pass | `storage_integration` v2→v3 迁移 + `m2_subagent_pi_e2e::appr_004_005_*` 通过（双实现空串拒绝、先审计后回送与零秘文泄漏） |

- 合并后在 `main` 提交 `e403976c`，Linux/macOS 的 `ACP-008` 与 M2-2 主子会话、审批及历史分页自动化用例通过。Windows Release 的 `SESS-013` 复测通过，冷快照首屏为 `3 ms`，活跃会话数和 Harness 启动数均为 `0`。证据见 `testing/runs/m1-m2-main-e403976c/sess-013-windows.log`。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
- 同一提交的 Windows `ACP-009` Codex 探针通过。严格的真实回合、进程回收与脱敏证据见 `DAEM-007` / `ACP-020`。Pi 使用 `pi-acp` 0.0.35 与 Pi CLI 1.6.0，内置握手探针通过，临时验收探针另实测 ACP v1、真实模型有序输出 `OK`、协议回包唯一 `end_turn`、进程树回收与日志脱敏。证据见 `testing/runs/m1-m2-main-e403976c/acp-009-codex-windows.log` 与 `testing/runs/m1-m2-main-e403976c/acp-009-pi-turn-windows-wire.log`。
- PR 提交 `5e5d806a` 的 Linux/macOS Release `SESS-013` 均通过，冷快照首屏分别为 `1 ms` / `4 ms`，均为零 Harness 进程启动。Linux/macOS 真实适配器回合仍为 `not-run`。[补验 CI](https://github.com/lindongfang/Auriga/actions/runs/47051532462)
- Windows 使用 Codex ACP 2.13.0 与 Codex CLI 0.172.0 通过真实 `acp_009_real_codex_subagent_tree`，确认父子会话身份、各自模型文本和终态、事件序号、进程树回收及日志脱敏。标准 v2 紧邻委派的子审批、原审批 ID 和选项回传、越根拒绝由确定性回归通过。Pi ACP 0.0.35 仍未验证到带身份的委派或子审批。证据见 `testing/runs/m1-m2-main-e403976c/codex-subagent-host.log`。
- 在提交 `7dbf1873` 上，Windows 将真实 Codex ACP 适配器配置为 `INITIAL_AGENT_MODE=read-only`，以用户审批模式运行隔离临时工作区内的子会话。Auriga 发布归属于已登记子会话的审批卡，选择 `reject_once` 后回执 `applied=true`，原生 app-server 确认命令 `declined`，目标文件未写入，主动停机后进程树全部回收。此前等待拒绝后根回合自然收尾的探针曾超时，该行为未验收。脱敏证据见 `testing/runs/m1-m2-main-e403976c/codex-child-approval-host-confirmed.log` 与 `testing/runs/m1-m2-main-e403976c/codex-approval-native-host-confirmed.jsonl`。
- 合入 #253 后，在 `main` 提交 `b4762d36` 上使用 Windows、Codex ACP 2.13.0、Codex CLI 0.172.0 和隔离工作区复测。选择子审批 `allow_once` 后，Auriga 确认裁决生效，原生 app-server 回传 `accept` 且报告命令 `completed`，临时文件内容符合预期。父子模型输出分别归属对应会话，两回合自然结束，停机后受管进程全部回收。Release 探针耗时 `45.40 s`。脱敏证据见 `testing/runs/m1-m2-main-e403976c/codex-child-approval-allow_once-host-main253.log` 与 `testing/runs/m1-m2-main-e403976c/codex-child-approval-allow_once-native-main253.jsonl`。
- 同一环境下，子命令的原生审批只提供 `accept` 与 `cancel`，ACP 将后者标为 `reject_once`，未提供 `decline`。选择原始 ID `cancel` 后，命令为 `declined`，子回合为 `interrupted`。父会话使用有界等待并将子任务中断视为结束时，目标文件未写入，原生根回合报告 `completed`，Auriga 收到根 `turn_end` 和根模型标记，停机后受管进程全部回收。Release 探针耗时 `105.65 s`。普通父等待仍可能超时，绕过 Auriga 直连同一 ACP 适配器后也复现，拒绝后 `75 s` 内未收到根终态。脱敏证据见 `testing/runs/m1-m2-main-e403976c/codex-child-approval-reject-bounded-host-main253.log`、`testing/runs/m1-m2-main-e403976c/codex-child-approval-reject-bounded-native-main253.jsonl` 与 `testing/runs/m1-m2-main-e403976c/codex-child-approval-direct-reject-host-main253.log`。
- Windows 在宿主提交 `e4c7e41d` 补验 `ACP-009` 的真实 Pi 父子会话，使用 Pi 1.6.0、从 `48bd03fadacb625407a48d220f6d354cefc5b134` 构建的 `regadas/pi-acp` 和 npm 发行版 `pi-subagents` 0.86.0。一次异步委派收到两个不同子 ID，ACP v2 将两者挂在同一个根会话，每个 ID 各收到一条父到子消息和 `idle/end_turn`。Auriga 的订阅事件序号严格递增，两条子委派均由 `Running` 转为 `Completed` 并各有一个子终态，随后根回合自然结束，停机回收全部 5 个受管进程。父模型标记在根订阅中可见，两个子模型标记通过各自的 Pi 会话文件独立确认。该适配器的 ACP 流未单独发出子模型正文，本轮也未触发子会话审批。确认轮耗时 `15.31 s`，脱敏证据见 `testing/runs/m1-m2-main-e403976c/pi-v2-subagent-windows-confirmed-{host.log,wire.jsonl,model.jsonl}`。
- 在 Windows 使用同一套 Pi、适配器及扩展版本直接连接 ACP v2，单独对照无副作用的 Pi `ctx.ui.confirm`。根会话以 `rpc` 模式运行且有 UI，适配器发出一条带根 ID 的 `session/request_permission`，选择拒绝后 Pi 收到 `false`。真实异步子会话（两个 ACP 子 ID 均宣告并结束）中的确认探针以 `print` 模式运行、无 UI，确认调用返回 `false`，ACP 全程收到零条审批请求。真实 Pi 子审批仍未验收，需要外部运行时和适配器保留已登记子 ID，将原确认请求和裁决在 Pi 子会话与 ACP 间双向转发。脱敏证据见 `testing/runs/m1-m2-main-e403976c/pi-approval-windows-root-control.jsonl` 和 `testing/runs/m1-m2-main-e403976c/pi-approval-windows-child-control.jsonl`。
- 后续在 Windows 宿主提交 `048564a` 使用隔离的外部验证适配器，以两条相互独立的 `regadas/pi-acp`（`48bd03fa`）连接运行同一版本的真实 Pi 1.6.0 父、子进程。父模型发起委派后，适配器先发布真实子 ID，再转发该子进程通过 Pi RPC 发出的 `ctx.ui.confirm` 审批请求。Auriga 以同一子 ID 发布审批卡，分别提交原始选项 `no` 和 `yes`，真实子确认对应返回 `false` 和 `true`。两轮都有父子模型标记、按序且独立的父子终态，停机时各回收 5 个存活的受管进程。Release 两条验收耗时 `10.74 s` 和 `12.72 s`。该结果覆盖真实 Pi 审批到 Auriga 再回子进程的链路，适用于此验证适配器。上条记录中的现成 `pi-subagents` 组合仍缺子审批转发。脱敏证据见 `testing/runs/m1-m2-main-e403976c/pi-real-child-approval-{no,yes}-{host.log,wire.jsonl}`，本地探针源码见同目录的 `approval-closeout-probe/`。
- Windows 使用 Codex ACP 2.13.0 对照 Codex CLI 0.173.0 和 0.175.0-alpha.17。原普通等待提示词在两版均复现：`cancel` 已生效，原生命令为 `declined`、子回合为 `interrupted`，宿主的 82 秒回合时限内没有根终态。0.173.0 显式开启 `multi_agent_v2` 后仍复现，原生 `wait` 工具已返回，宿主的 100 秒回合时限内仍没有根终态。只读命令和临时项目执行规则对照也只观测到 `accept` / `cancel`，未获得原生 `decline`。0.173.0 的旧版 `wait_agent` 将 `Interrupted` 排除在最终状态之外。[Codex 状态判定](https://github.com/openai/codex/blob/rust-v0.173.0/codex-rs/core/src/agent/status.rs#L26-L30)
- 同一 Windows 环境使用 Codex CLI 0.173.0，提示父会话只调用一次普通 `wait`、省略 `timeout_ms` 并在该调用返回后完成根回合。Auriga 确认子审批 `cancel` 生效，原生命令未执行，目标文件未写入。原生子回合为 `interrupted`，根侧观测到一次 `wait` 完成及 `turn/completed`，Auriga 收到根模型标记和根终态，停机时回收全部 11 个存活受管进程。Release 探针耗时 `74.18 s`。该对照验证了单次等待后收尾，原等待条件仍可超时。脱敏证据见 `testing/runs/m1-m2-main-e403976c/codex-one-default-wait-{host.log,native.jsonl}` 和同目录的 `codex-*-ordinary-wait-*.{log,jsonl}`。
- #254 合入（`6bc5333b`）后，在 Windows 将 Pi 升至 1.7.0、`pi-subagents` 升至 0.90.0，使用同一 `regadas/pi-acp` 源码版本 `48bd03fa` 直连 ACP v2 复测。根会话发出一条审批请求，拒绝后 `ctx.ui.confirm` 返回 `false`。两个异步子 ID 均发布并正常结束，其中真实子会话的确认探针仍在无 UI 的 `print` 模式返回 `false`，ACP 未收到子审批请求。升级后的现成组合仍缺少子审批转发。脱敏证据见 `testing/runs/m1-m2-main-e403976c/pi-1.7-stock-approval-windows-{root,child}.jsonl`。
- 在 `main` 提交 `f5ceadfc` 的 Windows 宿主上，使用 Pi 1.7.0、`pi-subagents` 0.90.0 npm 发行包和 `regadas/pi-acp` `48bd03fa` 的隔离补丁复验现成组合。后台子会话通过 Pi `ctx.ui.confirm` 发起真实确认；适配器用运行 ID 和步骤索引匹配当前父回合已宣告的子会话，再发出 ACP v2 审批。Auriga 用该子 ID 发布审批卡，分别提交 `no`、`yes`，真实子会话分别收到 `false`、`true`。两轮的父子终态均到达，停机时各回收 4 个仍存活的受管进程。Release 两轮耗时 `33.72 s`、`22.64 s`，传输测试另确认错误令牌被拒绝及连接断开会撤销等待。该证据覆盖已打补丁的直接异步子任务确认。补丁、重放脚本与脱敏证据保存在 `testing/runs/pi-stock-child-approval-bridge/`，公开发行版仍待上游合入和发布。
- 问题关闭依据：R1 审查（`314a23e0`、`7047b1bb`）全部发现（`RV-WP6-A-01..02`、`R1-SQA-DEL-01..08`）已在提交 `6996048` 关闭并经原审阅者逐项核销；独立 `tester`（`e138fa42`）在 `6996048` 全量复测 `pass`；冷启动 R2 审查员（`67f71b98`）在 `6996048` 裁定 **Clean-Pass（0 blocker / 0 major / 0 minor）**。
