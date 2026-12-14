# harness-protocol 与 harness-runtime 联合调整方案

按[后端模块重构计划](overview.md#首批交付)和 [ADR-0045](../../architecture/decisions.md#adr-0045-插件接入与模块职责)安排驱动改造。沿用[平台与生命周期](../../architecture/backend/platform.md#启动监督与实例责任)和 [ADR-0038](../../architecture/decisions.md#adr-0038-后端分层复用与扩展边界)。职责以[原生协议客户端](../../architecture/backend/overview.md#原生协议客户端的职责边界)和[驱动运行库](../../architecture/backend/overview.md#驱动运行库的职责边界)为准。行为以[驱动规格](../../../openspec/specs/acp-driver/spec.md)、[会话执行规格](../../../openspec/specs/session-execution/spec.md)和实施时适用的增量规格为准。

**目标**　让每项原生消息只由对应协议实现解释，每条连接的原生路由归属只有一个判定来源。运行库以确认后的结果执行驱动适配，平台统一保障进程与文件操作。迁移期间遵守 [Harness 管控原则](../../architecture/backend/harness.md)，保持原生输入、缓存、授权范围和持久化行为。

## 1. 涉及模块与交付范围

| 模块 | 本轮范围 | 完成判据 |
|---|---|---|
| [platform](../../../crates/platform/src) | **复核**。复用启动监督、受控目录和平台文件操作，缺失的通用原语按复现结果单独修正 | 保持同步边界和零工作区依赖，无驱动名、协议模型或会话策略 |
| [harness-protocol](../../../crates/harness-protocol/src) | **直接调整**。统一原生消息构造、解析、连接内路由、交互回写、错误分类与原文保护 | 可独立建连，工作区传递依赖仅有 `platform` |
| [harness-runtime](../../../crates/harness-runtime/src) | **直接调整**。迁移重复实现，保留驱动装配、能力管理、实例与会话绑定、事件转换、回合和临时资源管理 | 工作区依赖仅有以上两包和 `harness-api`，注册表直调和节点接入遵守同一执行契约 |
| [node](../../../crates/node/src/harness_adapter) | **联调与验证**。核对端口转换、启动装配、目录注入和测试夹具，必要时调整桥接与静态检查 | 不在桥接层补写原生解析或另存路由表，跨驱动测试覆盖两条轨道 |
| [harness-api](../../../crates/harness-api/src/lib.rs) | **兼容验证**。复用公开能力、会话、附件、错误和配置结果类型 | 独立驱动示例及旧工厂可编译，不要求第三方实现运行库内部接口 |
| [Node 会话控制](../../../crates/node/src/domain/session_hub.rs) | **消费端回归**。验证审批裁决、配置记录、会话卸载与事件定序。复核恢复时旧值是否残留，修正归 Node | 不向运行库转移用户意图、授权或会话树状态 |

本轮不新增包，不调整上行 `protocol`、客户端消息、数据库结构或前端行为。`transcript-store` 继续管理附件正本与引用，节点只传受限访问能力。若某项必须修改公开契约、产品行为或数据权威，先明确兼容路径和对应规格，再单独评审。沿用现有驱动持久化声明。共享守护的业务复用策略仍归具体拓扑。

### 模块内部调整

保留包名及依赖方向。以下路径相对 [harness-protocol/src](../../../crates/harness-protocol/src/) 和 [harness-runtime/src/harness_adapter](../../../crates/harness-runtime/src/harness_adapter/)。先迁移一条完整调用链，验证新入口后清退该链的重复实现。

| 位置 | 调整 | 保留与清退条件 |
|---|---|---|
| 协议层 `transport`、`engines/*/connection` | 在有界收帧处衔接原文与类型解析，连接内关联请求和答复 | 保留平台进程接管、取消、超时和错误分类。不得为新观察接口再开读线程或重新请求 |
| 协议层 `engines/codex_app_server/mux` | 同步产生每条通知的路由判定，交给观察器与接收者 | 保留根线程注册、失败回滚、注销及反向请求归属。两个运行库消费者切换后，移除各自的归属推断 |
| 协议层 `engines/acp/protocol`、`engines/codex_app_server/protocol` | 提供与实际写入一致的编码、长度计算和只读原生视图 | 逐类对照[迁移清单](#42-编解码迁移清单)。只有对应调用方全部切换后才删除旧解析器 |
| 运行库 [registry](../../../crates/harness-runtime/src/harness_adapter/registry.rs) 与 [spi](../../../crates/harness-runtime/src/harness_adapter/spi.rs) | 登记、别名、轨道及前缀校验保持唯一。引导调用方使用受检操作 | 保留旧工厂兼容入口。禁止通过实例句柄建立第二套能力缓存或绕开注册表选路 |
| 运行库 [factory](../../../crates/harness-runtime/src/harness_adapter/factory.rs) | `effective` 计算可用能力，`binding` 隔离观测世代，`session` 校验会话调用和回执 | 注册表直调与节点调用使用同一判据。会话能力收窄不得污染目录候选或另一绑定 |
| 运行库 [topology](../../../crates/harness-runtime/src/harness_adapter/topology/) | 分别复核 `session_process` 的独占进程回收、`shared_server` 的路由释放与守护复用 | 保留各自生命周期。只有跨两种形态且语义相同的操作才进公共逻辑 |
| 运行库 [kernel](../../../crates/harness-runtime/src/harness_adapter/kernel/) | 保留附件访问与预算、探测缓存、交互确认、等待及静默提示 | 编码器接管帧长度计算后删除重复估算。平台权限与目录校验复用既有原语 |
| 运行库 `drivers/acp` 与 `drivers/codex` | 将原生字段解析交给各自协议模块，驱动保留事件转换、能力适配和交互映射 | 不互相导入。删除重复解析前验证预览与实时结果一致，且不改变现有错误与审批语义 |

配置流从 Node 的显式意图进入运行库，经能力校验后交给驱动，只有核验后的消费结果能返回 Node。事件流从协议连接进入对应驱动，转换为 `harness-api` 事件后交由根会话执行体定序。原始协议帧不因这次迁移跨入节点存储或上行协议。

## 2. 实施顺序

按[首批交付](overview.md#首批交付)分别处理脱敏、路由和配置报告。平台资源复核与三项工作并行。每个改动先固定失败或对照样本，再提供接口、切换调用方并删除对应的旧实现。禁止同时执行两次原生操作或维护两份可写归属状态。

| 顺序 | 交付内容 | 验收重点 |
|---|---|---|
| 1　基线与脱敏 | 固定 ACP、Codex 和独立驱动样本，收紧两个包的敏感调试输出 | 对照请求次数、输入字节、路由和资源计数。样本只用合成数据 |
| 2　路由归属 | 同一变更切换 Codex 分流器与运行库消费者 | 混合合法与冲突接收者时不产生错误委派，合法首帧不丢失，其他会话继续运行 |
| 3　配置回执 | 校验部分成功的键和值，复核恢复前后配置意图 | 注册表直调、节点接入与旧驱动兼容，非法报告不引发隐式补发 |
| 4　协议编解码 | 按输入、更新与预览、审批与提问、未知通知逐项迁移 | 每项比较原生报文和统一事件，撤掉对应旧解析器后再迁下一项 |
| 5　能力与实例 | 统一能力否定与实例访问，整理展示适配 | 同一绑定上声明、协商与执行一致，旧绑定响应不影响新绑定 |
| 6　整体验收 | 清退临时桥接，核对依赖、静态护栏、跨驱动与真实进程证据 | 分别记录自动化、实机、平台覆盖和未验证项 |

## 3. 平台原语与资源归属

### 3.1 常驻进程启动监督

复用[进程级监督池](../../../crates/platform/src/process/spawner.rs)。预算与资源归属按[启动监督与实例责任](../../architecture/backend/platform.md#启动监督与实例责任)执行。多个运行库实例共享创建和回收线程，分别管理本实例的启动、交接与停机。启动许可仅限制启动阶段。

- [协议适配器](../../../crates/harness-protocol/src/transport/process_adapter.rs)负责异步等待、通知取消、映射错误和接管管道。只有尚未受理的请求才能再次提交。握手失败只关闭本次连接。
- 分别在入队前、排队中、创建后未交付时取消。已取消的排队项实际离队才归还许可。未接管进程由平台回收，已接管进程由连接负责关闭。
- 按[停机顺序](../../architecture/backend/platform.md#3-异步运行时任务所有权与确定性停机)关闭实例的启动范围，核对本实例的启动票据、受管进程组、暂存租约和未完成回收。实例退出不得停止进程级监督池。

**验收**　复用[平台监督测试](../../../crates/platform/tests/supervision.rs)。同一进程内由实例 A 提交到启动队列饱和，关闭 A 后核对 B 的现有连接仍可用，容量释放后 B 能继续启动。覆盖临时调用线程退出、单个启动阻塞、握手失败和反复创建与关闭。三平台核对线程、许可和句柄回到基线，Linux 另查创建线程寿命。

### 3.2 中立目录与附件暂存

[ACP 探针](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs)、[Codex 守护](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/daemon.rs)和[附件暂存](../../../crates/harness-runtime/src/harness_adapter/kernel/attachments.rs)使用平台的受控目录操作。平台核验物理归属、链接、权限及清理对象。运行库指定目录用途、空目录要求、预算和清理时机。

保留 `runtime/acp-probe-cwd` 和 `runtime/codex-empty-cwd` 的用途。内存模式临时目录须能确认由本次运行创建。只清理确认拥有的资源，禁止递归清空未知目录。附件暂存目录允许存在其他活跃回合的文件，不套用空目录规则。保留宿主锁保护、按回合隔离及 Codex 大图延迟清理，不改原生卸载参数。

**验收**　覆盖已有非空目录、符号链接、Windows 重解析点、权限失败、并发创建、目录被替换、只读与占用文件。失败不得启动错误目录下的进程，也不得删除已有文件或其他回合的附件。

## 4. 连接内路由与消息保真

### 4.1 Codex 原生线程归属（P0）

[分流器](../../../crates/harness-protocol/src/engines/codex_app_server/mux.rs)在锁内维护线程归属，锁外把原通知交给观察器和队列。[运行库观察器](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs)与[事件消费者](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/session.rs)再次按原始接收者列表判断，可能把已经拒绝的跨树委派当成本树事件。

**接口选择**　为共享连接新增显式选择的通知入口。每条路由在注册时选择旧接口或新接口，复用同一读线程和路由表。新入口交付一份只读结果，包含原生通知、不可跨绑定复用的路由标识及本次确认的接收者列表。非委派通知与委派被全部拒绝应可区分。不得暴露可修改路由表的句柄。

1. **协议层同步确认**　在 `route_notification` 的同一次加锁期间完成来源核验、逐个接收者判断、登记和结果构造。外层线程必须与发送者一致并指向有效绑定。逐个排除空标识、自指、回指根及已属于其他会话树的子线程。混合列表保留合法项的原顺序，同一通知内相同接收者只确认一次。
2. **区分归属与委派**　新子线程先登记再交付。已在当前绑定的合法子线程也进入本次确认列表。两次不同的委派可以指向同一子线程，按原生工具调用与子线程区分，不能按子线程全局去重。重复帧、开始和结束帧遵循同一委派的更新语义，见[会话执行规格](../../../openspec/specs/session-execution/spec.md#L39)。
3. **同步通知与异步消费**　释放路由锁后，观察器先借用本次结果建立首个审批或提问所需的等待状态。随后将同一结果送入该路由唯一的有界队列，异步消费者据此发布委派并解除等待。两端均不得从原文重新认领线程，也不通过另一个队列或裸线程标识事后配对。
4. **失败与释放**　保留根线程响应同步登记及失败回滚。队列满、注销或连接关闭时沿用对应路由的失败处理，释放等待者和未完成交互。旧绑定的迟到结果不得进入同名新路由。业务会话树与答复权限仍由 Node 裁决。

**兼容**　保留 `CodexThreadRouteConfig` 结构体字面量、[CodexNotificationObserver](../../../crates/harness-protocol/src/engines/codex_app_server/connection.rs) 的原回调签名，以及 `thread_start`、`thread_resume` 返回的 `Receiver<CodexServerNotification>`。通过独立方法和参数接入新结果。旧接口只交付原生通知。运行库的观察器与事件转换须在同一变更切换，不得双投。

| 测试输入 | 可观察结果 |
|---|---|
| 同一连接有根 A、B。A 通知包含新子线程 X 和已属于 B 的 Y，首个审批紧随 X | A 只发布 X 的委派，审批在委派可见后送达。Y 的审批、提问与诊断仍归 B。两个消费者看到的确认集合一致 |
| A 的两个不同工具调用均委派给 X，另有重复帧和嵌套委派 | 两次合法委派都保留，重复帧不新增委派。嵌套项保留直接父节点 |
| 外层来源伪造、自指、回指根、全部冲突、无路由 | 不产生错误委派，不回退到原始列表。未知反向请求仍返回 `-32601` |
| 观察器重入、慢消费者、注册失败、注销后旧队列迟到及重绑 | 无锁内回调或悬挂等待，旧结果不转投，健康路由继续收发 |

### 4.2 编解码迁移清单

| 现有实现 | 迁入 `harness-protocol` | `harness-runtime` 保留 |
|---|---|---|
| [ACP 方言适配](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/dialect.rs)、[附件内核](../../../crates/harness-runtime/src/harness_adapter/kernel/attachments.rs) | 文本、图片、资源和链接块构造，消息信封与编码长度计算共用原生编码器 | 按能力和预算选择发送形式，读取已授权附件。禁止静默注入或用隐藏文本模拟不支持的能力 |
| [ACP 会话](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/session.rs)、[预览](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/preview.rs) | 更新类型、委派来源、计划及结构化字段的解析，实时与预览共用原生视图 | 转换统一事件，控制预览条数、字节预算和截断状态 |
| [ACP 审批](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/approvals.rs)、[Codex 审批](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs) | 工具元数据、选项标识、决策结构与答复编码。提供原文和只读语义 | 生成统一交互选项，按请求保留选项与原文映射，转交答复并区分收到答复与原生提交成功 |
| [Codex 配置适配](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/config_toml.rs)、[预览](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/preview.rs) | 原生响应中沙箱字段和历史条目结构解析 | 将原生观测映射为驱动状态。厂商公开配置仅按白名单只读发现，不读取凭据、不反写、不生成覆写 |

发送前预算检查与实际写入按相同的版本、字段、转义和帧上限计算。尚未分配请求标识时可用保守上界，禁止为估算分配真实请求、触发握手或发送报文。保留 ACP 大体积更新的快速筛选、转义键和重复键处理。

### 4.3 原文与脱敏（P0 / P1）

**调试输出（第 1 步）**　从 [ACP 参数与更新](../../../crates/harness-protocol/src/engines/acp/protocol.rs)的 `SessionPromptParams`、`AcpUpdateEvent`、`AcpPermissionParams` 及[启动配置](../../../crates/harness-runtime/src/harness_adapter/mod.rs)的 `HarnessCommandSpec`、`HarnessRegistryConfig` 开始。逐个检查嵌套结构及扩展字段，用显式的安全摘要替换会暴露内容的派生 `Debug`。保留原有序列化和实际启动数据。

- 为正文、工具参数、路径、启动参数、环境值、审批原文和授权链接分别放入唯一合成标记。对单个对象、外层容器、普通与多行调试格式、错误链和诊断逐层断言标记不可见。只输出必要的类型、计数或长度，不把真实值写进测试快照或断言错误。
- 同一组输入在内存中比较脱敏前后的编码字节及受控子进程实收参数。验证环境传递规则、请求数和结构化输入均未变化。只修改展示路径，不能通过清空原值使测试通过。

**未知通知（第 4 步）**　[通知解析器](../../../crates/harness-protocol/src/engines/codex_app_server/protocol.rs)的 `Unknown` 保留方法名与线程标识。`RawEnvelope.params` 使用可选值，单靠解析后的参数无法区分字段省略与显式 `null`，也不能恢复未知顶层字段。

1. 在 [Codex 收帧入口](../../../crates/harness-protocol/src/engines/codex_app_server/connection.rs)通过现有大小和格式检查后，解析时保留对输入帧的借用。只有显式选择原文且结果为未知通知时，才在借用失效前保存一份只读 JSON 帧字节，范围为 `on_frame` 收到的内容，不含传输分隔符。禁止经 `Value` 重序列化。
2. 将该原文随当前连接的只读通知结果交付，生命周期限于本次受限消费，受原有帧上限和队列容量约束。原文不提供默认可见的调试或序列化输出。无路由时不广播，解析失败沿用协议错误，未知反向请求仍走请求处理路径。
3. 保持 `parse_line`、`CodexServerNotification::Unknown { method, thread_id }` 和旧接收接口不变。工作区外示例须能显式构造、完整解构并穷举旧枚举。新消费者对比省略参数、显式 `null`、多层扩展、转义与空白、超过 `2^53` 的整数及帧上限前后的输入。原文不得自动进入日志、工作台、事件订阅或展示库。

**展示分工**　协议层返回稳定错误分类、原因码和经校验的授权信息。上层适配脱敏诊断和展示摘要。迁移[错误文案](../../../crates/harness-protocol/src/error.rs)与[链接展示规则](../../../crates/harness-protocol/src/engines/acp/external_auth.rs)时不扩大原始链接访问范围。原生决策逐字节回写，显示标签异常不能丢项或推断允许。

## 5. 运行库执行契约

### 5.1 配置报告校验（P0）

**创建与更新分开处理**　创建沿用[初始化消费契约](../../../openspec/specs/acp-driver/spec.md#L485)。通过[注册表](../../../crates/harness-runtime/src/harness_adapter/factory.rs)直接打开独立驱动时，旧 `open` 只接受空配置，非空配置走 `open_reported`。内置驱动沿用各自的启动与恢复入口。全量生效不补发，全量延迟只处理未消费的显式项一次。空补丁成功不清除主动暂存项。非空消费结果不明时明确失败，不尝试第二次创建。

**校验位置**　运行库按本次实际交付的 `SessionOptionPatch` 核对 `model`、`permission_mode` 和每个 `session_options` 键值。若适配器有原生参数规范化规则，在交付前确定用于比对的值，不能事后放宽比较。[节点桥接](../../../crates/node/src/harness_adapter/bridge.rs)只转换结果。

- 独立工厂的创建和恢复都经过 [`accept_open`](../../../crates/harness-runtime/src/harness_adapter/factory/effective.rs)。旧工厂未提供声明（`None`）时会在构造 [`BoundSession`](../../../crates/harness-runtime/src/harness_adapter/factory/session.rs) 前返回。新旧分支成功交出的句柄都要在配置调用返回时执行同一校验。保留旧工厂的能力、结构化输入和配置恢复语义，不把未声明当作显式空声明。
- 内置 ACP 与 Codex 适配器在构造或转交部分成功结果时复用同一份无副作用的校验逻辑。

| 驱动返回 | 运行库处理 | Node 在活跃会话中的动作 |
|---|---|---|
| 成功 | 按本次实发内容确认 | 记录实际生效字段，更新相应快照和订阅 |
| 失败且 `applied_patch` 为空 | 原样返回错误 | 不从本次回执更新配置，不凭错误推断原生一定未执行 |
| 失败但报告了实发补丁的合法非空子集 | 原样保留错误类别与生效切片 | 仅同步已确认字段，先发布更新再返回原错误，见 [SESS-041](../../../testing/suites/session-execution/tests.md#sess-041-sessionactor-消费-sessionconfigapplyerrorapplied_patch-部分成功同步与-sessionssummary-广播防撕裂) |
| 报告含未发送字段、额外选项、同键异值，或合法项和异常项混合 | 建议整份报告拒收。沿用 `SessionConfigApplyError::new(DriverError::InternalUnavailable)` 返回空切片，内部仅记录脱敏的回执异常分类 | 不从该报告落库、广播或收窄能力。不自动重发。空切片仅表示没有可信的生效证据 |

最后一行是异常驱动的拟议处理规则。实施前在对应变更中确认错误映射和重试语义，补充混合报告用例。不能把异常回执归因为用户参数错误、未授权或不支持该项能力。正常的合法部分成功仍按[会话执行规格](../../../openspec/specs/session-execution/spec.md#L268)处理。

**两条消费路径**　覆盖[运行期更新](../../../crates/node/src/domain/session_hub.rs)和[建连后补发](../../../crates/node/src/domain/session_hub/binding.rs)。后者失败时沿用原有关闭流程。恢复过程中只有已确认且由原生持久化的部分才可在句柄关闭前同步。不能把随失败句柄失效的临时值写成可恢复状态。两条路径均检查实发字段与次数、快照和订阅，避免只测返回值。

#### 显式配置在卸载与恢复间的处理

先用可分别声明建会话和运行期持久化行为的测试驱动复现。现有 `record_applied_config_patch` 在要求恢复时写入保留值，后续同一维度改由原生保存时需检查旧值是否仍参与下一次恢复。若能复现，单独在 Node 修正并同时验证运行期与恢复失败路径。

1. 建会话时用户选择 A，驱动确认该值只驻留当前句柄。运行期改为 B，驱动确认 B 由原生保存。在构造下一次恢复计划前清除同一维度已过期的 A。模型、权限模式和每个选项键分别验证，未改动的字段不得一起清除。
2. 若 B 也只驻留句柄，保留 B 替换 A。若只确认了部分字段，仅处理已确认部分。未确认项不能根据观测值改写或自动重发。显式重置优先于旧保留值。
3. `resume` 或 `load` 请求本身不带历史覆写。恢复后仅按驱动契约维持已经丢失且仍有效的显式项。原生已保存的 B 不再下发，本次用户新选的 C 优先。单轮选项不继承，后续普通回合保持零覆写。

沿用 [HarnessSessionHandle](../../../crates/harness-api/src/session.rs) 现有的初始化与运行期两个恢复声明。字段级更新只处理本次确认范围，不引入新的逐字段持久化接口。若同一驱动对同一批配置采用混合持久化且现有声明无法表达，另列兼容设计，不猜测补发范围。

### 5.2 能力与实例入口（P1）

[有效能力计算](../../../crates/harness-runtime/src/harness_adapter/factory/effective.rs)和[绑定观测](../../../crates/harness-runtime/src/harness_adapter/factory/binding.rs)继续区分旧工厂、静态声明和协商结果。检查推理强度、结构化输入、附件及配置路径，使查询结果与实际执行一致。

| 结果 | 处理与验证 |
|---|---|
| 入口缺失或有明确证据表明单项能力不支持 | 只收窄对应能力和绑定，后续查询同步反映，重复请求不再唤醒。重绑或换代后旧请求不能写入新绑定 |
| 参数错误、暂时失败或组合请求无法归因 | 保留错误，不把所有相关能力一起禁用。若现有错误类型无法区分，保留不确定性并记录契约缺口 |
| 未声明新接口、声明空集、动态观测未知 | 分别沿用旧判断、拒绝未声明项、按已有操作语义协商。恢复未知时保留既有尝试路径，不引入后台探测 |

#### 独立驱动的实例访问

[后端接口](../../../crates/harness-runtime/src/harness_adapter/spi.rs)上的 `independent_driver()` 可直接返回实例，[工厂实现](../../../crates/harness-runtime/src/harness_adapter/factory.rs)会按需构造实例。直接取得实例无法保证经过运行库的能力、绑定及回执检查。

- **本轮保留签名与行为**　冻结该兼容入口，不增加生产调用。先核对仓库内调用、工作区外消费者和公开示例。外部使用情况不明时不缩小可见性，不增加会使严格编译失败的弃用警告。裸实例调用不计入受检入口验收。
- **调用方迁移**　能力查询使用现有描述与绑定快照。创建经注册表 `open_reported`，恢复及可选操作经目标绑定的后端接口，活动会话使用受检句柄。缺少受检操作时，先补该操作的窄入口和对照用例，再切换调用方。禁止在查询、诊断或插件管理时用实例构造验证能力。
- **清退条件**　新旧独立消费者并行编译，验证别名解析、拒绝时构造次数为零、单次派发、晚到结果丢弃及关闭去重。移除或改变公开入口须有单独的版本、替代调用和迁移安排。无需为本批改造删除兼容入口。

## 6. 验证与回退

### 分批验证

复用下列测试入口，按每批差异补充用例。现有用例只作为起点，新增断言随变更进入对应测试与验收记录。

| 批次 | 复用入口 | 要补的对照和清退证据 |
|---|---|---|
| 1　脱敏 | [HAPI-012](../../../testing/suites/acp-driver/tests.md#hapi-012-附件选项及脱敏)、[接口隐私测试](../../../crates/harness-api/tests/privacy.rs) | 在两个目标包各测单体与嵌套输出。断言标记不出现，受控进程实收字段与基线一致。去掉泄露原值的格式化路径 |
| 2　分流 | [分流器单测](../../../crates/harness-protocol/src/engines/codex_app_server/mux.rs#L1550)、[事件观察单测](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/session.rs#L1918)、[共享连接测试](../../../crates/harness-protocol/tests/codex_app_server_mux.rs)、[Node 联调](../../../crates/node/tests/codex_app_server_interop.rs) | 协议包验证确认的接收者集合。另在 Node 用[受控服务](../../../crates/node/tests/mock_codex_app_server.rs)让同一混合委派贯穿分流、观察、消费和审批。分别核对 A、B 两棵树的委派与审批归属、顺序和次数，检查注销后迟到消息不会串入新绑定 |
| 3　回执与恢复 | [独立工厂测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests.rs)、[节点恢复测试](../../../crates/node/src/tests.rs#L12339)、[ACP 部分成功](../../../crates/node/tests/driver_model_permission_switch.rs#L4497)、[Codex 易失配置](../../../crates/node/tests/codex_app_server_interop.rs#L6360) | 对新旧工厂分别验证合法和越界回执，另测显式空声明的能力边界。覆盖注册表直调、节点运行期更新与建连后补发。核对原生请求、快照、Watch、会话摘要和恢复时保留与清除的键 |
| 4　编解码 | [ACP 集成](../../../crates/harness-protocol/tests/acp_driver_integration.rs)、[驱动一致性](../../../crates/node/tests/driver_conformance.rs) | 同一合成报文离线对照新旧结果。生产路径只发送一次。按消息类型核对编码长度、输入字节、统一事件、交互回写及预览截断，清退对应旧实现 |
| 5　能力与实例 | [绑定与换代用例](../../../crates/harness-runtime/src/harness_adapter/factory/tests/revision.rs)、[独立驱动示例](../../../crates/harness-runtime/examples/registered.rs) | 交换驱动名称和绑定，区分不支持、未知、参数失败及过期否定。分别统计工厂构造、进程启动、握手、恢复和目标调用次数 |
| 6　整体验收 | [总计划专项验证](overview.md#专项验证)与[平台资源复核](#3-平台原语与资源归属) | 复跑受影响的两种进程模型、旧消费者和 Node 接入。核对公开签名、依赖、内存与队列上限，记录兼容保留项和未执行环境 |

### 执行入口

按[分批验证](#分批验证)选择定向检查。以下命令从仓库根目录执行，受管测试程序与测试使用同一构建目录。

- 第 1 步先跑接口隐私和既有脱敏用例。新增用例按实际名称运行，核对两个目标包的输出和受控进程实收数据，避免只验证接口包。
- 第 2 步可用 `CMUX-004` 复核现有共享连接场景。协议包的 [三个自定义测试入口](../../../crates/harness-protocol/Cargo.toml) 都设置了 `harness = false`。新增用例须登记到相应 `main` 的 `tests` 列表。首个参数按名称子串筛选，传 `--exact` 或 `--list` 会运行整组。检查实际名称和执行数量。
- 单独运行平台监督测试须显式启用 `test-support`，否则不会发现用例。

```sh
cargo test --locked -p auriga-harness-api --test privacy
cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact
cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux -- CMUX-004
cargo test --locked -p auriga-platform --features test-support --test supervision
```

跨包回归与整体验收按[变更流程](../../../openspec/config.yaml)和受影响范围选用下列命令。迁移静态检查时同步覆盖新路径，不放宽原来的禁止项。

```sh
cargo test --locked -p auriga-platform -p auriga-harness-protocol -p auriga-harness-runtime -p auriga-harness-api
cargo run --locked -p auriga-harness-api --example independent
cargo run --locked -p auriga-harness-runtime --example registered
cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2
cargo test --locked -p auriga-node --lib
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test codex_app_server_interop -- --test-threads=2
```

涉及启动、配置、生命周期和下行交互时，在对应变更里按[项目流程](../../../openspec/config.yaml)补充启动参数与线缆 JSON 对照表。对照隔离环境下的受控进程实收数据，敏感内容只在内存核对，保存脱敏计数和差异分类。

按[跨驱动一致性指南](../../../testing/guides/driver-conformance.md)核对用例实际执行及进程实收报文。另用工作区外消费者分别编译最小驱动、独立协议客户端和注册表调用。Windows、macOS、Linux 各自记录系统、提交、执行命令、退出码和脱敏证据。

| 回归场景 | 必须保持的结果 |
|---|---|
| 冷启动、只读历史、并发刷新、失败冷却 | 浏览零唤醒，ACP 探针只握手并回收，同世代合并并发且空结果不冲掉有效候选，实际会话不借用其他连接的能力 |
| 创建、两轮发送、修改单项、释放与恢复 | 只发送用户显式增量，保留正文与结构化输入，恢复认原生，禁止回灌展示历史。仅在明确不支持恢复且确认可加载时改用加载 |
| 共享守护并发、长静默、定向取消、换代 | 静默仅内存提示，审批挂起暂停计时，取消超时只隔离目标路由。无关设置不换代，旧代在途回合排空，新代不接收旧响应 |
| 真实 ACP 与 Codex | 按[实机指南](../../../testing/guides/harness-verification.md)独立验证，衔接 [HAPI-011 专项验证](overview.md#专项验证)。记录错误终态及脱敏计数，模拟通过不能代替实机或独立验收 |

**回退**　每批将接口、消费者及回归测试一起交付。发生兼容性退化时按依赖逆序撤回对应批次。路由判定与消费必须成对回退，严禁同时启用两套登记。保留已验证的脱敏和安全拒绝措施，涉及越权或泄漏风险时停止发布。回退不得切换驱动轨道、重发未知结果的请求、重建原生会话或清理用户数据。
