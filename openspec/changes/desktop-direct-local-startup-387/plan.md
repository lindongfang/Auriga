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
| 集成交付门禁（绑定受测 `commit SHA`） | 独立只读 `reviewer`（不继承开发对话） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]`：核查 `git diff` 实际变更、白名单四处同步与禁止旧权限回流、旧配置加载兼容单测、多节点与自连防环不退化、`StartupModeDialog` 与废弃分支零残留、进程树清理及 `plan.md` `Verification Results` 证据真实性 | 全部有效 `blocker`/`major` 达成两步收敛闭环，且 `tester` 必需用例通过 | pending | 待锁定集成 `commit SHA` 后登记 |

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

## Verification Results

- 受测版本：待锁定受测集成 `commit SHA`
- 执行者与环境：待独立 `tester` / `reviewer` 执行并填写
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DESK-004 | pending | pending | pending | 待集成交付门禁执行 |
| DESK-010 | pending | pending | pending | 待集成交付门禁执行 |
| DESK-012 | pending | pending | pending | 待集成交付门禁执行 |
| DESK-014 | pending | pending | pending | 待集成交付门禁执行 |
| WKBN-011 | pending | pending | pending | 待集成交付门禁执行 |
| WKBN-020 | pending | pending | pending | 待集成交付门禁执行 |
| WKBN-032 | pending | pending | pending | 待集成交付门禁执行 |
| WKBN-038 | pending | pending | pending | 待集成交付门禁执行 |
| WKBN-039 | pending | pending | pending | 待集成交付门禁执行 |
| WKBN-041 | pending | pending | pending | 待集成交付门禁执行 |

- 未执行项与已知限制：待填写（本地仅 Windows 物理环境，Linux/macOS 三平台编译依赖 CI，物理屏观感与商业签名无硬件/凭据记 `not-run`）
- 问题关闭依据：none
