# V0.1 直聊与远程审批验收

2027-01-01，Windows x64，L3。[需求 002](../requirements/002-direct-session-and-remote-approval.md#验收表) 定义了 5 个切片和 11 项验收标准。用户已授权阶段 1 开发。此记录区分已在本机复现的行为和仍需外部设备的验收。

## 复跑

从仓库根目录运行。使用 Node.js 22.20.0、npm 10.9.x、Rust 1.101.0、Git、PowerShell 7、Edge 159、WebView2、Codex CLI 0.180.0 和托管安装的 Pi 1.12.0。集成测试需要这些本机程序，模型服务仅监听回环地址并返回固定响应，不需要计费模型密钥。

```powershell
npm ci
npm run verify
npm run test:integration
npm run test:renewal
```

- `verify` 运行仓库和 CI 共用的 8 项门禁。外部程序依赖的测试单独运行，没有更改 CI。
- `test:integration` 先构建，再依次运行[驱动实测、节点故障和浏览器回归](../../scripts/test-integration.mjs)。每个进程退出值必须为 0。
- `test:renewal` 运行[真实时长测试](../../crates/auriga-node/tests/renewal.mjs)，约 15 分 20 秒。若仅调试夹具，可用 `node crates/auriga-node/tests/renewal.mjs --smoke`。短测无法证明跨期续签。
- 本地测试节点使用随机端口、独立数据目录及临时工作区。测试 daemon 使用新建的 `CODEX_HOME`。Edge 通过独立临时配置运行。HTTPS 证书只在本次测试中生效。HTTP 降级通过浏览器进程内的 `auriga.test` 回环映射复现，不改系统 DNS 或证书库。

## 验收表

| 需求 | 结果 | 实测依据 |
| --- | --- | --- |
| 多节点登记与隔离 | PASS | 两台真实节点使用独立数据目录。A 的凭据、工作区标识在 B 被拒。切到 B 时看不到 A 的会话或审批，切回后可以继续处理。旧标签重连不会移除另一标签新配对的节点。 |
| 双驱动发现和直聊 | PASS | [真实节点测试](../../crates/auriga-node/tests/phase-one.mjs)在同一工作区发现两种驱动的模型和 Skill。实测流、工具、原生历史、终端更新、恢复与逐轮用量。两个单调用回合各计 23 输入和 9 输出，双调用回合各计 46 和 18。 |
| 手机远程审批及扩展 | PARTIAL | [独立 Edge 客户端](../../crates/auriga-node/tests/mobile-workbench.mjs)在桌面端退出后接收审批。另用真实 Tauri 进程发起后退出，390 × 844 手机视口接管。拒绝后没有生成目标文件，批准后磁盘、Git 与差异抽屉都显示 `+changed`。Pi 显示无沙箱、无原生审批，确认、编辑、超时和取消均可结束。未测试物理手机。 |
| 审批幂等和并发防重 | PASS | 同键重复请求返回首次回执。相反决策并发只出现一次 200、一次 409。存储测试核对唯一审计结果。旧回合发送返回 409，驱动投递失败的同键重放仍返回 502。 |
| 审批超时默认拒绝 | PASS | 将节点超时设为 5 秒。无人应答的 Codex 命令完成后没有写文件，迟到批准返回 409。Pi 交互同样超时取消。存储测试核对超时状态。 |
| 补帧、复合游标与终端切换 | PASS | [大输出测试](../../crates/auriga-node/tests/stream-replay.mjs)逐条比对包含 U+2028、U+2029 的 24 个 64 KiB 工具输出。160 个同等大小的增量超过 8 MiB 缓冲时触发回源，取回完整的 192 KiB 原生终态结果。重启触发 `RESET_REQUIRED`。实测 Codex 广播、Pi 外部写入、停止观察、父链分叉、只读 v2 历史与目录碰撞过滤。数据库和侧文件未见测试正文。 |
| 一次配对、多标签与吊销 | PARTIAL | [HTTPS 和明文 HTTP](../../crates/auriga-node/tests/https-edge.mjs)均用实际 Edge 关闭、重启并打开三个标签。TLS 1.3 下共享一次轮换，HttpOnly Cookie、SW 控制和安装诊断通过。非安全上下文没有 Web Locks 和 SW，降级续期成功。吊销后三条连接全部断开。桌面端实测凭据写入失败、轮换和重开。未在真实 Tailscale 路径安装 PWA。 |
| 单会话中断不连坐 | PASS | [Codex](codex-driver-v01.md)和 [Pi](pi-driver-v01.md)分别并行运行两会话。中断 A 后其命令子进程退出，B 正常完成。Windows Job 测试验证宿主及后代进程回收。正式运行不会停止独立的 Codex daemon。 |
| 统一 Skill 和缓存一致性 | PASS | 在同一手机界面选择两种 Skill。Codex 原生展开标记和 Pi Skill 正文分别出现在模型请求。相同目录下 Pi CLI 和 SDK 的系统消息与工具声明 SHA-256 一致。 |
| 崩溃重启恢复 | PASS | 在 A 同时有运行中、待审批会话时强杀并重启。两个旧回合变为 `interrupted`，审批不可复用，两种驱动均可从原生历史续聊。共享 daemon 可能独立完成旧回合，测试先等待原生终态再发送。 |
| 设备鉴权和路径边界 | PASS | 未授权、已吊销设备和伪造工作区被拒。真实 NTFS Junction、缺失后代路径、ADS、越级和 CLI 路径格式均有测试。已登记目录移开时仍可读默认存储中的原生历史并中断，文件枚举及新回合被拒。非信任目录不加载 Pi 项目扩展。 |

## 实测记录

- 在全新源码目录执行 `npm ci --offline` 和 `npm run verify`，8 项检查通过。Rust 46 项、Node 41 项，无失败或跳过。初轮外层日志查看使用了错误的相对目录，重新定位日志并完整复跑，确认退出码为 0。
- `npm run test:integration` 返回 0，最后输出 `Passed 7 integration runs`。短断线回放为 7 批、24 个增量，超窗返回 `historyRequired: true`。在普通 HTTP 下并发请求数随时序变化，回归检查所有标签都保持授权并响应吊销。同源 HTTPS 下要求只发生一次续期。
- `node crates/auriga-node/tests/renewal.mjs` 返回 0。真实 Pi 扩展单回合跨过 15 分钟的令牌有效期。21:46:48 收到 `auth.renewed`，最终输出 `PASS 93 ordered pulses, 1 socket, 1 renewals`。客户端全程只建立一条 WebSocket，93 条定时消息按序到达。旧凭据请求返回 401，续期后的凭据可正常读取快照。测试使用真实时钟和默认令牌时限。后续仅调整夹具目录和二进制路径解析，重新执行 `npm run test:renewal -- --smoke` 通过。
- 双端工作台及凭据详见[工作台验证](workbench-v01.md)。临时 Tauri 探针使用本次构建的桌面资源，在 WebView2 里配对真实节点并发起需审批的命令。日志依次出现 `Windows Credential Manager holds the new device: true`、`PASS Tauri WebView2 process exited while approval pending`。系统测试凭据已清理。仓库中的跨端脚本使用两个 Edge 配置复现交接。
- 审查曾发现跨轮用量累加、空闲监听器未释放、延迟快照吞掉旧历史、旧租约发送及桌面凭据回退。相关场景已修正并复测。后续复核增加了真实命令超时未写入检查、Pi 编辑回复逐字回放及共享 Cargo 输出目录支持。

## 外部设备复验

在具备物理手机和已授权 HTTPS 入口的环境中，给测试项目和两台客户端各准备独立授权。不要复用其他服务占用的入口。

1. 桌面发起需要批准的测试修改，看到审批卡后退出桌面进程，保持节点在线。
2. 手机用新码扫码，核对节点名称、工作区和待审批的文件。拒绝后确认文件未改变。再发起一次，批准后比对磁盘内容、Git 差异和手机显示。
3. 从手机浏览器安装到主屏幕，完整退出后重新打开。确认无需新码即可回到原节点。切到另一网络、断开重连并核对同一会话的历史和待办。
4. 在节点侧吊销这台测试设备。活动页面应立即显示失效，重开后不能继续访问。记录手机型号、系统、浏览器、链路和结果，避免采集二维码和凭据。

## 限制与合并

1. 仍需真实手机经目标网络扫码、安装到主屏幕、关闭重开及跨设备审批。没有改动机器上已有的 Tailscale Serve、部署、CI 或权限配置。Edge 安装诊断通过不代表实际安装过。
2. 未访问外部付费服务、未制作桌面安装包。回环模型用于确定性检查请求与响应，无法评估外部服务的模型质量和延迟。Pi 使用当前 Windows 账户权限。Codex 受限沙箱中的 WindowsApps 别名问题见[实测限制](codex-driver-v01.md#限制)。
3. 有界缓冲溢出后以原生历史恢复最终结果，无法重建驱动未保存的中间进度。原生历史大文件仍需内存装载。流和历史缺少共同条目 ID 时，运行中按角色与文本重叠合并，终态再以原生历史校正。
4. 按切片顺序审查合并。高风险最终差异需人工复核。升级与回退均先停服，备份完整数据目录，再使用与目标二进制匹配的数据库版本。
