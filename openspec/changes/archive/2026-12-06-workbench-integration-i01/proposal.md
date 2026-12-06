# Proposal: 三栏工作台根入口总装配、旧面板清退、探针新剧本与全栈双内核联调收口（I-01）

## Why

Wave 1～3 的纯后端轨（`#301`–`#307`、`#315`）与纯前端模块轨（`#308`–`#314`）已全部合入 `main`。作为本次工作台重构与混合双轨演进的 **Wave 4 全栈总装配与收口单（Track I 唯一收官单，对应 GitHub Issue #316）**，需要保持 SolidJS 技术栈不变，严格参照封板原型 `docs/prototypes/auriga_agent.html` 将正式工作台根入口 `DesktopWorkbenchApp.tsx` 切换为全新三栏 IDE 架构、物理清退已下线的旧版面板组件、扩展 `auri probe` 确定性探针剧本，并完成真实宿主管道与 Chromium/WebKit 双内核全栈总验收。

## Success Criteria

- **SC1（参照原型的 SolidJS 三栏工作台根入口总装配）**：前端技术栈保持 SolidJS + 严格模式 TypeScript + `@kobalte/core` + 纯本地分模块 CSS 语义 Token 不变；重写精简 `DesktopWorkbenchApp.tsx`，严格参照 `docs/prototypes/auriga_agent.html` 整页布局与交互基线（默认主题 `obsidian`，精简顶栏仅保留左栏开关 + Auriga 品牌 + 居中 `⌘K` 搜索触发器 + 右栏开关，`topBanner` 槽位承接风控熔断横幅、断连重连提示与只读/状态横幅），基于 `WorkbenchShell`（`F-01`）与 `createWorkbenchStore`（`F-02`）正式串联左栏三级会话树与四类受控生命周期弹窗（`F-03`）、中央共用时间线画布（`F-04`）、底部悬浮弹性 `ComposerDock`（`F-05`）、右栏文件/子 Agent 检视面板与双栏只读源码/Split Diff 审阅窗 + 子 Agent 协同工作台（`F-06`），以及弹窗式六标签设置中心与 `⌘K` 命令中心（`F-07`）。
- **SC2（桌面生命周期守护完整贯通与旧面板物理清退）**：正式根入口 `/` 100% 贯通首次启动二选一引导（`StartupModeDialog`）、活跃关窗拦截确认（`CloseGuard`）、断连状态提示与显式重连、`RawInspectorDrawer` 原始载荷检视与 `RemoteNotifier` 受限分流；物理删除旧版 `ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx` 与已被 `SettingsModal`+`PairingDrawer` 替代的 `RemotePairingModal.tsx`（并同步清理 `tokens.css` 与源码中已废弃的旧面板/旧布局死引用及样式选择器），同时完整保留 `src/app.tsx` 既有独立预览验证入口（`?smoke=1` 与各模块 `*-preview=1`）。
- **SC3（`auri probe` 确定性探针剧本与能力扩展）**：在零外部 AI 凭据、零外部二进制、零外网访问与默认回环 `127.0.0.1:0` 隔离前提下，扩展 `crates/host/src/probe_harness.rs` 与 `crates/host/src/bin/auri.rs`：暴露完整确定性 `HarnessCapabilities`（模型列表、推理强度、`permissionModes`、`supportsSteer`、`supportsFork`）与运行时 `set_session_config`；新增 `[PROBE_PLAN_CHECKLIST]`（多步进度更新与快照回放）与 `[PROBE_ELICITATION]`（多题结构化提问挂起、单次裁决 `response_committed` 屏障与取消/并发竞态幂等收敛）确定性剧本；在隔离探针工作区自动准备 `<=128 KiB` 内联样本与 `>128 KiB` Blob 旁路样本文件用于工作区只读文件列表/源码与基线读取验证，并同步扩展就绪 JSON `scenarios`。
- **SC4（真实附着管道与多节点模拟网关全栈联合验证）**：在真实守护进程附着通道（`AttachedOwnerPipe`）与多节点模拟网关下完成 Rust 端到端联合验收，覆盖会话重命名（`session_rename`）、Git Worktree 隔离创建/Fork 挂载/按需回收、动态模型与权限模式切换（`session_config_update`）、`PlanChecklist` 进度更新与回放、多题 `ElicitationCard` 挂起与裁决继续、工作区只读文件列表/源码与基线读取（明确覆盖 `<=128 KiB` 内联与 `>128 KiB` `ws-*` Blob 旁路）、2A 待审配对最小权限角色降级（`client -> notifier`）与越权提级拦截（`notifier -> client`），以及节点级全局并发进程池（默认 8、动态调参及闲置驱逐）闭环。
- **SC5（双内核 E2E 迁移、文档同步与全量门禁全绿）**：全面升级 `clients/tests/e2e/desktop-workbench.spec.ts` 在 Playwright `chromium` + `webkit` 双内核（同时覆盖 `1280×800` 标准三栏视口与 `390×600` 窄视口抽屉自适应）完整验证新工作台全链路交互与零溢出/零 `innerHTML`/零原生 `<select>`/零 `backdrop-filter: blur()`；同步更新 `docs/architecture/frontend.md`、`openspec/specs/desktop-workbench/spec.md`、`openspec/specs/host-daemon/spec.md` 与 `README.md`；`npm run check`（含 `check:spec`、`check:web`、`check:rust`）与 `cargo deny check --locked`（如环境具备）全绿，且确认旧面板文件物理移除无残留死引用。

