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
| 集成交付门禁 | 独立 tester 和 reviewer | [Lens-Harness] 真实接线与线缆。[Lens-Platform] 定序、任务排空与有界重试。[Lens-Security] 安全清扫与诊断脱敏 | 同一干净提交的必需用例通过，问题闭环 | passed | R1 -> R2 同会话局部收口。独立 tester 与 reviewer 绑定 `559658f53fc538e3f5cddd62ea4c008e0bcb5371`，19 项通过，三项问题关闭，0 项未决高危 |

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
| DEL-519-R1-01 | 交付 R1 | major | `db4e84df` | 已送达但回执超时的追加输入被误当作明确拒绝，附件提前清理 | `c840df01` | closed | R1 与独立 tester 核验回执超时后的活跃期、终态宽限及原错误 |
| DEL-519-R1-02 | 交付 R1 | major | `db4e84df` | 构造失败的同步回滚删除未纳入关停同步边界 | `c840df01` | closed | R1 与独立 tester 核验 Windows 占用回滚与关停并发、部分暂存失败零下行 |
| DEL-519-R1-03 | 交付 R1 与 R2 局部复核 | major | `db4e84df`、`c840df01` | 同一线程的旧回合结束或不可重试错误可提早清理当前回合 | `c840df01`、`559658f5` | closed | R2 与独立 tester 核验 B 收到旧结束和旧错误后跨宽限仍可读，当前回合真实错误继续分类并脱敏 |

## Verification Results

2026-12-12 在 Windows 使用 Rust 1.98.1 和 Node.js 22.20.0。独立 tester 与 reviewer 针对同一干净提交 `559658f53fc538e3f5cddd62ea4c008e0bcb5371` 完成验收。原始证据存于 `testing/runs/issue-519-staged-attachment-cleanup/`。

- 旧主干实测当前回合无法独立回收迟到插话副本。中间提交分别复现回执超时提前删除、重复完成提前删除与旧不可重试错误中断当前回合。见 `red.log`、`red-r1.log` 和 `error-red.log`。最终版定向复测全部通过。
- Windows 全仓 `npm run check:rust` 和 `npm run build:rust` 均退出 0，覆盖格式、全特性 Clippy、单元与集成测试、架构和协议门禁、文档测试及编译。依赖审查 `cargo deny --all-features --locked --offline check` 通过。见 `rust-gate.log`、`build-gate.log`、`deny.log`。
- 桌面静态检查及 180 项前端单测通过，前端产物完成构建。默认 4173 端口已有服务，使用本地临时配置改用 45119，Chromium 与 WebKit 各 47 项通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| STAGE-001 | 独立 tester | `559658f5` | passed | 生产默认宽限 30 秒，缩时验证只读、副本隔离、空批次和重复删除 |
| STAGE-002 | 独立 tester | `559658f5` | passed | 正常和取消终态、即时和迟到回执、明确拒绝、回执超时、旧结束和旧错误 |
| STAGE-003 | 独立 tester | `559658f5` | passed | 停机、断连、真实 Windows 文件占用、回滚排空、兄弟会话与进程回收 |
| STAGE-004 | 独立 tester | `559658f5` | passed | 持锁清扫新旧目录并隔离另一实例。Windows 无法创建测试链接，链接子项记 `not-run` |
| STAGE-005 | 独立 tester | `559658f5` | passed | 原件与 Blob 对照、归属及部分暂存回滚、实收附件结构、标准 ACP 零暂存 |
| STAGE-006 | 独立 tester | `559658f5` | passed | 两轨实收启动参数、普通回合零覆写、原生恢复和 ACP 恢复无回写 |

独立逐例与 #461 补充回归合计 19 项通过，见 `acceptance-r2-build.log` 与 `acceptance-r2-windows.log`。调用实际宿主、驱动和磁盘，对端为受管 stdio 替身。真实第三方 Harness、Linux 和 macOS 未执行。
