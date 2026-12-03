# Plan

## Execution Model

- 从 `main` 的 `7136ac81ae4a` 建立 `fix/codex-acp-interop`，使用 `D:/Project/Auriga-codex-acp-interop` 与其专属构建目录。原 M2-2 工作区持续独立开发。
- 独立 `tester` 拟定用例。机器门禁通过后由独立 `reviewer` 做编码前审阅。实现及自测完成后，用同一干净集成提交交接独立集成验收和检视。

## Parallel Assessment

驱动的响应 DTO 是宿主会话泵的输入，先冻结驱动契约。宿主修改和真实探针都触及宿主集成测试夹具，按顺序集成。正式 `tester` 和 `reviewer` 可针对固定提交并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 初始化、v1 参数、两版提示词响应和标准 v2 审批解码，ACP-010 至 ACP-012、ACP-015、ACP-016、ACP-018、ACP-019 | none | coder | `crates/harness-driver/src/`、`crates/harness-driver/tests/` | 精确线格式、失败回收与回归测试 | PV2 |
| WP2 | 宿主有界会话泵、流式增量归属及 v2 前台回合状态，ACP-011、ACP-013 至 ACP-017、ACP-019 | WP1 | coder | `crates/host/src/harness_adapter.rs`、`crates/host/src/control_store.rs`、`crates/host/tests/`、`crates/control-plane/src/ports/`、`crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/domain/ops.rs`、`crates/control-plane/src/m2_tests.rs` | 回合时序、审批取消、审计与重放恢复、失败隔离 | PV3 |
| WP3 | 加固真实探针并核对公开验收说明，ACP-020 | WP2 | coder | `crates/host/tests/headless_session_loop.rs`、`crates/host/tests/support/`、`README.md`、`docs/roadmap.md` | 具有整体截止和严格断言的独立 L6 入口 | PV4 |
| WP4 | 固定受测集成提交并完成独立验收、检视及结果回填 | WP1、WP2、WP3 | tester & reviewer | `openspec/changes/codex-acp-interop/plan.md`、`openspec/changes/codex-acp-interop/tasks.md` | 独立证据及已关闭的问题 | PV1 至 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先确定下行 DTO 和协商行为 | PV2 |
| 2 | WP2 | 接入定序并迁移调用方夹具 | PV2、PV3 |
| 3 | WP3 | 在真实入口上验证协议行为 | PV3、PV4 |
| 4 | WP4 | 固定单一集成提交 | PV1 至 PV4 |

## Project Verify

