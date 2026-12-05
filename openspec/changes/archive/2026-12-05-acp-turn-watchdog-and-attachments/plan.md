# Plan

## Execution Model

- **分工模型**：
  - `coder`：在编码前门禁通过后按本地功能分支开展 `WP1` → `WP2` → `WP3` 顺序开发并完成定向单测与文档注释同步，锁定本地干净集成 `commit SHA` 后在 `WP4`（集成门禁任务）保持 `- [ ]` 并停手交接；
  - `tester`（独立子会话，不继承 `coder` 对话）：已起草 `tests.md`，后续针对受测 `commit SHA` 执行 `ACP-022`..`ACP-025` 与回归项 `ACP-015`..`ACP-017` 实测并记录证据至被忽略目录 `testing/runs/acp-turn-watchdog-and-attachments/`（回填摘要至本文件 `## Verification Results`）；
  - `reviewer`（独立子会话，不继承 `coder` 对话）：承担编码前门禁与集成交付门禁靶向收敛检视（`R1` → 必要时唯一一次 `R2` 冷启动收敛审）。
- **基线状态**：当前处于规划与编码前门禁准备阶段（本变更未修改任何业务代码或依赖，且与工作区其他并行变更完全隔离）；实施阶段按同一功能分支代码树串行合入，无需额外物理隔离工作区。
- **门禁约束**：两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change acp-turn-watchdog-and-attachments` 与 `npm run check:spec` 通过，且独立 `reviewer` 达成收敛判据标 `passed` 后方允许启动编码）；② 集成交付门禁（绑定同一本地分支干净 `commit SHA`，并行执行独立验收与靶向收敛检视）。

## Parallel Assessment

- **`WP1` → `WP2` → `WP3` 串行递进**：`WP2` 与 `WP3` 均强依赖 `WP1` 在 `crates/harness-driver` 暴露的 `submit_prompt_with_timeout`、`subscribe_pending_permissions()` 与 `prompt_capabilities()` 公开契约；且 `WP2` 与 `WP3` 集中修改同一文件 `crates/host/src/harness_adapter.rs`，因此采用 `WP1` → `WP2` → `WP3` 串行合入，避免并发冲突与重复返工。
- **阶段内可并行验证**：`WP1` 合入后可立即运行 `cargo test -p auriga-harness-driver --locked` 提前锁定驱动契约；集成阶段 `tester` 实测与 `reviewer` 交付检视针对同一受测 `commit SHA` 并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 拆分 `auriga-harness-driver` `PendingRpc` 可选超时（v2 保留 `request_timeout`、v1 交由上层看门狗、`session_prompt` 保留显式超时）、出站单行 `4 MiB` 防越限拦截、同锁 `subscribe_pending_permissions()` 通道（含回调 `Drop` 守卫）及 `AcpPromptCapabilities` 解析与重导出 | none | coder | `crates/harness-driver/src/lib.rs`, `crates/harness-driver/src/protocol.rs`, `crates/harness-driver/src/connection.rs`, `crates/harness-driver/tests/acp_driver_integration.rs` | 驱动层可选超时拆分、`watch::Receiver<usize>` 待决审批计数、`prompt_capabilities()` 解析与重导出、出站行校验与驱动层单测/集成测试 | `cargo test -p auriga-harness-driver --locked` |
| WP2 | 落地 `HeadlessHostConfig` / `HostHarnessAdapter` 回合流式看门狗（默认 `300s` + 审批免计时开关）与 `AcpSessionPump` 状态机、`observe_delegation` 字节级短路预筛与 `Cow<'a, str>` 轻量解析，及 `codex_acp_interop` 兼容回归与测试 | WP1 | coder | `crates/host/src/harness_adapter.rs`, `crates/host/src/runtime.rs`, `crates/host/tests/codex_acp_interop.rs`, `crates/host/tests/mock_acp_harness.rs` | `await_turn`/`drain_foreground` 流式看门狗与主子审批免计时、热路径委派预筛与 Unicode/混合字段等价解析、`ACP-022`..`ACP-024` 与 `ACP-015`..`ACP-017` 测试 | `cargo test -p auriga-host codex_acp_interop --locked`、`cargo test -p auriga-host harness_adapter --locked` |
| WP3 | 装配 `blobs_dir` 至 `HostHarnessAdapter` 并在 `AcpHarnessSessionHandle::prompt` 补齐 `attachment_blob_ids` 的 `spawn_blocking` 只读加载、魔数安全嗅探、跨平台 `file://` URI、按能力与 `2 MiB` 阈值分级组装及安全拒绝回归 | WP1, WP2 | coder | `crates/host/src/harness_adapter.rs`, `crates/host/src/runtime.rs`, `crates/host/tests/codex_acp_interop.rs`, `crates/host/tests/mock_acp_harness.rs` | `attachment_blob_ids` 分级下行透传（`image`/`resource`/`resource_link`）、RFC 8089 `file://` URI、SVG/HTML/`tz-*`/超限/不支持能力拒绝且保留健康连接及 `ACP-025` 测试 | `cargo test -p auriga-host --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| WP4 | 固定受测本地集成 `commit SHA`，完成独立 `tester` 全套验收与独立 `reviewer` 交付收敛检视，回填摘要并勾选门禁任务 | WP1, WP2, WP3 | tester, reviewer | `openspec/changes/acp-turn-watchdog-and-attachments/plan.md`, `openspec/changes/acp-turn-watchdog-and-attachments/tasks.md` | 运行 `ACP-022`..`ACP-025`、`ACP-015`..`ACP-017` 与全量工程校验并完成 `R1`/`R2` 检视闭环（原始日志存入反引号目录 `testing/runs/acp-turn-watchdog-and-attachments/`） | `npm run check:spec`、`npm run check:rust` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结驱动层可选超时、审批计数观察与能力解析接口，无前置依赖 | `cargo test -p auriga-harness-driver --locked` |
| 2 | WP2 | 基于 WP1 驱动契约实现宿主流式看门狗与热路径委派预筛 | `cargo test -p auriga-harness-driver --locked`、`cargo test -p auriga-host codex_acp_interop --locked` |
| 3 | WP3 | 在 WP2 之后共享修改 `harness_adapter.rs` 与 `runtime.rs`，接入附件透传并核对全量 M1–M4 回归 | `cargo test -p auriga-host --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| 4 | WP4 | 锁定前序全部代码与入库测试的单一干净 `commit SHA` 执行独立验收与交付门禁 | `npm run check:spec`、`npm run check:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change acp-turn-watchdog-and-attachments` & `npm run check:spec`（仓库根目录） | 退出码 `0`：本变更 OpenSpec 结构、`tests.md` 四列 100% 映射、全局 ID 唯一性与 `plan`/`tasks` 双向绑定全部通过 |
| PV2 | `cargo test -p auriga-harness-driver --locked`（仓库根目录） | 覆盖 `ACP-022` / `ACP-023` / `ACP-025` 驱动边界与全部既有 `ACP-001`..`ACP-021` 驱动集成测试零失败 |
| PV3 | `cargo test -p auriga-host --locked` & `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | 覆盖 `ACP-022`..`ACP-025`、`ACP-015`..`ACP-017`、`m2_collab_approvals`、`m2_lifecycle_external_backup`、`headless_session_loop` 与 7-Crate 单向依赖门禁全绿 |
| PV4 | `npm run check:rust`（仓库根目录） | 全工作区 `--all-targets --all-features --locked` `fmt`、`clippy -D warnings`、`test` 与 `doc` 全绿，且 `auriga-contract`、`clients/` 与 `Cargo.toml`/`Cargo.lock` 零变更 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案、规格、用例与计划） | 独立 `reviewer`（R1 → 不继承 R1 的 R2 冷启动收敛审） | `[Lens-Platform]`（跨平台 RFC 8089 `file://` URI 盘符/UNC/空格/Unicode 编码、`open_readonly_share_delete` 与 `spawn_blocking` 非阻塞读取）；`[Lens-Contract]`（v1/v2 `submit_prompt` 超时职责拆分、`AcpPromptCapabilities` 默认回退策略、`image`/`resource`/`resource_link` 标准块与 `4 MiB` 单行防爆）；`[Lens-Security]`（同锁 `PendingPermissions` `watch` 计数的竞态防误挂起、未绑定来源噪声/审批隔离、主动载荷 SVG/HTML 防伪装、`tz-*`/路径穿越拒绝与错误/日志零泄漏、7-Crate 依赖隔离） | `verify-suite.mjs` 与 `npm run check:spec` 通过，且 R1（或 R1 -> R2）零未闭环 `blocker`/`major` | passed | `R1 -> R2 (clean-pass)`：R1 关闭 `PRE-F1`–`PRE-F4`（移除 `root_requires_action` 防锁死、拆出 `MappedUpdate { owned, events }` + `biased;` + 二次复核、拆清 `ACP-025` ④a/④b 两层边界与 URI/读取防坑）；独立冷启动 R2 复核达成 0 新增高危，放行编码 |
| 集成交付门禁（受测 `commit SHA` 实装与验收） | 独立 `reviewer`（不继承 `coder` 对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`：核查受测 `commit SHA` `git diff`、超时看门狗状态机与审批挂起归零重起算竞态、`observe_delegation` 预筛转义等价性、附件透传拒绝不伤及健康连接及测试断言防假阳性与进程回收 | 全部必需验收用例通过且有效高危问题完成两步收敛闭环 | passed | `R1 (0 findings / passed)`：独立 `reviewer` 针对 `a433677e9a946c90298b8862004fd933bb6ec126` 只读完成 `[Lens-Platform]`/`[Lens-Contract]`/`[Lens-Security]` 与测试防假阳性核查，无有效 `blocker`/`major`/`minor` 发现；联合独立 `tester` 全套实测闭环通过 |

## Main E2E

```yaml
mode: required
```

- **真实入口与边界**：本变更不修改 `auriga-contract` 线协议与桌面前端界面，端到端验收通过 `HeadlessHost`（`SqliteControlStore`、`TranscriptStore`、`HostBlobLeaseAdapter`、`HostHarnessAdapter`）及进程内客户端连接驱动确定性模拟 ACP stdio 子进程桩，完整验证 `ACP-022`..`ACP-025` 与 `ACP-015`..`ACP-017` 回归；全部数据与日志隔离于临时 `--data-dir` 与 `--log-dir`，停机时严格核验五步停机、`host.lock` 释放、受管进程树 PID 归零与日志零敏感正文泄漏后清理临时目录。

## Risks

- **`PendingPermissions` 并发增删导致 `watch` 计数覆写乱序** → 强制所有 `pending_permissions` 插入/移除/清空与 `pending_permissions_tx.send_replace(map.len())` 处于同一个 `MutexGuard` 作用域内执行，并严禁将路由拒绝的非法权限请求写入映射表。
- **既有 M1–M4 集成测试未声明 `promptCapabilities` 导致附件提交意外报错** → `AcpPromptCapabilities` 对缺失字段按标准基线默认 `resource_link = true`（`image = false, embedded_context = false`），使既有已写入真实临时并转正 `Blob` 的测试无缝升级为合法 `resource_link` 透传而不退化。
- **`observe_delegation` 字节级预筛误伤 Unicode 转义键或混合非法字段** → 预筛放行包含 `"subagent_"` 或 `"\\u"` 的载荷，并使用 `Option<&'a RawValue>` + `serde_json::from_str::<Cow<'a, str>>` 按字段解码，兼顾零 DOM 堆分配与异常字段容错等价。
- **大附件或批量附件使单行 JSON-RPC 帧突破 `4 MiB` 硬上限** → 单附件内联上限严格限定 `<= 2 MiB`，出站总帧长预算严格限定 `<= 3.75 MiB` 并在写入管道前做二次序列长度守门，超限时退回 `resource_link` 或直接拒绝 `InvalidRequest` 而不伤及活跃健康连接。

## Handoff

- **编码前交接约束**：编码实施须在独立的 `coder` 对话上下文中进行（不得沿用起草 `tests.md` 的 `tester` 会话）；启动前须确认 `## Code Review` 编码前门禁行 `Status` 为 `passed`。
- **集成交付交接记录（`WP4` 已闭环）**：
  - 锁定受测集成提交：`a433677e9a946c90298b8862004fd933bb6ec126`（分支 `feat/acp-turn-watchdog-and-attachments`，基线 `main` `4c42d29f84e3c2bf4cbe3db39e29b67b719b1367`）。
  - 变更代码与测试范围：`crates/harness-driver/src/{lib.rs,protocol.rs,connection.rs}`、`crates/harness-driver/tests/acp_driver_integration.rs`、`crates/host/src/{runtime.rs,harness_adapter.rs}`、`crates/host/tests/{codex_acp_interop.rs,mock_acp_harness.rs}`；`crates/contract/`、`clients/`、`Cargo.toml`、`Cargo.lock` 零改动。
  - 交接结论：独立 `tester` 与独立 `reviewer` 已针对同一干净受测 SHA 完成 `PV1`–`PV4`、`ACP-022`..`ACP-025`、`ACP-015`..`ACP-017` 验收及 R1 审查闭环，待后续归档收尾。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PRE-F1 | R1 pre-code reviewer (`[Lens-Contract]`) | major | pre-code (planning-snapshot) | `design.md` §D2.2 将 `root_requires_action` 纳入 `is_approval_suspended()`，在审批归零后若对端不发 `"running"` 直接继续或仅发 `requires_action` 无权限请求时会永久锁死看门狗，且 `ACP-023` ① 缺审批归零后不发 `running` 仍能超时的断言 | planning-r1-fix | closed | R1 核验 `proposal.md`、`design.md` 与 `tests.md` 修复且清理 `tasks.md` 残留后闭环 |
