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
| 集成交付门禁 | Tech/Sec、Spec/QA | [Lens-Platform] [Lens-Security] [Lens-Harness] [Lens-Frontend] 异常释放、真实下行和连续性 | 必验均通过，独立验收及检视通过，问题已关闭 | blocked | e35c15cfd40b502b638361607b2ea062f92ebe35，R1 Tech/Sec 与 Spec/QA 检视均 passed，未触发 R2。tester 确认 Windows 全过，Linux 和 macOS 的 VPD-005、006 未实跑，独立验收不放行。 |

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
| VPD-Q01 | tester，R1 双视角复核 | minor | e35c15cfd40b502b638361607b2ea062f92ebe35 | 原 Codex 参数测试在释放规格句柄前尝试清理，会留下空目录 | 无 | closed (invalid) | 双视角核实基线已存在，非新增产品问题。新取消测试显式释放；本轮仅清理已核实的空夹具，见 `fixture-observation.txt`、`empty-fixtures.log`。原测试的清理顺序仍待另处维护。 |

## Verification Results

基线 `86e8568f` 与 `c368357c` 平台树均为 `f8366530`。独立重建 `before.csv` 中新根并发 12/12 组单侧 Occupied / Validate / Some(32)，顺次与预备各 3/3 双侧成功。两角色命中分别为 ACP 侧 4 次、Codex 侧 8 次，均在创建方。Windows x64，`cargo build --locked -p auriga-platform` 后用 `rustc --edition 2024 probe.rs --extern auriga_platform=<rlib> -L dependency=<debug/deps>` 链接两次，同一源码 SHA-256 前缀 `9705505270ab6655`，传入不同不存在的短目录。`after.csv` 逐行 12/12、3/3、3/3 双成功，程序退出码由 101 变为 0，输入与工具产物摘要见 `before-hashes.txt`、`after-hashes.txt`。

`cargo test --locked -p auriga-platform --lib vpd_001 -- --nocapture` 在 `9be945ea` 上应用 `red-hooks.diff` 并将 `red-preparation_tests.rs`（SHA-256 前缀 `35b4af4d12f308bd`）放到 `crates/platform/src/fs/preparation_tests.rs`，暂停已验证的删除句柄，竞争方两次均报 Occupied / Validate / Some(32)，退出 101，见 `red.log`。修复后同断言 2/2，扩展为 `vpd_` 后 8/8（`vpd-8.log`）。按卷号、文件索引和受控名登记在途操作，每个活跃键一个唤醒信号，退栈移除并通知，不持表锁做 I/O。两个调用点共用 `drivers/mod.rs` 中仅准备目录的阻塞任务。

开发定向结果（独立验收另列）：平台全包首轮 98 通过、3 忽略，驱动库 174 通过。ACP-057 1、Codex issue514 8、有界并发 2、依赖 19、驱动治理 18 均通过，见 `platform.log`、`dev-*.log`。格式、全仓 Clippy 及最后两包 Clippy 通过。Linux x64 和 macOS arm64 仅交叉检查平台测试编译。前端单测 966 通过，两核 IVW-012 表单请求 4/4；`check-web.log` 全量 392 通过、290 失败，其中 270 条缺少共享浏览器目录中的 PrintDeps.exe，其余含超时。保留首轮，独享环境另验。

受测版本 `e35c15cfd40b502b638361607b2ea062f92ebe35`，验收前后跟踪文件干净。独立 tester 按 [tests.md](tests.md) 实跑，修前故障检查按预期退出 101，修后下表已执行项均退出 0。仅记录提交继承本版结论。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VPD-001 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | 独立导出 86e8568f，原实现复用侧两种角色 2/2 报错误 32，修后 2/2 双成功。`red-roles.log`、`platform.log`。 |
| VPD-002 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | 独立基线新根 10/12 单侧错误 32（创建方 ACP 4、Codex 6），顺次与预备各 3/3 成功。修后 12/12、3/3、3/3 双成功，核查 36 个叶。`red-probe.csv`、`probe.csv`。 |
| VPD-003 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | `platform.log`，同名及大小写变体等待，不同根与不同叶在放行前完成，重开身份一致。 |
| VPD-004 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | `platform.log`，不兼容删除句柄、权限异常、目录联接、污染、独占冲突按原合同拒绝并可恢复。 |
| VPD-005 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | Windows 平台包 99 通过、3 默认忽略。异常与失败均清除本键并可重开，`platform.log`。 |
| VPD-005 | tester / Linux、macOS | e35c15cfd40b502b638361607b2ea062f92ebe35 | not-run | Linux、macOS 无原生运行环境，未实跑受控资源回归。 |
| VPD-006 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | Windows `runtime.log` 174/174，含两处准备取消及缓存，`acp.log` 1/1、`codex.log` 8/8、`bounded.log` 2/2。 |
| VPD-006 | tester / Linux、macOS | e35c15cfd40b502b638361607b2ea062f92ebe35 | not-run | Linux、macOS 未实跑运行库与受控子进程，需分别原机执行。 |
| VPD-007 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | `vpd007.log`，两内核两宽度 4/4，未重试，列表请求累计 0、1、1，仅证明 Vue 行为。 |
| VPD-008 | tester / Windows x64 | e35c15cfd40b502b638361607b2ea062f92ebe35 | passed | `readback-summary.json`、`continuity.jsonl`、`native-check.json`。同版普通与解包程序首次各 3/3，逐进程与报文核对见下。 |

### Windows 实窗与原件

