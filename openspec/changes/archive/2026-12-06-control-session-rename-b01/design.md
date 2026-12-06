# Design: `session_rename` 持久幂等指令与会话摘要实时广播（B-01）

## Context

- 前置契约 `C-01`（`#299`）已合入 `main`：`auriga-contract` 已定义 `SessionRenameParams`（含自定义脱敏 `Debug`）、`CommandPayload::SessionRename`、`CommandResponse::SessionRename(SessionSummary)` 及 `SessionSummary` 的自定义脱敏 `Debug`；`auriga-control-plane` 已在 `domain::ops::command_durability` 将 `SessionRename` 归类为 `CommandDurability::Persistent`，并在 `app/mod.rs` 经 `dispatch_session_write_command` 强制要求 `SessionWriteToken` 接入 `session_rename` 占位入口。
- 持久化适配器 `InMemoryControlStore::update_session_title` 与 `SqliteControlStore::update_session_title` 均已在 `main` 就绪（校验非空 `session_id`、更新 `title` 与 `updated_at_ms`、会话不存在返回 `ControlStoreError::NotFound`）。
- 业务动机与范围见 [proposal.md](proposal.md)。

## Goals / Non-Goals

**Goals:**
- 完成 `ControlPlaneApp::session_rename` 端到端业务闭环：入口前置校验（非空 `session_id`、非硬删除态、标题归一化与上限校验）→ `ControlStore::update_session_title` 原子持久化 → 全局 `WatchTopic::SessionsSummary` 修订号递增广播 → 复用共享构建逻辑组装返回最新 `SessionSummary`。
- 保证全程零 Harness 子进程拉起（同时支持冷会话、热会话与已归档会话）、零敏感标题原文泄漏（错误文本固定静态中文描述，调试输出受 `auriga-contract` 脱敏护栏保护，不写入公开审计账本）。

**Non-Goals:**
- 不修改任何 `clients/*` 文件（前端重命名弹窗由 `#310` `F-03` 在独立分支推进）。
- 不修改 `crates/contract` 线上线格式或 `schemas/protocol/v1/`。
- 不在本单实现 `session_config_update`、Worktree 或 2A 配对降级（分别归属 `B-02`–`B-08`）。
- 不因重命名触发下行 Harness 原生会话元数据改写或冷启动子进程（标题仅由 Auriga 控制面 `control.db` 权威托管）。

## Decisions

### 1. 标题归一化与安全校验边界（`crates/control-plane/src/domain/ops.rs`）

- 新增领域常量与纯函数：
  - `pub const MAX_SESSION_TITLE_CHARS: usize = 200;`
  - `pub const MAX_SESSION_TITLE_BYTES: usize = 1024;`
  - `pub fn normalize_session_title(raw: Option<String>) -> Result<Option<String>, ContractErrorCategory>`
- 归一化规则（纯函数、零副作用）：
  1. `None` 直接返回 `Ok(None)`；
  2. 对 `Some(s)` 执行 `s.trim()`：若 `trimmed.is_empty()`（涵盖 `""`、空格、制表符、全角空白等空白串），返回 `Ok(None)`（语义等价于清空用户自定义标题、恢复默认路径派生展示）；
  3. 对非空 `trimmed` 校验：先以 `trimmed.len() > MAX_SESSION_TITLE_BYTES` 快速拦截超大负载（`O(1)` 字节上限防御），再校验包含控制字符（`trimmed.chars().any(char::is_control)`，覆盖 `\n`、`\r`、`\0`、`\x1b` 等）或字符数 `trimmed.chars().count() > MAX_SESSION_TITLE_CHARS`，任一触发均返回 `Err(ContractErrorCategory::InvalidRequest)`；
  4. 合法则返回 `Ok(Some(trimmed.to_owned()))`。
- 取舍说明：按 UTF-8 编码规范单字符至多 `4` 字节，`200` 字符合法串至多占用 `800` 字节，因此 `MAX_SESSION_TITLE_CHARS`（`200`）恒先于 `MAX_SESSION_TITLE_BYTES`（`1024`）生效；保留 `1024` 字节常量用于 O(1) 体积防御兜底（避免超长输入进入 `chars().count()` 遍历），同时在进入 `spawn_blocking` 写库前先执行纯内存裁剪与校验，不将 `trimmed` 标题原文放入任何 `Err` 文案或日志。

### 2. 并发硬删除防竞态与存储写入（`domain/session_hub.rs` 与 `app/mod.rs`）

