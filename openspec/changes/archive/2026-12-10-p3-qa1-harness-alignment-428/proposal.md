# Proposal: 解绑历史 ACP 互操作测试、补齐 D1–D11 全链路集成测试并收口 ADR 与长期规格（#428）

## Why

承接主线追踪单 `#419`（决策 **D1–D11**）与 Batch 5 收口单 `#428`（`[P3-QA1]`），前置 Batch 1–4（`#421`、`#422`、`#423`、`#424`、`#425`、`#426`、`#427`、`#429`）已合入当前分支并完成全部生产代码落地；现需彻底解绑历史遗留文件名与失效双轨探针、补齐 D1–D11 跨进程端到端集成验收，并同步对齐架构决策、运维手册与 OpenSpec 长期规格套件，达成终态闭环。

## Success Criteria

- **SC1（历史测试彻底解绑与退役，D1 / D3 / D6）**：将 `crates/host/tests/codex_acp_interop.rs` 重命名为 `crates/host/tests/standard_acp_interop.rs`（零占用内置 `"codex"` ID），迁移 4 处已失效的 `AURIGA_CODEX_ACP_CMD` 实机 `#[ignore]` 探针至 `AURIGA_CODEX_APP_SERVER_CMD`，清理 `codex_app_server_interop.rs` 中过时的 `-c thread_unload_delay_secs=5` 注释并补强老版本 4 项 `option_id` 集合断言，确认 `crates/host/tests/` 中无残余 `DriverTrack::Auto`、`AURIGA_CODEX_DRIVER`、`AURIGA_CODEX_ACP_CMD`、`DEFAULT_CODEX_MODELS` 或默认 `-c thread_unload_delay_secs=5` 注入。
- **SC2（补齐 D1–D11 全链路端到端集成测试）**：在 `crates/host/tests/harness_governance_d1_d11_e2e.rs`（配合 `mock_acp_harness.rs` 轻量双段门控扩充）落地完整跨进程闭环：
  - **D1**：通用 ACP 默认引擎 + `DriverPluginRegistry` 静态二分选路（命中 Codex 插件 100% 走原生零滑轨）、老用户存量配置保留迁移、冷启动仅自动接入本机 `PATH` 已装项、自定义声明式 ACP（含 `customArgs` 参数透传与 `harness_config_remove`）及防注入拦截；
  - **D2 / D3**：空模型列表冷态（零静态假名单）、自定义模型无白名单阻断、新建一次定型 + 常规 `turn/start` 零覆写 + `resume` 反向同步观测态绝不回环覆写；
  - **D4 / D5 / D7**：`SharedServer` 热线程 LRU(8) 淘汰 + 2h（`7200s`）卸载与全空置 30m（`1800s`）休眠、`SessionProcess` 默认空闲卸载放宽至 `1800s` 及同宿主差异化保活；
  - **D8 / D9**：单会话取消超期绝不株连共享守护、10 分钟（`600s`）静默软提示跨重订阅保活、中途新流式输出消退与 `transcript.db` 零落库、白名单平滑换代（仅路径/`customArgs`/停用触发，改 `defaultPermissionMode`/`displayName` 零重启）及 `harness_reload_env` 重采环境并拒绝远程端；
  - **D10a / D11**：Codex `availableDecisions` 含未知规则对象盲透传原样回写与老版本回退 4 项、`<data_dir>/runtime/codex-attachments/` 延迟 30s 清理与宿主启动持 `host.lock` 扫孤儿（且并发多实例互不误删）。
