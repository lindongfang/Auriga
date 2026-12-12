# Plan

## Execution Model

基线 `51928363`，工作分支 `codex/issue-521-optional-driver-defaults`。独立 tester 编写验收用例，独立 reviewer 检查六份产物。编码前门禁通过后进入开发。集成交付固定本地干净提交，tester 与 reviewer 分别在独立会话中执行验收和检视。

## Parallel Assessment

缺省契约与 Codex 返回值可分别验证。测试入口共享宿主与模拟对端构建，合并在同一开发工作包中。固定集成提交后并行执行独立验收和检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 缺省拒绝、结果回报与双轨回归 | 无 | coder | `crates/host/src/harness_adapter/`、`crates/control-plane/src/ports/harness.rs`、`crates/host/tests/` 中涉及的集成用例、任务记录 | 两层默认实现、Codex 结果修正、入库回归及受测提交 | PV1–PV4 |
| WP2 | SC1–SC3 独立验收与交付检视 | WP1 | tester 与 reviewer | 受测源码只读，证据存 `testing/runs/add-optional-driver-defaults/`。门禁结论回填计划及任务 | 同一 SHA 的验收与检视记录 | PV1–PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 最小替身和归档回包验证实际实现 | 两层单测、双轨与硬删除回归 |
| 2 | WP2 | 独立验收固定本地版本 | 门禁修复按影响重验，纯文档收尾复跑 PV1 |

## Project Verify

下列命令在仓库根目录运行。按 [验收用例](tests.md) 的入口确认实际命中数量和关键断言。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change add-optional-driver-defaults` 与 `npm run check:spec` | ACP-078 至 ACP-081 覆盖全部增量场景，全仓规范校验通过 |
| PV2 | `cargo test --locked -p auriga-host --lib optional_session_operations` 与 `cargo test --locked -p auriga-control-plane --lib optional_session_operations` | ACP-078 最小实现基线缺少必实现方法，修复后四项精确拒绝且无副作用 |
| PV3 | 先构建两个受管测试对端，再运行 ACP-079 至 ACP-081 所列宿主集成测试 | 归档回包在旧语义下触发断言失败，修复后与下行报文相符。双轨能力、前缀隔离、实际出站参数、恢复后零覆写及关闭回归通过 |
| PV4 | `npm run check:web`、`npm run check:rust`、`npm run build:rust`、`git diff --check`、`git status --short` | 本地工程、跨内核浏览器回归和实际构建，逐项记录覆盖及环境限制 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 缺省路径、双轨能力与出站参数。[Lens-Contract] 原生删除与归档、协议回包 | PV1 通过，六份产物无待关闭高危问题 | passed | R1 审查 `51928363` 与六份规划产物，PV1 通过。核对能力声明、静态路由、确定性生命周期、恢复零覆写和两类删除结果。0 findings。 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Harness] 未实现能力的副作用、真实选路和生命周期。[Lens-Contract] 两层结果语义和协议断言 | 同一干净提交必需用例通过，问题闭环 | pending | 待绑定提交 |

## Main E2E

```yaml
mode: required
```

ACP-080 复用宿主本机协议和受管 Codex 模拟进程，验证 Worktree 硬删除结果和共享进程的健康会话。ACP-081 使用两个轨道的受管协议对端，检查标准流请求和实收启动参数。每例隔离工作区、宿主数据目录与环境，检查会话和进程关闭。

## Risks

区分缺省拒绝、真实对端能力缺失和归档成功。最小替身证明缺省方法从未调用启动入口，真实进程断言证明已实现操作和归档请求确实发出。

## Handoff

开发任务随代码和验收资产提交。集成任务保持未勾选，按 `git rev-parse HEAD` 和干净工作树交接。验收记录按环境注明限制，原始日志保存在 `testing/runs/add-optional-driver-defaults/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 开发复现：两层最小替身在基线分别触发 Rust `E0046`，对应 `red-port.log`、`red-backend.log`。旧 Codex 在 ACP-035、ACP-051 均通过实收归档报文核对，随后分别在适配器结果与客户端硬删除回包的原生删除断言失败，见 `red-codex.log`。
- 开发自测：两个最小替身单测、19 个定向集成测试和 22 个架构守护测试通过。前端静态检查、12 个边界测试、180 个单测与构建通过。浏览器默认并发首轮有 6 个 WebKit 用例超时，改用 4 个工作进程重跑 Chromium 和 WebKit，94 项全部通过。
- Windows 工程检查：`npm run check:rust` 通过格式、Clippy 和工作区单测，集成测试仅 DAEM-031 的 Git 输出时限断言失败。用 `cargo test --locked --offline -p auriga-host --all-features --test workspace_fs_sandbox -- --test-threads=1` 单独重跑该测试目标，5 项通过。提前中断的文档测试用 `cargo test --locked --offline --workspace --doc` 补跑，14 项通过。共享构建目录中首次 `npm run build:rust` 出现与当前源码不符的诊断回调返回类型，改用 `CARGO_TARGET_DIR=.tmp/issue-521-target` 重新编译同一源码，构建退出 0。见 `check-rust.log`、`retest-workspace-fs.log`、`rust-doc.log`、`build-rust-isolated.log`。
- 集成验收待执行。
