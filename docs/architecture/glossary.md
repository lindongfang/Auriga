# Auriga 领域术语表

这里只解释容易混淆的领域概念。具体规则见各条目链接的架构专题和[产品规格](../../openspec/specs/)。

## 驱动与原生身份

| 概念 | 区别 |
|---|---|
| Harness 与驱动 | Harness 是实际执行推理和工具调用的外部智能体程序。驱动负责用该程序支持的协议与之交互。 |
| 适配器与插件 | 宿主适配器实现控制面要求的端口，协调驱动、配置和运行资源。插件是注册具体驱动实现与能力的扩展单元。见[后端架构](backend/overview.md)与[驱动规格](../../openspec/specs/acp-driver/spec.md)。 |
| 驱动世代 | 一批运行配置、驱动资源与能力缓存的有效范围。进程的重启次数和时间线的代际都不能用来标识它。见[生命周期对照](backend/harness.md#三驱动生命周期与资源归属)。 |

**集成实例**指宿主上某个工具的一次具体接入。删除配置后复用同一个 `harnessId` 重新接入，可能对应另一个实例。重启进程本身不会改变实例身份。

**原生会话 ID 命名空间**指外部工具保证会话编号唯一且含义稳定的范围。两个独立会话库可以各有一个编号 `42`，两种接入方式也可能共享同一个会话库。

两者分别回答「是哪次接入」和「编号在哪个范围内有效」。跨版本归属见 [ADR-0031](decisions.md#adr-0031-跨版本的会话驱动归属与迁移)。

## 配置与能力

| 概念 | 区别 |
|---|---|
| 观测值（Observed） | 从驱动响应或原生事件获知的实际状态。 |
| 显式覆写（Override） | 用户主动指定、需要向原生工具表达的变更。 |
| 展示值（Display） | 为界面派生的只读结果，可能来自显式选择、观测、已标注的默认值或占位符。展示某个值不代表用户要求写入它。 |

参见[前端状态归属](frontend/state.md#harness-原生流程与缓存保护)与[驱动能力分工](backend/harness.md#驱动能力的前后端分工)。

## 会话与执行

| 概念 | 区别 |
|---|---|
| 会话（Session） | 持有身份、归属和历史的对话，可以跨多次运行和进程重启。 |
| 运行（Run）与回合（Turn） | 平台用 `runId` 跟踪一次执行。驱动提供的 `turnId` 标识原生回合，展示历史的 `turnIndex` 是轮次索引。三者不能互换。见[客户端契约](../../crates/protocol/src/lib.rs)。 |
| 根会话、子会话与子 Agent | 根会话是会话树的入口，子会话是树中有父级的对话，子 Agent 是接受委派的执行者。子 Agent 的活动可关联到子会话，不能把执行者名称当作会话 ID。见[数据归属](overview.md#3-核心领域对象与数据权威边界)。 |

## 时间线与恢复

| 术语 | 含义 |
|---|---|
| 会话串行化执行体（`SessionActor`） | [控制面](backend/overview.md#25-auriga-control-planecratescontrol-plane)中串行处理一棵主子会话树业务事件的运行时实体。 |
| 会话事件定序戳（`TimelineEventStamp`） | 标明事件所属代际、事件顺序和条目首次出现位置的标识。实时增量与[展示快照](backend/overview.md#24-auriga-transcript-storecratestranscript-store)使用同一套标识。 |
| `generation`、`eventSeq`、`anchorSeq` | 时间线代际令牌区分序列，事件序号表示同代内的更新顺序，锚点序号表示条目首次出现的位置。一次更新可有新事件序号并保持原锚点。见[时间线续接](protocol.md#cursorstream-增量定序与续接)。 |
| 卸载、原生恢复与历史回放 | 卸载释放运行资源。原生恢复让原工具重新接续上下文。历史回放还原展示内容，能看到历史不能证明可以继续执行。见[恢复流程](backend/overview.md#35-历史读取与原生恢复)。 |
| 展示快照库（`transcript.db`） | [宿主本地的历史展示数据](backend/overview.md#24-auriga-transcript-storecratestranscript-store)，用于还原界面。原生会话上下文由外部工具管理。 |

## 授权与通信

| 术语 | 含义 |
|---|---|
| `AccessScope` | 对外表达的授权范围，说明连接获准以何种权限访问宿主。 |
| `ConnectionGrant` | [信任模块](../../crates/control-plane/src/domain/trust.rs)核验身份后签发的内部连接授权，关联具体连接的授权信息与可用凭证。 |
| 能力令牌（`CapabilityToken`） | 这里是内部操作凭证的统称。源码按操作使用 `SessionWriteToken`、`LocalAdminToken` 等具体类型。权限范围枚举本身不能充当令牌。见[连接准入](backend/overview.md#31-建立连接与授权)。 |
| [通信三原语](protocol.md#3-三类响应式原语与大载荷旁路) | `Command` 发出请求并取得响应，`Watch` 订阅最新状态，`CursorStream` 按顺序接收可续接的增量。 |
| [热插拔远程协议网关](backend/overview.md#26-auriga-remote-gatewaycratesremote-gateway) | 可在宿主运行期间独立启停的远程传输入口。连接授权由控制面裁决。 |
| 待关注事项摘要（`AttentionDigest`） | 供[推送中继](protocol.md#4-零中心依赖推送接口)转发的加密提醒，表达待批或异常终态计数和投递紧急度，不含会话正文。 |

## 存储与资源

| 概念 | 区别 |
|---|---|
| 归档与彻底删除 | 归档改变会话在列表中的可见范围，仍保留历史。彻底删除移除平台记录及关联数据，外部工具侧的删除结果需另行判断。见[会话规格](../../openspec/specs/session-execution/spec.md)。 |
| 冷态折叠 | 对符合条件的历史过程条目做无损压缩，保留读取语义。它与隐藏会话、删除历史是三种独立操作。见[展示快照规格](../../openspec/specs/session-transcript/spec.md#L123)。 |
| 正式 Blob 与运行时临时附件 | Blob 是由宿主存储管理的大载荷对象。临时附件是为驱动调用准备的短期文件，清理临时文件不等于释放正式对象。见[大载荷旁路](protocol.md#大载荷旁路)与[运行时附件](backend/overview.md#运行时附件)。 |
