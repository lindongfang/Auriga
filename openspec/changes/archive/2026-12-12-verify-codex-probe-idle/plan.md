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
| 集成交付门禁 | 独立 tester、reviewer | [Lens-Platform] 真实进程退出 [Lens-Harness] 失败复现、断管重试与路由保护 | 同提交用例通过且问题闭环 | passed | 双方绑定干净提交 `a25336a483c4ddd531fb2e8e1b4ce2b739744c6a`。独立验收 12/12 通过，R1 核对基线失败、进程树及真实断管重试，0 项发现。 |

## Main E2E

```yaml
mode: required
```

隔离的无头宿主通过本机协议列表入口驱动受管替身，核对真实请求、PID 和系统退出状态。

## Risks

进程枚举需要 Windows 系统权限。使用当前工作树的 `target` 避免选中其他工作树的同名替身。无外部模型交互。

## Handoff

受测提交只勾选开发项，独立验收与检视前后工作树干净。原始日志在 `testing/runs/verify-codex-probe-idle/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

Windows 受测提交 `a25336a483c4ddd531fb2e8e1b4ce2b739744c6a`。基线实测 7 项通过、1 项失败。复用健康守护时，静默探测触发两次启动和两次模型请求，见 `red-suite.log`。修复后独立 tester 实跑 8 项新增测试与 4 项既有回归，退出码 0，见 `independent-windows.log`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-087 | tester | `a25336a4` | passed | 三个客户端合并为一次探测，阻塞 900ms 越过 800ms 阈值，缓存命中、零会话、停机前整树退出 |
| ACP-088 | tester | `a25336a4` | passed | 只读请求重置计时，活跃路由完成回合，关闭休眠和在途探测分别验证停机回收 |
| ACP-089 | tester | `a25336a4` | passed | 协议错误、超时、取消释放租约，健康守护只启动一次，未影响其他路由 |

单变更与全仓规范校验、101 个宿主适配器单测、格式、Clippy、差异检查及 `npm run build:rust` 通过。全仓门禁分项复验如下。

- `npm run check` 在 WebKit 阶段有 9 项超时，前端静态检查和 180 个单测通过。用 `npm --prefix clients run test:e2e -- --workers=3` 重跑全部双内核测试，94/94 通过。
- `npm run check:rust` 中本次 8 项在全特性构建下全部通过，随后 `workspace_fs_sandbox` 的 DAEM-031 超过 4 秒限制。保留原阈值串行复跑该套件，5/5 通过。补跑剩余平台、网关、会话存储测试和全仓文档测试，退出码均为 0。详见 `rust-check.log`、`sandbox-retest.log`、`rust-remainder.log` 和 `rust-doc.log`。

使用真实 Windows 宿主和受管标准输入输出替身。macOS、Linux 和真实外部模型未执行。
