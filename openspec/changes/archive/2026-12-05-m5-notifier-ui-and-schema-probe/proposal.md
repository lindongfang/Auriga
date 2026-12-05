# Proposal: M5-2 桌面 RemoteNotifier 审批治理、公开协议 JSON Schema 与本地模拟协议探针宿主

## Why

M5-1（PR #280）已落地 `RemoteNotifier` 作用域隔离、`control.db` v5 `push_targets` 签名账本、同事务双向级联擦除及定长 `256B` RFC 9180 HPKE 加密 `AttentionDigest` 底座；当前前置依赖 `#268`、`#269`、`#273` 与 `#274` 也已全部合入 `main`。为完整交付 Issue `#275`（Milestone 5：外部移动端与推送中继对接）的跨仓库产品化闭环，仍需交付：面向独立外部仓的公开协议版本化 JSON Schema 单一真源导出与防漂移门禁、零 AI 凭据与零外部二进制依赖的本地模拟协议探针宿主（`auri probe`），以及桌面工作台面向 `RemoteNotifier` 的 2A 指纹审批与推送绑定治理 UI，同时顺手收口 M5-1 审阅留存的非阻断加固项。

## Success Criteria

- **SC1（公开协议版本化 JSON Schema 单一真源与零运行时污染）**：以 `auriga-contract` 为唯一真源导出版本化 JSON Schema 至 `schemas/protocol/v1/` 并提供多语言对接指南（覆盖 `ClientFrame`、`ServerFrame`、`CommandPayload`、`CommandResponse`、`WatchState`、`AttentionDigestPlaintext` 及核心共享模型）；建立 `AURIGA_UPDATE_JSON_SCHEMA=1` 再生与默认严格逐字比对 `cargo test` 门禁，验证 `v1` 线上样本与 Schema 兼容，且 `schemars` 严格限定为 `[dev-dependencies]` 与 `#[cfg_attr(test, ...)]`，不进入生产二进制并通过 `cargo deny check --locked`。
- **SC2（本地模拟协议探针宿主 `auri probe` 隔离边界与剧本完整）**：在无头 `auri` CLI 交付 `auri probe` 子命令，严格复用真实 `HeadlessHost`、`ControlPlaneApp`、`TrustGate`、`SqliteControlStore`（v5）、`TranscriptStore` 与 `RemoteGateway`（Direct TLS 1.3 Only + ES256 JWS + 2A 配对），内部注入零 AI 凭据、零外部子进程且确定性响应的 `ProbeHarnessPort`；支持一键生成隔离临时目录、默认绑定 `127.0.0.1:0`（未显式传入 `--allow-non-loopback` 禁止绑定非回环地址）、向 `stdout` 输出单行就绪 JSON（含真实 `nodeId`、TLS SPKI、初始配对码与本机 Owner 端点）、内置标准多块流式、主子 `0ms` 并发审批、`[PROBE_FAIL]` 异常终态、`[PROBE_LAG]` 真实 `StreamLagged`（触发 `>256` 帧溢流）与外部原生会话只读/登记剧本，并在 `SIGINT`/`SIGTERM`/Owner 停机指令下确定性清理全部临时资源与回收锁。
- **SC3（桌面工作台 `RemoteNotifier` 2A 审批与推送绑定治理 UI）**：在 `@auriga/desktop-workbench` 的本机运维面板 `HostOpsPanel` 中，仅面向本机管理/所有者视图（`local_owner` / `local_admin`）补齐：`notifier` 与 `client` 待审 2A 请求的角色明确区分及中继作用域警告、待审审批确认弹窗内突出展示请求角色与限制、已配对设备列表中展示 `notifier` 的 `boundPushTargetCount` 与 `client` 的推送就绪绑定状态（`pushTargetConfigured` / `pushBindingNotifierId`，零泄露原始 HPKE 公钥与完整 `pt_*`）、以及按角色分级提示级联擦除/踢出影响的二次确认撤销；严格遵守零 `innerHTML`、零原生 `<select>` 与 Playwright `chromium` + `webkit` 双内核窄视口零溢出。
- **SC4（三方跨端协同总验收闭环）**：在基于真实 `HeadlessHost` + `RemoteGateway` + `ProbeHarnessPort` 启动的隔离无头节点上，验证「模拟外部移动端（`RemoteClient`）+ 模拟推送中继（`RemoteNotifier`）+ 桌面控制端（`LocalOwner`）」三方同连协同：免顶号串行排队、主子并发抢批（桌面抢批引发 `alert -> silent` 与真实 HPKE 私钥解密验真）、`[PROBE_LAG]` 触发 `StreamLagged` 后历史页补全、`[PROBE_FAIL]` 触发异常 `alert`，以及撤销中继/客户端同事务级联断连。
- **SC5（M5-1 留存 Minor 加固收口）**：在 `crates/control-plane` 补齐 M5-1 R1 审阅记入的两项局部加固（① `session_hub.rs` 排队提示词出队 `dispatch_prompt_now` 失败时联动 `self.attention.transition_session_failed`；② `ports/control_store.rs` `PushTargetRecord` 自定义脱敏 `Debug` 隐匿 `hpke_public_key_b64` 与完整 `push_target_id`），保持零协议破坏。
- **SC6（架构门禁与 Milestone 5 收官文档同步）**：严守 7-Crate 单向依赖图与 `auriga-remote-gateway` 传递闭包仅依赖 `auriga-contract`（通过 `workspace_dependency_rules` 与 `cargo deny --locked`）；顺延登记 `ADR-0025` 并更新 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md`（标记 Milestone 5 完成收官）及 `README.md`。

## What Changes

- **公开协议 Schema 真源导出（`crates/contract`、`schemas/protocol/v1/`、`Cargo.toml`、`deny.toml`）**：
  - 在工作区声明 `schemars` 并仅在 `auriga-contract` `[dev-dependencies]` 启用，为 `crates/contract/src/lib.rs` 中全部线上 DTO 与顶层帧挂载 `#[cfg_attr(test, derive(schemars::JsonSchema))]`（不改变生产序列化行为）。
  - 新增导出文件 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 `schemas/protocol/v1/README.md`，并在 `auriga-contract` 测试集新增逐字防漂移与 `v1/wire_samples.json` 结构一致性检验。
