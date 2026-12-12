# Plan

## Execution Model

本地 codex/vue-workbench 串行开发。Windows 基线 c5ebe14a 检出干净，新增规划文档后按锁文件安装，npm run build:web 成功，旧 JS 分块大于 500 kB。生产与预览分目录，不触碰本机用户数据。

## Parallel Assessment

构建和检查共享配置，先固定入口再接规则和回归。交付验收和检视由两个独立会话并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 双入口与回归 | none | coder | clients/、.github/workflows/ci.yml、README.md、docs/、openspec/changes/add-vue-workbench-foundation/ | 预览、工具链、隔离检查和验收代码 | npm run check:web |
| WP2 | 同版本交付检查 | WP1 | tester、reviewer | openspec/changes/add-vue-workbench-foundation/plan.md、testing/runs/add-vue-workbench-foundation/ | 独立证据和审查结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定双入口及回归 | PV1、PV2 |
| 2 | WP2 | 绑定开发提交 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change add-vue-workbench-foundation 与 npm run check:spec | DESK-006、DESK-015、DESK-016、DESK-017、DESK-018、DESK-019 映射和规格通过 |
| PV2 | 根目录 npm run check:web，核对三平台 CI 及 npm run build:rust | DESK-006 旧回归与三平台编译，DESK-015 构建互不改写，DESK-016、DESK-017 正反例，DESK-018、DESK-019 双内核释放与零副作用 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 双入口 [Lens-Security] 扫描与隔离 [Lens-Governance] 覆盖 | PV1 通过且无未闭环高危 | passed | R1 一轮通过，0 findings。基于 c5ebe14a 工作区六份制品与 PV1 通过记录，按重构首批范围、编码规范和双入口验证指南复核 DESK-006、015–019，覆盖旧入口保留、构建隔离、扫描反例、双内核卸载与零副作用。仅放行编码。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 交互释放 [Lens-Security] 依赖与产物 [Lens-Platform] 双内核及 CI | 同提交通过验收与检视，高危闭环 | pending | 待开发提交 |

## Main E2E

```yaml
mode: required
```

## Risks

单机结果无法证明三平台通过，未执行项单列。构建目录互相覆盖会破坏回退基线。

Windows 用 16 个并发进程时旧入口 WKBN-020-B 首轮 WebKit 超时，单进程复测三次通过。本机默认并发设为 4，CI 沿用原比例，未放宽断言。根因未确定。

## Handoff

Windows 开发自测使用 Node 22.20.0，按 clients 锁文件重装后 npm run check:web 通过（187 项单测、122 项双内核测试），日志见 `testing/runs/add-vue-workbench-foundation/check-web-final.log`。前端 npm audit 报告 0 项已知漏洞。新增直接依赖为 MIT 或 ISC，锁文件含三平台原生可选包。未实测 macOS、Linux、真实宿主或回退。

开发完成后保留集成任务未勾选，交接干净分支提交与执行环境。独立验收按 tests.md 在隔离目录重跑。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VW-R1-01 | reviewer | major | 032e39cb | 模板属性编译后可注入 | 969d734e | closed | 原提出者增量核验通过 |
| VW-R1-02 | reviewer | major | 032e39cb | 整模块可取得原始端口 | 969d734e | closed | 原提出者增量核验通过 |
| VW-R1-03 | reviewer | major | 032e39cb | 组件事件未计次 | 969d734e | closed | 原提出者增量核验通过 |
| VW-R1-04 | reviewer | major | 032e39cb | 旧服务可能复用 | 969d734e | closed | 原提出者增量核验通过 |
| T-01 | tester | major | 032e39cb | macOS 缺少双内核检查 | 969d734e | closed | 原提出者增量核验通过 |
| T-02 | tester | major | 032e39cb | 转导出和类型查询漏报 | 969d734e | closed | 原提出者增量核验通过 |
| T-03 | tester | major | 032e39cb | 监听别名及颜色规则漏报 | 969d734e | closed | 原提出者增量核验通过 |
| VW-R2-01 | reviewer | major | 969d734e | 模板表达式的动态导入未进入依赖图 | — | open | 待 R2 增量核验 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DESK-006 | tester | — | not-run | 基线构建不代替集成验收 |
