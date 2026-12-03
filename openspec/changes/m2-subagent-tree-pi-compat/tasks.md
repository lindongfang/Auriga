# Tasks

## 1. WP1：协议契约与前端 TS 类型同步

- [x] 1.1 WP1 在 `crates/contract/src/lib.rs` 扩展 `TimelineDelta`（`subagent_session_id`、`delegation`）与 `ApprovalCardPayload`（`subagent_session_id`），新增 `SubagentStatus`、`SubagentDelegationPayload`、`TurnPageDirectionWire`、`SubagentIndexEntry`、`TimelineHistoryItem` 及 `SessionHistoryPage` / `SessionSubagentsList` 强类型指令与响应（含 `Unknown` 前向兼容兜底）；完成判据：`cargo test -p auriga-contract --locked` 全绿且 `crates/contract/Cargo.toml` 无新增外部依赖。
- [x] 1.2 WP1 更新 `crates/contract/tests/fixtures/v1/wire_samples.json` 与单元测试覆盖旧版省略字段兼容与新帧往返，运行 `AURIGA_UPDATE_TS_BINDINGS=1` 同步 `clients/packages/contract-client/src/generated/contract.ts`，并在 `clients/tests/contract-types.test.ts` 补齐正反类型（含 `// @ts-expect-error`）断言；完成判据：`PROT-011`、`PROT-012` 对应检查与 `npm run check:web` 全绿。

## 2. WP2：下行 ACP 驱动增强与 Pi 兼容边界

- [x] 2.1 WP2 在 `crates/harness-driver/src/protocol.rs`、`connection.rs` 与 `lib.rs` 增加专用可扩展 `AgentInfo`（`InitializeResult.agent_info`）与连接协商摘要 `AcpNegotiatedInfo` 并重导出，保障同一连接上主/子多 `sessionId` 通知与反向审批无损透传及未声明委托 `-32601` 隔离；完成判据：保持 `crates/harness-driver/Cargo.toml` 零 `auriga-contract` 依赖且 `cargo test -p auriga-harness-driver --lib --locked` 通过。
- [x] 2.2 WP2 在 `crates/harness-driver/tests/acp_driver_integration.rs` 补充 Pi 外部标准 ACP 无版本绑定兼容、未知委托 `-32601` 隔离、非 ACP / Pi RPC 拒连及派生孙进程彻底回收验证；完成判据：`ACP-007`、`ACP-008` 对应测试全绿（`cargo test -p auriga-harness-driver --locked`）。

## 3. WP3：`transcript.db` Schema v2、`session_subagents` 侧表与隔离分页

- [x] 3.1 WP3 在 `crates/transcript/src/schema.rs` 升级 `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 2`（含 v1→v2 单事务迁移、`session_subagents` 侧表、复合索引及高版本零字节拒启保护）；完成判据：`TRNS-008` 迁移、防降级及旧数据保留单测通过。
- [x] 3.2 WP3 在 `crates/transcript/src/store.rs`、`lib.rs` 与 `tests/transcript_integration.rs` 落地同事务维护 `session_subagents` 侧表（支持同一子身份多次委派独立并存及粘滞保留元数据）、保留脏标的队列排空屏障 `flush_pending_keep_dirty`、`query_turns_page_scoped` 主倒序/子正序隔离分页、`list_subagents` 嵌套检索与 `has_history` 判定，以及硬删除级联清除侧表与 `incremental_vacuum`；完成判据：`cargo test -p auriga-transcript --locked`（含 `TRNS-001`~`TRNS-009`）全绿。

## 4. WP4：控制面主子会话树统一 `SessionActor`、`0ms` 子审批与只读分页编排

