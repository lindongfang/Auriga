# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在独立工作树 `D:\Project\Auriga\.worktrees\b06-elicitation`（分支 `feat/b06-elicitation`，基线 `origin/main` `333fd782`）实施并完成子包自测闭环，严禁触碰主工作区 `D:\Project\Auriga`；集成后由不继承 `coder` 对话的独立 `tester` 验收、独立 `reviewer` 检视。
- 隔离：`tester`（`tests.md` 起草与集成验收）与 `reviewer`（编码前与集成交付两道门禁）均使用不继承开发对话的独立子会话；串行开发在同一隔离工作树内顺序推进各包，不额外复制源码树。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change elicitation-barrier-b06` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Contract | Lens-Security | Lens-Platform]` 靶点审阅全部 6 份产物并达成收敛判据，标 `passed` 后方可开工）；② 集成交付门禁（锁定干净 Git `commit SHA` 后并行完成 `tester` 验收与 `reviewer` 交付检视）。

## Parallel Assessment

- `WP1`（`crates/harness-driver` 驱动协议归一化与连接引擎）与 `WP2`（`crates/control-plane` 端口扩展、单次裁决屏障与 `AttentionTracker`）无写范围重叠，均依赖已冻结的 `design.md` 与 `crates/contract` 契约，理论上可并行开发。
- `WP3`（`crates/transcript` + `crates/host` 适配器、`snapshot_adapter.rs` 与集成测试 `elicitation_barrier_e2e.rs`）依赖 `WP1` 与 `WP2` 提供的驱动类型、控制面 `HarnessPort` 事件及 `SessionHub::respond_elicitation` 接口，须在 `WP1` 与 `WP2` 完成后实施。
- 本次在单工作树串行推进 `WP1` → `WP2` → `WP3` → `WP4`（无需额外目录隔离）。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现 ACP `elicitation/create` 与 Codex `item/tool/requestUserInput` 反向请求拦截、归一化、能力声明、看门狗计数接入及对端取消处理（覆盖 `ACP-045`、`ACP-046` 驱动侧） | none | coder | `crates/harness-driver/src/elicitation.rs`, `crates/harness-driver/src/lib.rs`, `crates/harness-driver/src/engines/acp/connection.rs`, `crates/harness-driver/src/engines/acp/protocol.rs`, `crates/harness-driver/src/engines/codex_app_server/connection.rs`, `crates/harness-driver/src/engines/codex_app_server/mod.rs` | 独立 `elicitation.rs` 模块、双引擎反向提问拦截与脱敏 `Debug` 单元测试 | `cargo test -p auriga-harness-driver --locked` |
| WP2 | 实现控制面 `HarnessPort` 提问事件、`ElicitationTracker` 单次裁决屏障、`AttentionTracker` 联动、`SessionActor` 生命周期 fail-close 及 `elicitation_respond` 路由（覆盖 `SESS-031`、`SESS-032`、`PROT-034` 控制面侧） | none | coder | `crates/control-plane/src/ports/harness.rs`, `crates/control-plane/src/domain/mod.rs`, `crates/control-plane/src/domain/elicitation.rs`, `crates/control-plane/src/domain/attention.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs` | 独立 `domain/elicitation.rs`、`SessionActor` 薄委托、权鉴/抢答/脱敏/fail-close 单测 | `cargo test -p auriga-control-plane --locked` |
| WP3 | 打通 `transcript` 零迁移 `payload_json` 落盘还原、宿主双驱动路由适配与跨进程端到端集成验收（覆盖 `ACP-045`、`ACP-046`、`SESS-031`、`SESS-032`） | WP1, WP2 | coder | `crates/transcript/src/store.rs`, `crates/host/src/snapshot_adapter.rs`, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`, `crates/host/tests/mock_acp_harness.rs`, `crates/host/tests/mock_codex_app_server.rs`, `crates/host/tests/elicitation_barrier_e2e.rs` | `transcript` 还原单测、双后端提问路由与 `elicitation_barrier_e2e` 集成套件 | `cargo test -p auriga-transcript --locked` 与 `cargo test -p auriga-host --test elicitation_barrier_e2e --locked` |
| WP4 | 全仓工作区编译/Clippy/格式化、依赖门禁、跨端契约与规范校验，锁定干净受测集成 `commit SHA` 并完成独立交付门禁（覆盖 `PROT-034` 及全量回归） | WP1, WP2, WP3 | coder + independent tester + independent reviewer | `openspec/changes/elicitation-barrier-b06/plan.md`, `openspec/changes/elicitation-barrier-b06/tasks.md` | 干净受测 `commit SHA`、独立验收/检视证据及纯文档归档 | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `npm run check:spec`, `npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 下行驱动层零上层依赖，先冻结 `auriga-harness-driver` 公共反向提问 API | `cargo test -p auriga-harness-driver --locked` |
| 2 | WP2 | 控制面完成 `HarnessPort` 扩展与 `elicitation_respond` 串行屏障后即可供宿主适配器调用 | `cargo test -p auriga-control-plane --locked` |
| 3 | WP3 | 组合驱动层与控制面端口并补齐 `transcript` 与端到端集成验证 | `cargo test -p auriga-transcript --locked` 与 `cargo test -p auriga-host --test elicitation_barrier_e2e --locked` |
| 4 | WP4 | 全工作区质量基线、依赖门禁、规范校验与独立双人门禁收口 | `cargo test -p auriga-host --test workspace_dependency_rules --locked` 与全量 `clippy`/`fmt`/`check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test -p auriga-harness-driver --locked`（工作目录 `.worktrees/b06-elicitation`） | 覆盖 `ACP-045`、`ACP-046` 驱动层编解码、能力声明、`$/cancel_request` / `serverRequest/resolved` 与脱敏 `Debug`，退出码 `0` 且零失败/跳过 |
| PV2 | `cargo test -p auriga-control-plane --locked`（工作目录 `.worktrees/b06-elicitation`） | 覆盖 `SESS-031`、`SESS-032`、`PROT-034` 控制面鉴权、校验、抢答互斥、幂等、`AttentionTracker` 与四层单向依赖门禁，退出码 `0` |
| PV3 | `cargo test -p auriga-transcript --locked` 与 `cargo test -p auriga-host --test elicitation_barrier_e2e --test workspace_dependency_rules --test m2_collab_approvals --test codex_app_server_interop --test headless_session_loop --locked`（工作目录 `.worktrees/b06-elicitation`） | 覆盖 `ACP-045`、`ACP-046`、`SESS-031`、`SESS-032` 跨进程端到端链路、看门狗挂起、五步停机进程树回收、零哨兵文本泄漏与工作区依赖门禁，退出码 `0` |
| PV4 | `cargo test -p auriga-contract --all-targets --all-features --locked`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`npm run check:spec`、`npm run check:web`（工作目录 `.worktrees/b06-elicitation`） | 覆盖 `PROT-034` 契约零漂移、前端类型断言兼容、Clippy 零告警、格式化与规范全绿，且 `git diff --name-only origin/main` 零 `clients/*` 改动 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份产物方案与用例靶向审阅） | `independent-reviewer`（不继承规划/起草对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]` 核查 ACP `elicitation/create` 与 Codex `item/tool/requestUserInput` 线格式对齐、未归属请求不污染看门狗、`SessionWriteToken` 与并发单次裁决屏障、`AttentionTracker` 原子性、零表迁移落盘与全路径脱敏边界 | `verify-suite.mjs --change elicitation-barrier-b06` 与 `npm run check:spec` 通过且 R1/R2 达成零有效高危放行判据 | passed | R1（0 `blocker`、0 `major`，2 `minor` 实施提醒：覆盖无活跃回合断连 `fail_close_pending_elicitations`、空闲前置守卫及 `pending_reverse_kinds` `(corr_id, seq)` 清理） |
| 集成交付门禁（绑定受测 `commit SHA`） | `independent-reviewer`（不继承 `coder` 对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Platform]` 聚焦集成 `commit diff`、反向请求阻塞等待与停机清理竞态、并发抢答与 `response_committed` 两阶段一致性、日志/审计零泄漏与入库验收断言真伪 | 受测集成 `commit SHA` 工作区干净、`tester` 验收全部必需项通过且 R1/R2 零有效高危闭环 | passed | R1（集成 commit `bb628798`，`0 blocker`、`0 major`、`0 minor`：契约归一化、写令牌鉴权与 `Persistent` 单次屏障、`AttentionTracker` 零虚假 `Silent`、双驱动与四层单向依赖门禁及脱敏矩阵全部闭环通过） |

