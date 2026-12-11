# Plan

## Execution Model

- **基线与分支**：基于本地功能分支 `acp_codex_driver_split`（基线 `de199de8`）开展规划与后续重构；本变更属于纯内部多驱动架构拆分（`.openspec.yaml` 标记 `skip_specs: true`）。
- **独立隔离原则**：`tests.md` 已在尚无任何编码对话的纯规划会话中起草完成。严格遵循 `openspec/config.yaml` 门禁规程——必须先通过独立 `reviewer` 编码前门禁（`## Code Review` 标为 `passed`），并**切换至不继承规划与测试起草上下文的全新独立 `coder` 会话**后方可开始 `apply` 编码；集成交付阶段固定单一干净 Git `commit SHA` 后，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与靶向检视。
- **两道门禁**：① 编码前门禁（`verify-suite.mjs` 与 `npm run check:spec` 通过后，独立 `reviewer` 对照绑定 `[Lens-*]` 审查全部规划产物并达成收敛判据）；② 集成交付门禁（锁定干净 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行执行）。

## Parallel Assessment

- 鉴于 `WP1` 与 `WP2` 均需同步更新 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` 且 `WP2`–`WP5` 依次消费前者抽出的 SPI、共享内核、驱动目录与静态护栏，各工作包在单 worktree 内严格按 `WP1 -> WP2 -> WP3 -> WP4 -> WP5` 顺序串行推进，可共享 Cargo 构建缓存并避免接口签名漂移与目录合并冲突。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 解耦 `auriga-harness-driver` 的 ACP/Codex `elicitation` 线结构与 Codex `activeTurnNotSteerable` 错误判定并同步迁移宿主调用点（`SC1`, `SC2` / `DRVA-001`, `DRVA-002`） | none | coder | `crates/harness-driver/src/lib.rs`, `crates/harness-driver/src/elicitation.rs`, `crates/harness-driver/src/error.rs`, `crates/harness-driver/src/engines/acp/`, `crates/harness-driver/src/engines/codex_app_server/`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` | 协议中立 `elicitation.rs`/`error.rs`、归位各引擎方言模块、保持 `lib.rs` 兼容导出并重导出 `is_codex_active_turn_not_steerable` | `cargo test -p auriga-harness-driver --locked` |
| WP2 | 扩展 `HarnessDriverPlugin` 自描述钩子与 `HarnessDescriptor::native_storage_dir_spec()`、抽离 `registry.rs` 为唯一事实来源、清除共享层（含 `storage_ops.rs` / `probe_harness.rs`）硬编码与 `watchdog::timeout_error` 死代码（`SC3`, `SC4` / `DRVA-003`, `DRVA-004`） | WP1 | coder | `crates/host/src/harness_adapter/spi.rs`, `crates/host/src/harness_adapter/registry.rs`, `crates/host/src/harness_adapter/descriptor.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/harness_adapter/drivers/mod.rs`, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/src/harness_guardrails.rs`, `crates/host/src/storage_ops.rs`, `crates/host/src/runtime.rs`, `crates/host/src/probe_harness.rs`, `crates/host/src/harness_adapter/watchdog.rs` | `HostStartContext` / `SharedDaemonIdleSleepOverride` / `PluginHostOptions` / 动态跨轨前缀隔离、`storage_ops.rs` 接入元数据、过渡迁出 `CodexDescriptor` 与 `notify_host_started` 持锁后调用接入 | `cargo test -p auriga-host --lib --locked` |
| WP3 | 抽取可组合共享内核构件 `kernel/` 与进程拓扑边界 `topology/`（含 `session_process.rs` 3 个闭包 helper）（`SC4` / `DRVA-004`） | WP2 | coder | `crates/host/src/harness_adapter/kernel/`, `crates/host/src/harness_adapter/topology/`, `crates/host/src/harness_adapter/spi.rs`, `crates/host/src/harness_adapter/blob_bridge.rs`, `crates/host/src/harness_adapter/watchdog.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs` | 协议中立 `kernel/{watchdog,approvals,subagents,attachments,lifecycle}.rs`、`topology/{session_process,shared_server}.rs` 并清理旧 `watchdog.rs` | `cargo test -p auriga-host --lib --locked` |
| WP4 | 拆分 `drivers/codex/`（含 Codex 专属附件与 `CodexDescriptor`）与 `drivers/acp/` 子模块目录，移除旧单文件、同步仓内测试引用并补齐标准 ACP 恢复不回环跨进程测试（`SC4`, `SC6` / `DRVA-004`, `DRVA-006`） | WP3 | coder | `crates/host/src/harness_adapter/drivers/`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/harness_adapter/blob_bridge.rs`, `crates/host/src/runtime.rs`, `crates/host/tests/` | 完整拆分的 `drivers/codex/*` 与 `drivers/acp/*` 目录、零旧巨型单文件、仓内测试导入/`SharedDaemonIdleSleepOverride` 同步更新及 ACP `resume`/`load` 断言 | `cargo test -p auriga-host --lib --locked; cargo test -p auriga-host --test codex_app_server_interop --test agy_acp_guardrails --test standard_acp_interop --locked` |
| WP5 | 新增 CI 静态硬护栏（零业务白名单原生插件字面量隔离与驱动/引擎禁横向互引）及正负向自检，同步架构文档并跑通全套工程与回归验证（`SC1`, `SC5`, `SC6` / `DRVA-001`, `DRVA-005`, `DRVA-006`） | WP4 | coder | `crates/host/tests/harness_governance_rules.rs`, `docs/architecture/modules.md`, `docs/architecture/decisions.md` | 两条新静态硬护栏及正负向自检单测、`ADR-0029`（含新增驱动最小触点清单）与 `modules.md` 同步更新及全量回归预检通过 | `cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test -p auriga-host --test workspace_dependency_rules --test harness_governance_rules --test harness_governance_d1_d11_e2e --test codex_app_server_interop --test agy_acp_guardrails --test driver_model_permission_switch --test standard_acp_interop --test elicitation_barrier_e2e --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定 L2 `auriga-harness-driver` 方言模块边界与公开兼容导出，为上层 `auriga-host` 提供稳定基底 | `cargo test -p auriga-harness-driver --locked` |
| 2 | WP2 | 固定 L3 自描述插件 SPI、`registry.rs` 唯一事实来源与宿主启动解耦契约，供后续内核与驱动拆分消费 | `cargo test -p auriga-host --lib --locked` |
| 3 | WP3 | 基于 `WP2` 抽离协议中立共享内核 `kernel/` 与拓扑边界 `topology/`，承接驱动目录搬移 | `cargo test -p auriga-host --lib --locked` |
| 4 | WP4 | 将 `drivers/codex_app_server_backend.rs`、`drivers/acp_backend.rs` 与 `blob_bridge.rs` 专属逻辑分别落位到 `drivers/{codex,acp}/` 并消除旧单文件，同步更新全部集成测试及标准 ACP 恢复回归 | `cargo test -p auriga-host --lib --locked; cargo test -p auriga-host --test codex_app_server_interop --test agy_acp_guardrails --test standard_acp_interop --locked` |
| 5 | WP5 | 在最终稳定目录树上落地两条 CI 静态硬护栏、同步架构文档并跑齐跨包工程与下行集成门禁 | `cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test -p auriga-host --test workspace_dependency_rules --test harness_governance_rules --test harness_governance_d1_d11_e2e --test codex_app_server_interop --test agy_acp_guardrails --test driver_model_permission_switch --test standard_acp_interop --test elicitation_barrier_e2e --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change multi-driver-plugin-architecture` & `npm run check:spec`（worktree 根） | 规划产物格式、`skip_specs: true` 下 `SC1`..`SC6` 四列关联 100% 覆盖、全局用例 ID 唯一性及 `[Lens-Harness]` 对照表校验全部通过 |
| PV2 | `cargo fmt --all -- --check` & `cargo clippy --workspace --all-targets -- -D warnings`（worktree 根） | 覆盖 `DRVA-001` 代码格式、全工作区编译及零 Clippy 警告门禁，且 `Cargo.lock` 无新增第三方依赖 |
| PV3 | `cargo test -p auriga-harness-driver --locked`（worktree 根） | 覆盖 `DRVA-002` L2 方言物理隔离及 `acp_driver_integration` / `codex_app_server_mux` 全量单测与跨进程模拟桩集成回归通过 |
| PV4 | `cargo test -p auriga-host --lib --locked` & `cargo test -p auriga-host --test workspace_dependency_rules --test harness_governance_rules --locked`（worktree 根） | 覆盖 `DRVA-001`、`DRVA-003`、`DRVA-004`、`DRVA-005`，验证 7-Crate 单向依赖、宿主启动解耦、共享内核与两条新增 CI 静态硬护栏正负向自检全绿 |
| PV5 | `cargo test -p auriga-host --test harness_governance_d1_d11_e2e --test codex_app_server_interop --test agy_acp_guardrails --test driver_model_permission_switch --test standard_acp_interop --test elicitation_barrier_e2e --locked`（worktree 根） | 覆盖 `DRVA-006`，验证下行启动参数纯洁性、静态绝对二分选路、常规回合零覆写（含 Codex 与标准 ACP `resume`/`load` 不回环）、审批盲透传与受管进程归零 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（规划方案与用例审阅） | 独立 `reviewer` 子会话（不继承规划与后续开发对话） | `[Lens-Platform]`（`on_host_start` 严守持 `host.lock` 后零会话前清理与受管进程树回收）、`[Lens-Contract]`（L2 `lib.rs` 重导出兼容、零线上 `auriga-contract` 改动）、`[Lens-Security]`（动态跨轨保留前缀隔离、附件归属校验与零泄露）、`[Lens-Governance]`（三次法则裁剪、`WP` 写范围边界与 3 项默认值确认）、`[Lens-Harness]`（出站启动参数与线缆 JSON 对照表、零暗中滑轨、常规回合零覆写与静态硬护栏防假阳性） | `verify-suite.mjs --change multi-driver-plugin-architecture` 与 `npm run check:spec` 通过且无未闭环有效 `blocker`/`major` | passed | R1 (3 blocker / 3 major / 3 minor fixed & verified by R1) -> R2 (0 findings, clean-pass), PV1 exit 0 |
| 集成交付门禁（受测集成 `commit SHA` 检视） | 独立 `reviewer` 子会话（`ced5a2fc`，不继承开发对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`、`[Lens-Governance]`、`[Lens-Harness]`，聚焦干净 `commit SHA` diff 边界、零新增依赖、旧单文件/死代码清除、两条静态硬护栏正负向防假阳性证据及 `DRVA-001`..`DRVA-006` 真实执行结果 | 全部有效高危问题达成受控两步收敛闭环且 `Verification Results` 与实际证据一致 | passed | 受测 SHA `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a`；R1 (`0 blocker / 0 major / 2 minor closed (by-design)`), 独立 `tester` (`ffbec570`) `DRVA-001`..`DRVA-006` 与 `PV1`–`PV5` 全绿通过 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: '本变更为纯内部多驱动模块架构拆分、共享内核组合抽取与 CI 静态硬护栏加固（skip_specs: true），零修改 auriga-contract、auriga-control-plane、desktop-workbench 与任何对外协议/UI 行为，相关下行协议等价性由既有跨进程模拟桩集成套件与治理端到端套件完整回归覆盖'
alternative_checks:
  - 'cargo test -p auriga-harness-driver --locked'
  - 'cargo test -p auriga-host --test workspace_dependency_rules --test harness_governance_rules --locked'
  - 'cargo test -p auriga-host --test harness_governance_d1_d11_e2e --test codex_app_server_interop --test agy_acp_guardrails --test driver_model_permission_switch --test standard_acp_interop --test elicitation_barrier_e2e --locked'
