# Design

## Context

`proposal.md` 阐明了当前 `transcript.db` 与 `blobs/` 面对未来高频子 Agent 与长输出场景面临的膨胀敞口。当前工程基线如下：
- `crates/transcript`（`auriga-transcript`）目前处于 `CURRENT_TRANSCRIPT_SCHEMA_VERSION = 2`，在建库时已开启 `PRAGMA auto_vacuum = INCREMENTAL` 与 WAL 模式，但 `blobs` 表以 `blob_id` 为主键并挂单列 `root_session_id`，无法安全支持跨会话内容寻址（CAS）去重；
- `crates/transcript/src/store.rs` 写入合并路径尚无单条目正文硬上限截断，也未接入下行重型载荷压缩外置与内联 Base64 媒体剥离；
- `crates/host/src/blob_read.rs` 服务桌面 `auriga-blob` 与远程 `/api/access/v1/blobs/<blob-id>`，直接从 `blobs/` 按物理字节偏移提供 `206 Range` 与魔数嗅探；
- `crates/host/src/runtime.rs` 已运行由 `CancellationToken` 管理的 `spawn_ephemeral_blob_purge_task` 周期后台维护任务，但尚未在 `active_sessions == 0` 时触发有界 `incremental_vacuum` 与 `wal_checkpoint(TRUNCATE)`。

## Goals / Non-Goals

**Goals:**
1. 实现 `transcript.db` Schema v3 无损只前进迁移（兼容 v1 → v3 与 v2 → v3），建立多对多 `session_blob_refs` 引用索引，确保 CAS 共享大载荷在并发/先后硬删除会话时安全无误删。
2. 落地 WP3：为 `ToolCall` / `ReasoningBlock` / `Unknown` 提供 UTF-8 字符边界安全的 Head+Tail（40% + 60%）单批与跨批滑动截断防爆保护；严守 `ADR-0017` 对 `UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard` 零截断保真。
3. 落地 WP2：实现下行合法光栅图 Base64 Data URI 提取、魔数校验与原字节 CAS 去重落盘（`cm-*`），以及超阈值下行文本 Zstd 透明压缩外置（`tz-*`）、行内紧凑预览、跨批旧外置对象清理、流式限长防解压炸弹读取与 `blob_read.rs` `tz-*` 外部隔离。
4. 落地 WP4：提供 `TranscriptStore::run_idle_maintenance` 有界微步空闲自愈（仅空闲时执行 `PRAGMA incremental_vacuum(max_pages)` + `PRAGMA wal_checkpoint(TRUNCATE)`），接入 `HeadlessHost` `active_sessions == 0` 周期调度，并建立写路径零 `prepare_cached` 大绑定防线。

**Non-Goals:**
- 不实现 WP1（L1 归档会话/完结子代理历史冷态折叠与 `auriga.toml` 定时触发）；
- 不实现 WP5（`auri doctor` / 桌面存储账单、软水位告警与一键瘦身指令）；
- 不修改 `auriga-contract` 线协议结构或 `clients/` 前端代码。

## Decisions

### 1. `transcript.db` Schema v3 与单事务无损迁移契约

在 `crates/transcript/src/schema.rs` 将 `CURRENT_TRANSCRIPT_SCHEMA_VERSION` 升至 `3`：

```sql
-- 1) blobs 表增量扩展列（单事务 ALTER TABLE，带幂等列检查 ensure_column_exists）
ALTER TABLE blobs ADD COLUMN compression TEXT NOT NULL DEFAULT 'none';
ALTER TABLE blobs ADD COLUMN raw_byte_len INTEGER NOT NULL DEFAULT 0;
ALTER TABLE blobs ADD COLUMN storage_kind TEXT NOT NULL DEFAULT 'attachment';
-- 迁移时同步回填既有行：UPDATE blobs SET raw_byte_len = byte_len WHERE raw_byte_len = 0 AND byte_len > 0;

-- 2) 新增 CAS 引用关联表（实现多会话去重引用计数语义）
CREATE TABLE IF NOT EXISTS session_blob_refs (
  root_session_id TEXT NOT NULL,
  blob_id         TEXT NOT NULL,
  created_at_ms   INTEGER NOT NULL,
  PRIMARY KEY (root_session_id, blob_id)
);
CREATE INDEX IF NOT EXISTS idx_session_blob_refs_blob ON session_blob_refs (blob_id);
-- 迁移时同步回填既有持久附件：
-- INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)
-- SELECT root_session_id, blob_id, created_at_ms FROM blobs
-- WHERE root_session_id IS NOT NULL AND trim(root_session_id) != '' AND is_ephemeral = 0;

-- 3) transcript_events 表增量扩展列
ALTER TABLE transcript_events ADD COLUMN payload_blob_id TEXT;
ALTER TABLE transcript_events ADD COLUMN payload_raw_bytes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transcript_events ADD COLUMN truncated_bytes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transcript_events ADD COLUMN extracted_blobs_json TEXT;
```

