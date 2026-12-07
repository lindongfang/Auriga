# Tasks

## 1. L2 协议卸载原语与单连接多会话分流器实现

- [x] 1.1 WP1 在 `crates/harness-driver/src/engines/codex_app_server/{protocol.rs,connection.rs}` 实现 `ThreadUnsubscribeParams`、`ThreadUnsubscribeStatus`、`ThreadUnsubscribeResult` 与 `CodexAppServerConnection::thread_unsubscribe`，并在保持 `connect_codex_app_server` 向后兼容前提下抽离内部 `CodexInboundDispatcher` 与请求级 `thread_start_with_hook` / `thread_resume_with_hook`，补充无帧头编解码、未知状态/扩展字段大数保真与 `-32601`/敏感错误脱敏单元测试；完成判据：`cargo test -p auriga-harness-driver --lib --locked` 通过且覆盖 `CMUX-002` 单测断言。
- [x] 1.2 WP2 新建 `crates/harness-driver/src/engines/codex_app_server/mux.rs` 实现 `CodexMultiplexConfig`、`CodexMultiplexClient`、`CodexThreadRouteConfig`、`CodexThreadRouteHandle` 与 `connect_codex_multiplex_client`，在 `mod.rs` 与 `crates/harness-driver/src/lib.rs` 导出公开类型，新增多路分流状态机单测与 `crates/harness-driver/tests/codex_app_server_mux.rs`（`Cargo.toml` 声明 `harness = false`）跨进程受管模拟桩集成测试并执行核心安全/隔离不变量 Red Check；完成判据：`cargo fmt --all -- --check`、`cargo clippy -p auriga-harness-driver --all-targets -- -D warnings`、`cargo test -p auriga-harness-driver --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` 与 `cargo check -p auriga-host --tests --locked` 全绿。

## 2. 集成交付验收与独立代码检视

- [x] 2.1 WP1 WP2 锁定本地工作分支干净的受测集成 `commit SHA`，交不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `CMUX-001`..`CMUX-005` 集成验收与靶向收敛检视；完成判据：全部用例通过、有效高危问题达成两步收敛闭环且精简验证摘要回填 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本变更为 `skip_specs: true`，无增量规格与长期套件合并）：① 跳过 `openspec/specs/` 合并并核查 `docs/governance/pitfalls.md` 无满 3 次复发需晋升项 → ② 将变更目录移至 `openspec/changes/archive/2026-12-07-codex-app-server-mux-hd01/` 并复核相对链接 → ③ 跳过长期套件合并 → ④ 运行 `npm run check:spec` 确保全绿并验证纯文档归档提交零代码改动。
