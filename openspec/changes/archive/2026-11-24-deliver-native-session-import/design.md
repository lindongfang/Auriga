# Design: 外部原生会话显式纳管（`deliver-native-session-import`）

## Context

动机、用户原始要求与成功判据见 [proposal.md](proposal.md)，行为规则见 [specs/native-session-import/spec.md](specs/native-session-import/spec.md) 及已归档长期规格（`native-session-recovery`、`session-control-takeover`、`session-resource-policy`、`session-transcript-cache`、`management-audit`）。本变更 `.openspec.yaml` 已解除 `x-deferred` 冻结，以下设计基于当前真实代码树与 Gate 1 编码前架构复核（关闭 `B1`–`B4` 与 `NB1`–`NB4`）冻结全部跨工作包契约。

## Goals / Non-Goals

**Goals:**
- 将外部已存在的原生会话（按显式接入来源 `source_id` + 原生 `native_session_id` 标识）安全纳入平台唯一执行所有权、50 主会话容量名额与受管展示快照同步。
- 与多设备单会话客户端控制权（`session-control-takeover`）保持正交：只读浏览保持只读且不隐式夺权；显式纳管允许按需在无主时协同取得初始控制权，但不覆盖其他客户端持有的活跃控制权。
- 严格支持无 `session/list` 来源按 ID 显式导入、V1 `loadSession` 恢复、`resume_only` 保留既有快照并诚实标记历史缺口、结构化 ACP 外部占用识别，以及加载后失败的确认释放回滚（含容量归还与无 `session/close` 来源兜底）。

**Non-Goals:**
- 解析或复制厂商私有 `.jsonl` 历史文件；将展示快照文本拼回模型 Prompt；新增厂商私有目录探测；改写 Schema 1..15 既有历史表定义或数据。
- 承诺外部 CLI 与平台并发双写同一原生会话的一致性；跨越不同显式接入来源自动合并物理存储身份。
- 修改受保护前端独立夹具（`clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md`）。

## Decisions

### 1. 职责、术语与正交边界

- **平台执行纳管 vs 客户端写控制权**：`session.import` 解决“节点平台是否接管某显式接入来源下的外部原生会话执行归属并建立平台目标/纳管根/快照/容量绑定”；`session-control-takeover` 解决“多台受信客户端之间当前由谁执掌所属主树的写控制权”。
- **只读浏览隔离**：既有只读列表与读取链路优先命中本地 `transcript-cache.sqlite3` 展示快照或走只读重放预览，不调用 `session.import`、不写入纳管根归属、也不授予客户端写控制权。
- **可选初始受管授权（`NB3`）**：客户端发起 `session.import` 时可传 `takeControl: true`（默认 `false`）。仅当主树加载与快照协调全部成功后，若当前无活跃控制者（`controller_client_id.is_none()`），通过 `SessionControlCoordinator::claim_if_uncontrolled`（传入预先确立的 `root_target_id: Option<EntityId>`，原子写入 `entry.root_target_id` 后再广播事件）授予调用者初始控制权并递增 `control_epoch`；若已有其他活跃控制者，保持原控制权不变并返回最新 `control` 快照，严禁借纳管接口静默抢占他人控制权。

### 2. WSS 协议线缆契约（`session.import`，`B3` 冻结）

- **请求 DTO（`SessionAction::SessionImport`）**：在 `app/src/management_ws/session_protocol.rs` 与 `clients/web/src/management/session-protocol/wire-codec.ts` 中严格使用闭集对象解析（`closed_with_optional`，拒绝任何未知字段）：
  - `selection`（必填，复用既有严格 6 字段 `SourceLaunchSelectionInput`）：`sourceId`、`harnessId`、`profileId`、`profileRevision`、`workspaceId`、`launchPath`（Rust 侧复用 `source_selection`，Web 侧复用 `sourceSelection` 闭集校验），由节点端 `read_source_selection` 验证选区确属指定接入来源；同来源下不同启动配置仅作入口选择引用，不拆分身份或容量名额。
  - `nativeSessionId`（必填非空有界字符串，Web 端使用 `requireBoundedSourceText(true)`）：外部原生会话 ID。
  - `takeControl`（可选 `bool`，默认 `false`）：纳管成功且无主时是否协同申请初始控制权。