- **高版本只读拒启**：`check_newer_schema_read_only` 对 `user_version > 3` 维持只读打开即拒，返回 `TranscriptError::IncompatibleNewerSchema`，绝不创建 `-wal` / `-shm` 或修改原库任何字节。
- **v1 → v3 / v2 → v3 统一路径**：`initialize_schema` 在 `existing_ver == 1` 时依次执行 `migrate_v1_to_v2_in_tx` 与 `migrate_v2_to_v3_in_tx`（包裹在同一个 SQLite 事务内），`existing_ver == 2` 时执行 `migrate_v2_to_v3_in_tx`，确保单事务原子提交或回滚。

### 2. 配置边界与存储结构契约（`TranscriptStoreConfig` & `StoredTimelineItem`）

1. **`TranscriptStoreConfig` 新增字段与校验**（`crates/transcript/src/store.rs`）：
   - `max_item_persist_bytes: usize`（默认 `1_048_576` / `1 MiB`）；`open()` 强制校验 `>= 4096`，低于下限返回 `TranscriptError::InvalidArgument`，严禁通过 `0` 绕过防爆限制。
   - `inline_offload_threshold_bytes: usize`（默认 `16_384` / `16 KiB`）；`open()` 校验 `>= 512`。
   - `zstd_compression_level: i32`（默认 `3`，合法范围 `1..=19`）。
   - `max_decompress_bytes: usize`（默认 `8 * 1024 * 1024` / `8 MiB`）；`open()` 校验 `>= max_item_persist_bytes` 且 `<= HARD_MAX_DECOMPRESS_BYTES`（绝对安全天花板 `64 MiB`），防止合法落盘过程文本在读回时被误拒绝，同时与有效解压上限配合防 OOM。
   - `inline_media_min_bytes: usize`（默认 `4_096` / `4 KiB`）。
2. **`StoredTimelineItem` 扩展字段**（`crates/transcript/src/store.rs` 直接在 `StoredTimelineItem` 新增公开字段并同步更新所有工作区内构造方）：
   - `truncated_bytes: u64`（该条目因超出 `max_item_persist_bytes` 被裁减的累积字节数，未截断为 `0`）；
   - `payload_blob_id: Option<String>`（若正文外置到 `tz-*`，记录对应 `blob_id`，行内仍透明还原完整 `text`）；
   - `extracted_blobs: Vec<ExtractedBlobRef>`（`{ blob_id, media_type, raw_bytes, sha256_hex }`，按出现顺序记录已从正文提取的 `cm-*` 媒体清单）。
3. **`IdleMaintenanceReport`**（`crates/transcript/src/store.rs`）：
   - `{ skipped: bool, skip_reason: Option<&'static str>, vacuum_ran: bool, freelist_before: u64, freelist_after: u64, wal_checkpointed: bool, wal_busy: bool }`。

### 3. WP3 单条目硬上限与滑动 Head+Tail 截断状态机

- **分类规则**：
  - 允许截断：`TimelineItemKind::ToolCall`、`TimelineItemKind::ReasoningBlock`、`TimelineItemKind::Unknown`；
  - 严禁截断：`UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard`。
- **UTF-8 安全裁切算法**（写入专用辅助模块 `crates/transcript/src/compaction.rs`）：
  - 设预算 `limit = config.max_item_persist_bytes`；当正文字节长度 `len <= limit` 时原样保留；
  - 当 `len > limit` 时，构造含明确分隔标记的截断文案（例如 `"\n...[truncated by auriga-transcript]...\n"`，长度 `marker_len`），可用正文预算 `budget = limit - marker_len`；
  - 分配头部目标预算 `head_budget = (budget * 40) / 100`，尾部目标预算 `tail_budget = budget - head_budget`；
  - 头部取 `floor_char_boundary(s, head_budget)`，尾部从 `s.len() - tail_budget` 向右对齐 `ceil_char_boundary(s, start)`（并确保头尾切片区间不重叠），计算实际裁减字节 `dropped = len - head.len() - tail.len()`，合并为 `format!("{head}{marker}{tail}")` 并记录 `truncated_bytes += dropped`。
