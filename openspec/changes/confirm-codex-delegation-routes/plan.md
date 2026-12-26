# Plan

## Execution Model

主执行者兼 coder 负责实现和记录，`routes_tester` 独立编制用例并验收，`routes_tech`、`routes_spec` 分别独立审查技术安全、规格验收。按[变更流程](../../config.yaml)实施。在 `codex/backend-refactor-20261215` 按批次提交。起点 `c7caae438ec822607ef163d63ab18712916167e4`，与 `fd86034a` 仅差第 1 批验收记录。上批门禁保持 blocked，冻结的 `verify-transcript-real-environment` 不变。

Windows x86_64 MSVC，Rust/Cargo 1.98.1，Node 22.20.0，npm 10.9.3。`testing/runs/backend-baseline/batch2-before.txt` 的分流器 3、Codex 运行库 29、ACP-036、ACP-046 和子线程诊断各 1 通过。`batch2-legacy.txt` 的完整旧配置及回调在工作区外默认及关闭默认特性时均编译成功。对照缺少两棵业务树的混合委派，WP1 先补。并行复核的工作区外 [Node 示例](../../../crates/node/examples/embedded.rs) 在关闭默认特性且不带 `test-support` 时启动、握手、查询、停机重启通过，访问内部应用、控制库、信任闸门及测试入口的 4 项编译反例均被拒绝。见 `testing/runs/backend-baseline/standalone-node-*.txt`，仅为节点接口验证。

## Parallel Assessment

WP1 先在旧实现复现。WP2 与 WP3 同属一次切换，按接口依赖先后完成，期间只用受控程序。WP4 汇合受测差异。WP5 独立验收及检视并行，只读同一干净提交。原生测试使用本工作树专属 `target`，隔离副本单设构建目录。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC2 跨树红测及原生对照 | 编码前门禁通过 | coder | `crates/node/tests/mock_codex_app_server.rs`、`crates/node/tests/codex_app_server_interop.rs` 和 `crates/node/tests/codex_app_server_interop/` | 同进程 A、B 的委派、首次交互、两路查询和原始收发记录 | PV3、PV4 |
| WP2 | SC1、SC3、SC4 协议层一次判定 | WP1 | coder | `crates/harness-protocol/src/lib.rs`、`crates/harness-protocol/src/engines/codex_app_server/`、`crates/harness-protocol/tests/codex_app_server_mux.rs` 及其子目录 | 确认结果、绑定匹配、创建及恢复、生命周期与旧接口测试 | PV1、PV4 |
| WP3 | SC2、SC3 运行库双消费者切换 | WP2 | coder | `crates/harness-runtime/src/harness_adapter/drivers/codex/`、`crates/harness-runtime/src/harness_adapter/drivers/reverse_receipt_tests.rs` | 观察与消费统一，重用发布信号和回执，删除重复认领 | PV2、PV3 |
| WP4 | SC1 至 SC4 联调及旧消费者 | WP2、WP3 | coder | WP1 测试范围、`testing/ci/harness-consumers.mjs`、`testing/guides/driver-conformance.md`、本变更目录 | 多次委派、无效来源、恢复与取消、外部编译和复现说明 | PV1 至 PV5 |
| WP5 | 受测提交交付门禁 | WP4 | routes_tester、routes_tech、routes_spec、主执行者 | `testing/runs/confirm-codex-delegation-routes/`，轮次结束由主执行者维护本计划、任务 | 逐例证据、独立结论、问题闭环与保留风险 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先锁定触发条件及正常对照 | 旧实现 A 误发 Y，CMUX-004 同期通过，正常加载与进程回收有据 |
| 2 | WP2、WP3 | 协议与两个消费点原子交付，根同步登记先于任何子交互 | 重跑同输入和双入口，复核延迟、重入、拒绝及清理 |
| 3 | WP4、WP5 | 锁定受测版本后独立验收 | 按原有契约和真实输入核验，回退时一起撤回接口、消费和测试，保留第 1 批保护 |

## Project Verify

