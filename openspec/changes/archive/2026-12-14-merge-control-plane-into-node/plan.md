# Plan

## Execution Model

基于独立工作树 818a8562。独立 tester 起草用例，Rust reviewer 审查，coder 实施。只做后端。

## Parallel Assessment

模块导入和测试类型共同切换，串行编码；集成在同一提交并行验收与检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC3 | none | coder | Cargo.toml、Cargo.lock、crates/control-plane、crates/node、docs/architecture、docs/plans/backend-refactor、AGENTS.md、testing/suites、openspec/changes/archive（仅对应最新来源和失效源码链接） | 四层与测试迁移、两入口、依赖与授权约束、更新路径 | PV1、PV2 |
| WP2 | SC2、SC3 | WP1 | coder | crates/node/src、crates/node/tests、docs/architecture、testing/suites | 三通道与会话裁决回归和说明 | PV2、PV3 |
| WP3 | SC1 至 SC3 | WP2 | tester、reviewer、主执行者 | openspec/changes/merge-control-plane-into-node/plan.md、openspec/changes/merge-control-plane-into-node/tasks.md | 受测快照与结论 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 共同切换根模块与依赖 | 两入口、可见性、原有用例 |
| 2 | WP2 | 真实准入和裁决 | 全量后端 |
| 3 | WP3 | 固定受测提交 | 独立验收 |

## Project Verify

在仓库根按 [tests.md](tests.md) 执行，按用例记录命中数与语义。零命中不得计通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change merge-control-plane-into-node`、`npm run check:spec` | CPN-001 至 CPN-007 结构完整 |
| PV2 | `cargo build --locked -p auriga-node --lib --bin auri`、`cargo test --locked -p auriga-node --all-features --test node_layer_rules --test workspace_dependency_rules`、`cargo test --locked -p auriga-node --features test-support --doc` 及 tests.md 定向命令 | CPN-001 至 CPN-007 各项断言通过 |
| PV3 | `cargo fmt --all --check`、`cargo clippy --workspace --exclude auriga-desktop --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --exclude auriga-desktop --all-features --locked -- --test-threads=2`、`git diff --check` | CPN-001 至 CPN-007 全后端回归通过，按用户要求排除桌面和前端，按平台记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 用例和写范围 [Lens-Security] 签发与层级 | PV1 通过且问题闭环 | passed | 818a8562 加六产物，PV1 通过，独立 R1 零发现，归档来源同步范围增量核对通过 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Security] 准入、签发和撤权 [Lens-Contract] 审批定序 [Lens-Platform] 生产特性与依赖 | 必需用例通过且问题闭环 | passed | 4c50c0d4 Windows 独立验收通过，R1 → R2 (clean-pass)，Linux 和 macOS 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

本机隔离目录、嵌入通道、回环 WSS 及测试设备。无真实凭据。

## Risks

缺平台记 not-run。宏展开和间接能力仍需审查，证据目录 `testing/runs/merge-control-plane-into-node/`。

## Handoff

提交开发勾选，2.1 保留未勾选，交同一干净提交。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CPN-R1-001 | reviewer | major | 244bc235 | 异常关闭后未验证迟到裁决 | 4c50c0d4 | closed | 独立复验通过，见 appr_002 |
| CPN-T01 | tester | blocker | 244bc235 | 排队拒绝、派生隔离、取消恢复 | 4c50c0d4 | closed | 独立复验通过，见 control_plane_busy_guards_revert_failures_remote_rbac_and_effort_default |
| CPN-T02 | tester | blocker | 244bc235 | 同 CPN-R1-001 | 4c50c0d4 | closed | 独立复验通过，见 appr_002 |
| CPN-T03 | tester | minor | 244bc235 | IPC 拒绝后关闭 | 4c50c0d4 | closed | 独立复验通过，见 issue_532 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CPN-001 至 CPN-007 | 独立 tester | 244bc235 | blocked | Windows 307 项通过，5 项探针忽略，004、006、007 首轮断言不足 |
| CPN-001 至 CPN-007 | 独立 tester | 4c50c0d4 | passed | Windows 增量重测 12 项库测试与 1 项集成测试，tester-retest.log。其余沿用首轮，产品与构建配置无变化 |
| CPN-001 至 CPN-007 | 独立 tester | 4c50c0d4 | not-run | Linux、macOS 缺少执行环境 |

受测提交 4c50c0d4f08c6bf82749025749f215f553a3b88f。R1 已核验销单，独立 R2 无新增发现。Windows 开发复验 retest2.log 覆盖全特性库 241 项与网关 9 项及后端 Clippy，final-node.log 默认特性 516 项通过，21 项忽略。保留 2.1 待跨平台验收。

Windows 后端开发自测通过。backend2.log 记录普通库和 auri 构建、14 项驱动护栏、离线 cargo deny、全后端 Clippy、全特性回归（Node 库 241 项，含 5 秒真实超时、撤权与审批）及文档测试。三种原始控制通道拒绝首帧改名，随后合法订阅核对数据未变。fin.log 包含默认构建检查、旧授权与两种只读角色各五条拒绝、25 项文档测试与 17 项依赖门禁。late2.log 覆盖收紧后的 HPKE 导入、默认和全特性分层规则各 7 项、生产特性树及后端 Clippy。测试夹具已归入 src/tests，生产护栏未豁免。核验样本服务的断言，未执行真实厂商探针、硬件、Linux、macOS 和前端。
