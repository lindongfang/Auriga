# Tasks

## 1. 实现双轨反向提问拦截、控制面单次裁决屏障与持久还原

- [x] 1.1 WP1 在 `crates/harness-driver/src/elicitation.rs` 及 ACP/Codex 引擎实现 `elicitation/create` 与 `item/tool/requestUserInput` 拦截、归一化、能力声明、看门狗计数接入及对端取消响应，并同步脱敏 `Debug` 单元测试；完成判据：`cargo test -p auriga-harness-driver --locked` 全部通过且 `design.md` 契约一致。
- [x] 1.2 WP2 在 `crates/control-plane/src/domain/elicitation.rs`、`ports/harness.rs`、`domain/attention.rs`、`domain/session_hub.rs` 与 `app/mod.rs` 实现 `elicitation_respond` 鉴权、校验、单次裁决屏障、`AttentionTracker` 联动与全路径 fail-close，并更新 `tests.rs` 占位与并发单测；完成判据：`cargo test -p auriga-control-plane --locked` 全部通过。
- [x] 1.3 WP3 在 `crates/transcript/src/store.rs`、`crates/host/src/snapshot_adapter.rs`、`acp_backend.rs`、`codex_app_server_backend.rs` 及集成测试桩中打通零表结构迁移还原、双驱动提问路由器与 `elicitation_barrier_e2e.rs`；完成判据：`cargo test -p auriga-transcript --locked` 与 `cargo test -p auriga-host --test elicitation_barrier_e2e --locked` 全部通过。
- [x] 1.4 WP4 执行全仓 `clippy`、`fmt`、工作区依赖门禁、`contract` 零漂移校验、`npm run check:web` 与 `npm run check:spec`，核实零 `clients/*` 改动并提交干净的受测集成 `commit SHA`；完成判据：全部 `PV1`–`PV4` 检查命令退出码 `0`。

## 2. 集成验收与交付检视

- [ ] 2.1 WP4 固定本地分支受测集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 交付检视；完成判据：必需用例通过、全部有效高危问题两步收敛闭环且摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{acp-driver,session-execution,client-protocol}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-06-elicitation-barrier-b06/` 并修正相对链接层级与外部引用 → ③ 合并新增/修订用例至主归属 `testing/suites/{acp-driver,session-execution,client-protocol}/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
