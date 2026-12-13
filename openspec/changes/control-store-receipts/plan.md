# Plan

## Execution Model

基线为干净的 codex/control-store-receipts 分支 8115a12a。coder 串行开发与自测。独立 tester 编写测试设计并验收。两位不继承开发上下文的 reviewer 分别审查技术安全与规格验收。遵循 openspec/config.yaml 的两道门禁与 R1、必要时唯一 R2 收敛规则。

## Parallel Assessment

WP1 至 WP3 共用协议类型、端口与宿主测试，按顺序修改。WP4 在固定提交上并行只读检视与隔离验收。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 SC3 静默复现和唯一回执 | none | coder | crates/protocol、crates/control-plane、crates/node、crates/desktop/tests、clients、schemas/protocol/v1、docs | 红测、契约、docs/architecture/protocol.md 和消费端 | PV2 PV3 |
| WP2 | SC2 SC4 类型化存储与迁移 | WP1 | coder | crates/control-store、crates/control-plane、crates/node、Cargo.lock、docs | v8、扩展事务、异常与主体校验 | PV2 |
| WP3 | SC4 恢复、删除和跨节点 | WP2 | coder | crates/node、crates/control-store、clients、docs | 隔离恢复及生命周期测试 | PV2 PV3 PV4 |
| WP4 | SC1 至 SC4 集成验收 | WP3 | tester、reviewer | testing/runs/control-store-receipts、openspec/changes/control-store-receipts | 证据及结论 | PV1 PV2 PV3 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先确认污染与线缆 | PV2 PV3 |
| 2 | WP2 | 依赖精简类型 | PV2 |
| 3 | WP3 | 依赖数据库版本 | PV2 PV3 |
| 4 | WP4 | 固定干净快照 | PV1 至 PV4 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `node testing/suites/verify-suite.mjs --change control-store-receipts` 和 `npm run check:spec` | 单变更与全仓均退出 0 |
| PV2 | 根目录 `cargo test -p auriga-control-store -p auriga-control-plane -p auriga-protocol -p auriga-node --locked` | SESS-025、SESS-026、PROT-026、PROT-030、PROT-036、SESS-029、SESS-030、CSTR-011 至 CSTR-016，按 tests.md 核对真实入口和断言 |
| PV3 | 根目录 `npm run check:web` | PROT-061 类型、单元、Chromium 与 WebKit 均通过 |
| PV4 | 根目录 `npm run check` 和 `npm run build:rust` | 全量检查与构建，分平台记录缺口 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 备份锁 [Lens-Contract] 回执字段 [Lens-Security] 主体与脱敏 [Lens-Frontend] 订阅 [Lens-Governance] 单向依赖 [Lens-Harness] 静默 | PV1 通过，六产物无未闭环高危 | passed | 8115a12a 上六份规划，PV1 14 例通过，R1 四项闭环，R1 -> R2 (clean-pass) 零新增高危 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 资源 [Lens-Contract] 生成物 [Lens-Security] 恢复与并发 [Lens-Frontend] 乱序 [Lens-Governance] 证据 [Lens-Harness] 无重复派发 | 必需验收通过与检视收敛 | pending | 待锁定提交 |

## Main E2E

```yaml
mode: required
```

真实宿主经 Hello、订阅、静默、改名与重启进入 SQLite，双临时目录分别恢复，确认原库保留、连接与子进程关闭、临时锁释放。桌面双内核验证迟到回执。

## Risks

旧错误缺命令类别，保守保留冲突保护。未具备平台或驱动环境记 not-run，不以模拟代签。

## Handoff

向独立角色提供本分支干净提交、AGENTS.md、openspec/config.yaml、角色文件、本变更目录和 PV 入口。只读受测代码，日志限 testing/runs/control-store-receipts/，主执行者回填摘要。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| TS-01 | R1 Tech/Sec | minor | 8115a12a 规划 | 取消响应遗漏 accepted | 规划修订 | closed | 原审查者 R1 增量核验通过 |
| QA-01 | R1 Spec/QA | major | 8115a12a 规划 | 配对批准须保留实际角色 | 规划修订 | closed | 原审查者 R1 增量核验通过 |
| QA-02 | R1 Spec/QA | blocker | 8115a12a 规划 | WP1 写范围不完整 | 规划修订 | closed | 原审查者 R1 增量核验通过 |
| QA-03 | R1 Spec/QA | major | 8115a12a 规划 | 配置测试仍读取回执摘要 | 规划修订 | closed | 原审查者 R1 增量核验通过 |
| IT-01 | R1 Tech/Sec | major | c3807df | 初读覆盖订阅 | 待锁定 | open | 待增量核验 |
| IT-02 | R1 Tech/Sec | major | c3807df | 载荷身份未与清单核对 | 待锁定 | open | 待增量核验 |
| QA-I01 | R1 Spec/QA | major | c3807df | 初读顺序与桌面实测 | 待锁定 | open | 待增量核验 |
| QA-I02 | R1 Spec/QA | major | c3807df | 分叉两端硬删除重放 | 待锁定 | open | 待增量核验 |
| AT-01 | tester | major | c3807df | 双内核乱序与未知结果 | 待锁定 | open | 待复测 |
| AT-02 | tester | major | c3807df | 真实双宿主、恢复与删除 | 待锁定 | open | 待复测 |

## Verification Results

首轮受测 c3807df，未关闭问题见 Findings。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | tester | c3807df | blocked | Windows 专项 301 项通过，AT-01、AT-02 待复测 |
