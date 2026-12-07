# Design: 对齐纯粹对接原则精简桌面工作台设置中心与输入坞（FE-01）

## Context

桌面三栏工作台基线（`I-01` / PR #337）已在 `DesktopWorkbenchApp.tsx` 中串联设置中心（`SettingsModal`）与弹性输入坞（`ComposerDock`）。按照 #271 混合双轨演进的「纯粹对接、零干预原生运行」原则，后端正在同波次（Wave 1：`HD-01` #338、`HA-01` #340、`CP-01` #341）清退节点级全局并发进程池、二态风控熔断器与后台进程预热机制，并计划在 Wave 3（`CLN-01` #343）统一物理移除共享协议契约（`auriga-contract` / `@auriga/contract-client`）及 `mock-transport.ts` 中的废弃类型与桩分支。需求背景与验收判据见 `proposal.md`。

## Goals / Non-Goals

**Goals:**
- 在严格不触碰 `crates/*`、`@auriga/contract-client` 与 `mock-transport.ts` 的前提下，彻底解除桌面工作台对 `host_concurrency_update`、`harness_circuit_reset` 与 `session_prewarm` 三类指令及废弃字段的前端运行时消费。
- 物理删除 `src/workbench/settings/CircuitBreakerBanner.tsx` 与 `src/workbench/composer/prewarm-controller.ts`，清理全部导出、辅助函数与废弃样式，确保源码与构建产物零残留死引用。
- 将 `HarnessesTab.tsx` 收敛为纯粹的四要素卡片（驱动名称与图标、启用/停用开关、`PATH` 自动探测与只读安装命令复制框、`customProgram` 覆写及 `.cmd`/`.bat` 拦截），并精简 `ops-helpers.ts` 诊断文本拼装。
- 更新单元测试与双内核 E2E 套件，确保全量 8 个 Playwright 套件在 `chromium` + `webkit` 及 `1280×800` / `390×600` 双视口下 100% 全绿。

**Non-Goals:**
- 不修改 `crates/*`、`schemas/protocol/v1/*`、`clients/packages/contract-client/*` 或 `clients/tests/contract-types.test.ts`（留待 Wave 3 `CLN-01`）。
- 不修改 `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`、`docs/*` 或 `README.md`，确保与 Wave 1 其余并发工作树合入 `main` 时零文件冲突。
- 不改变设置中心六标签页顺序、四级 `AccessScope` 权限裁剪矩阵、2A 最小权限角色降级治理、多节点冷态存储瘦身、物理绝对路径备份校验以及 `ComposerDock` 的能力门控、`@` 引用浮层、附件租约与排队/转向行为。

## Decisions

### D1. 设置中心 `HarnessesTab` 四要素收敛与契约过渡期前向兼容

- **组件与状态瘦身**：
  - 物理删除 `src/workbench/settings/CircuitBreakerBanner.tsx`，从 `src/workbench/settings/index.ts` 移除其导出。
  - `HarnessesTabProps` 收敛为 `{ harnesses, busy, focusHarnessId?, onUpdateHarnessConfig }`，移除 `globalMaxConcurrentProcesses`、`activeRootProcesses`、`remoteGatewayEnabled`、`resettingHarnessId`、`onSaveGlobalConcurrency` 与 `onResetCircuit`；`SettingsModalProps`、`DesktopWorkbenchApp.tsx` 与 `SettingsCenterPreview.tsx` 同步移除对应 props、signals 与事件处理函数。
  - `HarnessesTab.tsx` 移除顶部「全局并发进程池」卡片（`global-concurrency-card`）、驱动行内风控熔断徽章/告警框（`harness-circuit-badge-*` / `harness-inline-circuit-*`）及 `Antigravity` 单租户合规提醒框（`agy-single-tenant-advisory`）；每个驱动卡片仅保留名称与 `<DriverIcon>`、启用/停用开关、`PATH` 探测路径回显（未检测到时展示只读官方安装命令与复制按钮）、以及可展开的 `customProgram` 原生路径输入框（保留 `validateCustomProgramPath` 对控制字符及大小写/引号包裹 `.cmd`/`.bat` 的内联阻断）。
