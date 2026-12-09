# Plan

## Execution Model

- 执行：主执行者负责 `WP1`（`crates/contract` 协议增量、TS / JSON Schema 重新导出、`crates/control-plane` 幂等归类与 `LocalAdminToken` 占位路由、`crates/host` 零业务逻辑编译兼容补齐与 `clients/tests/contract-types.test.ts` 正负向类型断言）；`tests.md` 与 `WP2` 门禁由不继承编码对话的独立 `tester` 与独立 `reviewer` 执行。
- 隔离：当前工作区为独立 worktree 分支 `issue421_auriga`，严禁 `git push`、变基改写历史或修改 `.agents/`。
- 门禁：两道独立门禁——① 编码前门禁（`verify-suite.mjs --change contract-p3-c1-421` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Contract]` `[Lens-Security]` 审阅 6 份产物并标 `passed`）；② 集成交付门禁（绑定受测干净集成 `commit SHA` 由独立 `tester` 与独立 `reviewer` 并行验收与收敛检视）。

## Parallel Assessment

- `WP1` 修改集中于 `crates/contract` 真源及其跨端生成链路与工作区字面量补齐，需在同一 worktree 串行完成并运行全量检查后锁定干净 `commit SHA`；
- `WP2` 在 `WP1` 提交受测集成 `commit SHA` 后，由独立 `tester` 与独立 `reviewer` 只读并行执行验收与交付检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `crates/contract` 冻结 `TurnIdleWarningPayload`、`SessionSummary.idleWarning`、`harness_reload_env`、`HarnessIntegrationSource`、`HarnessCatalogEntry`、`HarnessConfigRemove` 及声明式配置扩展（45 变体）；同步生成 `contract.ts`、`auriga-protocol.v1.schema.json`、`schemas/protocol/v1/README.md` 与 `clients/tests/contract-types.test.ts`；在 `crates/control-plane` 落地幂等归类与 `LocalAdminToken` 占位权鉴单测并补齐 `crates/host` 字面量默认值（覆盖 `PROT-042`、`PROT-043`、`PROT-044`） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `clients/tests/contract-types.test.ts`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `schemas/protocol/v1/README.md`, `crates/control-plane/src/**`, `crates/host/src/**`, `crates/host/tests/**` | 协议真源、TS/Schema 生成产物、控制面占位鉴权与全工作区编译通过快照 | `cargo test -p auriga-contract --all-targets --all-features --locked`、`cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`npm run check:web`、`npm run check:rust` |
| WP2 | 针对锁定集成 `commit SHA` 执行独立 `tester` 验收与独立 `reviewer` 交付检视并达成门禁闭环 | WP1 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/contract-p3-c1-421/`（门禁通过后在纯文档提交回填 `plan.md`/`tasks.md` 并执行归档四步） | `plan.md` 门禁状态与 `## Verification Results` 摘要及归档后长期规格/套件同步 | `node testing/suites/verify-suite.mjs --change contract-p3-c1-421`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 统一完成协议契约、跨端生成与工作区编译兼容，形成单一受测 `commit SHA` | `npm run check:web && npm run check:rust` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA` 完成独立验收与交付审查后方可归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change contract-p3-c1-421` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物、全部长期套件、相对链接与映射覆盖率 100%，退出码 `0` |
| PV2 | `cargo test -p auriga-contract --all-targets --all-features --locked`（仓库根目录，未设更新环境变量） | 验证全部 Rust 契约往返、脱敏 `Debug`、旧版兼容、`v1` 样本、44 变体 Schema 与 `ts_bindings`/`json_schema` 零漂移 |
| PV3 | `npm run check:web`（仓库根目录，确认端口 `4173` 空闲） | TS 严格检查、ESLint、边界测试、Vitest、Vite 构建及双内核 E2E 全绿，且 `clients/apps/desktop-workbench` 零改动 |
| PV4 | `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`（仓库根目录） | `build:web`、`cargo fmt --check`、全工作区 `clippy -D warnings` 与全量库/二进制/集成/文档测试全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（产物与用例靶向审阅） | 独立 `reviewer`（不继承起草/编码对话） | `[Lens-Contract]` `[Lens-Security]`：核查 6 份产物与 Issue #421/#419 对齐、线格式 `serde`/`ts-rs` 可选语义、脱敏 `Debug` 边界、`LocalAdminToken` 准入与 `WP1` 写范围零冲突 | `verify-suite.mjs --change contract-p3-c1-421` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | R1 (`def46e15`) -> R2 (`9caba08c`, clean-pass)：`F-PRE-01`/`F-PRE-02` 已销单关闭，R2 0 blocker / 0 major |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：核查受测 `commit SHA` `git diff`、45 变体闭合与零漂移、脱敏 `Debug` 哨兵、控制面 `RemoteClient`/`RemoteNotifier` 越权拒绝及零业务调度改动边界 | 独立 `tester` 全量用例通过且审查收敛 `passed` | passed | 受测 commit `b6700f68b0a45cb9153cee4194f941c6edd90e5d`（后续已合入 `origin/main` `0d6b9618` 并对齐 `45` 变体与 `PROT-042..044` 复验）：独立 `tester` (`2636cafc`) 全量通过，独立 `reviewer` (`69220a9a`) R1 零高危直通（0 blocker / 0 major / 1 non-blocking minor） |

## Main E2E

```yaml
mode: not-applicable
reason: isolated-internal-module
basis: "本单（#421 / P3-C1）属于 Wave 1 纯协议契约冻结变更，边界红线禁止修改桌面工作台 UI 与宿主/控制面业务调度逻辑，控制面新指令仅做 Ephemeral 幂等归类、LocalAdminToken 权限门禁与 CapabilityUnsupported 占位路由，端到端交互闭环归属 Wave 2/3（#424、#425、#427、#428、#429）。"
alternative_checks:
  - cargo test -p auriga-contract --all-targets --all-features --locked
  - cargo test -p auriga-control-plane --locked
  - cargo test -p auriga-host --test workspace_dependency_rules --locked
  - npm run check:web
  - npm run check:rust
```

## Risks

- [`ts-rs` 12.0.1 对 `removable: bool` 需显式标注 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]` 方可编译通过并保持前端零修改兼容] → 在 `crates/contract/src/lib.rs` 中参照 `cleanup_worktree: bool` 同时标注 `#[serde(default, skip_serializing_if = "is_false")]` 与 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]`，并通过 `npm run check:web` 实测验证桌面工作台零修改通过。
- [Windows 并发链接 `auriga-host` 多集成测试二进制可能触发虚拟内存上限 `os error 1455`] → 运行 `npm run check:rust` 时统一设置 `$env:CARGO_BUILD_JOBS="2"`。
- [并行工作树占用 `127.0.0.1:4173` 端口可能影响 `npm run check:web` Playwright 检验] → 执行 `npm run check:web` 前确认 `4173` 端口空闲。

## Handoff

- 分支：`issue421_auriga`；待完成编码前门禁后推进 `WP1` 并提交受测集成 `commit SHA`，随后交由不继承编码对话的独立 `tester` 与 `reviewer` 完成 `WP2` 并按原子四步归档。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-PRE-01 | Pre-Code R1 (`def46e15`) | blocker | pre-code | `ts-rs` 12.0.1 裸 `#[ts(optional)]` 不支持非 `Option` 的 `bool`，`removable: bool` 须改为 `#[cfg_attr(test, ts(as = "Option<bool>", optional))]` | pre-code 文档修正 | closed | R1 (`def46e15`) 核验已修正 `proposal.md` / `design.md` / `plan.md`，待 R2 收敛审 |
| F-PRE-02 | Pre-Code R1 (`def46e15`) | minor | pre-code | `design.md` 须显式补充 `SessionSummary::fmt` 追加 `idle_warning` 与 `harness_config_list` 对 `available_catalog.detected_program` 远程脱敏及 `README.md` 25 个开放枚举核对 | pre-code 文档修正 | closed | R1 (`def46e15`) 核验已吸收，待 R2 收敛审 |
| F-INT-01 | Delivery R1 (`69220a9a`) | minor | `b6700f68b0a45cb9153cee4194f941c6edd90e5d` | `crates/control-plane/src/tests.rs` 覆盖了 `harness_reload_env` `None` 与空白入参但未单列 `Some("codex")` 调用 | 无代码改动（保留受测 SHA） | closed (by-design) | 审阅者 (`69220a9a`) 确认 `harness_reload_env` 占位仅校验空白，`Some("codex")` 与 `None` 分支完全等价且由 `crates/contract` 覆盖线格式 |

## Verification Results

- 受测集成快照：`b6700f68b0a45cb9153cee4194f941c6edd90e5d`（前置基线 `37ce4146`，独立 `tester` `2636cafc` 与独立 `reviewer` `69220a9a` 均在未设置 `AURIGA_UPDATE_TS_BINDINGS` / `AURIGA_UPDATE_JSON_SCHEMA` 下验收通过；原始日志存放在 `testing/runs/contract-p3-c1-421/`）：
  - `node testing/suites/verify-suite.mjs --change contract-p3-c1-421` & `npm run check:spec`：通过，293 cases、241/241 scenarios mapped（`01-spec.log`）
  - `PROT-042` / `PROT-043` / `PROT-044`（`cargo test -p auriga-contract --all-targets --all-features --locked`）：33/33 通过，`ts_bindings` 与 `json_schema`（45 变体）逐字零漂移（`02-contract.log`）
  - 控制面鉴权与幂等（`cargo test -p auriga-control-plane --locked`）：92 unit + 14 doctests 全绿（`03-control-plane.log`）
  - 依赖门禁（`cargo test -p auriga-host --test workspace_dependency_rules --locked`）：8/8 通过，`crates/contract/Cargo.toml` 零新增运行时依赖（`04-deps.log`）
  - 前端与跨端类型检查（`npm --prefix clients run check:static`、`test:unit`、`build`、`test:e2e -- --workers=4`）：TS 严格检查、ESLint、10/10 边界测试、23 文件 148/148 Vitest 单测、Vite 构建及 Playwright Chromium+WebKit 双内核 62/62 E2E 全绿，`clients/apps/desktop-workbench` 零改动（`05-web.log`）
  - 全工作区格式与静态检查（`cargo fmt --all --check` & `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`）：零警告通过（`06-rust-clippy-fmt.log`）；且开发交接前同 SHA `b6700f68` 已完整运行 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 退出码 `0`
