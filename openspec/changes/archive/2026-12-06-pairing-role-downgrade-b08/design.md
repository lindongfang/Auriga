# Design

## Context

`C-01`（PR `#317`）已在 `auriga-contract` 中为 `PairingRequestDecideParams` 扩展了 `granted_role: Option<RemotePeerRole>`，同时在 `ControlPlaneApp::pairing_request_decide` 预置了临时占位保护（所有 `Some(_)` 均返回 `CapabilityUnsupported`，`Some(Unknown)` 返回 `InvalidRequest`）。当前在 `crates/control-plane/src/domain/trust.rs` 中，`PendingPairingRegistry::finalize_approved_decision` 仍将 `DecidedPairingEntry.role` 固定写入待审请求原始申请角色 `snapshot.role`；且 `crates/host/src/bin/auri.rs` 将 `--role` 与 `--request-id` 视为互斥参数，无法在命令行对 2A 待审请求执行最小权限降级。产品背景与范围见 `proposal.md`。

## Goals / Non-Goals

**Goals:**
- 在 `domain::trust` 落地权威、纯函数的单向角色降级裁决矩阵 `resolve_pairing_granted_role`；
- 确保 2A 批准降级后，持久化带签名信任账本 `paired_devices`、`TrustGate` 内存授权、`WatchTopic::PairedDevices` 推送、`approved_device.role` 回显与 `PendingPairingRegistry` 远端轮询缓存四处角色完全一致；
- 在 `ControlPlaneApp::pairing_request_decide` 入口前置拦截 `Some(Unknown)` 与 `approve == false` 附带 `granted_role` 的请求；
- 在 `auri device approve --request-id <ID>` 支持可选 `--role <client|notifier>`，保留原有 TTY 人工输入 `APPROVE` 与防越权校验；
- 保持零 `clients/*` 改动、零新外部依赖与零 `auriga-remote-gateway` 改动。

**Non-Goals:**
- 不修改 `crates/contract`、`clients/*`、`schemas/protocol/v1/` 或 `crates/remote-gateway`；
- 不支持将 `Notifier` 提级为 `Client`，不支持审批通过后动态改角色（已有重配对链路处理）；
- 不支持非交互式跳过 `APPROVE` 确认口令。

## Decisions

### 1. 信任域单向降级裁决矩阵（`crates/control-plane/src/domain/trust.rs`）

新增公共纯函数 `resolve_pairing_granted_role`：

```rust
pub fn resolve_pairing_granted_role(
    requested_role: RemotePeerRole,
    approve: bool,
    granted_role: Option<RemotePeerRole>,
) -> Result<Option<RemotePeerRole>, ContractErrorCategory>
```

裁决矩阵（全部失败情形一律返回 `Err(ContractErrorCategory::InvalidRequest)`）：
- `approve == false`：
  - `granted_role == None` → `Ok(None)`
  - `granted_role == Some(_)` → `Err(InvalidRequest)`（拒绝请求不允许携带授予角色）
- `approve == true`：
  - `requested_role == Unknown` → `Err(InvalidRequest)`
  - `(Client, None | Some(Client))` → `Ok(Some(Client))`
  - `(Client, Some(Notifier))` → `Ok(Some(Notifier))`（合法单向最小权限降级）
  - `(Notifier, None | Some(Notifier))` → `Ok(Some(Notifier))`
  - `(Notifier, Some(Client))` → `Err(InvalidRequest)`（严禁越权提级）
  - `(_, Some(Unknown))` → `Err(InvalidRequest)`（安全枚举未知值失败关闭）

备选对比：若仅在 `ControlPlaneApp` 内联 `match`，则 CLI 本地预检（在终端要求用户输入 `APPROVE` 前拦截明显越权提级）需重复一份角色降级逻辑。将 `resolve_pairing_granted_role` 放在 `domain::trust` 供控制面与 `device_cli` 共用，可实现单一权威规则且消除重复逻辑。

### 2. 批准后轮询状态同步（`PendingPairingRegistry::finalize_approved_decision`）

修改 `PendingPairingRegistry::finalize_approved_decision` 签名，显式接收实际生效角色：

```rust
pub fn finalize_approved_decision(
    &self,
    snapshot: PendingPairingRecord,
    granted_role: RemotePeerRole,
) -> Result<PairingRequestStatusWire, ContractErrorCategory>
```

- 入口防御性校验：若 `granted_role == RemotePeerRole::Unknown`，立即返回 `Err(ContractErrorCategory::InvalidRequest)`（不移出队列）。
- 写入 `DecidedPairingEntry { role: granted_role, status: PairingRequestStatusWire::Approved, ... }`。
- `crates/host/src/remote_gateway_adapter.rs` 的 `poll_pairing_request` 已原样返回 `PairingPollOutcome.role`，因此对端调用 `GET /api/access/v1/pairing-requests/:id` 将直接拿到实际生效的 `Notifier` 角色，无需修改远程网关。

