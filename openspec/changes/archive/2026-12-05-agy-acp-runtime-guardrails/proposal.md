# Proposal

## Why

Auriga 现已具备跨平台标准 ACP 驱动与桌面多节点工作台，但尚未接入 Google Antigravity（`agy`）官方 ACP 运行时，也缺少针对个人订阅账号的防封号风控护栏（零凭证触碰、节点级子进程并发上限、只读 Singleflight 合并与 `401`/`403`/`ToS`/`429` 快速熔断）。现按照 GitHub Issue #273，在严格遵守官方条款 Clause 6 与 Auriga 7-Crate 隔离边界的前提下，以 BYO-CLI（本机通过 `stdio` 拉起未修改的官方 `agy acp`）主线完成全栈接入与风控防护闭环。

## Success Criteria

- **SC1（零凭证触碰与 BYO-CLI 隔离边界）**：Auriga 全仓库严禁读取、解析、缓存、备份或转发 `~/.config/antigravity`、`~/.gemini/antigravity-cli` 及任何关联 Google 账号 OAuth Token/Cookie/刷新令牌；严禁构建多账号池化轮询/切换器；受管 `agy` 子进程启动前剥离本机 IPC 线索并保持环境变量最小化净化，严格由官方 `agy acp` 自主完成完整 Agent Loop，支持可配置任务级子代理递归深度（默认 `3`）与速率限流。
- **SC2（节点级并发上限、只读 Singleflight 与反脉冲预热）**：在宿主下行适配器按 `harness_id` 施加节点级子进程全局并发上限信号量（`agy` 默认 `2`，合法范围 `1..=3`；覆盖活跃受管会话与只读元数据探测）；`list_external_sessions` 与 `preview_external_session` 对同工作区/同会话并发只读查询通过 Singleflight 合并为单次底层 `agy acp` 拉起，并在完成后或宿主停机时立即回收子进程树；严禁宿主启动或侧栏渲染触发批量后台恢复/预热。
- **SC3（风控与鉴权快速熔断器）**：一旦捕获 `401`/未认证、`403`/`Terms of Service`/`restricted`/`suspended` 或 `429`/配额耗尽语义错误，立即在宿主与控制面将目标 `harness_id` 切入 `Open` 熔断态，分类映射为强类型风控错误（`HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`、`HarnessCircuitOpen`），阻断后续新建、恢复、外部列表/预览及后台重连尝试，直至本机管理员经 `harness_circuit_reset` 显式手动重置。
- **SC4（跨端契约、`LocalAdmin` 裁剪与桌面工作台接入）**：扩展 `ContractErrorCategory`、`HostDoctorSummary` 与三条仅限本机授权（`LocalOwner` / `LocalAdmin`）指令 `harness_config_list`、`harness_config_update`、`harness_circuit_reset` 并同步 `ts-rs` 绑定；在现有 `HostOpsPanel`（`ops` 视图）中接入 `Antigravity (agy)` 开关、自定义路径、并发上限选择、合规提示与熔断告警/手动重置交互，在新建会话与外部原生会话中增加 `agy` 预设；`remote_client` / `remote_notifier` 严禁可见或调用任何 Harness 配置与熔断重置入口；双内核渲染零溢出、零原生 `<select>`、零 `innerHTML`。
- **SC5（`auri doctor` 诊断与合规环境提示）**：`auri doctor`（及控制面 `host_doctor`）默认纳入 `agy` 探测，在线/离线输出二进制发现状态、可选有界 `--probe-acp` 握手探针（熔断态跳过）、并发配额、熔断状态与环境合规建议（远程网关开启或无头远端部署时标记推荐 BYOK 通道），且全链路诊断与日志零泄漏环境变量值、路径秘文或令牌。
- **SC6（测试边界与 L6 如实标记）**：基于标准 ACP（v2 优先、v1 回退）与脱敏 Mock 夹具完成 Rust 与 Playwright `chromium` + `webkit` 双内核端到端回归，预留 `#[ignore]` 真实 `agy acp` L6 探针；当前环境缺失独立 `agy` CLI 二进制时按规范记 `not-run` 而不以 Mock 冒充真机。
- **非目标（Non-Goals）**：
  - 不实现多个人订阅账号池化轮询/切换（违背 Clause 6c）；
  - 不读取或管理 Antigravity 凭证目录文件（违背 Clause 6a）；
  - 不在本变更内新建独立 `Settings Modal` 顶栏弹窗或右侧文件增删改行数统计面板（留待后续独立 UI 变更）。

## What Changes

