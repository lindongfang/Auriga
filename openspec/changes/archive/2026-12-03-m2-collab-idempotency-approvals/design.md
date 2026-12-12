# Design: M2-1 多端协同、两级有界幂等、严格权限审批与临时 Blob 租约旁路

## Context

`main` 分支已完成 Milestone 1 7-Crate 工作区与单会话无头闭环（见 `proposal.md`）。本设计在不触犯 `workspace_dependency_rules.rs` 依赖方向、`auriga-control-plane` 四层单向目录门禁（`ingress → app → domain → ports`）及 `auriga-contract` 已有编码边界（按 [技术选型与依赖合规](../../../../docs/architecture/dependencies.md) 保留 `serde` 与 `serde_json` 用于 `codec` 同步帧编解码，零新增外部依赖，且公开协议 DTO 不暴露 `serde_json::value::RawValue`）的前提下，落地多客户端协同、两级幂等、严格权限审批与临时 `Blob` 租约。

## Goals / Non-Goals

**Goals:**
- 保持 `auriga-control-plane` 与 `auriga-transcript` 零直接依赖：通过新增 `ports::blob::BlobLeasePort` 窄端口由 `auriga-host` 注入。
- 保证同 `(clientId, requestId)` 在途并发、跨重启重放、同键异参冲突在单客户端及多客户端并发下确定性一致。
- 保证 ACP 反向权限请求 `PermissionOption` / `optionId` 原样透传，严格先到唯一裁决，落盘最小审计后再应答 Harness，取消或停机失败关闭。
- 保证上行临时 `Blob` 受单附件上限、防冲突覆写、归属与 TTL 约束，未消费附件随释放、连接归零断开或周期回收彻底清除。

**Non-Goals:**
- 不实现多子 Agent 派生与 `session_subagents` 侧表（M2-2）；不实现 Pi 兼容（M2-2）；不实现 3600s 空闲进程卸载、外部原生会话接入、归档硬删除与 `auri backup`（M2-3）。
- 不实现跨网络设备 JWS `/blobs` HTTP 网关（M4），本机/测试旁路直接经宿主适配器与受控测试客户端接口驱动 `BlobLeasePort`。

## Decisions

