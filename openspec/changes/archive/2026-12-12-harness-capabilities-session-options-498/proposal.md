# Proposal: 演进驱动能力声明边界与可扩展会话选项模型（含连接健康度与按需扩展点）（#498）

## Why

完成父单 `#493` Wave A/B 落地后，当前后端能力矩阵、可扩展会话选项、连接健康探测、多步配置部分成功反馈与进程拉起并发池仍存在 5 类结构性缺口：
1. `HarnessCapabilities` 仅包含模型、权限、与 Codex 原生高阶操作标记，缺少对通用交互（审批、表单/URL 提问）、原生恢复、外部会话列举/预览与图像附件支持边界的显式声明，致使前端 `ComposerDock` 无法前置拦截不支持视觉输入的标准 ACP 驱动，外部会话入口也缺少明确能力态引导；
2. 除 `model`/`permissionMode`/`effort` 外，尚缺乏遵循 `Observed vs Override` 物理隔离原则的声明式、作用域分明（`session` vs `turn`）的可扩展会话选项模型，未来新驱动引入合理扩展开关时缺乏强校验与防 Prompt Cache 破坏边界；
3. `HostHarnessAdapter::connection_health(&self, connection_id)` 误将连接标识当成 `harness_id` 路由到 `select_backend`；`AcpHarnessSessionHandle::set_session_config` 在 `session/set_mode` 成功而后续 `session/set_model` 失败时直接丢弃已生效的模式变更，导致控制面状态与底层子进程状态漂移；
4. `auriga-proc-spawner` 采用单工作线程串行拉起，多目录探测或并发建连场景存在 `fork + exec` 队头阻塞；`descriptor.rs` 中声明式内置列表与分派匹配存在双处重复定义；桌面前端非品牌图标处残留多处 `"codex"` 硬编码特判；
5. `NativeLifecycle::TurnProcess`、非 stdio 服务型传输及新驱动本地混合配置文件（公开偏好与凭据同文件）的只读隔离边界尚未在权威架构文档中沉淀成硬性规范。

## Success Criteria

- **SC1（补齐 `HarnessCapabilities` 基础交互与模态边界位）**：为 `HarnessCapabilities` 增补带 `#[serde(default)]` 的 `supports_interactive_approval`、`supports_elicitation`、`supports_native_resume`、`supports_external_sessions`、`supports_external_preview` 与 `supports_image_attachments`（ACP 随握手 `promptCapabilities.image` 及 `sessionCapabilities.list`/`loadSession` 动态对齐），同步更新 `ProbeHarnessPort`、TS 导出、JSON Schema 与前端默认/Mock 能力。
- **SC2（作用域清晰的可扩展会话选项契约与强校验）**：引入 `SessionOptionScopeWire`（`Session | Turn | Unknown`）、`SessionOptionChoiceWire`、`SessionOptionDescriptorWire`、`HarnessCapabilities.option_descriptors`、`SessionCreateParams`/`SessionConfigUpdateParams`/`SessionSummary` 的 `session_options` 以及 `SessionPromptParams`/`ExternalSessionPromptParams` 的 `turn_options`；控制面 `domain::session_config` 强制校验数量上限（`32`）、键值字节上限（键 `64B` / 值 `512B`）、保留键防冲突、控制字符拒斥、作用域隔离与能力白名单（未声明键严格返回 `CapabilityUnsupported`），且常规会话建连与 `turn` 保持零覆写不变量。
- **SC3（修复 `connection_health` 归属、ACP 部分成功同步与常驻并发拉起池）**：移除 `HarnessPort` / `HarnessDriverBackend` 上按 `connection_id` 错调 `select_backend` 的误设计，下沉为 `HarnessSessionHandle::connection_health(&self) -> HarnessConnectionHealth` 直查真实通道与进程存活态；升级 `set_session_config` 返回 `SessionConfigApplyError { category, applied_patch }`，使 `SessionActor` 在 ACP 部分成功部分失败时推进已生效状态并广播摘要；将 `auriga-proc-spawner` 演进为 4 条永不回收 OS 线程的共享有界并发池（消除队头阻塞且保障 Linux `PR_SET_PDEATHSIG` 不误杀）。
- **SC4（声明式内置表收敛与桌面前端接入/去特判）**：`descriptor.rs` 收敛为单一声明列表驱动推导；桌面前端在 `ComposerDock` 接入 `supportsImageAttachments` 前置限制、在外部会话入口接入能力态势标识（兼容既有 `WKBN-029` 不隐藏不支持列举的切换验证流程），并清理除品牌图标映射与测试夹具外的全部硬编码 `"codex"` 特判。
- **SC5（架构红线与按需扩展点文档沉淀）**：在 [ADR 文档](../../../../docs/architecture/decisions.md) 新增 `ADR-0030` 明确 `TurnProcess` 与非 stdio 传输按需开启边界；在 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 增补本地混合配置文件窄白名单字段只读、严禁整树反序列化或触碰凭据字段红线。
- **SC6（协议闭环与全仓三连检全绿）**：保持 `CommandPayload` 与 `CommandResponse` `46` 个闭合指令变体，`ts_bindings` 与 `json_schema` 零漂移，`verify-suite.mjs`、`npm run check:spec`、`npm run check:web` 与 `npm run check:rust` 全绿通过，前端包含 Playwright 双内核真实验收。

## What Changes

