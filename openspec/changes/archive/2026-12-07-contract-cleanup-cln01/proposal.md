# CLN-01：物理清退已下线并发池/熔断/预热协议契约并沉淀双轨接入规范

## Why

在前后端所有消费方（Wave 1 #339 `FE-01`、#340 `HA-01`、#341 `CP-01` 与 Wave 2 #342 `HA-02`）均已完成与并发池、二态风控熔断器及会话输入预热的解耦后，共享协议契约（`auriga-contract` / `@auriga/contract-client` / JSON Schema）、控制面、`auri probe`、工作台 `mock-transport.ts` 及架构文档中仍残留大量废弃指令、过渡字段和桩分支；同时，工作台新建会话弹窗尚未将默认权限策略与驱动能力候选透传至 `session_create.{model, permissionMode}`。需要通过本收官变更完成物理净身、前端创建期配置对接与双轨 `HarnessDescriptor` 规范沉淀，并正式关闭主线 #271。

## Success Criteria

- `SC1`（共享协议契约与生成物零残留净身）：从 `auriga-contract` 物理移除 `SessionPrewarm`、`HostConcurrencyUpdate`、`HarnessCircuitReset` 三类指令与载荷、全部全局/单驱动并发上限常量与字段、熔断状态/原因/错误分类与部署建议枚举及合规提醒文本字段；重新生成零漂移的 `contract.ts`、`auriga-protocol.v1.schema.json` 与 `wire_samples.json`，并同步更新 `clients/tests/contract-types.test.ts` 正负向类型断言与指令分支总数断言。
- `SC2`（控制面、探针、CLI 与前端 Mock 清理）：物理移除 `crates/control-plane`（`HarnessPort`、门面与 `SessionHub`）、`crates/host`（`probe_harness.rs`、`harness_guardrails.rs`、`harness_adapter/*`、`runtime.rs`、`bin/auri.rs`）及工作台 `mock-transport.ts`、`ops-helpers.ts`、`SettingsCenterPreview.tsx`、`ComposerPreview.tsx` 中的对应死代码与兼容桩；保留 `LoginEnvProvider::spawn_prewarm`（登录环境采样）与旧版 `harness-config.json` 未知字段向后容忍读取，且全仓源码与活跃规格/测试套件中无任何已下线并发池、二态熔断器、`session_prewarm`、`ReadWarmer`、`TryEvictIdleHarness`、`WarmSessionEntry`、`evict_one_idle_warm_session` 残留。
- `SC3`（工作台新建会话与默认策略顺畅对接 `session_create.{model, permissionMode}`）：`NewSessionModal` 接入所选驱动 `HarnessCapabilities` 展示受控模型与权限模式选择器，依据 `defaultPermission` 语义安全映射当前驱动支持的初始 `permissionMode`（无 `permissionModes` 时置 `null`，绝不硬编码 CLI 标志，保持 `useWorktree` 默认 `false` 不破坏现有交互），并由 `DesktopWorkbenchApp` 在 `session_create` 完整透传 `{ model, permissionMode }`，通过单测与双内核 E2E 验证。
- `SC4`（沉淀双轨标准接入规范与文档闭环）：在 `docs/architecture/decisions.md` 新增 `ADR-0026` 确立「纯粹对接、零干预原生运行」边界与「`HarnessDescriptor` + `SharedServer` / `SessionProcess` 双生命周期轨道」标准接入模板（同步按规程在 `ADR-0023` 顶部追加修订指向），并更新 `docs/architecture/{overview.md, modules.md, frontend.md, protocol.md}`、`README.md` 与受影响长期规格及测试套件。
- `SC5`（全仓验证门禁全绿）：`npm run check`（含 `check:spec`、TypeScript 严格检查、Vitest、安全守卫、Playwright `chromium` + `webkit` 双内核 E2E）、`npm run check:rust`（含 `cargo fmt --check`、`clippy -D warnings`、全工作区单测/集成测试/doctests、`workspace_dependency_rules` 与 `ts_bindings`/`json_schema` 零漂移校验）以及 `cargo deny --all-features --locked check` 退出码均为 `0`。

## What Changes

