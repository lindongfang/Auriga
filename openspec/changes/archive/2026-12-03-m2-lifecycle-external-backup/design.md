# Design

## Context

`main` 分支已完成 Stage 0、Milestone 1（M1-1/M1-2/M1-3）以及 Milestone 2 前期切片（M2-1 多端并发协同/两级幂等/严格权限审批、M2-2 主子会话树/零进程侧表分页/Pi 兼容）。当前 7-Crate 工作区与 `@auriga/contract-client` 已建立强单向依赖门禁、`auriga-control-plane` 四层内部目录门禁（`ingress → app → domain → ports`）以及 `ts-rs` 契约漂移检测。

本设计冻结 M2-3 切片的全部跨模块契约、状态机、SQLite v4 Schema、单文件备份封包格式与工程实现细节，交付 Milestone 2 剩余的全部本机控制面生命周期、外部原生会话接入、归档硬删除、`auri backup` 及 Milestone 2 性能/内存基线首次验收。需求动机与成功判据见 [proposal.md](proposal.md)。

## Goals / Non-Goals

**Goals:**
- 交付人工交互会话默认 `3600s`（`0` 可关）防 TOCTOU 空闲进程静默卸载与透明 `session/resume` 唤醒（保代际、续轮次）；
- 交付基于标准 ACP `session/list` 与只读 `session/load` 的外部原生会话零副作用浏览，以及发消息/恢复时自动登记接入；
- 交付会话列表、归档控制、彻底级联硬删除（含在线 `SubscriptionClosed(SessionDeleted)` 通知、FIFO 写队列排空清理、最小审计保留与尽力原生删除）；
- 交付 `control.db` v3 → v4 迁移（`node_identity`、`paired_devices` 与原生会话索引）与 `auri backup create | verify | restore`；
- 完成 Release 模式下“每活跃主会话额外宿主内存 ≤ 5 MB”首次实测基准验证，且保持零新增第三方依赖与全部既有门禁通过。

**Non-Goals:**
- 不实现自动任务调度器（Cron/信号量排队）与系统防休眠守卫（Keep Awake），继续保留在 `docs/roadmap.md` 远期演进池；
- 不在本变更接入 Tauri v2 桌面界面（Milestone 3）与系统安全硬件密钥环 / `p256` 设备签名 / 远程 WSS 网关（Milestone 4）；
- 不改变 `approval_audit` 最小审计永久留存原则（硬删除会话记录时不抹除无正文的审批安全审计）。

## Decisions

### 1. `auriga-contract` 新增强类型指令与结构模型
在 `crates/contract/src/lib.rs` 扩展 `CommandPayload` 与 `CommandResponse`（`action` 为 `snake_case` 判别字段，所有结构字段为 `camelCase`），同步更新 `wire_samples.json` 与 `ts-rs` 生成的 `clients/packages/contract-client/src/generated/contract.ts`，并更新 `@auriga/contract-client` 端口类型映射：
1. **`SessionSummary` 增补字段**：
   - `#[serde(default)] pub archived: bool`（旧版 JSON 样本缺失该字段时默认 `false`，保持 v1 零破坏兼容）。
2. **`SessionList`**：
   - 请求 `SessionListParams { pub include_archived: bool }`；
   - 响应 `SessionListResult { pub sessions: Vec<SessionSummary> }`；
   - 授权：`ClientReadToken`；幂等：`Ephemeral`。
3. **`SessionArchive`**：
   - 请求 `SessionArchiveParams { pub session_id: String, pub archived: bool }`；
   - 响应 `SessionArchivedResult { pub session_id: String, pub archived: bool }`；
   - 授权：`SessionWriteToken`；幂等：`Persistent`。
4. **`SessionDeleteHard`**：
   - 请求 `SessionDeleteHardParams { pub session_id: String }`；
   - 响应 `SessionDeletedResult { pub session_id: String, pub deleted: bool, pub native_delete_attempted: bool, pub native_delete_succeeded: bool }`；
   - 授权：`SessionWriteToken`；幂等：`Persistent`。
5. **`ExternalSessionsList`**：
   - 请求 `ExternalSessionsListParams { pub workspace_path: String, pub harness_id: String, #[serde(default, skip_serializing_if = "Option::is_none")] pub cursor: Option<String> }`；
   - 响应 `ExternalSessionsListResult { pub sessions: Vec<ExternalNativeSessionSummary>, #[serde(default, skip_serializing_if = "Option::is_none")] pub next_cursor: Option<String> }`；
   - `ExternalNativeSessionSummary`：`native_session_id: String`、`workspace_path: String`、`harness_id: String`、`title: Option<String>`、`updated_at: Option<String>`、`registered_session_id: Option<String>`；
   - 授权：`ClientReadToken`；幂等：`Ephemeral`。
