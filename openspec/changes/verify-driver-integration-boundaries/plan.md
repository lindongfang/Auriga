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
| 编码前门禁 | whole_tech_next、whole_spec_next | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 旧入口、饱和关闭与跨实例证据，真实专项边界 | 结构检查与两视角独立审查通过，正式问题全部关闭 | passed | pre-code e500caf3 / pre-a。两项结构验证及 R1 Tech/Sec、Spec/QA 独立审查均通过，无正式问题 |
| 集成交付门禁 | whole_tech_next、whole_spec_next | [Lens-Harness] [Lens-Contract] [Lens-Security] [Lens-Platform] 上下游、消费者、资源、缓存和实测 | 必验项全过，同版独立验收与审查通过，问题闭环 | pending | 待干净受测提交 |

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

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
