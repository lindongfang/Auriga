# Plan

## Execution Model

主执行者兼 coder，`whole_tester_next` 独立设计用例和验收，`whole_tech_next` 与 `whole_spec_next` 分别执行技术安全、规格验收审查。角色独立，不继承开发对话。基线 `e500caf33fb2f1caf0fa6175956519b4f4c460f7`，前五批调用路径同版复核，缺失环境逐项保留。按[变更流程](../../config.yaml)执行两道门禁，冻结的展示历史验收维持原状。

## Parallel Assessment

平台和驱动边界可分开检查，涉及进程池、资源上限、独占锁和性能采样时按测试进程独占。只读清点可提前进行，生产调整须有对应差异及对照。开发完成后停止修改跟踪文件，由独立角色并行核实同一干净提交。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | HINTG-001、002 依赖及调用清点 | 编码前通过 | coder | `testing/ci/harness-consumers.mjs`、`crates/node/tests/`、`testing/guides/driver-conformance.md` | 逐条列出当前权威、原实现去向、保留理由、直接消费者和零生产调用证据 | PV1 |
| WP2 | HINTG-003 至 009 启动及资源 | WP1 | coder | `crates/platform/tests/`、`crates/platform/src/process/`、`crates/harness-protocol/src/transport/`、`crates/harness-runtime/src/harness_adapter/`、`crates/node/tests/` | A 占满启动容量后关闭与 B 回显和重投，核对交接、目录归属、附件、占用和失败回收 | PV2、PV3 |
| WP3 | HINTG-010 至 016 双轨与资源 | WP2 | coder | `crates/node/tests/`、`crates/harness-protocol/tests/`、`crates/harness-runtime/src/`、`testing/guides/`、`testing/ci/` 下本批专用诊断运行器。首次启动与停机按证据限 `crates/node/src/runtime.rs`、`crates/node/src/transport/local.rs`、`crates/node/src/transport/local/` 内测试、`crates/node/src/ingress/session.rs`、`crates/node/src/tests.rs` 和同名目录内测试、`crates/platform/src/ipc.rs`、`crates/platform/src/keyvault.rs` 及对应回归。独立测量脚本仅在隔离样本内加入计时 | 前五批互操作、配置、输入、生命周期、资源与脱敏检查。按实际证据清退临时实现或记录无待清退项。保持既有身份保护和 500 毫秒门槛 | PV1 至 PV4 |
| WP4 | HINTG-017 至 020 专项和工程 | WP3 | coder | `testing/guides/harness-verification.md`、`testing/runs/verify-driver-integration-boundaries/`、本变更 `plan.md`、`tasks.md` | 真实双轨按授权和历史证据处理，工程与供应链独立记录。按已完成开发任务提交，保留未验证项 | PV5、PV6 |
| WP5 | 同版独立集成交付 | WP4 | whole_tester_next、whole_tech_next、whole_spec_next、主执行者 | `testing/runs/verify-driver-integration-boundaries/`，轮次结束仅主执行者更新 `openspec/changes/verify-driver-integration-boundaries/plan.md` 和 `openspec/changes/verify-driver-integration-boundaries/tasks.md` | 逐项结果、独立证据、问题与复验轨迹 | PV1 至 PV6 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定对照与旧入口 | 默认、最小及完整特性 |
| 2 | WP2 | 确认资源归属后验证上层消费者 | 饱和、取消、接管、目录与清理 |
| 3 | WP3 | 同版核对驱动和节点 | 受管夹具实收、缓存、回收及性能 |
| 4 | WP4、WP5 | 开发交付后独立验收 | 工程、实机、供应链和逐例独立结论 |

## Project Verify

