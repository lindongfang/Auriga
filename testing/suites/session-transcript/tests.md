# session-transcript 长期验收套件

- 对应长期规格：openspec/specs/session-transcript/spec.md
- Stable IDs: TRNS-001, TRNS-002, TRNS-003, TRNS-004, TRNS-005, TRNS-006, TRNS-007, TRNS-008, TRNS-009, TRNS-010, TRNS-011, TRNS-012, TRNS-013, TRNS-014, TRNS-015, TRNS-016, TRNS-017, TRNS-018, TRNS-019, TRNS-020, TRNS-021, TRNS-022, TRNS-023, TRNS-024, TRNS-025, TRNS-026, TRNS-027, TRNS-028, TRNS-029, TRNS-030, TRNS-031, TRNS-032, TRNS-033, TRNS-034, TRNS-035, TRNS-036, TRNS-037, TRNS-039, TRNS-040, TSREF-005, TSREF-007
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-05-transcript-anti-bloat-foundation/tests.md, openspec/changes/archive/2026-12-05-transcript-tiered-compaction-and-storage-ops/tests.md, openspec/changes/archive/2026-12-06-codex-superset-control-plane/tests.md, openspec/changes/archive/2026-12-06-plan-checklist-b05/tests.md, openspec/changes/archive/2026-12-13-rename-transcript-and-harness-packages/tests.md, openspec/changes/archive/2026-12-14-refactor-transcript-store/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | TRNS-001、TRNS-008、TRNS-025、TRNS-037 |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2 无损升级 v3 与高版本库防降级保护 | TRNS-011、TRNS-025、TRNS-037 |
| openspec/specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2/v3 无损升级 v4 与高版本库防降级保护 | TRNS-019、TRNS-025、TRNS-037 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 时间窗批量合并及 Append 与 Replace 语义保持 | TRNS-002、TRNS-029 |
| openspec/specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 队列满与写入失败时零阻塞标记写入缺口 | TRNS-003、TRNS-030、TRNS-031 |
| openspec/specs/session-transcript/spec.md | 会话级活跃脏表隔离与崩溃恢复水位读取 | 脏表精准隔离崩溃会话与损坏库保守降级 | TRNS-004、TRNS-031 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收 | TRNS-005、TRNS-009 |
| openspec/specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、路径防穿越、共享 CAS 引用安全硬删与空间回收 | TRNS-012 |
| openspec/specs/session-transcript/spec.md | 上行临时 `Blob` 单附件硬上限、归属原子转正与孤儿清理 | 临时 Blob 超上限拒绝、防覆写冲突、原子转正与幂等清理边界 | TRNS-006、TRNS-007 |
| openspec/specs/session-transcript/spec.md | `session_subagents` 侧表维护与主子隔离只读轮次分页 | 多次委派独立落表、主子隔离分页与嵌套子步骤 O(1) 检索 | TRNS-009 |
| openspec/specs/session-transcript/spec.md | 展示快照恢复水位保留下一次轮次起始索引 | 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞 | TRNS-010 |
| openspec/specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | TRNS-013、TRNS-034 |
| openspec/specs/session-transcript/spec.md | 下行重型文本 Zstd 透明外置与内联 Base64 媒体去重落盘 | 内联光栅图去重落盘、主动载荷拒绝提取与下行文本外置透明还原边界 | TRNS-014、TRNS-015、TRNS-016、TRNS-035、TRNS-036 |
| openspec/specs/session-transcript/spec.md | 空闲期有界微步物理自愈与大绑定语句非缓存防线 | 活跃写入期间安全跳过自愈、空闲期回收空闲页与截断 WAL 文件 | TRNS-017、TRNS-018 |
| openspec/specs/session-transcript/spec.md | L1 冷态过程条目无损折叠与幂等空间回收 | 冷态折叠仅压缩目标过程条目、豁免 L0 与图像、安全清理独占 `tz-*` 并保持幂等 | TRNS-020、TRNS-034 |
| openspec/specs/session-transcript/spec.md | 展示快照存储账单统计与只读页级拆解 | 只读账单拆解精确统计页占用、分类 Blob 及空目录零副作用 | TRNS-021 |
| openspec/specs/session-transcript/spec.md | `transcript.db` v5 架构无损迁移与回合锚点/Diff/Usage 持久化 | v5 建库、v1–v4 单事务无损迁移、高版本只读拒启与 Anchors/Diff/Usage 存取 | TRNS-022、TRNS-025、TRNS-026、TRNS-028、TRNS-037、TRNS-039 |
| openspec/specs/session-transcript/spec.md | 受管只读 `df-` Diff Blob 写入与原子 `revert_session_turns` 换代裁剪 | 保留前缀防抢占、`df-` Blob 登记及 `revert_session_turns` 原子裁剪与独占垃圾回收 | TRNS-023、TRNS-026、TRNS-027 |
| openspec/specs/session-transcript/spec.md | 单向只读 `PlanChecklist` 快照原位持久化、抗膨胀预算与冷态压缩兼容 | `PlanChecklist` 写入、同锚点同批/跨批 `Replace` 原位合并、抗膨胀裁剪、冷态豁免与回退分页还原 | TRNS-024、TRNS-039 |
| openspec/specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 分级拒收与异步失败 | TRNS-029、TRNS-030、TSREF-005 |
| openspec/specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 排空和异常重启 | TRNS-031、TSREF-007 |
| openspec/specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 回退合并缺口和执行隔离 | TRNS-032、TRNS-033、TRNS-023 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 执行事实及公开块往返 | TRNS-034、TRNS-020、TRNS-024、TRNS-039、TSREF-005 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 分段追加与独立读取预算 | TRNS-013、TRNS-035、TSREF-001 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 共享对象与失效引用 | TRNS-023、TRNS-036、TRNS-040、TSREF-007 |
| openspec/specs/session-transcript/spec.md | 结构化历史和只读引用 | 旧数据与来源可信度 | TRNS-037、TRNS-025、TSREF-007 |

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

