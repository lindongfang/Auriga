# Native Session Import Implementation

本文件说明外部原生会话显式纳管（`session.import`）的当前实现边界、Schema 16 存储约束与运行时恢复/回滚状态机；产品规则与验收标准见 [spec.md](../../openspec/changes/deliver-native-session-import/specs/native-session-import/spec.md)。

## 1. 模块分层与职责边界

- **Domain (`app/src/domain/native_dispatch.rs`)**:
  - 新增 `NativeSourceCapabilities`（`standard_replay` / `resume` / `list` / `close` / `occupancy_detection`）与 `DispatchError::{ExternalSessionOccupied, ImportCleanupUnconfirmed}`。
- **ACP Adapter (`app/src/adapters/acp/`)**:
  - `strategy.rs`、`transport.rs` 与 `transport/reader.rs` 识别结构化外部占用（JSON-RPC `-32042` 或 `error.data.occupied == true` 或 `error.data.reason ∈ {"session_occupied","external_session_occupied","session_locked","busy_external"}`）及能力声明（含 V1 `loadSession` 与 `occupancyDetection`），绝不依据自然语言模糊匹配。
  - `load_for_execution` 在 V2 上发送 `session/resume`（不带 `replayFrom`），在仅声明 `loadSession` 的 V1 来源上通过 `session/load` 完成执行期加载。
  - 只读重放或 `load_resource` 收到 `occupied == true` 时跳过 `on_resume_rejected` / `remote_missing`，避免将受锁会话误标为永久 `native_unrecoverable`。
- **Native Dispatch Runtime (`app/src/application/native_dispatch/`)**:
  - `ports.rs` (`NativeLifecyclePort::source_capabilities`) 与 `session_import.rs` 提供：
    - `probe_source_capabilities`：基于 `probe_source_read` 零名额初始化探测能力，不写入 `product_targets` 且不占用 50-槽位名额。
    - `ensure_imported_target`：通过 `QueueService::prepare_native_read` 颁发的 `ReadTargetProof` (`ResourceTargetOrigin::Read`) 驱动 `ensure_planned_resource` 建立或复用执行槽位。
    - `close_rejected_unloaded_resource`：当 `load_resource` 遭遇 `ExternalSessionOccupied` 时，若尚未写入导线则调用 `abandon_unloaded_resource`，若已写导线 (`TransportFact::Written`) 则先记入 `ConvergenceKind::NativeTargetClosedVerified` 与 `ResourceCloseBasis::TargetNativeConverged` (`ResourceCloseStage::Loading`)，再 `join_capacity_reads` → `capacity_closed` → `release_rolled_back_import_capacity(released = 1)`，避免残留脏槽位。
    - `rollback_imported_resource`：在 Phase 2 失败且本轮新建加载时执行四步受控回滚；当 `!capabilities.close` 且目标为 `SourceSlot` 唯一条目时受控关闭整源并释放容量，若同一来源尚有其他活跃会话则返回 `import_cleanup_unconfirmed`。
- **Storage Schema 16 (`app/src/session_storage/`)**:
  - `native_import_schema.rs` 创建 `STRICT` 表 `node_imported_native_roots(source_id, native_id, target_id, adopted_by_client_id, adopted_at_ms)`，Schema 1..15 历史表定义与既有数据保持只读不动。
  - 统一“已验证根”SQL 谓词（`root_verified = 1 OR EXISTS(node_imported_native_roots)`）覆盖 `session_capacity::require_root`、`request_registry::resolve_control_root_inner`、`automatic_capacity_release` 与 `session_tree`。
  - `node_configuration/management.rs::register_target_inner` 在 `BEGIN IMMEDIATE` 写事务内二次查询既有 `(source_id, native_id)`：同一工作区幂等复用既有 `target_id` 与 `TargetEvidence`，工作区不一致拒绝 `CatalogError::Conflict`。
  - `release_rolled_back_import_capacity` 在 `BEGIN IMMEDIATE` 内二次确认 `physically_closed = 1` 且无未释放的 `node_native_resource_bindings` / `product_resources` 后将容量行置 `released = 1`。
- **Coordinator & Node Facade (`app/src/application/import_session.rs`, `app/src/node/import_session.rs`, `app/src/node/native_views.rs`)**:
  - `SessionImportCoordinator` 执行：**鉴权与选区校验 → 刷新建边观测并区分已验证子会话/根会话 → Per-Root Singleflight 合并并发导入 → Phase 1 零名额能力预检（拒 `pure_memory_unimportable`） → 注册目标与条件绑定（多配置 P1/P2 幂等复用既有绑定） → 插入 `node_imported_native_roots` → 加载执行槽位 → Phase 2 `NodeNativeViewsService::sync_imported_replay`（`standard_replay` 全量重同步；`resume_only` 保留既有快照或保持 `cache_uninitialized` 并标注 `historyGap: true`） → 可选无主认领控制权（`claim_if_uncontrolled` 不夺权） → 元数据安全审计**。

## 2. 线缆接口与错误语义

- 请求 `session.import`：`{ selection: SourceLaunchSelectionInput, nativeSessionId: string, takeControl?: boolean }`。
- 响应 `result`：`targetId`, `rootTargetId`, `sourceId`, `nativeSessionId`, `isChild`, `parentTargetId`（根为 `null`），`loadState`（`loaded_replayable` | `loaded_resume_only`），`syncOutcome`（`snapshot_resynced` | `snapshot_preserved_with_gap` | `cache_uninitialized`），`historyGap`, `concurrencyAdvisory`（`occupancy_detection_available` | `no_occupancy_detection`），`singleflightJoined`, `control`（既有 7 字段 `SessionControlSnapshot`）。
- 关键新增错误码：`invalid_selection`、`pure_memory_unimportable`、`external_session_occupied`、`import_cleanup_unconfirmed`。
