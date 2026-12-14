# Plan

## Execution Model

独立工作树基于 codex/desktop-client-node-boundaries 的 ef72f0b1。独立 tester 起草用例，独立 reviewer 审查 Rust 客户端边界。编码者负责产品、回归和文档，集成时独立 tester 与 reviewer 复核同一干净提交。

## Parallel Assessment

两个开发包共用 Client 和桌面连接池，按顺序修改。独立验收与只读检视并行，测试构建与原 Vue 工作区隔离。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 配对及设备签名 | none | coder | crates/client、crates/desktop、Cargo.lock、testing/ci/client-consumers.mjs、docs/architecture | 解析、签名、提交和单次查询、桌面适配、最小消费者 | PV2、PV3 |
| WP2 | SC3 远程附件及连接代际 | WP1 | coder | crates/client、crates/desktop、testing/ci/client-consumers.mjs、docs/architecture | 附件访问、错误分类和代际回归 | PV2、PV3 |
| WP3 | SC1 至 SC3 集成验收 | WP2 | tester、reviewer、主执行者 | openspec/changes/extract-client-node-access/plan.md、openspec/changes/extract-client-node-access/tasks.md | 同一提交的用例结果与问题闭环 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 统一请求所需地址和身份输入 | 签名字节、指纹固定、配对与纯远程构建 |
| 2 | WP2 | 使用相同身份和传输 | 附件读写、撤权、旧代际结果与配对回归 |
| 3 | WP3 | 固定集成提交 | CNO-001 至 CNO-006 与工程检查 |

## Project Verify

在仓库根目录按 [tests.md](tests.md) 执行，记录每条用例的断言和命中数。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change extract-client-node-access`、`npm run check:spec` | 变更与全仓规格通过 |
| PV2 | `cargo test --locked -p auriga-client --no-default-features --features remote`、`cargo test --locked -p auriga-client --features native`、`node testing/ci/client-consumers.mjs` | CNO-001 至 CNO-004 中的单元与构建断言通过，六组特性无反向依赖 |
| PV3 | `cargo test --locked -p auriga-desktop --test m4_desktop_multinode_and_remote_mode -- --test-threads=1`、`npm run check`、`npm run build:rust`、`git diff --check` | CNO-005、CNO-006 的集成路径及三平台工程检查通过，零命中不得记通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 请求与响应 [Lens-Security] 签名边界 [Lens-Governance] 用例覆盖 | PV1 通过且重大问题闭环 | passed | ef72f0b1 加六份产物，PV1 通过，独立 reviewer R1 通过，0 项发现 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Contract] 回执和代际 [Lens-Security] 令牌与撤权 [Lens-Platform] 纯远程依赖 | 全部必需用例通过且问题闭环 | passed | df887809 原审查者确认修复，R2 通过。Windows 独立验收通过，Linux、macOS 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

使用隔离宿主和真实回环网关验证提交、审批、轮询、连接及附件交互，覆盖错误指纹、撤权和节点隔离。单独记录受控对端结果。

## Risks

密钥和配对材料禁止出现在证据中。原始日志保存在 `testing/runs/extract-client-node-access/`，平台缺失或环境受限记 not-run。

## Handoff

交接干净本地提交、命令及受限范围。独立验收前保持 2.1 未勾选。前两项变更独立验收，不继承本次结论。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CNO-R1-01 | reviewer | major | 3fe0ab72 | 未直接验证批准前后配置落盘 | df887809 | closed | 原审查者和 tester 确认拒绝、待审时配置为空，批准后仅保存一个匹配节点 |
| CNO-T01 | tester | minor | 3fe0ab72 | 同秒签名、授权角色与附件路径隔离需显式核对 | df887809 | closed | 独立复测同秒签名、角色和附件路径隔离通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CNO-001 至 CNO-006 | 独立 tester | df887809 | partial | Windows 纯远程 8 项、原生 27 项及各 1 项编译反例、桌面 M4 9 项通过。消费者沿用 3fe0ab72。见 delivery.md、tester-df887809-*.log。其他平台 not-run |

Windows 开发自测记录位于 `testing/runs/extract-client-node-access/`。red.log 复现非法端口回显，redbody.log 复现下载拒绝正文外露。修复后纯远程 8 项、原生 27 项及各自编译失败测试通过，M4 9 项通过，含真实审批和附件往返、受控迟到结果及失效查询清理。六组外部消费者通过。受控 TLS 服务使用临时证书和测试签名，不能代替真实硬件验证。

工程检查按组件串行执行。前端静态检查、190 项单测、双内核 114 项（3 workers）、全仓 Rust 检查与构建通过。Windows 页面文件不足后限制 Cargo 并发为 2。临时目录放入仓库导致 Git 非仓库探针失败，恢复系统临时目录后单例与全仓通过。一次双节点响应超时后多次复跑通过，首次超时原因未确定。未运行 macOS、Linux 或忽略的真实驱动探针。
