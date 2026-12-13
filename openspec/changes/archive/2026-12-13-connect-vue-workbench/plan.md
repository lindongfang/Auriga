# Plan

## Execution Model

85424660 干净分支基线。独立 tester 起草连接及展示用例，单写者串行实施。无真实用户数据。

## Parallel Assessment

候选和协议接线串行开发。独立验收及只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 候选与宿主摘要 | none | coder | clients/、testing/guides/vue-workbench.md、docs/plans/frontend-refactor/mapping.md、openspec/changes/connect-vue-workbench/ | 候选、桥、回归和指南 | PV1、PV2、PV3 |
| WP2 | 独立验收及交付审查 | WP1 | tester、reviewer | testing/runs/connect-vue-workbench/ | 证据摘要及问题清单 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选接线 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change connect-vue-workbench 及 npm run check:spec | 映射和规格通过 |
| PV2 | 根目录 npm run check:web | VCON-001、VCON-002、VCON-003、VCON-004、VCON-005、VCON-006、VCON-007 三入口、隔离、权限、回收及双内核回归通过 |
| PV3 | 根目录按 testing/guides/vue-workbench.md 的候选步骤使用隔离目录构建并执行 auri-desktop 并核对窗口 | VCON-008 Windows 尝试宿主验证，启动和列表分别记录，未执行项说明限制 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 权限与生命周期 [Lens-Frontend] 入口隔离 | PV1 通过且高危闭环 | passed | R1 核对 85424660 基线上的六份制品及 PV1 通过记录。对照宿主预握手、授权和连接代次、三入口隔离及双内核验收，增量核对同代次事件优先策略和 VCON-005 两组乱序断言，无 blocker 或 major。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 重连和授权 [Lens-Frontend] 构建边界与界面 | 同提交独立验收通过且高危闭环 | passed | e5f109e5f242d62e64ab932a61635384418d1cdf，R1 -> R2，R2 点状遗漏同会话复核通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

测试替身不代替真实宿主。真实远端、其他平台及驱动未验证时保留旧生产。

## Handoff

开发验证在 Windows 运行 check:web，17 项静态边界、220 项单测、2 项构建检查和 140 项双内核测试通过。随后补充订阅拒绝断言，23 项候选单测重跑通过。日志位于 testing/runs/connect-vue-workbench/。

独立目标目录构建真实桌面壳，在空数据目录附着本机宿主。初次 UI Automation 看到本机与空列表，未读出在线状态。补充状态无障碍名称后重编，复测可读取“会话、只读、本机、在线、暂无会话”，测试窗口关闭，隔离宿主正常停止。未执行真实远程、驱动、macOS 或 Linux 实机验证。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VCON-R1-01 | reviewer | minor | 24f16ecc | 缺少同代次旧枚举前已收到摘要及同桥重挂断言 | cf53e087 | closed | R1 和 tester 复核通过。 已补回归 |
| VCON-R1-02 | reviewer | major | 24f16ecc | 同步或异步解绑失败导致未处理错误 | cf53e087 | closed | R1 和 tester 复核通过。 两项负例先失败，见 testing/runs/connect-vue-workbench/red.log |
| VCON-R2-01 | reviewer | blocker | cf53e087 | 解绑内断言可能被捕获且集合去重 | e5f109e5 | closed | R2 和 tester 复核通过。 改为外部逐项比较全部调用并补重复记录反例 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VCON-001 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 三入口模块及产物隔离 |
| VCON-002 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 监听注册与启动屏障 |
| VCON-003 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 节点权限与同键隔离 |
| VCON-004 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 推送、列表及订阅失败 |
| VCON-005 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 换代及同代迟到枚举 |
| VCON-006 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 释放与同桥重挂 |
| VCON-007 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | 双内核候选和无桥分支 |
| VCON-008 | tester | e5f109e5f242d62e64ab932a61635384418d1cdf | passed | Windows 隔离壳本机在线及空列表 |

独立验收 在 24f16ecc 全量通过 17 项静态检查、220 项单测、2 项构建测试、140 项双内核回归及 Windows 真实宿主握手与空列表。cf53e087 增量通过 26 项候选单测、候选构建、4 项双内核用例，独立审查者注入解绑拒绝验证 4 个正常及 3 个部分注册句柄各调用一次，无未处理拒绝。开发复验 Windows 本机空列表通过。e5f109e5 仅修测试和计划，独立复测 27 项候选单测通过，其他沿用此前结论。日志位于 testing/runs/connect-vue-workbench/。未运行真实远程、驱动、macOS 或 Linux 实机。
