# Proposal

## Why

当前桌面端在全新空数据目录首次启动时，会进入 `pending_mode_choice` 状态并弹出阻断式的「选择 Auriga 工作台启动模式」居中引导弹窗（`StartupModeDialog`），要求用户在「本机 + 远程宿主」与「纯远程客户端」之间二选一，增加了首次打开工作台的操作成本；同时产品决定收敛桌面端运行形态，彻底移除「纯远程客户端模式（`remote_only`）」及前置模式引导，统一默认直启「本机宿主 + 远程多节点」。

## Success Criteria

用户原始需求（GitHub Issue #387）及会话明确确认的约束与成功判据：

- **SC1**：桌面端在全新空目录首次启动及常规冷启动时，直接初始化本地目录、自动拉起/附着本机宿主（`LocalOwner`）并直接进入工作台主界面，不再进入 `pending_mode_choice` 或展示 `StartupModeDialog` 模式选择引导弹窗。
- **SC2**：彻底移除纯远程模式与模式选择相关全链路实现与公开接口（**BREAKING**），包括 `pending_mode_choice`/`remote_only` 运行态、CLI `--mode` 参数、`desktop_client.json` 中的 `startupMode` 字段（加载旧版配置文件时静默忽略该字段并完整保留既有 `remoteNodes`）、`OptionalLocalClientSlot`、`desktop_select_startup_mode` 与 `desktop_enable_local_host` 命令（同步从 `build.rs`、`capabilities/main.json`、`security.rs` 最小白名单移除并阻止回流），以及前端 `StartupModeDialog` 组件、纯远程空态视图（`remote-only-empty-view`）和「开启本机宿主」入口。
- **SC3**：多节点协同与桌面生命周期守护核心能力保持完整不退化，包括本机宿主与多台远程节点并发在线、Direct TLS 1.3 SPKI 固定、2A 在线配对/审批/撤销、自连回环拦截、跨节点 `auriga-blob` 下行代理与上行分流、方案 A+ 四源探活重连、四级 `AccessScope` 权限裁剪以及无历史会话远程节点下的新建会话与能力发现。
- **SC4**：同步更新受影响的架构决策（登记 `ADR-0027` 取代 `ADR-0010` 并修订 `ADR-0022` 第 1 条）、架构文档、Rust 单元/集成测试与前端单元/Playwright 双内核（`chromium` + `webkit`）E2E 回归，全仓规范校验与工程检查全绿。

**明确非目标**：
- 不修改 `auriga-contract` 线上帧协议与 `auriga-remote-gateway` 服务端实现；
- 不改变多节点连接池的 TLS 1.3 SPKI 校验、2A 配对流程、自连拦截或方案 A+ 网络路由探活机制；
- 不删除或迁移用户真实本机数据目录、数据库或私钥文件。

## What Changes

- **移除桌面启动模式状态机与前置引导（BREAKING）**：
  - 删除 `DesktopStartupMode`、`PersistedStartupMode`、`CliStartupModeOverride`、`resolve_initial_startup_mode`、`prepare_desktop_client_dirs` 与 `persist_startup_mode`；
  - `auri-desktop` 冷启动直接准备存储目录并附着或拉起本机 `auri daemon`，不再接受 `--mode` 参数（传入未知参数 `--mode` 仍返回退出码 `2`）；
  - 读取旧版 `desktop_client.json` 时静默忽略遗留 `startupMode` 字段并保留 `remoteNodes`。
- **移除桌面壳延迟激活槽位与相关 IPC 命令（BREAKING）**：
  - 移除 `OptionalLocalClientSlot`、`desktop_select_startup_mode` 与 `desktop_enable_local_host` 命令；
  - `DesktopBootstrapState` 移除 `mode` 字段，`backing` 固定为 `"attached_owner_pipe"`，同步简化 `RemoteNodePool` 与 `handle_multinode_blob_request` 对本机槽位的引用，构造时即初始化桌面设备密钥（失败时仍非阻断记录 `desktopKeyError`）；
  - 同步更新 `crates/host/build.rs`、`crates/host/capabilities/main.json`、`crates/host/src/desktop/security.rs` 白名单及 `m3_desktop_shell` 校验（显式拒绝已移除权限名回流）。
- **清理桌面前端工作台引导与纯远程分支**：
  - 物理删除 `StartupModeDialog.tsx` 及 `tokens.css` 中对应的 `.wb-startup-dialog` / `.wb-mode-*` 样式；
  - 移除 `platform-port.ts`、`workbench-store.ts`、`WorkbenchShell.tsx`、`DesktopWorkbenchApp.tsx`、`EnvironmentsTab.tsx`、`SettingsModal.tsx`、`settings-helpers.ts`、`composer-model.ts`、`mock-transport.ts` 及预览页中的 `startupMode`、`selectStartupMode`、`enableLocalHost`、`remote-only-empty-view` 与 `?mode=` 分支；
  - 保留本机节点及跨节点（含零历史会话远程节点）能力隔离、四级 `AccessScope` 裁剪与多节点并发协同体验。