## Main E2E

```yaml
mode: required
```

端到端验收通过 `crates/host/tests/elicitation_barrier_e2e.rs`（依托隔离 `--data-dir`、`--log-dir`、进程内通道、`SqliteControlStore`、`TranscriptStore` v5、`TrustGate` 及可控 `mock_acp_harness` / `mock_codex_app_server` 子进程）验证完整 ACP 与 Codex 双向提问、看门狗挂起放行、并发抢答互斥、对端/用户取消、五步停机进程树归零与零敏感文本泄漏。

## Risks

- **Mock/第三方 ACP `initialize` `capabilities` 兼容性**：部分已有测试桩或外部服务可能检查 `initialize` 载荷，因此仅在配置了 `elicitation_router`/`elicitation_handler` 时发送 `{"elicitation":{"form":{}}}`，短连接保持 `None`。
- **Codex `item/tool/requestUserInput` 选项无独立 `id` 字段**：在驱动层以稳定唯一规则生成 `option_id`（同题重名选项追加 `#<idx>`）并在适配器维护 `option_id -> raw_label` 映射回写 `RequestUserInputResponse`，避免选项标签混淆。
- **并行分支 `#303`（`B-03`）合并接触面**：将核心状态机隔离至 `crates/harness-driver/src/elicitation.rs` 与 `crates/control-plane/src/domain/elicitation.rs`，使 `session_hub.rs` 保持薄委托。

