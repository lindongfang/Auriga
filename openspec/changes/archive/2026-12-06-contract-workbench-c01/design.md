# Design

## Context

当前工作区已落地 `client-protocol` v1 基础框架（含 38 条强类型指令、`HarnessCapabilities` 能力声明、`ts-rs` TypeScript 绑定与 Draft 2020-12 JSON Schema 导出）。为支撑基于 `docs/prototypes/auriga_agent.html` 的后续后端（`#301`–`#304`、`#315`）与前端（`#309`–`#314`）多路并行推进，本变更严格遵循 `proposal.md` 范围：仅冻结跨端协议 DTO、自动生成 TS/JSON Schema 产物，并在 `auriga-control-plane` 预置占位路由与窄端口默认签名。

## Goals / Non-Goals

**Goals:**
- 在 `auriga-contract` 以纯加法向后兼容规则冻结 Issue `#299`（`C-01`）全部新增结构体、扩展字段、并发池常量与 3 条强类型指令，保持 `crates/contract/Cargo.toml` 零新增外部运行时依赖。
- 严格履行 `AGENTS.md` 脱敏与协议语义守恒要求：自定义脱敏 `Debug` 覆盖新增及扩展示例中的路径与标题字段；未实现的新指令与新增可选能力字段在控制面显式返回 `CapabilityUnsupported` / `InvalidRequest` 而非静默忽略。
- 确保 `clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`v1/wire_samples.json` 与 Rust 真源逐字零漂移同步，且既有前端调用点无需重构即可通过编译。

**Non-Goals:**
- 不在本变更中实现 `session_rename`、`session_config_update`、`host_concurrency_update`、Git Worktree 隔离、跨驱动动态 `models`/`permissionModes` 探测或 2A `grantedRole` 降级写账本的实际业务逻辑（分属 `#301`–`#304`、`#315`）。
- 不在本变更中开发或重构任何桌面工作台 UI 界面或样式文件。
- 不修改 `control.db` 或 `transcript.db` 的 SQLite Schema 版本。

## Decisions

### 1. 协议 DTO、向后兼容注解与常量冻结（`crates/contract/src/lib.rs`）

1. **全局并发进程池常量**（同步导出至 `contract.ts`）：
   - `DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES: u32 = 8`
   - `MIN_GLOBAL_MAX_CONCURRENT_PROCESSES: u32 = 1`
   - `MAX_GLOBAL_MAX_CONCURRENT_PROCESSES: u32 = 16`
   - 辅助默认值函数 `const fn default_global_max_concurrent_processes() -> u32 { DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES }`，确保旧版 `HarnessConfigListResult` JSON 缺失该字段时精确反序列化为 `8`（而非 `0`）。
2. **`HarnessPermissionModeWire` 与 `HarnessCapabilities` 扩展**：
   - 新增 `HarnessPermissionModeWire { id: String, label: String, #[serde(default, skip_serializing_if = "Option::is_none")] description: Option<String>, #[serde(default)] dangerous: bool }`（`#[serde(rename_all = "camelCase")]`）。
   - `HarnessCapabilities` 扩展：
     - `#[serde(default)] pub models: Vec<String>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub default_model: Option<String>`
     - `#[serde(default)] pub permission_modes: Vec<HarnessPermissionModeWire>`
     - `#[serde(default, skip_serializing_if = "Option::is_none")] pub default_permission_mode: Option<String>`
   - **取舍**：`models` 与 `permissionModes` 沿用 `HarnessCapabilities` 既有的 `#[serde(default)]`（同 `supported_efforts`），使序列化 JSON 与生成的 TS 类型均为明确数组（`Array<string>` / `Array<HarnessPermissionModeWire>`），省略字段的旧 JSON 仍可安全反序列化为空数组。
3. **会话重命名与运行配置指令结构**：
   - `SessionRenameParams { pub session_id: String, #[serde(default)] pub title: Option<String> }`（不加 `skip_serializing_if`，确保显式传递 `title: None` 清空标题时线上发送 `"title": null`，省略键时仍默认 `None`）。
   - `SessionConfigUpdateParams { pub session_id: String, #[serde(default, skip_serializing_if = "Option::is_none")] pub model: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] pub permission_mode: Option<String> }`。
4. **宿主全局并发池更新与兼容性**：
   - `HarnessConfigListResult` 新增：`#[serde(default = "default_global_max_concurrent_processes")] pub global_max_concurrent_processes: u32` 与 `#[serde(default)] pub active_root_processes: u32`。
   - `HostConcurrencyUpdateParams { pub global_max_concurrent_processes: u32 }`；`HostConcurrencyUpdatedResult { pub global_max_concurrent_processes: u32, pub active_root_processes: u32 }`。
   - `HarnessConfigUpdateParams.max_concurrent_processes` 由 `u32` 调整为 `#[serde(default, skip_serializing_if = "Option::is_none")] pub max_concurrent_processes: Option<u32>`，保留旧版 JSON 中整数值（解析为 `Some(n)`）的同时允许未来前端/CLI 省略该字段。
   - **同步修订既有 `PROT-021` 负向断言衔接**：因 `maxConcurrentProcesses` 转为可选（`ts-rs` 生成 `maxConcurrentProcesses?: number | null`），既有 `clients/tests/contract-types.test.ts` 第 609 行 `// @ts-expect-error harness_config_update 必须提供 maxConcurrentProcesses` 将变为合法入参并触发 `TS2578`；须将该处既有负向断言替换为有效的负向契约断言（如缺失必填 `enabled` 或传入非法类型 `maxConcurrentProcesses: "2"`），同时将“省略 `maxConcurrentProcesses`”补充为正向断言（归档时同步修订长期套件 `PROT-021` 描述）。
