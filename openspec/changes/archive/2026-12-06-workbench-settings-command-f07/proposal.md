# Proposal: 实现弹窗式设置中心与 ⌘K 全局命令面板（F-07）

## Why

基于封板原型（`docs/prototypes/auriga_agent.html`）并承接前置底座 `#308`（`F-01`）与 `#309`（`F-02`），作为 **Wave 2 前端核心模块单（Track F 7/7，对应 GitHub Issue #314）**，构建双栏弹窗式设置中心、顶栏风控熔断横幅与 `⌘K` 全局命令中心，同时保持 Wave 2 四路并行开发零合并冲突边界。

## Success Criteria

- **SC1（双栏设置中心与环境节点 / 2A 网关治理）**：按「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」排序构建双栏弹窗设置中心；支持 `remote_only` 一键开启本机宿主（`desktop_enable_local_host`）、本机守护二次确认停机维护（`host_shutdown`）与重连（`desktop_reconnect_host`）、远程节点专属移除确认（`desktop_remove_remote_node`，仅断本地连接并释放暂存附件租约，零修改远端真实会话）；支持失败关闭配对抽屉（校验 `auriga-pair:v1:`、`https:/wss:` 无参数端点与 64 位十六进制 SPKI SHA-256 指纹，粘贴后立即擦除密码框 DOM 值 `input.value === ""`，可选节点显示名称）；本机远程网关与 2A 设备账本仅对 `local_owner` / `local_admin` 可见（`remote_client` / `remote_notifier` 物理隐藏），支持热启确认弹窗、单次配对码倒计时刷新、待审 2A 请求按 `PairingRequestDecideParams.grantedRole` 确认原角色或单向降级为 `RemoteNotifier`（严禁越权提级并展示 `notifier` 只读受限警示）、以及脱敏推送绑定计数展示与按角色分级二次确认撤销（DOM 严禁暴露原始 HPKE 公钥或 `pt_*`）。
- **SC2（Harness 全局并发进程池与风控熔断横幅）**：顶部「全局并发进程池」卡片展示活跃根会话进程数 `X / globalMax`，提供 `4 / 8(默认) / 12 / 16` 预设与 `1..=16` 步进器保存（`host_concurrency_update`）；驱动列表回显环境变量 `PATH` 自动识别路径（未检测到时展示只读官方终端安装命令复制框，严禁内置安装/更新按钮或自定义凭证输入），展开区仅保留 `customProgram` 配置并内联拦截 Windows `.cmd` / `.bat`；开启本机远程网关时在 `Antigravity` 行展示单租户合规提醒；仅当任一启用驱动 `circuitState === "open"` 时在行内及工作台主顶栏下方展示脱敏风控告警横幅与「手动重置熔断」按钮（`harness_circuit_reset`）。
- **SC3（维护诊断三卡片、会话/外观/快捷键与 `⌘K` 全局命令中心）**：维护与诊断包含 `host_doctor` 系统健康自检卡（含脱敏白名单校验）、支持本机/远程节点切换的 `storage_stats` + 二次确认 `storage_compact_cold` 冷态瘦身卡（`remote_client` 可访问存储账单但隐匿物理路径与本机运维项）、以及强制校验物理绝对路径（拦截 `~` 与相对路径）的 `host_backup_create` `.auribak` 备份卡与只读 `auri backup restore` 终端恢复命令；提供会话与权限、外观与排版（三主题与展示密度）、平台自适应快捷键三页；`⌘K` 命令中心支持键盘上下导航跳转会话（含已归档会话自动切筛选）、打开工作区源码（跳过二进制文件，已删文件直达 `Split` 视图）、切换主题/展示密度与设置页。
- **SC4（四级 `AccessScope` 权限裁剪与响应式防溢出）**：四级连接权限范围（`local_owner` / `local_admin` / `remote_client` / `remote_notifier`）按规则严格裁剪设置标签、控制操作与命令中心条目；宽屏 `1280×800` 与窄屏 `390×600` 视口下设置弹窗与命令中心均零横向溢出。
- **SC5（并行防冲突与静态安全红线）**：代码严格限定在独占目录 `src/workbench/settings/`、`src/workbench/modals/CommandCenterModal.tsx`（及同目录辅助模块）、`src/styles/settings.css` 及对应单测/E2E，仅在 `src/app.tsx` 最小化增加 `?settings-preview=1` 独立预览分支（不修改旧 `DesktopWorkbenchApp.tsx`，不删除旧 `HostOpsPanel.tsx` / `NodeStoragePanel.tsx`，不修改 `crates/*` 与 `@auriga/contract-client`）；静态门禁验证原生 `<select>` 为 `0`、零 `innerHTML`、遵守 `styles -> components -> workbench` 单向导入与 SolidJS 无解构规则。
- **SC6（自动化测试与双内核验收）**：Vitest 覆盖失败关闭配对码解析器、物理绝对路径校验器、Windows `.cmd/.bat` 拦截、全局并发池范围、四级权限裁剪、2A 最小权限降级规则与 `⌘K` 命令筛选；Playwright `chromium` + `webkit` 双内核全绿验证环境节点、2A 降级审批与分级撤销、全局进程池、维护三卡片、`⌘K` 跳转及四级 `AccessScope` 权限裁剪（`390×600` 零溢出），且既有 `desktop-smoke`、`desktop-workbench` 与 `workbench-shell` 全量零退化。