### TRNS-008 v1 至当前版迁移

- 用例级别：L5
- 操作步骤：用含消息与 Blob的 v1 适用样本与空库分别打开，另以 v8 做拒启对照。
- 预期结果：空库及旧库为 v7，逐行比对消息与 Blob，既有值不变，缺项不伪造。未来库拒启且文件与侧车零变化。

### TRNS-009 `session_subagents` 同事务维护、主子隔离分页、嵌套检索与硬删除回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试的隔离临时目录打开 `TranscriptStore`（v2）：① 在根会话 `root-1`（`gen-1`）内写入多轮主会话事件，并针对同一可靠子身份 `sub_id = "sub-alpha"` 先后发射两次独立委派事件（`delegation_id = "del-1"` 与 `"del-2"`），同时在 `"sub-alpha"` 内写入一个嵌套二级子委派（`delegation_id = "del-nested"`, `parent_session_id = "sub-alpha"`, `subagent_session_id = "sub-beta"`）及一个仅登记委派、无事件正文的 `"sub-empty"`，分别为 `"sub-alpha"` 与 `"sub-beta"` 写入多轮子对话增量并排空落盘；② 分别调用 `query_turns_page_scoped` 查询根会话（`subagent_session_id: None`，默认 `BackwardFromLatest`）与子会话 `"sub-alpha"`（`subagent_session_id: Some("sub-alpha")`，默认 `ForwardFromFirst`）的多页结果；③ 调用 `list_subagents` 分别按 `parent_session_id: None`（根直属子级）与 `Some("sub-alpha")`（嵌套二级子级）查询 `session_subagents` 侧表及 `has_history` 标志；④ 叠加校验合法 `Blob` 原子写与 `read_blob_range`、`../` 路径穿越拒绝及向 `root-1` 写入多页载荷后调用 `delete_session_hard("root-1")`（保留对照会话 `root-2`），核对 `session_subagents`、全部业务表、`blobs/` 磁盘文件与 `PRAGMA freelist_count`，全程核查外部子进程启动数，最后清理临时目录。
- 预期结果：① `flush_batch` 同事务更新 `transcript_events` 与 `session_subagents`，`"sub-alpha"` 的两次独立委派 `del-1` 与 `del-2` 均独立落表互不覆盖；② `query_turns_page_scoped` 主会话按最新轮倒序翻页、子会话按第 1 轮正序翻页，页内条目均严格按时间从早到晚正序排列，主/子正文 100% 隔离不混排且游标精确；③ `list_subagents` 按直接父节点精确过滤（根查询返回 `del-1`、`del-2`、`sub-empty` 而不混入 `del-nested`，`Some("sub-alpha")` 精确返回 `del-nested`），`has_history` 对 `"sub-alpha"`/`"sub-beta"` 为 `true` 而对 `"sub-empty"` 为 `false`；④ 非法 `Blob` 标识立即报错且不触及文件系统；`delete_session_hard("root-1")` 单事务清除 `root-1` 的 `transcript_events`、`session_subagents` 与磁盘 `Blob` 并触发 `PRAGMA incremental_vacuum` 回收空闲页（`root-2` 完整保留），全过程零拉起外部进程。

