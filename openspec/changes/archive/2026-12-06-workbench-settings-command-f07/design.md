# Design: 弹窗式设置中心与 ⌘K 全局命令面板（F-07）

## Context

`origin/main` 已合入 `F-01`（三主题令牌 `tokens.css` / `theme.ts`、可拖拽三栏壳层 `WorkbenchShell`、全局 LIFO `EscapeStackProvider`、受控矢量图标库 `src/components/ui/`）与 `F-02`（多节点 `workbench-store.ts` 与完备的 `mock-transport.ts` 协议桩），且 `src/styles/settings.css` 已预留给 `F-07` 独占维护。

本变更对应 Issue #314（Wave 2 Track F 7/7），需求动机与边界见 `proposal.md`。为保障 Wave 2 四路并行零冲突且不破坏既有 E2E 绿灯，全部新增界面与逻辑集中在独占目录 `src/workbench/settings/`、`src/workbench/modals/` 与 `src/styles/settings.css`，并通过 `/?settings-preview=1` 提供独立双内核验收视图，待 `#316`（`I-01`）统一完成旧面板清退与正式根入口切换。

## Goals / Non-Goals

**Goals:**
- 按封板原型与 Issue #314 交付双栏弹窗式 `SettingsModal`（6 标签有序排列）、工作台顶栏下方 `CircuitBreakerBanner`、以及 `CommandCenterModal`。
- 把全部校验、权限裁剪、脱敏断言与命令索引过滤沉淀到零 DOM 耦合的纯函数层（`settings-helpers.ts`、`command-center-model.ts`），支撑高覆盖 Vitest 单测。
- 严格遵守工作台安全防线：零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零解构 `props`、粘贴配对码立即清零 DOM 密码框 `input.value`、DOM 零出现原始 HPKE 公钥与 `pt_*`、遵守 `styles -> components -> workbench` 单向导入。

**Non-Goals:**
- 不修改 `DesktopWorkbenchApp.tsx`，不删除或重构 `HostOpsPanel.tsx` / `NodeStoragePanel.tsx` / `RemotePairingModal.tsx`。
- 不修改 `crates/*` Rust 源码及 `clients/packages/contract-client/*`（不改变现有 `WorkspaceFileEntryWire` 等协议类型定义）。
- 不修改 `workbench-store.ts` 或 `mock-transport.ts` 核心共享文件（若预览需额外测试控制，只在 `SettingsCenterPreview.tsx` 内封装适配）。

## Decisions

### 1. 目录职责与外部接入契约（跨工作包冻结接口）

- **`clients/apps/desktop-workbench/src/workbench/settings/`**：
  - `settings-helpers.ts`：纯逻辑、常量、校验器与 `AccessScope` 裁剪矩阵。
  - `SettingsModal.tsx`：双栏弹窗外框（左侧导航分组 + 窄屏 `<640px` 顶部 tab 条 + 右侧主内容），注册 `useEscapeHandler`（层级 `"modal"`）。
  - `EnvironmentsTab.tsx`：环境节点列表、本机启停（`desktop_enable_local_host` / `host_shutdown` / `desktop_reconnect_host`）、远程移除（`desktop_remove_remote_node`）、内嵌 `PairingDrawer.tsx` 与 `LocalGatewaySection.tsx`。
  - `PairingDrawer.tsx`：失败关闭配对抽屉（注册 `"modal_substate"` Escape 拦截），粘贴/输入 `auriga-pair:v1:` 后立即擦除 `<input type="password">` DOM 值，保留脱敏预览与可选节点显示名称输入。
  - `LocalGatewaySection.tsx`：本机远程网关热启确认弹窗、单次配对码倒计时与刷新（`RemotePairingCodeResult.pairingToken` 严禁写入任何 DOM 文本或属性）、2A 待审请求审批弹窗（支持 `client -> client | notifier` 单向降级与 `notifier` 禁提级警示）、已授权设备脱敏绑定计数与按角色分级撤销弹窗（各二次确认弹窗均注册 `tier: "modal_substate"`）。
  - `HarnessesTab.tsx`：全局并发进程池（`4/8/12/16` 预设 + `1..=16` 步进器 + `host_concurrency_update`）、驱动列表（`PATH` 回显、未检测时只读官方安装命令复制框、展开区 `customProgram` 防 `.cmd/.bat` 拦截、网关开启时 `Antigravity` 单租户提醒、行内风控熔断重置）。
  - `PolicyTab.tsx`、`AppearanceTab.tsx`、`ShortcutsTab.tsx`：新会话默认权限模式与默认 Worktree、三主题与展示密度、平台自适应快捷键表。
  - `DiagnosticsTab.tsx`：`host_doctor` 脱敏自检卡、支持节点切换的 `storage_stats` + 二次确认 `storage_compact_cold` 卡、强制校验物理绝对路径的 `host_backup_create` 卡与只读终端恢复命令。
  - `CircuitBreakerBanner.tsx`：仅接收当前启用驱动配置与权限状态，当且仅当存在 `h.enabled && h.circuitState === "open"` 时渲染脱敏横幅与「手动重置熔断」动作。
  - `SettingsCenterPreview.tsx`：挂载于 `/?settings-preview=1` 的完整可交互预览与 E2E 验收入口（使用 `WorkbenchShell` + `EscapeStackProvider` + `createMockWorkbenchTransport`），不修改 `DesktopWorkbenchApp.tsx`。当预览切换为 `remote_notifier` 时，`WorkbenchShell` 原生隐藏顶栏命令触发器与屏蔽全局 `⌘K`，`SettingsCenterPreview` 仅通过 `WorkbenchShell` 的 `restrictedView` 插槽内受控预览按钮触发受限设置/命令中心对照视图，绝不绕过壳层原生受限防线。
  - `index.ts`：对外导出 `SettingsModal`、`CircuitBreakerBanner`、`SettingsCenterPreview` 与纯逻辑辅助 API。
