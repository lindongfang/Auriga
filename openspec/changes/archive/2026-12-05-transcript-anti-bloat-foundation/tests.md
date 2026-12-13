# Tests

## 共用执行条件与真实边界

- **隔离临时数据目录与日志目录**：全部用例均在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、独立临时 `transcript.db`、`blobs/` 与独立本机通道端点）中执行，严禁读写用户真实本地应用数据目录、生产配置、真实 `control.db` / `transcript.db` 或原生会话历史。
- **受管进程树与句柄清理**：每条用例结束、超时或断言失败中止时，均须按序关闭测试客户端连接、排空并关闭 `TranscriptStore` 专用写线程、完成 `HeadlessHost` 确定性五步停机或强杀测试受管子进程树（确认 `host.lock` 释放且 OS 进程表无残留 PID），并彻底删除全部临时目录与套接字残留。
- **真实存储/压缩内核与可控测试边界**：`auriga-transcript` 验收直接运行真实 `rusqlite` SQLite 引擎、静态编译的 `zstd` 编解码流、严格 `base64` 解码与本地临时文件系统（零外部子进程）；`auriga-host` 守护验收采用缩时配置参数（如 `idle_maintenance_interval` 设为 `50 ms` 级别、`max_item_persist_bytes` 设为 `4096 B` 可控阈值）与仓库内确定性模拟 ACP stdio 子进程验证真实多线程/异步运行、取消令牌与 `read_blob_range_from_dir` / HTTP Range 行为；详细运行日志存入被 `.gitignore` 忽略的 `testing/runs/transcript-anti-bloat-foundation/` 目录（本文档仅用行内反引号文本提及）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | TRNS-011 |
| specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2 无损升级 v3 与高版本库防降级保护 | TRNS-011 |
| specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收 | TRNS-012 |
| specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、路径防穿越、共享 CAS 引用安全硬删与空间回收 | TRNS-012 |
| specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | TRNS-013 |
| specs/session-transcript/spec.md | 下行重型文本 Zstd 透明外置与内联 Base64 媒体去重落盘 | 内联光栅图去重落盘、主动载荷拒绝提取与下行文本外置透明还原边界 | TRNS-014、TRNS-015、TRNS-016 |
| specs/session-transcript/spec.md | 空闲期有界微步物理自愈与大绑定语句非缓存防线 | 活跃写入期间安全跳过自愈、空闲期回收空闲页与截断 WAL 文件 | TRNS-017、TRNS-018 |
| specs/host-daemon/spec.md | 无头宿主空闲期周期性快照存储微步自愈与下行安全隔离 | 活跃期间跳过、空闲归零自动触发自愈、停机取消及下行端点前缀隔离 | DAEM-019、DAEM-020 |

## Cases

