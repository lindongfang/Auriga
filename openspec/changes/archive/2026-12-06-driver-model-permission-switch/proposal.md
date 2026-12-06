# Proposal

## Why

契约层 `#299`（`C-01`）已冻结 `HarnessCapabilities.models`、`defaultModel`、`permissionModes`、`defaultPermissionMode` 及 `session_config_update` 强类型指令，但各协议驱动目前仅返回空的模型与权限模式数组，控制面 `session_config_update` 也仍停留在 `CapabilityUnsupported` 占位保护状态。现在需要完成 Track B 后端原子单 `#303`（`B-03`），让 `codex`、`agy`、`pi` 三类驱动权威上报各自真实能力并打通运行期动态切换，彻底杜绝前端硬编码 CLI 权限标志。

## Success Criteria

- **SC1（分轨道权威能力上报）**：`codex`（原生轨）、`agy`（标准 ACP 轨）与 `pi`（标准 ACP 轨）上报的 `HarnessCapabilities` 与各自协议轨道真实能力精确匹配；Codex 原生轨填充候选模型列表、`supportedEfforts` 及受控沙箱/审批组合档位（含 `dangerous` 高危标记）；Antigravity 标准 ACP 轨在握手与建连阶段提取 ACP `modes` 与 `models` 枚举（无 `effort` 枚举时返回空数组）；Pi 标准 ACP 轨无内置权限模式枚举时返回空 `permissionModes`。
- **SC2（运行期受控切换与透传）**：`session_config_update` 在控制面强制校验 `SessionWriteToken` 与 `Persistent` 幂等，校验目标 `model` / `permissionMode` 属于当前会话 `HarnessCapabilities` 枚举（维度不支持返回 `CapabilityUnsupported`，越界或空参数返回 `InvalidRequest`，只读权限范围返回 `Unauthorized`）；标准 ACP 轨透传 `session/set_mode` / `session/set_model`，Codex 原生轨同步更新后续 `turn/start` 的 `model`、`approvalPolicy` 与 `sandboxPolicy`，成功后通过 `WatchTopic::SessionsSummary` 广播最新生效值。
- **SC3（并行隔离与安全红线）**：严格遵守 Issue `#303` 物理隔离边界，零 `clients/*` 文件改动、零 `crates/contract` 改动、零 SQLite Schema 改动；严守 BYO-CLI 红线，零 API Key / Base URL 或认证目录触碰；保持 `session_rename` 与 `session_create` 未就绪扩展参数原有非静默保护不变。
- **SC4（全链路验证与跨驱动验收）**：驱动与宿主集成测试验证 `codex`、`agy`、`pi` 三类驱动上报与实际线上透传（ACP `session/set_mode` 与 Codex `turn/start`），验证不支持维度返回 `CapabilityUnsupported` 与只读权限拦截，且全仓 Rust 测试、`clippy`、`fmt` 与规范校验全绿。

## What Changes

- 在 `crates/harness-driver` 为 Codex 原生轨补充 `TurnStartParams` 的 `approvalPolicy` / `sandboxPolicy`（`CodexSandboxPolicy`）与 `model/list` 协议模型，为标准 ACP 轨补充握手/建连阶段 `modes` / `models` 只读提取器及 `session/set_mode`、`session/set_model` 方法（`-32601` 精确映射 `CapabilityUnsupported`）。
- 在 `crates/host` 与控制面窄端口补齐 `HarnessDriverBackend::capabilities_for(harness_id)`、`PermittedSessionHandle::set_session_config` 转发与 `OpenedHarnessSession` 建连发现能力/初始值回填，分别实现 `CodexAppServerBackend` 与 `AcpBackend` 的分轨道能力填充与会话配置透传。
- 在 `crates/control-plane` 新增独立校验辅助模块 `domain::session_config`，打通 `SessionActor` 串行配置更新、冷会话/重连配置自动同步与 `WatchTopic::SessionsSummary` 实时广播，替换 `ControlPlaneApp::session_config_update` 占位保护为真实实现。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `acp-driver`: 新增分轨道权威模型/权限模式能力填充与运行期 `session/set_mode` / `session/set_model` / Codex `turn/start` 策略生效要求。
- `session-execution`: 新增 `session_config_update` 控制面串行校验、权限拦截、冷重连配置同步与 `SessionsSummary` 实时广播要求。
- `client-protocol`: 更新既有的会话重命名与运行配置切换契约，将 `session_config_update` 从占位拒绝转为控制面已接管实现（保留 `session_rename` 占位与 `session_create` 未就绪参数非静默拒绝）。

## Impact

- 修改模块：`crates/harness-driver`、`crates/host/src/harness_adapter/`、`crates/control-plane/src/ports/harness.rs`、`crates/control-plane/src/domain/`、`crates/control-plane/src/app/mod.rs` 及对应测试文件。
- 不触及：`clients/*`、`crates/contract`、`control.db` / `transcript.db` SQLite Schema、远程网关与信任账本。
- 关联工作项：承接 `#299`（`C-01`），推进 `#271` Phase 2B，为 `#311`（`F-05` Composer 动态选择器）提供后端真实能力支撑。

## Exploration

- 已核实工作区基线：`origin/main` 已合入 `#299`（`C-01`，PR `#317`），主工作区存在未提交的 `workbench-shell-f01` 前端改动，因此本变更在独立 `.worktrees/b03-model-permission-switch` 与 `feat/b03-model-permission-switch` 分支隔离推进。
- 已实机导出本机 `codex-cli 0.172.0` 的 `codex app-server generate-json-schema` 核实：`TurnStartParams` 精确支持 `model?: string | null`、`approvalPolicy?: AskForApproval | null`（含 `"untrusted" | "on-request" | "never"`）与 `sandboxPolicy?: SandboxPolicy | null`（tagged union `"type": "readOnly" | "workspaceWrite" | "dangerFullAccess"`）；`model/list` 返回 `ModelListResponse { data: Model[], nextCursor }`。
- 已核对 `crates/contract/src/lib.rs` 中 `ContractErrorCategory` 枚举变体与 `docs/glossary.md` 术语定义，无新增术语或架构级 ADR 变更。
