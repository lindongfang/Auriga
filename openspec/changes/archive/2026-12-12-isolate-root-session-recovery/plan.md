# Plan — 隔离根会话冷恢复（#533）

## Execution Model

基线为 `85b85bac`。主执行者协调方案，独立 tester 编写[用例](tests.md)。编码前由独立 reviewer 在结构校验通过后审阅六份产物。通过后由 coder 在本地功能分支实施、自测并提交。集成交付由不继承开发对话的独立 tester 和 reviewer 针对同一干净提交并行验收与检视。

## Parallel Assessment

监督表、恢复和退出共享同一组状态转换。先固定跨根失败证据，再接入按根的恢复与生命周期裁决，避免两个实现同时修改同一个会话中枢。独立验收和检视只在集成版本固定后并行进行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 与 SC3 的正常恢复，跨根隔离及同根合并 | 无 | coder | `crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/domain/session_hub/`、`crates/control-plane/src/m2_tests.rs` 及其测试子模块、`docs/architecture/modules.md` | 可复现的屏障回归、私有监督表、共享准备和唯一发布、模块职责 | PV1，覆盖 SESS-042 至 SESS-044、SESS-049 |
| WP2 | SC2、SC3，创建与退出、旧结果失效 | WP1 | coder | WP1 路径及 `crates/control-plane/src/tests.rs`、`crates/host/tests/harness_governance_d1_d11_e2e.rs` | 创建与派生预留、硬删与工作区清理失效、退出协调、停机关闭准入、竞态回归与职责说明 | PV1 至 PV5，覆盖 SESS-045 至 SESS-048、SESS-050，重跑 WP1 |
| WP3 | SC1 至 SC4，集成交付 | WP2 | 独立 tester、reviewer 与主执行者 | `testing/runs/isolate-root-session-recovery/`、本变更 `tests.md`、`plan.md` 和 `tasks.md` | 同一提交的验收、检视、问题闭环与结果摘要 | PV0 至 PV5，逐项核验 SESS-042 至 SESS-050 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先让旧实现确实在 A 的屏障前阻断 B、C，再改锁范围 | PV1，核对实际命中与前后顺序 |
| 2 | WP2 | 依赖 WP1 的预留身份和同步发布，交接前完成所有代码与测试改动 | PV0 至 PV5 |
| 3 | WP3 | 固定单一受测提交，验收和检视互相独立 | 修复后按影响面增量复验，纯文档收尾重跑 PV0 |

## Project Verify

全部命令从仓库根运行。对每个筛选命令核对执行的用例名和数量。可用 `--target-dir target` 使同一工作区的测试与受管替身使用相同的构建目录。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV0 | `node testing/suites/verify-suite.mjs --change isolate-root-session-recovery`、`npm run check:spec` | 六份产物、覆盖表、套件和链接校验通过 |
| PV1 | `cargo test -p auriga-control-plane --locked -- --test-threads=2` | SESS-042 至 SESS-049 全部断言通过，含失败前后对照。既有定序、空闲、工作树、取消、硬删与审批回归无退化 |
| PV2 | `cargo test -p auriga-host --locked --test workspace_dependency_rules --test harness_governance_rules` | SESS-050 依赖方向、双库隔离和驱动治理均通过 |
| PV3 | `cargo test -p auriga-host --locked --no-run --test mock_acp_harness --test mock_codex_app_server` 后按 SESS-050 执行两个线缆测试命令 | 三个治理场景和一个标准 ACP 恢复场景均实际执行，进程参数、零隐式覆写、缓存和取消边界保持 |
| PV4 | `cargo test -p auriga-host --locked --test m2_lifecycle_external_backup -- sess_015_idle_reclaim_transparent_resume sess_018_archive_hard_delete --test-threads=1` | 复用 PV3 的替身。SESS-046、SESS-047、SESS-049 相关的透明恢复、硬删除与进程隔离回归通过 |
| PV5 | `cargo fmt --all --check`、`cargo clippy -p auriga-control-plane --all-targets --locked -- -D warnings`、`git diff --check` | 格式、静态检查和实际差异无误。完整工程检查沿用 `npm run check` 与 `npm run build:rust`，按实际执行范围记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Security] 主子串行、唯一发布、取消和过期结果隔离。[Lens-Harness] 保活和退出归属、恢复零隐式覆写、屏障与线缆断言 | PV0 通过，六份产物经独立审阅，无未关闭阻断项，按仓库规则完成必要的 R2 | passed | R1 -> R2 (clean-pass)。基线 `85b85bac`，PV0 通过。R1 审阅六份产物，增量复核并关闭 RSR-01。独立 R2 对照归档入口、配置写回、退出与恢复路径复核修订方案和 SESS-047，并核对准入、主子唯一邮箱、共享守护隔离和恢复零隐式覆写。无新增 blocker 或 major。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Security] 真实代码与回归对照、等待者和实例退出、审批唯一性。[Lens-Harness] 下行参数、单会话取消和跨根隔离 | 同一提交独立验收与检视通过，阻断问题闭环 | passed | R1 -> R2 (clean-pass)。R1 和 tester 在 `0b739c8e` 提出 RSR-02 至 RSR-05。修复后两者基于干净提交 `aa81e5b36f758199d98185a18dacd62c70786afd` 并行复核并分别销单。独立 R2 在该提交复核生命周期、归档写入、淘汰与删除的上下游，核查准入、串行审批和原生恢复隔离，0 findings。 |