## What Changes

- **独占设置中心与风控熔断横幅（`clients/apps/desktop-workbench/src/workbench/settings/`）**：
  - 新增纯逻辑与权限校验器 `settings-helpers.ts`、`SettingsModal.tsx`、`EnvironmentsTab.tsx`、`PairingDrawer.tsx`、`LocalGatewaySection.tsx`、`HarnessesTab.tsx`、`PolicyTab.tsx`、`AppearanceTab.tsx`、`ShortcutsTab.tsx`、`DiagnosticsTab.tsx`、`CircuitBreakerBanner.tsx`、`SettingsCenterPreview.tsx` 与 `index.ts`。
- **独占 `⌘K` 全局命令中心（`clients/apps/desktop-workbench/src/workbench/modals/`）**：
  - 新增 `CommandCenterModal.tsx` 与纯模型辅助 `command-center-model.ts`。
- **独占设置样式（`clients/apps/desktop-workbench/src/styles/settings.css`）**：
  - 实现双栏设置弹窗、卡片/开关/步进器、网关设备列表、熔断告警横幅与命令中心样式，并满足 `390×600` 窄视口零溢出与零 `backdrop-filter: blur()`。
- **最小化独立预览入口（`clients/apps/desktop-workbench/src/app.tsx`、`clients/apps/desktop-workbench/tsconfig.json`）**：
  - 在 `app.tsx` 增加 `?settings-preview=1` 条件分支挂载 `SettingsCenterPreview`，不改动旧工作台根入口；在 `tsconfig.json` 纳入新建纯逻辑辅助文件编译检查（如需要）。
- **测试资产（`clients/tests/`）**：
  - 新增 `clients/tests/unit/workbench-settings-command.test.ts` 与 `clients/tests/e2e/workbench-settings-command.spec.ts`。

## Capabilities

### New Capabilities
无

### Modified Capabilities
- `desktop-workbench`: 新增弹窗式设置中心（六标签双栏架构、环境节点与本机 2A 网关降级治理、Harness 全局并发进程池与熔断横幅、维护诊断三卡片与绝对路径备份校验）及 `⌘K` 全局命令中心规范。

## Impact

- **直接产物目录**：`clients/apps/desktop-workbench/src/workbench/settings/*`、`clients/apps/desktop-workbench/src/workbench/modals/*`、`clients/apps/desktop-workbench/src/styles/settings.css`、`clients/apps/desktop-workbench/src/app.tsx`、`clients/tests/unit/workbench-settings-command.test.ts`、`clients/tests/e2e/workbench-settings-command.spec.ts`。
- **共享与上游依赖**：消费 F-01 底座（`tokens.css` / `theme.ts` / `WorkbenchShell` / `EscapeStackProvider` / `<Icon />` / `<DriverIcon />`）、F-02 状态契约与 `mock-transport.ts` 协议桩、以及 `@auriga/contract-client` C-01/C-02 导出类型（零修改这些共享或上游包）。
- **后续集成关系**：旧 `HostOpsPanel.tsx` / `NodeStoragePanel.tsx` 物理清退与正式 `DesktopWorkbenchApp.tsx` 根入口切换保留至后续集成单 `#316`（`I-01`），因此本变更在增量规格中仅使用 `## ADDED Requirements`，不提前移除旧规格条款。

## Exploration

- **已确认工程决策**：
  - 独立验证预览沿用 F-01 `?shell-preview=1` 先例，使用 `/?settings-preview=1` 挂载 `SettingsCenterPreview`，支持基于 `mock-transport.ts` 的双内核 E2E 闭环，零触碰 `DesktopWorkbenchApp.tsx`。
  - 共享 `ops-helpers.ts` 中的旧 `validateBackupOutputPath` 被既有单测 `workbench-ops-inspector.test.ts` 依赖，本次在独占模块 `settings-helpers.ts` 提供严格物理绝对路径校验器 `validatePhysicalAbsoluteBackupPath`，不破坏既有单测或制造合并冲突。
  - `mock-transport.ts` 已在 `origin/main`（C-01/F-02 合入后）完整支持 `pairing_request_decide.grantedRole`、`host_concurrency_update`、`harness_circuit_reset`、`storage_stats`、`storage_compact_cold`、`host_doctor`、`host_backup_create` 等指令，本变更在 `SettingsCenterPreview` 内封装所需测试钩子与预览节点状态，无需改动共享 `mock-transport.ts`。
- **术语表与 ADR 复核**：已核对 `docs/glossary.md`（使用「能力凭证令牌」「响应式通信三原语」「热插拔远程协议网关」标准术语）及 `docs/architecture/decisions.md`（严格遵守 ADR-0016 备份离线终端恢复确认红线、无原生 `<select>` 与零 `innerHTML` 红线），无需新增 ADR。