5. **会话创建/Fork/摘要/归档/硬删除扩展（模型、权限模式与 Worktree 生命周期）**：
   - `SessionCreateParams` 新增 5 个 `#[serde(default, skip_serializing_if = "Option::is_none")]` 字段：`model: Option<String>`、`permission_mode: Option<String>`、`use_worktree: Option<bool>`、`base_branch: Option<String>`、`new_branch: Option<String>`。
   - `SessionForkParams` 新增 3 个 `#[serde(default, skip_serializing_if = "Option::is_none")]` 字段：`use_worktree: Option<bool>`、`base_branch: Option<String>`、`new_branch: Option<String>`。
   - `SessionSummary` 新增 6 个向后兼容字段：`model: Option<String>`、`permission_mode: Option<String>`、`git_branch: Option<String>`（均为 `#[serde(default, skip_serializing_if = "Option::is_none")]`）、`#[serde(default)] pub is_worktree: bool`、`#[serde(default, skip_serializing_if = "Option::is_none")] pub worktree_path: Option<String>`、`#[serde(default)] pub worktree_cleaned: bool`。
   - `SessionArchiveParams` 与 `SessionDeleteHardParams` 各新增：
     ```rust
     #[serde(default)]
     #[cfg_attr(test, ts(as = "Option<bool>", optional))]
     pub cleanup_worktree: bool,
     ```
     - **取舍与备选**：相较改为 `Option<bool>`，保持 `bool` 与 Issue #299 定义一致，同时通过 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]` 让 `ts-rs` 生成 `cleanupWorktree?: boolean`，避免迫使既有前端 `DesktopWorkbenchApp.tsx` / `contract-types.test.ts` 调用点做无关改动；`schemars` 下 `#[serde(default)]` 自动将该字段排除在 JSON Schema `required` 数组外，保证旧 `wire_samples.json` 与外部客户端零破坏兼容。
6. **2A 配对最小权限降级字段**：
   - `PairingRequestDecideParams` 新增 `#[serde(default, skip_serializing_if = "Option::is_none")] pub granted_role: Option<RemotePeerRole>`。
   - 由于 `RemotePeerRole` 已实现 `#[serde(other)] Unknown` 与开放 JSON Schema，未知角色字符串在反序列化阶段收口为 `Some(RemotePeerRole::Unknown)`，由控制面失败关闭拦截。
7. **`CommandPayload` 与 `CommandResponse` 扩展（38 → 41）**：
   - `SessionRename(SessionRenameParams)` ↔ `SessionRename(SessionSummary)`
   - `SessionConfigUpdate(SessionConfigUpdateParams)` ↔ `SessionConfigUpdate(SessionSummary)`
   - `HostConcurrencyUpdate(HostConcurrencyUpdateParams)` ↔ `HostConcurrencyUpdate(HostConcurrencyUpdatedResult)`

### 2. 自定义脱敏 `Debug` 矩阵

为严格满足 `AGENTS.md` 与 Issue #299 脱敏验收要求，以下结构体移除 `#[derive(Debug)]` 并实现手写 `fmt::Debug`：
- `SessionRenameParams`：`session_id` 原样输出，`title` 仅输出 `self.title.as_ref().map(|_| "[REDACTED]")`。
- `SessionCreateParams`：`workspace_path` 输出 `"[REDACTED]"`，`title` 输出 `self.title.as_ref().map(|_| "[REDACTED]")`，`harness_id`、`model`、`permission_mode`、`use_worktree`、`base_branch`、`new_branch` 正常输出。
- `SessionSummary`：`workspace_path` 输出 `"[REDACTED]"`，`title` 输出 `self.title.as_ref().map(|_| "[REDACTED]")`，`worktree_path` 输出 `self.worktree_path.as_ref().map(|_| "[REDACTED]")`，其余标识、计数、布尔状态与 `capabilities` 正常输出。

### 3. 控制面路由、幂等持久级别与非静默占位保护（`crates/control-plane`）

1. **命令幂等持久级别（`domain/ops.rs`）**：
   - `SessionRename`、`SessionConfigUpdate` → `CommandDurability::Persistent`（对齐 `#301`、`#303`）。
   - `HostConcurrencyUpdate` → `CommandDurability::Ephemeral`（配置持久化由 `HarnessRuntimeStore` 原子写盘管理，不触碰 `control.db` 写锁）。