- **`clients/apps/desktop-workbench/src/workbench/modals/`**：
  - `command-center-model.ts`：纯逻辑命令构建器、过滤与键盘索引步进器。
  - `CommandCenterModal.tsx`：`⌘K` / `Ctrl+K` 全局命令中心弹窗，注册 `useEscapeHandler`（层级 `"modal"`）。

### 2. 四级 `AccessScope` 权限裁剪矩阵

| 能力项 | `local_owner` | `local_admin` | `remote_client` | `remote_notifier` / `unknown` |
| --- | --- | --- | --- | --- |
| 环境节点（远程配对/查看节点） | 完整管理 | 完整管理 | 仅查看节点与远程连接项 | 物理隐藏设置入口/仅受限只读提示 |
| 本机宿主启停 / `2A` 网关与设备账本 | 显示并可操作 | 显示并可操作 | 物理隐藏 | 物理隐藏 |
| `Harness` 配置与全局并发进程池 | 显示并可操作 | 显示并可操作 | 隐藏标签页 | 物理隐藏 |
| 会话与权限 / 外观 / 快捷键 | 显示并可操作 | 显示并可操作 | 仅保留本地偏好（外观/快捷键；权限配置只读或隐藏） | 仅外观与快捷键（或隐藏会话权限） |
| 维护诊断：`host_doctor` & `host_backup_create` | 显示并可操作 | 显示并可操作 | 物理隐藏 | 物理隐藏 |
| 维护诊断：`storage_stats` & `storage_compact_cold` | 完整展示（含物理路径） | 完整展示（含物理路径） | 允许查看存储账单与瘦身，**隐匿物理路径** | 物理隐藏 |
| `⌘K` 命令中心：会话跳转 & 工作区源码 | 允许 | 允许 | 允许 | 物理隐藏会话与源码条目 |

注：针对 `remote_notifier`，受限终端本身处于 `RemoteNotifier` 审批视图，命令中心仅保留主题/外观/快捷键等无会话敏感信息的本地操作（且在设置中心仅展示非敏感本地偏好或明确受限提示，严禁任何本机运维与会话控制泄漏）。

### 3. 核心纯逻辑校验规程（零正则回溯风险与失败关闭）

1. **配对码解析与 DOM 擦除（`parseFailClosedPairingCode`）**：
   - 仅接受 `auriga-pair:v1:` 前缀 + URL-safe Base64 JSON。
   - `url` 必须能被标准 `URL` 解析，协议严格为 `https:` 或 `wss:`，且 `parsed.search === "" && parsed.hash === "" && parsed.hostname.length > 0`。
   - `nodeId` 与 `pairingToken` 必须为非空字符串；`spkiSha256` 必须匹配 `/^[0-9a-f]{64}$/`（小写归一化后检验）。
   - 返回给 UI 状态的预览对象**剔除 `pairingToken`**；`PairingDrawer` 通过 `onInput` / `onPaste` 捕获输入，无论解析成功、用户提交配对，还是检测到携带 `auriga-pair:v1:` 前缀的非法配对码（失败关闭拦截）或 `onPaste` 事件，均立即将 `<input type="password">` DOM 节点的 `value` 赋值为 `""` 并同步清空受控输入信号，仅在 JS 局部闭包信号中保留单次已校验通过的待提交配对码并在提交/取消/关闭时清空引用。同时 `LocalGatewaySection` 严禁将 `RemotePairingCodeResult.pairingToken` 渲染到任何 DOM 文本、属性或日志中。
2. **2A 最小权限角色降级（`validatePairingGrantRole`）**：
   - 若请求申请角色 `requestedRole === "client"`：允许授予 `"client"` 或降级为 `"notifier"`。
   - 若请求申请角色 `requestedRole === "notifier"`：仅允许授予 `"notifier"`；尝试传 `"client"` 一律拒绝并报错。
   - 若任一方为 `"unknown"`：一律失败关闭拒绝。