独立 tester 在 Windows x64 10.0.26300、PowerShell 7.7.0、Node v22.20.0 执行。上表文件相对于本地 `testing/runs/fix-vi-076-probe-dirs/acceptance-e35c15cf/`。按 PV5 从干净提交导出并构建，`package.log` 退出 0，未启用 development。用构建记录中的 Assembly SHA-256 `56b11f1bbee5756ea8a9c6726b7a9e93fca7a1154c35bc9a83f3f7b0896f18ae` 执行 `npm run check:package:windows -- --out D:\v076x\a --sha256 <上述摘要> --scratch D:\v076x\t\read`，退出 0。核对 1 个 MSI、27 项输入、9 项表检查，MSI SHA-256 `79814a48f61520e2a217211b8e799a8a2475151276194d6cdd16dec5728cd85a`，普通和解包节点及桌面分别匹配 `fd2bea1520eda8aa`、`a1a98de311582292` 前缀。`mock-source.txt` 和 `mocks-clean.jsonl` 可核静态 x64 夹具，`node-runtime.json` 可核观察器。

六个独立新根在 `D:\v076x\t\`，o 为普通、u 为 MSI 解包。按 [VPD-008](tests.md#vpd-008-同版普通与-msi-解包实窗六组) 运行，每次原时限、首次尝试、无补查。每组实收 ACP 仅 `initialize` 后退出，Codex `initialize → initialized → model/list` 后存活，均未提前建会话。按进程号与创建时刻核实，首次关闭前后同节点，最终退出及端点、数据锁释放均已确认。

| 新根 | 阶段 | 检查点 | 驱动事件 | 首次探测 ACP / Codex | 发送 / 终态 | 场景结果 |
| --- | ---: | ---: | ---: | --- | --- | --- |
| o-active、u-active | 各 11 | 各 29 | 各 20 | 各 1 / 1 | 各 2 / 2 | 运行中关窗、重开、重启及恢复通过 |
| o-approval、u-approval | 各 7 | 各 21 | 各 16 | 各 1 / 1 | 各 1 / 1 | 原审批一次交付、关窗、重开与停机对账通过 |
| o-shared、u-shared | 各 11 | 各 40 | 各 33 | 各 1 / 1 | 各 3 / 3 | 同一进程双工作区，首轮定向取消不影响另一轮，重启恢复通过 |

两位审查者同轮复核 97 份原件摘要，`native-check.json` SHA-256 前缀 `73a54a45688f26f4`，`continuity.jsonl` 前缀 `05183a9e6da66cfd`。58 个阶段、180 条检查点、138 个实收事件、12 发与 12 终态、14 次历史对账、4 次恢复。原整合 6.17 的 6 次实窗失败保留，缺少当时的系统码，不能认定逐次唯一原因。当前六组未观察到另一个冷探测失败原因。未跑可选远端观察、真实厂商或付费交互、安装维护及发布验证。

### 工程复核与交回

以下日志相对于 `testing/runs/fix-vi-076-probe-dirs/`。PV1 两项通过，见 `tested-single.log` 和 `tested-spec.log`。`npm run check:supply:rust:offline` 退出 0，仅本机离线输入，未运行在线 npm 审计。工程检查分开计，不能代替 Windows 实窗或跨平台实跑。

- 前端 `web-private.log` 通过静态、966 单测和构建，进入浏览器阶段时默认端口被占用。改用独享浏览器、24175–24177 端口及忽略目录中的测试副本，执行 `npm --prefix clients run test:e2e -- --config test-results/vi076/playwright.config.ts --workers=3 --retries=0`，退出 0。`web-ownports.log` 682/682；`web-port-equivalence.csv` 核实 53 份文件仅端口、启动目录和导入相对路径变化。原始 `check:web` 非零，独立单请求用例使用原配置。
- 补充的替身直连脚本前三次原版空启动返回 null，未直接获得具体系统错误；保留 `driver-wire.log`、`wire-c.log`、`wire3.log`，独立于六窗。组包后原版 `verify-desktop-drivers.mjs` 复跑退出 0，见 `wire-after-msi.log`，覆盖 11 检查点和 47 拒绝分支。
- 按 `check:rust` 分步执行，Vue 正式构建、`cargo fmt --all --check`、全仓 Clippy 和文档测试通过。首轮 Git 工作树预算与两项 DAEM-033 宿主指令等待超时；`ws-summary.log` 各项退出码依次为 0、101、101、0。降低构建并行度，在独享短根按原时限复跑，`recheck-summary.log` 两项退出 0。`recheck-unit.log` 单元与二进制 822 通过、5 忽略；`recheck-all.log` 全部测试目标加 `--no-fail-fast`，1429 通过、52 忽略（含重复的单元目标，不相加）；`ws-doc.log` 34 通过。
- `cargo check --locked --offline --target <目标> -p auriga-platform -p auriga-harness-runtime --tests` 在 `x86_64-unknown-linux-gnu` 和 `aarch64-apple-darwin` 均退出 0，原件 `compiled-<目标>.log`。当前 Windows 无 WSL 发行版或 macOS 实机，仅验证编译。

仅交本地候选，`2.1` 保持未勾选。接入前需在 Linux 和 macOS 实机分别跑 VPD-005、006，交独立角色复核缺项。VI-046 如同时改 `controlled.rs`，先核对路径规范化与身份绑定，再保留 `private` 在调用 `exclusive` 前登记、按身份重开后释放的顺序。组合提交重新执行短根和长根首次双目标、负向及六窗，交整合负责人决定接入与原问题关闭。未合并、未推送、未启动 7.1。