### TRNS-011 `transcript.db` v3 全新建库、v1/v2 单事务无损迁移回填与高版本只读零字节拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）的隔离临时目录中执行四组校验：① **全新 v3 建库**：调用 `TranscriptStore::open` 创建全新 `transcript.db`，检查 `PRAGMA auto_vacuum`、`PRAGMA journal_mode`、`PRAGMA user_version`、`session_blob_refs` 表及 `idx_session_blob_refs_blob` 索引、`blobs` 新增列（`compression`、`raw_byte_len`、`storage_kind`）与 `transcript_events` 新增列（`payload_blob_id`、`payload_raw_bytes`、`truncated_bytes`、`extracted_blobs_json`），并写入携带上游签发 `TimelineGeneration` 与 `event_seq` 的测试记录核对原样消费；② **v1 → v3 单事务迁移**：用显式 SQLite DDL 构造 `user_version = 1` 的旧库并写入多条 `transcript_sessions`、`transcript_events`、`active_dirty_sessions` 与持久/临时 `blobs` 记录，调用 `TranscriptStore::open` 升级后检查表列索引、历史行完整性、`blobs.raw_byte_len` 回填与 `session_blob_refs` 仅对 `is_ephemeral = 0` 持久行回填（另测缺失部分列或重复迁移时的 `ensure_column_exists` 幂等性）；③ **v2 → v3 单事务迁移**：构造 `user_version = 2` 且含 `session_subagents`、主子时间线事件及 `blobs` 持久/临时记录的旧库，调用 `TranscriptStore::open` 升级后校验 `session_subagents` 零丢失、`user_version == 3` 与 `session_blob_refs` 精确回填；④ **高版本 `> 3` 防降级保护**：准备包含历史行且 `PRAGMA user_version = 99`（及边界 `user_version = 4`）的只读测试库，记录打开前字节级 SHA-256 与目录文件列表，调用 `TranscriptStore::open` 后再次计算 SHA-256 并核查目录，停机后清理临时目录。
- 预期结果：① 全新库 `auto_vacuum == 2`（`INCREMENTAL`）、`journal_mode == "wal"`、`user_version == 3` 且全部 v3 表、列与索引创建完整；② `v1` 与 `v2` 库均在单事务内无损升至 `user_version == 3`，原有时间线、`session_subagents` 与 `blobs` 零丢失，`blobs.raw_byte_len` 按既有 `byte_len` 回填，且仅非临时且关联会话的持久 `Blob` 回填至 `session_blob_refs`；③ 高版本库打开立即返回 `TranscriptError::IncompatibleNewerSchema { found, supported: 3 }`，原文件字节级 SHA-256 与打开前严格一致且目录中未新生成 `-wal` 或 `-shm` 文件。

### TRNS-012 合法大载荷原子写入、路径防穿越、多会话共享 CAS 引用安全硬删至归零回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 v3 `TranscriptStore`：① 执行合法 `put_blob` 原子写入与 `read_blob_range` 切片校验、传参 `../escape`、`a/b`、`a\b`、`C:\evil`、含 `\0` 空字节及过短/超长非法 `blob_id` 调用读写接口、以及预设过期 `ephemeral` 临时 `Blob` 与超宽限 `.tmp-orphan` 文件并调用 `purge_expired_ephemeral_blobs(now_ms)`；② 让会话甲与会话乙通过同一共享 CAS `Blob`（如相同提取图像 `cm-*` 或共享 `tz-*` 正文）各自登记 `session_blob_refs` 引用，同时为会话甲额外写入其独享持久 `Blob`（`blob-only-a`）、多条 `session_subagents` 委派侧表记录与跨越多个 SQLite 数据库页（`>= 64 KiB`）的会话甲事件，同时通过直接构造或旧列方式验证 `blobs.root_session_id = "甲"` 与 `session_blob_refs` 共存场景；③ 调用 `delete_session_hard("甲")` 删除会话甲，核对会话甲的 `transcript_events`、`session_subagents`、`transcript_sessions`、`active_dirty_sessions`、`session_blob_refs`、独享 `blob-only-a` 库行与磁盘文件、`PRAGMA freelist_count` 增量回收状态，以及共享 `Blob` 元数据、磁盘文件与会话乙数据及引用完整性；④ 随后调用 `delete_session_hard("乙")` 彻底删除会话乙，核查共享 `Blob` 库行、物理文件及 `blobs/` 目录残留与 `PRAGMA freelist_count`，最后停机清理临时目录。
- 预期结果：① 合法 `Blob` 原子写盘且区间读取与 `sha256_hex` 精确匹配，非法 `blob_id` 立即返回 `TranscriptError::InvalidBlobId` 且零触及文件系统，过期临时文件与孤儿 `.tmp-*` 被清除；② 彻底删除会话甲后，甲在全表记录、`session_blob_refs` 行与独享 `blob-only-a` 库行和磁盘文件均彻底移除并触发 `PRAGMA incremental_vacuum` 回收空闲页，**而被会话乙引用的共享 `Blob` 的 `blobs` 主表行、会话乙 `session_blob_refs` 行及物理磁盘文件必须完整留存且可正常读取**；③ 仅当彻底删除会话乙使全局引用归零后，共享 `Blob` 才从 `blobs` 表与 `blobs/` 磁盘文件物理清除，释放空闲页并再次回收。