[用例](tests.md)全部必验。在每个原生平台仓库根目录按用例执行。Windows 同进程先将 `CARGO_TARGET_DIR` 指向该版独立目录并加载 `testing/ci/windows-owner.ps1`。Linux 按 CI 虚拟显示与已授权的密钥前提执行。每组报告命令、版本、退出码、实际命中和脱敏计数。无执行、仅交叉检查和受限环境均不能判通过。受管测试程序按版本编译，真实验证另需独立授权。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/ci/harness-consumers.mjs`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`，按 HINTG-001、002 对照 `cargo metadata --locked --no-deps --format-version 1`。对平台、驱动三包、Node、Client、工作区工具、展示库及桌面每包分别执行 `cargo tree --locked -e normal -p <包>`、`cargo check --locked -p <包>`，依次保持默认、追加 `--no-default-features` 与 `--all-features`。覆盖展示库，以及普通节点与桌面常规、嵌入构建的测试特性隔离 | 12 包、独立编译、预期反例、当前权威与旧路径清单完整 |
| PV2 | `cargo test --locked -p auriga-platform --features test-support -- --test-threads=1`。分进程分别执行 `cargo test --locked -p auriga-platform --features test-support --lib plat_104_all_handoffs -- --ignored --test-threads=1` 和 Windows 的 `cargo test --locked -p auriga-platform --features test-support --lib plat_111_peak -- --ignored --test-threads=1` | 实际命中监督、交接、受控目录和独占故障用例，按 HINTG-003 至 009 补系统差异与属主、遗留目录实证 |
| PV3 | `cargo test --locked -p auriga-harness-api -p auriga-harness-protocol -p auriga-harness-runtime`、`cargo test --locked -p auriga-node --lib`、`cargo test --locked -p auriga-transcript-store`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test embedded_lifecycle --test headless_session_loop --test m3_daemon_startup_and_trust --test m4_remote_gateway_and_tls --test workspace_fs_sandbox --test session_recovery --test storage_integration -- --test-threads=1`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance --test driver_model_permission_switch --test driver_isolation_and_concurrency --test standard_acp_interop --test codex_app_server_interop --test m2_lifecycle_external_backup --test harness_governance_d1_d11_e2e --test elicitation_barrier_e2e --test process_recovery -- --test-threads=2` | 两轨实收、审批、声明与隔离、原生输入和配置、取消和恢复，按 HINTG-010 至 014 及 016 核对正反例。补验本机完整帧、背压、已准入连接告别及并发停机。对照上行三入口的附件认领与下行暂存，分别核对未提交撤销、提交后等待实际结果和停机持锁 |
| PV4 | 两版按相同保护策略在同机独占串行执行 `cargo build --release --locked -p auriga-node --bin auri`、`cargo test --locked --release -p auriga-node --test mock_acp_harness --test headless_session_loop --test m2_lifecycle_external_backup --no-run` 后分进程执行[两条精确命令](tests.md#hintg-015-release-宿主资源与回收实测) | DAEM-006、012 每版各执行 1 项。一次预热后五个新根逐轮按原门槛判定。冷启动、空闲、增量与停机分别记录。Windows 补核两组的原进程创建时间、受管登记与整组排空 |
| PV5 | `cargo test --locked -p auriga-node --all-features --test real_acp_matrix -- harness_audit`，按 HINTG-017、018 核对已有失败证据及[真实链路](../../../testing/guides/harness-verification.md) | 审计自测与真实厂商分开。历史错误须逐个归因和复证。真实账号或付费调用待明确授权，不以受管夹具替代 |
| PV6 | `node testing/suites/verify-suite.mjs --change verify-driver-integration-boundaries`、`npm run check:spec`、`cargo build --locked -p auriga-node --bin auri`、`cargo build --release --locked -p auriga-node --bin auri`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`node testing/ci/client-consumers.mjs`、`cargo test --locked -p auriga-protocol --all-targets --all-features`、`cargo deny --all-features --locked check`、根目录和 `clients` 各执行 `npm audit --audit-level=high`，按当前 CI 配置用 Gitleaks 8.30.1 和 `.gitleaks.toml` 对截止受测提交的全部历史执行全脱敏扫描，逐项核对 HINTG-019、020 的协议、锁文件和供应链对照 | 三平台原生构建与测试、协议、双内核、依赖策略及独立证据均完整 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | whole_tech_next、whole_spec_next | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 旧入口、饱和关闭与跨实例证据，真实专项边界 | 结构检查与两视角独立审查通过，正式问题全部关闭 | passed | 集成 R1 首次回修增量 pre-code b2b80bdb / r1fix1-pre-a，结构及原两视角复核通过。保留原结论 passed，pre-code e500caf3 / pre-a。两项结构验证及 R1 Tech/Sec、Spec/QA 独立审查均通过，无正式问题 |
| 集成交付门禁 | R1 whole_tech_next、whole_spec_next，R2 whole_r2_tech、whole_r2_spec | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 上下游、消费者、资源、缓存与实测 | 必验项全过，同版独立验收与审查通过，问题闭环 | blocked | `b2b80bdb` → `64109ca8`。T01、T02、S01、S02 已由原提出者关闭。R2 双视角检视通过，独立验收 failed，Q01 至 Q04 与未执行项保留。 |

## Main E2E

```yaml
mode: required
```

本机所有者通过统一入口、会话执行体、注册表、驱动和真实受管子进程，按工作区、会话、进程和连接分别核实握手、线缆输入、返回、取消、恢复、换代和回收。真实厂商专项按独立授权执行，原生证据单列。

## Risks

以[设计](design.md)的边界、风险和回退范围为准。前批已有平台缺口继续保留。仅登记 `harness-api` 公开面变动及调用证据。公共契约规模的专项评估依用户要求留待整轮重构后另行开展。冷启动时延在批前比较中已超过门槛，按实际首个耗时点分析，不调整阈值。不得为完成实机验证访问用户已有账号、密钥或真实会话。

## Handoff

两项结构验证后交独立编码前审查。通过后按[任务](tasks.md)实施。受测提交保留集成任务未勾选，主执行者交付完整 SHA，独立测试者将逐例摘要与证据同步审查者和主执行者。原问题按稳定编号由原轮复核，高危闭环后另行全新 R2。记录提交核对差异范围后方可继承结论。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| HINTG-Q01 | 集成 R1 tester whole_tester_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 新根受硬件保护时五次中三次超过 500 毫秒。按原入口复测并分列初始化、常规冷启动和在线附着。 | 待修复 | open | 015，`release-pv4-daem006`。原门槛保留，跨受支持硬件的独占验证仍缺。 `64109ca8` 独占新根仍 4/5 超标。同根冷启和附着另列。 |
| HINTG-Q02 | 集成 R1 tester whole_tester_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 九轮资源对照的后两轮出现新的线程身份。按当前运行时核分类，保留原身份和句柄判据。 | 待修复 | open | 006，`cycles` 与 `windows-observations`。当前不能判定线程来自实例或运行时。 `64109ca8` 修正分类后仍检出句柄增长和新无名线程，严格脚本退出 1。 |
| HINTG-Q03 | 集成 R1 tester whole_tester_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | Windows 282 字节数据根时工作进程打开控制库失败，无法就绪。按双库真实写入及崩溃恢复复验。 | 待修复 | open | 019，`long-profile`。与 DAEM-005-R1-WIN-LONG 同源，随第 8 批处理，交原提出者复验。 `64109ca8` 再现 237 字节通过、282 字节控制库失败，留第 8 批复验。 |
| HINTG-Q04 | 集成 R1 tester whole_tester_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 全历史扫描在 13 个原有提交中命中 20 条，必须按原策略复核。 | 待修复 | open | 020，`gitleaks`。保留既有命中，未判定任何值是否有效，不改规则和历史。 `64109ca8` 全历史 20 条与旧版定位一致，修复增量零新增。 |
| HINTG-T01 | 集成 R1 Tech/Sec whole_tech_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 多慢端有一端部分恢复。当前帧剩余不足 32 KiB 时合法出队会腾出告别槽，按宿主判断会误归给其余两端。按每端实际进度验证。 | 64109ca83e06796af1ef5aef2d3174847299545e | closed | 015，`support/local_pump.rs` 与 `headless_session_loop/backpressure.rs`。首轮 Windows 偏移 65536 未命中临界分支，其他平台未实测。 原提出者核同帧与跨帧，只有实际取下一帧的恢复端将告别入队。见 `tester-R1-retest1-focus-verify.txt`。 |
| HINTG-T02 | 集成 R1 Tech/Sec whole_tech_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 普通最后一条连接在清理前关闭通道，收到结束信号后同主体重连，旧清理可能删除新临时附件。恢复非停机路径顺序。 | 64109ca83e06796af1ef5aef2d3174847299545e | closed | 008、015，`ingress/session.rs`、`app/workspace.rs` 与 `transcript-store/src/store.rs`。与 S01 同源，首轮基于静态交错。 原提出者核普通清理两个阻塞点、重连后新图实发一次与重开两引用，另核 12 种停机交错。见 `tester-R1-retest1-isolated/driver_model_permission_switch-focus.txt`。 |
| HINTG-S01 | 集成 R1 Spec/QA whole_spec_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 与 T02 同一缺陷。普通所有者连接先结束，旧任务尚未清理该主体所有未转正项。用屏障复核结束信号、同一主体重新准入和新暂存。 | 64109ca83e06796af1ef5aef2d3174847299545e | closed | 008、015，`session.rs` 的最后连接注销路径。停机时另保留 12 组已取得资格的事务对照。 原提出者核实两处屏障、同主体重连后的实发与重开，另核 6 成功、6 失败的停机事务。见 `tester-R1-retest1-isolated/driver_model_permission_switch-focus.txt`。 |
| HINTG-S02 | 集成 R1 Spec/QA whole_spec_next | major | b2b80bdb00d02355230a32d96b42d03ecc60241f | 慢端只验最后写入不晚于 500 毫秒和退出下界，所有端一起延至 750 毫秒仍可能通过。核实首次实际预算和到期后无新写入。 | 64109ca83e06796af1ef5aef2d3174847299545e | closed | 015，`support/local_pump.rs`、`headless_session_loop/backpressure.rs`。与 T01 分开复核，调度尾差另列。 原提出者核实实际共用 500 毫秒、四组延长及迟到续期反例、到期缓冲无新写入。见 `tester-R1-retest1-isolated/headless_session_loop-focus.txt`。 |

## Verification Results

原系统会话中断，`whole_tester` 无法续接。`whole_tester_next` 在 `3c2cd3c1` 的第 5 批回修期间只读核对原有 20 个用例、四项成功判据及 70 处外部文件引用，指出第 5 批重连验证、满出站告别与挂起进程树实证须补齐。接替者独立核对本批基线和前批结论后编制正式用例，初版 Git 对象 `04bad3aa48e036ba9fc33c7d902cbbfbe66728a6`，四条成功判据覆盖 20 项。原草稿中的 `whole_tech`、`whole_spec` 仅为拟派角色，本批由 `whole_tech_next`、`whole_spec_next` 重新审查，无原签字沿用。

第 5 批最终产品版 `62ad4e35` 使用独立的 `target/hintg-pre`，两条 Release 构建命令成功，随后逐条执行 PV4。见 `testing/runs/verify-driver-integration-boundaries/base-62ad4e35-` 前缀下的 `codes.txt`、`pv4-*.txt` 和 `daem012.json`。单独构建的 `auri.exe` 无启用特性。集成测试构建会生成同名带 `test-support` 的程序。分别核对 `pv4-prod-identity.txt` 与 `pv4-test-identity.txt` 的摘要，两种程序按实际用途分列。

- DAEM-006 退出 101。五个新根实测启动 585.953、558.746、653.376、564.699、590.906 毫秒，全部超 500 毫秒。正常停机 84.828 至 104.192 毫秒，三次空闲常驻均 17,887,232 字节，处理器 0.000%。断言停在启动超时，后续增量与三次挂起回收未触达。保留失败，不能用诊断版替代。
- DAEM-012 另进程执行，命中 1 项通过。宿主从 14,684,160 增至 20,422,656 字节，中位数之差均摊 1,147,699 字节，缩时回收 258 毫秒。A、B 回收及最终检查中，启动与身份逐次对应 5、5、10 条，后两组非独立累加。

`testing/runs/backend-baseline/batch6-62ad4e35-from-3c2cd3c1.txt` 对照第 5 批第六次回修共 64 份对象。12 份同主干，9 份保留既有调整，28 份改动和 15 份新增覆盖三次回修涉及的驱动、会话、展示库、治理规则与验证指南。`whole_tester_next` 指出还应区分本机 256 槽与进程内 64 槽的不同出站队列，事务已获得提交资格时要分别计量连接退出与宿主持锁。`dbnd_007_claim_` 在该版开发复跑实际命中 33 项，作为待独立复验的输入。

`testing/runs/backend-baseline/batch6-a49ece5d-from-3c2cd3c1.txt` 补齐第 5 批第四次回修的 39 份对象。12 份同主干，15 份沿用既有调整，10 份改动和 2 份新增涉及初始选项、会话准入、直接用例与指南。`testing/runs/verify-driver-integration-boundaries/pre-a49ece5d/results.txt` 核对 12 包、9 个包的三种特性，共 27 份生产依赖树，无不符。此次未逐包编译，正式受测版本按 PV1 完整执行。

预备核对 `testing/runs/backend-baseline/batch6-preflight-dbnd.txt` 记录第 5 批开发期十个关键对象。`08422674` 至 `8236ee35` 的本机帧泵、平台通道、节点初始化、性能用例、身份库、启动监督与连接内回收入口未变。ACP 会话实现曾调整，回收与停机仍需按本批受测版本复核。第 5 批新增的 Windows 进程身份旁文件和兼容调用检查需要纳入最终对照。

`testing/runs/backend-baseline/batch6-07721ed1-inputs.txt` 逐一对照 `08422674`、`88c63069` 与 `07721ed1` 的 30 个 Git 文件对象。平台、启动与锁文件等 10 个对象同主干，另 6 个在前序调整后未再改变。余下 14 个涉及同一绑定的协商确认、分叉拒绝、首条输入、回归断言与指南，按 HINTG-011、012 同版复核。此表只用于定位，正式提交仍要核对全部路径。

`batch6-3c2cd3c1-from-07721ed1.txt` 将本机准入、客户端和新增用例纳入，共核对 34 个对象。12 个同主干，9 个与前版相同，另 11 个改动和 2 个新增对象涉及并发接手、冷态校验及其直接用例。`3c2cd3c1` 的独立反例表明，前置校验完成后握手仍可能变化。按第 5 批最终提交及 HINTG-011、012 复核实际强度与审查是否在业务执行前再次裁决。

`batch6-ownership-07721ed1.txt` 按前五批的提交范围列出变动路径和当前入口的源文件位置。文本匹配包含测试、定义和引用。生产调用另用静态门禁和直接消费者核实。`daemon.rs` 通过 `thread_start_routed`、`thread_resume_routed` 接入，`approvals.rs`、`session.rs` 读取已确认接收者。配置报告由 `kernel/config.rs` 校验，覆盖受检句柄及内置两轨，节点仍负责生效状态和恢复。`drivers/codex/plugin.rs` 调用旧目录定位以便清扫，保留原因与会话附件新写入分开核验。

预备基线仅用于确定复现条件，正式受测版另跑。`testing/runs/backend-baseline/` 中 `batch6-platform-2eee308f.txt`、`batch6-exclusive-2eee308f.txt` 记录 Windows x64 Release 平台 95 项及分别独占的 PLAT-104、111。`batch6-daem012-run.txt` 记录受管五会话均摊 1178828 字节、缩时回收 281 毫秒，同期运行其他回归。`batch6-daem006-pair-08422674.txt` 和 `batch6-daem006-pair-2eee308f.txt` 按相同原始命令顺序运行，分别有五次和四次启动超出 500 毫秒，退出 101。失败发生在流式延迟与强制回收采样前。

同目录的 `batch6-daem006-stages.txt` 记录 `08422674` 隔离计时的五轮平均身份初始化 428.20 毫秒。再细分的五轮见 `batch6-daem006-identity.txt` 和 `batch6-daem006-identity-stages.txt`。总耗时平均 588.29 毫秒，身份初始化 468.83 毫秒，其中硬件固化 347.96 毫秒、重开 12.56 毫秒、签名 65.47 毫秒，另有监听至收到状态结果 47.94 毫秒。五轮均超标，退出 101。最慢一轮仅身份初始化已用 517.72 毫秒。这两组隔离计时不替代未插桩版本的独占复测。

`batch6-daem006-ipc.txt` 和 `batch6-daem006-ipc-stages.txt` 单独定位已监听节点的耗时。隔离测试宿主使用软件保护的测试身份，十次新建本机管理连接均收到状态结果。全程平均 48.81 毫秒，服务端接收握手至取出欢迎帧、接收命令至取出回复均为 20.28 毫秒。两段均含业务处理。`batch6-daem006-queue.txt` 和 `batch6-daem006-queue-stages.txt` 补测回复成功入队后的时点，十个新连接总平均 50.374 毫秒。握手与命令从收齐到入队分别平均 0.047、0.120 毫秒，入队至取出分别平均 20.289、20.263 毫秒。写入后刷新可能晚于对端读取返回，按端点分别计算。即使能消除全部队列等待，单轮身份初始化仍可能超过 500 毫秒。此项不测硬件初始化、首次启动或发布构建完整性能门槛。

`batch6-daem006-stop.txt` 在 `08422674` 同一隔离计时副本分别运行四个独立宿主。每次第二条连接均正常收到状态结果。正常读取时 36 毫秒完成停机且收到一次告别。首条连接分别仅发出部分头、部分正文或暂缓读取状态回复时，1500 毫秒观察窗口内均未完成停机。释放该对端后分别在累计 1529、1526、1518 毫秒完成。观察程序成功收尾仅代表采样完整。`batch6-dbnd-objects.txt` 核实该旧版与第 5 批 `ea64ddb9` 在本机帧泵、统一入口、平台通道、节点停机和相应用例的 Git 对象相同。该诊断与正式验收分列。

`batch6-local-overview-07721ed1.txt` 再次核对基线与 `07721ed1`，上述生产入口、性能用例和本机客户端共六份对象未变。入站满时的阻塞发送、半帧读取、慢端写入和正常连接告别分开复测，分别记录队列上限、实际收发次数、停机和线程回收。

`batch6-legacy-ea934a25-export.txt` 记录 HINTG-009 的 Windows 隔离副本，旧版 314 份文件与原提交逐一吻合，样本生成器来自 `a49ece5d`，仅追加到旧版 D11 测试。旧版受管程序在 `legacy-sample-ea934a25-a.log` 命中 `legacy_sample` 1 项，生成一份 1 MiB 只读孤儿和合成正本，正式升级验证另计。

`batch6-ci-tool-release.txt` 和 `batch6-ci-tool-verified.txt` 核对 CI 使用的 Gitleaks 8.30.1 官方包和校验清单。`batch6-ci-dbnd-redacted.txt` 仅覆盖 `08422674..ea64ddb9` 的 23 次提交，按仓库配置完全遮蔽输出，未命中。正式受测提交另行核验。

`batch6-daem006-diagnostic-tail.txt` 在同一隔离计时副本增加独立诊断入口，逐字核对原 `DAEM-006` 冷启动步骤之后的测试体。110 个增量的第 95 百分位为 3.099 毫秒，三次挂起进程树回收为 554.486、546.990、554.193 毫秒。未改原用例和断言，单项诊断不能覆盖完整用例失败。

`a325ab77` 首次并行回归的 `testing/runs/centralize-native-driver-codecs/tester-R1-retest2-pv2-node.txt` 曾记录 `ACP-022` 缺回执的终态耗时约 4.38 秒，超过 2.8 秒断言。`ACP-025_4a` 健康回合已结束，关闭返回 `InternalUnavailable`。单例、原参数整组及工作区重跑均通过，原因为待查，不能据并发运行直接归因。按原阈值分别核实请求超时、终态交付、会话泵退出、连接关闭和受管资源归零。

### 编码前 R1 独立审查

审查快照 `pre-code/e500caf33fb2f1caf0fa6175956519b4f4c460f7/pre-a`。主执行者确认相对第 5 批产品版只有四份验收记录变化。`testing/runs/verify-driver-integration-boundaries/pre-a-objects.txt` 的 SHA-256 为 `5F1BD021FF8C45DB5612AF0DD02E7EE496F664E43B1D2E44735ED4BB87F3C7D5`，含六份规划产物的 Git 对象。对应 `pre-a-suite.txt` 和 `pre-a-spec.txt` 分别核实本批 20 项和全仓 6 项活动、1 项冻结、114 份归档以及 376/376 个长期场景。两条命令均退出 0，前后六份对象一致。两位独立审查者在各自视角重新核对四个绑定标签、正式规划和两项结构证据。

- Tech/Sec `whole_tech_next` 给出 `passed`。对照平台通道、节点帧泵、统一入口和运行时，核实四条创建线程与 60 个排队请求能建立跨实例实证，半帧、满队列、告别竞争、撤权与认领提交的判据可区分原错。未发现正式问题。默认硬件策略不变，临时目录和系统持久槽分开核对，不处理任何既有用户密钥。
- Spec/QA `whole_spec_next` 给出 `passed`。四项成功判据映射 20 项必验。复核启动与交接名额、出站实收、连接退出与事务交错、两轨资源边界、历史反例和直接消费者，未发现正式问题。独立核实 `DAEM-012` 原代码未断言目录锁重获，进程内 64 槽销毁也不能证明本机满队列收到告别。按 HINTG-015 步骤 9 至 12 补足。

R1 无有效高危或待关闭编号，编码前门禁 `passed`。集成验收与集成检视尚未执行。保留基线启动失败、两次历史错误的归因缺口、厂商授权、其他原生平台和不同属主等环境限制。

全历史基线预检见 `pre-e500caf3-gitleaks.txt`。Gitleaks 8.30.1 使用原策略 `808e2175` 和全遮蔽输出，`--root --diff-merges=separate e500caf3` 的可达历史 650 个提交，工具报告扫描 641 个，20 条告警，退出 1。首次字段采集未指定模板类型，工具拒绝，未命中不计成功。`pre-e500caf3-history-b-{metadata,stats}.txt` 只保留规则与定位信息。20 条均来自 `08422674` 可达的 13 个历史提交。保留原告警和计数差异，未更改配置或例外。受测版本另行复核。

### 开发验证范围

基线 `2fde6ba7`，本批实现与回归一同提交。下列文件相对 `testing/runs/verify-driver-integration-boundaries/`。按同前缀的 `codes.txt` 及源码、程序清单核对实际命令、时间与退出码。除明确说明的隔离源码副本外，均从本工作树执行。旧版 `62ad4e35` 与本版使用独立程序、夹具与数据根。结果只适用于所列平台及环境。

#### WP1 生产入口与旧路径

`wp1-closures-b/results.txt` 覆盖 12 包清单中的 9 包，默认、无默认和全特性共 27 份生产依赖树和对应单包编译均通过。`wp1-a-pv1-consumers.txt` 和 `wp3-all-b-pv1-consumers.txt` 覆盖四种工作区外调用方的两组特性。每组旧调用执行两次且只创建一个实例，注册项相同，ACP 明确不支持。两组各拒绝 6 个旧式写入等无效调用。`independent`、`registered` 均有命中。依赖、分层、治理三组静态规则合计 44 项通过，含 `production_node_excludes_transcript_test_controls` 和 `desktop_only_embeds_a_node_when_requested`。常规 Node 不启用展示库测试控制。Node 与 Client 无生产互依，普通桌面不包含 Node，显式嵌入另计。

按前五批提交区间核对。下表协议侧以 `crates/harness-protocol/src/engines/` 为根，驱动侧以 `crates/harness-runtime/src/harness_adapter/` 为根，节点侧以 `crates/node/src/` 为根。

| 路径 | 当前权威及直接调用方 | 原路径处理及回归 |
| --- | --- | --- |
| 启动与诊断 | 启动描述的调试输出仅记参数数、环境项数及展示路径存在性。实际启动仍经 `effective_args` 组装原入口前缀与有效参数。协议请求号、通知及错误各自负责安全输出 | 前批已替换会展开正文的格式化实现。两处 `redact` 模块仅编入测试，保留原文发送与原错误分类。HDBG、HINTG-016 |
| Codex 线程归属 | `codex_app_server/mux.rs` 经 `confirm_delegation_locked` 一次确认。运行库 `drivers/codex/daemon.rs` 选择带路由的 start/resume，审批及会话消费同一 `confirmed_receivers` 结果 | Codex 旧 `accepts_delegation`、`register_subagent_if_valid` 和分头推断已移除。ACP 同名方法仍用于自己的父子会话校验。`NotificationChannel` 每槽只投一支。允许旧观察者只观察并放弃接收端。CDRT、HINTG-010 |
| 配置回执 | `kernel/config.rs` 按本次实发切片校验，独立工厂及两轨设置共同调用 `checked_error`。会话执行体负责观测、显式设置与恢复补交 | 校验与业务合并分属不同模块。保留失败前已确认的部分结果，不能将异常空回执解释为允许重发。DCR、HINTG-012 |
| 报文与帧长 | 协议输入结构及 `budgeted_frame_len` 服务于 ACP 方言、Codex 附件与实际回合。两轨的审批、通知、更新、观测和输入均由各自协议模块解码 | 旧外层帧结构、独立估算及运行库对原生审批与更新的二次解析已按前批切换。运行库仍负责把结构化事件交给受检入口、处理交互和暂存实际附件。HINTG-010、013 |
| 注册与能力 | `registry.rs` 持有主项和别名。工厂后端按绑定获取能力并确认操作，`factory/session.rs` 核实当前绑定和实际句柄。节点桥接及会话执行体只据此做授权、恢复、配置和实发裁决 | 不恢复从目录或旧握手推断新会话能力的分支。旧工厂、只读观察接口及别名均有调用方或对外义务。DBND-001 至 012、HINTG-011、014 |
| 附件认领、停机与目录 | 节点经 `ports/blob.rs` 和 `blob_adapter.rs` 交展示库 `store/claim.rs` 在事务内核实提交资格。平台持有进程与管道，运行库维护实例，节点协调资源关闭 | 不允许超时后由迟到事务重新取得提交资格。测试屏障受特性隔离。下行暂存、上行认领与持锁旧目录清扫均有独立语义和回归。HINTG-006 至 009、015 |

未发现仍可删除且没有消费者或兼容义务的重复实现。保留受保护的公开重导出、实际适配入口及静态反例。公开契约规模在本轮重构之后单独评估，本批不扩张 `harness-api`。

#### WP2 监督与目录

- `wp2-a-supervision.txt` 常规 7 项通过、1 忽略。HINTG-003 在 A 占住 4 条创建线程、60 件排队时核实 B 的请求被退回。A 关闭后仍不放行，另一件被拒，B 旧管道实际回显 42。放行后重投带标记的原请求，B 两次创建、两次回显。A 已进入创建的 4 件全部回收，原队列启动 0，两组排空。
- `wp2-b-pv2-platform.txt` 96 过、4 忽略。128 槽交接及 Windows 资源峰值在另两个进程各过 1 项。`wp2-c-pv3-drivers.txt` 复用两轨受控探测、受管启动和暂存回归。真实访问限当前 Windows 进程用户，其他普通属主、其他原生平台保持 `not-run`。
- `legacy-a-{prepost,upgrade}.txt` 验证预备阶段由 `ea934a25` 生成的独立旧根，升级清扫移除只读孤儿。逐一对照 8 个控制对象的物理身份、文件摘要、属性和权限，变化 0。未知项及正式数据保留，另验新根。独立复测须重新生成样本。
- `wp3-directed-a` 的平台受控目录 7 项、双轨一致性 13 项、两条 Windows 进程身份反例均命中。`wp3-ident-c-codes.txt` 由 Cargo 返回的四份测试程序在同一独有目录实跑，原件及副本共八处摘要前后一致。DCR-007 五组共 7 次启动、31 帧，DCR-008 三组共 5 次启动、69 帧。各组原始创建时间及回收数均与启动数匹配。ACP-057 三个观测点为 3、11、1。外部只读场景不支持、调用错误、超时分别为累计 5、7、9 次，三处身份数逐项相同。该次独立运行 5 加 1 项通过。

#### HINTG-006 跨轮资源

`cycles-a-profile.txt` 曾用过其他阶段的编译缓存，只作初步观察。`cycles-b-profile.txt` 在隔离副本全新编译，仅为创建、回收及通知线程记录线程编号和固定角色。每轮完成四种协商停机顺序与故障组合后等候 12 秒，核实线程编号及创建时间。九轮均排空并重获锁，六条共享线程身份未变。总线程数为 13、12、12、12、12、12、12、13、12，句柄数为 138、140、140、141、141、141、141、141、139。相对第三轮出现额外句柄和线程替换，样本收集成功不代表资源基线通过。

`cycles-idle-control-a.txt` 用相同程序和两份夹具，第三轮及第九轮分别在排空后静置 60 秒，每 5 秒采样。第三轮停留期间线程身份不变，句柄从 140 到 141 再回 140。末轮 13 条线程、141 个句柄，继续等待后变为 12 条、138 个。后六轮比第三轮新增的两个线程均无名称。空闲时也会变化，尚不足以判断进程级增量属于哪一实例或系统资源。

`wp3-receipts-a` 采用入库的[原生测试](../../../crates/node/tests/process_recovery.rs)和[采样器](../../../testing/ci/driver-resource-cycles.ps1)。预热三轮，第三轮含等待回执的观察线程，共 13 条、141 个句柄。后六轮为 13/142、13/142、13/142、13/142、12/140、13/140。末轮比预热组新增一条无名线程。九轮 Rust 断言均通过，六条共享线程未变，进程总量与线程身份检查退出 1。保留 HINTG-006 的资源对照失败，未放宽比较条件。

补充诊断 `wp3-compare-categories.ps1` 和 `cycles-types-d.txt` 固定同一 `cycles-b` 合成测试程序及两份受管程序的摘要。只在该子进程排空后统计 Windows [句柄类别](https://learn.microsoft.com/en-us/windows/win32/api/processsnapshot/ns-processsnapshot-pss_handle_entry)，不记录对象名或句柄值。九轮及两次静置各 12 次共 33 次快照，分类总和逐次等于进程计数。第三轮 140 个句柄，保持 12 条线程身份不变，静置 10 秒后变为 141，其中线程类 6 到 7、事件类 12 到 13、未知类 55 到 54。40 秒后总数恢复到 140，未知类 53。末轮 14 条线程、143 个句柄，静置 60 秒后降至 11 条、138 个，仍有一条线程身份不同。六条共享线程均未替换。每个快照另有 60 个未提供类型的句柄。不能从类别和总数回落推出逐项归属，未更改正式阈值或生产资源策略。

### WP3 本机收发与并发停机

`wp3-red-b-regressions/` 保存恢复旧行为的对照及摘要。`wp3-red-b-stalls.txt` 四项均失败。进程内 64 槽满时告别丢失，Windows 读到部分帧头、部分正文或对端慢读时，分别在 1505、1512、1510 毫秒后仍须主动断开。原循环会卡在整帧读、满入站投递或管道刷新。告别在取得容量前已占用唯一标记。本版分段推进读写，入站满只保留正在交付的一帧。Windows 先登记出站唤醒，Unix 保留轮询窗口。全局取消与广播共用首个截止点，业务入口取得容量后仅送一次告别。撤权和重配对不等容量。

- `wp3-green-a` 复跑原 4 项、平台 6 项和准入 4 项通过。`wp3-unit-a` 覆盖分段、满入站、部分写、提前通知、虚假唤醒和断开，另过普通无头节点编译、分层检查。
- `wp3-pressure-b-{stalls,daem}.txt` 核对进程内和真实本机端点。未收齐首帧在 5006 毫秒结束，准入 0。两组续发各见一次欢迎、两次派发，第二帧正文 262144 字节。正常读、半帧头、半正文、暂缓读取均在对端放行前完成停机和重获锁，四组用时 12.736、12.657、13.286、12.976 毫秒。
- 十条软件保护测试连接从首发至状态实收平均 18.148 毫秒。握手和状态收齐至入队均值分别为 43、235.5 微秒，入队至取出 18.7、59 微秒，取出至写完 13.4、28.5 微秒。旧样本入队至取出分别为 20.289、20.263 毫秒。该测量在已监听节点执行。
- 满队列组首帧偏移 65536 字节，另有 256 件在队、1 件等待。入站 64 件满并保留当前 1 件。停读 600 毫秒后未取消组按序续收。取消时冻结 313351 字节。全局先到和广播先到的可写组均逐字节收齐，实收唯一告别分别用 21.548、26.914 毫秒。不可写组未取得槽位、无告别。含部分恢复后再次阻塞的三慢端组均沿用同一截止点。线程结束观测 500.754 至 501.261 毫秒，锁在 532.329 毫秒重获。保留调度尾差，无 500 毫秒后写入证据。
- `wp3-claims-a` 首轮采样把通道结束混入暂停时长。`wp3-claims-b` 分离后发现 6/12 组发完告别仍持有通道。`wp3-claims-red-d-interleave.txt` 将 B 固定为最后一条所有者连接后复现。注销后的临时租约清理等待展示库事务时仍占有收发端。本版先释放两端，由原任务继续等清理。
- `wp3-claims-e-{interleave,revoke,tree,drain}.txt` 通过。6 组直接认领另计。12 组同宿主交错按直发、排队、追加，成功或延迟外键失败，A 恢复或持续停读组合。B 的告别与通道关闭 12/12 均早于放行。外层 150 毫秒超时后仍持同根锁，第三根继续服务。跨越 5 秒后仍由同一次已取得资格的事务定序。两库关闭重开，成功各有两条图像引用，排队终态只计一次，失败零引用并核实清理。另跑重配对、撤权、本机和远程消费者。
- `wp3-deadline-red-before.txt` 用单槽通道固定出队后首次看见停机期限且已经逾期的竞争。旧循环按出队前期限多写 1 字节，预期 0，退出 101。本版每次推进输出前重查同一截止点。`wp3-deadline-green-{unit,plain,stalls,node}.txt` 的帧泵单测 6 项、停机与背压 17 项、常规无默认特性编译及全目标全特性 Clippy 均通过。三慢端组中两端取消后零写入，部分恢复组最后写入在 251.874 毫秒，连接结束在 500.601、500.848、501.560 毫秒。两种次序的可写端各仅一次告别，最后写入在 18.818、23.606 毫秒。
- 开发期的红测匹配、认领选项、`--no-run` 判零项及一次链接占用问题按新标签重试。首轮身份用例单线程环境超时，改用两个工作线程并保留原断言复测。编译失败、链接失败和零命中均不计通过。

#### 驱动、协议与受控复演

`wp3-all-b` 按 PV1 至 PV3 顺序执行，`mock-compile.txt` 与 `mock-hashes.txt` 核实 Cargo 报告且同目录唯一最新的两份受管程序，执行前后摘要不变。PV1、PV2 结果见前。PV3 驱动三包 263 项及 34 个自定义协议用例、Node 库 285 项、展示库 50 项均过。本机及直接消费者 76 过、6 忽略，双驱动并发组 255 过、13 忽略。两组夹具相同，ACP 摘要前缀 `8AEB9264`、Codex `FB30A980`。逐名核实 TRNS-003、006、007 各 1 项，覆盖写队列饱和、原子认领、断开清理与到期回收。两实例两路回收、目录持锁、慢组与后组、部分启动、双轨协商关闭、D11 启动清扫均有命中。

`wp3-all-b-regression-map.txt` 将[第 5 批](../align-driver-binding-capabilities/plan.md#verification-results)六轮回修前的 10、6、11、9、9、6 个失败名称逐名映射到当前常规回归。917 个通过名称中 51/51 命中，缺失 0。映射文件 SHA-256 为 `4828FECCC6DE7BDD8445FE2F2DECB626E12D73FC2930E698906C6576CA069C6E`。各版原始失败仍保留。

`wp3-directed-a-{claims,immediate}.txt` 对照原集成 25 项、Node 库 5 项和展示库 3 项。首版比对 `wp3-recheck-a-trace.txt` 未处理 6 条新增清扫计数。`wp3-compare-trace-b.mjs` 先核实三组提交均保留两份引用且清扫 0、三组失败均零引用且清扫 2，再比较旧版 12 类输出。仅规范化实时时间及允许互换的排队、接收顺序。`wp3-recheck-b-trace.txt` 计 33 个测试、54 个不同组合，提交与拒绝各 27 组，另有三个实际时钟组，规范化后差异 0。核实请求、过期、待处理采样、放行及应答的先后。`lease_time.rs` 的独立断言覆盖三路各五种失效的单图和混合共 30 组，循环未逐组输出。停机交错 12 组另列。

`cases-b/index.txt` 逐组收录版本、旧日志及源码清单摘要。以 `2fde6ba7` 归档及当时工作树 21 个 Rust 对象为基础，之后仅增加不影响这些目标的跨轮、分组诊断与记录。沿用第 5 批隔离测试文件。`edge-b` 只给当前回执夹具增加一条测试接收者记录，`cancel` 仅追加测试模块，其他产品实现与构建配置不变。各组分别构建并核对运行前后文件、夹具和命中数。`cases-b/probe-a-codes.txt` 的 8 组均退出 0，18 项命中，8 个隔离临时目录残留均为 0。`cases-b/compare-a.txt` 复核旧日志摘要、目标名、17 类共 398 条不同记录。实时时钟先验顺序和区间再忽略绝对时刻及响应毫秒，差异与时序错误均为 0。

| 日志后缀 | 实测与比对的组合 |
| --- | --- |
| `s15`、`additional` | 初始选项 16、强度 72、审查 12、图片 80、同名选项 32 |
| `replay` | 热绑定 46、其他能力 12、重置 48、追加 20 |
| `edge-b` | 两个活动目标 7、热态边界 32。命中 2 项，未沿用早期零命中入口 |
| `writer`、`ttl` | 慢写 5、直发 2、真实租期 3 |
| `cancel`、`observe-b-new` | 直接撤销等待者 4、提交后跨期 3、登记失败 4 |

认领提交后，既有直发和复用外部登记失败均零实发、零新增消息，重开后各保留两个正式引用。原用户无法直接释放或换号复用。已接纳排队转出失败保留两图并记一次取消。首次外部登记按原补偿清理。保留[已知限制](../align-driver-binding-capabilities/plan.md#L422)，未由节点跨库直接删除正式数据。

#### HINTG-014 历史并发失败对照

`wp3-interop-a-{ack,healthy}.txt` 按原参数分别执行。缺回执组三段更新全部到达，超时终态 858.678 毫秒，排空时累计 880.192 毫秒。四种正常关闭耗时 10.393、10.684、10.515、10.449 毫秒，事件流终止，登记归零。保留 800、2800、3600 毫秒原判据。`wp3-all-b-pv3-node.txt` 双测试线程下两项通过。`wp3-directed-a-parallel.txt` 按同一并发度复核 25 项。缺回执组更新完成、终态、排空为 53.832、876.312、897.629 毫秒。四组关闭 10.741、10.474、10.480、10.897 毫秒，均从一条登记至零，送达成功、事件流结束且排空。原 `a325ab77` 失败缺少时间线，未将并发或本次帧泵变更判为原根因。

### HINTG-015 正式采样与定位

同机环境见 `wp3-host-info-a.txt`，Windows x64 10.0.26300、Ryzen 9 7945HX、Rust 1.98.1 MSVC。正式测量按默认策略，构建后独占预热一次，五个独立新根各计一次。常规版和同目录的集成版分开记录。下表时间单位为毫秒。完整 DAEM-006 各组均因启动失败退出 101，原命令未触达增量及挂起回收，补测另计。

| 证据 | 五轮首次启动 | 超过 500 毫秒 | 五轮正常停机 |
| --- | --- | ---: | --- |
| `base-62ad4e35` | 585.953、558.746、653.376、564.699、590.906 | 5 | 84.828、94.037、93.105、85.298、104.192 |
| `wp3-post-a` | 467.174、506.889、565.786、509.471、546.726 | 4 | 90.177、67.653、70.555、88.659、82.620 |
| `wp3-post-b` | 540.728、577.112、481.555、583.939、499.949 | 3 | 88.648、84.007、90.430、64.774、83.775 |
| `wp3-post-c` | 503.272、555.074、558.896、494.409、535.566 | 4 | 79.536、105.144、98.917、99.445、79.027 |

- 原版无连接空闲三次均为 17887232 字节，处理器占用 0%。DAEM-012 单独实测均摊 1147699 字节，卸载 258 毫秒。原 DAEM-006 未输出逐轮保护类别。`prior-a-profile.txt` 用旧程序 `69E61D53` 补观测五个新根，均为硬件不可导出，586.304、585.653、547.447、578.634、536.465 毫秒，退出 101。该组不回填原始保护类别。
- 三次构建见对应 `wp3-prod`、`wp3-compile` 及 `wp3-post` 清单。A 组常规 `C24A147D`、集成 `C0BD9733`。B 组从计时结束后的原回复读取保护等级，常规 `1EF7E013`、集成 `D1A782B6`、受管程序 `60B4DCB1`。C 组在帧出队截止修复后复测，常规 `E3C37398`、集成 `34AB16C1`、受管程序 `99EBE247`，两份实测清单同摘要 `F02F33DF`。常规版无特性，集成带 `test-support`。B、C 每轮均为 `HardwareNonExportable`。三组的无连接空闲样本各读 3 次，组内一致，分别为 17977344、17993728、17825792 字节，处理器占用均为 0%。
- `wp3-tail-a`、`wp3-tail-b`、`wp3-tail-c` 分别单独执行，每组 110 段第 95 百分位为 3.101、3.067、3.075 毫秒。三次挂起回收分别为 575.210、586.152、570.788 毫秒，546.645、576.663、575.936 毫秒，579.739、584.571、579.604 毫秒。各两条创建身份、一组登记，结束均排空并重获目录锁。
- DAEM-012 各自另进程通过。A、B、C 均摊 1168179、1087078、1183744 字节，五会话卸载 281、251、253 毫秒。C 组宿主中位数从 14647296 增至 20566016 字节。每组启动、身份计数均为 5、5、10，排空及两次锁重获均为真。

#### 隔离诊断

`wp3-probe-idle.ps1` 仅在隔离的测试副本给 Windows 管道等待点加计数。使用软件保护的测试身份，宿主和管理端在同一测试进程。静置 3 秒、采样 5 秒。两版无连接时等待返回及处理器增量均为 0。已连接组只保留一条完成握手的连接，分别在采样前后查询状态。下表常驻内存每组三次读数相同。等待返回数不等同于全进程上下文切换。

| 证据 | 无连接与已连接常驻字节 | 已连接处理器增量与占用 | 已连接等待返回 | 无连接、已连接、断开后线程与句柄 |
| --- | --- | --- | ---: | --- |
| `idle-old-a-profile.txt` | 15048704、16068608 | 46875 微秒，0.93741% | 984 | 17/153、18/157、17/154 |
| `idle-new-a-profile.txt` | 15020032、16031744 | 0 微秒，0% | 324 | 17/153、18/156、17/154 |

两版断开后登记归零、锁可重获。相对各自首次建连前，线程数恢复，句柄均多 1，跨轮对照见 HINTG-006。

`cold-new-a-profile-stages.txt` 在隔离副本逐段计时，完整命令退出 101。五轮均完成硬件固化、导出公钥、持久槽重开、签名与验签。启动 472.657、562.172、531.054、547.243、540.802 毫秒。身份阶段 379.146、460.180、437.241、447.853、447.404 毫秒。平均分段为固化 301.138、查询公钥长度 17.060、取公钥 0.129、重开 12.688、签名 70.775、验签 0.356、控制库打开及写入节点身份 23.713、展示库与适配器 28.917、监听至收到状态 18.436 毫秒。身份可用前未建库或发布就绪。

`wp3-probe-pub.ps1` 仅在隔离副本对照 P-256 [公钥布局](https://learn.microsoft.com/en-us/windows/win32/api/bcrypt/ns-bcrypt-bcrypt_ecckey_blob)及[两次调用导出](https://learn.microsoft.com/en-us/windows/win32/api/ncrypt/nf-ncrypt-ncryptexportkey)。四个新测试身份交错实测，原流程 9.817、20.045 毫秒，一次读取 20.281、20.120 毫秒。逐个重开三次后公钥均相同，签名、验签通过。省去长度查询未显示稳定收益，保持原实现。`pub-a-profile.txt` 另在测试副本分别注入重开、验签失败。原策略转入系统用户保护，重载同一身份后签名及验签成功。物理故障未执行。

`wp3-identity-a-{key,hardware}.txt` 的 PLAT-017 和物理硬件探针各过 1。`wp3-lint-c-identity.txt` 覆盖身份不可用的新根拒启、不建双库、不监听、锁可重获，已有受保护软件身份被占用时双库保持原样，解除后重启身份稳定。另过 DAEM-013 两项。系统持久槽与临时数据根分别核对，没有清查或删除用户系统密钥。Linux PLAT-018 及其他原生系统未执行。

#### 分别核对三种启动条件

按用户补充的性能要求分别保留首次初始化、已有数据目录的进程冷启动和运行中节点的附着。沿用原时限及安全、稳定性、一致性、跨平台要求。后续批次先测量，再评估可消除的等待。独立工作继续，未达标项不放行。

`cold-new-a` 五轮首次启动平均 530.786 毫秒，身份阶段平均 434.365 毫秒，约占 81.8%。硬件固化和签名合计平均 371.913 毫秒。早期隔离样本中仅身份初始化就有单轮超过 500 毫秒。本机回复已消除两次等待读超时，默认硬件初始化仍不能稳定达标。本机未发现可安全省去的重复身份步骤。建议先在其他受支持设备上沿用默认策略重复分段测量，再决定是否有可复现且可消除的等待。保留硬件优先、持久槽重开、签名与验签、先身份后建库及原就绪点。

补测见下表各前缀的 `codes.txt` 与 `startup.txt`。每组使用一个新根，首次确认双库均不存在，后五轮在同根确认双库已存在才启动进程。从创建进程前计到首次管理状态实收，含连接重试。每轮再向运行中节点新建管理连接，完成握手和 `HostStatus`。停止从另起停止命令计到两个进程退出、目录锁重获。每组六轮节点标识、公钥指纹及保护等级一致，均为硬件不可导出。A、B 组受测节点均为 `34AB16C1`。B 在提取测试比较函数后复验，正式 C 组测试程序 `337C6FAA` 增加独立诊断入口后为 `B3C6FE69`，提取比较函数后为 `A6F8E583`。

| 分组 | 首次初始化（毫秒）或覆盖范围 | 常规冷启动或对应动作的逐轮毫秒 | 逐轮样本均值（毫秒） |
| --- | ---: | --- | ---: |
| `wp3-phase-a` | 570.216 | 80.898、85.982、85.207、80.315、63.745 | 79.229 |
| 同组在线附着 | 全部六轮 | 15.788、15.814、10.453、16.202、16.364、15.684 | 15.051 |
| 同组停止及重获锁 | 全部六轮 | 101.654、89.145、90.392、74.215、90.500、101.707 | 91.269 |
| `wp3-phase-b` | 543.297 | 88.608、64.282、122.360、81.075、73.307 | 85.926 |
| 同组在线附着 | 全部六轮 | 16.445、15.807、16.286、15.727、16.388、15.811 | 16.077 |
| 同组停止及重获锁 | 全部六轮 | 97.084、59.799、89.057、90.267、78.545、90.095 | 84.141 |

两次首次初始化均超过 500 毫秒。诊断命令退出 0 仅说明分组、身份和资源断言成立。未与五个新根的正式成绩混算，未将管理连接折算为桌面所有者握手或工作台可交互时间。保留 HINTG-015 启动失败。

#### Windows 长路径

`long-a-profile.txt` 固定受测 Release 目标 `B16D5B68` 和受管程序 `60B4DCB1`，保留原 120 字节条件。237 字节根目录强杀恢复通过，282 字节新根有工作进程但未就绪，父进程等待 10071 毫秒退出 101。直接运行同一程序，282 字节及 282 个 UTF-16 单元，65 毫秒自行退出 101，位于 `mock_acp_harness.rs:117` 的宿主控制库阶段。

`long-c-profile.txt` 复核出队截止修复后的 `337C6FAA` 和 `99EBE247`。237 字节通过，282 字节两库与就绪标志均未出现，父测试在 10061 毫秒后退出 101。工作程序单独执行在 87 毫秒内因 `ControlStore` 退出 101，未生成会话标识，两组各自的临时根及进程残留均为 0。保留 `DAEM-005-R1-WIN-LONG`，继续按第 8 批处理，短路径成功不能冲销。

### WP4 诊断、实机前提与工程检查

`wp4-privacy-a` 的脱敏 32 项、接口 2 项、ACP-006、ACP-031、CMUX-004 各 1 项、降级 1 项、宿主 17 项、摘要 5 项、只读交付 8 项、角色 12 项均通过。仅限受控夹具和合成内容。

#### 历史错误与实机前提

按[原验收](../archive/2026-12-13-refine-harness-api/plan.md#L114)和[专项验证](../../../docs/plans/backend-refactor/overview.md#专项验证)分别核对 HINTG-017。该节受测版本为 `ffdb10e8`，两次错误来自此前的开发阶段。缺少依据将两次实际请求直接记作这个版本。核对仓库内登记的 8 个工作树均未找到原记录指向的 `testing/runs/refine-harness-api/`，仅核实该相对目录的存在性。原 `codex/harness-api-contract` 本地分支引用不存在。[早期 Windows 记录](../../../testing/evidence/harness-verification.md)为不同版本与条件的样本。

| 历史请求 | 可查结果 | 未核实项 |
| --- | --- | --- |
| 第一次真实 Codex 合成回合 | 原生返回错误终态，清理前断言失败，可能留下测试会话 | 实际提交、工具版本、最后已确认请求、具体错误、宿主映射、进程退出及会话清理均无明细 |
| 第二次真实 Codex 合成回合 | 错误终态，仅归为 `unclassified`，原探针确认删除其测试会话 | 实际提交、工具版本、最后已确认请求、具体错误、映射原因及退出缺明细 |

保留两次失败。HINTG-017 因果复证和 HINTG-018 本版实机各记 `not-run`。握手、生命周期探针和受控夹具不能证明这两次错误的成因。未检查用户的配置或会话，未访问凭据或发送真实请求。需获准的脱敏明细与独立实机环境方可继续。

#### 工程与供应链

- `wp4-all-a` 的 `harness_audit` 5 项通过，真实矩阵 9 项被过滤。变更结构、全仓规格、独立无头节点、工作区外 Client 六种组合、协议 45 项和 `npm run build:rust` 均退出 0。常规 Release 节点另见 `wp3-prod-c` 的实际构建。
- `wp4-all-a-pv6-web.txt` 的脚本 14 项、前端 26 个文件 206 项和 Chromium、WebKit 各 57 项通过。保留实际桌面附着及安装的独立门禁。协议类型与模式、锁文件、生成物和桌面代码无改动。
- `wp4-all-a-pv6-rust.txt` 首次在新分组测试的两处相等比较被 Clippy 拒绝，退出 101，后续测试未执行。改为三字段布尔比较，失败时不展开节点标识或公钥指纹。`wp4-recheck-b-pv6-rust.txt` 重跑已过格式和 Clippy，执行到 `standard_acp_interop` 时会话中断，未取得最终退出码，不计整项通过。
- `wp4-recheck-c-{codes,objects,pv6-rust}.txt` 从 21:00:36 至 21:14:00（UTC+8）重新执行完整 `npm run check:rust`，退出 0。清单 SHA-256 为 `B7EB043C6B9210B92F90283C692C2616C25D51FAD15B7C6DDC9EC7F7DD6D3479`。前后 26 份实现、测试和指南的文件对象一致。89 份标准报告累计通过 2098 次、失败 0、忽略 43 次。库与程序 769 过、4 忽略，工作区测试再跑同组 769 过、4 忽略，另有集成 526 过、35 忽略和文档 34 过。以上是执行次数，不能当作互异用例数。三个自定义目标另过 15、12、7 项。上轮中断处 `standard_acp_interop` 全部 25 项已完成。生成阶段仍有三条 ts-rs 对 serde 属性的解析警告，保留原日志。
- `wp4-a-cross-codes.txt` 使用 Rust 1.98.1、已核实的 Zig 和本地缓存，对 `x86_64-unknown-linux-gnu`、`aarch64-apple-darwin` 的平台、Node、驱动三包与展示库按 `--locked --offline --all-features --all-targets` 检查，均退出 0。此组在提取测试比较函数前执行。`wp4-b-cross-codes.txt` 在提取函数后再次检查同样的六包与两目标，均实际重新检查 `auriga-node` 并退出 0。仅为静态检查，未覆盖目标系统原生链接与运行。
- `wp4-all-a-pv6-deny.txt` 的 `cargo deny --all-features --locked check` 原命令退出 0，公告、禁止项、许可证和来源均通过。根及 `clients` 两份 npm 审计各报告 0，退出 0。`wp4-all-a-advisory-source.txt` 记载 cargo-deny 0.22.3 执行窗口内从 RustSec 取得的 `FETCH_HEAD` 为 98 字节，与本地 `e38d1f95` 相同，工作区干净且完整性通过。1,630 份公告按路径与文件摘要计算的清单 SHA-256 为 `68A6E0A258C55403570E369F61D7738771F855E8A323F3393A8BF869FD293503`。Gitleaks 基线仍有 20 条历史告警，受测提交的增量及全历史检查在提交后另记。

### 范围、回退与仍需验收项

生产改动限[平台本机通道](../../../crates/platform/src/ipc.rs)、[节点帧泵](../../../crates/node/src/transport/local.rs)、[统一连接循环](../../../crates/node/src/ingress/session.rs)及[宿主](../../../crates/node/src/runtime.rs)。不改客户端协议、特性清单、两库格式、身份策略、有效能力、厂商默认值、原生恢复或桌面入口。按上述调用关系连同直接回归及指南整体回退，复跑本机、进程内和远程连接、认领、用户态附着及两条 Release 命令。回退会恢复原半帧、背压和告别缺陷。无数据回迁。

计时结论限本次 Windows 环境。保留五轮 500 毫秒判据、资源对照差异、长目录开库失败及其他普通属主、Linux 与 macOS 原生执行、真实硬件故障、历史错误和实机授权缺口。开发回归、诊断和前批证据分列。下表记录独立角色针对实际受测 SHA 的结论，当前集成交付任务未勾选。

### 集成交付 R1 独立验收

独立测试者 `whole_tester_next` 于 2026-12-15 22:47:53（UTC+8）在 `b2b80bdb00d02355230a32d96b42d03ecc60241f` 完成首轮验收。工作树前后干净，`tests.md` 对象为 `04bad3aa48e036ba9fc33c7d902cbbfbe66728a6`。Windows x64（10.0.26300，Ryzen 9 7945HX，31.7 GiB，Rust 1.98.1 MSVC）受控范围共 12 项通过、4 项失败、4 项未完整执行，独立结论 `failed`。以下只列 Windows，Linux 和 macOS 各 20 项原生执行均为 `not-run`。

证据相对 `testing/runs/verify-driver-integration-boundaries/`。下表文件省略 `tester-R1-` 前缀和 `.txt` 后缀。独立 `summary.md`、`issues.md`、`final-check.txt`、`manifest.txt` 同一前缀。清单 SHA-256 为 `A6DD84454FA433E9AD324DEEC2B4E76D33D8BE636BFE2529A1F75119EDCD39BB`。主执行者按路径逐一核对 272 份文件的字节数和摘要，共 1,477,689 字节。测试者另确认 008 的整体 Windows 状态为 `not-run`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HINTG-001 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `base-pv1-consumers` 八组编译、六组执行，旧消费者两次调用一次构造，保留同一实例。两组各六个负向编译断言，两个独立示例退出 0。 |
| HINTG-002 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `closures/results.txt` 清点 12 包，9 个相关包共 27 组特性和生产依赖树通过。逐条旧入口消费者、现行权威和兼容理由见独立摘要。公共契约规模另行评估。 |
| HINTG-003 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `exact-handoff`、`plat-supervision` 的 A 四创建、六十排队已占满，B 原连接仍回显，退回请求仅复投一次，双方排空。 |
| HINTG-004 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `platform-lib`、`plat-supervision` 验证中断、半初始化、钩子异常、取消与并发唤醒，取消排队不产生第 65 个许可。 |
| HINTG-005 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `plat-pv2-handoffs` 单独命中 128 槽对照，核对组长先退出、未确认组保留、按范围重试和整组排空。 |
| HINTG-006 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | failed | `cycles`、`windows-observations` 的实例和共享线程断言成立，严格进程级观察失败，见 Q02。两组原进程身份反例分别命中。 |
| HINTG-007 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | not-run | `controlled`、`plat-pv2-platform` 的现用户权限、链接、替换和工作目录受控分支通过。缺另一普通属主的实际访问。 |
| HINTG-008 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | not-run | `claims`、`immediate`、`trace-checks` 的 33 项认领及下行暂存受控分支通过。普通最后一条连接断开后重连的租约竞争未动态复现，见 S01、T02。不同属主同 007。 |
| HINTG-009 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `legacy/control.txt` 的原版 314 个文件与 `ea934a25` 匹配，独有样本生成与升级各 1 项，八个对照对象零变化。`plat-pv2-peak` 独占命中。 |
| HINTG-010 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `wire-standard` 与 `isolated/driver_conformance-conformance.txt` 各 13 项，逐笔核实参数、环境、恢复、审批、取消，识别虚报和乱序。 |
| HINTG-011 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `regression-map` 按六轮 10、6、11、9、9、6 核对 51 项全命中。`cases-comparison` 的 17 类 398 个样本见下。 |
| HINTG-012 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `receipts-runtime` 10、`receipts-node` 15、`isolated-config` 17、`isolated-config-codex` 3，覆盖初值与增量、非法回执、卸载恢复和同次数异参。 |
| HINTG-013 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `wire-ndc` 三个自定义入口 15、12、7 项，`authority` 15、`authority-runtime` 37、路由 13，检查未知字段、原始精度、反向响应与缓冲边界。 |
| HINTG-014 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | `isolated-acp-{single,healthy,parallel}` 单例和双线程原断言通过。`a325ab77` 两项既有并发失败原因未确定。另核对带图追加 20 组和端点 7 组。 |
| HINTG-015 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | failed | `release-pv4-daem006` 三轮超过 500 毫秒，见 Q01。`release-pv4-daem012` 通过。`group-transport` 的多慢端及停机断言限制见 T01、S02。 |
| HINTG-016 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | passed | 合成样本 `protocol-redact` 32、`api-privacy` 2，单独核对 ACP-006、031 和 CMUX-004。角色、摘要、宿主、只读投递与隔离共 43 项。 |
| HINTG-017 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | not-run | 原两次错误缺授权脱敏细节，未能分别归因。第一例的清理未知，第二例仅核实既有清理结论，保留历史失败。 |
| HINTG-018 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | not-run | 三平台真实 ACP 与 Codex 均无本次实机授权。未启动真实程序或模型，审计及受控样本不作替代。 |
| HINTG-019 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | failed | `engine-codes` 工程八项通过，`long-profile` 的 282 字节原始恢复失败，见 Q03。跨目标检查、实机与安装分开记录。 |
| HINTG-020 | whole_tester_next | b2b80bdb00d02355230a32d96b42d03ecc60241f | failed | `policy-codes` 两份 npm 审计通过，Rust 离线通过、在线获取未完成。`gitleaks` 增量干净，全历史命中 20 条，见 Q04。独立验收未通过。 |

#### 独立实测与限制

- 原 Debug 目录实用的两份替身带额外 `transcript-performance`。按 Cargo 对本版的报告另取仅 `test-support` 的 ACP 和 Codex 程序，与 16 个消费者一同放入独立目录。原件和副本 36 处摘要吻合。见 `isolated/codes.txt`。两组复跑 76 项通过、6 忽略及 255 项通过、13 忽略。另有角色与交付组 13 个程序的原件和副本核对，不与前述计数相加。
- `tester-cases/own-a-codes.txt` 的 8 阶段共 18 项。按实际提交导出，无工作树覆盖，非独占功能对照。第 5 批后续修复涉及协商和能力 212 组、热绑定等 126 组及边界 39 组、写方与租约等 21 组。17 类 398 行无判定或归一化差异，夹具摘要未变、隔离根清空。另核实 33 项中 54 组时钟边界各 27 组提交与拒绝。认领后登记失败时可能保留正式引用，仍按原跨库限制处理。
- 周期采样从 0 编号，六个共享线程始终保持原身份。第 2 轮为 15 线程、143 句柄，第 3 至 6 轮均 13/142，第 7、8 轮分别 14/142、13/140。两轮新增身份分别为两个其他类和一个无名称，未判定为持续泄漏。Rust 子项 1 通过，严格采样抛出异常，包装器记 -1，未采集外层进程退出码。测试者复核锁定的 Tokio 1.54.1 默认 `tokio-rt-worker`，旧脚本只匹配 `tokio-runtime-worker`，原记录不能回推线程名。
- `pv4-{prod,test}-identity` 分列常规版与集成版。DAEM-006 正式新根 547.9754、579.1525、487.5504、575.9293、455.173 毫秒，均硬件不可导出。退出 101，后两段未触达。`tail` 独立验证 110 条增量的第 95 百分位 3.650 毫秒，三轮强制回收均在 589 毫秒内，父子和登记排空、锁重获。DAEM-012 独立退出 0，每会话增量 1,230,438 字节，缩时回收 284 毫秒，启动与身份 5、5、10，末项为第二阶段累计。
- `startup` 附加诊断首次 592.087 毫秒，同根进程冷启动 73.118、94.565、84.138、84.259、78.291 毫秒，在线管理附着分别 16.434、11.180、15.609、15.455、15.878、15.744 毫秒。未执行普通桌面和已安装程序的真实附着。外部已有实例出现后，另加的独占插桩未执行。非独占隔离 `cold-profile-stages` 的五轮平均 564.264 毫秒，身份 462.675 毫秒，约占 82%，其中硬件固化平均 340.543 毫秒。`idle-profile` 无连接和已连空闲的处理器占用分别 0%、0.31247%，唤醒 0、319 次。释放后登记归零且重获锁，句柄 153 到 156 再至 154。保持硬件保护、自检、就绪顺序及门槛，保留首次初始化未通过，其他独立任务继续。
- 两种停机顺序、三慢端和事务交错共检测 20 项。三端退出各为 500.6214、500.4784、500.4666 毫秒。12 组直发、排队、追加与提交、失败及可写、停读的组合中，150 毫秒外层超时后保留锁，另条会话通道收到告别并在放行前关闭，事务在 5.25 秒后按实际结果结束。此结果不能证明普通运行期断开与旧租约清理顺序。
- `engine-pv6-rust` 的 89 份报告含重复单测共 2,098 次通过、43 次忽略，另有 34 个自定义检查。保留三条 serde 属性解析警告。协议 45 项，外部客户程序 6 组，前端脚本 14、单测 206，Chromium 与 WebKit 各 57 项。两个交叉目标各六包、66 个目标均复用缓存。Windows 237 字节根通过，282 字节根等待 10064 毫秒未就绪，单独启动工作程序 62 毫秒在控制库阶段退出 101，两库未建、无残留。
- `source-proof`、`source-retry`、`source-final`、`source-http1` 和对应 `policy` 日志分别记录 300052 毫秒超时、域名解析失败、传输中断及单进程 HTTP/1.1 连接重置。原在线命令四次均退出 1，未能执行在线断言。离线同策略四项通过，`e38d1f95` 的 1,630 份公告及 Git 完整性复核通过。两次 npm 原命令均为 0。
- 开发方 `r1-main-{delta,history}-{metadata,stats}.txt` 与独立 `tester-R1-gitleaks.txt`、`tester-R1-gitleaks-history.tsv` 对照。增量 35 个提交退出 0，全历史可达 652，工具报告 643，退出 1。20 条均在 `08422674` 及以前，规则及定位元数据差异为零。未接触命中值，不据此推断有效性。

#### 集成交付 R1 独立检视

产品基线 `62ad4e35`，编码前基线 `2fde6ba7`。两位原审查者分别对同一干净提交 `b2b80bdb00d02355230a32d96b42d03ecc60241f` 核对四个风险领域、修复前 `wp3-red-b-stalls.txt`、`wp3-claims-red-d-interleave.txt`、`wp3-deadline-red-before.txt` 与实际差异。在原轮末逐一复核独立测试者 20 例、四项问题和 272 件清单，长度与摘要均通过。检视未另行启动实机测试。

- Tech/Sec `whole_tech_next` 为 `blocked`。核对平台、本机通道、统一准入、宿主、受管驱动、展示库与直接消费者。HINTG-T01 的边界为首帧 245895 字节，七个窗口写后余 16519 字节，恢复 32768 字节可能跨帧后再次受阻。Windows 22 个实际偏移均为 65536，未触发这个分支。T02 由普通最后一条连接主动等待通道结束后重连触发。未等待旧连接结束就重连的窗口在旧版已存在。
- Spec/QA `whole_spec_next` 为 `blocked`。核对成功条件、用例、原生流程和缓存、权限、附件归属、停机期限及断言。HINTG-S01 与 T02 指同一缺陷，按两个独立编号复核，不重复计为两次产品故障。S02 是断言不能识别统一超时，并未观察到产品预算实际延至 750 毫秒。上述具体反例均待回修时动态核实。

四个独立测试问题和两视角各两个问题均保留 `open`。集成任务不勾选。原提出者核实问题关闭和影响后按规则进入一次独立 R2。现有门禁及环境限制不阻止独立的后续批次。

#### 集成 R1 回修范围

按[断连和停机设计](design.md#断连清理与停机证据复核)增量核对 WP2、WP3。回归入口限现有节点测试、`crates/node/src/tests/m2_tests/`、`ingress/session.rs`、本机帧泵及其测试、资源采样器与直接指南。运行 PV2 的周期采样和 PV3 的普通断连、重新准入、租约、停机组，验证同一所有者临时项和正式引用。以首轮实现确认原故障，核对跨帧和未跨帧两类部分写入、两种取消次序和重复广播。PV4 原命令仍按独占条件执行。按 PV1 至 PV6 核实影响与可沿用范围。对已有多份测试程序的目录，按 Cargo 实际输出单独核实原件及唯一副本。

#### 集成 R1 首次回修编码前复核

受审版本 `pre-code b2b80bdb00d02355230a32d96b42d03ecc60241f / r1fix1-pre-a`。在本批运行记录 `testing/runs/verify-driver-integration-boundaries/`中，`r1fix1-pre-a-objects.txt` 记录六个对象，SHA-256 `C69E22151AF8851511A0110368096DCF908F73A2FECE4F0C95695416FD562958`。原 tester `whole_tester_next` 补 HINTG-006、008、015，`tests.md` 对象 `b9a67ca280b978432ec522dc0bd3ddb7494a7d24`。`r1fix1-pre-a-suite.txt` 的 20 项与 `r1fix1-pre-a-spec.txt` 的全仓检查通过，前后对象一致，差异格式检查通过。

两位原审查者分别核实快照，沿用 [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform]。Tech/Sec `whole_tech_next` 对照入口、租约与展示库、帧泵、管道线程及采样器。Spec/QA `whole_spec_next` 核对成功条件、两道清理屏障、两类恢复、截止反例与逐轮资源判据。通过条件为能独立检出原偏差，安全和资源门槛不变，保留直接消费者与停机交错回归。两者均为 `passed`，无新增正式问题，仅覆盖回修规划。集成交付仍为 `blocked`，上述八个编号保持 `open`。

#### 集成 R1 首次回修开发验证

开发基线 `b2b80bdb`。以下证据相对 `testing/runs/verify-driver-integration-boundaries/`。原三位独立执行者在应用更新后均确认可恢复原轮次。以下是开发自验，独立结论仍待原提出者核实。

**普通断开与停机**

- HINTG-S01、T02 同源。原版将宿主停机时的提前关闭用于普通连接。最后一条连接注销后，旧清理若还未进入写线程，客户端可先看到通道结束、重新准入、创建新附件，旧清理会按同一主体把它一起删除。修复限于[统一连接循环](../../../crates/node/src/ingress/session.rs)，仅在本次确因宿主停机退出且已经登记截止时才提前释放通道。普通断开保持原任务等清理返回。撤权和重配对仍立即使授权失效。不改变主体、存储、事务资格和未等待旧连接结束的并发重连窗口。
- [同主体回归](../../../crates/node/tests/driver_model_permission_switch/bindings/owner.rs)用两条已握手连接和真实展示库。原连接归零后，先阻塞它的唯一阻塞工作线程，再让清理实际进入写线程并等写队列排空，异步续体另行放行。两处分别检查注册表可访问、清理计数和接收端状态。任一等待超时均判失败。`r1fix1-red-a` 宿主关闭签名编译错误、`red-b` 未等到清理返回观测即统计，均为测试准备错误。保留旧版实际释放次序的 `r1fix1-red-c-driver-model-permission-switch.txt` 命中 1 项，退出 101。清理入队前收到结束，重连新图已落地，随后被旧任务移除。
- `r1fix1-green-a` 同名 1 项通过。两条减为一条不清理，归零才清理一次。两处屏障内均未收到结束。原正式引用及其他主体的临时文件和记录保持，旧临时件清除。结束后重连的新图可实际认领。对照原文和附件顺序，驱动只收到一次。再次断开和重开后两件正式附件、引用和文件仍在。
- `r1fix1-interleave-a` 的测试借用冲突在夹具内修正。`r1fix1-interleave-b` 按 Cargo 报告校验 8 个程序，隔离 5 个测试目标和两个受管程序，前后摘要一致。分别执行本机 16 过、2 忽略，进程内满队列 1 过，DAEM-009 1 过，远程网关和撤权 3 过，驱动与事务 3 过。直发、排队、追加各测原事务提交或失败与管理端恢复或停读，12/12 组在放行前所有者告别和通道结束，清理仍挂起。放行后观察实际清理返回，核对原关闭任务、持锁、两库重开与引用。

**逐条慢连接和共同截止**

- HINTG-T01。旧版在固定读取量后按全宿主统计每个慢端的告别槽位，合规的跨帧推进也会误报。`r1fix1-t01-red-a-headless-session-loop.txt` 实际帧长 245895，写头 65536。放读 32768 字节时仍在原帧，放读 213127 字节时完成原帧、再出队一次并再次受阻。原断言失败，退出 101。按本宿主准入顺序关联槽位及告别入队，结合独立帧泵的写头、帧长、出队及冻结清单逐字节比对。[多端测试](../../../crates/node/tests/headless_session_loop/backpressure.rs)另对写头 229376、仅余 16519 字节的边界样本验证判定。该样本与实际 Windows 写头分列。
- HINTG-S02。`r1fix1-t01-green-a` 13 过、2 忽略。两个持续停读端始终无新出队、取槽及告别入队。短暂恢复仅在跨帧后各取得一次槽位与入队，健康端独立实收唯一告别。两组实际退出在 500.626 至 501.060 毫秒间。对照实际首次登记时刻、最终截止、广播、各端取槽、帧泵再次等待与写前所用的截止点。到期后才放读，冻结前缀与已写字节完全相同，之后无新增字节。`r1fix1-interleave-b` 在广播与取消两序和两种恢复条件的四份实际轨迹副本中注入整体 750 毫秒及迟到广播续期，均检出。实际产品期限未改变，观测只在测试特性下启用。

**资源周期**

`r1fix1-res-a-cycles.txt` 与 `r1fix1-res-a-cycles-summary.txt`。Windows 独占 PowerShell 7 子进程。17 个角色对照、稳定组、新增线程、总数不变但同号不同创建时间、单句柄增长反例均符合预期。真实 Rust 子项命中一次通过，九轮排空、重获锁及六条共享线程身份一致，程序摘要不变。以零为起点，第 2 轮基线 13 线程、144 句柄。第 3 至 5 轮各多 1 个句柄，第 6 轮多 3 个句柄及两个运行时线程身份，第 7 轮回落，第 8 轮出现一个新的无名线程。严格采样退出 1。没有观察到新增的已命名驱动管道线程。相同运行时名称不能区分常驻和临时工作线程，无名线程无法定归属。保留 HINTG-Q02，不反推旧样本，不改变阈值或生产资源策略。


**启动与回收**

Windows 独占串行 PV4 见 `r1fix1-perf-a-*`。普通生产节点无测试特性，SHA-256 前缀 `F124E7E5`。随后集成构建的节点含 `test-support`，前缀 `B4BC61B3`。测试节点、两份测量程序和受管 ACP 程序前后四份摘要相符。只用合成数据，完成后无残留进程。保留硬件不可导出的保护级别。

| 条件 | 实际毫秒 | 判定 |
| --- | --- | --- |
| DAEM-006 预热后的五个新目录 | 561.890、560.437、570.670、529.832、535.144 | 5/5 超过 500，退出 101。空闲三次驻留均 18128896 字节，CPU 0.000%。平稳停止 64.335 至 84.243 |
| 分组诊断的首次初始化 | 604.814 | 独立合成目录首轮，未并入正式五轮 |
| 同一目录常规冷启动 | 67.833、84.636、58.048、83.400、67.790 | 五次均退出后重获锁再拉起，身份与保护状态一致 |
| 附着该轮已就绪节点 | 15.450、15.964、16.065、16.079、16.030、15.909 | 每轮新建本机管理连接、握手、状态回执。桌面原生窗口另测 |

分组与[此前定位](#分别核对三种启动条件)一致。硬件首次固化与必要校验是已观察到的主要耗时。保留 HINTG-Q01 与原门槛，未跳过校验、推迟身份建立或引入预热。下一步建议在不同受支持硬件与系统上按同一策略对照，独立检查其他批次。

正式 DAEM-006 中断后的两段仍为 `not-run`。`tail.txt` 单独命中一次，单向传输 P95 为 3.068 毫秒，三轮强制回收 578.355、586.786、576.689 毫秒，均核实两进程身份、登记归零与重获锁。DAEM-012 单独命中一次，单会话增量 1182924 字节，五会话闲置回收 267 毫秒。

**工程检查、范围与回退**

- `r1fix1-dev-a` 的节点定向组 11 过。Clippy 报三处测试常量缺少分隔符，更正书写后 `r1fix1-dev-b` 的全工作区 Clippy、格式和单窗口跨帧边界 1 项通过。
- `r1fix1-profiles/results.txt` 记录 12 包元数据与九包三组独立依赖图和编译，27 组通过。`r1fix1-edges` 的六包默认、最小及全部特性、八组外部驱动消费者、两个示例、三组分层规则 44 项通过。平台 96 过、4 忽略，独占交接和峰值各 1 过。驱动三包 263 过，节点库 285 过，展示库 50 过。
- `r1fix1-fw` 的审计自检 5 项、单变更及全仓结构、普通节点、工作区外客户端六组、协议 45 项和工作区构建均通过。Rust 全检 89 份报告含重复单测，共 2,100 次通过、43 次忽略，另有 ACP 15、Codex 12 和事件流 7 项通过。保留三条原有 serde 属性解析警告。按前五批原名称映射，`r1fix1-fw-regression-map.txt` 51 项均有实际通过记录。PV3 集成范围按本轮定向隔离组和工作区全特性检查分列，未重复执行所有默认特性组合。前端检查 14 项、单测 206 项，Chromium 与 WebKit 各 57 项通过。
- `r1fix1-a-cross-codes.txt` 的 Linux x86_64 和 macOS arm64 六包全部特性、全部目标交叉检查通过，两边均实际重查 Node。两平台的原生编译、运行、资源和权限验证仍为 `not-run`。未运行真实厂商或触及用户数据。历史归因、异属主目录、Windows 长路径和真实环境缺口均保留。
- 根目录和客户端的 npm 审计退出 0。`r1fix1-fw-pv6-deny.txt` 和 `r1fix1-deny-a-online.txt` 在获取公告时分别遇到连接重置和无法连接，两次退出 1。仅离线四项通过。前后 RustSec 均为 `e38d1f95`，Git 完整性通过。`r1fix1-deny-a-advisory-check.txt` 的 1,630 份文件按仓库换行规则核对 Git 对象，均相符。按路径排序后的清单摘要与 R1 一致。保留联网缺口，提交后另查历史增量。
- 生产差异仅在统一连接收尾与首次登记截止点，诊断和测试装配均受测试特性限制。无锁文件、协议、启动参数、缓存策略、授权或存储变更。回退时按原连接循环、帧泵和直接测试整体核查。退回 `b2b80bdb` 会重新暴露已复现的重连清理竞态。开发任务完成，独立复验、问题关闭及集成交付仍待核对。

#### 集成 R1 首次回修独立复验

原版 `b2b80bdb00d02355230a32d96b42d03ecc60241f`，本轮受测 `64109ca83e06796af1ef5aef2d3174847299545e`。原 tester `whole_tester_next`、Tech/Sec `whole_tech_next` 和 Spec/QA `whole_spec_next` 均在原轮次继续。工作区分支与提交一致、干净。证据相对 `testing/runs/verify-driver-integration-boundaries/`。原 272 件和新 204 件的长度与摘要分别经测试者和主执行者逐项核对。下表只报 Windows x64 的对应子项，其他平台的原生执行仍为 `not-run`。

本轮结论 `failed`，Windows 受控 12 项通过、4 项失败、4 项必备条件不齐。以下证据文件省略 `tester-R1-retest1-` 前缀和常用的 `.txt` 后缀。详见 `summary.md`、`issues.md` 与 `manifest.txt`，新清单 SHA-256 为 `91DFE429567C2A7369A298F7F827A944C9A84452D00964412C1E8D79B3CF8577`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HINTG-001 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `edges-pv1-consumers` 四种工作区外程序各两组特性共 8 编译、6 执行。旧程序一次构造、两次调用。两组各 6 项预期拒绝，两个示例通过。 |
| HINTG-002 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `profiles/results.txt` 九包各三组闭包，`edges-pv1-*` 六包三种特性。三组依赖和分层守护分别 18、7、19 项。无生产登记范围变化。 |
| HINTG-003 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `exact-handoff`、`plat-supervision`。A 填满 4 创建和 60 排队位置后关闭，B 仍可用，原请求仅一次，A 排空。 |
| HINTG-004 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `edges-pv2-platform`、`plat-supervision`、`edges-pv3-drivers`。取消、预备失败、异步唤醒和退出有命中，未发出第 65 个许可。 |
| HINTG-005 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `edges-pv2-handoffs` 独立命中 1 过，核查 128 个交接槽和整组回收。未确认时保留责任并按原范围重试。 |
| HINTG-006 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | failed | `cycles`、`cycle-verify`。九轮宿主排空，进程新增句柄和线程身份，见 Q02。 |
| HINTG-007 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | not-run | `controlled`、`edges-pv2-platform` 等当前属主、替换和权限对照通过。缺其他普通系统用户实际交叉访问。 |
| HINTG-008 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | not-run | `isolated` 组的 33 项认领、断连两阶段、再准入、实发与重开通过。暂存副本、取消及宽限受控组通过，缺不同普通系统属主。 |
| HINTG-009 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `edges-pv2-peak` 单独命中 1 过。持锁及范围复核通过。只沿用旧 `tester-R1-legacy/control.txt` 的跨版样本。 |
| HINTG-010 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `isolated/driver_conformance-conformance` 的 13 项双轨实收通过。`engine-pv5-audit` 5 项为合成审计控制。 |
| HINTG-011 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `regression-map` 的 51 个历史名称均命中。`isolated` 和 `edges-pv3-*` 核查按需探测、单飞、冷却、定向取消和旧代隔离。 |
| HINTG-012 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `isolated/driver_model_permission_switch-identity` 与两轨消费者核配置实收、回执、第二轮、重置及恢复。原专项分列。 |
| HINTG-013 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `edges-pv3-drivers` 三组自定义 15、12、7 项，`isolated/codex_app_server_interop-routes` 13 项。覆盖结构、未知字段、反向应答、共享委派。 |
| HINTG-014 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `isolated` 组核对长静默、定向取消、追加顺序和热绑定。20 组带图追加和 7 组端点沿用旧专项。 |
| HINTG-015 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | failed | `release-pv4-daem006` 正式新根 4/5 超标，见 Q01。其余诊断、回收、共同截止与事务分列。 |
| HINTG-016 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | passed | `protocol-redact`、`api-privacy`、`privacy-*` 及 `isolated` 对照授权、撤权、通知、只读广播及诊断，限合成样本。 |
| HINTG-017 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | not-run | 两次历史错误都缺逐次版本和因果证据。首例清理状态未知，次例仅能确认探针自身会话已清理。未重发。 |
| HINTG-018 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | not-run | 无授权启动真实厂商、账号或模型。真实探测、恢复、两节点联调和定向取消均未执行。 |
| HINTG-019 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | failed | `q3-profile` 的 282 字节根仍在控制库阶段拒启，见 Q03。工程检查通过，其他系统仅交叉静态检查。 |
| HINTG-020 | whole_tester_next | 64109ca83e06796af1ef5aef2d3174847299545e | failed | 全历史 13 个提交共 20 条旧命中，见 Q04。RustSec 在线未完成，离线与两份 npm 审计通过。 |

**复用界限与本次交错**

`continuity.txt` 对照 16 个变化文件及 24 个不变对象。跨版清扫沿用 `b2b80bdb` 的旧目录和同一清理逻辑，进程身份反例沿用未改的原始身份实现。旧 398 组仅作未变的驱动、配置和事务断言补充，旧计时仅作历史诊断。断连、租约、停机、资源与性能按新提交独立执行。

新提交的 `isolated/*-focus.txt` 共 30 项通过，其中驱动命令 3、无头循环 17、嵌入 4、远程网关 3、进程回收 2、审批 1。无头另 2 项忽略，专用 Release 结果单列。

- 连接计数 2→1→0→1。旧清理入队前与返回前均未提前收到通道结束，原临时件已清，其他主体的临时件仍在。结束后同主体重新准入，新附件实发一次，重开有 2 条正式引用和 2 个文件。另核 25、5、3 项认领，54 组不同期限各 27 提交及拒绝。12 组停机交错均在放行事务前收到所有者告别和通道结束，原关闭任务仍等待已获资格事务。未等通道结束的并发重连不在本次修复内。
- 3 个慢端各自受阻，恢复 32,768 字节同帧，未取槽。恢复 213,127 字节跨帧后仅第 2 端分别在 258,390、258,399 微秒时取槽与入队，不计作已送达。到期后读回已写前缀。3 端均使用同一 500 毫秒截止。4 组反例均检出统一 750 毫秒及迟到广播续期。
- `q3-profile.txt` 的 DAEM-005 原命令，237 字节根 981 毫秒通过，282 字节根 10,080 毫秒未就绪，退出 101。单独工作进程在 92 毫秒于控制库初始化退出 101，两库均未见，未发现残留。此前长标签导致根长度不符的尝试不计命中。HINTG-Q03 交第 8 批在相同失败条件复验。

**独占采样和启动分组**

Windows 独占 `cycles` 和 `cycles-summary`。17 种分类对照和稳定、身份新增、同号替换、单句柄增长反例均符合预期。九轮业务均排空并重获锁，六条共享线程身份固定，受测程序前后摘要相同，Rust 子项 1 过。以 0 起算，第 2 轮为 13 条线程及 144 句柄，第 3 至 6 轮各多一个句柄，第 7 轮为 12/143，第 8 轮为 13/143 且新增一个无名身份。两条运行时线程保持不变。脚本严格比较退出 1，保留 HINTG-Q02。证据无法说明新增对象来自哪一实例或是否持续泄漏。

独占 Release 先核无其他节点，`pv4-normal-identity` 常规节点摘要前缀 `485E55`、测试构建 `E326CF`，四个受测程序的摘要前后一致。五个新根均为硬件不可导出，原检查 `release-pv4-daem006` 的启动分别为 514.957、541.8595、583.3454、582.326、480.6701 毫秒，4/5 超过 500，退出 101。空闲三次驻留均为 18,092,032 字节，CPU 0.000%，停止 79.555 至 102.172 毫秒。原程序未触达的尾段按 `not-run` 保留。独立 `tail` 的单向传输 P95 为 3.051 毫秒，三轮强制回收 551.974、576.738、551.717 毫秒，受管父子身份均确认且排空。DAEM-012 每会话增量 1,207,500 字节，五会话回收 283 毫秒。

`startup` 是单独的分组诊断。首个新根 1,597.336 毫秒，未混入上述五个正式样本。相同根先停妥再冷启为 99.361、96.150、81.651、80.941、84.857 毫秒，身份一致并重获锁。连接已就绪节点的六次管理握手及状态回执为 16.126、15.891、16.321、15.969、16.104、15.776 毫秒。桌面窗口另验。此前分段观察指向硬件固化与身份验证，单次长耗时未单独定位。保留 HINTG-Q01，保持保护级别、就绪顺序和原指标。

**独立工程与供应链**

- 无头与驱动两组隔离回归分别 77 及 256 过、6 及 13 忽略。45 份原件与副本摘要保持一致，原 51 个名称全部有命中。Linux x86_64 和 macOS arm64 静态交叉检查各 66 个目标，不能替代原生执行。
- `engine-codes.txt` 的 9 个工程入口均退出 0。合成审计 5 项，Rust 89 份报告共 2,100 次通过、43 次忽略，另 15、12、7 项自定义检查通过。保留 3 条 serde 属性解析警告。前端 14 项检查、26 文件 206 单测、Chromium 和 WebKit 各 57 项通过。
- 两份 npm 审计退出 0。RustSec 两次在线获取分别连接重置和域名解析失败，均退出 1。在线断言未执行，离线四项通过。核对原始来源 `e38d1f95`、1,630 项及完整性。
- 主执行者的 `r1fix1-main-gitleaks.txt` 使用原策略、全量脱敏。相对 `08422674` 的增量 36 个提交，退出 0。全历史可达 653 个提交，工具报告 644 个，退出 1，20 条定位及规则元数据与首轮清单逐条一致。未读取命中值、推断有效性或改动历史。独立测试者另核本提交及上述增量均无新增，全历史定位差异为 0，保留 HINTG-Q04。

#### 集成 R1 首次回修检视与 R2

两轮同一干净受测提交 `64109ca83e06796af1ef5aef2d3174847299545e`，按 [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 核实修复影响与直接消费者。R1 要求能命中旧故障、正常与异常分支均有对应证据、确认原生流程与授权不变。两位原审查者均核实逐例摘要及问题单。本轮 204 件共 1,017,706 字节，首轮 272 件均匹配。

- Tech/Sec `whole_tech_next` 复算新旧清单、16 个变化对象和 24 个不变对象。核对统一入口、帧泵、进程内和远端消费者、展示库清理、双轨程序及资源。T01、T02 均由原提出者核实为 `closed`，修复影响复核通过，无新增问题。确认满足转入 R2 的本视角条件。
- Spec/QA `whole_spec_next` 复核 20 项报告和新旧清单、16 个变化文件及 24 个未变对象。按两阶段断连、旧引用保护、成功和失败的 12 组停机以及实际截止和续期反例复核。S01、S02 均由原提出者核实为 `closed`，增量复核 `passed`，无新增问题。S01 与 T02 同源，分别复核。

原审查者各自关闭有效重大问题后，按[审查轮次](../../role/reviewer.md#每道门禁的审查轮次)进入一次全新独立 R2。只复核当前修复涉及的上下游和绑定领域的 P0 风险。

- Tech/Sec `whole_r2_tech` 为 `passed`。核实原失败与实际修复上下游、同版 20 项记录及问题单。两版各 40 个 Git 对象匹配，204 件证据逐项一致。无新增有效高危或结构性问题。
- Spec/QA `whole_r2_spec` 为 `passed`。逐件复算 204 份证据，摘要与长度一致。核对 16 个差异文件、绑定的最高风险项和上下游，确认普通断连等待清理、12 组停机顺序、按端真实取槽及拒绝延长与续期的反例。无新增有效高危或结构性问题。

两视角独立检视通过。独立验收仍为 `failed`。Q01 至 Q04 保持 `open`，未满足项与原平台及实机缺口保留。集成交付 `blocked`，4.1 保持未勾选，不归档。长路径留第 8 批按原失败条件复核，后续独立工作继续。

### 独立联网补验

原测试者 `whole_tester_next` 在受测提交 `64109ca83e06796af1ef5aef2d3174847299545e` 的第二份精确导出上单独补验。首次导出的换行差异在检查前发现，该副本未用于审计。2026-12-16 01:02:30 至 01:02:32（UTC+8）执行一次 `cargo deny --all-features --locked check`，退出 0，耗时 2,122 毫秒。官方 RustSec 在命令窗口内从 `e38d1f95` 更新至 `08315c0b07ae3f8e37f2f7190b85db060a972f18`，1,631 份公告与对应 Git 对象匹配，完整性检查通过。公告、禁用项、许可证和来源均通过。

证据前缀为 `testing/runs/verify-driver-integration-boundaries/tester-R1-supply-6410-0100-`。主执行者将 `before-objects.txt` 及 `after-objects.txt` 的 1,775 个条目分别与原提交对象逐一对照，两份清单 SHA-256 均为 `A80E740168433F6C5605BA9B21D770BC70BB1711AD4ABB7640AAB6EB43EF60EA`。`end.txt` 所列九份新证据共 387,387 字节，长度和摘要均匹配。`verified.txt` 所列原八份记录未变，原联网失败和离线结论均保留。仅补 HINTG-020 的在线依赖检查。全历史命中及 HINTG-Q04 保持原状态，HINTG-020 和独立验收仍为 `failed`，集成交付保持 `blocked`。

### 第 8 批对照复核（2026-12-16）

原提出者 `whole_tester_next` 复核 [NPKG-005](../package-windows-node-desktop/tests.md) 的后续提交 `e7c99551ef71fbd196a7b88895e46b3f12047963`。本变更运行目录的 `tester-next-batch8-e7c9-review.md` 先核 31 份输入。`tester-next-batch8-e7c9-release-summary.md` 与 `release-manifest.txt` 另核 22 份同版 Windows x64 Release 证据，清单 SHA-256 为 `5BA070DCBE9A7D48B0D23D18BECBFB2C711BB0A85B6172DBB4247C975D265107`。首组有三处观察缺失，实际 263 字节不算 264。采用同轮第二组 `r2-release-{original,worker}-*`，前缀中的 r2 仅指采样批次。

- 原 DAEM-005 保留十秒就绪上限。237 字节纯英文同根于 532 毫秒就绪，实收本机状态，强杀后重获锁。A 脏且水位 2，B 已刷净且水位 5。重启后 A 换代，B 原代续至 10。264、282 字节分别在 326、322 毫秒以 101 退出，均未就绪。
- 单独工作程序在 237 字节时确认就绪。264、282 分别在 215、216 毫秒退出 101，已见两库和写前日志，工作进程在提示请求被拒时退出。后置对照中短目录通过，同根普通及扩展工作目录均报 267。HINTG-Q03 原控制库初始化问题在此组未复现，原例仍失败，重大问题保持 open。
- 原合并清理命令在执行前遭自动策略拒绝。后续仅运行测试，13 个专用作业均无进程残留，合成目录和副本保留。HINTG-Q01、Q02、Q04 及其余平台本次未复验。第 8 批原 500 毫秒例和普通节点首次初始化均有四轮超时，见[三组性能对照](../package-windows-node-desktop/plan.md#复现性能与环境)，不更改本批判据。

### 补充资源与权限对照（2026-12-16）

原独立测试者 `whole_tester_next` 在干净提交 `e641738c69c4dc7df8decc5550f5d5a023ca8d72` 复算。见本变更运行目录 `tester-platform-addendum-summary.md`、`tester-windows-addendum-summary.md` 及同前缀的 `manifest.txt` 清单。两份清单的 SHA-256 分别为 `1112E27F2C5C8ACEE285C505FB001ACA714E8630A31CB5A9A8EA68F9878AF569` 和 `FB5995629CC748F638A835EB741499846BC8487487BD0051049D398599839A95`。此次只补证，既有独立验收版本、失败与未执行项保留。

#### HINTG-006 Windows 分项对照

主执行者在本机用 Rust 1.98.1 生成四个独立进程对照，按相同的线程号、创建时间和句柄判据计算差异。旧样本 27 轮，新增 36 轮及单次初始化前 3 次读数。原测试者独立复算 `diag-idle-analysis-a.cjs`、同名结果与程序、脚本、库摘要。轮号从零开始，取各组前 3 轮预热末值作为基线。时间相对本进程最早采到的线程创建时刻，单次组另减去初始化前约 59 秒。均为归因对照，不是对原脚本的新签字。

| 组别 | 第 2 至 8 轮句柄 | 相对基线新增的线程身份 |
| --- | --- | --- |
| 受测 `64109ca8` 原独立复验 | 144、145、145、145、145、143、143 | 第 8 轮一条无名线程，创建在约 150.06 秒 |
| 标准库空闲 `diag-idle-std-b` | 各 74 | 无 |
| 仅调用一次隔离的节点身份初始化 `diag-idle-platform-a` | 101、101、101、101、101、99、99 | 无。初始化前为 86 个句柄，末轮仍多 13 个 |
| 每 17 秒在新测试根初始化一次，共九次 `diag-idle-platform-9` | 102、104、104、104、104、102、102 | 第 8 轮一条无名线程，约 150.04 秒 |
| 每 17 秒仅用固定公开内存样本调用 Windows `CryptProtectData` 并释放结果，共九次 `diag-idle-os-a` | 91、93、93、93、93、91、91 | 第 8 轮一条无名线程，约 150.05 秒 |

- 后两组约 30 秒出现两条无名线程，约 150 秒出现新身份。两组均未启动宿主、驱动或异步运行时。最后一组没有 Auriga 依赖、密钥读写或业务数据。说明只用系统保护接口也能观察到相似变化。两组中段各多两个句柄，原独立复验多一个。开发组及第 8 批 `wp4-q02-diag-c` 各另有一轮多三个句柄和两条运行时身份。无法确定原例中每个句柄或线程的来源，也未证明持续泄漏。保留全进程原判据、硬件保护及原生流程。HINTG-Q02 仍为 major 且 open。
- 开发组 `r1fix1-res-a` 的记录头是 `b2b80bdb`，实际采样脚本对象 `e155afc4` 与三件程序的摘要分别和 `64109ca8` 相符，不能算干净旧版复验。首个标准库观察脚本解析失败，改正后复用原程序。首次平台对照链接失败，按库的薄链接时优化设置重链。只计入实际完成的采样。

#### Linux 合成客体

- 第 8 批 `r1e-guest-cycles-a` 在 `8f24bc94` 单独命中一次，九轮均排空、重获锁，11 条线程的身份集合、9 个文件描述符以及四条创建、一条回收和一条通知线程稳定，采样时无直接子进程。到本次复核提交只改第 8 批计划。另在本次提交运行 `r2-linux-platform-*`，目录、输出、监督各 7、3、7 过，另 1 项内部夹具忽略。独占 PLAT-104 另过 1 项，覆盖 128 次接管失败后分实例恢复。
- HINTG-007、008 的 `r2-linux-owner-b.rs` 与 `r2-linux-owner-exec-a` 仅在无网络共享的内存客体内使用两个不同普通系统用户。两人交换角色，6 次受控工作目录命中，公开对照可读。跨用户枚举拒绝 6 次、读取和打开写入分别拒绝 8 次。8 个暂存副本独立且已清理，原件未改。拒绝可发生在私有父目录，不能只归因于叶文件权限。非空目录拒绝与登记排空不外推为统计到零次启动。
- `8f24bc94` 集成组的 25 项认领与 `e7c99551` 旧组的 Node 5 项、展示库 3 项单测分别有证。旧组至本次核心源和依赖配置未变。重连与清理重叠时只验证登记与文件一致，未记录本次哪一支先完成。第 8 批 `r2-linux-retained-a.txt` 事后核对 11 加 4 件留存程序与当时客体输入相符，不补造构建当时的摘要。

QEMU 软件仿真结果不代替 Linux、macOS 原生验收或 Windows 不同普通属主实测。HINTG-Q01 至 Q04、历史错误、真实厂商及其余缺口保留。4.1 未勾选，集成交付 `blocked`。
