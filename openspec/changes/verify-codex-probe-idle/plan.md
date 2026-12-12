# Plan

## Execution Model

从 `462626e2` 的干净工作树创建本地分支 `codex/514-codex-probe-idle`。独立 tester 起草用例，独立 reviewer 先审方案，开发与验收会话分离。

## Parallel Assessment

复用同一组宿主夹具，先构造反例再判定是否修复。固定受测提交后验收与检视并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 探测、保活及回收证据 | 无 | coder | `crates/host/tests/codex_app_server_interop.rs` 及其子模块、`crates/host/tests/mock_codex_app_server.rs` | 缩时进程测试与失败证据 | PV2 |
| WP2 | 最小副作用契约和实证缺陷 | WP1 | coder | `crates/host/src/harness_adapter/spi.rs`、`crates/host/src/harness_adapter/drivers/codex/daemon.rs` | 接口说明、必要修复和回归 | PV2、PV3 |
| WP3 | 集成验收与检视 | WP2 | tester、reviewer | `openspec/changes/verify-codex-probe-idle/` | 受测提交结论 | PV1–PV3 |

## Merge Order

WP1 先在原生产代码执行，WP2 合并后重跑，WP3 绑定干净的同一提交。

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `node testing/suites/verify-suite.mjs --change verify-codex-probe-idle` 和 `npm run check:spec` | 结构、覆盖与规格校验通过 |
| PV2 | 根目录先用 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 构建替身，再执行 [tests.md](tests.md) 中各组过滤命令 | ACP-087、ACP-088、ACP-089 及原有断管、休眠、双轨恢复回归实际执行并通过 |
| PV3 | 根目录 `cargo test --locked -p auriga-host --lib harness_adapter`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`git diff --check` | 单测、静态检查和差异通过，另记录全仓 `npm run check` 和 `npm run build:rust` 的执行范围 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Platform] 进程树与时序证据 [Lens-Harness] 缓存、在途租约和零覆写 | PV1 通过且无未决高危 | passed | R1 对照基线 `462626e2` 审阅六份产物，PV1 通过。请求屏障、追加式日志和停机前进程表核对可区分租约保活、重启与自动回收。已核对探测超时与断管分支及恢复线缆回归，未发现阻断或重大问题。 |
| 集成交付门禁 | 独立 tester、reviewer | [Lens-Platform] 真实进程退出 [Lens-Harness] 失败复现、断管重试与路由保护 | 同提交用例通过且问题闭环 | pending | 待锁定 |

## Main E2E

```yaml
mode: required
```

隔离的无头宿主通过本机协议列表入口驱动受管替身，核对真实请求、PID 和系统退出状态。

## Risks

进程枚举需要 Windows 系统权限。使用当前工作树的 `target` 避免选中其他工作树的同名替身。无外部模型交互。

## Handoff

本地受测提交中开发项完成、交付项待验。原始日志在 `testing/runs/verify-codex-probe-idle/`，受跟踪文件保持干净。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

待集成验收。
