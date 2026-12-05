# session-transcript 长期验收套件

- 对应长期规格：openspec/specs/session-transcript/spec.md
- Stable IDs: TRNS-001, TRNS-002, TRNS-003, TRNS-004, TRNS-005, TRNS-006, TRNS-007, TRNS-008, TRNS-009, TRNS-010, TRNS-011, TRNS-012, TRNS-013, TRNS-014, TRNS-015, TRNS-016, TRNS-017, TRNS-018
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-05-transcript-anti-bloat-foundation/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | TRNS-001、TRNS-008 |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2 无损升级 v3 与高版本库防降级保护 | TRNS-011 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 时间窗批量合并及 Append 与 Replace 语义保持 | TRNS-002 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 队列满与写入失败时零阻塞标记写入缺口 | TRNS-003 |
| openspec/specs/session-transcript/spec.md | 会话级活跃脏表隔离与崩溃恢复水位读取 | 脏表精准隔离崩溃会话与损坏库保守降级 | TRNS-004 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收 | TRNS-005、TRNS-009 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、路径防穿越、共享 CAS 引用安全硬删与空间回收 | TRNS-012 |
| openspec/specs/session-transcript/spec.md | 上行临时 `Blob` 单附件硬上限、归属原子转正与孤儿清理 | 临时 Blob 超上限拒绝、防覆写冲突、原子转正与幂等清理边界 | TRNS-006、TRNS-007 |
| openspec/specs/session-transcript/spec.md | `session_subagents` 侧表维护与主子隔离只读轮次分页 | 多次委派独立落表、主子隔离分页与嵌套子步骤 O(1) 检索 | TRNS-009 |
| openspec/specs/session-transcript/spec.md | 展示快照恢复水位保留下一次轮次起始索引 | 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞 | TRNS-010 |
| openspec/specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | TRNS-013 |
| openspec/specs/session-transcript/spec.md | 下行重型文本 Zstd 透明外置与内联 Base64 媒体去重落盘 | 内联光栅图去重落盘、主动载荷拒绝提取与下行文本外置透明还原边界 | TRNS-014、TRNS-015、TRNS-016 |
| openspec/specs/session-transcript/spec.md | 空闲期有界微步物理自愈与大绑定语句非缓存防线 | 活跃写入期间安全跳过自愈、空闲期回收空闲页与截断 WAL 文件 | TRNS-017、TRNS-018 |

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
- 操作步骤：在 `crates/transcript` 集成测试（`cargo test -p auriga-transcript --locked`）的隔离临时目录中执行三组校验：① **全新 v2 建库**：调用 `TranscriptStore::open` 创建新库，检查 `PRAGMA auto_vacuum`、`PRAGMA journal_mode`、`PRAGMA user_version`、`session_subagents` 侧表及其索引（`idx_session_subagents_parent`、`idx_session_subagents_sub`）、`transcript_events` 新增列（`subagent_session_id`、`delegation_json`）与作用域复合索引（`idx_transcript_events_scope_turn`）；② **v1 → v2 单事务迁移**：用显式 SQLite DDL 构建真实 `v1`（`PRAGMA user_version = 1`）`transcript.db` 并写入多条历史 `transcript_sessions`、`transcript_events`、`active_dirty_sessions` 与 `blobs` 数据，调用 `TranscriptStore::open` 升级后查询 `PRAGMA user_version`、表结构完整性、历史明细与 `Blob` 保留情况（另测当某些目标列已存在时的 `ensure_column_exists` 幂等防御）；③ **高版本防降级保护**：准备包含数据的 `transcript.db` 并将 `PRAGMA user_version` 设为 `99` 后关闭连接，记录迁移前字节级 SHA-256 与目录文件列表，调用 `TranscriptStore::open` 后再次计算 SHA-256 并检查目录辅助文件，结束后停机清理临时目录。
- 预期结果：① 全新库 `auto_vacuum = 2`（`INCREMENTAL`）、`journal_mode = wal`、`user_version == 2` 且全部 v2 表、列与索引完整；② `v1` 库在单事务内无损升至 `user_version == 2`，既有历史时间线与 `Blob` 记录零丢失（`subagent_session_id` 回填为空串 `""`），重复字段防御无报错；③ 高版本库打开立即返回 `TranscriptError::IncompatibleNewerSchema`，原库文件 SHA-256 与打开前完全一致（零字节改写），且目录中未新生成 `-wal` 或 `-shm` 文件。