6. **`ExternalSessionPreview`**：
   - 请求 `ExternalSessionPreviewParams { pub workspace_path: String, pub harness_id: String, pub native_session_id: String }`；
   - 响应 `ExternalSessionPreviewResult { pub native_session_id: String, pub items: Vec<ExternalPreviewItem> }`；
   - `ExternalPreviewItem`：`kind: TimelineItemKind`、`text: String`、`is_complete: bool`、`subagent_session_id: Option<String>`；
   - 授权：`ClientReadToken`；幂等：`Ephemeral`。
7. **`ExternalSessionPrompt`**：
   - 请求 `ExternalSessionPromptParams { pub workspace_path: String, pub harness_id: String, pub native_session_id: String, #[serde(default, skip_serializing_if = "Option::is_none")] pub title: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] pub text: Option<String>, #[serde(default)] pub attachment_blob_ids: Vec<String> }`；
   - 响应 `ExternalSessionPromptResult { pub session_id: String, pub generation: TimelineGeneration, #[serde(default, skip_serializing_if = "Option::is_none")] pub run_id: Option<String>, pub newly_registered: bool }`；
   - 语义：
     - 若 `text` 为 `Some` 且空白则直接返回 `InvalidRequest`；
     - 若 `text` 为 `None` 且 `attachment_blob_ids` 非空则直接返回 `InvalidRequest`（避免静默忽略暂存附件）；
     - 入口先规范化 `workspace_path` 并校验 `harness_id` / `native_session_id` 非空，然后检索或自动登记逻辑会话；
     - 若本轮为首次新建登记（`newly_registered == true`），在其后 `ensure_session_ready`、`BlobLeasePort::claim_for_session` 或首轮调度建立（`ensure_harness_ready` / `prompt`）失败时，必须回滚清理刚插入的未激活会话记录（`control_store.delete_session_hard` 并卸载内存 Actor），确保失败零会话污染（`newly_registered == false` 既有会话失败不删除原会话）；
     - 若 `text` 为 `None` 则仅登记/绑定逻辑会话并触发 `ensure_harness_ready()`（底层调用 `session/resume` 确认可达，`run_id = None`）；若 `text` 为 `Some(non_empty)` 则校验转正附件后派发首轮运行（`run_id = Some(...)`）；
   - 授权：`SessionWriteToken`；幂等：`Persistent`。
8. **`HostBackupCreate`**：
   - 请求 `HostBackupCreateParams { pub output_path: String }`；
   - 响应 `HostBackupCreatedResult { pub output_path: String, pub node_id: String, pub identity_fingerprint: String, pub control_schema_version: u32, pub control_db_sha256: String, pub byte_len: u64 }`；
   - 授权：`LocalAdminToken`（`LocalAdmin` 与 `LocalOwner` 均持有，仅 `RemoteClient` 与 `RemoteNotifier` 返回 `Unauthorized`）；幂等：`Ephemeral`。

### 2. 下行 ACP 驱动扩展、工作区路径规范化与短生命周期无副作用连接
- **跨层工作区物理路径规范化注入**：为严格守护 `auriga-control-plane` 不得依赖 `auriga-platform` 的单向依赖门禁，在 `AppConfig` 与 `SessionHub` 中定义轻量路径规范化回调 `workspace_canonicalizer: Arc<dyn Fn(&str) -> Result<String, ContractErrorCategory> + Send + Sync>`：
  - 默认实现（供纯内存控制面单测兼容虚拟路径）：校验非空并执行轻量词法去尾斜杠与正斜杠规整；
  - 宿主生产装配（`HeadlessHost`）：注入调用 `auriga_platform::paths::canonicalize_workspace_path(Path::new(raw))` 的实现（规范化 Windows 盘符大写与剥离 `\\?\` 前缀、解析 macOS/Linux 系统级符号链接并在物理目录不存在时返回 `InvalidRequest`）。
  - `session_create`、`external_sessions_list`、`external_session_preview` 与 `external_session_prompt` 统一先经该规范化器处理 `workspace_path` 后再计算 `workspace_id` 或检索/透传。
- 在 `crates/harness-driver/src/protocol.rs` 以 `impl_extensible_json_struct!`（禁止 `#[serde(flatten)]`）定义：
  - `SessionListParams`（`cwd: String`, `cursor: Option<String>`）、`AcpListedSession`（`session_id: String`, `cwd: Option<String>`, `title: Option<String>`, `updated_at: Option<String>`）、`SessionListResult`（`sessions: Vec<AcpListedSession>`, `next_cursor: Option<String>`）；
  - `SessionDeleteParams`（`session_id: String`）、`SessionDeleteResult`（`deleted: Option<bool>`）。