## What Changes

- **桌面工作台根入口重构与旧面板清退（`clients/apps/desktop-workbench`）**：
  - **BREAKING（内部旧组件清退与根页面结构切换）**：重写 `src/workbench/DesktopWorkbenchApp.tsx`，按 `docs/prototypes/auriga_agent.html` 总装配 `F-01..F-07` 全套模块并默认使用 `obsidian` 主题；
  - 物理删除 `ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx` 与 `RemotePairingModal.tsx`，清理 `src/styles/tokens.css` 遗留废弃选择器（保留 `DesktopSmokeApp`、`ExternalPreviewList`、`WorkbenchShellPreview` 徽标、通用确认弹窗、启动引导与 `RawInspectorDrawer` 样式）；
  - 按需补齐 `mock-transport.ts` 以便全链路 E2E 覆盖 `<=128 KiB` 内联与 `>128 KiB` Blob 旁路、多题 `Elicitation`、`PlanChecklist`、Worktree 与 2A 角色降级。
- **探针驱动与 CLI 剧本扩展（`crates/host`）**：
  - 扩展 `crates/host/src/probe_harness.rs`：补充 `HarnessCapabilities`、`set_session_config`、`prompt_with_effort`、`steer`、`PROBE_TRIGGER_PLAN_CHECKLIST` 与 `PROBE_TRIGGER_ELICITATION`；
  - 扩展 `crates/host/src/bin/auri.rs`：`auri probe` 初始化隔离工作区确定性示例文件并扩展就绪 JSON `scenarios`。
- **全栈测试与文档同步（`clients/tests`、`crates/host/tests`、`docs/`、`README.md`）**：
  - 全面迁移升级 `clients/tests/e2e/desktop-workbench.spec.ts`；
  - 扩展 `crates/host/tests/m5_probe_and_cross_client_e2e.rs` 并补充 `AttachedOwnerPipe` + 多节点网关全栈联合集成测试；
  - 更新 `docs/architecture/frontend.md` 与 `README.md`。

## Capabilities

### New Capabilities
无

### Modified Capabilities
- `desktop-workbench`: 新增三栏 IDE 桌面工作台根入口总装配与旧面板物理清退规范，并同步修订既有会话管理、外部会话懒加载、设置中心/诊断备份/网关 2A 治理与 `agy` 熔断运维条款中的旧面板与旧入口表述。
- `host-daemon`: 扩展 `auri probe` 确定性模拟协议探针能力声明、运行时配置切换、`PlanChecklist` 与多题 `Elicitation` 剧本及探针隔离工作区文件读取支撑，同步更新就绪 JSON `scenarios` 契约。

## Impact

- **前端影响面**：`clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx`、`mock-transport.ts`、`styles/tokens.css`、删除 `ExternalSessionsPanel.tsx` / `HostOpsPanel.tsx` / `NodeStoragePanel.tsx` / `RemotePairingModal.tsx`、`clients/tests/e2e/desktop-workbench.spec.ts`（保留所有 `*-preview=1` 与 `?smoke=1` 入口零退化）。
- **后端影响面**：`crates/host/src/probe_harness.rs`、`crates/host/src/bin/auri.rs`、`crates/host/tests/m5_probe_and_cross_client_e2e.rs` 与全栈联合集成测试；零修改 `crates/contract`、`crates/platform`、`crates/control-plane`、`crates/transcript`、`crates/harness-driver`、`crates/remote-gateway` 及 `@auriga/contract-client`。
- **文档影响面**：`docs/architecture/frontend.md`、`README.md`、归档时同步 `openspec/specs/{desktop-workbench,host-daemon}/spec.md` 与 `testing/suites/{desktop-workbench,host-daemon}/tests.md`。

## Exploration

- **已确认用户决策与技术边界**：
  - 用户明确确认“前端技术栈 SolidJS 保持不变，参照原型（`docs/prototypes/auriga_agent.html`），推进 Issue #316”，且已确认 15 项前置依赖全数合入 `origin/main`（`c099437f`）。
  - 保持零外部 CDN（Tailwind/Lucide CDN 仅原型静态文件使用，正式工程继续使用本地 CSS 语义 Token、受控内联 `<Icon />` / `<DriverIcon />` 与 `@kobalte/core` 无头原语）、零 `innerHTML`、零原生 `<select>`、零 `backdrop-filter: blur()`。
  - `src/app.tsx` 既有 `?smoke=1` 与各模块 `*-preview=1` 路由完整保留，确保已有 7 个独立 E2E 套件不因根入口切换而失效。
  - `Runtime` 核查确认 `crates/host/src/runtime.rs` 已在装配阶段为 `HeadlessHost`（含 `probe_harness` 模式）自动挂载真实 `HostWorkspaceFsAdapter`，因此 `auri probe` 只读工作区文件列表与源码读取能力天然复用统一控制面与沙箱实现。
- **术语表与 ADR 复核**：已核对 `docs/glossary.md` 与 `docs/architecture/decisions.md`（遵循 ADR-0006、ADR-0016、ADR-0017、ADR-0018、ADR-0022、ADR-0025），本次为既有前端底座与探针总装配收口，不改变平台拓扑、协议帧格式或信任边界，无需新增 ADR。
