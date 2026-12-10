# Design: D1–D11 全链路跨进程验收、历史测试解绑与长期规格同步（#428）

## Context

本变更承接 `#419`（决策 **D1–D11**）与 `#428`（`[P3-QA1]`），在 Batch 1–4 全部生产源码合入之后完成 Batch 5 最终收口验收。详细需求动机、成功判据与受影响能力列表见 [proposal.md](proposal.md)。

## Goals / Non-Goals

**Goals:**
- 彻底清理 `crates/host/tests/`、`docs/`、`openspec/specs/` 与 `testing/suites/` 中残留的 `codex_acp_interop`、双轨静默切轨、`DriverTrack::Auto`、`AURIGA_CODEX_DRIVER`、`AURIGA_CODEX_ACP_CMD`、`DEFAULT_CODEX_MODELS`、`-c thread_unload_delay_secs=5`、`300s` 看门狗强杀及旧 `600s`/读池/占位描述；
- 在严格零修改 `crates/*/src/**` 与 `clients/apps/**` 的红线下，补齐覆盖 D1–D11 全部缺失端的真实跨进程端到端集成测试，通过 `npm run check:spec`、`npm run check:web` 与 `npm run check:rust`；
- 同步修订 `docs/` 与 7 套 OpenSpec 长期规格及验收套件并完成原子归档。

**Non-Goals:**
- 不修改任何 `crates/*/src/**`、`clients/apps/**`、`Cargo.toml`、`Cargo.lock`、`package.json`、`README.md` 或 `.agents/**`；
- 不包含独立跟进的生产源码增强单：`#420`（D10b ACP `mode: "url"` 网页授权确认卡）、`#460`（标准 ACP 驱动按需单飞前置能力探测与缓存）、`#461`（Codex `401/403/429` 分类透传、运行期覆写跨空闲卸载保持及动态 `supported_efforts`）；
- 不改写既有 `ADR-0017` / `ADR-0023` / `ADR-0026` 历史正文，仅在顶部 `- **修订**：` 追加演进索引并推进 `ADR-0028` 状态至 `已实现`（注明 `#460`/`#461` 跟进边界）。

## Decisions

### 1. 出站启动参数与线缆 JSON 对照表（对照 `docs/architecture/harness.md`）

| 场景 / 协议通道 | 出站启动参数与线缆 JSON 形态 | Observed / Override 隔离与零隐式覆写核验 |
| --- | --- | --- |
| Codex 原生共享守护冷启动 | `codex app-server --stdio`（或 `AURIGA_CODEX_APP_SERVER_CMD`），参数数组严格为 `["app-server", "--stdio"]`（除非用户在 `custom_args` 显式传入） | 彻底禁止注入 `-c thread_unload_delay_secs=5` 或任何私有 `-c` 调优参数；进程 `cwd` 固定为宿主机中立空目录 |
| 通用声明式 ACP 启动 | `<customProgram>` + `customArgs`（无 Shell `Command::new` 直传，支持 `AURIGA_<ID>_ACP_CMD` / `ARGS`） | 入口严格拦截控制字符、Windows `.cmd`/`.bat` 及非规范 ID；禁止覆写内置原生插件 ID |
| Codex 新建会话建连 (`thread/start`) | `{ "cwd": "<workspace>", "model": <Option>, "sandbox": <Option>, "approvalPolicy": <Option> }`（未覆写项省略/`null`） | 仅用户显式传入且不等于驱动默认值的维度写入 Override；传默认项或未选择时一律保持 `None`/`null` 零覆写 |
| Codex 常规回合 (`turn/start`) | `{ "threadId": "...", "input": [...], "model": null/省略, "effort": null/省略, "sandboxPolicy": null/省略, "approvalPolicy": null/省略 }` | 常规回合未主动修改的维度严格为 `null`/省略，绝不重传建连配置或回传 UI 观测值；`session_config_update` 仅在单次 Delta 携带修改维 |
| Codex/ACP 历史恢复 (`thread/resume` / `session/load`) | 回包读取 `model` / `sandbox` / `approvalPolicy` / `modes` 仅更新控制面 `observed_*` | 严禁将 `resume`/`load` 观测值回写为 `pending_override_*`，次轮 `turn/start` 保持零覆写 |
| Codex 反向权限审批回写 | 投影 `availableDecisions` 全部选项（含未知规则对象）→ 回写原生决策 JSON 对象或字符串原样透传 | 缺失 `availableDecisions` 时安全兜底 4 项（`accept` / `acceptForSession` / `decline` / `cancel`）；严禁截断或篡改未知规则整数精度 |
| Codex 大图附件 (`localImage`) | 落盘 `<data_dir>/runtime/codex-attachments/<session>/...`（只读副本），下发 `{ "type": "localImage", "path": "..." }` | 回合终结延迟 `30s` 异步解只读删除；宿主持 `host.lock` 启动扫本实例孤儿残渣，绝不跨实例或删 `blobs/` 正本 |