- 在 `crates/harness-driver/src/connection.rs` 实现 `AcpConnection::session_list` 与 `AcpConnection::session_delete`，沿用 `JSONRPC_METHOD_NOT_FOUND`（`-32601`）精确映射至 `AcpDriverError::CapabilityUnsupported`。
- 在 `crates/control-plane/src/ports/harness.rs` 新增：
  - `ExternalSessionEntry` / `ExternalSessionPage` / `ExternalPreviewEntry`；
  - `HarnessPort::list_external_sessions`、`HarnessPort::preview_external_session`、`HarnessPort::delete_native_session`。
- 在 `crates/host/src/harness_adapter.rs` 实现上述 3 方法：每次调用临时拉起 ACP 连接，完成后（无论成功还是出错/超时）必须确定性执行 `conn.shutdown().await` 回收受管进程组。**防死锁并发排空约束**：由于 `connect_acp` 的 `update_tx` 容量为 `256` 且读线程阻塞发送，`preview_external_session` 在调用 `conn.session_load(...)` 期间必须通过 `tokio::select!` 或并发消费者**同步持续读取 `update_rx`**，待 `session_load` 返回后再 `try_recv` 排空尾帧并转为 `Vec<ExternalPreviewEntry>`，零写入 `control.db` 或 `transcript.db`。

### 3. 空闲静默卸载、轮次索引连续性与防 TOCTOU 状态机
- **恢复续接轮次连续性**：
  - 在 `crates/transcript/src/store.rs` 的 `TranscriptWatermark` 与 `crates/control-plane/src/ports/snapshot.rs` 的 `SnapshotWatermark` 新增 `next_turn_index: u32` 字段（保留原 `continuous()` / `with_write_gap()` 构造签名默认 `0` 并新增 `continuous_with_next_turn` / `with_write_gap_and_next_turn`）。
  - `TranscriptStore::recovery_snapshot` 命中水位时在只读连接同查询 `SELECT COALESCE(MAX(turn_index) + 1, 0) FROM transcript_events WHERE root_session_id = ?1 AND generation = ?2 AND subagent_session_id = ''` 写入 `next_turn_index`（注：`transcript.db` 真实表名为 `transcript_events`，且 `subagent_session_id` 定义为 `TEXT NOT NULL DEFAULT ''`，根主条目以空串 `''` 标识）。
  - `SessionHub::ensure_actor_for_record` 若 `recovered.resumed == true`，从水位恢复 `turn_index = wm.next_turn_index()` 与 `prompt_seq = u64::from(wm.next_turn_index())`；否则新代际自 `0` 起始。