### TRNS-010 干净排空会话重启后准确返回 `next_turn_index` 防止唤醒轮次碰撞

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（v2，`cargo test -p auriga-transcript-store --locked`）：① 向根会话 `sess-resume`（代际 `gen-1`）写入 `turn_index = 0` 与 `turn_index = 1` 的根主条目（`subagent_session_id = ""`），同时在同一根会话与代际下写入一条来自子会话 `sub-1` 的较高轮次条目（`turn_index = 9`、`subagent_session_id = "sub-1"`），调用 `flush_session_clean("sess-resume")` 干净排空后执行 `shutdown()`；② 重新打开同一 `transcript.db` 并调用 `recovery_snapshot("sess-resume")`；③ 对尚未写入任何根条目的全新空白会话 `sess-empty`、以及仅存在子会话条目或切换新代际的无根条目会话调用 `recovery_snapshot`；④ 测试结束关闭存储实例，检查未拉起任何外部子进程并清理临时目录。
- 预期结果：① 已执行 2 轮（`0`、`1`）并干净排空的会话重启后，`TranscriptWatermark.next_turn_index` 精确等于 `2`（仅统计 `subagent_session_id == ""` 的根主条目最大轮次加 `1`，绝不被子会话 `turn_index = 9` 污染，且 `dirty_state == Clean`）；② 空白会话与无根条目新代际准确返回 `next_turn_index == 0`（无整数下溢或错误偏移）；③ 全过程零拉起外部子进程。

### TRNS-011 v1–2 至当前版迁移

- 用例级别：L5
- 操作步骤：用含子代理与共享引用回填的 v1–2 适用样本与空库分别打开，另以 v8 做拒启对照。
- 预期结果：空库及旧库为 v7，逐行比对子代理与共享引用回填，既有值不变，缺项不伪造。未来库拒启且文件与侧车零变化。

