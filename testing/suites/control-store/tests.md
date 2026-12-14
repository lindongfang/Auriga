# control-store 长期验收套件

- 对应长期规格：openspec/specs/control-store/spec.md
- Stable IDs: CSTR-001, CSTR-002, CSTR-003, CSTR-004, CSTR-005, CSTR-006, CSTR-007, CSTR-008, CSTR-009, CSTR-010, IMB-015, IMB-017
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-04-m4-keyvault-trust-and-pairing/tests.md, openspec/changes/archive/2026-12-05-m5-remote-notifier-and-hpke/tests.md, openspec/changes/archive/2026-12-06-git-worktree-isolation/tests.md, openspec/changes/archive/2026-12-14-integrate-main-backend/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/control-store/spec.md | 控制面存储运行期独占打开与单写线程序列化 | 运行期独占锁定拒绝并发写入及有序停机释放 | CSTR-001 |
| openspec/specs/control-store/spec.md | 只前进版本化迁移与高版本降级保护 | 迁移前在线备份成功升级与失败原子回滚 | CSTR-002 |
| openspec/specs/control-store/spec.md | 只前进版本化迁移与高版本降级保护 | 高版本控制面数据库零触碰拒启 | CSTR-003 |
| openspec/specs/control-store/spec.md | 工作区与会话记录类型化端口及双轨存储装配 | 内存替身与真实 SQLite 实现语义一致及恢复降级适配 | CSTR-004 |
| openspec/specs/control-store/spec.md | 控制面数据库 v2 在线迁移、持久幂等表与审批审计端口 | v1 控制面库升级 v2 及持久幂等与审批审计存储一致性 | CSTR-005、CSTR-006 |
| openspec/specs/control-store/spec.md | 控制面数据库 v4 在线迁移、会话治理、节点身份与在线备份端口 | v3 控制面库升级 v4 及归档硬删除、原生检索、身份重置与在线备份端口一致性 | CSTR-007 |
| openspec/specs/control-store/spec.md | 信任账本持久化事务端口与内存替身一致性 | 信任账本增改查撤与身份轮转在内存与 SQLite 存储间语义一致 | CSTR-008 |
| openspec/specs/control-store/spec.md | 控制面数据库 v5 在线迁移、带签名推送目标表与级联清理端口 | v4 控制面库升级 v5 及推送绑定增删查、撤销级联与跨机轮转清空一致性 | CSTR-009 |
| openspec/specs/control-store/spec.md | 控制面数据库 v6 在线迁移与会话 Worktree 元数据端口 | v5 控制面库升级 v6、高版本拒启与双轨 Worktree 元数据一致性 | CSTR-010 |
| openspec/specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 静默期间改名及重放 | IMB-016 |
| openspec/specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 异参冲突与结果不可用 | IMB-015 |
| openspec/specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 扩展变更原子提交与恢复 | IMB-017 |
| openspec/specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 开发库迁移与节点身份隔离 | IMB-017 |
| openspec/specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 硬删除后的有限重放 | IMB-017 |
| openspec/specs/control-store/spec.md | 回执与原命令的语义一致性 | 合法结构中存在错配 | IMB-015 |

## Cases

### CSTR-001 运行期独占锁定拒绝并发写入及有序停机释放

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `SqliteControlStore`，提交若干工作区与会话创建记录并确认落盘；在 `SqliteControlStore` 保持运行打开期间，在独立连接（及独立子进程打开同一 `control.db`）上尝试执行写事务（如 `INSERT INTO workspaces ...`）并校验 `PRAGMA locking_mode`；随后调用 `SqliteControlStore::shutdown()` 执行有序停机（排空在途队列请求并 `join()` 专用 `auriga-control-writer` 写线程），停机返回后由新的 `SqliteControlStore` 实例重新打开同一 `control.db` 并查询先前写入的工作区与会话记录，结束后停机并清理临时目录。
- 预期结果：运行期间外部独立连接向同一 `control.db` 发起的任何写入尝试均被 SQLite `EXCLUSIVE` 独占锁立即拒绝报错（返回锁冲突错误 `SQLITE_BUSY` / 不可写），不影响既有数据；调用 `shutdown()` 后所有已受理请求完整落盘、写线程彻底退出并释放文件锁；新实例可立即重新独占打开且先前提交的全部数据完整持久可读。