- **成功响应 DTO（`SessionImportOutcome` JSON）**：
  - `targetId`（wire `EntityId`）：已绑定或幂等复用的平台目标 ID。
  - `rootTargetId`（wire `EntityId`）：归属主执行树根目标 ID（根自身时等于 `targetId`）。
  - `sourceId`（wire `EntityId`）：显式接入来源 ID。
  - `nativeSessionId`（`string`）：规范原生会话 ID。
  - `isChild`（`bool`）：若为已验证子目标则为 `true`。
  - `parentTargetId`（`string | null`，严格保留字段键，根会话时输出 JSON `null`，Web 端使用 `requireNullable(requireSessionId)` 解析）。
  - `loadState`：`"loaded_replayable"` | `"loaded_resume_only"`。
  - `syncOutcome`：`"snapshot_resynced"` | `"snapshot_preserved_with_gap"` | `"cache_uninitialized"`。
  - `historyGap`（`bool`）：仅支持 `session/resume` 无标准重放时为 `true`（如实提示此前外部操作存在未观测缺口）。
  - `concurrencyAdvisory`：`"occupancy_detection_available"` | `"no_occupancy_detection"`（反映适配器实测能力，无能力时不伪造已检测）。
  - `singleflightJoined`（`bool`）：若汇入在途同源同根并发纳管加载则为 `true`。
  - `control`（`SessionControlSnapshot` JSON）：严格复用既有 7 字段 `SessionControlSnapshot`（`targetId`、`rootTargetId`、`sourceId`、`rootNativeSessionId`、`controllerClientId`、`controllerDisplayName`、`controlEpoch`），**不新增 `controlState` 等多余字段**（前端复用 `parseSessionControlSnapshot`，由 `controllerClientId !== null` 派生展示状态）。
- **错误码映射（在 `app/src/management_ws/session_commands.rs`、`clients/web/src/management/protocol.ts` 及 `error-messages.ts` 同步新增并保持精确语义）**：
  - `"external_session_occupied"`：ACP 结构化检测到目标原生会话已被外部写入占用；不标记 `NativeUnrecoverable`，不清除既有展示快照或平台记录。
  - `"pure_memory_unimportable"`：来源经 `probe_source_read` 零名额初始化后确认既无标准重放（`standard_replay`）也无上下文恢复（`resume`），拒绝纳管并明确受限原因。
  - `"import_cleanup_unconfirmed"`：本轮新加载发生后后续步骤失败，且回滚关闭/释放资源或容量归还未获确认；保留所有权与容量占位直至确认清理，绝不误报成功或泄漏孤儿资源。
  - `"invalid_selection"`：传入不存在、跨来源或不匹配所属来源的 `SourceLaunchSelectionInput` 配置选区时拒绝。
  - `"session_tree_unverified"`：直接导入子目标但根或父子血缘缺失/已删除/跨来源不可验证，或存在未收敛的受限根；拒绝实际加载，保留无加载只读查询。
  - `"session_capacity_full"`：超出 50 主会话名额且无法复用已有根树资源。
  - `"unsupported_capability"` / `"request_conflict"` / `"protocol_failure"` / `"read_failed"` / `"node_stopping"`：复用既有精确错误分类。

### 3. ACP 协议能力、外部占用识别与 V1/V2 加载重放链（`B4` 冻结）

- **显式能力声明**：`app/src/adapters/acp/model.rs` `Capabilities` 新增 `occupancy_detection: bool`（由 `strategy.rs` 仅在初始化能力对象中明确声明标准化占用检测字段时置 `true`，否则为 `false`）。
- **结构化外部占用全链路透传（不丢失）**：
  - `app/src/adapters/acp/transport.rs` 与 `transport/reader.rs` 将 `Response::RemoteError { code: i64, occupied: bool }` 扩展为保留结构化占用标志：`occupied == true` **仅**在标准占用错误码（`-32042`）或可选 `error.data` 对象包含 `occupied: true` 或 `reason` 属于 `{"session_occupied","external_session_occupied","session_locked","busy_external"}` 时置位（拒绝宽松文案猜想）。
  - 同步更新所有 `Response::RemoteError` 模式匹配点（`adapters/acp/source_sessions.rs:359`、`adapters/acp/shared_view_read.rs:224`、`adapters/acp/native_dispatch.rs:1163`、`adapters/acp/native_views/replay.rs:826`）。只读视图重放遇到 `occupied == true` 时保留 `ViewError::ReadFailure` 且**跳过** `remote_missing_keys.push(...)`，不抹除既有恢复可信性。
  - 经过 `app/src/application/native_dispatch/ports.rs` `NativeIncoming::RemoteError { rpc, code, occupied }` → `runtime.rs` / `observation.rs` `LifecycleResponseValue::Error { code, occupied }` → `source.rs` `load_resource` 与 `read_source.rs`：当识别到 `occupied == true` 时直接返回 `Err(DispatchError::ExternalSessionOccupied)`，**跳过** `observer.on_resume_rejected(resource.pre.native())` 回调，确保外部 CLI 释放锁定后同一会话仍可正常恢复。
