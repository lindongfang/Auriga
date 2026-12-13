# 工作区 Git 整改实施计划

## Execution Model

独立 tester 起草用例，规划者整合。两项规格检查通过后由独立双视角 reviewer 审查。门禁 passed 后交新 coder 会话串行开发、自测并提交，独立 tester 和 reviewer 不继承开发对话，按同一干净提交并行验收。有效 blocker 或 major 经原提出者销单后仅加一次冷启动 R2，结构性失败停手交用户裁决。

## Parallel Assessment

WP1 和 WP2 共用平台与工作区文件，WP3 同时涉及宿主装配，依序写入同一工作树。WP4 只读检视与独立验收可并行，隔离运行数据与构建输出。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 进程登记、预算与停机 | 无 | coder | crates/platform、crates/workspace、crates/node、docs/architecture/backend | 统一执行入口和宿主生命周期测试 | PV2 |
| WP2 | SC3 清理与补偿 | WP1 | coder | crates/platform、crates/workspace、crates/control-plane、crates/node、docs/architecture/backend | 归属核验、重试与失败传播测试 | PV2、PV3 |
| WP3 | SC2 降级及协议兼容 | WP2 | coder | crates/workspace、crates/node、crates/control-plane、crates/protocol、schemas/protocol、clients、docs/architecture | 协议导出、界面和跨端测试 | PV3、PV4 |
| WP4 | SC1–SC3 集成交付 | WP3 | tester、reviewer | testing/runs/harden-workspace-git、由统筹回填本变更 plan.md 与 tasks.md | 独立证据与结论 | PV1–PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定执行所有权 | PV2 |
| 2 | WP2 | 基于完整命令结果判断归属 | PV2、PV3 |
| 3 | WP3 | 接通已有执行结果与视图 | PV3、PV4 |
| 4 | WP4 | 锁定唯一受测提交 | PV1–PV5 |

## Project Verify

从仓库根运行，按 [测试设计](tests.md) 逐例确认命中和断言，过滤后零用例视为未执行。核心缺陷先留原实现失败或受控退化失败证据，再跑修复版。原始记录置于 `testing/runs/harden-workspace-git/`。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change harden-workspace-git` 和 `npm run check:spec` | 单变更和全仓规范检查均退出 0 |
| PV2 | `cargo test -p auriga-platform -p auriga-workspace --locked` | WGIT-001、WGIT-002、PLAT-023、WGIT-007、WGIT-008 三平台进程、预算、路径及清理负例 |
| PV3 | `cargo test -p auriga-control-plane -p auriga-protocol --locked` 和 `cargo test -p auriga-node --all-features --locked` | WGIT-003、WGIT-004、WGIT-005、WGIT-009 权限、会话、真实宿主及合同 |
| PV4 | `npm run check:web` | WGIT-005、WGIT-006 类型、单测与 Chromium、WebKit 交互 |
| PV5 | `npm run check` 和 `npm run build:rust` | 三平台工程检查、真实构建与全部必需用例通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 身份与回收 [Lens-Security] 删除证明 [Lens-Contract] 三态与帧预算 [Lens-Frontend] 过期响应 [Lens-Governance] 验收真伪 | PV1 通过且六产物无未闭环高危 | passed | R1 -> R2 (clean-pass)；fcfb0c7d 四项经原审查者核销，2e99d03d 冷审 Tech/Sec 通过，Spec/QA 一项局部遗漏在 4114871e 同会话复核通过 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 实际进程与句柄 [Lens-Security] 误删与越权 [Lens-Contract] 导出样本 [Lens-Frontend] 双内核 [Lens-Governance] 退化证据 | 固定提交独立验收通过且高危闭环 | pending | 未实施 |

## Main E2E

```yaml
mode: required
```

使用独立数据目录、临时真实 Git 仓库与本机通道启动 HeadlessHost，握手后从会话创建到查询、清理、停机，验证磁盘、登记、进程及端口；桌面双内核另验响应展示。替身故障注入与真实入口分开记证，回收仅限测试资源。

## Risks

Windows 占锁与 Unix 删除语义不同，分别使用真实锁与确定性故障注入。环境缺失标 not-run，不代签三平台、真实驱动、安全或供应链结果。

## Handoff

限定 codex/workspace-refactor 本地工作树。新会话读取 AGENTS.md、openspec/config.yaml、角色文件和本变更六产物，按表内范围实施。开发勾选和验收代码入库后以 git status 干净及 git rev-parse HEAD 交接，保留集成项未勾选，不传开发对话，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| WGIT-T01 | R1 Tech/Sec | major | pre-code fcfb0c7d | 破坏性 prune 影响旁树 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-T02 | R1 Tech/Sec | major | pre-code fcfb0c7d | Unix 启动后登记前存在准入窗口 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-T03 | R1 Tech/Sec | major | pre-code fcfb0c7d | 目录消失不证明解绑 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-QA-01 | R1 Spec/QA | major | pre-code fcfb0c7d | 缺证保留与无条件补偿冲突 | 2e99d03d | closed | R1 原提出者复核对应设计、规格与测试修订通过 |
| WGIT-QA-02 | R2 Spec/QA | major | pre-code 2e99d03d | 派生失败后未覆盖有证据但移除受阻 | 4114871e | closed | R2 原审查者同会话确认 WGIT-009 三组对照及吞错退化断言 |

## Verification Results

规划快照 4114871e 已通过 PV1，两项检查退出码均为 0。尚无受测实现提交。全部产品用例 not-run，未执行独立集成检视。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| WGIT-001 至 WGIT-009、PLAT-023 | tester | 未锁定 | not-run | 仅完成验收设计 |
