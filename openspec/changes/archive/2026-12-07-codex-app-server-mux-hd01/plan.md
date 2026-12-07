# Plan

## Execution Model

- 执行：主执行者统筹，按 `WP1 -> WP2` 在本地工作分支 `issue338_auriga`（基线 `9c13641a`）串行推进开发与单元测试/跨进程模拟桩测试闭环，提交干净的受测集成 `commit SHA` 后停手交接给独立 `tester` 与独立 `reviewer`。
- 隔离：`tests.md` 已由不参与业务编码的独立 `tester` 子会话（`7cc705f1-970e-4234-bcdc-e3d70e90840c`）起草；编码前门禁与集成交付门禁均交由不继承开发对话的独立子会话执行。
- 门禁：严格执行两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change codex-app-server-mux-hd01` 与 `npm run check:spec` 通过后，由独立 `reviewer` 对照绑定 `[Lens-*]` 审阅全部规划产物并达成收敛判据后标 `passed`）；② 集成交付门禁（针对同一本地分支干净 `commit SHA`，由独立 `tester` 与独立 `reviewer` 并行验收与靶向检视并达成收敛闭环）。

## Parallel Assessment

- `WP1` 在 `protocol.rs` 与 `connection.rs` 定义 `ThreadUnsubscribe*` 协议模型、内部 `CodexInboundDispatcher` 分发接口与单次调用 `OnResponseSync` 建连钩子；`WP2` 的 `mux.rs`、`lib.rs` 重导出及 `tests/codex_app_server_mux.rs` 跨进程测试直接消费 `WP1` 的底层能力。
- 两个工作包位于同一 `auriga-harness-driver` Crate 内且存在直接编译依赖，按 `WP1 -> WP2` 在当前 worktree 串行实施最为紧凑高效，零跨包写冲突且避免重复冷编译开销。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现 `thread/unsubscribe` 原生线程卸载协议 DTO（`ThreadUnsubscribeParams`、`ThreadUnsubscribeStatus`、`ThreadUnsubscribeResult`）与 `CodexAppServerConnection::thread_unsubscribe`，并在保持既有单会话接口向后兼容前提下抽离内部 `CodexInboundDispatcher` 与请求级 `thread_start_with_hook` / `thread_resume_with_hook`（`CMUX-001`, `CMUX-002`） | none | coder | `crates/harness-driver/src/engines/codex_app_server/protocol.rs`, `crates/harness-driver/src/engines/codex_app_server/connection.rs` | `thread/unsubscribe` 协议编解码/错误脱敏实现、可复用入站分发钩子及对应单元测试 | `cargo test -p auriga-harness-driver --lib --locked` |
| WP2 | 新建 `mux.rs` 实现 `CodexMultiplexConfig`、`CodexMultiplexClient`、`CodexThreadRouteConfig`、`CodexThreadRouteHandle` 与 `connect_codex_multiplex_client`，在 `mod.rs` 与 `src/lib.rs` 完成公开导出，补充多路分流状态机单测与 `tests/codex_app_server_mux.rs`（`Cargo.toml` 声明 `harness = false`）跨进程模拟桩测试及 Red Check（`CMUX-001`, `CMUX-003`, `CMUX-004`, `CMUX-005`） | WP1 | coder | `crates/harness-driver/src/engines/codex_app_server/mux.rs`, `crates/harness-driver/src/engines/codex_app_server/mod.rs`, `crates/harness-driver/src/lib.rs`, `crates/harness-driver/Cargo.toml`, `crates/harness-driver/tests/codex_app_server_mux.rs` | 多路分流器完整实现、公开导出、单测与跨进程受管模拟桩集成测试套件 | `cargo test -p auriga-harness-driver --locked; cargo clippy -p auriga-harness-driver --all-targets -- -D warnings; cargo test -p auriga-host --test workspace_dependency_rules --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定 `protocol.rs` 卸载原语与 `connection.rs` 内部可插拔分发钩子，确保既有单会话测试零回归 | `cargo test -p auriga-harness-driver --lib --locked` |
| 2 | WP2 | 基于 `WP1` 构建 `mux.rs` 多路分流器、顶层公开导出与跨进程受管模拟桩集成测试，并完成工作区依赖与编译回归校验 | `cargo fmt --all -- --check; cargo clippy -p auriga-harness-driver --all-targets -- -D warnings; cargo test -p auriga-harness-driver --locked; cargo test -p auriga-host --test workspace_dependency_rules --locked; cargo check -p auriga-host --tests --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change codex-app-server-mux-hd01` & `npm run check:spec`（worktree 根） | 规划产物结构、`skip_specs: true` 下 `SC1`..`SC4` 四列映射 100% 覆盖、全局用例 ID 唯一性及相对链接合法性全部通过 |
| PV2 | `cargo fmt --all -- --check` & `cargo clippy -p auriga-harness-driver --all-targets -- -D warnings`（worktree 根） | 覆盖 `CMUX-001` 代码格式与 `auriga-harness-driver` 全目标 Clippy 零警告门禁 |
| PV3 | `cargo test -p auriga-harness-driver --locked`（worktree 根） | 覆盖 `CMUX-001`..`CMUX-005` 全部单元测试、既有 `acp_driver_integration` 回归与新增 `codex_app_server_mux` 跨进程模拟桩测试，全部通过且受管子孙进程 100% 归零 |
| PV4 | `cargo test -p auriga-host --test workspace_dependency_rules --locked` & `cargo check -p auriga-host --tests --locked`（worktree 根） | 覆盖 `CMUX-001` 7-Crate 单向依赖门禁（零 `auriga-contract` 依赖、零新增第三方依赖）及上游 `auriga-host` 零改动向后兼容编译验证 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 `reviewer` 子会话（不继承开发与 `tests.md` 起草对话） | `[Lens-Platform]`（无 Shell 受管进程组拉起/整树强杀回收、三线程管道退出排空与 `harness = false` 零 `stdout` 污染）、`[Lens-Contract]`（`thread/unsubscribe` 省略 `jsonrpc` 头、显式 `Visitor::visit_map` 保真大数与 `extra`、未知状态 `Unknown` 兜底及 `-32601` 映射）、`[Lens-Security]`（读线程 `OnResponseSync` 零窗口注册与取消回滚、`collabAgentToolCall` 四重归属防跨树抢占、越权反向请求即时取消、跨树伪造 `resolved` 拦截、锁外观察器防死锁及诊断脱敏） | `verify-suite.mjs --change codex-app-server-mux-hd01` 与 `npm run check:spec` 通过且无未闭环有效 `blocker`/`major` | passed | R1 独立 `reviewer`（`6d3ba325-9293-467f-aaa7-1cf61213f90b`）按 `[Lens-Platform]`/`[Lens-Contract]`/`[Lens-Security]` 完成全量核查（对照 Issue `#338` 与 `codex-cli 0.172.0` 官方 v2 Schema 实测对齐，`0 blocker / 0 major / 0 minor`，1 轮直通；详录见 `testing/runs/codex-app-server-mux-hd01/pre-code-review.md`） |
| 集成交付门禁（绑定受测集成 `commit SHA`） | 独立 `reviewer` 子会话（不继承开发对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`，核查 `git diff 9c13641a..<tested-sha>` 写范围边界、四路径反向请求仲裁与单会话挂起计数隔离、慢消费满队舱壁熔断、Red Check 证据及 `CMUX-001`..`CMUX-005` 断言防假阳性 | 全部有效高危问题达成两步收敛闭环且 `Verification Results` 与实际产出一致 | passed | R1 独立 `reviewer`（`0935b755-0f5c-49a8-a128-97c5fd5c14e3`）针对受测 commit `d244259c`（`9c13641a..d244259c092a9db03824f70536c4e89d8b42e7ed`）按 `[Lens-Platform]`/`[Lens-Contract]`/`[Lens-Security]` 完成全量代码、Red Check 与 `CMUX-001`..`CMUX-005` 防假阳性核查（`0 blocker / 0 major / 0 minor`，1 轮直通；详录见 `testing/runs/codex-app-server-mux-hd01/delivery-review-r1.md`） |

## Main E2E

```yaml
mode: not-applicable
reason: isolated-internal-module
basis: '本次变更仅在 auriga-harness-driver 内部新增 L2 协议原语与单连接多会话分流器底座，不修改 auriga-host、auriga-control-plane、auriga-contract 或桌面客户端，尚未产生宿主端到端用户表面（全栈接入由 Wave 2 HA-02 承接）'
alternative_checks:
  - 'cargo test -p auriga-harness-driver --locked'
  - 'cargo clippy -p auriga-harness-driver --all-targets -- -D warnings'
  - 'cargo test -p auriga-host --test workspace_dependency_rules --locked'
  - 'cargo check -p auriga-host --tests --locked'
