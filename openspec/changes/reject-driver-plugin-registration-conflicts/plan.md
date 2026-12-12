# Plan

## Execution Model

基线 `85b85bac`，本地分支 `codex/issue-506-driver-registration`，起始工作树干净。独立 tester 起草 [验收用例](tests.md)，独立 reviewer 审查六份产物。编码前门禁通过且获准实施后，由 coder 在本分支完成修改与自测。验收与检视各用独立会话，不继承开发对话。

## Parallel Assessment

注册接口、内置工厂与适配器的签名相互影响，WP1 一次迁移直接调用者。WP2 在新接口稳定后补强集成断言，与 WP1 串行，避免并写同一测试文件。WP3 在干净提交上并行验收和检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 注册原子性、别名、目录校验和错误传播 | 无 | coder | `crates/host/src/harness_adapter/`、`crates/host/src/runtime.rs`、`crates/host/src/bin/auri.rs`、`crates/host/src/storage_ops.rs`、`crates/host/src/probe_harness.rs`、`crates/host/src/lib.rs`、`crates/host/tests/` 中直接调用点、`docs/architecture/modules.md` | 可失败的生产装配、单测隔离的后端替换、调用点与接入说明 | PV2、PV3 |
| WP2 | SC2–SC3 实际分流、资源去重、缓存与出站回归 | WP1 | coder | `crates/host/src/harness_adapter/` 单测及接口注释、`crates/host/tests/` 中 PV3 涉及的用例和受管替身、`openspec/changes/reject-driver-plugin-registration-conflicts/tasks.md` | 五入口反例、计数与实收报文断言、开发任务记录、集成提交 | PV1–PV4 |
| WP3 | 单一提交独立验收与检视 | WP2 | tester 与 reviewer | 受测源码只读，原始证据存 `testing/runs/reject-driver-plugin-registration-conflicts/`，结论回填 `openspec/changes/reject-driver-plugin-registration-conflicts/plan.md` 和 `tasks.md` | 逐例结果、检视结论与问题闭环 | PV1–PV4 和受测提交差异 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先以旧接口复现缺陷，再统一登记与构造调用 | 拒绝后的对象身份、路由、目录及生产构建 |
| 2 | WP2 | 集成测试调用正常库，校验 WP1 的真实边界 | 重跑单测、五入口、两轨线缆及工程检查 |
| 3 | WP3 | 验收和检视针对相同版本 | 修复另提新提交，按影响重测并由原提出者销单 |

## Project Verify

下列命令均在仓库根目录执行。用例入口和可观察结果以 [tests.md](tests.md) 为准，检查实际运行数量及断言，禁止把零匹配或仅编译计作通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change reject-driver-plugin-registration-conflicts`、`npm run check:spec` | ACP-063 至 ACP-069 覆盖全部增量场景，结构与全仓规范通过 |
| PV2 | `cargo test --locked -p auriga-host --lib --bin auri`、`cargo check --locked -p auriga-host --lib --bins` | ACP-063 至 ACP-068 的单测与正常库构建。先在旧接口断言同名注册后首项仍为原对象、同前缀第二项未入表，记录两个断言各自失败，再验证修复后通过。编译报错不算缺陷复现 |
| PV3 | `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 后执行 `cargo test --locked -p auriga-host --test driver_isolation_and_concurrency --test harness_governance_rules --test workspace_dependency_rules --test harness_governance_d1_d11_e2e --test agy_acp_guardrails --test codex_app_server_interop --test standard_acp_interop -- --test-threads=2` | ACP-065、ACP-066、ACP-068、ACP-069。生产入口拒绝抢占，原路由和最长匹配正确，实收参数与恢复后的请求无隐式覆写，架构门禁无新增豁免 |
| PV4 | `npm run check`、`npm run build:rust`、`git diff --check`、`git status --short` | 验证 ACP-063 至 ACP-069 的集成版本，覆盖调用点编译、工作区契约及回归。区分本机与三平台 CI 证据，环境受限项单列 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 注册顺序、前缀归属、别名与共享后端、出站约束。[Lens-Security] 测试替换隔离、错误脱敏与失败后不可绕行 | PV1 通过，六份产物与 #506 一致，高危问题按规程收敛 | passed | R1 独立审阅 `85b85bac` 上的六份产物，PV1 通过。对照注册表、内置工厂、适配器和集成测试核对双向冲突、五入口分流、实例去重、替身隔离、脱敏传播与恢复报文。增量复核 ACP-063 的空白主 ID 夹具及 ACP-068 的锁失效拒写、原路由和排空计数，符合设计。0 findings，R1 通过。 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Harness] 核查真实分流、钩子与后端计数、恢复不回环。[Lens-Security] 检查失败路径、生产可见性、日志与复现证据 | 同一干净提交的必需用例通过，问题闭环 | pending | 尚未产生受测集成提交 |

两道门禁遵循 [检视规程](../../role/reviewer.md)。首轮有有效 blocker 或 major 时先由原检视者复核关闭，再由全新会话执行唯一一次 R2 收敛审。

## Main E2E

```yaml
mode: required
```

ACP-069 使用隔离目录内的真实无头宿主、本机协议客户端与受管测试子进程，覆盖按 ID 选路、新建、首轮、空闲后恢复和下一轮。核对进程实收参数、标准输入输出报文与关闭后的资源回收。冲突声明由同一生产装配函数的局部输入触发，不向发布入口添加故障开关。受控对端不代表厂商实机验收。

## Risks

仅检查目录计数可能遗漏后写替换，须比对对象身份、原路由及后端调用。两个跨进程测试程序必须与受测提交共同构建，防止误用旧产物。预留前缀认领与历史数据迁移仍属其他子单。

## Handoff

开发任务随产品和验收代码一同提交，集成任务保持未勾选。以 `git rev-parse HEAD` 和干净工作树交接，记录受测提交、实际命令和失败证据。集成通过后仅以纯文档修改收尾。未经要求不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

目前为编码前规划，尚无受测集成提交。ACP-063 至 ACP-069、PV2–PV4 均为 `not-run`，等待实现后由独立执行者验收。