- **跨波次契约兼容**：
  - `@auriga/contract-client` 中 `HarnessConfigUpdateParams.maxConcurrentProcesses` 已为可选属性（`number | null | undefined`）；`DesktopWorkbenchApp.tsx` 与 `SettingsCenterPreview.tsx` 调用 `harness_config_update` 时仅发送 `{ harnessId, enabled, customProgram }`，既通过当前严格类型检查，又天然适配 Wave 3 字段移除。
  - `SettingsCenterPreview.tsx` 同步精简：移除 `CircuitBreakerBanner` 挂载、`globalMax`/`activeRoots`/`resettingHarnessId` 状态及 `host_concurrency_update` / `harness_circuit_reset` 处理逻辑；为确保 `WKBN-034` 双内核 E2E 零修改 `mock-transport.ts` 即可实测未检测驱动安装指引与熔断态零渲染，在 `SettingsCenterPreview.tsx` 中提供两项预览控制桩：① 切换将 `pi` 的 `detectedProgram` 置为 `null` 的预览按钮（`preview-toggle-missing-pi-btn`），真实触发 `harness-install-guide-pi` 与 `harness-copy-install-pi`；② 保留“注入模拟旧熔断态并刷新列表”按钮（`preview-inject-circuit-codex-btn`），在调用 `activeMockHost.setHarnessCircuitOpen("codex", ...)` 后立即重新拉取 `harness_config_list` 刷新 `harnesses()`，以验证前端收到真实 `circuitState === "open"` 数据时仍零渲染顶栏及行内熔断横幅。
  - `settings-helpers.ts` 物理移除 `GLOBAL_CONCURRENCY_PRESETS`、`GLOBAL_CONCURRENCY_DEFAULT`、`GLOBAL_CONCURRENCY_MIN`、`GLOBAL_CONCURRENCY_MAX`、`GlobalConcurrencyValidation`、`validateGlobalConcurrencyLimit`、`clampGlobalConcurrencyLimit` 与 `getOpenCircuitHarnesses`。

### D2. 顶栏横幅槽位与 `settings.css` 样式清理

- **保留守护横幅、移除熔断横幅**：`DesktopWorkbenchApp.tsx` 的 `renderTopBanners()` 移除 `<CircuitBreakerBanner />`（即使 URL 传入旧 `?circuitOpen=codex` 或宿主配置含旧 `circuitState: "open"` 亦零渲染熔断横幅），完整保留 `host-disconnect-banner`（本机断连重连）、`remote-disconnect-banner`（远程节点断连重连）、`readonly-scope-notice`（只读授权提示）与 `workbench-banner`（运行态通知横幅）。
- **语义化样式收口**：在 `src/styles/settings.css` 中移除仅服务并发池步进器的 `.aw-stepper`、`.aw-stepper-btn`、`.aw-stepper-value` 及旧 `.aw-circuit-banner-main` / `.aw-circuit-banner-icon`，将断连与状态横幅共用的 `.aw-circuit-banner*` 重命名为语义中立的 `.aw-top-banner`、`.aw-top-banner-text`、`.aw-top-banner-actions` 并同步更新 `DesktopWorkbenchApp.tsx` 对应类名（保持实色语义变量与零 `backdrop-filter: blur()`）。同时将 `DesktopWorkbenchApp.tsx` 中 `local_admin` 落地卡片说明内的“Harness 并发池”修正为“Harness 驱动配置”。

### D3. `DiagnosticsTab` 与 `ops-helpers.ts` 诊断格式化与脱敏白名单策略

