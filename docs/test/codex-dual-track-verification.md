# 真实 Codex 原生与标准 ACP 实机验收

日常三平台检查见 [跨驱动一致性测试](driver-conformance.md)。受控夹具与下列真实 CLI 分别记录验收结果。

本文记录真实 Codex 原生（`codex app-server --stdio`）与通用标准 ACP 外部 Harness 的实机 L6 验收前置条件与运行命令；长期测试定义见 [ACP 驱动验收套件](../../testing/suites/acp-driver/tests.md)，管控边界见 [Harness 管控原则](../architecture/harness.md)，脱敏与诊断基线见 [运行与质量基线](../architecture/operations.md)。

宿主采用「内置通用标准 ACP 默认引擎 + `DriverPluginRegistry` 逻辑插件注册中心」的静态绝对二分选路，严禁运行期静默切轨或暗中滑轨：

- **Codex 原生插件（`DriverTrack::Native`）**：`"codex"` 命中已注册原生插件，100% 直连官方 `codex app-server --stdio` 节点级共享守护进程（`NativeLifecycle::SharedServer`，仅传最小入口参数 `["app-server", "--stdio"]`，**严禁私加 `-c thread_unload_delay_secs=5` 等私有调优参数**，支持全路由空置默认 `1800s` 自动休眠回收）；可通过环境变量 `AURIGA_CODEX_APP_SERVER_CMD` 显式指定原生可执行文件绝对路径，否则从生效登录环境 `PATH` 静态发现 `codex`。原生二进制缺失或不可用时直接报错引导，**绝不滑轨回退至通用 ACP**（历史环境变量 `AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 已废止并忽略）。
- **通用标准 ACP 引擎（`DriverTrack::StandardAcp`）**：服务于未注册原生插件的内置或声明式 ACP 工具（如 `pi`、`agy` 及用户按需添加的 `declarative_acp` 驱动）。Auriga 连接时优先协商 ACP v2，回退支持 v1，版本不兼容或协议异常时直接拒绝并清理进程组。

## 1. 原生 `codex app-server` 实机 L6 验收

运行前确认已通过 `AURIGA_CODEX_APP_SERVER_CMD` 指定绝对路径（或本机 `PATH` 可见 `codex`）；回合探针额外要求 `codex login status` 已完成认证登录。缺少已认证的 CLI 或模型服务时，验收必须如实记录为 `not-run` 并注明原因（强行调用探针会触发 `panic!` 阻断假阳性）。

```sh
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_lifecycle_probe
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_turn_probe
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_007_real_codex_app_server_e2e
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact acp_009_real_codex_subagent_tree
cargo test -p auriga-host --locked --test m2_subagent_pi_e2e -- --ignored --exact acp_009_real_codex_app_server_probe
```

分别核对官方 `codex app-server --stdio` 的启动参数纯洁性（严格仅 `app-server --stdio`）、常规回合零覆写、`thread/list`、`thread/start`、`thread/read`、`thread/delete` 生命周期闭环、已认证真实模型回合与子智能体流式输出，以及宿主机停机后受管进程树完全归零与日志零凭据泄漏。

## 2. 通用标准 ACP 实机 L6 验收（`pi` / `agy`）

对于标准 ACP 驱动（如 `pi` 或 `agy`），运行前须分别配置对应的原生可执行绝对路径（如 `AURIGA_PI_ACP_CMD`）及有效本地登录状态。缺少可执行文件或外部凭据时，验收必须如实记为 `not-run`。

```sh
cargo test -p auriga-host --locked --test m2_subagent_pi_e2e -- --ignored --exact acp_009_real_pi_acp_probe
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_025_real_agy_acp_e2e
```

用例在隔离临时数据、日志和工作区内经 `LocalOwner` 协议通道提交无工具提示，核对 ACP 协商、助手增量与唯一回合终态，停机后通过操作系统进程列表核对适配器及子进程已彻底退出。日常三平台全量回归使用仓库内的确定性跨进程桩 `mock_acp_harness` 与 `mock_codex_app_server`（见 `crates/host/tests/standard_acp_interop.rs`、`codex_app_server_interop.rs` 与 `harness_governance_d1_d11_e2e.rs`）。
