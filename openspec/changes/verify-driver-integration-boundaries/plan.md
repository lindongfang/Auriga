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

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
