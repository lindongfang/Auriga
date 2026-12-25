# Plan

## Execution Model

基线 `2630944fe4f3ce6c429d52af87b42ebc6e731078`，分支 `codex/fix-revoke-goodbye`，独立工作树。主执行者兼 coder，独立 tester 负责用例与验收，两名 reviewer 分别审查技术安全和规格验收。各角色不继承开发对话，主执行者统一记录。仅本地提交，不接入整合分支。

## Parallel Assessment

接入、网络和测试共享同一终止接口，串行实施。两视角只读审查可并行，集成时与 tester 同时核对同一干净提交。Windows 临时根及构建目录独享，验收另用独立子目录与构建产物。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–4 授权失效、有界终止及回归 | 无 | coder | crates/node/src/ingress/、crates/node/src/remote_gateway_adapter.rs、crates/node/src/transport/remote/、crates/node/src/tests/、crates/node/tests/、openspec/changes/fix-revoke-goodbye/ | 实现、用例与设计依据 | PV1–4 |
| WP2 | 独立验收及双视角审查 | WP1 | tester、reviewer、主执行者 | openspec/changes/fix-revoke-goodbye/plan.md、openspec/changes/fix-revoke-goodbye/tasks.md | 两道门禁及证据 | PV1–4 及逐例核对 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 同一连接生命周期 | 重跑容量、加密回环与邻接回归 |
| 2 | WP2 | 固定受测提交 | 核对仅计划与任务记录变化，复验结构 |

## Project Verify

