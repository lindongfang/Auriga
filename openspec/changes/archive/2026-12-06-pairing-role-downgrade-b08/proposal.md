# 2A 待审配对请求最小权限角色降级与越权提级拦截（B-08）

## Why

前置契约单 `#299`（`C-01`）已为 `PairingRequestDecideParams` 扩展了可选 `grantedRole` 字段，但控制面目前仅以占位方式拒绝所有非空 `grantedRole`，管理 CLI 也不支持在审批在线待审 2A 配对请求时指定降级角色。为给前端设置中心 `#314`（`F-07`）与管理 CLI 提供真实安全的最小权限裁决能力，需要在信任域和控制面落地严格单向降级与越权提级拦截。

## Success Criteria

- **SC1（严格单向降级与原角色保持）**：当 `granted_role` 为 `None` 或等于待审请求原始申请角色 `requested_role` 时，按原申请角色入账；当 `requested_role == Client` 且 `granted_role == Some(Notifier)` 时，允许按最小权限降级写入带节点签名的持久化信任账本，在 `approved_device.role` 回显 `Notifier`，通过 `WatchTopic::PairedDevices` 广播实际授予角色，并使配对端轮询 `poll_pairing` 准确感知实际获授 `Notifier` 角色。
- **SC2（硬拒绝越权提级与非法角色）**：当 `requested_role == Notifier` 而 `granted_role == Some(Client)` 时，必须硬拒绝并返回 `ContractErrorCategory::InvalidRequest`（严禁将仅申请通知权限的设备越权提级为完全控制端，且不得消费或破坏原待审请求）；当 `granted_role` 为 `Some(RemotePeerRole::Unknown)` 或在拒绝配对（`approve == false`）时携带非空 `granted_role` 时，严格执行失败关闭并返回 `InvalidRequest`。
- **SC3（门禁权限、握手范围锁定与脱敏）**：`pairing_request_decide` 仅限持 `LocalAdminToken`（`LocalOwner` / `LocalAdmin`）调用，远程端（`RemoteClient` / `RemoteNotifier`）调用一律返回 `Unauthorized`；降级批准后的设备发起真实 Direct TLS 1.3 WSS 握手时，`WelcomeFrame.grantedScope` 严格锁定为 `RemoteNotifier`（自报 `RemoteSessionClient` 被拒），且无法调用任何会话读写指令；日志与公开错误严禁泄露 `pairingToken`、`pollToken` 或紧凑 JWS。
- **SC4（CLI 在线审批可选角色降级）**：`auri device approve --request-id <ID>` 支持可选 `--role notifier`（及显式同角色 `--role client` / `--role notifier`）执行在线最小权限降级，拦截非法 `--role` 与越权提级，在终端清晰回显申请角色与实际授予角色，并保持真实交互式终端（TTY）人工精确键入 `APPROVE` 的防绕过红线不变。
- **SC5（边界与依赖约束）**：仅修改控制面信任域/应用层与宿主 CLI 及对应测试文件，**零 `clients/*` 文件改动**，**零新增外部依赖**，不修改 `auriga-remote-gateway`（确认已透传 `poll_pairing` 返回的 `role`）。

## What Changes

- 在 `auriga-control-plane` 信任域新增待审配对请求角色降级裁决函数 `resolve_pairing_granted_role`，强制执行单向最小权限降级矩阵与失败关闭校验；更新 `PendingPairingRegistry::finalize_approved_decision` 写入实际授予角色，使 `poll_request` 准确反馈降级后的角色。
- 在 `auriga-control-plane` 应用层 `pairing_request_decide` 中移除 C-01 临时占位拒绝，在入口前置拦截 `Unknown` 与 `approve == false` 附带 `grantedRole` 后，持锁原子执行单向角色校验、签名写库、`TrustGate` 激活、`PairedDevices` 广播与轮询缓存更新。
- 在 `auriga-host` 的 `device_cli` 与 `auri` CLI 中扩展 `device approve --request-id <ID>` 以支持可选 `--role <client|notifier>` 参数，保留向后兼容导出签名与 TTY 强确认红线，同步补齐控制面单测与宿主端到端集成测试。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `device-trust`: 新增 2A 待审配对请求最小权限单向角色降级、越权提级硬拦截、轮询角色同步、握手作用域锁定与 CLI 在线降级审批行为契约。
- `client-protocol`: 更新既有 `Git Worktree 隔离生命周期字段与 2A 配对最小权限降级契约` 需求，使 `PairingRequestDecideParams.grantedRole` 脱离 `CapabilityUnsupported` 占位态并在入口前置拦截 `Unknown` 及拒绝配对附带 `grantedRole` 的 `InvalidRequest` 语义，Worktree 未实现字段保持 `CapabilityUnsupported`。

## Impact

- **受影响模块**：`crates/control-plane/src/domain/trust.rs`、`crates/control-plane/src/app/mod.rs`、`crates/control-plane/src/m4_trust_tests.rs`、`crates/control-plane/src/tests.rs`、`crates/host/src/device_cli.rs`、`crates/host/src/bin/auri.rs`、`crates/host/tests/m4_remote_gateway_and_tls.rs`。
- **零改动边界**：`clients/*`、协议线格式（`crates/contract`、`schemas/protocol/v1`）、`crates/remote-gateway`、`Cargo.toml` / `Cargo.lock` 均保持零改动。
- **前置与协同关系**：承接已合并的 `#299`（`C-01`），为前端设置中心 `#314`（`F-07`）提供后端控制面权威裁决支撑。

## Exploration

- 已核对远端主分支 `origin/main`（`0d434d0d44c1152780f16f2d6cb2486a7ec43d20`）已合入 PR `#317`（`#299` `C-01`），`PairingRequestDecideParams.granted_role: Option<RemotePeerRole>` 已在 `auriga-contract`、`contract.ts` 与 JSON Schema 中就位。
- 已核对 `crates/host/src/remote_gateway_adapter.rs` 的 `poll_pairing_request` 已原样透传 `PairingPollOutcome.role`，无需修改 `auriga-remote-gateway`。
- 已复核 `docs/glossary.md`（涉及术语：`能力凭证令牌（CapabilityToken）`、`热插拔远程协议网关`），本变更不新增核心概念术语，也未改变架构模块依赖方向，无需新增 ADR。
