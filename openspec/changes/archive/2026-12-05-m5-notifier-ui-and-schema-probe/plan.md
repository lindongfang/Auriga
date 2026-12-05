# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包合并顺序在独立 worktree（`d:\Project\Auriga\.worktrees\m5-notifier-ui-and-schema-probe`，分支 `feat/m5-notifier-ui-and-schema-probe`）实施开发与自测；集成阶段锁定本地功能分支干净 Git `commit SHA`，交不继承开发对话的独立 `tester` 与独立双视角 `reviewer` 并行验收与检视。
- 隔离：编码前 `tests.md` 起草、编码前门禁与集成交付门禁的 `tester`/`reviewer` 均使用不继承开发对话的独立子会话；Rust 构建与测试统一设置 `$env:CARGO_TARGET_DIR = "d:\Project\Auriga\.target-wt\m5-notifier-ui-and-schema-probe"`，严禁触碰主工作区 `d:\Project\Auriga` 与其他未关联 worktree。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m5-notifier-ui-and-schema-probe` 与 `npm run check:spec` 通过后，独立双视角 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份规划产物并在达成收敛放行判据后于 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测集成 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视并完成受控两步收敛）。

## Parallel Assessment

- `WP2`（`crates/control-plane/src/`, `crates/host/src/{bin/auri.rs,lib.rs,logging.rs,runtime.rs,probe_harness.rs}`）与 `WP3`（`clients/apps/desktop-workbench/`, `clients/tests/`）在写范围上互不重叠（`WP1` 仅新增测试期 Schema 注解不改变线协议字段；`WP3` 复用 M5-1 已导出的 `contract.ts` 字段），可在本地规划顺序下快速先后合入；为保持增量验证与依赖门禁清晰，按 `WP1 -> WP2 -> WP3 -> WP4 -> WP5` 顺序逐包集成重验。
- `WP4` 依赖 `WP1`~`WP3`，新增无头 CLI 与三方同连总验收测试 `crates/host/tests/m5_probe_and_cross_client_e2e.rs`（`DAEM-028`、`DAEM-029`），顺延登记 `ADR-0025` 并同步 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md`（收官 Milestone 5）与 `README.md`，跑通全仓 `npm run check`、`npm run build:rust` 与 `cargo deny --locked check -s`。
- `WP5` 锁定受测集成 `commit SHA`，完成独立 `tester` + 独立双视角 `reviewer` 集成交付门禁及纯文档原子四步归档。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在根 `Cargo.toml`/`Cargo.lock`/`deny.toml` 准入 `schemars = "1.2.3"`（仅挂载于 `crates/contract/Cargo.toml` `[dev-dependencies]`，`default-features = false, features = ["derive", "std"]`）；在 `crates/contract/src/lib.rs` 为全部公开协议类型挂载 `#[cfg_attr(test, derive(schemars::JsonSchema))]`，生成版本化单一真源 Schema `schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 `schemas/protocol/v1/README.md`，实现逐字零漂移门禁与 `v1/wire_samples.json` 结构覆盖检验（`PROT-024`、`SC1`、`SC6`） | none | coder | `Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/contract/`, `schemas/protocol/v1/` | 版本化 JSON Schema 资产与多语言对接文档、逐字零漂移测试通过且零运行时依赖与供应链违规 | `cargo test -p auriga-contract --locked`、`cargo deny --locked check -s` 与 `PV2` |
| WP2 | 吸收 M5-1 R1 留存 Minor 加固（`crates/control-plane/src/domain/session_hub.rs` 排队派发失败同步 `queued_prompts.clear()` 与 `transition_session_failed` 及单测；`crates/control-plane/src/ports/control_store.rs` `PushTargetRecord` 自定义脱敏 `Debug`）；在 `crates/host/src/probe_harness.rs`、`logging.rs`（`RotatingLogWriter::close_and_disable`）、`runtime.rs`（`HeadlessHostConfig` 手动 `Debug` 与空 `LoginEnvProvider`）与 `bin/auri.rs` 落地进程内确定性 `ProbeHarnessPort` 与隔离 `auri probe`（回环默认拒斥、自建临时目录清理、脱敏就绪 JSON、含 `560` 帧超回放环 `[PROBE_LAG]` 在内的 5 类剧本与五步停机回收）（`DAEM-028`、`SC2`、`SC5`） | WP1 | coder | `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/ports/control_store.rs`, `crates/control-plane/src/{m4_trust_tests,tests}.rs`, `crates/host/src/{bin/auri.rs,lib.rs,logging.rs,runtime.rs,probe_harness.rs}` | M5-1 两项加固与单测通过、`auri probe` 安全边界/日志句柄释放与确定性探针后端可编译运行 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib --bins --locked` |
| WP3 | 在 `clients/apps/desktop-workbench/src/workbench/pairing-helpers.ts`、`HostOpsPanel.tsx`（及按需 `styles/tokens.css`）补齐 `RemoteNotifier` 2A 待审角色徽标/只读受限作用域提示与分段公钥指纹确认审批、已配对 `notifier` `boundPushTargetCount` 与 `client` 推送绑定脱敏摘要、角色分布统计与按角色分级确认撤销（零泄露原始 HPKE 公钥与 `pt_*`、`remote_client`/`remote_notifier` 彻底隐藏），并在 `clients/tests/` 补齐 Vitest 单测与 `WKBN-017` Playwright 双内核用例（`WKBN-017`、`SC3`） | WP1 | coder | `clients/apps/desktop-workbench/src/`, `clients/tests/` | 桌面 `RemoteNotifier` 治理 UI 落地、Vitest 单测及 Playwright `chromium` + `webkit` 含 `390×600` 窄视口全绿 | `npm run check:web` |
| WP4 | 新增 `crates/host/tests/m5_probe_and_cross_client_e2e.rs`（`DAEM-028`、`DAEM-029`：真实 `auri probe` CLI 隔离与 5 剧本停机回收、`LocalOwner` + `RemoteClient` + `RemoteNotifier` 三方免顶号排队、并发抢批 `alert -> silent`、真实 HPKE 解密验真、`[PROBE_LAG]` 恢复、`[PROBE_FAIL]` `alert`、撤销踢出及全目录日志脱敏扫描）；登记 `ADR-0025` 并同步 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md` 与 `README.md`；执行全仓端到端与静态构建检查（`DAEM-028`、`DAEM-029`、`SC1`~`SC6`） | WP2, WP3 | coder | `crates/host/tests/m5_probe_and_cross_client_e2e.rs`, `docs/`, `README.md` | 三方跨端总验收全绿、Milestone 5 文档收官与全仓检查通过 | `cargo test -p auriga-host --test m5_probe_and_cross_client_e2e --locked`、`npm run check`、`npm run build:rust` 与 `cargo deny --locked check -s` |
| WP5 | 锁定本地功能分支干净集成 `commit SHA`，由独立 `tester` 与独立双视角 `reviewer` 并行完成验收与靶向检视，实现问题零留存闭环并回填 `plan.md` 与纯文档原子四步归档（`PROT-024`、`DAEM-028`、`DAEM-029`、`WKBN-017`） | WP4 | tester & reviewer | `openspec/changes/m5-notifier-ui-and-schema-probe/{plan,tasks}.md` | 绑定单一 `commit SHA` 的验收/审阅证据与纯文档归档提交 | `npm run check:spec`、`npm run check` 与 `PV1`~`PV5` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先锁定 `schemars` dev-only 依赖边界与 `auriga-contract` 单真源 JSON Schema 导出及漂移门禁 | `cargo test -p auriga-contract --locked`、`cargo deny --locked check -s` 与 `PV2` |
| 2 | WP2 | 合入 M5-1 两项加固与进程内 `ProbeHarnessPort` + `auri probe` 隔离 CLI 子命令 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib --bins --locked` |
| 3 | WP3 | 基于已导出稳定的 M5-1 前端契约落地桌面 `RemoteNotifier` 审批与绑定治理 UI 及双内核单测/E2E | `npm run check:web` |
| 4 | WP4 | 汇聚三方跨端全链路端到端集成测试、`ADR-0025` 与里程碑收官文档同步并执行全仓全量构建检查 | `cargo test -p auriga-host --test m5_probe_and_cross_client_e2e --locked`、`npm run check`、`npm run build:rust` 与 `cargo deny --locked check -s` |
| 5 | WP5 | 锁定受测集成 `commit SHA` 执行独立交付门禁与原子四步纯文档归档 | `npm run check:spec`、`npm run check` 与 `PV1`~`PV5` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change m5-notifier-ui-and-schema-probe` 与 `npm run check:spec`（worktree 根目录） | OpenSpec 6 产物结构、四列映射 100% 覆盖、相对链接、`WP ↔ tasks` 双向绑定与全局用例 ID 唯一性 0 错误通过 |
| PV2 | `cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked`、`cargo tree --workspace --duplicates --locked` 与 `cargo deny --locked check -s`（worktree 根目录，独立 `CARGO_TARGET_DIR`） | `auriga-contract` 零新增生产运行时依赖、`auriga-remote-gateway` 传递闭包仅含 `auriga-contract`、`cargo-deny` 0 错误 |
| PV3 | `cargo test -p auriga-contract --locked`（未设 `AURIGA_UPDATE_JSON_SCHEMA`）（worktree 根目录） | `PROT-024` 覆盖：实时渲染 JSON Schema 与 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字一致，覆盖全部 34 条指令与核心结构并与 `v1/wire_samples.json` 兼容，`ts_bindings` 同步零漂移 |
| PV4 | `npm run check:web`（worktree 根目录） | `WKBN-017` 覆盖：`tsc`、`eslint-plugin-solid`、边界测试、Vitest `pairing-helpers` 单测、`vite build` 与 Playwright `chromium` + `webkit` 标准及 `390×600` 窄视口全部通过，无原生 `<select>` 与 DOM 密钥泄漏 |
| PV5 | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test m5_probe_and_cross_client_e2e --locked`、`npm run check` 与 `npm run build:rust`（worktree 根目录） | `DAEM-028`、`DAEM-029` 覆盖：排队失败联动关注状态与 `PushTargetRecord` 脱敏 `Debug` 通过、`auri probe` 安全隔离与 5 剧本停机回收通过、三方同连免顶号/抢批 `alert -> silent`/真实 HPKE 解密/`StreamLagged`/日志零泄漏及全工作区测试全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 R1（Tech/Sec `e43b6366` + Spec/QA `aeb78385`）+ 独立 R2 冷启动（`5a763068`） | `[Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Frontend]` `schemars` dev-only 隔离与 `deny.toml` 多版本风险、JSON Schema 与 `v1` 线格式保真、`auri probe` 回环默认防暴露及 `ADR-0004` 边界、`ProbeHarnessPort` `StreamLagged` 真实溢流与停机临时目录/锁回收、`HostOpsPanel` `notifier` 权限裁剪/脱敏与窄视口防溢出、`tests.md` 边界与防假阳性 | `verify-suite.mjs --change m5-notifier-ui-and-schema-probe` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 检出 2 `blocker`、`4 major`、`6 minor`（`R1-TS-*`/`R1-SQ-*`）全部修毕并经原 R1 核验 `closed`；独立 R2 冷启动（`5a763068`）逐项对照源码核验签发 `0 findings / PASS` 放行 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（Tech/Sec `28d412ba` + Spec/QA `74e00b4b`） | `[Lens-Contract] [Lens-Security] [Lens-Platform] [Lens-Frontend]` 受测 `commit SHA` 全量 `git diff`、依赖闭包与 Schema 逐字零漂移实证、`auri probe` 隔离停机清理与三方同连抢批并发安全、`HostOpsPanel` 双内核全交互实测及 `Verification Results` 证据真实性 | 全部有效高危问题达成受控两步收敛闭环 | passed | 绑定 `TESTED_SHA = 584b552a6b5a3ae023093a475bb47cc593a7577e`：首轮（`e0af6309`）检出 3 `major` / 4 `minor` 全部于 `584b552a` 修毕，原双视角复审全绿签发 `0 Blocking / 0 Major / 0 Minor / PASS` |

