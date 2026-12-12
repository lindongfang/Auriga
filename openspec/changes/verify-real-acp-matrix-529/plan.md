# Plan

## Execution Model

在干净基线 `462626e2` 上准备验收，主执行者负责测试工具及记录，独立 tester 设计用例，编码前由独立 reviewer 审查。集成以单一本地干净提交交给不继承开发对话的 tester 与 reviewer。按仓库两步收敛规则处理发现。

## Parallel Assessment

安装版本核对和用例审阅可以并行。实机按工具逐一跑，独立验证阶段不并行写文件。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 真实入口与能力对照 | 无 | coder | `crates/host/tests/real_acp_matrix.rs`、`docs/test/codex-dual-track-verification.md` | 通用探针、边界测试及复跑说明 | PV1、PV2 |
| WP2 | SC1 至 SC3 收集证据并分类 | WP1 | coder | `docs/test/codex-dual-track-verification.md` | 分版本矩阵、受控对照、差距 | PV2 至 PV4 |
| WP3 | 独立验证与检视 | WP2 | tester、reviewer | `openspec/changes/verify-real-acp-matrix-529/` | 门禁结论与摘要 | PV1 至 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 提供统一入口 | 测试发现、错误分支及清理 |
| 2 | WP2 | 依赖探针实测 | 按工具对照声明及实测 |
| 3 | WP3 | 固定交付快照 | 全部适用项及未运行原因 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo fmt --all --check`、`cargo clippy -p auriga-host --locked --test real_acp_matrix -- -D warnings`、`cargo test -p auriga-host --locked --test real_acp_matrix` | 格式、静态检查、判定逻辑回归；默认不启动实机 |
| PV2 | 根目录按 [ACPMAT-001、ACPMAT-002](tests.md) 逐工具显式运行 | 两种真实工具，至少一种自定义；逐项校核握手、生命周期和能力，受限项单独记录 |
| PV3 | 根目录按 ACPMAT-003 定向运行，另跑 `cargo test -p auriga-host --locked --test harness_governance_rules --test workspace_dependency_rules` | 非零命中，线缆与护栏通过，模拟单列 |
| PV4 | 根目录 `node testing/suites/verify-suite.mjs --change verify-real-acp-matrix-529`、`npm run check:spec`、`git diff --check` | ACPMAT-004 脱敏、版本对应、链接与结构 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] [Lens-Platform] [Lens-Security] [Lens-Contract] [Lens-Governance] 真实边界、隔离、零覆写 | 两项规范校验通过且高危清零 | passed | R1，基线 `462626e2` 与本变更规划（`skip_specs: true`），两项规范校验已通过。对照 #529、宿主端口与 ACP-085 用例核实样本去重、实机与受控证据分列、恢复零覆写、隔离关停与脱敏要求，0 findings。实机结果留待集成验收。 |
| 集成交付门禁 | 独立 reviewer、tester | [Lens-Harness] [Lens-Platform] [Lens-Security] [Lens-Contract] [Lens-Governance] 真实断言、关停与脱敏 | 同提交独立验证，逐项披露限制，阻断问题闭环 | blocked | R1 对 `f43af189` 提出两项，待原审查者复核与 R2 收敛审 |

## Main E2E

```yaml
mode: required
```

按实机指南在独立用户环境、临时工作区和数据目录以生产宿主驱动连接真实 ACP。观察实际进程回收。凭据缺失只运行允许的非推理阶段，禁止将模拟输出代签。

## Risks

不合格的可执行入口、平台或独立凭据导致的未运行按工具列出。版本不兼容等真实失败保留阶段与错误类。

## Handoff

交付本地分支 `codex/issue-529-real-acp-matrix` 干净提交、仓库规则、本目录产物、手册和 PV1 至 PV4 命令。独立会话不接收开发对话，只将脱敏证据放到 `testing/runs/verify-real-acp-matrix-529/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ACPMAT-R1-01 | R1 reviewer | blocker | `f43af189` | 直接拼接会把替换和跨条目增量误判成目标应答 | 待复核 | open | 复验追加、替换、不同消息隔离及实机结果 |
| ACPMAT-R1-02 | R1 reviewer | minor | `f43af189` | 单有启动说明不足以证明预览找回首轮 | 待复核 | open | 复验根助手首轮标记及启动说明负例 |

## Verification Results

Windows 开发自测的版本、入口与操作结果见[实机矩阵](../../../docs/test/codex-dual-track-verification.md)。PV1、PV3、PV4 通过。PV2 按操作保留结果，包括 OpenCode 识图不匹配、Pi 建会话要求认证。验收对象是能否复现并如实报告这些边界，测试工具交付不代表各厂商所有能力均通过。待独立验收。
