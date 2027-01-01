# V0.1 Pi 子 Agent 插件复验

2027-01-02，Windows x64，基线 `374dd99`，L3。[直聊状态与子 Agent、状态跟踪不干扰缓存](../requirements/002-direct-session-and-remote-approval.md#验收表)均为 **PARTIAL**。本次只增加探针和记录，未修改产品代码和用户配置。

**Pi 插件能报告子任务的开始和结束。Auriga 会过早显示已完成。** 子任务仍在运行、子任务结束后主 Agent 又开始回答，这两段都应显示运行中。主回合结果要和会话当前状态分开。

以上是改动前的基线。当前分支的探针已改为断言修复后的行为，见[双驱动回归](session-activity-v01.md)。复现本文原始输出请使用提交 `5c8ef73`。

## 插件加载与后台启动

在临时资料目录中加载已安装的 `pi-subagents 0.91.0`。使用真实 Pi 1.12.0 SDK、Auriga 宿主和 Windows 节点。模型由本机回环服务按固定步骤应答。测试使用临时工作区和测试确认框扩展，未接入用户会话。设为不信任工作区时，模型工具列表中没有 `subagent`。

- **自动发现**。SDK 和节点都能调用插件，但后台任务未启动。两边各只有两次主请求。节点侧报错指向不存在的路径 `29053`。它恰好是本次[内嵌宿主](../../crates/plugins/auriga-plugin-pi/src/transport.rs#L312)的字节数。插件找不到 Pi 包后，将 `process.argv[1]` 当作启动文件，Auriga 在这里传的是长度。不能据此判断用户的 Pi 安装损坏。
- **显式指定 SDK**。仅在隔离进程中将 `PI_SUBAGENTS_PI_CODING_AGENT_PACKAGE_ROOT` 指向当前官方安装树内的 `@earendil-works/pi-coding-agent`，后台子任务和后续唤醒均跑通。以下实验使用这个设置。自动发现失败只在本次嵌入式环境中复现，未测独立 Pi CLI 的后台启动。

## 节点何时误报完成

[节点探针](probes/pi-node.mjs)配对临时设备，订阅会话事件，只提交一次用户输入。两次主动延迟模型响应，分别核对插件运行记录、节点快照和 WebSocket。子任务 ID 在各次采样中一致。

| 采样时刻 | 插件和回环服务 | 节点和订阅 |
| --- | --- | --- |
| 子请求尚未放行 | 子任务为 `running`，响应仍打开 | 快照已是 `completed`，收到 `queued → running → running` |
| 子任务已完成，主 Agent 被唤醒，尚未放行它的回答 | 子进程退出码 0，子任务为 `complete`。第 4 个请求带回子结果 | 快照仍为 `completed`，该段未收到新事件 |
| 主 Agent 回答放行 2 秒后 | 回看历史能读到主 Agent 前后两次回答 | 快照为 `completed`，该段仅观察到 `external`，未收到子任务完成事件或新回答的流式内容 |

三个采样点的待审批数均为 0。唤醒消息在模型请求中为 `user` 角色，源自插件传入结果，没有第二次人工输入。仅凭消息角色无法识别谁需要处理。

[Pi 宿主](../../crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs#L548)等待本次主请求空闲后发出 `finished`。[驱动路由](../../crates/plugins/auriga-plugin-pi/src/transport.rs#L228)收到结束事件就移除回合通道，`external` 有独立通道。[节点](../../crates/auriga-node/src/kernel/store/direct.rs#L429)记录本回合的结果。上述路径能解释这次观测。不能只等子进程结束就报空闲，还要覆盖主 Agent 接收结果和继续回答的过程。

## 谁需要处理

[SDK 探针](probes/pi-subagents.mjs)对照插件事件总线、工具结果和宿主输出。以下是展示建议，尚未接入页面。

| 场景 | 实际信号 | 建议 |
| --- | --- | --- |
| 前台子任务 | `task:subagent:lifecycle` 有 started、completed。工具结果包含运行 ID 和子任务序号 | 主 Agent 等待时保持运行中 |
| 后台子任务 | `subagent:async-started` 和 `subagent:async-complete` 成对出现。工具返回的异步 ID、状态组件和退出记录能对应。主回合结束后仍出现 running 和 complete | 在会话范围内跟踪子任务和被唤醒的主 Agent |
| 子 Agent 向主 Agent 提问 | 子任务调用 `contact_supervisor`。回环脚本用 SDK 取得的请求 ID 让主 Agent 调用 `subagent_reply`。子任务收到答复后完成，共 7 次模型请求，0 次用户交互 | 保持运行中。此例证明内部可以处理，实际模型是否自行回答取决于任务 |
| 测试扩展向用户确认 | 得到 1 次 `interaction/confirm`，探针回复拒绝 | 有效期间显示待回复。未测到插件要求人工审批的例子 |

沿用[四态规则](session-status-v01.md)。仅对仍有效、能归属且确实需要用户决定的审批显示待审批。优先用已有事件，不能把组件消失或缺少事件当成已结束。

## 缓存对照

同一工作区分别新建主会话。先比较装载插件前后，再固定插件，比较是否附加 SDK 和事件总线监听。普通直聊运行关、开两次，前台和后台各运行关、关、开三次。

**装载插件本身会改变输入。** 普通直聊的工具数从 4 变为 15，系统提示摘要也变化。这个差异不能归给状态跟踪。

| 固定插件后的场景 | 每轮请求次数 | 主会话记录条数 | 逐次比较原始 HTTP 请求体 |
| --- | --- | --- | --- |
| 普通直聊 | 1 | 6 | 相同 |
| 前台子任务 | 3 | 9 | 第 3 次不同 |
| 后台子任务 | 4 | 11 | 第 2、4 次不同 |

前台和后台两次关闭跟踪也在相同位置出现差异，后续请求含动态工具结果。各组开启跟踪均未增加模型请求，宿主直接创建主会话各 1 次、打开各 0 次，主会话记录类型和顺序一致。系统消息、工具声明、首个工具结果前的消息分别解析并重新序列化后，摘要逐次一致。未证明完整历史原始字节一致。

## 复跑与边界

从工作树根目录使用 Node.js 22.20.0、上述版本的 Pi 和插件。[隔离配置](probes/pi-profile.mjs)读取用户目录下 `.pi/agent/npm/node_modules/pi-subagents` 的已安装包。每条命令使用新进程，避免沿用发现结果。先构建当前节点二进制。

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
npm run verify
node docs/verification/probes/pi-subagents.mjs --discovery
node docs/verification/probes/pi-node.mjs --discovery
node docs/verification/probes/pi-subagents.mjs
node docs/verification/probes/pi-node.mjs
```

`npm run verify` 退出 0，八项门禁通过。Rust 52 项、Node.js 41 项测试通过。`git diff --cached --check` 无输出。另做的独立只读复核核对了脚本、日志和驱动源码，未发现阻断项。

四条探针命令独立于全仓门禁，均退出 0，表示采样成功。带 `--discovery` 时两次都得到 `noRunner: true`。另两次在指定 SDK 后取得后台进程退出证明。

未计量宿主和插件全部进程的启动与写盘次数，未测线上模型的缓存命中率。此次聚焦单个子任务，未重跑整套集成及长连接续签，未覆盖多层并发、断线恢复、真实手机或桌面四态展示。早期两次调试的隔离目录因清理被拦截而留在忽略的 `target/tmp` 下，正式探针运行后均自行清理。