```

## Risks

- **`on_host_start` 清扫顺序前移或滞后破坏孤儿清理前提** → 在 `runtime.rs` 严格保持于 `DirectoryLock` 成功获取之后、`assemble_host_control_plane` 与网络/IPC 监听暴露之前执行 `notify_host_started`，确保单测覆盖并发持有保护与崩溃残余清扫。
- **跨驱动静态硬护栏误报或存在未拦截字面量变体** → 基于注册表动态读取内置插件 ID 与声明前缀生成特征集，通过正负向自检单测验证拦截准确性，并将白名单严格限制在 `drivers/<id>/` 与 `probe_harness.rs` 探针模拟区块。
- **模块大面积搬移导致内部可见性或测试导入遗漏** → 按 `WP1`..`WP5` 渐进合入并在每步执行对应 Crate 测试；先保留 `auriga-harness-driver/src/lib.rs` 导出兼容，在 `crates/host` 内部同步切换所有测试导入路径，避免残留废弃文件。

## Handoff

- 交接仓库与分支：`C:\Users\jack\.gemini\antigravity\worktrees\Auriga\acp_codex_driver_split`（本地分支 `acp_codex_driver_split`，基线 `de199de8`）。
- 当前状态：Task `6.1` 集成交付门禁已通过（绑定干净集成提交 `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a`，独立 `tester` 会话 `ffbec570` 全绿通过 + 独立 `reviewer` R1 会话 `ced5a2fc` `0 blocker / 0 major / 2 minor closed (by-design)`），全部 9/9 任务完成，准备在纯文档收尾提交后执行原子四步本地归档。
- 交接纪律：严格遵守 `AGENTS.md` 与 `openspec/config.yaml`，不修改 `.agents/` 与零触碰边界文件；原始运行日志保存在被忽略路径 `testing/runs/multi-driver-plugin-architecture/`，纯文档收尾与归档提交直接沿用 `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` 的验收与检视结论；严禁擅自 `git push` 或改写历史。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-01 | Pre-Code Reviewer R1 (`[Lens-Governance]`) | blocker | pre-code (`de199de8`) | `WP1`–`WP4` 写范围缺失跨包与内部引用文件（`WP1` 缺 `drivers/codex_app_server_backend.rs:4580`、`WP2` 缺 `drivers/mod.rs` 与过渡写范围、`WP3` 缺 `spi.rs` 与两后端、`WP4` 缺 `mod.rs`/`runtime.rs`），且列出不存在的扁平旧路径 | working-tree | closed | 已补齐 `WP1`–`WP4` 写范围与真实 `drivers/{acp_backend,codex_app_server_backend}.rs` 路径（经原 R1 复核同意关闭） |
| R1-02 | Pre-Code Reviewer R1 (`[Lens-Governance]`) | blocker | pre-code (`de199de8`) | `design.md` D5 字面量护栏未覆盖 `storage_ops.rs:394-402`、遗漏 `probe_harness.rs` 多处分散样本、且 `drivers::builtin_plugin_registry` 为 `pub(crate)` 外部测试不可调用 | working-tree | closed | `storage_ops.rs` 彻底接入 `HarnessDescriptor::native_storage_dir_spec()`（零豁免）；`probe_harness.rs` 收敛至成对标记区块；`drivers::builtin_*` 改为 `pub`（经原 R1 复核同意关闭） |
| R1-03 | Pre-Code Reviewer R1 (`[Lens-Harness]`) | blocker | pre-code (`de199de8`) | 移出 `descriptor.rs` 中 `CodexDescriptor` 遗漏 `descriptor_for("codex")` 退回 `GenericAcpDescriptor` 风险、`HarnessRegistryConfig::from_lookup`、集成测试迁移与 `HarnessDriverPlugin::descriptor` 非 `Arc` 问题 | working-tree | closed | 收缩为 `declarative_descriptor_for`、`drivers::codex` 直用 `CodexDescriptor`、`from_lookup` 改调 `builtin_catalog_descriptors()`、新增 `PluginDescriptorProxy` 并同步两处测试（经原 R1 复核同意关闭） |
| R1-04 | Pre-Code Reviewer R1 (`[Lens-Security]`) | major | pre-code (`de199de8`) | `register_native_backend` 覆盖已有插件未继承 `native_session_prefix()`，且保留旧 2 参数 `validate_native_session_track_isolation` 包装存在失败开放风险 | working-tree | closed | 强制继承原 `native_session_prefix()`，删除旧 2 参数公开包装并原地替换为 `validate_native_session_track_isolation_with_prefixes`（经原 R1 复核同意关闭） |
| R1-05 | Pre-Code Reviewer R1 (`[Lens-Contract]`) | major | pre-code (`de199de8`) | 超时改造转移 env 读取时机，未配纯注入构造器、`with_shared_daemon_idle_sleep_timeout` 保留说明及默认 `1800s` 生效断言 | working-tree | closed | 升级为 `SharedDaemonIdleSleepOverride` 三态枚举，增设 `CodexDriverPlugin::from_env_lookup`，保留 `with_shared_daemon_idle_sleep_timeout` 委托并双断言默认 `Inherit` + `1800s`（经原 R1 复核同意关闭） |
| R1-06 | Pre-Code Reviewer R1 (`Spec/QA` / `[Lens-Harness]`) | major | pre-code (`de199de8`) | `DRVA-006` / `PV5` 遗漏 `standard_acp_interop` 与 `elicitation_barrier_e2e`，且原 4 套测试未覆盖标准 ACP `session/resume`/`session/load` 恢复不回环，另 `DRVA-003` 缺覆盖注册前缀保留负向断言 | working-tree | closed | 补齐全部 6 套集成测试，于 `standard_acp_interop.rs` 新增标准 ACP 恢复不回环跨进程测试并补齐 `DRVA-003` 负向断言（经原 R1 复核同意关闭） |
| R1-07 | Pre-Code Reviewer R1 (`[Lens-Governance]`) | minor | pre-code (`de199de8`) | `drivers_and_engines_never_cross_import` 遗漏 `mod.rs` 单层 `super::<y>` 与完整 `crate::` 路径 | working-tree | closed | 规则与负向自检补全 4 种交叉引用形态（经原 R1 复核同意关闭） |
| R1-08 | Pre-Code Reviewer R1 (`[Lens-Harness]`) | minor | pre-code (`de199de8`) | `design.md` 出站参数与线缆对照表省略 Codex `codex-empty-cwd` 探测、覆盖参数优先级与附件策略细节 | working-tree | closed | 对照表已补齐 3 处真实实现细节（经原 R1 复核同意关闭） |
| R1-09 | Pre-Code Reviewer R1 (`[Lens-Contract]`) | minor | pre-code (`de199de8`) | 补充 `InvalidElicitationParams`/`PendingReverseKind` 归属、`DriverError` 固有方法迁移例外、`catalog_harness_ids` 排序、共用附件函数不复制、`notify_host_started` 拼写、`3557` 行、`ADR-0026` 互链及 `PV1` 回填 | working-tree | closed | 全部细项已在 `proposal`/`design`/`tests`/`plan`/`tasks` 中补齐并回填 `PV1`（经原 R1 复核同意关闭） |
| IR1-01 | Delivery Reviewer R1 (`ced5a2fc`, `[Lens-Governance]`) | minor | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | `crates/host/src/harness_adapter/kernel/approvals.rs:81-101` 的 `forward_reverse_request_with_cancel` 带 `#[allow(dead_code)]`，当前仅在模块单测 L124 调用，两现有驱动因并发派生 `response_committed` 回执未直接复用 | — | closed (by-design) | 属 `design.md` D3 明确保留的共享审批取消守卫原语，自带单测覆盖取消与通道关闭边界且全工作区 Clippy 零警告；经原 R1 复核同意按当前作用域保留定性为 `closed (by-design)` |
| IR1-02 | Delivery Reviewer R1 (`ced5a2fc`, `[Lens-Governance]` / `[Lens-Harness]`) | minor | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | `crates/host/tests/harness_governance_rules.rs:905` 使用 `id.to_ascii_uppercase()`（`descriptor.rs:289` 对非字母数字会转 `_`），且 L1405–1434 的 `scan_cross_import_source` 未拦截多于 `supers_to_root` 层的冗余 `super::` 回退互引 | — | closed (by-design) | 当前内置唯一原生插件为 `"codex"` 且全仓零深层冗余 `super::` 跨目录引用，现有 4 类形态严格兑现 `design.md` D5；未来扩展带 `-` 原生插件 ID 时同步增强，经原 R1 复核同意定性为 `closed (by-design)` |