## Main E2E

```yaml
mode: required
```

PV3 和 PV4 使用本机协议客户端经 `Hello`、真实宿主和控制面访问隔离数据库及受管协议替身，核对进程、线缆、订阅终态与水位，结束后回收进程和临时目录。跨根完成顺序由 PV1 在生产会话中枢的可控端口上直接验证。协议替身不代表真实模型验收。

## Risks

- 使用单连接串行派发或持有测试替身的全局锁，都会掩盖监督表的真实等待关系。不同根使用独立请求，先确认读端进入、再验证其他根完成，失败路径也放行并回收。
- Windows 下 `tasklist` 受限会令进程存活断言失真。核对查询权限，必要时在有权限的隔离环境重跑，不移除断言。

## Handoff

交接本目录六份产物、[仓库流程](../../../config.yaml)、基线和 `git rev-parse HEAD` 返回的受测提交，确认工作区干净。所有自动化验收代码随开发任务提交，集成任务保持未勾选。原始日志仅存 `testing/runs/isolate-root-session-recovery/`。修复按稳定 ID 交原提出者复核，门禁通过后仅做文档收尾与归档。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| RSR-01 | 编码前 R1 [Lens-Harness] | major | pre-code R1，基线 `85b85bac` | 初版归档先删缓存再向邮箱请求清理。在途配置更新此时完成会重新写入保留覆写（`session_hub.rs` 第 3536、3561 行），原邮箱命令仅清执行体字段（第 3725 行）。卸载后恢复会重新下发已撤销的配置。 | pre-code R1 修订，`design.md` 与 SESS-047 | closed | R1 复核了先等邮箱或排空、再核验实例并清缓存的顺序。SESS-047 用驱动应答屏障固定交错，核对实际恢复、旧配置零重发及未归档对照。对应实现已在 `aa81e5b3` 通过独立验收。 |
| RSR-02 | 集成 R1 [Lens-Security] | major | `0b739c8e` | 新建或派生发布后仍向旧邮箱订阅，等待淘汰时目标重建会误触按 ID 回滚。返回发布代际，去掉临时订阅。 | `aa81e5b3` | closed | 原 R1 核对 SESS-045 的新建及派生在发布后卸载重建，首次发布结果仍成功，新实例和工作树未被补偿删除。 |
| RSR-03 | 集成 R1 [Lens-Harness] | major | `0b739c8e` | 归档清理后，装配中的初始配置和等待恢复的旧更新会重新写入。取消发布初始配置，按身份撤销迟到写入。 | `aa81e5b3` | closed | 原 R1 核对 SESS-045、SESS-047 的创建、等待冷恢复、已在驱动执行及未归档对照。旧更新重试沿用原身份。 |
| RSR-04 | 集成 R1 [Lens-Harness] | major | `0b739c8e` | 退出项仍计入容量，其他根被多淘汰。两次容量判定均只计有效驻留实例。 | `aa81e5b3` | closed | 原 R1 核对 SESS-047 在 A 正退出时恢复 C，B 的原订阅仍可正常接收输入产生的事件。 |
| RSR-05 | 集成 tester | major | `0b739c8e` | 调用方取消后回滚写仍在执行，同根能读到待删除记录。让同步删除任务持有守卫并覆盖与硬删重叠的情形。 | `aa81e5b3` | closed | 原 tester 复测 SESS-045，覆盖新建和派生与外部删除守卫有无重叠共 4 种交错。删除前后均拒绝同根恢复，无残留执行体、摘要或 LRU 项。 |

## Verification Results