- **模拟协议探针宿主与 M5-1 加固（`crates/control-plane`、`crates/host`）**：
  - `crates/control-plane`：在 `session_hub.rs` 补齐排队派发失败的 `AttentionTracker` 状态转移，并为其补单测；为 `PushTargetRecord` 实现脱敏 `Debug`。
  - `crates/host`：新增 `probe_harness.rs`（实现进程内确定性 `HarnessPort`），扩展 `HeadlessHostConfig` 支持注入内部探针后端并在 `bin/auri.rs` 新增 `auri probe` 隔离启动命令（支持 `--listen`、`--allow-non-loopback`、`--data-dir`、`--ready-json` 等管理/仿真参数，绝不违背 `ADR-0004` 向 CLI 暴露会话/审批命令）。
- **桌面工作台治理 UI（`clients/apps/desktop-workbench`、`clients/tests`）**：
  - 在 `pairing-helpers.ts` 新增纯逻辑设备角色摘要统计、推送绑定脱敏标签格式化、待审角色警告文案与分级撤销提示构建函数及 Vitest 单测。
  - 更新 `HostOpsPanel.tsx` 与 `styles/tokens.css`（或组件样式类），补齐 `RemoteNotifier` 审批标识、绑定状态脱敏摘要、角色计数栏与分级确认文案，并新增 `WKBN-017` Playwright 双内核测试用例。
- **跨端联合总验收与架构文档收官（`crates/host/tests/`、`docs/`、`README.md`）**：
  - 新增 `crates/host/tests/m5_probe_and_cross_client_e2e.rs`（`DAEM-028`、`DAEM-029`）验证探针隔离、三方免顶号抢批、`StreamLagged` 与全目录日志脱敏。
  - 登记 `ADR-0025` 并同步 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md` 与 `README.md`。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 新增从 `auriga-contract` 单一真源导出的版本化公开协议 JSON Schema 资产、逐字漂移门禁与运行时零新增依赖约束
- `host-daemon`: 新增 `auri probe` 隔离本地模拟协议探针宿主模式，以及模拟外部移动端、推送中继与桌面工作台三方同连协同与并发抢批总验收闭环
- `desktop-workbench`: 在 `HostOpsPanel` 新增 `RemoteNotifier` 2A 审批角色与作用域核对提示、已配对中继与客户端推送绑定脱敏摘要及级联影响分级撤销交互

## Impact

- **受影响文件与目录**：`Cargo.toml`、`Cargo.lock`、`deny.toml`、`crates/contract/`、`schemas/protocol/v1/`、`crates/control-plane/src/{domain/session_hub.rs, ports/control_store.rs}`、`crates/host/src/{bin/auri.rs, lib.rs, runtime.rs, probe_harness.rs}`、`crates/host/tests/`、`clients/apps/desktop-workbench/src/workbench/{HostOpsPanel.tsx, pairing-helpers.ts}`、`clients/tests/`、`docs/`、`README.md`。
- **对在途分支影响**：`#268`、`#269`、`#273`、`#274` 均已合入 `main`；本变更仅增量扩展协议 Schema 导出、宿主探针入口及桌面远端运维卡片，不修改 `auriga-contract` 线上 JSON 线格式，不触碰 `crates/harness-driver`、`crates/transcript` 与 `crates/remote-gateway`。

## Exploration

- **用户已确认基线**：用户已先后确认按照 Issue `#275` 顺序推进 Milestone 5，并在 M5-1（PR #280）合入 `main` 后确认继续启动 M5-2（`m5-notifier-ui-and-schema-probe`）收官整个 Milestone 5。
- **`ADR-0004` 与 `auri probe` 边界核查**：`crates/host/src/bin/auri.rs` 严禁向 CLI 暴露 `session` / `prompt` / `approve` 等会话交互能力；`auri probe` 仅作为带隔离目录、`127.0.0.1` 回环默认限制及进程内确定性 `ProbeHarnessPort` 的**模拟守护启动模式**（等同独立配装版 `daemon start`），所有会话与审批仍严格经由连接至共享控制通道的远端/本机客户端协议帧驱动，完全遵守 `ADR-0004`。
- **桌面前端字段可用性核查**：M5-1 已在 `PairedDeviceSummary` 与 `PendingPairingRequestSummary` 定义好 `role`、`pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount` 并导出至 `clients/packages/contract-client/src/generated/contract.ts`，M5-2 `WKBN-017` 可直接消费这些类型而无需改写线上协议。
- **术语表核对（`docs/glossary.md`）**：已核对现有术语（`AttentionDigest`、`CapabilityToken`、`SessionActor`、`Hot-Swappable Remote Gateway`），本变更仅沿用既有核心术语并在 Schema 文档注释中引用，无需向术语表新增概念词条。
