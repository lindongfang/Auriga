# Plan

## Execution Model

从 `86e8568f0db3ea1e6bfe1533cf5773853e00e3ba` 开独立工作区和分支 `codex/fix-vi-040-replay`。主执行者兼开发，统一登记结果。tester 独立编写用例并验收，tech、spec 独立审查技术与安全、规格与验收。三者均不继承开发对话。只交付本地提交。

## Parallel Assessment

WP1 与 WP2 共享接收接口，依次完成。前端原有工程检查可独立执行。WP3 由三方对同一干净提交并行只读核验，测试者运行本地命令。使用专项 target，另有并发构建时物理分开，固定端口串行独占。工程、实机、供应链、独立结论分列。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 的订阅分界与实时接续 | none | coder | crates/node/src/domain/session_hub.rs、crates/node/src/domain/session_hub/replay.rs、crates/node/src/tests/m2_tests/ | 原例接线、分界与越界测试、设计同步 | PV1 |
| WP2 | SC2 至 SC4 的积压隔离与关闭归属 | WP1 | coder | crates/node/src/ingress/session.rs、crates/node/src/tests.rs、crates/node/src/tests/m2_tests/、crates/node/tests/ | 真实收件、取消清理、通道回归及设计同步 | PV1 至 PV4 |
| WP3 | 专项独立验收与双视角审查 | WP2 | tester、tech、spec、主执行者 | openspec/changes/fix-vi-040-replay/plan.md、tasks.md | 逐例证据和本地交接 | PV0 至 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先确定同根分界及终止信号 | 满环与并发实时 |
| 2 | WP2 | 消费前缀与关闭，检查实际收件 | 连接回归、完整工程检查 |
| 3 | WP3 | 锁定同一干净版本 | 独立结果和纯记录差异 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV0 | 根目录 `node testing/suites/verify-suite.mjs --change fix-vi-040-replay` 和 `npm run check:spec` | 单变更与全仓结构、链接均通过 |
| PV1 | 根目录 `cargo test --locked --offline -p auriga-node --lib --all-features sess_005_full_ring -- --test-threads=1 --nocapture`，另用过滤词 `vi040_`、`sess_005_`、`sess_006_`、`sess_008_`、`sess_011_`、`sess_018_`、`sess_064_` | VIREP-001、VIREP-002、VIREP-003、VIREP-004、VIREP-005、VIREP-006，原例 1 项，其他按测试名和实际断言逐例核收，覆盖字节、换代、慢端、撤权、停机与回收 |
| PV2 | 根目录 `cargo test --locked --offline -p auriga-node --all-features --test m5_remote_notifier_and_hpke dreg_012 -- --test-threads=1 --nocapture`，另测 `--test m5_probe_and_cross_client_e2e daem_029` | VIREP-007，核对同节点两类通道的握手、已应用续接、单发与越界。合成身份隔离 |
| PV3 | 先按 tests.md 执行 `tsref_010` 与 `ivw_008_ordinary_cursor`，`clients` 下 `npm run test:unit`、`npm run build` 后用 `node node_modules/@playwright/test/cli.js test --config playwright.host.config.ts` 及 `--config playwright.host-vue.config.ts tests/host/vue-history.spec.mjs tests/host/vue-edit.spec.mjs` | VIREP-008，IVW-008、009、011 对应游标恢复、旧结果隔离及线上字节边界。核对真实节点、Vue 双核分别执行 |
| PV4 | 根目录 `npm run check:web`、`npm run check:rust`、`cargo build --locked --offline -p auriga-node --bin auri`，核对协议、依赖门禁及 `npm run check:supply:rust:offline` | 工程回归，需记录三平台实际覆盖、协议契约、Chromium 与 WebKit，供应链输入有效性另列。命令中断继续分项；禁止在线审计 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 Tech/Sec | tech | [Lens-Security] [Lens-Platform] [Lens-Contract] 定序、信任、上限、取消 | 双校验通过，设计可行，问题关闭 | passed | R1 tech，pre-code P1 86e8568f + plan ffe5c499、tests 8845445a。双校验通过，核实原反例、同步交接、有界终止、回收和整帧检查，无问题 |
| 编码前门禁 Spec/QA | spec | [Lens-Contract] [Lens-Frontend] 场景、原反例、观测路径 | 双校验通过，判据完整，问题关闭 | passed | R1 spec，pre-code P1 同快照。核对 D-17、EX-11、场景、通道及真实断言，无问题。实窗与专项证据分列 |
| 集成交付门禁 Tech/Sec | tech、tech_r2 | [Lens-Security] [Lens-Platform] [Lens-Contract] 竞态、回收、连接隔离 | 必验项、独立验收与检视通过，问题关闭 | passed | R1 8f5a1113 → 4672baf5b6da8f38cef7aaf9001e1a605a50ac72，原审查者核实 VI040-TECH-01 已关闭。独立 R2 复核通知顺序与资源隔离，同轮核实测试增量至 24f783fa9a47465038e574660f67b43b5f96a7db，VI040-TECH-02 已闭环。验收 8/8 |
| 集成交付门禁 Spec/QA | spec、spec_r2 | [Lens-Contract] [Lens-Frontend] 逐条证据与直接消费者 | 必验项、独立验收与检视通过，问题关闭 | passed | R1 8f5a1113 → 4672baf5b6da8f38cef7aaf9001e1a605a50ac72，复核补测与独立验收。独立 R2 核对 256/257 对照、客户端水位和双核，同轮核实至 24f783fa9a47465038e574660f67b43b5f96a7db，VI040-SPEC-01 已闭环。验收 8/8 |

