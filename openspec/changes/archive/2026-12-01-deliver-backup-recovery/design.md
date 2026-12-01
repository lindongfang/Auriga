# Design

## Context

动机与用户确认要求见 [proposal.md](proposal.md)，行为规则见 `specs/backup-recovery/spec.md` 与 `openspec/specs/` 长期规格。本变更在保留核心控制面 `SCHEMA_VERSION = 17` 零结构变更的前提下，交付平台管理数据与原生数据的分组件一致性备份、隔离恢复校验与新目标显式启用闭环。

## Goals / Non-Goals

**Goals:**
- 核心平台配置与管理事实、原生数据分别建立一致性备份并校验各自完整性。
- 支持只到隔离新目标的恢复验证，确保旧请求代际、运行期单会话控制权、旧信任与未决审批不静默复活。
- 仅在显式授权启用隔离副本时生成全新节点身份与请求代际，并保留原节点正常重启去重与信任语义零退化。

**Non-Goals:**
- 将独立展示快照库（`transcript-cache.sqlite3` / `session-transcript-cache`）或实时内存缓存纳入平台备份，或从展示快照伪造恢复模型上下文；覆盖原位运行中的用户数据库、密钥或原生存储。
- 新增平台级 SQLite 表结构或修改既有 Schema 1..17 DDL 定义；为未证实在线一致性导出的 Codex/Pi 虚构私有原生备份路径。

## Decisions

### 1. 职责、双轨隔离与权威

平台备份只涵盖脱敏核心配置及控制面 SQLite（`node.sqlite3`，`SCHEMA_VERSION = 17`）中允许备份的管理事实，**显式排除物理隔离的展示快照库（`transcript-cache.sqlite3*`）、临时内容缓存、运行期内存控制状态（`SessionControlState`）、内存待发队列正文、节点身份私钥（`identity.key`）、锁文件（`.node.lock`）及 TLS 私钥文件内容**。原生会话、历史和模型上下文属于独立的原生组件，绝不因核心管理库备份成功或存在展示快照而声称原生上下文已备份。

### 2. 存储盘点与备份包契约（Schema 17 零变更）

#### 2.1 备份目录布局与 `manifest.json`（`manifest_version = 1`）

```text
<backup-dir>/
  manifest.json
  platform/
    config-snapshot.json
    node.sqlite3
  native/                     # 仅当显式提供 --native-spec 且通过静止/一致性守卫时存在
    <scope-dir>/...
```

`manifest.json` 冻结字段如下：

- `manifest_version`: `1`（固定版本号）
- `backup_id`: 22 字符 `EntityId`
- `created_at_ms`: `i64`
- `completion_state`: `"complete" | "incomplete" | "failed"`（仅全部声明组件导出并自检通过后原子替换写入 `"complete"`；中断或任何步骤失败均不产出 `"complete"`）
- `source_node`:
  - `node_id`: `String`
  - `control_plane_schema_version`: `17`
  - `acp_remote_version`: `String`
- `recovery_promise`:
  - `platform_management_included`: `bool`
  - `native_sessions_included`: `bool`
  - `transcript_cache_excluded`: `true`（常量守卫）
  - `ephemeral_control_state_excluded`: `true`（常量守卫）
  - `identity_private_key_excluded`: `true`（常量守卫）
  - `restores_chat_history_or_model_context`: `bool`（当前无已验证原生导出时或仅平台包时严格为 `false`）
- `components`:
  - `platform_config`: `{ status: "included", relative_path: "platform/config-snapshot.json", sha256: <hex64>, size_bytes: <u64> }`
  - `platform_management`: `{ status: "included", relative_path: "platform/node.sqlite3", schema_version: 17, sha256: <hex64>, size_bytes: <u64> }`
  - `native`:
    - 未包含时：`{ status: "not_included", reason: <string>, scopes: [] }`
    - 声明包含时：`{ status: "included", consistency_mode: "quiescent_snapshot" | "verified_export", scopes: [NativeScopeManifestEntry...] }`
      - 每个 `NativeScopeManifestEntry` 包含 `scope_id`、`source_kind`、`consistency_mode`、`quiescence_attested`、`relative_root`、`files: [{ relative_path, sha256, size_bytes }]`
- `exclusions`: 固定声明 `["transcript-cache.sqlite3", "identity.key", ".node.lock", "tls_key_content", "session_control_state", "in_memory_input_queue", "ephemeral_uploads"]`

`platform/config-snapshot.json` 仅保留脱敏配置：`canonical_origin`、`listen`、`transcript_cache`（`retention_days`、`max_bytes`）、`tls_cert_configured: true`、`tls_key_excluded: true`。

