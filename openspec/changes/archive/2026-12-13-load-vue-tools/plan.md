# Plan

## Execution Model

基线 b737b8e3，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

工具卡片与分段读取共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 工具卡片与分段读取 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/load-vue-tools/ | 会话与回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/load-vue-tools/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change load-vue-tools 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VTOOL-001、VTOOL-002 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | b737b8e3 与六产物，独立 R1 和 PV1 通过，无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 分段协议 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 478ccc390288123e97fb02dc65c6bcd4febe4115 独立验收与 R1 → R2 (clean-pass) |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验通过静态 19、单测 618、构建 2、双内核 502（旧入口备用 14173）。Red Check 在测试进程移除工具原消息身份校验，VTOOL-002 如期失败，正常用例通过。证据在 `testing/runs/load-vue-tools/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VTOOL-R1-01 | reviewer | major | d6cdbd2a | 已知总长时短段可能越过上限 | 478ccc39 | closed | 同时限制资源、页内和单段长度，独立复验与 R2 通过 |
| T-VTOOL-01 | tester | major | d6cdbd2a | 首段 1 字节可多读 1 字节 | 478ccc39 | closed | 9 组边界独立复验，截断提示正确 |
| VTOOL-R1-02 | reviewer | major | d6cdbd2a | 缺少等待回执中撤权与替换的回归 | 478ccc39 | closed | 补充跨节点切换、同键换代与撤权，独立增量与 R2 通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VTOOL-001 | tester | 478ccc390288123e97fb02dc65c6bcd4febe4115 | passed | 主子工具摘要、密度、分组与原文 |
| VTOOL-002 | tester | 478ccc390288123e97fb02dc65c6bcd4febe4115 | passed | 字节续读、上限、迟到与重试 |

独立 tester 在 d6cdbd2a 通过 PV1、静态 19、单测 618、构建 2、双内核 502，另复现 T-VTOOL-01。478ccc39 开发增量通过静态、单测 84、候选构建和双内核 56，独立增量 PV1、单测 18、构建 2、双内核 72 与 9 组边界复验通过。见 `testing/runs/load-vue-tools/tester-*.log`，模拟桥不覆盖真实驱动、宿主、远程代理与三平台实机。
