# Plan

## Execution Model

经用户确认，TRNS-038 和 TSREF-006 移交 verify-transcript-real-environment，均保持 not-run。三平台验证交 PR 的 CI，通过后才可合入。

基线 codex/transcript-store-refactor @ ea934a25。规划者协调，独立 tester 编写 tests.md。仅编码前门禁通过并获准进入 apply 后由新 coder 会话串行实施。开发者完成单测、验收代码与文档，独立 tester 和两视角 reviewer 不继承开发对话，按同一干净本地提交分别验收、检视。

## Parallel Assessment

契约先行，存储与展示映射可独立设计。节点装配共享端口、存储迁移共享 schema，实际写入串行。受测提交只读并行审验，临时库、进程、端口与构建输出独立隔离。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC4 线缆、兼容样本和边界 | none | coder | crates/protocol, schemas/protocol/v1, clients/packages, clients/tests/contract-types.test.ts, crates/desktop/tests, crates/control-plane, crates/node, docs/architecture/protocol.md | Rust 与 TS 类型、错误、样本测试 | cargo test -p auriga-protocol |
| WP2 | SC3/5 结构、迁移、预算、引用 | WP1 | coder | crates/transcript-store, crates/control-store, crates/harness-protocol, crates/protocol, crates/client, crates/desktop, crates/harness-api, crates/harness-runtime, crates/control-plane, crates/node, crates/platform | 两库独立迁移、分段、映射、故障测试 | cargo test -p auriga-transcript-store -p auriga-control-store -p auriga-harness-runtime |
| WP3 | SC1/2/4 保序、故障、恢复和读取 | WP2 | coder | crates/control-plane, crates/node, crates/transcript-store, crates/control-store | 排空与裁剪事务、授权读取、故障注入 | cargo test -p auriga-control-plane -p auriga-node -p auriga-transcript-store |
| WP4 | SC3/4 客户端恢复和详情 | WP3 | coder | clients/packages, clients/apps, clients/tests | 双入口适用路径、恢复状态机、双内核测试 | npm run check:web |
| WP5 | SC1–5 集成和可复现证据 | WP4 | coder | crates/node/tests, crates/node/Cargo.toml, crates/transcript-store, clients/tests, testing, docs, openspec/changes/refactor-transcript-store/tasks.md | 真实入口、负载与红测、设计正文、开发勾选 | npm run check 和 npm run build:rust |
| WP6 | 双门禁与交付 | WP5 | tester / reviewer | openspec/changes/refactor-transcript-store | 同版独立证据与结论，主执行者回填 | PV1–PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结请求响应 | 48 对闭合变体、跨端样本及帧预算 |
| 2 | WP2 | 先更新 Harness 事实接口、消费方与持久化原语 | 迁移、分段与引用 |
| 3 | WP3 | 接入节点与控制面 | 重跑存储、端口和故障矩阵 |
| 4 | WP4 | 对接真实协议 | 双内核和跨端样本 |
| 5 | WP5 | 汇集测试和文档 | 全工程检查、受控与真实链路 |
| 6 | WP6 | 固定提交 | 独立验收与审查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change refactor-transcript-store 及 npm run check:spec | 全部用例和映射校验退出 0 |
| PV2 | 根目录 npm run check 和 npm run build:rust | 三平台构建、依赖及 Harness 护栏、TRNS-008、TRNS-011、TRNS-013、TRNS-019、TRNS-020、TRNS-022 至 TRNS-026、TRNS-029 至 TRNS-040 和 TSREF-001、TSREF-002、TSREF-005 定向检查均通过，逐 ID 确认实际执行 |
| PV3 | 根目录 npm run check:web | WKBN-002、TSREF-003、TSREF-004、TSREF-008、TSREF-009 在单测及 Chromium 和 WebKit 对应路径无漏项 |
| PV4 | 根目录依 tests.md 各入口独立运行 TSREF-007、TSREF-010 | 受控驱动、授权、恢复和重启证据完整 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 文件与线程 [Lens-Contract] 续读 [Lens-Security] 撤权 [Lens-Frontend] 应用进度 [Lens-Governance] 验收真伪 [Lens-Harness] 缓存 | PV1 通过且六份产物审查收敛 | passed | ea934a25 上六份规划产物，PV1 通过。R1 四项原提出者核销，R1 -> R2 (clean-pass)，独立 Tech/Sec、Spec/QA 均零新增问题 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 句柄 [Lens-Contract] 帧与代际 [Lens-Security] 对象 [Lens-Frontend] 主子恢复 [Lens-Governance] 红测与实测 [Lens-Harness] 零覆写 | 同一干净 SHA 独立验收通过且有效高危闭环 | passed | `6c4678cb` 双视角 R1 -> R2 (clean-pass)，原提出者已核销全部 12 项。追加检查器及编辑修复 R1 -> R2 同会话扫尾通过（`8de8beb2`）。宿主联测追加审查 R1 -> R2 同会话扫尾通过（a12739a5），四项已核销。Vue 合并 R1 原提出者核销四项，独立 R2 双视角 clean-pass，独立验收通过（c9a13e66）。合入仍须三平台 CI 通过 |