- **跨批 `Append` 与 `Replace` 语义**：
  - 读出旧行 `old_payload_blob_id`、`old_truncated_bytes` 与行内 `payload_json.text_delta`。**无论 `old_truncated_bytes == 0` 还是 `> 0`**，只要旧行 `old_payload_blob_id.is_some()` 且合并模式为 `Append`，写线程 MUST 先按“合法条目有效解压上限（见下文 §4）”通过同一限长流式解码器还原旧 `tz-*` 完整已落盘正文作为 `old_text`（若旧 `tz-*` 物理文件缺失、损坏或真实解压超出有效上限，则保守降级回退使用行内 `payload_json.text_delta` 并记录告警，不阻断落盘也不误标 `has_write_gap`；L0 正常超 `max_decompress_bytes` 且在 `HARD_MAX_DECOMPRESS_BYTES` 内的合法正文绝不会触发降级覆写销毁）：
    - 若 `item.merge_mode == Replace`：抛弃旧正文与旧 `truncated_bytes`，对新正文先执行内联媒体提取，再执行单次 Head+Tail 截断判定，最后判定 `tz-*` 外置；
    - 若 `item.merge_mode == Append` 且 `old_truncated_bytes == 0`：先拼接 `old_text + delta_text`，完成内联媒体提取后若仍 `<= limit` 直接保存；若超过 `limit` 则执行首次 Head+Tail 截断（40% 头 + 60% 尾），最后判定 `tz-*` 外置；
    - 若 `item.merge_mode == Append` 且 `old_truncated_bytes > 0`（已进入滑动截断态）：从还原后的完整 `old_text` 拆分锁定原有头部前缀 `old_head`（`marker` 之前部分）与原有尾部 `old_tail`（`marker` 之后部分）；先对 `old_tail + delta_text` 执行内联光栅图提取，随后计算可用尾部预算 `available_tail_budget = limit.saturating_sub(old_head.len() + marker.len())`：若 `available_tail_budget > 0`，对齐 UTF-8 边界截留最新尾部并把本次新丢弃字节数累加至 `truncated_bytes`；若因配置调小导致 `old_head.len() + marker.len() >= limit`，则退化按当前 `limit` 对合并正文重做一次 Head+Tail 截断确保 `final_text.len() <= limit` 始终成立；最后执行 `tz-*` 外置判定。

### 4. WP2 内联 Base64 媒体去重与 Zstd 下行文本外置及隔离边界

- **处理管线顺序（每个锚点合并落盘时）**：
  1. 先对本次完整合并正文（或增量片段——注意 Base64 Data URI 跨批拼接完整性：在合并出当前完整正文后统一扫描）执行 **内联安全光栅图提取**；
  2. 再对提取替换占位符后的正文执行 **WP3 硬上限检查与 Head+Tail 截断**（`ToolCall`/`ReasoningBlock`/`Unknown`）；
  3. 最后判断当前正文长度是否 `> config.inline_offload_threshold_bytes`，决定内联存 SQLite 还是走 `tz-*` Zstd 压缩外置。
- **保留前缀与 CAS 去重一致性守卫**：
  - 上行暂存接口 `TranscriptStore::stage_ephemeral_blob` 与 `put_blob`（`is_ephemeral == true` 时）严禁接收以 `cm-` 或 `tz-` 内部保留前缀开头的 `blob_id`，命中立即拒绝返回 `TranscriptError::InvalidBlobId`；
  - 内部 CAS 写入 `cm-*` / `tz-*` 时，若 `blobs` 表已存在同 `blob_id` 记录，必须校验其满足 `is_ephemeral == 0`、`storage_kind`、`compression` 与 `sha256_hex` 完全一致且物理文件存在于磁盘；仅在全部一致时跳过物理写盘，若物理文件缺失或元信息异常则重写入盘并修复元数据（若发现残留同 ID 异常临时行则拒绝覆盖或报错隔离）。
