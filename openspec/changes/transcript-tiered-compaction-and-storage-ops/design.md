# Design

## Context

Issue #268 第一阶段（`transcript-anti-bloat-foundation`）已将 `transcript.db` 升级至 `v3`（引入 `session_blob_refs`、`blobs` 压缩/类别字段、`transcript_events` 外置与截断统计列），并落地写入防爆截断（WP3）、内联光栅图 Base64 提取去重 `cm-*` 与下行文本 Zstd 透明外置 `tz-*`（WP2），以及 `TranscriptStore::run_idle_maintenance` 与 `HeadlessHost` 空闲期物理自愈循环（WP4）。

本阶段二变更在现有底座上补全 WP1（分级冷态折叠与可选自动调度）与 WP5（存储拆解账单、纯提示性软水位与本机/远程一键瘦身入口）：
- 展示快照库（`crates/transcript`）当前为 `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 3`，尚无针对已归档主会话或已完结子代理历史过程条目的 L1 冷态折叠能力与页级账单拆解接口；
- 平台层（`crates/platform`）已具备 `Win32_Storage_FileSystem` 与 `libc` 依赖，但尚未导出卷可用空间探测原语；
- 控制面（`crates/control-plane`）通过 `ports::snapshot` 窄端口与 `auriga-transcript` 解耦，`RemoteClient` 当前按 `ADR-0006` 仅被授予会话读写与审批权限，尚未开放脱敏存储账单查询与冷态瘦身操作；
- 桌面工作台（`clients/apps/desktop-workbench`）已有本机运维面板 `HostOpsPanel.tsx`（含 `host_doctor` 展示）与多节点连接管理，但远程节点与本机均无存储拆解账单和一键冷态瘦身入口。

## Goals / Non-Goals

**Goals:**
1. 将 `transcript.db` 无损演进至 `v4`（仅增 `compacted_at_ms` 列及索引），实现幂等、原子、严格豁免 L0 核心对话与图像/附件的 L1 冷态过程折叠，并释放不再被引用的独占 `tz-*` 对象与空闲页。
2. 在 `auriga-transcript` 与 `auriga-host` 提供只读无副作用的页级与分类账单统计，并在 `auriga-platform` 零新依赖提供三平台卷可用空间探测。
3. 在 `auriga-contract` 纯加法扩展 `storage_stats`、`storage_compact_cold` 与历史条目折叠元数据，同步生成 TypeScript 契约；在 `auriga-control-plane` 实现按连接范围裁剪（放宽 `RemoteClient` 查看脱敏账单与触发冷态瘦身，严格拒绝 `RemoteNotifier`）。
4. 支持 `<data_dir>/auriga.toml` `[storage]` 配置软水位与默认关闭的后台自动冷态折叠；扩展 `auri doctor` 并新增 `auri storage stats | compact`；在桌面工作台为本机与 `remote_client` 节点落地权限裁剪的存储账单、软水位徽标与二次确认一键瘦身面板。
5. 实施期 WP0 同步更新 `docs/architecture/decisions.md` 中的 `ADR-0006` 局部修订条文。

**Non-Goals:**
- 不修改 `control.db` Schema 版本号；
- 不增加任何自动淘汰主对话、用户上行附件或 `cm-*` 光栅图像的功能；
- 不在桌面 WebView 内提供修改 `auriga.toml` 的表单；
- 不放宽 `RemoteClient` 访问宿主机本地绝对路径或本机专属运维指令（`host_doctor`、`host_backup_create`、`host_shutdown`、`remote_*`、`device_*`、`pairing_*`）。

## Decisions

### 1. `transcript.db` Schema v4 与只前进单事务迁移（`crates/transcript/src/schema.rs`）

- 将 `CURRENT_TRANSCRIPT_SCHEMA_VERSION` 从 `3` 升级至 `4`：

```sql
-- v3 -> v4 增量迁移（单事务）
ALTER TABLE transcript_events ADD COLUMN compacted_at_ms INTEGER;
CREATE INDEX IF NOT EXISTS idx_transcript_events_compacted
  ON transcript_events (root_session_id, generation, compacted_at_ms);
PRAGMA user_version = 4;
```

