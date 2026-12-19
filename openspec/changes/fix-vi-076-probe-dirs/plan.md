# Plan

## Execution Model

主执行者兼 coder，独立 tester 负责用例与验收，Tech/Sec 及 Spec/QA 分别审查。均独立于开发对话。仅主执行者维护计划及任务。基线 `86e8568f`，分支 `codex/fix-vi-076-probe-dirs`，工作区 `C:\Users\jack\.codex\worktrees\vi076\Auriga`；独享构建 `..\target`，私有短根 `D:\v076x`。原整合只读。

## Parallel Assessment

先锁定规划并双视角审查，再串行完成同一符号的测试与修复。干净提交上可并行组包、独立平台验收与审查。并行 Cargo 使用不同 target，实窗独占交互桌面。tester 向两位审查者和主执行者回传逐例结果，原轮核实问题，有效重大问题按规则再独立复审一次。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC2、SC3 精确交叠与拒绝 | 无 | coder | `crates/platform/src/fs/` | 失败对照与可重复单测 | PV2 |
| WP2 | SC1–SC3 同键协调、错误释放 | WP1 | coder | `crates/platform/src/fs/`、`crates/harness-runtime/src/harness_adapter/drivers/` 的两处直接调用、`testing/ci/windows/desktop-continuity.ps1`、本变更目录 | 最小修复、实现说明及自测 | PV1–PV4 |
| WP3 | SC1–SC3 独立验收与交付检视 | WP2 | tester、两位 reviewer，主执行者记录 | `testing/runs/fix-vi-076-probe-dirs/`、本变更计划及任务 | 同版六窗、逐例结论及复验边界 | PV1–PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先确认原故障 | 两角色、对照及安全拒绝 |
| 2 | WP2 | 同平台路径 | 原断言、平台和直接消费者 |
| 3 | WP3 | 仅本地交付，未授权接入 | 组合后重跑 PV1–PV5，VI-046 另验长根 |

## Project Verify

