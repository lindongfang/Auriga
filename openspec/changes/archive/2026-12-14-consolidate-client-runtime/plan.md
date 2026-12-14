# Plan

## Execution Model

基于本地 3b3f1af8 的独立工作树。独立 tester 起草用例，独立 reviewer 检查单一 Rust 客户端技术域，主执行者编码。集成交付时另用独立 tester 与 reviewer 同时核对干净受测提交。

## Parallel Assessment

传输和请求表共用 Client，串行改动。独立检视与验收可并行，使用隔离目标目录。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 统一帧与错误 | none | coder | crates/client、crates/desktop、crates/node/tests、docs/architecture | 连接封装、错误阶段、手动及桌面消费者、回归测试 | PV2、PV3 |
| WP2 | SC3 编号预算与恢复 | WP1 | coder | crates/client、testing/ci/client-consumers.mjs、docs/architecture、README.md | 预算、恢复预检、外部构建及迁移说明 | PV2、PV3 |
| WP3 | SC1 至 SC3 集成交付 | WP2 | tester、reviewer、主执行者 | openspec/changes/consolidate-client-runtime/plan.md、openspec/changes/consolidate-client-runtime/tasks.md | 受测提交结论和问题闭环 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定传输失败语义 | 超时、取消、错误分类 |
| 2 | WP2 | 基于发送前检查引入预算 | 编号、恢复和最小构建 |
| 3 | WP3 | 固定同一提交 | 全部用例 |

## Project Verify

在仓库根目录执行 [tests.md](tests.md) 中的用例。零命中不算通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change consolidate-client-runtime`、`npm run check:spec` | 变更和全仓规范通过 |
| PV2 | `cargo test --locked -p auriga-client --features native`、`node testing/ci/client-consumers.mjs` | CRT-001 至 CRT-007 的定向断言与六组构建通过 |
| PV3 | `cargo test --locked -p auriga-desktop --test m4_desktop_multinode_and_remote_mode -- --test-threads=1`、`cargo test --locked -p auriga-node --test m5_remote_notifier_and_hpke cltr_007`、`npm run check`、`npm run build:rust`、`git diff --check` | CRT-001 至 CRT-007 的真实链路及三平台回归，无未解释失败 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 编号及失败语义 [Lens-Security] 撤权 [Lens-Governance] 验收覆盖 | PV1 通过，重大问题按两步规则闭环 | passed | 3b3f1af8 加六份产物，PV1 通过，独立 reviewer R1 0 findings |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Contract] 断线和恢复 [Lens-Security] 身份及脱敏 [Lens-Platform] 特性隔离 | 全部必需用例通过，问题闭环 | passed | ef72f0b1 R1 两项经原审查者关闭，R2 通过。Windows 独立复测通过，Linux、macOS 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

以隔离本机宿主及真实回环网关执行握手、命令、订阅、重连与撤权，桌面与独立 SDK 分开核对。检查退出后资源释放。

## Risks

受控对端不能替代实际准入。原始日志保存在 `testing/runs/consolidate-client-runtime/`，缺平台记 not-run。

## Handoff

本地分支保持干净，交接受测提交与证据，独立验收通过前保留 2.1 未勾选。上次解耦门禁不代签。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CRT-R1-01 | reviewer | major | 25d22814 | 桌面超限帧入队成功且写入失败阶段不可辨 | ef72f0b1 | closed | redpump.log 复现。原审查者确认先校验、写完才成功，同连接后续正常 |
| CRT-R1-02 | reviewer | major | 25d22814 | 两路径半写与关闭缺少直接验证 | ef72f0b1 | closed | 原审查者确认双路径半写、取消、超时、探活与受阻关闭覆盖 |
| CRT-T01 | tester | major | 25d22814 | 命令写入故障与受阻控制帧覆盖不足 | ef72f0b1 | closed | 独立复测命令写故障与受阻控制帧通过 |
| CRT-T02 | tester | minor | 25d22814 | 协议错误、超限分类及缩权后单条恢复缺少断言 | ef72f0b1 | closed | 独立复测错误分类、超限与缩权恢复通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CRT-001 至 CRT-007 | 独立 tester | ef72f0b1 | partial | Windows 通过。Client 24 项和 1 项编译反例、桌面 M4 9 项和 I01 1 项、节点 2 项及六组消费者。见 ef72-delivery.md、tester-ef72-*.log。其他平台 not-run |

Windows 开发自测：超限请求在修复前使本机连接失效（red.log），修复后保留连接且不计入用量。Client native 20 项和编译失败文档测试通过。独立消费者六种组合含裸流访问反例通过。真实宿主本机与回环网关 cltr_007 均通过。桌面 M4 最终 9 项通过，覆盖静默握手、版本不匹配、取消读取以及两条路径 256 KiB 精确边界和超限。受控 WSS 对端与真实网关分开核验。

分步执行规范检查、前端静态检查、190 项单测、双内核 114 项（4 workers）和 npm run check:rust，全部通过。额外构建与宿主测试同时使用 auri.exe 时出现 Windows 文件占用，测试结束后串行 npm run build:rust 通过。新增握手回归单独执行全工作区 Clippy 与 M4。原始记录在 `testing/runs/consolidate-client-runtime/`。macOS、Linux 和标记忽略的真实驱动探针未执行。
