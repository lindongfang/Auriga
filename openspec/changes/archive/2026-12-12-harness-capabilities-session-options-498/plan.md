# Plan: 演进驱动能力声明边界与可扩展会话选项模型（含连接健康度与按需扩展点）（#498）

## Execution Model

- 执行：主执行者统筹；已由不继承规划/编码对话的独立 `tester` 完成 `tests.md` 起草；待 `verify-suite.mjs` 与 `npm run check:spec` 全绿及独立 `reviewer` 完成编码前门禁后，按 `WP1 -> WP2 -> WP3` 顺序推进全栈实现、单元测试与桌面双内核 E2E 并锁定本地分支干净的受测集成 `commit SHA`；最终由独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行完成 `WP4` 集成交付门禁与原子四步归档。
- 隔离：严禁在同一会话兼做 `tests.md` 起草与业务编码或自审集成门禁；在 Windows 上构建或运行全量 Rust 测试时按需设置 `$env:CARGO_TARGET_DIR = "$PWD\.target-wt"` 与 `$env:CARGO_BUILD_JOBS = "2"` 以避免磁盘/内存抢占与用户运行实例锁冲突；严禁修改 `.agents/**`、`Cargo.toml` 外部运行时依赖或未经授权推送远端分支。
- 门禁：两道独立门禁——① 编码前门禁（`verify-suite.mjs --change harness-capabilities-session-options-498` 与 `npm run check:spec` 通过后，独立 `reviewer` 审阅 6 份产物并在下表标 `passed`）；② 集成交付门禁（锁定干净受测集成 `commit SHA`，独立 `tester` 实测出证并由独立 `reviewer` 两步漏斗收敛后标 `passed`）。

## Parallel Assessment