### TRNS-009 `session_subagents` 同事务维护、主子隔离分页、嵌套检索与硬删除回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript` 集成测试的隔离临时目录打开 `TranscriptStore`（v2）：① 在根会话 `root-1`（`gen-1`）内写入多轮主会话事件，并针对同一可靠子身份 `sub_id = "sub-alpha"` 先后发射两次独立委派事件（`delegation_id = "del-1"` 与 `"del-2"`），同时在 `"sub-alpha"` 内写入一个嵌套二级子委派（`delegation_id = "del-nested"`, `parent_session_id = "sub-alpha"`, `subagent_session_id = "sub-beta"`）及一个仅登记委派、无事件正文的 `"sub-empty"`，分别为 `"sub-alpha"` 与 `"sub-beta"` 写入多轮子对话增量并排空落盘；② 分别调用 `query_turns_page_scoped` 查询根会话（`subagent_session_id: None`，默认 `BackwardFromLatest`）与子会话 `"sub-alpha"`（`subagent_session_id: Some("sub-alpha")`，默认 `ForwardFromFirst`）的多页结果；③ 调用 `list_subagents` 分别按 `parent_session_id: None`（根直属子级）与 `Some("sub-alpha")`（嵌套二级子级）查询 `session_subagents` 侧表及 `has_history` 标志；④ 叠加校验合法 `Blob` 原子写与 `read_blob_range`、`../` 路径穿越拒绝及向 `root-1` 写入多页载荷后调用 `delete_session_hard("root-1")`（保留对照会话 `root-2`），核对 `session_subagents`、全部业务表、`blobs/` 磁盘文件与 `PRAGMA freelist_count`，全程核查外部子进程启动数，最后清理临时目录。
- 预期结果：① `flush_batch` 同事务更新 `transcript_events` 与 `session_subagents`，`"sub-alpha"` 的两次独立委派 `del-1` 与 `del-2` 均独立落表互不覆盖；② `query_turns_page_scoped` 主会话按最新轮倒序翻页、子会话按第 1 轮正序翻页，页内条目均严格按时间从早到晚正序排列，主/子正文 100% 隔离不混排且游标精确；③ `list_subagents` 按直接父节点精确过滤（根查询返回 `del-1`、`del-2`、`sub-empty` 而不混入 `del-nested`，`Some("sub-alpha")` 精确返回 `del-nested`），`has_history` 对 `"sub-alpha"`/`"sub-beta"` 为 `true` 而对 `"sub-empty"` 为 `false`；④ 非法 `Blob` 标识立即报错且不触及文件系统；`delete_session_hard("root-1")` 单事务清除 `root-1` 的 `transcript_events`、`session_subagents` 与磁盘 `Blob` 并触发 `PRAGMA incremental_vacuum` 回收空闲页（`root-2` 完整保留），全过程零拉起外部进程。

### TRNS-010 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（v2，`cargo test -p auriga-transcript --locked`）：① 向根会话 `sess-resume`（代际 `gen-1`）写入 `turn_index = 0` 与 `turn_index = 1` 的根主条目（`subagent_session_id = ""`），同时在同一根会话与代际下写入一条来自子会话 `sub-1` 的较高轮次条目（`turn_index = 9`、`subagent_session_id = "sub-1"`），调用 `flush_session_clean("sess-resume")` 干净排空后执行 `shutdown()`；② 重新打开同一 `transcript.db` 并调用 `recovery_snapshot("sess-resume")`；③ 对尚未写入任何根条目的全新空白会话 `sess-empty`、以及仅存在子会话条目或切换新代际的无根条目会话调用 `recovery_snapshot`；④ 测试结束关闭存储实例，检查未拉起任何外部子进程并清理临时目录。
- 预期结果：① 已执行 2 轮（`0`、`1`）并干净排空的会话重启后，`TranscriptWatermark.next_turn_index` 精确等于 `2`（仅统计 `subagent_session_id == ""` 的根主条目最大轮次加 `1`，绝不被子会话 `turn_index = 9` 污染，且 `dirty_state == Clean`）；② 空白会话与无根条目新代际准确返回 `next_turn_index == 0`（无整数下溢或错误偏移）；③ 全过程零拉起外部子进程。

