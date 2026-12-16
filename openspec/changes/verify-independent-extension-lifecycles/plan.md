# Plan

## Execution Model

主执行者兼 coder，维护[设计](design.md)、计划和[任务](tasks.md)。`dual_tester_next` 独立设计用例和验收，`dual_tech_next` 与 `dual_spec_next` 分别独立审查技术安全与规格验收。各角色不继承开发对话。基线 `0245458b67750e1b71b57d43db471bf69c1cf053`，按[变更流程](../../config.yaml)执行两道门禁，冻结的环境专项不变。

## Parallel Assessment

先固定受信装配、服务阶段和停止路径，之后并行核对双身份用例及独立存储回归。触及同一控制库夹具、节点命令、测试支持或存储故障入口时顺序落地。跨模块问题追到首次产生偏差的调用。提交后停止跟踪文件写入，由独立角色在同一干净提交核对。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | DREG-001 至 003 双身份注册与准入 | 编码前通过 | coder | `crates/node/src/extensions.rs`、`crates/node/src/runtime.rs` 的测试装配、`crates/node/src/harness_adapter/mod.rs`、`crates/node/tests/read_only_extensions*`、`crates/node/tests/m5_remote_notifier_and_hpke*`、`crates/extension/tests/`、`testing/ci/` 下独立扩展消费者验证 | 测试特性内两种真实登记顺序、冲突拒绝、有效订阅和权限隔离 | PV1、PV6 外部消费者组 |
| WP2 | DREG-004 至 006 运行与停机 | WP1 | coder | `crates/node/tests/`、`crates/node/src/harness_adapter/`、`crates/harness-runtime/src/harness_adapter/factory/tests/` | 撤权与在途竞态、活跃时连接 2→1 和 1→0、单后端关闭、另一驱动实收、重启去重与缓存对照 | PV1、PV2 |
| WP3 | DREG-007 至 011 回执和恢复 | WP1 | coder | `crates/control-store/src/` 的测试、`crates/node/src/receipt.rs`、`crates/node/src/backup.rs`、`crates/node/src/domain/ops.rs`、`crates/node/src/app/mod.rs` 的测试专用等候观测、`crates/node/src/ports/receipt.rs` 和 `crates/node/src/control_store.rs` 的测试及对应单测子模块，`crates/node/src/tests/m2_tests/`、`crates/node/tests/` 的去重、存储和恢复测试 | 每类实际落库与重开证据、双端等待、故障、原主体和历史副本恢复 | PV3 |
| WP4 | DREG-012 至 014 同版复核 | WP2、WP3 | coder | `testing/ci/`、`testing/guides/`、`crates/node/tests/`、已有工作台与客户端的回归测试、本变更计划与任务 | 外部调用方、重连、显式提交、并行检查、生产限制、实际差异及回退说明 | PV4 至 PV6 |
| WP5 | 同版独立验收及检视 | WP4 | dual_tester_next、dual_tech_next、dual_spec_next、主执行者 | `testing/runs/verify-independent-extension-lifecycles/`，轮次结束后主执行者修改 `openspec/changes/verify-independent-extension-lifecycles/plan.md`、`openspec/changes/verify-independent-extension-lifecycles/tasks.md` | 分平台逐例结果、两视角独立结论和问题复核 | PV1 至 PV6 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定登记和权限边界 | 无测试特性的生产装配、原内置接收者 |
| 2 | WP2、WP3 | 运行和事务分别取证 | 同节点、实收、等待、故障和历史样本 |
| 3 | WP4、WP5 | 同版提交及独立核验 | 消费者、并行复核、工程和三平台 |

## Project Verify

