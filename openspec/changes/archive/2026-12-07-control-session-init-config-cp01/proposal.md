# 打通创建期初始模型/权限配置透传并收敛 10 分钟自然空闲卸载策略

## Why

`C-01` 契约冻结与 `B-03` 运行期配置切换落地后，`ControlPlaneApp::session_create` 仍保留对初始 `model` 与 `permission_mode` 返回 `CapabilityUnsupported` 的临时占位守卫，导致新建会话无法在零子进程开销下携带初始配置；同时单会话进程默认 `3600s` 的自然空闲卸载阈值偏长，需收敛至 `600s`（10 分钟）以兼顾大模型 5 分钟 Prompt Cache 命中率与默认 `SessionProcess` 轨道（`pi`、`agy`）的后台闲置内存自动释放。

## Success Criteria

- **用户原始要求与范围（Issue #341 `[CP-01]`，Wave 1，Refs #271）**：
  - 打通 `session_create` 初始 `model` 与 `permission_mode` 全链路闭环（创建期零子进程前置校验、冷态摘要即时回显、首次唤醒同步与未探测标准 ACP 兜底复核及失败原子回收）；
  - 将 `SessionResourcePolicy` 默认 `idle_reclaim_seconds` 由 `3600` 下调为 `600`（10 分钟），保持活跃运行、未决权限审批、未决结构化提问与排队提示词期间绝不被空闲卸载误杀。
- **硬约束与边界红线**：
  - 保持 `crates/control-plane/src/ports/harness.rs` 窄端口签名向后兼容；
  - 零修改 `crates/host` 生产代码、`crates/harness-driver`、`crates/contract` 与 `clients/*`，零 SQLite Schema 变更；
  - 经用户明确确认，允许同步更新既有硬编码 `3600` 的回归测试断言（`crates/control-plane/src/m2_tests.rs`、`crates/host/tests/m2_lifecycle_external_backup.rs:320`）与运行质量基线表（`docs/architecture/operations.md:61`），确保单包与全工作区门禁全绿且与 Wave 1 并发工作树（#338、#339、#340）零文件冲突。
- **非目标（Non-Goals）**：
  - 不修改线上协议契约（`auriga-contract` / `contract.ts` / JSON Schema）或前端工作台组件（由同波次 #339 `FE-01` 与 Wave 3 #343 `CLN-01` 负责）；
  - 不在本单物理移除 `session_prewarm`、并发池或风控熔断残余契约（统一由 Wave 3 #343 `CLN-01` 清退）；
  - 不在创建期预先拉起任何 ACP 或原生 Harness 子进程。
- **可验证成功判据**：
  - `SC1`：`session_create` 移除 `CapabilityUnsupported` 临时占位守卫，强制校验 `SessionWriteToken`（`LocalAdmin` / `RemoteNotifier` 返回 `Unauthorized`）并维持 `CommandDurability::Persistent` 幂等重放与同键异参冲突拦截；
  - `SC2`：`session_create` 传入非 `None` 的 `model` 或 `permission_mode` 时，空白字符串直接返回 `InvalidRequest`；在零子进程拉起前提下读取 `harness_port.capabilities(&harness_id)`，对已知候选枚举越界返回 `InvalidRequest`、对已确认不支持该维度的驱动（如 `Native` 空枚举或已完成握手发现但无 `permissionModes` 的 ACP 驱动）返回 `CapabilityUnsupported`；合法初始配置写入 `SessionHub.session_configs` 并同步填充 `configured_*` 与 `display_*`，冷态下经 `SessionList` 与 `WatchTopic::SessionsSummary` 即时准确回显（且跨 Actor 卸载不丢失）；
  - `SC3`：新建会话首次通过 `ensure_harness_ready()` 建立底层连接时，对创建时尚未探测能力的 `StandardAcp` 会话先对照握手返回的 `opened.session_capabilities` 复核已配置维度合法性，随后自动调用 `opened.handle.set_session_config(...)` 下发配置；若复核或下发失败，立即调用 `opened.handle.shutdown().await` 原子回收受管进程组并返回对应错误分类，保持零 `native_session_id` 脏绑定、零时间线脏写与零半初始化句柄残留；
  - `SC4`：`DEFAULT_IDLE_RECLAIM_SECONDS` 与 `SessionResourcePolicy::default().idle_reclaim_seconds` 收敛为 `600`（`0` 仍关闭自动卸载），且 `can_idle_shutdown_now()` 严格保护 `active_run_id`、`pending_approvals`、`elicitations` 与 `queued_prompts` 四类活跃/待决状态不被空闲定时器误卸；
  - `SC5`：`cargo test -p auriga-control-plane --locked`、`cargo clippy -p auriga-control-plane --all-targets --all-features --locked -- -D warnings`、`npm run check:rust` 与 `npm run check:spec` 全部退出码为 `0`。

## What Changes