## Main E2E

```yaml
mode: required
```

通过真实节点 Owner 和加密回环 WebSocket 验证已授权订阅、回放与后续实时。仅用合成会话和受控驱动，Windows 同进程加载 `testing/ci/windows-owner.ps1`，检查退出、连接归零、目录隔离与端口释放。Vue 双核和真实节点分别记载，不能推断原生桌面整合。

## Risks

缓存只用于准备锁定依赖与浏览器，按运行基线第 4 节核验版本，禁止联网审计及外传。旧日志缺失以固定提交重新复现。平台缺失、外部阻断或断言未覆盖均保留 not-run 或 failed，必验缺项不放行。真实用户数据与付费驱动不在许可范围。

## Handoff

依据 D-17 和本目录 proposal、specs、design、tests。编码前校验后只读审查规划，开发任务提交后以 git status 和 git rev-parse HEAD 确定独立受测版本。tester 向主执行者与两位审查者提供逐例证据，按配置复核有效问题。原整合 7.1 未启动。与 VI-041 接入同一版本后，复验满环回放中并发读取主子详情、断线按已应用位置恢复、切换、撤权隔离和实际单次发送，另行裁决整合阻断。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VI040-TECH-01 | tech R1 | major | 8f5a1113 | 旧回放占满下行，回退后第 257 条新代实时事件使未交付重置被积压终态覆盖 | 4672baf5b6da8f38cef7aaf9001e1a605a50ac72 | closed | 同一断言 reset-red.log 0/1 → reset-green.log、accept2/pv1-reset.log 各 1/1。原 tech 复核关闭，两视角 R1 → 独立 R2 通过，第 258 条未改写首缺口 257 |
| VI040-SPEC-01 | spec_r2 R2 | blocker | 678f15eb | DREG-005 以旧回放终态代替实时终态，测试假阳性 | ebcb91ef9b7c46277386c5e3562571df4ae3af1d | closed | 同轮 spec_r2 核对五帧、断开时点和独立实收。dreg005-red.log 轮次 0 与期望 1 不符，修后 dreg005-final.log 及 accept5/ 均通过 |
| VI040-TECH-02 | tech_r2 R2 | major | 678f15eb | 与 VI040-SPEC-01 同一局部测试遗漏，旧轮次未排空 | ebcb91ef9b7c46277386c5e3562571df4ae3af1d | closed | 原 R2 tech_r2 复核按序读取五帧，后续输入确认前一轮无重复，未增加产品改动 |
| VIREP-T01 | tester R1 | minor | 8f5a1113 | DAEM-029 在 daem029-client-p1 等待响应期间失败，未执行到满环 | 4672baf5b6da8f38cef7aaf9001e1a605a50ac72（复验版本） | closed | tester 核对 accept/pv2-daem.log 后在隔离环境复跑，accept2/pv2-daem.log 1/1、0.76 秒，首败原因未确证，不推定为代码修复 |

