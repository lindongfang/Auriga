# Proposal: 对齐纯粹对接原则精简桌面工作台设置中心与输入坞（FE-01）

## Why

配合后端清退节点级全局并发进程池、二态锁死风控熔断器与后台进程预热机制，桌面工作台需秉持极简留白与零内部概念暴露的设计准则，同步移除三栏工作台（`DesktopWorkbenchApp`）、设置中心（`SettingsModal`）与底部输入坞（`ComposerDock`）中的冗余管控控件及后台 `session_prewarm` 脉冲。本次变更作为 #271 混合双轨演进 Wave 1 前端工作包（GitHub Issue #339），在独立写范围内先行完成桌面 UI 解耦，为 Wave 3（#343 `CLN-01`）物理移除废弃共享协议契约扫清前端消费依赖。

## Success Criteria

- **原始需求与边界硬约束（GitHub Issue #339 `[FE-01]`，Refs #271，承接 #316 / PR #337 三栏总装配基线）**：
  - 所属波次：**Wave 1**（无前置依赖，与同波次 `HD-01`、`HA-01`、`CP-01` 在独立 Git Worktree 零文件冲突并发推进）。
  - 独占写范围（Write Scope）：`clients/apps/desktop-workbench/src/workbench/{DesktopWorkbenchApp.tsx, ops-helpers.ts, settings/*, composer/*}`、`clients/apps/desktop-workbench/src/styles/settings.css`、`clients/tests/unit/*`、`clients/tests/e2e/{workbench-settings-command,workbench-composer,desktop-workbench}.spec.ts`、以及 `openspec/specs/desktop-workbench/spec.md` 与 `testing/suites/desktop-workbench/tests.md`。
  - **边界红线（Non-Goals）**：零修改 `crates/*`、`clients/packages/contract-client/*`、`mock-transport.ts`、`docs/*` 与 `README.md`（已废弃的共享协议类型、Mock 桩残余分支与跨模块文档留待 Wave 3 `CLN-01` 统一物理移除）。
- **SC1（极简化 `Settings -> Harness`、诊断视图与顶栏横幅）**：从 `HarnessesTab.tsx`、`SettingsModal.tsx`、`SettingsCenterPreview.tsx` 与 `settings-helpers.ts` 移除顶部的「全局并发进程池（`4 / 8 / 12 / 16` 预设胶囊、`-/+` 步进器及 `host_concurrency_update` 请求）」卡片、单驱动行内风控熔断状态/手动重置框（`harness_circuit_reset`）以及 `Antigravity` 单租户网关提醒横幅；物理删除 `src/workbench/settings/CircuitBreakerBanner.tsx` 及其导出，并从 `DesktopWorkbenchApp.tsx` 的 `topBanner` 槽位移除熔断告警横幅挂载（完整保留本机/远程断连显式重连横幅、只读作用域提示与状态通知横幅）；同步清理 `DiagnosticsTab.tsx` / `ops-helpers.ts` 中对并发配额、熔断状态与合规提醒的冗余文本拼装，使每个 Harness 卡片收敛为纯粹直观的四要素——**驱动名称与图标、启用/停用开关、`PATH` 自动探测状态（未检测到时提供只读官方终端安装命令复制框）、以及原生可执行路径 `customProgram` 覆写（保留 Windows `.cmd` / `.bat` 内联拦截）**。
- **SC2（下线后台进程预热脉冲）**：物理删除 `src/workbench/composer/prewarm-controller.ts` 及其导出与 `ops-helpers.ts` 中的预热门控辅助函数；移除 `ComposerDock.tsx`、`ComposerPreview.tsx` 与 `DesktopWorkbenchApp.tsx` 中在新建会话挂流后、冷会话主动聚焦或首字输入时发送 `session_prewarm` 的全部副作用，确保新建未发消息、浏览历史、切换冷会话、主动聚焦输入框及连续键入草稿全过程 `session_prewarm` 派发次数严格为 `0`。
- **SC3（跨内核全量门禁与样式/安全合规）**：`npm --prefix clients run check:static`、`npm --prefix clients run test:unit`、`npm --prefix clients run build`、`npm run check:spec` 与 Playwright `chromium` + `webkit` 双内核全量 8 个 E2E 套件（覆盖 `1280×800` 与 `390×600` 双视口）100% 通过；核实 `CircuitBreakerBanner.tsx` 与 `prewarm-controller.ts` 已物理删除且全前端零残留引用，三套主题与宽/窄视口下满足零双轴溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零控制台报错。

## What Changes

- **移除设置中心全局并发池、二态熔断与网关说教控件**：
  - **BREAKING（内部组件接口精简）**：物理删除 `clients/apps/desktop-workbench/src/workbench/settings/CircuitBreakerBanner.tsx` 并从 `settings/index.ts` 移除重导出；从 `DesktopWorkbenchApp.tsx` 与 `SettingsCenterPreview.tsx` 移除 `CircuitBreakerBanner` 挂载、`host_concurrency_update` 与 `harness_circuit_reset` 调用状态。
  - 重构 `HarnessesTab.tsx` 与 `SettingsModal.tsx`：移除全局并发进程池卡片、行内熔断状态与重置按钮、`Antigravity` 单租户网关提醒横幅，保留四要素驱动卡片与 Windows `.cmd` / `.bat` 自定义路径安全拦截；发起 `harness_config_update` 时仅传 `{ harnessId, enabled, customProgram }`。
  - 清理 `settings-helpers.ts` 中的 `GLOBAL_CONCURRENCY_*`、`validateGlobalConcurrencyLimit`、`clampGlobalConcurrencyLimit` 与 `getOpenCircuitHarnesses`；清理 `styles/settings.css` 中废弃的步进器样式 `.aw-stepper*`，并将共享顶栏通知条类名语义化收敛为 `.aw-top-banner*`。
  - 精简 `ops-helpers.ts` 的 `formatDoctorReportText`：仅拼装驱动启用、探测状态、可选路径与版本摘要，移除 `concurrency`、`circuit` 与 `advisory` 冗余拼装（保留 `ALLOWED_HARNESS_DOCTOR_KEYS` 脱敏白名单集合以兼容 Wave 3 清理前的宿主/Mock 诊断载荷）。
