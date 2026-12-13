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
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 样本与兼容 [Lens-Security] 无副作用与授权 [Lens-Governance] 依赖 | 独立验收通过且高危闭环 | passed | b210722e 独立 reviewdelivery R1 零发现，独立 acceptance 验收通过，无需 R2 |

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
| PROT-053 | acceptance | b210722e | passed | 普通和美化 Debug 隐藏标记，线上 JSON 无损 |
| PROT-054 | acceptance | b210722e | passed | 41 项协议测试中覆盖完整帧和零漂移，前端静态检查及 187 项单测通过 |
| PROT-055 | acceptance | b210722e | passed | 真实节点 8 项扩展测试，覆盖新旧标识拒绝、状态和投递不变、重启重放 |
| PROT-056 | acceptance | b210722e | passed | 控制面、控制存储和网关 189 项，中继 4 项，依赖 14 项 |
| PROT-057 | acceptance | b210722e | passed | 附件 19 项，桌面默认上限和多一字节、存储 64/65 字节与租约边界 |
| PROT-058 | acceptance | b210722e | passed | 全工作区所有目标编译、格式、规格与差异检查通过 |

受测版本 `b210722e4ea33a9eeff62b03771af325e007ebe7`，Windows 独立验收，PV1–PV3 退出码 0。日志见 `testing/runs/harden-protocol-boundaries/tester-*.log`。节点使用模拟驱动，未执行真实模型或 macOS、Linux 验收。以下两项后续工作不阻塞本次合入。

- **TypeScript 接收端兼容性**。PROT-054 验证了 Rust 将未来的扩展枚举字符串解码为 `Unknown` 并重新编码为 `"unknown"`。JSON Schema 允许未来字符串，生成的 TypeScript 类型仅描述规范化后的值。直接调用 `JSON.parse` 会保留原始字符串。第三方 TypeScript 客户端直连新版节点的运行时表现尚未验证。后续可用 v1 样本中的 `future_event` 和 `future_operation` 验证接收端能保留已知项、处理未知值并避免误授权。
- **契约生成警告**。`ts-rs` 仍对 `#[serde(other)]` 重复报告属性解析失败。TypeScript 和 JSON Schema 漂移检查均通过，未发现生成结果错误。后续集中处理重复警告时，应保留对其他生成异常的提示，并复跑两项漂移检查。

开发自测中原实现的令牌脱敏和未知事件用例先失败，修复后关闭生成开关复测通过。全工作区 Clippy 通过。双内核首轮 7 项失败，限制为三个并发工作进程后 114 项全通过。