- **SC3（架构文档与运维手册同步）**：在不改写既有 ADR 历史正文的前提下通过顶部修订追加与 `ADR-0028` 状态推进（标明 D1–D11 主体落地及 `#460`/`#461` 后续边界）同步更新 `docs/architecture/decisions.md`（`ADR-0017`、`ADR-0023`、`ADR-0026`、`ADR-0028`），在 `docs/architecture/harness.md` 第 2、5 条明确「看历史零唤醒、禁开机全量拉起风暴；新建会话与驱动配置按需单飞前置探测并缓存真实能力与模型列表」（标明标准 ACP 探针由 `#460` 专项闭环、Codex 动态 `supported_efforts` 等由 `#461` 专项收口），并同步更新 `docs/architecture/modules.md`、`docs/architecture/operations.md`、`docs/architecture/protocol.md`、`docs/architecture/overview.md`、`docs/architecture/platform.md`、`docs/architecture/security.md`、`docs/architecture/frontend.md`、`docs/roadmap.md` 与 `docs/test/codex-dual-track-verification.md`（保留文件名零破坏外部链接）。
- **SC4（OpenSpec 长期规格与测试套件一致）**：全面对齐受影响的 7 套长期规格与长期套件（修订过时用例表述并顺延新增 D1–D11 端到端用例），归档后达成 `npm run check:spec` 100% 场景覆盖且零历史过时条款。
- **SC5（写范围红线与全量门禁全绿）**：严格限定写范围为 `crates/host/tests/**`、`docs/**`、`openspec/**`、`testing/suites/**`，零修改 `crates/*/src/**`、`clients/apps/**`、`Cargo.toml`、`Cargo.lock`、`package.json`、`README.md` 与 `.agents/**`；交付前 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`、`npm run check:web`、`npm run check:spec`、`workspace_dependency_rules` 与全目录日志/库扫描零凭据及命令原文泄漏全绿通过。

## What Changes

- **历史测试解绑与重构（`crates/host/tests/`）**：
  - 将 `codex_acp_interop.rs` 重命名为 `standard_acp_interop.rs`；
  - 更新 `headless_session_loop.rs`、`m2_subagent_pi_e2e.rs`、`m3_desktop_shell.rs` 中 4 处失效 `AURIGA_CODEX_ACP_CMD` `#[ignore]` 探针至 `AURIGA_CODEX_APP_SERVER_CMD`；
  - 清理 `codex_app_server_interop.rs` 中过时 `-c thread_unload_delay_secs=5` 注释并补强老版本 4 项 `option_id` 集合断言。
- **D1–D11 全链路跨进程集成测试（`crates/host/tests/`）**：
  - 在 `mock_acp_harness.rs` 新增双段门控场景 `d8-mid-turn-resume-gate`；
  - 新增 `harness_governance_d1_d11_e2e.rs` 覆盖 D1–D11 全部缺失的跨进程端到端场景，并执行日志与数据库敏感哨兵零泄漏扫描。
- **架构与运维文档修订（`docs/`）**：
  - 更新 `docs/architecture/decisions.md`、`modules.md`、`operations.md`、`harness.md`、`protocol.md`、`overview.md`、`platform.md`、`security.md`、`frontend.md`、`roadmap.md` 与 `docs/test/codex-dual-track-verification.md`。
- **OpenSpec 长期规格与测试套件同步（`openspec/`、`testing/suites/`）**：
  - 通过本变更修订并归档更新 `acp-driver`、`session-execution`、`host-daemon`、`permission-approvals`、`client-protocol`、`desktop-workbench` 与 `desktop-shell` 7 套长期规格与验收套件。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `acp-driver`: 对齐 `DriverPluginRegistry` 逻辑插件化绝对二分选路（清除 `DriverTrack::Auto` / `AURIGA_CODEX_DRIVER` / `AURIGA_CODEX_ACP_CMD` / `-c thread_unload_delay_secs=5` / 静态模型名单）、10 分钟内存态静默软提示、声明式按需集成与白名单换代、D2 零覆写缓存保护、取消不株连共享守护、`availableDecisions` 盲透传及 `<data_dir>/runtime/codex-attachments/` 30s 清理。