- 将 `SessionHub::is_deleting_session(&self, session_id: &str) -> Result<bool, ContractErrorCategory>` 从私有提升为 `pub(crate)`。
- `ControlPlaneApp::session_rename` 执行顺序：
  1. 校验 `params.session_id.trim().is_empty()` → `Err(ContractErrorCategory::InvalidRequest)`；
  2. 校验 `self.session_hub.is_deleting_session(&params.session_id)?` → 若为 `true` 返回 `Err(ContractErrorCategory::InvalidRequest)`（与并发硬删除窗口保持一致，避免删库瞬间发生无意义写库并触发虚假广播）；
  3. 调用 `normalize_session_title(params.title)?`；
  4. 使用 `tokio::time::timeout(Duration::from_secs(5), spawn_blocking(...))` 在阻塞池内同步执行：
     - `let updated = store.update_session_title(&sid, normalized_title, now_ms)?;`（会话不存在时由 `ControlStoreError::NotFound` 自动映射为 `ContractErrorCategory::InvalidRequest`）；
     - `let ws_path = store.get_workspace(&updated.workspace_id)?.map_or_else(String::new, |w| w.canonical_path);`
  5. 存储提交成功后立即调用 `self.session_hub.notify_watch_updated()` 递增全局观察通道修订号，驱动 `ingress::session::run_watch_subscription_task` 向所有已订阅 `WatchTopic::SessionsSummary` 的客户端异步刷新并下发增量快照；
  6. 从内存读取 `live = self.session_hub.live_summaries().get(&updated.session_id).copied()` 与 `capabilities = self.harness_port.capabilities(&updated.harness_id).await`（纯配置读取，零子进程拉起），调用共享辅助方法返回最新 `SessionSummary`。

### 3. 共享 `build_session_summary` 辅助方法与已归档会话行为

- 从 `ControlPlaneApp::load_session_summaries` 提取私有方法 `build_session_summary(&self, record: SessionRecord, workspace_path: String, live: Option<SessionLiveSummary>, capabilities: HarnessCapabilities) -> SessionSummary`，由 `load_session_summaries` 与 `session_rename` 共用，避免未来在 `SessionSummary` 扩展 `model`/`permissionMode`/Worktree 字段时出现双份构造漏改漂移。
- 已归档会话（`archived == true`）：允许合法写权限端执行重命名并返回携带最新 `title` 且 `archived: true` 的 `SessionSummary`；由于 `WatchTopic::SessionsSummary` 默认仅订阅未归档会话（`load_session_summaries(false)`），`ingress` 在计算 `next_state == last_state` 时会自动抑制无变更帧广播，不会污染未归档观察端。

### 4. 幂等性与脱敏护栏

- 幂等性复用既有 `ControlPlaneApp::execute_idempotent_command` → `TwoTierIdempotencyService` 链路：由于 `SessionRename` 已归类为 `CommandDurability::Persistent`，同一 `(clientId, requestId)` + 同参数在持久窗口（24h / 单客户端 512 条，含控制面重建重启）内直接从 `control_store` 读取缓存 `CommandOutcome` 重放，不再调用 `session_rename` / `update_session_title`；同 `requestId` 不同 `title` 或 `sessionId` 时，`command_payload_sha256` 指纹不一致，返回 `IdempotencyConflict`（`ContractErrorCategory::InvalidRequest`）。
- 注：幂等重放比对基于原始请求规范 JSON SHA-256（如 `title: None` 与 `title: Some("  ")` 虽然归一化语义相同，但请求载荷不同按协议视为不同参数触发冲突检测，符合 `TwoTierIdempotencyService` 统一契约）。
- 脱敏保护：`app/mod.rs` 对 `session_rename` 的错误统一经 `map_outcome(..., "重命名会话失败")` 返回静态中文描述；`SessionRenameParams` 与 `SessionSummary` 已有 `auriga-contract` 自定义脱敏 `Debug` 隐匿 `title` 与路径。

## Risks / Trade-offs

- [并发执行 `session_rename` 与 `session_delete_hard` 极短交错窗口] → `is_deleting_session` 拦截先到删除守卫；若删除线程在 `update_session_title` 后删库，后续 `notify_watch_updated()` 重算 `load_session_summaries` 仍以 `control.db` 为真源，不会向订阅端下发已删会话幽灵条目。
- [既有 `C-01` 单元测试 `prot_030_031_032_c01_control_plane_stubs_durability_and_guards` 原先断言 `session_rename` 返回 `CapabilityUnsupported`] → 随着 `B-01` 正式落地，需同步更新该占位断言（改为对不存在 `session_id` 返回 `InvalidRequest`，并保留 `LocalAdmin`/`RemoteNotifier` 越权返 `Unauthorized` 与 `session_config_update` 占位断言），确保规格、测试与实现三方一致。
- [`tokio::task::spawn_blocking` 与 `InMemoryControlStore` / `SqliteControlStore` 一致性] → `SqliteControlStore::update_session_title` 已在 `crates/host/tests/storage_integration.rs` 验证，本次回归同时重跑 `storage_integration` 确认零偏差。
