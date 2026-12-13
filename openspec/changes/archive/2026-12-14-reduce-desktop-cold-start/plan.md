# Plan

## Execution Model

基线 a9dea76a。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

桌面身份、附着和探针共用同一链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 启动等待与隔离 | none | coder | crates/host/、testing/evidence/vue-cutover.md、openspec/changes/reduce-desktop-cold-start/ | 启动实现与证据 | PV1、PV2、PV3 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/reduce-desktop-cold-start/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change reduce-desktop-cold-start 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 cargo test -p auriga-host --locked --features desktop-shell --test m4_desktop_multinode_and_remote_mode -- desk_010 desk_011_multinode --test-threads=1 及同参数 --test m3_desktop_shell -- desk_002 --test-threads=1 与 --lib startup 单测 | 使用候选构建和 TAURI_CONFIG，可共用 testing/runs/vue-native-loop/target |
| PV3 | 根目录 npm --prefix clients run build:candidate 后 node testing/suites/desktop-workbench/vue-startup.mjs --release | Windows 串行测量，SC1 达标 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Platform] 启动回收 [Lens-Security] 身份隔离 | 独立核验与高危闭环 | passed | startreview R1 零发现，starttest PV1 通过，基线 a9dea76a |
| 集成交付门禁 | 独立 reviewer | [Lens-Platform] 启动回收 [Lens-Security] 身份隔离 | 独立核验与高危闭环 | passed | startreview R1 零发现，starttest 验收通过，d5a3418458704b7b5e3af59bde9e009bd9e40e0a |

## Main E2E

```yaml
mode: required
```

## Risks

实机性能与 CI 启动测试分开记录。

## Handoff

a9dea76a 的 PV3 失败，冷启动中位数 1685/1786 ms，热附着 22 ms。并行与退避优化后为 1374/1478/22 ms。含退出总时长有两次超过阈值。测试环境与样本见 testing/evidence/vue-cutover.md。PV2 六项启动单测、DESK-002、010、011 及 Clippy、格式检查通过。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DCS-001 | 主会话 | d5a3418458704b7b5e3af59bde9e009bd9e40e0a | passed | 主会话在提交前使用本次产品代码运行 PV3，starttest 与 startreview 复核 testing/runs/vue-startup-short.json 数值，未独立复跑，样本本身无版本字段。 |
| DCS-002、DCS-003、DCS-004 | starttest | d5a3418458704b7b5e3af59bde9e009bd9e40e0a | passed | PV1、PV2 共 9 项启动与桌面测试通过，Windows 未见进程残留。 |
