# M1-1：平台原语底座、依赖合规门禁与统一协议帧层

## Why

Stage 0 已完成工作区骨架与准入安全边界，但尚未落地三平台系统原语（`auriga-platform`）、供应链自动化合规门禁（`cargo-deny`）以及跨端共享通信的统一帧层与强类型指令契约（`auriga-contract`）。先推进 M1-1 底座切片，可在不依赖外部真实 Harness 凭据的前提下，通过三平台 CI 率先锁定 7-Crate 依赖图、本机安全隔离原语与统一线上帧协议，为后续 M1-2（ACP 驱动与双轨 SQLite 存储）与 M1-3（无头宿主单会话闭环）提供稳固基线。

## Success Criteria

遵循用户明确确认的 **M1-1 → M1-2 → M1-3** 分步推进策略，本变更仅交付 Milestone 1 第一阶段（平台与契约底座），须满足以下可验证判据：

- **SC1（完整 7-Crate 工作区与依赖方向门禁）**：新增第 7 个工作区成员 `crates/platform`（包名 `auriga-platform`），零工作区依赖且零异步运行时依赖；`crates/host/tests/workspace_dependency_rules.rs` 登记完整 7-Crate 依赖方向全绿（`auriga-remote-gateway` 传递闭包仍严格仅含 `auriga-contract`）；`commitlint.config.mjs` 增补 `"platform"` scope。
- **SC2（三平台系统原语完整落地）**：`auriga-platform` 在 Windows、macOS、Linux 三平台完整提供：应用数据与日志目录解析（含 macOS `transcript.db` 与 `blobs/` 云同步排除标记，并拒绝超级用户/系统服务账户运行）、物理路径规范化、非阻塞文件独占锁与伴随运行态元数据读写、操作系统真随机启动标识、Unix 登录 Shell `PATH` 安全快照（Windows 回退进程环境并剥离本机通道线索）与脱敏摘要、无 Shell 受管子进程组拉起与确定性回收（含受管进程树实时查询），以及短路径本机 Owner 通道（含对端操作系统用户核验并拒绝受管进程树连接）。
- **SC3（Rust 供应链合规门禁）**：根目录新增 `deny.toml`（严格对齐 `docs/dependencies.md` 第 3 节宽松开源许可证白名单、安全漏洞与官方来源限制），并接入 `.github/workflows/ci.yml` 持续集成门禁自动校验。
- **SC4（统一协议帧层、强类型指令与安全枚举兜底）**：`auriga-contract` 落地带 `type` 判别字段的顶层判别联合 `ClientFrame` / `ServerFrame`、长度前缀 JSON 编解码（读取头后、分配载荷缓冲前先强制校验 `MAX_CONTROL_FRAME_BYTES` 即 `256 KiB` 硬上限）、首批强类型宿主管控与单会话指令及强类型响应（`host_status` / `host_shutdown` / `host_doctor` / `session_create` / `session_prompt` / `session_cancel`，移除字符串 `action` 占位）、连接/订阅关闭原因枚举，以及全部线上枚举的未知值兜底（安全相关枚举一律失败关闭）。
- **SC5（样本回归与跨端 TypeScript 契约同步）**：`auriga-contract` 维护 v1 典型线上 JSON 样本回归测试（含未知字段与未知枚举值样本）；同步更新 `clients/packages/contract-client/src/generated/contract.ts` 与强类型 `SessionTransportPort`；全仓 `npm run check` 与 `npm run build:rust` 全绿通过。
- **SC6（明确非目标与边界隔离）**：M1-1 **不**移除 `auriga-harness-driver -> auriga-contract` 的 Stage 0 过渡依赖（留待 M1-2 接入 ACP 栈时移除），**不**引入 `tokio`、`rusqlite` 或 `tracing`（留待 M1-2/M1-3），**不**实现 `auri daemon` 运行时命令或真实 Codex 联调（留待 M1-3），**不**涉及密钥环/TPM/TLS/远程网关网络服务与桌面 UI（留待 M3/M4）。

## What Changes

