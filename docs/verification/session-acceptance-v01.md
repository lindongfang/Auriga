# V0.1 会话状态、缓存与恢复复核

2027-01-02，Windows x64，L2。目标是核对[需求 002 验收表](../requirements/002-direct-session-and-remote-approval.md#验收表)中直聊状态、子 Agent 和缓存保护两项。沿用 [ADR 007](../decisions/007-direct-session-activity.md) 与[运行时的缓存约束](../architecture/auriga-harness-runtime.md#状态观察与缓存保护)。此前的[桌面和手机真机复验](session-activity-v01.md#桌面与手机真机复验)使用版本 `0774524`，本轮使用独立配置、真实本机驱动和回环模型。

## 结论

| 验收项 | 本轮结果 | 还不能据此断言的内容 |
| --- | --- | --- |
| 直聊状态与子 Agent | Pi 实际失败重试、Codex 子审批、慢网并发、重启后的未知提示通过。双待办在真实存储与客户端显示层分别验证 | 同一真实驱动没有在同一会话里同时产生两种人工请求。慢网修正后未再次用物理手机操作 |
| 状态跟踪不干扰缓存 | 样本内未发现额外模型请求、宿主或会话恢复。系统提示、工具和稳定历史前缀相同 | Codex 未统计每个系统写调用和冷启动进程树。独立任务带动态标识，不能声称所有请求体完全相同。回环服务没有线上缓存命中率数据 |

两项保留 PARTIAL。当前产品改动仅限客户端对快照与事件的处理。没有改动驱动、权限、鉴权、数据库结构、模型配置或用户安装的插件。

## 缓存对照

测试版本为 Codex CLI 0.180.0、Pi 1.12.0、pi-subagents 0.91.0。节点对照使用接入跟踪前的 `5c8ef73` 和接入后的 `970234e`。两者按相同配置构建，显式指定同一个 Pi SDK 路径，避免旧宿主自动发现失败导致后台任务未真正运行。节点间还含同次功能改动，另用同一份 Pi 宿主代码控制事件总线的可见性。探针固定模型和插件，两次关闭跟踪的结果用来判断重复执行本身的差异。

### Pi

[SDK 探针](probes/pi-subagents.mjs)对每项执行关闭、关闭、开启三次。每次实际创建一个模型运行时、一个主会话和一个会话服务实例，主会话打开已有历史的次数均为 0。以下数字是每次运行的计数，三次一致。

| 操作 | 模型请求 | 主会话写入 | 子会话写入 | 额外 Node 子进程 |
| --- | ---: | ---: | ---: | ---: |
| 普通两轮 | 2 | 8 | 0 | 0 |
| 前台子任务 | 3 | 9 | 7 | 0 |
| 后台子任务 | 4 | 11 | 7 | 1 |

[写入计量](probes/pi-cache-meter.mjs)只在临时测试进程加载。记录文件描述符与路径上的同步写入，避免把一次追加按两层 API 重复统计。逐文件核对字节增长和原生 JSONL 记录，排除插件自己的进度日志和副本。列表、两个查看者并发读历史、全部离开后重新查看均未新增被测操作。观察窗口有限，未覆盖所有异步文件 API 或操作系统调用。

[节点对照](probes/pi-node-cache.mjs)按旧、新、旧、新分别执行一轮普通消息后再派生后台任务。每组均为 5 次模型请求、1 个 Pi 宿主和 1 个后台进程，主文件写入 13 次，子文件写入 7 次。主回合完成且子任务仍在执行时，新节点返回运行中。用同一份已包含插件工具结果和唤醒回答的历史副本继续对话，新旧节点各 1 次请求，主文件各新增 2 次写入，完整模型请求逐字节相同。

不同运行的普通消息、工具声明和首个工具结果前的历史一致。前台第 3 次请求的工具结果、后台第 2 和第 4 次请求的工具结果及最后的唤醒消息有差异。同版本复跑也出现于这些位置。对比前先确认 JSON 重新序列化与原始字节相同，单独验证其他请求字段，不删除动态值后声称原文一致。

### Codex

[节点对照](probes/codex-cache.mjs)使用同一台预先启动的官方 app-server，六次试验分别使用独立的节点数据目录。两个场景都按旧、旧、新运行。表内恢复次数只计正常执行，重新查看单列。

| 操作 | 模型请求 | 节点请求 thread/start | 节点请求 thread/resume | 新增原生记录 |
| --- | ---: | ---: | ---: | --- |
| 普通两轮 | 2 | 1 | 1 | 主线程 24 条 |
| 后台子任务 | 3 | 1 | 0 | 主线程 21 条，子线程 14 条 |

最后一名查看者离开后重新打开空闲会话，六次都另有一次 `thread/read` 和一次 `thread/resume`。没有新的模型请求，原生 JSONL 在查看前后逐字节相同。这是原本已有的重新接入行为。不能据此把 Codex 重新查看称为零恢复。

在同一父线程里，下一次请求保留了上次完整输入前缀及缓存键。不同独立线程之间，模型、系统指令、工具定义和消息正文相同。原始输入中的消息 ID、派生调用结果 ID、子线程 ID 和昵称会变化。探针核对了子线程落盘身份。不同轮次原生记录的类型和顺序相同，文件总字节有波动。记录条数不能换算为写入系统调用次数。

## 并发、重试与恢复

- [Pi 失败重试](probes/pi-node.mjs)让首个前台子任务收到 HTTP 400。真实插件将失败结果交回主模型，脚本控制的主模型再次调用工具。在失败后的主模型决策和第二个子请求处分别暂停，状态均为运行中，无人工待办。第二次任务和主回答完成后空闲。这里验证的是主模型重试，没有假设插件会自动重试。
- [四项存储回归](../../crates/auriga-node/src/kernel/store/direct/tests/boundaries.rs)覆盖重试与迟到事件、兄弟任务的审批和回复两种到达顺序、跨回合逐个重新确认，以及重启使未决审批失效。两种请求并存时依次显示待审批、待回复、运行中、空闲。
- 同一进程换回合时，原生任务可逐个重新确认。节点重启后只保留存在未确认工作的标记。新回合运行时可以显示运行中，结束后若仍缺少原任务的结束依据，继续提示状态未同步。关闭该会话会移除其显示。未增加自动恢复、轮询或按超时推断空闲的行为。

### 独立复核与修正

只读复核用 160 毫秒快照延迟和每 105 毫秒一次的其他会话更新复现了手机遗漏审批。旧版连续 15 次刷新后仍显示空闲，停止更新后才出现审批。首次同步期间，旧逻辑还可能持续停在同步中。

[客户端](../../packages/auriga-client/src/nodes/connection.ts)向订阅者提供事件游标。[工作台](../../packages/auriga-ui/src/shell/workbench.ts)合并在途请求期间收到的刷新通知，等补帧追到快照位置后，只让比快照更新的会话继续显示同步中，并隐藏它们的旧卡片。重置和离开页面仍会使未完成的请求失效。手动切换会话或选择新建后，稍后到达的待办不会再抢走选择。

[工作台测试](../../test/workbench.test.mjs)先在旧版复现误报空闲和补帧问题，再测首次选择。独立复核在正常更新、重连、首屏三组重复使用原时序。更新尚未停止时均已显示 1 张审批卡，最多同时 1 个自动刷新请求。手动选择、草稿、重置、断线和历史重载复测通过。人工合并审查仍需覆盖此前已批准的高风险目录差异。

## 复跑

在 Windows 测试工作树根使用 Node.js 22.20.0、npm 10.9.x、Rust 1.101.0 和上述固定版本的本机软件。先安装仓库锁定依赖、Pi SDK 和 pi-subagents。只在首次构建旧节点时使用下方基线步骤。若本机已存在同名目录，请先确认它来自同一基线。两份节点都不需要修改源码或用户配置。

```powershell
$env:TEMP = Join-Path (Get-Location) 'target/tmp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Path $env:TEMP -Force | Out-Null
$base = Join-Path (Get-Location) 'target/cache-baseline'
if (-not (Test-Path -LiteralPath $base)) {
  New-Item -ItemType Directory -Path (Join-Path $base 'src') | Out-Null
  git archive --format=tar --output=target/cache-baseline/base.tar 5c8ef7304cf6aacb737ae02721cfbe8e8b0e8efa -- Cargo.toml Cargo.lock crates apps/desktop/src-tauri
  tar.exe -xf target/cache-baseline/base.tar -C target/cache-baseline/src
}
$env:CARGO_TARGET_DIR = Join-Path $base 'out'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
cargo build --manifest-path target/cache-baseline/src/Cargo.toml --locked -p auriga-node --bin auriga-node
if ($LASTEXITCODE -ne 0) { throw 'Baseline build failed' }
Copy-Item -LiteralPath (Join-Path $base 'out/debug/auriga-node.exe') -Destination (Join-Path $base 'auriga-node.exe')

$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
npm run verify
cargo test --locked -p auriga-node kernel::store::direct::tests::boundaries
node --test test/workbench.test.mjs test/pairing-client.test.mjs
node docs/verification/probes/pi-subagents.mjs
node docs/verification/probes/pi-subagents.mjs --cache --discovery
node docs/verification/probes/pi-node-cache.mjs
node docs/verification/probes/codex-cache.mjs
node docs/verification/probes/pi-node.mjs --discovery --retry
node docs/verification/probes/pi-node.mjs --discovery --ui --wake-tree --wake-input
npm run test:integration
npm run test:renewal -- --smoke
git diff --cached --check
```

专项命令分别通过。存储 4 项、客户端与工作台 19 项已包含在全仓单元测试内。集成输出 `Passed 7 integration runs`。双端探针完成子任务挂起、主 Agent 继续回答、查看会话树、拒绝竞争写入和最后空闲的页面检查。续签短测输出 `PASS 3 ordered pulses, 1 socket, 0 renewals`，未改令牌逻辑，未重复 15 分钟长时续签，不能用短测证明跨期行为。

`npm run verify` 退出 0，八项门禁通过，Rust 66 项、Node.js 47 项测试通过。`git diff --cached --check` 无输出。

初次 Pi 计量因请求流编码处理失败，已修正并复跑。自动审批策略拒绝了清理首次运行临时目录 `target/tmp/pi-roundtrip-pulSQU` 的操作，没有提供更具体原因。该目录约 1.4 MiB，已被 Git 忽略。

## Windows CI 路径复验

[PR #11 首轮检查](https://github.com/lindongfang/Auriga/actions/runs/53180925994)中，直聊网关 4 个测试均返回 `Rejected(403)`。测试把临时路径原样写入工作区名单，运行时会检查它是否与规范化路径一致。把工作树中已存在的 `target/tmp` 目录改用大写拼法传给测试，稳定复现相同的 4 个失败。

在上述本地构建环境中运行以下命令。只改变当前 PowerShell 进程内的临时路径拼法。

```powershell
$env:TEMP = Join-Path (Get-Location) 'TARGET/TMP'
$env:TMP = $env:TEMP
cargo test --locked -p auriga-node --lib gateway::direct::tests
npm run verify
```

[测试准备步骤](../../crates/auriga-node/src/gateway/direct/tests.rs)改用[节点启动时](../../crates/auriga-node/src/bootstrap/start.rs)已有的 `workspace::register_root`。相同命令下定向测试从 0/4 变为 4/4。使用大写临时路径的 `npm run verify` 退出 0，八项门禁、66 项 Rust 测试及 47 项 Node.js 测试均通过。未改运行时授权、路径守卫、测试断言或 CI 配置。本次仅修正测试准备，未重跑前述驱动与真机试验。
