<picture>
  <source media="(prefers-color-scheme: dark)" srcset="packages/auriga-ui/brand/auriga-mark-dark.svg" />
  <img src="packages/auriga-ui/brand/auriga-mark-light.svg" width="88" height="88" alt="" />
</picture>

# Auriga

Auriga 让你从 Windows 桌面、浏览器或手机 PWA 连接多台 Windows 节点，在授权工作区与 Codex 或 Pi 对话。可以在电脑上启动任务，离开后用手机处理审批、回复扩展提问或查看 Git 差异。

[V0.1](docs/requirements/002-direct-session-and-remote-approval.md#垂直切片) 支持单个会话的实时对话、原生历史回看、断线补帧和节点重启后的续聊。协作与工作流见[后续阶段规划](docs/requirements/000-auriga-product-roadmap.md)。

## 仓库目录结构

- `crates/auriga-platform`：Windows OS 原语、AF_UNIX IPC 与路径守卫隔离层（唯一允许 OS FFI / `unsafe`）
- `crates/auriga-plugin-spi`：纯安全、零 `tokio` 的统一 Harness 插件 SPI 契约与严格 LF 帧器（单一真相源）
- `crates/auriga-protocol`：前后端唯一共享控制面协议契约（复用并重导出 `auriga-plugin-spi`，`#![forbid(unsafe_code)]`）
- `crates/auriga-harness`：零品牌逻辑通用插件宿主运行时、统一守卫与外部插件桥接层（`#![forbid(unsafe_code)]`）
- `crates/plugins/auriga-plugin-codex`：内置官方 `builtin.codex` 插件（仅依赖 `spi + platform`，`#![forbid(unsafe_code)]`）
- `crates/plugins/auriga-plugin-pi`：内置官方 `builtin.pi` 插件（仅依赖 `spi + platform`，内聚私有 `host/auriga-pi-host.mjs`，`#![forbid(unsafe_code)]`）
- `crates/auriga-node`：自包含后台节点单二进制制品（`bootstrap/`、`kernel/`、`domains/direct/`、`gateway/`，`#![forbid(unsafe_code)]`）
- `packages/auriga-client`：多节点纯 TS 客户端 SDK（按 `node_id` 隔离 `NodeScope` 与受控 `auth/refresh-lock.ts`）
- `packages/auriga-ui`：跨端共享工作台 UI（三环纯数据驱动渲染、双模态 `SessionView`、`WorkbenchRegistry`，零 Tauri 依赖）
- `apps/web`：纯净 Web/PWA 产物入口（带 SW `/api/` 放行护栏，零 Tauri 依赖）
- `apps/desktop`：Tauri 2 桌面客户端，设备凭据保存在 Windows 凭据管理器中（无 SW）
- `docs/`：需求、ADR、权威架构与验证记录

## 文档导航

- 需求总纲与三阶段规划：[docs/requirements/README.md](docs/requirements/README.md)
- 架构决策记录（ADR）：[docs/decisions/README.md](docs/decisions/README.md)
- 权威架构设计：[docs/architecture/README.md](docs/architecture/README.md)
- 验证与实测探针记录：[docs/verification/README.md](docs/verification/README.md)

## 固定运行时

- Node.js `22.20.x` + npm `10.9.x` + `package-lock.json`（lockfile v3）
- Rust `1.101.x`（`x86_64-pc-windows-msvc`，edition 2024）+ `Cargo.lock`
- 首版后台节点与 CI 运行环境：Windows

## 环境初始化

```bash
npx skills install
npm ci
```

## 在 Windows 上配对浏览器

在仓库根目录运行以下命令。示例使用独立的开发数据目录，仅授权当前仓库的 `docs` 目录。

```powershell
npm run build
cargo run --locked --bin auriga-node -- --data-dir .agents/demo-node --workspace .\docs
```

1. 用本机浏览器打开终端的 `PAIR` 链接。默认地址为 `http://127.0.0.1:8787`，只允许本机访问。不要分享终端输出。
2. 确认地址和设备名称，点击 **配对并连接**。页面应列出 `docs`。刷新页面，浏览器会自动续期。
3. 在节点终端输入 `devices`，复制设备 ID。输入 `revoke <设备 ID>` 后，页面应显示 **设备授权已失效**。
4. 输入 `pair` 生成新的配对链接和二维码。每个码限用一次，3 分钟后失效。按 Ctrl+C 停止节点。

要让手机扫码，请在可信局域网中加上 `--bind 192.168.1.20:8787`，将示例 IP 换成本机的局域网地址。明文 HTTP 会暴露传输中的凭证，浏览器使用普通网页并在本地存储刷新凭证。

已有本机 HTTPS 反向代理时，保持回环监听，设置 `--public-url https://你的节点域名`。代理须从 `127.0.0.1` 连接节点、保留外部 Host、设置 `X-Forwarded-Proto: https` 并转发 WebSocket。此时同源浏览器用持久化的 HttpOnly Cookie 续期。

| 启动选项 | 行为 |
| --- | --- |
| `--workspace <目录>` | 可重复指定。启动时以本次完整列表替换授权。省略则保留上次列表。所有已配对设备共享该列表。 |
| `--trusted-workspace <目录>` | 对已授权的目录显式信任项目扩展，仅当次启动有效。默认不加载 Pi 项目扩展。 |
| `--approval-timeout <秒>` | 默认 300 秒，范围 1 到 86400。超时自动拒绝或取消。 |
| `--clear-workspaces` | 清空授权，保留设备登记和目录内容。 |
| `--data-dir <目录>` | 保存 `node.db`。默认使用 `%LOCALAPPDATA%\Auriga`。每个节点使用独立目录。 |
| `--web-dir <目录>` | 挂载 Web 构建产物。默认使用 `apps/web/dist`。 |
| `--no-web` | 只提供 API 和 WebSocket。配对码供独立客户端使用。 |
| `--allow-origin <源>` | 登记额外可信前端源，可重复指定。 |

## 从电脑发送任务，在手机处理审批

1. 在节点所在账户安装并配置所需的 Codex CLI 或 Pi。先在本机确认对应 CLI 能正常对话。实测版本为 Codex 0.180.0、Pi 1.12.0。使用有权操作的测试项目作为 `--workspace`。
2. 保持节点运行。安装 WebView2 Runtime 后，在另一个终端执行 `cargo run --locked --bin auriga-desktop`。点击 **添加节点**，粘贴节点生成的完整配对链接。也可直接使用浏览器。
3. 选择工作区和驱动，新建会话或点击 **接管原生会话**。按需选择模型、Skill 和文件，再输入任务。会话正文保存在所属节点的原生驱动中。使用终端续聊前，请先等当前回合结束。
4. 在节点终端输入 `pair`，用手机扫码。每个设备使用独立配对码。打开同一会话，核对请求内容后批准、拒绝或填写回复。点击 **差异** 查看已跟踪文件的暂存与未暂存改动。关闭页面不会中断任务。
5. 节点意外退出后，用原数据目录重启。旧回合显示已中断，旧审批失效。重新打开会话从原生历史续聊。

**Pi 的工具使用本机账户权限，默认没有工具审批或系统沙箱。** 仅对可信项目启用 `--trusted-workspace`，并留意扩展自身的访问权限。Codex 使用本机官方共享 daemon，Windows 沙箱和原生审批由 Codex 提供。

同一 Web 工作台连接 A、B 两个节点时，双方都要通过 `--allow-origin` 显式列出对端的完整来源，含协议和非默认端口。只添加可信来源。HTTPS 页面需要同样使用 HTTPS 的对端。同源 HTTPS 续期使用 HttpOnly Cookie，跨源连接和局域网 HTTP 会将刷新凭证存入浏览器本地存储。

参见[设备配对](docs/verification/node-device-pairing-2027-01-01.md)、[事件恢复](docs/verification/node-events-v01.md)、[双驱动验证](docs/verification/direct-harness-v01.md)和[工作台验证](docs/verification/workbench-v01.md)。

## 标准门禁检查

```bash
npm run format
npm run lint
npm run typecheck
npm run arch:check
npm run secret-scan
npm run deps:check
npm test
npm run build
```

执行全量本地门禁（与 CI 完全同源）：

```bash
npm run verify
```

## Windows 集成与长任务验证

装好本机的 Codex CLI、托管版 Pi、Edge、WebView2 和 PowerShell 7 后，在仓库根目录运行以下命令。使用本地模型夹具，没有外部推理费用。

```powershell
npm run test:integration
npm run test:renewal
```

第一条会重新构建并验证双驱动、节点崩溃恢复、大段工具输出、HTTPS 与 HTTP 三标签续期，以及独立设备的审批交接。第二条需要约 15 分 20 秒，用于验证长任务跨访问令牌有效期时的 WebSocket 原地续签。详见 [V0.1 验收记录与未验证范围](docs/verification/phase-one-v01.md)。

## 开发工作流

每个需求或 Issue 使用独立分支或 Git worktree 开发，保持单 PR 单目标，并将需求、设计决策与验证证据记录在 `docs/` 下。

pstack 技能通过 `npx skills install` 还原至本地 `.agents/skills`（该目录由 Git 忽略，版本由 `skills-lock.json` 固定）。具体工程规则、高风险目录与架构红线见 [AGENTS.md](AGENTS.md)。
