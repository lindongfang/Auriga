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
| 集成交付门禁 | 独立 reviewer、tester | [Lens-Harness] [Lens-Platform] [Lens-Security] [Lens-Contract] [Lens-Governance] 真实断言、关停与脱敏 | 同提交独立验证，逐项披露限制，阻断问题闭环 | passed | `eef268cd`，R1 两项经原审查者销单，R1 -> R2 (clean-pass)，独立 tester 增量复验通过 |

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
| ACPMAT-R1-01 | R1 reviewer | blocker | `f43af189` | 直接拼接会把替换和跨条目增量误判成目标应答 | `eef268cd` | closed | 独立 tester 复验追加、替换和跨条目隔离，R1 销单，R2 通过 |
| ACPMAT-R1-02 | R1 reviewer | minor | `f43af189` | 单有启动说明不足以证明预览找回首轮 | `eef268cd` | closed | 首轮标记负例及两组实际预览复验，R1 销单，R2 通过 |

## Verification Results

Windows 独立验收和 R2 检视绑定干净提交 `eef268cdb0500b5c139a842dfbf14481750abd98`。修复仅涉及消息和预览断言，未受影响的检查复用首次独立验收。版本与公开入口见[实机矩阵](../../../../docs/test/codex-dual-track-verification.md)。脱敏记录位于 `testing/runs/verify-real-acp-matrix-529/tester-*.log`。门禁结论针对测试工具及报告准确性，各工具实测结果单列。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACPMAT-001 | 独立 tester | `f43af189` | passed | agy 与自定义 OpenCode 的非推理和独立模式字段探针各 1 例，均退出 0。agy 发现 4 个模式，OpenCode 原始 2 个而宿主 0 个。Pi 适配器握手成功 |
| ACPMAT-001 | 独立 tester | `f43af189` | not-run | Pi 建会话返回 `HarnessAuthRequired`，探针退出 101。没有独立登录，后续真实操作未执行 |
| ACPMAT-002 | 独立 tester | `f43af189` | failed | agy 接受显式模式，恢复空会话后当前值不匹配。恢复本身成功，进程归零 |
| ACPMAT-002 | 独立 tester | `eef268cd` | passed | OpenCode 默认服务首轮、在途取消、列表命中、6 条预览含根助手首轮回复、同 ID 恢复和续聊、关闭归零 |
| ACPMAT-002 | 独立 tester | `eef268cd` | failed | 同一实机探针图片应答不匹配，退出 101。未据此判定失败原因 |
| ACPMAT-002 | 独立 tester | `eef268cd` | passed | 单列真实 Pi 加本机模拟模型，4 条预览含首轮回复、4 次请求、1 次流中断、1 次 PNG 输入，退出 0 |
| ACPMAT-003 | 独立 tester | `f43af189` | passed | PV3 初跑 D1 路由失败，退出 101，原因未定。加 `--test-threads=2` 重跑 17/17，治理和依赖护栏 22/22，均退出 0 |
| ACPMAT-004 | 独立 tester | `eef268cd` | passed | PV1 格式、Clippy、默认测试 4 过 2 忽略，PV4 结构、全仓规格与差异检查均退出 0，无新增泄露候选 |

未执行项还有 macOS、Linux、agy 与 Pi 的真实模型回合、OpenCode 模式切换和同时缺少两种恢复能力的真实样本。无三次复发待晋升条目。
