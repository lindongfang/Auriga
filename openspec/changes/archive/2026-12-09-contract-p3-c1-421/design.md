# Design

## Context

主线追踪单 `#419` 确定了围绕「中立统一 Harness 编排平台、插件化按需集成、不干预原生流程、不破坏本地与上游模型缓存」的 D1–D11 架构收口路线。作为 Wave 1 的契约冻结单（Issue `#421` / `P3-C1`），本次变更仅负责在 `auriga-contract` 单一真源、控制面最小幂等/鉴权占位与跨端 TS / JSON Schema 生成产物中冻结 **D1（声明式按需集成配置与目录）**、**D8（回合 10 分钟静默软提示状态）** 与 **D9（显式环境重载指令 `harness_reload_env`）** 三部分线格式，使 Wave 2 的 `#424`（控制面）、`#425`（宿主插件中心）、`#429`（宿主看门狗与 ACP 驱动）及 Wave 3 的 `#427`（桌面工作台）能够基于统一、向后兼容的强类型契约并发实施。

当前 `crates/contract/src/lib.rs` 已固化 `42` 个闭合 `CommandPayload` / `CommandResponse` 变体、面向前端严格模式的 `@auriga/contract-client` 导出（`clients/packages/contract-client/src/generated/contract.ts`）以及 Draft 2020-12 JSON Schema（`schemas/protocol/v1/auriga-protocol.v1.schema.json`）。`clients/apps/desktop-workbench` 当前已有模块和单元测试通过字面量或只读引用消费 `SessionSummary`、`HarnessRuntimeConfigItem` 和 `HarnessConfigListResult`；因此本次增量必须严格保证在 TS 侧所有新增字段均为可选或自带安全缺省语义，避免触碰桌面工作台 UI 代码。

## Goals / Non-Goals

**Goals:**
- 以纯加法、100% 向后兼容旧版 `v1` JSON 样本的方式冻结 D1 / D8 / D9 全部线格式契约与跨端 TS / JSON Schema 产物。
- 为所有新增及被扩展的含路径、启动参数、显示名称、环境变量元信息或目标标识的契约结构实现自定义脱敏 `fmt::Debug`，防止敏感信息落入日志与诊断输出。
- 在控制面完成 `harness_reload_env` 与 `harness_config_remove` 的 `Ephemeral` 幂等归类、`LocalAdminToken` 鉴权隔离与空白入参前置拦截，确保远程端零越权风险；其余工作区 crate 仅补齐新增字段默认值以保持全量编译全绿。

**Non-Goals:**
- 不修改 `crates/control-plane` 与 `crates/host` 的业务调度、驱动插件注册中心、看门狗与环境变量重采逻辑（分属 Wave 2 `#424`、`#425`、`#429`）。
- 不修改 `crates/platform`、`crates/harness-driver` 与 `clients/apps/desktop-workbench`（包括桌面工作台 UI 视图、样式与 `mock-transport.ts`）。
- 不引入 D10b（`#420`）相关的网页 OAuth 跳转卡片契约；不修改 `PermissionOptionWire`（继续保留 `optionId`、`label`、`kind` 供 D10a 复用）；不新增任何 `auriga-contract` 生产运行时依赖或 SQLite Schema 变更。

## Decisions

### 1. D8 — 回合静默软提示状态（`TurnIdleWarningPayload` 与 `SessionSummary.idle_warning`）

- **结构定义**：
  - `TurnIdleWarningPayload`：
    - `#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]`
    - `#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]`
    - `#[serde(rename_all = "camelCase")]`
    - `pub idle_secs: u64`：当前已持续静默的无新输出秒数；
    - `pub triggered_at_ms: i64`：宿主首次进入静默提示状态的 Unix 毫秒时间戳。
  - `SessionSummary` 末尾追加：
    - `#[serde(default, skip_serializing_if = "Option::is_none")] pub idle_warning: Option<TurnIdleWarningPayload>`。
  - 在 `SessionSummary` 自定义 `impl fmt::Debug` 中同步追加 `.field("idle_warning", &self.idle_warning)`，同时继续隐匿 `workspace_path`、`worktree_path` 与 `title`。
