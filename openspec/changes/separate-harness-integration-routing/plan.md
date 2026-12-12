# Plan

## Execution Model

从已抓取的 `origin/main` 基线 `51928363` 在本地功能分支实施。独立 tester 编写验收用例，独立 reviewer 负责编码前门禁。开发自测完成后，以干净提交交独立 tester 与 reviewer 验收。

## Parallel Assessment

测试设计可随规格收敛并行开展。统一解析与配置存储可分文件实现，配置和诊断入口与统一解析集成后重验。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 静态选路、配置来源与权限、驱动和诊断错误 | none | coder | `crates/host/`、`crates/control-plane/`、`crates/contract/src/lib.rs`、`docs/architecture/modules.md` | 统一解析、错误传播、存储兼容与对应验证 | 宿主与控制面 Rust 检查、协议契约检查 |
| WP2 | 独立后端集成交付 | WP1 | tester、reviewer | 本变更门禁记录 | 同一提交的验收和检视结果 | 按用例执行并核验结果 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 宿主派发、配置与诊断统一验证 | 宿主与控制面定向用例 |
| 2 | WP2 | 绑定干净集成提交 | 见 `tests.md` 与交付门禁 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 仓库根目录 `node testing/suites/verify-suite.mjs --change separate-harness-integration-routing`、`npm run check:spec` | 变更结构和需求覆盖通过 |
| PV2 | 仓库根目录 `cargo fmt --all -- --check`、`cargo test -p auriga-host -p auriga-control-plane -p auriga-contract` | 宿主路由、控制面权限、协议契约及相关线缆回归按 `tests.md` 执行 |
| PV3 | 按 `tests.md` 运行真实 Harness 定向探针 | 如实记录可用入口和真实探针完成情况 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 固定轨道、出站纯净 [Lens-Security] 来源保护 [Lens-Contract] 线格式和兼容 | 结构检查通过且高危问题闭环 | passed | `R1 -> R2 (clean-pass)`，单变更和全仓规格校验通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 派发和资源清理 [Lens-Security] 失败关闭 [Lens-Contract] 远端权限及协议字段 | 同一提交上独立门禁闭环 | pending | 待集成提交 |

## Main E2E

```yaml
mode: required
```

以宿主本地管理及远程协议客户端为入口，使用独立数据目录、受管模拟进程和连接，退出回收探针资源。真实 Harness 探针的边界见 `tests.md`。

## Risks

旧工作台添加命令按目录默认值兼容，参数字段显示随前端重构处理。真实 Harness 和跨平台用例按环境记录。

## Handoff

开发合入本地功能分支后，将受测 SHA 和用例入口交 tester 和 reviewer。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| HRI-R1-01 | R1 reviewer | major | `51928363` | 已连接宿主的诊断错误需要在 CLI 中保留 | 规划修订 | closed | R1 复核设计及 ACP-068，R2 通过 |
| HRI-R1-02 | R1 reviewer | major | `51928363` | 旧客户端默认添加需要同锁检查及提交，且不得覆盖启动参数 | 规划修订 | closed | R1 复核设计及 ACP-079，R2 通过 |
| HRI-INT-R1-01 | 集成 R1 reviewer | major | 提交前工作区 | 首次显式添加须落盘原先只在内存中发现的内置项 | 受测提交 | closed | R1 增量复核持久化顺序与 ACP-079 回归 |
| HRI-INT-R1-02 | 集成 R1 reviewer | major | 提交前工作区 | 显式探测的路径、能力和握手结果须来自同一配置 | 受测提交 | closed | R1 增量复核本地探测快照和 ACP-068/078 回归 |

## Verification Results

- 基线 `51928363` 的既有中毒锁用例确认普通创建当时继续派发。修复后同一故障的回归要求显式错误、派发次数不增加以及已接管后端成功排空。
- Windows 开发检查已通过宿主与控制面 Clippy。集成交付以独立验收的提交记录为准。
