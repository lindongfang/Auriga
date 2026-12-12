# Proposal: 扩展回合静默软提示、环境重载与声明式按需集成配置契约（#421）

## Why

承接主线追踪单 `#419`（决策 **D1 / D8 / D9**）与 Wave 1 子单 `#421`（`[P3-C1]`），在 `auriga-contract` 单一真源中一次性冻结本次架构收口所需的最小向后兼容协议增量，为 Wave 2（控制面 `#424`、宿主 `#425`/`#429`）与 Wave 3（桌面工作台 `#427`）并行推进提供稳定的强类型线格式与 TS / JSON Schema 契约。

## Success Criteria

- **SC1（回合 10 分钟静默软提示状态，D8）**：新增强类型结构体 `TurnIdleWarningPayload`（包含 `idleSecs` 与 `triggeredAtMs`），并在 `SessionSummary` 中向后兼容扩展可选字段 `idleWarning: Option<TurnIdleWarningPayload>`（缺省反序列化为 `None`，`None` 时序列化省略），支持客户端在静默满阈值时展示轻提示条并在收到新输出或回合终结时清除。
- **SC2（显式重载环境并平滑重启指令 `harness_reload_env`，D9）**：新增管理指令 `CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams)`（可选指定单个 `harnessId` 或全量重载）与响应 `CommandResponse::HarnessReloadEnv(HarnessReloadEnvResult)`；控制面权限分类为 `LocalAdminToken`（仅 `LocalOwner` / `LocalAdmin` 可调用，远程端返回 `Unauthorized`），幂等分类为 `Ephemeral`；请求与响应均实现自定义脱敏 `Debug`，严禁输出环境变量、路径或标识原文。
- **SC3（声明式按需集成配置契约扩展，D1）**：新增开放枚举 `HarnessIntegrationSource`（`BuiltinPlugin | DeclarativeAcp | Unknown`）、内置可添加目录项 `HarnessCatalogEntry`、扩展 `HarnessConfigListResult.availableCatalog` 与 `HarnessRuntimeConfigItem` / `HarnessConfigUpdateParams` 的可选声明式字段（`displayName`、`customArgs`、`source`、`removable`），并新增管理指令 `CommandPayload::HarnessConfigRemove(HarnessConfigRemoveParams)` ↔ `CommandResponse::HarnessConfigRemove(HarnessConfigRemoveResult)`；保持旧版 `v1` 样本 100% 向后兼容解码，零破坏既有 `PermissionOptionWire`（保留 `optionId`、`label`、`kind`）与 `DriverTrackWire`。
- **SC4（脱敏 `Debug`、跨端零漂移与并行写范围红线）**：全部新增含路径/命令/参数/显示名/标识的契约结构体具备自定义脱敏 `Debug` 单测与旧版 `v1` 缺省样本兼容测试；`cargo test -p auriga-contract --all-targets --all-features --locked` 在未设更新环境变量时 `ts_bindings` 与 `json_schema`（`45` 个闭合 `CommandPayload` 变体）零漂移通过；`clients/tests/contract-types.test.ts` 正负向断言与 `npm run check:web`、`workspace_dependency_rules` 全绿；`crates/contract/Cargo.toml` 零新增运行时依赖；零修改 `crates/platform`、`crates/harness-driver`、`clients/apps/desktop-workbench` 与既有业务调度逻辑（控制面仅做新指令鉴权与 `CapabilityUnsupported` 占位路由，宿主仅补新增字段默认值以保持编译通过）。

## What Changes

- **协议契约真源（`crates/contract/src/lib.rs`、`crates/contract/tests/fixtures/v1/wire_samples.json`）**：
  - 新增 `TurnIdleWarningPayload` 并扩展 `SessionSummary.idle_warning`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）；
  - 新增 `HarnessReloadEnvParams`、`HarnessReloadEnvResult`（均自定义脱敏 `Debug`）及 `CommandPayload::HarnessReloadEnv` / `CommandResponse::HarnessReloadEnv`；
  - 新增 `HarnessIntegrationSource`（开放枚举 + JSON Schema 映射）、`HarnessCatalogEntry`（自定义脱敏 `Debug`）、`HarnessConfigRemoveParams`、`HarnessConfigRemoveResult` 及 `CommandPayload::HarnessConfigRemove` / `CommandResponse::HarnessConfigRemove`（闭合指令总数扩展至 `45`）；
  - 向后兼容扩展 `HarnessConfigListResult`（`available_catalog`）、`HarnessRuntimeConfigItem`（`display_name`、`custom_args`、`source`、`removable`）与 `HarnessConfigUpdateParams`（`display_name`、`custom_args`、`source`），并为二者补全自定义脱敏 `Debug`；
  - 更新 `ts_bindings` 导出列表、`json_schema` `44` 变体断言、`v1/wire_samples.json` 回归样本及契约单元测试。