- 首轮独立验收和检视针对 `0b739c8ed06a74ec346f3f6dae9f9a6fa113cde8`。PV0 至 PV5 的既有定向检查通过，追加诊断两次复现 RSR-05。扩充 SESS-045、SESS-047 后，在原生产代码上 5 项新回归全部失败。受管 Codex 协议替身补充断言恢复方法和前后线程身份。
- Windows 基线 `85b85bac` 的诊断探针在 A 放行前未等到 B、C 完成，放行后同一批请求成功。现有控制面 109 项、文档测试 14 项、依赖与治理 19 项及 PV3、PV4 的 6 项宿主回归通过。硬删除进程存活检查因沙箱限制首次失败，沙箱外复核通过。此处只记录基线，不能代替修复验收。

- 最终受测提交为 `aa81e5b36f758199d98185a18dacd62c70786afd`。独立 tester 在 Windows 复跑 PV0 至 PV5。单变更与整仓规格检查、格式、Clippy 和差异检查通过。控制面 126 项、文档测试 14 项、依赖及治理 19 项、宿主受管替身 6 项均通过。Windows 进程检查在可查询进程的沙箱外执行。原始证据在 `testing/runs/isolate-root-session-recovery/tester-aa81e5b3/`。
- 主执行者分项执行 `npm run check`。Windows 上的 `npm run check:rust` 全量复跑通过，`npm run build:rust` 构建成功。首次整仓验证期间有新增回归复现旧缺陷，修复后的整仓运行另有一次 `acp_033` 将模拟启动时的 403 归为内部不可用，未修改该路径，完整重跑通过。未主动启用仓库标记为忽略的真实进程和硬件探针。
- `npm run check:web` 按项目 CI 设置运行通过，180 项单元测试通过，Chromium 和 WebKit 共 94 项端到端用例中 90 项首次通过，4 项 WebKit 用例重试后通过。早先两轮各有一个 WebKit 用例失败，两者单独复跑均通过。未修改前端。
- 归档同步 1 项新增需求、6 个场景及 SESS-042 至 SESS-050。按 PV0 执行 `npm run check:spec` 并核对相对链接及归档差异。
- 验证边界：未在 macOS、Linux 运行，未接入真实模型。SESS-045 在正常失败补偿时验证了工作树移除端口。若在数据库补偿期间强制中止创建任务，后续磁盘工作树移除仍可能被跳过。取消用例只核实删除与重新准入。该行为与基线一致，普通客户端断线不会直接中止独立派发的命令。
- 复核踩坑观察池，现有条目均未达到三次复发的晋升条件。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SESS-042 至 SESS-044、SESS-046、SESS-048 至 SESS-050 | 独立 tester | `0b739c8e` | passed | 屏障、取消、错误重试、删除、停机、定序及 19 项治理和 6 项宿主回归通过 |
| SESS-045、SESS-047 | 独立 tester | `0b739c8e` | failed | 原断言通过，取消补偿追加诊断失败。修复后按下列各项复验 |
| SESS-042 | 独立 tester | `aa81e5b3` | passed | A 的快照读取停在屏障时，B 完成就绪、订阅和活跃取消，C 独立恢复。原实现放行前无法完成。 |
| SESS-043 | 独立 tester | `aa81e5b3` | passed | 并发请求共享一次读取。首个等待者退出可接续，全部取消释放后可重试。 |
| SESS-044 | 独立 tester | `aa81e5b3` | passed | 缺失及存储不可用按本轮共享错误。快照不可用与仅锚点失败的代际处理符合预期。 |
| SESS-045 | 独立 tester | `aa81e5b3` | passed | 新建和派生排他、写冲突、发布后重建、装配期间归档及取消补偿均通过。工作树边界见上文。 |
| SESS-046 | 独立 tester | `aa81e5b3` | passed | 覆盖四种硬删和工作区清理时序，核实另一工作区不受影响及在线硬删终态。 |
| SESS-047 | 独立 tester | `aa81e5b3` | passed | 迟到恢复不能覆盖新实例。卸载可接续，退出项不占容量，归档清理覆盖迟到和已在驱动执行的更新。 |
| SESS-048 | 独立 tester | `aa81e5b3` | passed | 停机拒绝新请求，唤醒等待者，关闭审批并排空已驻留及退出中的实例。 |
| SESS-049 | 独立 tester | `aa81e5b3` | passed | 两轮输入串行，主子事件连续，审批只有首次裁决生效，保留旧锚点。 |
| SESS-050 | 独立 tester | `aa81e5b3` | passed | 依赖方向与准入通过。宿主线缆确认 Codex 同线程恢复、ACP 两种恢复路径及零隐式覆写、单会话取消与共享守护隔离。 |