- **协议契约（`crates/contract` + TS/Schema）**：扩展 `HarnessCapabilities`、`SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary`、`SessionPromptParams`、`ExternalSessionPromptParams` 及新增 `SessionOptionScopeWire`/`SessionOptionChoiceWire`/`SessionOptionDescriptorWire`；更新样本与自定义 `Debug` 脱敏实现并刷新导出产物。
- **控制面领域与端口（`crates/control-plane`）**：演进 `ports/harness.rs`（`SessionOptionPatch`、`TurnPromptOptions`、`SessionConfigApplyError`、`HarnessSessionHandle::connection_health`/`set_session_config`/`prompt_with_options`，清除错位 `HarnessPort::connection_health`）；扩展 `domain/session_config.rs` 语法/能力/作用域验证与 `domain/session_hub.rs` 部分成功同步及物理隔离快照。
- **下行驱动与宿主机适配（`crates/harness-driver` + `crates/host`）**：`spawner.rs` 演进为 4 线程常驻队列池；传输连接暴露实时 `is_alive()`；ACP 握手解析 `sessionCapabilities.list` 与 `promptCapabilities.image`；Codex 与 ACP 对齐能力声明、实时健康探测、部分成功回报及未声明扩展选项拒收；收敛 `descriptor.rs` 与更新 `probe_harness.rs`。
- **桌面前端（`clients/apps/desktop-workbench`）**：更新默认能力与 Mock 数据，接入 `supportsImageAttachments` 与外部会话能力提示，提取公共驱动显示名/默认驱动选取工具以清理非图标 `"codex"` 分支，并补充 Vitest 单测与 Playwright 双内核 E2E。
- **架构文档（`docs/architecture/`）**：更新 `decisions.md`（`ADR-0030`）与 `harness.md`。

## Capabilities

### New Capabilities
无

### Modified Capabilities
- `client-protocol`: 扩展 `HarnessCapabilities` 6 项交互/模态边界位与声明式 `optionDescriptors`，定义 `SessionOptionScopeWire`、`sessionOptions` 与 `turnOptions` 契约、脱敏 `Debug` 与旧版 `v1` 兼容导出规则。
- `acp-driver`: 增加 4 线程常驻拉起池 `auriga-proc-spawner`、基于通道与进程实态的 `HarnessSessionHandle::connection_health`、`sessionCapabilities.list` 握手读取、`supports_image_attachments` 与能力矩针对齐、`SessionConfigApplyError` 部分成功状态回传、未声明扩展选项拒收及 `descriptor.rs` 单列表收敛规范。
- `session-execution`: 定义可扩展 `sessionOptions`/`turnOptions` 的控制面物理限制、保留键防冲突、作用域/枚举/能力校验、`Observed vs Override` 零隐式覆写不变量，及 `SessionActor` 对部分成功部分失败 `applied_patch` 的持久化与流广播同步规则。
- `desktop-workbench`: 在输入停靠栏接入 `supportsImageAttachments` 前置限制，在外部会话入口呈现能力状态引导（保持对降级检测测试的兼容性），并在全部非图标业务代码中消除 `"codex"` 硬编码特判。

## Impact

- 受影响 Rust 模块：`crates/contract/src/lib.rs`、`crates/harness-driver/src/{transport/*, engines/{acp/*, codex_app_server/*}}`、`crates/control-plane/src/{ports/harness.rs, domain/{session_config.rs, session_hub.rs}, app/mod.rs}`、`crates/host/src/{probe_harness.rs, harness_adapter/{descriptor.rs, spi.rs, mod.rs, drivers/acp/*, drivers/codex/*}}`。
- 受影响生成与前端资产：`clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`crates/contract/tests/fixtures/v1/wire_samples.json`、`clients/apps/desktop-workbench/src/**`、`clients/tests/**`。
- 受影响测试与文档：`crates/{contract,control-plane,harness-driver,host}/tests/**`、`docs/architecture/{decisions.md, harness.md}`、`openspec/specs/**`、`testing/suites/**`。
- 明确约束：严格遵守 [工作区依赖边界](../../../../docs/architecture/backend/overview.md) 与 [Harness 管控原则](../../../../docs/architecture/backend/harness.md)；不触碰 `.agents/**`、`Cargo.toml` 第三方依赖清单保持不新增外部包。

## Exploration

- **代码实核结论**：
  - `crates/host/src/harness_adapter/mod.rs` 原 `connection_health(&self, connection_id)` 确实调用 `self.select_backend(connection_id)`，且生产调用数为 `0`（仅 1 处单元测试）；
  - `crates/harness-driver/src/engines/acp/connection.rs` `SessionCapabilities` 目前仅解析 `load`/`resume`（且已有集成测试明确断言 ACP v2 `"session": {}` 时 `!supports_load_session`），故保持 `load`/`resume` 原解析规则不变，增量解析 `list` 映射 `supports_external_sessions`；
  - `crates/host/src/harness_adapter/drivers/acp/session.rs` 当前顺序调用 `session/set_mode` 与 `session/set_model`，第二步失败会直接 `?` 提前退出导致控制面漏同步已切换的权限模式；
  - 前端 `clients/apps/desktop-workbench/src/` 中存在约十余处非图标 `"codex"` 展示名/默认选择硬编码，需保留 `icon-paths.ts` 图标映射及 `mock-transport.ts` 测试数据外全量通用化。
- **兼容性核验**：`SessionSummary` 与入参结构体上全部新增 `bool`、`Vec` 与 `BTreeMap` 均带 `#[serde(default)]`（Map 配合 `skip_serializing_if = "BTreeMap::is_empty"` 与 TS `optional` 可选属性），确保历史 `v1` JSON 与现有未设扩展选项的 TS/Rust 上游调用平滑兼容；保留既有 `WKBN-029` 外部会话弹窗切换至不支持列表探测的 `pi` 查看权威降级提示流程。