### CSTR-002 迁移前在线备份成功升级与失败原子回滚

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录准备初始 `user_version = 1` 且已存有真实工作区与会话记录的 `control.db`：① 通过受控迁移注册表（`open_with_migrations`）注入合法增量迁移步骤（`v1 -> v2`，新增兼容列/测试表并更新结构版本至 `2`），执行打开并重复验证多轮迁移时的备份轮转上限（保留最近有界份数如 `5` 份）；检查同目录 `backups/` 下生成的在线备份文件是否可被独立 SQLite 只读打开且包含迁移前完整数据，并核验主库 `user_version == 2` 与原业务行完整；② 另取 `v1` 库注入含多条语句的失败迁移步骤（第 1 条实际建表 `CREATE TABLE test_v2_partial(id INTEGER)` 产生结构副作用，第 2 条触发约束错误或非法 SQL 失败），调用 `open_with_migrations` 并检查返回错误、主库精确内容与 `user_version`、`test_v2_partial` 是否被回滚清除以及备份文件留存，完成后清理临时目录。
- 预期结果：常规升级先通过 `rusqlite::backup::Backup` 生成独立完整可打开的在线备份副本（超限旧备份按时间有序轮转清理，总数不超上限），并在单个 `BEGIN IMMEDIATE` 事务内原子推进版本号至 `2`、保留全部既有数据；失败迁移触发全事务回滚，主库 `user_version` 仍为 `1`、`test_v2_partial` 表不存在且无任何半成品结构残缺，迁移前在线备份文件完整保留且明确返回 `ControlStoreInitError::MigrationFailed` 拒绝启动。

### CSTR-003 高版本控制面数据库零触碰拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录创建一个非空有效的 SQLite `control.db`（包含表数据），以独立连接将 `PRAGMA user_version` 置为高于当前程序支持版本的值（如 `99`）并关闭写连接（确保非 WAL 零辅助文件基准状态）；计算打开前该文件及目录快照的完整字节 SHA-256 哈希，随后调用 `SqliteControlStore::open` 尝试打开该文件，记录返回错误后再次计算原 `control.db` 文件的字节 SHA-256 哈希并列举所在目录文件，最后清理临时目录。
- 预期结果：`SqliteControlStore::open` 立即拒绝打开并返回 `ControlStoreInitError::IncompatibleNewerSchema`；拒启前后 `control.db` 的内容字节级 SHA-256 哈希完全一致（零字节改写、未切换为 WAL 或修改文件头页），且目录内未残留任何新创建的 `-wal`、`-shm` 或备份文件。

### CSTR-004 内存替身与真实 SQLite 实现语义一致及恢复降级适配

- 用例级别：L3/L4/L5
- 操作步骤：在隔离临时目录执行两项对照与适配验证：① 使用完全相同的一组领域调用序列同时驱动 `InMemoryControlStore` 与 `SqliteControlStore`（覆盖 `readiness()`、`register_workspace` 同一规范化物理路径幂等重注册、同 `workspace_id` 不同路径冲突校验以及传入空 `workspace_id` 或空 `canonical_path` 触发 `InvalidInput`、`get_workspace`、`list_workspaces`、`create_session`（含引用不存在工作区时的外键/引用校验失败）、`get_session`、`list_sessions(false/true)` 含归档过滤、`update_session_title` 更新及对不存在会话更新返回 `NotFound`），逐项比对返回值与 `ControlStoreError` 映射结果；② 构建 `HostSnapshotRecoveryAdapter` 分别绑定：正常排空干净的 `TranscriptStore`、存在 `has_write_gap` 或残留在 `active_dirty_sessions` 的 `TranscriptStore`、以及文件损坏/不可读/底层故障的快照库，调用 `SnapshotRecoverySource::recovery_state`，完成后停机并清理临时目录。
- 预期结果：`InMemoryControlStore` 与 `SqliteControlStore` 在所有正向持久结果、幂等行为、冲突拒绝与 `NotFound`/`InvalidInput`/`AlreadyExists` 错误类型上语义完全一致；`HostSnapshotRecoveryAdapter` 对健康库精确映射对应 `SnapshotWatermark` 与 `SessionDirtyState`，而在 `transcript.db` 损坏或读取故障时无阻塞、不 panic，保守降级返回 `SnapshotRecoveryState::unavailable()`（`watermark: None` 与 `SessionDirtyState::DirtyUnclosed`）。

