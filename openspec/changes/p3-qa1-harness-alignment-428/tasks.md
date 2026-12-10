# Tasks: 解绑历史测试、补齐 D1–D11 全链路集成测试并同步修订 ADR 与长期规格（#428）

## 1. 历史测试解绑、D1–D11 全链路集成测试与文档修订

- [x] 1.1 WP1 重命名 `crates/host/tests/codex_acp_interop.rs` 为 `crates/host/tests/standard_acp_interop.rs`（零占用内置 `"codex"` ID），迁移 `headless_session_loop.rs`、`m2_subagent_pi_e2e.rs` 与 `m3_desktop_shell.rs` 中 4 处失效 `AURIGA_CODEX_ACP_CMD` 实机探针至 `AURIGA_CODEX_APP_SERVER_CMD`，清理 `codex_app_server_interop.rs` 过时 `-c thread_unload_delay_secs=5` 注释并补强老版本 4 项 `option_id` 集合断言；完成判据：`cargo test -p auriga-host --test standard_acp_interop --locked` 与 `cargo test -p auriga-host --test codex_app_server_interop --locked` 全绿通过，且 `crates/host/tests/` 零残留 `AURIGA_CODEX_ACP_CMD`、`AURIGA_CODEX_DRIVER`、`DriverTrack::Auto`、`DEFAULT_CODEX_MODELS` 或默认 `-c thread_unload_delay_secs=5` 假设。
- [x] 1.2 WP1 在 `crates/host/tests/mock_acp_harness.rs` 新增双段门控剧本 `d8-mid-turn-resume-gate`，并新建 `crates/host/tests/harness_governance_d1_d11_e2e.rs` 补齐 D1–D11 全部缺失的跨进程端到端集成测试（D1 插件选路/冷启动 `PATH` 发现/老用户迁移/声明式 ACP 参数与防注入、D2/D3 空模型列表与自定义模型放行及零覆写不回环、D4/D5/D7 `SharedServer` LRU(8) + `7200s`/`1800s` 分级保活、D8 内存软提示跨重订阅保活/中途新输出消退/零落库、D9 白名单平滑换代与 `harness_reload_env` 本机重载及远程拒绝、D11 启动持锁扫孤儿与多实例隔离及零敏感泄漏扫描）；完成判据：`cargo test -p auriga-host --test harness_governance_d1_d11_e2e --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 全绿通过，且零修改 `crates/*/src/**` 与 `Cargo.toml`。
- [x] 1.3 WP1 同步更新 `docs/architecture/{decisions,modules,operations,harness,protocol,overview,platform,security,frontend}.md`、`docs/roadmap.md` 与 `docs/test/codex-dual-track-verification.md`（不改写既有 ADR 历史正文、推进 `ADR-0028` 为 `已实现` 并注明 `#460`/`#461` 跟进边界，在 `harness.md` 第 2、5 条明确看历史零唤醒/禁开机全量拉起风暴与新建会话/驱动配置按需单飞前置探测目标口径），并运行 `npm run check:spec`、`npm run check:web`、`npm run check:rust` 全部通过后提交本地受测集成 `commit SHA`（保持任务 `2.1` 未勾选）；完成判据：全量工程三连检退出码 `0`、`clients/apps/**` 与 `README.md` 零修改且受跟踪工作区干净。

## 2. 集成验收与交付检视

- [ ] 2.1 WP2 锁定本地分支干净集成 `commit SHA`，委派不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成集成验收与交付检视；完成判据：必需用例全部通过、`Code Review` 两道门禁均标为 `passed`、阻断问题闭环且精简摘要回填至 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通列表）：① 将 7 份增量规范合并至对应 `openspec/specs/<capability>/spec.md`（保留标准结构，无增量头或断链） → ② 回填 `plan.md`/`tasks.md` 并将 `openspec/changes/p3-qa1-harness-alignment-428/` 移至 `openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/`（检查并补齐变更内外部相对链接层级） → ③ 按单一主归属将新增与修订用例正文逐字合入 7 套 `testing/suites/<capability>/tests.md`，同步更新 `- Stable IDs:`、按日期升序追加 `Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与 `git diff --check` 确保全绿。