- **物理清退输入预热控制器与 `session_prewarm` 调用链**：
  - **BREAKING（内部组件接口精简）**：物理删除 `clients/apps/desktop-workbench/src/workbench/composer/prewarm-controller.ts` 并从 `composer/index.ts` 移除重导出；移除 `ops-helpers.ts` 中的 `SessionPrewarmTrigger`、`DEFAULT_PREWARM_COOLDOWN_MS`、`SessionPrewarmGateInput`、`buildPrewarmScopeKey` 与 `shouldTriggerSessionPrewarm`。
  - 从 `ComposerDock.tsx`、`ComposerPreview.tsx` 与 `DesktopWorkbenchApp.tsx` 移除 `onPrewarm` / `prewarmDebounceMs` / `prewarmCooldownMs`、全局 `Tab` 手势监听及新建会话挂流后、聚焦或键入草稿时的全部 `session_prewarm` 触发分支。
- **同步更新单元/E2E 测试与 `desktop-workbench` 规格**：
  - 更新 `clients/tests/unit/{workbench-ops-inspector,workbench-settings-command,workbench-composer}.test.ts` 与 `clients/tests/e2e/{workbench-settings-command,workbench-composer,desktop-workbench}.spec.ts`，验证已删文件零残留引用、四要素极简 Harness 卡片与零 `session_prewarm` 脉冲。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `desktop-workbench`: 移除桌面端全局并发进程池、顶栏/行内二态风控熔断横幅、单租户合规提醒横幅与后台 `session_prewarm` 预热脉冲，将设置中心「Harness」标签页收敛为四要素极简驱动配置并精简 `host_doctor` 诊断回显拼装。

## Impact

- **前端应用（`@auriga/desktop-workbench`）**：修改 `DesktopWorkbenchApp.tsx`、`ops-helpers.ts`、`settings/{index.ts, settings-helpers.ts, HarnessesTab.tsx, SettingsModal.tsx, SettingsCenterPreview.tsx}`、`composer/{index.ts, ComposerDock.tsx, ComposerPreview.tsx}`、`styles/settings.css`；物理删除 `settings/CircuitBreakerBanner.tsx` 与 `composer/prewarm-controller.ts`。
- **前端测试（`clients/tests/`）**：更新 `unit/{workbench-ops-inspector,workbench-settings-command,workbench-composer}.test.ts` 与 `e2e/{workbench-settings-command,workbench-composer,desktop-workbench}.spec.ts`；全量运行 8 个双内核 E2E 套件确认零退化。
- **零触碰边界**：不修改 `crates/*`、`clients/packages/contract-client/*`、`clients/apps/desktop-workbench/src/workbench/mock-transport.ts`、`docs/*` 与 `README.md`，无新增第三方依赖。

## Exploration

- **用户已确认依据**：用户明确指定在新分支推进 GitHub Issue #339（`[FE-01]`），Issue 正文已冻结独占写范围、四要素卡片设计、物理删除文件清单与双内核验收标准，不存在阻断性未知项。
- **代码树核查与关键边界**：
  - `@auriga/contract-client` 生成的 `HarnessConfigUpdateParams` 中 `maxConcurrentProcesses?: number | null` 已为可选属性，前端提交 `{ harnessId, enabled, customProgram }` 既满足当前 TypeScript 严格模式，又无需在 Wave 3（#343 `CLN-01`）移除该字段时二次修改调用处。
  - Wave 1 期间后端 `host_doctor` 与前端未触碰的 `mock-transport.ts` 返回的 `HarnessDoctorEntry` 仍携带旧并发/熔断字段；因此 `ops-helpers.ts` 保留 `ALLOWED_HARNESS_DOCTOR_KEYS` 白名单键集合确保 `validateDoctorRedaction` 在过渡期不误报，同时在 `formatDoctorReportText` 中彻底移除并发、熔断与合规字段展示拼装。
  - `DesktopWorkbenchApp.tsx` 中的 `host-disconnect-banner`、`remote-disconnect-banner` 与 `workbench-banner` 原先复用了 `settings.css` 的 `.aw-circuit-banner` 样式类（且测试均通过 `data-testid` 定位，零依赖 CSS 类名）；本次统一重命名为 `.aw-top-banner` / `.aw-top-banner-text` / `.aw-top-banner-actions` 并移除专属于并发池的 `.aw-stepper*`。
- **术语表与 ADR 复核**：已核对 `docs/glossary.md` 与 `docs/architecture/decisions.md`；本次为既有桌面工作台前端视图减法精简，不改变平台进程模型、安全信任边界或线协议契约，无需在本工作包新增 ADR（双轨 `HarnessDescriptor` 架构决策按规划由 Wave 3 #343 统一登记）。