在仓库根执行。Windows 先在当前进程加载 `testing/ci/windows-owner.ps1`，Cargo 加 `--locked --offline`。使用合成设备、临时目录及回环动态端口。2026-12-19 核验交接材料 `vi040-check-2630944f`，按 sha256.txt 逐项核实，不依赖线上输入。主执行者和 tester 各自运行，不用既有结论代替复验。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change fix-revoke-goodbye` 和 `npm run check:spec` | 两项均退出 0，只证结构 |
| PV2 | `cargo test -p auriga-node --all-features --lib rvgb_ -- --test-threads=1 --nocapture` 及 [tests.md](tests.md) 的原始诊断 | RVGB-001 至 RVGB-004 必验。区分队列容量与传输阻塞，核对旧授权拒绝、原因、关闭、注销与释放 |
| PV3 | `cargo test -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run`，按 [tests.md](tests.md) 运行原例、两组回环、库测、m4、m5 与背压回归 | RVGB-005 至 RVGB-007 必验。所有指定筛选非空，校验实收序列和连接回收 |
| PV4 | `cargo fmt --all --check`、`cargo clippy -p auriga-node --all-targets --all-features -- -D warnings`、`cargo build -p auriga-node --bin auri`、`cargo test -p auriga-protocol`、Node 分层、依赖及 Harness 规则、`git diff --check` | 工程检查须通过。附加记录可用平台检查、离线供应链与双内核桌面回归，区分环境限制和本专项必验结果 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | tech、spec | [Lens-Security] [Lens-Platform] [Lens-Contract] 授权即时失效、边界、终止时序及用例有效性 | 结构与双视角审查通过，问题闭环 | passed | pre-code 6eabc934cc4210b75ac59c05eec5f8ab45ed7d38。PV1 两项退出 0，7 例、376/376。R1 tech 与 spec 分别通过，均核实基线失败、可写对照、授权边界、500 ms 总额及可观测验收，无问题，无须 R2 |
| 集成交付门禁 | R1 tech、spec，R2 r2tech、r2spec | [Lens-Security] [Lens-Platform] [Lens-Contract] 实现差异、并发、超时、真实收件与独立证据 | 全部必验、独立验收和双视角审查通过，问题闭环 | passed | R1 -> R2，受测提交 1d36b568c6a40ae494f0975d2f592fc2346c88ae。R1 在 5a496203 因 RVGB-TECH-001 阻断，a4d19732 原轮复核仍有交接竞态。最终提交 tester 七项通过，原提出者 tech 确认关闭，tech、spec 均复核通过。全新独立 R2 两视角均通过，未发现新增问题 |

## Main E2E

```yaml
mode: required
```

在隔离导出中将原始观察段插入 DAEM-029。真实节点、同版受控驱动、临时设备、本机加密 WebSocket。客户端实收首帧后从所有者发起撤销，观察唯一原因与关闭，核对注销、所有者读取和停机。自然调度下容量以采样为准，四线程组控制第 3 个候选。不得将请求或候选计作已撤权或已送达。

## Risks

业务队列满不代表传输不可写。传输停读不保证接收。以确定性容量对照、写阻塞及双节奏回环分别核实。开发测试与独立验收使用不同临时数据，不动实际设备和配置。

## Handoff

仅交付本分支。交接依据为用户专项提示、此目录产物、受审 SHA 和隔离测试入口。复现原件按 `sha256.txt` 核对，使用 `notice-probe.rs` 追加至 m2_tests/mod.rs 末尾（基线无同名测试），`remote-revoke-diagnostic.rs` 接入 m5_probe_and_cross_client_e2e.rs 的 mobile.push_target_configured 断言后。详细日志在 `testing/runs/fix-revoke-goodbye/`。

### 接入后的复验入口

在接入方新建的隔离环境确认目标提交和受测版本的接入、网关及测试差异，再按 [tests.md](tests.md) 重跑。保持 Windows 运行身份检查，构建与临时根独享，使用锁定依赖、同版模拟驱动和合成设备。原件位于专项提示目录旁的 `vi040-check-2630944f/`，核验记录在 `dev/original-hash.log`。受测版对照见 `dev/handoff-verified.log`，核对过 106 个节点源文件及回环观察段。

以下命令在相应导出的仓库根执行。仅在原基线接入裸通道探针，预期命中 1、满队列断言失败。正式容量与时序用例在修复版命中 18，所有者撤销后满队列不要求发送旧摘要。

```powershell
cargo test --locked --offline -p auriga-node --all-features --lib -- --exact m2_tests::review_revoke_queue_control --test-threads=1 --nocapture
cargo test --locked --offline -p auriga-node --all-features --lib rvgb_ -- --test-threads=1 --nocapture
```

基线与接入版均应先构建同版模拟驱动。按 RVGB-005 在导出中分别编译自然和可写两种测试，设置 `A40_REVIEW_PACE` 为 `natural` 或 `writable`，后者仅改测试运行时为四工作线程。再回到未插桩版本执行原例。每种均应精确命中 1，实收数量按调度记录。

```powershell
cargo test --locked --offline -p auriga-node --all-features --test mock_acp_harness --test mock_codex_app_server --no-run
cargo test --locked --offline -p auriga-node --all-features --test m5_probe_and_cross_client_e2e -- --exact daem_029_three_party_concurrent_approval_lag_fail_cascade_and_zero_leak --test-threads=1 --nocapture
```

最后按 PV1–4 及 RVGB-006、007 核实相邻回归，并在具备原生环境的 Linux 和 macOS 补跑。确认告别后无业务、旧授权被拒绝、健康端继续工作且不重发命令。日志保留在本地专项目录，不提交临时导出或插桩。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| RVGB-TECH-001 | tech R1 Tech/Sec | major | 5a4962037834cb284216181559766d90825c9290 | 宿主先停时，上行转交失败可能丢停机告别，等待下行槽位时迟到撤权不能立即注销，写端还可能超出宿主期限 | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | closed | dev/tech-red.log 两项失败，accept/extra.log 独立反例。a4d19732 共用截止点并监听迟到失效，交接竞态复现见 dev/r1b-red.log。原提出者 tech 与 spec 复核交接失败后重新读取停机状态的修复，已核 accept3/rvgb.log、extra.log 和回环实收，tech 确认关闭 |

## Verification Results

基线 Windows 反向验证。两个模拟驱动同版离线构建。独立导出的 `m2_tests::review_revoke_queue_control` 命中 1，剩一格 true、满队列 false，活动数均归零，退出 101。DAEM-029 观察段两次各命中 1，自然组取消时 0/64 空位，实收 448 帧及 0 告别，退出 101。可写组 63/64 空位，实收 2 帧及 1 告别，退出 0。两组均实收 Close，连接 2 降 1，所有者可用。详见 `dev/red-*.log`。原始严格摘要顺序只作对照。

### 首版开发自测（5a496203）

- 执行环境为 Windows、Cargo 1.98.1，受控驱动离线同版构建，私有临时数据与回环端口。命令及退出码见 `dev/commands.log`，以 `final-*` 复测为准。未变更协议、存储、依赖或前端。回退见 [design.md](design.md)。
- PV2 新增库测 15/15。容量 2 和 1 仅排入一个摘要，旧授权立即失效。实际预认证通道由生产 WebSocket 帧泵读取，均只实收一次撤权告别和关闭。旧代拒绝，停机与撤权按发送边界仲裁。停读时注册表注销和健康端不等待网络，原写操作和收尾共用 500 ms 预算，计入 150 ms 应答窗口。实测 Windows 计时器调度最大超出约 13.3 ms，阈值容差 60 ms，未增加写入轮次。
- PV3 以相同诊断段复验。自然组取消时 0/64 空位，448 个候选、客户端实收 384 条增量。可写组 63/64 空位，3 个候选、实收 2 条。均实收一次 DeviceRevoked、ws_close、清理及 2→1、所有者可读，两次各命中 1 且退出 0。证据 `dev/candidate-{natural,writable}.log`。未将撤销发起时间当作生效时刻。
- 原 DAEM-029 1/1，DREG-012 1/1（两路均收 5、应用 4、恢复 2 项，派发 1、重发 0），网关 14/14，慢端和停机 2/2，订阅及相邻库测 29/29。分别见 `dev/final-{daem,recovery,gateway,shutdown,regression}.log`。Node 全库 327 通过，默认忽略的 SESS-003 单独 1/1，不重复合计。文档测试 26/26。
- PV4 无头节点构建、格式、Node 全目标全特性 Clippy、规则 44/44、协议 45/45、离线 cargo deny、差异检查通过。开发首轮发现默认构建不可调用测试专用方法、测试字段所有权和静态规则问题，已修复并复测，首轮证据保留。Linux 交叉检查缺 x86_64-linux-gnu-gcc，macOS 交叉检查的 C 编译器不支持 -arch 及 Apple SDK 参数，均退出 101，两个原生平台测试 not-run。未使用真实付费驱动、用户数据或在线审计。
- 附加回归在 clients 使用 Playwright 单工作进程、零重试。真实节点测试桥（playwright.host-vue.config.ts）双内核各 31 项通过，覆盖本机路径，使用拆分截止函数前的开发版。网关与会话恢复（vue-gateway.spec.ts、vue-session-recovery.spec.ts）双内核各 20 项通过，使用测试桥替身。见 `dev/browser.log` 和 `dev/desktop.log`。未运行原生实窗，不以此代替撤权回环。

### RVGB-TECH-001 首次修复与复测（a4d19732）

- 在首版独立导出补入 `rvgb_003_host_`，两项均失败，退出 101。下行满时撤权后 150 ms 仍有一条登记，宿主期限过后 66.56 ms 写端仍阻塞。上行满时先关入口则丢失已排队告别。另见独立反例 `accept/extra.log`。这是两个停机阶段不同步造成的缺口，未观察到旧代取回权限。
- 修正后 `dev/fixed-rvgb.log` 17/17。宿主登记停机后撤权中断槽位等待，及时注销，停读写端沿用原截止点，实测调度多 13.16 ms。上行满时分别验证入口先关、宿主先通知两种顺序。停机对照授权有效时按序读取已排队摘要和唯一 HostShutdown。
- 从受测源码另行导出、逐文件核对节点源码后只接入原始观察段。两组各命中 1，退出 0。自然组 0/64 空位、384 个候选、实收 320 条增量，四线程组 63/64 空位、3 个候选、实收 2 条。均实收一次 DeviceRevoked、ws_close、清理、2→1、所有者可读。见 `dev/fixed-{natural,writable}.log`。
- 修复后重跑 PV1 两项、格式、Clippy、节点构建、规则 44/44、全库 329 通过并单独跑默认忽略项 SESS-003 1/1、文档测试 26/26。相邻库测 29/29、网关 14/14、停机 2/2、DAEM-029 及 DREG-012 原例各 1/1。见 `dev/commands.log` 和 `dev/fixed-*.log`。一次 Clippy 报冗余 continue，删去后复验通过。协议、依赖、前端无修改，沿用前述补充检查范围。

### RVGB-TECH-001 上行交接竞态

R1 两个视角在 a4d19732 上复核时发现，写端轮询完停机信号后再交接上行，期间若入口已排队摘要和停机告别并关闭上行，直接检查队首会丢失后面的停机告别。隔离副本仅增加测试调度点和用例 `rvgb_003_shutdown_between`，命中 1，退出 101。见 `dev/r1b-red.log`。修复后重新读取已发布的宿主截止时间和网关取消状态，仍有效时按序发送摘要、唯一 HostShutdown 和 Close，同时撤权时只发送 DeviceRevoked 和 Close。两个顺序均验证实收。

Clippy 提示函数超长，提取交接函数后重跑。最终开发证据 `dev/handoff-*.log`，命令及退出码见 `dev/commands.log`，以下各项退出 0。

- PV2 专项 18/18，含上行交错两个分支。停读和关闭等待均未重开期限，Windows 实测最大调度偏差 16.66 ms，迟到撤权时注销且写端按宿主期限加 4.66 ms 返回。
- PV3 隔离导出的观察段各 1/1，自然组 0/64 空位，384 个候选、实收 320 条增量。可写组 63/64 空位，3 个候选、实收 2 条。均实收一次 DeviceRevoked 后关闭，清理、2→1、所有者可读。相邻库测 29/29、网关 14/14、停机 2/2、DAEM-029 和 DREG-012 原例各 1/1。
- PV4 格式、Clippy、节点构建、规则 44/44、全库 330 通过及默认忽略的 SESS-003 单独 1/1、文档测试 26/26。补充的真实节点桥接测试在 a4d19732 构建，Chromium、WebKit 各 31/31，见 `dev/fixed-browser.log`。该路径不经过本次上行交接调整。其他平台、协议、依赖和前端检查范围同上。

### 集成交付审查依据

最终复核和 R2 的受审版本均为上表最终受测提交。复核和复审只读核验代码和独立执行记录，未另行签署平台实测。

- R1 Tech/Sec 和 Spec/QA 分别核对原两项失败、交接竞态反例与修复后的 18 项专项用例、同一独立停读反例及 58 次验收结果。两者均确认撤权优先、原截止时间和交接失败后的正常停机顺序。
- R2 Tech/Sec 核对受影响的接入、装配、写端和清理路径。撤权与注销不等网络，宿主绝对截止覆盖写入与关闭，传输未取得授权裁决权。未发现新的安全、协议或平台问题。
- R2 Spec/QA 核对 9 份原件、7 个受测 Git 对象、21 份验收文件，按原始观察段重建两种夹具，开发和独立验收的四个校验值均相符。逐组核实真实收件、关闭与健康连接，停读组只证回收。未发现新的断言或证据缺口。

### 独立验收

正式受测版本 `1d36b568c6a40ae494f0975d2f592fc2346c88ae`。Windows 10.0.26300、Rust 和 Cargo 1.98.1，运行身份预检通过。测试前后工作树干净。首轮、首次修复、最终复测分别保存在 `accept/`、`accept2/`、`accept3/`，保留早期失败和缺项。最终复测 58 次执行全部通过，含 18 项专项、36 项既有回归、两组诊断及两项独立补充。结构命令及测试均退出 0。最终目录的 `identity.txt`、`commands.log`、`counts.txt` 和 `sha256.txt` 记录环境、输入、命令、结果及证据摘要，主执行者复核清单中 21 份文件。动态端口、本机加密回环、真实节点、临时设备和受控驱动。停读、半帧及交错使用可控传输。未覆盖原生 Linux、macOS 与真实外设。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| RVGB-001 | tester | 5a4962037834cb284216181559766d90825c9290 | passed | accept/ 容量 2、1 各收一次撤权告别及 Close，extra.log 另验两组摘要类型 |
| RVGB-002 | tester | 5a4962037834cb284216181559766d90825c9290 | passed | accept/ 旧代拒绝、回执、重配对及多路失效，safety 5/5 |
| RVGB-003 | tester | 5a4962037834cb284216181559766d90825c9290 | failed | accept/ 宿主先停、上行受阻时可能丢 HostShutdown，见 RVGB-TECH-001 |
| RVGB-004 | tester | 5a4962037834cb284216181559766d90825c9290 | failed | accept/ 宿主开始停机后 196.437 ms 撤权，已注销，停读至 566.529 ms 写端仍未退出，extra.log |
| RVGB-005 | tester | 5a4962037834cb284216181559766d90825c9290 | passed | accept/ 自然组 0/64 空位、实收 320，四线程 63/64 空位、实收 2。均告别一次、ws_close、清理、2→1、所有者可读 |
| RVGB-006 | tester | 5a4962037834cb284216181559766d90825c9290 | passed | accept/ 回放与订阅回归 replay 22/22 |
| RVGB-007 | tester | 5a4962037834cb284216181559766d90825c9290 | passed | accept/ daem 和 client 各 1，gateway-lib 2、gateway 3、shutdown 2。两路恢复均收 5、应用 4、恢复 2、派发 1、重发 0 |
| RVGB-001 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | passed | accept2/ 两容量实收及独立摘要确认 |
| RVGB-002 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | passed | accept2/ 旧代、重配对、回执及 safety 5/5 |
| RVGB-003 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | not-run | accept2/ 已测 6 项通过，新增交接交错在此版未独立执行，开发反例失败 |
| RVGB-004 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | passed | accept2/ 8 项通过，原反例 194.109 ms 撤权、506.847 ms 退出、active=0 |
| RVGB-005 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | passed | accept2/ 0/64 实收 384，63/64 实收 2。均一次告别及关闭、2→1、所有者可读 |
| RVGB-006 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | passed | accept2/ replay 22/22 |
| RVGB-007 | tester | a4d19732a1231d29a04c449689fcc808b364b929 | passed | accept2/ daem、client 各 1，gateway-lib 2、gateway 3、shutdown 2，DREG 无重发 |
| RVGB-001 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ 容量 2 和 1 的正式测试 1，另有独立摘要前提测试 1。均实收一次 DeviceRevoked 和 Close，注销归零 |
| RVGB-002 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ 2 项及 safety 5 项。多路失效、重配对与回执通过，旧代不能重新派发 |
| RVGB-003 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ 7 项。上行交错两个分支均命中，正常时摘要后唯一 HostShutdown，撤权时只收 DeviceRevoked。均关闭 |
| RVGB-004 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ 8 项，最大调度偏差 16.354 ms。另独立停读反例撤权 197.492 ms，507.298 ms 退出、active=0 |
| RVGB-005 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ 两组各 1。自然组 0/64 空位、实收 320，四线程 63/64 空位、实收 2。均一次撤权告别、ws_close、清理、2→1、所有者可读 |
| RVGB-006 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ replay 22/22。保持 512 回放、256 实时、257 首缺口，退订复用和旧任务隔离通过 |
| RVGB-007 | tester | 1d36b568c6a40ae494f0975d2f592fc2346c88ae | passed | accept3/ daem 和 client 各 1，gateway-lib 2、gateway 3、shutdown 2。两路 DREG 收 5、应用 4、恢复 2、派发 1、重发 0 |
