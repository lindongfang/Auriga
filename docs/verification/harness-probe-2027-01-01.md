# Codex CLI 与 Pi 实测探针及需求收敛验证记录

日期为 2027-01-01。
结论：`PARTIAL`（只读协议握手、能力发现、Schema/源码核查及仓库工程门禁全部 `PASS`；涉及真实模型调用、Pi Extension 工具拦截实测、Windows 进程树强杀与手机真机连网测试尚未执行，原因与风险见下文）。

## 任务等级

本任务按 L3 处理。本次基于真机一线探测收敛 Auriga 三阶段产品需求边界（阶段 1 直接对话与远程多步骤审批、阶段 2 多 Harness 委派与有序群聊、阶段 3 流程编排），并明确 Windows 首版节点、局域网/Tailscale 网络接入与两层审批安全边界。

## 实测环境

- 操作系统：`Microsoft Windows NT 10.0.26300.0`
- Codex CLI：`codex-cli 0.180.0`（`C:\Users\jack\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe`）
- Pi：`1.12.0`（`@earendil-works/pi-coding-agent`，入口 `C:\Users\jack\.pi\agent\bin\pi.ps1` -> `pi-launcher.js` -> `dist/cli.js`）
- Git：`git version 2.56.0.windows.2`
- Tailscale：`1.104.5`
- Node.js / npm：`v22.20.x` / `10.9.x`（按仓库固定运行时）

## 已执行检查与证据

| 检查项 | 结果 | 关键实测证据 |
| --- | --- | --- |
| 本机 CLI 与环境探测 | PASS | 检测到 `codex`、`pi`、`node`、`npm`、`git`、`rustc`、`cargo`、`tailscale`；`cloudflared` 未安装 |
| Codex CLI 协议 Schema 导出 | PASS | 执行 `codex app-server generate-json-schema` 成功导出完整协议定义：111 个 `ClientRequest`、1 个 `ClientNotification`、10 个 `ServerRequest`（含命令/改文件/权限审批与用户输入回调）、88 个 `ServerNotification` |
| Codex `app-server --stdio` 活体握手 | PASS | 不发起模型调用，实测完成 `initialize` -> `initialized` -> `windowsSandbox/readiness`（返回 `ready`）-> `model/list`（返回 9 个）-> `skills/list`（发现本仓库 `.agents/skills`）；关闭 stdin 后 `25ms` 干净退出（`code=0`，`stderr` 为空），全程 `3954ms` |
| Pi 安装入口与启动包装核查 | PASS | 读取 `pi.ps1` 与 `pi-launcher.js`，实证默认命令路径存在 `pi.ps1` -> `node pi-launcher.js` (`spawnSync`) -> `node dist/cli.js` 三层进程嵌套；Windows 节点需直接解析 `current-version` 拉起 `node dist/cli.js` |
| Pi `--mode rpc` 活体握手 | PASS | 直调 `node dist/cli.js --mode rpc --no-session --offline`（不发起模型调用），实测完成 `get_state`、`get_available_models`（返回 5 个）、`get_commands`（返回 63 个）；关闭 stdin 后 `194ms` 干净退出（`code=0`，`stderr` 为空），全程 `2037ms` |
| Pi 协议、安全与 Extension 拦截源码核查 | PASS | 读取本机 Pi `1.12.0` 文档与类型（`rpc.md`、`rpc-commands.md`、`rpc-extension-ui.md`、`rpc-types.d.ts`、`json.md`、`security.md`、`windows.md`、`extensions.md`），实证：严格 LF 切帧要求（禁止 `readline` 误切 `U+2028/U+2029`）；默认无内置沙箱且不逐次审批；可通过 `pi.on("tool_call", ...)` + `ctx.ui.confirm`（RPC 转为 `extension_ui_request` 阻塞）返回 `{ block: true, reason }` 拦截工具；RPC 模式下 `project_trust` 无法弹窗，默认 `ask` 会静默跳过 `.pi/` 与 `.agents/skills`，必须显式传入 `--approve` 或 `--no-approve` |
| 需求文档收敛与落盘 | PASS | 新建 `docs/requirements/000-auriga-product-roadmap.md`、`002-direct-session-and-remote-approval.md`、`003-multi-harness-collaboration.md`，更新 `001-workflow-orchestration.md`、`docs/requirements/README.md` 与 `docs/architecture/README.md` |
| Codex 官方共享 `app-server daemon` 多客户端与内存实测 | PASS | 隔离 `CODEX_HOME` 下执行 `codex app-server daemon start`，双客户端经 `app-server-control.sock`（AF_UNIX WebSocket）并发 `thread/resume` 同一 `threadId` 零写锁冲突且实时广播全部 turn/delta 事件；`command/exec/terminate` 可精准中止单命令不伤 daemon；共享 daemon 内存：空闲 `44.1 MB WS / 18.7 MB 私有`，2 客户端 + 3 轮后 `143.8 MB WS / 92.5 MB 私有` |
| Pi 官方 SDK 单进程多会话宿主内存、重载与缓存一致性实测 | PASS | 源码扫描确认 `dist/` 中 `process.chdir` 出现 `0` 次；单 Node.js 进程加载 `@earendil-works/pi-coding-agent` SDK 并发创建 5 个不同 `cwd` 会话，内存从 1 会话 `116.4 MB WS / 123.9 MB 私有` 仅增至 5 会话 `118.6 MB WS / 125.3 MB 私有`（约 `0.35–0.5 MB`/会话）；外部终端追加后进程内 `SessionManager.open` 重载耗时 `0 ms`；删除 Worktree 目录后传 `cwdOverride` 仍可完整读出历史；对照实测内联 `tool_call` 钩子前后 `systemPrompt` SHA-256 (`45ef2d62...`) 与 `tools` 列表逐字节一致 |
| 文档格式与本地链接检查 | PASS | 检查 `docs/` 下全部 Markdown 文件：无行尾空白、末尾含换行符、0 断链 |
| 工程全量门禁 (`npm run verify`) | PASS | `format`、`lint`、`typecheck`、`secret-scan`、`deps:check`、`test`、`build` 全部通过 |