## Verification Results

- 受测版本：`94f0a5ba70f6e97675564706eeeac2aafcb2fa6a`（分支 `acp_codex_driver_split`，相对基线 `de199de8`；后续仅含纯文档收尾与归档提交，`git diff 94f0a5ba..HEAD` 零产品/测试代码与构建配置改动，直接继承本受测版本结论）
- 执行者与环境：不继承开发对话的独立 `tester`（会话 `ffbec570`）于 Windows Worktree 执行全套 `PV1`–`PV5` 与 `DRVA-001`..`DRVA-006` 验收，运行 `PV5` 前先重编本 worktree 的 `mock_codex_app_server` 与 `mock_acp_harness` 并刷新其 `LastWriteTime`；验收前后 `git status --short` 均为空；详细原始日志保存在被忽略目录 `testing/runs/multi-driver-plugin-architecture/`（含 `zero_touch_diff.log`、`pv1_verify_suite.log`、`pv1_check_spec.log`、`drva001_cargo_fmt.log`、`drva001_cargo_clippy.log`、`drva001_workspace_dependency_rules.log`、`pv3_harness_driver.log`、`pv4_host_lib.log`、`pv4_host_governance.log`、`drva004_host_lib_harness_adapter.log`、`pv5_mock_rebuild.log`、`pv5_harness_governance_d1_d11_e2e.log`、`pv5_codex_app_server_interop.log`、`pv5_agy_acp_guardrails.log`、`pv5_driver_model_permission_switch.log`、`pv5_standard_acp_interop.log`、`pv5_elicitation_barrier_e2e.log`、`pv5_combined.log`）
- 验证命令及退出码：`PV1`（`verify-suite.mjs --change multi-driver-plugin-architecture` 与 `npm run check:spec`）均退出码 `0`；`PV2`（`cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets -- -D warnings`）均退出码 `0`；`PV3`（`cargo test -p auriga-harness-driver --locked`）退出码 `0`；`PV4`（`cargo test -p auriga-host --lib --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --test harness_governance_rules --locked`）均退出码 `0`；`PV5`（6 套跨进程集成测试独立与组合执行）均退出码 `0`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DRVA-001 | 独立 `tester` (`ffbec570`) | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | pass | `PV2` `cargo fmt --check` (`0`)、`cargo clippy --workspace --all-targets -- -D warnings` (`0`)、`workspace_dependency_rules` `8 passed / 0 failed / 0 ignored` (`0`)；`Cargo.lock` 与零触碰包 diff 为空（日志 `drva001_*.log`、`zero_touch_diff.log`） |
| DRVA-002 | 独立 `tester` (`ffbec570`) | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | pass | `PV3` `cargo test -p auriga-harness-driver --locked` (`0`)：单元测试 `31 passed`、`acp_driver_integration` `14 passed`、`codex_app_server_mux` `6 passed`、`0 failed / 0 ignored`（日志 `pv3_harness_driver.log`） |
| DRVA-003 | 独立 `tester` (`ffbec570`) | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | pass | `PV4` `cargo test -p auriga-host --lib --locked` (`0`)：`100 passed / 0 failed / 0 ignored`，覆盖 `HostHarnessAdapter`、`storage_ops`、`runtime` 启动清扫与 `CodexDriverPlugin`（日志 `pv4_host_lib.log`） |
| DRVA-004 | 独立 `tester` (`ffbec570`) | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | pass | `PV4` `cargo test -p auriga-host --lib harness_adapter --locked` (`0`)：`60 passed / 0 failed / 0 ignored`（`40 filtered out`）；确认旧 `acp_backend.rs`/`codex_app_server_backend.rs`/`blob_bridge.rs`/`watchdog.rs` 已物理删除（日志 `drva004_host_lib_harness_adapter.log`） |
| DRVA-005 | 独立 `tester` (`ffbec570`) | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | pass | `PV4` `workspace_dependency_rules` (`8 passed`) + `harness_governance_rules` (`11 passed`)，合计 `19 passed / 0 failed / 0 ignored`（`0`），含两条静态硬护栏正负向自检与 `modules.md`/`ADR-0029` 同步核验（日志 `pv4_host_governance.log`） |
| DRVA-006 | 独立 `tester` (`ffbec570`) | `94f0a5ba70f6e97675564706eeeac2aafcb2fa6a` | pass | `PV5` 重建 mock 桩并刷新时间戳后 6 套跨进程测试全绿（`0`）：`harness_governance_d1_d11_e2e` `7/0/0`、`codex_app_server_interop` `15/0/5`、`agy_acp_guardrails` `4/0/0`、`driver_model_permission_switch` `7/0/3`、`standard_acp_interop` `23/0/0`（含标准 ACP `resume`/`load` 零回环恢复与 PID 归零）、`elicitation_barrier_e2e` `4/0/0`，合计 `60 passed / 0 failed / 8 ignored`（日志 `pv5_*.log`） |

- 未执行项与已知限制：`PV5` 中共有 `8` 项带显式 `#[ignore]` 的真实本机 CLI L6 探针未执行（`codex_app_server_interop` 5 项：`acp_038_real_codex_app_server_lifecycle_probe`、`acp_038_real_codex_app_server_turn_probe`、`acp_041_real_codex_superset_protocol_probe`、`acp_041_real_codex_superset_host_e2e_probe`、`acp_053_real_codex_shared_daemon_probe`；`driver_model_permission_switch` 3 项：`acp_044_real_codex_capabilities_and_model_list_probe`、`acp_044_real_agy_acp_probe`、`acp_044_real_pi_acp_probe`）；纯重构变更不包含真实云端模型 L6 验收。
- 问题关闭依据：`IR1-01` 与 `IR1-02` 均经独立 `reviewer` R1（`ced5a2fc`）复核确认为作用域内 `closed (by-design)`；独立 `tester`（`ffbec570`）报 `0` 失败。
