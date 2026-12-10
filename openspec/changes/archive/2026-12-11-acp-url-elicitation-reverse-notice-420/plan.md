# Plan: 标准 ACP `url` 模式网页授权安全确认卡与未知反向请求只读诊断提示（#420 / D10b）

## Execution Model

- 本变更在本地功能分支 `issue619_implementation` 上依据 [openspec/config.yaml](../../../config.yaml) 实施：`WP1` 已于基线 `6828c9e5ef83f8b78dac1765a2f6abb4f2f3f514` 完成全栈实现并在 `6f1ddcd02a8c18d3b20b85499644f259341eb3a2` 完成 R1/Tester 发现的修补闭环；独立 `tester` 与 R1/R2 独立 `reviewer` 门禁已全部收敛通过并完成纯文档归档四步。
- 严禁未经独立 `reviewer`/`tester` 门禁直接自签 `passed` 或提前归档长期规格；严禁未获用户明确要求执行 `git push` 或修改远端 Issue 状态。

## Parallel Assessment

- `WP1` 已覆盖全栈 6 个 Rust crate、生成契约与 Schema、`clients/` 桌面端及集成测试，已完成统一编译与全量自测。
- `WP2` 待独立 `tester` 与 `reviewer` 对锁定提交快照只读并行执行验收（`ACP-059`、`PROT-045`、`SESS-039`、`WKBN-047`）与靶向检视后，再执行纯文档归档收尾。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地 `auriga-platform/browser.rs`、46 变体契约及生成物、`transcript` 透传、ACP/Codex 驱动与观察器、控制面 `LocalOwnerOnly` 与内存 URL 隔离、宿主日志脱敏及桌面端 `ElicitationCard`/`DiagnosticNoticeCard`，补齐 `ACP-059`/`PROT-045`/`SESS-039`/`WKBN-047` 测试与 `protocol.md` | none | coder | `Cargo.toml`, `crates/**`, `schemas/**`, `clients/**`, `docs/architecture/protocol.md`, `openspec/changes/acp-url-elicitation-reverse-notice-420/**` | 全部源码、生成物、单元测试、跨进程集成测试、权威协议文档及活动 OpenSpec 变更产物 | `npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| WP2 | 由独立 `tester` 与独立 `reviewer` 针对受测快照只读核验规范合规性、安全/权限/隐私与前后端门禁并完成收敛，通过后再执行纯文档归档四步 | WP1 | tester + reviewer | 只读受测快照及 `testing/runs/acp-url-elicitation-reverse-notice-420/`（通过后再合并至 `openspec/specs/`、`testing/suites/` 与 `openspec/changes/archive/`） | 独立门禁报告及最终归档提交 | `node testing/suites/verify-suite.mjs --change acp-url-elicitation-reverse-notice-420`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 全栈代码、测试、生成契约与活动变更文档基础交付 | `npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| 2 | WP2 | 独立 `tester` 与 `reviewer` 完成双门禁收敛后再归档长期规格与套件 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change acp-url-elicitation-reverse-notice-420` 与 `npm run check:spec` | OpenSpec 变更产物及映射校验全部通过，退出码 `0` |
| PV2 | `npm run check:web` | TS 严格编译、ESLint（`eslint-plugin-solid`）、12 项边界扫描、Vitest 全套、Vite 构建及 Playwright Chromium+WebKit 全部通过 |
| PV3 | `$env:CARGO_TARGET_DIR = "$PWD\.target-wt"; $env:CARGO_BUILD_JOBS = "2"; npm run check:rust` | 全工作区 `fmt --check`、`clippy -D warnings`、`--lib --bins`、`--tests` 与 `--doc` 全部通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（变更规格与设计靶点审阅） | 独立 `reviewer`（`977b5483-a2e1-43bd-8600-8d734dce687a`） | `[Lens-Harness]` `[Lens-Security]` `[Lens-Contract]` `[Lens-Frontend]`：核查 URL 白名单与 `initialize` 协商条件、`LocalOwnerOnly` RBAC、完整 URL 内存不落库、46 变体契约脱敏与零 `innerHTML` | `verify-suite.mjs --change acp-url-elicitation-reverse-notice-420` 与 `npm run check:spec` 通过且无未决高危问题 | passed | R1 针对 6 份变更产物与 `6828c9e5` 联合审阅识别 `REV-001`（基线版本笔误 v5→v6）等项，于 `6f1ddcd0` 校准闭环并经 R2 确认 |
| 集成交付门禁（受测快照全栈核验） | R1 独立 `reviewer`（`977b5483-a2e1-43bd-8600-8d734dce687a`）→ R2 冷启动 `reviewer`（`1de0852c-cb42-4379-8405-8abee5418035`）+ 独立 `tester`（`3f101c2d-932d-45e2-b5e6-deb61bc2a034`） | `[Lens-Harness]` `[Lens-Security]` `[Lens-Contract]` `[Lens-Frontend]`：核查实现 diff、E2E 真进程 `-32601` 与 OAuth 零泄漏证据、双内核前端合规性 | 独立 `tester` 通过且独立 `reviewer` 两步收敛标 `passed` | passed | 受测集成提交 `6f1ddcd02a8c18d3b20b85499644f259341eb3a2`：R1 (`REV-001`~`REV-006`) 与 Tester (`TEST-420-01`~`03`) 全部关闭，R2 冷启动给出 `clean-pass`（`0 new blocker / 0 new major`） |

## Main E2E

```yaml
mode: required
```

## Risks

- `[Windows 下共享 CARGO_TARGET_DIR 被用户运行中的后台守护进程 auri.exe 锁定]` → 在运行 `auriga-host` 全量构建/集成测试时使用被忽略的隔离目标目录 `.target-wt` 并限制 `CARGO_BUILD_JOBS=2`，零触碰用户运行进程。
- `[宿主内存 URL 在进程重启/崩溃时丢失]` → 符合安全设计预期（停机与失败即关闭挂起提问为 `Cancelled`，历史只展示脱敏终态卡片，不存储或重放敏感 OAuth 凭据）。

## Handoff

- 当前工作分支：`issue619_implementation`；受测集成提交 `6f1ddcd02a8c18d3b20b85499644f259341eb3a2` 已完成全量验证并通过独立 `tester`（`3f101c2d`）及 R1（`977b5483`）/ R2 冷启动（`1de0852c`）双门禁收敛，`2.1` 已勾选且变更已于本机完成纯文档原子归档，待用户确认后推送功能分支并创建 PR。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| REV-001 | reviewer (R1, `977b5483`) | major | `6828c9e5` | 变更文档将 `transcript.db` 基线版本写作 `v5`，与 `CURRENT_TRANSCRIPT_SCHEMA_VERSION == 6` 不一致 | `6f1ddcd0` | closed (fixed) | R1 核验 5 份文档零 `v5` 残留；`elicitation_barrier_e2e` 实查 `PRAGMA user_version == 6`；R2 `clean-pass` |
| REV-002 / TEST-420-01 | reviewer (R1) + tester (`3f101c2d`) | major | `6828c9e5` | `clients/tests/contract-types.test.ts` 与 `wire_samples.json` 缺少 `elicitation_open_url` / `url_auth_completed` / `DiagnosticNotice` 正负向断言与样本 | `6f1ddcd0` | closed (fixed) | Tester 实跑 `auriga-contract` (35/35) 与 `npm run check:web` 全绿；R1/R2 复核闭环 |
| REV-003 / TEST-420-02 | reviewer (R1) + tester (`3f101c2d`) | major | `6828c9e5` | 控制面缺少 `RemoteNotifier` / `LocalAdmin` 裁决覆盖与未装配 `ExternalBrowserPort` 兜底验证；`elicitation_barrier_e2e` 缺少 OS PID 清理与跨重启回读 `DiagnosticNotice` 校验 | `6f1ddcd0` | closed (fixed) | Tester 实跑 `auriga-control-plane` (116/116) 与 `elicitation_barrier_e2e` (6/6) 通过；R1/R2 复核闭环 |
| REV-004 / TEST-420-03 | reviewer (R1) + tester (`3f101c2d`) | major | `6828c9e5` | `mock-transport` 未授权裁决前先改卡片状态、`ConversationPreview` 未接入 `isLocalOwner`/`onOpenElicitationUrl`，且缺少 `ElicitationCard(url)` 与 `DiagnosticNoticeCard` 双内核 E2E 与 `mock-transport` 权限单测 | `6f1ddcd0` | closed (fixed) | Tester 实跑 Vitest (24 files/178 passed) 与 Playwright 双内核 (88/88) 全绿；R1/R2 复核闭环 |
| REV-005 | reviewer (R1, `977b5483`) | minor | `6828c9e5` | `validate_external_auth_url` 仅检查 ASCII 空白/控制字符，未显式拦截 Unicode 空白（如 `\u{3000}`）及 `"` / `<` / `>` | `6f1ddcd0` | closed (fixed) | `auriga-platform::browser::tests` (2/2) 通过；R1/R2 复核闭环 |
| REV-006 | reviewer (R1, `977b5483`) | minor | `6828c9e5` | Codex App Server 单会话路径缺少未知 `ServerRequest` 回 `-32601` 观察回调单测，且待核验 `plan.md` 回填 | `6f1ddcd0` | closed (fixed) | `auriga-harness-driver` (50/50) 通过；R1/R2 复核闭环 |