### CSTR-005 控制面库 v1 在线备份升级 v2、失败回滚与高版本拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录使用显式 SQLite DDL 准备带有真实 `workspaces` 与 `sessions` 数据的真实 `v1`（`PRAGMA user_version = 1`）`control.db`：① 调用 `SqliteControlStore::open` 触发内置迁移升级至 `v2`，检查同目录 `backups/` 生成的在线备份副本是否可用独立只读 SQLite 打开且保留迁移前 `v1` 表结构与数据，核对升级后主库 `PRAGMA user_version`、`workspaces`/`sessions` 既有记录及新建 `command_idempotency`、`approval_audit` 表与唯一/复合索引；② 另取真实 `v1` 副本通过 `open_with_migrations` 注入含部分 DDL 副作用后失败的 `v2` 迁移步骤，验证回滚结果；③ 对空目录全新创建 `control.db` 调用 `SqliteControlStore::open` 核验初始 `user_version == 2`、4 张表均存在且 `backups/` 未生成多余初始备份；④ 将一个 `control.db` 的 `PRAGMA user_version` 设为 `99` 并关闭连接计算字节级 SHA-256，调用 `SqliteControlStore::open` 后再次计算 SHA-256 并检查目录辅助文件，最后关闭所有存储并清理临时目录。
- 预期结果：① 在线备份文件完整可独立读取，主库在单事务内原子升级至 `user_version == 2`，原有工作区与会话记录零丢失且 `command_idempotency`、`approval_audit` 结构与索引完整；② 失败迁移整体回滚，主库 `user_version` 维持 `1`、无半成品表残留且保留备份文件，明确返回 `ControlStoreInitError::MigrationFailed`；③ 全新空库直接初始化至 `v2` 全部 4 张表且无多余备份；④ 高版本库返回 `ControlStoreInitError::IncompatibleNewerSchema` 且文件字节级 SHA-256 零改写、无残留 `-wal`/`-shm` 或多余备份。

### CSTR-006 持久幂等窗口裁剪与审批最小审计在内存替身与 SQLite 间的一致性

- 用例级别：L3/L4/L5
- 操作步骤：在隔离临时目录同时实例化 `InMemoryControlStore` 与 `SqliteControlStore`（v2），以相同操作序列与受控逻辑时钟 `now_ms` 驱动两者：① 写入一条 `(client_id, request_id, fingerprint_a, outcome_a, t0)` 持久幂等记录，依次在窗口内校验同键同参重放、同键不同 `fingerprint_b` 冲突，以及将时钟推进超过 24 小时窗口（及构造单 `client_id` 写入超过 512 条记录）后校验窗口静默淘汰行为；② 调用 `record_approval_audit` 写入带 `(session_id, approval_id, decision, selected_option_id, source_channel, source_actor, decided_at_ms)` 的最小审计记录并查询核对字段，随后以相同 `(session_id, approval_id)` 再次调用 `record_approval_audit` 触发唯一约束碰撞，最后停机清理临时目录。
- 预期结果：`InMemoryControlStore` 与 `SqliteControlStore` 的 `readiness().schema_version` 均等于 `2`，在同键同参重放一致返回 `outcome_a`、同键异参返回冲突错、超 24 小时或超 512 条旧记录被静默淘汰允许重新执行，以及首次审批审计落盘后同 `(session_id, approval_id)` 重复写入确定性拒绝冲突等方面语义完全一致。

