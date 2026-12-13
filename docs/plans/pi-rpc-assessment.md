# Pi 原生 RPC 与现有 ACP 接入的收益评估

**保留 `pi` 的标准 ACP（Agent Client Protocol）接入，暂缓 [#531](https://github.com/lindongfang/Auriga/issues/531) 原生试点。** 在同一台 Windows 主机上，直连 Pi 的远程过程调用协议（RPC）把新进程到会话就绪的中位耗时缩短了 580 ms，并让扩展能收到单行和多行文本回答。

现有 ACP 适配器已能完成普通首轮、图片输入、确认、选择、取消和有历史的续聊。文本提问可以先尝试接入现有 ACP 表单通道。启动收益还取决于用户多久需要拉起一次新进程。直连则需要长期维护另一套会话恢复、能力探测和交互处理逻辑，且不能单独解决子代理审批缺失。**两路共用 Pi 目录时，ACP 能加载 RPC 创建的会话。** 试点前还需解决同一文件的归属问题。

本文记录 [#530](https://github.com/lindongfang/Auriga/issues/530) 的选型结论，基于 [#505](https://github.com/lindongfang/Auriga/issues/505) 与 Auriga `462626e2`，核对日期为 2026-12-12。此次评估不改变[现行规格](../../openspec/specs/acp-driver/spec.md)、注册表或用户配置。

## 证据与复现范围

| 对象 | 固定版本与依据 | 证据边界 |
| --- | --- | --- |
| 原生 Pi | `@earendil-works/pi-coding-agent` 1.6.0，[RPC 帧与生命周期](https://github.com/earendil-works/pi/blob/faac585884ae2c013a6b1400f3e9e77f10b34bac/packages/coding-agent/docs/rpc.md)、[命令](https://github.com/earendil-works/pi/blob/faac585884ae2c013a6b1400f3e9e77f10b34bac/packages/coding-agent/docs/rpc-commands.md)、[扩展交互](https://github.com/earendil-works/pi/blob/faac585884ae2c013a6b1400f3e9e77f10b34bac/packages/coding-agent/docs/rpc-extension-ui.md)、[会话文件](https://github.com/earendil-works/pi/blob/faac585884ae2c013a6b1400f3e9e77f10b34bac/packages/coding-agent/src/core/session-manager.ts) | 本机安装包，直启其 CLI 入口。两版适配器也使用这一份 Pi。 |
| 外置 ACP 适配器 | npm `pi-acp` [0.0.35](https://github.com/svkozak/pi-acp/tree/41fb17a54f4599a0ca4723887cce0f40aaea325a/src) 和 [0.0.36](https://github.com/svkozak/pi-acp/tree/0f7cafcf761949d6b9a5d2d8e9a4d90a279066f1/src)，均用 `@agentclientprotocol/sdk` 0.26.0。核对 0.0.36 的 [Pi 拉起与请求](https://github.com/svkozak/pi-acp/blob/0f7cafcf761949d6b9a5d2d8e9a4d90a279066f1/src/pi-rpc/process.ts)、[能力与恢复](https://github.com/svkozak/pi-acp/blob/0f7cafcf761949d6b9a5d2d8e9a4d90a279066f1/src/acp/agent.ts)、[事件及交互](https://github.com/svkozak/pi-acp/blob/0f7cafcf761949d6b9a5d2d8e9a4d90a279066f1/src/acp/session.ts) | 实测标准输入输出。客户端请求 v2，两版都协商为 v1。版本仅用于复现，不作为准入条件。 |
| 仓库历史记录 | [Windows 真实模型与子会话验收](../../openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/plan.md)、[子审批补丁状态](upstream-tracking.md) | Pi 1.6.0 + 0.0.35 有真实模型回合证据。另一个 [regadas/pi-acp 源码版本](https://github.com/regadas/pi-acp/tree/48bd03fadacb625407a48d220f6d354cefc5b134) 的 v2 子会话证据单列，不能归给上述 npm 包。 |

### 同机对照

Windows 版本号 `10.0.26300`，Node.js 22.20.0。用临时客户端分别驱动真实 Pi 和真实适配器，未经过 Auriga 宿主。每组使用新的空工作目录、隔离的用户目录和 `PI_CODING_AGENT_DIR`，关闭自动联网和版本检查，不传用户凭据。仅在回环地址提供一个支持图片和推理的模拟模型，分两段返回固定文本，不运行工具。启动时直接传参数数组，由 Windows 作业对象托管进程树。测试用的环境隔离、模拟模型与转发启动器只属于夹具。

1. **建会话计时**。逐对交替先后顺序，7 对均计入。用同一个无 Shell 的 Pi 启动器，从拉起第一进程计到取得会话 ID、一个模型和五个推理档。RPC 发 `get_state` 后并行查 `get_available_models` 和 `get_available_thinking_levels`。ACP 0.0.36 依次发 `initialize` 和 `session/new`，后者携带绝对工作目录和空 `mcpServers`。不计目录准备、发送首条提示、模型推理或关闭时间。

   | 路径 | 七次耗时，单位 ms | 中位数 |
   | --- | --- | ---: |
   | Pi RPC | 718、705、694、697、675、708、677 | 697 ms |
   | Pi ACP 0.0.36 | 1361、1261、1268、1277、1277、1293、1369 | 1277 ms |

   两组中位数相差约 45%（以 ACP 为基准）。包含适配器初始化、额外查询和进程启动等差异，无法单独归因。常驻会话后续回合不重复这一步。仅做 ACP 握手更快，但拿不到这组会话信息，不能拿来比较建会话时间。

2. **交互与首轮**。在隔离目录放置 Pi `input` 钩子。收到指定输入后依次调用 `ctx.ui.confirm`、`input`、`editor`、`select`、`confirm`，用 `notify` 回传结果是否匹配，再继续模型回合。预期回答依次为拒绝、单行文本、编辑器文本、第二项、批准。ACP 分别测试 v1 空能力，以及按 [Auriga 初始化格式](../../crates/harness-protocol/src/engines/acp/connection.rs) 请求 v2 并声明 `capabilities.elicitation.form` 与 `url`。两版在两种设置下均只有确认和选择收到答案（3/5），适配器提示不支持两种文本请求并取消。RPC 五次均相符，且都发生在 `prompt` 应答之前。三条路径的首轮都附带一张 1×1 PNG，模拟端收到图片块，客户端收到两段文本和一次正常结束。
3. **重启与取消**。首轮完成后关闭标准输入，重启后按原生文件路径切换或按 ACP ID 加载。RPC 再查状态得到原 ID。下一次只送新输入，三条路径的模拟端都收到上一轮回答及第二条用户消息。再发一轮，模拟端将第二段延迟 6 秒，在首段到达后取消。RPC 收到 `aborted` 和一次 `agent_settled`，之后才收到 `abort` 应答。两版 ACP 都返回一次 `cancelled`。最后让扩展仅发标记并返回 `{action:"handled"}`，三者均未请求模型。RPC 返回 `handled` 且无运行终态，0.0.36 返回 `end_turn`，0.0.35 收到标记但发出提示请求后 7 秒内未收到结果。不能据此认定永久挂起。
4. **首轮前退出**。另起空目录，只建会话并记下 ID，退出时尚无会话文件。RPC 重启后对原路径发 `switch_session`，返回 `cancelled:false`，再查 `get_state` 却是不同 ID、零消息。两版 ACP 均能按原 ID 完成 `session/load`，随后首轮写出的 Pi 文件头 ID 与先前 ACP ID 不同。对照组先完成首轮再退出，两版文件头 ID 都与建会话返回值相符。ACP 可以维护独立映射，此现象不证明已有历史丢失。
5. **多行回答与推理档**。在新的隔离会话里重做首轮，给 `editor` 回两行文本。RPC 扩展逐字匹配成功，两版 ACP 仍未转发。随后在 RPC 显式调用 `set_thinking_level`，状态从 `medium` 变为 `high`，模型 ID 未变。两版 ACP 发送 `session/set_mode` 指定 `high` 后，`config_option_update` 中的 `thought_level` 均为 `high`。

6. **同目录跨入口读取**。在全新隔离目录中，RPC 完成首轮并退出。同一工作目录与 Pi 目录下首次启动 0.0.36，`session/list` 返回唯一一项，裸 ID 与 RPC 相同。用它发 `session/load` 收到原回答的重放。未并发写入或调用删除。该版[适配器源码](https://github.com/svkozak/pi-acp/blob/0f7cafcf761949d6b9a5d2d8e9a4d90a279066f1/src/acp/agent.ts)的 `deleteSession` 也会按 Pi ID 查找文件。
7. **选择项语义**。在另一个新会话中将 `select` 的选项改成“允许”和“拒绝”。0.0.36 将两项均标为 `allow_once`，回送第二项的原始选项 ID 后，扩展实际收到“拒绝”。[适配器](https://github.com/svkozak/pi-acp/blob/0f7cafcf761949d6b9a5d2d8e9a4d90a279066f1/src/acp/session.ts)按英文否定词推断类别，并用对话 ID 合成 `pi-ui-…` 工具标识。选值能往返，类别和标识却不足以判定权限效果或真实工具归属。此处没有执行任何工具。

**验证边界**。本地脱敏摘要在 `testing/runs/issue-530/` 的 `times.log`、`dialogs.log`、`forms.log`、`empty.log`、`multiline.log`、`cross.log`。另运行 `cargo test --locked -p auriga-harness-protocol --test event_stream_transport --test acp_driver_integration`，现有传输 7 项、ACP 14 项通过，使用模拟对端。本次真实云模型、实际子代理、Auriga 到 Pi 的端到端联调、macOS 与 Linux 均为 `not-run`。未测内存、长期吞吐、真实工具授权效果或多轮重试性能。

## 哪些差距值得写专用驱动

这里区分三个改动层次。**配置**只选择已经会说 ACP 的程序和参数。**桥接**需要修改外部适配器或 Auriga 的通用 ACP 实现。**原生**意味着 Auriga 自己实现 Pi 协议。下表中未列入同机对照的行为来自源码和规格。

| 比较项 | 现有 `pi` 与外置 ACP 适配器 | 直连 Pi RPC | 解决途径 |
| --- | --- | --- | --- |
| 启动与进程 | [内置描述符](../../crates/harness-runtime/src/harness_adapter/descriptor.rs)默认空参数。可显式指定程序或 `AURIGA_PI_ACP_CMD` 与 `AURIGA_PI_ACP_ARGS`。仅在 PATH 找到 `pi` 不保证支持 ACP。每个活跃根会话独占进程组，适配器再拉起 Pi。 | 最小入口 `pi --mode rpc`，一个长期进程维护当前会话。少一层适配器。 | 配置可换兼容适配器。把 `--mode rpc` 填进 ACP 参数会使握手失败。去掉适配器需原生驱动。适配器内部加的 `--no-themes`、恢复用的 `--session` 不能照搬为宿主默认参数。 |
| 请求、事件与终态 | [通用引擎](../../crates/harness-protocol/src/engines/acp/connection.rs)按 JSON-RPC ID 匹配请求，通知按会话路由。样本 v1 用 `session/update` 流式输出，`session/prompt` 回包给出停止原因。v2 的输入确认和转为空闲另有时序。 | 每行一条 JSON（JSONL）。命令可带字符串 ID，`response` 回显，普通会话事件通常无命令 ID。`started` 只表示已接受，`queued` 表示入队，`handled` 表示输入已被消费。重试等可在 `agent_end` 后继续。 | 配置升级到已处理 `handled` 的适配器即可覆盖本次旧版差异。若要直接消费原始重试、压缩、队列和运行事件，需桥接扩展或原生状态机。 |
| ID 到达与恢复 | `session/new` 在首次输入前返回 ID。适配器优先用 Pi ID，取不到时可另生成，并维护路径映射。两版声明 `loadSession`，未声明 `resume`。加载期间有历史通知，结果未重发 ID。 | 启动后 `get_state` 即有 `sessionId`、`sessionFile`，不必再发 `new_session`。恢复须给 `switch_session` 传 `sessionPath`，再核对状态。 | 普通续聊走已协商的 ACP 加载即可。直连要自行安全定位文件并验证身份。两路都不能用“已分配 ID”推断空会话可恢复。 |
| 审批与提问 | `confirm`、`select` 经 `session/request_permission`。两个版本均未将 `input`、`editor` 转成表单。 | `extension_ui_request` 的四种对话按原 ID 回 `extension_ui_response`，分别携带布尔值、选值、文本或取消。`notify` 等单向通知也带 ID，无需回答。 | 仅改配置无法修复。优先在适配器试接 Auriga 已支持的 [`elicitation/create` 表单](../../openspec/specs/acp-driver/spec.md)，验证多行文本、取消和超时能否无损往返。未验证前不能宣称支持。扩展确认也不能证明所有工具都受审批控制。 |
| 用户取消 | `session/cancel` 是通知。0.0.36 在有待处理输入时还协调清队列和 `abort`。 | `abort` 停当前运行，队列仍可继续。另有 `clear_queue`、`abort_retry` 等命令。 | 普通取消已有。精细队列控制需桥接或原生，并先确定哪些排队输入属于本次取消。不能把收到取消回执当成终态。 |
| 模型与选项 | 两版在建会话后给出 `model` 和 `thought_level`，又把推理档放入 `modes`。`session/set_mode` 在这两个适配器上实际设置推理档。 | 可查询模型、当前状态及可用推理档，显式调用 `set_model`、`set_thinking_level`。两个维度分开。 | [通用后端](../../crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs)把发现的模式映射为权限模式，[会话接口](../../crates/harness-runtime/src/harness_adapter/drivers/acp/session.rs)未开放任意选项。**推理档不提供权限约束**。应先验证按类别消费 ACP 配置项，避免把推理档当成权限策略。声明式参数不能改变这个语义。 |
| 附件 | 样本声明图片，默认未声明音频或内嵌上下文。适配器会把部分资源引用拼成文本，二进制资源描述不等于内容传递。 | `prompt` 接受 `message` 与 `images[]`，没有通用文件块。 | 已验证的图片无需换轨。通用文件未证实有原生优势。沿用附件归属、类型与大小校验，缺无损表示时明确拒绝，禁止静默拼入提示。 |
| 子代理 | 历史 v2 源码组合能登记两个不同子 ID 和独立终态。异步子审批往返只在配套补丁上验证。 | 本次只验证了根会话扩展。子执行环境若无可用交互界面，根 RPC 看不到可转发的确认。 | 配置和直连都不能凭空补出子身份或审批。需扩展经父会话转交、可靠关联并验证拒绝与批准。详见[上游处理意见](upstream-tracking.md)。 |

## 若复评通过，试点如何限定

### 可复用部分与新增成本

- **传输可复用**。[EventStreamTransport](../../crates/harness-protocol/src/transport/event_stream.rs) 已能分别处理事件、关联响应和待答反向请求。专用引擎须实现 `TaggedFrameClassifier`，按记录类型、方法和方向分流，每条出站命令分配唯一字符串 ID。单向 UI 记录和带来源 ID 的输出仍是事件。保留原始扩展字段，未知交互安全拒绝，不能仅凭有无 ID 登记审批。
- **回合要专门实现**。发送前就开始消费事件和反向请求，防止等待 `prompt` 回包时卡住前置对话。按独占会话定序，区分处理完成与运行开始，主动运行结合消息停止原因与 `agent_settled` 只结算一次。处理迟到、断连、超时和已取消回答。复用[回合等待逻辑](../../crates/harness-runtime/src/harness_adapter/kernel/turn_wait.rs)，静默只提示，用户取消先发 `abort`，不能用传输关闭代替。
- **拓扑可复用**。选择 [SessionProcess](../../crates/harness-runtime/src/harness_adapter/topology/session_process.rs)，每个根会话一组受管进程。切换当前会话不提供并发隔离，无需共享守护、新拓扑或延迟绑定事件。关闭时先停输入、撤销待答交互并收尾，验证进程树回收。继续由唯一 `SessionActor` 串行裁决整棵会话树。
- **启动和恢复仍有成本**。仅启动并查询状态与模型，在隔离的 Pi 目录已出现会话目录和本地状态文件，即使没有会话 JSONL。不能直接用这组命令替代[只握手的冷探测](../architecture/backend/harness.md)。没有无副作用路径时，保留未知能力。恢复只允许从宿主可信绑定定位原生文件，校验工作区、存在性、归属和切换后 ID。缺失、冲突或被扩展取消时明确失败，禁止接收客户端任意路径、改建空会话或回灌展示快照。

### 并存与最小验收

1. 保留受保护的内置 `pi`、原配置、默认选路和历史归属。候选原生 ID `pi-rpc` 须先排查已有自定义 ACP 名称、别名和历史冲突。冲突时拒绝接管，另选 ID 或单独确认迁移。独立解析 Pi 可执行文件、配置和探测缓存，不继承 `AURIGA_PI_ACP_*`。可执行文件缺失、协议不符、鉴权或运行失败都按原轨报错，不换轨、不重发。
2. 集成 ID 和会话前缀分开处理。[注册工厂](../../crates/harness-runtime/src/harness_adapter/drivers/mod.rs)目前将 `pi-rpc:` 保留为待认领，正式接入时才能在同一变更中交给插件。按[最长前缀规则](../../crates/harness-runtime/src/harness_adapter/spi.rs)隔离跨轨请求，保留 ACP 裸 ID。原生入口不得凭同名裸 ID 打开旧会话。升级或降级遇到未知归属时保持不可操作，不能重新解释成自定义 ACP。
3. 前缀只能隔离宿主请求。即使原生插件不扫描目录，适配器仍可反向发现同一文件。试点前需证明两路在宿主内能按可信文件身份和工作区核对归属，拒绝冲突导入、恢复、双写及删除，并测试两种入口顺序。若无法核验，暂不开放共用目录的双轨试点。不能通过私改 Pi 环境或迁移旧文件来规避。
4. 依 [ADR-0029 与 ADR-0030](../architecture/decisions.md) 限定为一个协议引擎、一个宿主插件和一处注册。用 [#528](https://github.com/lindongfang/Auriga/issues/528) 验证启动、首轮结构化流、文本提问与拒绝、唯一终态、用户取消、关闭及重启后续聊。检查实际出站参数、常规输入零覆写和恢复观测值不回传。未实现的队列操作、子代理、外部浏览及高级选项明确不支持。维护成本还包括两条接入路径的版本兼容、异常时序和三平台回归。

### 复评条件与重新启动前的确认事项

- **何时重评**。用目标用户实际使用的扩展重新对照。若兼容 ACP 适配器仍无法无损完成必要的文本交互，或真实工作负载频繁新建、唤醒会话且跨平台复测仍有显著等待成本，再比较修桥接与长期维护第二个驱动的成本。若适配器已补齐关键交互且启动开销可接受，继续使用 ACP。
- **复评时需用户确认**。文本交互或启动收益是否值得维护两条接入路径，是否接受独立入口，以及首轮前未落盘的会话在卸载后应如何提示和继续。涉及旧数据迁移、权限含义或公开协议的变化另行确认。
- **何时可开工**。原生选择获确认后，仍须核对 #531 的前置事项 #507、#510、#515、#528 与本评估，补齐相应规格和验收要求。此前不创建协议引擎、插件或拓扑占位。