两道门禁分别执行 R1，独立提出者核销，有有效 blocker 或 major 才进入唯一一次 R2 冷审。R2 局部遗漏同会话复核，结构性错误停手交用户裁决。

## Main E2E

```yaml
mode: required
```

TSREF-010 按 [联测指南](../../../../testing/guides/transcript-store.md) 将双内核工作台接入真实宿主与受控驱动，复验 TSREF-008、009 和单订阅超限恢复。TSREF-007 从真实客户端经 Hello、授权、节点到临时 SQLite 和对象目录，穿过断线、补齐、回退和重启。隔离测试数据根、租约及监听端口，退出核查子进程、句柄、临时文件与零用户数据改写。

## Risks

长事务导致 WAL 增长，超时须显式重读。真实凭据和平台缺失不得以模拟通过替代，性能需记录基线与原始采样。

## Handoff

交接本目录六份产物、AGENTS.md、openspec/config.yaml 与角色规则。先证明旧故障可复现再修，WP5 完成后确认 git diff --check、git status 干净和 git rev-parse HEAD，保留 2.1 未勾选并停手。复验绑定新提交，未获授权不发布。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| QA-01 | R1 Spec/QA | major | ea934a25 规划稿 | 展示登记误阻断执行 | 规划修订 | closed | 原提出者复核通过，TRNS-029 双屏障 |
| QA-02 | R1 Spec/QA | blocker | ea934a25 规划稿 | 契约生成与消费方漏列 | 规划修订 | closed | 原提出者复核通过，WP1/2 与 TSREF-001 |
| QA-03 | R1 Spec/QA | major | ea934a25 规划稿 | 续读字段、错误与旁路范围 | 规划修订 | closed | 原提出者复核通过，协议增量与 TSREF-001 |
| R1-Tech-01 | R1 Tech/Sec | major | ea934a25 规划稿 | 幂等重试可能返回失效内容 | 规划修订 | closed | 原提出者复核通过，TSREF-002 逐等待者复核 |
| DQA-01 | 交付 R1 Spec/QA | major | 3fd3db10 | 旧代际续读失效后停订 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| DQA-02 | 交付 R1 Spec/QA | major | 3fd3db10 | 长文预览收到追加后丢失详情 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| DQA-03 | 交付 R1 Spec/QA | major | 3fd3db10 | 旧页缺少边界证据仍推进订阅 | c0f07ec5、f239dd8f | closed | 原审查者核销，独立 R2 通过 |
| DQA-04 | 交付 R1 Spec/QA | blocker | 3fd3db10 | 缺口测试混合多种失败条件，无法检出判断缺失 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| TS-DT-01 | 交付 R1 Tech/Sec | major | 3fd3db10 | 控制槽耗尽或确认失败可能误报排空 | c0f07ec5、f239dd8f、6c4678cb | closed | 原审查者核销，独立 R2 通过 |
| TS-DT-02 | 交付 R1 Tech/Sec | major | 3fd3db10 | 旧库首次回退后未清待决意图 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| TS-DT-03 | 交付 R1 Tech/Sec | major | 3fd3db10 | 旧大正文和差异缺少可用分段 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| TS-DT-04 | 交付 R1 Tech/Sec | major | 3fd3db10 | 换代后仍按原代际重试，与 DQA-01 共修 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| TS-DT-05 | 交付 R1 Tech/Sec | major | 3fd3db10 | 旧缺口回写活动代际使新历史不可见 | c0f07ec5 | closed | 原审查者核销，独立 R2 通过 |
| IT-01 | 交付 R1 tester | major | 3fd3db10 | 同键重试和在途合并缺少逐等待者授权验证 | c0f07ec5 | closed | 独立 tester 增量复测通过 |
| IT-02 | 交付 R1 tester | major | 3fd3db10 | 双屏障与拥塞期主子交错和审批缺少联合验证 | c0f07ec5 | closed | 独立 tester 增量复测通过 |
| IT-03 | 交付 R1 tester | major | 3fd3db10 | 缺少主子第三页中断、继续和旧页迟到的双内核验证 | c0f07ec5 | closed | 独立 tester 增量复测通过 |
| DTL-01 | 追加 R1 reviewer | major | 2242e1b9 | 用户消息编辑误用预览，行内可读引用原长为零 | 65f6c043、88728c29 | closed | 原审查者核销，独立 tester 核对读全和预算及宿主五个边界 |
| DTL-02 | 追加 R2 reviewer | major | 88728c29 | 回退后未确认历史及订阅恢复就重发 | 8de8beb2 | closed | 原 R2 同会话增量核销，独立 tester 确认八类失败均零重发 |
| HOST-TECH-01 | 联测 R1 Tech/Sec | major | 29f9e7f3 | 超长订阅标识使滞后通知超限并波及其他订阅 | 2558c6e9 | closed | 原审查人核销，实测最坏通知边界、关联拒绝与同连接对照流 |
| HOST-QA-01 | 联测 R1 Spec/QA | major | 29f9e7f3 | 被拦截的回显长度只有修复前基线 | 2558c6e9 | closed | 原审查人核销，两内核按订阅和事件号在实际投递前测量 |
| HOST-QA-02 | 联测 R1 Spec/QA | blocker | 29f9e7f3 | 续订后回放可能掩盖补页未应用 | 2558c6e9 | closed | 原审查人核销，首次历史未就绪后才触发标记，核验补页、续订发出时页面内容与后续实时帧 |
| HOST-R2-QA-01 | 联测 R2 Spec/QA | major | 2558c6e9 | 旧页可能不含等待期标记，无法证明断开和换代后未应用 | a12739a5 | closed | R2 原审查人增量核销，投递前核实旧页恰含一个标记，投递后页面未显示且无续订 |
| VQA-01 | Vue 合并 R1 双视角 | major | a403a27c | 局部恢复错误标记普通子历史已加载 | 4a256a44 | closed | 子首读被打断后可重试或重开，迟到页无效 |
| VQA-02 | Vue 合并 R1 双视角 | major | a403a27c | 范围外待决误判缺口 | 4a256a44 | closed | 按必要轮次核对，保留未变化待决 |
| VQA-03 | Vue 合并 R1 Spec/QA | major | a403a27c | 显式强度失效后静默省略 | 4a256a44 | closed | 不再支持时保稿并停止重发 |
| VTECH-03 | Vue 合并 R1 Tech/Sec | major | a403a27c | 普通主子续读复用过期位置 | 4a256a44 | closed | 失效从可靠起点重读，临时错误保留位置 |