3. **Windows `.cmd` / `.bat` 拦截（`validateCustomProgramPath`）**：
   - 空字符串视为合法（回退 `PATH` 自动探测）。
   - 含控制字符 `[\0\r\n]` 直接拦截。
   - 去除首尾空白及成对双/单引号后，若匹配 `/\.(cmd|bat)$/i`，明确拦截并提示无 Shell 执行模式下仅支持原生可执行文件（如 `.exe`）。
4. **物理绝对路径校验（`validatePhysicalAbsoluteBackupPath`）**：
   - 拒绝空串、空字节/换行、以及以 `/` 或 `\` 结尾的目录路径。
   - 显式拦截 `~`（精确 `"~"` 或 `~/...` 或 `~\...`），明确告知后台守护不经 Shell 展开波浪号。
   - 合法绝对路径仅限三类：
     1. POSIX 物理绝对路径：`/^\/(?!\/).+/`（排除 `//` 前缀与根目录 `/`）；
     2. Windows 盘符绝对路径：`/^[A-Za-z]:[\\/].+/`（自然拦截 `C:foo.auribak` 盘符相对路径与纯文件名）；
     3. Windows UNC 绝对路径：`/^\\\\[^\\/]+\\[^\\/]+\\.+/`。
   - 其余任何相对路径（`./...`、`../...`、`backups/...`）全部拦截。
5. **命令中心源码过滤与已删文件视图路由（`buildCommandCenterItems`）**：
   - 由于协议 `WorkspaceFileEntryWire` 仅含 `{ path, changeKind, additions, deletions }`，本组件消费的 `CommandCenterWorkspaceFile` 兼容扩展可选 `isBinary?: boolean | null`；过滤规则优先检查 `file.isBinary === true`，若缺省则通过常见二进制扩展名白名单兜底判断不误杀常规文本文件；一旦判定为二进制文件，直接跳过不入列表。
   - 对保留的源码条目：当 `file.changeKind === "deleted"` 时，触发回调固定传 `mode = "split"`；否则传 `mode = "source"`。

### 4. LIFO `Escape` 焦点栈分层约定

- `SettingsModal` 自身打开时注册 `{ id: "settings-modal", tier: "modal", onEscape: closeSettings }`。
- `CommandCenterModal` 打开时注册 `{ id: "command-center-modal", tier: "modal", onEscape: closeCommandCenter }`。
- 设置中心内部的 `PairingDrawer`、网关热启确认弹窗、2A 审批弹窗、设备撤销确认弹窗、守护停机/远程移除/冷态瘦身二次确认等子浮层，各自独立注册 `tier: "modal_substate"`。因为 `escape-stack.ts` 在同优先级内按后入先出执行且高优先级（`modal_substate`）严格先于低优先级（`modal`），用户按 `Esc` 时先收起内部确认弹窗或配对抽屉，再按 `Esc` 才关闭外层 `SettingsModal`，绝不误触关闭底层会话或打断运行回合。

### 5. `SettingsCenterPreview` 无冲突预览架构

- 为在不改动 `mock-transport.ts` 共享代码的前提下让 Playwright 测试全部场景（如驱动熔断 `open`、添加 `client` 与 `notifier` 2A 待审请求、切换 `remote_only` 与四种 `AccessScope`、查看包含已归档会话/二进制文件/已删文件的工作区列表），`SettingsCenterPreview.tsx` 通过一个轻量传输包装器包装 `createMockWorkbenchTransport`（透传全部标准 `CommandPayload` 至内存 Mock 宿主，同时在测试需要注入“启用驱动 `circuitState: 'open'`”或“额外待审 `client`/`notifier` 2A 请求”与“预览 `remote_only` 开启本机/重连/移除节点状态”时提供干净的预览层状态叠加与回调记录区）。

## Risks / Trade-offs

- **WebKit 下 `<input type="password">` 粘贴事件差异** → `PairingDrawer` 同时监听 `onInput` 与 `onPaste`，在事件处理微任务与同步回调中读取值并立即重置 DOM `el.value = ""`，并在 Playwright `chromium` + `webkit` 下同时实测验证 `input.value === ""`。
- **并行期与现有 `ops-helpers.ts` 校验函数差异** → `ops-helpers.ts` 旧 `validateBackupOutputPath` 仍被旧单测 `workbench-ops-inspector.test.ts` 断言依赖，本变更不改动 `ops-helpers.ts`，而在独占 `settings-helpers.ts` 新增 `validatePhysicalAbsoluteBackupPath`，待 `#316 I-01` 清退旧面板后再合并清理。
- **`390×600` 窄屏双栏设置弹窗横向溢出风险** → `@media (max-width: 639px)` 隐藏桌面左侧导航列、展示顶部紧凑横滑标签栏，并确保所有卡片、指纹等宽块与命令栏使用 `min-width: 0; overflow-wrap: anywhere` 或横向滚动包裹容器而非撑宽根视图。