## Verification Results

- 执行者与范围：受测集成快照 `6f1ddcd02a8c18d3b20b85499644f259341eb3a2`（Windows 本地）；独立测试员 `3f101c2d-932d-45e2-b5e6-deb61bc2a034` 独立复测全部靶向套件与全量前端（日志留存于被忽略目录 `testing/runs/acp-url-elicitation-reverse-notice-420/`），主工作流同步完成全工作区 `npm run check:rust` 与 `npm run check:spec`；随后由 R1 `977b5483` 关闭全部 R1 发现并由冷启动 R2 `1de0852c` 给出 `clean-pass`（`0 new blocker / 0 new major`）。
- 已运行检查摘要：
  - `node testing/suites/verify-suite.mjs --change acp-url-elicitation-reverse-notice-420` & `npm run check:spec` → 退出码 `0`（13 specs、56 archived、12 suites 309 cases / 252/252 场景映射全绿；归档commit内亦再次复验 `npm run check:spec` 通过）；
  - `npm run check:web` → 退出码 `0`（`tsc` / `eslint-plugin-solid` / 12 项边界扫描通过，Vitest 24 文件 178/178 通过，Vite 构建通过，Playwright Chromium + WebKit 双内核 88/88 通过）；
  - `$env:CARGO_TARGET_DIR = "$PWD\.target-wt"; $env:CARGO_BUILD_JOBS = "2"; npm run check:rust` → 退出码 `0`（`cargo fmt --check`、`clippy --workspace --all-targets --all-features --locked -- -D warnings`、工作区全部 `--lib --bins` / `--tests` / `--doc` 通过）；独立 `tester` 定向运行 `auriga-platform::browser::tests` (2 passed)、`auriga-contract` (35 passed)、`auriga-transcript` (37 passed)、`auriga-harness-driver` (50 passed)、`auriga-control-plane` (116 passed) 及 `auriga-host` 定向集成套件 (36 passed, 5 ignored 为既有本机真实 `codex` L6 探针)；
  - 实质性限制：当前仅在 Windows 本地执行（隔离目标目录 `.target-wt`、`CARGO_BUILD_JOBS=2`），Linux（`ubuntu-latest`）与 macOS（`macos-latest`）三平台原生编译器/浏览器启动及真实第三方 OAuth 登录闭环待 CI 与真实凭据环境按需覆盖。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-059 | 独立 `tester` (`3f101c2d`) | `6f1ddcd0` | passed | `auriga-platform::browser::tests` (2 passed) + `auriga-harness-driver` (50 passed，含 ACP/Codex 单会话与 Mux 未知反向请求 `-32601` 清洗观察) + `elicitation_barrier_e2e` (6 passed，含真实子进程 `initialize` 冷/热协商、合法/危险 URL 处理、PID 回收与零泄漏扫描) |
