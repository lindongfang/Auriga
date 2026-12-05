# Plan

## Execution Model

- **分工模型**：
  - `coder`：在编码前门禁通过后按本地功能分支 `feat/acp-prewarm-and-read-warmer` 执行 `WP1` → `WP2`/`WP3` → `WP4` 开发与定向单测/文档注释同步，锁定干净受测集成 `commit SHA` 后在 `WP5`（集成门禁任务）保持 `- [ ]` 停手交接；
  - `tester`（独立子会话，不继承 `coder` 对话）：已起草 `tests.md`，后续针对受测 `commit SHA` 执行 `PROT-019`、`SESS-019`、`SESS-016`（修订）与 `WKBN-015` 验收实测并将原始日志记录至被忽略目录 `testing/runs/acp-prewarm-and-read-warmer/`；
  - `reviewer`（独立子会话，不继承 `coder` 对话）：承担编码前门禁与集成交付门禁靶向收敛检视（`R1` → 必要时唯一一次 `R2` 冷启动收敛审）。
- **基线状态**：当前处于规划与编码前门禁准备阶段（本分支基于同步后的 `origin/main` `ea3fb365`，未改动任何业务代码或依赖）；实施阶段在单一功能分支推进，前后端互不重叠写范围。
- **门禁约束**：两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change acp-prewarm-and-read-warmer` 与 `npm run check:spec` 通过，且独立 `reviewer` 达成收敛判据标 `passed` 后方允许编码）；② 集成交付门禁（绑定同一本地分支干净 `commit SHA`，并行执行独立 `tester` 验收与独立 `reviewer` 靶向检视）。

## Parallel Assessment

- **`WP1` 先行冻结跨端协议真源**：`WP2`（控制面处理 `CommandPayload::SessionPrewarm`）与 `WP4`（桌面工作台发送 `session_prewarm` 并校验 TS 类型）均依赖 `WP1` 在 `crates/contract` 与 `contract.ts` 冻结的 `session_prewarm` 类型契约，因此 `WP1` 必须优先完成。
- **`WP2` 与 `WP3` 耦合评估**：`WP3` 需读取 `WP2` 在 `SessionResourcePolicy` 新增的 `prewarm_idle_reclaim_seconds` 及 `AppConfig.prewarm_idle_reclaim_override`，且二者写范围互不重叠，可在 `WP1` 完成后按 `WP2` → `WP3` 顺序或基于冻结接口并行开发并在同一分支合入联调。
- **`WP4` 与 `WP2`/`WP3` 并行**：`WP1` 完成且刷新 `contract.ts` 后，`WP4` 仅触及 `clients/` 前端文件，可与 `WP2`/`WP3` 后端工作并行推进。
- **集成阶段并行验证**：`WP1`–`WP4` 合入并锁定干净 `commit SHA` 后，`WP5` 由独立 `tester` 与独立 `reviewer` 并行验收与检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 新增 `SessionPrewarmParams`、`SessionPrewarmResult`、`CommandPayload::SessionPrewarm` 与 `CommandResponse::SessionPrewarm`，更新 `wire_samples.json`、`contract.ts` 与前端强类型正负向断言（`PROT-019`） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `clients/tests/contract-types.test.ts` | `session_prewarm` Rust/TS 契约、样本与正负向编译期类型测试 | `cargo test -p auriga-contract --locked`、`npm --prefix clients run check:static` |
| WP2 | 控制面落地 `SessionPrewarm` `SessionWriteToken` 鉴权、`Ephemeral` 幂等、`SessionResourcePolicy` 空预热 `180s` 短 TTL 与 `SessionActor` 升级/防降级/防 TOCTOU 状态机及全仓单测适配（`SESS-019` 控制面部分） | WP1 | coder | `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/m2_tests.rs`, `crates/control-plane/src/tests.rs` | `SessionPrewarm` 鉴权与 `Ephemeral` 去重、空预热 `180s` ↔ `3600s` 状态机与控制面单测 | `cargo test -p auriga-control-plane --locked` |
| WP3 | 宿主接入 `prewarm_idle_reclaim_override` 与 `external_read_warmer_ttl`（默认 `45s`）、落地 `ExternalReadWarmer`、`PreviewScopeTracker` 跨会话隔离、写接管/删除驱逐与五步停机排空及集成测试（`SESS-019` 宿主集成 + `SESS-016` 修订） | WP1, WP2 | coder | `crates/host/src/harness_adapter.rs`, `crates/host/src/runtime.rs`, `crates/host/tests/m2_lifecycle_external_backup.rs`, `crates/host/tests/mock_acp_harness.rs` | `ExternalReadWarmer`、`PreviewScopeTracker`、驱逐与停机清理及 `SESS-016` / `SESS-019` 端到端宿主测试 | `cargo test -p auriga-host --test m2_lifecycle_external_backup --locked`、`cargo test -p auriga-host --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| WP4 | 桌面工作台实现新建挂流后异步预热、冷会话主动聚焦/首字输入防抖预热（纯浏览零触发、静默降级）及 Vitest Node 单测与 Playwright 双内核回归（`WKBN-015`） | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx`, `clients/apps/desktop-workbench/src/workbench/ops-helpers.ts`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/tests/unit/workbench-ops-inspector.test.ts`, `clients/tests/e2e/desktop-workbench.spec.ts` | 纯逻辑预热判定辅助、`DesktopWorkbenchApp` 预热集成、`mock-transport` 支持与 Node/双内核 E2E 用例 | `npm --prefix clients run check:static`、`npm --prefix clients run test:unit`、`npm --prefix clients run test:e2e` |
| WP5 | 锁定前序全部代码与入库测试的单一干净集成 `commit SHA`，完成独立 `tester` 全套验收与独立 `reviewer` 交付收敛检视并更新文档状态 | WP1, WP2, WP3, WP4 | tester, reviewer | `openspec/changes/acp-prewarm-and-read-warmer/plan.md`, `openspec/changes/acp-prewarm-and-read-warmer/tasks.md` | `PROT-019`、`SESS-019`、`SESS-016`、`WKBN-015` 实测证据记录至 `testing/runs/acp-prewarm-and-read-warmer/` 且 `R1`/`R2` 门禁收敛 | `npm run check:spec`、`npm run check:rust`、`npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结 `session_prewarm` 线上契约与 TypeScript 生成产物，解除控制面与前端并行阻塞 | `cargo test -p auriga-contract --locked`、`npm --prefix clients run check:static` |
| 2 | WP2 | 确立控制面 `SessionPrewarm` 与 `SessionResourcePolicy` 策略接口 | `cargo test -p auriga-control-plane --locked` |
| 3 | WP3 | 注入宿主配置并实现外部只读连接池、跨会话隔离与停机/驱逐闭环 | `cargo test -p auriga-host --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| 4 | WP4 | 接入桌面工作台预热触发并验证前后端跨端契约与双内核交互 | `npm --prefix clients run check:static`、`npm --prefix clients run test:unit`、`npm --prefix clients run test:e2e` |
| 5 | WP5 | 基于同一干净集成 `commit SHA` 执行独立验收与交付检视门禁 | `npm run check:spec`、`npm run check:rust`、`npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change acp-prewarm-and-read-warmer` & `npm run check:spec`（仓库根目录） | 退出码 `0`：OpenSpec 结构、`tests.md` 四列 100% 映射、ID 唯一性/合法修订与 `plan`/`tasks` 双向绑定全部通过 |
| PV2 | `cargo test -p auriga-contract --locked` & `cargo test -p auriga-control-plane --locked`（仓库根目录） | `PROT-019` 协议往返/`wire_samples`/`ts_bindings` 与 `SESS-019` 控制面鉴权/幂等/短 TTL 状态机/单向分层全部通过 |
| PV3 | `cargo test -p auriga-host --locked` & `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | `SESS-016`（修订）、`SESS-019` 宿主集成、既有 `SESS-013`–`SESS-018` 与 7-Crate 单向依赖门禁全部通过 |
| PV4 | `npm run check:web` & `npm --prefix clients run test:unit` & `npm --prefix clients run test:e2e`（仓库根目录） | `PROT-019` 正负向 TS 断言、`WKBN-015` 纯逻辑单测、Playwright `chromium` + `webkit` 双内核交互与 `WKBN-005`–`WKBN-007` / `/?smoke=1` 零退化 |
| PV5 | `npm run check:rust`（仓库根目录） | 全工作区 `fmt`、`clippy -D warnings`、`--all-targets --all-features --locked` 与 `--doc` 全绿，且 `Cargo.toml` / `Cargo.lock` / `package.json` 零新增第三方依赖 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案、规格、用例与计划） | 独立 `reviewer`（R1 双视角 Tech/Sec + Spec/QA → 不继承 R1 的 R2 冷启动收敛审） | `[Lens-Contract]`（`session_prewarm` 线上 JSON 形态、`v1` 兼容、`ts-rs` 与正负向类型断言）；`[Lens-Security]`（`SessionWriteToken` 鉴权、`Ephemeral` 幂等、空预热 `180s` 防降级热会话、纯历史零拉起）；`[Lens-Platform]`（`ExternalReadWarmer` `canonicalize_workspace_path` 键规范化、单键串行排空、五步停机进程回收与跨平台一致性）；`[Lens-Frontend]`（挂流后异步顺序、主动聚焦与程序聚焦隔离、静默降级与双内核无溢出/XSS） | `verify-suite.mjs` 与 `npm run check:spec` 通过，且 R1（或 R1 -> R2）零未闭环 `blocker`/`major` | passed | `R1 -> R2 (clean-pass)`：R1 双视角关闭 `PRE-F1`–`PRE-F4`（冻结 `TimelineGenerationToken` `ts_rs` 标注、全程槽锁与无 `abort()` 回收/停机协议、`set_command` `command_generation` 失效、`try_recv()` 与 `PreviewScopeTracker` 解耦防假阳性、`ActorClosed` 底层重试计数、前端指针/`Tab` 手势聚焦隔离与空白首字边界）；独立冷启动 R2 复核达成 0 新增高危，放行编码（实施注记：`WP3` `PreviewScopeTracker` 对自环或非法父节点 `subagent_delegated` 直接丢弃返回 `None`） |
| 集成交付门禁（受测 `commit SHA` 实装与验收） | 独立 `reviewer`（不继承 `coder` 对话） | `[Lens-Contract]`、`[Lens-Security]`、`[Lens-Platform]`、`[Lens-Frontend]`：核查受测 `commit SHA` `git diff`、状态机边界与竞态、只读连接池异常销毁/驱逐/停机、前端防误触与双内核/集成测试断言真实性 | 全部必需验收用例通过且有效高危问题完成两步收敛闭环 | passed | `R1 (0 findings / passed)`：独立 `reviewer` 针对 `7d2337292ad6fd769534296940d579c9314477f2` 只读完成四靶点与测试防假阳性检视，达成 `0` `blocker`/`major`/`minor`；联合独立 `tester` `PV1`–`PV5` 全套实测闭环通过 |

## Main E2E

```yaml
mode: required
```

- **真实入口与边界**：后端端到端通过 `HeadlessHost`（`SqliteControlStore`、`TranscriptStore`、`HostHarnessAdapter`、`ExternalReadWarmer`）与跨进程确定性 ACP stdio 模拟桩 `mock_acp_harness` 验证 `SESS-016`、`SESS-019` 及 `SESS-013`–`SESS-018` 回归（隔离 `--data-dir` 与 `--log-dir`，停机核验受管进程树 PID 归零）；桌面工作台端到端在 Playwright `chromium` 与 `webkit` 双内核下验证 `WKBN-015` 及 `WKBN-005`–`WKBN-007`/`/?smoke=1` 零退化（由内存 `MockHostTestHandle` 驱动确定性时序与失败注入）。

## Risks

- **`SessionPrewarm` 误将已受理过 `Prompt` 的热会话降级为 `180s` 短 TTL** → `ActorContext::handle_prewarm` 在 `self.harness.is_some()` 或 `self.has_received_prompt_in_actor == true` 时绝不设置 `prewarm_only = true`，仅返回 `alreadyWarm: true` 并刷新活动时间戳。
- **外部只读连接复用引入跨会话残留通知或测试超时误用** → `ExternalReadWarmer::acquire` 借出前强制循环 `try_recv()` 排空残余事件；`PreviewScopeTracker` 仅放行匹配 `root_native_id` 或本次 `session/load` 显式委派的子会话通知；遇错误/超时/`-32601` 直接 `close_connection` 不回池。
- **工作区路径非规范写法导致 `evict` 与只读池缓存键不匹配** → 统一经 `auriga_platform::paths::canonicalize_workspace_path` 计算 `ReadWarmerKey`，确保与控制面登记路径一致。
- **桌面工作台切换会话自动聚焦误触 `session_prewarm` 打破 `SESS-013`** → 使用显式程序聚焦抑制标记隔离切换聚焦与用户主动聚焦，并在 Vitest 单测和 Playwright 双内核用例中显式断言纯历史浏览零发出 `session_prewarm`。

## Handoff

- **编码前交接约束**：本阶段已完成独立 `reviewer` 编码前门禁（`R1 -> R2 (clean-pass)`）并由独立 `coder` 完成 `WP1`–`WP4` 推进。
- **集成交付交接记录（`WP5` 已闭环）**：
  - 锁定受测集成提交：`7d2337292ad6fd769534296940d579c9314477f2`（分支 `feat/acp-prewarm-and-read-warmer`，基线 `main` `ea3fb3650a78e4f9ea2c637ccb08c1001b7ce3d1`）。
  - 变更代码与测试范围：`crates/contract/`、`crates/control-plane/`、`crates/host/` 与 `clients/` 共 27 个文件；`Cargo.toml`、`Cargo.lock`、`package.json`、`package-lock.json` 零改动。
  - 交接结论：独立 `tester` 与独立 `reviewer` 已针对同一干净受测 SHA 完成 `PV1`–`PV5`、`PROT-019`、`SESS-019`、`SESS-016`（修订）、`WKBN-015` 验收及 R1 审查闭环，待后续归档收尾。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PRE-F1 | R1 pre-code Tech/Sec (`TS-1`/`TS-3`/`TS-5`) | major | pre-code (planning-snapshot) | `ExternalReadWarmer` 未锁定全程槽锁、存在 `abort()` 截断/出锁关闭导致写接管/停机竞态死锁风险，且缺 `Drop` 取消与 `PreviewScopeTracker` 自环/父校及 `ts_rs` 品牌注解（`TS-2`） | planning-r1-fix | closed | R1 Tech/Sec 增量复核确认 `design.md` D1/D3 修订闭环且无副作用 |
| PRE-F2 | R1 pre-code Spec/QA (`SQ-1`) | major | pre-code (planning-snapshot) | `m2_lifecycle_external_backup` 旧 `sess_016` 断言、`set_command` 热更缓存未失效，以及 `try_recv()` 借前排空与 `PreviewScopeTracker` 测试未解耦 | planning-r1-fix | closed | R1 Spec/QA 增量复核确认 `design.md` D3 与 `tests.md` `SESS-016` 修订闭环且无副作用 |
| PRE-F3 | R1 pre-code Spec/QA + Tech/Sec (`SQ-2`/`TS-4`) | major | pre-code (planning-snapshot) | `WKBN-015` 缺少 DOM 用户手势识别程序聚焦与空白首字/在途断连清理规则 | planning-r1-fix | closed | R1 双视角复核确认 `design.md` D4 与 `tests.md` `WKBN-015` 修订闭环且无副作用 |
| PRE-F4 | R1 pre-code Spec/QA (`SQ-3`/`SQ-4`) | major | pre-code (planning-snapshot) | `SESS-019` `ActorClosed` 重试缺底层计数跃迁断言；`mock-transport` 缺订阅帧序与多页冷历史夹具说明 | planning-r1-fix | closed | R1 Spec/QA 增量复核确认 `design.md` D2/D4 与 `tests.md` 修订闭环且无副作用 |

## Verification Results

- 受测版本：`7d2337292ad6fd769534296940d579c9314477f2`（分支 `feat/acp-prewarm-and-read-warmer`）
- 执行者与环境：独立 `WP5 Delivery Tester` 与独立 `WP5 Delivery Reviewer`（均不继承 `coder` 对话；Windows 隔离 worktree `D:\Project\Auriga\.worktrees\acp-prewarm-and-read-warmer`，验收期间受跟踪工作区零修改干净）
- 验证命令及退出码（原始日志位于本地被忽略目录 `testing/runs/acp-prewarm-and-read-warmer/`）：
  - `PV1`：`node testing/suites/verify-suite.mjs --change acp-prewarm-and-read-warmer`（exit `0`，`4 cases`）与 `npm run check:spec`（exit `0`，`13` specs passed、`15` archived passed、`12 durable suite(s) / 169 cases / 126/126 scenarios mapped`），日志 `testing/runs/acp-prewarm-and-read-warmer/pv1-spec.log`
  - `PV2`：`cargo test -p auriga-contract --locked`（exit `0`，`20 passed`）与 `cargo test -p auriga-control-plane --locked`（exit `0`，`47` unit + `14` doc-tests passed），日志 `testing/runs/acp-prewarm-and-read-warmer/pv2-contract-control.log`
  - `PV3`：`cargo test -p auriga-host --locked`（exit `0`，`94 passed, 0 failed, 7 ignored`）与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`（exit `0`，`8 passed`），日志 `testing/runs/acp-prewarm-and-read-warmer/pv3-host.log`
  - `PV4`：`npm --prefix clients run test:unit`（exit `0`，`10 files / 36 passed`）、`$env:CI='1'; npm --prefix clients run test:e2e`（exit `0`，`21 passed + 3 flaky retry passed`，Chromium + WebKit 24/24 通过）及独立复跑 `npm run check:web`（exit `0`，`check:static` `10/10` + `test:unit` `36/36` + `vite build` + `test:e2e` `24 passed (29.8s)` 零重试一次全过；注：未设 `CI` 16-worker 首跑曾遇 1 例 `[chromium] WKBN-012` 并发抖动超时），日志 `testing/runs/acp-prewarm-and-read-warmer/pv4-web-e2e.log`、`testing/runs/acp-prewarm-and-read-warmer/pv4-check-web-rerun.log`
  - `PV5`：`npm run check:rust`（exit `0`，含 `build:web`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked` `239 passed, 0 failed, 11 ignored` + `acp_driver_integration` `13 passed` 及 `cargo test --workspace --doc --locked` `14 passed`），日志 `testing/runs/acp-prewarm-and-read-warmer/pv5-check-rust.log`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-019 | 独立 `WP5 Delivery Tester` | `7d2337292ad6fd769534296940d579c9314477f2` | passed | `auriga-contract` `prot_019_session_prewarm_roundtrip_codec_and_validation`、`v1_wire_fixture_samples_regress_cleanly`、`generated_typescript_contract_is_up_to_date` 与 `clients/tests/contract-types.test.ts` 正负向（4 处 `// @ts-expect-error`）全通过 |