| PRE-F2 | R1 pre-code reviewer (`[Lens-Contract]`) | major | pre-code (planning-snapshot) | `design.md` §D2.2 将 `map_update` 返回 `[None, None]` 混同于未绑定噪声导致漏重置合法非文本进展，且 `tokio::select!` 分支守卫缺 `biased;` 与分支首行二次复核及通道关闭守卫 | planning-r1-fix | closed | R1 增量复核确认 `design.md` §D2.2 修复闭环且无副作用 |
| PRE-F3 | R1 pre-code reviewer (`[Lens-Security]`) | major | pre-code (planning-snapshot) | `tests.md` `ACP-025` ④(c) 经 `HeadlessHost` 提交 `../`/`tz-*`/缺失 `blob_id` 会被控制面 `claim_for_session` 提前拦截，导致适配器防线代码存在测试假阳性，且同 `blob_id` 被 `claim` 消耗后未隔离 | planning-r1-fix | closed | R1 增量复核确认 `tests.md` `ACP-025` ④a/④b 分层拆分闭环且无副作用 |
| PRE-F4 | R1 pre-code reviewer (`[Lens-Platform]` / `[Lens-Contract]`) | minor | pre-code (planning-snapshot) | `WP1` 写范围缺 `crates/harness-driver/src/lib.rs`、`codex_acp_interop::Fixture` 需独立构造支持 `"approval-timeout"`、`PendingPermissions` 异步回调需 `Drop` 守卫、且需明确 `seek(0)` + `take` 与 `Component::Normal` 普通冒号 `%3A` 编码 | planning-r1-fix | closed | R1 增量复核确认 `plan.md`、`tasks.md`、`design.md` 与 `tests.md` 修复关闭 |

