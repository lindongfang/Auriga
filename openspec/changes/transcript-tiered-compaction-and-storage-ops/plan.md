# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在获准进入 `apply` 后按工作包顺序落地实现与自测并停手提交干净集成 `commit SHA`，再由不继承开发对话的独立 `tester` 验收与独立 `reviewer` 交付检视。
- 隔离：编码前 `tests.md` 已由不参与编码的独立 `openspec-tester` 子 Agent 生成；后续编码、`tester` 验收与 `reviewer` 检视严禁跨角色共享开发对话历史；本变更工作树固定于 `.worktrees/transcript-tiered-compaction-and-storage-ops`（分支 `feat/transcript-tiered-compaction-and-storage-ops`）。
- 门禁：只设两道独立门禁——① 编码前（`node testing/suites/verify-suite.mjs --change transcript-tiered-compaction-and-storage-ops` 与 `npm run check:spec` 通过后，由双视角独立 `reviewer` 按绑定 `[Lens-*]` 审阅方案与用例并完成两步收敛至 `passed`）；② 集成交付（固定单一本地分支干净 Git `commit SHA` 后，独立 `tester` 与双视角独立 `reviewer` 并行验收与检视收敛）。

## Parallel Assessment

- **WP0 与 WP1 可优先并行**：WP0（在 `docs/architecture/decisions.md` 登记 `ADR-0006` 局部修订）与 WP1（`crates/platform` 卷可用空间探测 + `crates/transcript` Schema v4/L1 折叠/只读账单）写范围完全不重叠，可并行或首步合并推进。
- **WP2 依赖 WP1 语义模型对齐，写范围独立**：WP2（`crates/contract`、`crates/control-plane` 与 `clients/packages/contract-client`）在类型和端口语义上对齐 WP1（但不直接修改 `crates/transcript`）。
- **WP3 串行合入于 WP1 与 WP2 之后**：WP3（`crates/host` 与 `auri` CLI）消费 `auriga-platform`、`auriga-transcript`、`auriga-contract` 与 `auriga-control-plane` 的新接口并接入 `HeadlessHost` / `auri doctor` / `auri storage`。
- **WP4 串行合入于 WP2 之后（可与 WP3 后半段并行开发并最终全栈联调）**：WP4（`clients/apps/desktop-workbench`）依赖 WP2 导出的 `contract.ts` 与 `@auriga/contract-client` 强类型映射。
- **WP5 串行收尾**：在 WP0–WP4 全部提交为单一干净本地集成 `commit SHA` 后，交由独立 `tester` 与双视角独立 `reviewer` 执行集成交付门禁。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP0 | 登记 `ADR-0006` 局部放宽条款（授权 `RemoteClient` 读取脱敏存储账单与触发无损冷态瘦身，保持本机运维禁用边界） | none | coder | `docs/architecture/decisions.md` | 在 `ADR-0006` 补充修订条款，与 `proposal.md`、`design.md` 保持语义一致 | `npm run check:spec` |
| WP1 | 实现三平台零新依赖可用空间探测（`PLAT-021`）、`transcript.db` v4 单事务无损迁移（`TRNS-019`）、L1 幂等冷态折叠与 `tz-*` 清理（`TRNS-020`）及只读页级账单统计（`TRNS-021`） | none | coder | `crates/platform/src/fs.rs`, `crates/platform/src/lib.rs`, `crates/transcript/src/schema.rs`, `crates/transcript/src/compaction.rs`, `crates/transcript/src/store.rs`, `crates/transcript/src/lib.rs`, `crates/transcript/tests/anti_bloat_foundation.rs` | `available_disk_space_bytes`、`CURRENT_TRANSCRIPT_SCHEMA_VERSION = 4`、`compact_cold_history`、`query_storage_stats_readonly` 及单测/集成测试 | `cargo test -p auriga-platform --locked && cargo test -p auriga-transcript --locked` |
| WP2 | 纯加法扩展 `auriga-contract` 协议（`PROT-018`）、同步 `contract.ts` 与 `@auriga/contract-client`、在控制面新增 `StorageMaintenancePort` 与 `RemoteClient` 路径脱敏及 `RemoteNotifier` 拒绝守卫 | WP1 | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `crates/control-plane/src/ports/snapshot.rs`, `crates/control-plane/src/ports/mod.rs`, `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/lib.rs`, `crates/control-plane/src/m2_tests.rs`, `crates/control-plane/src/m4_trust_tests.rs`, `clients/packages/contract-client/src/`, `clients/tests/contract-types.test.ts` | `StorageStats`/`StorageCompactCold` DTO、TypeScript 导出、控制面分发/脱敏逻辑与正反双向类型测试 | `cargo test -p auriga-contract --locked && cargo test -p auriga-control-plane --locked && npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP3 | 落地 `<data_dir>/auriga.toml` `[storage]` 解析钳制、已知原生目录防循环有界扫描、软水位计算、可选后台自动折叠调度（`DAEM-022`）、`auri doctor` 扩展（`DAEM-021`）与 `auri storage stats/compact` 在线/离线锁互斥命令（`DAEM-023`） | WP1, WP2 | coder | `crates/host/src/storage_ops.rs`, `crates/host/src/snapshot_adapter.rs`, `crates/host/src/runtime.rs`, `crates/host/src/lib.rs`, `crates/host/src/bin/auri.rs`, `crates/host/tests/` | 宿主配置/适配器/后台自动折叠任务、`auri doctor` 升级及 `auri storage` 子命令与端到端集成测试 | `cargo test -p auriga-host --locked` |
| WP4 | 实现桌面工作台 `NodeStoragePanel` 与 `storage-helpers`，接入本机 `HostOpsPanel` 与 `remote_client` 远程节点专属存储视图、纯提示软水位徽标及 `ConfirmDialog` 二次确认瘦身交互（`WKBN-014`） | WP2 | coder | `clients/apps/desktop-workbench/src/workbench/NodeStoragePanel.tsx`, `clients/apps/desktop-workbench/src/workbench/storage-helpers.ts`, `clients/apps/desktop-workbench/src/workbench/HostOpsPanel.tsx`, `clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx`, `clients/apps/desktop-workbench/src/workbench/workbench-store.ts`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/apps/desktop-workbench/src/styles/`, `clients/tests/unit/`, `clients/tests/e2e/` | 双端共享存储组件、本机/远程权限严苛隔离渲染、`storage-helpers` 单元测试及 Playwright 双内核（Chromium + WebKit）E2E 测试 | `npm --prefix clients run check` |
| WP5 | 固定单一本地干净集成 `commit SHA`，执行独立 `tester` 实测与双视角独立 `reviewer` 交付门禁并完成结果回填 | WP0, WP1, WP2, WP3, WP4 | tester, reviewer | `openspec/changes/transcript-tiered-compaction-and-storage-ops/plan.md`, `openspec/changes/transcript-tiered-compaction-and-storage-ops/tasks.md` | 完整验收/检视证据汇总、全部有效高危闭环与门禁放行结论 | `node testing/suites/verify-suite.mjs --change transcript-tiered-compaction-and-storage-ops && npm run check:spec && npm run check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP0 + WP1 | 架构条款定案与底层平台/快照存储无向上依赖，最先夯实基础契约与 v4 Schema | `npm run check:spec && cargo test -p auriga-platform --locked && cargo test -p auriga-transcript --locked` |
| 2 | WP2 | 基于 WP1 领域模型冻结跨语言协议 DTO、`ts-rs` 契约与控制面端口/权限边界 | `cargo test -p auriga-contract --locked && cargo test -p auriga-control-plane --locked && npm --prefix clients run check:static` |
| 3 | WP3 | 组装 WP1 存储引擎与 WP2 控制面契约至宿主运行时、`HeadlessHost` 及 `auri` CLI | `cargo test -p auriga-host --all-features --locked && cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| 4 | WP4 | 消费 WP2 同步的 `@auriga/contract-client` 与 WP3 契约交付前端存储组件与双内核 E2E | `npm run check:web` |
| 5 | WP5 | 全量合并至本地分支干净集成 `commit SHA` 后，独立并行执行 `tester` 验收与 `reviewer` 检视 | `npm run check:spec && npm run check:web && npm run check:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change transcript-tiered-compaction-and-storage-ops && npm run check:spec`（工作区根目录） | 校验 6 份规划产物、`specs/` 增量结构、100% 场景映射、全局用例 ID 唯一性及全部长期套件零错误通过 |
| PV2 | `cargo test -p auriga-platform --locked && cargo test -p auriga-transcript --locked`（工作区根目录） | 验证 `PLAT-021` 与 `TRNS-019`、`TRNS-020`、`TRNS-021` 全部断言通过且零新增 `prepare_cached` 或外部依赖 |
| PV3 | `cargo test -p auriga-contract --locked && cargo test -p auriga-control-plane --locked`（工作区根目录） | 验证 `PROT-018` 协议往返、旧样本兼容、`Unknown` 兜底、`ts_bindings` 逐字一致及控制面四角色准入/脱敏单测全绿 |
| PV4 | `cargo test -p auriga-host --all-features --locked`（工作区根目录） | 验证 `DAEM-021`、`DAEM-022`、`DAEM-023`、`workspace_dependency_rules` 与现有宿主全套回归全绿 |
| PV5 | `npm run check:web`（工作区根目录） | 验证 `PROT-018` 前端双向类型断言、`WKBN-014` 单元测试、边界扫描与 Playwright Chromium + WebKit 双内核零溢出/零控制台错误全绿（Linux/macOS 真机表现记 CI 覆盖或如实记录） |
| PV6 | `npm run check:rust && cargo deny check`（工作区根目录） | 全工作区格式化、Clippy `-D warnings`、全文档/单元测试及供应链合规检查退出码 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份规划产物与用例靶向审阅） | 独立双视角 `reviewer`（Tech/Sec + Spec/QA） | `[Lens-Platform]`（`GetDiskFreeSpaceExW`/`statvfs`/符号链接防循环）、`[Lens-Contract]`（纯加法 JSON/`Unknown` 兜底/`ts-rs`）、`[Lens-Security]`（`ADR-0006` 放宽边界、`RemoteClient` 脱敏、`RemoteNotifier` 拒绝、`host.lock` 并发安全）、`[Lens-Frontend]`（本机/远程权限隔离、`ConfirmDialog`、双内核防溢出、零 `innerHTML`）、以及 `proposal ↔ specs ↔ design ↔ tests ↔ plan ↔ tasks` 一致性与防假阳性 | `verify-suite.mjs` 与 `npm run check:spec` 全绿，且 Tech/Sec 与 Spec/QA 达成受控两步收敛（0 有效 `blocker`/`major`） | passed | `R1 -> R2 (clean-pass)`：R1 双视角发现 `F-PRE-01..07` 已全量修复并经原 R1 审阅者核验关闭；全新独立 R2 冷启动收敛审（出口 ①）确认 `0 blocker, 0 major` 放行 |
| 集成交付门禁（受测集成 `commit SHA`） | 独立双视角 `reviewer`（Tech/Sec + Spec/QA，不继承开发对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`、`[Lens-Frontend]`；重点核查实际 `git diff`、v1/v2/v3→v4 迁移原子性、L0/图像豁免、共享 `tz-*` 引用保护、离线 `host.lock` 防竞态、Red Check 证据、E2E 与单元测试防假阳性及 `Verification Results` 真实性 | 同一受测 `commit SHA` 经 `tester` 全部必需项验证通过，且 `reviewer` 达成两步收敛零有效高危遗留 | passed | 受测集成 `commit SHA` `322c0bde`：R1 Tech/Sec（`0 blocker, 0 major, 0 minor`）与 R1 Spec/QA（`0 blocker, 0 major`）双视角一轮直通 `passed`（`R1 (clean-pass)`），且独立 `tester` 全部 9 例实测通过 |

## Main E2E

```yaml
mode: required
```

- **真实入口与边界**：
  - **Rust 端到端集成链路（`DAEM-021` / `DAEM-022` / `DAEM-023`）**：通过隔离 `--data-dir`、`--log-dir`、覆写 `CODEX_HOME` / `PI_CODING_AGENT_DIR` 拉起真实 `auri` CLI 二进制与装配真实 `SqliteControlStore` + `TranscriptStore` 的 `HeadlessHost`，覆盖本机 Owner IPC、离线 `DirectoryLock` 独占锁、真实 `remote_client`/`remote_notifier` 鉴权准入与脱敏、以及停机退出进程树与锁释放校验。
  - **桌面前端双内核端到端链路（`WKBN-014`）**：通过 Playwright `chromium` 与 `webkit` 引擎在 `900×700` 与 `1280×800` 视口加载完整桌面工作台应用（`DesktopWorkbenchApp`），验证本机 `local_owner`、`remote_client` 与 `remote_notifier` 三类授权节点的存储账单、软水位徽标、`ConfirmDialog` 二次确认瘦身交互、权限隔离零泄露及无溢出守卫。
- **数据隔离与清理验证**：每次 E2E 用例均使用随机独立临时数据目录与隔离模拟原生目录，测试结束强制停机回收子进程树并删除全部临时文件与测试目录，严禁触碰用户真实本机 `~/.codex`、`~/.pi` 或实际应用数据目录。

## Risks

- **静态/动态扫描外部原生目录遭遇特权受限符号链接或海量文件**：统一通过 `symlink_metadata` 跳过符号链接，在深度 `16` 与 `10_000` 条目阈值内有界截断并上报 `truncated = true`；Windows 非提权环境若无法创建目录符号链接，需在单测中利用 NTFS junction 或单元测试抽象层覆盖循环逻辑并在实测报告如实标注。
- **`RemoteClient` 权限放宽与现有测试夹具假定冲突**：需在核查 `crates/control-plane/src/m4_trust_tests.rs` 等既有权限测试后仅精准放行 `storage_stats` 与 `storage_compact_cold`，绝不影响 `host_*`/`remote_*`/`device_*`/`pairing_*` 的 `RemoteClient` 拦截断言。
- **跨包编译与前端构建依赖隔离 worktree 本地 `node_modules`**：进入 `apply` 阶段运行前端/根校验前，需按工作区规范安装或链接 worktree 所需本地 `clients/node_modules`，不得破坏主工作区状态。

## Handoff

- **当前阶段交接（集成交付门禁已放行）**：受测集成 `commit SHA` `322c0bde0a25d36446f6d8f1249936b225351bc7` 已通过独立 `tester` 全部 9 项用例实测及独立双视角 `reviewer` 集成交付检视（`0 blocker, 0 major`）；纯文档收尾并完成原子归档后即可提交 PR 合并以关闭 Issue #268。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-PRE-01 | R1 Tech/Sec reviewer | blocker | pre-code | `design.md` L1 冷态折叠覆盖 `payload_json` 写作裸字符串，与 `store.rs` `TimelineDelta` 反序列化契约冲突 | pre-code | closed | R1 Tech/Sec 原审阅者复核 `design.md` 79-84 行已改为原位更新 `delta.text_delta` 并序列化写回，确认关闭 |
| F-PRE-02 | R1 Tech/Sec reviewer | major | pre-code | `design.md` `incremental_vacuum` 全局活跃脏会话阻断条件与 `TRNS-020` 回收预期冲突 | pre-code | closed | R1 Tech/Sec 原审阅者复核 `design.md` 第 89 行已移除全局阻断条件并保持单会话跳过，确认关闭 |
| F-PRE-03 | R1 Tech/Sec & Spec/QA reviewer | major | pre-code | `design.md` 离线抢锁路径误写为 `&paths.data_dir` 而非 `&paths.lock_file`（`host.lock`） | pre-code | closed | R1 双视角原审阅者复核 `design.md` 226/244 行已修正为 `&paths.lock_file`，确认关闭 |
| F-PRE-04 | R1 Tech/Sec reviewer | major | pre-code | `design.md` 在线 `auri doctor` 回退跨进程直读独占锁定的 `control.db` 将触发 `SQLITE_BUSY` | pre-code | closed | R1 Tech/Sec 原审阅者复核 `design.md` 第 222 行已明确在线走 Owner IPC `StorageStats`，确认关闭 |
| F-PRE-05 | R1 Spec/QA reviewer | major | pre-code | `plan.md` `WP1`/`WP2`/`WP4` 漏列 `anti_bloat_foundation.rs`、`m2_tests.rs`、`m4_trust_tests.rs`、`mock-transport.ts` 且 `WP2` 验证命令不匹配 | pre-code | closed | R1 Spec/QA 原审阅者复核 `plan.md` 22-25 行已全部补齐并对齐，确认关闭 |
| F-PRE-06 | R1 Spec/QA reviewer | major | pre-code | `tests.md` `WKBN-014` 存储面板内部容器 `scrollHeight <= clientHeight` 断言与现有可滚动容器契约冲突 | pre-code | closed | R1 Spec/QA 原审阅者复核 `tests.md` 第 84 行已对齐 `.scroll-region` 仅守卫水平无溢出，确认关闭 |
| F-PRE-07 | R1 Spec/QA reviewer | major | pre-code | `tests.md` `DAEM-021`/`DAEM-023` 软水位触发条件未采用确定性高 `low_disk_gib` 构造且留有退化分支 | pre-code | closed | R1 Spec/QA 原审阅者复核 `tests.md` 66-67/78 行已改为 `low_disk_gib = 1000000` 确定触发，确认关闭 |

## Verification Results

- 受测版本：`322c0bde0a25d36446f6d8f1249936b225351bc7`（`322c0bde`，工作区干净）
- 执行者与环境：独立 `openspec-tester` 与独立双视角 `reviewer`（Windows x86_64，原始日志存入被忽略目录 `testing/runs/transcript-tiered-compaction-and-storage-ops/`）
- 验证命令及退出码：`npm run check:spec`（0）、`cargo test -p auriga-platform --locked`（0，31 passed / 1 ignored TPM 硬件探针）、`cargo test -p auriga-transcript --locked`（0，28 passed）、`cargo test -p auriga-contract --locked`（0，20 passed）、`cargo test -p auriga-control-plane --locked`（0，61 passed）、`cargo test -p auriga-host --all-features --locked`（0，116 passed / 10 既有基线/外部适配器 ignored）、`npm run check:web`（0，静态/边界 10/10 + Vitest 40/40 + Playwright Chromium+WebKit 24/24）、`cargo fmt --all --check`（0）、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`（0）、`cargo test --workspace --doc --locked`（0，14 passed）、`cargo deny check`（0）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRNS-019 | independent tester | `322c0bde` | passed | `trns_019_v4_fresh_v1_v2_v3_migrations_and_newer_schema_readonly_protection` 通过：v4 建库、v1/v2/v3→v4 单事务无损迁移、`user_version=5/99` 只读零字节拒启（SHA-256/`mtime`/无 `-wal`/`-shm`）及静态零 `prepare_cached` |
| TRNS-020 | independent tester | `322c0bde` | passed | `trns_020_cold_compaction_exempts_l0_skips_dirty_cleans_exclusive_tz_and_is_idempotent` 通过：跳过活跃脏/内存批、L0 与 `cm-*`/附件 100% 保留、独享 `tz-*` 删盘共享保留、有界 `incremental_vacuum` 与二次幂等 |
| TRNS-021 | independent tester | `322c0bde` | passed | `trns_021_readonly_storage_stats_empty_dir_and_exact_page_blob_breakdown` 通过：空目录零建库、v5 拒启零改写、复杂库在线/只读账单与页占用/分类 Blob 精确一致 |
| PLAT-021 | independent tester | `322c0bde` | passed | `plat_021_available_disk_space_bytes_handles_existing_ancestor_and_invalid_paths` 与 `workspace_dependency_rules` 通过（Windows `GetDiskFreeSpaceExW` 实测；Unix `statvfs` 待三平台 CI 验证） |
| PROT-018 | independent tester | `322c0bde` | passed | `prot_018_*`、`wire_samples.json`、`ts_bindings` 零漂移及 `contract-types.test.ts` 正反双向（含 `// @ts-expect-error`）与 `npm run check:web` 全绿 |
| DAEM-021 | independent tester | `322c0bde` | passed | `daem_021_auri_doctor_online_offline_storage_stats_redaction_and_rejects_session_cmds` 通过：离线缺失库零建库、在线/离线账单与 `low_disk_gib=1000000` 软水位、秘文零泄漏、非管理子命令退出码 2 |
| DAEM-022 | independent tester | `322c0bde` | passed | `daem_022_storage_toml_auto_compact_disabled_by_default_and_idle_only_when_enabled` 通过：默认关闭静默、开启后仅空闲归零折叠超期目标且 `shutdown()` 确定性释放 `host.lock` |
| DAEM-023 | independent tester | `322c0bde` | passed | `daem_023_rbac_redaction_symlink_loop_protection_and_auri_storage_lock_boundaries` 通过：防符号链接环路与深度/条目截断、`RemoteNotifier` 拒绝、`RemoteClient` 路径脱敏及 `auri storage` 在线/离线锁互斥 |
| WKBN-014 | independent tester | `322c0bde` | passed | `storage-helpers.test.ts`（6 tests）+ Playwright Chromium & WebKit 双内核 `1280×800`/`900×700` 全绿：本机/远程账单与二次确认瘦身、`remote_client` 零暴露本机面板、零 `<select>`/零 `innerHTML`/零溢出（Linux/macOS 真机桌面待 CI 矩阵验证） |

- 未执行项与已知限制：9 项变更用例均已实测通过；跨平台限制为 Linux/macOS 原生 `libc::statvfs` 与真机桌面容器表现需由三平台 CI 矩阵完成最终实测；既有 `1` 项硬件 TPM 探针与 `10` 项 Release 基线/真实 Codex·Pi 探针保持仓库原 `ignored` 标记。
- 问题关闭依据：R1 集成交付门禁双视角审阅（Tech/Sec 与 Spec/QA）均为 `0 blocker, 0 major`，无新增未闭环问题；编码前问题 `F-PRE-01..07` 已于受测 `commit SHA` 前全部闭环。
