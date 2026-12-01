# 会话数据生命周期管理（Native Session Deletion & Owned Cache Cleanup）

本模块实现严格受控的 ACP 原生会话删除、外删显式同步、平台自有缓存/临时上传隔离回收、最小不含正文审计以及基于墓碑的安全元数据清理。

## 1. SQLite Schema 17（严格增量迁移）

- `app/src/storage.rs` 将 `SCHEMA_VERSION` 推进至 `17`，严禁改动 Schema 1..16 已有表或历史行。
- `app/src/session_storage/data_lifecycle_schema.rs` 增量创建 3 张 `STRICT` 表与 1 个索引：
  - `node_session_delete_operations`：记录单次删除操作生命周期（`accepted` → `coordinating` → `dispatching` → `native_confirmed` / `failed_before_dispatch` / `dispatch_unknown` / `scope_changed_rejected`）、控制权核验纪元、作用域摘要与展示快照擦除状态（`snapshot_purge_state`）。
  - `node_session_delete_audit` & 索引 `node_session_delete_audit_expiry`：仅保存操作摘要、opaque target 哈希、阶段结果与 `retain_until_ms - recorded_at_ms >= 2592000000`（≥30 天硬保留约束），禁止记录提示词或会话正文。
  - `node_retired_request_identities`：保存已收敛清理请求 `(namespace, actor_id, actor_auth_generation, request_id)` 墓碑，防止清理后旧请求重放。

## 2. ACP 协议三态能力与单会话控制冻结

- **能力解析（`app/src/adapters/acp/model.rs` & `strategy.rs`）**：
  - `NativeDeleteCapability` 仅在来源显式声明 `delete == true && delete_scope_guard == true`（`scopeGuard: true` 或 `fixedScope: true`）时判定为 `VerifiedFixedScope`。
  - 声明 `"delete": {}` 但缺少守卫时为 `UnverifiedScope`（拒绝执行，返回 `delete_scope_unverified`）；未声明时为 `Unsupported`（返回 `unsupported_capability`）。平台绝不提供任何会话隐藏或伪删除。
- **结构化错误透传（`app/src/adapters/acp/transport.rs`, `transport/reader.rs`）**：
  - `Response::RemoteError` 保留 `scope_changed`（`-32043` / `data.scopeChanged`）与 `not_found`（`-32004` / `data.notFound` / explicit `-32602`），且严格遵守 `occupied == true` 时 `not_found == false` 互斥保护。
- **控制权删除冻结（`app/src/application/session_control.rs`）**：
  - `begin_delete_freeze` 校验根主会话控制权及 `expectedControlEpoch`（不一致返回 `session_not_controlled`），仅在无主空闲未加载会话上允许排他进入冻结；冻结期间拦截竞争 `takeover`、`claim_*`、`verify_input_consume`、`verify_approval_decide`；确认后通过 `complete_delete_freeze` 归零控制权，未发前或未知终止通过 `abort_delete_freeze` 解除冻结。

## 3. 核心协调、快照擦除与不重试语义

- **协调器与门面**：`app/src/application/delete_session.rs`（`SessionDeleteService`）与 `app/src/node/delete_session.rs`（`NodeDeletePort` / `NodeSessionDeleteService`）。
- **固定范围授权与前置协调**：
  1. `session.delete.preview` 计算当前确认会话树 `[root, ...children]` 与 `scopeDigest`，透出 `control` 快照及三态能力状态。
  2. `session.delete.execute` 校验 `VerifiedFixedScope` 能力并重算确认子树与摘要；范围变动立即标为 `scope_changed_rejected` 并拒为 `delete_scope_changed`。
  3. 取消目标 `input_upload`，通过 `NativeRuntimeHandle::prepare_release_for_delete` 释放运行中实例与容量槽位（shared `!capabilities.close` 且有兄弟会话时返回 `failed_before_dispatch`，绝不误杀兄弟会话）。
  4. 先持久化 `phase = 'dispatching'` 屏障再发送 `session/delete`。确认后同步调用 `AcpSourceViews::seal_target`（含清除 `hybrid_preloaded`）与 `TranscriptCacheStore::purge_deleted_native_session`（`PRAGMA secure_delete = ON` + `PRAGMA wal_checkpoint(TRUNCATE)`）；派发超时或断连标记为 `dispatch_unknown` 并返回 `delete_outcome_unknown`，永不自动重发。
- **外部删除显式同步（`app/src/node/native_views.rs`）**：
  - 仅在 `ReadReason::ExplicitRefresh` 遇到 `ViewError::NativeSessionNotFound` 时同步擦除本地快照并向上返回 `native_session_not_found`，完整保留一般故障及非显式路径的 `NativeUnrecoverable` 只读降级。

## 4. 隔离缓存淘汰、空闲上传回收与安全清理

- **平台自有缓存/上传回收**：`NodeInputUploads::reclaim_idle_uploads` 借助 `PreparedPrompt::active_uses` 保护正在消费中的上传，仅回收超期空闲上传并在 `release_after_guard` / `catalog_release` 中清理内存表项；`TranscriptCacheStore::enforce_retention_and_budget` 按 30 天 / 10 GiB 淘汰展示快照，绝不触碰外部原生会话文件。
- **审计限额与元数据清理**：`app/src/session_storage/{management_audit_budget.rs,data_lifecycle_cleanup.rs}` 实施 30 天硬保留与总预算清理（超限仅返回 `audit_storage_constrained` 告警不阻断删会话）；`prune_converged_metadata` 将已收敛记录写入墓碑并永久保护 `clients`、`node_meta`、`node_state`、`security_audit`、`node_session_automatic_releases` 及未释放/未知状态行。
- **后台维护与 WSS 命令**：`NodeSessionDeleteService` 运行 6 小时后台周期维护；`app/src/management_ws/session_commands.rs` 接入闭集 5 个 action（`session.delete.preview`、`session.delete.execute`、`session.delete.status`、`session.delete.audit.list`、`lifecycle.maintenance.run`）。