## Main E2E

```yaml
mode: required
```

- **真实入口**：在独立 worktree 中经真实编译的 `auri` CLI（`auri probe`）与真实装配的 `HeadlessHost`（`ProbeHarnessPort` + `SqliteControlStore` v5 + `TranscriptStore` + `TrustGate` + Direct TLS 1.3 `RemoteGateway`）驱动 `crates/host/tests/m5_probe_and_cross_client_e2e.rs`（验证回环防护、隔离启动、5 类剧本与停机目录回收，以及 `LocalOwner` + `RemoteClient` + `RemoteNotifier` 三方同连免顶号、主子并发抢批 `alert -> silent` 与真实 HPKE 私钥解密、`StreamLagged` 恢复与全目录日志脱敏扫描）；并在桌面工作台运行 Playwright `chromium` + `webkit` 双内核（含 `390×600` 窄视口）验收 `WKBN-017`。
- **数据隔离与清理**：全部端到端测试均使用隔离临时 `--data-dir`、`--log-dir`、关闭硬件密钥偏好（`keyvault_prefer_hardware = false`）与回环随机端口，结束时严格执行五步停机与临时目录彻底清理，绝不触碰用户默认数据或真实密钥库。

## Risks

- **`schemars` 1.2.3 开发期依赖与 `deny.toml` 多版本门禁冲突**：默认特性已锁定最小集 `["derive", "std"]`；如实测 `schemars_derive` 触发除既有 `syn@2` 外的传递多版本冲突，须在 WP1 评估精确审计或替换版本，不放宽生产依赖或许可证策略。
- **`auri probe` 进程退出或 Windows 文件句柄占用残留临时目录或 `host.lock`**：在 `crates/host/src/logging.rs` 增加 `RotatingLogWriter::close_and_disable()`，停机五步完成后立即刷盘并释放文件句柄再由 `ProbeTempDirGuard` 删除临时目录；Windows 验证 `host_shutdown` + `auri stop` 优雅回收，Unix CI 叠加 `SIGTERM` 信号回收。
- **worktree 中缺少被 `.gitignore` 忽略的 `node_modules`**：若跑前端与双内核测试前需安装依赖，按仓库既有 `npm ci` / `npm --prefix clients ci` 在隔离目录就位且严禁提交被忽略文件。