| SESS-019 | 独立 `WP5 Delivery Tester` | `7d2337292ad6fd769534296940d579c9314477f2` | passed | `m2_tests::m2_3_tests::sess_019_prewarm_rbac_ephemeral_short_ttl_upgrade_and_actor_closed_retry`（断言 `prewarm_actor_closed_retries >= 1`）、`m2_lifecycle_external_backup::sess_019_prewarm_short_ttl_resume_upgrade_and_zero_history_e2e` 与 `workspace_dependency_rules`（`8 passed`）全通过 |
| SESS-016 | 独立 `WP5 Delivery Tester` | `7d2337292ad6fd769534296940d579c9314477f2` | passed | `sess_016_external_sessions_zero_side_effect_preview_and_rbac`、`harness_adapter::tests::sess_016_*`（跨会话/自环隔离、规范化与 `try_recv` 排空）与 `sess_016_external_sessions_zero_side_effect_270_preview_and_unsupported_e2e` 全通过 |
| WKBN-015 | 独立 `WP5 Delivery Tester` | `7d2337292ad6fd769534296940d579c9314477f2` | passed | Vitest `workbench-ops-inspector.test.ts` 2 组纯逻辑/`mock-transport` 单测及 Playwright `chromium` + `webkit` `WKBN-015`（及 `WKBN-003`–`WKBN-013`、`desktop-smoke.spec.ts` 24/24）全通过 |

- 未执行项与已知限制：Linux（`ubuntu-latest` + `xvfb-run`）与 macOS（`macos-latest`）三平台编译与双内核 CI 门禁在当前 Windows 本机记为 `not-run`；既有 `#[ignore]` 真实外部 Agent 探针、Release 基线与物理 TPM 探测共 11 项（`auriga-host` 10 项、`auriga-platform` 1 项）按默认配置保持忽略（`not-run`）。
- 问题关闭依据：编码前门禁 R1 关闭 `PRE-F1`–`PRE-F4` 并经独立冷启动 R2 清零；集成交付门禁经独立 `WP5 Delivery Reviewer` R1 审阅达成 `0 findings / passed`（见 `## Code Review`）。