### 2. 跨文件测试解绑与新增端到端矩阵

| 文件 / 目标 | 动作 | 覆盖范围与核心隔离设计 |
| --- | --- | --- |
| `crates/host/tests/codex_acp_interop.rs` → `crates/host/tests/standard_acp_interop.rs` | `git mv` 重命名并修订顶部说明 | 完整保留全部 22 条通用标准 ACP（v1/v2）互操作测试（使用 `mock` / `mock-v2`，零占用内置 `"codex"` ID） |
| `crates/host/tests/headless_session_loop.rs`、`m2_subagent_pi_e2e.rs`、`m3_desktop_shell.rs` | 迁移 4 处失效 `#[ignore]` 实机探针 | 将 `AURIGA_CODEX_ACP_CMD` 替换为 `AURIGA_CODEX_APP_SERVER_CMD`（并更新断言与忽略注释为原生 `codex app-server`） |
| `crates/host/tests/codex_app_server_interop.rs` | 注释清理 + 断言补强 | 清理过时 `thread_unload_delay_secs=5` 注释；在 `approval_matrix` 缺 `availableDecisions` 分支明确断言 4 项 `option_id` 集合 |
| `crates/host/tests/mock_acp_harness.rs` | 新增双段门控剧本 `d8-mid-turn-resume-gate` | 先发首段增量 → `wait_v2_gate("emit-second-chunk")` → 发二段增量保持运行态 → `wait_v2_gate("finish-turn")` → 结束回合，支撑 D8 确定性验证 |
| `crates/host/tests/harness_governance_d1_d11_e2e.rs` | 新增 7 个跨进程端到端集成测试 | 全部通过真实 `HeadlessHost` + `InProcessProtocolClient` + 受管子进程运行：<br>1. `d1_plugin_routing_declarative_acp_and_anti_injection_e2e`（插件绝对选路、自定义 `customArgs` 实收参数、防注入与 `RemoteClient` 脱敏、`HarnessConfigRemove` 对内置 `"codex"` 返回 `removed: false` 且空白返 `InvalidRequest`）；<br>2. `d1_cold_start_path_auto_discovery_and_legacy_migration_e2e`（注入可控 `LoginEnvProvider` 测冷启动仅接入 `PATH` 已装项 + 老用户 `harness-config.json` 保留）；<br>3. `d2_d3_empty_model_catalog_custom_model_passthrough_and_zero_override_e2e`（冷态空模型表、任意合法自定义模型无白名单阻断、全 `null` 新建/常规零覆写、`resume` 不回环）；<br>4. `d4_d5_d7_tiered_idle_reclaim_shared_lru8_and_session_process_1800s_e2e`（默认常量校验 + 9 条轻会话打满真实 `LRU(8)` 触发 `thread/unsubscribe` + 异构寿命差缩时回收与守护休眠）；<br>5. `d8_idle_soft_warning_resubscribe_mid_turn_clear_and_zero_transcript_e2e`（默认 `600s` 校验 + 软提示跨连接重订阅即刻可见 + 中途恢复流式输出立即清零 + `transcript.db` 零落库）；<br>6. `d9_whitelist_generation_swap_and_reload_env_local_only_e2e`（协议修改 `display_name`/`default_permission_mode` 零换代、修改 `custom_args`/`custom_program` 触发 `Draining` 换代、`HarnessReloadEnv` 拒绝远程端并让子进程继承刷新环境变量）；<br>7. `d11_startup_orphan_sweep_and_multi_instance_isolation_e2e`（双独立 `--data-dir` 宿主并发，A 启动扫自身孤儿不误伤 B 活跃 `localImage` 与自身 `blobs/`，含全目录日志与 SQLite 零密钥/命令原文泄漏扫描） |