- **两阶段防 TOCTOU 空闲定时卸载**：
  - `SessionResourcePolicy::idle_reclaim_seconds` 默认 `3600`（`0` 关闭）；`HeadlessHostConfig`、`AppConfig` 与 `SessionHub` 均同步新增 `idle_reclaim_override: Option<Duration>`（默认为 `None`，供端到端集成测试以亚秒级窗口确定性实测自动卸载与唤醒）。
  - `SessionHub` 后台运行单一空闲卸载协调任务（绑定 `shutdown_token`），每个 `SessionActorHandle` 携带唯一单调递增的 `actor_instance_id: u64`。
  - `ActorContext` 维护 `last_activity: tokio::time::Instant` 与 `idle_notice_pending: bool`；仅当 `!idle_notice_pending && active_run_id.is_none() && pending_approvals.is_empty() && queued_prompts.is_empty()` 且配置了有效 `idle_timeout` 时，在 `run_session_actor` 的 `tokio::select!` 睡眠至 `last_activity + idle_timeout`（防止定时器过期后 0ms 忙等空转）。每次受理 `Prompt`、`Cancel`、`ApprovalDecide` 或 `TurnFinished`、`Failed` 时更新 `last_activity` 并复位 `idle_notice_pending = false`。
  - 到期时 Actor 先以非阻塞 `try_send` 向监督者投递 `(session_id, actor_instance_id)`（仅当投递成功才置位 `idle_notice_pending = true`，避免背压互等）：
    1. 监督者在 `actors.lock()` 下核对当前映射表中该会话的 `actor_instance_id` 一致，克隆句柄后释放锁，并向 Actor 发送 `ActorCommand::TryIdleShutdown { reply }`；
    2. Actor 在唯一串行邮箱内再次核对 `active_run_id.is_none() && pending_approvals.is_empty() && queued_prompts.is_empty()` 且自 `last_activity` 起确实已满 `idle_timeout`：若未满足（无论因并发输入、待决审批或时间未满），均无条件复位 `idle_notice_pending = false` 并返回 `false` 放弃卸载；若确认仍空闲，则调用底层 `harness.shutdown().await` 回收进程树、`snapshot_sink.flush_session_clean(&self.session_id)` 清理脏标确保下次原代际续接、清空订阅并返回 `true` 退出邮箱循环；
    3. 监督者收到 `true` 后在 `actors.lock()` 下按 `actor_instance_id` 比对移除句柄并从 `live_summaries` 移除、刷新 `watch_tx`。
  - **并发唤醒安全重试边界**：`SessionHub::get_or_recover_actor` 在 `actors.lock()` 命中时先检查 `handle.tx.is_closed()`，若已关闭立即移除失效句柄并重新恢复；`SessionActorHandle` 将邮箱通道关闭（`ActorCallError::ActorClosed`）与下游业务/驱动错误（`ActorCallError::Command(ContractErrorCategory)`）严格区分，仅 `ActorClosed` 触发一次 `get_or_recover_actor` 重试，绝不因 `HarnessPort::prompt` 失败而重复提交提示词。

### 4. 会话归档与级联硬删除通道顺序
- **归档控制**：`SessionArchive` 更新 `control.db` 的 `sessions.archived` 字段（若会话正在运行或存在内存态不强制杀进程，仅刷新 `watch_tx`；查看/列举历史会话始终零进程拉起）。
- **彻底硬删除不可逆顺序与防幽灵重入（`ControlPlaneApp::session_delete_hard`）**：
  1. `SessionHub` 维护 `deleting_sessions: Mutex<HashSet<String>>` 守卫；硬删除入口先检查并插入 `session_id` 至 `deleting_sessions`（无论成功或提前返回均由 RAII 守卫清除），`ensure_actor_for_record` 必须在持有 `actors` 锁准备插入新句柄时原子复检 `deleting_sessions`（严禁在释放检查后才抢 `actors` 锁插入），若命中则拒绝复活并返回 `InvalidRequest`，彻底杜绝步骤 2~5 窗口内并发 `Prompt`/`Subscribe` 复活幽灵 Actor；
  2. 从 `ControlStore` 读取会话记录与所属工作区路径（不存在则释放守卫并返回 `InvalidRequest`）；
  3. 调用 `SessionHub::delete_active_session(&session_id)`：移除活跃映射表与 `live_summaries`，向 `SessionActor` 发送 `ActorCommand::DeleteShutdown`——向所有在线 `CursorStream` 订阅推送 `SessionStreamEvent::Deleted`（对 `Deleted` 等控制终止事件保证投递不悄然跳过）、fail-close 全部待决审批、清空排队输入、关闭底层受管进程组；`ingress/session.rs` 收到 `SessionStreamEvent::Deleted` 时立即丢弃 `IndexedStreamCoalescer` 残余积压缓冲并下发 `ServerFrame::SubscriptionClosed { subscription_id, reason: SubscriptionCloseReason::SessionDeleted }` 后终止该订阅任务，**绝不断开整条连接或波及其他订阅**；
  4. 经 `spawn_blocking` 调用 `SnapshotWriteSink::delete_session_hard(&session_id)`：`HostSnapshotWriteAdapter` 将 `DeleteSessionHard` 命令**插入同一个 FIFO 队列尾部**，确保所有先发出的 `AppendDelta`/`MarkActive` 彻底排空后再原子执行 `TranscriptStore::delete_session_hard`（删除 `transcript_events`、`transcript_sessions`、`session_subagents`、`active_dirty_sessions`、`blobs` 磁盘与元信息并执行 `PRAGMA incremental_vacuum`），彻底根除先删后写幽灵回写；
  5. 经 `spawn_blocking` 调用 `ControlStore::delete_session_hard(&session_id)` 删除 `sessions` 记录（保留脱敏的 `approval_audit` 与 `command_idempotency` 历史记录以满足安全审计不可篡改需求）；
  6. 若该会话已绑定 `native_session_id`，尽力调用 `HarnessPort::delete_native_session`，记录尝试与成功状态，底层不支持或失败不阻断返回 `Ok(SessionDeletedResult)`；
  7. 清除 `deleting_sessions` 守卫并刷新 `watch_tx` 广播更新。