- 移除 `ControlPlaneApp::session_create` 对非空 `params.model` / `params.permission_mode` 的 `CapabilityUnsupported` 占位拦截，将可选 `model` 与 `permission_mode` 传入 `SessionHub::create_session_with_worktree`。
- 在 `crates/control-plane/src/domain/session_config.rs` 提炼创建期零子进程初始配置校验与唤醒后能力复核辅助函数，统一归一化首尾空白、拦截空白串、区分“已知能力枚举 / 明确不支持空维度 / 未探测 `StandardAcp` 延迟复核”三态语义。
- 在 `SessionHub::create_session_with_worktree` 落库前执行初始配置前置校验（非法请求零落库、零创建 Worktree、零拉起进程），落库后写入 `SessionHub.session_configs` 与初始 `SessionActor` / `SessionLiveSummary` 并触发 `WatchTopic::SessionsSummary` 修订递增。
- 在 `ActorContext::ensure_harness_ready` 中将握手后能力复核与 `opened.handle.set_session_config(...)` 收口至 `bind_native_session_id` 持久化副作用之前，失败时立即 `opened.handle.shutdown().await` 回收受管进程组且零脏写。
- 将 `DEFAULT_IDLE_RECLAIM_SECONDS` 从 `3600` 下调为 `600`，同步对齐 [operations.md](../../../../docs/architecture/operations.md) 基线表及关联回归测试断言，补充未决 `elicitation` 防空闲误卸与创建期全矩阵单元测试。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `session-execution`: 新增会话创建期初始模型与权限模式零子进程校验、冷态回显及首轮唤醒复核同步需求；将人工交互会话默认空闲静默卸载阈值（及空预热回退标准阈值）由 `3600` 秒修订为 `600` 秒，并显式纳入待决结构化提问防误卸保护。
- `client-protocol`: 修订会话重命名与运行配置动态切换契约中关于 `SessionCreateParams` 可选 `model` / `permissionMode` 的控制面行为，从临时 `CapabilityUnsupported` 占位更新为真实授权、语法与能力校验生效。

## Impact

- **控制面实现与测试**：`crates/control-plane/src/domain/session_config.rs`、`crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/app/mod.rs`、`crates/control-plane/src/tests.rs`、`crates/control-plane/src/m2_tests.rs`。
- **跨包回归测试与文档对齐**：`crates/host/tests/m2_lifecycle_external_backup.rs`（仅第 320 行默认阈值断言 `3600 -> 600`）、`docs/architecture/operations.md`（仅第 61 行基线表 `3600 s -> 600 s`）；控制面单测 `crates/control-plane/src/tests.rs:346` 亦随控制面写范围同步更新为 `600`。
- **协议、端口与存储兼容性**：`ports/harness.rs` 窄端口签名向后兼容（保留 `SessionHub::create_session` 原有签名委托），`auriga-contract` / TypeScript / JSON Schema 线格式零变更，`control.db` 与 `transcript.db` 零 Schema 变更。
- **跨变更协同**：与 Wave 1 同波次 #338（`HD-01`）、#339（`FE-01`）、#340（`HA-01`）写范围正交无重叠；跨模块总览文档（`README.md`、`docs/architecture/decisions.md`）按主线 #271 排期统一留待 Wave 3 #343（`CLN-01`）收口。

## Exploration

- **用户确认依据 1（任务范围）**：用户指定在新分支推进 Issue #341（`[CP-01]`），需求边界、错误分类映射与验收判据已在 Issue 正文中明确给出。
- **用户确认依据 2（既有 `3600s` 硬编码断言与基线表边界消歧）**：勘察发现 `crates/control-plane/src/tests.rs:346`、`crates/control-plane/src/m2_tests.rs`、`crates/host/tests/m2_lifecycle_external_backup.rs:320` 与 `docs/architecture/operations.md:61` 硬编码了旧默认值 `3600`，其中 `crates/host/tests/m2_lifecycle_external_backup.rs:320` 与 Issue 正文“零修改 `crates/host`”字面红线存在全仓门禁冲突。经向用户明确提问确认，用户选定推荐方案：**同步将 `m2_tests.rs`、`m2_lifecycle_external_backup.rs:320` 与 `operations.md:61` 更新为 `600s`（`tests.rs:346` 在控制面写范围内一并更新），保持 `crates/host` 生产代码零改动且全仓测试与 CI 全绿**。
- **术语与架构决策复核**：复核 [glossary.md](../../../../docs/architecture/glossary.md) 与 [decisions.md](../../../../docs/architecture/decisions.md)，本变更完全沿用既有 `SessionActor`、`HarnessCapabilities`、`DriverTrack`、`Elicitation` 等标准术语，属于 `ADR-0017` 会话空闲策略参数调优与 `C-01`/`B-03` 控制面既定契约补齐，无需新增领域术语或新 ADR。
