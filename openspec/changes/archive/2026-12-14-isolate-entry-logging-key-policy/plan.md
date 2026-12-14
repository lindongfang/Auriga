# Plan

## Execution Model

独立工作树基于 codex/desktop-client-node-boundaries 的 df887809。独立 tester 起草用例，独立 reviewer 审查 Rust 客户端边界。编码者负责产品、回归和文档，集成时独立 tester 与 reviewer 复核同一干净提交。

## Parallel Assessment

两个开发包共用应用入口与依赖检查，按顺序修改。独立验收与只读检视并行，测试构建与原 Vue 工作区隔离。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 入口日志 | none | coder | crates/client、crates/desktop、crates/node、crates/platform、Cargo.lock、testing/ci/client-consumers.mjs、docs/architecture | 文件轮转原语、应用日志、最小构建与测试 | PV2、PV3 |
| WP2 | SC2、SC3 密钥策略及附件契约 | WP1 | coder | crates/client、crates/desktop、crates/node、crates/platform/src/keyvault.rs（仅测试）、crates/protocol、testing/ci/client-consumers.mjs、docs/architecture | 策略迁移、单次响应常量和一致性回归 | PV2、PV3 |
| WP3 | SC1 至 SC3 集成验收 | WP2 | tester、reviewer、主执行者 | openspec/changes/isolate-entry-logging-key-policy/plan.md、openspec/changes/isolate-entry-logging-key-policy/tasks.md | 同一提交的用例结果与问题闭环 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 解除入口对 SDK 日志依赖 | 轮转、保留、脱敏和关闭 |
| 2 | WP2 | 完成 SDK 入口收紧 | 优先级、只读、分段与依赖闭包 |
| 3 | WP3 | 固定集成提交 | ELP-001 至 ELP-006 与工程检查 |

## Project Verify

在仓库根目录按 [tests.md](tests.md) 执行，记录每条用例的断言和命中数。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change isolate-entry-logging-key-policy`、`npm run check:spec` | 变更与全仓规格通过 |
| PV2 | `cargo test --locked -p auriga-desktop --lib`、`cargo test --locked -p auriga-node --test workspace_dependency_rules`、`cargo test --locked -p auriga-node --lib logging`、`cargo test --locked -p auriga-platform`、`cargo test --locked -p auriga-client --features native`、`node testing/ci/client-consumers.mjs` | ELP-001 至 ELP-006 中的单元与构建断言通过，六组特性无反向依赖 |
| PV3 | `cargo test --locked -p auriga-desktop --test m4_desktop_multinode_and_remote_mode -- --test-threads=1`、`cargo test --locked -p auriga-node --test m4_keyvault_trust_and_pairing`、`cargo test --locked -p auriga-desktop --test m3_desktop_shell desk_005`、`npm run check`、`npm run build:rust`、`git diff --check` | ELP-001 至 ELP-006 的集成路径及三平台工程检查通过，零命中不得记通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 日志和附件行为 [Lens-Security] 降级和脱敏 [Lens-Governance] 用例覆盖 | PV1 通过且重大问题闭环 | passed | df887809 加六份产物，PV1 通过，R1 -> R2 (clean-pass) |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Contract] 轮转和分段 [Lens-Security] 密钥授权 [Lens-Platform] 构建与文件句柄 | 全部必需用例通过且问题闭环 | passed | 64eef8e6 两项阻断已复核关闭，R2 通过。Windows 独立复验通过，Linux、macOS 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

使用隔离目录运行真实桌面附着、节点 CLI 和本机及回环网关附件读写测试。系统密钥库和文件共享语义按运行平台分别记录。

## Risks

密钥和日志样本禁止出现在证据中。原始日志保存在 `testing/runs/isolate-entry-logging-key-policy/`，平台缺失或环境受限记 not-run。

## Handoff

交接干净本地提交、命令及受限范围。独立验收前保持 2.1 未勾选。前两项变更独立验收，不继承本次结论。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ELP-R1-01 | reviewer | blocker | df887809 加六份产物 | 四个身份槽位的验签覆盖与 WP2 写范围不匹配 | 编码前修订 | closed | 原审查者确认 WP2 纳入平台测试，R2 无新增问题 |
| ELP-INT-R1-01 | reviewer | blocker | e9091c75 | 桌面把带引号节名中的井号误认作注释 | 64eef8e6 | closed | 原审查者和 tester 核实双端带井号及转义的节名不再误授权 |
| ELP-INT-T1-01 | tester | blocker | e9091c75 | 两端误读多行字符串中的授权文字 | 64eef8e6 | closed | 原 tester 重放多行字符串及正常配置，确认只认显式节与裸键布尔值 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ELP-001、002、004、005、006 | 独立 tester | e9091c75 | passed | Windows，tester-windows.log、tester-consumers.log、tester-integration.log。其他平台 not-run |
| ELP-003 | 独立 tester | e9091c75 | failed | tester-boundary.log，见两项阻断。修复后双端 21 组开发自测通过，离线 cargo deny 通过 |
| ELP-003 | 独立 tester | 64eef8e6 | passed | Windows 双端 21 组输入及三种保护等级通过。两项误授权、内联表及正常配置已重放。见 tester-retest.log、tester-retest-boundary.log。其他平台 not-run |

Windows 开发自测通过。原始记录在 `testing/runs/isolate-entry-logging-key-policy/`。red.log 确认旧 native 引入订阅器，consumer.log 六组构建和模块反例通过。red-retention.log 复现旧清理逻辑误删同前缀的合成文件，retention.log 确认两端不再误删。checks3.log 包含桌面 7 项、依赖规则 17 项、Client 21 项和编译失败测试、平台 42 项及节点日志 6 项，含四槽重载、共享删除及读写对照。

targeted.log 中 desk_005、桌面 M4 9 项及节点信任 4 项通过。工程检查分组件执行，前端静态检查、190 项单测、双内核 114 项（3 workers）、全仓 Rust 检查和构建通过。Linux 策略输入在 Windows 注入，未执行 Linux 密钥环、macOS、真实硬件密钥及标记忽略的真实驱动用例。