- **V1 `loadSession` 与 V2 重放同步链衔接**：
  - Phase 1 预检（`NB3`）：`SessionImportCoordinator` 先执行基于 `NativeRuntimeHandle::probe_source_read` 的零名额握手（仅运行到 ACP `initialize`，不占用 50 名额且不写 `product_targets`），按真实协商能力判定 `!standard_replay && !resume` → 立即拒绝 `"pure_memory_unimportable"`。
  - 执行加载路由（`Strategy::load_for_execution` in `strategy.rs`，由 `adapters/acp/native_dispatch.rs::reserve_resume` 调用）：
    - `Version::V2`：发送 `"session/resume"`（不带 `replayFrom`），沿用 `RequestKind::Resume` → `Response::Resumed` 与 `source.rs::load_resource` 完整证据链；
    - `Version::V1` 且 `!capabilities.resume && capabilities.standard_replay`（`loadSession: true`）：发送 `"session/load"`（同样绑定在 `RequestKind::Resume` → `Response::Resumed` 返回证明上），复用单次执行加载所有权；
    - `Version::V1` 且 `capabilities.resume`：发送 `"session/resume"`（`RequestKind::Resume` → `Response::Resumed`）。
  - 展示快照重同步（`standard_replay == true`）：在 `load_resource` 成功建立唯一执行所有权后，Phase 2 调用 `NodeNativeViewsService::sync_imported_replay` 复用只读重放通道（V2 发 `session/resume` + `replayFrom: {"type":"start"}`，V1 发 `session/load`）并通过 `TranscriptCacheCoordinator::wait_pending_replay_persist` + `notify_synced_rebound` 完成新代际覆盖写入（反映外部 CLI 增量变化，绝不伪造平台 Run 或审批）；仅有 `resume`（`resume_only`）时跳过强制重放，保留既有快照（无快照时保持未初始化）并置 `historyGap = true`。同源同根并发请求由 Per-Root Singleflight 合并，确保并发下仅执行 `1` 次执行加载与至多 `1` 次快照重同步，不会翻倍触发。
  - 无列表来源（`!capabilities.list`）：允许经 `selection + nativeSessionId` 显式调用 `session.import`，列表查询保持返回 `unsupported_capability`，绝不扫描厂商私有目录。

### 4. Schema 16 增量受管根、多配置复用与修正后失败回滚（`B1`、`B2`、`NB1`、`NB2`）

- **增量 Schema 15 → 16（`app/src/session_storage/native_import_schema.rs`，关闭 `B1`）**：
  - 现有测试契约明确要求：仅 `target.register + target.bind` 而未获创建确认或显式纳管的外部目标必须保持返回 `SessionTreeUnverified`。因此不复用 `product_targets` 假冒根证明，而是新增单一严格受管根表 `node_imported_native_roots`（将 `SCHEMA_VERSION` 由 `15` 升至 `16`，零改动 Schema 1..15 历史表定义与既有数据）：
    ```sql
    CREATE TABLE node_imported_native_roots (
      source_id TEXT NOT NULL REFERENCES product_sources(source_id),
      native_id TEXT NOT NULL CHECK(length(CAST(native_id AS BLOB)) BETWEEN 1 AND 4096),
      target_id TEXT NOT NULL REFERENCES product_targets(target_id),
      adopted_by_client_id TEXT NOT NULL REFERENCES clients(client_id),
      adopted_at_ms INTEGER NOT NULL CHECK(adopted_at_ms >= 0),
      PRIMARY KEY(source_id, native_id)
    ) STRICT
    ```
  - `native_import_schema::validate(c, current)` 校验 `STRICT` 属性、外键完整性、无影子对象/额外触发器/索引、每条记录对应的 `target_id` 在 `product_targets` 中 `(source_id, native_id)` 严格一致，以及不存在对应的 `node_session_parents` 子节点行（防止子会话冒充独立根）。
  - 统一“已验证根” SQL 谓词（用于 `session_capacity::require_root`、`request_registry::resolve_control_root_inner`、`automatic_capacity_release::begin` 及 Schema `>= 16` 校验的 `automatic_capacity_release_schema::validate_records`）：
    `EXISTS(SELECT 1 FROM main.node_session_capacity WHERE source_id=? AND native_id=? AND root_verified=1) OR EXISTS(SELECT 1 FROM main.node_imported_native_roots WHERE source_id=? AND native_id=?)`。
    `session_tree.rs`（`path` / `members` / `record` / `reconcile`）通过调用 `session_capacity::require_root` 自动统一。写入 `node_imported_native_roots` 前必须在刷新 `flush_source_tree_observations` 后确认目标不在 `node_session_parents.child_native_id` 中且不存在 `create_operation IS NOT NULL AND root_verified = 0` 的未确认平台创建冲突。