### TRNS-011 `transcript.db` v3 全新建库、v1/v2 单事务无损迁移回填与高版本只读零字节拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript` 集成测试（`cargo test -p auriga-transcript --locked`）的隔离临时目录中执行四组校验：① **全新 v3 建库**：调用 `TranscriptStore::open` 创建全新 `transcript.db`，检查 `PRAGMA auto_vacuum`、`PRAGMA journal_mode`、`PRAGMA user_version`、`session_blob_refs` 表及 `idx_session_blob_refs_blob` 索引、`blobs` 新增列（`compression`、`raw_byte_len`、`storage_kind`）与 `transcript_events` 新增列（`payload_blob_id`、`payload_raw_bytes`、`truncated_bytes`、`extracted_blobs_json`），并写入携带上游签发 `TimelineGeneration` 与 `event_seq` 的测试记录核对原样消费；② **v1 → v3 单事务迁移**：用显式 SQLite DDL 构造 `user_version = 1` 的旧库并写入多条 `transcript_sessions`、`transcript_events`、`active_dirty_sessions` 与持久/临时 `blobs` 记录，调用 `TranscriptStore::open` 升级后检查表列索引、历史行完整性、`blobs.raw_byte_len` 回填与 `session_blob_refs` 仅对 `is_ephemeral = 0` 持久行回填（另测缺失部分列或重复迁移时的 `ensure_column_exists` 幂等性）；③ **v2 → v3 单事务迁移**：构造 `user_version = 2` 且含 `session_subagents`、主子时间线事件及 `blobs` 持久/临时记录的旧库，调用 `TranscriptStore::open` 升级后校验 `session_subagents` 零丢失、`user_version == 3` 与 `session_blob_refs` 精确回填；④ **高版本 `> 3` 防降级保护**：准备包含历史行且 `PRAGMA user_version = 99`（及边界 `user_version = 4`）的只读测试库，记录打开前字节级 SHA-256 与目录文件列表，调用 `TranscriptStore::open` 后再次计算 SHA-256 并核查目录，停机后清理临时目录。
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
- 操作步骤：在仓库根目录及 `crates/transcript` 集成测试中执行三项检查：① **静态源码守卫**：扫描 `crates/transcript/src/` 全部 `.rs` 文件与 `crates/host/src/control_store.rs` 全部非 `#[cfg(test)]` 生产代码行，断言零出现 `prepare_cached` 调用；检查根 `Cargo.toml` 与 `crates/transcript/Cargo.toml` 中 `zstd` 依赖禁用默认特性且未开启 `pkg-config` / `zstdmt`；② **大参数绑定连续写入回归**：在隔离临时目录打开 `TranscriptStore`，连续执行至少 `32` 轮单次载荷超过 `64 KiB` 的写入（覆盖行内外置 `tz-*`、`put_blob` 与控制面 `SqliteControlStore` 大字段写入场景），随后执行只读分页与停机重启重读；③ 运行工作区单向依赖门禁 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 与许可证合规检查 `cargo deny check`（若本机已安装 `cargo-deny`；缺工具时记 `not-run`），最后清理临时目录。
- 预期结果：① 全部受检写路径生产源码中 `prepare_cached` 出现次数严格等于 `0`，`zstd` 配置严格关闭 `pkg-config`；② 连续多轮 `> 64 KiB` 大参数写入、查询与重启重读全部稳定成功，无 SQLite 语句绑定滞留报错、连接失效或数据截断；③ 工作区依赖门禁通过且 `zstd`/`zstd-sys` 静态编译及许可证满足项目合规要求。