## Verification Results

证据存于本工作区 `testing/runs/fix-vi-040-replay/`。原 D 盘 d17-baseline62b 与整合树忽略目录未找到，原交接仅供定位。固定基线独立 git archive 只复制原夹具并在同目录 mod.rs 注册一次。未改 Tokio 与时钟。夹具 SHA-256 `0f9b1c6c082bad7d2f0d79ff274459734d01281b54b1a01c1622047bdabfec7b`，锁及夹具见 `base-input.txt`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SESS-005 | coder | 86e8568f0db3ea1e6bfe1533cf5773853e00e3ba | failed | PV1 的 sess_005_full_ring 单独执行，命中 1，实收 256/255，退出 101，base-red.log |

### 开发验证

本机 Windows，按 windows-owner.ps1 校验进程归属，使用专项 target、独占回环及合成数据。未更改 Cargo.lock、Tokio 特性、权威存储、协议类型或 Vue。测试新增入口与现有夹具共享同一源码，受测提交另由独立人员确认。

- PV0 编码前的 suite.log 与 spec.log 均通过，单项 8 例。两位审查者见上表。
- PV1 原夹具修后同一命令 full-final.log 命中 1，退出 0。同代、跨代各 512 条原始帧，跨代另计一次 Reset。targeted2.log 运行 `cargo test --locked --offline -p auriga-node --lib --all-features -- vi040_ sess_005_ sess_006_ sess_008_ sess_011_ sess_018_ sess_064_ tsref_010 --test-threads=1`，24/24 通过。中途普通 SESS-005 检出了无文本被转为空串的差异，已保留原始可选值并复验。
- PV2、PV3 先构建两个受控程序，再用 `cargo test --locked --offline --all-features -p auriga-node --no-fail-fast --test m5_remote_notifier_and_hpke --test transcript_anti_bloat_host --test m5_probe_and_cross_client_e2e -- dreg_012_real_clients ivw_008_ordinary_cursor daem_029 --test-threads=1 --nocapture`，channels2.log 3/3 通过。首次 DAEM-029 前置步骤超时留在 channels.log。真实加密回环核验 512 条回放再接 3 条实时及正常退订，双通道已收 5、已应用 4，重连不重发。frames.log 直连整帧 4/4 通过，含转义标识。
- PV4 工程分项 fmt、节点全目标全特性 Clippy、auri 构建、协议 45 项、工作区依赖与分层及驱动治理 44 项通过，见 fmt.log、clippy2.log、nodebuild.log、protocol.log、guard.log。未改前端，web.log 记录 check:web 的 966 项单测和 682 项双核用例通过。deny.log 记录锁定依赖的离线 Rust 审计通过，不能代表在线最新公告。未运行在线 npm audit。
- 扩展检查的首轮节点全库两次各为 310 passed、1 failed、1 ignored，分别见 library.log 和 lib2.log。失败涉及 DREG-008 和进程回收超时，保留原记录。工作区全量与 Vue 宿主复验见后文。当前 Windows 无 Linux、macOS 原生环境，三平台实际结果分列。未做真实用户、付费驱动或原生桌面整合验收。

### 交付 R1 初审及增量修正