- **`product_targets` 并发幂等与多配置复用策略（`B1`、`NB2`）**：
  - 修复 `node_configuration/management.rs::register_target_inner`：进入 `RegisterWrite` SQLite 写事务（`BEGIN IMMEDIATE`）后**再次查询** `main.product_targets` 的 `(source_id, native_id)`；若并发抢先插入，验证 `existing_workspace == Some(workspace)`（不匹配则 `CatalogError::Conflict`），并同步更新 `op.set_effect(TargetEvidence)` 为实际已存在的 `target_id` 后幂等返回，消除高并发首次导入的 `UNIQUE(source_id, native_id)` 失败与账证不一致。
  - 自动 `target.bind` 与多配置复用：对已有 `product_targets` 但 `binding.is_none()` 的目标，核对 `workspace_id == selection.workspace` 后自动提交一次 `target.bind` 写入 `node_target_launch_selection` 使 `SELECT_CONFIGURATION`（`node_configuration.rs:450`）全链打通；当同一 `(source_id, native_id)` **已有** committed `node_target_launch_selection` 时，另一配置入口 `P2` 复用既有 `target_id` 与既定绑定及活跃 `SourceSlot`，不再重复发送破坏单调约束的 `target.bind`（避免 `management.rs:1646` `CatalogError::Conflict`），也不分配第二份 50-槽位名额；非法/跨来源选区则在 `read_source_selection` 阶段直接拒为 `"invalid_selection"`。
- **子树血缘前置核验与 50 名额继承**：
  - 在 `session_tree.rs` 新增 `lookup_target_by_native` 与 `raw_session_parent`，经 `NativeRuntimeHandle` 暴露 `pub(crate)` 细粒度方法（`flush_source_tree_observations`、`ensure_imported_target`、`rollback_imported_resource` 等，`NB1`）。
  - 导入任何目标前先调用 `flush_source_tree_observations(source_id)` 确保在途异步建边落盘：若目标在 `node_session_parents` 为子节点，先解析并验证其所属根已在 `node_session_capacity(root_verified=1)` 或 `node_imported_native_roots` 中成立（若无有效根则直接拒绝 `"session_tree_unverified"` 且零加载零占额）；验证通过时复用根名额（`0` 新增名额）并继承根控制权，**不向 `node_imported_native_roots` 写入子会话**。
- **修正后 Phase 2 失败回滚序与无 `close` 兜底（`B2`）**：
  - 仅在“本轮纳管**新建了**此前未加载的原生资源”且后续步骤失败（或触发 `#[cfg(test)]` 故障注入点）时触发完整回滚（决不误杀并发旁路加入或原本已健康运行的会话）：
    1. **物理关闭资源**：若已安装至 `source.targets` 且 `capabilities.close == true`，调用 `release_installed_target(&slot, &resource)`；若 `!capabilities.close`（如 ACP `Version::V1` 无 `session/close`）且当前失败目标为该 `SourceSlot` 唯一活跃条目，执行受控整源停机 `close_source_for_rollback`（`IoOwner::shutdown`、终止子进程树、写入 `node_native_source_instances.lifecycle='closed'` 与 `node_native_resource_bindings.lifecycle='released'`、置 `closed = true`）；若同一 `SourceSlot` 另有其他正常会话共享，禁止强杀兄弟会话，直接返回 `"import_cleanup_unconfirmed"` 保持容量占位安全收敛。若仅在 `source.capacity` 未装入 `targets`，调用 `close_capacity_only(&slot, &capacity)`（同理适用 `!capabilities.close` 兜底规则）。
    2. **等待读通道排空**：`join_capacity_reads(&slot, &capacity)`。
    3. **确认物理关闭与运行期控制权归零**：`capacity_closed(&capacity, &owner)`（要求 `resource.pre.authority.closed == true`，将 `node_session_capacity.physically_closed = 1`，并在内部原子调用 `SessionControlCoordinator::clear_on_capacity_closed`）。
    4. **回滚释放容量行（`released = 1`）与清理暂存根**：新增严格守卫接口 `NativeResourceRepository::release_rolled_back_import_capacity(&owner, &deadline)`（在 `BEGIN IMMEDIATE` 事务内二次确认 `physically_closed = 1` 且对应 `(source_id, native_id, instance_id, runtime_epoch)` 已无任何 `lifecycle != 'released'` 的 `node_native_resource_bindings`，方执行 `UPDATE main.node_session_capacity SET released=1 WHERE reservation_id=? AND physically_closed=1 AND released=0`），同步清理 `slot.capacity` / `slot.targets` 内存项；若本次失败请求刚刚首次写入 `node_imported_native_roots`（此前无此记录），同步删除该暂存根记录。
  - 上述第 1–4 步任一环节失败则终止清理、绝不伪造 `released = 1` 或删除原生 CLI 历史文件，保留占位并返回 `"import_cleanup_unconfirmed"`；全部确认收敛后，50-槽位 `occupied` 真实回落且同目标立即重试可无冲突通过 `reserve_capacity`。

