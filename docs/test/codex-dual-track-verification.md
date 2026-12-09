# 真实 Codex 双轨验收

本文记录真实 Codex 双轨（默认原生 `codex app-server` 与可选标准 ACP）的实机 L6 验收前置条件与运行命令；长期测试定义见 [ACP 驱动验收套件](../../testing/suites/acp-driver/tests.md)，脱敏与诊断基线见 [运行与质量基线](../architecture/operations.md)。

`CodexDescriptor` 在建连前静态选定运行轨道，选轨后运行期严禁静默跨轨回退：

- **默认原生轨（`DriverTrack::Native`）**：优先直连官方 `codex app-server --stdio` 节点级共享守护进程（`NativeLifecycle::SharedServer`，默认附带 `-c thread_unload_delay_secs=5` 并支持全路由空置默认 `1800s` 自动休眠回收）；可通过环境变量 `AURIGA_CODEX_APP_SERVER_CMD` 显式指定原生可执行文件绝对路径，否则从生效登录环境 `PATH` 静态发现 `codex`。
- **可选标准 ACP 轨（`DriverTrack::StandardAcp`）**：仅当显式设置 `AURIGA_CODEX_DRIVER=acp`，或仅提供 `AURIGA_CODEX_ACP_CMD`（第三方 `codex-acp` 适配器）且未配置原生命令时静态选定；Auriga 在连接时优先请求 ACP v2，外部 Harness 同时支持 v1 和 v2 时使用 v2，服务端选择 v1 时按 v1 交互，返回不支持的版本时拒绝连接。

## 1. 原生 `codex app-server` 实机 L6 验收

运行前确认本机 `PATH` 可见 `codex`（或已通过 `AURIGA_CODEX_APP_SERVER_CMD` 指定绝对路径）；回合探针额外要求 `codex login status` 已完成认证登录。缺少已认证的 CLI 或模型服务时，记录为 `not-run` 并注明原因。

```sh
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_lifecycle_probe
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_turn_probe
```

分别核对官方 `codex app-server --stdio` 的 `thread/list`、`thread/start`、`thread/read`、`thread/delete` 生命周期闭环与已认证真实模型回合流式输出，以及宿主机停机后受管进程树完全归零。

## 2. 可选标准 ACP 轨实机 L6 验收（`DAEM-007`）

`DAEM-007` 是单独运行的标准 ACP 轨真实模型验收。运行前确认 `AURIGA_CODEX_ACP_CMD` 指向已核对固定版本的 `codex-acp` 适配器绝对可执行路径（并可通过 `AURIGA_CODEX_DRIVER=acp` 显式锁定标准 ACP 轨）。可用 `CODEX_PATH` 固定 Codex CLI 路径，再用该 CLI 的 `login status` 确认登录。参考组合为 `codex-acp` 2.13.0 和 Codex CLI 0.172.0。Windows 的 JavaScript 入口可由工作区外的原生启动器直接调用 `node.exe`。缺少已认证的 CLI、适配器或模型服务时，记录为 `not-run` 并注明原因。

```sh
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_007_real_codex_acp_e2e
```

用例在临时数据、日志和工作区内经 `LocalOwner` 协议通道提交无工具提示，核对 ACP v2 协商、助手文本 `OK`、严格递增的事件序号、唯一 `end_turn` 及日志脱敏。无论观测成功、失败或超时，用例均等待宿主完成停机，再通过操作系统进程列表核对适配器及子进程已退出。日常三平台测试使用仓库内的确定性 ACP 与模拟 `codex app-server` 子进程。
