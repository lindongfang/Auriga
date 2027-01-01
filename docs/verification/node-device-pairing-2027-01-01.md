# 单台 Windows 节点的设备配对与工作区授权

2027-01-01 · L3 · 分支 `feat/node-device-pairing` · 基线 `023d036`。

本次覆盖[需求 002 的第一个切片](../requirements/002-direct-session-and-remote-approval.md#垂直切片)。目标是让浏览器与一台真实节点配对、重新打开后自动续期、只看到授权目录，并能在节点侧吊销设备。整个 V0.1 仍在开发中。

范围沿用用户确认开工前列出的网关、工作区和数据库迁移。高风险改动限于 `auriga-node` 的 `gateway/`、`kernel/workspace/` 和 [首个迁移](../../crates/auriga-node/migrations/001_node_access.sql)。合并前需人工复核最终差异。未修改 CI、平台层、插件和 Harness。

## 验证环境与复跑

使用 Windows、Node.js 22.20.0、npm 10.9.3 和 Rust 1.101.0。以下命令在仓库根目录执行。

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
npm run verify
node --test test/node-access.test.mjs test/pairing-client.test.mjs
git diff --check
```

[本地启动步骤](../../README.md#在-windows-上配对浏览器)使用独立开发数据目录。数据目录首次启动时初始化 SQLite WAL。回退时先停止该节点，再使用旧程序及其原数据目录。保留新目录以备恢复，不要用旧程序改写新库。测试仅在临时目录操作。

## 实测结果

本地结果为 **PASS**。`npm run verify` 的 8 项检查全部通过，Rust 29 项和 Node.js 22 项测试通过，失败 0 项。架构检查核对 34 份 Markdown 的 402 条链接，断链 0 条。`git diff --check` 无输出。手机与外部网络验收仍为 **PARTIAL**。

| 操作 | 可观察结果 |
| --- | --- |
| [真实子进程](../../test/node-access.test.mjs) | 原入口打印后退出，初始用例报 `node must listen on a local port`。接入后在随机回环端口启动。两个请求竞争同一码，仅一个成功。未配对设备、错误来源与未授权工作区被拒。 |
| 重启及撤销工作区 | 节点与保留目录的 ID 跨重启稳定。授权根目录换成指向其他位置的 NTFS Junction 后，列表不显示该目录。清空授权后目录仍在，旧 ID 失效。 |
| 设备吊销 | 同一设备两条 WebSocket 均以 4003 关闭，未消费的票据、访问凭证、刷新凭证全部失效。另一个设备保持在线并完成原地续期。 |
| [存储测试](../../crates/auriga-node/src/kernel/store/access/tests.rs) | 设备状态、授权目录与刷新结果跨重启保留。上代凭证在 12 秒内重交返回同一对凭证，超窗或更早代次重放触发吊销。SQLite 文件未发现本次签发的明文凭证。 |
| [过期测试](../../crates/auriga-node/src/gateway/access/tests.rs) | 通过 Tokio 测试时钟验证换码、配对码 180 秒到期及连接票据 45 秒到期。 |
| [客户端测试](../../test/pairing-client.test.mjs) | SDK 与受控 HTTP 和 WebSocket 服务交互。续期沿用原连接，持久存储不含访问令牌。 |
| 浏览器与二维码 | 回环节点的真实 Web 构建产物在 390 × 844 手机视口配对，在 1280 × 800 视口重载后自动续期。终端执行吊销后界面清空列表并显示授权失效。另用本地 jsQR 解码深色终端字符，解出的地址等于配对链接，提交后返回 HTTP 200。 |

## 独立复核与修正

独立只读审查使用同一厂商的模型，发现两个可复现问题。主代理复现后修正并重跑原场景。

- 两个标签页同时续期，首个请求延迟 500 毫秒。新开的第三页错过广播并再次轮换，导致三个页面都被吊销。SDK 现在主动向同节点、同设备的在场标签页请求有效访问凭证。重跑 300 毫秒和 500 毫秒延迟时，三个页面均在线。真实进程回归用例覆盖延迟交错。
- 配置 HTTPS 默认端口或大写域名时，浏览器规范化后的地址返回 403。统一处理公开地址和额外前端源后，主页与节点接口都返回 200。[来源校验测试](../../crates/auriga-node/src/gateway/origin.rs)还覆盖不匹配端口、非法端口和反代来源。
- 首轮全量门禁通过。新增回归测试初版的 WebSocket 构造器模拟不兼容，改用真实客户端子类补充浏览器 Origin。更新说明时全量检查发现两条指向本文件的断链，补齐记录后重新验证。
- 修复后再次独立复核。延迟 500 毫秒的三个页面全部保持在线，三组地址的主页与 API 都返回 200。复核未发现新的可复现功能偏差。

## 同步品牌资源后的复验

功能分支在 `c4f2a55` 上合入 `remote/main` 的 `d726ad0`。保留配对页、动态清单、主题色和 Web SDK 构建步骤。移除 Web 目录的重复图标，两端都从 `packages/auriga-ui/brand/auriga-icon-obsidian.svg` 生成 `auriga.svg`。

- `git ls-files --unmerged` 和 `git diff --cached --check` 均无输出。独立只读复核确认网关已提供图标路径，无需调整高风险目录。
- `npm run verify` 通过全部 8 项检查。Rust 29 项和 Node.js 22 项测试通过，失败和跳过均为 0。架构检查覆盖 35 份文档、405 条链接，断链 0 条。
- `Get-FileHash packages/auriga-ui/brand/auriga-icon-obsidian.svg, apps/web/dist/auriga.svg, apps/desktop/dist/auriga.svg` 返回三个相同的 SHA-256 摘要。
- 真实节点的回环页面在 390 × 844 视口加载成功。页头、标签页和唯一动态清单的图标均指向 `/auriga.svg`。响应为 HTTP 200、`image/svg+xml`，浏览器解码成功。配对后重载仍显示授权工作区，终端吊销设备后页面清空列表。未重测手机真机安装和桌面原生图标。

## 尚未验证

- 手机摄像头、真实局域网、Tailscale Serve、浏览器 HTTPS Cookie 跨进程恢复和 PWA 安装仍需实机验证。集成测试在回环连接上模拟反代请求头，未建立外部 TLS 链路。
- 独立桌面应用及 OS 密钥环、事件游标、双节点切换、Codex 和 Pi 对话、工具审批及 Git 操作属于后续切片。当前 API 仅提供工作区摘要，没有文件读写或命令执行接口。
- 设备有效期间保存历代刷新凭证的哈希以识别早期重放，吊销时清除。长期运行的存储增长和负载未测。