- `session-execution`: 对齐分级温和保活（`SharedServer` LRU(8) + 2h / `SessionProcess` 1800s）、清除 45s 读池描述、移除模型白名单拦截与默认项归一零覆写、`resume` 仅同步观测态、新增活跃回合内存态静默软提示状态流转与控制面 `harness_reload_env` / `harness_config_remove` 转发条款。
- `host-daemon`: 对齐启动持 `host.lock` 清扫本实例 `<data_dir>/runtime/codex-attachments/` 孤儿残渣、Codex 真实 L6 原生插件链路以及声明式按需集成配置、`customArgs` 与 `harness_reload_env` 诊断契约。
- `permission-approvals`: 纳入原生 `availableDecisions` 动态零丢项投影、薄 `kind` 归类排位与原始决策 JSON 原文盲透传回写（缺失时安全兜底 4 项）。
- `client-protocol`: 移除 `harness_reload_env` 与 `harness_config_remove` 控制面占位描述（改为真实转发仅 `Noop` 兜底 `CapabilityUnsupported`），并对齐 `model` 开放安全语法校验口径。
- `desktop-workbench`: 对齐按需集成目录（添加/移除 `declarative_acp` 与 `customArgs` 防注入）与「重载环境并平滑重启」入口、新建/输入零隐式覆写（默认传 `null`）、对话画布消费 `idleWarning` 渲染静默轻提示以及 `ApprovalCard` 按 `kind` 排位全量动态选项展示。
- `desktop-shell`: 将真实 Codex 桌面附着管道 L6 探针从已废止的 `AURIGA_CODEX_ACP_CMD` 对齐至原生 `AURIGA_CODEX_APP_SERVER_CMD`。

## Impact

- 受影响 Rust 测试文件：`crates/host/tests/{standard_acp_interop.rs, harness_governance_d1_d11_e2e.rs, mock_acp_harness.rs, codex_app_server_interop.rs, headless_session_loop.rs, m2_subagent_pi_e2e.rs, m3_desktop_shell.rs}`（零修改 `crates/*/src/**`、`Cargo.toml`、`Cargo.lock`）。
- 受影响文档资产：`docs/architecture/{decisions,modules,operations,harness,protocol,overview,platform,security,frontend}.md`、`docs/roadmap.md`、`docs/test/codex-dual-track-verification.md`。
- 受影响 OpenSpec 资产：7 份长期 `openspec/specs/*/spec.md` 与 7 套 `testing/suites/*/tests.md`。
- 零修改 `clients/apps/**`、`package.json`、`README.md` 与 `.agents/**`。

## Exploration

- **权威输入依据**：依据 GitHub Issue `#428`（`[P3-QA1]`）与主线追踪单 `#419`（决策 **D1–D11**），结合已合入当前分支 `issue428_implement`（基线 `767d1c8d`）的前置 PR `#450/#452/#453/#456/#457/#458/#459` 实际源码与测试实现；并明确涉及业务源码的标准 ACP 按需单飞前置能力探测由 `#460` 独立跟进，Codex `401/403/429` 错误分类透传、运行期覆写跨卸载保持与动态 `supported_efforts` 由 `#461` 独立跟进，本单严守零修改业务源码红线。
- **代码与路径实核**：
  - 确认仓库运维文档实际路径为 `docs/architecture/operations.md`（不存在根目录 `docs/operations.md`）；
  - 确认 `crates/host/Cargo.toml` 未设置 `autotests = false` 且 `codex_acp_interop.rs` 未在 `[[test]]` 显式声明，重命名或新增集成测试文件无需改动 `Cargo.toml`；
  - 确认 `HeadlessHostConfig` 暴露 `policy`、`idle_reclaim_override`、`shared_server_idle_reclaim_override`、`codex_daemon_idle_sleep_timeout`、`harness_turn_idle_timeout` 与 `login_env_provider`，而 `shared_server_hot_lru_capacity` 默认常量为 `8` 未直接暴露于 `HeadlessHostConfig`，故在跨进程测试中通过轻量 `mock_codex_app_server` 创建并完成 9 条共享会话直接打满真实容量 `8` 验证 LRU 淘汰（零修改 `crates/*/src/**`）；
  - 确认 `verify-suite.mjs` 强制要求 `testing/suites/<cap>/tests.md` 本地 `### <ID>` 与归档来源 `Source definitions` 逐字一致，因此须经由本 OpenSpec 变更完整流程并在门禁通过后按原子四步归档合并（日期前缀 `2026-12-10-` 严格晚于最新归档 `2026-12-09-*`）。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更将 `ADR-0028` 推进为 `已实现（2026-12-10）` 并在 `ADR-0017`、`ADR-0023`、`ADR-0026` 顶部追加修订说明，不新增额外 ADR 文件。