根目录运行，CDRT-001 至 CDRT-009 全部必验，实际过滤与逐项预期见[用例](tests.md)。按 [README](../../../README.md#快速开始)准备依赖，Windows 同进程载入 `testing/ci/windows-owner.ps1`，Linux 按 CI 使用虚拟显示。检查逐项非零命中，确认终态和释放，失败及未运行分别记录。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test --locked -p auriga-harness-protocol --lib codex_app_server::mux::tests`、`cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux`，另以 `-- CMUX-004` 过滤 | CDRT-001 至 003。两种入口、全拒和无路由、来源、原文和确认顺序、错误回滚、重绑、慢消费及交互隔离 |
| PV2 | `cargo test --locked -p auriga-harness-runtime --lib ::drivers::codex::`，另以 `--lib reverse_receipt` 过滤 | CDRT-004。登记和异步转换一致，首次发布、撤销、关闭和超时有界，原始接收者不再参与判断 |
| PV3 | `cargo test --locked -p auriga-node --test mock_codex_app_server --test codex_app_server_interop --test elicitation_barrier_e2e -- routed_ acp_035_ acp_036_ acp_046_codex_ acp_052_ issue_426_ codex_subagent_diagnostic --test-threads=1`，另跑 `cargo test --locked -p auriga-node --lib sess_011_` | CDRT-004 至 007。双树、子查询、审批、提问、嵌套与多次委派、退订恢复、定向取消与换代。修复前后从同一入口取证 |
| PV4 | 按 CDRT-008 执行 `driver_conformance`、`issue461_codex_risk_errors`、`d4_d5_d7_` 和两包 `--lib redact`，同目录构建两种测试驱动 | CDRT-008。逐帧、进程、环境及恢复与缓存对照，合成内容保真且失败输出安全 |
| PV5 | `node testing/ci/harness-consumers.mjs`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`、`node testing/suites/verify-suite.mjs --change confirm-codex-delegation-routes`、`npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web`、`cargo deny --all-features --locked check` | CDRT-009。独立旧、新入口编译与公开边界、跨语言协议、依赖方向、三平台原生产品检查、Chromium 和 WebKit、供应链均有实际结果 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | R1 routes_tech、routes_spec，R2 routes_pre_r2_tech、routes_pre_r2_spec | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 归属、回调与等待、旧入口和对照有效性 | 两项结构校验通过，独立审查通过，编码前问题已关闭 | passed | `c7caae43` 上 R1 -> R2。pre-code CDRT-v1 技术安全 blocked，规格验收 passed。CDRT-v2 两项结构校验通过，原两人复核 passed。全新独立 R2 核对修复上下游及四标签 P0 均 passed，无新增问题。见 `testing/runs/confirm-codex-delegation-routes/` 下两版 `snapshot`、`pre`、`spec` 记录 |
| 集成交付门禁 | R1 routes_tech、routes_spec，R2 routes_integration_r2_tech、routes_integration_r2_spec | [Lens-Harness] [Lens-Security] [Lens-Contract] [Lens-Platform] 锁、绑定、跨树负例、时序、缓存和释放 | 必验项全部通过，独立验收与审查均通过，问题已关闭 | blocked | R1 `722512c2` 独立验收与两视角检视均 blocked。经 `030af6db`、`65ea8575` 原轮复核，问题均关闭。R1 -> R2 技术安全 passed，规格验收因 CR-S05 blocked，经 `74b4adde` 同轮复核两位均 passed。仍缺 Linux、macOS 原生必验 |

## Main E2E

```yaml
mode: required
```

进程内协议客户端与真实 Node 两个根会话，经共享守护、真实运行库和协议分流器连接受管测试程序。临时数据、登录环境和工作目录只用合成输入。先收齐审批和提问、委派、诊断和终态再核对各树；异常及超时也须释放句柄、关闭宿主并核对进程。

## Risks

只测分流器可能漏掉运行库认领，查当前路由表可能把迟到结果交给新绑定。核对协议结果、发布信号与客户端实际观察三层。同一业务键允许多帧更新，校验唯一委派键、对应父级及终态次数。无 Linux、macOS 原生环境时保留 not-run，交叉检查不替代原生结果。真实厂商专项独立记载，不使用真实账号或付费模型。

## Handoff

按[提案](proposal.md)、[设计](design.md)、[用例](tests.md)和[任务](tasks.md)交接。主执行者先做结构检查，交独立审查。实施后提交产品、消费者、测试和开发勾选，记录 `git rev-parse HEAD` 及干净状态。tester 逐例摘要同时交两位审查者与主执行者，原提出者确认关闭后按规则触发一次独立 R2。未完成验收时保留门禁及本批范围。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CR-T01 | R1 routes_tech | major | pre-code CDRT-v1 | 原生线程号首尾空白不一致时，运行库可能找不到协议已确认的发布信号或丢弃事件 | pre-code CDRT-v2 | closed | 设计统一线程查找键，独立 tester 补充 CDRT-004、005 的混合空白、原文及旧回合对照。原提出者 routes_tech 确认关闭，routes_spec 复核通过，R2 两视角通过 |
| CDRT-IT01 | R1 routes_tester | major | 722512c2 | 仅有带空白的状态键且无独立完成帧时遗漏 X 的委派完成与子终态 | 030af6db | closed | `tester-agents-states.txt` 去掉两处独立 X 终态，其余条件相同，规范键通过，空白键失败 |
| CR-S01 | R1 routes_spec | major | 722512c2 | 与 CDRT-IT01 同因，规范键精确查原表漏判 | 030af6db | closed | `spec-r1-states-win.txt` 同版对照，须保留两种键与独立完成帧缺席的用例 |
| CR-T02 | R1 routes_tech | major | 722512c2 | 同一状态遗漏也可能影响子交互清理 | 030af6db | closed | `tech-r1-exact-722512c2.txt` 嵌套和混合对照。处理多个原键对应同一线程的冲突 |
| CR-T03 | R1 routes_tech | major | 722512c2 | 未知反向请求仅借用线程号，JSON 转义使探针解码失败，合法诊断遗漏 | 030af6db | closed | 同一记录中两组带制表符的 Y 诊断计数为 0，普通组通过 |
| CR-S02 | R1 routes_spec | major | 722512c2 | 测试用默认断言消息回显敏感标记和旧回合样本文字 | 030af6db | closed | `spec-r1-wire-probe.txt` 故障对照命中，须用固定错误类别并核实失败输出 |
| CR-S03 | R1 routes_spec | blocker | 722512c2 | 只比较部分字段且丢弃原始字节，未检出额外输入、错误目录、复用编号、额外答案和等价转义 | 030af6db | closed | `spec-r1-wire-win.txt` 和 `spec-r1-wire-probe.txt`。须把完整比较和故障对照纳入仓库 |
| CR-T04 | R1 routes_tech | major | 030af6db | 结构体解码器也接受位置数组，首个字符串可能误作已绑定线程号，向无关树发诊断 | 65ea8575 | closed | `tech-r1-shape-030af6db.txt` 转义数组多一条诊断。原提出者复跑 `tech-r1-shape-65ea8575.txt` 的九组对照通过，进程归零 |
| CR-S04 | R1 routes_spec | major | 030af6db | 与 CR-T04 同因，未知请求缺少显式来源仍定位到 B | 65ea8575 | closed | 原提出者核实两入口、原号拒绝、合法转义、七项差异与独立复验，确认关闭 |
| CR-S05 | R2 routes_integration_r2_spec | blocker | 65ea8575 | CDRT-002 的对端在记录前裁剪整行，前置制表符和非法空白未被检出，影响 CDRT-008 的原文判断 | 74b4adde | closed | 原提出者在实际夹具重放两组正常、七组变异，核对独立 tester 的十二组采集和入库比较器，恢复采信两例证据 |

## Verification Results

### 开发对照

以下是主执行者在 Windows 上的实测，日志在 `testing/runs/confirm-codex-delegation-routes/`。独立验收另记。

- WP1 旧实现的分流器已能拒绝其他树持有的线程，但运行库按未经筛选的原列表再次登记并发布。`red-first.txt`、`red.txt` 及 `red-scope.txt` 记录只改测试时的失败。将最终四份 Node 测试文件覆盖到 `7ceb9481` 的独立源码副本，以独立目标目录重跑 `routed_mixed`，`red-final-fixture.txt` 的审批优先和提问优先均在 A 误发 B 的委派处失败，每组多一条委派和一条查询结果。同期 `control-cmux004.txt` 单例通过。
- WP2 将发起者、接收者与所属绑定放在一次路由锁内判断。锁外先观察、再向该槽的唯一队列投递。原生入口与新入口共用创建和恢复守卫，旧配置字面量保持可用。`pv1-unit.txt` 8 项、`pv1-mux.txt` 7 项通过，另单跑 CMUX-004 命中 1 项。覆盖来源不符、全拒、重入、慢消费、跨连接、同名重绑及挂起交互回收。
- WP3 创建与恢复的每次尝试独立持有根、发布状态和上行通道。同步登记和异步转换只用确认名单。原始接收者在历史预览中只作展示。按 CR-T01 修正四路回执测试中 Codex 的空白对照，已确认键的两种写法各跑六种发布及撤销路径，未登记和纯空白仍拒绝，ACP 原拒绝断言保留。伪造外层的负例移到协议判定处。`pv2-codex.txt` 30 项、`pv2-receipt.txt` 5 项通过，过滤有重叠。
- WP3、WP4 的 `green-first.txt`、`pv3-trees.txt`、`pv3-sess.txt` 分别对照首次修复及最终用例。最终 10、2、1 项通过。四组混合样本中 A 的越界委派和查询结果均为零。每组两棵树共用并回收一个进程，实收 14 帧，握手 1 次，查询模型、创建、回合及退订各 2 次，回复 4 次，方法顺序与输入一致。嵌套组有 3 个委派键、2 个不同子终态和 3 个未绑定请求答复。驱动端口组核对空闲委派、4 个回合、1 次定向中断、退订后迟到请求及 1 次同名恢复。
- `pv4-samples.txt` 13 项、`pv4-faults.txt` 1 加 1 项、`pv4-redact.txt` 27 加 4 项通过。`consumers-1.txt` 六组工作区外编译和依赖树通过，两种协议配置分别拒绝外部构造、修改和序列化。`pv5-rules.txt` 三项静态门禁 14、7、18 项通过。无新增产品依赖、锁文件或客户端协议变更。
- `pv5-build-rust.txt` 构建通过。`pv5-check-web.txt` 辅助 14、单元 206、Chromium 和 WebKit 各 57 项通过。`pv5-deny-online.txt` 在线公告、依赖禁用、许可和来源检查通过，`deny-db.txt` 记录公告库 `65a1036c9f9dd0462391d097dc7c0933d33e7e65`。`cross-*.txt` 三个驱动包对 Linux x86_64 和 macOS arm64 的全目标全特性交叉检查通过。缺少两个原生执行环境，原生测试均为 not-run。真实厂商专项未使用账号或付费模型。

- `pv5-check-rust.txt` 全工作区格式、Clippy、测试和文档检查退出 0。标准报告累计通过 1772 次、忽略 40 次，包含两次运行的库测试。另有 ACP 14、Codex 分流器 7、传输 7 个自定义用例通过。六个新增 `routed_` 端到端用例均命中。`pv5-source-hashes.txt` 列出本次受测的 16 个产品、验证及指南文件，均在工程检查开始前完成。开发勾选后 `suite-dev.txt` 和 `spec-dev.txt` 两项结构检查通过。

回退时一并撤回协议新增入口、运行库消费、受控测试及工作区外消费者变动，保留前批脱敏。旧版本具有上述跨树误发风险，不应以旧版本作为修复后的交付物。

### 独立验收

R1 受测 `722512c2635421d7c6e70c29877b9918a4162cb8`，以下为 `routes_tester` 在 Windows 的逐例结果。见 `tester-R1.md` 和 `tester-win-*`，沙箱资源受限的首跑未计为通过。同轮审查新增反例单列，不以原样本通过放行。Linux、macOS 各 9 例原生验收及真实厂商专项均 not-run。用例由 tester 确认主归属 `acp-driver`，交叉核查 SESS-011，现有长期映射不变。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CDRT-001 | routes_tester | 722512c2 | passed | 分流单测 8 项，拒绝、顺序、原文和无路由 |
| CDRT-002 | routes_tester | 722512c2 | passed | 自定义 7 项及 CMUX-004 单跑，两类入口、14 帧、相邻交互和回滚 |
| CDRT-003 | routes_tester | 722512c2 | passed | 重入、跨连接、队列边界、两类交互和 5 种关闭 |
| CDRT-004 | routes_tester | 722512c2 | failed | 运行库 30 项与回执 5 项命中，额外状态表实验触发 CDRT-IT01 |
| CDRT-005 | routes_tester | 722512c2 | passed | 原定四组越界为零，另在受管对端做原始字节对照 4 项。Tech 追加的转义键反例失败，见 CR-T03。入库断言欠缺见 CR-S02、CR-S03 |
| CDRT-006 | routes_tester | 722512c2 | failed | 嵌套、未绑定拒绝和 SESS-011 原样本通过，额外状态表对照失败 |
| CDRT-007 | routes_tester | 722512c2 | passed | 目标取消、释放和同名恢复，4 回合 5 回复，健康路由继续。须补强入库比较 |
| CDRT-008 | routes_tester | 722512c2 | passed | 样本 13、错误 2、脱敏 31 项，独立原始字节检查通过。CR-S02、CR-S03 仍阻断 |
| CDRT-009 | routes_tester | 722512c2 | not-run | 工作区外 6 组、反例两轮各 3 项、三组静态检查和结构检查通过。核实同版 Windows 全量证据，缺两平台原生执行 |

### R1 修复对照

主执行者依据 tester 补充的验收条件和两位审查者的反例修复。`r1-red-current.txt` 在旧生产代码运行修订后用例，线程探针 1 项失败，嵌套和混合组 2 项通过、3 项失败。主执行者早期 `agent-states-red.txt` 只去掉一处独立完成帧。以 tester 与两位审查者排除两处完成帧的对照为准。Tech 早先过滤过宽的实验不采信，独立实验进程均已退出。

- 同一探针解码未知通知与未知反向请求的线程号，后者再按规范键定位。运行库只补查已确认且缺少精确状态的子线程。原键不变，别名冲突不推断完成。`r1-green-core.txt` 协议与运行库 2 加 1 项、原触发场景 5 项通过。
- `r1-mux-strengthened.txt` 7 项通过，核对新旧接口完整参数和原始答复。`r1-wire-first.txt` 8 组受管样本通过。新增两组只靠状态表送达终态，保留重复终态组。按连接核对工作目录、线程、回合、请求编号、握手、原始输入和回复。两组提问各拒绝 7 种单点变异，另拒绝错误恢复目标。
- `r1-failure-diagnostics-final.txt` 在隔离副本分别注入敏感标记、旧根正文和等价答案转义，默认测试运行器均退出 101，三类固定错误命中，原文和本机路径命中 0，进程全部回收，临时项归零。首轮同时注入两种故障时先命中报文检查，排除该轮。
- `r1-clippy-3.txt`、`r1-build.txt` 通过。`r1-full-affected.txt` 两包全特性单测 69、118 项，Node 12 加 2 项通过。`r1-remaining.txt` 默认特性受控样本与三项静态检查 13、14、7、18 项，故障与双树 9 加 1 项及 SESS-011 通过。`r1-cross-*.txt` 两目标三包全特性交叉检查通过。`r1-fix-hashes.txt` 记录相对规划提交的 19 项产品、验证和指南哈希。未改动客户端契约、前端、依赖、构建配置及工作区外消费者，原完整工程结果对照 `722512c2`，复用范围交独立角色确认。

### R1 原轮复核

独立受测 `030af6db47ece173bfe6e62884964f78a6d9c6bd`。两位审查者核对 `tester-R1-retest.md` 及 19 项哈希。原提出者分别确认关闭 CDRT-IT01、CR-T02、CR-T03、CR-S01、CR-S02、CR-S03。Tech 的原 7 组对照通过，见 `tech-r1-exact-030af6db.txt`。Spec 核实默认与全特性二进制不含原泄漏断言模板，实收帧变异均被检出。`tester-r1-retest-synthetic.txt` 的 17 组独立实验均符合预期，其中 12 组注入故障，敏感输出、剩余进程与临时项均为零。两视角因同一新增问题 CR-T04、CR-S04 仍为 blocked。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CDRT-001 | routes_tester | 030af6db | passed | 分流 8、转义探针与单路未知请求各 1 |
| CDRT-002 | routes_tester | 030af6db | passed | 7 项及 CMUX-004，完整参数、编号和审批字节 |
| CDRT-003 | routes_tester | 030af6db | passed | 重入、重绑、旧队列、慢消费者、挂起交互 |
| CDRT-004 | routes_tester | 030af6db | passed | 69 加 118 项及默认特性合并 34 项，关闭 CDRT-IT01 |
| CDRT-005 | routes_tester | 030af6db | passed | 双树四组和转义 Y 均正确，越界为零 |
| CDRT-006 | routes_tester | 030af6db | passed | 三组嵌套原定样本通过。两位 reviewer 的附加数组反例失败，保持阻断 |
| CDRT-007 | routes_tester | 030af6db | passed | 逐目标中断、恢复和健康路由，5 份精确回复 |
| CDRT-008 | routes_tester | 030af6db | passed | 样本、错误、脱敏、进程、字节及 17 组对照均有据 |
| CDRT-009 | routes_tester | 030af6db | not-run | Windows 项完成。核对后对未影响的工作区、前端和供应链部分复用 722512c2。Linux 和 macOS 各九例原生仍缺，真实厂商专项另记 not-run |

`r1-shape-red.txt` 在 `030af6db` 的生产实现加入两入口单测和三组新对照。两单测均失败，普通及转义数组各使 B 多收到一条诊断，无关对象对照通过。修复仅在共享探针入口限定对象，保留未知通知原值和反向请求编号。`r1-shape-green.txt` 中格式、Clippy、工作区构建通过，驱动两包 70 加 118、Node 11 加 2、协议自定义 7、驱动样本 13 和治理 14 项通过。`r1-shape-cross.txt` 两目标交叉检查通过。独立复验另记。

### R1 补充复验与独立 R2

受测 `65ea85755e5ed35c18b7ee101b8f3f2e6a70983f`。原 tester 的 `tester-R1-shape.md` 和 `tester-r1-shape-*.txt` 记录协议单测 11、Node 互操作 11、提问诊断 2、协议自定义 7 项，均通过。两位原审查者核对 19 项哈希、执行记录和复验摘要，R1 检视均通过。下表为本次 Windows 复验，未影响部分按报告限定范围沿用 `030af6db`、`722512c2`。两位全新 R2 审查者核对三次独立报告与修复上下游，技术安全通过，规格验收发现协议夹具的局部遗漏，暂停采信受影响的原始字节对照。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CDRT-001 | routes_tester | 65ea8575 | passed | 分流 8 项，未知请求、未知通知和旧单会话各 1 |
| CDRT-002 | routes_tester | 65ea8575 | passed | 当次运行七项通过。R2 追加实收字节反例失败，待复验 |
| CDRT-003 | routes_tester | 65ea8575 | passed | 重入、重绑、队列边界、慢消费者和关闭 |
| CDRT-004 | routes_tester | 65ea8575 | passed | 双树、仅状态表完成与去重，运行库及发布信号沿用前次 |
| CDRT-005 | routes_tester | 65ea8575 | passed | 混合普通及空白四组各 14 帧，合法转义仅 B 有一次诊断 |
| CDRT-006 | routes_tester | 65ea8575 | passed | 六组嵌套，新增两类数组与无关对象均只回一次原号错误，零误投 |
| CDRT-007 | routes_tester | 65ea8575 | passed | 卸载、迟到未知请求与恢复，4 回合、1 中断、1 恢复、5 回复 |
| CDRT-008 | routes_tester | 65ea8575 | passed | Node 两组各拒绝七种变异，另拒绝错误恢复目标。协议夹具另按 CR-S05 复验 |
| CDRT-009 | routes_tester | 65ea8575 | not-run | Windows 消费者、分层和工程证据按报告复用，缺 Linux、macOS 各九例原生必验 |

R2 审查者复现 `sub-legacy` 回复分别不加前缀、增加制表符、增加 U+00A0，三次 14 帧输入摘要不同，日志 SHA256 却均以 `1EDDAD0F` 开头。`r2-capture-red.txt` 在旧采集路径执行新断言，正常生产帧核对通过，重放采集出现 7 处不符，退出 101。修复先记录完整字节，再解码。逐帧核对完整请求、答复及顺序，允许 LF 或 CRLF 分隔，保留空行与末帧分隔符检查。两组正常输入和七组变异均通过同一对端读入。

### R2 同轮增量复验

干净受测 `74b4addef24fdb0eda7e46bd0ec1f72f069fe431`。相对 `65ea8575` 仅协议测试两文件及本记录。`r2-capture-green.txt` 的格式、Clippy、协议七项、Node 11 加 2、两目标编译通过，`r2-capture-suite.txt`、`r2-capture-spec.txt` 两项结构检查通过。原 tester 独立报告 `tester-R2-capture.md`，命令与实绩 `tester-r2-capture-*.txt`。两位 R2 审查者核对报告、哈希及修复影响，均通过。Spec 独立重放九组，原始字节摘要与 tester 一致，无新增问题。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CDRT-001 | routes_tester | 74b4adde | passed | 单测及生产分流未变，沿用 65ea8575 的 11 项 |
| CDRT-002 | routes_tester | 74b4adde | passed | 两种特性各七项，另定向核对新旧路由、回滚、相邻交互和 14 帧顺序。两组正常通过，七种变异被拒绝 |
| CDRT-003 | routes_tester | 74b4adde | passed | 复跑 CMUX-003 至 005 的重入、挂起、慢消费者、关闭及释放 |
| CDRT-004 | routes_tester | 74b4adde | passed | 仅状态表与去重重跑，运行库及发布回执沿用 030af6db |
| CDRT-005 | routes_tester | 74b4adde | passed | Node 11 加 2 项，四组各 14 帧，无越界委派与查询结果 |
| CDRT-006 | routes_tester | 74b4adde | passed | 六组嵌套各 3 键、2 子终态、3 份未绑定答复，SESS-011 沿用 030af6db |
| CDRT-007 | routes_tester | 74b4adde | passed | 卸载恢复重跑，4 回合、1 中断、1 恢复、5 回复。换代与超时沿用 030af6db |
| CDRT-008 | routes_tester | 74b4adde | passed | 另送十二组实收字节，摘要互异，非法帧完整，进程及临时项归零。Node 变异和恢复目标反例通过 |
| CDRT-009 | routes_tester | 74b4adde | not-run | Windows 治理 14 项复跑，未改动工程、客户端、前端和供应链按报告沿用 722512c2，Linux、macOS 各九例原生必验未执行 |

交付保持 blocked，5.1 未勾选，待对应平台在受测版本补验。交叉检查仅供编译参考。真实厂商专项另记 not-run，不能推断真实缓存命中。未遗留本批有效审查问题。保持本批产品、测试及消费者为同一回退范围，下一批独立验证配置回执和恢复，不改变本批验收范围。