### TRNS-013 `TranscriptStoreConfig` 下限校验、过程条目单批及跨批滑动 UTF-8 安全 Head+Tail 截断与 L0 免截断

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录执行配置边界与截断回归：① **配置上下限防御**：分别传入 `max_item_persist_bytes = 0`、`max_item_persist_bytes = 4095`、`inline_offload_threshold_bytes = 511`、`zstd_compression_level = 0` / `20`、`max_decompress_bytes < max_item_persist_bytes` 与 `max_decompress_bytes > HARD_MAX_DECOMPRESS_BYTES`（如 `64 MiB + 1`）调用 `TranscriptStore::open`；② **单批 UTF-8 安全 Head+Tail 截断**：以 `max_item_persist_bytes = 4096`（`inline_offload_threshold_bytes = 512` 与 `>= 4096` 两组边界）打开实例，向 `ToolCall`、`ReasoningBlock` 与 `Unknown` 分别写入远超 `4096` 字节且在 `40%` 与 `60%` 切点附近布满 2/3/4 字节中文和 Emoji（如 `🦀`）的单批正文，排空后调用 `query_turns_page_scoped` 读回；③ **跨批滑动截断（含已截断外置 `tz-*` 还原与损坏降级）及 `Replace` 重置**：在 `max_item_persist_bytes = 4096, inline_offload_threshold_bytes = 512` 下，针对同一 `ToolCall` 锚点连续跨 3 个刷新批次以 `DeltaMergeMode::Append` 追加载荷，覆盖：（a）“先走 `tz-*` 外置未超限、随后跨批超越 `4096 B` 触发首次截断”；（b）“已截断且已外置 `tz-*`（行内仅存约 `450 B` 首尾预览，完整头部约 `1600 B` 存在 `tz-*`）后，再跨批 `Append` 新增量”；（c）“另立对照锚点在已截断外置 `tz-*` 后手动删除或损坏其磁盘 `tz-*` 文件再跨批 `Append`”（核查 `recovery_snapshot` 是否误标缺口）；另对一已截断锚点以 `DeltaMergeMode::Replace` 写入短正文与新超限正文；④ **L0 核心对话跨批超限免截断保真**：在 `max_item_persist_bytes = 4096, max_decompress_bytes = 4096, inline_offload_threshold_bytes = 512` 配置下，向 `AssistantMessage` 跨多批 `Append` 写入累计超过 `8192` 字节（已走 `tz-*` 外置且超出 `max_decompress_bytes`、处于 `HARD_MAX_DECOMPRESS_BYTES` 内）的正文，同时向主/子对话的 `UserPrompt`、`SubagentDelegation` 与 `ApprovalCard` 写入超过 `8192` 字节的多字节长正文并排空读回，最后停机清理临时目录。
- 预期结果：① 所有越界配置（含 `0` 绕过与超 `HARD_MAX_DECOMPRESS_BYTES` 上限）均在 `open` 阶段立即返回 `TranscriptError::InvalidArgument`；② 超限的 `ToolCall`、`ReasoningBlock`、`Unknown` 落盘后 `text.len() <= 4096`、全部字符串均可通过合法 UTF-8 校验（无乱码截断或 panic）、包含头部约 `40%` 内容与尾部约 `60%` 内容及截断标记，且 `truncated_bytes` 精确等于被丢弃总字节数；③ 已截断且已外置 `tz-*` 的锚点在后续跨批 `Append` 时，写线程先从旧 `tz-*` 限长流式解码还原完整正文再做滑动截断，原约 `1600 B`（`40%`）头部窗口必须完整保留（绝不退化为约 `450 B` 行内预览头）、尾部更新并累加 `truncated_bytes` 且旧外置 `tz-*` 按需同步清理；当旧 `tz-*` 文件意外缺失或损坏时，后续跨批 `Append` 保守降级回退使用行内预览继续拼接落盘而不阻断写入，且 `recovery_snapshot` 保持 `has_write_gap == false`；`Replace` 后按新正文重新计算 `truncated_bytes`；④ 跨多批 `Append` 累计超过 `8192 B` 且超 `max_decompress_bytes` 的 `AssistantMessage`（L0）跨批拼接绝不被降级销毁，与其余核心条目（`UserPrompt`、`SubagentDelegation`、`ApprovalCard`）均在只读分页查询时完整无损还原全部内容且 `truncated_bytes == 0`。