### 5. Web 客户端分层架构与行预算控制（`NB4`）

为遵守 Layer 0→3 单向无环依赖与全仓单 `.ts` 文件 `<= 650` 行硬约束（当前 `shared-view-controller.ts` 647/650、`source-session-controller.ts` 636/650、`management-workbench.ts` 633/650、`source-session-view.ts` 606/650、`session-protocol.ts` 82/120、`main.ts` 60/250）：
- **严禁编辑 `shared-view-controller.ts`**。
- **Layer 1（协议与传输）**：新增 `clients/web/src/management/session-protocol/import.ts` 声明 `SessionImportRequest` / `SessionImportOutcome` 与 `parseSessionImportOutcome`（复用 `parseSessionControlSnapshot`）；在 `wire-codec.ts` `SHAPES` 注册 `"session.import"` 复用 `sourceSelection` 与 `requireBoundedSourceText(true)`；在 `session-protocol.ts` 仅新增 `+export` 转出行；在 `protocol.ts` 与 `error-messages.ts` 同步增加 4 个新错误码与中文错误文案；在 `client.ts` 增加 `importNativeSession`。
- **Layer 1 & 2（独立视图与控制器）**：新增 `clients/web/src/management/native-import-view.ts` 与 `clients/web/src/workbench/native-import-controller.ts` 独立承载：① 只读查看与显式平台纳管（含可选 `takeControl`）双动作 UI；② `!capabilities.list` 时明确提示列表受限并开放基于当前接入来源的按原生 ID 导入表单；③ `historyGap` 外部历史缺口提示、`concurrencyAdvisory` 风险提示、他人持控时保留只读提示及占用/纯内存/回滚失败状态呈现。`source-session-controller.ts`（剩余 14 行）与 `management-workbench.ts`（剩余 17 行）的挂载增量各自严格控制在 **`<= 10` 行**以内。

## Risks / Trade-offs

- **无 `capabilities.close` 的 V1 来源在共享同源连接时回滚收敛受限**：当两个不同活跃目标共享同一个 `!capabilities.close` 的 `SourceSlot` 且其中之一在加载后失败时，不可终止共用子进程以免误伤正常会话，此时必须保守返回 `"import_cleanup_unconfirmed"` 并维持容量占位直至整源释出。
- **外部 CLI 无标准占用检测接口时并发双写风险**：部分 CLI 不上报外部占用信号；平台通过 `occupancy_detection == false` 时显式展示 `"no_occupancy_detection"` 并发风险提示，拒绝虚报安全。
- **本机 `@agentclientprotocol/codex-acp` 版本能力差异**：L6 真实 Codex E2E 以隔离 `CODEX_HOME` 实测真实行为，若上游暂未实现外部占用信号，按实测记录已验证闭环子项与具体 `not-run` 原因。

## Migration Plan

- **Schema 15 → 16 增量迁移**：在 `app/src/session_storage/native_import_schema.rs` 新增严格表 `node_imported_native_roots` 并由 `schema.rs::migrate` 在 `current < 16` 时建表并推进 `node_meta.schema_version = 16`、`PRAGMA main.user_version = 16`；完全保留 Schema 1..15 全部历史表结构与既有行，并在 `app/src/session_storage/tests.rs` 覆盖 `v15 -> v16` 数据保留与迁移事务故障回滚测试。
- **兼容性与回滚**：既有未纳管的冷目标在显式执行 `session.import` 前仍维持既有只读预览和 `SessionTreeUnverified` 执行屏障；本变更全部提交留在本地特性分支 `feat/deliver-native-session-import`，运行期加载后失败严格经四步回滚状态机安全归还名额与控制权，不触碰外部原生历史文件。
