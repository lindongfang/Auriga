# session-transcript 长期验收套件

- 对应长期规格：openspec/specs/session-transcript/spec.md
- Stable IDs: TRNS-001, TRNS-002, TRNS-003, TRNS-004, TRNS-005, TRNS-006, TRNS-007, TRNS-008, TRNS-009, TRNS-010
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | TRNS-001、TRNS-008 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 时间窗批量合并及 Append 与 Replace 语义保持 | TRNS-002 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 队列满与写入失败时零阻塞标记写入缺口 | TRNS-003 |
| openspec/specs/session-transcript/spec.md | 会话级活跃脏表隔离与崩溃恢复水位读取 | 脏表精准隔离崩溃会话与损坏库保守降级 | TRNS-004 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收 | TRNS-005、TRNS-009 |
| openspec/specs/session-transcript/spec.md | 上行临时 `Blob` 单附件硬上限、归属原子转正与孤儿清理 | 临时 Blob 超上限拒绝、防覆写冲突、原子转正与幂等清理边界 | TRNS-006、TRNS-007 |
| openspec/specs/session-transcript/spec.md | `session_subagents` 侧表维护与主子隔离只读轮次分页 | 多次委派独立落表、主子隔离分页与嵌套子步骤 O(1) 检索 | TRNS-009 |
| openspec/specs/session-transcript/spec.md | 展示快照恢复水位保留下一次轮次起始索引 | 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞 | TRNS-010 |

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