- **跨端类型与 Schema 同步（`clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/`、`clients/tests/contract-types.test.ts`）**：
  - 重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json`，同步更新 `schemas/protocol/v1/README.md`；
  - 在 `clients/tests/contract-types.test.ts` 补齐 D1 / D8 / D9 正负向 `// @ts-expect-error` 类型断言。
- **控制面占位权鉴路由与最小编译兼容（`crates/control-plane`、`crates/host`）**：
  - 在 `crates/control-plane/src/domain/ops.rs` 将 `HarnessReloadEnv` 与 `HarnessConfigRemove` 归类为 `CommandDurability::Ephemeral`；
  - 在 `crates/control-plane/src/app/mod.rs` 将两条指令分派至 `dispatch_device_admin_command`（要求 `LocalAdminToken`、空白参数校验 `InvalidRequest`、占位返回 `CapabilityUnsupported`），并在 `harness_config_list` 远程脱敏中同步清空 `custom_args`；
  - 补齐 `crates/control-plane` 与 `crates/host` 已有字面量构造的新字段默认值及控制面权限测试，零修改业务调度逻辑与桌面工作台 UI。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 扩展 `SessionSummary.idleWarning`（`TurnIdleWarningPayload`）静默软提示状态、新增 `harness_reload_env` 本机环境重载管理指令，并扩展声明式按需集成 Harness 配置目录与 `harness_config_remove` 指令契约，同步自定义脱敏 `Debug`、`v1` 样本、TypeScript 类型导出与 44 变体 JSON Schema。

## Impact

- 受影响 Rust crate：`crates/contract`（协议增量与单测）、`crates/control-plane`（幂等归类、本机管理权鉴占位路由与字面量兼容）、`crates/host`（仅既有字面量默认值编译兼容，零业务逻辑改动）。
- 受影响前端与 Schema 资产：`clients/packages/contract-client/src/generated/contract.ts`、`clients/tests/contract-types.test.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`schemas/protocol/v1/README.md`。
- 不修改 `crates/platform`、`crates/harness-driver`、`clients/apps/desktop-workbench`、数据库 Schema，不新增第三方运行或构建依赖。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#421`（`[P3-C1]`）与主线追踪单 `#419`（决策 **D1 / D8 / D9**）以及下游 Wave 2/3 关联单（`#424`、`#425`、`#427`、`#429`）的接口边界约定；`#421` 明确限定 Wave 1 契约冻结范围，不包含 D10b（`#420`）网页 OAuth 跳转卡片。
- **存量代码核查**：已核查 `crates/contract/src/lib.rs`（当前 `CommandPayload` / `CommandResponse` 闭合 `42` 变体）、`crates/control-plane/src/app/mod.rs`（`dispatch_device_admin_command` 校验 `LocalAdminToken`、`harness_config_list` 对无 `admin_token` 视角剥离宿主机本地路径）及 `clients/apps/desktop-workbench` 中 `HarnessRuntimeConfigItem` 使用点；新增 `removable: bool` 通过 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]` 映射为 TS 可选属性 `removable?: boolean`，确保桌面工作台零改动编译通过。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md)、[架构决策记录](../../../../docs/architecture/decisions.md) 与 `testing/suites/client-protocol/tests.md`（合并 `origin/main` `0d6b9618` 后现存 `PROT-001..PROT-041`，本次新增用例编号自 `PROT-042` 起编至 `PROT-044`），遵循 `ADR-0007`、`ADR-0008`、`ADR-0011` 与 `ADR-0025` 既有契约治理规范，无需新增术语或 ADR。