- `WP1` → `WP2` → `WP3` 存在严格编译依赖链（`auriga-contract` -> `harness-driver`/`control-plane`/`host` -> `clients/` 前端 + 架构文档），适合单线分阶段提交级稳健推进并在每层即刻完成单测验证；
- `WP4` 在锁定唯一干净集成 `commit SHA` 后拆分为独立 `tester`（验收日志入被忽略目录 `testing/runs/harness-capabilities-session-options-498/`）与独立 `reviewer`（只读审查 `git diff` 与红线）并行完成，收敛后由主执行者通过纯文档提交执行归档四步。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 演进 `auriga-contract`：增补 `HarnessCapabilities` 6 项边界位与 `option_descriptors`、新增 `SessionOptionScopeWire`/`SessionOptionChoiceWire`/`SessionOptionDescriptorWire`、扩展请求与 `SessionSummary` 的 `session_options`/`turn_options`、补全脱敏 `Debug`、更新样本并同步零漂移导出 TS 与 JSON Schema（覆盖 `PROT-046`、`PROT-047`） | none | main | `crates/contract/src/**`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `clients/tests/contract-types.test.ts` | 协议 Rust 类型、TS/Schema 零漂移产物及正负向协议类型断言 | `$env:AURIGA_UPDATE_TS_BINDINGS="1"; $env:AURIGA_UPDATE_JSON_SCHEMA="1"; cargo test -p auriga-contract --locked` 后在不设导出变量下复跑 `cargo test -p auriga-contract --all-targets --all-features --locked` 与 `npm --prefix clients run check:static` |
| WP2 | 演进 `auriga-harness-driver`、`auriga-control-plane`、`auriga-host` 及适配全仓构造：落地 4 线程常驻并发拉起池、通道与进程实时存活检测 `HarnessSessionHandle::connection_health`（移除错位 `HarnessPort::connection_health`）、`SessionOptionPatch`/`TurnPromptOptions`/`SessionConfigApplyError` 与 `SessionActor` 部分成功同步、扩展选项物理限制/保留键/作用域/未声明能力强校验与零覆写、ACP `session.list`/`promptCapabilities.image` 能力对齐及 `descriptor.rs` 单列表收敛（覆盖 `ACP-060`–`ACP-062`、`SESS-040`–`SESS-041`） | WP1 | main | `crates/harness-driver/src/**`, `crates/harness-driver/tests/**`, `crates/control-plane/src/**`, `crates/host/src/**`, `crates/host/tests/**`, `crates/*/tests/**`（结构体字段同步适配） | 全后端模块演进、控制面校验/同步机制、跨进程集成测试与规则门禁验证 | `cargo test -p auriga-harness-driver --locked`、`cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --lib --locked`、`cargo test -p auriga-host --test driver_isolation_and_concurrency --test driver_model_permission_switch --test standard_acp_interop --test codex_app_server_interop --test workspace_dependency_rules --test harness_governance_rules --locked` |
| WP3 | 桌面前端接入与去特判（`FALLBACK_HARNESS_CAPABILITIES`、Mock 对齐、`ComposerDock` 图像前置拦阻、`DirectoryExternalSessions` 能力指示兼顾 `WKBN-029`、全非图标位置消除 `"codex"` 硬编码）+ 更新 `docs/architecture/{decisions.md, harness.md}` + 全仓三连检与本地集成提交（覆盖 `WKBN-048`–`WKBN-050`、`ACP-062` 文档红线） | WP1, WP2 | main | `clients/apps/desktop-workbench/src/**`, `clients/tests/**`, `docs/architecture/decisions.md`, `docs/architecture/harness.md`, `openspec/changes/harness-capabilities-session-options-498/tasks.md` | 前端能力消费与通用驱动展示组件、Vitest/Playwright 双内核用例、权威文档与干净受测集成 `commit SHA` | `npm --prefix clients run test:unit`、`npm --prefix clients run test:e2e`、`node testing/suites/verify-suite.mjs --change harness-capabilities-session-options-498`、`npm run check:spec`、`npm run check:web`、`npm run check:rust` 与 `git diff --check` |
| WP4 | 锁定单一集成 `commit SHA`，由独立 `tester` 实测出证、独立 `reviewer` 按绑定靶点执行 R1/R2 收敛交付检视，门禁全绿后在纯文档提交内按原子四步归档 | WP3 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/harness-capabilities-session-options-498/`（归档纯文档提交仅同步 `openspec/` 与 `testing/suites/`） | 独立门禁报告、`Verification Results` 摘要及归档更新后的长期规格与验收套件 | `node testing/suites/verify-suite.mjs`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 协议 DTO、TS 类型与 JSON Schema 为下游所有 Rust Crate 与前端代码真源基础 | `cargo test -p auriga-contract --all-targets --all-features --locked`、`npm --prefix clients run check:static` |
| 2 | WP2 | 在新协议基础上完成传输线程池、控制面校验/同步、驱动能力对齐与全部 Rust 测试适配 | `npm run check:rust` 前半段全量 Rust 单测与规则门禁 |
| 3 | WP3 | 接入桌面前端新边界与清理硬编码并补充双内核 E2E，同步权威文档并锁定唯一集成 `commit SHA` | `npm run check:spec`、`npm run check:web`、`npm run check:rust` |
| 4 | WP4 | 基于统一受测集成 `commit SHA` 完成独立测试与检视双门禁并纯文档归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change harness-capabilities-session-options-498` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物结构、全局用例 ID 唯一、四列 100% 映射、出站对照表与长期规格健康度，退出码 `0` |
| PV2 | `cargo test -p auriga-contract --all-targets --all-features --locked`（仓库根目录，不设导出变量） | 覆盖 `PROT-046`、`PROT-047`，确认旧版向后兼容、脱敏 `Debug`、46 闭合指令与 TS/JSON Schema 逐字零漂移 |
| PV3 | `cargo test -p auriga-harness-driver --locked`、`cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --test driver_isolation_and_concurrency --test driver_model_permission_switch --test standard_acp_interop --test codex_app_server_interop --test workspace_dependency_rules --test harness_governance_rules --locked` | 覆盖 `ACP-060`–`ACP-062` 与 `SESS-040`–`SESS-041` 全场景（常驻并发池、断连 `Disconnected`、ACP 部分成功同步、扩展选项强校验与零覆写、单向依赖与静态治理规则） |
| PV4 | `npm run check:web`、`npm run check:rust` 与 `git diff --check`（仓库根目录，Windows 隔离 `.target-wt`） | 验证桌面前端（`tsc`、`eslint-plugin-solid`、安全边界、Vitest、Vite 构建及 Chromium + WebKit 双内核全量 E2E）、全量 `fmt`/`clippy -D warnings`/全工作区 Rust 测试全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份产物与方案用例审阅） | 独立 `reviewer`（不继承起草/编码对话） | `[Lens-Harness]` `[Lens-Contract]` `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]`：核查增量规格、出站参数与线缆 JSON 对照表、6 项能力边界位、扩展选项物理限制与 Observed/Override 隔离、`SessionConfigApplyError` 部分成功状态回传、`auriga-proc-spawner` 4 线程常驻并发与 `connection_health` 实时探测、前端无 `"codex"` 特判、`ADR-0030` 与混合配置文件安全读取红线及 10 项测试断言完备性 | `verify-suite.mjs --change harness-capabilities-session-options-498` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | R1 -> R2 (clean-pass)：R1 关闭 `F-PRE-01`（`pre-code-fixed`）；R2 冷启动核验 `ts(type = "Record<string, string>", optional)` 与 `exactOptionalPropertyTypes: true`/`schemars`/Rust `BTreeMap` 三方契约一致（与同构 `Option<T>` 清晰区分 `null` 语义）、`connection.rs` `SessionCapabilities` 保持 `"session": {}` `load: false` 兼容、`StdioPipeRuntime::is_alive` 零提前 `wait()` 及 `CodexHarnessSessionHandle` 联合判定、`spawner.rs` 4 线程常驻池满足 `PR_SET_PDEATHSIG`、控制面/安全/前端不变量无新增有效高危项，予以放行 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 `reviewer`（不继承开发对话）与独立 `tester` | `[Lens-Harness]` `[Lens-Contract]` `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]`：核查受测 `commit SHA` `git diff`、工作区单向依赖与 Harness 静态护栏、`Observed vs Override` 零隐式覆写与部分成功广播真实性、`auriga-proc-spawner` 并发池保活与断连感知真实性、前端图片前置拦截与去特判双内核 E2E 证据真实性 | 独立 `tester` 必需用例全绿且审查两步收敛 `passed` | passed | R1 -> R2 (clean-pass)：锁定受测集成快照 `697321df34af7ee8bd510b6d52b33056560390ab`（基于 R1 首轮 `ced602a9` 修复收敛）。R1 独立 Tech/Sec（`R1-TS-01` `major`、`R1-TS-02` `minor`）与 Spec/QA（1 个 `blocker` + 2 个 `major` + 1 个 `minor`）全部有效问题已在 `697321df` 修复并经原 R1 审阅者复核 `closed`；全新 R2 冷启动收敛审达成 0 新增有效 `blocker`/`major`（`clean-pass`）；独立 `tester` 针对 `697321df` 实测全部 10 项核心用例与全仓三连检退出码 `0`（证据见 `testing/runs/harness-capabilities-session-options-498/verification-summary.md`），正式放行 |

