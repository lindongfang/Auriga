# Plan: 对齐纯粹对接原则精简桌面工作台设置中心与输入坞（FE-01）

## Execution Model

- 执行：主执行者统筹，`coder` 在本地功能分支 `refactor/fe01-workbench-simplify` 串行实施 `WP1 -> WP2 -> WP3` 并完成静态检查、Vitest 单元测试与双内核构建自测闭环，提交干净的受测集成 `commit SHA` 后交由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行执行集成交付门禁。
- 隔离：`tests.md` 已由独立 `tester` 子会话（`55b03b70-9fa2-4fd3-9611-81817e6bdbd6`）生成；编码前门禁与集成交付门禁均使用不继承 `coder` 对话的独立子会话执行。单工作区串行推进 `WP1 -> WP2 -> WP3`，无需复制代码树或额外 `CARGO_TARGET_DIR`。
- 门禁：严格执行两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change workbench-simplify-fe01` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并达成两步收敛放行判据，标为 `passed` 后方可启动 `coder` 编码）；② 集成交付门禁（锁定本地分支干净 Git `commit SHA` 后，独立 `tester` 与独立 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（设置中心四要素极简、顶栏熔断横幅清退、诊断拼装瘦身与对应单测）与 `WP2`（输入坞预热控制器清退、`DesktopWorkbenchApp.tsx` 总装配解耦与对应单测）共享 `DesktopWorkbenchApp.tsx` 与 `ops-helpers.ts`，因此按 `WP1 -> WP2` 串行推进；`WP3`（更新 3 个双内核 E2E 套件并运行全量 8 套件回归）依赖 `WP1` 与 `WP2` 视图及预览入口改造完成。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 极简化 `Settings -> Harness` 四要素卡片与诊断拼装，物理删除 `CircuitBreakerBanner.tsx`，清理 `settings-helpers.ts` 与 `settings.css`（`WKBN-031`、`WKBN-034`、`WKBN-038`） | none | coder | `clients/apps/desktop-workbench/src/workbench/settings/{index.ts,settings-helpers.ts,HarnessesTab.tsx,SettingsModal.tsx,SettingsCenterPreview.tsx}`, 删除 `clients/apps/desktop-workbench/src/workbench/settings/CircuitBreakerBanner.tsx`, `clients/apps/desktop-workbench/src/workbench/ops-helpers.ts`, `clients/apps/desktop-workbench/src/styles/settings.css`, `clients/tests/unit/{workbench-settings-command,workbench-ops-inspector}.test.ts` | 四要素 `HarnessesTab`、零并发池/零熔断/零合规说教卡片、`.aw-top-banner*` 语义样式、精简 `formatDoctorReportText` 与更新后的设置/诊断单测（含 `SettingsCenterPreview` 缺失 `PATH` 与模拟旧熔断刷新辅助桩） | `npm --prefix clients run test:unit -- tests/unit/workbench-settings-command.test.ts tests/unit/workbench-ops-inspector.test.ts` |
| WP2 | 物理删除 `prewarm-controller.ts`，移除 `ComposerDock`、`ComposerPreview`、`ops-helpers` 与 `DesktopWorkbenchApp` 中全部 `session_prewarm`、并发池与熔断副作用并更新输入坞及运维单测（`WKBN-036`、`WKBN-038`、`WKBN-039`） | WP1 | coder | 删除 `clients/apps/desktop-workbench/src/workbench/composer/prewarm-controller.ts`, `clients/apps/desktop-workbench/src/workbench/composer/{index.ts,ComposerDock.tsx,ComposerPreview.tsx}`, `clients/apps/desktop-workbench/src/workbench/{DesktopWorkbenchApp.tsx,ops-helpers.ts}`, `clients/tests/unit/{workbench-composer,workbench-ops-inspector}.test.ts` | 零 `session_prewarm` 脉冲的 `ComposerDock` / `ComposerPreview` / `DesktopWorkbenchApp`、零死引用导出及清理预热函数单测后的 `workbench-composer.test.ts` 与 `workbench-ops-inspector.test.ts` | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build` |
| WP3 | 升级 `workbench-settings-command.spec.ts`、`workbench-composer.spec.ts` 与 `desktop-workbench.spec.ts`，完成双内核双视口全量 8 套件回归并锁定受测集成 `commit SHA`（`WKBN-034`、`WKBN-036`、`WKBN-038`、`WKBN-039`） | WP1, WP2 | coder | `clients/tests/e2e/{workbench-settings-command,workbench-composer,desktop-workbench}.spec.ts`, `openspec/changes/workbench-simplify-fe01/tasks.md` | 对齐精简契约的双内核 E2E 套件、全绿构建/静态/单测/8 套件 E2E 证据及干净的受测集成 `commit SHA` | `npm run check:spec && npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先行收敛 `settings/*`、`settings.css` 与 `ops-helpers.ts` 诊断格式化接口 | `npm --prefix clients run test:unit` |
| 2 | WP2 | 基于 `WP1` 接口完成 `composer/*` 预热清退与 `DesktopWorkbenchApp.tsx` 根装配收口 | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build` |
| 3 | WP3 | 在应用与独立预览入口全部就绪后更新双内核 E2E 套件并执行全量 8 套件回归 | `npm run check:spec && npm run check:web` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 变更结构、增量规格映射与文档相对链接 100% 通过 |
| PV2 | `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build`（仓库根目录） | TypeScript 严格模式、`eslint-plugin-solid`、两包单向边界、零 `innerHTML`/零 `<select>` 静态扫描、Vitest 全套单测及生产构建退出码为 `0`（`WKBN-031`、`WKBN-036`、`WKBN-038`） |
| PV3 | `npm --prefix clients run test:e2e`（仓库根目录） | Playwright `chromium` + `webkit` 双内核全量 8 个 E2E 套件（覆盖 `1280×800` 与 `390×600` 双视口及三套主题）100% 通过，零控制台报错（`WKBN-034`、`WKBN-036`、`WKBN-038`、`WKBN-039`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks`） | 独立 `reviewer` 子会话（R1 `3fa6ab00` → R2 `f93ad701`） | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Governance]`：核查 Wave 1 独占写范围与零改 `crates/*`/`contract-client`/`mock-transport` 边界、四要素卡片与 `.cmd`/`.bat` 防注入保留、过渡期 `validateDoctorRedaction` 白名单兼容、7/7 增量场景映射与防假阳性断言 | `verify-suite.mjs --change workbench-simplify-fe01` 与 `npm run check:spec` 全绿，且独立 `reviewer` 达成两步收敛放行判据（0 有效未决高危） | passed | `pre-code` 工作区规划快照；R1 (`3fa6ab00`) 关闭 `FE01-PC-R1-01~03` -> R2 (`f93ad701`) 出口②同会话核验关闭 `FE01-PC-R2-01` -> `passed` |
| 集成交付门禁（本地分支受测集成 `commit SHA`） | 独立 `reviewer` 子会话（R1 `fbb2307e`） | `[Lens-Frontend]` `[Lens-Security]` `[Lens-Governance]`：核查 `git diff` 严格落入独占写范围、`CircuitBreakerBanner.tsx` 与 `prewarm-controller.ts` 物理清退零残留、零 `session_prewarm` 脉冲、零 `innerHTML`/零 `<select>`/零 `backdrop-filter: blur()` 及双内核验收证据真实性 | 全部有效高危问题达成两步收敛闭环，且与独立 `tester` 共享同一干净 `commit SHA` | passed | 分支 `refactor/fe01-workbench-simplify` 受测集成提交 `736d74c556d1acebd399aa551727e6660277fcea`；R1（`fbb2307e`）命中出口 ①（0 `[Blocking]` / 0 `[High]` / 0 `[Medium]` / 0 `[Low]`）直接放行，并已只读验证 `check:spec`、`check:static`、`test:unit` 全绿 |

## Main E2E

```yaml
mode: required
```

- **端到端验证入口与隔离边界**：通过 Playwright 在 `chromium`（Blink）与 `webkit`（WebKit）双内核下启动本地隔离 Vite 预览服务，完整执行 `/` 正式根入口（`desktop-workbench.spec.ts`）、`/?settings-preview=1`（`workbench-settings-command.spec.ts`）、`/?composer-preview=1`（`workbench-composer.spec.ts`）以及其余 5 套独立预览与冒烟套件（共 8 套 E2E），全程基于确定性内存 Mock 传输层与同源 `/__mock_blobs/*` 路由桩运行，不触碰本机真实 `control.db` / `transcript.db` 或外部网络，测试结束后由 Playwright 自动回收预览进程。

## Risks

- **[风险] 过渡期宿主/Mock `host_doctor` 仍返回旧并发/熔断键导致脱敏检查误报** → 保持 `ops-helpers.ts` 的 `ALLOWED_HARNESS_DOCTOR_KEYS` 兼容集合不变，仅在 `formatDoctorReportText` 中停止拼装废弃字段，兼顾 Wave 1 与 Wave 3。
- **[风险] Wave 1 多工作树并发合入冲突** → 严格锁定 Issue #339 独占写范围，零触碰 `crates/*`、`clients/packages/contract-client/*`、`mock-transport.ts`、`docs/*` 与 `README.md`。
- **[环境限制] Linux / macOS 真机原生窗口与系统密钥环** → 当前物理机为 Windows，本机完整执行双内核（`chromium` + `webkit`）E2E 与全套前端/规范门禁；Linux 与 macOS 真机图形会话依赖跨平台 CI 矩阵，按规范如实说明覆盖边界。

## Handoff

- **分支与基准**：功能分支 `refactor/fe01-workbench-simplify`（基于 `origin/main` `9c13641a`）。
- **权威产物路径**：`openspec/changes/workbench-simplify-fe01/{proposal.md, specs/desktop-workbench/spec.md, design.md, tests.md, plan.md, tasks.md}`。
- **独占写范围红线**：仅允许修改 `clients/apps/desktop-workbench/src/workbench/{DesktopWorkbenchApp.tsx, ops-helpers.ts, settings/*, composer/*}`、`clients/apps/desktop-workbench/src/styles/settings.css`、`clients/tests/unit/*`、`clients/tests/e2e/{workbench-settings-command,workbench-composer,desktop-workbench}.spec.ts` 及本变更与对应 `desktop-workbench` 规格/套件文档；严禁修改 `crates/*`、`clients/packages/contract-client/*` 与 `mock-transport.ts`。
- **门禁日志目录**：本地未跟踪目录 `testing/runs/workbench-simplify-fe01/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| FE01-PC-R1-01 | R1 pre-code reviewer (`3fa6ab00`) | major | pre-code | `WP2` 写范围遗漏 `workbench-ops-inspector.test.ts`，与 `ops-helpers.ts` 预热函数清退时序不自洽 | pre-code | closed | 已纳入 `WP2` 写范围并明确 `1.1`/`1.2` 分工，原 R1 (`3fa6ab00`) 核验关闭 |
| FE01-PC-R1-02 | R1 pre-code reviewer (`3fa6ab00`) | major | pre-code | `WKBN-034` / `WKBN-039` 在零修改 `mock-transport.ts` 约束下存在 `detectedProgram === null` 不可达与仅调 `setHarnessCircuitOpen` 未刷新状态的假阳性风险 | pre-code | closed | `design.md` `D1` 与 `tests.md` 已补齐预览桩与 `/?circuitOpen=codex` 固定路径，原 R1 (`3fa6ab00`) 核验关闭 |
| FE01-PC-R1-03 | R1 pre-code reviewer (`3fa6ab00`) | minor | pre-code | `WKBN-039` Scenario 3 `getSpawnedProcessCount()` 零进程拉起断言未明确位于任何 `session_prompt` 执行之前或断言增量差值 `=== 0` | pre-code | closed | `tests.md` `WKBN-039` 步骤 ③ 已明确先记 `spawnBefore` 并于任何 `session_prompt` 前断言差值 `=== 0`，原 R1 (`3fa6ab00`) 核验关闭 |
| FE01-PC-R2-01 | R2 pre-code reviewer (`f93ad701`) | blocker | pre-code | `WKBN-039` 步骤 ③ `spawnBefore` 采集在 `session_create` 之前，因未修改 `mock-transport.ts` 在 `session_create` 会递增 `spawnedProcessCount` 导致差值 `=== 0` 必败 | pre-code | closed | `tests.md` `WKBN-039` 步骤 ③ 已拆分为两段精确基线，R2 (`f93ad701`) 出口②同会话增量核验关闭 |

## Verification Results

- 受测版本：分支 `refactor/fe01-workbench-simplify` 受测集成提交 `736d74c556d1acebd399aa551727e6660277fcea`（基线 `origin/main` `9c13641a`）
- 执行者与环境：不继承开发对话的独立 `tester` 子会话（`3f309c6e`，Windows 10.0.26300 X64 物理机，Node `v22.20.0`，npm `10.9.3`），原始运行日志留存于 `.gitignore` 忽略目录 `testing/runs/workbench-simplify-fe01/`
- 验证命令及退出码：
  - `npm run check:spec` -> exit `0`（1 活动变更 / 5 用例、42 已归档变更、12 长期套件 / 280 用例 / 235/235 场景映射）
  - `npm --prefix clients run check:static` -> exit `0`（TS 严格构建 / 双 `tsc --noEmit`、`eslint .` 含 `eslint-plugin-solid`、`workspace-boundaries.test.mjs` & `security-boundaries.test.mjs` 10/10 通过）
  - `npm --prefix clients run test:unit` -> exit `0`（Vitest 21 个文件、116 个测试用例全部通过，0 failed / 0 skipped）
  - `npm --prefix clients run build` -> exit `0`（Vite 199 modules -> `dist/web/`）
  - `npm --prefix clients run test:e2e` -> exit `0`（Playwright `chromium` + `webkit` 双内核全量 8 套件、44 个用例全部通过，32.4s，0 failed / 0 skipped）
  - 物理删除、样式与残留扫描（`residual-scan.log`）-> exit `0`（6 份下线文件确认不存在，源码与 `dist/web/` 零死引用、零触发调用、零 `.skip`/`.only`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WKBN-031 | 独立 `tester`（`3f309c6e`） | `736d74c5` | passed | `test-unit.log`、`check-static.log`、`check-spec.log`、`residual-scan.log`（Windows 本地全部通过；Linux/macOS CI 矩阵待 CI 执行记为 `not-run`） |
| WKBN-034 | 独立 `tester`（`3f309c6e`） | `736d74c5` | passed | `test-e2e.log`、`residual-scan.log`（Windows 本地 `chromium`/`webkit` 双视口三主题通过；Mock 传输驱动，Linux/macOS 真机及 CI `not-run`） |
| WKBN-036 | 独立 `tester`（`3f309c6e`） | `736d74c5` | passed | `check-static.log`、`test-unit.log`、`test-e2e.log`、`residual-scan.log`（Windows 本地通过；Linux/macOS 真机及 CI `not-run`） |
| WKBN-038 | 独立 `tester`（`3f309c6e`） | `736d74c5` | passed | `check-spec.log`、`check-static.log`、`test-unit.log`、`build.log`、`test-e2e.log`、`residual-scan.log`（Windows 本地通过；Linux/macOS CI `not-run`） |
| WKBN-039 | 独立 `tester`（`3f309c6e`） | `736d74c5` | passed | `test-e2e.log`（`desktop-workbench.spec.ts` `chromium`+`webkit` 12/12 全绿，日志存 `testing/runs/workbench-simplify-fe01/`；Linux/macOS 真机及 CI `not-run`） |

- 未执行项与已知限制：Linux（`ubuntu-latest` + `xvfb-run`）与 macOS（`macos-latest`）双内核 CI 门禁及真机桌面视觉外观、以及真实外部商业 CLI（`codex` / `agy` / `pi`）与真实 Rust/Tauri 桌面壳联调均因 Wave 1 前端独立范围及本机仅具备 Windows 物理环境记为 `not-run`；E2E 均由内存 `createMockWorkbenchTransport` 与 `/__mock_blobs/*` 桩驱动。
- 问题关闭依据：编码前门禁发现项 `FE01-PC-R1-01~03`（`3fa6ab00`）与 `FE01-PC-R2-01`（`f93ad701`）均已关闭；集成交付门禁 `fbb2307e`（R1）与 `3f309c6e` 均未提出任何有效未决缺陷（0 findings）。
