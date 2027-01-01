# V0.1 直聊四态与后台任务回归

2027-01-02，Windows x64，L3，基线 `5c8ef73`。设计见 [ADR 007](../decisions/007-direct-session-activity.md)。沿用[直聊验收表](../requirements/002-direct-session-and-remote-approval.md#验收表)。测试使用真实节点、Codex CLI 0.180.0 共享 daemon、Pi 1.12.0 和 pi-subagents 0.91.0。模型服务只在本机回环地址返回预设响应。未修改用户的 Pi 安装或个人配置。

**主回合结束后，后台子任务和被唤醒的主 Agent 仍显示运行中。** 只有用户能处理的有效请求才显示待审批或待回复。主回合已完成、失败、取消或意外中断仍可在详情中看到。

## 验收结论

下表保留真机复验时的结论。后续补测见[会话状态、缓存与恢复复核](session-acceptance-v01.md)。

| 项目 | 结果 | 证据与限制 |
| --- | --- | --- |
| 直聊状态与子 Agent | PARTIAL | 双驱动、浏览器和[桌面与手机真机复验](#桌面与手机真机复验)通过。本次真机没有覆盖子任务失败后自动重试、审批和提问同时存在或切换网络。重启验证了状态提示，原生子任务能否恢复执行仍未确认 |
| 状态跟踪不干扰缓存 | PARTIAL | 已比较请求次数、原生会话创建和打开、消息前缀与工具声明。未逐进程计量全部文件写入和宿主启动，未证明完整动态历史逐字节相同，也未测线上缓存命中率 |

## 可复现的行为

| 场景 | 观测结果 |
| --- | --- |
| Codex 主回合先结束 | 子响应挂起时，主回合为 `completed`，活动为 `running`。放行后变为 `idle`。主会话未收到子任务的回答正文 |
| Codex 主回合等待或先结束，子任务发起命令审批 | 两种情形分别出现 1 张工具审批卡。核对线程、回合、命令 ID 后提交拒绝，原生模型请求收到拒绝结果。重复回复返回 409 |
| Codex 子任务撤回审批 | 原生中断使卡片失效，重复响应返回 409。待办存在时试图发新消息或关闭会话同样返回 409，审批标识保持不变 |
| 内部处理和主动询问 | Codex 原生 `on-request` 自动完成只读命令，无人工请求。Pi 子任务向主 Agent 提问，回环脚本让主 Agent 回复，7 次模型请求中没有用户交互。测试扩展的确认和编辑分别显示待回复 |
| Pi 发现 SDK | 改动前默认配置将宿主字节数当文件路径，无法启动后台任务。修复后默认发现和显式指定 SDK 的后台进程都正常退出。不信任工作区没有 `subagent` 工具 |
| Pi 主 Agent 再次回答 | 子请求和主 Agent 继续回答分别挂起，两个采样点都显示运行中。最终回答出现在实时流和原生历史里。两次回答后显示空闲 |
| Pi 查看会话树和同时写入 | 后台执行时查看会话树，原任务得到重新确认。唤醒回答期间查询会话树仍能继续收流，同时提交写入返回 409，租约未变，模型仍只有 4 次请求 |
| 断线、重启和迟到事件 | 手机宽度的页面重新加载后仍选中运行中的会话。节点重启后未确认的后台活动返回空状态并提示同步情况。旧租约不能撤销或覆盖新一轮请求。两名并行任务分别结束，最后一个结束时释放一次监听 |

[双端测试](probes/activity-ui.mjs)使用两个隔离的 Edge 159 配置，宽度分别为 1280 与 390。核对会话列表、详情当前状态、主回合结果和唤醒回答。[工作台集成](../../crates/auriga-node/tests/mobile-workbench.mjs)还覆盖桌面退出后手机接手、审批拒绝、批准写入、确认和编辑。

## 桌面与手机真机复验

2027-01-02，版本 `0774524`。用户在 Windows Tauri 桌面端和手机浏览器上操作，两台设备通过 Tailscale HTTPS 分别配对。节点和驱动使用临时工作区与独立配置。模型在本机返回预设响应，Pi 实际加载已安装的子 Agent 插件。用户确认下列四组表现正常。时间为北京时间，记录的是节点采样时刻。

| 试验 | 操作与结果 |
| --- | --- |
| Pi 后台执行 | 01:54:33 主回合已完成，会话仍运行中。用户关掉桌面再重开，期间没有收到空闲状态。01:57:35 主 Agent 被唤醒，01:57:42 回答结束后转为空闲 |
| Codex 子任务审批 | 02:01:13 主回合已完成，会话仍运行中。02:01:25 出现一条 `Get-Location` 审批。02:01:52 子任务收到拒绝，下一次采样待办清零并显示运行中，02:01:56 转为空闲 |
| Pi 人工回复 | 用户发起扩展对话，02:02:47 状态为待回复，02:02:57 处理后回到空闲，没有出现命令审批 |
| Pi 执行期间重启 | 02:03:52 主回合已完成，子任务仍在执行。02:03:59 使用原数据目录重启，手机重连后看到状态未同步。节点返回 `status=null` 和 `sync=unknown`，另一条已空闲的 Codex 会话仍为空闲。独立重启试验也确认原授权继续有效 |

本机通过 `node .agents/mobile-check/app.mjs --discovery` 启动临时验收工具，`node .agents/mobile-check/smoke.mjs --discovery` 和 `node .agents/mobile-check/restart.mjs --discovery` 自检均通过。工具仅保留在本工作树的 Git 忽略目录。`run` 和 `approve` 是回环模型的测试输入。其他环境可参考下方仓库内的 Pi 和 Codex 专项探针重现后台运行与审批。验收后已核对测试进程退出、临时节点和工作区删除、临时 8443 入口关闭。

本次只补充真机证据，未改变产品代码。复跑 `npm run verify` 与 `git diff --cached --check`。未重复运行 7 组集成和长时续签，先前结果见下文。

## 缓存证据

[Pi 对照](probes/pi-subagents.mjs)固定插件和工作区，在测试中开关额外订阅。每组普通直聊 1 次请求、前台子任务 3 次、后台子任务 4 次，主会话各创建 1 次、打开 0 次。开启跟踪前后，解析后重新序列化的系统消息、工具声明及首个工具结果前的消息摘要逐次一致。两次都关闭跟踪时，前台第 3 次、后台第 2 和第 4 次原始请求体也有差异。插件动态返回会参与后续请求。装载插件本身会改变系统提示和工具列表。

另测唤醒时弹出一次确认框、查看会话树和继续发送一个新问题，共 5 次请求，主会话创建 1 次、打开 0 次。Pi CLI 与 SDK 原有系统消息和工具声明摘要对照通过。

[Codex 原生对照](probes/codex.mjs)复用原连接，后台场景关闭和开启观察均为 3 次请求。[节点探针](probes/auriga.mjs)独立补读状态，用来交叉验证原生审批。产品跟踪路径只消费原连接事件，不恢复子线程。未在产品中增加用于切换跟踪的用户配置。

## 复跑

在工作树根目录使用 Node.js 22.20.0、npm 10.9.x、Rust 1.101.0 和上述版本的本机软件。插件安装位置见[隔离配置](probes/pi-profile.mjs)。专用探针单独运行，避免把正常门禁通过当作后台场景通过。

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
npm run verify
npm run test:integration
npm run test:renewal -- --smoke
node docs/verification/probes/codex.mjs
node docs/verification/probes/auriga.mjs
node docs/verification/probes/auriga.mjs --approval
node docs/verification/probes/auriga.mjs --late-approval
node docs/verification/probes/auriga.mjs --withdraw
node docs/verification/probes/pi.mjs
node docs/verification/probes/pi-subagents.mjs
node docs/verification/probes/pi-subagents.mjs --discovery
node docs/verification/probes/pi-subagents.mjs --discovery --continuation
node docs/verification/probes/pi-node.mjs
node docs/verification/probes/pi-node.mjs --discovery
node docs/verification/probes/pi-node.mjs --discovery --ui --wake-tree --wake-input
git diff --cached --check
```

`npm run verify` 退出 0，八项门禁通过。Rust 62 项、Node.js 44 项测试通过。上述专项探针均已跑通。`git diff --cached --check` 无输出。

`npm run test:integration` 输出 `Passed 7 integration runs`。续签短测输出 `PASS 3 ordered pulses, 1 socket, 0 renewals`。本轮变更未触及续签策略，未重复约 15 分钟的跨期测试。短测只证明同连接有序交付。独立只读复核发现并复测了首屏选择、补帧期间旧快照、未决子审批和查看会话树时的监听问题。高风险目录合并前仍需人工核对最终差异。

初次撤销测试中，子线程中断后父回合仍在等待。已停止隔离进程，改为在父回合先结束后测试撤销。自动审批策略阻止清理测试目录 `.agents/cx-40vUXU`。一次 SDK 对照在断言通过后遇到 Windows 目录占用，遗留 `target/tmp/pi-roundtrip-JMaNz9`。为该测试增加有界清理重试后，重新运行 SDK 对照通过。两个目录均被 Git 忽略。
