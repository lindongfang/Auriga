# Design: 外部原生会话显式纳管（`deliver-native-session-import`）

## Context

动机、用户原始要求与成功判据见 [proposal.md](proposal.md)，行为规则见 [specs/native-session-import/spec.md](specs/native-session-import/spec.md) 及已归档长期规格（`native-session-recovery`、`session-control-takeover`、`session-resource-policy`、`session-transcript-cache`、`management-audit`）。本变更 `.openspec.yaml` 已解除 `x-deferred` 冻结，以下设计基于当前真实代码树（`app/src/{management_ws,node,application,adapters/acp,session_storage,transcript_cache,domain}` 与 `clients/web/src/`）冻结跨工作包契约。

## Goals / Non-Goals

**Goals:**
- 将外部已存在的原生会话（按显式接入来源 `source_id` + 原生 `native_session_id` 标识）安全纳入平台唯一执行所有权、50 主会话容量名额与受管展示快照同步。
- 与多设备单会话客户端控制权（`session-control-takeover`）保持正交：只读浏览保持只读且不隐式夺权；显式纳管允许按需在无主时协同取得初始控制权，但不覆盖其他客户端持有的活跃控制权。
- 严格支持无 `session/list` 来源按 ID 显式导入、V1 `loadSession` 恢复、`resume_only` 保留既有快照并诚实标记历史缺口、结构化 ACP 外部占用识别，以及加载后失败的确认释放回滚。

**Non-Goals:**
- 解析或复制厂商私有 `.jsonl` 历史文件；将展示快照文本拼回模型 Prompt；新增厂商私有目录探测或 `node.sqlite3` 未授权新表。
- 承诺外部 CLI 与平台并发双写同一原生会话的一致性；跨越不同显式接入来源自动合并物理存储身份。
- 修改受保护前端独立夹具（`clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md`）。

## Decisions

### 1. 职责、术语与正交边界

- **平台执行纳管 vs 客户端写控制权**：`session.import` 解决“节点平台是否接管某显式接入来源下的外部原生会话执行归属并建立平台目标/快照/容量绑定”；`session-control-takeover` 解决“多台受信客户端之间当前由谁执掌所属主树的写控制权”。
- **只读浏览隔离**：既有只读列表与读取链路优先命中本地 `transcript-cache.sqlite3` 展示快照或走只读重放预览，不调用 `session.import`、不创建执行归属、也不授予客户端写控制权。
- **可选初始受管授权**：客户端发起 `session.import` 时可传 `takeControl: true`（默认 `false`）。仅当主树加载成功且当前无控制者（`controller_client_id.is_none()`）时通过 `SessionControlCoordinator::claim_if_uncontrolled` 原子授权并提升 `control_epoch`；若已有其他活跃控制者，保持原控制权不变，返回最新 `control` 快照与当前控制权提示，严禁借纳管接口静默抢占他人控制权。

### 2. WSS 协议线缆契约（`session.import`）

- **请求 DTO（`SessionAction::SessionImport`）**：在 `app/src/management_ws/session_protocol.rs` 与 `clients/web/src/management/session-protocol/wire-codec.ts` 中严格使用闭集对象解析（`closed_with_optional`，拒绝未知字段）：
  - `selection`（必填，`SourceSelectionInput`）：包含 `sourceId`、`workspaceId` 与启动配置引用，由节点端 `validate_source_selection` 验证该工作区/配置确属指定接入来源；同来源下不同启动配置仅作引用入口，不拆分身份或容量名额。
  - `nativeSessionId`（必填，非空字符串）：外部原生会话 ID。
  - `takeControl`（可选 `bool`，默认 `false`）：纳管成功时是否协同申请无主会话初始控制权。
- **成功响应 DTO（`SessionImportOutcome` JSON）**：
  - `targetId`（wire `EntityId`）：已绑定或幂等复用的平台目标 ID。
  - `rootTargetId`（wire `EntityId`）：归属主执行树根目标 ID（根自身时与 `targetId` 相同）。
  - `sourceId`（wire `EntityId`）：显式接入来源 ID。
  - `nativeSessionId`（`string`）：规范原生会话 ID。
  - `isChild`（`bool`）与 `parentTargetId`（可选 wire `EntityId`）：若为已验证子目标则为 `true` 并带直属父目标 ID。
  - `loadState`：`"loaded_replayable"` | `"loaded_resume_only"`。
  - `syncOutcome`：`"snapshot_resynced"` | `"snapshot_preserved_with_gap"` | `"cache_uninitialized"`。
  - `historyGap`（`bool`）：仅支持 `session/resume` 无标准重放时为 `true`（如实提示此前外部操作存在未观测缺口）。
  - `concurrencyAdvisory`：`"occupancy_detection_available"` | `"no_occupancy_detection"`（反映适配器真实能力，无能力时不伪造已检测）。
  - `singleflightJoined`（`bool`）：若汇入在途同源同根并发纳管加载则为 `true`。
  - `control`（`SessionControlSnapshot` JSON）：返回规范化的根树控制权快照（`controlState`、`controllerClientId`、`controllerDisplayName`、`controlEpoch` 等）。
