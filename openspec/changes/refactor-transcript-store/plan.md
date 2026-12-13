# Plan

## Execution Model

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
| PV3 | 根目录 npm run check:web | WKBN-002、TSREF-003、TSREF-004 在单测及 Chromium 和 WebKit 对应路径无漏项 |
| PV4 | 根目录依 tests.md 各入口独立运行 TRNS-038、TSREF-006、TSREF-007 | 性能达标，实机线缆、授权和重启证据完整，缺环境记 not-run |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 文件与线程 [Lens-Contract] 续读 [Lens-Security] 撤权 [Lens-Frontend] 应用进度 [Lens-Governance] 验收真伪 [Lens-Harness] 缓存 | PV1 通过且六份产物审查收敛 | passed | ea934a25 上六份规划产物，PV1 通过。R1 四项原提出者核销，R1 -> R2 (clean-pass)，独立 Tech/Sec、Spec/QA 均零新增问题 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 句柄 [Lens-Contract] 帧与代际 [Lens-Security] 对象 [Lens-Frontend] 主子恢复 [Lens-Governance] 红测与实测 [Lens-Harness] 零覆写 | 同一干净 SHA 独立验收通过且有效高危闭环 | pending | 待实施 |

两道门禁分别执行 R1，独立提出者核销，有有效 blocker 或 major 才进入唯一一次 R2 冷审。R2 局部遗漏同会话复核，结构性错误停手交用户裁决。

## Main E2E

```yaml
mode: required
```

TSREF-007 从真实客户端经 Hello、授权、节点到临时 SQLite 和对象目录，穿过断线、补齐、回退和重启。隔离测试数据根、租约及监听端口，退出核查子进程、句柄、临时文件与零用户数据改写。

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

## Verification Results

尚无受测集成提交，产品验收均为 not-run。原始日志仅存本地 `testing/runs/refactor-transcript-store/`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TSREF-007 | 独立 tester | 未形成 | not-run | 等待实现 |