## Verification Results

- 受测版本：`a433677e9a946c90298b8862004fd933bb6ec126`（分支 `feat/acp-turn-watchdog-and-attachments`）
- 执行者与环境：独立 `wp4_tester` 与独立 `wp4_reviewer`（不继承开发对话；Windows 独立 worktree，受跟踪工作区在验收期间保持零修改干净）
- 验证命令及退出码（原始日志位于本地被忽略目录 `testing/runs/acp-turn-watchdog-and-attachments/`）：
  - `PV1`：`node testing/suites/verify-suite.mjs --change acp-turn-watchdog-and-attachments`（exit `0`，`4 cases`）与 `npm run check:spec`（exit `0`，`13 passed, 0 failed`，`12 durable suite(s) / 155 cases / 116/116 scenarios mapped`），日志 `testing/runs/acp-turn-watchdog-and-attachments/pv1-spec.log`
  - `PV2`：`cargo test -p auriga-harness-driver --locked`（exit `0`，`lib` 单测 `3 passed` + `acp_driver_integration` `13 passed`），日志 `testing/runs/acp-turn-watchdog-and-attachments/pv2-driver.log`
  - `PV3`：`cargo test -p auriga-host --locked`（exit `0`，全套件含 `codex_acp_interop` `19 passed`、`lib` `14 passed` 及 M1–M4 零失败）与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`（exit `0`，`8 passed`），日志 `testing/runs/acp-turn-watchdog-and-attachments/pv3-host.log`
  - `PV4`：`npm run check:rust`（exit `0`，含 `build:web` `115 modules`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked` 与 `cargo test --workspace --doc --locked` 全绿），日志 `testing/runs/acp-turn-watchdog-and-attachments/pv4-check-rust.log`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-022 | 独立 `wp4_tester` | `a433677e9a946c90298b8862004fd933bb6ec126` | passed | `acp_driver_integration::ACP-022_023_025_wp1_timeout_split_permissions_and_prompt_caps`、`auriga_host::harness_adapter::tests::adapter_turn_idle_timeout_clamps_zero_and_sets_defaults` 与 `codex_acp_interop::acp_022_split_rpc_timeout_and_v1_v2_watchdog_reset` 全通过；实证 v1/v2 超时拆分、看门狗进展重置、`drain_foreground` 重置与旧 PID 回收 |