均从仓库根执行。按[外部数据复用](../../../docs/architecture/operations.md#4-验收中的外部数据复用)使用锁定依赖的本机离线缓存，验明锁文件和工具版本。浏览器二进制按 Playwright 锁定 revision；Node v22.20.0 由构建端预核 OpenJS 签名与摘要。无付费调用、外传或在线 npm audit。tester 独立核验输入及执行；不得以快照或浏览器模拟替代实窗。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change fix-vi-076-probe-dirs`、`npm run check:spec` | 本变更映射与全仓结构均通过 |
| PV2 | `cargo test --locked -p auriga-platform`，基线与修后同一 `probe.rs` | VPD-001、VPD-002、VPD-003、VPD-004、VPD-005，实际命中交叠、压力对照及拒绝恢复 |
| PV3 | `npm run check:rust`，另按名跑 `probe_cache`、`acp_057`、`probe_idle`、`bounded_concurrent`，先构建同目录双替身和节点 | VPD-005、VPD-006，覆盖编译、协议、架构、单飞、缓存、取消及进程回收；记录三平台实际执行范围 |
| PV4 | `npm run check:web`，`npm --prefix clients run test:e2e -- tests/e2e/vue-config.spec.ts -g IVW-012` | VPD-007，Chromium、WebKit 确认一次请求；与驱动实收分列 |
| PV5 | `npm run package:windows -- --out D:\v076x\a --offline`，按[组包指南](../../../testing/guides/windows-node-desktop.md)复读、核实替身、观察器和实窗 | VPD-008，普通与实际 MSI 解包件同版同摘要，六组逐条审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | Tech/Sec、Spec/QA | [Lens-Platform] [Lens-Security] [Lens-Harness] [Lens-Frontend] 协调粒度、权限、双目标与证据 | 两项结构校验及双视角通过，问题已关闭 | passed | R1 P1 至 P2（计划 SHA-256 前缀 DD9CD37B4BD0）。Tech/Sec 复核 VPD-T01 关闭，Spec/QA 确认八例和逐进程证据。`p2-single.log`、`p2-spec.log` 均退出 0，无有效高危。 |
| 集成交付门禁 | Tech/Sec、Spec/QA | [Lens-Platform] [Lens-Security] [Lens-Harness] [Lens-Frontend] 异常释放、真实下行和连续性 | 必验均通过，独立验收及检视通过，问题已关闭 | pending | 等待受测提交 |

## Main E2E

```yaml
mode: required
```

Windows x64 使用 `testing/ci/windows/desktop-continuity.ps1` 和 `desktop-driver-audit.mjs` 原断言。两个版本各跑 active、approval、shared，单独新根，按 `windows-owner.ps1` 管理进程，隔离端口。首次打开不补查，按进程创建时间、实收报文和阶段前缀核实两目标、任务、审批、共享、关窗再附着及适用场景重启恢复，最终核实本轮整树退出。仅用合成数据，保留本地原件。

## Risks

同步段无跨 await 等待。外部冲突仍拒绝。历史原件在指定位置缺失，6.17 原六组失败照旧，不能倒推实窗错误码。其他平台或环境缺项如实记 not-run，必验未全过不放行。

## Handoff

[验收定义](tests.md)及[设计](design.md)随专项提交。按 PV2 复现、PV5 验证，证据根 `testing/runs/fix-vi-076-probe-dirs/`。同版独立核定 HEAD 与干净状态，期间冻结跟踪文件。不改原问题记录、不归档。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VPD-T01 | R1 Tech/Sec | minor | pre-code P1 | 同键同步等待可能占用异步工作线程 | pre-code P2 | closed | Tech/Sec 原轮复核 Windows 持久根阻塞隔离、取消与资源释放，Spec/QA 复核范围。 |

## Verification Results

基线 `86e8568f` 与 `c368357c` 平台树均为 `f8366530`。独立重建 `before.csv` 中新根并发 12/12 组单侧 Occupied / Validate / Some(32)，顺次与预备各 3/3 双侧成功。两角色命中分别为 ACP 侧 4 次、Codex 侧 8 次，均在创建方。Windows x64，`cargo build --locked -p auriga-platform` 后用 `rustc --edition 2024 probe.rs --extern auriga_platform=<rlib> -L dependency=<debug/deps>` 链接两次，同一源码 SHA-256 前缀 `9705505270ab6655`，传入不同不存在的短目录。`after.csv` 逐行 12/12、3/3、3/3 双成功，程序退出码由 101 变为 0，输入与工具产物摘要见 `before-hashes.txt`、`after-hashes.txt`。

`cargo test --locked -p auriga-platform --lib vpd_001 -- --nocapture` 在 `9be945ea` 上仅叠加测试及 `red-hooks.diff`，暂停已验证的删除句柄，竞争方两次均报 Occupied / Validate / Some(32)，退出 101，见 `red.log`。修复后同断言 2/2，扩展为 `vpd_` 后 8/8（`vpd-8.log`）。按卷号、文件索引和受控名登记在途操作，每个活跃键一个唤醒信号，退栈移除并通知，不持表锁做 I/O。两个调用点共用 `drivers/mod.rs` 中仅准备目录的阻塞任务。

开发定向结果（独立验收另列）：平台全包首轮 98 通过、3 忽略，驱动库 174 通过。ACP-057 1、Codex issue514 8、有界并发 2、依赖 19、驱动治理 18 均通过，见 `platform.log`、`dev-*.log`。格式、全仓 Clippy 及最后两包 Clippy 通过。Linux x64 和 macOS arm64 仅交叉检查平台测试编译。前端单测 966 通过，两核 IVW-012 表单请求 4/4；`check-web.log` 全量 392 通过、290 失败，其中 270 条缺少共享浏览器目录中的 PrintDeps.exe，其余含超时。保留首轮，独享环境另验。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