#### 2.2 一致性快照与两阶段原子落盘（在线 + 离线）

1. **输出目录守卫**：备份输出目录不得与源 `data_dir`、系统临时敏感路径或任何受管库互为父子/同路径，不得包含符号链接或 Windows reparse point；若非空且已存在内容则拒绝覆盖。
2. **两阶段写入**：先将 `completion_state = "incomplete"` 的 `manifest.json` 写入目标目录（任意阶段失败或中断均保留非 `"complete"` 标记或清理临时文件，校验/恢复端一律拒绝非 `"complete"` 清单）。
3. **控制面 SQLite 一致性快照**：
   - 在线路径（`.node.lock` 被运行中节点持有）：CLI 通过 owner-only Windows Named Pipe IPC 新增 `backup.snapshot` 请求（经 `LocalIpcAddress::verify_peer` 核对 owner SID），委托运行中节点内的 `Storage::consistent_snapshot_into` 执行 `VACUUM INTO ?`。
   - 离线路径（无节点运行）：CLI 获取 `DataDirectory::acquire` 独占锁，以只读打开或受控连接执行 `VACUUM INTO ?` 导出至 `<backup-dir>/platform/node.sqlite3`，严禁直接拷贝正在写入的 `.sqlite3`/`.wal`/`.shm` 文件。
   - **自检回验**：对导出的 `platform/node.sqlite3` 立即以只读连接校验 `PRAGMA integrity_check == 'ok'`、`PRAGMA foreign_key_check` 为空、`PRAGMA user_version == 17`、`schema::validate(&mut conn, 17)`、`node_meta.node_id` 一致性，并核实不含任何 `transcript_cache` 独有表（`transcript_sessions`/`transcript_records`/`transcript_turns`），再计算 SHA-256。
4. **原生组件一致性与静止守卫（`app/src/backup/native.rs`）**：
   - 默认不传入 `--native-spec` 时仅生成平台组件包，标明 `native.status = "not_included"` 与 `restores_chat_history_or_model_context = false`，不虚报支持 Codex/Pi 原生一致性备份。
   - 显式传入 `--native-spec <json>` 时强制检查：
     - 拒绝以 `transcript-cache.sqlite3*`、源 `data_dir` 内部文件或含 `transcript_sessions`/`transcript_records`/`transcript_turns` 表的 SQLite 文件作为原生来源；
     - 拒绝符号链接、Windows reparse point 及路径穿越；
     - 要求 `consistency_mode` 不得为 `"unsupported"`；当需要静止时要求 `quiescence_attested == true` 且若指定 `source_lock_dir` / 关联节点处于运行中（`.node.lock` 占用）则拒绝并标失败；
     - **双阶段防并发写入指纹校验**：复制前递归记录源目录全部文件清单（相对路径、长度、修改时间、SHA-256）→ 执行复制到 `native/<scope>/` → 复制后立即二次全量扫描源目录并比对文件列表、长度与 SHA-256，任何新增、删除或内容漂移立即判定为“无法排除外部并发写入”并标为失败（写 `completion_state = "failed"` 清单或返回错误，绝不产成 `"complete"` 清单）。

### 3. 隔离恢复校验与故障处理（`app/src/backup/restore.rs`）

1. **`restore verify --backup <dir> --target-dir <isolated-dir> [--json]`**：
   - 校验 `--target-dir` 必须不存在或为空目录，不得为符号链接/reparse point，不得与 `--backup` 目录或任何配置 `data_dir`（若提供参考）重合或互为父子路径。
   - 强制校验 `manifest.json` 的 `manifest_version == 1`、`completion_state == "complete"`、三大排除承诺常量为 `true`，且核查 `<backup-dir>` 中不存在 `identity.key`、`transcript-cache.sqlite3*` 等违禁文件。
   - 逐项核对 `platform_config` 与 `platform_management` 字节大小与 SHA-256 摘要，写入 `<target-dir>/node.sqlite3`（施以 owner-only ACL），执行 `PRAGMA integrity_check`、`PRAGMA foreign_key_check`、`PRAGMA user_version == 17`、`schema::validate(&mut conn, 17)` 及 `node_meta` 一致性校验。
   - **不生成 `identity.key`、不连接或读取真实原生存储目录、不恢复 `transcript-cache.sqlite3`、不启动外部 Harness 进程**；对该未启用目标目录直接启动节点会被 `identity::initialize` 以 `IdentityError::KeyMissing` 确定性拦截。
   - **按清单声明判定原生结果（SR-005）**：
     - 若 `manifest.components.native.status == "not_included"`：平台通过即判定 `overall_status = "platform_only_verified"`、`activatable = true`、`restores_chat_history_or_model_context = false`；管理表中的 `product_targets.native_id` 等原生引用保留为当前不可解析的历史元数据。
     - 若 `manifest.components.native.status == "included"`：逐 scope 逐文件校验存在性、路径安全、字节长度与 SHA-256，并恢复至 `<target-dir>/native-restored/<scope_id>/`。若任意声明 scope 缺失、文件缺失或摘要不符，保留 `platform_management` 校验分项状态同时强制标记 `native = "failed"`、`overall_status = "failed"`、`activatable = false`，命令返回非零退出码；**严禁删改清单降级为仅平台成功**。
   - 将结构化结果落盘至 `<target-dir>/restore-verification.json`。

