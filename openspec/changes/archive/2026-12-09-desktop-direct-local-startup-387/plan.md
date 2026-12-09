# Plan

## Execution Model

- 执行：主执行者统筹；`coder` 在独立于本规划/用例起草会话的新会话中按 `WP1 -> WP2` 顺序实施并完成子包与全量验证，锁定干净的本地功能分支集成 `commit SHA` 后停手交接；随后由不继承开发对话的独立 `tester` 与独立 `reviewer` 对同一 `commit SHA` 并行执行集成交付门禁。
- 隔离：编码前由不继承规划细节的独立 `reviewer` 审阅 6 份规划产物；实施阶段 `WP1`（Rust 桌面壳）与 `WP2`（前端工作台与文档）虽写范围完全正交，但考虑到前后端契约联动及本地单工作区构建，按先 `WP1` 后 `WP2` 串行落盘再统一联调，无需额外工作树。
- 门禁：设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change desktop-direct-local-startup-387` 与 `npm run check:spec` 通过，且独立 `reviewer` 按绑定 `[Lens-*]` 审阅 6 份产物并标为 `passed`）；② 集成交付门禁（绑定受测集成 `commit SHA`，由独立 `tester` 与独立 `reviewer` 并行验收/检视并达成收敛闭环）。

## Parallel Assessment

- `WP1`（`crates/host/` Rust 桌面壳、配置、槽位、连接池与 Rust 集成测试）与 `WP2`（`clients/apps/desktop-workbench/`、`clients/tests/` 及 `docs/`、`README.md`）文件写范围完全正交，但为确保 `auri-desktop` 编译时自动对齐并嵌入最新桌面前端构建产物（`clients/apps/desktop-workbench/dist/web`）以及 `m3_desktop_shell`/`m4_desktop_multinode_and_remote_mode` 端到端冒烟验证完整一致，实施阶段按 `WP1` → `WP2` 顺序推进，最终一起完成全量 Rust + Web 检查并锁定单一干净集成 `commit SHA`。
- `WP3`（独立集成交付门禁）须待 `WP1` 与 `WP2` 全部开发任务勾选 `- [x]` 并提交受测 `commit SHA` 后启动，由独立 `tester` 与独立 `reviewer` 并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 移除 Rust 桌面壳启动模式状态机、`--mode` CLI、`OptionalLocalClientSlot` 及模式选择/切回 IPC 命令，改为冷启动恒定直启本机宿主并静默兼容旧版 `desktop_client.json`，同步收紧最小白名单与防回流校验（覆盖 `DESK-004`、`DESK-010`、`DESK-012`、`DESK-014`） | none | coder | `crates/host/build.rs`, `crates/host/capabilities/main.json`, `crates/host/src/bin/auri_desktop.rs`, `crates/host/src/desktop/attached_pipe.rs`, `crates/host/src/desktop/blob_protocol.rs`, `crates/host/src/desktop/client_config.rs`, `crates/host/src/desktop/remote_pool.rs`, `crates/host/src/desktop/security.rs`, `crates/host/tests/m3_desktop_shell.rs`, `crates/host/tests/m4_desktop_multinode_and_remote_mode.rs`, `crates/host/tests/i01_workbench_full_stack_e2e.rs` | 移除 `DesktopStartupMode`、`PersistedStartupMode`、`CliStartupModeOverride`、`OptionalLocalClientSlot`、`persist_startup_mode`、`desktop_select_startup_mode`、`desktop_enable_local_host`；升级 `DesktopClientSlot` 与 `RemoteNodePool`/`handle_multinode_blob_request` 接收 `Option` 槽位；补充旧配置静默忽略 `startupMode`、`--mode` 返回退出码 `2` 及白名单防回流测试 | `$env:CARGO_BUILD_JOBS="2"; cargo test -p auriga-host --features desktop-shell --locked; cargo build -p auriga-host --bin auri --locked; cargo build -p auriga-host --features desktop-shell --bin auri-desktop --locked` |
| WP2 | 物理删除前端 `StartupModeDialog.tsx` 与废弃模式样式，清理 `startupMode` / `remote_only` / `pending_mode_choice` 全链路状态与测试桩，保留多节点与零历史会话远程节点能力，并同步 `ADR-0027` 与架构/QA 文档（覆盖 `WKBN-011`、`WKBN-020`、`WKBN-032`、`WKBN-038`、`WKBN-039`、`WKBN-041`） | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/StartupModeDialog.tsx`, `clients/apps/desktop-workbench/src/styles/tokens.css`, `clients/apps/desktop-workbench/src/workbench/platform-port.ts`, `clients/apps/desktop-workbench/src/workbench/workbench-store.ts`, `clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx`, `clients/apps/desktop-workbench/src/workbench/layout/WorkbenchShell.tsx`, `clients/apps/desktop-workbench/src/workbench/layout/index.ts`, `clients/apps/desktop-workbench/src/workbench/layout/WorkbenchShellPreview.tsx`, `clients/apps/desktop-workbench/src/workbench/settings/EnvironmentsTab.tsx`, `clients/apps/desktop-workbench/src/workbench/settings/SettingsModal.tsx`, `clients/apps/desktop-workbench/src/workbench/settings/SettingsCenterPreview.tsx`, `clients/apps/desktop-workbench/src/workbench/settings/settings-helpers.ts`, `clients/apps/desktop-workbench/src/workbench/composer/composer-model.ts`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/apps/desktop-workbench/src/workbench/conversation/ConversationPreview.tsx`, `clients/apps/desktop-workbench/src/workbench/inspector/InspectorPreview.tsx`, `clients/tests/**`, `docs/architecture/decisions.md`, `docs/architecture/frontend.md`, `docs/architecture/overview.md`, `docs/architecture/platform.md`, `docs/roadmap.md`, `docs/test/ai-ui-qa-guide.md`, `testing/ai-qa/scenarios/workbench-exploratory.md`, `README.md` | 物理移除 `StartupModeDialog.tsx` 与 `.wb-startup-dialog`/`.wb-mode-*`；清理 `layout/index.ts` `ShellStartupModeSlotProps` 重导出、`EnvironmentsTab.tsx` 空态文案/注释及所有 `startupMode` / `remote_only` / `pending_mode_choice` / `selectStartupMode` / `enableLocalHost` 引用；登记 `ADR-0027` 取代 `ADR-0010` 并修订 `ADR-0022` 第 1 条；同步更新全部预览页、单测、双内核 E2E 与工程文档 | `npm --prefix clients run check; npm run check:web; $env:CARGO_BUILD_JOBS="2"; npm run check` |
| WP3 | 锁定受测集成 `commit SHA` 后完成独立 `tester` 全量验收与独立 `reviewer` 交付检视，并完成门禁回填与纯文档收尾 | WP1, WP2 | tester, reviewer | `openspec/changes/desktop-direct-local-startup-387/plan.md`, `openspec/changes/desktop-direct-local-startup-387/tasks.md` | 独立验收与两步收敛检视结论、将精简摘要写入 `## Verification Results`、勾选 `3.1 WP3` 并准备归档 | `node testing/suites/verify-suite.mjs --change desktop-direct-local-startup-387; npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先冻结 Rust 桌面壳引导状态模型、`DesktopBootstrapState` 契约与最小命令白名单 | `cargo test -p auriga-host --features desktop-shell --locked` |
| 2 | WP2 | 基于 WP1 契约清理桌面前端工作台、运行双内核 E2E 并更新 ADR 与文档 | `npm --prefix clients run check`、`npm run check:web`、`npm run check:rust` |
| 3 | WP3 | 全部开发变更与测试代码提交至单一干净集成 `commit SHA` 后并行执行独立门禁 | `node testing/suites/verify-suite.mjs --change desktop-direct-local-startup-387`、`npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change desktop-direct-local-startup-387` & `npm run check:spec`（仓库根目录） | 校验变更 6 产物结构、WP↔tasks 双向绑定、100% 需求关联覆盖、唯一用例 ID 与链接卫生，退出码 `0` |
| PV2 | `$env:CARGO_BUILD_JOBS="2"; cargo tree -p auriga-host --bin auri --edges normal; cargo build -p auriga-host --bin auri --locked; cargo build -p auriga-host --features desktop-shell --bin auri-desktop --locked; cargo test -p auriga-host --features desktop-shell --locked`（仓库根目录） | 覆盖 `DESK-004`、`DESK-010`、`DESK-012`、`DESK-014`：无头零 GUI 依赖、空目录直启、`desktop_client.json` 旧配置静默兼容、`--mode` 退出码 `2`、白名单防回流、跨节点 Blob 与全集成回归全绿 |
| PV3 | `npm --prefix clients run check`（仓库根目录） | 覆盖 `WKBN-011`、`WKBN-020`、`WKBN-032`、`WKBN-038`、`WKBN-039`、`WKBN-041`：`check:static`（SolidJS + 单向分层 + 零 `innerHTML`）、Vitest 单测与 Playwright `chromium` + `webkit` 双内核全部 8 套件全绿 |
| PV4 | `$env:CARGO_BUILD_JOBS="2"; npm run check`（仓库根目录） | 全仓 `check:spec`、`check:rust` 与 `check:web` 综合工程基线全绿通过，退出码 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks`） | 独立只读 `reviewer`（不继承规划/用例起草上下文） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]`：核查无头零 GUI 依赖不退化、旧版 `desktop_client.json` 向后兼容、`capabilities/main.json` 四处白名单同步与防回流、`OptionalLocalClientSlot` 删除后的 `RemoteNodePool` / `auriga-blob` 边界、`StartupModeDialog` 物理清退、多节点权限裁剪无误伤及 100% 规格覆盖与用例防假阳性 | `verify-suite.mjs --change desktop-direct-local-startup-387` 与 `npm run check:spec` 通过且 R1（及必要时 R2）达成收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 提出 `F-PRE-001`(`blocker` 补齐 `layout/index.ts`) 与 `F-PRE-002`(`minor` `EnvironmentsTab` 空态文案)，修复并经 R1 核销关闭后，独立 R2 冷启动收敛审 0 findings 通过 |
| 集成交付门禁（绑定受测 `commit SHA`） | 独立只读 `reviewer`（不继承开发对话） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]`：核查 `git diff` 实际变更、白名单四处同步与禁止旧权限回流、旧配置加载兼容单测、多节点与自连防环不退化、`StartupModeDialog` 与废弃分支零残留、进程树清理及 `plan.md` `Verification Results` 证据真实性 | 全部有效 `blocker`/`major` 达成两步收敛闭环，且 `tester` 必需用例通过 | passed | `TESTED_SHA=704456833d012bce60c03007b2477f8f805c9953`：独立只读 `reviewer` 结论 `clean-pass`（`blocker`: 0，`major`: 0，`minor`: 1 `[F-REV-001]` 非阻断测试多余字段遗留，保持同一 `TESTED_SHA` 放行）；独立 `tester` 实测 10/10 必需项 0 失败通过 |

## Main E2E

```yaml
mode: required
```

- **真实入口**：
  1. Rust 桌面壳真实二进制与通道端到端入口：编译并执行 `auri-desktop --data-dir <isolated> --log-dir <isolated> --smoke-exit-after-ready`、CLI `--mode` 负向参数进程校验，以及 `m3_desktop_shell`、`m4_desktop_multinode_and_remote_mode`、`i01_workbench_full_stack_e2e` 真实守护 + 模拟 ACP + Direct TLS 1.3 多节点端到端测试。
  2. 桌面前端双内核 E2E 入口：通过 `npm --prefix clients run test:e2e` 在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核下覆盖正式根入口 `/`、冒烟入口 `/?smoke=1` 及全部模块预览路由（`1280×800` 与 `390×600` 双视口）。
- **数据隔离与清理验证**：每次 Rust 测试均创建独立临时 `--data-dir`、`--log-dir` 与隔离工作区，结束或失败时关闭附着通道、停止 `auri daemon` 与受管子进程树并删除全部临时目录；前端 E2E 仅连接内存受控 `createMockWorkbenchTransport` 与本地 Vite 预览服务（`127.0.0.1:4173`），测试退出时关闭服务，全程绝不读写用户真实应用数据目录与真实 `desktop_client.json`。

## Risks

- 旧版 `desktop_client.json` 携带 `startupMode` 字段可能导致加载失败 → 通过保留 `serde` 默认容忍未知字段策略并在 `client_config.rs` 增补向后兼容单元测试及 `auri-desktop` 启动冒烟测试闭环验证。
- 删除 `desktop_select_startup_mode` 与 `desktop_enable_local_host` 后 `build.rs`、`capabilities/main.json`、`security.rs`、`m3_desktop_shell.rs` 或 `permissions/autogenerated/` 残留不一致 → 四处同步更新并在 `validate_capabilities_json` 中显式拒绝已移除权限名回流。
- 前端移除 `startupMode` 后可能影响 `resolveEffectiveSettingsScope`（跨节点查看设置权限）或 `NewSessionModal` 在无历史会话远程节点下的能力隔离 → 保留 `localHostScope` / `activeNodeScope` 双轨判断及 `/?multinode=1&remoteEmptySessions=1` E2E 用例验证。
- 本地仅具备 Windows 物理环境，Linux / macOS 真实编译与双内核运行依赖 GitHub Actions 三平台矩阵，物理屏视觉观感与商业签名链如实记为 `not-run`。

## Handoff

- 开发完成并自测全绿后，`coder` 须将全部业务代码、测试代码与文档改动提交至当前本地功能分支 `issue387_auriga` 上干净的单一集成 `commit SHA`（确保 `git status --short` 干净、集成门禁任务 `3.1 WP3` 保持 `- [ ]` 未勾选），随后向独立 `tester` 与独立 `reviewer` 移交以下输入：
  - 受测集成 `commit SHA`（`git rev-parse HEAD`）
  - 规则与参考路径：`AGENTS.md`、`openspec/config.yaml`、`openspec/role/tester.md`、`openspec/role/reviewer.md`、`docs/governance/hard-rules.md`、`docs/governance/pitfalls.md`
  - 变更产物目录：`openspec/changes/desktop-direct-local-startup-387/`
  - 原始执行日志保存路径：`testing/runs/desktop-direct-local-startup-387/`（已被 `.gitignore` 忽略，不得提交入库）

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-PRE-001 | R1 pre-code reviewer | blocker | pre-code | `WP2` 写范围遗漏 `clients/apps/desktop-workbench/src/workbench/layout/index.ts`（显式重导出 `type ShellStartupModeSlotProps`），移除该类型将导致静态编译阻塞 | pre-code | closed | 已补入 `proposal.md`、`design.md`、`plan.md` 与 `tasks.md`，R1 reviewer 核验闭环 |
| F-PRE-002 | R1 pre-code reviewer | minor | pre-code | `design.md` §3.4 未要求清理 `EnvironmentsTab.tsx` 空态提示文案（`env-empty-state` 含「开启本机宿主」引导）及文件头 `remote_only` 注释 | pre-code | closed | 已补充写入 `design.md` §3.4、`plan.md` 与 `tasks.md`，R1 reviewer 核验闭环 |
| F-REV-001 | R1 integration reviewer | minor | 70445683 | `clients/tests/unit/workbench-composer.test.ts:469,486,503` 在调用 `resolveTopDisconnectBannerState` 时遗留多余属性 `startupMode: "local_host"`（不影响编译、单测或断言真实性） | none (accepted) | open (non-blocking) | `reviewer` 按 `clean-pass` 放行；不修改测试代码以保持 `TESTED_SHA` 验证基线与归档纯文档提交边界一致 |

## Verification Results

- 受测版本：`704456833d012bce60c03007b2477f8f805c9953`（本地分支 `issue387_auriga`）
- 执行者与环境：独立 `tester` 与独立只读 `reviewer` 于 Windows 物理机（PowerShell、`CARGO_BUILD_JOBS=2`、`playwright --workers=2`）；原始运行日志保存于 `testing/runs/desktop-direct-local-startup-387/`
- 验证命令及退出码：`npm run check:spec`（`0`）、`node testing/suites/verify-suite.mjs --change desktop-direct-local-startup-387`（`0`）、`npm --prefix clients run check:static`（`0`）、`npm --prefix clients run test:unit`（`0`，23 文件 / 148 tests）、`npm --prefix clients run build`（`0`）、`npm --prefix clients run test:e2e -- --workers=2`（`0`，62 passed / 0 failed）、`cargo tree -p auriga-host --edges normal`（`0`，零 GUI 命中）、`cargo build -p auriga-host --bin auri --locked`（`0`）、`cargo build -p auriga-host --features desktop-shell --bin auri-desktop --locked`（`0`）、`cargo test -p auriga-host --features desktop-shell --lib --locked`（`0`，70 passed）、`cargo test -p auriga-host --features desktop-shell --bin auri-desktop --locked`（`0`，1 passed）、`cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked`（`0`，8 passed）、`cargo test -p auriga-host --features desktop-shell --test m3_desktop_shell --locked -- --test-threads=2`（`0`，5 passed, 3 ignored）、`cargo test -p auriga-host --features desktop-shell --test m4_desktop_multinode_and_remote_mode --locked -- --test-threads=2`（`0`，5 passed）、`cargo test -p auriga-host --features desktop-shell --test i01_workbench_full_stack_e2e --locked -- --test-threads=2`（`0`，2 passed）、`npm run check:rust`（`0`，726 passed, 0 failed, 21 ignored）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DESK-004 | tester | 70445683 | passed | `m3_desktop_shell::desk_004` 与 `desktop::security` 全绿；四处最小白名单收敛至 17 命令、显式拒绝 `allow-desktop-select-startup-mode`/`allow-desktop-enable-local-host` 回流、CSP 与导航拦截通过；Linux/macOS 实机待 CI 覆盖 |
| DESK-010 | tester | 70445683 | passed | `m4_desktop_multinode_and_remote_mode::desk_010`、`desk_011`、`desk_013`、`auri_desktop::tests` 与 `client_config::tests` 全绿；实测空目录直启输出含 `attachHandshakeMs`/`firstReadyMs` 且零 `mode`、旧版 `startupMode` 静默忽略并保留 `remoteNodes`、老库直启、`--mode` 退出码 `2`；Linux/macOS 实机待 CI |
| DESK-012 | tester | 70445683 | passed | `m4_desktop_multinode_and_remote_mode::desk_012` 与 `desk_011_012` 全绿；实测 `Some` 槽位本机/`/nodes/<local>`/远端全量与分片 `206` PNG、`None` 防御返 `404`、远端 `<svg>`/`<html>` 降级且零缓存、错 `Origin`/非主窗口 `403`/穿越 `400`/撤销 `403`/断连 `503`、上行分流与超 `16 MiB` 拦截 |
| DESK-014 | tester | 70445683 | passed | 无头 `auri` 依赖树零 GUI 命中；`auri` 与 `auri-desktop` 编译通过；`--lib`(70)、`--bin auri-desktop`(1)、`workspace_dependency_rules`(8)、`m3_desktop_shell`(5)、`i01_workbench_full_stack_e2e`(2) 及 `npm run check:rust`(726 passed, 21 ignored) 全绿；`desk_003`/`desk_009` 按规记 `ignored`/`not-run` |
| WKBN-011 | tester | 70445683 | passed | `workbench-multinode.test.ts` 与 Playwright 双内核全绿；实测直启三栏主工作台零引导弹窗/纯远程空态/切回按钮、多节点分组切换、`/__mock_blobs/<id>?nodeId=` 透传、四级 `AccessScope` 裁剪及双视口零溢出；Linux/macOS 实机观感 `not-run` |
| WKBN-020 | tester | 70445683 | passed | Vitest 布局/Escape 单测与 Playwright 双内核 `workbench-shell.spec.ts` 全绿；实测拖拽钳位与双击复位、断点自适应与 `390×600` 零溢出、四级 LIFO `Escape` + Kobalte 下拉放行 + `RawInspector` 防抢跑、`CloseGuard` 与 `remote_notifier` 分流 |
| WKBN-032 | tester | 70445683 | passed | `workbench-settings-command.test.ts` 与 Playwright 双内核 `workbench-settings-command.spec.ts` 全绿；实测六标签排序、双视口外框与 `.scroll-region` 零横向溢出、LIFO `Escape`、零 `preview-mode-remote_only`/`env-enable-local-host-btn`、停机重连移除、配对码即时擦除与 `resolveEffectiveSettingsScope` |
| WKBN-038 | tester | 70445683 | passed | 物理清退 `StartupModeDialog.tsx` 等 7 份旧文件；源码、`dist/web/` 与 CSS 扫零死引用与零模糊滤镜；`check:spec`(0)、`check:static`(10/10)、`test:unit`(23/148)、`build` 与 8 套件双内核 E2E(62/62) 全绿 |
| WKBN-039 | tester | 70445683 | passed | Playwright 双内核 `desktop-workbench.spec.ts` Scenario 1~12 全绿；实测 `/` 直启默认 `obsidian`、生命周期守护、`/?circuitOpen=codex` 零熔断横幅、三级树与外部会话接管、零预热脉冲、4 档密度与 `ComposerDock`、右栏检视与审阅往返、六标签设置与 `⌘K` 零溢出 |
| WKBN-041 | tester | 70445683 | passed | `workbench-sidebar-modals.test.ts` 与 Playwright 双内核 `workbench-sidebar.spec.ts` + `desktop-workbench.spec.ts` Scenario 7/10/12 全绿；实测 `useWorktree=false`、异构多节点与 `remoteEmptySessions=1` 路径隔离、驱动禁用顺延/全禁用拦截、Fork 降级、`cleanupWorktree=false` 及窄视口零溢出 |

- 未执行项与已知限制：`not-run` 仅限于：① Linux（`ubuntu-latest` + `xvfb-run`）与 macOS（`macos-latest`）实机编译、运行与真机屏显视觉观感（当前仅 Windows 物理机，依赖 CI 三平台矩阵）；② 商业代码签名链、`DESK-003` Release 基准及需独立外部 CLI/模型凭据的 21 项 `#[ignore]` L6 探针（如 `DESK-009`、`acp_038`/`041`/`044`/`053`/`009_real_*`）。
- 问题关闭依据：`clean-pass`（独立 `reviewer` 0 `blocker` / 0 `major`；非阻断 `F-REV-001` 登记留痕；独立 `tester` 10/10 必需项 0 失败通过）。