以下命令均在本变更的独立 worktree 根目录运行。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change codex-acp-interop` 与 `npm run check:spec` | 变更和长期用例映射、目录及链接均通过 |
| PV2 | `cargo test -p auriga-harness-driver --test acp_driver_integration --locked` | ACP-010 至 ACP-012、ACP-016、ACP-018、ACP-019 的驱动断言通过 |
| PV3 | `cargo test -p auriga-host --test mock_acp_harness --test headless_session_loop --test m2_collab_approvals --test codex_acp_interop --locked`、`cargo test -p auriga-host --test storage_integration --locked cstr_006` 与 `cargo test -p auriga-control-plane --lib --locked m2_tests` | 覆盖宿主回合、审批与审计定案、强制退出、两版夹具、内存与 SQLite 语义一致性及 M2-1 回归 |
| PV4 | `cargo test -p auriga-host --test headless_session_loop --locked -- --ignored --exact daem_007_real_codex_acp_e2e` | 实际执行一个本地 L6 探针。SC3 全部有证据才能通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] [Lens-Platform] [Lens-Security] 双版本线格式、根会话终态顺序、受管进程资源与验收真实性 | PV1 通过，协议与安全高危发现闭环 | passed | `7136ac81ae4a` 规划基线。R1 Tech/Sec 与 Spec/QA → R2 clean-pass，同会话闭合 ACP-017 的局部断言 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] [Lens-Platform] [Lens-Security] 固定提交差异、错误与取消、真实流和停机脱敏证据 | 必需用例通过，全部有效高危发现闭环 | passed | `675aeafe22b132814ed59a2a80d1acf72fab3819`。R1 五项闭环，R2 局部问题经同会话复核关闭。独立 tester 在同一快照通过必需用例 |

## Main E2E

```yaml
mode: required
```

`DAEM-007` 通过真实无头宿主、进程内协议客户端、受管真实适配器及已认证 Codex 模型验证。使用隔离临时数据和有界回收，单独记录真实与确定性用例结果。

## Risks

- v2 的初始 `idle`、分支互相交错的状态及迟到消息均可能误结束回合，由 ACP-013、ACP-014、ACP-017 约束。
- Windows JS 包入口通过临时原生启动器直接转交 stdio。真实 L6 入口或认证有变化时按实际状态记录。
- M2-2 并行修改下行驱动。集成前同步评估其修改，避免较晚合入的 `agentInfo` 观测及模拟夹具覆盖新协议语义。

## Handoff

- 目标分支 `fix/codex-acp-interop`。用干净、固定的本地集成 SHA 交接，保证开发、独立验收与检视使用同一份代码。
- 参考 [提案](proposal.md)、[增量规格](specs/acp-driver/spec.md)、[设计](design.md) 和 [验收用例](tests.md)。本地证据位于 `testing/runs/codex-acp-interop/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ACP-R1-01 | R1 Spec/QA | blocker | planning | PV3 漏编译独立模拟子进程 | planning | closed | 原审查者复核通过 |
| ACP-R1-02 | R1 Spec/QA | major | planning | L6 客户端帧无法单独证明协商版本、真实终态或无工具调用 | planning | closed | 原审查者复核通过 |
| ACP-R1-03 | R1 Spec/QA | major | planning | 显式错误或未分类停止原因需要独立结果 | planning | closed | 原审查者复核通过 |
| ACP-R1-04 | R1 Spec/QA | major | planning | v2 审批主体形状与分层断言缺失 | planning | closed | 原审查者复核通过 |
| ACP-R1-05 | R1 Tech/Sec | major | planning | 自主前台活动可能误归属到当前提示词 | planning | closed | 原审查者复核通过，绑定插入 ID 所在活动窗口 |
| ACP-R1-06 | R1 Tech/Sec | major | planning | 提交和取消顺序及取消前置钩子未收口 | planning | closed | 原审查者复核通过，队列送出证明与连接退出 |
| ACP-R1-07 | R1 Tech/Sec | major | planning | 对端取消需要定位并精确关闭审批卡 | planning | closed | 原审查者复核通过，同连接原 RPC ID 精确撤销 |
| ACP-R1-08 | R1 Tech/Sec | major | planning | 旧版恢复重放写满通知队列 | planning | closed | 原审查者复核通过，恢复阶段并行排空重放 |
| ACP-R1-09 | R1 Tech/Sec | major | planning | 提示确认后丢失致命帧错误 | planning | closed | 原审查者复核通过，保留关闭原因 |
| ACP-R1-10 | R1 Tech/Sec | major | planning | 探针超时与强制回收失败可能弃置清理 | planning | closed | 原审查者复核通过，确定性测超时后完成停机 |
| ACP-R2-01 | R2 | minor | planning | 需在已关联根回合中观察另一会话的终态 | planning | closed | R2 同会话复核 ACP-017① 通过 |
| ACP-GATE-01 | 独立集成 tester | major | `cb29c8daac` | ACP-015 一个确认前取消分支偶发未收到撤销响应。测试曾并行提交两个独立上行命令 | `77553b3595` | closed | 原 tester 复验 6 用例通过，定向 ACP-015 另连续 3 次通过 |
| ACP-INT-01 | 集成交付 R1 | major | `cb29c8daac` | 提示词确认前可能等待满载 actor 通道 | `591794eb19` | closed | 宿主积压用例与 R1 复核通过 |
| ACP-INT-02 | 集成交付 R1 | major | `cb29c8daac` | 自主活动终态可能错误归属下一轮，等待旧活动时须继续接收审批与取消 | `14697e3e43` | closed | 自主活动审批和待发提示词取消用例通过，R1 关闭 |
| ACP-INT-03 | 集成交付 R1 | major | `cb29c8daac` | 非根审批可能落入根会话，贴邻建立响应的根审批也需正确分类 | `14697e3e43` | closed | 非根与建立后相邻根审批用例通过，R1 关闭 |
| ACP-INT-04 | 集成交付 R1 | major | `cb29c8daac` | 本机审批与下行撤销竞争可能使卡片或审计记录与实际结果不一致 | `fa58903331` | closed | 审计定案失败恢复用例通过，R1 关闭 |
| ACP-INT-05 | 集成交付 R1 | major | `cb29c8daac` | 未响应回调可能阻塞反向取消回包 | `591794eb19` | closed | 反向取消和回调停机用例通过，R1 关闭 |
| ACP-INT-R2-01 | 集成交付 R2 | major | `fa58903331` | 持久幂等写入故障覆盖已生效审批结果，并使同键请求无法正常重放 | `675aeafe22` | closed | 双写故障下的成功返回、异参拒绝、持久重放和单次回包通过，R2 同会话关闭 |

## Verification Results

- 基线 `7136ac81ae4a`。Windows 本机直接运行 `DAEM-007` 返回退出码 `101`，在 `SessionPrompt` 返回 `ProtocolIncompatible`。
- Windows 独立 stdio 对照已复现错误 v2 `initialize`，并观测到合规 v1、v2 的真实模型文本与 `end_turn`。对照只验证外部适配器协议。
- 最终 Windows 定向 `cargo fmt --all --check`、`cargo clippy -D warnings`、PV1 通过。
- 严格握手夹具在旧驱动上命中缺少 `info`，`ACP-002` 退出 `101`。在隔离副本中将 v2 提交回包误当终态，`acp_013_014_correlates_root_activity_in_both_ack_orders` 因首段助手文本前出现终态而退出 `101`。正式代码回归通过。
- 独立 Windows 验收在 `675aeafe22b132814ed59a2a80d1acf72fab3819` 上通过宿主 24 项、控制面 M2 9 项及真实 `DAEM-007` 1 项。驱动 9 项和 SQLite 审计对照 1 项继承自对应源码相同的已验快照。
- Windows PV4 使用 `codex-acp` 2.13.0 与已通过 ChatGPT 登录的 Codex CLI 0.172.0，验证真实协商 ACP v2、插入确认、严格定序文本 `OK`、唯一 `end_turn`、零工具与审批、进程树回收和日志脱敏。原始证据保存于 `testing/runs/codex-acp-interop/`。
- 合并后在 `main` 提交 `e403976c`，使用同一适配器和 Codex CLI 版本在 Windows 复测 `DAEM-007` / `ACP-020`，执行 1 条且通过。macOS、Linux 的常规 ACP 回归已在主线 CI 通过，真实模型探针仍为 `not-run`。本地证据见 `testing/runs/m1-m2-main-e403976c/daem-007-codex-windows.log`。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