- **内联 Base64 媒体提取契约（`cm-<32 hex>`）**：
  - 扫描模式严格限定为 `data:image/(png|jpeg|jpg|gif|webp);base64,<payload>`（大小写不敏感匹配前缀，载荷仅取合法 Base64 字符集含填充 `=`，在引号、空白、换行或右括号前结束，拒绝内联 SVG/HTML/XML）；
  - 使用 `base64::engine::general_purpose::STANDARD` 解码（容忍常见换行清理后解码或严格标准解码），若解码失败或字节数 `< config.inline_media_min_bytes` 则保留原串；
  - 魔数二次校验（复核文件头分别匹配 PNG `\x89PNG\r\n\x1a\n`、JPEG `FF D8 FF`、GIF `GIF87a`/`GIF89a`、WebP `RIFF....WEBP`），魔数与声明 MIME 均须属于安全光栅图白名单，不符则保守保留原串；
  - 计算原始解码字节 `SHA-256`，生成 `blob_id = format!("cm-{}", &sha256_hex[..32])`（长度 35 字符，严格满足 `validate_blob_id` 的 `16..=64` 小写字母/数字/`-` 规则）；
  - 按上述一致性守卫校验并按需调用 `write_blob_atomic` 写入**未压缩原始二进制**并插入 `blobs`（`compression = 'none'`, `storage_kind = 'inline_media'`, `raw_byte_len = len`, `byte_len = len`, `root_session_id = NULL` 以示公共 CAS 对象，由 `session_blob_refs` 承接归属）；
  - 始终执行 `INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)` 建立当前会话引用，并将 Data URI 替换为 `[auriga-blob:{blob_id} {canonical_mime} {len}B]`，记录至 `extracted_blobs_json`（增量去重合并）。
- **下行文本 Zstd 透明压缩外置（`tz-<32 hex>`）**：
  - 正文 `raw_bytes = final_text.as_bytes()` 若 `raw_bytes.len() > config.inline_offload_threshold_bytes`：
    - 计算原始 UTF-8 `SHA-256`，生成 `blob_id = format!("tz-{}", &sha256_hex[..32])`；
    - 按上述一致性守卫校验，未落盘时经 `zstd::stream::encode_all(raw_bytes, level)` 压缩后调用 `write_blob_atomic` 落盘，插入 `blobs`（`compression = 'zstd'`, `storage_kind = 'offload_text'`, `byte_len = compressed.len()`, `raw_byte_len = raw_bytes.len()`, `root_session_id = NULL`）；
    - 建立当前会话 `session_blob_refs` 引用；
    - SQLite `transcript_events.payload_json` 中 `text_delta` 替换为紧凑预览 `build_compact_preview(&final_text, 1024)`（UTF-8 边界安全的首 ~450B + 省略提示 + 尾 ~450B，总字节 `<= 1024`），并填充 `payload_blob_id = Some(blob_id)`、`payload_raw_bytes = raw_bytes.len()`。
  - **跨批旧 `tz-*` 清理**：若该锚点更新前已有 `old_payload_blob_id` 且不同于新的 `new_payload_blob_id`（例如换为新 `tz-*` 或回落为内联），在同事务提交后检查当前会话的 `transcript_events` 是否还有任何行引用 `old_payload_blob_id`；若已无引用则删除 `(root_session_id, old_payload_blob_id)` 的 `session_blob_refs` 行；若全局 `session_blob_refs` 已无任何会话引用且 `is_ephemeral = 0`，删除该 `blobs` 主表行并在事务提交后移除磁盘文件。