- **多代只前进迁移路径**：
  - `existing_ver == 0`：`apply_v4_fresh_schema` 一次性建全表并设 `PRAGMA user_version = 4`（首表前设置 `PRAGMA auto_vacuum = INCREMENTAL;` 保持不变）；
  - `existing_ver == 1`：单事务依次执行 `migrate_v1_to_v2_in_tx` → `migrate_v2_to_v3_in_tx` → `migrate_v3_to_v4_in_tx`；
  - `existing_ver == 2`：单事务依次执行 `migrate_v2_to_v3_in_tx` → `migrate_v3_to_v4_in_tx`；
  - `existing_ver == 3`：单事务执行 `migrate_v3_to_v4_in_tx`；
  - `existing_ver == 4`：`ensure_v4_schema_complete` 幂等补齐列与索引；
  - `existing_ver > 4`：`check_newer_schema_read_only` 与 `initialize_schema` 立即返回 `TranscriptError::IncompatibleNewerSchema`，绝不创建 `-wal`/`-shm` 或改写任何字节。

### 2. WP1 L1 冷态折叠算法、写线程操作与只读账单拆解（`crates/transcript`）

1. **新增常量与请求/结果结构**：
   - `pub const COLD_COMPACT_MARKER: &str = "\n...[cold-compacted by auriga]...\n";`
   - `pub const DEFAULT_COLD_COMPACT_MIN_INLINE_BYTES: usize = 1024;`
   - `ColdCompactionRequest`：
     - `archived_session_ids: Vec<String>`（由控制库筛选 `archived == true` 且符合超期条件的根会话 ID 列表）
     - `subagent_cutoff_ms: Option<i64>`（`Some(cutoff)` 时匹配 `session_subagents.status IN ('completed', 'failed', 'cancelled') AND updated_at_ms <= cutoff`；`None` 时不按子代理独立折叠，仅随 `archived_session_ids` 折叠）
     - `min_inline_bytes: usize`（默认 `1024`，钳制下限 `256`）
     - `max_vacuum_pages: u32`（钳制 `1..=4096`，默认 `256`）
     - `now_ms: i64`
   - `ColdCompactionReport`：
     - `compacted_items: u64`
     - `compacted_sessions: u64`（本次实际发生折叠的根会话数）
     - `compacted_subagents: u64`（本次实际被折叠的独立 `(root_session_id, generation, subagent_session_id)` 数）
     - `freed_logical_bytes: u64`（原始逻辑正文与折叠后行内预览之差累加）
     - `freed_blob_bytes: u64`（全局引用归零并从磁盘删除的 `tz-*` 物理字节总和）
     - `freed_blob_files: u64`（全局引用归零并从磁盘删除的 `tz-*` 文件个数）
     - `skipped_active_sessions: u64`（因在 `active_dirty_sessions` 中或内存批存在未刷写条目而被跳过的根会话数）
     - `vacuum_reclaimed_pages: u32`（`freelist_before - freelist_after`）

