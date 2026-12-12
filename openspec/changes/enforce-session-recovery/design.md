# 会话原生恢复与错误归属

## Context

见 [提案](proposal.md)。基线 34671b4c 的 handle_subscribe 已只读，open_harness 依据原生 ID 调用端口。ACP backend 在续接方法不支持时走加载，connection 负责按协商能力拦截未声明调用。现有端口和 map_outcome 只传错误类别，无法区分恢复与配置等阶段。

## Goals / Non-Goals

让每次执行独立携带恢复结论，维持唯一根执行体和 #534 热绑定账目。不新增常驻缓存、数据库列、客户端字段、驱动选路、Fork 分支或界面逻辑。不根据会话列表推断连接是否有效。

## Decisions

### D1 串行生命周期

根 SessionActor 复用有效句柄，断流时沿用原有终结及解绑顺序，迟到清理按实例和绑定身份隔离。未建原生上下文才允许 start；已建必须按原 ID 和原驱动恢复，归属异常先拒绝。冷态 supportsNativeResume 为 false 或缺失均不能短路。订阅沿用本地游标及只读资源限制，不调用 resume_session_only。保留两种定时阈值、禁用值、独立进程订阅活动语义和共享容量 8。超限与超时均在 Actor 串行复核整树运行、队列、审批、提问和候选版本，成功安装才占热位，失败关闭候选，不影响兄弟路由。

### D2 内部恢复结果

在 HarnessPort 和 host 驱动接口保留原类别入口，通过带默认适配的详细恢复入口传递成功句柄或内部错误。默认适配保留类别且阶段证据不足。显式未实现恢复的驱动可直接声明不可恢复，不额外启动。标准 ACP 只用本连接握手（含 v2 空 session 的协商规则），按 resume 优先、仅方法不支持才尝试已声明的 load。仅两种方法均缺失或明确方法不支持才标记不可恢复。握手、路由、更新排空、配置或其他操作失败不能由通用 CapabilityUnsupported 推导该标记。保留 open_session_or_close 的取消和清理。Codex 继续原生 thread/resume，零跨驱动回退。

### D3 请求级错误与提交点

将详细错误沿 open_harness、就绪检查、冷态能力刷新、直接派发及 Actor 回执传递到命令映射。普通和外部提示都覆盖，外部仅恢复也保留阶段与原有登记回滚。兼容入口可降为原类别。禁止使用跨请求的最后错误标志，避免并发串话。只在确证不可恢复时输出 CapabilityUnsupported 和「当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。」恢复超时或断连给出本次恢复失败、可主动重试的固定提示。鉴权、条款、限额沿用 map_outcome 特定提示。其余按原类别和安全文案返回，不拼接下游文本。

直接输入在就绪后才认领临时附件、标脏和写用户轮次。失败保留原 ID 与水位，允许新命令主动重试，同键沿用幂等规则。已入队输入仍按原失败排空规则终结。已发送后断流走中断路径，不假定未发送。干净无缺口延续轮次，脏关闭保留既有换代与 StreamReset。

## Risks / Trade-offs

- [端口适配遗漏] → 从真实命令入口跨 host 验证文案，构造相同类别的非恢复失败作反例。
- [共享文件冲突] → session_hub.rs 仅调整生命周期及提示回执，保留 #535 Fork 调用的类别兼容层。公共套件沿用 #528，新增专项断言隔离。

## 出站启动参数与线缆 JSON 对照表

按 [Harness 管控原则](../../../docs/architecture/harness.md) 核验。

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 启动 | 公共替身 ACP []，Codex ["app-server","--stdio"] | 真实描述符沿用原入口，零追加参数或暗改环境 |
| 首建与浏览 | session/new 含 cwd、mcpServers，thread/start 未改项省略或 null。浏览无报文 | 仅首次新建可传显式请求 |
| 恢复 | session/resume 或 session/load 携原 sessionId、cwd，thread/resume 携原 threadId | 返回观测仅刷新展示，仅既有显式且需重施的差量可下发 |
| 续轮 | session/prompt 或 turn/start 仅本次输入及协议必要字段，未改 model 等省略或 null | 无历史、摘要或观测回环，恢复失败零发言 |