### D1. `auriga-contract` 契约编码边界与 ACP `PermissionOption` 原样透传
- **决策**：`auriga-contract` 按 [技术选型与依赖合规](../../../../docs/architecture/dependencies.md) 保留现有 `[dependencies]` 中的 `serde` 与 `serde_json`（仅用于 `codec.rs` 帧同步编解码），**零新增外部运行时依赖**；全部公开协议 DTO 不引入 `serde_json::value::RawValue` 公共字段，与 ACP 透传相关的原始 JSON 片段以 `String` 承载以便 `ts-rs` 导出跨语言 TypeScript 契约：
  - `PermissionOptionWire { option_id: String, option_id_raw_json: String, label: Option<String>, kind: Option<String>, raw_json: String }`：
    - `option_id_raw_json` 保存 ACP 原始 `optionId` 字段的精确 JSON 字面量文本（如 `"\"allow_once\""` 或 `"42"`）；
    - `option_id` 为供展示与匹配用的规范标识串（若 ACP 原始 `optionId` 为 JSON 字符串则取解析后原串如 `"allow_once"`，否则取 `option_id_raw_json` 原始字面量如 `"42"`）；
    - `raw_json` 保存该 `PermissionOption` 对象的完整原始 JSON 文本。
  - `ApprovalDecideParams { session_id: String, approval_id: String, decision: PermissionDecisionInput }` 提交选定项时以 `Selected { option_id: String }` 精确匹配候选选项集合中的 `PermissionOptionWire.option_id`（同一审批内若出现重复规范串由宿主按唯一候选或精确索引去重兜底），匹配成功后使用对应的 `option_id_raw_json` 还原 `RawValue::from_string(...)` 回传给 `AcpPermissionDecision`。
  - `TimelineDelta` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub approval_card: Option<ApprovalCardPayload>`；`auriga-control-plane` `ingress/session.rs` 的 `meta_by_anchor` 与 `auriga-transcript` 的 `PendingAnchor` / 表结构须同步保留并还原 `approval_card`，确保合流器合并及历史快照不丢失审批卡选项。
- **备选方案对比**：若在公开 DTO 中暴露 `serde_json::value::RawValue`，将破坏 `ts-rs` 强类型 TypeScript 契约导出且使上层协议字段强绑 `serde_json` 类型；采用 `option_id` + `option_id_raw_json` + `raw_json` 双轨字符串载荷既保持契约层对前端类型导出友好，又保证回传 ACP 的 `optionId` 词法与类型零失真。

### D2. 权威 `clientId` 派生与不可伪造传参边界
- **决策**：`ConnectionGrant` 在准入签发时绑定不可伪造的 `client_id: Box<str>` 与 `audit_source: (ApprovalSourceChannel, String)`，客户端无法自报覆盖：
  - `LocalPeerEvidence::InProcessChannel` → `client_id = "local:owner"`，`channel = InProcess`；
  - `LocalPeerEvidence::OsPeerCredential(_)` → `client_id = "local:admin"`，`channel = LocalOwnerIpc`；
  - `admit_remote` → `client_id = "device:<device_id>"`（或 `"notifier:<device_id>"`），`channel = RemoteWss`。
- `ControlPlaneApp` 需要区分来源或租约归属的用例方法（`session_prompt`、`approval_decide`、`stage_ephemeral_blob`、`release_ephemeral_blob`）直接借用 `&ConnectionGrant`（配合对应能力令牌引用）提取权威 `client_id()` 与 `audit_source()`，绝不从外部传参接收裸 `client_id` 字符串。
- 同步更新 `crates/control-plane/src/domain/trust.rs` 中相关 `compile_fail` doctest 调用参数，确保保留 `E0624` 可见性防伪造语义而非参数数量错误 `E0061`。
- 针对同进程内并发多客户端协同测试，同时装配进程内 `LocalOwner` 与多个由 `TrustGate::admit_remote`（或测试受控签发不同 `device_id`）生成的 `PreAuthorized(ConnectionGrant)` 连接，验证跨连接抢批、并发排队与各自独立的 `clientId` 作用域。

### D3. `(clientId, requestId)` 两级有界幂等与原子在途防重状态机
- **决策**：
  - 静态持久分级 `domain::ops::command_durability(&CommandPayload)`：
    - `CommandDurability::Persistent`：`SessionCreate`、`SessionPrompt`、`SessionCancel`、`ApprovalDecide`；
    - `CommandDurability::Ephemeral`：`HostStatus`、`HostDoctor`、`HostShutdown`、`BlobLeaseRelease`。
  - 载荷指纹：`command_payload_sha256(&CommandPayload)` 使用 `serde_json::to_vec` 序列化强类型 `CommandPayload` 后计算 `sha2::Sha256` 十六进制摘要（根 `Cargo.toml` 已锁定 `sha2 = 0.10.9` 与 `serde_json = 1.0.154`，在 `crates/control-plane/Cargo.toml` 复用 `[workspace.dependencies]`，零多版本重复，并随 WP2 同步更新 [技术选型与依赖合规](../../../../docs/architecture/dependencies.md) 允许模块列表）。
  - **零 TOCTOU 并发在途防重状态机（同一同步锁内原子查+占位）**：
    - `TwoTierIdempotencyService` 内部维护受 `std::sync::Mutex` 保护的 `InFlight` 表（键为 `(client_id, request_id)`，值为 `{ fingerprint: String, notify: Arc<tokio::sync::watch::Sender<Option<CommandOutcome>>> }`）：
      1. **同步临界区原子判定（绝不跨 `.await` 持锁）**：收到指令在同步锁内一次查表——若键已存在且指纹不同，立即返回 `Conflict`（`InvalidRequest`）；若已存在且指纹相同，克隆 `watch::Receiver` 并在释放锁后等待首个占位者广播结果；若不存在，**立即在锁内插入占位槽位并创建 RAII `InFlightGuard`** 后释放锁；
      2. 唯一持有 `InFlightGuard` 的任务再执行预检与调度：
         - `Ephemeral` 指令：先查内存有界 LRU（按 `client_id` 隔离，默认容量 `128`）；命中重放则结束并广播，冲突则广播冲突错并结束；
         - `Persistent` 指令：通过 `spawn_blocking` 调用 `ControlStore::check_persistent_idempotency`（校验 `24h` 窗口与指纹）；命中重放/冲突同样直接广播结束；
      3. `Fresh` 确认后执行真实业务用例得到 `outcome`：
         - 若结果为 `CommandOutcome::Err { category: ContractErrorCategory::InternalUnavailable, .. }`，**明确不写入持久幂等表也不写入内存 LRU**（允许瞬态存储/运行时故障恢复后客户端安全重试），仅向当前在途等待者广播该瞬态错误并在 `Drop` 中移出 `InFlight`；
         - 其余 `Ok` 及确定性领域/请求错误（如 `InvalidRequest`、`Unauthorized`、`CapabilityUnsupported`）：`Ephemeral` 写入内存有界 LRU；`Persistent` 经 `ControlStore::record_persistent_idempotency` 同窗口静默清理（`24h` 过期淘汰与单 `client_id` 上限 `512` 条）持久化落盘；最后由 `InFlightGuard` 广播最终 `outcome` 并从 `InFlight` 表清理槽位。
      4. 若占位任务被取消（`CancellationToken`）或意外 panic，`InFlightGuard::drop` 在未显式完成时自动广播 `InternalUnavailable` 并移出 `InFlight` 槽位，杜绝永久挂死。

### D4. 严格权限审批时序与先到唯一裁决（`SessionActor`）
- **决策**：
  1. `HostHarnessAdapter` 为 `AcpLaunchConfig` 注入 `permission_handler`：收到 `AcpPermissionRequest` 时生成唯一 `approval_id`（如 `appr_<conn_seq>`），创建 `(resp_tx, resp_rx)` `oneshot`，将 `HarnessStreamEvent::PermissionRequested` 投递至 `SessionActor` 的 `events_tx`，并 `await resp_rx`（若通道断连或取消则立即回送 `PermissionDecisionOutcome::Cancelled`，绝不自动放行）。
  2. `SessionActor` 收到 `PermissionRequested` 后将其存入 `pending_approvals: BTreeMap<String, PendingApproval>`，发出 `TimelineItemKind::ApprovalCard` 增量（`MergeMode::Replace`，`is_complete: false`），并更新 `watch_revision` 推送 `SessionsSummary`（`pending_approvals` 递增）。
  3. 当任意持有 `SessionWriteToken` 的客户端发送 `CommandPayload::ApprovalDecide`：
     - 若连接是 `LocalAdmin` 或 `RemoteNotifier`，在入口即因缺少 `SessionWriteToken` 拒斥为 `Unauthorized`；
     - `SessionActor` 检查 `pending_approvals.get(&approval_id)`：不存在或已裁决则返回 `Err(InvalidRequest)`（保证并发抢批后到者被拒，不覆写、不重复发 Harness）；
     - 若决策为 `Selected { option_id }`，校验 `option_id` 必须严格匹配该 `PendingApproval.options` 中某一项的 `option_id`（精确一致，不存在则立即返回 `Err(InvalidRequest)` 且**不消费**该待决审批，允许合法客户端继续正确裁决）；
     - 校验通过后，先通过 `spawn_blocking` 调用 `ControlStore::record_approval_audit` 原子写入 `approval_audit`（含 `session_id`、`approval_id`、`decision`、`selected_option_id`、`source_channel`、`source_actor`、`decided_at_ms`；唯一索引 `UNIQUE(session_id, approval_id)` 二重防重）；
     - 审计落库成功后，再从 `pending_approvals` 取出 `PendingApproval`，使用所匹配选项的 `option_id_raw_json` 经 `oneshot::Sender` 回送 `HarnessPermissionDecision` 给 `HostHarnessAdapter`，原位更新 `ApprovalCard` 为 `is_complete: true` 并推进 `WatchUpdate`。
  4. 若 `SessionActor` 收到 `Cancel`、驱动异常断开或 `Shutdown`，遍历清空所有 `pending_approvals` 并向各自 `oneshot` 回送 `HarnessPermissionDecision::Cancelled`。

### D5. `control.db` Schema v1 → v2 升级与空库初始化设计
- **决策**：在 `crates/host/src/control_store.rs` 中将 `CURRENT_CONTROL_SCHEMA_VERSION` 升至 `2`，内置 `DEFAULT_MIGRATIONS`（`v1 → v2`），`SqliteControlStore::open` 默认传入 `DEFAULT_MIGRATIONS`，同时重构 `open_exclusive_and_migrate` 与 `InMemoryControlStore::new()`（默认版本同步对齐至 `2`）：
  - **全新空库（`existing_ver == 0`）**：在单事务内直接建齐 `v2` 全部 4 张表（`workspaces`、`sessions`、`command_idempotency`、`approval_audit`）及索引并设 `PRAGMA user_version = 2`，**不为全新空库生成多余的迁移前备份文件**；当测试调用 `open_with_migrations(..., supported_version > 2, ...)` 时，`current_ver` 设为 `CURRENT_CONTROL_SCHEMA_VERSION`（`2`）后继续按需执行 `v3+` 迁移；
  - **存量库升级（`0 < current_ver < supported_version`）**：先调用 `backup_before_migration` 通过 `rusqlite::backup::Backup` 生成轮转备份，再在单事务内按顺序应用 `target_version > current_ver && target_version <= supported_version` 的迁移 SQL 并写 `PRAGMA user_version`；失败完整回滚并保留备份文件拒启；
  - **高版本库（`current_ver > supported_version`）**：只读短连接预检即零字节改写拒启；
  - **`DEFAULT_MIGRATIONS`（v1 → v2）新建表结构**：
    - `command_idempotency`：`client_id TEXT NOT NULL`, `request_id TEXT NOT NULL`, `fingerprint TEXT NOT NULL`, `outcome_json TEXT NOT NULL`, `created_at_ms INTEGER NOT NULL`, `PRIMARY KEY (client_id, request_id)`，索引 `idx_command_idempotency_client_time ON command_idempotency(client_id, created_at_ms DESC)`；
    - `approval_audit`：`audit_id INTEGER PRIMARY KEY AUTOINCREMENT`, `session_id TEXT NOT NULL`, `approval_id TEXT NOT NULL`, `decision TEXT NOT NULL`, `selected_option_id TEXT`, `source_channel TEXT NOT NULL`, `source_actor TEXT NOT NULL`, `decided_at_ms INTEGER NOT NULL`, `UNIQUE (session_id, approval_id)`。

### D6. 临时 `Blob` 租约旁路、防覆写与归零连接清理
- **决策**：
  - `auriga-transcript` 的 `blobs` 表扩展 `owner_client_id TEXT` 列；在 `schema.rs` 建表包含该列，并在 `initialize_schema` 通过 `PRAGMA table_info(blobs)` 检查兼容旧测试库补齐缺失列，同时维持高版本只读拒启保护。
  - **防碰撞/防篡改覆写保护**：`stage_ephemeral_blob` 在写盘前先校验 `validate_blob_id` 与字节硬上限（默认 `16 MiB`），且写入前在单写线程 SQLite 事务内检查目标 `blob_id` 若已存在则**拒绝冲突**（绝不使用 `ON CONFLICT DO UPDATE` 覆盖他人暂存或已转正持久 `Blob`；如仅同一归属方已过期旧临时条目可清理后再落盘或直接返回冲突，保证幂等安全）。`blobs/` 文件落盘采用先查元数据不冲突再写临时文件原子重命名，防止在数据库拒绝前覆写现有物理文件。
  - **原子校验转正**：`claim_for_session` 在单写线程单 SQLite 事务内对全部 `blob_ids` 强制校验：`EXISTS` 且 `is_ephemeral = 1`、`owner_client_id = ?`、`expires_at_ms > now_ms`；全部满足后统一更新 `root_session_id = ?`、`is_ephemeral = 0`、`expires_at_ms = NULL`，任一失败整体回滚并保持未转正原状。
  - **显式释放与连接归零清理**：`release_ephemeral` 仅删除 `is_ephemeral = 1 AND owner_client_id = ?` 的记录及磁盘文件（已释放或不存在视为幂等成功；已转正 `is_ephemeral = 0` 保护不删；`owner_client_id` 不匹配明确拒绝报错）。`ConnectionRegistry` 追踪每个 `client_id` 的活跃连接计数，仅当该 `client_id` 最后一个连接断开归零时触发 `release_owner_leases(client_id)`，防止同客户端重连或并发多连接误删在途临时附件。
  - **`auriga-control-plane::ports::blob`**：定义窄端口 `BlobLeasePort`，由 `auriga-host` 的 `HostBlobLeaseAdapter` 适配 `TranscriptStore` 注入 `ControlPlaneApp`。`SessionPromptParams.attachment_blob_ids` 非空时，`ControlPlaneApp::session_prompt` 在送入 `SessionActor` 前调用 `claim_for_session` 校验转正。

### D7. 连接注册表按设备撤销与动态 `WatchUpdate`
- **决策**：
  - `TrustGate` 内置 `tokio::sync::broadcast::Sender<AuthInvalidationEvent>`（容量 64）：在 `revoke_device` 与重复 `approve_pairing` 推进代际时广播 `AuthInvalidationEvent { device_id, min_valid_generation, reason }`。
  - `ConnectionRegistry` 登记连接时记录 `(conn_id, client_id, Option<device_id>, auth_generation, tx_frames, conn_cancel)`，提供 `disconnect_device(&self, device_id, min_valid_generation, reason)` 与按 `TrustGate::is_grant_current` 全量扫除方法（处理 `broadcast::RecvError::Lagged` 极端情况）。
  - `SessionHub` 持有全局 `tokio::sync::watch::Sender<u64>`，每次会话创建、轮次启停、排队变更、待决审批增减时递增修订号，驱使活跃 `WatchTopic::SessionsSummary` 与 `WatchTopic::HostStatus` 订阅任务立即推送最新快照。
  - `HeadlessHost` 提供测试受控入口 `open_pre_authorized_channel(&self, grant: ConnectionGrant)`（挂载宿主 `shutdown_token.child_token()` 与共享 `ConnectionRegistry`），支撑多客户端并发接入端到端测试。

## Risks / Trade-offs

- **风险 1：`tokio::sync::broadcast` 在极端高频撤销下可能 Lagged** → 缓解措施：保留 `dispatch_command` 每次执行前的 `TrustGate::is_grant_current` 作为第二道防线，且监听任务遇到 `RecvError::Lagged` 时触发 `ConnectionRegistry::sweep_revoked_connections(&trust)` 全量扫除。
- **风险 2：`auriga-transcript` 现有测试数据库无 `owner_client_id` 列时的兼容** → 缓解措施：在 `crates/transcript/src/schema.rs` 的 `initialize_schema` 中建表包含 `owner_client_id`，并对已存在的预发布库通过 `PRAGMA table_info(blobs)` 检查补齐缺失列。
- **风险 3：`HostHarnessAdapter` 同步与异步桥接在审批等待期间阻塞 `prompt` 泵** → 缓解措施：`run_session_pump` 中 `session_prompt` 本身在独立 `tokio::spawn` 中执行，`permission_handler` 回调异步等待 `oneshot`，而 `update_rx` 在外层 `select!` 中继续实时排空，不会阻塞事件流输出。

## Migration Plan

- `control.db`：由 `SqliteControlStore::open` 自动检查版本：空库直接单事务建齐 v2；已有 v1 数据库先通过 `rusqlite::backup::Backup` 生成轮转备份，再在单事务内创建 `command_idempotency` 与 `approval_audit` 表并更新 `PRAGMA user_version = 2`（失败自动回滚并保留备份文件拒启）；高于支持版本（如 v3+）零字节改写拒启。
- `auriga-contract`：新增字段均带 `#[serde(default)]` 与可选属性，不破坏既有 `v1/wire_samples.json` 解析，并新增 M2-1 样本至 `wire_samples.json` 与重生成 `clients/packages/contract-client/src/generated/contract.ts`。