- [x] 4.1 WP4 在 `crates/control-plane/src/ports/{snapshot,harness,control_store}.rs` 新增 `SnapshotReadSource`（及 `NoopSnapshotReadSource`）与 `SnapshotWriteSink::flush_pending_keep_dirty`、扩展 `HarnessPermissionRequest` / `HarnessStreamEvent` 与 `ApprovalAuditRecord.subagent_session_id`（同步 `InMemoryControlStore` v3 及空串拒绝校验），并更新 `crates/control-plane/src/tests.rs` 既有用例与 `FakeHarnessPort`（含 `resume_calls` 统计），保持四层单向目录与零 `auriga-transcript` 依赖；完成判据：控制面四层与工作区依赖门禁测试全绿。
- [x] 4.2 WP4 在 `crates/control-plane/src/domain/{session_hub,ops}.rs`、`app/mod.rs`、`ingress/session.rs`、`tests.rs` 与 `m2_tests.rs` 实现整棵主子会话树共驻唯一根 `SessionActor`（可靠身份防伪造、父 ID 归一化、多层嵌套子定序、`0ms` 子审批登记与 `SubagentTurnFinished` 按子隔离 fail-close）、修复 `AnchorMeta` 跨交错合并保留子会话及委派元数据、落地 `SessionHistoryPage`（含非清脏预刷对齐与 `persistedWatermarkSeq`） / `SessionSubagentsList` 零进程只读编排（`CommandDurability::Ephemeral`）及 `LocalAdmin`/`RemoteNotifier` 越权拒斥，并补齐并发与时序单测；完成判据：`cargo test -p auriga-control-plane --locked` 与 `--doc --locked` 全绿。

## 5. WP5：宿主适配、跨进程模拟桩升级与端到端/性能/L6 验收

- [x] 5.1 WP5 升级 `crates/host/src/control_store.rs` 至 v3（在线备份 + 单事务补齐 `approval_audit.subagent_session_id`，更新 `storage_integration.rs` 测试）、在 `snapshot_adapter.rs` 实现 `SnapshotReadSource` 与 `flush_pending_keep_dirty` 并于 `runtime.rs` 装配注入；完成判据：`cargo test -p auriga-host --test storage_integration --locked` 与既有 `DAEM-*` 测试全绿。
- [x] 5.2 WP5 升级 `crates/host/src/harness_adapter.rs`（`AURIGA_PI_ACP_CMD` / `AURIGA_PI_ACP_ARGS` 解析、精准主/子事件与委派边界映射、基于 `OnceLock` 的子审批直接路由）与 `crates/host/tests/mock_acp_harness.rs`，新建 `crates/host/tests/m2_subagent_pi_e2e.rs` 覆盖 `0ms` 子审批抢批与按子隔离关闭、多子交错合并保真（2 帧 `coalesced == true`）与 mid-turn `StreamLagged → SessionHistoryPage → Subscribe` 恢复、脱敏最小审计、Release `<= 200 ms` 冷重启首屏基准（`sess_013_` `#[ignore]`）及独立 L6 探针（`acp_009_real_codex_acp_probe` 与 `acp_009_real_pi_acp_probe` `#[ignore]`）；完成判据：`npm run check && npm run build:rust` 与 Release `PV6` 实测全绿。

## 6. WP6：集成验收与交付检视

- [ ] 6.1 WP6 固定本地工作分支干净受测集成 `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成集成验收（`tests.md` 全量执行、Release `PV6` 实测、L6/Unix 如实记录边界）与双视角收敛检视；完成判据：全部必需用例通过、全部有效 `blocker`/`major` 问题闭环，并将摘要与结果回填 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步 5 份增量规范至 `openspec/specs/<capability>/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m2-subagent-tree-pi-compat/` 并修正相对链接层级与同步 `README.md`、`docs/roadmap.md` → ③ 按主归属能力将 `PROT-011`~`012`、`ACP-007`~`009`、`TRNS-008`~`009`、`SESS-011`~`013`、`APPR-004`~`005` 合入 `testing/suites/<capability>/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec`、`npm run check` 与 `npm run build:rust` 校验全绿。