## Handoff

- **目标 worktree 与分支**：`d:\Project\Auriga\.worktrees\m5-notifier-ui-and-schema-probe`（分支 `feat/m5-notifier-ui-and-schema-probe`，基于 `origin/main` `2f2fef94`）。
- **独立 Cargo Target**：`$env:CARGO_TARGET_DIR = "d:\Project\Auriga\.target-wt\m5-notifier-ui-and-schema-probe"`。
- **交接要求**：`WP1`~`WP4` 编码前必须先使 `## Code Review` 编码前门禁标为 `passed`；开发提交干净集成 `commit SHA`（勾选 `1.1`~`4.1` 并保持 `5.1 WP5` 为 `- [ ]`）后交由独立 `tester` 与独立双视角 `reviewer` 并行完成交付门禁，确认零阻塞后以纯文档原子四步完成归档。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-TS-01 | R1 Tech/Sec (`e43b6366`) | blocker | pre-code | `RotatingLogWriter` 永久持有 `auriga.log` 文件句柄无关闭接口，Windows 下 `ProbeTempDirGuard::remove_dir_all` 将因句柄占用失败 | pre-code | closed | 已在 `design.md` §2 与 `plan.md`/`tasks.md` (`WP2`) 补齐 `logging.rs` `close_and_disable()` 与停机释放顺序；原 R1 Tech/Sec `e43b6366` 核验确认关闭 |
| R1-TS-02 | R1 Tech/Sec (`e43b6366`) | major | pre-code | `TimelineGeneration` 手写字符串序列化，直接派生 `JsonSchema` 会失真为对象而非 `"tg1_<16hex>_<16hex>"` 字符串 | pre-code | closed | 已在 `design.md` §1 明确手写 `JsonSchema`（`string` + 正则模式）；原 R1 Tech/Sec `e43b6366` 核验确认关闭 |
| R1-TS-03 | R1 Tech/Sec (`e43b6366`) | major | pre-code | 21 个 `#[serde(other)]` 枚举默认封闭 `enum` 将拒收 `wire_samples.json` 中 `future_*` 样本，且需在 `PROT-024` 补充正负向结构化 Schema 校验 | pre-code | closed | 已在 `design.md` §1 明确开放 `anyOf` 兼容导出并在 `tests.md` `PROT-024` 补结构校验与负向拒收断言；原 R1 Tech/Sec `e43b6366` 核验确认关闭 |
| R1-TS-MIN-01 | R1 Tech/Sec (`e43b6366`) | minor | pre-code | `design.md` 将 `CommandPayload` 标签内容键误写为 `data`（应为 `payload`） | pre-code | closed | 已修正 `design.md` §1 描述；原 R1 Tech/Sec `e43b6366` 核验确认关闭 |
| R1-TS-MIN-02 | R1 Tech/Sec (`e43b6366`) | minor | pre-code | `HeadlessHostConfig` 需手动 `fmt::Debug` 且 `auri probe` 应注入空 `LoginEnvProvider` 确保无登录 Shell 子进程 | pre-code | closed | 已补充于 `design.md` §2 与 `plan.md`/`tasks.md`；原 R1 Tech/Sec `e43b6366` 核验确认关闭 |
| R1-TS-MIN-03 | R1 Tech/Sec (`e43b6366`) | minor | pre-code | `session_hub.rs` 排队出队失败分支建议同步清空剩余 `queued_prompts` 保持状态机一致 | pre-code | closed | 已纳入 `design.md` §4 与 `tasks.md` `2.1 WP2`；原 R1 Tech/Sec `e43b6366` 核验确认关闭 |
| R1-SQ-01 | R1 Spec/QA (`aeb78385`) | blocker | pre-code | `[PROBE_LAG]` 推 320 帧无法触发 `session_hub` 256 通道报错或突破 512 帧回放环（320 < 512 且未超 coalescer 4 MiB），必测失败 | pre-code | closed | 已按方案 A 改为推送 `560` 帧滚出 512 回放环并携带过期游标重续触发 `StreamLagged`；原 R1 Spec/QA `aeb78385` 核验确认关闭 |
| R1-SQ-02 | R1 Spec/QA (`aeb78385`) | major | pre-code | `crates/host/src/logging.rs` 需纳入 `WP2` Write Scope 以关闭 `RotatingLogWriter` 文件句柄 | pre-code | closed | 已纳入 `plan.md` `WP2` Write Scope 与 `tasks.md` `2.2 WP2`；原 R1 Spec/QA `aeb78385` 核验确认关闭 |
| R1-SQ-03 | R1 Spec/QA (`aeb78385`) | major | pre-code | Windows 下 `Child::kill()` 为强杀而非优雅中断信号，且 `auri.rs` 未监听 `ctrl_break` | pre-code | closed | 已在 `design.md` §2 与 `tests.md` `DAEM-028` 明确跨平台验收分工（Windows `host_shutdown`+`auri stop`，Unix `SIGTERM`）；原 R1 Spec/QA `aeb78385` 核验确认关闭 |
| R1-SQ-MIN-01 | R1 Spec/QA (`aeb78385`) | minor | pre-code | `HeadlessHostConfig` 需手动实现 `fmt::Debug` | pre-code | closed | 同 `R1-TS-MIN-02`；原 R1 Spec/QA `aeb78385` 核验确认关闭 |
| R1-SQ-MIN-02 | R1 Spec/QA (`aeb78385`) | minor | pre-code | `TimelineGeneration` 自定义 `string` Schema 与开放枚举样本校验对齐 | pre-code | closed | 同 `R1-TS-02`/`R1-TS-03`；原 R1 Spec/QA `aeb78385` 核验确认关闭 |
| R1-SQ-MIN-03 | R1 Spec/QA (`aeb78385`) | minor | pre-code | 澄清 `specs/host-daemon/spec.md` 排队失败位置、`DAEM-029` `tokio::join!` 并发抢批断言与 `WKBN-017` `mock-transport.ts` 脏数据防泄露钩子 | pre-code | closed | 已修改 `specs/host-daemon/spec.md` 并同步更新 `tests.md`；原 R1 Spec/QA `aeb78385` 核验确认关闭 |