### TRNS-012 合法大载荷原子写入、路径防穿越、多会话共享 CAS 引用安全硬删至归零回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 v3 `TranscriptStore`：① 执行合法 `put_blob` 原子写入与 `read_blob_range` 切片校验、传参 `../escape`、`a/b`、`a\b`、`C:\evil`、含 `\0` 空字节及过短/超长非法 `blob_id` 调用读写接口、以及预设过期 `ephemeral` 临时 `Blob` 与超宽限 `.tmp-orphan` 文件并调用 `purge_expired_ephemeral_blobs(now_ms)`；② 让会话甲与会话乙通过同一共享 CAS `Blob`（如相同提取图像 `cm-*` 或共享 `tz-*` 正文）各自登记 `session_blob_refs` 引用，同时为会话甲额外写入其独享持久 `Blob`（`blob-only-a`）、多条 `session_subagents` 委派侧表记录与跨越多个 SQLite 数据库页（`>= 64 KiB`）的会话甲事件，同时通过直接构造或旧列方式验证 `blobs.root_session_id = "甲"` 与 `session_blob_refs` 共存场景；③ 调用 `delete_session_hard("甲")` 删除会话甲，核对会话甲的 `transcript_events`、`session_subagents`、`transcript_sessions`、`active_dirty_sessions`、`session_blob_refs`、独享 `blob-only-a` 库行与磁盘文件、`PRAGMA freelist_count` 增量回收状态，以及共享 `Blob` 元数据、磁盘文件与会话乙数据及引用完整性；④ 随后调用 `delete_session_hard("乙")` 彻底删除会话乙，核查共享 `Blob` 库行、物理文件及 `blobs/` 目录残留与 `PRAGMA freelist_count`，最后停机清理临时目录。
- 预期结果：① 合法 `Blob` 原子写盘且区间读取与 `sha256_hex` 精确匹配，非法 `blob_id` 立即返回 `TranscriptError::InvalidBlobId` 且零触及文件系统，过期临时文件与孤儿 `.tmp-*` 被清除；② 彻底删除会话甲后，甲在全表记录、`session_blob_refs` 行与独享 `blob-only-a` 库行和磁盘文件均彻底移除并触发 `PRAGMA incremental_vacuum` 回收空闲页，**而被会话乙引用的共享 `Blob` 的 `blobs` 主表行、会话乙 `session_blob_refs` 行及物理磁盘文件必须完整留存且可正常读取**；③ 仅当彻底删除会话乙使全局引用归零后，共享 `Blob` 才从 `blobs` 表与 `blobs/` 磁盘文件物理清除，释放空闲页并再次回收。

### TRNS-013 工具双预算与核心条目豁免

- 用例级别：L5
- 操作步骤：校验低于配置下限的值。对输入、输出分别用 256 KiB 减一、相等、加一字节做九格组合，单批和多批交错追加中文及表情，另测 Unknown 的配置阈值与超长用户、助手、中间说明、公开推理、审批及委派。
- 预期结果：下限保护生效。工具各字段与 Unknown 独立限长，仅超限者有标记，头尾为合法 UTF-8，末尾随追加更新。逐字段用原始长度减保留原文字节校验累计丢弃及区间，调用元数据完整。豁免条目无普通截断，详情可逐字节复原。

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

### TRNS-019 v1–3 至当前版迁移

- 用例级别：L5
- 操作步骤：用含引用索引与折叠时间列的 v1–3 适用样本与空库分别打开，另以 v8 做拒启对照。
- 预期结果：空库及旧库为 v7，逐行比对引用索引与折叠时间列，既有值不变，缺项不伪造。未来库拒启且文件与侧车零变化。

### TRNS-020 冷态精简与公开块保护

- 用例级别：L5
- 操作步骤：对归档根、过期已完成子、运行子、活跃或待刷新根执行两次授权精简。数据含共享和独占外置工具、未知项、各来源长推理块、核心消息、委派、审批、计划、附件与提取图像。
- 预期结果：仅符合条件的工具和未知项转首尾预览并标明精简、时间与原始大小，跳过项计数准确。各推理块与其他豁免内容、侧表和媒体可原样读取。仅无引用旧件回收并推进空间回收，重复精简零修改。