- 原受测提交 `8f5a1113dc2e5ed26b6a6bb2192806913991a19f` 在初审暂停，未放行。tester 独立证据在 accept/。PV0 通过，满环 1/1、库定向 24/24、DREG-012 1/1、Vue 单测 121/121、普通游标 1/1。VIREP-001 至 003 passed，004、005 的换代交叉条件、006 时间线撤权和 008 宿主双核 not-run，007 的附加通道检查 DAEM-029 failed。tech 报 VI040-TECH-01，spec 复核交叉场景及覆盖缺口，要求补充实收。
- R1 按原触发用 `cargo test --locked --offline -p auriga-node --lib --all-features vi040_pending_reset_precedes_lagged_on_257th_new_generation_frame -- --test-threads=1 --nocapture` 各命中 1。原产品缺重置，reset-red.log 退出 101。修正后 reset-green.log 退出 0。第 256 条可取全量，第 257 条先通知新代再报告准确的缺口并关闭。同时核对首次跨代重置未取、已取的差异。
- 补强 SESS-008 真实活动时间线与 Watch 同连接撤权，SESS-006 核验 A、B 均收到停机告别和注销。regress-r1b.log 25/25，channels-r1.log 3/3，clippy-r1.log、fmt-r1.log 通过。开发验证与独立结论分列。
- 早期宿主 4186 被占用，备用端口与桥接来源不一致。原配置恢复后 host-vue3.log 为 36/38，Chromium 宿主退出与 WebKit 子会话详情各超时一次，保留证据并在交付提交独立重跑。rust.log 的工作区 Clippy 通过，节点库 311 passed、1 ignored。工作区 Git 测试 2 项失败使后续集成与文档测试未启动，临时目录位于专项仓库内导致非仓库样本向上探测到了仓库。改用专项仓库外独享临时目录后，同一测试程序的两项均通过，见 workspace-r1.log。
- 修复后用 `cargo test --locked --offline -p auriga-node --lib --all-features -- --test-threads=2` 复验节点全库，lib-r1.log 为 312 passed、1 ignored。build-r1.log 的 auri 重建成功。
### 独立验收

Windows 独立验收以干净提交 `24f783fa9a47465038e574660f67b43b5f96a7db` 为准，证据在 `testing/runs/fix-vi-040-replay/`。主执行者核对受测提交与清单，以下由原 tester 逐项复验或经核实沿用本人未受影响的证据。重复筛选命中不累加。