- **同步文档、ADR 与测试套件**：
  - 在 `docs/architecture/decisions.md` 登记 `ADR-0027`（取代 `ADR-0010`，修订 `ADR-0022` 第 1 条），同步更新 `docs/architecture/`、`README.md` 与 QA 文档；
  - 更新 `crates/host/tests/` 与 `clients/tests/` 中原依赖 `pending_mode_choice` / `remote_only` 的测试用例，补充旧 `desktop_client.json` 静默兼容与直启回归断言。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-shell`: 移除首次启动模式引导与纯远程运行章节，要求桌面壳冷启动直接自动拉起并附着本机宿主、静默兼容旧版 `desktop_client.json`、拒绝已移除的 `--mode` 参数，并收紧最小命令白名单与多节点 `auriga-blob` 上下行表述。
- `desktop-workbench`: 移除「桌面首次启动二选一引导、纯远程无本机视图与多节点会话工作台」旧需求，新增「本机默认直启与多节点分组会话工作台」，同步移除各工作台章节中的首次启动引导弹窗、纯远程空态与一键开启本机入口，保留多节点分组、权限裁剪与零历史会话远程节点新建能力。

## Impact

- **Rust 宿主桌面壳（`crates/host`）**：`build.rs`、`capabilities/main.json`、`src/bin/auri_desktop.rs`、`src/desktop/client_config.rs`、`src/desktop/attached_pipe.rs`、`src/desktop/remote_pool.rs`、`src/desktop/blob_protocol.rs`、`src/desktop/security.rs`、`tests/m3_desktop_shell.rs`、`tests/m4_desktop_multinode_and_remote_mode.rs`、`tests/i01_workbench_full_stack_e2e.rs`。
- **桌面前端工作台（`clients/apps/desktop-workbench` 与 `clients/tests`）**：物理删除 `src/workbench/StartupModeDialog.tsx`；修改 `src/workbench/platform-port.ts`、`src/workbench/workbench-store.ts`、`src/workbench/DesktopWorkbenchApp.tsx`、`src/workbench/layout/WorkbenchShell.tsx`、`src/workbench/layout/index.ts`、`src/workbench/layout/WorkbenchShellPreview.tsx`、`src/workbench/settings/EnvironmentsTab.tsx`、`src/workbench/settings/SettingsModal.tsx`、`src/workbench/settings/SettingsCenterPreview.tsx`、`src/workbench/settings/settings-helpers.ts`、`src/workbench/composer/composer-model.ts`、`src/workbench/mock-transport.ts`、`src/workbench/conversation/ConversationPreview.tsx`、`src/workbench/inspector/InspectorPreview.tsx`、`src/styles/tokens.css` 及对应单测/E2E 测试。
- **架构文档与工程指南**：`docs/architecture/decisions.md`、`docs/architecture/frontend.md`、`docs/architecture/overview.md`、`docs/architecture/platform.md`、`docs/roadmap.md`、`docs/test/ai-ui-qa-guide.md`、`testing/ai-qa/scenarios/workbench-exploratory.md`、`README.md`。
- **零影响范围**：`crates/contract/`、`crates/remote-gateway/`、`packages/contract-client/`（`@auriga/contract-client` 无 `startupMode` 依赖）。

## Exploration

- **已确认产品决策**：用户已在本会话中明确确认采用**彻底移除纯远程模式**方案（含移除 `remote_only`、`--mode` CLI 参数、`startupMode` 配置持久化、`desktop_select_startup_mode` / `desktop_enable_local_host` 与前端纯远程视图），并采用**标准 OpenSpec 变更流程**推进。
- **术语表复核**：已核查 `docs/glossary.md`，无涉及桌面启动模式或纯远程的术语条目，无需修改术语表。
- **ADR 登记计划**：实施时将在 `docs/architecture/decisions.md` 新增 `ADR-0027`（桌面端移除首次启动模式引导与纯远程模式，统一默认直启本机宿主），将 `ADR-0010` 标记为「已被 `ADR-0027` 取代」，并标注 `ADR-0022` 第 1 条「已被 `ADR-0027` 修订」。
- **阻断性未知**：无（已逐一核查 `crates/host`、`clients/apps/desktop-workbench` 与 `openspec/specs/` 全部关联位置）。