[用例](tests.md)全部必验。按用例限定的步骤和负例在三平台仓库根目录执行，记录实际命中名称、计数、退出码及证据。Windows 先在同一 PowerShell 会话设置 `CARGO_TARGET_DIR` 并加载 `testing/ci/windows-owner.ps1`。仅用合成数据、临时端口、受管程序和专属测试目录。缺平台、属主、终端确认等前提时逐项保留 not-run。原生证据、真实厂商和测试替身分列。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-extension --all-features --test dispatch`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test read_only_extensions --test embedded_lifecycle --test m5_remote_notifier_and_hpke -- --test-threads=1` | 两序、授权、失败重试、状态最小披露、在线受众、迟到结果和停机。完整执行 DREG-001 至 005 |
| PV2 | `cargo test --locked -p auriga-harness-runtime --lib`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test driver_conformance --test driver_isolation_and_concurrency --test harness_governance_d1_d11_e2e -- --test-threads=2` | DREG-005、006 逐实例核对实际输入、取消、配置与回收。独立工厂和原生进程分别取证。核对共享进程容量边界、回收与休眠的两组实收 |
| PV3 | `cargo test --locked -p auriga-control-store`、`cargo test --locked -p auriga-node --lib`、`cargo test --locked -p auriga-node --test mock_acp_harness --test storage_integration --test m2_lifecycle_external_backup --test read_only_extensions --test harness_governance_d1_d11_e2e -- --test-threads=1`，按 DREG-007 至 011 补隔离旧库及终端恢复 | 复用 PV2 同版相同条件下的驱动治理组或单独复跑，确认 `d8_idle_soft_warning_resubscribe_mid_turn_clear_and_zero_transcript_e2e` 和真实在途重叠断言。每一类回执均有真实落库和读回。双端等待、主体、事务回滚、修订与重启逐类断言。恢复不得混同普通重启 |
| PV4 | `cargo test --locked -p auriga-client --all-features`、`node testing/ci/client-consumers.mjs`、`cargo test --locked -p auriga-desktop --test m4_desktop_multinode_and_remote_mode -- --test-threads=1`，按 DREG-012 核对桌面、工作台和节点真实入口 | 同节点恢复、已应用游标、不自动重发、最小权限与显式提交。按实际入口或替身分别记录 |
| PV5 | `cargo test --locked -p auriga-platform --features test-support -- --test-threads=1`、`cargo test --locked -p auriga-workspace -p auriga-transcript-store`，按 DREG-013 补[工作空间](../archive/2026-12-14-harden-workspace-git/plan.md)及[存储适配](../archive/2026-12-14-simplify-node-storage-adapters/plan.md)适用组 | 双库边界、队列、展示缺口、只读历史、目录生命周期及故障补偿，跨平台与独占测试单列 |
| PV6 | `node testing/suites/verify-suite.mjs --change verify-independent-extension-lifecycles`、`npm run check:spec`、`cargo build --locked -p auriga-node --bin auri`、`node testing/ci/harness-consumers.mjs`、DREG-014 的外部扩展、节点消费者和分层检查、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | 生产无新入口、契约与锁文件一致、实际三平台编译与原生运行、双内核、供应链和独立证据齐备 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 dual_tech_next、dual_spec_next，R2 dual_pre_r2_tech、dual_pre_r2_spec | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 受信装配、撤权、事务与恢复、真实生命周期证据 | 结构检查及独立双视角审查通过，问题全部闭环 | passed | pre-code pre-a → pre-b。五项问题均由原提出者核实关闭，R2 双视角通过。 |
| 集成交付门禁 | dual_tech_next、dual_spec_next → dual_r2_tech、dual_r2_spec | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 双向隔离、最小事件、实际回执、失败及直接消费者 | 同版必验全部通过，独立验收与检视通过，问题全部闭环 | blocked | `b3d45ed5` 原轮回修与全新独立 R2 检视通过。S06 已关闭。Windows 11 项通过、1 项失败、2 项未完整执行，保留长路径、历史和实机等缺项。 |

## Main E2E

```yaml
mode: required
```

每次从未握手的本机连接执行，经过统一入口、会话执行体、受检注册表、静态接收任务和真实控制库。两种装配顺序均核对驱动 A 的活动回合和关闭，受管驱动 B 的实收及接收者甲乙重启后各自的投递。通过测试特性记录 `Queue::online` 在真实接收任务中的成功返回。不能用主动调用 `Outbox::online` 来查询在线状态，该调用会占用接收者的在线名额。原生窗口退出和安装另属第 8 批。

## Risks

无回调不等于拦截成功。须有对照接收者、已发生的业务事件、实际确认和重试证据。回执缺失不等于允许重发。只在隔离测试目录执行故障和历史恢复，未满足确认流程不得安装副本。

涉及性能复验时沿用[第 6 批](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)的取证口径。已定位的首次初始化开销不通过插件预热、延后授权或改变恢复流程处理。保持原指标，未通过项保留，其他独立工作继续。

## Handoff

结构验证与独立编码前门禁通过后开始实施。受测提交保留集成项未勾。独立测试者将逐例证据同时交两位审查者与主执行者。原轮问题由原提出者闭环，有效高危闭环后仅启动一次全新 R2。仅记录提交核对实际差异后复用结论，缺少必验项保持阻塞。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DREG-PRE-T01 | 编码前 R1 Tech/Sec `dual_tech_next` | major | pre-code pre-a | DREG-006 先前只在 ACP 切换订阅，未命中共享进程的容量淘汰和空闲期。 | pre-code pre-b | closed | 原提出者核对 DREG-006 容量 8 两侧及恢复时 S1、S2、S3 实际注销，线程回收与守护休眠分段取证。 |
| DREG-PRE-T02 | 编码前 R1 Tech/Sec `dual_tech_next` | major | pre-code pre-a | DREG-005 早期只在回合中断开两条连接之一。附件清理单测未覆盖最后一条连接退出时在途回合的连续性。 | pre-code pre-b | closed | 原提出者核对 DREG-005 两序在连接 1→0 并清理后放行，重连前核对唯一完成和两份已持久确认。 |
| DREG-PRE-S01 | 编码前 R1 Spec/QA `dual_spec_next` | major | pre-code pre-a | DREG-006 原生回执只有独立驱动切换订阅。共享守护空闲时间刷新或绑定顺序变化可能漏检。 | pre-code pre-b | closed | 原提出者核对共享守护两组配置一致、热绑定顺序、空闲两段原期限及默认与空参数两组实收。 |
| DREG-PRE-S02 | 编码前 R1 Spec/QA `dual_spec_next` | major | pre-code pre-a | DREG-003 只断言目录外拒绝，无法说明订阅者在允许目录内也没有写权。 | pre-code pre-b | closed | 原提出者核对同一操作仅订阅时内外零写，独立授权时范围内只写一次、范围外不变。 |
| DREG-PRE-S03 | 编码前 R1 Spec/QA `dual_spec_next` | minor | pre-code pre-a | DREG-007 原步骤没有证明静默期间同参改名在途重叠。PV3 未明确真实节点目标。 | pre-code pre-b | closed | 原提出者核对 D8 已进入 PV3，真实同键执行者和等待者重叠、一次派发与实时更新、两份确认及重启重放。 |
| DREG-T01 | 集成 R1 Tech/Sec dual_tech_next | blocker | 7685761d512255ff24201b87073db122f45637bc | 003。旧用例未给嵌入节点装日志器，空目录也可通过，无法证明本次运行的诊断无敏感标记。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_tech_next 复核。原空日志红测命中，两序真实三阶段各 1、标记 0，缺样和污染反例拒绝。 |
| DREG-T02 | 集成 R1 Tech/Sec dual_tech_next | major | 7685761d512255ff24201b87073db122f45637bc | 006。仅枚举存活进程，进程退出后仍留在宿主的登记可能到下一次唤醒或整机停机时才回收。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_tech_next 复核。独立 PV2、PV3 再查浏览后唤醒前的登记与资源，均清零且排空。残留反例拒绝。 |
| DREG-T03 | 集成 R1 Tech/Sec dual_tech_next | major | 7685761d512255ff24201b87073db122f45637bc | 004。原五秒判断含建会话、上两回合及一秒退避，回调提前或延后回收均可漏检。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_tech_next 复核。四组回收 5,001–5,013 毫秒，重入再过 1,008–1,023 毫秒。提前和延后反例拒绝。 |
| DREG-T04 | 集成 R1 Tech/Sec dual_tech_next | minor | 7685761d512255ff24201b87073db122f45637bc | 004、005、009。部分连接绕过查询号分配，重启后复用旧状态号，混淆故意占键反例和普通查询。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_tech_next 复核。三条原路径重号已复现并修正，四个目标的反例和双向占键均核实。 |
| DREG-S01 | 集成 R1 Spec/QA dual_spec_next | blocker | 7685761d512255ff24201b87073db122f45637bc | 003。没有可核实的节点诊断正例，递归检查零文件也能通过。与 T01 同源。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_spec_next 复核。两序启动、真实工作线程故障及停机日志均命中。缺失、伪样本及污染均被检出。 |
| DREG-S02 | 集成 R1 Spec/QA dual_spec_next | major | 7685761d512255ff24201b87073db122f45637bc | 007、009。重放后用重放前的在线副本检查修订和首次时间，最后一次停用重放误写或重放短暂复权可能漏检。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_spec_next 复核。两次各十键的实时授权、旧令牌及每键前后新副本均核实。末键变动和复权反例拒绝。 |
| DREG-S03 | 集成 R1 Spec/QA dual_spec_next | minor | 7685761d512255ff24201b87073db122f45637bc | 004。等待重试确认后才验总耗时，无法区分五秒接收和重试。与 T03 同源。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_spec_next 复核。按实际回收与同标识重入分别核实。四秒加退避及六秒回收反例拒绝。 |
| DREG-S04 | 集成 R1 Spec/QA dual_spec_next | major | 7685761d512255ff24201b87073db122f45637bc | 002、004。错误目标与枚举、审批已解决后原受众重试仅在工厂先登记时触发。真实角色反例只针对内置计数器。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_spec_next 复核。错误节点、对象、类别、枚举、两序角色及已解决审批的原受众均命中。清理另列 S06。 |
| DREG-S05 | 集成 R1 Spec/QA dual_spec_next | minor | 7685761d512255ff24201b87073db122f45637bc | 006。重唤醒前缺少该宿主的受管登记数对照。与 T02 同源。 | d502602f419bd157dad465f88fd573e2204f350d | closed | 原提出者 dual_spec_next 复核。两组两轮退出和登记均在原窗口内，浏览后到唤醒前保持零登记与零资源。 |
| DREG-S06 | 集成 R1 Spec/QA dual_spec_next | minor | d502602f419bd157dad465f88fd573e2204f350d | 002。调用备份时临时根仅存活到语句末，Windows 上只读连接尚未释放，删除失败被目录守卫忽略。两序各残留一个合成副本。 | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | closed | `tester-R1-retest1-samples.txt` 从 0 到 2 再到 4。原提出者 dual_spec_next 核实两序均先关闭再回收，三组 6 个目录逐一删除，5 个临时根退出后均空。见第二次复验。 |

## Verification Results

**编码前 R1**

在基线 `0245458b67750e1b71b57d43db471bf69c1cf053` 锁定六份文件。以下清单、结构日志均位于 `testing/runs/verify-independent-extension-lifecycles/`。首轮 `pre-a-objects.txt` SHA-256 为 `98EDB39761EACA1FF7174301B1CFC9C03BC5579887DA44D79D1D6BBFBDAFAD91`。单变更 14 项及全仓校验通过，见 `pre-a-suite.txt` 和 `pre-a-spec.txt`。两位审查者各自核实文件对象和原始日志，覆盖全部四个视角及 SC1 至 SC4、WP1 至 WP5。原轮结论均为 `blocked`。

- `dual_tech_next` 对照共享守护注册与淘汰、最后连接清理的实际条件提出 T01、T02。独立进程不会进入共享保留队列，仅断开部分连接也未覆盖最后连接归零。
- `dual_spec_next` 另核 34 个基线对象。S01 与 T01 同源，S02 要求独立验证目录范围与权限，S03 要求真实节点下证明同键并发。问题均涉及验收覆盖，未推断产品存在同类故障。修订依据见[设计](design.md)和[验收用例](tests.md)。

**编码前 R1 修订复核和 R2**

`pre-code pre-b` 清单 `pre-b-objects.txt` 的 SHA-256 为 `E4A43089572203B2A5886B12AEEE18868169B44DBAF1A6554B50F3E163FBD3E5`。六份文件一致，单变更 14 项和全仓校验通过，见 `pre-b-suite.txt` 与 `pre-b-spec.txt`。在同一基线下，`dual_tech_next` 原轮逐项核实 T01、T02，`dual_spec_next` 逐项核实 S01、S02、S03。均由原提出者确认关闭，增量复核通过，满足进入一次独立复审的条件。

两位全新 R2 审查者按同一快照核对修订影响的上下游及 [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 的 P0 风险。通过条件为原轮有效问题全部关闭、修订真实覆盖触发路径与失败对照、无新增有效高危或结构性问题。两人均核对六份规划对象、34 个基线对象及结构日志。

- Tech/Sec `dual_pre_r2_tech` 的结论为 `passed`。核对共享会话淘汰、不同空闲期间、最后连接归零和两端确认、实际权限裁决及同键通知的锁边界。无新增有效高危或需修订的局部遗漏。
- Spec/QA `dual_pre_r2_spec` 的结论为 `passed`。核实 DREG-003、005、006、007 的容量与时间边界、无人连接时的实际完成与去重、目录内外权限和等待者重叠断言均有对应入口。无新增有效高危。两段期限无法区分时须保留未执行项。
- 两位复审者核对的旧版轨迹来自清单和原轮问题记录，旧版用例未入 Git 对象库。复审后主执行者在本地运行目录补存原文，按清单复算。未作任何产品或实机通过推断。编码前放行，集成门禁另验。

原独立测试者 `dual_tester` 所在会话因系统中断无法继续，`dual_tester_next` 接手并独立核对同一提供者两种身份、回执恢复与实际装配条件。早期草稿只用于恢复上下文。`dual_tester_next` 在 `0245458b` 交接的 [14 项用例](tests.md) 对象为 `bb17402b7b4111ef3776cd1ab1359c04454a611f`，覆盖 SC1 至 SC4。按上述问题修订后用例对象为 `ab47157351af205612316d175ad3024ea60150e1`。正式用例、编码前审查和集成验收分别绑定本变更快照或干净提交，不继承原签字。

`testing/runs/backend-baseline/batch7-2eee308f.txt` 为提前清点的文件哈希和 Windows 开发结果。正式启动时逐项复核前批变动及实际入口，不作为受测版验收。

同目录 `batch7-3c2cd3c1-from-07721ed1.txt` 核对 23 个对象，14 个同主干，3 个与前版相同，另 6 个涉及运行库确认、会话裁决和两份驱动夹具。`cross-module-3c2cd3c1.txt` 从 Windows 开发全检按目标列出实际命中。扩展库单测为零，验收须查 `dispatch`、`read_only_extensions` 和真实节点的双注册路径。此前 `dispatch` 2 项、`read_only_extensions` 8 项、`storage_integration` 12 项、工作树 4 项、工作空间文件 6 项通过。

提前核对 `batch7-88c63069-compare.txt` 的 21 份对象。`batch7-07721ed1-compare.txt` 已逐一确认与第 5 批 `07721ed1` 文件对象一致。与 `2eee308f` 相比，14 份不变，另 7 份涉及独立工厂及其确认流程、节点适配器和端口、发言预检、两个驱动夹具。正式验证时同一提供者的两种注册顺序都须经过当前受检入口，分别记录建连、协商、实际发言及定向停用，重新核对工厂计数与受控参数，不从较早版本继承这些结论。

`testing/runs/backend-baseline/cross-module-64109ca8.txt` 核对第 6 批首次回修的开发全检，按程序与名称选出 283 项，含 15 项忽略。与 `b2b80bdb` 相比，对照的 16 个路径对象中仅 Node 源码、Node 测试和工程脚本三项有变。`dispatch`、`read_only_extensions`、`storage_integration` 分别 2、8、12 项通过，未覆盖本批新增用例，不能从独立运行的两份程序推导同节点权限隔离。

本批 `testing/runs/verify-independent-extension-lifecycles/pre-base.txt`（SHA-256 `442FA4747CD48636C789487F79FA96E8EF5CD35A57FD1DDADF3D35C0D4BEA804`）按 `b2b80bdb` 与 `0245458b` 核实 34 个工作区文件及 Git 对象。22 项未变，12 项涉及本机帧泵、通道结束时序、受影响的回归用例、测试支持、指南和资源脚本。两序断连均等旧通道结束再核认领，涉及停机时独立核对有限等待。该对照只说明基线差异。

### 开发验证与交接范围

基线 `47a981bb2b36f4945b5c0bd2a72c20927377a0b9` 是第 6 批补记。与本批方案提交 `66dee7ee` 之间仅验收记录变化。以下为 Windows 上的开发过程证据，不代替同版独立验收。日志目录为 `testing/runs/verify-independent-extension-lifecycles/`。按表中前缀查 `-codes.txt` 的命令、起止和退出码、各目标文本的实际命中。双夹具组另查 `-artifacts.txt` 的 Cargo 目标及隔离副本前后摘要。各组含重复用例，计数分列。

| 范围 | 受控观测与限制 | 开发证据前缀 |
| --- | --- | --- |
| DREG-001 | 同根锁冲突拒启时，原探针尚未取出，下次成功启动错误调用一次。把一次性取出移到本次启动的首个可失败步骤前，重跑为零。两种登记顺序均核对真实工厂、已接纳声明、实际接收任务与冲突拒绝。 | `wp1-001-red-a`、`wp1-001-green-a`、`wp1-001-order-a` |
| DREG-002、003 | 对照两名静态接收者的实际授权。分开核对已协商所有者、管理员、远程会话与提醒身份。事件投递与展示正文分离。独立目录写权由测试业务替身裁决，未接入实际命令或角色插件。 | `wp1-002-roles-a`、`wp1-002-events-b`、`wp1-consumers-a` |
| DREG-004、005 | 在途、积压、重试、撤权、停用和迟到结果均有仍获准的接收者作对照。两序在连接数归零、普通清理返回和通道结束后放行，重连前确认一次完成及两份确认。独立后端和别名不重复关闭，第二驱动继续实收，跨重启副作用去重另验。 | `wp2-004-active-a`、`wp2-005-life-b`、`wp2-005-crash-a`、`wp2-005-confirm-a` |
| DREG-006 | 受控 ACP 的 `session/resume` 和 `session/load` 各两组，均为两个进程、8 帧。共享 Codex 容量对照各 41 帧、11 次模型查询、3 次定向注销。无授权和有授权的线程分别在 4015、4017 毫秒回收，随后守护分别在 4999、5007 毫秒休眠。另核对分叉、切换、取消、登录环境与旧驱动。未实连厂商。 | `wp2-006-fork-a`、`wp2-006-final-a` |
| DREG-007、008 | 19 种普通操作采用合成业务结果、真实去重服务、转换端口和磁盘写线程。39 条持久记录，初次处理 38 次，两种临时查询未落库，重开重放零派发。另走真实节点 D8，在静默期间同键一名执行者和一名等待者，改名一次，应答两份，配置重放无新增帧。内存及磁盘核对 24 小时边界、128 与 512 两档容量、取消等待与异常副本。 | `wp3-007-disk-b`、`wp3-007-overlap-c`、`wp3-008-window-b`、`wp3-008-storage-a` |
| DREG-009、010 | 两种 SQLite 后端在旧修订、策略写后、计数、回执及提交五处验证回滚与重试。重启、淘汰后核对历史计数与防重。审批落库故障在内存与磁盘两端分别只有一次受控 Harness 回答和一次审计。回环连接五次授权及五次撤权结束，另测跨节点和删除后重放。 | `wp3-009-tx-b`、`wp3-009-ack-a`、`wp3-010-repair-a`、`wp3-010-loop-a`、`wp3-010-delete-b` |
| DREG-011 | v7、两种 v8、v9 分别直接启动和重启。原始封包经三种目标身份与合成确认共 12 组，另验失败回滚、拒绝和原件不变。实际 CLI 执行 verify、空输入、管道和非法参数拒绝。真实交互终端的三组人工确认恢复均为 `not-run`。 | `wp3-011-existing-a`、`wp3-011-existing-b`、`wp3-011-history-a`、`wp3-011-reject-b` |
| DREG-012 | 客户端 21 项及文档 1 项，桌面多节点 9 项，外部消费者 6 组。真实节点本机进程内和回环远端均在已受理、未派发时断开，命令各派发一次。已应用 4、已收到 5，重新握手后完整状态和第 5 帧均到达，自动重发、退订恢复、越权和跨节点继承均为零。双内核输入文件共 10 项，含两端的 WKBN-036、037 与本批对照。浏览器确认框替代选择器，工作台出口与受控子进程分别用同一组正文。后者 1 个进程 8 帧，含 6 次发言。 | `wp4-012-clients-a`、`wp4-012-compare-a`、`wp4-012-web-a` |
| DREG-013 | 平台 96 项通过，含目录控制 7、进程监护 7。独占交接、峰值和真实 Git 时限各另过 1 项。平台与工作空间全特性 136 项，工作空间与展示库 90 项。节点全特性四组分别 4、6、33、21 项，另 7 项忽略。命中 NSA-006、DAEM-004、TRNS-003。不同系统属主实测为 `not-run`。 | `wp4-013-store-a`、`wp4-013-node-a`、`wp4-013-owned-a`、`wp4-013-deadlines-a` |

**另列早于通道结束的重连。** `wp2-005-life-b` 中，若同一所有者提前重连并在上条连接清理前暂存新附件，旧清理可一并移除新暂存及文件。等到普通清理返回且旧通道结束后再重连，新文件仍在并可认领。前者是已有的并发窗口，与[既定验证条件](design.md)分列。未修改所有者或租约规则，后续若要覆盖并发接管，须先确定租约的归属与交接语义。

**差异和回退。** 登记、在线、单后端关闭和命令等待观测仅在测试路径。生产启动私有函数改为借用本次配置和持久化状态，保留原字段和调用次序。生产接收者、权限、驱动参数、数据库版本和工作台产品入口均不增加。回退按本批测试、探针及相应内部调用一并撤回，不回退其他批次，不操作已有数据库或重发未知结果。

### 工程核对

- PV1 至 PV3。按原命令的包、特性和线程数执行，夹具目标按 Cargo 报告隔离。单测和分发组 `dev-core-a` 的 dispatch 2、运行库 171、控制库 11、Node 294 项均通过。节点目标 `dev-pv1-a` 的只读扩展、嵌入生命周期及回环组分别 17、4、9 项通过。`dev-pv2-a` 的驱动切换 118 项通过及 4 项忽略，一致性 13、隔离 6、治理 10 项通过，治理另有 1 项忽略。`dev-pv3-a` 的存储 12、生命周期与备份 11、单线程治理 10 项通过，后两组各忽略 1 项。只读扩展沿用 PV1 同一份运行。两种线程数都命中 D8。
- PV4 至 PV6。按[驱动验收指南](../../../testing/guides/driver-conformance.md#同一提供者的驱动与只读订阅)执行独立消费者。`dev-consumers-a` 的驱动组通过，新增节点直接导入的预期错误码与实收不同。按实际语法区分直接导入和更深路径，`dev-consumers-b` 核对默认及运行时订阅示例、普通节点及测试引用程序均编译成功，17 个反例依次拒绝，E0432、E0433、E0599 分别 3、3、11 次。`dev-prod-a` 在独立空目录先构建普通 `auri`，再执行 `npm run build:rust`，均退出 0。普通节点依赖树不含桌面、Tauri 或工作区测试特性。原内置接收者仍为 `counter` 与 `completion-counter`。
- DREG-014。`dev-rules-a` 依赖、节点分层、驱动护栏共 44 项通过，含默认扩展、生产展示库和普通桌面三条限制。`dev-static-a` 协议 45 项通过，根及客户端 npm 审计均报告 0 项。`dev-format-a` 格式、脚本语法、规格与文档链接通过。`dev-web-a` 静态测试 14、单测 206、Chromium 和 WebKit 各 58 项通过。`wp4-013-a-cross-codes.txt` 的 Linux x86-64 与 macOS ARM64 各检查 11 个非桌面包的 78 个目标，均退出 0。两系统原生构建、运行和桌面检查仍为 `not-run`。
- 依赖及历史分开。`dev-supply-a` 离线通过，联网和 `dev-supply-b` 均遇到连接重置。`dev-supply-c` 仅为该进程选择 Git 协议第 0 版，保持 HTTPS 官方源及证书校验。在线 `cargo deny --all-features --locked check` 退出 0，抓取记录与 `08315c0b` 一致，公告、禁用项、许可证、来源均通过。1,631 份公告逐个核对 Git 对象。`dev-scan-a-files.txt` 对开发时 49 份文件脱敏检查，48 份未命中，`m2_tests/mod.rs` 一处命中。`dev-scan-b-comparison.txt` 将其与 `47a981bb` 的原始对象复核，原 2548 行与现 2580 行及上下各两行一致，位移 32 行且不在任何修改块内。保留该项告警与第 6 批 HINTG-Q04，不改扫描规则或历史。
- `dev-all-a` 在独立空构建目录执行 `npm run check:rust`，退出 0。`dev-all-a-pv6-rust.txt` 的 89 组报告共通过 2,138 次、失败 0 次、忽略 43 次，含不同目标与特性下的重复执行。`dev-all-a-runtime.txt` 核对两个原生夹具各有一个可执行文件。实际厂商 `not-run`，不以夹具替代。

### 独立集成验收

#### 集成 R1 首次独立验收

`dual_tester_next` 在干净提交 `7685761d512255ff24201b87073db122f45637bc` 执行，测试定义对象 `ab47157351af205612316d175ad3024ea60150e1`。Windows x64 10.0.26300、Rust 1.98.1 MSVC、Node 22.20.0。Windows 5 项通过、8 项缺部分必验条件、1 项失败，结论 `blocked`。下表只列 Windows。Linux 与 macOS 的 14 项原生执行各为 `not-run`。真实厂商、不同系统属主和本人终端确认未代签。

日志相对 `testing/runs/verify-independent-extension-lifecycles/`。独立 `tester-R1-summary.md` SHA-256 为 `93B63E86BA210EC971188BB5FAA6EBAE7D82284A964E8EE7C4BCF68EA71A6CCF`。主执行者锁定 46 份独立文件共 294,053 字节，`independent-r1-pack.tsv` 摘要为 `2F712B1C963FA2E13BAB81FA55FB5D4D9EC2F283CFE6DE78C44B7AA7EF4155F2`。下表省略 `tester-R1-` 前缀和 `.txt` 后缀。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DREG-001 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | passed | pv1-dispatch、pv1-node。拒启消耗本次一次性探针，没有带入后一节点。双序均实测工厂与声明登记、实际连接、冲突及 64 与 65 字符边界，原对象仍可用。 |
| DREG-002 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv1-node。完成事件分别增 0、0、1、0，失败和待批两序均实收。原有角色拒绝只针对内置接收者，错误目标和枚举等只有一个登记顺序主动发起。S04 待补。 |
| DREG-003 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv1-node、pv6-ext-consumers。事件仅含标识和类别，四表有样本，六项越权接口编译被拒。目录内外仅订阅均零写，另给目录内权限仅写一次。真实节点诊断可能零命中，T01、S01。 |
| DREG-004 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv1-node、pv1-dispatch、pv3-control。在途、积压、迟到确认与两序撤权、停用均有对照，存储退避从 1 秒至 60 秒。5 秒接收与退避未分开，原受众审批重试少一序，旧查询重号。T03、T04、S03、S04。 |
| DREG-005 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv1-node、pv2-node、observations。两序 2→1 和 1→0，重连前唯一完成和两份持久确认成立。重启未重复业务效果。旧异常退出组查询号重用，T04。 |
| DREG-006 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv2-runtime、pv2-node、pv3-node、pv3-l6、observations。两种 ACP 恢复及有无订阅各 2 进程 8 帧。共享容量两组各 41 帧、11 次模型查询和 3 次注销。休眠前未核实登记排空，T02、S05。 |
| DREG-007 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | passed | pv3-node、pv3-l6、pv2-node、pv3-control、pv3-receipts.tsv。19 类普通操作共 39 行，首次派发 38、重放派发 0。两种线程数各一次改名派发、一次更新、两份确认。扩展末组重放后账本归 009，SC3 未整体通过。 |
| DREG-008 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | passed | pv3-node、pv3-l6。两端各有一人执行、两人等待，取消一个等待者后另一位收到同一结果。核实异参、六类不可用结果、磁盘损坏、128 与 512 上限、24 小时及重开索引。 |
| DREG-009 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv3-control、pv1-node、pv3-l6。两种 SQLite 的五处回滚前变化行数各为 0、1、4、3、5。重试及发布去重有证。末组六键重放后未取新副本，另有旧查询跨重启重号，S02、T04。 |
| DREG-010 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | passed | pv3-node、pv1-node、pv3-l6。预检拦截零派发。故障后审批补写、答复、审计各一次。真实回环握手和撤权各五次，另核主体变化、提醒拒绝、删除与重开。 |
| DREG-011 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv1-node、pv3-l6、pv3-control。四种旧布局直接升级，12 组合成确认，CLI 校验与非交互拒绝。真实终端三种身份的本人确认未执行。 |
| DREG-012 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | passed | pv4-client、pv4-client-consumers、pv4-desktop-b、pv1-node、pv2-node、pv6-web。进程内及加密回环已应用 4、收到 5，未知结果派发一次，重连恢复两份授权订阅，无自动重发或跨节点继承。工作台交互为浏览器替身，另核同一输入的 ACP 八帧。 |
| DREG-013 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | failed | pv5-plat-handoffs、pv5-plat-peak、pv5-real-git-deadlines、pv5-node 至 pv5-node-c、pv5-long-path、pv5-238。短根四目标 64 过、7 忽略。长路径恢复失败，沿用 DAEM-005-R1-WIN-LONG 与 HINTG-Q03。不同系统属主未执行。 |
| DREG-014 | dual_tester_next | 7685761d512255ff24201b87073db122f45637bc | not-run | pv6-prod-node、pv6-prod-tree、pv6-build、pv6-protocol、pv6-rules、pv6-web、advisory、reuse。生产无头依赖符合约束。两系统原生、实际安装和独立问题闭环未齐，历史告警 HINTG-Q04 保留。 |

#### 首轮独立结果的适用范围

- `fixtures`、`observations`、`reuse` 核对十组夹具摘要、命中和复用范围。PV1 分发、嵌入、回环、只读各通过 2、4、9、17 项。PV2 运行库 171 项、四组节点共 147 项，另忽略 5 项。PV3 控制库 11、节点 294、四个集成目标 50 项通过，另忽略 2 项。PV4 的首个独立桌面构建目录中缺受管程序，`pv4-desktop` 四项定位失败，`pv4-prepare` 补齐同版程序后原命令 9 项通过。PV5 平台 96、平台与工作空间 136、工作空间与展示库 90、适配及分层 343 项通过，独占的交接、峰值和 Git 时限各一项通过。以上含重复用例。
- PV6 生产、全仓构建、分层 44 项、协议 45 项及双内核各 58 项通过。工作区外驱动八种组合、17 个扩展与节点负例符合预期。48 个非 OpenSpec 开发文件的对象和 SHA-256 与受测版一致，另核实锁文件、脚本和夹具。独立复算 `dev-all-a` 的 89 份 Rust 报告和 28 种 DREG 命中，未重复全仓命令。Linux、macOS 各 11 个非桌面包的 78 个目标只核交叉检查。联网及离线依赖检查各退出 0，公告库 `08315c0b`。增量 41 个提交无告警，全历史退出 1，20 处脱敏定位与上批一致。
- 两线程对照中线程回收为 4,024、4,027 毫秒，守护休眠为 5,002、4,998 毫秒。单线程为 4,028、4,029 和 4,999、5,006 毫秒。旧通道结束前的并发重连另见 `pv2-node`。新登记为 1，清理后元数据和文件均未保留。普通通道结束后再连则两者均在。
- DAEM-005 首轮和 B 组均就绪超时，两次实际根长未记录。短根 C 组实测 220 字节，通过。固定 237 字节单独通过，264、282 字节分别等 10,075、10,083 毫秒失败。独立工作进程分别在 67、63 毫秒于控制库阶段退出 101。238 字节另测主文件均创建，仅观察到控制库写前日志，展示库阶段 281 毫秒退出 101。此问题在第 8 批对应存储包修复后，由原独立角色按相同长度和原强杀恢复要求核实。未改变就绪时限。
- 按测试者建议不归档。无长期规格增量，SC1 至 SC4 及 14 项定义保留在活动变更，13 套长期用例和 376 个场景映射不变。

#### 集成 R1 首次独立检视

两位原审查者在同一干净版本核对 `47a981bb..7685761d` 的 50 份差异、直接消费者及测试者逐项证据。沿用 [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform]。通过要求为同版必验全部通过、独立验收和双视角检视通过、问题闭环。

- Tech/Sec `dual_tech_next` 结论 `blocked`。复算 48 个非 OpenSpec 输入、12 份复用证据和 8 个锁定输入。提出 T01 至 T04，另核实 S02、S04。原编码前规定的零连接在途完成与双确认已落实，休眠时的实际登记清除仍缺证。
- Spec/QA `dual_spec_next` 结论 `blocked`。核对 30 组程序文件前后摘要及 12 份复用证据。提出 S01 至 S05，另核实 T04。容量、目录写权和 D8 真实并发均有实证，末组六键与双序拒绝矩阵仍不完整。

两位均核实上述 Windows 逐例，沿用 HINTG-Q03、Q04。未将证据缺口判为产品已发生泄露或重放。原提出者复核回修和影响后，须进行一次全新独立 R2。

#### 集成 R1 回修范围

按[观察条件](design.md#首次集成复核后的观察条件)补 WP1 至 WP3 的测试。范围限 `crates/node/tests/` 的直接消费者、受控夹具和本变更产物。原测试者核对逐项步骤与缺失用例，计划与设计更新后交两位原审查者增量核实。PV1 复跑只读扩展、嵌入、回环和分发，PV2 复跑原生实收及共享守护，PV3 复跑存储与静默期对照。PV4 至 PV6 按提交差异复核未变入口与必要工程检查。历史告警、真人确认、真实厂商与三平台门禁分别保留。

#### 回修前的独立增量核对

受审快照 `pre-code 7685761d512255ff24201b87073db122f45637bc / r1fix1-pre-a`。6 个对象见 `r1fix1-pre-a-objects.txt`，SHA-256 `586E4C0F4A1D516FE08AF0995142571E9FB80471F98EB9CF728C489D98C824B9`。用例由 `dual_tester_next` 补充，Git 对象 `881731cbe4296ae63a4431361f97111d623adf15`。单变更 14 项和全仓检查通过，见同前缀 `suite`、`spec`。本次条件为可独立复现九项触发及误判，既定产品行为、原始时限和未完门禁均保留，沿用 [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform]。

Tech/Sec `dual_tech_next` 与 Spec/QA `dual_spec_next` 原轮增量核查均为 `passed`。核实日志三类正例与污染对照、两序角色和审批、两入口查询号、接收与退避分段、睡眠登记与排空、逐键独立副本与令牌均有可用入口。拒绝后原键改正只适用于未占键的未知枚举。允许实施 4.3，原轮问题仍待受测提交复核。

#### 集成 R1 回修的开发验证

基线 `7685761d512255ff24201b87073db122f45637bc`。下列文件位于 `testing/runs/verify-independent-extension-lifecycles/`。开发核对不代签原轮或独立复审。回退单元为此次 14 份节点测试文件与相应验收产物，未改变产品入口、授权、日志、时限、数据库或依赖。保留独立问题编号及复核历史。

- `r1fix1-input-objects.tsv` 在追加本节及更新任务前记录 18 个路径、对象和字节摘要，清单 SHA-256 为 `135705271B1FEF4BF3E337B1A5AFBBA64040BABD933BFFB2510C80FE9056CA98`。`r1fix1-a-scope.txt` 复算其余 1,794 个受跟踪文件，Git 对象均与基线相同。原轮 46 份独立证据的长度和摘要与已登记清单逐个一致。
- 在原实现上仅加入非空和唯一性检查的 `r1fix1-red-a` 退出 101。嵌入式节点没有真实宿主日志，三组重启路径重复了查询号。改用两序各自独立进程中的真实写入器并核实子用例完成。普通状态号由两个所有者入口共用进程级分配器，按节点和主体检查，另以 `grant` 和 `status-2` 双向占键，保留 `inspect`、`K`、`status-ok`、`grant-ok` 等有意冲突与重放。`r1fix1-id-a` 四项通过，含重复号反例。
- T01、S01、S04。`r1fix1-pv1-a` 中每序先确认五次正常接收，再在第六次入队触发受控失败。初始化、工作线程故障、排空停机的真实诊断各一条，敏感标记零命中。空、无关、纯测试输出、缺阶段、污染均被检出。逐序核对首帧、未协商、本机管理、已配对回环客户与提醒角色的拒绝，保留内置对照。每次拒绝均由所有者查新状态并在线备份，按只读副本核实策略、修订、授权世代及投递。双向错误节点、类别和枚举及原受众审批重试均命中。首次编译发现第二节点变量遗漏及内部库方法不可见，恢复节点并改用原有备份端口，见 `r1fix1-roles-a`、`r1fix1-roles-b`。
- T03、S03。容差 400 毫秒，分别从进入接收回调计至在途任务实际回收。工厂先登记为 4,314 毫秒仍挂起、5,013 回收、5,026 确认关闭，同标识 1,026 毫秒后重入。接收者先登记依次为 4,308、5,006、5,019 和 1,021 毫秒。主动重试的后段分别为 1,008 和 1,014 毫秒。另一事件、迟到确认、最大并发、精确到期及上限单独断言。四秒回收再退避一秒和六秒回收的反例均拒绝。
- T04、S02。第一组重放 `on / failed / K / cut`，停用后逐个重放同四键及 `reject / off`。每次响应与历史状态完全一致，每键前后各一次独立快照，首组 6 份回执、末组 8 份，两组每次均 2 行投递。逐次确认当前授权、旧令牌、原世代准入、对照者与接收计数。末键首次时间、修订、授权、投递及当前复权反例均检出，回执淘汰后的独立去重仍成立。见同组 `read-only-extensions` 及 `r1fix1-ledger-a`。
- T02、S05。原四秒线程和五秒守护窗口、各 650 毫秒容差不变。以原排空时点为零，PV2 对照组退出/登记清除为 5,022/5,022 毫秒，管理组为 5,017/5,017 毫秒。PV3 分别为 5,011/5,011 和 5,017/5,017 毫秒。原进程及新进程各自活跃时只登记一条，休眠后、浏览后唤醒前和最终停机均为零登记、零资源且已排空。分别保留登记或资源的反例均拒绝。
- `r1fix1-pv1-a` 只读扩展 20、嵌入生命周期 4、回环 10 项通过。`r1fix1-pv2-a` 驱动切换 119、一致性 13、隔离 6、治理 11 项通过，切换忽略 4，治理忽略 1。`r1fix1-pv3-a` 存储 12、生命周期与备份 11、只读扩展 20、单线程治理 11 项通过，备份与治理各忽略 1。两组治理均命中 D8。公共查询号反例在四份目标中重复执行，报告按目标列出。每组原生程序按 Cargo 报告选择并隔离，前后字节摘要一致。
- `r1fix1-core-a` 分发 2、运行库 171、控制库 11、节点 294、分层及护栏 44 项通过。14 例与全仓规格检查通过。`r1fix1-lint-a` 提示时长减法、断言、格式与导入问题，修正后 `r1fix1-lint-b` 退出 0。`r1fix1-pv6-a-cross-codes.txt` 的 Linux x64 和 macOS ARM64 各 11 个包、78 个目标交叉检查退出 0。均为 Windows 上的构建检查。
- PV4 至 PV6 的独立消费者、普通发行依赖、工作台双内核、备份旧样本、工程与依赖检查按上述文件核对复用 `7685761d` 原轮证据，受影响的回执、扩展和驱动消费者在本次另跑。保留 HINTG-Q03 长路径失败和 Q04 历史命中，真实终端、不同属主、真实厂商及其他平台原生缺项均未改判。
- `r1fix1-all-a` 复用该批全仓检查专用构建目录执行 `npm run check:rust`，退出 0。89 组报告共通过 2,144 次、失败 0 次、忽略 43 次，含重复执行。`r1fix1-all-a-pv6-rust.txt` 中名称含 `dreg_` 的成功项 44 次，含分布在四个目标的重复号反例。`r1fix1-all-a-runtime.txt` 的两个受管程序各一份，文件名与摘要分别和 `dev-all-a` 相同。

#### 集成 R1 第一次回修复验

原 tester `dual_tester_next` 在干净提交 `d502602f419bd157dad465f88fd573e2204f350d` 独立复验，门禁 `blocked`。Windows 10 项通过、2 项失败、2 项未完整执行。其他平台原生均 `not-run`。本轮日志前缀 `tester-R1-retest1-`。摘要 `summary.md` SHA-256 为 `FC164794736AF328C0B83160BB6082C166DF31A5A0FDEF4C2B25CDC4986E2EE8`。主执行者核对 17 份、154,319 字节，`independent-r1-retest1-pack.tsv` 摘要 `81D85768C3663A25293A08D16516195A2B0663607C974AD1A826B568043D3D91`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DREG-001 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv1-node、pv3-l6。两序真实登记及拒绝、失败启动不串用探针。 |
| DREG-002 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | failed | pv1-node、pv3-l6、samples。两序与内置对照的授权、首帧、协商、角色、旧键和错误目标断言成立。两次退出共残留四个临时根，见 S06。 |
| DREG-003 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv1-node、observations。每序五次正常接收及第六次故障。真实启动、工作线程和停机各一条，标记零项，空样本和污染对照均被检出。 |
| DREG-004 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv1-dispatch、pv1-node、pv3-l6。工厂先、接收者先分别于 5,001、5,009 毫秒回收，再过 1,010、1,008 毫秒重入。两序主动重试、撤权、停用及审批原受众均命中。 |
| DREG-005 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv1-node、pv2-node、pv3-l6。两入口普通查询无重号，重号与双向占键反例命中。两连接退至零、驱动停用、回执与效果独立去重。 |
| DREG-006 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv2-runtime、pv2-node、pv3-l6。每组原生实收一致。两线程时原进程退出与登记清除同在 5,008 或 4,998 毫秒，单线程为 5,001 或 5,008。浏览后唤醒前仍空。 |
| DREG-007 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv3-node、pv2-node、pv3-l6。19 类普通操作，39 行读回两次。两次 D8 各有一次执行、一次等待与一次派发。 |
| DREG-008 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv3-node、pv3-l6。内存与磁盘两端的等待取消、冲突、损坏、重开和容量时限均核实。 |
| DREG-009 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv1-node、pv3-control、pv3-l6。两次各十键，前后新副本、首次时间、状态、令牌、实际准入及对照计数一致。末键反例、回滚及淘汰后去重有效。 |
| DREG-010 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv3-node、pv1-node、pv3-l6。预检、未决外部效果、审批补写、回环主体变化与两节点隔离命中。 |
| DREG-011 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | not-run | pv1-node、pv3-l6、pv3-control。四种历史布局及 12 组合成确认、真实命令行拒绝成立。缺三种真人交互成功确认。 |
| DREG-012 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | passed | pv1-node、pv2-node、reuse。已应用 4、已收 5 后重连，仅派发一次。客户端和双内核旧证据适用。 |
| DREG-013 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | failed | reuse，原版 pv5-238、pv5-long-path。237 字节通过，238 展示库写前日志缺失，264、282 控制库失败，原时限超时。交第 8 批，各系统属主实测缺失。 |
| DREG-014 | dual_tester_next | d502602f419bd157dad465f88fd573e2204f350d | not-run | pv6-rules、pv6-suite、pv6-spec、reuse。工程检查见下，保留 Q04。缺异平台原生、实装和独立总门禁。 |

- PV1 及 PV3 的程序断言分别通过 2 + 34 和 11 + 294 + 54 次，后者忽略 2 次。清理不合格，两个检查均失败。PV2 为 171 + 149 次通过、5 次忽略。PV4 的适用检查通过，复用 `7685761d` 的客户端、工作台与桌面证据。PV5 保留原失败和缺失条件。
- PV6 独立分层通过 44 项，结构 14 例、规格 376/376 场景。复核首次实现 46 份独立记录、1,794 个不变对象及回修的 16 份非收尾输入。全仓 89 组、2,144 次通过、43 次忽略，DREG 44 次含 32 种名称。交叉检查各 78 个目标中 4 个重新检查。增量 42 个提交零告警，`r1fix1-post-a-gitleaks.txt` 全历史退出 1，13 个既有提交的 20 处定位不变。
- S06 的 `samples`、`cleanup` 显示独立目录数依次 0、2、2、4、4，最终 4 组 12 个文件均在确认释放后清理。主执行者按同一触发检查开发测试，仅处理本次四次命中的 8 组共 24 个合成文件，逐项核对父目录、时间、摘要和非重解析点，清理后为零，见 `r1fix1-post-a-temp.tsv`、`r1fix1-post-a-clean.txt`。两项未改的单测另留一个空的 Codex 目录树与一份合成控制库，见独立清理记录。留作范围外观察，不扩大本次回修。

原轮 Tech/Sec `dual_tech_next` 和 Spec/QA `dual_spec_next` 独立核实同版 14 份节点测试、4 份产物、直接消费者、PV1 至 PV6 及逐例证据，沿用 [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform]。按原触发与误判反例有效、必要回归通过、产品语义与边界不变及原问题闭环核对。T01 至 T04 和 S01 至 S05 分别由原提出者关闭。两人检视均为 `blocked`，S06 在同一 R1 解决并复核后再启动一次全新独立 R2。

#### DREG-S06 局部回修范围

[用例共用条件](tests.md)已有各例记录清理结果的要求。本次仅调整 [DREG-002 的未知扩展对照](../../../crates/node/tests/read_only_extensions/authorization.rs)的资源作用域。两序各自在独立临时根先核实未知扩展未写入，再关闭只读库并释放临时目录，逐次断言原路径已不存在。每个测试进程使用独立的空目录核对运行前后计数。PV1 复跑只读扩展及直接消费者，PV3 的同一只读目标、全特性构建与静态检查另列。原双向拒绝、当前策略及其他断言不变。只读复核其余程序、测试和后续门禁的适用性。此项不涉及产品设计、授权或清理其他主体的数据。

#### DREG-S06 开发复验

基线 `d502602f419bd157dad465f88fd573e2204f350d`。只读连接在目录守卫之前显式关闭。两条方向分别在副本检查后断言原目录不再存在。仅变动 `authorization.rs` 一个测试文件及计划、任务，见 `r1fix2-input-objects.tsv`，清单 SHA-256 `2322A1DF0EAD6C75E7B8E61B8B8294125111B93B626CE83A531CE454B50AF25C`。计划末段和开发勾选晚于这份清单。原产品与其他测试不变。

- `r1fix2-only-a` 因宏括号位置未能编译，不计命中。修正后 `r1fix2-only-b` 精确命中 1 项。默认特性 `r1fix2-pv1-a` 的只读扩展 20、嵌入生命周期 4、回环 10 项通过。全特性 `r1fix2-pv3-a` 的只读扩展 20 项通过。每次只读组各两条清理确认，三个独立空目录的 `clean.txt` 记录各测试程序退出时顶层条目及目标临时目录均为 0。两种构建的实际程序与哈希见对应 `artifacts.txt`。
- `r1fix2-lint-a` 通过。`r1fix2-pv6-a-cross-codes.txt` 两个目标各重新检查一项、复用 77 项，均退出 0。运行范围限本次变动，未重跑 `d502602f` 未受影响的全仓检查。功能、授权及验收判据不变。S06 与集成交付均待独立复核。

#### 集成 R1 第二次局部回修独立复验

原测试者 `dual_tester_next` 在干净提交 `b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c` 复验。Windows 同版 11 项通过、1 项失败、2 项未完整执行。见 `testing/runs/verify-independent-extension-lifecycles/tester-R1-retest2-summary.md`，SHA-256 `81603324A73FFF053C2DA0E9BC512AE928A3A2E1BFDE42054C3144E413C63D94`。`independent-r1-retest2-pack.tsv` 绑定 12 份共 35,002 字节，清单 SHA-256 `2CFEF49560D671E7CE6CE6AFA95E1FC0BD3ED5985167B11680EB4AFB9E919FC1`。下表同一目录省略 `tester-R1-retest2-` 和后缀。首版指 `7685761d`，上版指 `d502602f`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DREG-001 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | pv1-extensions、pv3-extensions-all。两序冲突拒绝、登记保留和启动失败探针一次消耗。 |
| DREG-002 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | exact、两只读组、pv1-loopback。双向拒绝后同名目标和内置目标正常。两序各四阶段完成数 0、0、1、0。清理计数见下。 |
| DREG-003 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 两只读组各序真实诊断三阶段各一条、标记零条，缺失与污染反例通过。回环角色重测，编译拒绝沿用首版。 |
| DREG-004 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 两只读组工厂先 5,015、接收者先 5,005 毫秒回收，重入再等 1,021 至 1,026 毫秒。主动重试、单类撤权、停用和原审批受众成立。分发沿用上版。 |
| DREG-005 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 两只读组、pv1-embedded、static。重启、重连、单路停用、重号与实收成立。沿用上版正常断开重连与旧连接尚未结束时的并发观察。 |
| DREG-006 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 沿用上版 pv2-runtime、pv2-node、pv3-l6。换名、参数、容量、原守护退出和登记清空、浏览与唤醒核对通过。 |
| DREG-007 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 沿用上版 pv3-node、pv2-node、pv3-l6。19 类共 39 行各两次，首次派发 38、重放 0。两种线程配置各一次 D8 执行及一次等待。扩展四类重测。 |
| DREG-008 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 沿用上版 pv3-node、pv3-l6。两端的等待取消、冲突、损坏、期限、容量和重开均适用。 |
| DREG-009 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | 两只读组首四键和末六键各核独立副本、授权、时间及实际准入，末键反例、淘汰和占键核实。两种库五处回滚沿用上版 pv3-control。 |
| DREG-010 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | pv1-loopback。握手及撤权告别各 5、同主体重放 2、异主体 1、提醒拒绝 2。预检、补写、未知效果和跨节点沿用上版。 |
| DREG-011 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | not-run | pv1-loopback。四种历史布局、12 组合成确认及失败回滚通过。沿用上版实际命令行拒绝结果，三项真人确认未执行。 |
| DREG-012 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | passed | pv1-loopback。两端按已应用 4、已收 5 恢复，派发 1、恢复订阅 2，退订、自动重发与跨节点继承 0。受管输入、桌面和双内核沿用。 |
| DREG-013 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | failed | 沿用首版 pv5-238、pv5-long-path。237 字节完整通过，238 展示库写前日志缺失，264 和 282 控制库失败且完整组超时。第 8 批复验，异属主未执行。 |
| DREG-014 | dual_tester_next | b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c | not-run | static、reuse。单变更 14 例与完整 376 个场景校验通过。保留 Q04、实装和三平台原生验收缺项。 |

- S06 的 `cleanup-audit`、`cleanup`、`artifacts` 分别核对真实进程、目录与选用程序。原触发精确 1、默认只读 20、全特性只读 20 项通过，每组两序各有一次路径已消失的内部断言和一对同名目录创建与删除记录，共 6 对。嵌入 4、回环 10 项通过。五个独立临时根在运行前、程序退出和执行器清理前均为空。
- `reuse` 复算 1,809 个未改对象及原 46 份和 17 份证据。PV1、PV3 的直接目标如上。PV2、PV4、PV5 保留未改范围与原限制。PV6 两个交叉目标各重查一项并复用 77 项，上版全仓 Rust 结果仅适用未改范围。`r1fix2-post-a` 从 `08422674` 增量 43 个提交无命中，全历史退出 1，13 个既有提交共 20 条定位，两行换序，按 Ordinal 排序后逐行相同。HINTG-Q04 仍开放。
- 原轮 Tech/Sec `dual_tech_next`、Spec/QA `dual_spec_next` 在同一提交独立复核 S06 的原触发、未知策略未写入、关闭与释放顺序、原双向拒绝、直接回归和证据适用性。两人均通过本次增量检视，由原提出者 `dual_spec_next` 关闭 S06。T01 至 T04 和 S01 至 S05 保持上版原角色关闭结论。原轮存在有效高危，进入一次全新 R2。

#### 集成 R2 独立复审

R1 `7685761d` → R1 回修 `d502602f` → R1 第二次回修及 R2 `b3d45ed5686dc93b3eccd85632eaf2a78e2fa24c`。独立 Tech/Sec `dual_r2_tech` 和 Spec/QA `dual_r2_spec` 未继承原对话与签字。两者均绑定 [Lens-Harness] [Lens-Security] [Lens-Platform] [Lens-Contract]，覆盖 T01 至 T04、S01 至 S06 修复影响的上下游及各领域 P0。要求原触发与误判反例可信、实际断言和行为相符、直接消费者复验、原证适用范围明确、生产边界不变且无新增有效高危或结构性问题。

- 两者各自复算三份清单，75 份独立证据无重名，共 483,374 字节，长度和 SHA-256 均匹配。复核首版到本版仅 14 份节点测试和 4 份变更产物有改动，第二次回修仅一项测试与两份记录。保留首版桌面缺夹具的失败和补建结果。
- Tech/Sec 核实两序真实轮转日志三阶段、五次正常与第六次失败、敏感标记零项，双向错目标与回环权限、重复键、同名隔离、回执及原守护退出和登记同时清空。Spec/QA 核实空证据与污染反例、真实拒绝与成功对照、两序回调耗时与后续退避分开、浏览后唤醒前仍空、4+6 键的旧令牌及即时准入、回滚和重放不再派发。两者均核 S06 六对逐名删除和五个空根，无新增问题，本次修复检视均为 `passed`。
- 同版集成交付仍为 `blocked`。DREG-011、014 未完整执行，013 失败。Linux 和 macOS 各 14 项原生均为 `not-run`。保留 DAEM-005-R1-WIN-LONG / HINTG-Q03 由第 8 批交原提出者复验。保留 HINTG-Q04、不同属主、三项真人确认、实机厂商及实际安装缺口，HAPI-011、TRNS-038、TSREF-006 无新增签字。WP5 不勾选，不归档。

### 第 8 批对照复核（2026-12-16）

原独立测试者 `dual_tester_next` 只读核实 [NPKG-005](../package-windows-node-desktop/tests.md) 的后续提交 `e7c99551ef71fbd196a7b88895e46b3f12047963`，见本变更运行目录的 `tester-next-batch8-e7c9-{summary.md,checks.txt}` 及第 8 批 `tester-R1c-{chain-debug,debug-store,debug-distinct,node-roots,q01-direct}.txt`。本批原受测版、R2 及 DREG-011、014 缺项不变。

DREG-013 仍为 failed。全特性 Debug 原链在 237、238 字节纯英文根均于 583 毫秒就绪并完成强杀恢复。264、282 字节在 333、325 毫秒以 101 退出，尚未就绪。两库各十根、分开工作区后的五根恢复及普通节点十根实收通过。267 为工作目录的后续对照。单独工作程序记录来自静态 Release，未当作 Debug。自动审查以可能涉及网络安全风险中断四根同版 Debug 单独诊断，额外诊断 not-run。与 DAEM-005-R1-WIN-LONG、HINTG-Q03 和 NPKG-Q01 继续联查。

### Linux 客体并行回归补证（2026-12-16）

原独立测试者 `dual_tester_next` 在干净提交 `e641738c69c4dc7df8decc5550f5d5a023ca8d72` 增量复核，未重签原轮门禁。证据在本变更运行目录 `tester-linux-addendum-8f24-e641-summary.md`（SHA-256 `E39CE0FDFA2B52F12F766A52884D004734E268D16A20D057DD036BEDD9FE284B`）、`tester-linux-pv5-e641-summary.md`（SHA-256 `CCCECB932D5A1204C3B6A0A4A8ADAB8953FE85F6547D0E5AE702FE4AC100ECB2`）及各自的 `checks.txt`。以下用例在第 8 批的 Linux x64 内存客体中执行，未使用真实账号、厂商、外部服务或持久配置。

- `8f24bc94` 至受审提交只有第 8 批计划变动。默认特性只读扩展 18 条连续结果，另 2 条按原程序和名单精确补核，共 20 过。全特性通知器 10 条及 5 条精确补核，共 15 过，外部客户端 2 忽略。四种历史布局与三种身份为合成终端，不能证明真人授权。两个不同普通系统用户的目录与暂存对照见[第 6 批补证](../verify-driver-integration-boundaries/plan.md#linux-合成客体)。
- DREG-013 另核本次提交的 `r2-linux-pv5-*`。复算 23 份输入、两组 Cargo 报告、14 件留存程序及四个客体构造脚本。原构建报告成功，首份程序清单因正常的同输出目录硬链接中止，按两个路径的同一文件身份和摘要补全。展示库构建清单保留的模板是 `ram9`，运行实际用 `ram13` 或 `ram14`，按 `r2-linux-pv5-builder-usage.txt` 分列。前者另支持节点命令行与 WGIT 客户端，后者调整了两库的只读源码和路径映射。
- 节点全特性四组依次为工作树隔离 4、工作区文件 6、无头会话 32、展示回归 21 过，另 7 忽略。命中 NSA-006、DAEM-004。WGIT-005 七组客户端帧实收一致。工作空间与展示库首次 85 过、2 失败、1 忽略，命中 TRNS-003。两组共 148 过、2 失败、8 忽略。工作空间默认 5 秒、30 秒截止另过 1 项。嵌套测试中断了两处逐名结果行，分别以同摘要程序、唯一入选名和汇总核实各 1 过、过滤 21 和 12，不重复计数。
- TRNS-019 首次读取源码目录失败，补入只读源码后同程序按原名重跑 1 过、2 过滤。按实际断言核模式 7、早期版本升级与高版本拒绝。TRNS-018 首次及补源码后均在 `anti_bloat_foundation.rs` 第 1825 行退出 101。交叉编译写入的 Windows 路径在 Linux 无法连续取两级上级。选库首次因有两版 `sha2` 中断，按工作区版本 0.10.9 和原十个库，将同一测试源按客体绝对编译期路径另编，精确重跑 1 过、9 过滤。仅作定位，原 Cargo 程序失败保留。

本轮原生 Linux、macOS 仍缺，DREG-013 保持 `failed`。Windows 长路径、DREG-011 与 014 的真人及其余未执行项保留，5.1 未勾选，集成交付仍为 `blocked`。
