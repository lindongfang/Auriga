# Proposal: 实现 `session_rename` 持久幂等指令与会话摘要实时广播（B-01）

## Why

前置契约单 `#299`（`C-01`）已冻结 `session_rename` 跨端协议模型及控制面 `SessionWriteToken` 占位入口，现需承接 GitHub Issue `#301`（`B-01`，Track B 1/8）打通 `session_rename` 的控制面鉴权、标题归一化脱敏、持久幂等执行与 `WatchTopic::SessionsSummary` 实时广播闭环，以零 `clients/*` 改动支撑下游 `#310`（`F-03`）独立并行联调。

## Success Criteria

- **SC1（持久幂等与标题归一化脱敏）**：`CommandPayload::SessionRename` 维持 `CommandDurability::Persistent` 归类；控制面将 `None`、空串或纯空白标题归一化为 `None`（恢复默认路径派生展示），裁剪合法标题首尾空白，并拒绝超长（`> 200` 字符或 `> 1024` UTF-8 字节）及含控制字符标题（返回 `InvalidRequest`）；错误处理、`Debug` 与审计路径绝不泄露用户标题原文。
- **SC2（严格写权限门禁、状态防护与零进程广播）**：控制面对 `SessionRename` 强制校验 `SessionWriteToken`（`LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`），拒绝空白、`NotFound` 或正在并发硬删除的 `sessionId`（返回 `InvalidRequest`）；调用 `ControlStore::update_session_title` 成功后同步递增全局 `WatchTopic::SessionsSummary` 修订号并向在线订阅者推送最新 `SessionSummary`，全程零 Harness 子进程拉起。
- **SC3（跨连接幂等重放、实时推送与物理隔离边界）**：经共享 `ingress` 入口验证同一 `(clientId, requestId)` 同参数在持久窗口内（含跨重启）直接重放不重复写库、同键异参返回 `InvalidRequest`（幂等冲突），跨连接 `WatchTopic::SessionsSummary` 实时收到更新；全变更严格保持零 `clients/*` 文件改动与现有依赖单向门禁全绿。

## What Changes

- **控制面标题归一化与持久幂等边界（`crates/control-plane/src/domain/ops.rs`）**：保留 `SessionRename` 的 `CommandDurability::Persistent` 分类，新增标题长度/控制字符校验常量与 `normalize_session_title` 纯函数。
- **删除守卫内部只读查询与 `session_rename` 闭环实现（`crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/app/mod.rs`）**：开放 `SessionHub::is_deleting_session` 供同 crate 控制面校验；提取共享 `build_session_summary` 辅助方法；将 `ControlPlaneApp::session_rename` 占位实现替换为完整的参数校验、并发硬删除拦截、`ControlStore::update_session_title` 持久化、全局 `WatchTopic::SessionsSummary` 广播与 `SessionSummary` 组装返回。
- **控制面单元测试与端到端回归（`crates/control-plane/src/tests.rs`、`crates/control-plane/src/m2_tests.rs`）**：同步更新既有 `C-01` 占位断言，新增覆盖写权限矩阵、标题归一化与脱敏、并发删除/不存在拦截、零 Harness 拉起、持久幂等重放/跨重启、同键异参冲突与跨连接 `SessionsSummary` 实时推送的单元测试及 `ingress` 联调测试。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `session-execution`: 新增 `session_rename` 持久幂等执行、标题归一化脱敏、并发硬删除拦截、零进程拉起与 `WatchTopic::SessionsSummary` 实时广播行为规范。
- `client-protocol`: 将 `session_rename` 既有需求中的后端占位状态修订为控制面实际执行并返回最新 `SessionSummary`（其余未就绪指令与参数仍维持 `CapabilityUnsupported` 占位保护）。

## Impact

- **受影响代码模块**：仅限 `crates/control-plane/src/domain/ops.rs`、`crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/app/mod.rs` 及控制面测试文件（`crates/control-plane/src/tests.rs`、`crates/control-plane/src/m2_tests.rs`）；零 `clients/*` 文件改动、零 `crates/contract` 线格式改动、零 `crates/host` 业务代码改动。
- **前置与协同关系**：依赖已合入 `main` 的 `#299`（`C-01`）；2A 配对最小角色降级已独立拆至 `#315`（`B-08`），本单保持单一职责；协同支撑 `#310`（`F-03` 侧栏重命名弹窗）。

## Exploration

- **用户已确认需求**：通过 GitHub Issue `#301`（`[B-01]`）明确承接 `#299`（`C-01`）实现 `session_rename` 持久幂等、标题空白归一化、超长校验、脱敏、`SessionWriteToken` 鉴权与 `WatchTopic::SessionsSummary` 实时广播，且严格零 `clients/*` 文件改动（2A 配对降级拆至 `#315` `B-08`）。
- **代码基线核实**：`origin/main` 已包含 PR `#317`（`0d434d0d44c1152780f16f2d6cb2486a7ec43d20`），`ControlStore::update_session_title` 在 `InMemoryControlStore` 与 `SqliteControlStore` 中均已就绪，`SessionRenameParams` / `SessionSummary` 自定义脱敏 `Debug` 已在 `crates/contract` 就绪。
- **术语与 ADR 复核**：已核对 [领域术语表](../../../../docs/architecture/glossary.md)（`SessionActor`、能力凭证令牌、响应式通信三原语 `Command / Watch / CursorStream`）与现有架构决策，无新增架构级决策或术语变更，无需新增 ADR。