- **取舍依据**：
  - 选择挂接在 `SessionSummary`（由 `WatchTopic::SessionsSummary` 统一推送且已被桌面/移动端状态层订阅）而非另建独立 `WatchTopic` 或时间线持久化条目，避免将瞬态“无响应提醒”污染写入 `transcript.db` 历史时间线；收到新输出或回合终结时宿主只需将 `idle_warning` 置回 `None` 即可自动清除。
  - 对既有 `SessionSummary` 采用 `default + skip_serializing_if = "Option::is_none"`，在 TS 侧生成 `idleWarning?: TurnIdleWarningPayload | null`，旧版 `v1` JSON 与现有前端组件零改动兼容。

### 2. D9 — 显式环境重载与平滑重启指令（`harness_reload_env`）

- **指令与载荷**：
  - `CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams)` ↔ `CommandResponse::HarnessReloadEnv(HarnessReloadEnvResult)`，线上 `action` 判别值为 `"harness_reload_env"`。
  - `HarnessReloadEnvParams`：
    - `#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]`
    - `#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]`
    - `#[serde(rename_all = "camelCase")]`
    - `#[serde(default, skip_serializing_if = "Option::is_none")] pub harness_id: Option<String>`（`None` 表示全量重载受影响活跃驱动，`Some(id)` 表示仅针对特定 Harness；控制面若收到 `Some` 且 `trim().is_empty()` 立即返回 `InvalidRequest`）。
  - `HarnessReloadEnvResult`：
    - `#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]`
    - `#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]`
    - `#[serde(rename_all = "camelCase")]`
    - `pub env_revision: u64`、`pub path_entries_count: u32`、`#[serde(default)] pub reloaded_harness_ids: Vec<String>`、`pub reloaded_at_ms: i64`。
- **脱敏 `Debug` 边界**：
  - `HarnessReloadEnvParams::fmt` 将 `harness_id` 隐匿为 `self.harness_id.as_ref().map(|_| "[REDACTED]")`；
  - `HarnessReloadEnvResult::fmt` 仅输出 `env_revision`、`path_entries_count`、`reloaded_harness_count: self.reloaded_harness_ids.len()` 与 `reloaded_at_ms`，绝不打印列表明细、本机路径或环境变量值。
- **控制面权鉴与幂等**：
  - `command_durability` 归类为 `CommandDurability::Ephemeral`（仅刷新运行期 `LoginEnvSnapshot` 并触发旧代平滑 `Draining`，不落库 `control.db`）；
  - 控制面路由进 `dispatch_device_admin_command` 强制校验 `LocalAdminToken`（仅 `LocalOwner` 与 `LocalAdmin` 放行，远程 `RemoteClient` 与 `RemoteNotifier` 统一返回 `ContractErrorCategory::Unauthorized`）。

### 3. D1 — 声明式按需集成配置契约扩展与 `harness_config_remove`

- **开放来源枚举 `HarnessIntegrationSource`**：
  - `#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]`
  - `#[cfg_attr(test, derive(ts_rs::TS))]`
  - `#[serde(rename_all = "snake_case")]`
  - 变体：`BuiltinPlugin`（`"builtin_plugin"`）、`DeclarativeAcp`（`"declarative_acp"`）、`#[default] #[serde(other)] Unknown`。
  - 在 `mod json_schema` 通过 `impl_open_enum_json_schema!` 导出为开放字符串联合。