### TRNS-021 只读存储账单拆解精确统计页占用、分类 Blob 及空目录零副作用

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript-store` 集成测试（`cargo test -p auriga-transcript-store --locked`）中建立两组隔离临时目录校验静态只读统计与实例统计接口：① **空目录零副作用**：在全新空目录调用 `TranscriptStore::query_storage_stats_readonly(&empty_dir, &[], None, 1024)`，检查返回的 `TranscriptStorageStats` 与目录内全部条目；② **高版本只读拒绝保护**：对 `user_version > 4` 样本库调用 `query_storage_stats_readonly` 验证报错且零改写文件；③ **真实复杂数据集与 Freelist 精准拆解**：在另一隔离目录打开 `TranscriptStore`，写入已归档根会话（含超 `1024 B` 未折叠 `ToolCall` 与 1 条已折叠条目）、未归档根会话、超期已完结子代理（含 1 条未折叠超阈值过程条目与 1 条运行中子代理条目）、上行持久附件、未转正临时 `ephemeral` 附件、内联光栅图 `cm-*`、外置压缩文本 `tz-*`，随后硬删除一个大载荷对照会话以刻意制造非零 `PRAGMA freelist_count` 与非零 `transcript.db-wal` 体积；记录查询前 `transcript.db`、`transcript.db-wal` 字节大小与修改时间戳及直连只读 SQLite 查得的 `page_size`、`page_count`、`freelist_count`、子代理逻辑总字节与各分类 `blobs` 表字节和，调用 `query_storage_stats_readonly`（以及在线 `store.storage_stats`）并再次核对文件字节大小、修改时间与 WAL 状态，最后停机清理临时目录。
- 预期结果：① 空目录调用返回全零 `TranscriptStorageStats`（全部字节数与计数均为 `0`），且执行后空目录中零创建 `transcript.db`、`transcript.db-wal`、`transcript.db-shm` 或 `blobs/`；② 高版本库只读探测返回 `IncompatibleNewerSchema` 且零改写；③ 真实复杂快照库统计精确吻合只读 SQLite 基准：`transcript_db_bytes` 与 `transcript_wal_bytes` 匹配物理文件大小，`transcript_page_size * transcript_page_count`、`transcript_freelist_bytes == transcript_freelist_pages * transcript_page_size` 与 `transcript_used_bytes == (transcript_page_count - transcript_freelist_pages) * transcript_page_size` 精确一致；`subagent_events_bytes` 与 `subagent_share_bps`（`0..=10000`）精确匹配子代理事件逻辑体积及万分比；`blobs_attachments_bytes`、`blobs_inline_media_bytes`、`blobs_offloaded_text_bytes`、`blobs_ephemeral_bytes` 及其和 `blobs_total_bytes` 与 `blobs` 表分类统计严格一致；`eligible_archived_sessions`、`eligible_settled_subagents` 与 `already_compacted_items` 准确无误；且查询全程不触发任何写入事务或修改文件状态。

### TRNS-022 锚点、差异、用量及创建时间

- 用例级别：L5
- 操作步骤：在新库和逐版迁至 v7 的库写锚点、差异、用量。首次非空时间后改为空和其他值，回退保留该轮并冷启。
- 预期结果：页、恢复与锚点索引一致，差异和用量可读，既有时间锁定，旧空值未补造。

### TRNS-023 差异对象回退与账单

- 用例级别：L5
- 操作步骤：写入 0、1、2 轮委派、独占和跨根共享 df-/cm-/tz-，认领会话级附件。回退至 1，分别预置仅第 2 轮缺口与未知缺口，重写新一轮并查询存储账单。
- 预期结果：只保留第 0 轮及依然有效的引用和附件，独占垃圾释放，共享项仍读得到，差异计为持久占用。仅第 2 轮缺口可清，未知缺口跨新写入仍在。

### TRNS-024 旧计划升级与最新快照

- 用例级别：L5
- 操作步骤：从 v5 迁至 v7。同锚点同窗、跨窗 Replace 完成、再待办和清空，另锚点独立。以多字节和转义测试条数 64、标题和正文 512 B、标识 64 B、序列化 16 KiB 各上下及等值，低外置阈值下精简、回退后分页。
- 预期结果：每计划单条且完成态随最后快照回落，其他条目状态不受影响。各限额内保真，超限标记且 UTF-8 合法，整份不超 16 KiB。精简豁免，保留轮仍完整。

### TRNS-025 历史版本矩阵与拒启

- 用例级别：L5
- 操作步骤：对空库和 v1–6 样本逐一打开并冷重启，核查结构、索引、未完成标记、时间和原定序戳。用 v8 与更高版比对拒启前后文件摘要与目录清单。
- 预期结果：新库 WAL 和增量回收启用，历史单事务至 v7，保留可用字段和原戳，不以迁移时间填空。未来库零改动且不生成侧车。

### TRNS-026 旧目录就地升级

- 用例级别：L5
- 操作步骤：用更名前写入的 v6 测试目录及附件原位打开两次，按旧引用读回。
- 预期结果：仅原库升级 v7，无替代库，顺序、标识、正文和附件字节一致。

### TRNS-027 Diff 附件归属和回退事务

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-transcript-store --test superset_v5_and_revert`。先从临时附件接口抢占 `df-` 标识，再由宿主写入两轮带独占 Diff 附件、锚点的历史。以 `before_turn_index = 1` 回退，检查分页、引用表、文件和占用统计，并核对写入排空失败分支。
- 预期结果：抢占返回 `InvalidBlobId`。成功时新代际只保留第 0 轮事件、子代理索引和锚点，创建时间不变，水位和下一轮索引按前缀重置。保留附件登记为 `diff`、可读且计为非孤儿，裁剪轮独占文件和引用清除。排空失败不发布半完成的新代际。