- **错误码映射（`app/src/management_ws/session_commands.rs` 与 `clients/web/src/management/error-messages.ts`）**：
  - `"external_session_occupied"`：ACP 结构化检测到目标原生会话已被外部写入占用；不标记 `NativeUnrecoverable`，不清除既有展示快照或平台记录。
  - `"pure_memory_unimportable"`：来源当前既无标准重放（`standard_replay`）也无上下文恢复（`resume`），拒绝纳管并明确受限原因。
  - `"import_cleanup_unconfirmed"`：原生加载已发生但后续核验/持久化失败，且回滚关闭/释放资源尚未获得确认；保留所有权与容量占位直至确认清理，不误报成功或静默泄漏容量。
  - `"session_tree_unverified"`：直接导入子目标但根或父子血缘关系缺失/已删除/跨来源不可验证；拒绝实际加载，保留无加载只读查询。
  - `"session_capacity_full"`：超出 50 主会话名额且无法复用已有根树资源。
  - `"invalid_selection"` / `"unsupported_capability"` / `"protocol_failure"` / `"read_failed"` / `"node_stopping"`：复用既有精确错误分类。

### 3. ACP 协议能力、外部占用识别与 V1 加载

- **显式能力声明**：`app/src/adapters/acp/mod.rs` `Capabilities` 新增 `occupancy_detection: bool`（由 `strategy.rs` 仅在初始化 `agentCapabilities` 明确声明标准化占用检测能力字段时置 `true`，否则为 `false`）。
- **结构化外部占用识别**：`app/src/adapters/acp/transport/reader.rs` `Response::RemoteError { code, occupied }`、`app/src/application/native_dispatch/ports.rs` `NativeIncoming::RemoteError { rpc, code, occupied }` 与 `app/src/adapters/acp/native_dispatch.rs` 提取标准 JSON-RPC 占用错误信号（精确匹配协议错误码与结构化 `data.reason` 枚举，不做宽松文本猜测），映射为 `DispatchError::ExternalSessionOccupied` 与 `NativeProtocolFailure::ExternalSessionOccupied`。
- **禁止误标不可恢复**：在 `app/src/adapters/acp/native_views/replay.rs` 与 `app/src/application/native_dispatch/{source.rs,ports.rs}` 中，遇到外部占用错误时直接返回受阻错误，绝不调用 `observer.on_resume_rejected` 或写入 `remote_missing_keys`，确保外部 CLI 退出释放后同一原生会话仍可正常恢复。
- **V1 `loadSession` 与无列表回退**：在 `adapters/acp/native_dispatch.rs` 补齐 `Version::V1` 下 `standard_replay`（`loadSession`）平台恢复加载支持；当 `!capabilities.list` 且具备可恢复/重放能力时，服务端与 Web 均允许经显式 `sourceId + nativeSessionId` 路径执行 `session.import`，不依赖 `session/list` 返回结果。

### 4. 存储竞态修复与两阶段单飞协调（`SessionImportCoordinator`）

