# Tasks

## 1. 节点级全局并发进程池与闲置热进程优先驱逐实现

- [x] 1.1 WP1 重构 `crates/host/src/harness_guardrails.rs`：实现 `HarnessRuntimeStore` 节点全局上限（默认 `8`、`1..=16` 校验与 `harness-config.json` 原子持久化/旧版兼容）及单一 `HarnessConcurrencyGate` 双层漏斗（`agy <= min(global, 3)`、`PermitKind` 升降级与根会话树去重计数），保留开关/路径/Windows `.cmd` 拦截/二态熔断/合规提醒并补齐单元测试；完成判据：`cargo test -p auriga-host --lib harness_guardrails --locked` 通过
- [x] 1.2 WP2 扩展 `read_pool.rs`、`spi.rs`、`acp_backend.rs` 与 `codex_app_server_backend.rs`：新增 `ShortTtlReadPool` LRU/匹配驱逐、只读短期许可回调与 `evict_one_idle_read_cache`，使 `ExternalReadWarmer` 与 `CodexReadWarmer` 全生命期绑定 `ConcurrencyPermit` 并实现无阻塞 `try_lock` LRU 驱逐与单元测试；完成判据：`cargo test -p auriga-host --lib harness_adapter --locked` 通过
- [x] 1.3 WP3 扩展 `crates/control-plane/src/domain/session_hub.rs`、`app/mod.rs` 及 `crates/host/src/harness_adapter/mod.rs`、`runtime.rs`：落地 `SessionHub` 闲置热会话状态追踪与串行复核驱逐（`PrewarmOnly` > `PromptActive` LRU，绝不误杀 `is_busy`）、`host_concurrency_update` 入口校验、`HostHarnessAdapter` 三级优先驱逐编排与 `Weak<ControlPlaneApp>` 绑定；完成判据：`cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --lib --locked` 通过
- [x] 1.4 WP4 更新并增补 `crates/host/tests/agy_acp_guardrails.rs`（及控制面单测），覆盖 `ACP-032`、`ACP-042`、`ACP-043` 全部正负向与边界场景，执行核心不变量 Red Check，并跑通工作区依赖门禁、Clippy、全量 Rust 测试与 `npm run check:spec`，核对零 `clients/*` 与零 `crates/contract` 改动；完成判据：上述全部检查命令退出码为 `0` 且分支改动边界干净

## 2. 集成验收与交付检视

- [ ] 2.1 WP4 固定本地分支集成 `commit SHA`（工作区仅含受控改动），交由独立 `tester` 与独立 `reviewer` 并行完成集成验收（`ACP-032`、`ACP-042`、`ACP-043`）与靶向交付检视；完成判据：全部必需用例通过、所有有效高危 Findings 经 R1/R2 收敛关闭且摘要写入 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/acp-driver/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-06-host-global-concurrency-pool/` 并修正相对链接层级与外部引用 → ③ 将 `ACP-032` 修订正文及新增 `ACP-042`、`ACP-043` 合并至 `testing/suites/acp-driver/tests.md` 并更新 `Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