### CSTR-007 `control.db` v3→v4 在线迁移、治理端口双轨一致性与在线一致性备份导出

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录同时覆盖 SQLite v4 迁移安全与双轨存储语义一致性：① **v3→v4 迁移、回滚与高版本拒启**：用显式 SQLite DDL 构造带真实 `workspaces`、`sessions`、`command_idempotency` 与 `approval_audit` 数据的 `v3`（`PRAGMA user_version = 3`）`control.db`，调用 `SqliteControlStore::open` 升级至 `v4`，核对同目录 `backups/` 生成的在线备份独立可读性、主库 `user_version == 4`、原有业务行与审计记录零丢失，以及 `node_identity`、`paired_devices` 表和部分唯一索引 `idx_sessions_ws_harness_native` 完整性；另取 `v3` 副本通过 `open_with_migrations` 注入含部分 DDL 后失败的迁移验证原子回滚保 `v3`，再将 `user_version` 设为 `99` 计算打开前后字节级 SHA-256 验证零改写拒启；② **双轨一致性对照**：使用完全相同的调用序列同时驱动 `InMemoryControlStore` 与 `SqliteControlStore`（v4），覆盖 `set_session_archived` 切换与 `list_sessions(false/true)` 筛选、对不存在会话归档返回 `NotFound`、按 `(workspace_id, harness_id, native_session_id)` 检索及同工作区同原生标识重复插入冲突、调用 `delete_session_hard` 删除 `sessions` 记录后核对 `approval_audit` 保留及重复硬删除一致语义、以及 `node_identity` 初始化与跨机旋转生成新 `node_id` 并清空 `paired_devices`；③ **在线一致性备份导出**：在 `SqliteControlStore` 独占运行写锁期间调用 `backup_online_to_path`，以独立只读连接打开导出文件运行 `PRAGMA integrity_check` 与 `PRAGMA user_version` 并核对 `ControlBackupMetadata` 的 SHA-256 及内容不含 `transcript.db` 数据，最后关闭写线程并清理临时目录。
- 预期结果：① `v3` 库自动先备份后单事务无损升至 `v4`，失败迁移完整回滚保 `v3`，`user_version = 99` 高版本库返回 `IncompatibleNewerSchema` 且字节级 SHA-256 零变动；② `InMemoryControlStore` 与 `SqliteControlStore` 在归档过滤、原生会话部分唯一索引碰撞、硬删除清除 `sessions` 同时完整保留 `approval_audit`、以及跨机重设 `node_id` 清空 `paired_devices` 等行为上 100% 语义一致；③ `backup_online_to_path` 在运行期独占锁下安全导出完整一致的 `control.db` 副本（`PRAGMA integrity_check == "ok"`、`user_version == 4`、SHA-256 精确匹配且不含展示快照数据），原库读写与锁状态零损坏。