### 4. 隔离副本显式授权启用与 Schema 17 状态收敛（`app/src/backup/activate.rs`）

1. **`restore activate --target-dir <isolated-dir> --confirm-new-identity [--json]`**：
   - 前置核验：必须显式传递 `--confirm-new-identity`；读取 `<target-dir>/restore-verification.json` 确认 `activatable == true`；确认 `<target-dir>/identity.key` 尚不存在；通过 `DataDirectory::acquire` 确认无活跃节点占用。
   - 生成全新 ECDSA P-256 `NodeIdentity`（绝不复制原节点密钥），使用 `SecretProtector` 加密至临时密钥文件后，在单 SQLite `BEGIN IMMEDIATE` 事务内执行 Schema 17 全量不复活收敛（提交后原子 rename 为 `<target-dir>/identity.key`，任何失败回滚事务并清理临时密钥）：

| 表名（Schema 17） | 启用转换动作 | 安全语义保证 |
|---|---|---|
| `node_meta` | 更新为新 `node_id` 与新 `public_key`（`schema_version = 17`, `key_file_ref = "identity.key"`） | 建立独立新节点身份；使旧 `node_launch_profiles.protected_payload`（绑定旧 `node_id` + `public_key`）自然 fail-closed |
| `product_control` | 替换 `request_epoch` 为全新随机 22 字符 `EntityId`，重置 `time_floor_ms = 0` | 建立独立新请求代际，旧备份时间水位不控制新输入 |
| `clients` | 将所有 `status = 'trusted'` 行置为 `status = 'revoked', auth_generation = auth_generation + 1, revoked_at = <now_secs>`（Unix 秒，与 `trust.rs` 一致） | 保留外键与历史审计；旧客户端信任 100% 不可自动接入新目标 |
| `node_state` | `revision = revision + 1` | 同步推进客户端状态修订号 |
| `node_request_registrations` / `node_request_operations` | 全部登记置 `retired = 1` 并写入 `node_retired_request_identities(namespace='input')`；`phase = 'applying'` 置 `phase = 'interrupted', resolved_at_ms = <now_ms>` | 保留只读历史记录；旧 `request_id` 永不再受理 |
| `product_commands` | `status IN ('accepted', 'dispatching')` 置 `status = 'expired', claim_id = NULL` | 未完结命令不可执行 |
| `product_approvals` / `product_deliveries` / `product_delivery_attempts` | `product_approvals.state = 'pending'` 置 `'invalid'`；无 `product_delivery_attempts` 的 `not_sent`/`claimed` 置 `state = 'suppressed', claim_id = NULL`；已有 `product_delivery_attempts` 引用的 `claimed` 同步将 `product_deliveries.state = 'unknown'` 与 `product_delivery_attempts.transport_state = 'unknown'` | 严格维护 `(approval_id, claim_id)` 外键与 CHECK，不复活旧审批 |
| `node_approval_requests` / `node_approval_commands` / `node_approval_invalidations` | 无决策且无失效记录的审批逐行生成独立 22 字符 `invalidation_id` 插入 `node_approval_invalidations(reason = 'node_restart')`；`node_approval_commands.state = 'registered'` 逐行生成独立 22 字符 `operation_id` 置 `state = 'rejected', rejection_reason = 'source_invalid', operation_id = <unique_id>, admitted_at_ms = <now_ms>` | 保留历史审批证据且不可再裁决或交付 |
| `node_session_delete_operations` | 全部置 `retired = 1` 并写入 `node_retired_request_identities(namespace='delete')`；`'accepted'`/`'coordinating'` → `'failed_before_dispatch'`，`'dispatching'` → `'dispatch_unknown'`（设 `completed_at_ms = <now_ms>`） | 旧删除请求不可重放，保留已知删除协调历史 |
| `node_native_release_operations` | `'registered'`/`'releasing'` → `'failed', error_code = 'release_unconfirmed', updated_at_ms = MAX(registered_at_ms, <now_ms>)`，并写入 `node_retired_request_identities(namespace='release')` | 未确认释放不可续行且满足单调时间约束 |
| `node_source_session_operations` | `operation_state = 'owned'` → `operation_state = 'interrupted', outcome = 'unknown', updated_at_ms = MAX(admitted_at_ms, <now_ms>), terminal_at_ms = MAX(admitted_at_ms, <now_ms>)` | 终止旧连接未决源操作 |
| `node_catalog_commands` | `state = 'registered'` → `state = 'rejected', intent_cipher = NULL, admission_auth_generation = register_auth_generation, result_kind = 'rejected', result_at_ms = <now_ms>` | 清除未提交加密意图，不可在启用后继续安装 |
| `node_native_source_instances` / `node_native_resource_bindings` / `node_native_dispatches` / `node_native_write_attempts` / `node_native_dispatch_slots` | 非 `closed` 实例置 `lifecycle = 'unknown'`；非 `released` 绑定置 `lifecycle = 'unknown'`；非 `closed` `node_native_dispatches` 置 `lifecycle = 'closed', close_reason = 'restart_zero', close_evidence_fingerprint = <sha256_32>, closed_at_ms = <now_ms>`（与清空 `node_native_dispatch_slots` 保持双向一致）；`armed` 写尝试置 `transport_state = 'unknown', transport_reason = 'restart', recorded_at_ms = <now_ms>`；清空 `node_native_dispatch_slots` | 运行时槽位与派发状态同步收敛归零，禁止恢复派发 |
| `security_audit` | 追加一条 `action = 'backup.restore.activated', outcome = 'activated', occurred_at = <now_secs>` 最小不含正文审计记录 | 记录显式启用事实 |

   - 事务末尾在当前连接执行 `crate::session_storage::schema::validate_connection(&mut conn, SCHEMA_VERSION)` 与 `PRAGMA main.foreign_key_check`，确保启用后的数据库严格通过节点启动校验。
   - **单会话控制权（`SessionControlState`）**：仅存于运行期内存（`SessionControlCoordinator::new()`），不在备份或启用副本中保存，节点启动后所有会话默认处于“未接管归零状态”。
   - **正常重启不回归**：原节点（未经过 `restore activate` 的原 `data_dir`）正常重启继续保留原 `node_id`、`request_epoch`、`time_floor_ms`、客户端信任与完整去重事实。