### TRNS-014 下行内联光栅图像 Base64 提取校验、CAS 去重落盘、主动载荷拒绝与保留前缀防占用

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 v3 `TranscriptStore`（`inline_media_min_bytes = 64` 或默认 `4096` 验证阈值，同时覆盖大小写前缀 `DATA:IMAGE/PNG;BASE64,` 与跨批完整拼接后扫描）：① 在会话甲的 `ToolCall` 与会话乙的 `AssistantMessage` 中分别写入携带完全相同合法 PNG 原始二进制编码的 Base64 Data URI，另在会话甲写入合法 JPEG（`FF D8 FF`）、GIF（`GIF89a`）与 WebP（`RIFF....WEBP`）Data URI；② 在同一批次中再写入四类负向样本：（a）`data:image/svg+xml;base64,...`、`data:text/html;base64,...` 与 `data:application/xml;base64,...` 主动文本载荷；（b）声明为 `data:image/png;base64,...` 但解码字节为 `<svg><script>alert(1)</script></svg>` 或随机非 PNG 魔数的伪造载荷；（c）非法 Base64 字符载荷；（d）合法 PNG 但解码字节 `< inline_media_min_bytes` 的极小载荷；③ **上行保留前缀阻断检查**：通过 `stage_ephemeral_blob`（以及 `put_blob` 传 `expires_at_ms = Some(...)`）分别提交合法长度但带内部保留前缀的 `cm-0123456789abcdef0123456789abcdef`、`tz-0123456789abcdef0123456789abcdef` 及上述步骤①已落盘同 ID 的 `cm-*` 标识；④ 排空落盘后，通过只读分页 API 与直连 SQLite 只读查询检查 `transcript_events.extracted_blobs_json`、`blobs` 表行数与 `storage_kind`/`compression` 字段、`session_blob_refs` 关联及 `blobs/` 目录物理文件，最后停机清理临时目录。
- 预期结果：① PNG、JPEG、GIF、WebP 合法载荷均被提取为原字节二进制落盘，标识严格符合 `cm-<32 hex>`（且为原始二进制 `SHA-256` 前缀），`blobs` 表记录 `compression = "none"`、`storage_kind = "inline_media"`、`byte_len == raw_byte_len`、`root_session_id IS NULL`；② 会话甲与会话乙的相同 PNG 仅在 `blobs/` 保留 `1` 份去重物理文件与 `1` 条 `blobs` 行，而 `session_blob_refs` 分别持有会话甲与会话乙的独立引用，正文内均被替换为 `[auriga-blob:<blob_id> <canonical_mime> <len>B]` 且 `StoredTimelineItem.extracted_blobs` 准确登记；③ 主动载荷（SVG/HTML/XML）、魔数不符伪造载荷、非法 Base64 与低于最小字节阈值载荷均严禁提取，正文保持原样且未在 `blobs/` 生成任何物理文件；④ 通过 `stage_ephemeral_blob`（及临时态 `put_blob`）提交任何 `cm-` 或 `tz-` 内部保留前缀的 `blob_id` 均立即返回 `TranscriptError::InvalidBlobId` 且零写盘、零插入临时行，不覆盖或污染已有内部 CAS 去重对象。