### 5. `control.db` v4 迁移与 `auri backup` 一致性封包格式
- **Schema v4 与端口对齐（`crates/host/src/control_store.rs` + `InMemoryControlStore` 对等语义）**：
  - `ControlStore` 端口新增窄方法：`set_session_archived`、`delete_session_hard`、`find_session_by_native_id`、`get_or_init_node_identity`、`rotate_node_identity_and_clear_paired_devices`、`upsert_paired_device_record`、`list_paired_device_records`、`backup_online_to_path`；`InMemoryControlStore`（默认版本升级至 `4`）实现完全一致的前 7 项状态与约束语义，`backup_online_to_path` 校验路径非空并返回 `ControlStoreError::Unavailable`（纯内存无 SQLite 文件）。
  ```sql
  CREATE TABLE IF NOT EXISTS node_identity (
    singleton            INTEGER PRIMARY KEY CHECK (singleton = 1),
    node_id              TEXT NOT NULL,
    identity_fingerprint TEXT NOT NULL,
    created_at_ms        INTEGER NOT NULL,
    rotated_at_ms        INTEGER
  );

  CREATE TABLE IF NOT EXISTS paired_devices (
    device_id        TEXT PRIMARY KEY,
    role             TEXT NOT NULL,
    public_key_b64   TEXT NOT NULL,
    auth_generation  INTEGER NOT NULL,
    revoked          INTEGER NOT NULL,
    push_target_id   TEXT,
    record_signature TEXT,
    updated_at_ms    INTEGER NOT NULL
  );

  CREATE UNIQUE INDEX IF NOT EXISTS idx_sessions_ws_harness_native
    ON sessions (workspace_id, harness_id, native_session_id)
    WHERE native_session_id IS NOT NULL;
  ```
- **节点密钥锚点（`node_key.anchor`）与 `nodeId` 权威真源**：宿主启动时优先以 `control.db` `node_identity` 对齐数据目录同级 `node_key.anchor`（若不存在 `node_key.anchor` 则随新建节点写入，若已存在且指纹一致则沿用），随后将该权威 `node_id` 写入 `AppConfig.node_id`（替换主机名占位），保证 `WelcomeFrame.nodeId` 与 `HostStatusSnapshot.nodeId` 在同机或跨机恢复后精确反映权威身份。
- **单文件自包含备份封包格式（`crates/host/src/backup.rs`，零额外第三方压缩库依赖）**：
  - Header 魔数：`b"AURIGABK\x00\x01"`（10 字节）；
  - Manifest 长度：`u32` 大端无符号整数（硬上限 `65536` 字节，防分配 OOM）；
  - Manifest JSON（UTF-8）：`BackupManifest { format_version: u32 (1), product_version: String, created_at_ms: i64, control_schema_version: u32, node_id: String, identity_fingerprint: String, control_db_sha256: String, control_db_bytes: u64, excludes_transcript_db: bool (true) }`；
  - Payload：精确 `control_db_bytes` 字节的纯 `control.db`（通过 `rusqlite::backup::Backup` 生成的完整无 `-wal` 一致性快照）。
- **在线导出与打包端口职责分离**：
  - `ControlStore::backup_online_to_path(&self, dest_sqlite_path: &Path) -> Result<ControlBackupMetadata, ControlStoreError>` 仅将 `control.db` 一致性 SQLite 副本导出至隔离临时文件路径（并在 `SqliteControlStore` 校验禁止覆写运行期 `control.db`、`-wal`、`-shm`）；
  - 在 `crates/control-plane/src/ports/control_store.rs` 定义极窄打包端口 `HostBackupPort`（`create_consistent_backup(&self, output_path: &str) -> Result<HostBackupCreatedResult, ContractErrorCategory>`，默认 `NoopHostBackupPort` 返回 `InternalUnavailable`），由 `HeadlessHost` 装配注入组合 `SqliteControlStore::backup_online_to_path` 与 `backup.rs::package_control_db_to_file` 的实现：**任何经 IPC `HostBackupCreate` 或 CLI `auri backup create` 产出的文件均为直接可通过 `auri backup verify` 验证的完整 `AURIGABK\x00\x01` 自包含封包**，且入口强制对 `output_path` 执行规范化碰撞拦截（拒绝覆写运行期 `control.db`、`-wal`/`-shm`、`transcript.db`、`host.lock` 与 `node_key.anchor`）。