### CSTR-008 信任账本增改查撤与身份轮转在 `InMemoryControlStore` 与 `SqliteControlStore` 间事务一致性

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录同时实例化 `InMemoryControlStore` 与 `SqliteControlStore`（`v4`），使用完全一致的事务调用序列及并发线程驱动两者对比语义：① **首次配对与同事务签名回调**：调用 `approve_or_repair_device_record` 登记 `dev-1`（`role = "client"`，回调 `sign_fn(gen)` 根据传回的 `gen` 生成绑定 `gen` 的签名串），检查返回记录 `auth_generation == 1`、`revoked == false` 及 `record_signature`；② **重配对递增与复位**：再次对 `dev-1` 调用 `approve_or_repair_device_record`（变更 `role` 或 `public_key_b64`），并在撤销后再重配对，核对每次传给 `sign_fn` 的代际与返回 `auth_generation` 严格单调递增且 `revoked` 复位为 `false`；③ **列表完整读取**：调用 `list_paired_device_records` 核对返回记录与原始 `record_signature`、`push_target_id` 完全保真；④ **首次撤销与重复撤销**：对有效 `dev-1` 调用 `revoke_paired_device_record` 返回 `Some(updated)`（`revoked == true` 且 `auth_generation` 再 `+1` 附带新代际签名），再对已撤销 `dev-1` 及不存在的 `dev-missing` 重复调用 `revoke_paired_device_record`；⑤ **异常回滚与无效输入**：传入空 `device_id`/空 `public_key_b64` 或在 `sign_fn` 中返回 `Err(...)`，检查数据库原有状态与 `auth_generation` 是否零变更；⑥ **多线程并发防 TOCTOU**：开启多线程并发向同一 `dev-concurrent` 混合调用 `approve_or_repair_device_record` 与 `revoke_paired_device_record`（各自校验传入 `sign_fn` 的 `gen` 与最终落库签名一致）；⑦ **跨机身份轮转**：调用 `rotate_node_identity_and_clear_paired_devices`，检查 `paired_devices` 与 `node_identity` 状态，停机清理临时目录。
- 预期结果：① `InMemoryControlStore` 与 `SqliteControlStore` 在首次建档（`gen = 1`）、重配对递增与撤销复位、完整签名存取、首次撤销推进代际、重复/缺失撤销返回 `Ok(None)` 不再推进代际、非法输入或 `sign_fn` 失败时整笔回滚零污染、以及身份轮转后 `paired_devices` 彻底清空等全部返回值与库状态上 `100%` 语义一致；② 多线程并发更新下无死锁、无代际跳空错位或 `record_signature` 与最终 `auth_generation` 不匹配的竞态。

### CSTR-009 `control.db` v4→v5 在线备份单事务迁移、`push_targets` 签名表约束与双轨级联清理一致性

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录同时测试 `SqliteControlStore` 迁移路径及 `InMemoryControlStore` 与 `SqliteControlStore` 双轨端口一致性，测试结束时关闭写线程并清理所有临时目录：① **v4→v5 在线备份迁移、失败回滚与高版本拒启**：用显式 SQLite DDL 构造带真实 `workspaces`、`sessions`、`command_idempotency`、`approval_audit`、`node_identity` 与 `paired_devices`（含 `client` 及带 `v4` 占位 `push_target_id` 的 `notifier` 记录）的 `v4`（`PRAGMA user_version = 4`）`control.db`，调用 `SqliteControlStore::open` 升级至 `v5`，检查同目录 `backups/` 生成的在线备份独立只读可读性、主库 `PRAGMA user_version == 5`、既有 `v4` 数据与 `paired_devices` 完整保留、以及 `push_targets` 表（`client_device_id` 主键、`push_target_id` 唯一约束、索引 `idx_push_targets_notifier`）完整性；另取 `v4` 副本经 `open_with_migrations` 注入含建表 DDL 副作用后失败的 `v5` 迁移脚本验证原子回滚保 `v4`；另将非空 `control.db` 的 `PRAGMA user_version` 置为 `99`（及用低版本校验逻辑打开高于自身版本的库），计算打开前后完整字节 SHA-256 哈希验证零触碰拒启；再对空目录全新初始化验证直接建至 `user_version == 5` 含 `push_targets` 且无多余初始备份；② **双轨 `push_targets` CRUD、唯一约束与事务内设备校验**：用完全相同操作序列驱动 `InMemoryControlStore` 与 `SqliteControlStore`（v5）：写入绑定记录、同一 `client_device_id` 覆盖更新新 `push_target_id` 与新公钥（确认旧 `push_target_id` 释放可再分配）、跨客户端故意写入相同 `push_target_id` 触发唯一约束冲突、尝试向已撤销/不存在/代际不匹配的客户端或非 `notifier` 目标写入 `push_targets` 验证事务内拒收、调用读取全部带签名记录接口核对 `record_signature` 原样保真、按 `client_device_id` 删除（覆盖存在与不存在返回不同语义）以及传入空白字段的 `InvalidInput` 拒绝；③ **同事务级联擦除（含双向跨角色重配对）与跨机身份轮转清空**：在双轨存储中登记 `client-1`→`notifier-1`、`client-2`→`notifier-1`、`client-3`→`notifier-2` 及 `client-4`→`notifier-1`，先后执行重配对 `client-2`（推进 `auth_generation`）、撤销 `client-1`、将原已绑定推送目标的 `client-4` 跨角色重配对切换为 `notifier` 角色（验证其原 `client_device_id = 'client-4'` 行同事务擦除且后续启动零误报篡改）、将 `notifier-2` 跨角色重配对切换为 `client` 角色（确认原绑定 `client-3`→`notifier-2` 同事务擦除）、撤销 `notifier-1` 及 `rotate_node_identity_and_clear_paired_devices`，逐项核查两套存储的结果及 `push_targets` / `paired_devices` 行集合一致性。
- 预期结果：① `v4` 库先通过 `rusqlite::backup::Backup` 生成独立完整可读备份再单事务原子升至 `v5`，原有全部业务行与 `paired_devices` 零丢失；失败迁移完整回滚保 `v4` 且返回 `MigrationFailed`；高版本库返回 `IncompatibleNewerSchema` 且字节级 SHA-256 零改写、无残留 `-wal`/`-shm`；② `InMemoryControlStore` 与 `SqliteControlStore` 在写入覆盖、`push_target_id` 唯一约束冲突拒绝、事务内客户端/中继状态校验拒收、带签名全量读取、按客户端删除与空白输入校验上 `100%` 语义一致；③ 重配对或撤销客户端（含 `client -> notifier` 跨角色重配对，且重启校验 `tampered_record_count == 0`）仅同事务擦除对应客户端的 `push_targets` 行、撤销中继或将中继跨角色重配对为非 `notifier` 同事务级联擦除全部指向该中继的 `push_targets` 行（无关绑定完整保留）、跨机身份轮转同事务将 `paired_devices` 与 `push_targets` 同步彻底清零至 `0` 行，两套存储行为 `100%` 一致。