2. **折叠执行约束（专用单写线程 `WriteCmd::CompactColdHistory`）**：
   - 执行前确保 `batch` 存在与否不遗漏脏会话保护：对目标集合中任一 `root_session_id`，若 `batch` 内仍有待刷写增量或 `active_dirty_sessions` 中存在记录，则计入 `skipped_active_sessions` 并完整跳过该根会话（保障运行中会话零写竞态）。
   - 收集所有候选根会话 ID：`archived_session_ids` 与（当 `subagent_cutoff_ms.is_some()` 时）从 `session_subagents` 查出满足完结态且 `updated_at_ms <= cutoff` 的 `root_session_id` 并集去重。
   - 单写线程在单个 SQLite 事务（出错立即回滚，绝不删除磁盘文件）内按目标行更新：
     - 仅匹配 `compacted_at_ms IS NULL AND item_kind IN ('tool_call', 'reasoning_block', 'unknown')`；
     - 作用域过滤：该行属于 `archived_session_ids`（整根会话范围）**或** `subagent_session_id != ''` 且存在对应 `session_subagents` 行满足 `status IN ('completed', 'failed', 'cancelled') AND updated_at_ms <= cutoff`；
     - 体积条件：`payload_blob_id IS NOT NULL OR length(CAST(payload_json AS BLOB)) > min_inline_bytes`；
     - 绝对豁免：`UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard` 及全部 `extracted_blobs_json` / `cm-*` / `attachment` 记录一律不改、不删引用。
   - **避免解压放大 OOM 的折叠文本构建（保持 `TimelineDelta` 序列化格式）**：
     - 读取当前行 `payload_json`（反序列化为 `mut delta: TimelineDelta`）、`payload_blob_id` 与 `payload_raw_bytes`，取出 `current_text = delta.text_delta.as_deref().unwrap_or("")`；
     - 若 `payload_blob_id.is_some()`，行内 `current_text` 已是长度 `<= COMPACT_PREVIEW_MAX_BYTES`（`1024 B`）的紧凑预览，直接基于 `current_text` 重排插入 `COLD_COMPACT_MARKER`（若原文本含 `OFFLOAD_PREVIEW_MARKER` 可直接替换为 `COLD_COMPACT_MARKER`，并按 UTF-8 字符边界裁剪确保最终字节长度严格 `<= COMPACT_PREVIEW_MAX_BYTES`），**绝不**加载/解压 `tz-*` 压缩文件；
     - 若 `payload_blob_id.is_none()`，使用 `build_cold_compacted_preview(current_text, COMPACT_PREVIEW_MAX_BYTES)` 按 UTF-8 字符边界截取首尾并插入 `COLD_COMPACT_MARKER`；
     - 记录 `raw_bytes = payload_raw_bytes.max(current_text.len() as u64)`，`freed_logical_bytes += raw_bytes.saturating_sub(compacted_text.len() as u64)`；
     - 原地更新 `delta.text_delta = Some(compacted_text)`（完整保留 `item_key`、`kind`、`turn_index`、`is_complete`、`subagent_session_id` 等全部结构化字段），重新序列化为 `payload_json = serde_json::to_string(&delta)` 写回 SQLite，同时更新 `payload_blob_id = NULL`、`payload_raw_bytes = raw_bytes`、`compacted_at_ms = req.now_ms`。
   - **安全 `tz-*` 引用计数释放**：
     - 收集本次被置 `NULL` 的 `(root_session_id, old_tz_blob_id)` 集合，检查同会话内 `transcript_events` 是否仍有其他锚点引用 `old_tz_blob_id`；
     - 对本会话不再引用的 `old_tz_blob_id`，执行 `DELETE FROM session_blob_refs WHERE root_session_id = ?1 AND blob_id = ?2`；
     - 检查全局 `SELECT 1 FROM session_blob_refs WHERE blob_id = ?1 LIMIT 1` 是否归零且属于内部压缩前缀（`tz-`）及非临时（`is_ephemeral = 0`），归零者从 `blobs` 删除并收集 `(blob_id, byte_len)` 待事务提交后删除磁盘物理文件；
     - 单写线程折叠事务提交后（不提前刷写未提交的内存 `batch`），若本轮发生过删行/改写且 `max_vacuum_pages > 0`，立即执行有界 `PRAGMA incremental_vacuum(max_vacuum_pages)` 并统计 `freelist_before.saturating_sub(freelist_after)`。
   - **只读路径联动**：
     - `StoredTimelineItem` 新增 `pub payload_raw_bytes: u64` 与 `pub compacted_at_ms: Option<i64>`；
     - 只读分页查询遇到 `compacted_at_ms.is_some()` 时直接返回行内紧凑预览且无需尝试读取 `tz-*`。
   - **幂等性保证**：
     - 严禁依赖缓存表：`compacted_at_ms IS NOT NULL` 作为持久幂等标记，二次执行匹配行数为 `0`，不会覆盖或清零既有 `payload_raw_bytes`。

