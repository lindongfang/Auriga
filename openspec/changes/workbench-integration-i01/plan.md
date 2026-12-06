# Plan: 三栏工作台根入口总装配、旧面板清退、探针新剧本与全栈联调收口（I-01）

## Execution Model

- 执行：主执行者统筹，`coder` 在本地功能分支 `feat/i01-workbench-integration` 串行推进各工作包并完成单测与集成自测闭环，提交干净的受测集成 `commit SHA` 后交由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行执行集成门禁。
- 隔离：`tester` 与 `reviewer` 均使用独立子会话且不继承 `coder` 开发对话；本地工作区按 `WP1 -> WP2 -> WP3` 串行实施以避免无意义树复制与冷编译。
- 门禁：严格执行两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change workbench-integration-i01` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并完成受控两步收敛，达标标 `passed` 方可启动编码）；② 集成交付门禁（锁定本地分支干净 Git `commit SHA` 后，独立 `tester` 与 `reviewer` 并行验收/检视）。

## Parallel Assessment

- `WP1`（前端三栏总装配与旧面板物理清退）仅写 `clients/apps/desktop-workbench/src/`，与 `WP2`（`crates/host/` 探针新剧本与 Rust 全链路集成测试）无文件写范围重叠；但在当前单工作区串行流程下按 `WP1 -> WP2 -> WP3` 顺序推进，使 `WP3`（升级双内核 E2E 套件、同步架构/README 文档及全仓检查）能在前后端均就绪后一次性收口验收。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 保持 SolidJS 技术栈不变、参照 `auriga_agent.html` 重写 `DesktopWorkbenchApp.tsx` 总装配 `F-01..F-07` 与生命周期守护，物理删除 `ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx` 与 `RemotePairingModal.tsx` 及废弃样式，补齐 `mock-transport`（`WKBN-038`、`WKBN-039`） | none | coder | `clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/apps/desktop-workbench/src/styles/tokens.css`, 删除 `clients/apps/desktop-workbench/src/workbench/{ExternalSessionsPanel,HostOpsPanel,NodeStoragePanel,RemotePairingModal}.tsx` | 重构后的 `DesktopWorkbenchApp.tsx`、`loadBlobText` UTF-8 分片解码、零死引用物理清退与保持 7 独立预览路由零退化 | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build` |
| WP2 | 扩展 `ProbeHarnessPort` 能力声明、`set_session_config`、`[PROBE_PLAN_CHECKLIST]` 与 `[PROBE_ELICITATION]` 剧本及 `auri probe` 隔离工作区夹具；落地 `AttachedOwnerPipe` + 多节点全栈 Rust 联合集成测试（`DAEM-028`、`DAEM-033`） | none | coder | `crates/host/src/probe_harness.rs`, `crates/host/src/bin/auri.rs`, `crates/host/tests/m5_probe_and_cross_client_e2e.rs`, `crates/host/tests/i01_workbench_full_stack_e2e.rs` | 扩展 `ProbeHarnessPort` 单元测试、`auri probe` 8 剧本与自动示例文件、更新 `m5_probe` 及新增 `i01_workbench_full_stack_e2e.rs` | `cargo test -p auriga-host --lib probe_harness && cargo test -p auriga-host --test m5_probe_and_cross_client_e2e && cargo test -p auriga-host --test i01_workbench_full_stack_e2e` |
| WP3 | 全面迁移升级双内核 `desktop-workbench.spec.ts`，同步 `docs/architecture/frontend.md` 与 `README.md`，执行全量工程检查并锁定受测集成 `commit SHA`（`WKBN-038`、`WKBN-039`、`DAEM-028`、`DAEM-033`） | WP1, WP2 | coder | `clients/tests/e2e/desktop-workbench.spec.ts`, `docs/architecture/frontend.md`, `README.md`, `openspec/changes/workbench-integration-i01/tasks.md` | 覆盖 `1280×800` 与 `390×600` 双内核全栈 E2E 套件、更新后文档、开发任务全勾选与受测集成 `commit SHA` | `npm run check`（含 `check:spec`、`check:web`、`check:rust`）与 `cargo deny check --locked`（如已安装） |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先打通前端正式根入口 `/` 装配与旧面板物理清退，确保静态与单测/既有 7 预览路由先绿 | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build` |
| 2 | WP2 | 在 `crates/host` 扩展 `auri probe` 新剧本与 `AttachedOwnerPipe` 多节点联合测试，不修改 `auriga-contract` | `cargo test -p auriga-host --test m5_probe_and_cross_client_e2e && cargo test -p auriga-host --test i01_workbench_full_stack_e2e` |
| 3 | WP3 | 迁移 `/` 全栈双内核 E2E、同步 `frontend.md` / `README.md` 并执行全仓 `npm run check` 与供应链检查 | `npm run check`、`cargo deny check --locked` 与旧面板零死引用核查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm --prefix clients run check:static` | 覆盖 `WKBN-038`：`tsc --build`、`tsc --noEmit`、`eslint .`（启用 `eslint-plugin-solid`）、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs` 全部退出码 0，零 `innerHTML`、零原生 `<select>`、零跨层反向导入 |
| PV2 | `npm --prefix clients run test:unit` | 覆盖 `WKBN-038`：全部 Vitest Node 单元测试 100% 通过（含 `loadBlobText` UTF-8 分片解码与 `mock-transport` 扩展契约） |
| PV3 | `npm --prefix clients run build` | 覆盖前端全量 TypeScript 与 Vite 生产构建 0 错误且旧面板零死引用 |
| PV4 | `npm --prefix clients run test:e2e` | 覆盖 `WKBN-038`、`WKBN-039`：Playwright `chromium` + `webkit` 双内核全量 8 个 spec 文件（含迁移后的 `desktop-workbench.spec.ts` `/` 与 7 个独立预览/冒烟路由）100% 通过，宽/窄双视口零溢出、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` |
| PV5 | `npm run check:rust` | 覆盖 `DAEM-028`、`DAEM-033` 及全仓 Rust：`build:web`、`cargo fmt --check`、`cargo clippy --all-targets --all-features -D warnings`、全工作区库/集成/doctest（含 `workspace_dependency_rules` 与 `compile_fail`）100% 通过 |
| PV6 | `npm run check:spec` | 全仓 OpenSpec 规格、文档相对链接与测试套件覆盖率 100% 校验通过 |
| PV7 | `cargo deny check --locked` | 供应链安全与许可证合规校验全绿（如运行环境未安装 `cargo-deny` 则如实记 `not-run` 并说明缺口） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份产物） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]`：核对 `auriga_agent.html` 原型与 SolidJS 全模块（`F-01..F-07`）总装配接口一致性、三旧面板物理清退与 `tokens.css`/7 预览路由保留边界、`ProbeHarnessPort` 能力/剧本（`PlanChecklist`/`Elicitation`/`set_session_config`/`ws-*` 沙箱）与单向依赖边界、双内核与 `AttachedOwnerPipe` 验收真实性 | `verify-suite.mjs --change workbench-integration-i01` 与 `npm run check:spec` 通过且达成 R1/R2 收敛判据 | passed | `R1 -> R2 (clean-pass)`：R1 双视角（Tech/Sec `00312daf` & Spec/QA `9de97ee3`）提出 `I01-PC-R1-T01..T06` 与 `I01-PC-R1-S01..S05` 已全部修复并由原 R1 审阅者核验关闭；R2 冷启动收敛审（`ddc1b3f8`）`0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Frontend]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]`：审查完整 `git diff`、三旧面板物理删除无残留、跨模块状态与 LIFO `Escape` / 权限裁剪不变量、`ProbeHarnessPort` 竞态与 `cancel()` 单次 `TurnFinished`、`AttachedOwnerPipe` + 多节点联合测试防假阳性、日志零泄密与 `Verification Results` 真实性 | 全部有效高危问题达成两步收敛闭环 | pending | 待锁定受测集成 `commit SHA` 后执行 |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：
  1. 前端双内核端到端入口：通过 `vite preview`（隔离测试端口）在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核运行升级后的 `clients/tests/e2e/desktop-workbench.spec.ts`（`1280×800` 与 `390×600`）及全部 7 个独立预览套件，由内存 `createMockWorkbenchTransport` 与 `/__mock_blobs/*` `206` 路由桩驱动，无本地持久化副作用并在退出后自动回收进程；
  2. 后端真实附着管道与探针端到端入口：通过 `cargo test -p auriga-host --test m5_probe_and_cross_client_e2e` 与 `i01_workbench_full_stack_e2e` 在隔离随机临时目录、临时 Git 仓库、关闭硬件密钥偏好（`keyvault_prefer_hardware = false`）与受控进程组下运行真实 `auri probe` 进程、`AttachedOwnerClient`（`AttachedOwnerPipe`）与 Direct TLS 1.3 `RemoteGateway`，每例结束后确定性五步停机、核验进程/锁归零并清理全部临时目录。

## Risks

- 旧 `tokens.css` 清理误伤公共样式或 `DesktopSmokeApp` → 清理前逐条比对保留组件（`DesktopSmokeApp`、`ConfirmDialog`、`RawInspectorDrawer`、`StartupModeDialog`、`SelectField`、`PlatformSelect`）类名并在 `WKBN-038` 中全跑 7 个独立预览 E2E 兜底。
- `DesktopWorkbenchApp.tsx` 集成多弹窗与异步拉取（`workspace_files_list`、`loadBlobText`、子 Agent 往返）产生过期响应覆盖或焦点丢失 → 使用显式单调请求序列号与 `AbortController` 丢弃过期回调，保持 `createStore` 路径级细粒度更新，不重挂载 `ComposerDock` / `ConversationCanvas`。
- `ProbeHarnessPort` `[PROBE_ELICITATION]` 与 `session_cancel` 并发竞态重复发射 `TurnFinished` → 严格复用 `ActiveTurnState::emit_turn_finished_once` 原子标记并在单元测试与 `DAEM-028` 实测断言单次发射。
- 本地并行 worktree 可能占用 Vite preview 默认端口 `4173` → 必要时由验收脚本使用被忽略的隔离运行器端口配置执行，严禁修改仓库共用端口默认值或污染跟踪文件。

## Handoff

- 分支：`feat/i01-workbench-integration`（基于 `origin/main` `c099437f`）。
- 交接约定：完成 `1.1`–`1.4` 开发任务并全绿自检后勾 `- [x]`，`2.1` 集成门禁任务保持 `- [ ]` 停手交接，提交干净本地集成 `commit SHA`，并行委派独立 `tester` 与独立 `reviewer` 针对该同一 `commit SHA` 执行验收与检视；原始运行日志保存至被忽略的 `testing/runs/workbench-integration-i01/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| I01-PC-R1-T01 | R1 pre-code reviewer Tech/Sec (`00312daf`) | blocker | working-tree | `design.md` D3 `DriverTrackWire` 枚举变体误写为 `CodexAppServer`/`Acp`，应为 `Native`/`StandardAcp` | working-tree (pre-code) | closed | 已修正为 `Native`/`StandardAcp`，原 R1 Tech/Sec (`00312daf`) 核验关闭 |
| I01-PC-R1-T02 | R1 pre-code reviewer Tech/Sec (`00312daf`) | major | working-tree | `design.md` D3 缺失 `TurnStarted` 发射、可转向阻塞窗口与 `HarnessPort::capabilities` 覆写契约 | working-tree (pre-code) | closed | 已补齐 `capabilities()` 覆写、`TurnStarted` 与 `[PROBE_STEER]`，原 R1 Tech/Sec (`00312daf`) 核验关闭 |
| I01-PC-R1-T03 | R1 pre-code reviewer Tech/Sec (`00312daf`) | major | working-tree | `design.md` D1 `loadBlobText` 通过 `bridge.loadBlobRange` 做 UTF-8 字节拼接与 `AbortSignal` 取消的设计与 `platform-port.ts` 实签名不兼容 | working-tree (pre-code) | closed | 已改为原生 `fetch` + `arrayBuffer()` + `AbortSignal` 分片解码（不改 `platform-port.ts`），原 R1 Tech/Sec (`00312daf`) 核验关闭 |
| I01-PC-R1-T04 | R1 pre-code reviewer Tech/Sec (`00312daf`) | major | working-tree | `design.md` D2 与 `tests.md` 清理 `tokens.css` `.ext-*`/`.wb-*` 会误伤 `ExternalPreviewList` 与 `WorkbenchShellPreview` | working-tree (pre-code) | closed | 已明确保留 `.ext-preview-*` 与 `.wb-pill`/`.wb-pill-run`，原 R1 Tech/Sec (`00312daf`) 核验关闭 |
| I01-PC-R1-T05 | R1 pre-code reviewer Tech/Sec (`00312daf`) | minor | working-tree | `RemotePairingModal.tsx` 未决去留未写入 `WP1` `Write Scope` 与 `tasks.md` | working-tree (pre-code) | closed | 已同步将删除 `RemotePairingModal.tsx` 写入全套产物与写范围，原 R1 Tech/Sec (`00312daf`) 核验关闭 |
| I01-PC-R1-T06 | R1 pre-code reviewer Tech/Sec (`00312daf`) | minor | working-tree | `auri probe` 生成示例工作区文件应限定仅在 `opts.workspace_dir.is_none()` 时执行 | working-tree (pre-code) | closed | 已限定仅在默认隔离工作区生成，原 R1 Tech/Sec (`00312daf`) 核验关闭 |
| I01-PC-R1-S01 | R1 pre-code reviewer Spec/QA (`9de97ee3`) | major | working-tree | `specs/desktop-workbench/spec.md` 遗漏 3 条旧面板相关长期 `Requirement` 修订，且需明确 `desktop-workbench.spec.ts` 替换后的归档映射衔接 | working-tree (pre-code) | closed | 已补齐 3 条长期需求修订与映射并明确归档替换口径，原 R1 Spec/QA (`9de97ee3`) 核验关闭 |
| I01-PC-R1-S02 | R1 pre-code reviewer Spec/QA (`9de97ee3`) | major | working-tree | `design.md`/`tests.md` `.ext-*` 清理误伤 `ExternalPreviewList` 及 `RemotePairingModal.tsx` 需拍板并补入写范围 | working-tree (pre-code) | closed | 已明确保留 `.ext-preview-*`/`.wb-pill*` 并明确删除 `RemotePairingModal.tsx`，原 R1 Spec/QA (`9de97ee3`) 核验关闭 |
| I01-PC-R1-S03 | R1 pre-code reviewer Spec/QA (`9de97ee3`) | major | working-tree | `design.md` D1 与 `tests.md` `loadBlobText` 字节拼接设计需对齐真实 `fetch` + `arrayBuffer()` 或扩展端口 | working-tree (pre-code) | closed | 已统一采用原生 `fetch` + `arrayBuffer()` + `AbortSignal` 方案，原 R1 Spec/QA (`9de97ee3`) 核验关闭 |
| I01-PC-R1-S04 | R1 pre-code reviewer Spec/QA (`9de97ee3`) | major | working-tree | `design.md` D3 遗漏覆写 `HarnessPort::capabilities` 及回填 `OpenedHarnessSession` 能力 | working-tree (pre-code) | closed | 已补齐 `capabilities()` 覆写与会话能力回填，原 R1 Spec/QA (`9de97ee3`) 核验关闭 |
| I01-PC-R1-S05 | R1 pre-code reviewer Spec/QA (`9de97ee3`) | minor | working-tree | `DriverTrackWire` 枚举笔误修正与 `tests.md` `DAEM-033` 并发池显式指定真实 `HostHarnessAdapter` | working-tree (pre-code) | closed | 已修正枚举名并明确 `DAEM-033` 装配真实 `HostHarnessAdapter`，原 R1 Spec/QA (`9de97ee3`) 核验关闭 |

## Verification Results

- 受测版本：pending
- 执行者与环境：pending
- 验证命令及退出码：pending

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-038 | pending | pending | pending | 待实施后验证 |
| WKBN-039 | pending | pending | pending | 待实施后验证 |
| DAEM-028 | pending | pending | pending | 待实施后验证 |
| DAEM-033 | pending | pending | pending | 待实施后验证 |

- 未执行项与已知限制：pending
- 问题关闭依据：none