- **移除冗余字段拼装**：`ops-helpers.ts` 的 `formatDoctorReportText(summary)` 对 `summary.harnesses` 不再拼接 `concurrency=...`、`circuit=...` 与 `advisory=...`，仅输出 `Harness[<id>]: enabled=<bool> found=<bool>` 及可选的脱敏 `path=<binaryPath>`、`version=<versionSummary>`。`DiagnosticsTab.tsx` 消费该函数渲染 `[data-testid="diag-doctor-report"]`，自动达成极简回显。
- **保留过渡期脱敏白名单键**：Wave 1 期间宿主与未修改的 `mock-transport.ts` 返回的 `HarnessDoctorEntry` 运行时对象仍携带 `maxConcurrentProcesses`、`activeProcesses`、`circuitState` 等旧键。`validateDoctorRedaction` 仅校验“实际出现的键必须位于 `ALLOWED_HARNESS_DOCTOR_KEYS` 集合内且字符串值不含敏感凭据模式”，不要求字段必传；因此保留 `ALLOWED_HARNESS_DOCTOR_KEYS` 兼容集合可确保 Wave 1 零误报且 Wave 3 删减字段后平滑兼容。

### D4. 物理下线后台进程预热脉冲（`prewarm-controller` 与 `ComposerDock`）

- **模块与纯函数清退**：物理删除 `src/workbench/composer/prewarm-controller.ts`，从 `src/workbench/composer/index.ts` 移除 `createComposerPrewarmController` 等全部重导出；从 `src/workbench/ops-helpers.ts` 移除 `SessionPrewarmTrigger`、`DEFAULT_PREWARM_COOLDOWN_MS`、`SessionPrewarmGateInput`、`buildPrewarmScopeKey` 与 `shouldTriggerSessionPrewarm`。
- **组件与装配解耦**：
  - `ComposerDockProps` 移除 `onPrewarm`、`prewarmDebounceMs`、`prewarmCooldownMs`；`ComposerDock.tsx` 移除 `prewarmController` 实例、全局 `window` `Tab` 键捕获监听、`awc-dock` 指针手势标记及 `textarea` `onFocus` / `onInput` 中的预热触发调用，保留 `onRegisterFocusHandle` 纯焦点控制回调供消息回退编辑与预览台复用。
  - `DesktopWorkbenchApp.tsx` 移除 `handlePrewarmSession`、`handleNewSessionSubmit` 中 `loadSessionFirstScreenAndSubscribe` 之后的 `session_prewarm` 异步调用以及传给 `<ComposerDock>` 的 `onPrewarm` 属性。
  - `ComposerPreview.tsx` 移除 `handlePrewarm` 与 `<ComposerDock>` 的预热属性；保留只读指标 `ComposerPreviewMetrics.prewarmCount`（统计 `commandLog` 中 `action === "session_prewarm"` 条数，恒为 `0`）供双内核 E2E 显式断言零预热派发。

## Risks / Trade-offs

- **[风险] 过渡期未改动的 `mock-transport.ts` 单测与 UI 清理范围混淆** → 缓解：`workbench-store.test.ts` 与 `workbench-ops-inspector.test.ts` 中直接针对 `mock-transport.ts` 协议权限矩阵的底层断言保持与当前契约一致，仅移除针对已删纯函数（`shouldTriggerSessionPrewarm`、`validateGlobalConcurrencyLimit`、`getOpenCircuitHarnesses`、`createComposerPrewarmController`）的旧单测并新增物理删除/零引用与精简诊断格式单测。
- **[风险] 清理 `.aw-circuit-banner` 影响断连与状态横幅排版** → 缓解：在 `settings.css` 与 `DesktopWorkbenchApp.tsx` 同步切换至等价布局规则的 `.aw-top-banner` / `.aw-top-banner-text` / `.aw-top-banner-actions`，并通过 `desktop-workbench.spec.ts` Scenario 1 断连重连横幅与双视口溢出检查实测验证。
