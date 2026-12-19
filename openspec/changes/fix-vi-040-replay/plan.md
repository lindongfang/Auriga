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
| 集成交付门禁 Tech/Sec | tech | [Lens-Security] [Lens-Platform] [Lens-Contract] 竞态、回收、连接隔离 | 必验项、独立验收与检视通过，问题关闭 | pending | 待锁定 |
| 集成交付门禁 Spec/QA | spec | [Lens-Contract] [Lens-Frontend] 逐条证据与直接消费者 | 必验项、独立验收与检视通过，问题关闭 | pending | 待锁定 |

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
| VI040-TECH-01 | tech R1 | major | 8f5a1113 | 旧回放占满下行，回退后第 257 条新代实时事件使未交付重置被积压终态覆盖 | 待提交 | open | reset-red.log，已补原触发与对照，待原审查者复核及 R2 |
| VIREP-T01 | tester R1 | minor | 8f5a1113 | DAEM-029 在 daem029-client-p1 等待响应期间失败，未执行到满环 | 无产品归因 | open | accept/pv2-daem.log，需独立重验 |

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
- 扩展检查的首轮节点全库两次各为 310 passed、1 failed、1 ignored，分别见 library.log 和 lib2.log。失败涉及 DREG-008 和进程回收超时，保留原记录。工作区全量与 Vue 宿主结果在本地交付时补记。当前 Windows 无 Linux、macOS 原生环境，三平台实际结果分列。未做真实用户、付费驱动或原生桌面整合验收。

### 交付 R1 初审及增量修正

- 原受测提交 `8f5a1113dc2e5ed26b6a6bb2192806913991a19f` 在初审暂停，未放行。tester 独立证据在 accept/。PV0 通过，满环 1/1、库定向 24/24、DREG-012 1/1、Vue 单测 121/121、普通游标 1/1。VIREP-001 至 003 passed，004、005 的换代交叉条件、006 时间线撤权和 008 宿主双核 not-run，007 的附加通道检查 DAEM-029 failed。tech 报 VI040-TECH-01，spec 复核交叉场景及覆盖缺口，要求补充实收。
- R1 按原触发用 `cargo test --locked --offline -p auriga-node --lib --all-features vi040_pending_reset_precedes_lagged_on_257th_new_generation_frame -- --test-threads=1 --nocapture` 各命中 1。原产品缺重置，reset-red.log 退出 101。修正后 reset-green.log 退出 0。第 256 条可取全量，第 257 条先通知新代再报告准确的缺口并关闭。同时核对首次跨代重置未取、已取的差异。
- 补强 SESS-008 真实活动时间线与 Watch 同连接撤权，SESS-006 核验 A、B 均收到停机告别和注销。regress-r1b.log 25/25，channels-r1.log 3/3，clippy-r1.log、fmt-r1.log 通过。开发验证与独立结论分列。
- 早期宿主 4186 被占用，备用端口与桥接来源不一致。原配置恢复后 host-vue3.log 为 36/38，Chromium 宿主退出与 WebKit 子会话详情各超时一次，保留证据并在交付提交独立重跑。rust.log 的工作区 Clippy 通过，节点库 311 passed、1 ignored。工作区 Git 测试 2 项失败使后续集成与文档测试未启动，临时目录位于专项仓库内导致非仓库样本向上探测到了仓库。改用专项仓库外独享临时目录后，同一测试程序的两项均通过，见 workspace-r1.log。
- 修复后用 `cargo test --locked --offline -p auriga-node --lib --all-features -- --test-threads=2` 复验节点全库，lib-r1.log 为 312 passed、1 ignored。build-r1.log 的 auri 重建成功。
