# Design

## Context

动机与用户确认要求见 [proposal.md](proposal.md)，行为规则见 `specs/session-data-lifecycle/spec.md` 与 `openspec/specs/` 长期规格。本变更基于基线 `4144a44f77e6c3bd82e1daf215b746d01e968bbb`（SQLite Schema `v16`、`transcript-cache` Schema `v2`、`SessionControlCoordinator` 及 Web Layer 0–3 分层）正式解冻进入实施。

## Goals / Non-Goals

**Goals:**
- 提供范围受控、符合单会话控制权保护、获明确授权且能力已验证的原生会话删除，确认删除后同步擦除目标展示快照并记录不含正文的最小审计。
- 分离回收无引用的平台自有缓存/临时上传、展示快照与满足收敛条件的过期核心管理元数据，且绝不破坏请求去重防线、客户端身份与撤销记录或原生数据。

**Non-Goals:**
- 提供会话隐藏/取消隐藏；以仅删本地展示快照或直接删除厂商私有磁盘文件替代标准原生删除接口；自动清理客户端身份、撤销记录或尚未收敛的管理事实。

## Decisions

### 1. 职责与权威

只提供原生删除，原生接口未验证支持或无法保证影响范围不扩大时禁用删除入口（绝不退化为仅清除展示快照伪装成删除）。外部工具直接删除的会话在显式同步重读后按原生事实呈现不存在，并同步淘汰对应本地展示快照。

### 2. ACP 原生删除三态能力与协议契约

- `app/src/adapters/acp/model.rs::Capabilities` 扩展 `delete: bool` 与 `delete_scope_guard: bool`：
  - V1 读取 `agentCapabilities.sessionCapabilities.delete` 对象是否存在；V2 读取 `capabilities.session.delete` 对象是否存在（**不得**因 `capabilities.session` 存在而默认 `delete = true`）。
  - `delete_scope_guard` 仅在握手 `delete` 对象显式声明固定范围防扩大保证（如 `scopeGuard: true` 或 `fixedScope: true`）时为 `true`。
- 运行时三态判定 `NativeDeleteCapability`：
  - `Unsupported`（`!delete`）：禁用删除入口，返回 `unsupported_capability`；
  - `UnverifiedScope`（`delete && !delete_scope_guard`）：拒绝派发原生删除并返回 `delete_scope_unverified`（诚实说明原生接口无法保证查询与删除之间范围不扩大；如实覆盖当前仅声明 `"delete": {}` 的真实 `codex-acp` / `pi-acp`）；
  - `VerifiedFixedScope`（`delete && delete_scope_guard`）：允许固定范围预览、授权复核、前置释放协调与 `session/delete` RPC 派发。
- `session/delete` 请求载荷包含 `sessionId`、规范排序去重后的 `targetSessionIds` 与 SHA-256 `scopeDigest`。
- `Response::RemoteError`（`app/src/adapters/acp/transport.rs` & `reader.rs`）扩展结构化字段 `code: i64`、`occupied: bool`、`scope_changed: bool`（识别 `-32043` 或 `data.scopeChanged == true`）与 `not_found: bool`（识别 `-32004`、`data.notFound == true` 或 `-32602` 配合明确 not-found `reason`/`message`，且 `occupied == true` 时 `not_found` 保持 `false`），同步透传至全部匹配路径。
- 显式同步与 `STC-008` 兼容契约：
  - 保留执行恢复失败（`on_resume_rejected`）与非显式同步常规 `RemoteError` 的现有行为（标记 `NativeUnrecoverable` 并保留只读展示快照，确保 `STC-008` 零回归）。
  - 当用户触发显式原生同步刷新（`view.open` / `view.open_source` 且 `reason == ExplicitRefresh`）时，即使本地命中未过期快照，`app/src/node/native_views.rs` 在该显式刷新分支也同步等待一次原生探测结果：若原生返回 `not_found == true`，向客户端返回 `native_session_not_found`，并立即调用 `purge_deleted_native_session` 擦除本地展示快照且封存失效全部离线/活跃内存共享视图。
  - Web 端 `workbench/shared-view-controller.ts` 在 `openSharedSessionView` 与 `openSharedSourceView` 捕获 `native_session_not_found` 时，立即调用 `this.disposeSharedViews()` 与 `this.clearSharedSourceViewSpec()`，清除页面上已挂载的旧视图与 stale 提示，不在界面上伪装原生会话仍可恢复。

