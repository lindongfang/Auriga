# Pi 接入验证

在 Windows 工作树根目录使用 PowerShell 7。需要仓库开发工具链、Microsoft Edge 和 PATH 中可调用的本机 Pi。版本由现场读取。发现探针的 npm 目录独立于产品依赖。

```powershell
npm --prefix testing/probes/pi-harness/discovery ci --ignore-scripts
npm --prefix testing/probes/pi-harness/discovery audit --audit-level=high
./testing/probes/pi-harness/verify.ps1
npm run build:rust
./testing/probes/pi-harness/acceptance/run.ps1
```

快速协议检查可单独执行 `node testing/probes/pi-harness/discovery/startup.mjs`。完整验收使用同一次用户状态基线覆盖真实 Job、无凭据、受控和在线三种浏览器场景和协议发现，运行证据写入 `testing/runs/integrate-pi-harness/coder/`。独立测试可向 `acceptance/run.ps1` 传入 `-EvidenceDir testing/runs/integrate-pi-harness/tester`。每次浏览器运行创建独立回环 HTTPS 节点、证书和浏览器配置，结束时关闭节点并删除临时目录。

| 用例 | 可复核的证据 |
| --- | --- |
| PIH-001 | 全仓 check、独立构建和基线产品差异检查。 |
| PIH-002 | 独立 npm 锁、审计、原生 PE 模板和真实节点安装。 |
| PIH-003 | Rust 配置解析、字段保真与保留键拒绝。Vitest 及真实浏览器分别选择两种 wire。表单会修剪逐行输入的边缘空白。 |
| PIH-004 | 相对、缺失及脚本入口被进程所有者拒绝。真实 Pi RPC 返回非 ACP 帧，受控传输无法用该类输出完成初始化。 |
| PIH-005 | 两种版本提议分别携带空能力和仅历史元数据，记录真实协商和反向调用。受控文件及终端请求由节点回复 -32601。 |
| PIH-006 | 记录真实能力。以节点策略验证缺少额外目录、HTTP/SSE MCP、音频、恢复及关闭能力时的拒绝。 |
| PIH-007 | 两条独立受控连接声明不同能力，分别验证 wire 选择和恢复/关闭能力。 |
| PIH-008 | Rust 工具投影及未知更新原始字段测试。适配器源码显示 resource 转为文本且未将 MCP 配置传给 Pi；在线回合使用 resource 中的标记完成文件编辑，并发出工具调用、完成更新、结构化 diff 和助手消息。 |
| PIH-009 | 真实适配器对不存在的原生引用返回 -32602，之后列表仍为空。有对话内容的在线会话可列出，在新连接上 load 回放了用户、助手和工具事件。受控连接能恢复但不能重放，仓库的 resume-only 历史测试覆盖展示边界。 |
| PIH-010 | 受控对端发出审批后刷新页面，重新连接仍可读取待审批项且没有重复派发。WSS 代际测试另验旧审批登记被拒绝。直接连接真实适配器与通过真实节点显式纳管（V1 `loadSession`）接入同源 Web 工作台时，工具扩展均发出确认请求；Web 页面经刷新重连保持同一待审批 ID 并完成 `0. allow_once (yes)` 裁决交付。 |
| PIH-011 | 在线 S1 的取消终态为 cancelled，随后同一会话可继续使用。新建 S2 后，S1 仍能完成带审批的回合。真实 Pi Job 关闭计数归零。受控 Job 关闭后外部对照进程仍存活。截止时间已过时本机返回 Forced，严格 Incomplete 分支未复现，按确认的例外保留独立测试。 |
| PIH-012 | 隐藏 Pi 命令时报告缺失前置。空配置隔离环境收到 -32000。在线分支另建临时配置、会话及工作区，实测资源输入、内置工具编辑、diff 和扩展审批。 |
| PIH-013 | 临时目录在 finally 中删除，真实 Pi 状态比较目录成员、文件元数据和普通文件摘要，auth.json、models.json、models-store.json 及其别名仅比对元数据。 |
| PIH-014 | 真实节点和同源浏览器完成配对、WSS 配置、目标绑定、发现与无认证新建。在线分支验证 Web 新建空会话首消息前不落盘（立即发现为空），随后在表单使用无 `\\?\` 标准绝对路径发现已落盘隔离 Pi 会话，经“显式纳管”（`loaded_replayable` + V1 `loadSession`）打开会话视图并贯通扩展审批断线重连、页面裁决、内置工具文件编辑及受控重连对照。 |

严格重测 PIH-011 第三阶段可运行以下命令。用例要求实际返回 Incomplete，节点立即收敛时会失败。

```powershell
cargo test --locked --manifest-path testing/probes/pi-harness/acceptance/Cargo.toml --target-dir app/target --test controlled strict_incomplete_disposition -- --ignored --nocapture
```

完整配置说明见[节点配置](../../../docs/implementation/pi-harness.md)和[Web 表单](../../../docs/implementation/pi-harness-web.md)。