- **只读分页及跨批还原的流式限长解码与降级（区分合法 L0 超限与解压炸弹）**：
  - 定义单条目绝对内存安全天花板 `HARD_MAX_DECOMPRESS_BYTES: usize = 64 * 1024 * 1024`（`64 MiB`），并按条目类型与核验后的原始长度计算有效解压上限 `effective_limit`：
    - 对可截断过程条目（`ToolCall`、`ReasoningBlock`、`Unknown`）或未登记有效原始长度的条目：严格取 `effective_limit = config.max_decompress_bytes`；
    - 对 L0 免截断核心条目（`UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard`）：当 SQLite 登记的 `transcript_events.payload_raw_bytes > 0` 且（在可查询时）与 `blobs.raw_byte_len` 一致时，取 `effective_limit = config.max_decompress_bytes.max(verified_raw_bytes).min(HARD_MAX_DECOMPRESS_BYTES)`（写线程与读线程在超 `HARD_MAX_DECOMPRESS_BYTES` 时均拒绝继续无界分配以守卫 OOM）。
  - 读取到 `payload_blob_id = Some(id)` 时，打开 `blob_file_path(&blobs_dir, id)` 并使用 `zstd::stream::Decoder::new(file)?.take((effective_limit + 1) as u64)` 读取至 `Vec<u8>`：
    - 若读取字节 `> effective_limit`（真实解压炸弹，如磁盘文件被替换为超高压缩比膨胀帧或超越登记的 `raw_byte_len`）则立即停止读取，记录告警并保守降级回退至行内 `payload_json` 紧凑预览，绝不 OOM 或阻断整页读取；
    - 若文件缺失、损坏或非合法 UTF-8：同样保守降级返回行内预览，保证历史列表与分页可用性。
- **外部下行安全隔离（`crates/host/src/blob_read.rs`）**：
  - `read_blob_range_from_dir` 在 `validate_blob_id` 校验后，若 `raw_blob_id.starts_with("tz-")` 直接返回 `Ok(BlobReadOutcome::NotFound)`，阻止内部压缩文本外置帧通过桌面 `auriga-blob://` 或远程 `/api/access/v1/blobs/` 被直接下载；`cm-*` 原字节光栅图正常通过魔数探测与 `206 Range` 读取。

### 5. CAS 引用计数安全硬删除

- **统一持久引用登记**：`exec_claim_for_session`（上行临时附件转正）与 `put_blob`（当 `is_ephemeral == false` 且指定 `root_session_id` 时）同步执行 `INSERT OR IGNORE INTO session_blob_refs (root_session_id, blob_id, created_at_ms)`。
- **硬删除原子流程（`exec_delete_session_hard`）**：
  1. 在写事务内先删除目标会话 `transcript_events`、`session_subagents`、`transcript_sessions`、`active_dirty_sessions`；
  2. 收集本会话在 `session_blob_refs` 与旧兼容列 `blobs.root_session_id = ?1` 关联的全部候选 `blob_id` 集合；
  3. 执行 `DELETE FROM session_blob_refs WHERE root_session_id = ?1` 及 `UPDATE blobs SET root_session_id = NULL WHERE root_session_id = ?1 AND is_ephemeral = 0`（对仍被其他会话引用的共享 `Blob` 解除与已删会话的旧单列关联）；
  4. 仅筛选满足 `is_ephemeral = 0 AND NOT EXISTS (SELECT 1 FROM session_blob_refs r WHERE r.blob_id = blobs.blob_id)` 的候选 `blob_id` 以及属于该会话的残留 `is_ephemeral = 1` 孤儿记录，执行 `DELETE FROM blobs WHERE blob_id = ?1`；
  5. 事务提交后再移除步骤 4 真正归零的物理文件，并执行 `PRAGMA incremental_vacuum(0)`。

### 6. WP4 空闲微步自愈与大绑定非缓存防线

- **`TranscriptStore::run_idle_maintenance(max_pages: u32)`**：
  - 派发至专用单写线程 `WriteCmd::IdleMaintenance { max_pages: max_pages.clamp(1, 4096), reply }`；
  - 写线程入口先检查当前内存合并批 `batch.is_empty()`（若仍有挂起待刷则跳过并返回 `skip_reason = Some("pending_batch")`）及 `SELECT 1 FROM active_dirty_sessions LIMIT 1`（非空则返回 `skip_reason = Some("active_dirty_sessions")`）；
  - 读取 `freelist_before = PRAGMA freelist_count`，当 `freelist_before > 0` 时执行 `PRAGMA incremental_vacuum({max_pages})` 并读 `freelist_after`；
  - 执行 `PRAGMA wal_checkpoint(TRUNCATE)`，读取返回的 `(busy, log, checkpointed)`，若 `busy != 0` 置 `wal_busy = true` 优雅返回而不视作错误。