### CSTR-010 `control.db` `v5 -> v6` 在线备份单事务迁移、高版本零触碰拒启与双轨 Worktree 元数据一致性

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录中执行 `cargo test -p auriga-node --locked` 与 `cargo test -p auriga-node control_store --locked` 覆盖以下四组核查：① **`v5 -> v6` 在线备份与无损单事务升级**：使用显式 SQLite DDL 构造带有真实 `workspaces`、`sessions`、`command_idempotency`、`approval_audit`、`node_identity`、`paired_devices` 与 `push_targets` 业务数据的 `v5`（`PRAGMA user_version = 5`）`control.db`，关闭写连接后调用 `SqliteControlStore::open` 触发内置迁移至 `v6`（`CURRENT_CONTROL_SCHEMA_VERSION == 6`），核对 `backups/` 下在线备份副本可用独立只读 SQLite 打开且保留迁移前 `v5` 结构与数据、升级后主库 `PRAGMA user_version == 6`、`sessions` 新增 `git_branch` / `is_worktree` / `worktree_path` / `worktree_cleaned` 四列，以及既有 `v5` 会话记录全部保留且默认回填 `git_branch = NULL`、`is_worktree = 0`、`worktree_path = NULL`、`worktree_cleaned = 0`；另在空目录初始化全新 `control.db` 校验直接建成 `v6` 且无多余初始备份；② **失败迁移原子回滚与高版本零字节触碰拒启**：另取 `v5` 副本通过 `open_with_migrations` 注入含至少一条产生 DDL 副作用（如新增列或创建临时表）后第 2 条触发约束错误/语法错误的 `v6` 迁移步骤验证整体回滚；另分别将非空有效 `control.db` 的 `PRAGMA user_version` 设为 `7`（紧邻高版本）与 `99`（确保闭合写连接且无 `-wal`/`-shm`），计算打开前后整库完整字节级 SHA-256 哈希并列举所在目录文件；③ **双轨（`InMemoryControlStore` vs `SqliteControlStore`）Worktree 元数据一致性**：用完全相同的操作序列先后驱动 `InMemoryControlStore` 与 `SqliteControlStore`（v6）：创建普通非 Worktree 会话（`is_worktree = false`）与受管 Worktree 会话（含 `git_branch = Some("feat/wt-1")`、`is_worktree = true`、`worktree_path = Some("worktrees/abcd/feat_wt-1-12345678")`、`worktree_cleaned = false`），分别验证 `get_session`、`list_sessions(false/true)`、`get_session_by_native` 与 `mark_session_worktree_cleaned`（含标记为 `true`、`false` 切换，以及传入不存在 `session_id` 时返回 `ControlStoreError::NotFound`）；随后重启 `SqliteControlStore` 重新读取验证跨重启持久化保真；④ **脱敏边界检查**：构造带哨兵敏感字符串（如 `SENTINEL_SECRET_TITLE`、`/secret/abs/path_SENTINEL`）的 `SessionRecord`、`WorktreeCreateRequest`、`WorktreePrepared` 与 `SessionSummary`，逐一校验 `format!("{:?}", ...)` 输出与持久化结果是否严格隐藏敏感路径与标题原文，完成后关闭存储并清理临时目录。
- 预期结果：① `v5` 控制面库先生成独立可读的在线备份副本再单事务升级至 `user_version == 6`，原有业务记录及推送绑定表零丢失，旧版会话精确回填 `is_worktree = false`、`worktree_cleaned = false`；② 失败迁移整体回滚，主库 `user_version` 保持 `5`、半成品列/表不存在、备份完好且明确返回 `ControlStoreInitError::MigrationFailed`；`v7` 与 `v99` 高版本数据库均被立即拒启返回 `ControlStoreInitError::IncompatibleNewerSchema`，拒启前后 `control.db` 字节级 SHA-256 `100%` 一致且无新增 `-wal`、`-shm` 或备份文件；③ `InMemoryControlStore` 与 `SqliteControlStore` 在 Worktree 元数据落盘、列表/原生索引回读、`mark_session_worktree_cleaned` 状态更新及 `NotFound` 错误映射上语义 `100%` 一致，且跨进程重启无损保留；④ `SessionRecord`、`WorktreeCreateRequest`、`WorktreePrepared` 与 `SessionSummary` 的 `Debug` 实现严格隐藏物理工作区路径、脱敏展示路径及会话标题原文（均不包含哨兵明文）。