### 3. 单会话控制权删除冻结、前置协调与状态流转

- `app/src/application/session_control.rs::RootControlRecord` 新增 `deleting_operation: Option<(EntityId, EntityId)>`，并提供原子临界区方法 `begin_delete_freeze`、`complete_delete_freeze`、`abort_delete_freeze`：
  - 若目标所属根主会话处于活跃加载或已有有效控制者：仅允许 `controller_client_id == Some(actor_id)` 且 `expectedControlEpoch` 匹配者进入删除冻结；其他客户端一律返回 `ControlError::NotControlled`（WSS 层复用全仓既有错误码 `session_not_controlled`），不停止运行中工作、不发起原生删除；客户端可通过 `session.delete.preview`（`ok: true` 结果中的 `control` 字段）、`session.control.inspect` 或 `session.control.changed` 获取当前控制者 7 字段 `SessionControlSnapshot`。
  - 若根主会话处于空闲未加载且无有效控制者（先执行 `expire_unloaded`）：允许受信客户端排他进入删除冻结；并发二次删除返回 `delete_in_progress`。
  - 删除冻结期间，同一根主会话上的 `takeover`、`claim_initial`、`claim_if_uncontrolled`、`authorize_controlled`、`verify_input_consume`、`verify_approval_decide` 均被拒绝。
- 删除协调严序：
  1. 受理登记（查重 + 核对墓碑与 `retired` 标记 → 同身份同摘要幂等返回原事实，同身份不同摘要拒为 `request_conflict`）；
  2. 冻结根主会话控制权；
  3. 刷新 `flush_source_tree_observations` 并复核固定目标集合与 `scope_digest`（若期间外部新增或变化子会话 → 置 `scope_changed_rejected`，解除控制权冻结，返回 `delete_scope_changed`，绝不按旧授权派发；若发起时即缺失原生级联目标或与最新已知范围摘要不匹配 → 返回 `delete_scope_changed`）；
  4. 通过活跃连接或按需建立/复用冷会话源连接握手，校验当前来源连接的 `NativeDeleteCapability == VerifiedFixedScope`（否则置 `failed_before_dispatch`、解除冻结并返回 `unsupported_capability` / `delete_scope_unverified`）；
  5. 停止/清理平台内存待发队列项、关联未完成上传与活跃文档读流；若目标或级联子目标存在活跃加载/运行任务/未决审批，执行 `release_installed_target` / `close_resource_controls` / `join_capacity_reads` / `capacity_closed`（无 `session/close` 时仅在独享整源下关闭源进程，共享连接绝不误杀兄弟）；若释放未确认或失败 → 置 `failed_before_dispatch`，解除冻结，保留资源责任，零原生删除调用；
  6. 若 Step 5 因独享 `!capabilities.close` 源关闭了原源进程，本步先重新建立受管源连接（并再次确认 `VerifiedFixedScope`）；在 SQLite 事务内可靠提交 `phase = 'dispatching'`（提交失败则零原生删除调用），随后发送 `session/delete`；
  7. 原生确认成功 → 立即落盘 `phase = 'native_confirmed'`、`snapshot_purge_state = 'pending'`，同步擦除根及确认级联子会话的展示快照（`TranscriptCacheCoordinator::purge_deleted_native_session`）并封存清理活跃 `AcpSourceViews`（`seal_target` + `clear_hybrid_preloaded`），随后调用 `complete_delete_freeze` 归零控制权并广播 `session.control.changed`，回写 `snapshot_purge_state = 'completed'`，再尽力写入 `node_session_delete_audit`（附加审计失败或快照延迟擦除局部故障分别标记 `audit_warning_code` / `snapshot_purge_state = 'failed_pending_retry'` 告警，绝不补发原生删除）；
  8. 若原生返回范围变化 → 记 `scope_changed_rejected` 并解除冻结；若超时/断连交付未知 → 记 `dispatch_unknown` 并返回 `delete_outcome_unknown`（不自动重发，不用清展示快照假装成功）。