- **协议契约与客户端内核（`auriga-contract` & `@auriga/contract-client`）**：新增风控错误分类、熔断状态/原因与部署合规建议前向兼容枚举，扩展 `HostDoctorSummary` 的 `harnesses` 诊断明细，新增 `harness_config_list`、`harness_config_update`、`harness_circuit_reset` 强类型指令与对应 TypeScript 绑定及传输映射。
- **控制面（`auriga-control-plane`）**：在 `HarnessPort` 增加配置读写、熔断检查与重置接口；在 `ControlPlaneApp` 严格按 `LocalAdminToken` 授权裁剪配置与重置指令，并在 `SessionHub` 与外部会话编排入口前置检查熔断态短路阻断，同时保持零依赖 `auriga-transcript` 与 `auriga-harness-driver`。
- **驱动与宿主风控引擎（`auriga-harness-driver` & `auriga-host`）**：扩展 `HarnessRegistryConfig` 支持内置 `agy`（默认子命令 `["acp"]`）与 `AURIGA_AGY_ACP_CMD`/`AURIGA_AGY_ACP_ARGS`；新建 `harness_guardrails` 模块落地 `data_dir/harness-config.json` 原子配置存储、`HarnessCircuitBreaker`、`HarnessConcurrencyGate`、只读 `ReadOnlySingleflight` 及部署合规检测；在 `HostHarnessAdapter` 接入并发上限、Singleflight、风控分类熔断、子代理深度/速率限制与五步停机回收；扩展 `auri doctor` 与 `host_doctor`。
- **桌面工作台（`@auriga/desktop-workbench`）**：在新建会话、外部原生会话与 presets 接入 `agy`；在现有 `HostOpsPanel` 新增「本地节点 Harness 与风控护栏」卡片（含 `agy` 配置、并发上限、BYOK 合规提示、熔断横幅与手动重置）及 `HostDoctorSummary` 扩展展示，完善 `mock-transport.ts` 夹具及单测/双内核 Playwright 回归。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `acp-driver`: 新增 Google Antigravity（`agy`）BYO-CLI 标准 ACP 接入、零凭证触碰、节点级并发硬上限、只读 Singleflight 合并、子代理委派深度/速率限流及风控鉴权熔断护栏契约。
- `client-protocol`: 新增 Harness 风控错误分类、熔断与合规建议枚举、扩展 `HostDoctorSummary` 以及仅限本机管理的 `harness_config_list`/`harness_config_update`/`harness_circuit_reset` 强类型指令契约。
- `host-daemon`: 扩展 `auri doctor` 与宿主 `host_doctor` 对 `agy` 二进制探测、可选 ACP 探针、熔断态与本地/远程 BYOK 合规建议输出，并预留可配置真实 `agy acp` L6 探针。
- `desktop-workbench`: 在新建/外部会话入口增加 `agy` 预设，在 `HostOpsPanel` 新增本地 Harness（含 `Antigravity (agy)`）配置、风控熔断告警/手动重置与扩展诊断展示，并维持权限裁剪与双内核零溢出。

## Impact

- **Rust Crates**：`crates/contract`、`crates/control-plane`、`crates/harness-driver`、`crates/host`（不新增第三方 crate 依赖，维持 `workspace_dependency_rules.rs` 单向门禁）。
- **前端工程**：`clients/packages/contract-client`（含生成的 `contract.ts`）、`clients/apps/desktop-workbench`、`clients/tests/`。
- **跨变更承接**：复用已合入 `main` 的 `#272`（`acp-turn-watchdog-and-attachments`）看门狗与附件透传底座；独立 `Settings Modal` 与右侧文件变更统计面板留待后续 UI 变更。

## Exploration

- **用户已明确确认的决策（2026-12-05）**：
  1. **分支基线**：直接基于最新 `origin/main`（已合入 `#270` 与 `#272`）创建独立 worktree 分支实施。
  2. **Phase 1 协议摸底替代方案**：当前本机未检测到独立 `agy` CLI 可执行文件；先基于标准 ACP 协议与脱敏 Mock 夹具完成全链路实现与测试，预留 `--ignored` 真实 `agy` L6 探针并在验收中如实记 `not-run`。
  3. **交付范围与 UI 落点**：采用单次全栈 OpenSpec 变更；前端在现有 `HostOpsPanel` 接入 `Antigravity (agy)` 配置、诊断与熔断重置，独立 `Settings Modal` 与右侧文件增删改行数统计面板留待后续 UI 变更。
- **领域术语复核（[docs/glossary.md](../../../../docs/architecture/glossary.md)）**：复核“会话串行化执行体”“响应式通信三原语”等定义，本次新增 Harness 并发门控与风控熔断器属于既有下行调度与运维边界扩展，无冲突或新增全域领域术语。
- **架构决策复核（[docs/architecture/decisions.md](../../../../docs/architecture/decisions.md)）**：严格遵守 `ADR-0001`/`ADR-0004`/`ADR-0005`/`ADR-0013`（管理指令经 `LocalAdminToken` 授权、`control-plane` 通过 `HarnessPort` 依赖反转保持零驱动与零存储耦合、`control.db` 备份不被本地路径配置污染），不引入架构例外，无需新增 ADR。
