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
| 集成交付门禁（受测集成 `commit SHA` 检视） | 独立 `reviewer` 子会话（不继承开发对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`、`[Lens-Governance]`、`[Lens-Harness]`，聚焦干净 `commit SHA` diff 边界、零新增依赖、旧单文件/死代码清除、两条静态硬护栏正负向防假阳性证据及 `DRVA-001`..`DRVA-006` 真实执行结果 | 全部有效高危问题达成受控两步收敛闭环且 `Verification Results` 与实际证据一致 | pending | 待开发收尾并锁定受测集成 `commit SHA` 后启动 |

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
- 当前状态：规划与编码前门禁（R1 销单 + R2 `clean-pass`）已通过（`passed`），现由独立执行会话按 `WP1`–`WP5` 顺序推进实施，完成后提交干净受测集成 `commit SHA` 交独立 `tester` 与 `reviewer` 并行验收。
- 交接纪律：严格遵守 `AGENTS.md` 与 `openspec/config.yaml`，开发阶段不修改 `.agents/`，严禁擅自提交无关修改或推送远端；原始运行日志写入被忽略路径 `testing/runs/multi-driver-plugin-architecture/`，并在开发与集成门禁交接时仅保留精简结论与干净 Git `commit SHA`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-01 | Pre-Code Reviewer R1 (`[Lens-Governance]`) | blocker | `de199de8`（未跟踪规划） | `WP1`–`WP4` 写范围缺失跨包与内部引用文件（`WP1` 缺 `drivers/codex_app_server_backend.rs:4580`、`WP2` 缺 `drivers/mod.rs` 与过渡写范围、`WP3` 缺 `spi.rs` 与两后端、`WP4` 缺 `mod.rs`/`runtime.rs`），且列出不存在的扁平旧路径 | working-tree | closed | 已补齐 `WP1`–`WP4` 写范围与真实 `drivers/{acp_backend,codex_app_server_backend}.rs` 路径（经原 R1 复核同意关闭） |
| R1-02 | Pre-Code Reviewer R1 (`[Lens-Governance]`) | blocker | `de199de8`（未跟踪规划） | `design.md` D5 字面量护栏未覆盖 `storage_ops.rs:394-402`、遗漏 `probe_harness.rs` 多处分散样本、且 `drivers::builtin_plugin_registry` 为 `pub(crate)` 外部测试不可调用 | working-tree | closed | `storage_ops.rs` 彻底接入 `HarnessDescriptor::native_storage_dir_spec()`（零豁免）；`probe_harness.rs` 收敛至成对标记区块；`drivers::builtin_*` 改为 `pub`（经原 R1 复核同意关闭） |
| R1-03 | Pre-Code Reviewer R1 (`[Lens-Harness]`) | blocker | `de199de8`（未跟踪规划） | 移出 `descriptor.rs` 中 `CodexDescriptor` 遗漏 `descriptor_for("codex")` 退回 `GenericAcpDescriptor` 风险、`HarnessRegistryConfig::from_lookup`、集成测试迁移与 `HarnessDriverPlugin::descriptor` 非 `Arc` 问题 | working-tree | closed | 收缩为 `declarative_descriptor_for`、`drivers::codex` 直用 `CodexDescriptor`、`from_lookup` 改调 `builtin_catalog_descriptors()`、新增 `PluginDescriptorProxy` 并同步两处测试（经原 R1 复核同意关闭） |
| R1-04 | Pre-Code Reviewer R1 (`[Lens-Security]`) | major | `de199de8`（未跟踪规划） | `register_native_backend` 覆盖已有插件未继承 `native_session_prefix()`，且保留旧 2 参数 `validate_native_session_track_isolation` 包装存在失败开放风险 | working-tree | closed | 强制继承原 `native_session_prefix()`，删除旧 2 参数公开包装并原地替换为 `validate_native_session_track_isolation_with_prefixes`（经原 R1 复核同意关闭） |
| R1-05 | Pre-Code Reviewer R1 (`[Lens-Contract]`) | major | `de199de8`（未跟踪规划） | 超时改造转移 env 读取时机，未配纯注入构造器、`with_shared_daemon_idle_sleep_timeout` 保留说明及默认 `1800s` 生效断言 | working-tree | closed | 升级为 `SharedDaemonIdleSleepOverride` 三态枚举，增设 `CodexDriverPlugin::from_env_lookup`，保留 `with_shared_daemon_idle_sleep_timeout` 委托并双断言默认 `Inherit` + `1800s`（经原 R1 复核同意关闭） |
| R1-06 | Pre-Code Reviewer R1 (`Spec/QA` / `[Lens-Harness]`) | major | `de199de8`（未跟踪规划） | `DRVA-006` / `PV5` 遗漏 `standard_acp_interop` 与 `elicitation_barrier_e2e`，且原 4 套测试未覆盖标准 ACP `session/resume`/`session/load` 恢复不回环，另 `DRVA-003` 缺覆盖注册前缀保留负向断言 | working-tree | closed | 补齐全部 6 套集成测试，于 `standard_acp_interop.rs` 新增标准 ACP 恢复不回环跨进程测试并补齐 `DRVA-003` 负向断言（经原 R1 复核同意关闭） |
| R1-07 | Pre-Code Reviewer R1 (`[Lens-Governance]`) | minor | `de199de8`（未跟踪规划） | `drivers_and_engines_never_cross_import` 遗漏 `mod.rs` 单层 `super::<y>` 与完整 `crate::` 路径 | working-tree | closed | 规则与负向自检补全 4 种交叉引用形态（经原 R1 复核同意关闭） |
| R1-08 | Pre-Code Reviewer R1 (`[Lens-Harness]`) | minor | `de199de8`（未跟踪规划） | `design.md` 出站参数与线缆对照表省略 Codex `codex-empty-cwd` 探测、覆盖参数优先级与附件策略细节 | working-tree | closed | 对照表已补齐 3 处真实实现细节（经原 R1 复核同意关闭） |
| R1-09 | Pre-Code Reviewer R1 (`[Lens-Contract]`) | minor | `de199de8`（未跟踪规划） | 补充 `InvalidElicitationParams`/`PendingReverseKind` 归属、`DriverError` 固有方法迁移例外、`catalog_harness_ids` 排序、共用附件函数不复制、`notify_host_started` 拼写、`3557` 行、`ADR-0026` 互链及 `PV1` 回填 | working-tree | closed | 全部细项已在 `proposal`/`design`/`tests`/`plan`/`tasks` 中补齐并回填 `PV1`（经原 R1 复核同意关闭） |

## Verification Results

- 受测版本：规划阶段尚未生成受测集成 `commit SHA`（基线 `de199de8` + 未跟踪规划变更目录）
- 执行者与环境：规划前检查已由主执行者运行 `PV1`；工程验证命令 `PV2`–`PV5` 待编码后由独立 `tester` 与 `reviewer` 针对受测集成 `commit SHA` 执行（详细日志将保存于被忽略目录 `testing/runs/multi-driver-plugin-architecture/`）
- 验证命令及退出码：规划检查 `node testing/suites/verify-suite.mjs --change multi-driver-plugin-architecture` 退出码 `0`（`implementation-ready, 6 cases`），`npm run check:spec` 退出码 `0`（13 个活跃项、56 个归档变更、12 个长期套件、309 条用例、252/252 场景全映射通过）；工程验证命令 `PV2`–`PV5` 均为 `not-run`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DRVA-001 | pending | pending | not-run | 规划阶段尚未进入编码实施 |
| DRVA-002 | pending | pending | not-run | 规划阶段尚未进入编码实施 |
| DRVA-003 | pending | pending | not-run | 规划阶段尚未进入编码实施 |
| DRVA-004 | pending | pending | not-run | 规划阶段尚未进入编码实施 |
| DRVA-005 | pending | pending | not-run | 规划阶段尚未进入编码实施 |
| DRVA-006 | pending | pending | not-run | 规划阶段尚未进入编码实施 |

- 未执行项与已知限制：`DRVA-001`..`DRVA-006` 处于规划待实施阶段（`not-run`）；纯重构变更不包含云端真实模型 L6 验收。
- 问题关闭依据：none
