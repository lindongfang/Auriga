# Plan

## Execution Model

基线 0a0d5aec。独立 tester 设计验收，coder 修复，reviewer 审查。skip_specs 已有协议约束，无规格增量。

## Parallel Assessment

主入口与审阅共用同一函数，串行开发，固定提交后并行验收与复核。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 SC2 | 无 | coder | clients | 生产修复与重启回归 | PV2 |
| WP2 | SC1 SC2 | WP1 | tester、reviewer | testing/runs/fix-inspector-request-ids、当前变更 | 验收与复核 | PV1 PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 统一命令请求号 | PV2 |
| 2 | WP2 | 干净提交 | PV1 PV2 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change fix-inspector-request-ids 与 npm run check:spec | 单变更与全仓规格 |
| PV2 | 根目录 npm run check:web | 静态、构建、单测与双内核工作台 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 请求键 [Lens-Frontend] 重载 [Lens-Security] 随机源 [Lens-Governance] 用例 | PV1 与无高危 | passed | 0a0d5aec，PV1 通过，R1 零发现 |
| 集成交付门禁 | 独立 reviewer 和 tester | [Lens-Contract] 原帧重发 [Lens-Frontend] 两入口 [Lens-Security] 无弱降级 [Lens-Governance] 证据 | 独立验收与检视通过 | passed | ecee9bdb950b4083c829264869337a11dc591c5c，R1 零高危，独立验收通过 |

## Main E2E

```yaml
mode: required
```

生产工作台入口双内核验证实际文件读取命令，另由生产加载器和跨重载保留的受控窗口验证新正文与异参读取。

## Risks

模拟窗口仅验证客户端行为，不替代节点集成。后端无变更。

## Handoff

交接干净分支提交与当前变更，日志限 `testing/runs/fix-inspector-request-ids/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| IID-001、IID-002、IID-003 | tester | ecee9bdb950b4083c829264869337a11dc591c5c | passed | 独立复验审阅模型 13 项通过，Chromium 与 WebKit 各 1 项无重试通过。受控窗口验证同参重读新版和异参取不同文件。 |
| PV1、PV2 | coder | ecee9bdb950b4083c829264869337a11dc591c5c | passed | 单变更、全仓规格与 npm run check:web 通过，194 项单测，浏览器 123 项首轮通过、WebKit 设置弹窗 1 项重试通过。Windows 受控传输，未验证真实节点和其他操作系统。 |
