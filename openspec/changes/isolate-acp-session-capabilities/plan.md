# Plan

## Execution Model

从干净基线 `85b85bac` 在本地功能分支实施。独立 tester 维护用例，独立 reviewer 在规格检查通过后审阅六份产物。coder 先在旧实现复现，再修复并提交受测版本。集成两角色均不继承开发对话，按仓库规则收敛。

## Parallel Assessment

开发与回归共享一套宿主测试，串行完成。集成验收与检视针对同一干净提交并行，均不编辑产品或验收代码。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC4 目录与会话隔离 | none | coder | `crates/host/src/harness_adapter/drivers/acp/backend.rs`、`crates/host/src/harness_adapter/kernel/probe_cache.rs`、`crates/host/tests/driver_model_permission_switch.rs`、`crates/host/tests/mock_acp_harness.rs` | 复现与修复、单测、跨进程回归与接口说明 | PV1–PV3 |
| WP2 | 交付验收与检视 | WP1 | tester、reviewer | `testing/runs/isolate-acp-session-capabilities/`，主执行者回填本变更计划及任务 | 同一提交的验收与审查结论 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 复现与修复共用夹具 | PV1–PV3 |
| 2 | WP2 | 版本锁定后独立复核 | 受影响项重测，文档收尾复核 PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `node testing/suites/verify-suite.mjs --change isolate-acp-session-capabilities`、`npm run check:spec` | 活动变更、长期套件、链接与归档通过 |
| PV2 | 根目录 `cargo test -p auriga-host --locked --test driver_model_permission_switch acp_061` 及 [tests.md](tests.md) 共用检查 | ACP-061 同代异构工作区、实际报文与摘要相符；ACP-057/058 及通用缓存回归通过 |
| PV3 | 根目录 `npm run check`、`npm run build:rust` | 工作区格式、编译、Clippy、协议、架构、前端和宿主回归；按平台分别记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 同代隔离、零覆写、原生恢复；[Lens-Contract] 协商与可观察断言 | PV1 通过，六份产物高危项闭环 | passed | R1 在 `85b85bac` 上审阅六份产物，PV1 通过，0 项发现，确认新建、恢复及通用缓存调用边界 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 实际握手与配置报文；[Lens-Contract] 目录和连接返回值；[Lens-Platform] 子进程清理 | 同一提交独立验收通过，高危项按两步规则收敛 | pending | 等待受测版本 |

## Main E2E

```yaml
mode: required
```

本地 Owner 客户端经真实宿主与控制面建立会话，按工作区启动可控标准 ACP 对端。核对会话列表、进程接收的 JSON 和能力拒绝，停机核查进程回收。每组独立临时目录，隔离用户配置和历史。

## Risks

按工作区、原生 ID 与进程分别核验，避免并发写日志或旧摘要造成误判。未执行的系统平台和外部厂商程序单列，不以替身代签。

## Handoff

交接 `git rev-parse HEAD` 与干净状态、[验收定义](tests.md)、PV1–PV3 和本仓角色规程。原始输出放在 `testing/runs/isolate-acp-session-capabilities/`，检视只读。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

开发自测在 Windows 上用 `cargo test -p auriga-host --locked --test mock_acp_harness --test driver_model_permission_switch acp_061_same_generation_session_isolation` 重现两次，旧版 B 同时误报图片、恢复以及 A 的模型和权限。修复后该命令和扩展 ACP-061 五项全部通过，ACP-057/058 通过。

PV1 通过。PV3 的 `npm run check` 在默认预览端口连接中断，另启服务确认 4173 被占用，原双内核套件改用本机 45117、3 个 worker、零重试，94/94 通过，前端单测 180/180 通过。`npm run check:rust` 的格式、Clippy、库和二进制单测通过，集成测试因共享目标文件 LNK1104 单独重跑；工作区文档测试及 `npm run build:rust` 通过。最终集成结果待验收。