### TRNS-015 下行重型文本 Zstd 透明压缩外置、紧凑行内预览与跨批更新旧 `tz-*` 垃圾清理

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 v3 `TranscriptStore`（配置 `inline_offload_threshold_bytes = 1024`、`max_item_persist_bytes = 1048576`、`zstd_compression_level = 3`）：① 先写入高重复可压缩且包含多字节中文字符的超阈值（如 `32 KiB`）`AssistantMessage`（L0）与 `ToolCall`（先经过内联媒体提取后仍超 `1024 B` 的正文），并同时在另一对照会话丙写入相同文本内容；② 排空落盘后，直连 SQLite 只读查询 `transcript_events` 的 `payload_json`、`payload_blob_id`、`payload_raw_bytes` 与 `blobs` 表的 `compression`、`storage_kind`、`byte_len`、`raw_byte_len`，并校验 `blobs/<prefix>/tz-*` 文件实际大小；③ 调用 `query_turns_page` / `query_turns_page_scoped` 读回记录比对原文；④ 随后在会话甲的该 `ToolCall` 锚点上分别执行：（a）`Append` 更新产生新外置 `tz-new`；（b）`Replace` 回落为 `< 1024 B` 的内联短文本；检查会话甲独享旧 `tz-*` 与跨会话共享 `tz-*`（对照会话丙仍引用时）在 `session_blob_refs`、`blobs` 与磁盘文件上的留存及清理状态，最后停机清理临时目录。
- 预期结果：① 超阈值文本均按原始 UTF-8 SHA-256 寻址写入 `tz-<32 hex>`，`blobs` 记录 `compression == "zstd"`、`storage_kind == "offload_text"`、`raw_byte_len == 原文长度` 且实测压缩后 `byte_len < raw_byte_len`；② SQLite 行内 `payload_json` 中正文被替换为 UTF-8 字符边界安全的首尾紧凑预览（总长度 `<= 1024 B`），`payload_blob_id` 与 `payload_raw_bytes` 准确落库；③ 只读分页查询透明流式解压还原出与原文逐字节完全一致的 `text`（且 `StoredTimelineItem.payload_blob_id` 非空）；④ 跨批替换或回落内联后，仅无任何剩余事件引用的旧 `tz-*` 会话引用从 `session_blob_refs` 删除，全局引用归零的旧 `tz-*` 立即从 `blobs` 与磁盘物理删除，而仍被对照会话丙引用的共享 `tz-*` 完整保留不受影响。

### TRNS-016 只读分页流式限长解压防解压炸弹与缺失/损坏 `tz-*` 保守降级预览

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录测试三类只读异常边界与正常条目共存行为：① **解压炸弹上限保护（超出 `effective_limit`）**：以 `inline_offload_threshold_bytes = 512`、`max_item_persist_bytes = 4096`、`max_decompress_bytes = 4096` 打开并落盘外置一条登记 `payload_raw_bytes = 2048` / `blobs.raw_byte_len = 2048` 的 `tz-bomb`（以及一条过程条目 `ToolCall` 外置记录），随后恶意替换/篡改其磁盘 `tz-*` 物理文件为高压缩比合法 Zstd 压缩帧（解压后膨胀至 `128 KiB`，真实解压体积超出 `effective_limit = max(max_decompress_bytes, verified_raw_bytes)`；并另测仅在 `max_decompress_bytes = 4096` 下将过程条目 `tz-*` 设为超限解压帧），在同页另保留一条正常内联条目与一条正常短 `tz-ok`（`< 4096 B`）条目；② **磁盘缺失与字节损坏降级**：在同一页另外两条已落盘 `tz-*` 记录上，分别手动删除其中一个物理文件（`tz-missing`），并将另一个物理文件覆写截断/随机垃圾字节（`tz-corrupt`）或写入解压后为非法 UTF-8 序列的 Zstd 帧（`tz-bad-utf8`）；③ 调用 `query_turns_page_scoped` 执行只读分页查询（并观测耗时与内存波动），随后停机清理临时目录。
- 预期结果：① 面对实际解压超过 `effective_limit`（过程条目取 `max_decompress_bytes`，L0 已核验条目取 `max(max_decompress_bytes, verified_raw_bytes).min(HARD_MAX_DECOMPRESS_BYTES)`）的篡改 `tz-bomb`，流式限长解码器（`Read::take(effective_limit + 1)`）在读取到 `effective_limit + 1` 字节时立即截停解码、绝不发生无界内存分配或 OOM，并保守降级返回该条目行内紧凑预览；② 面对物理缺失的 `tz-missing`、字节损坏的 `tz-corrupt` 与非 UTF-8 字节流 `tz-bad-utf8`，只读分页查询均不崩溃、不向上抛错阻断整页读取，均稳定回退返回行内紧凑预览；③ 同页其余正常内联条目与未超限 `tz-ok` 条目均 100% 正常还原完整正文。