- **备份、校验与隔离恢复策略**：
  - `auri backup create --output <path>`：在线先走本机 Owner IPC（`HostBackupCreate`）；宿主离线时先夺取 `DirectoryLock`，校验 `control.db` 存在且文件长度 > `0`（严禁隐式创建 0 字节空库）后导出一致性副本再原子打包重命名写入 `--output`，严禁包含 `transcript.db` 与 `blobs/`。
  - `auri backup verify --input <path>`：流式校验魔数、Manifest 长度硬上限、`excludes_transcript_db == true`、全文件实际长度匹配、SHA-256 摘要，并落至隔离临时文件检查 `PRAGMA integrity_check == "ok"` 与 `PRAGMA user_version <= CURRENT_CONTROL_SCHEMA_VERSION`。
  - `auri backup restore --input <path>`：
    - **强制交互终端门禁**：`std::io::stdin().is_terminal() == false` 立即报错拒绝且零字节触碰目标目录；物理不提供 `--yes` / `--force` 或环境变量跳过参数；
    - **锁检查**：尝试非阻塞获取 `DirectoryLock`，若活跃宿主运行中明确拒绝并退出；
    - **隔离解包与校验**：在数据目录同挂载点临时目录解包并校验 SHA-256、`integrity_check` 与版本兼容性（低版本先在临时库只前进迁移至 v4，高版本直接拒绝）；
    - **密钥锚点匹配裁决（ADR-0016）**：比对备份 Manifest `identity_fingerprint` 与本机 `node_key.anchor`：匹配则为“同机保留”，不匹配或缺失则为“跨机/丢密钥重置”；
    - **真人确认**：回显摘要（来源 `nodeId`、指纹前缀、Schema 版本及模式提示）要求精准输入 `RESTORE`，否则零修改中止；
    - **原子落盘**：跨机模式在临时库单事务生成全新 `node_id` + `identity_fingerprint` 并 `DELETE FROM paired_devices`、写入新 `node_key.anchor`；将既有 `control.db` 留存为 `control.db.pre-restore.<ts>` 并移除陈旧 `-wal`/`-shm`，原子替换临时库至 `control.db`，最后清理临时目录。

## Risks / Trade-offs

- **[定时器与并发 Prompt 竞态]** → 两阶段确认：后台监督协程仅向匹配 `actor_instance_id` 的 Actor 发 `TryIdleShutdown`，由 Actor 串行邮箱确认无活动且满阈值后再关进程清理；同时 `SessionHub` 仅在邮箱通道关闭（`ActorClosed`）时自动重恢复重试一次，防止重复提交提示词；Actor 到期后置位 `idle_notice_pending` 消除 `select!` 0ms 忙等。
- **[硬删除与异步 SnapshotWriteSink 回写竞争]** → 将 `DeleteSessionHard` 直接并入 `HostSnapshotWriteAdapter` 的同一 FIFO 通道，强制排在前序写命令之后执行完毕才返回确认；同时 `SessionHub::deleting_sessions` 守卫防止删除期间并发拉起幽灵 Actor。
- **[每活跃主会话额外宿主内存 > 5 MB 风险]** → `ReplayRing` 保持 512 帧有界上限且避免预分配过大的初始空槽，并通过独立 `PV7` Release 实测验证；同时在测试中保持每个会话按真实空闲初始化与小规模事件运行测量准确 RSS 增量。
- **[Windows 独占锁恢复后 `-wal`/`-shm` 残留影响只读检查]** → 离线恢复替换 `control.db` 前清理原库同前缀 `-wal` 与 `-shm` 伴生文件，并在替换前完成临时库 `checkpoint` 与完整关闭连接。
- **[标准 ACP 外部接口兼容差异]** → 真实 Codex/Pi 适配器可能尚未全面支持 `session/list` 或 `session/delete`；驱动层对 `-32601` 精确报错 `CapabilityUnsupported`，硬删除时将原生删除列为尽力步骤不阻塞本地清理。

## Migration Plan

1. 已存在的 `v3` `control.db` 在首次由 `SqliteControlStore::open` 打开时自动触发在线备份（`control.db.bak.*`）并在单事务内执行 `MIGRATION_V3_TO_V4_SQL` 推进至 `user_version = 4`；
2. 迁移失败自动回滚并保留备份拒绝启动；高版本（`> 4`）直接零字节改写拒启。
