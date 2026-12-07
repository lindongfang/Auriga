# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包推进并完成各包自测闭环；集成后锁定本地功能分支干净 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：`tester` 与 `reviewer` 均不继承 `coder` 开发对话；本地串行开发直接在 `refactor/cln01-contract-cleanup` 工作分支推进。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change contract-cleanup-cln01` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并达成收敛判据，标 `passed` 后方可进入编码）；② 集成交付门禁（锁定受测集成 `commit SHA` 后，由独立 `tester` 与 `reviewer` 并行验收与靶向收敛检视）。

## Parallel Assessment

- 本变更为跨层契约净身与收官清理，需严格按「共享契约先行（`WP1`）→ 控制面与宿主适配清理（`WP2`）与桌面前端同步清理/对接（`WP3`）→ 架构文档与长期规范沉淀（`WP4`）」顺序合入；由于工作区仅此单分支串行执行且 `WP2`/`WP3` 均依赖 `WP1` 重新生成的 `contract.ts` 与 Rust 契约，按串行依次推进可避免构建锁与多目录目标缓存重复编译；完成后统一执行 `WP5` 集成验收。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 物理移除 `auriga-contract` 中 `SessionPrewarm`、`HostConcurrencyUpdate`、`HarnessCircuitReset`、并发上限常量/字段、熔断状态/原因/错误分类与部署建议枚举及 `guardrailNotice`；重新生成零漂移 `contract.ts`、`auriga-protocol.v1.schema.json` 与 `wire_samples.json` 并更新 `contract-types.test.ts` | none | coder | `crates/contract/*`, `schemas/protocol/v1/*`, `clients/packages/contract-client/*`, `clients/tests/contract-types.test.ts` | 精简至 41 闭合指令变体的跨语言契约、零漂移 TS/JSON Schema 生成物及正负向类型断言 | `cargo test -p auriga-contract --locked`、`npm --prefix clients exec tsc -- -b packages/contract-client/tsconfig.json` 与 `npm --prefix clients exec tsc -- --noEmit -p tests/tsconfig.json` |
| WP2 | 移除 `crates/control-plane` 与 `crates/host` 中所有废弃桩、窄端口方法、`ActorWarmupPhase`/`WarmSessionEntry`/`TryEvictIdleHarness`、旧读池 TTL 兼容签名、探针与 `auri doctor` 废弃输出，保留 `LoginEnvProvider::spawn_prewarm` 与旧 `harness-config.json` 宽容读取 | WP1 | coder | `crates/control-plane/*`, `crates/host/src/*`, `crates/host/tests/*` | 干净无残留的宿主与控制面实现及更新后的单测/集成测试 | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --locked`、`npm run check:rust`、`cargo deny --all-features --locked check` |
| WP3 | 清理 `mock-transport.ts`、`SettingsCenterPreview.tsx`、`ComposerPreview.tsx`、`ops-helpers.ts` 废弃分支；实现 `resolveInitialPermissionModeForHarness`、`NewSessionModal` 能力驱动初始模型/权限选择器及 `DesktopWorkbenchApp` 对 `session_create.{model, permissionMode}` 透传，更新前端单测与 E2E | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/*`, `clients/tests/unit/*`, `clients/tests/e2e/*` | 能力驱动 `NewSessionModal`、无死引用模拟桩及通过 `chromium`/`webkit` 双内核双视口回归测试 | `npm run check`（含 TS、Vitest、安全扫描与 Playwright 双内核 E2E） |
| WP4 | 新增 `ADR-0026` 确立「纯粹对接、零干预原生运行」及「`HarnessDescriptor` + `SharedServer` / `SessionProcess`」双轨标准接入模板，修订 `ADR-0023` 顶部引用，同步更新 `overview.md`、`modules.md`、`frontend.md`、`protocol.md` 与 `README.md` | WP1, WP2, WP3 | coder | `docs/architecture/decisions.md`, `docs/architecture/overview.md`, `docs/architecture/modules.md`, `docs/architecture/frontend.md`, `docs/architecture/protocol.md`, `README.md` | `ADR-0026` 权威蓝图及一致的仓内架构文档与工程导航 | `npm run check:spec` 与代码/架构文档（`crates/`、`clients/`、`schemas/`、`docs/`、`README.md`）废弃符号零残留检索 |
| WP5 | 锁定干净受测集成 `commit SHA` 交独立 `tester` 与 `reviewer` 并行验收、靶向检视及完成闭环收尾 | WP1, WP2, WP3, WP4 | tester & reviewer | `openspec/changes/contract-cleanup-cln01/{plan.md, tasks.md}`, `testing/runs/contract-cleanup-cln01/` | 独立门禁通过记录与 `Verification Results` 摘要 | `node testing/suites/verify-suite.mjs --change contract-cleanup-cln01`、`npm run check`、`npm run check:rust`、`cargo deny --all-features --locked check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 契约真源与 TS/Schema 生成物为上下游唯一依赖 | `cargo test -p auriga-contract --locked`（无更新环境变量）与 `npm --prefix clients exec tsc -- -b packages/contract-client/tsconfig.json && npm --prefix clients exec tsc -- --noEmit -p tests/tsconfig.json` |
| 2 | WP2 | 消费精简后的 `auriga-contract`，清理控制面与宿主 | `npm run check:rust` 与 `cargo deny --all-features --locked check` |
| 3 | WP3 | 消费精简后的 `@auriga/contract-client` 并验证工作台前端与 E2E | `npm run check:web` 与 Playwright `chromium` + `webkit` 全套件 |
| 4 | WP4 | 基于最终代码落地 `ADR-0026` 与架构文档 | `npm run check:spec` 与源码/文档（`crates/`、`clients/`、`schemas/`、`docs/`、`README.md`）废弃符号零残留 grep（`openspec/specs/` 与 `testing/suites/` 随归档原子四步清理后复核） |
| 5 | WP5 | 全量验收与独立交付门禁锁定单一 `commit SHA` | `npm run check`、`npm run check:rust`、`cargo deny --all-features --locked check` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | `PROT-038`、`DAEM-034`：OpenSpec 产物、链接与套件校验退出码为 `0` |
| PV2 | `npm run check:rust`（仓库根目录） | `PROT-038`、`PROT-039`、`SESS-035`、`ACP-054`、`DAEM-034`：`rustfmt`、`clippy -D warnings`、全工作区测试/doctests、`workspace_dependency_rules` 与 `ts_bindings`/`json_schema` 零漂移校验退出码为 `0` |
| PV3 | `cargo deny --all-features --locked check`（仓库根目录） | `PROT-038`、`ACP-054`：供应链漏洞、许可证与来源检查退出码为 `0` |
| PV4 | `npm run check`（仓库根目录） | `PROT-038`、`WKBN-040`、`WKBN-041`、`WKBN-042`：涵盖 `check:spec`、TS 严格检查、Vitest、安全守卫与 Playwright `chromium` + `webkit` 双内核全套 E2E 退出码为 `0` |
| PV5 | `cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_025_real_agy_acp_e2e`（仓库根目录） | `DAEM-035`：存在官方已登录 `agy` 时端到端通过并清理进程树；缺少二进制或认证时按规范如实记 `not-run` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（OpenSpec 6 产物与方案边界） | 独立 `openspec-reviewer` | `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]`：核查 41 变体契约删减与旧配置兼容性、工作区/控制面分层边界不变、`NewSessionModal` 能力映射零硬编码标志与 `useWorktree` 默认态、以及 `tests.md` 断言防假阳性 | `verify-suite.mjs --change contract-cleanup-cln01` 与 `npm run check:spec` 通过且无未决高危发现 | passed | `R1 -> R2 (clean-pass) / passed`；`PRE-001`~`PRE-003` 经 R1 销单、`PRE-007` 经 R2 同会话增量复核关闭 |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `openspec-reviewer` | `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]`：核查受测 `commit SHA` 全量 diff、零残留死代码、TS/Schema 零漂移、`NewSessionModal` 双内核实测证据、`ADR-0026` 完整性及 `Verification Results` 真实性 | 全部有效高危问题完成 R1/R2 收敛闭环且与 `tester` 结论一致 | passed | `clean-pass`（`0 blocker / 0 major / 5 minor` 纯注释与帮助文案历史术语观察，@ `6f6177ef`） |

## Main E2E

```yaml
mode: required
```

- **验证入口**：① 桌面前端全量 Playwright 双内核（`chromium` + `webkit`）E2E 套件（`npm run check` 内执行，覆盖 `desktop-workbench.spec.ts`、`workbench-settings-command.spec.ts`、`workbench-composer.spec.ts`、`workbench-sidebar.spec.ts` 等全套 8 套件及 `1280×800`/`390×600` 双视口）；② 宿主级集成端到端测试（`cargo test -p auriga-host --locked`，包含 `i01_workbench_full_stack_e2e`、`m2_lifecycle_external_backup`、`git_worktree_isolation`、`codex_app_server_interop`、`agy_acp_guardrails`、`m5_probe_and_cross_client_e2e`）；③ 真实 `agy` L6 探针按环境实际情况执行或记 `not-run`。
- **数据隔离与清理**：全部 Rust 集成测试与前端 E2E 仅操作临时隔离目录与随机端口，结束后确定性回收受管进程组与临时目录，不触碰用户本地真实配置与数据库。

## Risks

- `[物理移除 evict_read_warmers_for_workspace] → 缓解措施`：`HA-01` 已改回标准 ACP 即用即关、`HA-02` 已由 `SessionActor` 停用触发 `thread/unsubscribe` 解锁，实施阶段通过运行 `git_worktree_isolation` 实测 Windows 目录无占锁移除。
- `[NewSessionModal 新增受控模型/权限选择器引起窄视口溢出] → 缓解措施`：复用弹窗内 `.aw-modal-body.scroll-region` 与 `.aw-scope-select-*` 控件，并在 `chromium` + `webkit` `390×600` 视口强制跑通 `desktop-workbench.spec.ts` 边界断言。
- `[更新生成物环境变量残留导致漂移检测失效] → 缓解措施`：显式在清除 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 后独立运行 `cargo test -p auriga-contract` 与 `npm run check:rust`。

## Handoff

- 开发完成 `WP1`–`WP4` 并全部自测通过后，在 `refactor/cln01-contract-cleanup` 分支提交干净的受测集成 commit（`tasks.md` 中 `1.x` 标 `- [x]`，`2.1` 保持 `- [ ]`），记录 `git rev-parse HEAD` 交接给独立 `tester` 与 `reviewer` 执行 `WP5` 门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PRE-001 | R1 reviewer | major | pre-code | `plan.md` `PV5` 与 `tests.md` `DAEM-035` 指向不存在的 `agy_acp_guardrails::real_agy_acp_l6_probe` | pre-code | closed | R1 核验已对齐 `headless_session_loop::daem_025_real_agy_acp_e2e` |
| PRE-002 | R1 reviewer | major | pre-code | `plan.md` `WP1` Verify 命令 `npm run check:web --prefix clients` 不存在且受 WP3 未改文件阻塞 | pre-code | closed | R1 核验已收窄为 `contract-client` 与 `tests/tsconfig.json` 独立校验 |
| PRE-003 | R1 reviewer | major | pre-code | `WP4` 写范围遗漏仍含废弃表述的 `docs/architecture/frontend.md` | pre-code | closed | R1 核验已纳入 `WP4` 写范围及对应产物 |
| PRE-007 | R2 reviewer | major | pre-code | `PROT-038` ④ 在 `WP5` 阶段检索未归档的 `openspec/specs/` 与 `testing/suites/` 会触发阻塞 | pre-code | closed | 已明确分阶段边界并经 R2 同会话增量复核关闭 |

## Verification Results

- 受测版本：`6f6177ef020ce294f9cfb169902365db20d13ece`（分支 `refactor/cln01-contract-cleanup`）
- 执行者与环境：独立 `openspec-tester`（Windows 11 x86_64；Rust 编译临时使用 `D:\auriga-target-issue343` 与 `CARGO_BUILD_JOBS=2`；未设置 `AURIGA_UPDATE_TS_BINDINGS`/`AURIGA_UPDATE_JSON_SCHEMA`；运行日志存 `.gitignore` 目录 `testing/runs/contract-cleanup-cln01/`）
- 验证命令及退出码：
  - `npm run check:spec`：退出码 `0`（13/13 specs、47/47 archived changes、1/1 change、12/12 suites / 240/240 scenarios）
  - `node testing/suites/verify-suite.mjs --change contract-cleanup-cln01`：退出码 `0`（9 cases / 100% 映射）
  - `npm run check:web`：退出码 `0`（`check:static` 10/10、Vitest 21 files / 117/117 passed、`vite build` 199 modules、Playwright `chromium` + `webkit` 44/44 passed）
  - `npm run check:rust`：退出码 `0`（`fmt --check`、`clippy -D warnings`、56 个测试单元共 689 passed / 0 failed / 21 ignored L6/Release 基准）
  - `cargo deny --all-features --locked check`：退出码 `0`（`serde_json` 补丁升级至 `1.0.157` 后 `advisories/bans/licenses/sources ok`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| `PROT-038` | `openspec-tester` | `6f6177ef` | `passed` | `auriga-contract` 32/32、Schema `41` 变体闭合、`workspace_dependency_rules` 8/8、`auriga-control-plane` 88/88、`contract-types.test.ts` 负向编译断言通过、全仓废弃符号检索产品/文档正文零残留 |
| `PROT-039` | `openspec-tester` | `6f6177ef` | `passed` | `auriga-contract` 32/32、`auriga-control-plane` 88/88、`workspace_fs_sandbox` 3/3 与 `check:web` 均退出码 `0` |
| `SESS-035` | `openspec-tester` | `6f6177ef` | `passed` | `DEFAULT_IDLE_RECLAIM_SECONDS = 600`、`auriga-control-plane` 88/88、`git_worktree_isolation` 2/2、`m2_lifecycle_external_backup` 8/8 通过（Windows 无占锁移除） |
| `ACP-054` | `openspec-tester` | `6f6177ef` | `passed` | `auriga-harness-driver` 23/23、`agy_acp_guardrails` 4/4（401/403/429 单次透传无熔断）、`codex_app_server_interop` 10/10 通过（5 条 L6 `#[ignore]` 除外） |
| `DAEM-034` | `openspec-tester` | `6f6177ef` | `passed` | `auriga-host` lib 59/59、`auri` 5/5、`auri_desktop` 1/1、`m2_lifecycle_external_backup` 8/8、`m5_probe_and_cross_client_e2e` 2/2 与 `agy_acp_guardrails` 通过 |
| `DAEM-035` | `openspec-tester` | `6f6177ef` | `not-run` | 已核实 `headless_session_loop::daem_025_real_agy_acp_e2e` 具备防假阳性 `panic!` 守卫；本机缺失显式 `AURIGA_AGY_ACP_CMD` 与受控账号登录态，依规范实事求是记为 `not-run` |
| `WKBN-040` | `openspec-tester` | `6f6177ef` | `passed` | Vitest 21 文件 117/117（含 `resolveInitialPermissionModeForHarness` 矩阵与清理断言）及 Playwright 双内核 44/44 全绿 |
| `WKBN-041` | `openspec-tester` | `6f6177ef` | `passed` | `chromium` + `webkit` 双内核及 `1280×800` / `390×600` 双视口覆盖 `NewSessionModal` 能力映射（含 `pi` 传 `permissionMode: null`）与四类弹窗零溢出 |
| `WKBN-042` | `openspec-tester` | `6f6177ef` | `passed` | 双内核三主题双视口覆盖四要素设置中心、`.cmd`/`.bat` 拦截、远程隐藏及全程零废弃指令派发 |

- 未执行项与已知限制：`DAEM-035`（真实 `agy acp` 官方二进制 L6 探针）因本机未配置 `AURIGA_AGY_ACP_CMD` 与有效单租户登录态记为 `not-run`；Linux / macOS 实机与 Release 基线仅在对应平台 CI 或独立基准命令中覆盖；5 项 `minor` 纯注释/CLI 帮助文案历史术语保留记为后续顺手清理项，无阻断或重要问题。
- 问题关闭依据：`clean-pass`（`0 blocker / 0 major`），所有必需自动化用例与全量门禁全绿退出码 `0`。