| ACP-023 | 独立 `wp4_tester` | `a433677e9a946c90298b8862004fd933bb6ec126` | passed | `pending_permission_registry_syncs_watch_and_recovers_on_panic_drop`、`acp_driver_integration` WP1 用例与 `codex_acp_interop::acp_023_approval_suspension_reset_anti_deadlock_and_unbound_isolation` 全通过；实证主子在途审批免计时挂起、多审批部分取消、归零防锁死、空 `requires_action` 与未绑定来源隔离 |
| ACP-024 | 独立 `wp4_tester` | `a433677e9a946c90298b8862004fd933bb6ec126` | passed | `auriga_host::harness_adapter::tests::acp_024_observe_delegation_prefilter_unicode_mixed_and_malformed_parity` 与 `codex_acp_interop::acp_024_unicode_escaped_and_mixed_delegation_end_to_end` 全通过，兼顾 `ACP-015` 取消回归 |
| ACP-025 | 独立 `wp4_tester` | `a433677e9a946c90298b8862004fd933bb6ec126` | passed | `prompt_capabilities_parse_baseline_v2_v1_fallback_and_malformed`、`acp_driver_integration` WP1 用例、`acp_025_cross_platform_file_uri_encoding_and_relative_fallback`、`acp_025_attachment_builder_enforces_tz_prefix_traversal_missing_and_bounds`、`acp_025_4a_direct_adapter_rejections_preserve_healthy_connection`、`acp_025_4b_staged_attachments_tiering_active_payloads_and_budget_e2e` 与 `workspace_dependency_rules`（`8 passed`）全通过；同时 `ACP-015`..`ACP-017` 在 `codex_acp_interop`（`19 passed`）全通过 |

- 未执行项与已知限制：`Main E2E` 通过 `HeadlessHost` 与确定性跨进程 ACP stdio 模拟桩完成闭环；既有 `#[ignore]` 的外部真实 Agent 探针与性能基线（如 `acp_009_real_codex_acp_probe`、`acp_009_real_pi_acp_probe`、`daem_006_*`、`daem_007_real_*`、`m2_3_baseline_*`、`sess_013_cold_snapshot_*`、`desk_003_*`、`desk_009_*`、`windows_physical_tpm_non_exportable_probe` 等）按默认配置保持忽略；Windows 已实际运行盘符与 UNC 用例，macOS / Linux 真机执行依赖对应平台 CI 验证（Unix 路径分段与普通冒号 `%3A` 编码已在当前单测中验证）。
- 问题关闭依据：R1 编码前关闭 `PRE-F1`–`PRE-F4` 并经 R2 冷启动清零；集成交付门禁经独立 `wp4_reviewer` R1 审阅达成 `0 findings / passed`（见 `## Code Review`）。