3. **只读存储账单统计（`TranscriptStore::query_storage_stats_readonly`）**：
   - 新增静态只读入口（供离线 `auri doctor` / `auri storage stats` 调用，不经过写入线程、不开启 WAL 写入、文件不存在时不建库直接返回全零 `TranscriptStorageStats::default()`）及实例方法 `store.storage_stats(...)`；
   - 通过 `OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX` 只读探测（遇高版本 `> 4` 或损坏库返回对应 `TranscriptError`，不破坏原文件）；
   - SQLite 页级统计：`PRAGMA page_size;`、`PRAGMA page_count;`、`PRAGMA freelist_count;`；
   - 文件物理字节：`metadata(transcript_db).len()` + `metadata(transcript.db-wal).len().unwrap_or(0)`；
   - 子代理逻辑占比：`SELECT COALESCE(SUM(CASE WHEN payload_raw_bytes > 0 THEN payload_raw_bytes ELSE length(CAST(payload_json AS BLOB)) END), 0) FROM transcript_events WHERE subagent_session_id != ''` 与全库总逻辑量之比（计算万分比 `subagent_share_bps: u32`，范围 `0..=10000`）；
   - `blobs/` 分类字节：基于 `blobs` 表按 `is_ephemeral`、`storage_kind` 与 `blob_id` 前缀（`cm-`、`tz-`、常规持久附件）聚合 `byte_len`（同时在存在 `blobs/` 目录时按实际元数据校验统计，不修改任何表）；
   - 待折叠与已折叠计数：统计 `compacted_at_ms IS NOT NULL` 条目数、完结且超期子代理作用域数，以及结合控制库已归档会话 ID 统计待折叠已归档会话数。
   - **非缓存写守卫延续**：WP1 全部新增写入语句均禁止调用 `prepare_cached`。

### 3. 三平台磁盘可用空间探测原语（`crates/platform/src/fs.rs`）

```rust
pub fn available_disk_space_bytes(path: &Path) -> Result<u64, PlatformError>;
```

- 若 `path` 为空或不可解析，先沿 `ancestors()` 找到首个 `exists()` 的目录（应对首次启动或尚未落盘目录）；若无任何存在祖先则返回 `PlatformError`（语义化错误说明）。
- **Windows**：将目标路径编码为以 `\0` 结尾的 UTF-16 `Vec<u16>`，调用 `windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_bytes_available, ptr::null_mut(), ptr::null_mut())`，非零成功返回 `free_bytes_available`，否则映射 `io::Error::last_os_error()`。
- **Unix（macOS / Linux）**：将路径转换为 `CString`（含内部 `\0` 校验），调用 `libc::statvfs(c_path.as_ptr(), &mut stat)`；成功时将 `stat.f_bavail` 与 `stat.f_frsize` 显式经 `u64::try_from` / `as u64`（兼容 macOS `u32` 与 Linux `u64`/`usize` 类型差异）执行 `checked_mul` 返回总可用字节数。

### 4. `auriga-contract` 线协议 DTO 与向后兼容（`crates/contract/src/lib.rs`）

1. **新增指令与响应变体**（`CommandPayload` / `CommandResponse`，`serde(tag = "action", content = "payload")` 下 `action` 为 `snake_case`）：
   - `CommandPayload::StorageStats(EmptyCommandParams)` → `"storage_stats"` → `CommandResponse::StorageStats(StorageStatsResult)`
   - `CommandPayload::StorageCompactCold(StorageCompactColdParams)` → `"storage_compact_cold"` → `CommandResponse::StorageCompactCold(StorageCompactColdResult)`
   - `CommandDurability`（`crates/control-plane/src/domain/ops.rs`）：两者均为 `CommandDurability::Ephemeral`（只读查询与幂等无损过程折叠不改变控制面状态，且支持客户端重试）。