- 新增工作区 Crate `crates/platform`（`auriga-platform`），集中收口三平台系统调用与 `unsafe` 边界（启用 `unsafe_op_in_unsafe_fn = "deny"`），提供目录解析与云同步排除、路径规范化、独占文件锁、真随机启动标识、受管子进程组拉起/回收/进程树注册表、登录 Shell 环境快照与脱敏 `PATH` 探测摘要、短路径本机 Owner 通道与对端用户/进程树核验。
- 新增 `deny.toml` 并在 `.github/workflows/ci.yml` 接入 `cargo-deny check` 门禁，验证全工作区 Rust 依赖许可证、已知漏洞与来源合规。
- **BREAKING**（首个正式版发布前按 ADR-0007 自由演进规则）：将 `auriga-contract` 的 `CommandEnvelope` 从无约束字符串 `action` + 泛型载荷重构为带判别联合的强类型指令 `CommandPayload` 与强类型响应 `CommandResponse` / `CommandOutcome`；补齐顶层联合帧 `ClientFrame` / `ServerFrame`、`DisconnectReason` / `SubscriptionCloseReason`、`WatchState` / `TimelineDelta` 等结构，以及纯同步长度前缀帧编解码器（`codec`）。
- 为 `auriga-contract` 全部线上枚举（含 `ClientKind`、`AccessScope`、`ContractErrorCategory`、`PrimitiveKind`、`DeltaMergeMode`、`AttentionUrgency`、`TimelineItemKind` 及关闭原因枚举）补充 `#[serde(other)] Unknown` 前向兼容兜底，同步加固 `auriga-control-plane`、`auriga-remote-gateway` 与 `auriga-host` 对 `Unknown` 变体的失败关闭处理。
- 新增 `auriga-contract` v1 典型线上消息样本回归测试，重新生成 `clients/packages/contract-client/src/generated/contract.ts`，并收紧 `SessionTransportPort` 为按强类型指令映射推导请求/响应类型。
- 同步登记新增/调整的第三方依赖至 `docs/dependencies.md`（`getrandom`、`windows-sys`、`libc` 与晋升 `serde_json` 至 `auriga-contract` 常规依赖），更新 `workspace_dependency_rules.rs` 与 `commitlint.config.mjs`。

## Capabilities

### New Capabilities
- `host-platform`: 跨平台（Windows / macOS / Linux）宿主底层系统原语边界（应用目录与云同步排除、路径规范化、非阻塞文件独占锁、真随机启动标识、无 Shell 受管子进程组拉起与回收、登录环境 `PATH` 安全快照、短路径本机 Owner 通道与对端用户/进程树核验）及 Rust 供应链依赖合规门禁。
- `client-protocol`: 跨端共享通信统一顶层帧层（`ClientFrame` / `ServerFrame`）、`256 KiB` 硬上限长度前缀编解码、首批强类型宿主管控与单会话指令契约、协议加法演进与安全枚举失败关闭兜底、v1 线上样本回归及 TypeScript 契约同步。

### Modified Capabilities
- 无。

## Impact

- **受影响代码与配置**：`Cargo.toml`、`Cargo.lock`、`crates/platform/`（新建）、`crates/contract/`、`crates/control-plane/`、`crates/remote-gateway/`、`crates/host/`、`clients/packages/contract-client/`、`clients/apps/desktop-workbench/`、`clients/tests/`、`deny.toml`（新建）、`.github/workflows/ci.yml`、`commitlint.config.mjs`、`docs/dependencies.md`。
- **协议与依赖**：`auriga-contract` 将 `serde_json` 由 `dev-dependencies` 移入 `dependencies` 以承载 `codec` 同步编解码；`auriga-platform` 引入 `getrandom`（全平台）、`windows-sys`（Windows）与 `libc`（Unix），严格保持零工作区依赖与零异步运行时耦合；`auriga-remote-gateway` 传递闭包仍严格只含 `auriga-contract`。
- **跨变更前置关系**：本变更（M1-1）归档后，M1-2 将基于 `auriga-platform` 与强类型契约落地 `auriga-harness-driver`（移除对 `auriga-contract` 的过渡依赖）及 `auriga-transcript` / `ControlStore` 双轨存储，M1-3 再装配 `SessionActor` 与 `auri daemon` 完成无头单会话闭环。

## Exploration

- **用户已明确确认的决策**：用户于 `2026-12-02` 明确指示按 **M1-1 → M1-2 → M1-3** 顺序分步推进 Milestone 1。
- **既有架构决策依据**：本变更所有协议、安全边界与平台选型严格承接已采纳的 `ADR-0001`（`TrustGate` 唯一准入）、`ADR-0003`（OS 随机 `host_boot_id`）、`ADR-0004`（`auri` 管理定位与本机权限双档）、`ADR-0005`（拒受管进程树、清通道环境变量线索）、`ADR-0007`（发布前自由演进、未知枚举失败关闭与 v1 样本回归）、`ADR-0008`（强类型指令联合与服务端静态持久级别）、`ADR-0011`（统一帧层、`256 KiB` 帧上限）、`ADR-0017`（本地应用数据目录双库分置与 Unix 登录 Shell `PATH` 快照）及 `ADR-0018`（`auriga-*` / `@auriga/*` 命名空间）；无需新增或修订 ADR。
- **术语表复核**：已核对 `openspec/GLOSSARY.md`（“能力凭证令牌”、“响应式通信三原语”、“会话事件定序戳”等语义完全一致，无需新增或修改术语条目）。
- **阻断性未知**：无；所有三平台原生边界均可在本地与 GitHub Actions Windows/macOS/Linux Runner 上独立自动验证。
