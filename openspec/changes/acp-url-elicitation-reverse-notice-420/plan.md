# Plan: 标准 ACP `url` 模式网页授权安全确认卡与未知反向请求只读诊断提示（#420 / D10b）

## Execution Model

- 本变更在本地功能分支 `issue619_implementation` 上依据 [openspec/config.yaml](../../config.yaml) 实施：当前 `WP1`（`auriga-platform`、`auriga-contract`、`auriga-transcript`、`auriga-harness-driver`、`auriga-control-plane`、`auriga-host`、`clients/`、`docs/architecture/protocol.md` 及本 6 产物变更定义）已完成代码实现与本机验证；待交由独立 `tester` 与独立 `reviewer` 完成编码前/集成门禁后再在纯文档收尾提交中执行归档原子四步。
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
| 编码前门禁（变更规格与设计靶点审阅） | 待指派独立 `reviewer` | `[Lens-Harness]` `[Lens-Security]` `[Lens-Contract]` `[Lens-Frontend]`：核查 URL 白名单与 `initialize` 协商条件、`LocalOwnerOnly` RBAC、完整 URL 内存不落库、46 变体契约脱敏与零 `innerHTML` | `verify-suite.mjs --change acp-url-elicitation-reverse-notice-420` 与 `npm run check:spec` 通过且无未决高危问题 | pending | 待独立 `reviewer` 执行编码前门禁审阅（禁止自审代签） |
| 集成交付门禁（受测快照全栈核验） | 待指派独立 `reviewer` 与 `tester` | `[Lens-Harness]` `[Lens-Security]` `[Lens-Contract]` `[Lens-Frontend]`：核查实现 diff、E2E 真进程 `-32601` 与 OAuth 零泄漏证据、双内核前端合规性 | 独立 `tester` 通过且独立 `reviewer` 两步收敛标 `passed` | pending | 待独立 `tester` 与 `reviewer` 对受测快照完成集成交付门禁 |

## Main E2E

```yaml
mode: required
```

## Risks

- `[Windows 下共享 CARGO_TARGET_DIR 被用户运行中的后台守护进程 auri.exe 锁定]` → 在运行 `auriga-host` 全量构建/集成测试时使用被忽略的隔离目标目录 `.target-wt` 并限制 `CARGO_BUILD_JOBS=2`，零触碰用户运行进程。
- `[宿主内存 URL 在进程重启/崩溃时丢失]` → 符合安全设计预期（停机与失败即关闭挂起提问为 `Cancelled`，历史只展示脱敏终态卡片，不存储或重放敏感 OAuth 凭据）。

## Handoff

- 当前工作分支：`issue619_implementation`；`WP1` 已完成全栈代码实现与本会话验证并保留 `tasks.md` 中 `2.1` 为未勾选，待独立 `tester` 与 `reviewer` 完成独立门禁后推进归档。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 执行者与范围：本会话自测（`issue619_implementation` 本地工作区，尚待独立 `tester` 与 `reviewer` 签核独立门禁）
- 已运行检查摘要：待全部收尾编辑结束后统一执行 `npm run check:spec`、`npm run check:web` 与 `$env:CARGO_TARGET_DIR = "$PWD\.target-wt"; $env:CARGO_BUILD_JOBS = "2"; npm run check:rust` 并在此更新确切汇总（独立 `2.1` 门禁记为 pending）。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-059 | 本会话（自测） | workspace-uncommitted | pending | 本会话已通过 `auriga-platform::browser::tests`、`auriga-harness-driver` 与 `elicitation_barrier_e2e` 自测，待独立 `tester` 签核 |
| PROT-045 | 本会话（自测） | workspace-uncommitted | pending | 本会话已通过 `auriga-contract` 单测、`ts_bindings`/`json_schema` 零漂移及 `npm run check:web`，待独立 `tester` 签核 |
| SESS-039 | 本会话（自测） | workspace-uncommitted | pending | 本会话已通过 `auriga-control-plane`、`auriga-transcript` 与 `elicitation_barrier_e2e` 自测，待独立 `tester` 签核 |
| WKBN-047 | 本会话（自测） | workspace-uncommitted | pending | 本会话已通过 `npm run check:web`（TS/ESLint/边界/Vitest/Vite/Playwright 双内核），待独立 `tester` 签核 |