```

## Risks

- **单会话慢消费引发跨会话队头阻塞** → 为每个会话配置独立有界通道（默认 `1024`，最小钳位 `16`），读线程统一使用 `try_send`；单会话溢出时仅隔离关闭该会话路由并锁存传输错误，保护同连接其余会话与一元 RPC 零阻塞。
- **单会话挂起审批期间直接注销/`Drop` 导致对端线程悬挂** → 单会话注销原子摘除归属自身的未决反向请求后，若底层连接仍存活则主动向 `stdin_queue` 补写失败关闭取消响应（审批 `"cancel"` / 提问空答案），确保对端立即结束等待。
- **读线程持锁触发外部观察器导致同线程重入死锁** → 将 `MuxRoutingTable` 锁严格限制在纯内存映射与计数器操作，所有外部回调（`thread_established_observer`、`notification_observer`、`approval_router`、`user_input_router`）均在释放表锁后调用。

## Handoff

- 交接仓库与分支：`C:\Users\jack\.gemini\antigravity\worktrees\Auriga\issue338_auriga`（本地分支 `issue338_auriga`，基线 `9c13641a`，未获明确要求严禁推送远端或触碰主仓 `main`）。
- 交接规则：`AGENTS.md`、`openspec/config.yaml`、`openspec/role/{coder,tester,reviewer}.md`、变更目录 `openspec/changes/codex-app-server-mux-hd01/` 及本地忽略运行日志目录 `testing/runs/codex-app-server-mux-hd01/`。
- 独占写范围：`crates/harness-driver/src/engines/codex_app_server/{mod.rs, protocol.rs, connection.rs, mux.rs}`、`crates/harness-driver/src/lib.rs`、`crates/harness-driver/Cargo.toml`、`crates/harness-driver/tests/codex_app_server_mux.rs`（严禁修改 `crates/contract`、`crates/control-plane`、`crates/host` 与 `clients/*`）。
- 受测集成 `commit SHA`：`d244259c092a9db03824f70536c4e89d8b42e7ed`（`1.1`、`1.2`、`2.1` 全部完成，双独立门禁通过）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：`d244259c092a9db03824f70536c4e89d8b42e7ed`（基于 `origin/main` 基线 `9c13641a`）
- 执行者与环境：不继承开发对话的独立 `tester`（`24f42c98-b046-4d5a-9e72-de844df584b2`）与独立 `reviewer`（`0935b755-0f5c-49a8-a128-97c5fd5c14e3`）；Windows 11（`10.0.26300.0`），`rustc 1.98.1`、Node.js `v22.20.0`、`codex-cli 0.172.0`（Schema 对照与版本核查）；原始日志留存于被忽略目录 `testing/runs/codex-app-server-mux-hd01/`（`integration-test.log`、`red-check.log`、`pre-code-review.md`、`delivery-review-r1.md`）。
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change codex-app-server-mux-hd01`：exit 0
  - `npm run check:spec`：exit 0
  - `cargo fmt --all -- --check`：exit 0
  - `cargo clippy -p auriga-harness-driver --all-targets -- -D warnings`：exit 0
  - `cargo test -p auriga-harness-driver --locked`：exit 0（23 单测 + 14 `acp_driver_integration` + 5 `codex_app_server_mux` 合计 42 项通过）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`：exit 0（8/8 通过）
  - `cargo check -p auriga-host --tests --locked`：exit 0（上游零改动向后兼容编译通过）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CMUX-001 | independent `tester` (`24f42c98`) | `d244259c` | passed | 改动严格收敛于 `crates/harness-driver/` 独占范围（零第三方依赖新增，上层与兄弟 Crate 零改动）；公开类型完整导出；Clippy 全目标零警告、`workspace_dependency_rules` (8/8)、`auriga-host` 零改动编译及 `CMUX-001_backward_compatible_single_session_and_exports`（含 `AURIGA_*` 环境剥离与既有单会话回归）全绿 |
| CMUX-002 | independent `tester` (`24f42c98`) | `d244259c` | passed | 单测与跨进程 `CMUX-002` 验证出站省略 `jsonrpc` 头、`unsubscribed`/`notSubscribed`/`notLoaded` 与 `Unknown` 前向容错、超 `2^53` 大整数 `900719925474099312345` 保真、缺失 `status` 拒绝、`-32601 -> CapabilityUnsupported("thread/unsubscribe")`、`401`/`429`/`-32000` 脱敏零秘文泄漏及超时收口 |
| CMUX-003 | independent `tester` (`24f42c98`) | `d244259c` | passed | 单测与单线程 Runtime 冻结跨进程 `CMUX-003`（含 Red Check 确定性退化验证）证实读线程 `OnResponseSync` 零窗口接住同批紧邻通知/审批、空白响应 ID 回退、锁外观察器重入无死锁、并发逆序建连隔离、重名冲突拒覆盖、`Future` 取消零僵尸残留及 `collabAgentToolCall` 四重校验矩阵全通过 |
| CMUX-004 | independent `tester` (`24f42c98`) | `d244259c` | passed | 跨进程单受管连接并发承载 3 棵根+子会话树，流式增量、整数/字符串 ID 四态审批与多题提问零串台零漏接；会话 A 挂起 `2` 条期间会话 B/C 计数保持 `0`；跨树伪造 `serverRequest/resolved` 被拦截（含 Red Check 留证）、同树合法 `resolved` 零重复写回；越权/畸形/无回调/重复 ID 即时回写取消与未知方法 `-32601` 全通过 |
| CMUX-005 | independent `tester` (`24f42c98`) | `d244259c` | passed | 单会话 `unregister()` 与 `Drop` 仅摘除自身树路由、清零计数并向存活连接补写失败关闭取消响应，共享进程 PID 存活且其余会话正常完结；慢消费容量钳位 `16` 满队仅隔离熔断慢会话；`stdout` EOF / 超 `4 MiB` / 非法帧向全部活跃句柄广播关闭且主/孙进程 PID 100% 彻底回收 |

- 未执行项与已知限制：本变更为 L2 驱动内部协议与单连接分流底座（`skip_specs: true`），已在 Windows 本地基于真实 OS 受管进程管道与确定性模拟桩完成全部验证；Linux/macOS 真机执行由三平台 CI 矩阵承接，宿主层 `SharedCodexDaemon` 全栈接入与真实云端模型会话由后续 Wave 2 `#342`（`HA-02`）承接。
- 问题关闭依据：none（编码前与集成交付双门禁均为 `0 findings` 1 轮直通）。
