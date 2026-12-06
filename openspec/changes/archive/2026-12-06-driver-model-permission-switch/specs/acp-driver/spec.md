## ADDED Requirements

### Requirement: 分轨道权威模型与权限模式能力上报

下行驱动与宿主多驱动适配器 MUST 按静态选定轨道权威填充并上报 `HarnessCapabilities` 的 `models`、`defaultModel`、`supportedEfforts`、`permissionModes` 与 `defaultPermissionMode`，严禁硬编码 CLI 权限标志或触碰 API Key / Base URL 与认证目录。Codex 原生轨上报候选模型、`supportedEfforts` 与三档受控 `permissionModes`；标准 ACP 轨于握手或建连只读提取 `modes` / `models` 并无损保留 `extra`，无 `effort` 枚举时返回空数组，未声明 `modes` 时返回空 `permissionModes`。

#### Scenario: Codex 原生轨、Antigravity 与 Pi 标准 ACP 轨权威能力精确匹配

- **WHEN** 分别查询并建连以下三类受管 Harness 轨道：（1）Codex 原生轨（含静态冷态基线与建连后 `model/list` 刷新）；（2）在 `initialize` 或 `session/new` / `session/resume` / `session/load` 响应中声明了 `modes` 与 `models` 的模拟 Antigravity 标准 ACP 服务端；（3）未声明 `modes` 与推理强度枚举的模拟 Pi 标准 ACP 服务端
- **THEN** Codex 原生轨 MUST 上报候选 `models`、`supportedEfforts` 与三档受控 `permissionModes`（`danger-full-access` 标记 `dangerous: true`）；Antigravity 轨 MUST 上报提取到的 `models` 与 `permissionModes`（含高危模式 `dangerous: true` 标记）且 `supportsEffort == false`、`supportedEfforts == []` 并完整保留原始 `extra`；Pi 轨 MUST 上报 `permissionModes == []` 与 `defaultPermissionMode == None`；全程零 API Key / Base URL 环境变量读取或认证目录触碰

### Requirement: 会话级模型与权限模式运行期下行透传与状态生效

活跃下行会话句柄 MUST 实现受控的模型与权限模式切换：标准 ACP 轨收到合法切换请求时 MUST 向下行连接发送标准 `session/set_mode`（`modeId`）与/或 `session/set_model`（`modelId`）RPC，并在对端返回 `-32601` 方法不存在时精确返回 `CapabilityUnsupported` 而不得静默忽略；Codex 原生轨收到合法切换请求时 MUST 校验参数合法性（拒绝未声明或非法权限模式与空白模型名）并原子更新会话运行期配置，确保后续 `turn/start` 精确携带更新后的 `model`、`approvalPolicy` 与 `sandboxPolicy`；当配置命令变更或重连重建底层连接时，宿主 MUST 正确驱逐过期能力缓存并在建连后按需同步已选配置。

#### Scenario: ACP `session/set_mode` 透传、`-32601` 拒绝与 Codex `turn/start` 策略生效

- **WHEN** 在活跃会话中分别执行：（1）向声明支持 `modes` 的标准 ACP 会话切换 `permissionMode`；（2）向返回 `-32601` 的标准 ACP 会话请求切换不支持的 `permissionMode` 或 `model`；（3）在 Codex 原生会话依次切换 `model` 与三档 `permissionMode`（`read-only` / `workspace-write` / `danger-full-access`）后发起下一轮提示词回合
- **THEN** 场景（1）下行线格式 MUST 发出精确的 `session/set_mode { sessionId, modeId }` 请求；场景（2）MUST 精确返回 `CapabilityUnsupported`；场景（3）Codex 后续 `turn/start` 线格式 MUST 精确携带目标 `model` 与对应的 `approvalPolicy`（`"on-request"` / `"never"`）及 `sandboxPolicy`（`readOnly` / `workspaceWrite` / `dangerFullAccess`）
