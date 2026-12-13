# Plan

## Execution Model

基线为本地 codex/desktop-client-node-boundaries 的 ea934a25 加用户现有架构文档草稿，经用户确认已将原有文档单独提交为 `a44aa3a7`。按 [design](design.md) 实施。独立 tester 设计用例，双视角 reviewer 在两项结构检查通过后审阅。编码前通过后由独立于用例起草的 coder 执行，完成开发勾选与可交接提交即停。集成 tester 与 reviewer 不继承开发对话。

## Parallel Assessment

串行处理共享 Cargo 清单、模块重导出、桌面桥接与依赖门禁。只读审查和三平台验证可并行，实际并行写入时隔离工作区与 CARGO_TARGET_DIR。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | PLAT-001、PLAT-002、PLAT-003、PLAT-025、PLAT-029 和 SC3 宿主路径和入口工具 | none | coder | crates/node、crates/client、crates/desktop、crates/platform、docs/architecture/backend | 迁移布局、日志、密钥和指纹，覆盖探锁与附着 | PV2 |
| WP2 | SC1、SC4 解除 Node 生产边 | WP1 | coder | crates/node、crates/client、crates/desktop、crates/platform、crates/protocol、Cargo.lock、docs/architecture | 附件分工、同包 CLI、测试迁移和依赖反例 | PV2、PV3 |
| WP3 | SC2、SC5 独立传输及桌面迁移 | WP2 | coder | crates/client、crates/desktop、crates/node/tests、Cargo.toml、Cargo.lock、testing、.github/workflows/ci.yml、docs | 特性矩阵、远程接口、回归后清退依赖与更新拓扑 | PV3、PV4、PV5 |
| WP4 | SC1 至 SC5 集成交付 | WP3 | tester、reviewer、主执行者 | openspec/changes/decouple-client-node/plan.md、openspec/changes/decouple-client-node/tasks.md | 独立验收与检视摘要 | PV1 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定跨入口样本和目录归属 | 默认路径、锁竞争及密钥策略 |
| 2 | WP2 | 清除最后的附件引用后切换生产门禁 | 独立 auri、上传和读取、测试入口 |
| 3 | WP3 | 在独立客户端上迁移桌面 | 最小构建、握手恢复和远程附件 |
| 4 | WP4 | 同一干净提交验收 | 全部用例与合并后的工程检查 |

## Project Verify

所有命令在仓库根目录运行，逐项对照 [tests.md](tests.md)。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change decouple-client-node` 和 `npm run check:spec` | 变更和全仓规范通过 |
| PV2 | `cargo build --locked -p auriga-node --lib --bin auri`、`cargo test --locked -p auriga-node --test workspace_dependency_rules`、`cargo test --locked -p auriga-desktop --lib` | PLAT-001、PLAT-002、PLAT-003、PLAT-025、PLAT-029、DCN-001、DCN-003、DCN-004，另按用例实跑守护和两入口 |
| PV3 | `cargo test --locked -p auriga-client`、`cargo test --locked -p auriga-node --all-features`，按 DCN-002 在各消费者目录单独运行 `cargo build` 和 `cargo tree -e normal` | DCN-001、DCN-002、DCN-005、DCN-006，核对反例失败原因和真实文件读取 |
| PV4 | `npm run check` 和 `npm run build:rust`，按 DCN-003、DCN-006 至 DCN-009 执行下述真实链路 | 三平台构建、协议合同、双内核及真实端到端均通过，零命中不算通过 |
| PV5 | `git diff --check`、`git status --short`，对照 DCN-009 清退前后两轮结果 | 无格式问题和无关改动，依赖与文档同步 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 附着和特性 [Lens-Contract] 握手与恢复 [Lens-Security] 旁路和密钥 [Lens-Frontend] 桥接 [Lens-Governance] 依赖图及验收真实性 | PV1 通过，R1 零有效高危或销单后完成唯一 R2 收敛 | passed | `ea934a25` 加本地架构草稿及本变更六份产物。PV1 通过（14 例）。R1 -> R2 (clean-pass)，R1 两项 major 与一项 minor 均经原审查者销单，R2 Tech/Sec 与 Spec/QA 各 0 findings |
| 集成交付门禁 | 独立 tester 与双视角 reviewer | [Lens-Platform] 三平台 [Lens-Contract] 断线 [Lens-Security] 授权和清理 [Lens-Frontend] 双内核 [Lens-Governance] 编译闭包与实测 | 同一提交必需用例通过，阻断问题按两步规则闭环 | pending | 待独立验收与审查 |

## Main E2E

```yaml
mode: required
```

在隔离数据与日志目录启动实际 auri 和正式 auri-desktop，用同包 CLI 核对节点，另启独立回环远端。核对握手、附件、断线恢复、桌面退出与重新附着，最后显式停机，确认端口、句柄、锁及临时资源释放。

## Risks

全工作区合并特性可能掩盖单独构建错误。先做外部消费者实编，再跑全集。受限平台或缺少真实入口时逐项记 not-run，不代签。

## Handoff

交接本地干净分支的 `git rev-parse HEAD`、本目录产物、检查入口和已知限制。保护既有文档，不混入私人文件或日志。集成门禁任务保留未勾选，独立验收与检视通过后只做文档收尾。不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DCN-TS-01 | R1 Tech/Sec | major | 规划 | 现行共享布局规格与路径用例未迁移 | 规划修订 | closed | R1 原审查者增量复核通过 |
| DCN-TS-02 | R1 Tech/Sec | major | 规划 | 上传写入、服务端刷新与提交后断线未闭环 | 规划修订 | closed | R1 原审查者增量复核通过 |
| DCN-QA-01 | R1 Spec/QA | minor | 规划 | 网关和桌面响应码观测点混合 | 规划修订 | closed | R1 原审查者增量复核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 5 项 PLAT 与 9 项 DCN | 独立 tester | 无 | not-run | 以干净的实施提交为准，独立验收待执行 |

开发自测在 Windows 完成。生产闭包门禁迁移前因 Node 到 Client 的普通依赖失败，迁移后 17 项依赖检查通过。初次非阻塞上传 512 KiB 超时，分块后最大 16 MiB、两端拒读、取消及租约到期回归通过。清退网络直依赖前后两轮桌面 M3/M4 各通过 12 项，3 项标记忽略的发布与真实驱动探针未执行。

工作区外 6 组消费者通过。全仓规范、前端静态与 189 项单测通过。默认 16 路并发下 8 项 WebKit 超时，使用 `npm --prefix clients run test:e2e -- --workers=4` 重跑 114 项全通过。隔离构建目录内 `npm run build:rust` 和 `npm run check:rust` 通过。macOS、Linux 未在本机执行。以上仅为开发自测，不代签独立验收。

原始日志仅存 `testing/runs/decouple-client-node/`。