- **`product_targets` 并发幂等修复**：`app/src/session_storage/node_configuration/management.rs::register_target_inner` 必须在进入 SQLite 写事务（`BEGIN IMMEDIATE`）**内部**重新查询 `(source_id, native_id)` 已有记录并在一致时幂等返回，消除两客户端或两配置并发首次纳管同一原生会话时因先读后写导致的 `UNIQUE(source_id, native_id)` 竞态失败。
- **父子树血缘与 50 名额主树继承**：通过 `app/src/session_storage/session_tree.rs` 新增 `lookup_target_by_native` / `raw_session_parent` 查询，并在 `app/src/application/native_dispatch/source_tree.rs` 调用 `flush_source_tree_observations` 确保 SQLite 在途异步建边全部落盘后再校验子树。若目标为子会话，必须先解析并核验同源完整根树（`session_tree_records` + `capacity_tree`）；根已被删除或血缘不可验证时直接返回 `DispatchError::SessionTreeUnverified`，禁止触发加载。
- **Per-Root Singleflight 与零重复加载**：在 `app/src/application/import_session.rs` 实现 `SessionImportCoordinator`，以规范化根键 `(source_id, root_native_id)` 建立并发合并表：
  - **Phase 1（核验与单飞抢占）**：验证接入来源选区与恢复能力（拒绝 `pure_memory`）、刷新并核验树归属、以 `Singleflight` 协调同源同根并发请求（后续并发调用加入等待同一结果，`singleflightJoined = true`，跨配置仅发起**至多一次**加载 RPC 且仅占用最多 **1** 个主树槽位）。若目标已在节点平台存在活跃加载资源，优先原地核验并升级/同步状态，不新建第二个平台写入进程。
  - **Phase 2（加载、快照重同步、控制权与回滚）**：
    - `standard_replay` 可用时，触发一次并等待重放写库完成（`wait_pending_replay_persist` / `notify_synced_rebound`），在 `transcript-cache.sqlite3` 生成新代际快照反映外部 CLI 最新变更；仅有 `session/resume` 时跳过强制重放，保留既有展示快照并置 `syncOutcome = "snapshot_preserved_with_gap"`, `historyGap = true`。绝不从外部历史伪造平台 Run 或审批记录。
    - 如 `takeControl == true`，在加载完成后调用 `SessionControlCoordinator::claim_if_uncontrolled`（否则调用 `mark_loaded` / `update_root_target_id` 并 `inspect` 当前控制状态）；随后写入不含正文的纳管结果审计记录（`append_control_security_audit` 或对应管理审计）。
    - **加载后失败回滚**：Phase 2（加载后快照同步/持久化/控制权/测试故障注入钩子）若失败，当前所有者必须保留协调占位直到顺序完成 `capacity_closed`、`release_installed_target` 与 `SessionControlCoordinator::clear_on_capacity_closed`；关闭与释放未获确认时返回 `ImportError::CleanupUnconfirmed`（`"import_cleanup_unconfirmed"`），绝不删除原生历史或泄漏无人管资源。

### 5. Web 客户端分层架构与行预算控制

为遵守 Layer 0→3 单向无环依赖与全仓单 `.ts` 文件 `<= 650` 行硬约束（当前 `shared-view-controller.ts` 已 647 行、`source-session-controller.ts` 已 636 行、`management-workbench.ts` 已 633 行、`source-session-view.ts` 已 606 行）：
- **严禁编辑 `shared-view-controller.ts`**。
- **Layer 1（协议与传输）**：新增 `clients/web/src/management/session-protocol/import.ts` 声明请求/响应类型与守卫解析；在 `wire-codec.ts` `SHAPES` 注册 `"session.import"` 闭集校验；在 `session-protocol.ts` 仅新增 `+export` 转出行；扩展 `management/client.ts`（`importNativeSession`）与 `management/error-messages.ts`。
- **Layer 0 & 2（独立视图与控制器）**：新增 `clients/web/src/management/native-import-view.ts` 与 `clients/web/src/workbench/native-import-controller.ts`，独立承担：① 只读查看与显式平台纳管（含可选“若当前无主则同步取得控制权”勾选）双动作 UI；② 当来源 `!capabilities.list` 时显式提示列表受限并开放“按接入来源 + 原生 ID 导入”表单；③ 外部历史缺口徽标、并发占用检测可用/未知提示、`external_session_occupied` / `pure_memory_unimportable` / `import_cleanup_unconfirmed` 状态呈现。`source-session-view.ts`、`source-session-controller.ts` 与 `management-workbench.ts` 仅做最小接入委托，确保单文件稳定低于 650 行。

## Risks / Trade-offs

- **外部 CLI 无标准占用检测接口时并发双写风险**：部分 CLI 不上报外部占用信号；平台通过 `occupancy_detection == false` 时显式展示 `"no_occupancy_detection"` 并发风险提示，拒绝虚报安全。
- **加载后异步清理未完成引发短时容量占位**：若子进程关闭超时或关闭确认丢失，必须保留占位并返回 `"import_cleanup_unconfirmed"` 以防止后台孤儿进程残留与容量错账，待真实清理收敛后归还名额。
- **`codex-acp` 本地版本能力差异**：真实 Codex 节点环境或外部 CLI 占用/V1 接口支持随本地安装包版本而异；L6 真实 Codex E2E 以隔离 `CODEX_HOME` 实测真实行为，若受限于上游不支持的能力，如实记录已测子项与 `not-run` 原因。

## Migration Plan

- **数据库**：零 Schema 迁移；完全复用既有 `node.sqlite3`（`product_targets`、`node_session_parents`）与 `transcript-cache.sqlite3`（v2 代际快照），不新增未授权表或改写历史表结构。
- **幂等与兼容**：已存在的历史目标（通过列表读取或创建）首次通过 `session.import` 纳管时原地复用既有 `target_id`，不影响其既有展示快照或管理审计；只读预览路径与既有客户端协议零破坏。
- **回滚策略**：特性未推送前完全收敛于本地工作分支；运行期任何单次加载后故障由两阶段回滚状态机自动释放受管资源与控制权，不触碰外部原生文件。
