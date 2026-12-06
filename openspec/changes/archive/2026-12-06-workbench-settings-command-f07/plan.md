# Plan: 弹窗式设置中心与 ⌘K 全局命令面板（F-07）

## Execution Model

- 执行：主执行者统筹，`coder` 实现并完成子包自测闭环，集成后由独立 `tester` 验收、独立 `reviewer` 检视。
- 隔离：`tester`/`reviewer` 不继承 `coder` 开发对话；当前串行开发在本地功能分支 `issue314_auriga_progress` 直接推进。
- 门禁：只设两道独立门禁——① 编码前（`node testing/suites/verify-suite.mjs --change workbench-settings-command-f07` 与 `npm run check:spec` 通过后按绑定 `[Lens-*]` 靶点审阅方案与用例并完成受控两步收敛）；② 集成交付（本地分支固定单一 Git `commit SHA` 后并行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1`（纯逻辑校验与命令中心模型）无 UI 渲染耦合，最先完成并为 `WP2`/`WP3` 提供冻结纯函数签名。
- `WP2`（双栏设置中心 6 标签页、熔断横幅与 `settings.css`）与 `WP3`（`CommandCenterModal`、`SettingsCenterPreview` 预览入口与 Vitest/Playwright 自动化测试）均依赖 `WP1` 导出接口，按 `WP1 -> WP2 -> WP3` 顺序收口，确保零文件写冲突。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现零 DOM 纯逻辑校验器、四级 `AccessScope` 裁剪矩阵与命令中心索引模型（`WKBN-031`） | none | coder | `clients/apps/desktop-workbench/src/workbench/settings/settings-helpers.ts`, `clients/apps/desktop-workbench/src/workbench/modals/command-center-model.ts`, `clients/apps/desktop-workbench/tsconfig.json`, `clients/tests/unit/workbench-settings-command.test.ts` | 失败关闭配对解析、物理绝对路径校验、`.cmd/.bat` 拦截、2A 单向降级、全局并发池范围、四级权限裁剪、命令中心过滤模型及 Vitest 单测 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP2 | 实现双栏弹窗式设置中心 6 标签页、熔断横幅及独占样式表（`WKBN-032`, `WKBN-033`, `WKBN-034`） | WP1 | coder | `clients/apps/desktop-workbench/src/workbench/settings/*`, `clients/apps/desktop-workbench/src/styles/settings.css` | `SettingsModal`, `EnvironmentsTab`, `PairingDrawer`, `LocalGatewaySection`, `HarnessesTab`, `PolicyTab`, `AppearanceTab`, `ShortcutsTab`, `DiagnosticsTab`, `CircuitBreakerBanner`, `index.ts` 及响应式 `settings.css` | `npm --prefix clients run check:static && npm --prefix clients run build` |
| WP3 | 实现 `⌘K` 全局命令中心、`/?settings-preview=1` 独立预览入口与双内核 Playwright E2E（`WKBN-032`..`WKBN-035`） | WP1, WP2 | coder | `clients/apps/desktop-workbench/src/workbench/modals/CommandCenterModal.tsx`, `clients/apps/desktop-workbench/src/workbench/settings/SettingsCenterPreview.tsx`, `clients/apps/desktop-workbench/src/app.tsx`, `clients/tests/e2e/workbench-settings-command.spec.ts` | `CommandCenterModal`、`SettingsCenterPreview`、`app.tsx` 预览分支与 `chromium`+`webkit` 全量 E2E 回归绿灯 | `npm --prefix clients run check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 为设置中心与命令中心提供纯逻辑与安全校验边界 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 2 | WP2 | 依赖 WP1 纯逻辑并落地全部设置中心视图与 `settings.css` | `npm --prefix clients run check:static && npm --prefix clients run build` |
| 3 | WP3 | 组装 `CommandCenterModal` 与 `SettingsCenterPreview` 并执行双内核全回归 | `npm --prefix clients run check && npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm --prefix clients run check:static` | 覆盖 `WKBN-031` 静态红线：`tsc --build`、`tsc --noEmit`、`eslint .`（启用 `eslint-plugin-solid`）、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs` 全部 0 报错（原生 `<select>` 为 0、零 `innerHTML`、严格单向分层） |
| PV2 | `npm --prefix clients run test:unit` | 覆盖 `WKBN-031` 及既有 Vitest 全部单测，0 失败 |
| PV3 | `npm --prefix clients run build` | 覆盖前端全量 TS 与 Vite 生产包编译通过 |
| PV4 | `npm --prefix clients run test:e2e` | 覆盖 `WKBN-032`–`WKBN-035` 及既有 `desktop-smoke`、`desktop-workbench`、`workbench-shell` 在 `chromium` + `webkit` 双内核全通过，零 `console.error` / `pageerror` |
| PV5 | `npm run check:spec` | 全仓 OpenSpec 规格与套件校验全通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份产物） | 独立 `reviewer`（不继承编码对话） | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]`：双栏与窄屏防溢出方案、LIFO `Escape` 分层、粘贴配对码立即清零、2A 降级禁提级、DOM 零敏感字段、物理绝对路径与 `.cmd/.bat` 拦截规则、Wave 2 并行零冲突文件边界及 `tests.md` 覆盖度 | `verify-suite.mjs --change workbench-settings-command-f07` 与 `npm run check:spec` 通过且达成 R1/R2 收敛判据 | passed | `R1 -> R2 (clean-pass)`：R1 (`8bf445d2`) 提出 `F07-PC-R1-01`–`04` 已全部修复并由原 R1 reviewer 核验关闭；R2 冷启动收敛审 (`b78e1644`) `0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承编码对话） | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Contract]`：核查 `origin/main..<tested-sha>` 全量 diff、Wave 2 独占写范围边界（零 `crates/*`、零 `@auriga/contract-client`、零修改 `DesktopWorkbenchApp.tsx`、零删除旧面板）、密码框清零、DOM 脱敏与 E2E 真伪 | 全部有效高危问题达成两步收敛闭环 | passed | `R1 (clean-pass) on 8307b1c3fe0ef458cef11d08ef57198c3b4c53c5`：独立 R1 integration reviewer (`035261b7`) 对 `origin/main..8307b1c3` 逐文件审阅 `0 findings / passed` |

## Main E2E

```yaml
mode: required
```

- 真实验证入口与数据隔离：通过 Vite Preview 静态服务在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核运行全部客户端端到端套件（新增 `clients/tests/e2e/workbench-settings-command.spec.ts` 面向 `/?settings-preview=1` 及既有 `/?smoke=1`、`/`、`/?shell-preview=1` 套件）；测试全程在浏览器沙箱内存 mock 传输下运行，无本机数据库或外部进程写入，测试退出时自动回收服务与页面进程。

## Risks

- WebKit 与 Chromium 对 `<input type="password">` 粘贴事件处理存在差异 → `PairingDrawer` 同时在 `onPaste` 与 `onInput` 链路触发解析并同步/微任务置空 `inputEl.value = ""`，并在双内核 E2E 实测 `input.value === ""`。
- 并行期间旧版 `ops-helpers.ts` 中的 `validateBackupOutputPath` 仍被旧单测 `workbench-ops-inspector.test.ts` 依赖 → 保留旧文件不动，仅在独占 `settings-helpers.ts` 实现严格物理绝对路径校验器 `validatePhysicalAbsoluteBackupPath`。
- `390×600` 窄屏双栏弹窗或长 SPKI 指纹、长命令文本容易引发横向滚动溢出 → 使用响应式断点切换顶部横向导航条、卡片内 `min-width: 0` 与可折行等宽文本容器，并在 Playwright 双内核显式断言 `scrollWidth <= clientWidth`。

## Handoff

- 分支：`issue314_auriga_progress`（基于 `origin/main` `33b5616d`）。
- 交接约定：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，并行交由独立 `tester` 与 `reviewer` 验收与检视；原始运行日志写入被忽略的 `testing/runs/workbench-settings-command-f07/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F07-PC-R1-01 | R1 pre-code reviewer (`8bf445d2`) | major | working-tree | `tests.md` `WKBN-032` 与 `WKBN-035` 对内部 `.scroll-region` 误施 `scrollHeight <= clientHeight` 双轴不溢出断言（`390×600` 下设置长内容应允许垂直滚动，仅根/弹窗外框双轴不溢出、`.scroll-region` 零横向溢出） | working-tree (pre-code) | closed | 已修订 `tests.md`，原 R1 reviewer (`8bf445d2`) 核验关闭 |
| F07-PC-R1-02 | R1 pre-code reviewer (`8bf445d2`) | minor | working-tree | `design.md` 冻结接口示例将 `EscapeEntry.tier` 笔误为 `layer:` | working-tree (pre-code) | closed | 已更正为 `tier:`，原 R1 reviewer (`8bf445d2`) 核验关闭 |
| F07-PC-R1-03 | R1 pre-code reviewer (`8bf445d2`) | minor | working-tree | `design.md` 未补全含 `auriga-pair:v1:` 前缀的失败输入擦除与 `LocalGatewaySection` 禁渲染 `RemotePairingCodeResult.pairingToken` | working-tree (pre-code) | closed | 已补全 `design.md` 与 `tests.md` `WKBN-032`，原 R1 reviewer (`8bf445d2`) 核验关闭 |
| F07-PC-R1-04 | R1 pre-code reviewer (`8bf445d2`) | minor | working-tree | `remote_notifier` 下 `WorkbenchShell` 原生隐藏顶栏并屏蔽 `⌘K`，预览入口需通过 `restrictedView` 插槽触发而不绕过壳层防线 | working-tree (pre-code) | closed | 已同步更新 `design.md` 与 `tests.md` `WKBN-035`，原 R1 reviewer (`8bf445d2`) 核验关闭 |

## Verification Results

- 受测版本：`8307b1c3fe0ef458cef11d08ef57198c3b4c53c5`（受跟踪文件工作区干净）
- 执行者与环境：独立 `tester` (`cb8cd7d8`) 与独立 `reviewer` (`035261b7`)；Windows 11（Node v22+，Vitest v5.1.2，Playwright `chromium` + `webkit`，E2E 因同机并行 worktree 占用 `4173` 而使用隔离配置 `testing/runs/workbench-settings-command-f07/playwright.f07.config.mjs` 独立绑定 `127.0.0.1:4179` 跑通）
- 验证命令及退出码：
  - `npm --prefix clients run check:static` → exit `0`（`tsc --build` + 两项 `tsc --noEmit` + `eslint .` + `10/10` 边界与安全自检）
  - CSS 零 `backdrop-filter: blur()` & 原生 `<select>` 扫描 → exit `0`（`7` 个 CSS 文件去注释后零模糊，`0` 原生 `<select>`）
  - `npm --prefix clients run test:unit` → exit `0`（13 files / `72/72` passed，含 `WKBN-031` `9/9`）
  - `npm --prefix clients run build` → exit `0`（`147` modules built）
  - `npm --prefix clients run test:e2e -- --config ../testing/runs/workbench-settings-command-f07/playwright.f07.config.mjs --workers=4` → exit `0`（`46/46` passed，`chromium` 23 + `webkit` 23，含 `WKBN-032`–`WKBN-035` 8 项与既有回归 38 项，零 `console.error` / `pageerror`）
  - `npm run check:spec` → exit `0`
  - 原始运行日志留存于被忽略目录 `testing/runs/workbench-settings-command-f07/`（`tester-check-static.log`、`tester-css-scan.log`、`tester-unit-verbose.log`、`tester-build.log`、`tester-e2e.log`、`tester-check-spec.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-031 | tester (`cb8cd7d8`) | `8307b1c3` | passed | `workbench-settings-command.test.ts` `9/9` + `check:static` + CSS/Select 零违规全绿（全量单测 `72/72`） |
| WKBN-032 | tester (`cb8cd7d8`) | `8307b1c3` | passed | `chromium` + `webkit` 双内核实测 6 标签排序、双视口外框与 `.scroll-region` 防溢出、LIFO `Escape`、`remote_only`/停机/重连/移除及密码框擦除全绿 |
| WKBN-033 | tester (`cb8cd7d8`) | `8307b1c3` | passed | `chromium` + `webkit` 双内核实测网关热启、倒计时刷新、2A 降级/`notifier` 禁提级警示、分级撤销与全量 DOM 零泄露全绿 |
| WKBN-034 | tester (`cb8cd7d8`) | `8307b1c3` | passed | `chromium` + `webkit` 双内核实测全局进程池、只读指引、`.cmd/.bat` 拦截、熔断横幅闭环与诊断三卡片（含 `remote_client` 路径隐匿）全绿 |
| WKBN-035 | tester (`cb8cd7d8`) | `8307b1c3` | passed | `chromium` + `webkit` 双内核实测 `⌘K` 导航、已归档切筛选、跳过二进制与已删直达 `Split`、四级 `AccessScope` 全矩阵与 `38/38` 既有 E2E 零退化 |

- 未执行项与已知限制：Linux（`ubuntu-latest` + `xvfb-run`）与 macOS（`macos-latest`）桌面端运行及 Rust 后端工作区测试因当前仅执行 Windows 前端独立预览验证，如实记为 `not-run`（待 CI 矩阵执行）。
- 问题关闭依据：编码前 R1 `F07-PC-R1-01`–`04` 已由原提出者核验关闭且经 R2 (`b78e1644`) `0 findings / passed` 收敛；集成交付 R1 (`035261b7`) `0 findings / passed`。