## 未执行的检查与风险

| 未执行检查 | 原因 | 风险与后续缓解 |
| --- | --- | --- |
| 真实 LLM 回合与流式增量压测 | 本阶段为需求与架构收敛，不消耗模型额度且无节点实现代码 | Codex 与 Pi 在高吞吐工具输出下的背压和长会话内存占用需在 V0.1 垂直切片实测 |
| `auriga-pi-host` 与原生 Pi CLI 前缀字节一致性回归 | 尚未编写 `auriga-pi-host` 实现代码 | 需在阶段 1 垂直切片验证 `createAgentSessionServices` 装配的 `systemPrompt + tools` 与原生 Pi CLI 的 SHA-256 完全一致，防止切换端打穿 Prompt Cache |
| Codex `turn/interrupt` 与 Pi 命令级中断隔离实测 | 尚未建立节点运行时代码 | 需在阶段 1 验证单会话中断精准清理命令子进程且绝不连坐同共享 daemon / 同宿主内的其他活跃会话 |
| 手机真机局域网 / Tailscale Web/PWA 接入与审批测试 | 尚未搭建节点 Gateway 与前端界面 | 需在阶段 1 尽早验证 iOS Safari / Android Chrome 在局域网与 Tailscale HTTPS 下的连接、续期、断线补帧与审批延迟 |
| 节点强杀重启恢复与并发审批冲突测试 | 尚未建立 SQLite 单写入者与事件 journal 实现 | 需在阶段 1 用 Fake Harness 自动化故障测试覆盖 |
| 架构裁剪与 `interrogate` 闭环修正 | 全部 16 条对抗审查核验发现（F1–F16）均已完成设计闭环并落盘，详见 `docs/verification/interrogate-2027-01-01.md` | 剩余动态运行时与真机验证项已转入阶段 1 垂直切片验收清单 |

## 命令记录

```text
codex --version / codex app-server generate-json-schema
codex app-server --stdio (initialize -> initialized -> windowsSandbox/readiness -> model/list -> skills/list -> stdin EOF)
pi --version / node dist/cli.js --mode rpc --no-session --offline (get_state -> get_available_models -> get_commands -> stdin EOF)
npm run verify
```
