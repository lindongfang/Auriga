# Plan

## Execution Model

本地分支基于已拉取的 `origin/main`（`51928363`）。独立 tester 设计验收，独立 reviewer 执行两道门禁。主执行者在编码前门禁放行后实现与自测。

## Parallel Assessment

WP1 的组件与会话接线和 WP2 的受管替身测试写入不同文件，可并行。WP3 交付检视与验收针对同一干净提交并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 任务归属、回合与退出清理 | 无 | coder | `crates/host/src/harness_adapter/kernel/attachments.rs`、`crates/host/src/harness_adapter/drivers/codex/session.rs`、`crates/host/src/harness_adapter/drivers/codex/attachments.rs`、`docs/architecture/` 暂存目录说明 | 清理组件、真实接线及单测 | PV2 |
| WP2 | SC1–SC3 受管进程回归 | 无 | coder / tester | `crates/host/tests/codex_app_server_interop.rs`、`crates/host/tests/mock_codex_app_server.rs`、`crates/host/tests/standard_acp_interop.rs` | 正常、取消、迟回执、断连、停机及 ACP 直传回归 | PV3 |
| WP3 | 独立验收和交付检视 | WP1、WP2 | tester、reviewer | `openspec/changes/issue-519-staged-attachment-cleanup/` | 同一干净提交的审查与验收结论 | PV1–PV4 |

## Merge Order

合并 WP1、WP2 后复验真实 stdio 输入、附件清扫与文件占用路径。开发任务和测试代码进同一受测提交，随后交接 WP3。

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 仓库根目录运行 `node testing/suites/verify-suite.mjs --change issue-519-staged-attachment-cleanup` 与 `npm run check:spec` | 增量规格场景、工作包和用例映射完整 |
| PV2 | `cargo test --locked -p auriga-host --lib harness_adapter` | 文件所有权、宽限、幂等、占用与有界退出 |
| PV3 | 先编译 `mock_acp_harness` 与 `mock_codex_app_server` 测试目标，再执行 [用例](tests.md) 的宿主集成测试 | STAGE-002 至 STAGE-006 的实际调用链、清理结果和线缆断言 |
| PV4 | `npm run check`、`npm run build:rust`、`git diff --check` | 工作区编译、契约、静态护栏与测试，记录执行环境 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 回合归属和零覆写。[Lens-Platform] 断连、占用与退出。[Lens-Security] 目录边界和 Blob 保全 | PV1 通过，方案与用例无未决高危问题 | passed | `51928363` 方案基线。R1 -> R2 (clean-pass)。复核双测试过滤、回合归属发布顺序及三项绑定 Lens 的 P0 边界，新增高危 0 项。修订后 PV1 两项通过 |
| 集成交付门禁 | 独立 tester 和 reviewer | [Lens-Harness] 真实接线与线缆。[Lens-Platform] 定序、任务排空与有界重试。[Lens-Security] 安全清扫与诊断脱敏 | 同一干净提交的必需用例通过，问题闭环 | pending | R1 审阅 `db4e84df`，三项问题整改后复验 |

## Main E2E

```yaml
mode: required
```

真实宿主与生产会话句柄对接受管 stdio 替身，在隔离数据目录中核对暂存副本、原件、永久 Blob、清理时序及出站报文。

## Risks

缩时断言使用受控回合事件和有界等待，避免以固定休眠作为删完的唯一证据。Windows 真句柄禁止共享删除时验证占用，类 Unix 对打开文件允许 unlink 的差异单列。

## Handoff

开发自测后提交业务与回归代码，交独立 tester 和 reviewer 干净的受测提交。原始执行日志放在 `testing/runs/issue-519-staged-attachment-cleanup/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-519-01 | 编码前 R1 | major | `51928363`（方案基线） | 两条 Cargo 命令在参数分隔符之前传入多个过滤名，测试无法启动 | 方案工作区 | closed | R1 验证四个过滤名称存在，双过滤均只选中指定两项 |
| R1-519-02 | 编码前 R1 | major | `51928363`（方案基线） | 若先发布回合开始再安装归属，即时成功的追加附件可能提前清理 | 方案工作区 | closed | R1 核对发布前登记及即时追加跨宽限仍保留的验收断言 |
| DEL-519-R1-01 | 交付 R1 | major | `db4e84df` | 已送达但回执超时的追加输入被误当作明确拒绝，附件提前清理 | 交付修复提交 | open | 暂停受管替身的回执并验证文件在活跃期与终态后的寿命 |
| DEL-519-R1-02 | 交付 R1 | major | `db4e84df` | 构造失败的同步回滚删除未纳入关停同步边界 | 交付修复提交 | open | Windows 占用回滚与关闭并发，加真实多附件非法回归 |
| DEL-519-R1-03 | 交付 R1 | major | `db4e84df` | 同一线程的旧回合终态可提早清理当前回合 | 交付修复提交 | open | 下一回合活跃时从受管替身重发旧终态 |

## Verification Results

待记录受测提交和独立验收实测结果。