### TRNS-028 两步更名各自的构建与隔离护栏

- 用例级别：L5
- 操作步骤：每步执行 `cargo metadata --locked --format-version 1`、`cargo build --locked --workspace` 和 `cargo test --locked -p auriga-node --test workspace_dependency_rules --test harness_governance_rules`。比较基准清单、锁文件、依赖图及扫描根实际命中的源码，核对当前文档命令和路径。
- 预期结果：七包数量不变，宿主消费对应新包，已迁移包无旧别名或重复版本。存储包工作区依赖仅 protocol、platform，下行包工作区传递依赖仅 platform，远程网关仅 protocol。双库隔离和驱动护栏覆盖新目录，不因空扫描误过。无新增依赖、客户端协议或 TypeScript 变动。

### TRNS-029 同根串行与满队列保序

- 用例级别：L5
- 操作步骤：先暂停控制库执行准入事务，检查驱动派发次数。提交准入并核实未确认关闭态后，单独暂停展示库 dirty 与起始水位登记。此时在根和两个子作用域交错追加 A、B，处理审批，记录普通提交返回、实时帧与裁决。用独立连接检查展示库。分别放行登记和注入登记失败，失败组继续输入与审批再重启。成功组对根同锚点替换 X 再追加 Y，同窗和跨窗各跑一次。停适配器消费填满普通槽，追加 Z，再投排空，另测控制预留耗尽。比对 Actor、两级队列、事务与分页序列。
- 预期结果：控制库准入提交前零派发。仅展示登记暂停时，解除屏障前普通调用已返回、主子实时输出已送达、审批已唯一生效，同根展示提交不得越过登记。展示登记失败显式反馈受影响的根、代际和缺口，实时运行与审批继续，重启后恢复水位与历史页均不得报完整。成功组根仅 XY 且保持 Replace，子各自 AB，沿用上游序号，委派侧表同事务。Z 立即拒收且下级无直投，控制按序执行或显式失败，队列和在途数不越界。

### TRNS-030 分级拒收与共享批次反馈（T5）

- 用例级别：L5
- 操作步骤：同守护 A、B 和干净 C。分别卡住适配器、卡住存储队列、两级接收后暂停提交并令 A/B 混合批次磁盘写入或 COMMIT 失败、杀死写线程。另填满通知通道与范围槽。每次在释放屏障前核对普通调用返回、继续实时输出和审批，记录 Release 提交延迟，排空前检查反馈。
- 预期结果：普通提交不等待下一级或磁盘，记录微秒分布并核对微秒级返回。首级拒收同步可见，次级拒收在适配器获知时可见，事务成功前无持久确认。失败或退出逐根报告阶段、代际与全部受影响序号，已确认和 C 不误报。通知满仍能读取失败状态，范围溢出转未知。审批唯一生效，健康路由继续。

### TRNS-031 排空、迟到确认与独立恢复