2. **强类型结构定义**（均标注 `#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]`、`#[cfg_attr(test, derive(ts_rs::TS))]` 与 `#[serde(rename_all = "camelCase")]`）：
   - `StorageCompactColdParams`：
     - `archived_min_age_days: Option<u32>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`；未指定默认 `0`，即立即折叠所有符合条件已归档会话）
     - `subagent_min_age_days: Option<u32>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`；未指定默认 `0`，即立即折叠所有已完结子代理）
   - `StorageSoftWarningKind`（`#[serde(rename_all = "snake_case")]`）：
     - `SnapshotExceedsSoftLimit`
     - `DiskLowSpace`
     - `#[serde(other)] Unknown`
   - `StorageSoftWarning`：
     - `kind: StorageSoftWarningKind`
     - `threshold_bytes: u64`
     - `actual_bytes: u64`
     - `message: String`
   - `NativeHarnessStorageRef`：
     - `harness_id: String`
     - `display_path: Option<String>`（仅本机 `LocalOwner`/`LocalAdmin` 返回脱敏或可读路径；`RemoteClient` 一律置为 `None`）
     - `byte_len: u64`
     - `file_count: u64`
     - `truncated: bool`（是否因达到深度/文件数上限而提前截断统计）
   - `StorageStatsResult`：
     - `control_db_bytes: u64`
     - `transcript_db_bytes: u64`
     - `transcript_wal_bytes: u64`
     - `transcript_used_bytes: u64`
     - `transcript_freelist_bytes: u64`
     - `transcript_freelist_pages: u64`
     - `transcript_page_count: u64`
     - `transcript_page_size: u64`
     - `subagent_events_bytes: u64`
     - `subagent_share_bps: u32`
     - `blobs_total_bytes: u64`
     - `blobs_attachments_bytes: u64`
     - `blobs_inline_media_bytes: u64`
     - `blobs_offloaded_text_bytes: u64`
     - `blobs_ephemeral_bytes: u64`
     - `auriga_managed_total_bytes: u64`
     - `disk_available_bytes: Option<u64>`
     - `native_harness_dirs: Vec<NativeHarnessStorageRef>`
     - `soft_warnings: Vec<StorageSoftWarning>`
     - `eligible_archived_sessions: u64`
     - `eligible_settled_subagents: u64`
     - `already_compacted_items: u64`
     - `auto_compact_enabled: bool`
   - `StorageCompactColdResult`：
     - `compacted_items: u64`
     - `compacted_sessions: u64`
     - `compacted_subagents: u64`
     - `freed_logical_bytes: u64`
     - `freed_blob_bytes: u64`
     - `freed_blob_files: u64`
     - `skipped_active_sessions: u64`
     - `vacuum_reclaimed_pages: u32`
   - **`TimelineHistoryItem` 纯加法扩展**：
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub compacted_at_ms: Option<i64>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub payload_raw_bytes: Option<u64>`

### 5. 控制面端口与跨权限脱敏裁决（`crates/control-plane` & `ADR-0006`）

1. **窄端口扩展（`crates/control-plane/src/ports/snapshot.rs`）**：
   - 在不破坏现有测试的情况下，于 `SnapshotReadSource`（或独立窄端口 `StorageMaintenancePort`，挂入 `AppConfig` 并提供默认 `NoopStorageMaintenancePort`）新增异步/同步可调用边界：
     - `query_storage_stats(&self, archived_session_ids: &[String]) -> Result<StorageStatsResult, ContractErrorCategory>`
     - `compact_cold_history(&self, archived_session_ids: &[String], params: StorageCompactColdParams) -> Result<StorageCompactColdResult, ContractErrorCategory>`
   - **优先采用独立窄端口 `StorageMaintenancePort`**（默认注入 `NoopStorageMaintenancePort`），避免与 `SnapshotReadSource` 的只读纯快照测试夹具产生过多签名耦合，同时保持 `auriga-control-plane` 零依赖 `auriga-transcript` / `auriga-host`。
2. **权限范围与脱敏守卫（`crates/control-plane/src/app/mod.rs`）**：
   - `CommandPayload::StorageStats(_)`:
     - 校验 `grant.read_token().is_some() || grant.admin_token().is_some()`（覆盖 `LocalOwner`、`LocalAdmin` 与 `RemoteClient`，严格拒绝 `RemoteNotifier`）；
     - 执行 `query_storage_stats` 前先从 `control_store.list_sessions(true)` 收集所有 `archived == true` 的会话 ID；
     - 返回前根据 `grant.admin_token().is_none() && matches!(grant.access_scope(), AccessScope::RemoteClient)`（以 `grant.access_scope()` 准确判断远程客户端）：若为 `RemoteClient`，遍历 `res.native_harness_dirs` 强制将 `display_path = None`，彻底消除宿主机本地路径泄漏。
   - `CommandPayload::StorageCompactCold(params)`:
     - 校验 `grant.write_token().is_some() || grant.admin_token().is_some()`（覆盖 `LocalOwner`、`LocalAdmin` 与 `RemoteClient`，严格拒绝 `RemoteNotifier`）；
     - 从 `control_store.list_sessions(true)` 筛选满足 `record.archived && record.updated_at_ms <= archived_cutoff_ms` 的 `archived_session_ids`（若 `archived_min_age_days` 为 `None` 或 `0`，则纳入全部 `record.archived` 会话），通过 `tokio::task::spawn_blocking` 调用 `storage_maintenance_port.compact_cold_history(...)`。
3. **`ADR-0006` 局部修订条款（WP0 同步写入 `docs/architecture/decisions.md`）**：
   - 明确记录：在保持 `ADR-0006` “远程节点禁止执行网关、配对、设备、备份、停机等本机专属运维”总原则不变的前提下，允许持有 `RemoteClient` 授权的客户端（含桌面多节点模式与外部合规客户端）查询目标节点的**本地绝对路径脱敏后**存储拆解账单（`storage_stats`）并触发无损 L1 冷态瘦身（`storage_compact_cold`）。

### 6. `<data_dir>/auriga.toml` `[storage]` 解析、原生目录扫描与 CLI（`crates/host`）

1. **`[storage]` 配置模型与钳制（`crates/host/src/storage_ops.rs`）**：
   - 复用现有无新依赖行级分段 TOML 解析模式（扩展支持 `[storage]` 节，与 `[security]`、`[remote]` 等共存）：
     - `auto_compact_enabled: bool`（默认 `false`）
     - `auto_compact_archived_after_days: u32`（默认 `30`，允许 `0..=3650`）
     - `auto_compact_subagent_after_days: u32`（默认 `7`，允许 `0..=3650`）
     - `auto_compact_interval_seconds: u64`（默认 `21_600` 即 6 小时，合法下限钳制 `>= 60` 秒，测试可通过内存 `HeadlessHostConfig` 覆写为短周期）
     - `auto_compact_max_vacuum_pages: u32`（默认 `256`，钳制 `1..=4096`）
     - `cold_compact_min_inline_bytes: usize`（默认 `1024`，钳制 `>= 256`）
     - `soft_limit_gib: u64`（默认 `10`，`0` 表示关闭该软水位告警；字节换算使用 `saturating_mul(1024 * 1024 * 1024)`）
     - `low_disk_gib: u64`（默认 `5`，`0` 表示关闭该低磁盘余量告警）
2. **已知外部 Harness 原生目录有界只读扫描**：
   - 扫描已知原生目录（例如 `codex`: `$CODEX_HOME` 或 `~/.codex`；`pi`: `$PI_CODING_AGENT_DIR` 或 `~/.pi`），目录不存在则跳过或记 `byte_len = 0`；
   - 使用显式显式栈 DFS 遍历，仅调用 `std::fs::symlink_metadata`：
     - 遇到 `file_type().is_symlink()` 一律跳过不跟随，彻底免疫符号链接循环与逃逸；
     - 深度上限 `MAX_SCAN_DEPTH = 16`，总条目数上限 `MAX_SCAN_ENTRIES = 10_000`；超出任一上限即停止该目录进一步展开并置 `truncated = true`；
     - 单个文件/子目录权限拒绝（`PermissionDenied`）或中途被删（`NotFound`）静默跳过，不中断账单生成。
3. **软水位计算（纯提示，绝不自动淘汰）**：
   - 若 `soft_limit_gib > 0 && auriga_managed_total_bytes > soft_limit_gib * GiB` → 追加 `SnapshotExceedsSoftLimit`；
   - 若 `low_disk_gib > 0`，当 `disk_available_bytes` 存在且 `< low_disk_gib * GiB` → 追加 `DiskLowSpace`。
4. **`HeadlessHost` 自动折叠任务（`crates/host/src/runtime.rs`）**：
   - 在 `HeadlessHostConfig` 新增 `storage_policy: StorageOpsConfig` 与测试可覆写 `auto_compact_interval_override: Option<Duration>`；
   - 当 `auto_compact_enabled == true` 时，启动受 `shutdown_token.child_token()` 管理的周期任务（`select!` 监听停机取消）：仅当 `app.active_session_count().await == 0` 时，查询 `control_store.list_sessions(true)` 得到超期归档会话 ID 并经 `spawn_blocking` 调用 `transcript_store.compact_cold_history(...)`。
5. **`auri doctor` 与 `auri storage` CLI（`crates/host/src/bin/auri.rs`）**：
   - `auri doctor [--json]`：在线时经本机 Owner IPC 先后查询 `CommandPayload::HostDoctor` 与（已向 `LocalAdmin` 放行的）`CommandPayload::StorageStats` 并入 `DoctorReportJson`（绝不跨进程直读宿主独占锁定的 `control.db`）；仅在守护未启动的离线态执行纯只读 `collect_storage_stats_readonly` 采集 `control.db` / `transcript.db` / `blobs/` 统计与磁盘余量，绝不创建或写任何数据库与 `-wal`；
   - `auri storage stats [--json]`：在线经本机 Owner IPC 调用 `StorageStats`；离线纯只读直接统计并输出；
   - `auri storage compact [--archived-days N] [--subagent-days N] [--json]`：
     - 若存在活跃无头宿主且能连接本机 Owner 通道 → 经本机 Owner IPC 调用 `StorageCompactCold`；
     - 否则尝试通过 `DirectoryLock::try_acquire(&paths.lock_file, Some(&meta))` 获取非阻塞独占锁（`host.lock`），若被占用立即报错拒执行（退出非零）；成功获锁后打开 `SqliteControlStore`（仅读归档列表）与 `TranscriptStore`，执行 `compact_cold_history` 后有序关闭释放锁并输出结果。

### 7. 桌面工作台组件、权限裁剪与双内核布局（`clients/apps/desktop-workbench`）

1. **共享组件与纯函数边界**：
   - 新增 `src/workbench/storage-helpers.ts`：包含 `formatBytes(bytes: number)`、`formatBpsPercent(bps: number)`、`summarizeSoftWarnings(stats: StorageStatsResult)`、以及严格脱敏检查辅助函数；
   - 新增 `src/workbench/NodeStoragePanel.tsx`：
     - 接收 `{ nodeId: string; nodeKind: "local" | "remote"; grantedScope: AccessScope | null; transport: SessionTransportPort | null; nextRequestId: () => string; onBanner?: (msg: string | null) => void }`；
     - 展示汇总卡片（Auriga 托管总占用、卷可用空间）、拆解明细（`control.db`、`transcript.db` 有效页 vs Freelist 空闲页、WAL 侧车、子代理占比、分类 `blobs/`、原生参考目录——当 `displayPath === null` 时显示“已脱敏隐藏宿主机路径”）、纯提示软水位告警条（`data-testid="storage-soft-warning-banner"`）、待折叠候选统计、刷新账单按钮与一键瘦身按钮（`data-testid="storage-compact-btn"`）；
     - 点击一键瘦身弹出 `@kobalte/core` `ConfirmDialog`（`data-testid="storage-compact-confirm-dialog"`），文案明确说明“仅折叠已归档会话与已完结子代理过程输出，永久保留全部主对话与图像附件”，确认后下发 `storage_compact_cold`，在结果区展示实际折叠条数与释放字节并自动刷新账单。
2. **双位置严格权限挂载**：
   - **本机节点**：挂载于 `HostOpsPanel.tsx` 运维卡片组内（`local_owner` / `local_admin` 可见）。
   - **远程节点**：在 `DesktopWorkbenchApp.tsx` 主工作区顶部（或可切换节点存储视图标签页，仅当当前激活节点 `nodeEntry()?.kind === "remote"` 且 `grantedScope === "remote_client"` 时可见入口“节点存储”）挂载独立的 `<NodeStoragePanel />`，**绝对不渲染** `HostOpsPanel`；`remote_notifier` 不渲染入口。同时将 `DesktopWorkbenchApp.tsx` 的视图回退守卫拆分为：`ops` 视图仅校验 `!canManage()`，`storage` 视图单独放行 `nodeEntry()?.kind === "remote" && nodeEntry()?.grantedScope === "remote_client"`，防止切换远程节点时被误踢回聊天视图。
   - **软水位提示入口**：当激活节点存在 `softWarnings.length > 0` 时，在节点状态栏展示纯提示性非阻断徽标（`data-testid="node-storage-warning-pill"`）。
   - **跨内核 CSS 防线**：所有表格/数字与长路径卡片统一套用 `min-width: 0`、`overflow-wrap: anywhere`、`flex-wrap: wrap` 与既有 `.ops-grid` 网格规则，确保 `chromium` 与 `webkit` 在 `900×700` 及以下窄视口零水平/垂直溢出。

## Risks / Trade-offs

- **[离线 `auri storage compact` 打开库触发意外恢复或破坏正在运行的未检测进程]** → 强制复用 `DirectoryLock::try_acquire(&paths.lock_file, Some(&meta))` 与宿主完全相同的 `host.lock` 锁文件路径，仅在在线通道明确不可用且成功抢占 `host.lock` 后才允许读写库，锁被占立即失败退出。
- **[大量已归档会话下 L1 冷态折叠单事务耗时过长]** → 在单写线程按每根会话或有限子批顺序更新并在批末执行有界 `PRAGMA incremental_vacuum(max_vacuum_pages)`；每次改写仅读取 SQLite 行内 JSON 与预览文本，绝不回读解压磁盘上的 `tz-*` 大文件，保证耗时与内存可控。
- **[外部 Harness 原生目录存在符号链接循环或百万级缓存文件拖慢 `storage_stats`]** → 使用 `symlink_metadata` 拒绝跟随符号链接，配合 `MAX_SCAN_DEPTH = 16` 与 `MAX_SCAN_ENTRIES = 10_000` 硬截断保护并上抛 `truncated = true` 诚实标记。
- **[`RemoteClient` 权限放宽引入本机信息泄漏或越权风险]** → 控制面按连接授权明确仅放行 `storage_stats` 与 `storage_compact_cold`，在返回路径中由后端强制对 `RemoteClient` 清空 `display_path`，桌面端通过独立 `NodeStoragePanel` 组件物理隔离 `HostOpsPanel`。

## Migration Plan

1. **数据库升级（v1 / v2 / v3 → v4）**：`TranscriptStore::open` 检测到旧版本时在单事务内自动补齐 `transcript_events.compacted_at_ms` 与索引 `idx_transcript_events_compacted` 并置 `PRAGMA user_version = 4`；旧条目 `compacted_at_ms` 默认为 `NULL`，零全量重写成本。
2. **高版本降级保护**：若已升级至 v4 的库被旧版（仅支持 ≤ v3）程序打开，旧版只读检查将安全返回 `IncompatibleNewerSchema` 并拒绝改写任何字节。
3. **默认行为平滑衔接**：`<data_dir>/auriga.toml` 缺失或未配置 `[storage]` 节时，`auto_compact_enabled` 默认为 `false`，用户历史保持完全静止，仅在显式触发一键瘦身、`auri storage compact` 或主动配置开启后台折叠时执行 L1 过程压缩。
