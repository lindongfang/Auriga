# Plan

## Execution Model

基线 `85b85bac`，本地分支 `codex/516-codex-subagent-diagnostics`，初始工作树干净。主执行者负责实现，独立 tester 编写用例并验收，独立 reviewer 检视，均不继承开发对话。

## Parallel Assessment

一个宿主改动配套两层回归，串行开发。冻结受测提交后并行验收与只读检视。

本机多个工作树共用 Cargo 缓存，检查期间共享测试程序发生替换，`elicitation_barrier_e2e` 仅命中旧版 6 项。交付检查和独立复验均将 `CARGO_TARGET_DIR` 设为当前工作树的 `target` 绝对路径，核对该测试程序的 7 项包含新增回归。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 双子交错、发布前归属与根隔离 | 无 | coder | `crates/host/src/harness_adapter/drivers/codex/approvals.rs`、`crates/host/tests/mock_codex_app_server.rs`、`crates/host/tests/elicitation_barrier_e2e.rs`、`openspec/changes/fix-codex-subagent-diagnostics-516/` | 回归与最小修复、同步设计 | PV1–PV3 |
| WP2 | 固定提交验收与检视 | WP1 | tester、reviewer | `openspec/changes/fix-codex-subagent-diagnostics-516/plan.md`、`openspec/changes/fix-codex-subagent-diagnostics-516/tasks.md` | 门禁结论与证据摘要 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先用未修复的产品代码复现错误子 ID，再修复并以同一测试复验 | PV1–PV3 |
| 2 | WP2 | 测试代码随 WP1 提交，同一干净提交交接 | 独立复验 ACP-070 至 ACP-072，收尾重跑 PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `node testing/suites/verify-suite.mjs --change fix-codex-subagent-diagnostics-516`、`npm run check:spec` | 用例关联完整、规范通过 |
| PV2 | 根目录执行 [用例](tests.md) 的 Cargo 命令，先构建两个测试桩 | ACP-070 至 ACP-072 均实际命中；未知请求按 ID 回错，根恢复、跨轨、启动和配置报文不变 |
| PV3 | 根目录 `npm run check`、`npm run build:rust`、`git diff --check` | 工程与构建检查，覆盖两项宿主静态门禁；分开记录环境限制 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 根与子标识、发布屏障 [Lens-Security] 来源与脱敏 [Lens-Contract] 只读诊断及错误回包 | PV1 通过且六份产物无未关闭高危问题 | passed | R1 一轮通过，0 findings。基线 `85b85bac`，核对 #516 原文与六份产物，复跑单变更校验并核实全仓规范日志。已对照多路路由的 `-32601` 与脱敏、委派登记和发布、时间线子 ID 及 ACP-070 至 ACP-072 的断言与既有测试入口。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 恢复零覆写、双子回归 [Lens-Security] 不串台、不自动允许 [Lens-Contract] 诊断内容和线缆 | 同一干净提交独立验收和检视通过，阻断问题闭环 | passed | `930ec63a573ca7a871fbf5c695a5e11b93929c62`，R1 一轮通过，0 findings。检视确认仅调整已登记子线程映射，核对修复前后断言、发布屏障、唯一回错、脱敏和零覆写。独立 tester 复验 11/11。 |

## Main E2E

```yaml
mode: required
```

ACP-071 经本机协议客户端、宿主、共享守护路由、受管 Codex 模拟进程和时间线完成。隔离工作区、数据与日志目录，显式关闭宿主。真实标准流交互的对端是测试桩，不调用在线模型。

## Risks

已登记与已发布之间的窗口不能靠调度顺序证明。ACP-070 直接核验发布信号，ACP-071 检查客户端可见结果和原始响应。

## Handoff

按 `openspec/config.yaml` 交接同一分支、干净 Git 提交及六份产物，原始结果存入 `testing/runs/fix-codex-subagent-diagnostics-516/`。交付前保持任务 2.1 未勾选。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 合入主线 `ef52b0ca` 后，#506 已占用原编号，本变更的 `ACP-063` 至 `ACP-065` 按原顺序改为 `ACP-070` 至 `ACP-072`。下表按新编号引用原验收快照。适配驱动装配返回值后，在 Windows 复测宿主 14 项、会话恢复 17 项、Harness 规则 11 项和依赖门禁 8 项，均通过。

- Red Check（Windows，产品代码 `85b85bac`）：新增路由单测与受控进程测试各命中 1 项，均报实际 `codex-thread:child-a`、预期 `child-a`，退出码 101。修正观察回调后原两个断言均通过，另 9 项既有宿主回归通过。详见本地 `red-unit.log`、`red-e2e.log`、`final-focused.log` 和 `host-regression.log`。
- `npm run check` 在 WebKit 两项超时处退出 1，之前规范、前端静态检查、12 项边界检查和 180 项单测通过。保持原超时，执行 `npm --prefix clients run test:e2e -- --workers=4`，Chromium 与 WebKit 共 94/94 通过。Rust 部分单独执行，弃用共享目录的全仓结果。
- 独立目录首次全仓测试有两项 DAEM-033 超时，串行复验及原并发重跑均通过。`npm run check:rust`、`npm run build:rust` 最终均退出 0，含发布前单测、`elicitation_barrier_e2e` 7/7、Harness 规则 11/11 和依赖门禁 8/8。详见 `isolated-recheck.log`、`isolated-build.log`。未执行 macOS、Linux、真实模型、硬件与 Release 专项探针。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-070 | 独立 tester | `930ec63a` | passed | 1/1，未发布时两个子线程和根共 4 条诊断，未登记来源无事件，发布信号未改变。 |
| ACP-071 | 独立 tester | `930ec63a` | passed | 1/1，5 个未知请求各回一次 `-32601`，4 条诊断内外层归属正确，A 的审批与提问各一次并显式取消。流、回包、日志、双库脱敏与零覆写通过。 |
| ACP-072 | 独立 tester | `930ec63a` | passed | 9/9，根编码、恢复、跨轨拒绝及原有交互通过。首次沙箱进程枚举受限，原命令在沙箱外通过，模拟进程归零。 |

独立验收使用 Windows 本地隔离目录与受管模拟进程，执行前后工作树干净，记录见 `tester-*.log`。两道门禁无待关闭问题。
