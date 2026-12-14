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
| WP3 | SC2、SC5 独立传输及桌面迁移 | WP2 | coder | crates/client、crates/desktop、clients/apps/desktop-workbench/src/workbench、clients/tests/unit、clients/packages/contract-client/src/transport.ts、crates/node/tests、Cargo.toml、Cargo.lock、testing、.github/workflows/ci.yml、docs | 特性矩阵、远程接口、回归后清退依赖与更新拓扑 | PV3、PV4、PV5 |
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
| 集成交付门禁 | 独立 tester 与双视角 reviewer | [Lens-Platform] 三平台 [Lens-Contract] 断线 [Lens-Security] 授权和清理 [Lens-Frontend] 双内核 [Lens-Governance] 编译闭包与实测 | 同一提交必需用例通过，阻断问题按两步规则闭环 | passed | bbe48dee R1 五项在 2c437102 关闭。R2 出口②两项经原 Tech/Sec 审查者关闭，Spec/QA 同会话复核通过。三平台及正式桌面主链待补；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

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
| DCN-ITS-01 / DCN-IQA-01 | R1 双审 | major | 07e47d9b | 旧代事件污染同节点新连接 | 2c437102 | closed | 桌面桥接双向携带代际 |
| DCN-ITS-02 | R1 Tech/Sec | major | 07e47d9b | 受阻写入阻断取消和探活 | 2c437102 | closed | 受限双工流 |
| DCN-IQA-02 | R1 Spec/QA | major | 07e47d9b | 监听未就绪时请求抢跑 | 2c437102 | closed | 延迟注册 |
| DCN-IQA-03 / T-DCN-01 | R1 Spec/QA、tester | major | 07e47d9b | 租约断点与恢复链证据不足 | 2c437102 | closed | 补充定向验证，保留未执行项 |
| DCN-R2-TS-01 | R2 Tech/Sec | major | 2c437102 | 旧附件拒绝响应断开新连接 | bbe48dee | closed | 原审查者确认旧附件延迟 401 不再断开新连接 |
| DCN-R2-TS-02 | R2 Tech/Sec | major | 2c437102 | 自动重连抢占手动握手 | bbe48dee | closed | 原审查者确认手动握手跨过退避期限时总握手由 3 次降至 2 次 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PLAT-001、002、003、DCN-001 | 独立 tester | 07e47d9b | passed | Windows 路径、账户、17 项依赖门禁及同包构建，见 tester-index.log |
| PLAT-025、029、DCN-002 至 004 | 独立 tester | 07e47d9b | not-run | Windows 已覆盖附着、6 个独立消费者构建及反例、日志和密钥子链。缺双入口完整矩阵、进程内独立复编、嵌入日志和系统密钥不可用组合 |
| DCN-005 至 009 | 独立 tester | 07e47d9b | not-run | Windows M3/M4 通过 12 项，3 项忽略。覆盖 DAEM-009、020 与 RMTG-003。共享删除、授权组合、回写断点和联合恢复未全部实测 |
| 全部 | 独立 tester | 07e47d9b | not-run | Linux、macOS 及完整正式桌面主链未执行，Windows 分段证据不能代签整例 |
| R2 桌面 M4 增量 | 独立 tester | bbe48dee | passed | Windows 7 项通过，0 忽略。见 tester-r2-m4.log、r2red.log、r2final.log。仍缺真实网关与正式桌面同链断点、逐连接 ingress 计数和可见结果 |
| DCN-005、008、009 定向回归 | 独立 tester | 2c437102 | passed | T-DCN-01 定向证据缺口已关闭。Windows Node 1、Client native 15、M3/M4 13、依赖门禁 17、前端单测 17，共 63 项通过。正式桌面和真实网关同链断点注入、逐连接计数、用户可见结果联合验收及其余 not-run 保留 |

开发自测在 Windows 完成。生产闭包门禁迁移前因 Node 到 Client 的普通依赖失败，迁移后 17 项依赖检查通过。初次非阻塞上传 512 KiB 超时，分块后最大 16 MiB、两端拒读、取消及租约到期回归通过。清退网络直依赖前后两轮桌面 M3/M4 各通过 12 项，3 项标记忽略的发布与真实驱动探针未执行。

工作区外 6 组消费者通过。全仓规范、前端静态与 189 项单测通过。默认 16 路并发下 8 项 WebKit 超时，使用 `npm --prefix clients run test:e2e -- --workers=4` 重跑 114 项全通过。隔离构建目录内 `npm run build:rust` 和 `npm run check:rust` 通过。macOS、Linux 未在本机执行。以上仅为开发自测，不代签独立验收。

集成 R1 修复的 Windows 自测补充如下。

- DCN-005 在真实本机流通过 TrustGate 且暂存成功后触发停机标记，断言回写报错、到期前文件可读、到期后清除。
- DCN-008 在 DESK-011 使用本机和真实远端同号查询与 Watch，核对不同会话数量后分别退订。延迟监听在修复前错误就绪，修复后桥接拒绝旧代断线、迟到帧及串节点投递。
- DCN-009 在本机管道与受控 TLS 1.3 WSS 对端断开未确认命令，检查恢复仅重订阅并使用已应用游标。WSS 对端逐连接核对一次 Hello，重发位置 5 和 6 时只交付 6，Watch 重新接受低版本快照。受控对端不承担真实网关鉴权验收。单字节双工流在修复前超时挂起，修复后写阻塞可按期退出及取消。
- 静态检查、190 项前端单测、Client native 15 项、全工作区 Clippy 与构建通过。双内核初跑 4 项 WKBN-054 因测试宿主未换代失败，按生产连接池规则更新测试宿主，保留原断言。重新构建预览后两内核双视口 4 项均通过，随后双内核 114 项全部通过（r1web3.log）。
- 为复核清退前后等价性，在同一修复代码上依次套用 a44aa3a7 的桌面依赖清单和当前锁定清单，M3/M4 两轮各通过 13 项，忽略 3 项。见 equivalence.log。

集成 R2 定向回归（Windows）。受控对端先接收下载，断开原连接，手动重连握手延迟 500 ms，再返回旧请求的 401。修复前发生 3 次握手、手动连接失败且最终离线（r2red.log），修复后 2 次握手、手动连接成功且保持在线。M4 共 7 项、全工作区 Clippy 及全仓规格校验通过（r2final.log）。

原始日志仅存 `testing/runs/decouple-client-node/`。