- 用例级别：L5
- 操作步骤：在最后一次接收和确认之间发排空。分别正常提交、拒收后登记缺口再写成功、已接收批失败、缺口标记失败、线程退出、关机超时后放行迟到确认、强杀宿主。重开核对 A 与已排空 B，再分别替换一库为旧备份、移走或损坏测试展示库。在展示清脏提交中失联及提交后控制库确认前分别中断，对照双库关闭凭据。
- 预期结果：屏障覆盖此前全部写入和缺口标记。全部确认才清 dirty，已登记拒收可正常关闭但页与水位重启仍报缺口。其余失败返回未完成范围，迟到确认不得清脏，崩溃残留触发保守换代，干净 B 保持原代及水位。恢复点不符不宣称完整，缺库或损坏返回不可用且控制面继续，无法修复时留副本告警。关闭凭据缺失或不匹配即未知。

### TRNS-032 回退缺口并集与四组重启对照

- 用例级别：L5
- 操作步骤：扩展 superset_v5_and_revert。写 0–3 轮含主子、委派、引用和锚点，每轮留成功事件，再分别制造仅 2、仅 1、1 和 2、位置未知四组缺失。互换内存和库内来源，第三组另测跨界单区间。回退至 2，在事务提交前后、立即分页及重启核对内存、表、恢复水位和页，再测提交失败。把子第 0 轮挂根第 2 轮、子第 3 轮挂根第 1 轮，并测试断链。
- 预期结果：提交前及回滚后无部分迁移或提前切代。成功仅留 0、1 的前缀、执行、委派和有效引用，水位等于保留最大序号，下一轮为 2。四组新代 has_write_gap 依次为假、真、真、真，跨界留交集，未知保留，各读面重启一致。子按委派根轮裁剪，断链归未知。

### TRNS-033 旧执行、原生回退与删除竞态

- 用例级别：L5
- 操作步骤：空闲有锚点时挂起原生回退，分别返回失败、超时、成功后排空失败、成功后库事务失败及成功。另试忙碌、无锚点和越权。成功复用第 2 轮，注入旧 runId、重复序号、无归属通知。删除中断后重启补清，重投旧帧。
- 预期结果：不满足前提不派发。先封旧执行并持久记意图，明确失败解封，结果不明或本地失败保留恢复依据，不假成功、不自动重发。提交后才切代并先发 StreamReset，新轮身份独立，迟到无写入，删除后无复活或隐藏版本。工作区不变，最小审批审计依旧。

### TRNS-034 执行记录与公开来源（T1、T6）

- 用例级别：L5
- 操作步骤：通过真实编解码送入根、子和孙委派，重复委派同一子身份。单轮两次请求、同命令两次调用各经历开始更新结束，含文本型工具、测试失败、构建、路径及差异、问答审批、公开 text 和 summary 同原生项及仅摘要、未知和未提供组。送未知扩展、9007199254740993、授权参数与合成敏感标记，重开对照实时帧、两库、历史和日志。
- 预期结果：逐作用域核对委派父锚点、任务成果，消息格式顺序和完成态，调用身份、类别目标、输入输出、状态、退出码、大小指纹、失败项统计、变更类型行数、选项回答裁决、模型强度及并发起止、首输出和等待时间。缺失不猜，公开块独立且异常损失明示。历史卡无裁决权。仅历史副本有预算裁剪，实时扩展与审批语义不变，需持久大整数十进制精确。未知仅白名单有界，用户正文不改，原帧、隐藏内容、凭据、提示模板、环境、授权秘密、心跳及草稿不入库，日志错误摘要无敏感标记、路径或正文。

### TRNS-035 跨批长文与损坏保护

- 用例级别：L5
- 操作步骤：在 64 KiB 前后各一字节及恰好边界拆批追加消息、推理、工具和差异，另测旧整块首次更新。跨会话重复 PNG Base64，混入伪 SVG 和魔数不符样本。对旧正文分别移走文件、损坏压缩流、超解压预算后读页并追加，比较原链和引用。
- 预期结果：合法图像单份原字节、两边独立持有，伪造内容不提取。长文仅行内预览，预算足还原，不足按引用分段拼回，替换仅回收无引用旧件。损坏显式读失败且邻项可读，追加无法还原时保留旧数据和引用并报缺口，不把预览覆盖为正文。列表与元数据读取解压计数为零。

### TRNS-036 引用撤销和回收重试