## Verification Results

- **受测集成提交**：`584b552a6b5a3ae023093a475bb47cc593a7577e`（分支 `feat/m5-notifier-ui-and-schema-probe`，独立 `tester` `37186e87` + 独立双视角 `reviewer` `74e00b4b`/`28d412ba` 并行复验签发 `PASS`，运行日志归档于 `.gitignore` 忽略目录 `testing/runs/m5-notifier-ui-and-schema-probe/delivery-verification.md`）：
  - `PROT-024`（**`passed`**）：`cargo test -p auriga-contract --locked` `25 passed`（未设 `AURIGA_UPDATE_JSON_SCHEMA`，逐字零漂移、`ts_bindings` 同步、`v1/wire_samples.json` 与 `#/$defs/CommandPayload` 负向拒收均通过）；`workspace_dependency_rules` 含/不含 `desktop-shell` 均 `8 passed`；`cargo deny --locked check -s` 0 错误（`auriga-contract` `[dependencies]` 保持零新增）。
  - `DAEM-028`（**`passed`**）：`cargo test -p auriga-host --lib --bins --locked`（lib `31 passed` + `auri` `5 passed`）、`cargo test -p auriga-host --test m5_probe_and_cross_client_e2e --locked`（`2 passed`）通过，验证非回环默认拒斥、空 `LoginEnvProvider`/关闭硬件开关脱敏就绪 JSON、5 类确定性剧本、`Cancelled` 回执 `committed=true`、`[PROBE_LAG]` `560` 帧滚出与 `persistedWatermarkSeq` 补齐续流，以及 Windows `host_shutdown`/`auri stop` + `RotatingLogWriter::close_and_disable` 后端口/`host.lock`/临时目录归零。
  - `DAEM-029`（**`passed`**）：`cargo test -p auriga-control-plane --locked`（`55 passed` + `13 compile-fail` + `1 doctest`）与 `m5_probe_and_cross_client_e2e` 验证 `PushTargetRecord` `Debug` 脱敏、排队派发失败清空余量及关联关注状态，三方同连免顶号串行排队、并发抢批精准 1 成功 + 1 `InvalidRequest` 且真实 HPKE 私钥解密 `alert -> silent`、撤销 `Goodbye(DeviceRevoked)` 级联清理，及全目录轮转日志与 `stderr` 零敏感泄露；全量 `cargo clippy --workspace --all-targets (--all-features) --locked -- -D warnings` 与 `cargo build --workspace --locked` 均以退出码 `0` 通过。
  - `WKBN-017`（**`passed`**）：`npm run check:web` 退出码 `0`（`check:static` 边界与安全扫描 `10/10`、`eslint-plugin-solid` 0 违规、Vitest `11` 文件 `45/45` 通过、`vite build` 成功、Playwright `chromium` + `webkit` 含 `1280×800` 与 `390×600` 窄视口全 `30/30` 通过，无原生 `<select>`、无 `innerHTML` 与零 `console.error`/`pageerror`）。
- **未执行项与已知限制**：当前 Windows 宿主环境未实测 `#[cfg(unix)] daem_028_unix_sigterm_graceful_cleanup`（已由双视角完成源码审阅，实际执行交由 Unix CI 矩阵），亦未在交互式真机 TTY `Ctrl+C` 与非本机物理平台（macOS/Linux 真机桌面外观与物理 TPM 2.0 `#[ignore]` 用例）下运行，如实记为本机环境边界 `not-run`。
- **问题关闭依据**：首轮独立审阅于 `e0af6309` 检出 `A-MAJ-01`（Schema 负向断言线键与 `CommandPayload` 校验）与 Tech/Sec 2 项 Major（`probe_harness.rs` `Cancelled` 回执 `commit=false` 与并发 `TurnFinished` 重复竞态）及 4 项 Minor，全部在 `584b552a` 修复并通过独立 `tester`（`37186e87`）与原双视角 `reviewer`（`74e00b4b` / `28d412ba`）复验关闭，最终三方均签发 `PASS`。
