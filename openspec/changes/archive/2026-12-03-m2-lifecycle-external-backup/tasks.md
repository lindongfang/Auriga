# Tasks

## 1. WP1 契约真源、ACP 驱动与快照水位

- [x] 1.1 WP1 在 `crates/contract` 新增 `session_list`、`session_archive`、`session_delete_hard`、`external_sessions_list`、`external_session_preview`、`external_session_prompt`、`host_backup_create` 与 `SessionSummary.archived`，更新 `wire_samples.json` 与 TS 契约绑定，并同步 `@auriga/contract-client` 类型测试；完成判据：`cargo test -p auriga-contract --locked && npm run check:web` 全绿
- [x] 1.2 WP1 在 `crates/harness-driver` 落地标准 ACP `session/list` 与 `session/delete` 无损扩展载荷编解码及连接方法，并在 `crates/transcript` 为 `TranscriptWatermark` 增补 `next_turn_index` 恢复查询；完成判据：`cargo test -p auriga-harness-driver --locked && cargo test -p auriga-transcript --locked` 全绿且 `-32601` 精确映射 `CapabilityUnsupported`

## 2. WP2 控制面端口扩展与领域运行时

- [x] 2.1 WP2 在 `crates/control-plane/src/ports/` 与 `domain::ops` 扩展 `ControlStore`（含 `InMemoryControlStore` v4 一致语义）、`HarnessPort`、`SnapshotWatermark::next_turn_index`、`SnapshotWriteSink::delete_session_hard` 与 7 类新指令持久/瞬态分类，保持四层单向依赖静态门禁通过；完成判据：`cargo test -p auriga-control-plane --locked` 相关单测通过
- [x] 2.2 WP2 在 `SessionHub`、`ControlPlaneApp` 与 `ingress::session` 实现防 TOCTOU 两阶段空闲定时卸载（默认 `3600s`，`0` 禁用）与透明 `session/resume` 唤醒（保代际、续轮次）、外部原生会话只读转发与发消息自动登记、归档与级联硬删除（下发 `SubscriptionClosed(SessionDeleted)`），并补齐假 Harness 并发与 Red Check 单测；完成判据：`cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` 全绿

## 3. WP3 宿主 SQLite v4、适配器、备份与 CLI

- [x] 3.1 WP3 在 `crates/host/Cargo.toml`（仅增补 `sha2.workspace = true` 至 `[dependencies]`）与 `crates/host/src/control_store.rs` 落地 `v3 → v4` 只前进迁移（`node_identity`、`paired_devices` 及原生会话唯一索引）与在线一致性导出（`CSTR-007` 单测写在 `control_store.rs`）；在 `snapshot_adapter.rs` FIFO 队列序列化 `delete_session_hard` 并映射 `next_turn_index`；在 `harness_adapter.rs` 落地短生命周期外部列表/预览（并发消费 `update_rx` 防死锁）/原生删除并确保进程树归零；完成判据：对应库单测通过且 7-Crate 依赖门禁全绿
- [x] 3.2 WP3 落地 `crates/host/src/backup.rs`、`HeadlessHost` 节点身份锚点与 `HostBackupCreate` 处理及 `auri backup create | verify | restore` CLI（仅包 `control.db`、在线热备/离线持锁、强制交互终端真人确认零绕过后门、同机保配对与跨机重置 `nodeId` 清空旧 `paired_devices`）；完成判据：`cargo test -p auriga-host --lib --bins --test workspace_dependency_rules --locked` 全绿

## 4. WP4 端到端集成测试与 Release 基线验收

- [x] 4.1 WP4 扩展 `crates/host/tests/mock_acp_harness.rs`，同步更新 `headless_session_loop.rs` 中已实现的 `backup` 子命令缺参断言（退出码 `2`），并新建 `crates/host/tests/m2_lifecycle_external_backup.rs`，覆盖默认/禁用/缩时空闲卸载与 `session/resume` 续轮次唤醒、并发输入防误杀、外部会话零落库与自动登记恢复、归档与级联硬删除、在线/离线 `auri backup` 与同机/跨机恢复、非交互拒启与全链路脱敏断言，以及独立 `#[ignore]` Release 基线 `DAEM-012`（每活跃会话额外宿主内存 ≤ `5 MB`）；完成判据：`npm run check && npm run build:rust` 与 `PV7` Release 串行基准全绿

## 5. WP5 集成交付门禁与归档收尾

- [x] 5.1 WP5 锁定本地功能分支干净集成 `commit SHA`，交不继承开发对话的独立 `tester` 与独立 `reviewer`（双视角 + 按需 R2）并行执行集成验收与靶向审阅；完成判据：全部必需用例通过、有效高危问题闭环、摘要写入 `plan.md`、门禁标 `passed` 后勾选并执行原子四步归档

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/<capability>/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-<name>/` 并修正相对链接层级与 `README.md` / `docs/roadmap.md` 引用 → ③ 按单一主归属能力合并新增用例至 `testing/suites/<capability>/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与 `npm run check` 校验全绿。
