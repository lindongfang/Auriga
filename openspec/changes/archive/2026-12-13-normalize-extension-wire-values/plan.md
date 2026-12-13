# 协议边界实施计划

## Execution Model
单分支串行开发，独立 tester 定义验收，独立 reviewer 先审方案，集成后两者并行检验同一提交。

## Parallel Assessment
协议类型、测试及跨包调用共享变更，串行合入。集成只读审查可与验收并行。

## Work Packages
| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC2 | none | coder | crates/protocol/ clients/ docs/ openspec/changes/archive/2026-12-13-harden-protocol-boundaries/ | 扩展状态接收、生成诊断与回归文档 | PV1 PV2 PV3 |
| WP2 | 集成验收与审查 | WP1 | tester / reviewer | testing/runs/ openspec/changes/normalize-extension-wire-values/ | 锁定提交与结论 | PV1 PV2 PV3 |

## Merge Order
| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 原子迁移公共类型 | PV1 PV2 |
| 2 | WP2 | 对同一提交验收 | PV3 |

## Project Verify
| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo test -p auriga-protocol --locked` 和 `npm --prefix clients run check:static` | PROT-060 生成无 other 警告、输出不变，类型检查通过 |
| PV2 | 根目录 `npm --prefix clients run test:unit`、`npm run build:web`、`npm --prefix clients run test:e2e -- --workers=3` | PROT-059 原始 JSON 未知事件及后续请求，双内核无回归 |
| PV3 | 根目录 `cargo fmt --all --check`、`npm run check:spec`、`git diff --check` | 格式、规格与门禁 |

## Code Review
| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 未知值与生成物 [Lens-Security] 未知项无授权含义 [Lens-Frontend] 客户端边界 [Lens-Governance] 无全局静音 | verify-suite 和 check:spec 通过且无有效高危 | passed | R1 wirepre 核对六份产物，结构和规格检查通过，零高危 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 样本与兼容 [Lens-Security] 原帧不变及畸形响应拒绝 [Lens-Frontend] 客户端边界 [Lens-Governance] 无全局静音 | 独立验收通过且高危闭环 | passed | 05327f1b 独立 wirereview R1 零发现，wireaccept 独立验收通过，无需 R2 |

## Main E2E
```yaml
mode: not-applicable
reason: no-user-surface
basis: 变更仅触及协议生成测试和传输端口，无新增界面或用户流程
alternative_checks:
  - 原始 JSON 帧经真实传输状态机
  - 双内核既有用例
```

## Risks
跳过变体可能丢失兜底，逐字校验现有文件及规范化。当前仅 Windows 可实测。

## Handoff
交付干净本地分支 SHA、上述执行范围与本变更目录，不传开发对话。原始记录在 `testing/runs/normalize-extension-wire-values/`。

## Findings
| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results
| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-059 | wireaccept | 05327f1b | passed | 传输单测 10 项，前端单测 189 项，静态、构建与双内核 114 项通过 |
| PROT-060 | wireaccept | 05327f1b | passed | 独立空目录构建，协议 41 项通过，无 other 警告，31 项兜底唯一，两份生成物逐字一致 |

受测提交 `05327f1b7a52de07a00ea826880d93dc0ef24109`，Windows PV1–PV3 退出码 0，见 `testing/runs/normalize-extension-wire-values/tester-*.log`。开发自测新增两项回归在原实现失败后转绿。使用真实共享状态机和模拟原始帧通道，未运行真实节点或 Harness。Web 构建仍有超过 500 kB 的分块提示。