## Handoff

- 编码前门禁交接目录：`D:\Project\Auriga\.worktrees\b06-elicitation\openspec\changes\elicitation-barrier-b06\`（分支 `feat/b06-elicitation`）。
- 集成交付门禁交接形式：在 `tasks.md` 勾选开发任务 `1.1`–`1.4`（保持 `2.1` 为 `- [ ]`）后提交干净的受测集成 `commit SHA`，将 `commit SHA`、写范围与 `PV1`–`PV4` 入口交接给独立 `tester` 与 `reviewer`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：`bb6287987497d7c76c0a122855d556e1ada8d548`（分支 `feat/b06-elicitation`，基线 `333fd782`；`git status --short` 干净；零 `clients/*` 与 `crates/contract/*` 改动）
- 执行者与环境：不继承开发对话的独立 `independent-tester`（`5f7b235f-cbea-49a5-963f-0bca4dfd9148`）在 Windows 实机隔离 worktree `D:\Project\Auriga\.worktrees\b06-elicitation` 执行；完整原始日志保存于被忽略目录 `testing/runs/elicitation-barrier-b06/`（`01-auriga-contract.log` 至 `10-check-spec.log`）
- 验证命令及退出码：
  - `cargo test -p auriga-contract --all-targets --all-features --locked` → 退出码 `0`（33 passed）
  - `cargo test -p auriga-harness-driver --locked` → 退出码 `0`（18 unit + 14 `acp_driver_integration` passed）
  - `cargo test -p auriga-control-plane --locked` → 退出码 `0`（74 + 1 + 13 doc-tests passed）
  - `cargo test -p auriga-control-plane control_plane_internal_directories_enforce_one_way_layering --locked` → 退出码 `0`（1 passed）
  - `cargo test -p auriga-transcript --locked` → 退出码 `0`（33 passed）
  - `cargo test -p auriga-host --test mock_acp_harness --test mock_codex_app_server --test elicitation_barrier_e2e --test workspace_dependency_rules --test m2_collab_approvals --test codex_app_server_interop --test headless_session_loop --locked` → 退出码 `0`（`elicitation_barrier_e2e` 4/4、`workspace_dependency_rules` 8/8、`m2_collab_approvals` 3/3、`codex_app_server_interop` 7 passed / 4 ignored、`headless_session_loop` 8 passed / 4 ignored）
  - `cargo clippy --workspace --all-targets -- -D warnings` → 退出码 `0`
  - `cargo fmt --all -- --check` → 退出码 `0`
  - `npm run check:web` → 退出码 `0`（静态门禁 10/10、`vitest` 56/56、`vite build`、Playwright Chromium + WebKit 38/38 passed）
  - `npm run check:spec` → 退出码 `0`（13 active/durable specs + 28 archived + 12 suites 236 cases, 188/188 scenarios mapped）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-045 | independent-tester | `bb628798` | passed | 原始日志 `testing/runs/elicitation-barrier-b06/02-auriga-harness-driver.log` 与 `06-auriga-host-integration.log`；`initialize` 仅配对表单能力、`requestedSchema` / `questions` 归一化、非表单 `url` 与空参拦截、子会话发布栅栏与全结构体脱敏 `Debug` 全部验证通过 |
| ACP-046 | independent-tester | `bb628798` | passed | 原始日志 `testing/runs/elicitation-barrier-b06/02-auriga-harness-driver.log` 与 `06-auriga-host-integration.log`；缩时看门狗等待 `> 2 * turn_idle_timeout` 不误杀、`$/cancel_request` 与 `serverRequest/resolved` 自动取消、并发审批计数隔离与停机进程树归零全部验证通过 |
| SESS-031 | independent-tester | `bb628798` | passed | 原始日志 `testing/runs/elicitation-barrier-b06/03-auriga-control-plane.log`、`05-auriga-transcript.log` 与 `06-auriga-host-integration.log`；写令牌鉴权、`16_384` 字节与单/多选校验、并发抢答唯一生效、持久幂等、`response_committed == false` 降级与 `transcript.db` Schema v5 无损还原验证通过 |
| SESS-032 | independent-tester | `bb628798` | passed | 原始日志 `testing/runs/elicitation-barrier-b06/03-auriga-control-plane.log`、`04-control-plane-layering.log` 与 `06-auriga-host-integration.log`；全路径自动 `Cancelled` 失败关闭、`AttentionTracker` 零虚假 `Silent`、日志与 `control.db` 零哨兵泄漏、四层及工作区单向依赖门禁全绿 |
| PROT-034 | independent-tester | `bb628798` | passed | 原始日志 `testing/runs/elicitation-barrier-b06/01-auriga-contract.log`、`03-auriga-control-plane.log` 与 `09-check-web.log`；强类型往返与闭合失败关闭、脱敏 `Debug`、`CommandDurability::Persistent`、写权拦截及真实 `SessionActor` 裁决与跨端零漂移全绿 |

- 未执行项与已知限制：本机未设置 `AURIGA_CODEX_ACP_CMD` / `AURIGA_PI_ACP_CMD`，且真实外部模型是否主动触发反向结构化提问具备非确定性，对应真实外部模型探针路径记为 `not-run`；本轮实机测试环境为 Windows，Linux 与 macOS 跨平台构建运行在本地记为 `not-run`（交由 CI 三平台矩阵覆检）；后续因合入 `origin/main`（`cc17baf4`，含 `#320`/`#323`）将用例编号从 `ACP-044..045` / `SESS-027..028` 顺延为 `ACP-045..046` / `SESS-031..032` 并在合并后完成全量复测。
- 问题关闭依据：编码前 R1 仅 2 项实施提示已全部落盘闭环；集成交付 R1 给出 `0 findings / passed`。