### 4. SQLite Schema 16 → 17 契约（零改动 Schema 1..16）

`app/src/storage.rs::SCHEMA_VERSION = 17`，新增 `app/src/session_storage/data_lifecycle_schema.rs` 并在 `schema.rs` 同步纳入初始化、DDL 校验、外键校验与 `validate_empty_identity`（`current >= 17`）：
1. `node_session_delete_operations`：保存 `operation_id` (PK)、`actor_id`、`actor_auth_generation`、`request_id` (`UNIQUE(actor_id, actor_auth_generation, request_id)`)、`source_id`、`root_target_id`（**可为 `NULL`**，兼容未纳管来源删除）、`root_native_id`、`scope_targets_json`、`scope_digest`、`request_digest`、`phase IN ('accepted','coordinating','dispatching','native_confirmed','failed_before_dispatch','dispatch_unknown','scope_changed_rejected')`、`control_epoch_checked`、`native_outcome_code`、`snapshot_purge_state IN ('not_needed','pending','completed','failed_pending_retry')`、`audit_warning_code`、`accepted_at_ms`、`dispatched_at_ms`、`completed_at_ms`、`retired IN (0,1) DEFAULT 0`。
2. `node_session_delete_audit`：最小不含正文删除审计（`record_id` PK、`operation_id`、`actor_id`、`source_id`、`root_target_id`（可为 `NULL`）、`opaque_targets_json`、`scope_digest`、`request_digest`、`stage_outcome`、`recorded_at_ms`、`retain_until_ms`、`retention_hold IN (0,1)`，强制 `retain_until_ms - recorded_at_ms >= 2592000000`，索引 `node_session_delete_audit_expiry(retention_hold, retain_until_ms, record_id)`），纳入 `management_audit_budget` 三表联合 `AUDIT_LIMIT = 100_000` 配额管理（`prune_both` / 统一 `prune_all` 同步回收三表到期无 hold 行）。
3. `node_retired_request_identities`：紧凑不可回退旧登记身份墓碑表（`namespace IN ('input','delete','release','approval','catalog','source_session')`、`actor_id`、`actor_auth_generation`、`request_id`、`retired_at_ms`，主键 `(namespace, actor_id, actor_auth_generation, request_id)`）。

### 5. 自有缓存、临时上传与核心管理元数据分离清理契约

- **平台内存临时上传与文档流回收（`app/src/node/input_upload.rs`）**：为 `InputEntry` 与 `CatalogBufferSlot` 增加 `last_activity_at`；修正 `release_after_guard` 移除已释放键；新增 `reclaim_idle_uploads(max_idle)` 仅回收无活动读取引用（`uses == 0`）的平台临时上传与草稿，新增 `cancel_uploads_for_target` 联动销毁被删目标在途上传。
- **展示快照库隔离淘汰**：`TranscriptCacheStore` 继续独立执行默认 30 天滑动保留与 10 GiB 容量上限淘汰（保护活跃槽位与活跃读租约），绝不触碰 Harness 原生数据或共享原生附件，也绝不拿展示快照淘汰规则清理核心管理表。
- **核心管理元数据安全清理器（`app/src/session_storage/data_lifecycle_cleanup.rs`）**：
  - 修复 `request_registry::register_inner`（主键冲突与新建均拦截 `retired = 1` 及 `node_retired_request_identities`，返回 `RegistryError::Retired`）；
  - `prune_expired_audits(conn, now_ms)` 跨 `node_management_audit`、`node_approval_audit`、`node_session_delete_audit` 统一清理到期无 hold 行，满额无可清时返回 `audit_constrained = true`；
  - `prune_converged_metadata(conn, now_ms, retention_ms)` 在单个 `BEGIN IMMEDIATE` 事务内原子筛选已到期且所有工作/审批/未知交付/资源名额责任均已彻底收敛的已终结记录：严格遵循既有 `ON DELETE NO ACTION` 外键（仅当对应子表/审计引用已安全清理或不存在外键阻断时删重附表行，否则仅写入 `node_retired_request_identities` 墓碑并置 `retired = 1` 阻断旧身份重放），确保清理并发重放零受理窗口；**严格排除** `clients`、`node_meta`、`node_state`、`security_audit` 及任何仍在引用 `node_session_automatic_releases` 等启动校验不变量所需的根目标/容量锚点行；
  - `DataLifecycleMaintenance` 负责定期调度与显式补偿重试 `snapshot_purge_state = 'failed_pending_retry'`。

