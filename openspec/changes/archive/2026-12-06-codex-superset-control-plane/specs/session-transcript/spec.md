## ADDED Requirements

### Requirement: `transcript.db` v5 架构无损迁移与回合锚点/Diff/Usage 持久化

`auriga-transcript` MUST 将展示快照库模式升级至 Schema v5（`CURRENT_TRANSCRIPT_SCHEMA_VERSION = 5`）：支持空库直接建 v5、从 v1/v2/v3/v4 在单一事务内无损平滑迁移至 v5，并对 `user_version > 5` 的未来数据库执行纯只读预检并零字节改写拒绝启动；v5 架构 MUST 新增 `session_turn_anchors` 表持久化 `(root_session_id, generation, turn_index, native_turn_id)` 映射（随 `delete_session_hard` 一并级联删除），并在 `transcript_events` 中增加 `file_diff_json` 与 `usage_json` 列以无损往返存储和分页查询结构化文件 Diff 元数据与 Token 缓存遥测。

#### Scenario: v5 建库、v1–v4 单事务无损迁移、高版本只读拒启与 Anchors/Diff/Usage 存取

- **WHEN** 分别在全新库、存量 v1/v2/v3/v4 库与手工预置 `user_version = 6` 的库上打开 `TranscriptStore`，并在新库写入回合锚点及携带 `file_diff` 与 `turn_usage` 的条目后执行只读轮次分页与冷启动恢复时
- **THEN** v1–v4 库 MUST 在单事务内无缝升级至 `user_version = 5` 且旧历史零丢失；`user_version = 6` 库 MUST 被拒绝开启且文件字节零变化；`query_turns_page` 与快照恢复 MUST 完整保留并还原 `turn_anchors`、`file_diff` 与 `turn_usage` 字段

### Requirement: 受管只读 `df-` Diff Blob 写入与原子 `revert_session_turns` 换代裁剪

`auriga-transcript` MUST 将 `df-` 纳入内部保留前缀（`is_reserved_internal_blob_id`）防客户端抢占，支持受管只读 Diff Blob 落盘与 `session_blob_refs` 绑定（`storage_kind = "diff"`）；同时提供原子性 `revert_session_turns` 方法：单 SQLite 事务内将活跃代际 `< before_turn_index` 的 `transcript_events`、`session_subagents` 与 `session_turn_anchors` 复制至 `new_generation`、重置水位与 `next_turn_index`，并清理不再被引用的裁剪轮次独占 Blob。

#### Scenario: 保留前缀防抢占、`df-` Blob 登记及 `revert_session_turns` 原子裁剪与独占垃圾回收

- **WHEN** 先对外部临时附件接口提交 `df-` 前缀抢占请求，随后由宿主写入携带 `df-` Blob 引用的第 0 轮与第 1 轮历史，再调用 `revert_session_turns` 回退至 `before_turn_index = 1` 并检验新代际分页、`session_turn_anchors` 及 Blob 文件清理结果（并测试包含 `storage_stats` 账单统计归属）时
- **THEN** 外部 `stage_ephemeral_blob` 对 `df-` 前缀的请求 MUST 被 `InvalidBlobId` 拒绝；回退后第 0 轮条目、锚点及其关联 `df-` Blob MUST 完整迁移至 `new_generation` 且可读，第 1 轮条目与仅第 1 轮独占的 Blob MUST 被精准移除归零，`storage_stats` MUST 将保留的 `df-` Blob 正确归入非孤儿占用统计