### 3. 控制面裁决流与锁顺序（`crates/control-plane/src/app/mod.rs`）

`ControlPlaneApp::pairing_request_decide` 执行顺序：
1. **入口前置失败关闭（取锁与查待审之前）**：若 `matches!(params.granted_role, Some(RemotePeerRole::Unknown))` 或 `(!params.approve && params.granted_role.is_some())`，立即返回 `Err(ContractErrorCategory::InvalidRequest)`。该设计与 `PROT-032` 入口前置保护契约保持一致。
2. **持 `trust_write_lock` 原子读取与校验**：读取 `pending = self.pending_pairings.get_pending_for_decision(&params.request_id)?`（不提前移出队列）。
3. 调用 `resolve_pairing_granted_role(pending.role, params.approve, params.granted_role)?`：若发生 `Notifier -> Client` 越权提级，直接返回 `Err(ContractErrorCategory::InvalidRequest)`，原 `Pending` 记录完好保留在待审队列中，持久化账本零写入。
4. **批准路径（`approve == true`）**：以 `role: effective_role` 构造 `DeviceApproveParams` 调用 `self.device_approve_holding_lock(admin, ...).await?`（完成 `paired_devices` ES256 节点签名落库、`TrustGate` 内存中设备登记更新与 `session_hub.notify_watch_updated()` 推送 `WatchTopic::PairedDevices`），成功后再调用 `self.pending_pairings.finalize_approved_decision(pending, effective_role)?` 更新轮询缓存，返回 `PairingRequestDecidedResult { request_id, status, approved_device: Some(summary) }`。
5. **拒绝路径（`approve == false`）**：调用 `self.pending_pairings.mark_decided(&params.request_id, false)?` 返回 `approved_device: None`。

权限门禁：所有 `CommandPayload::PairingRequestDecide` 均经 `dispatch_device_admin_command` 检查 `grant.admin_token()`，仅 `LocalOwner` 与 `LocalAdmin` 可达，`RemoteClient` / `RemoteNotifier` 统一返回 `Unauthorized`。

### 4. CLI 在线审批支持可选 `--role`（`crates/host/src/device_cli.rs` & `crates/host/src/bin/auri.rs`）

- `crates/host/src/device_cli.rs`：
  - 新增 `pub fn approve_pending_with_role_and_terminal(data_dir: &Path, request_id: &str, granted_role_raw: Option<&str>, is_terminal: bool, reader: &mut dyn BufRead, writer: &mut dyn Write) -> Result<PairingRequestDecidedResult, String>`；
  - 保留原 `pub fn approve_pending_with_terminal(...)` 签名以向后兼容现有调用方，内部直接委托 `approve_pending_with_role_and_terminal(..., None, ...)`；
  - 流程：校验非空 `request_id` → 校验并规范化 `granted_role_raw`（仅 `"client"` / `"notifier"`，空或其它值立即报错）→ 校验 `is_terminal`（非 TTY 立即报错）→ 拉取待审列表匹配 `request_id` → 本地调用 `resolve_pairing_granted_role(target.role, true, granted_role)` 拦截越权提级（避免在越权场景还提示用户输入 `APPROVE`）→ 在终端打印请求标识、设备标识、申请角色、实际授予角色（降级时明确标注 `[最小权限降级]`）及完整指纹 → 读取并严格校验 `APPROVE` → 发送 `PairingRequestDecideParams { request_id, approve: true, granted_role }`。
- `crates/host/src/bin/auri.rs`：
  - 修改 `dispatch_device_subcommand` 中 `approve` 分支：仅 `opts.device_id.is_some() || opts.pubkey.is_some()` 视为与 `--request-id` 互斥的手动参数，允许 `--request-id <ID>` 与可选 `--role <client|notifier>` 组合使用；
  - `run_device_approve_pending` 将 `opts.role.as_deref()` 传入 `device_cli::approve_pending_with_role_and_terminal`；
  - 同步更新 `help_text()` 中的 `--role` 与 `--request-id` 说明及 `auri.rs` 参数解析单元测试。

## Risks / Trade-offs

- **旧有 C-01 测试断言调整** → `crates/control-plane/src/tests.rs` 中的 `prot_030_031_032_c01_control_plane_stubs_durability_and_guards` 原预期 `granted_role: Some(Client | Notifier)` 返回 `CapabilityUnsupported`。由于本变更正式实现该能力，需同步更新该测试及 `client-protocol` 规格/长期测试 `PROT-032`，保留 `Some(Unknown)` 与 `approve: false` 非空 `granted_role` 的入口前置 `InvalidRequest` 检查以及 Worktree `CapabilityUnsupported` 断言。
- **异步写库成功但内存锁更新失败** → 保持既有的“先持久化写库、再激活 `TrustGate`、最后 `finalize_approved_decision`”顺序，并在 `trust_write_lock` 互斥锁保护下串行执行，避免与设备撤销/重配对交错导致状态撕裂。
