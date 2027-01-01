# Codex 共享 daemon 接入验证

2027-01-01，L3。[阶段 1 需求](../requirements/002-direct-session-and-remote-approval.md) 的 Codex 驱动部分。驱动实测通过，模型侧使用本地固定响应。此记录只覆盖该插件、平台 IPC 和它们使用的 SPI。

## 复跑

在 Windows 仓库根目录使用 Node.js 22.20.0、Rust 1.101.0 和 Codex CLI 0.180.0。需要系统自带 Windows PowerShell，以及能创建独立官方 daemon 的开发环境。

```powershell
npm ci
cargo test --locked -p auriga-plugin-codex -p auriga-platform
cargo clippy --locked -p auriga-plugin-codex -p auriga-platform --all-targets -- -D warnings
node crates/plugins/auriga-plugin-codex/examples/daemon-live.mjs
npm run verify
```

[本地测试提供程序](../../crates/plugins/auriga-plugin-codex/examples/daemon-live.mjs) 在仓库的 `.agents/` 下新建临时工作区与 `CODEX_HOME`，只监听随机回环端口。它提供固定的 Responses 事件。驱动通过 Windows AF_UNIX 和 WebSocket 连接真实官方 daemon。测试结束后停止隔离 daemon，核对临时目录和程序路径后退出该实例残留的更新进程并清理本次生成的目录。日常运行中 Auriga 不负责终止共享 daemon。

## 观察结果

- 插件与平台单元测试均通过。覆盖工作区与原生 ID 复核、配置越权拒绝、单次审批、无效输入、多问题按 ID 回答、跨回合通知、分片重组和超限帧拒绝。Clippy 通过。
- [驱动冒烟程序](../../crates/plugins/auriga-plugin-codex/examples/daemon_smoke.rs) 输出 `catalog, streaming, history, broadcast, interrupt, steer and approvals passed`、`review/start: Completed`、`thread/compact/start: Completed`。
- `windowsSandbox/readiness` 返回 `ready`。成功发现模型与测试 Skill，首轮绑定原生会话。含 U+2028 和 U+2029 的回复从流式事件到历史读回保持一致，用量字段与测试提供程序一致。第二个客户端接管同一原生会话，原观察者收到更新。
- 通过 `$auriga-sample` 调用隔离目录下的测试 Skill，模型请求包含仅在其正文中出现的标记。冒烟程序输出 `native skill expansion passed`。以首条通知的总量减去最近一次调用量为基准，避免把之前轮次用量算入本轮。
- 拒绝命令后未生成 `decline.txt`。批准原生文件变更后实际生成 `approve.txt`。两次重复响应均被驱动拒绝。
- 单独调用 `turn/interrupt` 时，daemon 已发送中断终态，受测 PowerShell 子进程仍存活超过 12 秒。驱动现在按同一线程内该回合记录的 `itemId`，定向调用 `thread/backgroundTerminals/terminate`。复测时从工具输出取得 PID，确认命令正在运行。中断后在共享 daemon 仍在线时确认该 PID 退出，另一会话正常完成。
- 本分支的 `npm run verify` 八项门禁通过，覆盖配对基线和本插件。整阶段结果以集成分支复验为准。

## 限制

- 初次探测中，WindowsApps 的 `pwsh.exe` 别名在受限沙箱返回 `CreateProcessAsUserW failed: 5`。冒烟程序仅在隔离子进程的 PATH 中排除 WindowsApps，改用系统 Windows PowerShell。产品保留用户原生环境，该别名在相同环境仍可能失败。
- 真实计费模型、外部交互终端和手机审批未在驱动工作区测试。权限审批及用户提问使用协议单测。双客户端验证使用同一官方 daemon 的两个独立连接。