### TRNS-017 空闲期有界微步物理自愈（活跃跳过、有界 `incremental_vacuum`、WAL 截断与并发忙优雅退避）

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 v3 `TranscriptStore` 并执行大量多页写入（至少跨越 `32` 个 SQLite 数据页）与随后硬删除会话，刻意制造显著非零 `PRAGMA freelist_count` 与膨胀的 `transcript.db-wal` 侧车文件：① **活跃脏表跳过校验**：保持至少 1 个活跃会话登记在 `active_dirty_sessions` 中（并另测内存中仍有未合并刷盘队列项场景），调用 `TranscriptStore::run_idle_maintenance(16)`；② **空闲期有界微步自愈**：排空并清除全部活跃脏会话（`flush_session_clean`），记录维护前 `freelist_before` 与 `.db-wal` 文件大小，连续调用受限步长（如 `max_pages = 8`）的 `run_idle_maintenance(8)` 直至空闲页全部归还；③ **并发只读 `SQLITE_BUSY` 降级保护**：通过独立只读 SQLite 连接开启未提交读事务持锁阻塞截断，再调用 `run_idle_maintenance(64)` 检查返回值与异常安全，随后释放只读事务再验证完整恢复与历史数据完整性，最后停机清理临时目录。
- 预期结果：① 存在活跃脏会话或待刷批次时，`run_idle_maintenance` 立即返回 `IdleMaintenanceReport { skipped: true, skip_reason: Some(...), vacuum_ran: false, wal_checkpointed: false, .. }`，既不阻塞写路径也不截断 WAL；② 处于空闲态时，`run_idle_maintenance(8)` 单次至多回收受限步长页数（`freelist_after < freelist_before` 且 `vacuum_ran == true`），多步推进后 `freelist_count` 降至 `0` 且 `.db-wal` 文件被 `wal_checkpoint(TRUNCATE)` 截断缩小（`wal_checkpointed == true, wal_busy == false`）；③ 并发只读锁冲突时仅标记 `wal_busy == true` 优雅返回而不报错；维护前后所有已落盘会话历史查询结果逐条完整无损。

### TRNS-018 写路径零 `prepare_cached` 静态源码守卫、`zstd` 无 `pkg-config` 约束与连续大绑定写入回归

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在仓库根目录及 `crates/transcript-store` 集成测试中执行三项检查：① **静态源码守卫**：扫描 `crates/transcript-store/src/`、`crates/control-store/src/` 全部 `.rs` 文件与 `crates/host/src/control_store.rs` 全部非 `#[cfg(test)]` 生产代码行，断言零出现 `prepare_cached` 调用；检查根 `Cargo.toml` 与 `crates/transcript-store/Cargo.toml` 中 `zstd` 依赖禁用默认特性且未开启 `pkg-config` / `zstdmt`；② **大参数绑定连续写入回归**：在隔离临时目录打开 `TranscriptStore`，连续执行至少 `32` 轮单次载荷超过 `64 KiB` 的写入（覆盖行内外置 `tz-*`、`put_blob` 与控制面 `SqliteControlStore` 大字段写入场景），随后执行只读分页与停机重启重读；③ 运行工作区单向依赖门禁 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 与许可证合规检查 `cargo deny check`（若本机已安装 `cargo-deny`；缺工具时记 `not-run`），最后清理临时目录。
- 预期结果：① 全部受检写路径生产源码中 `prepare_cached` 出现次数严格等于 `0`，`zstd` 配置严格关闭 `pkg-config`；② 连续多轮 `> 64 KiB` 大参数写入、查询与重启重读全部稳定成功，无 SQLite 语句绑定滞留报错、连接失效或数据截断；③ 工作区依赖门禁通过且 `zstd`/`zstd-sys` 静态编译及许可证满足项目合规要求。