### 6. WSS 线缆、错误码与 Web 分层预算契约

- 新增 5 个闭集 WSS action（严格 `camelCase` 字段与 `DecimalU64`）：
  - `session.delete.preview`: `{ targetId }`（返回包含 `control: SessionControlSnapshot`、`capability`、`scopeTargets`、`scopeDigest` 等只读信息）
  - `session.delete.execute`: `{ requestId, targetId, scopeTargets: string[], scopeDigest, expectedControlEpoch?: "<u64>" }`
  - `session.delete.status`: `{ operationId?: Id128, requestId?: Id128, targetId?: Id128 }`
  - `session.delete.audit.list`: `{ targetId?: Id128, limit?: "1".."100", cursor?: string }`
  - `lifecycle.maintenance.run`: `{ scope: "all" | "metadata" | "uploads" | "transcript_cache" }`
- 新增 6 个闭集错误码（Rust 与 Web `protocol.ts` / `error-messages.ts` 严格同步；控制权拒绝继续复用全仓已有 `session_not_controlled`）：
  `delete_scope_unverified`、`delete_scope_changed`、`delete_in_progress`、`delete_outcome_unknown`、`native_session_not_found`、`audit_storage_constrained`。
- Web 分层与行预算（基于代码基准 `4144a44f77e6c3bd82e1daf215b746d01e968bbb`）：
  - **禁止修改**：`main.ts`（60/250）及 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护夹具文件；
  - **新增独立模块（均 `<= 650` 行、零 HTML 注入、单向依赖）**：Layer 1 `management/session-protocol/lifecycle.ts`（`session-protocol.ts` 仅 `+export `）、Layer 1 `management/session-delete-view.ts`、Layer 2 `workbench/session-delete-controller.ts`；
  - **严格总行数 `<= 650` 约束**：`workbench/shared-view-controller.ts` 通过紧凑清理冗余维持 `<= 650` 行（仅补 `native_session_not_found` 清空旧视图与 spec 分支）；`workbench/management-workbench.ts` 通过紧凑冗余并在 `openManagement`、`resetAllSessionState` 与 `showManagementDashboard` 挂载 `SessionDeleteController`，维持总行数 `<= 650` 行；`workbench/source-session-controller.ts` 零改动或 `<= 650` 行，全部由 `testing/probes/deliver-session-data-lifecycle/web-structure.py` 强制校验。

## Risks / Trade-offs

- [部分 Harness 无标准会话删除接口或未声明范围防扩大保证] → 诚实禁用删除按钮并说明协议能力限制（如当前实测仅声明 `"delete": {}` 无范围守卫的 `codex-acp` / `pi-acp`），不退化为隐藏或删本地文件，由受控 ACP peer 覆盖 `VerifiedFixedScope` 完整删除闭环。
- [元数据清理误删启动校验锚点或遗留旧请求重放窗口] → 在单个 `BEGIN IMMEDIATE` 事务内原子写入 `node_retired_request_identities` 墓碑与 `retired = 1`，保留 `clients`、`security_audit` 及被 `node_session_automatic_releases` 等外键引用的只读锚点，确保旧身份重试零重放且重启校验全绿。
- [Web 既有核心控制器接近 650 行红线] → 所有删除交互、固定范围确认与审计视图收口到新建模块，`management-workbench.ts` 仅增薄委托并通过结构守卫脚本锁定基线。

## Migration Plan

SQLite 通过 `SCHEMA_VERSION` `16 -> 17` 增量创建 `node_session_delete_operations`、`node_session_delete_audit` 与 `node_retired_request_identities`，零修改 Schema 1..16 已有表与索引，不删除或覆写既有用户数据、身份、撤销记录与原生数据；独立展示快照库继续沿用 Schema `v2` 并与控制面物理隔离。
