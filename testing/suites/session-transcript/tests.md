# session-transcript 长期验收套件

- 对应长期规格：openspec/specs/session-transcript/spec.md
- Stable IDs: TRNS-001, TRNS-002, TRNS-003, TRNS-004, TRNS-005, TRNS-006, TRNS-007, TRNS-008, TRNS-009, TRNS-010, TRNS-011, TRNS-012, TRNS-013, TRNS-014, TRNS-015, TRNS-016, TRNS-017, TRNS-018, TRNS-019, TRNS-020, TRNS-021, TRNS-022, TRNS-023, TRNS-024, TRNS-025, TRNS-026, TRNS-027, TRNS-028, IMB-021, IMB-022, IMB-023, IMB-024, IMB-025, IMB-026
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-05-transcript-anti-bloat-foundation/tests.md, openspec/changes/archive/2026-12-05-transcript-tiered-compaction-and-storage-ops/tests.md, openspec/changes/archive/2026-12-06-codex-superset-control-plane/tests.md, openspec/changes/archive/2026-12-06-plan-checklist-b05/tests.md, openspec/changes/archive/2026-12-13-rename-transcript-and-harness-packages/tests.md, openspec/changes/archive/2026-12-14-integrate-main-backend/tests.md, openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md
- [IMB-025 的共用执行条件与真实边界](../../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#共用执行条件与真实边界)

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | TRNS-001、TRNS-008、IMB-023 |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2 无损升级 v3 与高版本库防降级保护 | TRNS-011、IMB-023 |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2/v3 无损升级 v4 与高版本库防降级保护 | TRNS-019、IMB-023 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 时间窗批量合并及 Append 与 Replace 语义保持 | TRNS-002、IMB-024 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 队列满与写入失败时零阻塞标记写入缺口 | TRNS-003、IMB-021 |
| openspec/specs/session-transcript/spec.md | 会话级活跃脏表隔离与崩溃恢复水位读取 | 脏表精准隔离崩溃会话与损坏库保守降级 | TRNS-004、IMB-021 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收 | TRNS-005、TRNS-009 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、路径防穿越、共享 CAS 引用安全硬删与空间回收 | TRNS-012 |
| openspec/specs/session-transcript/spec.md | 上行临时 `Blob` 单附件硬上限、归属原子转正与孤儿清理 | 临时 Blob 超上限拒绝、防覆写冲突、原子转正与幂等清理边界 | TRNS-006、TRNS-007 |
| openspec/specs/session-transcript/spec.md | `session_subagents` 侧表维护与主子隔离只读轮次分页 | 多次委派独立落表、主子隔离分页与嵌套子步骤 O(1) 检索 | TRNS-009 |
| openspec/specs/session-transcript/spec.md | 展示快照恢复水位保留下一次轮次起始索引 | 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞 | TRNS-010 |
| openspec/specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | TRNS-013、IMB-025 |
| openspec/specs/session-transcript/spec.md | 下行重型文本 Zstd 透明外置与内联 Base64 媒体去重落盘 | 内联光栅图去重落盘、主动载荷拒绝提取与下行文本外置透明还原边界 | TRNS-014、TRNS-015、TRNS-016、IMB-025 |
| openspec/specs/session-transcript/spec.md | 空闲期有界微步物理自愈与大绑定语句非缓存防线 | 活跃写入期间安全跳过自愈、空闲期回收空闲页与截断 WAL 文件 | TRNS-017、TRNS-018 |
| openspec/specs/session-transcript/spec.md | L1 冷态过程条目无损折叠与幂等空间回收 | 冷态折叠仅压缩目标过程条目、豁免 L0 与图像、安全清理独占 `tz-*` 并保持幂等 | TRNS-020、IMB-026 |
| openspec/specs/session-transcript/spec.md | 展示快照存储账单统计与只读页级拆解 | 只读账单拆解精确统计页占用、分类 Blob 及空目录零副作用 | TRNS-021 |
| openspec/specs/session-transcript/spec.md | `transcript.db` v5 架构无损迁移与回合锚点/Diff/Usage 持久化 | v5 建库、v1–v4 单事务无损迁移、高版本只读拒启与 Anchors/Diff/Usage 存取 | TRNS-022、TRNS-025、TRNS-026、TRNS-028、IMB-023 |
| openspec/specs/session-transcript/spec.md | 受管只读 `df-` Diff Blob 写入与原子 `revert_session_turns` 换代裁剪 | 保留前缀防抢占、`df-` Blob 登记及 `revert_session_turns` 原子裁剪与独占垃圾回收 | TRNS-023、TRNS-026、TRNS-027 |
| openspec/specs/session-transcript/spec.md | 单向只读 `PlanChecklist` 快照原位持久化、抗膨胀预算与冷态压缩兼容 | `PlanChecklist` 写入、同锚点同批/跨批 `Replace` 原位合并、抗膨胀裁剪、冷态豁免与回退分页还原 | TRNS-024、IMB-024 |
| openspec/specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 分级拒收与异步失败 | IMB-021 |
| openspec/specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 排空和异常重启 | IMB-021 |
| openspec/specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 回退合并缺口和执行隔离 | IMB-022 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 执行事实及公开块往返 | IMB-024、IMB-025、IVW-006 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 分段追加与独立读取预算 | IMB-025、IVW-006、IVW-007 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 共享对象与失效引用 | IMB-026、IMB-025、IVW-007 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 旧数据与来源可信度 | IMB-023、IMB-025、IVW-007 |

[wp7-d18]: ../../fixtures/d18/fulltext-positive-v1.json

## Cases

### TRNS-001 增量回收模式建库与高版本库防降级保护

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下：① 首次以 `TranscriptStore::open` 初始化全新的 `transcript.db`，执行只读 SQLite PRAGMA 检查（`auto_vacuum`、`journal_mode`、`synchronous`、`foreign_keys`、`user_version`）并核查 `transcript_sessions`、`transcript_events`、`active_dirty_sessions` 与 `blobs` 建表及索引是否存在，写入包含上游签发 `TimelineGeneration` 与 `event_seq` 的测试记录并确认未自行生成代际或序号；② 另备一个已写入历史行且将 `PRAGMA user_version` 设为高于当前版本（如 `99`）的 `transcript.db` 文件，记录打开前的字节级 SHA-256 摘要，随后尝试调用 `TranscriptStore::open` 并再次计算文件 SHA-256 及读取原有历史行，最后关闭实例并清理临时目录。
- 预期结果：新建库 `PRAGMA auto_vacuum` 为 `2`（`INCREMENTAL`）、`PRAGMA journal_mode` 为 `wal`、`PRAGMA user_version` 为 `1` 且全部核心表与索引创建完整；高版本库打开立即返回 `TranscriptError::IncompatibleNewerSchema`，原库文件字节级 SHA-256 与所有历史数据行保持完全不变（零抹除、零重建、无多余写回）。

### TRNS-002 时间窗批量合并及 Append 与 Replace 语义保持

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（设置明确时间窗如 `flush_window = 50 ms`、`max_batch_size = 64`）：① 在单个刷新窗口内向同一 `(root_session_id, generation_1, anchor_seq = 10)` 连续投递 3 条 `DeltaMergeMode::Append` 增量（`"Hello "`, `"Auriga"`, `"!"`），待首轮落盘后跨批次再向同一锚点 `10` 投递 `Append(" More")`；② 向同一 `(root_session_id, generation_1, anchor_seq = 11)` 先投递 `Replace("draft")`，再在同窗口内投递 `Append(" v2")`，待落盘后跨批次再向锚点 `11` 投递 `Append(" final")`（验证粘滞保持 `Replace` 且不覆盖丢失 `"draft v2"`）；③ 向同会话另一代际 `generation_2` 的相同 `anchor_seq = 10` 写入事件；④ 向 `generation_1` 至少写入 4 个不同 `turn_index`（如 `turn_index = 1..=4`）的事件并排空后，以 `limit = 2` 分别调用只读 `query_turns_page`（`ForwardFromFirst` 正序翻页与 `BackwardFromLatest` 倒序翻页）验证多页顺序与游标不重不漏，同时确认运行期零拉起外部子进程。
- 预期结果：锚点 `10` 在首轮与跨批追加后仅保留单条记录且正文完整为 `"Hello Auriga! More"`；锚点 `11` 在窗口内合并为 `"draft v2"`、跨批追加后完整为 `"draft v2 final"`，且 `merge_mode` 始终粘滞保持 `Replace`；`generation_2` 与 `generation_1` 按复合主键严格隔离互不覆盖；`query_turns_page`（`limit = 2`）按 `ForwardFromFirst` 返回 `[1,2] -> [3,4]`、按 `BackwardFromLatest` 返回 `[3,4] -> [1,2]` 精确分页且全程零拉起外部进程。

### TRNS-003 队列满与写入失败时零阻塞标记写入缺口

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录配置小容量有界队列的 `TranscriptStore`（例如 `queue_capacity = 2`）执行两条独立验证路径并同步检查正常对照会话：① **队列饱和路径**：在写线程持锁/批处理模拟阻塞窗口内以突发循环快速提交超过队列容量的实时增量事件（如 `64` 条），统计每次上游提交调用耗时与返回的 `WriteAcceptance` 状态；② **后台落盘写失败路径**：使用全新干净会话通过受控测试写事务故障注入开关（如 `fail_next_write`）触发后台 SQLite 落盘失败，上游正常投递增量事件并记录耗时与后续 `recovery_snapshot` 结果（并检查同一代际下后续写入不会将 `has_write_gap` 清零，以及 `shutdown()` 重启后缺口标志仍持久保留），最后清理临时目录。
- 预期结果：① 队列饱和路径中超额投递均在微秒至亚毫秒级非阻塞立即返回 `Ok(WriteAcceptance::DroppedWithWriteGap)`；② 后台落盘写失败路径中上游投递零阻塞不卡死调用线程、不 panic，且写失败发生后对应会话的 `recovery_snapshot` 精确标记 `has_write_gap == true`（同一代际后续写入及正常停机重启后绝不被覆写回 `false`），而未受影响的正常对照会话仍保持 `has_write_gap = false`。

### TRNS-004 脏表精准隔离崩溃会话与损坏库保守降级

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录打开 `TranscriptStore`：① 在独立测试子进程中激活会话 A 与冷会话 B，写入事件后仅对会话 B 调用 `flush_session_clean("B")` 完成落盘与清脏表，保持会话 A 在 `active_dirty_sessions` 中处于未排空活跃态，随后该测试子进程在不调用 `shutdown()` 与 `flush_session_clean("A")` 的情况下直接异常退出（`_exit` / 终止进程）；在主测试进程重新打开同一 `transcript.db`，分别调用 `recovery_snapshot("A")` 与 `recovery_snapshot("B")`；② 另取隔离副本截断或覆写 `transcript.db` 文件头为随机垃圾字节（以及测试库文件完全缺失场景），调用恢复读取接口并观测耗时与返回值，完成后清理临时文件。
- 预期结果：重启后仅会话 A 的恢复状态为 `DirtyUnclosed`（以触发控制面换代），而冷会话 B 仍精确保持 `Clean` 与原 `TimelineGeneration` 及最后已落盘 `last_event_seq`；面对损坏或缺失的 `transcript.db`，恢复查询无阻塞且不向上抛 panic，保守降级返回不可用/报错由适配层映射为强制换代。

### TRNS-005 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`：① 传入合法 `blob_id`（满足 `16..=64` 位 `[a-z0-9-]`）与有效二进制载荷调用 `put_blob`（分别创建关联会话 X 的持久 `Blob`、已过期 `ephemeral` 临时 `Blob` 与未过期 `ephemeral` 临时 `Blob`，并在 `blobs/` 预设一个修改时间早于宽限阈值的孤儿 `.tmp-orphan` 文件），同时向会话 X 写入足以跨越多个 SQLite 数据库页（如至少 `64 KiB` 负载）的时间线事件（同时向保留会话 Y 写入独立事件），随后使用 `read_blob_range` 读取指定字节偏移与长度切片并核对 `sha256_hex`；② 分别传入 `../escape`、`a/b`、`a\b`、`C:\evil`、含 `\0` 空字节及超长/过短的非法 `blob_id` 调用写入与读取接口；③ 调用 `purge_expired_ephemeral_blobs(now_ms)`；④ 调用 `delete_session_hard("X")` 彻底删除会话 X，检查删除前后 SQLite `PRAGMA freelist_count`、数据库表记录、磁盘 `blobs/` 文件以及保留会话 Y 数据完整性，最后清理临时目录。
- 预期结果：合法 `Blob` 写入 `sha256_hex` 精确匹配、经 `sync_all` + 原子重命名落盘且 `read_blob_range` 返回字节与偏移切片完全一致；全部非法 `blob_id` 均立即返回校验错误且目录外未产生任何文件操作；`purge_expired_ephemeral_blobs` 精准删除已过期临时文件与表行并清理孤儿 `.tmp-*`（保留未过期项）；`delete_session_hard("X")` 单事务清空会话 X 在 `transcript_events`、`transcript_sessions`、`active_dirty_sessions` 与 `blobs` 中的所有行并删除对应磁盘文件，且通过 `PRAGMA incremental_vacuum` 实测回收多页释放的空闲页（释放阶段存在非零空闲页，真空回收后 `freelist_count` 降至 `0` 或显著下降，保留会话 Y 完整不受影响）。

### TRNS-006 上行临时 Blob 单附件字节硬上限、防覆写冲突与原子归属转正

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（配置可控单附件测试上限与默认 `16 MiB` 上限验证）：① 构造大小恰好等于上限与超过上限 `+ 1 B` 的临时附件载荷调用 `stage_ephemeral_blob`，检查返回值及 `blobs/` 目录和 `blobs` 表状态；② 客户端甲暂存两个合法未过期临时 `Blob`（`blob-a1`、`blob-a2`），客户端乙尝试用同一 `blob-a1` 标识执行 `stage_ephemeral_blob` 覆写碰撞，再由客户端乙另行暂存 `blob-b1`，甲另暂存已过期 `blob-expired`；③ 分别调用 `claim_for_session` 执行：组合 `[blob-a1, blob-b1]`（含他人归属）、组合 `[blob-a1, blob-expired]`（含已过期）与组合 `[blob-a1, blob-missing]`（含不存在），随后以独立 SQLite 查询 `blobs` 表中 `blob-a1` 的状态；④ 最后对合法组合 `[blob-a1, blob-a2]` 执行 `claim_for_session("sess-1", "client-a", now)` 并查表确认 `is_ephemeral == 0`、`expires_at_ms IS NULL` 且尝试以 `blob-a1` 再次临时覆写被拒，结束后停机清理临时目录。
- 预期结果：① 恰好等于上限的临时附件写入成功且校验 `sha256_hex`，超上限 `+ 1 B` 在写入落盘前立即返回载荷超限错误，`blobs/` 与数据库均无半截残留；② 乙以碰撞 `blob-a1` 覆写及对已转正 `blob-a1` 碰撞写入均在改写磁盘文件前被拒绝，甲原载荷字节与归属丝毫不损；③ 任一越权、过期或缺失组合触发 `claim_for_session` 整体失败报错并原子回滚，`blob-a1` 保持未转正临时态而非部分绑定；④ 合法组合 `[blob-a1, blob-a2]` 在单写线程原子事务内统一转为 `sess-1` 持久附件（`is_ephemeral = 0` 且 `expires_at_ms = NULL`）。

### TRNS-007 临时 Blob 幂等显式释放、按连接批量清理与 TTL 孤儿回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`：① 客户端甲暂存临时 `blob-tmp-1`、`blob-tmp-2`、`blob-claimed-1` 与已过期 `blob-ttl-expired`，并将 `blob-claimed-1` 通过 `claim_for_session` 转正为会话 `sess-1` 的持久附件；② 由客户端乙尝试调用 `release_ephemeral("blob-tmp-1", "client-b")` 越权释放，再由甲对 `blob-tmp-1` 连续两次调用 `release_ephemeral("blob-tmp-1", "client-a")`；③ 甲尝试调用 `release_ephemeral("blob-claimed-1", "client-a")`；④ 调用 `release_owner_leases("client-a")` 模拟客户端甲断连清理，核对 `blob-tmp-2` 与持久 `blob-claimed-1` 的数据库行和磁盘文件；⑤ 推进逻辑时钟超过 `blob-ttl-expired` 过期时间并调用 `purge_expired_ephemeral_blobs(now_ms)`，最后停机清理临时目录。
- 预期结果：① 乙越权释放 `blob-tmp-1` 被拒绝报错；甲首次释放成功删除 `blob-tmp-1` 库行与磁盘文件，第二次重复释放保持幂等（不报错）且无副作用；② 已转正的 `blob-claimed-1` 在显式释放（保护拒绝）与 `release_owner_leases("client-a")` 断连批量清理中均不得被误删；③ `blob-tmp-2` 在断连批量清理后库行与物理文件彻底消失；④ `purge_expired_ephemeral_blobs` 精确删除过期 `blob-ttl-expired` 库行与文件，持久附件与未过期项完整保留。

### TRNS-008 `transcript.db` v2 建库、v1→v2 单事务平滑迁移与高版本只读零字节拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）的隔离临时目录中执行三组校验：① **全新 v2 建库**：调用 `TranscriptStore::open` 创建新库，检查 `PRAGMA auto_vacuum`、`PRAGMA journal_mode`、`PRAGMA user_version`、`session_subagents` 侧表及其索引（`idx_session_subagents_parent`、`idx_session_subagents_sub`）、`transcript_events` 新增列（`subagent_session_id`、`delegation_json`）与作用域复合索引（`idx_transcript_events_scope_turn`）；② **v1 → v2 单事务迁移**：用显式 SQLite DDL 构建真实 `v1`（`PRAGMA user_version = 1`）`transcript.db` 并写入多条历史 `transcript_sessions`、`transcript_events`、`active_dirty_sessions` 与 `blobs` 数据，调用 `TranscriptStore::open` 升级后查询 `PRAGMA user_version`、表结构完整性、历史明细与 `Blob` 保留情况（另测当某些目标列已存在时的 `ensure_column_exists` 幂等防御）；③ **高版本防降级保护**：准备包含数据的 `transcript.db` 并将 `PRAGMA user_version` 设为 `99` 后关闭连接，记录迁移前字节级 SHA-256 与目录文件列表，调用 `TranscriptStore::open` 后再次计算 SHA-256 并检查目录辅助文件，结束后停机清理临时目录。
- 预期结果：① 全新库 `auto_vacuum = 2`（`INCREMENTAL`）、`journal_mode = wal`、`user_version == 2` 且全部 v2 表、列与索引完整；② `v1` 库在单事务内无损升至 `user_version == 2`，既有历史时间线与 `Blob` 记录零丢失（`subagent_session_id` 回填为空串 `""`），重复字段防御无报错；③ 高版本库打开立即返回 `TranscriptError::IncompatibleNewerSchema`，原库文件 SHA-256 与打开前完全一致（零字节改写），且目录中未新生成 `-wal` 或 `-shm` 文件。

### TRNS-009 `session_subagents` 同事务维护、主子隔离分页、嵌套检索与硬删除回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试的隔离临时目录打开 `TranscriptStore`（v2）：① 在根会话 `root-1`（`gen-1`）内写入多轮主会话事件，并针对同一可靠子身份 `sub_id = "sub-alpha"` 先后发射两次独立委派事件（`delegation_id = "del-1"` 与 `"del-2"`），同时在 `"sub-alpha"` 内写入一个嵌套二级子委派（`delegation_id = "del-nested"`, `parent_session_id = "sub-alpha"`, `subagent_session_id = "sub-beta"`）及一个仅登记委派、无事件正文的 `"sub-empty"`，分别为 `"sub-alpha"` 与 `"sub-beta"` 写入多轮子对话增量并排空落盘；② 分别调用 `query_turns_page_scoped` 查询根会话（`subagent_session_id: None`，默认 `BackwardFromLatest`）与子会话 `"sub-alpha"`（`subagent_session_id: Some("sub-alpha")`，默认 `ForwardFromFirst`）的多页结果；③ 调用 `list_subagents` 分别按 `parent_session_id: None`（根直属子级）与 `Some("sub-alpha")`（嵌套二级子级）查询 `session_subagents` 侧表及 `has_history` 标志；④ 叠加校验合法 `Blob` 原子写与 `read_blob_range`、`../` 路径穿越拒绝及向 `root-1` 写入多页载荷后调用 `delete_session_hard("root-1")`（保留对照会话 `root-2`），核对 `session_subagents`、全部业务表、`blobs/` 磁盘文件与 `PRAGMA freelist_count`，全程核查外部子进程启动数，最后清理临时目录。
- 预期结果：① `flush_batch` 同事务更新 `transcript_events` 与 `session_subagents`，`"sub-alpha"` 的两次独立委派 `del-1` 与 `del-2` 均独立落表互不覆盖；② `query_turns_page_scoped` 主会话按最新轮倒序翻页、子会话按第 1 轮正序翻页，页内条目均严格按时间从早到晚正序排列，主/子正文 100% 隔离不混排且游标精确；③ `list_subagents` 按直接父节点精确过滤（根查询返回 `del-1`、`del-2`、`sub-empty` 而不混入 `del-nested`，`Some("sub-alpha")` 精确返回 `del-nested`），`has_history` 对 `"sub-alpha"`/`"sub-beta"` 为 `true` 而对 `"sub-empty"` 为 `false`；④ 非法 `Blob` 标识立即报错且不触及文件系统；`delete_session_hard("root-1")` 单事务清除 `root-1` 的 `transcript_events`、`session_subagents` 与磁盘 `Blob` 并触发 `PRAGMA incremental_vacuum` 回收空闲页（`root-2` 完整保留），全过程零拉起外部进程。

### TRNS-010 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（v2，`cargo test -p auriga-transcript-store --locked`）：① 向根会话 `sess-resume`（代际 `gen-1`）写入 `turn_index = 0` 与 `turn_index = 1` 的根主条目（`subagent_session_id = ""`），同时在同一根会话与代际下写入一条来自子会话 `sub-1` 的较高轮次条目（`turn_index = 9`、`subagent_session_id = "sub-1"`），调用 `flush_session_clean("sess-resume")` 干净排空后执行 `shutdown()`；② 重新打开同一 `transcript.db` 并调用 `recovery_snapshot("sess-resume")`；③ 对尚未写入任何根条目的全新空白会话 `sess-empty`、以及仅存在子会话条目或切换新代际的无根条目会话调用 `recovery_snapshot`；④ 测试结束关闭存储实例，检查未拉起任何外部子进程并清理临时目录。
- 预期结果：① 已执行 2 轮（`0`、`1`）并干净排空的会话重启后，`TranscriptWatermark.next_turn_index` 精确等于 `2`（仅统计 `subagent_session_id == ""` 的根主条目最大轮次加 `1`，绝不被子会话 `turn_index = 9` 污染，且 `dirty_state == Clean`）；② 空白会话与无根条目新代际准确返回 `next_turn_index == 0`（无整数下溢或错误偏移）；③ 全过程零拉起外部子进程。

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
- 操作步骤：在仓库根目录及 `crates/transcript-store` 集成测试中执行三项检查：① **静态源码守卫**：扫描 `crates/transcript-store/src/`、`crates/control-store/src/` 全部 `.rs` 文件与 `crates/node/src/control_store.rs` 全部非 `#[cfg(test)]` 生产代码行，断言零出现 `prepare_cached` 调用；检查根 `Cargo.toml` 与 `crates/transcript-store/Cargo.toml` 中 `zstd` 依赖禁用默认特性且未开启 `pkg-config` / `zstdmt`；② **大参数绑定连续写入回归**：在隔离临时目录打开 `TranscriptStore`，连续执行至少 `32` 轮单次载荷超过 `64 KiB` 的写入（覆盖行内外置 `tz-*`、`put_blob` 与控制面 `SqliteControlStore` 大字段写入场景），随后执行只读分页与停机重启重读；③ 运行工作区单向依赖门禁 `cargo test -p auriga-node --test workspace_dependency_rules --locked` 与许可证合规检查 `cargo deny check`（若本机已安装 `cargo-deny`；缺工具时记 `not-run`），最后清理临时目录。
- 预期结果：① 全部受检写路径生产源码中 `prepare_cached` 出现次数严格等于 `0`，`zstd` 配置严格关闭 `pkg-config`；② 连续多轮 `> 64 KiB` 大参数写入、查询与重启重读全部稳定成功，无 SQLite 语句绑定滞留报错、连接失效或数据截断；③ 工作区依赖门禁通过且 `zstd`/`zstd-sys` 静态编译及许可证满足项目合规要求。

### TRNS-019 `transcript.db` v4 全新建库、v1/v2/v3 单事务无损迁移与 `user_version > 4` 纯只读零字节拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）的隔离临时目录中执行五组验证：① **全新 v4 建库**：调用 `TranscriptStore::open` 创建全新 `transcript.db`，核查 `PRAGMA auto_vacuum`、`PRAGMA journal_mode`、`PRAGMA user_version`、`transcript_events.compacted_at_ms` 列及 `idx_transcript_events_compacted` 索引，并写入携带上游签发 `TimelineGeneration` 与 `event_seq` 的测试事件（同时核查无按时间或容量自动淘汰逻辑）；② **v1 / v2 / v3 → v4 单事务无损只前进迁移**：分别使用显式 SQLite DDL 构造真实 `user_version = 1`、`2` 与 `3` 的历史 `transcript.db`（填入既有 `transcript_sessions`、`transcript_events`、`active_dirty_sessions`、持久与临时 `blobs` 记录，v2/v3 附带 `session_subagents` 委派记录，v3 附带 `session_blob_refs`、`payload_blob_id`、`payload_raw_bytes` 与 `extracted_blobs_json`），分别调用 `TranscriptStore::open` 升级后查询 `PRAGMA user_version`、列索引完整性、历史明细、`session_subagents` 与持久大载荷引用保留状态及旧条目 `compacted_at_ms` 默认空值；另测列已存在时幂等补齐；③ **`user_version > 4` 纯只读零字节拒启（覆盖边界 `5` 与 `99`）**：准备写入了历史记录且将 `PRAGMA user_version` 分别设为 `5` 与 `99` 后关闭的只读样本库，记录打开前的字节级 SHA-256 哈希、文件修改时间戳 `mtime` 与目录文件清单，随后尝试调用 `TranscriptStore::open`（并同步测试静态只读账单探测），再次计算文件 SHA-256、核对 `mtime` 并检查目录文件；④ **静态非缓存写守卫与进程零启动核查**：确认全过程零拉起外部子进程且 `crates/transcript-store/src/` 新增写路径无 `prepare_cached` 调用，最后关闭实例并清理临时目录。
- 预期结果：① 全新库 `PRAGMA auto_vacuum == 2`（`INCREMENTAL`）、`PRAGMA journal_mode == "wal"`、`PRAGMA user_version == 4`、`transcript_events.compacted_at_ms` 列与 `idx_transcript_events_compacted` 索引完整且原样消费上游定序戳；② v1、v2 与 v3 历史库均在单事务内无损升级至 `user_version == 4`，既有历史时间线、`session_subagents`、`blobs` 与 `session_blob_refs` 引用关系零丢失且原有条目 `compacted_at_ms IS NULL`；③ 对 `user_version` 为 `5` 及 `99` 的高版本库，`TranscriptStore::open` 与只读探测均立即返回 `TranscriptError::IncompatibleNewerSchema { found, supported: 4 }`，原库字节级 SHA-256 与文件 `mtime` 在操作前后严格一致，目录中零新生成 `-wal` 或 `-shm` 辅助文件，原有历史记录丝毫不损；④ 零外部子进程且零新增 `prepare_cached` 调用。

### TRNS-020 L1 冷态过程条目无损折叠、L0 与图像附件豁免、活跃/运行中跳过、共享 `tz-*` 引用保护与严格幂等

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）的隔离临时目录打开 v4 `TranscriptStore`（`inline_offload_threshold_bytes = 512`、`max_item_persist_bytes = 65536`、`cold_compact_min_inline_bytes = 1024`），构造并落盘覆盖以下场景的数据集：① **已归档根会话 `sess-arch-1`**：写入超 `1024 B` 的 L0 核心对话（`UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard`）、超 `1024 B` 的内联重型过程条目（`ToolCall`、`ReasoningBlock`、`Unknown`）、小于 `1024 B` 的短 `ToolCall`、携带已提取 `cm-*` 内联光栅图像的 `ToolCall`（含超长正文触发外置）、上行经 `claim_for_session` 转正的持久附件，以及独享超阈值文本外置 `tz-only-1` 与与未归档对照会话 `sess-active-ref` 共享同一内容哈希的共享外置 `tz-shared`；② **未归档根会话 `sess-open-sub` 下的三类子代理**：`sub-done`（在 `session_subagents` 记为 `completed` / `failed` / `cancelled` 且 `updated_at_ms <= subagent_cutoff_ms`，写入重型内联/外置 `tz-only-sub` 过程条目及 L0 对话）、`sub-fresh`（已完结但 `updated_at_ms > subagent_cutoff_ms`）与 `sub-running`（`status = 'running'` 且包含重型过程条目）；③ **仍处于活跃脏态的已归档根会话 `sess-arch-dirty`**：先写入超阈值的 `ToolCall` 与 `tz-dirty` 并故意将其保持在 `active_dirty_sessions` 中（另立对照 `sess-arch-buffered` 保持内存待刷批次未排空）；④ 在预造多页释放产生非零 `PRAGMA freelist_count` 后执行首次 `compact_cold_history`（传 `archived_session_ids: ["sess-arch-1", "sess-arch-dirty", "sess-arch-buffered"]`、`subagent_cutoff_ms: Some(cutoff)`、`max_vacuum_pages: 64`）；⑤ 记录首次报告、直连只读 SQLite 核查各表行/`blobs/` 磁盘文件后，以完全相同参数与新 `now_ms` 执行第二次 `compact_cold_history`；⑥ 对 `sess-arch-1`、`sub-done` 与 `sess-active-ref` 执行 `query_turns_page_scoped` 只读分页读取（并验证跳过对已折叠条目尝试读取/解压已删 `tz-*`），最后停机清理临时目录。
- 预期结果：① **活跃跳过**：`sess-arch-dirty` 与 `sess-arch-buffered` 均被完整跳过且 `skipped_active_sessions >= 2`，其过程条目、`tz-dirty` 与脏表状态保持未折叠零改动；`sub-running` 与未超期 `sub-fresh` 的全部过程条目保持未折叠；② **L0 与图像/附件绝对豁免**：全部 `UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard`（含超 `1024 B` 条目）、`session_subagents` 侧表元数据、上行转正附件与全部 `cm-*` 光栅图像（`blobs` 行、`session_blob_refs` 行与物理文件）及 `< 1024 B` 短过程条目均 `100%` 保留零修改零删盘；③ **精确 L1 折叠与安全 `tz-*` 清理**：`sess-arch-1` 与 `sub-done` 的重型 `ToolCall`/`ReasoningBlock`/`Unknown` 原地更新为含 `COLD_COMPACT_MARKER` 的合法 UTF-8 紧凑首尾预览、`payload_blob_id = NULL`、登记 `compacted_at_ms == Some(first_now_ms)` 与准确非零 `payload_raw_bytes`（对原外置 `tz-*` 行绝不触发全量回读解压）；独享 `tz-only-1` 与 `tz-only-sub` 被从 `session_blob_refs`、`blobs` 表及磁盘物理删除（`freed_blob_files == 2`、`freed_blob_bytes > 0`、`freed_logical_bytes > 0`），**仍被 `sess-active-ref` 引用的共享 `tz-shared` 仅删除 `sess-arch-1` 引用行而完整保留 `blobs` 主表行、`sess-active-ref` 引用及磁盘文件**；同时推进有界 `incremental_vacuum`（`vacuum_reclaimed_pages > 0` 且不大于 `64`）；④ **严格幂等与分页读取**：第二次重复折叠返回 `compacted_items == 0`、`compacted_sessions == 0`、`compacted_subagents == 0`、`freed_logical_bytes == 0`、`freed_blob_bytes == 0`、`freed_blob_files == 0`，且首次记录的 `compacted_at_ms` 与 `payload_raw_bytes` 保持原值不被覆写或清零；分页查询对已折叠条目直接返回紧凑预览（`compacted_at_ms.is_some()`、`payload_raw_bytes > 0`）不触发磁盘缺失报错，`sess-active-ref` 的 `tz-shared` 仍能无损还原原文。

### TRNS-021 只读存储账单拆解精确统计页占用、分类 Blob 及空目录零副作用

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）中建立两组隔离临时目录校验静态只读统计与实例统计接口：① **空目录零副作用**：在全新空目录调用 `TranscriptStore::query_storage_stats_readonly(&empty_dir, &[], None, 1024)`，检查返回的 `TranscriptStorageStats` 与目录内全部条目；② **高版本只读拒绝保护**：对 `user_version > 4` 样本库调用 `query_storage_stats_readonly` 验证报错且零改写文件；③ **真实复杂数据集与 Freelist 精准拆解**：在另一隔离目录打开 `TranscriptStore`，写入已归档根会话（含超 `1024 B` 未折叠 `ToolCall` 与 1 条已折叠条目）、未归档根会话、超期已完结子代理（含 1 条未折叠超阈值过程条目与 1 条运行中子代理条目）、上行持久附件、未转正临时 `ephemeral` 附件、内联光栅图 `cm-*`、外置压缩文本 `tz-*`，随后硬删除一个大载荷对照会话以刻意制造非零 `PRAGMA freelist_count` 与非零 `transcript.db-wal` 体积；记录查询前 `transcript.db`、`transcript.db-wal` 字节大小与修改时间戳及直连只读 SQLite 查得的 `page_size`、`page_count`、`freelist_count`、子代理逻辑总字节与各分类 `blobs` 表字节和，调用 `query_storage_stats_readonly`（以及在线 `store.storage_stats`）并再次核对文件字节大小、修改时间与 WAL 状态，最后停机清理临时目录。
- 预期结果：① 空目录调用返回全零 `TranscriptStorageStats`（全部字节数与计数均为 `0`），且执行后空目录中零创建 `transcript.db`、`transcript.db-wal`、`transcript.db-shm` 或 `blobs/`；② 高版本库只读探测返回 `IncompatibleNewerSchema` 且零改写；③ 真实复杂快照库统计精确吻合只读 SQLite 基准：`transcript_db_bytes` 与 `transcript_wal_bytes` 匹配物理文件大小，`transcript_page_size * transcript_page_count`、`transcript_freelist_bytes == transcript_freelist_pages * transcript_page_size` 与 `transcript_used_bytes == (transcript_page_count - transcript_freelist_pages) * transcript_page_size` 精确一致；`subagent_events_bytes` 与 `subagent_share_bps`（`0..=10000`）精确匹配子代理事件逻辑体积及万分比；`blobs_attachments_bytes`、`blobs_inline_media_bytes`、`blobs_offloaded_text_bytes`、`blobs_ephemeral_bytes` 及其和 `blobs_total_bytes` 与 `blobs` 表分类统计严格一致；`eligible_archived_sessions`、`eligible_settled_subagents` 与 `already_compacted_items` 准确无误；且查询全程不触发任何写入事务或修改文件状态。

### TRNS-022 `transcript.db` v5 建库、v1–v4 单事务无损迁移、`user_version > 5` 纯只读拒启与 Anchors/Diff/Usage 存取

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）的隔离临时目录中执行五组验证：① **全新 v5 建库**：调用 `TranscriptStore::open` 初始化空库，检查 `PRAGMA auto_vacuum == 2`（`INCREMENTAL`）、`PRAGMA journal_mode == "wal"`、`PRAGMA user_version == 5`、`session_turn_anchors` 建表及主键 `(root_session_id, generation, turn_index)`、`transcript_events` 新增列 `file_diff_json` 与 `usage_json`；② **v1 / v2 / v3 / v4 → v5 单事务无损升级**：分别使用显式 SQLite DDL 构造真实 `user_version = 1`、`2`、`3`、`4` 样本库（填入历史 `transcript_sessions`、`transcript_events`、`active_dirty_sessions`、`blobs`、v2+ 的 `session_subagents`、v3+ 的 `session_blob_refs` 与外置索引、v4 的 `compacted_at_ms`），调用 `TranscriptStore::open` 升级后验证 `user_version == 5`、全部既有数据零丢失且新列默认值正常，并验证列已存在时的幂等重入；③ **`user_version > 5` 纯只读零字节拒启（覆盖 `6` 与 `99`）**：准备含历史行且 `PRAGMA user_version` 设为 `6` 与 `99` 的只读样本库，记录打开前字节级 SHA-256、文件 `mtime` 与目录文件列表，调用 `TranscriptStore::open` 与 `query_storage_stats_readonly`，再比对 SHA-256、`mtime` 与目录辅助文件；④ **`record_turn_anchor`、`file_diff` / `turn_usage` 读写、冷恢复与级联硬删**：写入多轮 `session_turn_anchors` 及带完整 `FileDiffPayload` 和 `TurnUsagePayload` 的 `TimelineDelta` 并排空，分别执行 `query_turns_page_scoped`、停机重开调用 `recovery_snapshot` 校验还原出的 `turn_anchors` 与 `next_turn_index`，随后调用 `delete_session_hard` 验证 `session_turn_anchors` 一并清理；⑤ **写路径零 `prepare_cached` 静态检查**：核查 `crates/transcript-store/src/` 新增写路径无 `prepare_cached` 调用且全过程零拉起外部子进程，清理临时目录。
- 预期结果：① 全新库严格建为 v5（`auto_vacuum == 2`、`journal_mode == "wal"`、`user_version == 5`），全部表、列、主键完整；② v1、v2、v3、v4 样本库均在单一 SQLite 事务内平滑升至 `user_version == 5` 且旧历史、子代理与 Blob 引用关系零丢失；③ 对 `user_version` 为 `6` 与 `99` 的未来库，`open` 与只读探测均立即返回 `TranscriptError::IncompatibleNewerSchema { found, supported: 5 }`，文件 SHA-256 与 `mtime` 零变化且不生成 `-wal`/`-shm`；④ `record_turn_anchor`、`file_diff` 与 `turn_usage` 经 `query_turns_page_scoped` 与重启 `recovery_snapshot` 100% 无损还原（`turn_anchors` 映射完整），`delete_session_hard` 单事务清空对应 `session_turn_anchors`；⑤ 零新增 `prepare_cached` 调用且零外部进程启动。

### TRNS-023 `df-` 保留前缀防抢占、只读 Diff Blob 登记、`revert_session_turns` 原子裁剪与独占垃圾回收及 `storage_stats`

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）的隔离临时目录打开 v5 `TranscriptStore`：① **保留前缀防抢占校验**：验证 `is_reserved_internal_blob_id("df-...") == true`，分别通过外部 `stage_ephemeral_blob` 与带过期时间的 `put_blob` 提交合法长度但前缀为 `df-`（如 `df-0123456789abcdef0123456789abcdef`）的抢占请求，另预置同 `blob_id` 的 `is_ephemeral = 1` 记录再调用 `put_session_readonly_blob` 验证碰撞拒绝；② **多轮异构数据、共享 CAS（`root_session_id = NULL`）与会话级用户附件构造**：为会话 `sess-rev`（当前代际 `gen-1`）先认领一笔不直接写入事件正文的会话级用户附件 `att-keep`（`blobs.storage_kind = "attachment"`, `is_ephemeral = 0`, `root_session_id = "sess-rev"`），再写入第 `0` 轮（含 `session_turn_anchors(0->"nat-0")`、第 `0` 轮子代理 `sub-keep` 与独占 `df-turn0`、`cm-turn0`）与第 `1`、`2` 轮（含 `session_turn_anchors(1->"nat-1", 2->"nat-2")`、第 `1` 轮子代理 `sub-drop`、仅第 `1` 轮独占的 `df-only-1` 与 `tz-only-1`，以及同时被对照会话 `sess-other` 写入的共享 CAS `df-shared` 与 `cm-shared`），确认 `put_session_readonly_blob` 写入 `blobs.root_session_id == NULL`、`storage_kind = "diff"`, `is_ephemeral = 0`（对 `sess-other` 幂等补写 `session_blob_refs` 而不覆盖属主）；③ **执行原子 `revert_session_turns("sess-rev", "gen-2", 1)` 与内存缺口清理验证**：先人为记录 `sess-rev` 旧代际写入缺口与脏标，再调用 `revert_session_turns` 将 `sess-rev` 回退至 `before_turn_index = 1`（新代际 `gen-2`），直连只读 SQLite 查询 `transcript_sessions`、`transcript_events`、`session_subagents`、`session_turn_anchors`、`active_dirty_sessions`、`session_blob_refs`、`blobs` 与 `blobs/` 物理目录，并重启前再写一次新代际增量检查是否误带入旧 `gap_sessions` 缺口标记；④ **`storage_stats` 账单归属核验**：在 `revert_session_turns` 前后分别调用 `query_storage_stats_readonly` / `store.storage_stats`，核对 `df-` 只读 Diff Blob 计入 `blobs_offloaded_text_bytes` 且绝不计入 `blobs_ephemeral_bytes`；⑤ 检查过程零拉起外部子进程后停机清理临时目录。
- 预期结果：① 外部 `stage_ephemeral_blob`（及临时态 `put_blob`）提交 `df-` 前缀请求立即返回 `TranscriptError::InvalidBlobId` 且零写盘、零入库；`put_session_readonly_blob` 遇到 `is_ephemeral = 1` 碰撞报错拒绝；② `put_session_readonly_blob` 精确写入 `blobs.root_session_id == NULL`、`storage_kind = "diff"`、`is_ephemeral = 0` 并绑定 `session_blob_refs`（两会话共享同一 `df-shared` 互不覆写）；③ `revert_session_turns` 单一 SQLite 事务将第 `0` 轮 `transcript_events`、`session_subagents`（`sub-keep`）、`session_turn_anchors`（仅 `0->"nat-0"`）迁移至 `gen-2`，更新 `transcript_sessions`（`generation = "gen-2"`, `next_turn_index = 1`, `has_write_gap = 0`）、清除 `active_dirty_sessions` 与内存 `gap_sessions` 缺口标记并彻底移除第 `1`、`2` 轮与 `gen-1` 残余；仅被第 `1`/`2` 轮独占的 `df-only-1` 与 `tz-only-1` 从 `session_blob_refs`、`blobs` 表与磁盘物理删除归零，**会话级用户附件 `att-keep`（虽不在事件行内）、第 `0` 轮 `df-turn0`/`cm-turn0` 与跨会话共享 `df-shared`/`cm-shared` 均完整保留且可正常读取**；④ `storage_stats` 将保留的 `df-` Blob 字节准确计入 `blobs_offloaded_text_bytes` 而绝不误算为孤儿/临时占用；⑤ 全过程零外部子进程残留。

### TRNS-024 `PlanChecklist` v5 持久化、同批/跨批 `Replace` 原位覆盖、抗膨胀裁剪、L1 冷态豁免与回退分页还原

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（`cargo test -p auriga-transcript-store --locked` 与 `cargo test -p auriga-node --locked`，保持 `CURRENT_TRANSCRIPT_SCHEMA_VERSION == 5` 且核验 `user_version = 6` 未来库仍只读拒启）：① **同锚点同批与跨批 `Replace` 及 `is_complete` 状态精确覆写（含退回未完成与显式清空）**：向同一 `(root_session_id, generation, anchor_seq)` 先在单个批合并窗内连续投递多次 `DeltaMergeMode::Replace` 的 `TimelineItemKind::PlanChecklist` 增量（其中一次全部条目为 `Completed` 且 `is_complete = true`），待刷新落盘后跨批次再向同一 `anchor_seq` 投递一次新增 `Pending` 条目且 `is_complete = false` 的 `Replace` 更新，以及另立锚点验证跨批 `Replace` 显式清空（`items: []`、`is_complete = false`）且对照验证非 `PlanChecklist` 条目维持既有 `is_complete` 粘滞语义；直连只读 SQLite 核查 `transcript_events` 行数、`is_complete` 与 `payload_json`；② **超大清单多字节 UTF-8 裁剪与 `<= 16 KiB` 抗膨胀上限（含低外置阈值保留）**：构造超过 `64` 条且包含超长多字节 UTF-8 中文/Emoji 标题（`> 512 B`）、超长 `id`（`> 64 B`）与超长条目 `text`（`> 512 B`）以及整体序列化体积超过 `16 KiB`（含 JSON 转义膨胀边界）的 `PlanChecklistPayload` 写入落盘（另测试配置较小 `inline_offload_threshold_bytes` 时 `plan_checklist` 留存完整性）；③ **L1 冷态折叠豁免、`revert_session_turns` 换代前缀保留与 `HostSnapshotReadAdapter::query_history_page` 只读分页回读**：为已干净排空的归档会话写入上述 `PlanChecklist`（涵盖长短不同载荷）及对照过程条目（`ToolCall`/`ReasoningBlock`），调用 `compact_cold_history` 执行 L1 冷态折叠；随后向活跃会话多轮写入后调用 `revert_session_turns` 裁剪保留含 `PlanChecklist` 的早期轮次并迁移至新代际，再通过 `HostSnapshotReadAdapter::query_history_page`（与 `TranscriptStore::query_turns_page_scoped`）分页读回并核对全程未拉起任何外部子进程、写路径零新增 `prepare_cached`，最后停机清理临时目录。
- 预期结果：① `transcript.db` 保持 `PRAGMA user_version == 5`；同批与跨批多次 `Replace` 更新在 `transcript_events` 中均仅保留单条锚点记录、`plan_checklist` 精确为最后一次快照（绝不堆叠重复条目）；当计划从全部 `Completed`（`is_complete = true`）更新为新增 `Pending` 项（`is_complete = false`）或显式清空时，批合并状态机与数据库 `is_complete` 均精确回落为 `0`（不被旧 `true` 锁死），且其余条目粘滞语义不受影响；② 超大清单经裁剪后条目数 `<= 64`、标题 `<= 512 B`、条目 `id <= 64 B`、条目 `text <= 512 B`，所有字符串均为合法 UTF-8（无切半乱码或 panic），且整个 `PlanChecklistPayload` 的 JSON 序列化字节严格 `<= 16 * 1024`（`16 KiB`）；③ `compact_cold_history` 仅折叠合规冷态过程条目，`PlanChecklist` 条目 `is_truncatable_kind == false` 且完全豁免冷态压缩（`compacted_at_ms IS NULL`、结构化 `plan_checklist` 完整无损）；④ `revert_session_turns` 原子迁移保留轮次的 `PlanChecklist` 至新代际，`HostSnapshotReadAdapter::query_history_page`（`session_history_page`）完整还原最新 `PlanChecklistPayload` 字段与条目状态，全过程零拉起外部子进程且无新增 `prepare_cached`。

### TRNS-025 空库、历史版本和未来版本的打开边界

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-transcript-store`，核对空库、v1 至 v5 各版带历史库和 v7 拒启用例。对照迁移事务边界及拒启前后文件字节。新库写入锚点、Diff、Usage 和首次非空创建时间，再以空值和不同时间更新，分页并关闭重开。
- 预期结果：空库建为 v6，各旧版在单事务内升到 v6，旧历史完整且旧行创建时间为空。分页与冷恢复保留锚点、Diff、Usage 和首次非空时间。v7 明确拒启且文件字节不变。

### TRNS-026 更名前写入的历史与附件原位读取

- 用例级别：L6
- 操作步骤：从基准提交 `757d6903` 导出旧源码，用临时消费者调用旧存储包，在空目录写入有唯一标记的历史和关联二进制附件，排空写线程后退出。记录会话、代际、条目标识、附件标识、内容及相对位置。另起仅使用新存储实现的消费者打开同一目录，按原标识分页、恢复并读取附件。禁止重新导入或补写数据。
- 预期结果：原 `transcript.db` 仍为 v6，原 `blobs/` 下的附件按原引用逐字节可读，历史顺序、标识和正文一致，未另建替代库。任一读取失败即停止后续更名。

### TRNS-027 Diff 附件归属和回退事务

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-transcript-store --test superset_v5_and_revert`。先从临时附件接口抢占 `df-` 标识，再由宿主写入两轮带独占 Diff 附件、锚点的历史。以 `before_turn_index = 1` 回退，检查分页、引用表、文件和占用统计，并核对写入排空失败分支。
- 预期结果：抢占返回 `InvalidBlobId`。成功时新代际只保留第 0 轮事件、子代理索引和锚点，创建时间不变，水位和下一轮索引按前缀重置。保留附件登记为 `diff`、可读且计为非孤儿，裁剪轮独占文件和引用清除。排空失败不发布半完成的新代际。

### TRNS-028 两步更名各自的构建与隔离护栏

- 用例级别：L5
- 操作步骤：每步执行 `cargo metadata --locked --format-version 1`、`cargo build --locked --workspace` 和 `cargo test --locked -p auriga-node --test workspace_dependency_rules --test harness_governance_rules`。比较基准清单、锁文件、依赖图及扫描根实际命中的源码，核对当前文档命令和路径。
- 预期结果：七包数量不变，宿主消费对应新包，已迁移包无旧别名或重复版本。存储包工作区依赖仅 protocol、platform，下行包工作区传递依赖仅 platform，远程网关仅 protocol。双库隔离和驱动护栏覆盖新目录，不因空扫描误过。无新增依赖、客户端协议或 TypeScript 变动。

### IMB-021 两级拒收与崩溃

- 用例级别：L5
- 操作步骤：混排两个根主子事件、登记和排空，分别堵塞两级队列、阻断批提交、退出写线程、使排空或缺口登记失败和超时。A 活跃 B 已排空时异常退出，另测库缺失和损坏。
- 预期结果：保序有界无旁路，首级微秒级非阻塞拒收，后续失败报告全部受影响根、代际与未确认范围，审批和实时流继续。接收不作提交。后续成功及正常关闭不消缺口，未确认不清脏。重启仅 A 脏，B 保持水位与代际，坏库返回不可用且控制面继续。

### IMB-022 回退及代际隔离

- 用例级别：L5
- 操作步骤：封闭排空旧执行，保留轮 0、1，裁剪 2、3。将内存和库内缺口分别置于 2、1、两处及未知位置，注入前缀提交失败，比较立即分页和重启，再删除复用索引并送迟到和重复事件。
- 预期结果：仅缺轮 2 可清，其他继承。水位、前缀和缺口同事务且提交后更新内存，失败不半切换。重启结果一致，旧事件不写入。

### IMB-023 版本与来源保真

- 用例级别：L5
- 操作步骤：新建库、逐个迁移 v1 至 v6 副本，故障中断重开并对 v8 比较文件及旁日志。恢复含缺时间、来源、预览和未完成记录的备份，写入锚点、Diff、Usage 和重复时间戳，换代分页。
- 预期结果：WAL、增量回收、v7 索引完整，迁移单事务保留子表、引用、折叠信息与历史，v8 字节不变无辅助文件。锚点、差异、用量及首次非空时间稳定，旧空值仍空。创建来源、首次纳管、外部继承分别表达，损失与未完成标识保留，预览不补成正本。

### IMB-024 结构化历史及计划

- 用例级别：L5
- 操作步骤：同锚点同批和跨批追加、替换再追加。主子重复工具、测试、构建、审批、提问、公开推理和摘要分别写入。计划由完成改为待办再传超量多字节清单，冷折叠、回退和只读分页。
- 预期结果：单锚点保留最终覆盖语义及最新序号，分次事实、状态、时间与观测值保真，裁决只读，推理文本、摘要与未知有别。计划各留最新，完成标记可回退，条数与字段有界，合法 UTF-8 且 JSON 至多 16 KiB，折叠和换代后仍可还原。读取零驱动拉起。

### IMB-025 外置与预算

- 用例级别：L5/L6（Windows 专项必验，展示库、独立节点、Vue 实窗分别判定）
- 操作步骤：显式修订 session-transcript 的原用例。对本版新收到的公开文本分别检查展示窗口和原文。只用全新隔离根，核对受测提交、二进制摘要、[固定样本][wp7-d18]及独立生成的预期字节。两条记录含四个不同字段，分别为 `tool_call` 的 `message`、`tool_input`、`tool_output` 和 `unknown` 的 `message`。仅监督端和写端可构造样本，读端不得从预期值补数据。
  - **批次与事务**　按 TRNS-002 走真实展示库写队列。对 ToolCall、Unknown 分别在同根、同代际、同作用域、同锚点连续投递 2 条及 65 条有效小增量。固定批量上限 64，用受控长窗口排除计时干扰，最后显式刷净。另在两条之间插入刷净作对照。独立用默认 50 毫秒、64 条实测连续输入及不足一批后静默。记录每批事件数、起止时间、触发原因和 SQLite 数据写事务的开启、提交与回滚次数。缺口登记等维护事务单列，不能从最终行数或总耗时推算。
  - **交错与确认**　同批及跨批交错多根、主子、普通消息和工具更新。依次追加、替换再追加，分次只给正文、输入、输出或状态，区分缺字段与显式空值。对照逐次刷净的结果，逐事件核对来源序号、修订、实收字节、提交回执和预算占用。另测同锚类型冲突、批内写失败及未参与失败批次的正常根。
  - **窗口与分段**　按 TRNS-013～016 和 IMB-024 对照单批、同锚跨批追加、替换、主子重复工具、消息、公开推理、差异、计划与关键状态。混入跨会话重复 PNG、伪装 SVG 和错误魔数。独占执行 `transcript_anti_bloat_host` 中显式忽略的 `imb_025_per_field_writes_list_page_and_detail` 和 `imb_025_unknown_before_reopen`。后者保持默认窗口、同一锚点两次各写入 `part-{seq}`、五万次 `界🌱`、`尾-{seq}`，逐次刷净。在原库和连接仍打开时先查列表、分页和全部详情，再停机重开对照。记录写入量、解压量、序号和缺口。
  - **边界与故障**　测 65535、65536、65537 字节及超展示上限一个字节。另在本版合成副本上压低还原限额，在节点和展示库两级队列核对 32 MiB 在途预算的共用、耗尽及释放，破坏或移除中段、模拟提交失败和刷盘前中断。按 IMB-026 对照冷态精简、分叉共享、回退、删除及末引用失效（核实冷态精简清除展示外置指针与 `text` 分段后仍保留 `raw_message` 原文分段、`witness` 校验分段与仍被有效引用的共享压缩对象，另留全局零引用时的物理回收正对照），按 IVW-007 取消续读、替换修订或撤权后放行迟到段。对缺源或仅余预览的条目核对状态。IMB-023 的旧数据迁移不在本次专项范围。
  - **展示库跨进程**　Windows 下将 `TEMP`、`TMP` 和 `CARGO_TARGET_DIR` 指向专用目录，执行 `node testing/d18/store.mjs`。写进程向真实展示库提交，刷净并正常退出后，才启动独立读进程。只传根会话、代际、条目键和修订，核实同一库、同一水位和无写入缺口，逐字段取到末段及流结束。
  - **节点重启与实窗**　在独立的 `d18*` 测试根使用其 `target` 作构建目录，离线构建正式 Vue 资源后执行 `node testing/d18/build.mjs`、`node testing/d18/node.mjs <测试根> --desktop`。核对生产节点、嵌入同版 Vue 资源的 Tauri 观测副本及独立 WebView 配置。仅替换下行程序为离线 ACP 驱动。主、对照会话各提交一次，核对实际启动参数和协议请求。待两轮结束，关窗并有序停止前台节点。确认退出后用同版新进程打开同一隔离根。从正常历史页取得实际引用，交错调用 `history_detail`。另请求错误会话、修订、字段及越界偏移。
  - **连续性**　在重启后的节点上连续两次新开实窗。先浏览，再交错点击四字段的展开及继续读取。逐段采集实际渲染文本，另核请求和回执。分别收起重展、切至对照会话再返回，重读两个正文首段。比对冷读前后两库业务记录、驱动活动和历史水位。按 VMSG-001 回归普通复制并检查未恢复 TXT 另存为。记录进程身份、时序和退出码，核验本轮资源回收。观测副本不得打包，不使用安装版、已有用户数据或真实模型。
- 预期结果：展示窗口仍受独立上限保护，按 UTF-8 字符边界保留首尾并精确统计窗口省略量。原例终序为 2，展示头尾分别为 104841、157260 字节，含标记共 262141 字节，省略 437921 字节。新写入的可用原文引用报告 700022 字节且无实际丢弃，重开前后均能完整读回。核心消息、公开推理、差异及关键事实保真，计划与审批保留原语义。合法图片去重、各自授权，伪装载荷不提取。压缩对象只复用一致内容，追加不重写已封存段。
  - 无超时、冲突或中途刷净时，2 条同批只提交 1 笔数据事务，65 条按 64、1 分两批提交 2 笔。中途刷净隔开前后两条。默认窗口从批首计时，后续更新不延长窗口，未满批静默后自动落盘。同锚仅留一条最新记录，追加有序、覆盖语义保持，未提供的字段不丢失，各根与主子互不串写。原文逐事件核验，事务提交后才确认成功并释放相应预算。冲突不覆盖已保存原文，失败事务无部分提交或虚假确认，失败后释放预算，缺口与水位按受影响的根和代际核对，正常对照根无缺口。
  - 正向样本列表和预览页零正文解压，详情每次返回 1～65536 字节，解压至多 131072 字节，读取不写对象。每段绑定同会话、代际、作用域、条目键、字段和修订。从偏移 0 按实际解码字节连续推进，末段恰达 700022 且无下一偏移。四字段分别逐字节和 SHA-256 一致，含跨段多字节字符、原换行、末尾标记、制表符和两个空格，总计 2800088 字节。展示库、节点、两轮实窗各自独立满足，不以摘要或预览代替正文。
  - 每轮实窗点击前零详情请求，四字段各 11 段共 44 段，另两次首段重读从零开始。控制帧不超过 256 KiB，每字段最多显示四段，末段后无续读，切换后不混用其他会话或字段的内容。实收启动参数与登记值一致，正文无注入，无额外配置覆写。冷读无新增驱动启动、探测、原生恢复、重发或业务写入。普通复制保留，无专用另存入口。正向样本读写进程均正常退出，强杀、超时或缺少清理证据不计通过。
  - 合法共享引用仍可读，失效、越权、错配和越界请求拒绝。缺源、损坏、写缺口、精简与读取失败可区分，无假完成或用预览补造丢失内容。超出在途预算时显式报缺口，提交后释放占用，不能以窗口代替原文。提交失败及中断不越过已提交水位，缺口重开后可辨。取消与迟到结果不污染新目标。冷态精简后仅移除展示侧外置指针与 `text` 分段，原文分段、校验分段及仍被有效引用的共享压缩对象完整留存；旧折叠前修订拒读，新修订在冷重开前后均完整读回本版保留的原文且重复精简严格幂等；仅当全部引用解除归零（如非共享独占 `tz-*` 折叠或彻底硬删）时物理对象才被清理回收。

### IMB-026 引用与冷态折叠

- 用例级别：L5
- 操作步骤：构造归档、活跃脏、未刷写根及截止前后已完结与运行中子域，混合共享和独享 tz-*、cm-* 与上行附件。两次折叠，分叉、回退、租约过期、硬删并模拟物理清理失败后重启。
- 预期结果：仅目标重型过程折叠，跳过计数正确，时间、首尾和原字节量保留，二次零改写。核心、推理、子表、计划和图片不折叠。仅末引用解除才回收并推进空间回收。每次按节点、类别、归属、权限和租约或正式引用验证，转正附件仍可读，末引用解除立即拒读且重启重试清理。