- **目录与配置载荷扩展**：
  - `HarnessCatalogEntry`：描述可按需集成的内置/推荐插件目录条目（`harness_id`、`display_name`、`driver_track: DriverTrackWire`、`default_args: Vec<String>`、`detected_program: Option<String>`、`installed: bool`、`integrated: bool`）。自定义 `Debug` 隐匿 `display_name` 与 `detected_program` 为 `"[REDACTED]"`，仅输出 `default_args_len`。
  - `HarnessConfigListResult`：保留 `harnesses: Vec<HarnessRuntimeConfigItem>`，新增 `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub available_catalog: Vec<HarnessCatalogEntry>`。
  - `HarnessRuntimeConfigItem`：新增可选字段 `display_name: Option<String>`、`custom_args: Vec<String>`（`default + skip_serializing_if = "Vec::is_empty"`）、`source: Option<HarnessIntegrationSource>` 与 `removable: bool`（`#[serde(default, skip_serializing_if = "is_false")] #[cfg_attr(test, ts(as = "Option<bool>", optional))]`）；手写脱敏 `Debug` 隐匿 `custom_program`、`detected_program`、`display_name` 并仅输出 `custom_args_len`。
  - `HarnessConfigUpdateParams`：新增可选字段 `display_name: Option<String>`、`custom_args: Option<Vec<String>>`、`source: Option<HarnessIntegrationSource>`；手写脱敏 `Debug` 隐匿 `custom_program`、`display_name` 并仅输出 `custom_args_len`。
  - **为什么为 `removable` 显式加 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]`**：Rust `serde` 使用 `#[serde(default, skip_serializing_if = "is_false")]` 在 JSON 缺省/为 `false` 时省略该键，而 `ts-rs` 12.0.1 的裸 `#[ts(optional)]` 约束字段类型必须实现 `ts_rs::IsOption`（`bool` 未实现该 Trait，裸标会编译报错）。参照同文件既有 `cleanup_worktree: bool` 写法标注 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]`，既能安全编译又能导出 `removable?: boolean`，从而保持未修改的桌面前端与旧版对象字面量完全兼容。
  - **远程脱敏保护**：控制面 `harness_config_list` 对无 `LocalAdminToken` 的 `RemoteClient` 视角，除抹除 `custom_program` 与 `detected_program` 外，一并执行 `item.custom_args.clear()` 并预留清理 `available_catalog` 中每项 `entry.detected_program = None`（及在 `schemas/protocol/v1/README.md` 同步核对实际开放枚举数 `25` 与闭合指令数 `44`），防止本机自定义命令行参数与路径信息泄漏至远端。
- **按需移除指令 `harness_config_remove`**：
  - `CommandPayload::HarnessConfigRemove(HarnessConfigRemoveParams { pub harness_id: String })` ↔ `CommandResponse::HarnessConfigRemove(HarnessConfigRemoveResult { pub harness_id: String, pub removed: bool })`，`action: "harness_config_remove"`。
  - 两者均手写脱敏 `Debug` 隐匿 `harness_id` 为 `"[REDACTED]"`；控制面归类为 `Ephemeral`，经 `dispatch_device_admin_command` 校验 `LocalAdminToken`，空白 `harness_id` 返回 `InvalidRequest`，占位阶段返回 `CapabilityUnsupported`。
- **闭合变体与兼容基线**：
  - `CommandPayload` 与 `CommandResponse` 闭合变体总数由 `42` 增至 `44`；
  - 保持既有 `PermissionOptionWire`（`option_id`、`option_id_raw_json`、`label`、`kind`、`raw_json`）与 `DriverTrackWire` 原封不动，避免干扰并行单 `#423`/`#425`/`#427`。

## Risks / Trade-offs

- **[风险] 扩展 `SessionSummary`、`HarnessRuntimeConfigItem` 与 `HarnessConfigUpdateParams` 字段导致工作区多处 Rust 字面量编译失败** → 按全仓检索出的字面量构造点逐一补齐默认值（`idle_warning: None`、`display_name: None`、`custom_args: Vec::new()`/`None`、`source: None`、`removable: false`），并在不触碰任何业务逻辑的前提下完成全工作区 `check:rust` 验证。
- **[风险] `ts-rs` 对 `removable: bool` 需显式标注 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]` 方可保持编译通过且前端零修改兼容** → 参照同文件 `cleanup_worktree: bool` 写法标注 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]`，并通过 `npm run check:web` 实测验证桌面工作台零修改通过。
- **[权衡] 控制面 `harness_reload_env` 与 `harness_config_remove` 暂不新增 `HarnessPort` Trait 方法** → 本单严格守住 Wave 1 边界，避免提前变更 `crates/control-plane/src/ports/harness.rs` 导致与 Wave 2 `#424`/`#425` 冲突；控制面仅先通过 `dispatch_device_admin_command` 落地幂等分类、权限门禁与占位 `CapabilityUnsupported` 路由。

## Migration Plan

1. 全部新增字段均采用 `#[serde(default, ...)]` 向后兼容定义，无需任何数据迁移或版本号递增。
2. 在 `crates/contract` 使用 `AURIGA_UPDATE_TS_BINDINGS=1` 与 `AURIGA_UPDATE_JSON_SCHEMA=1` 重新导出 `contract.ts` 与 `auriga-protocol.v1.schema.json`，随后立刻清除环境变量执行严格零漂移校验。
3. Wave 2（`#424`、`#425`、`#429`）与 Wave 3（`#427`）合入时直接基于本契约扩展 `HarnessPort` 实装、看门狗软提示与工作台 UI，零协议返工。