## Verification Results

用户授权仅修正四条本地提交的标题范围。下列历史记录仍用执行时的提交标识，逐次核对 Git 树相同，对应关系如下。

| 原提交 | 同树提交 |
| --- | --- |
| 2242e1b9 | 5534e041 |
| d84a7542 | 217b2900 |
| 65f6c043 | 6f0ced89 |
| 88728c29 | 33d0f0d4 |
| 8de8beb2 | 2d4171fb |
| a01cc5be | 4dcdaf12 |
| 29f9e7f3 | bcba5f31 |
| 2558c6e9 | b77f58dd |
| a12739a5 | 7d7937a2 |
| 10f2a881 | e535c3de |
| af988da1 | fbbadac8 |

首次整仓通过的受测提交为 `6c4678cb846751397470d2b10407bbfa27a04c51`，分支 `codex/transcript-store-refactor`，Windows 本机。独立 tester 使用 `target/verify` 构建，日志在 `testing/runs/refactor-transcript-store/6c4678c/`。首次提交及增量复测分别保留在同级 `3fd3db1/`、`c0f07ec/` 和 `f239dd8/`。详见[自测证据](../../../../testing/evidence/transcript-store.md)和[复测指南](../../../../testing/guides/transcript-store.md)。

独立 tester 执行 `npm run build:rust` 与 `CI=1 npm run check` 均退出 0，默认构建保留两处既有警告。前端静态测试 12 项、单测 195 项、Chromium 和 WebKit 共 130 项通过，无重试。Rust 库及二进制阶段 543 项通过、1 项忽略，工作区测试阶段 846 项通过、27 项忽略，文档测试 19 项通过。各阶段存在重复用例，不合计。另显式执行 TS-DT-01 八项及 TSREF-007 均通过。

2026-12-14 追加复验以 `8de8beb2bde12c419ad88a47c67e0de6abadc37d` 为客户端受测提交。独立 tester 执行 `CI=1 npm run check:web` 退出 0，静态测试 12 项、单测 221 项、双内核 208 项均通过，无重试。使用 Windows 真实工作台与受控内存宿主。Rust 代码与 `88728c29` 相同，沿用其独立宿主回归 32 项及另行执行的 TSREF-007。浏览器与真实宿主分开验证，未将两者串联，未重跑完整跨端工程检查。日志在 `testing/runs/refactor-transcript-store/` 下的 `88728c2/` 和 `8de8beb/`。