- 用例级别：L5
- 操作步骤：写共享差异、媒体和独占正文，分叉后分别回退和硬删。附件转正后改原文件，另仅发路径。模拟发布后事务失败、末引用删除文件失败、重启前同内容复用，分别重启。
- 预期结果：正式附件仍为发送原件，回退保留，不扫描路径。分叉各有边，删除一边不影响其他合法读取。硬删同步清记录、索引与边，末引用消失立即拒读，即使残件仍在。孤儿及失败项重启复核归零才删除，复用不误删，统计无虚假孤儿。

### TRNS-037 双库迁移失败与来源表达

- 用例级别：L5
- 操作步骤：独立备份控制 v7 和展示 v1–6 数据，用 SQLite 在线备份控制库。逐库在升级中注入失败再恢复备份重试，另试未来版本。登记样本组合未知、内部创建继承外部、外部已纳管和纯内部，交换驱动名、ID 和历史长度。
- 预期结果：失败单库回滚拒启并留备份，未来版只读拒启。成功控制 v8、展示 v7，各自单事务，无跨库依赖。创建与历史来源、首次纳管时间独立往返，未知仍空，旧缺口及推理来源未知，预览保留原损失。无导入、回填、分析入口。

### TRNS-039 时间线卡片按轮裁剪

- 用例级别：L5
- 操作步骤：同轮多次 Replace TurnUsage，另轮重复，和两份独立计划一起重启、回退、复用轮号。检查表、查询接口、页和冷态统计。
- 预期结果：每轮仅最新卡，随轮裁剪且不污染复用轮。无独立用量记录、统计接口或汇总留存。归档、断开、卸载和时间推进超过 90 天不淘汰有效历史。

### TRNS-040 逐段授权与安全句柄

- 用例级别：L5
- 操作步骤：本机旁路、远程签名 Range 和详情分别读两段。中间撤权、换代、过租约，替换节点、会话、子域、类别、属主或引用。试路径穿越、符号链接、Windows 重解析点、打开后换路径、保留前缀 cm-/df-/tz- 抢占、同名覆盖、内部压缩段直读。
- 预期结果：合法分段校验一致。每次先查权再查引用或租约，拒绝无权者且不泄露存在性。无效请求无内容、不覆盖原件，无目录直读和外部文件读取，合法路径只用已核验句柄。临时附件批量转正有一项无效则整体回滚，重复释放不误删。

### TSREF-005 受控进程与原生缓存保护（T1–T7）

- 用例级别：L5
- 操作步骤：使用真实宿主和可控 stdio 进程逐帧核对启动、建连、普通输入、仅改一项、恢复后下一轮。制造历史值与新握手冲突、仅摘要、仅支持 load、无恢复能力和超时。共享守护下注入拥塞与静默，取消 A 并观察 B。休眠后缺模型历史反复翻页、展开、读附件、压缩去重与授权清理。
- 预期结果：Codex 仅 app-server --stdio，ACP 仅约定入口与显式参数，无暗改环境。建连只含必要工作区和显式配置，turn/start、session/prompt 未改项 null 或省略。resume 优先，仅明确不支持且支持 load 才用后者，观测不回环。无模板、补采、摘要回灌、自动替代会话、重发或重跑。能力只认本次声明。静默提示不落两库，B 继续。历史与维护启动、握手、探测、恢复、退订、重载计数增量均零，空闲期限、热序、世代及能力缓存不变。

### TSREF-007 双节点真实宿主恢复闭环

- 用例级别：L6
- 操作步骤：两个真实隔离宿主用受控驱动，经本机与远程签名通道执行 Hello 和授权，使用真实协议客户端触发同名会话主子流、慢流退订补页、续订、回退、重启和撤权。另查未登记外部列表及预览，对比两库与文件。
- 预期结果：实际经过 ingress、Actor、两级队列、SQLite、旁路与客户端投影。主子与节点不串读，续订无重漏，缺口跨重启可见，撤权下一段拒绝。远程数据不落访问端，外部列表预览无新增登记、历史或对象，不触发接管。
