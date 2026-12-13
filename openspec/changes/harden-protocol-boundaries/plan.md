# 协议边界实施计划

## Execution Model
单分支串行开发，独立 tester 定义验收，独立 reviewer 先审方案，集成后两者并行检验同一提交。

## Parallel Assessment
协议类型、测试及跨包调用共享变更，串行合入。集成只读审查可与验收并行。

## Work Packages
| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC5 | none | coder | crates/ clients/ schemas/ docs/ | 协议、调用方、生成物、回归和文档 | PV1 PV2 PV3 |
| WP2 | 集成验收与审查 | WP1 | tester / reviewer | testing/runs/ openspec/changes/harden-protocol-boundaries/ | 锁定提交与结论 | PV1 PV2 PV3 |

## Merge Order
| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 原子迁移公共类型 | PV1 PV2 |
| 2 | WP2 | 对同一提交验收 | PV3 |

## Project Verify
| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo test -p auriga-protocol --locked` 和 `npm --prefix clients run check:static` | PROT-053 PROT-054 PROT-058 脱敏、样本、生成与类型一致 |
| PV2 | 根目录 `cargo test -p auriga-node --all-features --test read_only_extensions --test workspace_dependency_rules --locked` 及关联包定向测试 | PROT-055 PROT-056 PROT-057 拒绝无副作用、授权边界与附件 |
| PV3 | 根目录 `cargo fmt --all --check`、`npm run check:spec`、`git diff --check` | 格式、规格与门禁 |

## Code Review
| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 未知值与生成物 [Lens-Security] 授权与令牌 [Lens-Governance] 依赖 | verify-suite 和 check:spec 通过且无有效高危 | passed | R1 独立 reviewplan 核对六份产物及 PROT-053–058，结构与全仓规格通过，零发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 样本与兼容 [Lens-Security] 无副作用与授权 [Lens-Governance] 依赖 | 独立验收通过且高危闭环 | pending | 待提交 |

## Main E2E
```yaml
mode: required
```
真实节点使用临时数据目录，以本机所有者握手协商扩展功能，经指令入口验证拒绝、状态与重启，关闭节点并回收临时目录。

## Risks
ts-rs 已有 serde(other) 警告，逐字校验生成结果与类型断言。当前仅 Windows 可实测。

## Handoff
交付干净本地分支 SHA、上述执行范围与本变更目录，不传开发对话。原始记录在 `testing/runs/harden-protocol-boundaries/`。

## Findings
| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results
| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
