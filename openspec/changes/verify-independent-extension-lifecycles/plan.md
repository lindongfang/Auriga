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
| 集成交付门禁 | dual_tech_next、dual_spec_next | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 双向隔离、最小事件、实际回执、失败及直接消费者 | 同版必验全部通过，独立验收与检视通过，问题全部闭环 | pending | 待开发提交 |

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

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
