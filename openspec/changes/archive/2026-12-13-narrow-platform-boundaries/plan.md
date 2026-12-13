# Plan

## Execution Model

从 af14d233 干净分支 codex/platform-boundaries 出发，单一开发者写代码，独立 tester 设计与验收，reviewer 独立检视。

## Parallel Assessment

调用方及依赖门禁共享，串行开发。集成交付并行只读验证。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC4 原语分离 | none | coder | crates/、Cargo.lock、docs/architecture/backend/ | 实现、门禁、回归及设计 | PV1、PV2 |
| WP2 | 集成闭环 | WP1 | tester、reviewer | openspec/changes/narrow-platform-boundaries/ | 同 SHA 证据 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 原子迁移调用链 | PV1、PV2 |
| 2 | WP2 | 独立验收 | 规格校验 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo check --workspace --all-targets --locked 与 cargo test -p auriga-node --test workspace_dependency_rules --locked | PLAT-029 编译和闭包通过 |
| PV2 | 根目录 cargo test --workspace --lib --all-features --locked 与 tests.md 定向集成命令 | PLAT-025、PLAT-026、PLAT-027、PLAT-028 布局、验签、授权与 Git 行为保持 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | reviewer | [Lens-Platform] 路径与回收 [Lens-Contract] 断言 [Lens-Security] 浏览器与权限 [Lens-Harness] ACP [Lens-Governance] 依赖 | 单变更与全仓规格通过且无有效高危 | passed | af14d233 工作树六产物，单变更和全仓规格通过，R1 独立双视角零问题 |
| 集成交付门禁 | reviewer + tester | [Lens-Platform] 三平台 [Lens-Security] 脱敏 [Lens-Contract] 验签 [Lens-Harness] 授权 [Lens-Governance] 门禁真实性 | 同 SHA 独立验收与高危闭环 | passed | 95f2955c492036c502bda232f2400717827922f8，独立 R1 零问题，无需 R2，tester 在 Windows 通过 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 无用户流程、传输或协议变化
alternative_checks:
  - 远程认证和工作树集成回归
  - ACP 授权与宿主布局测试
```

## Risks

平台专属密钥和扩展属性仅在相应系统验证，受限项单列。

## Handoff

仅交接干净本地提交。原始日志置于 `testing/runs/narrow-platform-boundaries/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PLAT-025 | tester (Windows) | 95f2955c492036c502bda232f2400717827922f8 | passed | 本机布局、重复准备、身份与路径测试通过 |
| PLAT-026 | tester (Windows) | 95f2955c492036c502bda232f2400717827922f8 | passed | DPAPI、隔离、JWS 原文字节及验签、篡改与服务端反例通过 |
| PLAT-027 | tester (Windows) | 95f2955c492036c502bda232f2400717827922f8 | passed | workspace 21 例及 Git 隔离集成 3 例通过 |
| PLAT-028 | tester (Windows) | 95f2955c492036c502bda232f2400717827922f8 | passed | 授权端到端 1 例、治理 9 例、ACP 恢复 1 例通过，使用受管进程和模拟驱动 |
| PLAT-029 | tester (Windows) | 95f2955c492036c502bda232f2400717827922f8 | passed | 依赖门禁 15 例，默认客户端 8 例与文档 1 例，native 库、桌面默认及进程内构建通过 |

独立测试日志见 `testing/runs/narrow-platform-boundaries/tester-*.log`。Windows 全特性库 487 通过。macOS、Linux、物理 TPM、真实驱动及实际浏览器拉起均为 `not-run`。开发者另验全目标编译、严格 Clippy、格式、完整构建、文档测试 19 例及桌面多节点回归 6 例。
