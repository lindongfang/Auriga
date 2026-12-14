# Plan

## Execution Model

基线 476ab45a，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

双源与选区共用会话详情，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 文件审阅 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、testing/suites/desktop-workbench/vue-native-loop.ps1、openspec/changes/review-vue-files/ | 只读审阅、隔离和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/review-vue-files/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change review-vue-files 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VFIL-001、VFIL-002、VFIL-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 476ab45a 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 载荷与归属 | 同提交独立验收且高危闭环 | passed | c20ce2e9b95627140d9e51bef70712b8cfdcd6ed，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV1、PV2 分项通过，旧入口备用 14173，静态 18、单测 364、构建 2、双内核 232。Windows WebView2 与真实宿主读取独立临时工作区的小文件和 8,000 行中文文件，看到首行与大文件翻页入口，另验证空任务清单与模拟审批、回读、停止。未抓取原始分段请求或真实模型回合。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VFIL-R2-01 | reviewer | minor | b06f699b | src/old 合法路径误判 | c20ce2e9 | closed | R2 实测两类路径 |
| VFIL-R1-01 | reviewer | major | 3bf269b1 | 引用拒绝缺少动作测试 | b06f699b | closed | R1 复核非法行号、切换、归档与撤权 |
| VFIL-R1-02 | reviewer | major | 3bf269b1 | 焦点移走跳过搜索与选区 | b06f699b | closed | R1 复核跨焦点返回顺序 |
| VFIL-R1-03 | reviewer | minor | 3bf269b1 | 首字符 @ 丢失 | b06f699b | closed | R1 复核同名回跳 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VFIL-001 | tester | c20ce2e9b95627140d9e51bef70712b8cfdcd6ed | passed | 双源与归属 |
| VFIL-002 | tester | c20ce2e9b95627140d9e51bef70712b8cfdcd6ed | passed | 快照和差异 |
| VFIL-003 | tester | c20ce2e9b95627140d9e51bef70712b8cfdcd6ed | passed | 行号选择、归档、撤权和返回 |

独立验收 3bf269b1 全量 18 项边界、364 项单测、2 项构建、232 项双内核，另有 1 项单测和 4 项浏览器补测。b06f699b 增量 PV1、静态、365 项单测、候选构建及 72 项双内核通过。c20ce2e9 23 项单测、双入口构建和 20 项双内核通过，3184acc0 修正文档状态后 PV1 重测通过。日志位于 `testing/runs/review-vue-files/`。不覆盖真实远端、原生剪贴板及真实模型。
