# Plan

## Execution Model

以 04e5d6d1 的独立工作树为基线。tester 单独设计用例，reviewer 独立审查，coder 在编码前门禁通过后实施。

## Parallel Assessment

配置判断与模拟回包共享契约，串行实现。交付验收与只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 全部场景 | 无 | coder | clients/apps/desktop-workbench/src/workbench/settings、clients/apps/desktop-workbench/src/workbench/mock-transport.ts、clients/tests | 配置逻辑与回归 | PV1、PV2 |
| WP2 | 独立集成门禁 | WP1 | tester、reviewer | testing/runs/align-harness-settings-source | 验收结论与检视 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定配置请求与交互 | PV1、PV2 |
| 2 | WP2 | 同提交验证 | 复验发现项 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 npm run check:spec，npm --prefix clients run check:static，npm --prefix clients run test:unit -- workbench-settings-command | WHS-001、WHS-002 全绿 |
| PV2 | 根目录 npm run build:web，npm --prefix clients run test:e2e -- --grep "508\|P3-FE1\|WKBN-034" | WHS-003、WHS-004 双内核通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] [Lens-Contract] 来源与可选字段、只读保护 | verify-suite 与 check:spec 通过且高危闭环 | passed | R1 独立审查六产物，双校验通过，无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] [Lens-Contract] 请求真实性、双内核、移除守卫 | 独立验收通过且高危闭环 | passed | R1 独立检视零发现，独立验收通过，受测 cc289d1daf6b080b25ad33d49d0c481547aa3347 |

## Main E2E

```yaml
mode: required
```

工作台预览进入设置，独立浏览器上下文和内存传输，端口 4173 不复用已有服务，结束核对回收。

## Risks

浏览器缺失记 not-run。模拟测试不证明真实 Harness 下行。

## Handoff

干净分支 codex/508-integration-source-ui 固定 SHA，独立会话按本目录和仓库角色规则执行 PV1、PV2 与差异审阅。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

受测 `cc289d1daf6b080b25ad33d49d0c481547aa3347`，Windows，Node 22.20.0，Playwright 1.65.2。独立 tester 的 PV1、PV2 均退出 0，独立 reviewer R1 无发现。开发自测另通过全前端单测 182 项。修复前 Chromium 在 agy 目录请求捕获多余来源和推荐参数，修复后通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WHS-001 | tester | cc289d1daf6b080b25ad33d49d0c481547aa3347 | passed | 目录字段省略与自定义校验 |
| WHS-002 | tester | cc289d1daf6b080b25ad33d49d0c481547aa3347 | passed | 同轨来源、旧节点与移除矩阵，定向单测 16/16 |
| WHS-003 | tester | cc289d1daf6b080b25ad33d49d0c481547aa3347 | passed | 两内核添加、保存、显式清空与移除 |
| WHS-004 | tester | cc289d1daf6b080b25ad33d49d0c481547aa3347 | passed | 两种远程身份零管理命令，含回归共 10/10 |

独立验收首次 4173 端口冲突，切换 45173 后完成并回收。日志在 `testing/runs/align-harness-settings-source/accept/`。另由开发者双内核展开远端 Pi 检查只读。真实浏览器使用模拟宿主，未跑真实 Harness 下行。无待关闭问题。