### 3. OpenSpec 与长期套件同步方案

- 采用标准 `spec-driven` 变更流在 `specs/` 内精确使用 `MODIFIED`、`RENAMED`、`ADDED` 表达 7 个能力与终态对齐；
- 经核查现状：`clients/tests/e2e/{desktop-workbench.spec.ts, conversation-timeline.spec.ts}` 与 `clients/tests/unit/workbench-settings-command.test.ts` 已在前置 `#427`（PR `#453`）完整落地零隐式覆写（`null`）、按需目录添加/移除、`customArgs` 防注入、「重载环境并平滑重启」（`data-testid="harness-reload-env-btn"`）、`turn-idle-warning-bar` 轻提示与 `ApprovalCard` 按 `kind` 排位收纳等测试，故本变更严守 `#428` 独占写范围，零修改 `clients/apps/**` 与 `clients/tests/**`，仅在 `WKBN-*` 长期用例与 `npm run check:web` 中对齐并验收已有前端测试；
- 依据现行后端/前端实现约定：`harness_config_remove` 对空白 `harnessId` 返回 `InvalidRequest`，对 `"codex"` 等内置受保护插件返回 `Ok(HarnessConfigRemoveResult { harness_id: "codex", removed: false })` 且保留配置；`session_create` 将等于驱动默认项的入参过滤为 `None`（零隐式覆写），而 `session_config_update` 允许用户从非默认档显式切回驱动默认档（不做归 `None` 吞掉）。
- 对于过时既有长期用例（如 `ACP-009`、`ACP-020`、`ACP-022`、`ACP-023`、`ACP-027`、`ACP-028`、`ACP-031`、`ACP-032`、`ACP-035`、`ACP-036`、`ACP-037`、`ACP-038`、`ACP-040`、`ACP-042`、`ACP-043`、`ACP-046`、`ACP-050`、`ACP-052`、`ACP-053`、`SESS-014`、`SESS-016`、`SESS-020`、`SESS-021`、`SESS-033`、`SESS-034`、`SESS-035`、`DAEM-024`、`DAEM-034`、`PROT-037`、`PROT-043`、`PROT-044`、`WKBN-034`、`WKBN-039`、`WKBN-041`、`WKBN-042`、`DESK-009`），在 `tests.md` 原地修订同 ID 正文，并顺延新增 `ACP-056`、`SESS-036`、`SESS-037`、`SESS-038`、`DAEM-038`、`APPR-006`、`WKBN-046`，归档时按 `openspec/config.yaml` 原子四步同步至 `openspec/specs/` 与 `testing/suites/`（满足 `Source definitions` 日期升序 `2026-12-10-...` 与逐字一致校验）。

## Risks / Trade-offs

- [`shared_server_hot_lru_capacity` 未直接暴露于 `HeadlessHostConfig`，而红线禁止修改 `crates/*/src/**`] → 在集成测试中使用轻量 `mock_codex_app_server`（`shared_multi_tenant` 单 PID 复用）顺序创建并完成 9 条空闲会话直接击穿真实默认值 `8`，既真实覆盖生产常量配置又严守零修改源码红线，全量仅耗时数秒。
- [多能力归档时 `verify-suite.mjs` 对 `Source definitions` 与各套件主归属 ID 有严格逐字比对] → 起草 `tests.md` 时逐一核对每条修订 ID 的既有主归属套件（仅将 `ACP-*` / `SESS-*` / `DAEM-*` / `APPR-*` / `PROT-*` / `WKBN-*` / `DESK-*` 分别归并回对应主套件，注意 `DAEM-012` 主归属在 `session-execution` 而不误放入 `host-daemon`），每条修改均在归档前经 `verify-suite.mjs --change`、归档后经 `npm run check:spec` 校验通过。
- [Windows 并发链接多个 `auriga-host` 集成测试二进制容易触发 `os error 1455` 虚拟内存上限] → 新增 1 个集成文件 `harness_governance_d1_d11_e2e.rs`（7 合 1 聚合并行测试模块减少链接目标数量），且运行 `npm run check:rust` 时统一设置 `$env:CARGO_BUILD_JOBS="2"`。