- accept6/ 为最终复验。PV0 双校验、满环原例、库定向 25 项、SESS-015、DREG-005、issue461 和 D2/D3 通过，五条命令均退出 0，证据清单核验 7/7。VIREP-001 至 006 和 008 中的 tsref_010 使用本次实跑结果。accept6/acceptance.txt 的 SHA-256 为 `6460afa23c1c73f7716e70bb54dadcd02b74947874301dd2d92515c13f8419ac`。
- accept5/ 为 `ebcb91ef9b7c46277386c5e3562571df4ae3af1d` 的独立验收，含五帧反例修正后的分轮实收，核验 7/7。acceptance.txt 的 SHA-256 为 `1f07cb57baffaf0f780462449a0b60c4585d908d171d53e0bd2790e2dc5c2988`。
- accept3/ 为 `be57ee51edae7700d61f9715299f36dfa24799ec` 的独立验收，含 issue461。acceptance.txt 的 SHA-256 为 `09cddade1fcc792b88f7fbe7bbf2b9ff815a2058251fb3710dc0e4339fe1bc19`。该目录核验 7/7。
- accept2/ 为 `4672baf5b6da8f38cef7aaf9001e1a605a50ac72` 的独立验收，含 007 和 008 的双通道、Vue 与宿主检查。acceptance.txt 的 SHA-256 为 `0a41ea93479d246287e06b210dc027b1c692a828c0b81c5f60fec60bd73348e5`。该目录核验 19/19。自该版以来仅修改三个集成测试文件及测试助手的 subscribe_cursor。007 和 008 的上述通道、历史及浏览器检查未调用该方法，产品和构建配置均未改。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VIREP-001 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | pv1-full.log 1/1。原夹具内容未变，首轮 256/255 对照现同代、跨代各 512 条，后者先发一次 Reset 另计。SESS-005 3/3，堵写期间 20 条实时、从第 10 条续接 |
| VIREP-002 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | vi040_cursor_floor、vi040_cold_empty 2/2，空环水位 0 与 7、255/256/257/511/512/515 帧、25 条大增量先触发字节淘汰，各游标下界与后续帧 |
| VIREP-003 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | vi040_full_ring_interleaved、SESS-011 2/2。主子同根，三订阅读到 217 暂停，分别完整收到 512、期间 4 条及后续 1 条，按原锚点、合并方式及内容逐帧核对 |
| VIREP-004 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | vi040_revert_discards、vi040_pending_reset 2/2，accept2/pv1-reset.log 单测 1/1。旧代待发失效。换代积压仍先 Reset，再报告第 257 条缺口并关闭 |
| VIREP-005 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | vi040_slow_replay、vi040_pending_reset、SESS-006 3/3。256 仍可发，首次失败 257，后续不改水位。128 字节合并预算第 5 条命中，健康端取消、完成、清理可见 |
| VIREP-006 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | vi040_unsubscribe、vi040_late_completion、SESS-008/018/064 合计 12/12，另查 SESS-006。等待许可可退订，复用不串扰，删除与结束分开。活动时间线和 Watch 可写连接撤权后告别、双向关闭及注销。停机两端均收到告别。另核 SESS-015、DREG-005、issue461 和 D2/D3 |
| VIREP-007 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | pv2-fixtures.log 受控驱动各一份，pv2-dreg.log 1/1，本机进程内、加密回环均收 5 用 4、恢复两项订阅、派发 1 次重发 0 次。pv2-daem.log 1/1，真实加密回环实收 512+3 并退订 |
| VIREP-008 | tester | 24f783fa9a47465038e574660f67b43b5f96a7db | passed | tsref_010 2/2，pv3-history.log 1/1，pv3-unit.log 121/121，pv3-all-unit.log 966/966，pv3-build.log 通过有分块警告。pv3-vue-5-4.log 4/4。pv3-frames.log 四项整帧边界和转义标识通过。pv3-browser.log 38/38，Chromium、WebKit 各 19，原端口已释放 |

原 Vue 用例从 4 起步。独立补证 vue-received-five.test.ts 与 vitest-probe.mjs 通过受控测试桥让索引处于只读状态，第 5 帧已收到且尚未应用。实测从 4 补至目标 15，3、4、7 页均在共同边界 18 后续订，19 仅应用一次。可写对照从 5 补。补证脚本只在本机证据目录。另有真实宿主 262143、262144、262145 字节和双内核生产构建测试，使用测试桥替代桌面壳。

### 工程检查与例外