### DAEM-019 `HeadlessHost` 活跃期跳过自愈、空闲归零周期触发自愈与五步停机立即取消无残留

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区启动装配真实 `SqliteControlStore`、`TranscriptStore` 与仓库内模拟 ACP 子进程的 `HeadlessHost`（配置短冷却周期如 `idle_maintenance_interval = Duration::from_millis(50)`、`idle_maintenance_max_pages = 64`，测试配置 `keyvault_prefer_hardware = false`）：① **活跃会话期间跳过自愈**：先制造存在非零 `freelist_count` 或膨胀 `.db-wal` 的可观测条件（或经受控测试观测计数器/探针），建立至少 `1` 个活跃会话并使其保持在位（`active_sessions > 0`），等待超过 `4` 倍周期（如 `250 ms`）后观测维护触发状态与 `transcript.db-wal` / `freelist_count`；② **空闲归零后自动触发自愈**：归档/卸载或正常关闭全部活跃会话（确认 `active_sessions == 0` 且 `active_dirty_sessions` 已清空），等待 `2..4` 个冷却周期后检查 `transcript.db` 的 `PRAGMA freelist_count`、`.db-wal` 体积及历史可读性；③ **五步停机确定性取消零残留**：再次运行周期维护调度后立即调用 `HeadlessHost::shutdown()`，测量停机耗时并核查 `bg_tasks` 退出状态、`host.lock` 释放与受管子进程 PID 归零，最后清理全部临时目录。
- 预期结果：① 存在活跃会话（`active_sessions > 0`）期间，后台维护调度严格跳过存储自愈（零阻塞事件循环、零触发空闲截断）；② 当活跃会话归零且 `active_dirty_sessions` 为空并经过冷却周期后，宿主在不阻塞异步主循环的前提下自动完成有界 `incremental_vacuum` 与 `wal_checkpoint(TRUNCATE)`；③ 触发停机后后台自愈任务随 `CancellationToken` 立即确定性取消并完成 `join`，`host.lock` 彻底释放且无任何遗留后台任务或子进程。

### DAEM-020 宿主共享 `Blob` 下行读取端点放行 `cm-*` 206 Range 与隔离拒绝内部 `tz-*`

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `blobs/` 目录及装配 `HeadlessHost`（含真实远程网关 `/api/access/v1/blobs/<blob_id>` 路由及直调 `auriga_host::blob_read::read_blob_range_from_dir`）中执行下行隔离校验：① 在 `TranscriptStore` 写入包含合法内联 PNG（> 64 B）与合法 WebP 图像的下行事件提取落盘 `cm-<32 hex>`，同时写入超阈值文本生成 Zstd 压缩外置 `tz-<32 hex>`，另写入普通持久附件 `ab1234567890cdef`；② 分别通过 `read_blob_range_from_dir`（无 `Range`、`Range: bytes=0-15`、`Range: bytes=16-31`、`Range: bytes=999999-` 越界）以及经预授权远程测试客户端（携带 `scope == "blob"` ES256 JWS）请求 `GET /api/access/v1/blobs/<cm-id>` 与 `GET /api/access/v1/blobs/<tz-id>`（同时测试 `../tz-...` 与非法格式路径穿越）；③ 停机并清理临时目录。
- 预期结果：① `cm-*` 图像文件与普通持久附件均被正常放行：无 `Range` 返回 `200` 与精确安全 MIME（`image/png` / `image/webp`），合法 `Range` 返回 `206 Partial Content`、`Content-Range: bytes <start>-<end>/<total>` 与与原图逐字节一致的切片，越界 `Range` 返回 `416 RangeNotSatisfiable`；② **任何 `tz-*` 内部压缩外置标识在 `read_blob_range_from_dir` 均立即隔离返回 `BlobReadOutcome::NotFound`（HTTP 端点返回 `404`）**，绝不向桌面 `auriga-blob://` 或远程 `/blobs` 端点泄露内部 Zstd 压缩帧；③ 含 `../` 或非法字符的路径穿越标识返回 `BlobReadOutcome::InvalidId`（`400`）。