## Main E2E

```yaml
mode: required
```

## Risks

- `[全仓契约请求结构新增字段引发数百处 Rust 测试字面量编译错误]` → 对 `session_options` / `turn_options` 采用 `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]` 并于 TS 映射为可选属性保护前端，对 Rust 全仓测试字面量使用精确批量同步并经 `cargo test --workspace --all-targets` 100% 编译器零遗漏兜底。
- `[前端不支持图像附件检测影响既有纯文本或外部会话切换 E2E 回归]` → 仅对图片扩展名与 `image/*` 触发拦截，放行非图片普通文本/文档附件；外部会话弹窗以非阻断式能力指示兼容既有 `WKBN-029` 切换观察降级测试；同步核验 Playwright 全部存量 E2E 零退化。
- `[Windows 下并跑大型 host 集成二进制触发锁冲突或资源峰值]` → 统一采用工作树独立 `.target-wt` 编译目录与 `CARGO_BUILD_JOBS=2`，避免影响用户系统运行进程或内存溢出。

## Handoff

- 分支：`issue498_implementation`；通过编码前门禁后依次落地 `WP1` -> `WP2` -> `WP3`，所有自测与全仓三连检全绿后勾选 `1.x`（保留 `2.1` 为 `- [ ]`）提交本地集成 `commit SHA` 并交接给独立 `tester` 与 `reviewer`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-PRE-01 | R1 / `[Lens-Contract]` | major | pre-code | `design.md` D2.1（L38–39）在 `SessionCreateParams`/`SessionConfigUpdateParams`/`SessionSummary` 新增 `session_options: BTreeMap<String, String>` 及在 `SessionPromptParams`/`ExternalSessionPromptParams` 新增 `turn_options: BTreeMap<String, String>` 时，同时指定 `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]` 与含 `null` 联合的 `ts(type = ..., optional)`（`Record<string, string>` 与 `null` 联合）。该组合会导致三方契约失配：① `ts-rs 12.0.1` 会导出可传入显式 `null` 的 TS 可选属性，但 Rust `BTreeMap<String, String>` 的 `#[serde(default)]` 仅在字段缺失时生效，收到显式 `"sessionOptions": null` / `"turnOptions": null` 时 `serde_json` 将直接反序列化报错；② `schemars` 对 `BTreeMap<String, String>` 导出 `"type": "object"`（拒绝 `null`），导致 `contract.ts` 与 `auriga-protocol.v1.schema.json` 同源产物语义冲突；③ 与仓内既有可省略非 `Option` 字段写法（如 `crates/contract/src/lib.rs` L2075 `cleanup_worktree: bool` 配 `ts(as = "Option<bool>", optional)` 导出为 `cleanupWorktree?: boolean`）不一致。修复要求（二选一）：①（推荐）去掉联合中的 `null`，改为 `#[cfg_attr(test, ts(type = "Record<string, string>", optional))]`，并在 `tests.md` `PROT-047` 增加传入 `null` 触发 `// @ts-expect-error` 的负向断言；② 若确需线缆容忍显式 `null`，则须同时为相关字段补齐将 `null` 解为空 `BTreeMap` 的 `serde(deserialize_with = ...)` 与对应 `schemars` 允许 `null` 注解，并在 `PROT-046` 增加显式 `null` 反序列化断言。 | pre-code-fixed | closed | R1 原审阅者增量复核关闭：`design.md` D2.1（L38–39）已按方案 A 去除 `null` 联合改为 `ts(type = "Record<string, string>", optional)` 与 `BTreeMap` 及 `schemars` 对齐，`tests.md` `PROT-047`（L30）已补充传入显式 `null` 的 `// @ts-expect-error` 负向断言；同步核验 `proposal.md` L51 / `design.md` D1 L29 的 `connection.rs` 路径修正及 D3.1 L51–52 零提前 `wait()` 约束无局部副作用 |
| R1-TS-01 | R1 / `[Lens-Security][Lens-Harness]` | major | ced602a9 | 冷态会话提交带 `turn_options` 的 `SessionPrompt` 时绕过语法前置校验且因 `option_descriptors` 为空而经 `refresh_cold_capabilities_if_needed` 盲目唤醒子进程并绑定原生会话（`crates/control-plane/src/domain/session_hub.rs` L1893–1909、L1947–1957） | 697321df | closed | 原 R1 Tech/Sec 审阅者与独立 R2 检视复核确认 `handle_prompt` 已改用前置 `validate_options_syntax_detailed` 及冷态仅无副作用刷新 `capabilities()`，并补全冷态零唤醒单元/跨进程负向用例 |
| R1-TS-02 | R1 / `[Lens-Frontend]` | minor | ced602a9 | 工作台非图标业务源码（`HarnessesTab.tsx:57/507`、`ForkSessionModal.tsx:108`、`InspectorPanel.tsx:403`、`session-modals-model.ts:368`）仍残留 `"codex"` 硬编码特判，且单元测试递归源码扫描覆盖不全 | 697321df | closed | 原 R1 Tech/Sec 审阅者核验已全部清除并改由通用驱动推导，且 `workbench-composer.test.ts` 已改为递归全量扫描 `clients/apps/desktop-workbench/src/` |
| R1-QA-01 | R1 / `[Lens-QA]` | blocker | ced602a9 | 缺失 `WKBN-050` 无 `"codex"` 自定义驱动全工作台 Playwright 双内核 E2E，且非图标 `"codex"` 源码扫描遗漏上述 4 处生产源码残留 | 697321df | closed | 原 R1 Spec/QA 审阅者复核 `desktop-workbench.spec.ts` 新增 `/?customDriversOnly=1` `WKBN-050` 双内核 E2E 与递归扫描零泄漏通过 |
| R1-QA-02 | R1 / `[Lens-QA]` | major | ced602a9 | `ACP-060` 4 线程拉起池并发消阻塞单测未构造槽位阻塞屏障且缺少 `StdinWriterQueue::is_closed()` 独立断言 | 697321df | closed | 原 R1 Spec/QA 审阅者复核 `spawner.rs` 2/4 阻塞门屏障/120ms 调用线程退出保活单测及 `router.rs` `is_closed()` 独立单测通过 |
| R1-QA-03 | R1 / `[Lens-QA]` | major | ced602a9 | `ACP-061` 缺 `image: false`/Codex/Probe 直调拒收与 ACP 直调部分成功断言；`SESS-041` 缺全失败空 `applied_patch` 对照与重启 `resume` 一致性检验 | 697321df | closed | 原 R1 Spec/QA 审阅者复核 `acp::backend`/`codex::daemon`/`probe_harness`/`driver_model_permission_switch`/`codex_app_server_interop`/`control-plane::tests` 补强断言及重跑通过 |
| R1-QA-04 | R1 / `[Lens-QA]` | minor | ced602a9 | `WKBN-048` 仅断言 3/7 项保守边界位、`ACP-062` `descriptor.rs` 未显式断言 `"pi"`/`"agy"` 且 `ADR-0030` 缺 `TurnProcess` 按需门禁明文 | 697321df | closed | 原 R1 Spec/QA 审阅者复核全 7 项边界位断言、`"pi"`/`"agy"` 显式断言及 `docs/architecture/decisions.md` L440 `ADR-0030` 第 4 条闭环 |