- **BREAKING（发布前协议清理，依据 ADR-0007）**：从 `auriga-contract`（`CommandPayload` / `CommandResponse`）物理移除 `session_prewarm`、`host_concurrency_update` 与 `harness_circuit_reset` 三类指令及对应参数/结果结构体；移除 `HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire`、`ContractErrorCategory::HarnessCircuitOpen`、`DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES` / `MIN_GLOBAL_MAX_CONCURRENT_PROCESSES` / `MAX_GLOBAL_MAX_CONCURRENT_PROCESSES` 常量，并将 `HarnessConfigUpdateParams`、`HarnessConfigListResult`、`HarnessRuntimeConfigItem` 与 `HarnessDoctorEntry` 精简为真实生效字段（移除全部并发上限、活跃进程计数字段、熔断字段、合规建议枚举及 `guardrailNotice`）。
- 同步更新 `wire_samples.json`、`contract.ts`、`auriga-protocol.v1.schema.json` 及 `clients/tests/contract-types.test.ts`（指令判别联合收敛为 41 个闭合变体）。
- 清理 `crates/control-plane` 与 `crates/host` 中的 `TryEvictIdleHarness`、`WarmSessionEntry`、`ActorWarmupPhase`、`prewarm_idle_reclaim_seconds`、`prewarm_idle_reclaim_override`、`evict_one_idle_warm_session`、`prewarm_session`、`host_concurrency_*`、`harness_circuit_reset`、`circuit_open_error`、`DEFAULT_EXTERNAL_READ_WARMER_TTL`、`DEFAULT_CODEX_READ_WARMER_TTL`、`evict_read_warmers_for_workspace`、`evict_read_cache*` 及相关测试/CLI/探针桩分支。
- 清理桌面前端 `mock-transport.ts`、`SettingsCenterPreview.tsx`、`ComposerPreview.tsx`、`ops-helpers.ts` 对应废弃分支；扩展 `NewSessionModal`、`settings-helpers.ts` 与 `DesktopWorkbenchApp.tsx`，按驱动声明能力与设置中心 `defaultPermission` 语义映射并透传 `session_create.{model, permissionMode}`。
- 登记 `ADR-0026`，修订 `ADR-0023` 顶部标注，更新 `docs/architecture/{overview.md, modules.md, frontend.md, protocol.md}`、`README.md` 及长期规格/套件。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `client-protocol`：物理移除 `session_prewarm`、`host_concurrency_update`、`harness_circuit_reset` 契约、全局/单驱动并发字段、风控熔断枚举与 `HarnessCircuitOpen` 错误变体，更新 `CommandPayload` 闭合变体计数、`contract.ts` 与 JSON Schema。
- `session-execution`：移除控制面 `session_prewarm`、空预热 `180s` 短 TTL 策略、`WarmSessionEntry` 空闲驱逐与 `evict_read_warmers_for_workspace` 调用，统一标准空闲卸载阈值（`600s`）。
- `acp-driver`：移除驱动与适配器上仅存的旧读池兼容签名（`DEFAULT_EXTERNAL_READ_WARMER_TTL`、`DEFAULT_CODEX_READ_WARMER_TTL`、`evict_read_cache*`、`with_external_read_warmer_ttl`、`cancel_read_warmer_now`）及风控熔断状态描述对齐。
- `host-daemon`：对齐 `auri doctor`、`host_doctor` 与 `auri probe` 精简诊断字段（不再携带并发配额、熔断状态、`deploymentAdvisory` 与 `guardrailNotice`）。
- `host-platform`：移除已失效的跨平台工作区级外部只读连接池 `ExternalReadWarmer` 驱逐要求（随读池物理清退同步退役）。
- `desktop-workbench`：清理前端测试桩/预览台中残余的 `host_concurrency_update`、`harness_circuit_reset` 与 `session_prewarm` 契约依赖，并实现 `NewSessionModal` 基于驱动 `HarnessCapabilities` 与 `defaultPermission` 语义映射透传 `session_create.{model, permissionMode}`。

## Impact

- Rust 工作区：`crates/contract`、`crates/control-plane`、`crates/host`（不影响 7-Crate 单向依赖拓扑与 `auriga-remote-gateway` 隔离边界）。
- 协议与 Schema：`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`crates/contract/tests/fixtures/v1/wire_samples.json`。
- 前端工作区：`clients/packages/contract-client`、`clients/apps/desktop-workbench`、`clients/tests/*`。
- 架构与规格文档：`docs/architecture/{decisions.md, overview.md, modules.md, frontend.md, protocol.md}`、`README.md`、`openspec/specs/*`、`testing/suites/*`。

## Exploration

- 已同步 `origin/main`（`8ca34fd5`）并创建独立功能分支 `refactor/cln01-contract-cleanup`。
- 已完成全仓盘点并与用户/规划模型确认两项边界裁决：① `NewSessionModal` 采用能力驱动 + 语义默认映射对接 `session_create.{model, permissionMode}`，保留 `useWorktree` 默认 `false` 兼容既有交互；② 彻底清退 `HarnessCircuitOpen`、`HarnessDeploymentAdvisoryWire`、`guardrail_notice`、`ActorWarmupPhase`/`prewarm_idle_reclaim_seconds` 及仅剩空签名的 `DEFAULT_*_READ_WARMER_TTL` / `evict_read_cache*`，同时保留 `LoginEnvProvider::spawn_prewarm` 与旧版 `harness-config.json` 未知字段向后兼容读取。
- 术语复核：[docs/glossary.md](../../../../docs/architecture/glossary.md) 已有核心术语无需改名或新增；架构级双轨规范将按规程登记为 `ADR-0026`。