### 5. CLI 与 IPC 接口契约

- CLI 子命令（`app/src/main.rs`）：
  - `acp-remote --config <toml> backup create --output <dir> [--native-spec <json>] [--json]`
  - `acp-remote backup verify --backup <dir> [--json]`
  - `acp-remote restore verify --backup <dir> --target-dir <isolated-dir> [--json]`
  - `acp-remote restore activate --target-dir <isolated-dir> --confirm-new-identity [--json]`
- IPC 扩展（`app/src/ipc.rs`）：
  - 新增 `backup_snapshot { destination_path }` 请求与 `backup_snapshot_ack` 响应；服务端在校验 `LocalIpcAddress::verify_peer` 后校验目标父目录非符号链接/非 reparse point 且目标文件名合法，调用 `Storage::consistent_snapshot_into` 执行 `VACUUM INTO` 并返回 `node_id`、`schema_version` 与耗时/状态。

## Risks / Trade-offs

- **[各 Harness 原生一致性备份能力差异]** → 未提供或无法证明静止/导出条件时仅开放核心平台管理组件备份，绝不虚报全量备份。
- **[无密钥隔离恢复副本误启动风险]** → `restore verify` 不生成 `identity.key`，现有 `identity::initialize` 以 `IdentityError::KeyMissing` 阻塞启动；只有显式执行 `restore activate --confirm-new-identity` 后方可生成独立新身份与新请求代际。
- **[Schema 17 严格约束与外键密集性]** → `node.sqlite3` 全部为 `STRICT` 表及严格 `CHECK` 与外键；在单事务末尾强制跑 `schema::validate` 与 `PRAGMA foreign_key_check`，避免任何状态收敛破坏启动不变量。
- **[旧启动配置 `protected_payload` 绑定的节点身份变更]** → 启用新身份后旧 `node_launch_profiles.protected_payload` 自然失效 fail-closed（防止新目标静默启动外部工具），启用输出摘要明确提示操作者按需重新发布启动配置。

## Migration Plan

1. 本变更不升级 `SCHEMA_VERSION`（保持 `17`），不改变 `node.sqlite3` 或 `transcript-cache.sqlite3` 既有表结构与用户现有数据。
2. 全部备份生成、恢复验证与新目标启用验收均在隔离临时目录与隔离节点实例上执行，绝不触碰用户默认数据目录或原生存储。