独立 tester 在 Windows 干净提交 `a12739a5bc93c60f59c0baa2bb457744e53cd9d6` 按联测指南复跑，Chromium、WebKit 各 18 项工作台用例和 4 项协议用例，合计 44 项零重试通过。Rust 专项 2 项、客户端传输单测 11 项通过。日志在 `testing/runs/refactor-transcript-store/a12739a/`。真实 HeadlessHost、控制面、SQLite 和受控驱动进程通过测试桥连接工作台。桌面壳通信由桥适配，迟到响应由桥调度，部分失败和畸形响应由测试注入。未运行原生 Tauri 壳、真实模型或全仓工程检查。本轮结果补充此前分开执行的验证。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRNS-029、TRNS-030 | 独立 tester | c0f07ec5 | passed | 控制准入前无派发，展示暂停期间主子保序，审批只生效一次，登记失败重开有缺口 |
| TSREF-002 | 独立 tester | c0f07ec5、6c4678cb | passed | 同键重试和跨连接等待者通过撤权、删除、换代、缺口专项。9c8842f6 仅追加门禁记录，另以相同产品源码在宿主适配器实测 28.183 秒可续读、31.992 秒释放及 136380272 字节 WAL 压力，旧主子位置与旧页交付复核均要求重读，新位置可续读。见本地 `probe.log`，压力探针未走网络 |
| TSREF-004 | 独立 tester | f239dd8f | passed | 双内核 1280 和 390 宽度，受控宿主。中断、续读、换代迟到及首屏完整位 |
| TSREF-007 | 独立 tester | 6c4678cb | passed | 同机隔离双宿主、签名连接、真实客户端、560 项恢复、回退、故障注入重启、预览和撤权。使用受控驱动 |
| TSREF-008 | 独立 tester | 8de8beb2、a12739a5 | passed | 9 项单测、两内核各 8 项。主子重连后保持检查器打开，2 MiB 正文三次追加，遍历双段滚动窗口比对全文，旧成功和失败迟到均不污染新修订。另每内核 6 项实宿主联测，断线期间补末字节，真实预览最多 1024 B，主子新修订逐字节比对 |
| TSREF-009 | 独立 tester | 88728c29、8de8beb2、a12739a5 | passed | 16 项单测、两内核各 20 项。取全原文后填稿，身份或实际发送预算不符时零回退零重发。真实宿主另验 4096、4097、5000、16384、16385 字节。另每内核 5 项实宿主编辑及下行恢复组共享的预算检查，确认后按驱动摘要核对完整输入 |
| TSREF-010 | 独立 tester | a12739a5 | passed | 每内核 4 项协议、7 项预算与恢复，另含上述 008、009 联测。262143、262144 B 请求分别实测 262337、262338 B 回显，未下发超限帧。仅暂停目标订阅，补页应用后续订。原文完整，恢复无额外提交或执行。超时、缺口、断开和换代未误报恢复 |
| DTL-02 | 独立 tester | 8de8beb2 | passed | 1 项单测、两内核各 11 项。回退后刷新失败保留未发稿，不覆盖已有草稿，空历史正确续订后仅发送一次 |
| TRNS-038 | 独立 tester | 6c4678cb | not-run | 缺获准的脱敏真实负载及对应界面首屏和工作集测量。早期合成数据不替代 |
| TSREF-006 | 独立 tester | 6c4678cb | not-run | 无专用测试账号与模型回合授权，未调用真实模型 |

### Vue 主线合并复验

合并 e20b27c2 后，Windows 独立 tester 在 a403a27c 执行 npm run check:web 通过，双内核 501 项首轮通过，WebKit VPRD-002 自动重试通过。真实宿主第一轮 WebKit 一项创建页面失败，第二轮完整 46/46 通过。Rust 专项 TSREF-007、009、010 共 4 项通过。最终修复未改 Rust 和构建配置。

最终独立验收提交 c9a13e6617d5f2f0ebb551ba218b066ccfe6228d。前端静态测试 17 项、单测 541 项、生产构建测试 2 项通过。双内核定向回归 172/172（含 VPRD-002 六项）、真实宿主 46/46 均零重试。 两位原审查人核销，独立 R2 双视角均无新增问题。日志位于 `testing/runs/refactor-transcript-store/` 下各受测提交目录。

工作台使用 UUID 标识，真实请求 262138、262143、262144 B 分别对应 262338、262343、262344 B 候选回显。超限不下发，恢复期间仅目标订阅暂停，补齐后续订，无重复执行。采用 Windows 真实宿主、测试通信桥和受控驱动，未调用真实模型或运行原生桌面壳。前表两项 not-run 已按用户确认移交后续变更。macOS、Linux 未在本机运行，合入要求 PR 的三平台 CI 通过。