- **`HeadlessHost` 后台调度联动（`crates/host/src/runtime.rs`）**：
  - 在 `HeadlessHostConfig` 增加 `idle_maintenance_interval: Duration`（默认 `Duration::from_secs(300)`，`idle_maintenance_max_pages: u32` 默认 `256`）；
  - 在 `spawn_ephemeral_blob_purge_task` 或并列受 `shutdown.cancelled()` 监管的维护循环中，当达到空闲自愈周期且实时查询 `app.active_session_count() == 0`（仅新增控制面轻量化无副作用只读原子计数/方法或利用既有状态统计，确认严格零阻塞）时，通过 `tokio::task::spawn_blocking` 调用 `transcript_store.run_idle_maintenance(max_pages)`；停机时与既有后台任务同步取消并 `join`。
- **SQLite 大绑定防线**：
  - `crates/transcript/src/` 与 `crates/host/src/control_store.rs` 严禁对携带文本/Blob 字节的大参数写语句使用 `prepare_cached`，所有写入统一使用 `execute`/`prepare`（随作用域释放 `sqlite3_stmt`）；在 `crates/transcript` 单元测试中加入源码静态扫描断言禁止 `prepare_cached` 并执行连续多次 `> 64 KiB` 参数写入验证无报错与连接稳健。

### 7. 依赖与供应链选型对比

- **对比**：备选方案为纯 Rust `flate2`（`miniz_oxide`）与官方 C 源码静态编译 `zstd`。`flate2` 无 C 构建依赖但日志/JSON 压缩比与解压吞吐略逊；用户已明确选定 `zstd` 追求更高压缩比（5x–10x）与更快解压性能。
- **约束配置**：根 `Cargo.toml` 声明 `zstd = { version = "...", default-features = false }`（禁用 `pkg-config`、不启用 `zstdmt` 多线程以免引入多余线程/构建依赖），仅在 `crates/transcript/Cargo.toml` 启用 `zstd.workspace = true` 与 `base64.workspace = true`。实施阶段同步更新 `docs/dependencies.md` 并跑通 `cargo deny check` 验证 `MIT` / `BSD-3-Clause` 许可放行与无重复恶意传递依赖。

## Risks / Trade-offs

- **[Zstd C 静态编译与 `cargo-deny` 许可识别风险]** → 在 `Cargo.toml` 严禁开启 `pkg-config` 特性，固定最小特性集并依托三平台 CI 与 `cargo deny check` 实测 `zstd` / `zstd-sys` 的 `MIT` / `BSD-3-Clause` 许可证与静态编译。
- **[`zstd` 解压炸弹或损坏 Blob 阻塞只读分页]** → 读取端强制通过流式解码器 + `Read::take(effective_limit + 1)` 限长读（过程条目受 `max_decompress_bytes` 约束，L0 核心条目受核验后 `raw_byte_len` 与 `HARD_MAX_DECOMPRESS_BYTES = 64 MiB` 约束），超限/损坏/缺失时保守降级回退 SQLite 行内 `head_tail_preview`，绝不 OOM 或阻断整页历史查询。
- **[流式追加跨批外置产生中间 `tz-*` 孤儿文件]** → 同一锚点切换 `payload_blob_id` 时在同事务检查旧 `tz-*` 会话级引用是否清零，无引用则解除 `session_blob_refs` 并在全局引用归零时立即删库删文件。
- **[`wal_checkpoint(TRUNCATE)` 与只读分页连接并发遇 `SQLITE_BUSY`]** → 专用写线程在 `active_dirty_sessions` 为空时方尝试 `TRUNCATE`，若遇短暂并发只读查询返回 `busy != 0`，记录 `wal_busy = true` 跳过本次等待下个周期，不影响只读响应延迟。

## Migration Plan

1. **只前进升级（v1 / v2 → v3）**：首次在已存在 v1 或 v2 `transcript.db` 上启动新版 `TranscriptStore::open` 时，在单事务内自动补齐 `blobs` / `transcript_events` 新列、创建 `session_blob_refs` 及其索引、回填已有持久 `blobs` 引用并更新 `PRAGMA user_version = 3`；旧事件 `payload_blob_id` 为 `NULL`，读取逻辑直接兼容返回原行内正文，无需后台全量重写历史。
2. **回滚与防降级保护**：若在升级至 v3 后降级回退旧版二进制，旧版会通过 `check_newer_schema_read_only` 检测到 `user_version > supported` 并安全拒绝打开（零字节破坏），需确保升级前按常规维护文档操作或继续使用支持 v3 的新版本。