## Verification Results

- **受测集成快照**：`697321df34af7ee8bd510b6d52b33056560390ab`（分支 `issue498_implementation`，工作区受跟踪文件完全干净；测试环境：Windows PowerShell 5.1，`CARGO_TARGET_DIR = <repo>\.target-wt`，`CARGO_BUILD_JOBS = 2`，未设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA`）。
- **独立集成验收（`tester`）全仓检查（退出码均为 `0`）**：
  - `npm run check:spec`：`openspec validate --all --strict` **13 passed, 0 failed**；`openspec validate --archived --strict` **58 passed, 0 failed**；`verify-suite.mjs` **1 active change (10 cases), 0 deferred, 58 archived, 12 durable suites (313 cases, 258/258 scenarios mapped)**（日志：`testing/runs/harness-capabilities-session-options-498/spec-r2.log`）。
  - `npm run check:web`：`check:static`（3 组 `tsc` + `eslint .`）通过；`node --test` **12/12 pass**；`vitest run` **24 files / 180 tests passed**；`vite build` **212 modules (3.60s)**；`playwright test`（Chromium + WebKit 双内核）**94 passed (46.4s)**（日志：`testing/runs/harness-capabilities-session-options-498/web-r2.log`）。
  - `npm run check:rust`：包含 `build:web`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`（0 告警）、`--lib --bins`（**386 passed, 0 failed, 1 ignored**）、`--tests --test-threads=2`（含独立集成测试 **228 passed, 0 failed, 19 ignored**）与 `--doc`（**14 passed, 0 failed, 0 ignored**），去重总计 **628 passed, 0 failed, 20 ignored**（全部 20 项 `ignored` 均为原本带 `#[ignore]` 的物理 TPM 硬件探针、真实本机 CLI L6 探针与 Release 性能基线用例；本变更全部 L1–L5 用例零遗漏、零假阳性）（日志：`testing/runs/harness-capabilities-session-options-498/rust-full-r2.log`，汇总：`testing/runs/harness-capabilities-session-options-498/verification-summary.md`）。
- **核心验收用例闭环**：`PROT-046`、`PROT-047`、`ACP-060`、`ACP-061`、`ACP-062`、`SESS-040`、`SESS-041`、`WKBN-048`、`WKBN-049`、`WKBN-050` **10/10 PASS**。
- **独立代码检视（`reviewer`）**：R1（Spec/QA + Tech/Sec）全部有效问题在 `697321df` 关闭；全新 R2 冷启动收敛审达成 `R1 -> R2 (clean-pass) -> passed`。
- **归档纯文档复核**：原子四步归档合并完成后再次运行 `node testing/suites/verify-suite.mjs`、`npm run check:spec` 与 `git diff --check` 确认通过。