| PROT-045 | 独立 `tester` (`3f101c2d`) | `6f1ddcd0` | passed | `auriga-contract` (35 passed，含 46 变体闭合、`contract.ts`/`json_schema` 零漂移、`wire_samples.json` 新样本与 `Debug` 全脱敏) + `clients/tests/contract-types.test.ts` 正负向 TS 类型断言全过 |
| SESS-039 | 独立 `tester` (`3f101c2d`) | `6f1ddcd0` | passed | `auriga-control-plane` (116 passed，含 `RemoteClient`/`LocalAdmin`/`RemoteNotifier` 全部拒权、`UnsupportedExternalBrowserPort` 兜底返 `CapabilityUnsupported`、`AttentionTracker` 零污染) + `auriga-transcript` (37 passed) + `elicitation_barrier_e2e` (6 passed，含同目录重启 `HeadlessHost` 后 `session_history_page` 回读 `DiagnosticNotice` 与 `PRAGMA user_version == 6`) |
| WKBN-047 | 独立 `tester` (`3f101c2d`) | `6f1ddcd0` | passed | `npm run check:web` 全绿（静态/安全边界 12/12、Vitest 24 文件 178/178 含 `mock-transport` 权限零消费与画布提醒测试、Vite 构建、Playwright Chromium+WebKit 88/88 含 `Issue #420 (D10b)` 本机交互、远程只读引导零按钮与 `DiagnosticNoticeCard` XSS 转义无执行） |