### IMB-015 持久与瞬态键隔离

- 用例级别：L5
- 操作步骤：两个方向复用同键异参，保持控制库写锁发独立瞬态请求。并发同参、换客户端、撤权、重启、到期和超容量后重试。分别植入损坏、未知版本、仅去重、重配失联、类别错、目标错、空标识及组合不可能的回执。
- 预期结果：授权先于重放，跨窗口有效键异参返回 InvalidRequest，同参异常返回 ReceiptUnavailable，无原结果泄露或再派发。持久键重启有效，瞬态仅内存不等写锁，淘汰窗口独立，其他客户端不冲突。

### IMB-017 控制库迁移与扩展事务

- 用例级别：L5
- 操作步骤：对隔离旧库、无法转换和过新库核对备份、索引与字节。同身份、跨机及丢密钥恢复，两个节点用同键。扩展授权提交时注入回执写失败，重放后恢复备份。审批后硬删除并重试创建和分叉，再推动时钟与容量。
- 预期结果：先备份再原子迁移，失败回滚拒启，过新不改。原库及备份保留，同身份保留普通有效回执，轮换副本清旧键，节点隔离。授权及事务计数回执同成败，重放不恢复旧权，恢复清扩展授权、积压及其回执而发布去重独立。硬删留最小审计及限期精简确认，不重建或影响关联会话，到期或超量淘汰。
