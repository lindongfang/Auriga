# Plan

## Execution Model

a51b6d78 干净分支基线。独立 tester 起草连接及展示用例，单写者串行实施。无真实用户数据。

## Parallel Assessment

候选和协议接线串行开发。独立验收及只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 候选操作与历史 | none | coder | clients/、testing/guides/vue-workbench.md、docs/plans/frontend-refactor/mapping.md、openspec/changes/manage-vue-sessions/ | 候选、桥、回归和指南 | PV1、PV2、PV3 |
| WP2 | 独立验收及交付审查 | WP1 | tester、reviewer | testing/runs/manage-vue-sessions/ | 证据摘要及问题清单 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选接线 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change manage-vue-sessions 及 npm run check:spec | 映射和规格通过 |
| PV2 | 根目录 npm run check:web | VSMS-001、VSMS-002、VSMS-003、VSMS-004、VSMS-005、VSMS-006、VSMS-007 三入口、隔离、权限、回收及双内核回归通过 |
| PV3 | 根目录按 testing/guides/vue-workbench.md 的候选步骤使用隔离目录构建并执行 auri-desktop | VSMS-008 Windows 尝试宿主验证，启动和管理入口分别记录，未执行项说明限制 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 权限与代际 [Lens-Harness] 零覆写 [Lens-Frontend] 入口隔离 | PV1 通过且高危闭环 | passed | R1 独立复核 a51b6d78 基线上的六份制品，PV1 两项复跑通过。对照桌面工作台规格、生成协议类型、Harness 和前端状态规范，核对连接授权与迟到回执、历史代际、建会话零覆写、三入口隔离及双内核用例，无 blocker 或 major。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 重连和授权 [Lens-Harness] 禁止预热 [Lens-Frontend] 构建边界与界面 | 同提交独立验收通过且高危闭环 | passed | 861655d71d7666df19b7965beb30e51f6c83da68，R1 -> R2 (clean-pass)，原审查者和 tester 复核通过 |

## Main E2E

```yaml
mode: required
```

## Risks

测试替身不代替真实宿主。真实远端、其他平台及驱动未验证时保留旧生产。

## Handoff

Windows 开发验证 check:web 通过，17 项边界、241 项单测、2 项构建、148 项双内核。WebKit 鼠标打开确认框时触发按钮未获焦，导致 Esc 还焦失败。打开前显式聚焦触发按钮，宽窄窗两内核 8 项复验通过。日志位于 testing/runs/manage-vue-sessions/。

隔离空宿主以 Windows 可访问性树核实只读本机在线、空列表，点击管理会话后新建入口与空列表可见，返回摘要成功，窗口关闭且宿主停机。实机初测后还调整了弹窗焦点和快照空态，最终提交另交独立复核。写入和历史均使用测试替身，未使用真实驱动、用户记录、远端或其他平台。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VSMS-DEV-01 | coder / reviewer | major | f7a2fc3e | 重启后冷会话的摘要回退代际误挡历史 | 861655d7 | closed | 新增冷会话正例先失败，修复后通过，续页单独验证换代拒绝 |
| VSMS-R1-02 | reviewer | major | f7a2fc3e | 连接替换用例缺少页面级迟到交付 | 861655d7 | closed | 补充重连后旧成功与失败、跨节点迟到读取及空配置 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VSMS-001 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 启用配置、空配置、取消及零覆写 |
| VSMS-002 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 改名、归档、恢复和删除确认 |
| VSMS-003 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 同键重连及跨节点迟到回执 |
| VSMS-004 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 冷历史及分页合并 |
| VSMS-005 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 快照缺口、换代和空快照 |
| VSMS-006 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 双内核宽窄窗管理闭环 |
| VSMS-007 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | 双内核历史及阅读锚点 |
| VSMS-008 | tester | 861655d71d7666df19b7965beb30e51f6c83da68 | passed | Windows 隔离空宿主管理入口及返回，沿用 f7a2fc3e |

独立验收在 f7a2fc3e 全量通过 17 项边界、241 项单测、2 项构建、148 项浏览器回归及 Windows 空宿主。861655d7 修正历史代际并加强重连验证，独立增量通过 18 项管理单测、候选构建、14 项双内核管理测试。其余沿用首次验收。日志见 testing/runs/manage-vue-sessions/。未执行真实写入、真实驱动、远程设备或 macOS、Linux 实机。