- Windows 真实构建、工作区格式及 Clippy 通过。lib-r1.log 的 312 项通过，按仓库设为忽略的 SESS-003 单独串行执行也通过，见 sess003.log。doc-4672.log 的工作区文档测试 34 项通过。未改变前端、依赖或协议。协议、分层、离线供应链与双内核结果见前文，Clippy 运行仍有既有 ts-rs 属性解析警告。
- 改用工作树外临时根后，`npm run check:rust` 的 rust-4672.log 通过原 Git 用例和全工作区库及二进制测试，在 codex_app_server_interop 的 issue461 断言失败，退出 101。该测试在空闲回收旧订阅时开始新会话，助手会把连接上 80 毫秒内的首帧当成新订阅响应，旧订阅的结束通知可能进入这个窗口。失败时未记帧种，诊断单跑未复现，不能认定具体来帧。
- 只补测试，分别核实两次旧订阅的准确标识及 StreamEnded，再检查新订阅。保持原 80 毫秒静默、六轮模型和权限配置及归档后恢复断言。issue461-correlated.log 和独立 accept3/issue461.log 各 1/1。完整目标 `cargo test --workspace --locked --offline --all-features --test codex_app_server_interop -- --test-threads=2` 在 interop-final.log 为 64 passed、5 ignored。clippy-final.log、fmt-final.log 通过。
- 原全仓测试中断后，按编译清单对后续 41 个目标使用 `--no-fail-fast`，参数见 rest-tests.txt。rest-4672.log 有两处失败。SESS-015 收到 s2 的 StreamEnded，被误认为 s2-resumed 的首帧。DREG-005 要求正常终态携空字符串，但执行体原始 end_turn 没有文本，显式空串用于取消。保持生产帧语义，将用例改为精确检查原字段和旧订阅关闭归属。closure-suites.log 两目标 31 项通过、1 项忽略。
- 在 `678f15eb` 上，tester 的 accept4/ 证据确认 SESS-015 五个旧订阅实收对应关闭。R2 两个视角同时发现 DREG-005 即使通过也无法证明第 1 轮实时终态。原用例无游标接收时只取走首个回放帧，后续匹配任意轮次的终态。保留原逻辑只断言轮次为 1，dreg005-red.log 实为 0，命中 1、退出 101。改后先逐帧核收第 0 轮输入和终态，再核第 1 轮输入及发起方断开后收到的终态，最后核收第 2 轮输入排除重复。两种登记顺序均要求原订阅、同代、事件号 1 至 5、正确轮次且不合并。dreg005-final.log 命中 1、退出 0。只改测试，未改变运行规则。
- 在 `ebcb91ef` 上全仓重跑，rust-final.log 的 issue461 已通过，D2/D3 在等待干净唤醒时的首帧检查退出 101。测试助手 subscribe_cursor 未关联订阅标识，在同一连接上可能取到旧流的关闭通知。该次未记录具体帧种，不能断定来源。SESS-015 追加退订后立即用新标识从最新水位续订的确定性对照，client-id-red.log 原助手命中 1、失败 1。修正后仍共用 80 毫秒窗口，其他标识的帧按序缓冲，关闭连接不算静默挂接。client-id-green.log 实收旧订阅的 Unsubscribed，新订阅静默。client-id-all.log 四项通过，helper-harness.log 11 项通过、1 项忽略。
- 最终干净受测版本 `24f783fa9a47465038e574660f67b43b5f96a7db` 在独享临时根、离线锁定依赖下完整运行 `npm run check:rust`，退出 0。日志 rust-24f783fa.log，SHA-256 `c030f264dc59507ee765e25c5674f100b67c9faf285fb09daf36711cc6d6f196`。已核对原例、issue461、D2/D3、SESS-015、DAEM-029、DREG-005 和 DREG-012 均命中并通过。命令中的重复运行不累加，按配置忽略的扩展项不计通过。早期失败记录原样保留。

### 本地交接

- 专项分支 `codex/fix-vi-040-replay`，基线 `86e8568f0db3ea1e6bfe1533cf5773853e00e3ba`，开发提交 `8f5a1113`，产品修正 `4672baf5b6da8f38cef7aaf9001e1a605a50ac72`，集成测试增量 `be57ee51`、`678f15eb`、`ebcb91ef`，最终受测提交 `24f783fa9a47465038e574660f67b43b5f96a7db`。其后仅登记 plan.md 和 tasks.md，按配置核对差异后沿用受测结论。核心开发日志摘要见 core-sha256.txt。
- 产品变更仅在节点的 session_hub.rs、session_hub/replay.rs 和 ingress/session.rs。旧实现交出接收端前用实时队列预填回放，满 256 即退出且不登记实时。先发的跨代重置又占一格。现在同根执行体一次确定回放前缀和实时分界，按许可交付原帧，无法继续时发对应水位和关闭原因。反例证明的是交付中断，不能据此判断数据库丢失。
- 本地专项独立门禁只覆盖 Windows 合成数据与受控驱动。Linux、macOS、原生桌面实窗、真实外部驱动、在线审计和远程满环中途撤权组合均为 not-run。撤权实收与满环加密回放分别验证。
- 与 VI-041 接入同版后，先建主子同根满环，在回放到一半时并发读主子详情并推实时，按原始序号和内容核对交接。随后断线并按已应用位置重连，切换节点、撤权，确认旧请求和增量不能回流，业务命令只派发一次。组合结论交整合负责人另行授权验证。原整合验收记录未改，未启动 7.1，未关闭原整合问题。