2. **窄端口预置默认签名（`ports/harness.rs`）**：
   - `HarnessSessionHandle::set_session_config<'a>(&'a self, _model: Option<&'a str>, _permission_mode: Option<&'a str>) -> BoxFuture<'a, Result<(), ContractErrorCategory>>` 默认返回 `Err(ContractErrorCategory::CapabilityUnsupported)`（显式绑定统一 `'a` 生命周期，与同 trait 下 `prompt_with_effort` / `steer` / `revert_thread` 保持一致）。
   - `HarnessPort::host_concurrency_status(&self) -> BoxFuture<'_, (u32, u32)>` 默认返回 `(DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES, 0)`。
   - `HarnessPort::update_host_concurrency(&self, _params: HostConcurrencyUpdateParams) -> BoxFuture<'_, Result<HostConcurrencyUpdatedResult, ContractErrorCategory>>` 默认返回 `Err(ContractErrorCategory::CapabilityUnsupported)`。
3. **统一准入路由与非静默保护（`app/mod.rs`）**：
   - `SessionRename`、`SessionConfigUpdate` 经 `dispatch_session_write_command` 强制校验 `SessionWriteToken`（`LocalAdmin` / `RemoteNotifier` 返回 `Unauthorized`），占位方法返回 `Err(ContractErrorCategory::CapabilityUnsupported)`。
   - `HostConcurrencyUpdate` 经 `dispatch_device_admin_command` 强制校验 `LocalAdminToken`（`RemoteClient` / `RemoteNotifier` 返回 `Unauthorized`），委托 `harness_port.update_host_concurrency(params)`（默认返回 `CapabilityUnsupported`）。
   - `harness_config_list` 汇总 `harness_port.host_concurrency_status()` 填入 `global_max_concurrent_processes` 与 `active_root_processes`。
   - 对既有接口中尚未接管的扩展示例字段执行**入口前置的非静默显式拒绝**（全部检查均置于方法最前——获取业务锁、登记删除守卫、查库及状态校验之前，确保零副作用且确定性返回拒绝码）：
     - `session_create` 携带 `model`/`permission_mode`/`use_worktree == Some(true)`/`base_branch`/`new_branch` → 返回 `CapabilityUnsupported`（`use_worktree == Some(false)` 语义等同未启用 Worktree，保持正常创建行为）；
     - `session_fork` 携带 `use_worktree == Some(true)`/`base_branch`/`new_branch` → 返回 `CapabilityUnsupported`；
     - `session_archive` / `session_delete_hard` 携带 `cleanup_worktree == true` → 返回 `CapabilityUnsupported`；
     - `pairing_request_decide` 携带 `granted_role: Some(RemotePeerRole::Unknown)` → 返回 `InvalidRequest`（安全枚举失败关闭）；携带 `Some(RemotePeerRole::Client | RemotePeerRole::Notifier)` → 返回 `CapabilityUnsupported`（防止在 `#315` 落地前静默忽略降级指令）。

### 4. 宿主最小兼容适配与跨端对齐

- `crates/host/src/harness_guardrails.rs`：`HarnessRuntimeStore::update` 在写锁内保留既有 `max_concurrent_processes`（当 `params.max_concurrent_processes` 为 `None` 时），传入 `Some(n)` 时按 `clamp_concurrency_limit` 更新。
- `crates/host` 与 `crates/control-plane` 测试/适配器结构体字面量统一补齐新字段默认值；不引入任何业务逻辑变更。
- `clients/apps/desktop-workbench/src/workbench/mock-transport.ts` 仅补齐新增字段默认值与 3 条新指令的 `capability_unsupported` 占位响应分支，同步在 `clients/apps/desktop-workbench/src/workbench/ops-helpers.ts` 的 `ALLOWED_HARNESS_CAPABILITY_KEYS` 脱敏白名单补充 `"models"`、`"defaultModel"`、`"permissionModes"`、`"defaultPermissionMode"`，不改动 UI 组件结构。

## Risks / Trade-offs

- [`ts-rs 12.0.1` 在非 `Option<bool>` 字段上的 `#[ts(optional)]` 属性行为] → 生成 `contract.ts` 后立即核查 `SessionArchiveParams` 与 `SessionDeleteHardParams` 导出定义，并运行 `npm run check:web` 确认零改动兼容既有前端调用点；若工具版本不支持再按计划回退调整。
- [既有测试可能直接比对 `SessionCreateParams` 或 `SessionSummary` 的 `{:?}` 文本] → 运行 `cargo test --workspace` 全量回归验证；目前脱敏隐藏的是敏感工作区路径与用户标题，符合 `ADR-0015` 既定基线。
- [工作区当前存在用户未提交的桌面样式改动（`styles/*.css`、`styles/theme.ts`）] → 严禁修改、覆盖或暂存任何无关样式文件，提交时仅精确添加本次变更文件，并在运行 `npm run check:web` 时核对是否影响构建。
