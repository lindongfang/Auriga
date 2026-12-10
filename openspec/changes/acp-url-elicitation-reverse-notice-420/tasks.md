# Tasks

## 1. #420（D10b）全栈实现、文档与自测

- [x] 1.1 WP1 完成 `auriga-platform/src/browser.rs` 外部授权 URL 严格白名单校验与跨平台安全打开，以及 `auriga-contract`（`ElicitationMode::Url`、`ElicitationUrlAuthWire`、`ElicitationDecisionInput::UrlAuthCompleted`、`elicitation_open_url` 第 46 指令变体、`DiagnosticNotice`）、`contract.ts` 与 `auriga-protocol.v1.schema.json` 导出与脱敏单测；完成判据：`auriga-platform` 与 `auriga-contract` Clippy 零告警及单测全绿。
- [x] 1.2 WP1 完成 `auriga-transcript` 无 Schema 迁移（维持基线 v6）透传、`auriga-harness-driver`（ACP `url` 模式协商与校验、ACP 与 Codex 单会话/Mux 未知反向请求 `-32601` 观察回调）以及 `auriga-control-plane`（`ExternalBrowserPort`、`LocalOwnerOnly` RBAC、宿主内存 URL 保管与只读 `DiagnosticNotice` 投射）；完成判据：`auriga-transcript`、`auriga-harness-driver` 与 `auriga-control-plane` Clippy 与单测全绿。
- [x] 1.3 WP1 完成 `auriga-host`（`PlatformExternalBrowserAdapter`、`logging.rs` OAuth 查询参数脱敏、ACP/Codex 观察者接线及 `elicitation_barrier_e2e` 集成测试）、`clients/` 桌面端（`DiagnosticNoticeCard.tsx`、`ElicitationCard.tsx` `mode: "url"` 本机操作与远程只读隔离、Vitest 新增单测）及 `docs/architecture/protocol.md` 更新；完成判据：`npm run check:web` 与 `elicitation_barrier_e2e` 全绿。
- [x] 1.4 WP1 建立活动 OpenSpec 变更产物 `openspec/changes/acp-url-elicitation-reverse-notice-420/` 并运行全量格式、规格、前端与工作区 Rust 检查；完成判据：`cargo fmt --all --check`、`npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 与 `git diff --check` 全部退出码 `0`。

## 2. 独立集成验收与交付门禁

- [ ] 2.1 WP2 锁定本地集成提交后，由独立 `tester` 与独立 `reviewer` 完成 `ACP-059` / `PROT-045` / `SESS-039` / `WKBN-047` 独立验收及 `[Lens-Harness]` `[Lens-Security]` `[Lens-Contract]` `[Lens-Frontend]` 审查收敛；完成判据：独立门禁标 `passed` 且阻断问题全闭环。

## Workflow follow-up

- 待独立 `tester` 与 `reviewer` 完成 `2.1` 门禁后，在同一本地提交内按 `openspec/config.yaml` 执行归档原子四步：① 合并 `specs/` 增量至长期 `openspec/specs/`；② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-acp-url-elicitation-reverse-notice-420/` 并修正相对链接；③ 将 `ACP-059` / `PROT-045` / `SESS-039` / `WKBN-047` 合入对应 `testing/suites/*/tests.md` 并追加升序 `Source definitions`；④ 运行 `npm run check:spec` 全绿通过。
