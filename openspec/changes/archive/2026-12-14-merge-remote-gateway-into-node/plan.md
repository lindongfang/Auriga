# Plan

## Execution Model

基线 abd01ebb。独立 tester 起草，独立 Rust reviewer 检视，coder 实施。

## Parallel Assessment

共享清单、入口和装配，编码串行，集成并行验收与检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 | none | coder | Cargo.toml、Cargo.lock、crates/remote-gateway、crates/node、AGENTS.md、docs/architecture、docs/plans/backend-refactor、testing/suites、openspec/changes/archive（仅校验要求的对应来源和断链） | 切换模块和依赖门禁、更新命令 | PV1、PV2 |
| WP2 | SC2、SC3 | WP1 | coder | crates/node、docs/architecture | 管理通道、入站隔离及实测 | PV2、PV3 |
| WP3 | SC1 至 SC3 | WP2 | reviewer、tester、主执行者 | openspec/changes/merge-remote-gateway-into-node/plan.md、tasks.md | 集成交付记录 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 同步入口 | 两入口、网络和证书 |
| 2 | WP2 | 生命周期 | 全后端 |
| 3 | WP3 | 固定提交 | 独立验收 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | node testing/suites/verify-suite.mjs --change merge-remote-gateway-into-node、npm run check:spec | 结构与套件一致 |
| PV2 | cargo build --locked -p auriga-node --lib --bin auri、cargo test --locked -p auriga-node，按 tests.md 定向执行 | 命中非零且断言通过 |
| PV3 | cargo fmt --all --check、cargo clippy --workspace --exclude auriga-desktop --all-targets --all-features --locked -- -D warnings、cargo test --workspace --exclude auriga-desktop --all-features --locked -- --test-threads=2、git diff --check | 后端回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 范围与规格 [Lens-Platform] 启停 | PV1 与契约核验通过 | passed | abd01ebb 加规划，PV1 通过，独立 R1 无阻断。RNGW-006 需用有效申请核验闭窗轮询，原实现按申请单独过期，单列结果 |
| 集成交付门禁 | 独立 reviewer 与 tester | [Lens-Security] 准入、附件与依赖 [Lens-Platform] 启停与排空 [Lens-Contract] 协议保持 | 用例通过且问题闭环 | passed | 360be1ec Windows 独立验收通过，R1 → R2 (clean-pass)，Linux 与 macOS 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

仓库根目录执行 tests.md。使用隔离目录、测试设备、回环监听和本地模拟服务。排除桌面与前端。

## Risks

三平台分别记录，缺环境记 not-run，日志存入 `testing/runs/merge-remote-gateway-into-node/`。

## Handoff

干净本地提交交独立验收和审查，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| RNGW-R1-001 | reviewer | blocker | c4e496e7 | 无效 JSON 也能触发分片拒绝 | 360be1ec | closed | 原 R1 销单，独立 tester 复跑合法分片边界，R2 零发现 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| RNGW-001 至 RNGW-007 | 独立 tester | c4e496e7 | passed | Windows 全特性定向 283 项通过（tester.log），R1 另要求补强分片断言 |
| RNGW-001 至 RNGW-007 | 独立 tester | 360be1ec | passed | Windows 网关 11 项增量复验通过（tester-retest.log），产品无改动，其余沿用首轮。分片总量 256 KiB 可用，超 1 字节被拒。待审、批准与撤权后附件响应依次为 401、200、401。上传中撤权后文件和租约均无残留 |
| RNGW-001 至 RNGW-007 | 独立 tester | 360be1ec | not-run | Linux、macOS 无可用执行环境，2.1 待跨平台验收 |

受测提交 360be1ecca61580e3ab293747c12702a4dfca86d。默认特性 Node 全包回归通过（default.log，525 项通过，21 项忽略）。补测后后端 Clippy 和全特性网关回归通过（r1.log）。

开发自测在 Windows 执行。backend2.log 记录默认库与 auri 构建、Clippy、离线依赖审计、网关 11 项、分层 7 项和工作区 17 项门禁，以及排除桌面后的全特性后端回归（848 通过，22 忽略）。red.log 复现有效令牌闭窗仍可查询，green.log 验证修正。覆盖多窗口、真实 HTTPS 闭窗 404、本机 IPC 在远程关闭后完成两轮、100 Continue 后撤权拒绝提交、排空取消和停机竞态。未执行前端或真实厂商验收。
