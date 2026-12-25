# 架构决策记录（ADR）

本文按时间记录影响系统架构的选择及其理由。现行架构见[总体系统架构](overview.md)，概念定义见[领域术语表](glossary.md)。

## 记录范围

- 模块边界、数据归属、协议语义、安全边界或里程碑顺序发生架构级变化时，先在此登记，再更新对应架构文档。沿用既有决策的实现调整无需新增 ADR。
- 每条新记录写明状态、背景、决策与影响。说明关键约束、选择依据、主要取舍以及受影响的模块。若改变已有决策，注明取代范围。
- 引用对应文档即可。当前模块职责和协议字段由架构专题维护，产品行为由 [OpenSpec 规格](../../openspec/specs/)及活动变更的增量规格维护，实施细节和验收步骤分别放在变更设计与[测试用例](../../testing/suites/)中。

## 状态与修订

- 决策状态使用「提议」「已采纳」「部分被取代」「已取代」，发生取代时注明新 ADR 与影响范围。速查表将历史记录的「已接受」「部分实现」「已实现」归为已采纳，再按后续取代关系标明仍有效的范围。
- 保留历史背景和原决策正文。局部调整时新增 ADR，在原记录顶部追加「修订」并链接新记录。完全取代时更新原记录状态并指向新记录。

## 决策速查

“已采纳”表示设计选择生效。正文中的“已实现”“部分实现”记录当时的实施情况，当前交付范围需核对实现与变更，验收结论查[用例](../../testing/suites/)及[对应证据](../../testing/evidence/)。局部修订以正文列出的适用范围为准。新增或修订决策时同步更新对应行。

| 编号 | 主题 | 决策状态 | 修订关系与适用范围 |
|---|---|---|---|
| [ADR-0001](#adr-0001-远程权限范围以信任账本为准准入统一经-trustgate) | 远程准入与信任账本 | 已采纳 | 远程权限由 TrustGate 核验 |
| [ADR-0002](#adr-0002-路线图按纵向切片推进远程接入后移) | 纵向切片与远程接入顺序 | 已采纳 | ADR-0004、ADR-0006、ADR-0017 分别调整验收、接入与装配 |
| [ADR-0003](#adr-0003-时间线代际改为宿主级不透明令牌取消预写代际租约) | 时间线代际令牌 | 已采纳 | 取消预写代际租约 |
| [ADR-0004](#adr-0004-auri-cli-只做管理与应急支持无图形界面服务器部署) | 管理与应急 CLI | 已采纳 | 修订 ADR-0002 的会话验收入口 |
| [ADR-0005](#adr-0005-本机审批来源隔离阻止受管-harness-自我授权) | 本机审批来源隔离 | 已采纳 | 防止受管程序自我授权 |
| [ADR-0006](#adr-0006-桌面工作台同时作为多节点远程客户端) | 多节点桌面客户端 | 部分被取代 | ADR-0017 取消接管锁，ADR-0018 调整命名 |
| [ADR-0007](#adr-0007-协议演进发布前自由修改发布后只做加法) | 协议演进原则 | 已采纳 | ADR-0024 复评后保留 |
| [ADR-0008](#adr-0008-命令幂等持久级别由宿主决定命令改为强类型) | 强类型命令与幂等 | 已采纳 | 持久级别由宿主决定 |
| [ADR-0009](#adr-0009-远程网络可达性由用户自备auriga-不做中继与自动发现) | 远程网络可达性 | 已采纳 | 网络由用户提供 |
| [ADR-0010](#adr-0010-桌面支持纯远程客户端模式) | 桌面纯远程模式 | 已取代 | 由 ADR-0027 取代 |
| [ADR-0011](#adr-0011-统一线上帧层与连接生命周期) | 统一帧与连接生命周期 | 部分被取代 | ADR-0017 取消接管语义，ADR-0018 统一入口命名 |
| [ADR-0012](#adr-0012-异步运行时与任务所有权) | 异步运行时与所有权 | 已采纳 | 任务树和停机 |
| [ADR-0013](#adr-0013-harness-与存储端口化控制面内部单向分层) | 控制面分层与端口 | 已采纳 | ADR-0017、ADR-0018 修订装配和内部边界 |
| [ADR-0014](#adr-0014-数据结构迁移策略) | 数据结构迁移 | 部分被取代 | ADR-0017 修订展示库重建策略 |
| [ADR-0015](#adr-0015-日志诊断与脱敏) | 日志、诊断与脱敏 | 已采纳 | 诊断目标和当前覆盖范围分开核对 |
| [ADR-0016](#adr-0016-跨机或密钥丢失后的备份恢复身份语义) | 备份恢复与节点身份 | 已采纳 | ADR-0017 修订目录，ADR-0031 补充原生归属校验 |
| [ADR-0017](#adr-0017-会话生命周期本地存储与跨端并发控制精简) | 会话、本地存储与并发 | 部分被取代 | ADR-0026、ADR-0028 修订生命周期，ADR-0031、ADR-0032 限定归属与恢复 |
| [ADR-0018](#adr-0018-工作区包命名空间控制面分层目录与客户端形态枚举对齐) | 工作区命名与目录 | 已采纳 | 统一客户端类型和控制面分层 |
| [ADR-0019](#adr-0019-桌面壳附着拓扑attachedownerpipe旁路鉴权与零运行时-mpl-20-供应链合规) | 桌面壳与工程基线 | 已采纳 | 前端工具链由 ADR-0033 取代，壳与安全约束沿用 |
| [ADR-0020](#adr-0020-三平台-p-256-密钥保管1a-es256-jws-短时断言与-2a-本地强交互配对模型) | 密钥保管与设备配对 | 已采纳 | 本机密钥、签名断言与配对模型 |
| [ADR-0021](#adr-0021-单端口-direct-tls-13-纯协议远程网关blobs-旁路鉴权与-2a-在线配对窗口) | 远程网关与在线配对 | 已采纳 | 同端口 TLS、Blob 旁路与配对窗口 |
| [ADR-0022](#adr-0022-桌面首次启动二选一引导纯远程模式多节点连接池与方案-a-网络路由探活) | 桌面首次引导与多节点 | 部分被取代 | ADR-0027 取代第 1 条，连接池、探活和客户端内核保留 |
| [ADR-0023](#adr-0023-非对称混合双轨控制面与多方言驱动底座) | 多方言驱动底座 | 部分被取代 | ADR-0026 取代熔断、并发门控和短时读池，ADR-0038 调整目标包划分，另见 ADR-0028、ADR-0029 |
| [ADR-0024](#adr-0024-milestone-5-协议演进策略复评维持-protocol_version--1-严格相等与-features-加法能力协商) | 协议版本复评 | 已采纳 | 延续 ADR-0007 的版本与能力协商策略 |
| [ADR-0025](#adr-0025-公开协议-json-schema-单一真源导出与本地确定性模拟协议探针-auri-probe-隔离决策) | 协议 Schema 与探针 | 已采纳 | 契约导出和隔离联调 |
| [ADR-0026](#adr-0026-纯粹对接原则与双生命周期-harnessdescriptor-标准接入规范) | 双生命周期驱动接入 | 已采纳 | ADR-0028、ADR-0029 细化保活与插件边界 |
| [ADR-0027](#adr-0027-桌面端移除首次启动模式引导与纯远程模式统一默认直启本机宿主) | 默认直启本机宿主 | 已采纳 | 取代 ADR-0010 和 ADR-0022 第 1 条 |
| [ADR-0028](#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点) | Harness 管控与审查 | 部分被取代 | ADR-0037 取代第 3 项中的复发计数与晋升机制，专项检查保留。ADR-0044 明确插件的缓存保护边界 |
| [ADR-0029](#adr-0029-多驱动插件化-spi-与-l2l3-方言内核拓扑分层治理) | 多驱动插件分层 | 已采纳 | 方言、内核与拓扑边界 |
| [ADR-0030](#adr-0030-驱动能力六位细化声明扩展会话单轮选项模型与存活探针下沉) | 驱动能力与扩展选项 | 已采纳 | 能力声明、单轮选项与存活探测 |
| [ADR-0031](#adr-0031-跨版本的会话驱动归属与迁移) | 跨版本会话归属 | 已采纳 | 约束 ADR-0016、ADR-0017 涉及的原生操作 |
| [ADR-0032](#adr-0032-会话卸载与原生恢复能力) | 会话卸载与原生恢复 | 已采纳 | 限定 ADR-0017 中的透明唤醒范围 |
| [ADR-0033](#adr-0033-桌面工作台重构采用-vue-3) | Vue 3 工作台重构 | 已采纳 | 唯一桌面入口，沿用 ADR-0019 的双包和双内核要求 |
| [ADR-0034](#adr-0034-vue-工作台的操作状态与后端通信边界) | Vue 操作、状态与通信 | 已采纳 | 适用于 ADR-0033 的桌面工作台 |
| [ADR-0035](#adr-0035-桌面长期界面偏好由本机-rust-宿主管理) | 本机宿主管理界面偏好 | 已被取代 | 见 ADR-0047 |
| [ADR-0036](#adr-0036-vue-工作台配套技术选型) | Vue 配套技术选型 | 已采纳 | 适用于 ADR-0033，依赖准入另行核对 |
| [ADR-0037](#adr-0037-缺陷防复发随修复落实) | 缺陷防复发 | 已采纳 | 局部修订 ADR-0028，随修复落实 |
| [ADR-0038](#adr-0038-后端分层复用与扩展边界) | 后端分层复用与扩展边界 | 已采纳 | 工作区依赖与复用边界，插件接入分工见 ADR-0045 |
| [ADR-0039](#adr-0039-可信只读扩展的接收确认与持久化去重) | 可信只读扩展的接收确认与持久化去重 | 已采纳 | 接收确认边界与框架去重 |
| [ADR-0040](#adr-0040-节点业务数据留在所属节点) | 节点业务数据留在所属节点 | 已采纳 | 限定多节点展示与本机偏好的持久化范围 |
| [ADR-0041](#adr-0041-会话历史与执行记录的粒度及生命周期) | 会话历史与执行记录的粒度及生命周期 | 已采纳 | 按稳定条目保存执行过程，回退裁剪有效历史 |
| [ADR-0042](#adr-0042-统一节点服务与入站传输) | 统一节点服务与入站传输 | 已采纳为目标 | Desktop 归前端，Client 复用，Node 收拢控制面与网关 |
| [ADR-0043](#adr-0043-控制库与展示库独立存储边界) | 控制库与展示库独立存储边界 | 已采纳 | 两个存储包保持独立，Node 负责跨资源协调 |
| [ADR-0044](#adr-0044-插件与-harness-缓存保护边界) | 插件与 Harness 缓存保护边界 | 已采纳 | 细化 ADR-0028 的缓存判定，保留原生执行与授权约束 |
| [ADR-0045](#adr-0045-插件接入与模块职责) | 插件接入与模块职责 | 已采纳 | 补充 ADR-0038，按能力选择接入方式，各模块独立管理运行资源 |
| [ADR-0046](#adr-0046-节点独立交付与桌面合并安装) | 节点独立交付与桌面合并安装 | 已采纳 | 补充 ADR-0042，服务器可单独部署节点，Windows 桌面一次安装两个程序 |
| [ADR-0047](#adr-0047-桌面界面偏好由前端本地保存) | 桌面界面偏好 | 已采纳 | 承接 Vue 源分支的 ADR-0042，取代 ADR-0035 |
| [ADR-0048](#adr-0048-vue-工作台组件与样式) | Vue 工作台组件与样式 | 已采纳 | 按 D-09 修订 ADR-0036 的配套选型 |

## ADR-0001 远程权限范围以信任账本为准，准入统一经 `TrustGate`

- **状态**：已实现（2026-12-02）
- **背景**：原远程窄端口按对端在 `Hello` 中自报的 `clientKind` 决定权限范围，且控制面没有从“认证证明”到 `ConnectionGrant` 的公开入口。
- **决策**：`control-plane::trust::TrustGate` 为唯一准入入口；本机连接比对平台读取的对端操作系统用户与节点所有者，远程连接按配对登记确定角色并核验设备签名，`clientKind` 只做交叉校验；撤销或重新配对推进认证代际，使既有授权失效。设备签名密码学实现落地前，远程准入失败关闭。
- **影响**：`remote-gateway` 的 `RemoteBackend` 只负责 `authenticate(Hello, DeviceAssertion)` 并返回不透明会话句柄；`platform` 的对端凭据核验结果以 `LocalPeerEvidence` 交给控制面。

## ADR-0002 路线图按纵向切片推进，远程接入后移

- **状态**：已采纳（2026-12-02）
- **修订**：Milestone 1 / 2 的会话验收客户端由 ADR-0004 改为协议测试客户端，纵向切片顺序不变；Milestone 4 的触发条件与范围由 ADR-0006 修订（Milestone 3 之后推进远程接入与桌面多节点，推送中继拆为 Milestone 5）；Harness 进程装配粒度与存储目录策略由 ADR-0017 进一步定案。
- **背景**：原路线图按层推进（平台与存储 → 控制面与远程网关 → 桌面），第一个端到端闭环要到第二个里程碑末尾才出现；远程网关与推送服务的外部消费方尚未启动。
- **决策**：Milestone 1 交付三平台 CLI 单会话端到端闭环；Milestone 2 完整本机控制面；Milestone 3 桌面工作台；远程接入、推送与协议探针宿主移至 Milestone 4，由外部项目启动触发。桌面拓扑（双模式或始终附着守护进程）由并行的 Tauri 原型验证后决定。
- **影响**：Milestone 1 设计必须先定案 Harness 进程与连接复用粒度、续传数据源（`SessionActor` 有界回放环优先）、`control.db` 单写线程批量提交模型与快照合并落盘窗口。

## ADR-0003 时间线代际改为宿主级不透明令牌，取消预写代际租约

- **状态**：已实现（2026-12-02）
- **背景**：原方案要求启用新 `generation` 前先写入 `control.db` 的 `max_allocated_generation`，造成 `control.db` 与 `transcript.db` 的跨库时序耦合；而代际在客户端与恢复逻辑中只做相等比较。
- **决策**：`generation` 改为与 `controlEpoch` 同构的不透明令牌（宿主启动随机标识 + 运行期全局单调计数），由宿主级分配器签发；快照存在、干净关闭且无写入缺口时沿用原代际，否则分配新代际。`control-plane` 通过 `snapshot` 端口读取恢复依据，不再依赖 `transcript`。
- **影响**：代际失去可比较大小的语义（调试时不能直接看出先后）；宿主启动标识必须取自操作系统随机源（Milestone 1 由 `platform` 提供）；线上 `generation` 为字符串，TypeScript 类型为 `TimelineGenerationToken`。

## ADR-0004 `auri` CLI 只做管理与应急，支持无图形界面服务器部署

- **状态**：部分实现（2026-12-02）
- **背景**：原设计把 `auri` CLI 同时当作会话客户端：Milestone 1 以“CLI 单会话闭环”验收，Milestone 2 / 3 以 CLI 完成子会话审批和控制权顶号接管。本机 Owner 通道只按操作系统用户授予完整权限，而受管 Harness 与用户属于同一操作系统用户，可以经该通道（或直接执行 `auri`）批准自己的权限请求。同时，产品需要支持没有图形界面的服务器部署。
- **决策**：
  1. 支持无图形界面服务器部署：宿主以 `auri daemon` 无头运行，会话交互由已配对的远程客户端完成（Milestone 4）。
  2. `auri` CLI 只承担管理与应急职责：宿主启停与状态（`daemon start | stop | status`）、设备配对审批、列表与应急撤销（`device`）、远程网关开关（`remote`）、备份与恢复（`backup`）、环境诊断（`doctor`）。CLI 不提供会话创建、提示输入、流式查看、权限审批与控制权接管。
  3. 本机权限范围拆为两档：`LocalOwner`（完整本机权限，仅授予桌面工作台）与 `LocalAdmin`（管理与应急权限，授予 CLI 等其他本机客户端，不含会话读写、权限审批与控制权接管）。进程内通道授予 `LocalOwner`；经本机 Owner 通道获得 `LocalOwner` 必须通过对端程序核验（机制由 ADR-0005 定案），定案前该通道一律只授予 `LocalAdmin`。
  4. Milestone 1 / 2 的会话验收改用**协议测试客户端**：在测试进程内装配宿主，经进程内双工通道接入（与本机 Owner 通道共用帧编解码）；它只是测试支撑代码，不新增工作区成员，不随发行版分发。本机 Owner 通道本身以 `LocalAdmin` 管理命令验收。
  5. 修订 ADR-0002：纵向切片顺序不变，Milestone 1 / 2 的验收客户端由 CLI 改为协议测试客户端。
- **影响**：
  - `AccessScope::LocalAdmin`、`LocalAdminToken` 与 `TrustGate::admit_local` 双档准入已在 Stage 0 骨架落地；真实本机通道对端凭据采集随 Milestone 1 `auriga-platform` 接入。
  - 路线图中“CLI 会话 / CLI 审批 / 桌面与 CLI 顶号接管”判据改为协议测试客户端。
  - Milestone 4 之前，无头服务器上没有会话客户端，只能管理宿主。
  - 未决：桌面工作台是否需要作为远程客户端连接无头服务器（目前远程接入只面向外部原生客户端），在 Milestone 4 设计前确认。（已由 ADR-0006 确认：需要。）

## ADR-0005 本机审批来源隔离，阻止受管 Harness 自我授权

- **状态**：已采纳（2026-12-02）
- **背景**：受管 Harness 与用户属于同一操作系统用户，能执行命令、读写用户文件。同用户进程在操作系统层面不是硬隔离边界，但 Auriga 的任何正规入口都不能让 Harness 给自己放行；绕行的成本要足够高，并留下可追查的记录。ADR-0004 已移除 CLI 的审批命令；ADR-0006 让桌面持有远程设备私钥，又带来私钥被窃取的风险。
- **决策**（纵深防御，单独任何一项都不是充分条件）：
  1. **拒绝受管进程树**：本机 Owner 通道查询对端进程标识（Windows `GetNamedPipeClientProcessId`、Linux `SO_PEERCRED`、macOS `LOCAL_PEERPID`），对端属于受管 Harness 进程树（Windows 以 `IsProcessInJob` 对照受管作业对象，Unix 核对受管进程组）时拒绝连接。基于 pid 的判定存在竞态，只作为其中一道防线。
  2. **桌面程序核验**：经本机 Owner 通道授予 `LocalOwner` 前，核验对端程序就是本节点安装的桌面工作台（Windows 进程映像路径、macOS 代码签名、Linux `/proc/<pid>/exe`）；核验失败最多授予 `LocalAdmin`。
  3. **CLI 高风险命令真人确认**：设备配对审批、开启远程网关、恢复备份要求交互式终端确认，并回显设备指纹；非交互环境直接拒绝。
  4. **设备私钥不可导出**：节点身份密钥与桌面设备私钥优先存入系统安全硬件（如 Windows TPM、macOS Secure Enclave），程序只能请求签名、无法读出私钥；没有安全硬件时降级，并在界面上明确标记。
  5. **清除通道线索**：拉起 Harness 时清除指向本机 Owner 通道的环境变量。
  6. **数据库防篡改**：宿主运行期间以独占方式打开 `control.db`；信任账本记录以节点密钥签名，启动时校验，签名无效的记录作废并提醒用户。Unix 上的文件锁只是建议性的，独占打开只能挡住常规写入，账本签名才是主要防护。
  7. **审批来源审计**：每次审批裁决都在最小审计中记录来源（连接通道、本机对端程序或远程设备标识），不记录正文。
- **不在当前范围**：让 Harness 运行在沙箱或独立系统用户下的“加固模式”（如 Windows AppContainer、macOS 沙箱、Linux bubblewrap）会影响 Harness 读写项目文件，记为后续可选项，不排入当前里程碑。
- **影响**：
  - 实施节奏：第 1、5 项与第 6 项的独占打开随 Milestone 1 落地（`platform` 提供对端进程标识与受管进程树查询）；第 7 项与第 3 项中的恢复备份确认随 Milestone 2；第 2 项随 Milestone 3；第 3 项其余部分、第 4 项与第 6 项的账本签名随 Milestone 4。
  - Milestone 3 之前，本机 Owner 通道只授予 `LocalAdmin`。
  - 桌面拓扑选型需评估附着模式下第 2 项的可行性，不可行时倾向进程内宿主模式。
  - 威胁模型文档见 [安全与威胁模型](security.md)，覆盖本记录列出的攻击路径与已知局限。
  - 已知局限：本方案防范的是顺手越权和提示词注入诱导的越权，不能抵御专门针对 Auriga 的同用户恶意程序；Linux 无安全硬件或使用 `0600` 密钥文件降级时，第 4、6 项的保护随之减弱。

## ADR-0006 桌面工作台同时作为多节点远程客户端

- **状态**：已采纳（2026-12-02）
- **修订**：其中关于单会话控制权接管与 `controlEpoch` 的表述由 ADR-0017 修订（取消 `controlEpoch` 显式顶号锁，远程端保持零本地会话数据库）；关于 `ClientKind` 远程握手机制的遗留命名由 ADR-0018 提前收敛；局部权限放宽修订（2026-12-05，见 `transcript-tiered-compaction-and-storage-ops`）：在保持“远程节点禁止执行网关、配对、设备、备份、停机等本机专属运维”总原则不变的前提下，允许持有 `RemoteClient` 授权的客户端（含桌面多节点模式与外部合规客户端）查询目标节点**本地绝对路径脱敏后**的存储拆解账单（`storage_stats`）并触发无损 L1 冷态瘦身（`storage_compact_cold`）。
- **背景**：ADR-0004 支持无图形界面服务器部署后，无头服务器在远程接入落地前没有会话界面；而原远程接入只面向外部原生客户端。需要桌面工作台既能管理本机节点，又能远程连接其他节点（无头服务器，或开启远程访问的其他电脑），并与外部移动端同时接入同一节点。
- **决策**：
  1. 桌面工作台同时承担两种角色：本机节点的宿主或附着客户端（`LocalOwner`，机制不变），以及远程节点的协同客户端。
  2. 远程连接与外部移动端使用同一套公开协议和同一配对流程：每个桌面安装实例拥有独立设备密钥，在目标节点登记为 `Client` 类型设备，获得 `RemoteClient` 范围，只做会话交互、审批与控制权接管（以及局部放宽后对本地绝对路径脱敏存储账单的查询 `storage_stats` 与无损 L1 冷态瘦身 `storage_compact_cold`）；目标节点的网关、配对、设备、备份、停机等本机专属运维操作仍严格禁止远程执行，只能在该节点本机完成（无头服务器用 CLI）。
  3. 远程连接在 Tauri 的 Rust 侧建立（TLS 公钥指纹固定、设备签名、断线重连），经进程内通道按 `nodeId` 多路转给界面；WebView 不直接发起网络连接，严格 CSP 不放开外部 `connect-src`。远程节点的 `Blob` 由 Rust 侧经 `/blobs` 拉取，再通过 `auriga-blob` 协议提供给界面。
  4. 一个桌面工作台可以同时连接多个节点，在同一界面内汇总展示各节点会话；各节点连接相互隔离，单个节点断线或降级不影响其他节点。
  5. 移动端仍是外部独立项目，与桌面工作台平等接入同一节点。
  6. 修订 ADR-0002：Milestone 4（远程接入与桌面多节点）在 Milestone 3 之后推进，不再等待外部项目启动；推送中继、对外 JSON Schema 与协议探针宿主拆为 Milestone 5，仍在外部项目启动时触发。
- **影响**：
  - 桌面工作台成为仓库内第一个远程协议消费方，远程协议必须覆盖桌面所需的完整会话能力（历史分页、子 Agent 展开、审批、控制权接管）及经局部放宽授权的脱敏存储账单与无损 L1 冷态瘦身。
  - 前端状态按 `(nodeId, sessionId)` 命名空间组织，会话标识、时间线游标与 `controlEpoch` 不跨节点比较；界面按 `Welcome.grantedScope` 决定可用功能，远程节点不显示本机专属管理入口（网关、配对、设备、备份、停机），仅在 `RemoteClient` 权限下允许挂载权限裁剪的脱敏存储账单与冷态瘦身界面（`RemoteNotifier` 仍严格禁止）。
  - 远程客户端传输放在 `host` 中，不新增工作区成员；与 `remote-gateway` 的共享代码增多后再评估拆分。
  - 桌面远程连接目前只能以 `ClientKind::ExternalClient` 形态握手（`DesktopWorkbench` 被限定为本机专属形态），命名在 Milestone 4 收敛。
  - 桌面设备私钥应尽量不可导出（如 Windows CNG / TPM、macOS Keychain 访问控制）。否则本机同用户进程（包括受管 Harness）可能窃取私钥，冒充桌面到远程节点上审批；该风险并入 ADR-0005 的威胁模型。

## ADR-0007 协议演进：发布前自由修改，发布后只做加法

- **状态**：已采纳（2026-12-02；2026-12-05 已按 Milestone 5 复评约定由 ADR-0024 确认继续有效）
- **背景**：首帧 `Hello` 要求协议主版本严格相等。ADR-0006 之后，桌面会连接各自升级的远程节点；外部移动端受应用商店审核影响，发版也会滞后。曾评估“握手声明版本区间、取最高共同版本”，但这要求宿主同时实现多个主版本，维护成本高。协议在 Milestone 1 到 5 期间仍会持续增加能力，无法一次定稿后不再变化。
- **决策**：
  1. 第一个正式版本发布前，协议可以自由修改，`PROTOCOL_VERSION` 保持 1，不承担兼容义务。
  2. 发布后只做加法：新增字段必须可选且有默认值；不删除、不改名、不改类型、不改含义；新消息类型与新能力经 `Hello.features` / `Welcome.acceptedFeatures` 协商，对方未声明支持就不发送。
  3. 接收方忽略不认识的字段；线上枚举为不认识的值提供兜底分支，不得因此整帧解析失败。兜底语义按枚举逐个定义，安全相关的枚举一律失败关闭（如未知权限范围按最小权限处理、未知客户端形态拒绝准入）。
  4. 主版本保持严格相等；确需破坏兼容时提升主版本，旧端收到明确的 `ProtocolIncompatible`。
  5. CI 维护各版本典型线上消息样本，每次修改协议都校验新代码仍能解析旧消息。
  6. 暂不实现版本区间协商，Milestone 5 接入外部移动端时重新评估。
- **影响**：
  - 第 3、5 项必须在第一个正式版本发布前落地，随 Milestone 1 的统一帧层一并实现。当前 `contract` 已忽略未知字段，但枚举尚无兜底分支。
  - 桌面与无头服务器之间若发生破坏兼容的升级，需要两端同时升级。

## ADR-0008 命令幂等持久级别由宿主决定，命令改为强类型

- **状态**：部分实现（2026-12-02）
- **背景**：原 `CommandEnvelope` 含客户端填写的 `durability` 字段。客户端可以把有外部副作用的命令降级为“重启即遗忘”的内存去重，宿主重启后若客户端重发，可能重复派发给 Harness。`action` 是字符串，TypeScript 的 `sendCommand<TReq, TRes>` 由调用方自选泛型，契约生成带来的类型保证因此落空。
- **决策**：
  1. 删除线上 `durability` 字段；`CommandDurability` 移入 `control-plane::ops` 作为宿主内部类型，由宿主按指令类型静态确定。
  2. 指令改为强类型：Rust 以带标签的枚举定义全部指令（`action` 为判别字段），每个变体在宿主侧静态绑定持久级别与响应类型；经 `ts-rs` 生成 TypeScript 指令映射，`sendCommand` 由指令名推导请求与响应类型。
- **影响**：
  - 第 1 项已落地：`contract` 与生成的 TypeScript 契约已删除该字段。
  - 第 2 项随 Milestone 1 首批会话与宿主管控指令落地；在此之前 `action` 仍是字符串占位。

## ADR-0009 远程网络可达性由用户自备，Auriga 不做中继与自动发现

- **状态**：已采纳（2026-12-02）
- **背景**：无头服务器常位于路由器或防火墙之后；ADR-0006 之后，桌面需要访问远程节点。总体原则要求宿主不主动外连中心服务器。
- **决策**：Auriga 不提供中继服务、内网穿透或自动发现。远程节点的网络可达性由用户自备（局域网、VPN、Tailscale 等网络隧道或端口转发）。网络路径不替代应用层身份认证：无论经由哪种网络，连接都必须通过 SPKI 指纹固定与设备签名准入。配对码携带用户配置的访问地址（或由用户从宿主列出的本机网卡地址中选择）与 SPKI 指纹。
- **影响**：远程网关的监听地址与端口需可配置；文档与配对界面需说明网络可达性前提；连接失败时界面区分“网络不可达”与“认证失败”。

## ADR-0010 桌面支持纯远程客户端模式

- **状态**：已被 [ADR-0027](#adr-0027-桌面端移除首次启动模式引导与纯远程模式统一默认直启本机宿主) 取代（2026-12-08）
- **背景**：ADR-0006 之后，只用来连接远程节点的电脑（如用笔记本连无头服务器）按原拓扑仍会启动本机节点：抢占数据目录锁、创建数据库、驻留托盘并暴露本机 Owner 通道。
- **决策**：桌面工作台支持纯远程客户端模式：不抢占数据目录锁，不创建 `control.db` / `transcript.db`，不暴露本机 Owner 通道，也不拉起 Harness，只经 Rust 侧远程客户端传输连接已配对节点。用户可以随时在界面中开启本机节点，切换为本机宿主模式。
- **影响**：
  - 桌面启动流程新增分支：读取桌面偏好，纯远程模式跳过 `host.lock` 抢锁。
  - 桌面设备密钥、远程节点列表等客户端配置独立于 `control.db` 存放（客户端配置文件加系统密钥环），使纯远程模式不依赖本机节点。
  - 随 Milestone 4 落地（依赖远程客户端传输）；首次启动的默认模式在 Milestone 3 / 4 设计中确定。

## ADR-0011 统一线上帧层与连接生命周期

- **状态**：部分实现（2026-12-02）
- **修订**：第 6 项关于 `ControlEpochMismatch` 与控制权接管 `Watch` 的决策由 ADR-0017 取消；第 5 项中控制面协议入口子模块名称由 ADR-0018 对齐为 `ingress`。
- **背景**：`contract` 目前只有 `HelloFrame`、`CommandEnvelope`、`WatchFrame`、`CursorStreamFrame` 这些零件：没有顶层判别联合，单条连接无法区分帧类型；没有与 `requestId` 关联的响应和错误帧；没有订阅标识与退订；Rust 侧已有的换代重置信号（`CoalesceOutcome::GenerationReset`）在线上没有对应帧；`WelcomeFrame` 缺少宿主权威 `nodeId`；也缺少断开原因、上行防撑爆上限与休眠唤醒后的死连接探测。设备撤销只在下一次请求时复核，长订阅会继续收到推送。三种传输与桌面多节点（ADR-0006）都依赖这一层。
- **决策**：
  1. `contract` 定义以 `type` 判别的 `ClientFrame` 与 `ServerFrame`。三种传输只负责搬运，不感知业务。命令按请求标识关联，多个订阅通过订阅标识复用连接。
     - **后续演进**。早期草案将续接游标放在订阅帧外层。落地时仅增量流目标携带游标，握手、命令结果和滞后通知采用独立载荷。[单订阅拒绝的审查记录](../../openspec/changes/archive/2026-12-02-m1-headless-session-loop/plan.md#L77)说明了增加 `SubscriptionRejected` 的原因。拒绝某次订阅不应中断已有订阅。现行帧与恢复语义见[客户端协议](protocol.md#2-统一帧层)。
  2. `Welcome` 必须返回由节点身份公钥确定性派生的宿主权威 `nodeId`，供桌面多节点跨网络地址识别同一宿主、拦截本机自连回环，并与推送 HPKE AAD 中的 `nodeId` 统一真源。
  3. 订阅标识由客户端在连接内生成，宿主按连接隔离；一条连接可以复用多个订阅。
  4. 断开原因是闭合枚举（如设备撤销、重新配对使授权失效、宿主停机、协议不兼容、未授权），并按 ADR-0007 为未知值提供兜底。
  5. 撤销主动断开：`control-plane::gateway` 维护以设备标识为键的连接注册表；`TrustGate` 撤销设备或重新配对时发布认证代际变更，持有旧授权的连接发送 `Goodbye` 后关闭。每个请求前的 `is_grant_current` 复核保留为第二道防线。
  6. 控制权被接管时不断开连接，只更新会话控制状态的 `Watch`，旧持有者的写指令返回 `ControlEpochMismatch`。
  7. 帧采用 JSON 文本编码：进程内通道与本机 Owner 通道使用长度前缀分帧，WSS 使用消息边界；三者共用一套编解码。上行强制执行防撑爆硬边界：控制通道单帧最大字节硬上限（`256 KiB`，大体积附件一律改走 `Blob` 上行旁路）、未完成握手超时（`5s`）以及单连接最大并发订阅与在途命令数上限。
  8. 远程连接启用心跳保活；桌面客户端监听操作系统休眠唤醒与网络切换事件，唤醒后立即探测并在半开死连接时重连。
- **影响**：
  - `WelcomeFrame.nodeId` 与 `MAX_CONTROL_FRAME_BYTES` 已在 `contract` 骨架先行补齐；完整帧联合与 ADR-0007 的未知值兜底、旧消息样本测试在 Milestone 1 落地。
  - 连接注册表在 Milestone 2 用于本机多客户端，在 Milestone 4 接入设备撤销。
  - 远程首帧的认证细节（挑战-响应或 TLS 通道绑定）在 Milestone 4 设计中定案，可能调整 `Hello` 的远程字段。

## ADR-0012 异步运行时与任务所有权

- **状态**：已采纳（2026-12-02）
- **背景**：工作区尚未选定异步运行时；总体架构写明了停机顺序，但没有规定靠什么机制保证。整棵主子会话树共用一个 `SessionActor`，需要同时避免阻塞运行时线程与引入复杂的异步状态机重入竞态。
- **决策**：
  1. 采用 `tokio` 多线程运行时（Tauri v2 本身基于 `tokio`），桌面与无头宿主共用。
  2. 两个 SQLite 库各由一个专用系统线程独占写入，经有界通道接收请求；异步任务中不直接执行阻塞 I/O。
  3. 长生命周期任务组成一棵所有权树：每个任务有唯一父级，父级持有子级的取消令牌与 `JoinSet`。宿主根任务下分为连接受理、会话监督（`SessionActor` → Harness 连接）与存储写线程三支。停机按总体架构规定的顺序逐层取消并等待退出，超时后记录未退出任务并强制回收受管进程组。
  4. `SessionActor` 一次完整处理完一条消息再取下一条：高频模型流式输出只经内存广播与 `transcript.db` 后台缓冲，不触碰 `control.db`；仅低频人工控制指令（审批裁决、提示词入队等）需写入 `control.db`，此时 `SessionActor` 直接在异步任务中经 `oneshot` 等待专用写线程返回提交确认（本地 WAL 约 `1ms`，附超时兜底防磁盘故障卡死），确认落盘并通知 Harness 后再处理下一条消息，从根源消除等待落盘窗口内的顶号、取消与重复提交重入竞态。
  5. Actor 邮箱与连接发送缓冲一律有界；慢连接按 `StreamLagged` 降级，不反压 `SessionActor`。
  6. 不跨 `await` 持有 `std::sync` 锁；`TrustGate` 这类短临界区可以继续使用标准库锁。
- **影响**：Milestone 1 引入 `tokio` 与 `tokio-util`（取消令牌），按依赖准入规则登记。

## ADR-0013 Harness 与存储端口化，控制面内部单向分层

- **状态**：部分实现（2026-12-02）
- **修订**：默认进程装配粒度与自动派发扩展边界由 ADR-0017 定案（保持连接 Actor 与 `SessionActor` 分离，默认按 1 主会话 : 1 受管进程组装配）；控制面内部物理目录分层、`ingress` 命名及 `ConnectionGrant` 归属由 ADR-0018 对齐。
- **背景**：`control-plane` 原先直接依赖 `harness-driver`，而 `transcript` 是经端口注入的，两边做法不一致；没有可替换的假 Harness，就无法确定性地测试“连发子会话审批不丢单”“异常中断不重发”这类时序不变量。`control-plane` 同时承载准入、会话、运维、协议入口与 `control.db`，职责持续增长。
- **决策**：
  1. `control-plane` 定义 `HarnessPort`（启动连接、创建 / 恢复会话、提示、取消、事件流、权限请求与应答），由 `host` 以 `harness-driver` 适配注入；`control-plane` 移除对 `harness-driver` 的依赖，测试使用确定性的假 Harness。
  2. 进程连接与会话分为两类 Actor：Harness 连接 Actor 拥有受管进程组与 ACP JSON-RPC 多路复用，可承载一个或多个会话；`SessionActor` 只负责定序、控制权、队列与审批。“进程与连接复用粒度”（Milestone 1 定案）只影响装配方式。
  3. `control.db` 经 `ControlStore` 端口访问（单写线程加类型化事务），领域代码不直接写 SQL；单元测试使用内存实现。
  4. `control-plane` 内部单向分层：协议入口（`gateway`）→ 应用服务（用例编排）→ 领域（`trust` / `session_hub` / `ops`）→ 端口（`ControlStore` / `SnapshotRecoverySource` / `HarnessPort`），下层不得引用上层；随 Milestone 1 模块落地建立源码静态门禁。
  5. `IndexedStreamCoalescer`、`SessionEventSequencer` 等纯算法组件保持零 I/O，以属性测试守护关键不变量（如 `eventSeq` 严格递增、`Replace` 之后的合并帧保持 `Replace`）。
- **影响**：依赖方向门禁已收紧为 `auriga-control-plane` 只依赖 `auriga-contract`，`HarnessPort`、`ControlStore` 与内部单向导入静态门禁均已在骨架就位。

## ADR-0014 数据结构迁移策略

- **状态**：已采纳（2026-12-02）
- **修订**：第 3 项关于 `transcript.db` 升级直接重建的规则由 ADR-0017 修订（迁入本地应用数据目录后，正式版发布后的常规版本升级执行只前进结构迁移，仅在文件损坏无法恢复时按新代际重建）。
- **背景**：用户升级 Auriga 后，`control.db`、`transcript.db` 与配置文件的结构可能变化；总体架构中还没有升级与回退规则。
- **决策**：
  1. 第一个正式版本发布前，数据结构可以直接修改，开发数据允许重置；发布后必须提供迁移。
  2. `control.db`：内置只前进的版本化迁移（以 `PRAGMA user_version` 记录版本）。启动时先用 SQLite 在线备份接口生成迁移前备份，再在单个事务内执行迁移；迁移失败则回滚并保留备份，拒绝启动。数据库版本高于程序支持的版本（即降级运行）时拒绝启动，不触碰数据。
  3. `transcript.db` 是可重建缓存：结构不兼容时直接重建，所有会话按既有恢复规则分配新代际。
  4. `auriga.toml` 与桌面客户端配置携带 `schema_version`，未知配置项保留并给出警告，不静默丢弃。
  5. 发布后，CI 以各历史版本的数据库样本验证迁移。
- **影响**：细则见 [运行与质量基线](operations.md)；`control.db` 写入模型（Milestone 1）需预留迁移入口。

## ADR-0015 日志、诊断与脱敏

- **状态**：已采纳（2026-12-02）
- **背景**：AGENTS.md 要求密钥、凭据与敏感正文不得进入日志、错误、通知摘要或测试快照，但目前没有日志设计；`auri doctor` 也需要可依赖的诊断数据。
- **决策**：
  1. 使用 `tracing` 输出结构化日志，按平台写入标准日志目录并按大小与天数轮转；无头模式同时输出到标准错误。
  2. 敏感值用专用包装类型承载（`Debug` / `Display` 一律输出占位符），覆盖私钥、设备签名断言、能力令牌与配对码；提示词、工具参数与输出、文件路径默认不进入任何级别的日志，调试级正文日志需要用户显式开启并在界面上持续提示。
  3. 日志只用于运维排障，不是事实权威；审批、配对等关键动作以 `control.db` 最小审计为准。
  4. `auri doctor` 的设计目标包括汇总版本、平台、目录、锁状态、密钥环可用性与降级标记，并支持导出不含正文的诊断包。当前覆盖范围与未落地项见[诊断](operations.md#23-诊断)。
  5. 测试快照与诊断包纳入脱敏断言：已知敏感样本出现即测试失败。
- **影响**：细则见 [运行与质量基线](operations.md)；Milestone 1 引入 `tracing` 系列依赖并登记。

## ADR-0016 跨机或密钥丢失后的备份恢复身份语义

- **状态**：已采纳（2026-12-02）
- **修订**：第 3 项中 `transcript.db` 的存放目录描述由 ADR-0017 修订（统一置于宿主本地应用数据目录，备份包仍默认排除 `transcript.db` 以控制体积）。
- **修订** 第 3 项涉及恢复备份后向驱动请求重放时，须先按 [ADR-0031](#adr-0031-跨版本的会话驱动归属与迁移) 核验会话归属。保留节点身份不能替代这项检查。
- **背景**：ADR-0005 规定节点身份密钥优先存入系统安全硬件（TPM / Secure Enclave）且不可导出，同时规定 `control.db` 中的信任账本记录由该密钥签名、验签失败即作废；而系统提供 `auri backup` 对 `control.db` 执行备份与恢复。当用户重装系统或迁移到新机器恢复备份时，原安全硬件中的节点私钥无法随备份迁出，若不明确恢复语义，备份恢复与账本验签就会互相冲突。
- **决策**：
  1. **同机且原节点私钥仍在安全硬件中**：`auri backup` 恢复 `control.db` 后原信任账本签名依然有效，既有远程配对设备继续保留。
  2. **跨机恢复或原安全硬件私钥已丢失**：恢复流程正常还原工作区注册、配置、最小审计与原生会话映射，同时**重新生成全新的节点身份密钥（产生新的 `nodeId` 与 TLS SPKI 指纹），清空因缺少旧密钥而无法验签的原远程配对设备与推送目标记录**，并在恢复完成输出与桌面状态中明确提示所有远程设备需重新配对。
  3. `transcript.db` 作为缓存不纳入备份包；恢复后首次打开支持标准重放的会话按需后台重放重建，不支持标准重放的 Harness 会话如实标记展示快照已随迁移清空。
- **影响**：Milestone 2 实现 `auri backup` 隔离恢复时按本语义处理节点身份与配对表，Milestone 4 接入硬件密钥与账本签名时无缝衔接。

## ADR-0017 会话生命周期、本地存储与跨端并发控制精简

- **状态**：部分实现（2026-12-02）
- **修订** 第 2、3、5 项的原生删除、唤醒和外部会话接管须遵守 [ADR-0031](#adr-0031-跨版本的会话驱动归属与迁移) 的归属校验。无法确认归属时仍可查看和删除本地历史。
- **修订**：会话卸载后能否继续对话及恢复失败时的处理见 [ADR-0032](#adr-0032-会话卸载与原生恢复能力)，保留现有回收策略。
- **修订**：其中人工交互会话默认空闲卸载阈值与 `1:1` 进程装配约定（新增共享多路复用守护模型 `NativeLifecycle::SharedServer`）先由 [ADR-0026](#adr-0026-纯粹对接原则与双生命周期-harnessdescriptor-标准接入规范) 演进为双生命周期模型；后续已由 [ADR-0028](#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点) 演进为分级温和保活：`SessionProcess` 默认 `1800s`（30 分钟），`SharedServer` 默认 `7200s`（2 小时）并维持最近活跃 `LRU(8)` 常驻保热。
- **背景**：对照同类 Agent 控制面实践（T3 Code、Paseo）与个人单节点定位审视既有设计，发现多处源自 `v2` 的冗余复杂度与潜在踩坑点：
  1. 将 `transcript.db` 置于系统临时缓存目录并执行 30 天 / 10 GiB 自动淘汰，会导致不支持标准重放的 Harness 历史对话永久丢失，也会破坏支持重放会话的首屏秒开；而经内存窗口合并落盘后，结构化文本历史实际体积很小。
  2. 预设 50 个活跃主会话名额配额表、容量水位推送与容量管理向导，将简单的“空闲进程休眠”过度复杂化；同时过短的空闲回收会打断有状态 MCP 连接，而缺乏分级回收又会在未来自动派发短任务时堆积闲置进程。
  3. 个人单用户跨端接力（如电脑发起任务、手机直接点审批）场景下，强制单端独占 `controlEpoch` 显式顶号锁增加了操作摩擦与协议状态机负担。
  4. 独立的 `session.import` 回滚向导与三态原生删除审计子系统超出单节点工具所需；而 Unix 下 GUI / 服务无 Shell 启动丢失用户登录 `PATH` 则是高频排障盲区。
- **决策**：
  1. **存储仅驻留宿主节点本地应用数据目录，远程端零落库**：`control.db`、`transcript.db` 与 `Blob` 存储统一置于运行 Harness 的宿主节点本地应用数据目录（两库继续物理分置、独立单写线程隔离 I/O，标记排除操作系统云同步备份，`auri backup` 默认仍仅打包 `control.db`）；远程客户端（桌面远程模式与外部移动端）仅在内存流式订阅与按页读取，不在本地建立镜像会话库。
  2. **取消历史数据自动淘汰，简化归档与硬删除**：移除 `transcript.db` 的 30 天滑动保留期与 10 GiB 容量自动淘汰；用户不删除则历史时间线永久保留，正式版升级时对 `transcript.db` 执行只前进迁移（仅在数据库损坏不可恢复时按新代际重建）。日常收纳使用归档（仅隐藏列表）；手动彻底删除直接停进程并硬删本地会话记录、时间线明细与关联 `Blob`（开启 `PRAGMA auto_vacuum = INCREMENTAL`），尽力调用原生删除，取消三态原生删除审计向导。仅对内部瞬态防重记录（命令幂等键）、孤儿临时 `Blob` 与轮转日志执行静默清理。
  3. **进程装配与双档生命周期（支持未来自动派发）**：
     - 保持 ADR-0013 连接 Actor 与 `SessionActor` 解耦，默认按 **1 个活跃根主会话树 : 1 个受管进程组（1:1）** 装配，确保 Windows Job Object / Unix `-pgid` 强杀隔离不误伤其他任务；
     - 取消“50 个活跃主会话名额上限”、`CapacityExhausted` 错误与容量管理界面；查看历史只读 `transcript.db`，绝不唤醒底层进程；
     - **人工交互会话**：连续空闲默认 **1 小时（`3600s`，配置为 `0` 可关闭）** 且无运行中 `Run`、无待决审批、无排队输入时，静默关闭受管进程并释放内存 `SessionActor`，再次发消息时透明 `session/resume` 唤醒；
     - **自动派发任务（后续扩展）**：人工交互直通不限流；仅在自动任务调度器出口以异步信号量（如默认 4 许可，绑定标准 ACP `session/prompt` 即根会话活跃 `Run` 生命周期，子 Agent 共属父会话不额外占槽，尚未获许可前不拉起子进程）限制并发运行数，同物理 `cwd` 写任务串行或使用独立 Git Worktree，且自动任务在 `Run` 结束且无待决审批后立即（或短宽限期）卸载进程（完整防死锁、配额冷却与句柄清理细则见 [待规划事项](../plans/backlog.md)）。
  4. **取消 `controlEpoch` 单会话顶号写锁**：移除 `ControlEpoch`、`ControlEpochMismatch`、`CommandEnvelope.controlEpoch` 及控制权接管界面；持有会话写权限的连接（`LocalOwner` 与未撤销的 `RemoteClient`，经 `trust` 唯一签发的 `SessionWriteToken` 约束）可直接向会话入队输入或提交审批，由根主会话唯一 `SessionActor` 串行邮箱、`(clientId, requestId)` 幂等与审批先到唯一裁决保证并发一致。
  5. **简化外部原生会话接入**：取消独立的 `session.import` 事务与回滚向导；外部会话只读浏览零副作用，用户发消息或恢复执行时自动在 `control.db` 登记并调用 `session/resume`。
  6. **补齐 Unix 登录环境 `PATH` 快照与诊断，桌面拓扑优先独立守护进程**：`crates/platform` 在 macOS / Linux 下启动时（及显式刷新时）以非拼接参数安全采集一次用户登录 Shell 环境快照作为受管 Harness 基础继承环境（保持无 Shell 直接 `exec` 拉起），并通过 `auri doctor` 诊断 `PATH` 与 Harness 可执行文件。按[宿主规格](../../openspec/specs/host-daemon/spec.md#L25)，`PATH` 仅报告目录数量，探测结果另列；桌面拓扑原型验证优先以“单一独立守护进程 + 桌面自动拉起附着”为目标。
- **影响**：
  - `auriga-contract` 已移除 `ControlEpoch`、`ControlEpochMismatch`、`CapacityExhausted` 与 `CommandEnvelope.control_epoch`，并重新生成 TypeScript 契约；
  - `auriga-control-plane` 的 `SessionWriteToken` 已改为连接级会话写凭证（随 `LocalOwner` 与 `RemoteClient` 准入签发，绑定认证代际，`LocalAdmin` 与 `RemoteNotifier` 物理不持有）；
  - `auriga-control-plane` 默认空闲卸载阈值已调整为 `3600s` 并移除活跃会话数上限；`auriga-transcript` 已移除 `TranscriptRetentionPolicy`。

## ADR-0018 工作区包命名空间、控制面分层目录与客户端形态枚举对齐

- **状态**：已实现（2026-12-02）
- **背景**：审视 Stage 0 工作区包名与内部模块目录时，存在四处职责与命名摩擦：
  1. 前端工作区包使用脚手架占位前缀 `@app/*`，不仅缺乏项目辨识度，还将纯协议基础库 `contract-client` 冠以“应用（`@app`）”作用域；Rust 工作区 Crate 使用无前缀通用词（`contract`、`platform`、`host` 等），不利于统一按 `auriga_*` 前缀过滤 `tracing` 日志及后续外部独立项目通过 Git 依赖复用契约包。
  2. 顶层 Crate `remote-gateway`（外部网络 TLS/WSS/`/blobs` 边缘网关）与控制面内部 `control-plane::gateway`（传输无关的内部协议入口）同名异层，概念易混淆。
  3. `crates/control-plane/src/` 顶层平铺了入口、领域与抽象端口模块，且连接授权凭证 `ConnectionGrant` 置于上层 `gateway.rs` 中，导致下层 `trust.rs` 反向依赖 `gateway.rs`，违背 ADR-0013 的单向分层约束。
  4. `ClientKind` 枚举沿用早期 `DesktopWorkbench` / `LocalCli` / `ExternalClient` / `NotifierRelay` 命名，桌面工作台以远程客户端身份连接其他节点时被迫自报为“外部客户端（`ExternalClient`）”。
- **决策**：
  1. **目录短名 + 统一品牌包名空间，保留 `auri` CLI**：Rust 工作区物理目录保持 `crates/<短名>`（含 Milestone 1 的 `crates/platform`），Cargo `[package] name` 统一采用 `auriga-*` 前缀（`auriga-protocol`、`auriga-platform`、`auriga-harness-protocol`、`auriga-transcript-store`、`auriga-control-plane`、`auriga-remote-gateway`、`auriga-host`），管理与应急 CLI 二进制名保持为 `auri`；前端工作区包名统一改为 `@auriga/contract-client` 与 `@auriga/desktop-workbench`（根工作区为 `@auriga/clients-workspace`）。
  2. **消除双 `gateway` 重名**：顶层保留唯一边缘网关 `auriga-remote-gateway`；控制面内部协议分发与流缓冲合并入口重命名为 `ingress`（`crates/control-plane/src/ingress/`）。
  3. **控制面目录按单向分层物理归位，斩断反向依赖**：`crates/control-plane/src/` 按 ADR-0013 组织为 `ingress/`（协议入口与 `IndexedStreamCoalescer`）→ `domain/`（`trust`、`session_hub`、`ops`；Milestone 1 引入用例编排时增设 `app/` 层）→ `ports/`（`control_store`、`snapshot`、`harness` 窄端口）；将 `ConnectionGrant` 迁入 `domain::trust` 并将构造函数从 `pub(crate)` 收紧为 `pub(in crate::domain::trust)`，消除 `trust` 对上层的反向引用。
  4. **`ClientKind` 按通道角色对称命名**：趁第一个正式版本发布前（ADR-0007）将 `ClientKind` 收敛为 `LocalWorkbench`、`LocalAdminCli`、`RemoteSessionClient`（统一涵盖远程连接的桌面工作台与外部移动端 App）、`RemoteNotifierRelay`。
- **影响**：
  - 全仓 Cargo 清单、依赖方向门禁（`workspace_dependency_rules.rs`）、前端 `package.json` 与边界扫描测试同步切换至 `auriga-*` 与 `@auriga/*`；
  - `auriga-control-plane` 公开路径收敛为 `ingress`、`domain::{trust, session_hub, ops}` 与 `ports::{control_store, snapshot, harness}`，并在 `auriga-control-plane` 测试中补充内部目录单向导入静态断言；
  - 重新生成 `contract.ts` 并更新桌面握手测试断言。

## ADR-0019 桌面壳附着拓扑（AttachedOwnerPipe）、旁路鉴权与零运行时 MPL-2.0 供应链合规

- **状态**：已实现（2026-12-03）
- **背景**：M3-1 将桌面工作台正式并入主架构。需要明确桌面进程与后台守护进程的默认连接拓扑、大体积附件传输与下行渲染的安全隔离边界，以及消除 Tauri v2 依赖图中的隐性弱 Copyleft 传染风险与跨内核 UI 工具链差异。
- **决策**：
  1. **桌面壳隔离特性与 `AttachedOwnerPipe` 默认拓扑**：在 `crates/node` 新增可选特性 `desktop-shell` 与独立二进制 `auri-desktop`，保持默认无头 `auri` 零 GUI 依赖传递；桌面壳启动后默认探测同用户数据目录 `LocalOwnerEndpoint`，未就绪时无 Shell 拉起同目录 `auri daemon` 并经受托路径白名单核验取得 `LocalOwner`（同时保留 `InProcessHost` 备选通道供后续评估）；关窗不中断后台活跃 `Run`，并由 `query_close_guard` 与异常失联事件承担提醒与故障报告（严禁私自删除 `host.lock`）。
  2. **可执行路径白名单 + `LocalBlobIngressEndpoint` + 封闭 `auriga-blob`**：`HeadlessHost` 仅将先规范化 `current_exe()` 后同级的官方 `auri-desktop` 纳入 `TrustGate` 受托白名单，未授权进程即使自报 `LocalWorkbench` 亦统一降权为 `LocalAdmin` 且受管子进程树被 `LocalOwnerListener` 拒绝；大体积临时附件走 `LocalBlobIngressEndpoint`（短标签 `b-{hash:016x}`、忽略客户端自报 `ownerClientId`、写令牌由 `TrustGate` 权威签发）；桌面主窗口启用零内联/零外部连接 CSP、最小 `capabilities` 权限白名单与仅放行当前平台 `MAIN_ORIGIN` 主窗口的 `auriga-blob`（魔数 MIME 白名单判定、主动载荷降级 `text/plain`、`open_readonly_share_delete` 与 `206 Range` 读完）。
  3. **冷启动优先监听与异步单次 `LoginEnvProvider`**：`HeadlessHost::start` 先绑定本机控制与旁路监听，再于后台通过 `OnceCell` 单次预热脱敏登录环境快照（3 秒有界超时回退 + 五步停机取消回收），`HostDoctor` 改为异步探针模型。
  4. **零运行时 `MPL-2.0` 供应链 A 方案与双包/双内核前端基线**：锁定 `tauri = "=2.13.0"`（裁剪默认特性）与 `tauri-build = "=2.8.0"`，通过根 `[patch.crates-io]` 中的 `patches/dirs-sys/` 消除 `option-ext`，在 `deny.toml` 精确登记构建期四包 `MPL-2.0` 例外并在 `workspace_dependency_rules.rs` 对六大桌面目标实施运行时闭包静态清零守卫。前端原选型由 ADR-0033 取代，保留纯协议客户端和桌面应用两包、五道跨桌面 WebView 样式防线与 Playwright `chromium`、`webkit` 自动化回归。
- **影响**：
  - 彻底移除独立 S1 实验原型目录、探针工作流与原型专属连接门控入口；
  - 根 CI `.github/workflows/ci.yml` 在三平台全量开启 `--all-features` 编译测试、无头 `auri` 零 GUI 依赖校验、Ubuntu `xvfb-run` 桌面冒烟与 Chromium/WebKit 双内核门禁。

## ADR-0020 三平台 P-256 密钥保管、1A ES256 JWS 短时断言与 2A 本地强交互配对模型

- **状态**：已实现（2026-12-04）
- **背景**：Milestone 4 第一纵向切片需要将节点身份与远程准入从 M1-M3 的随机文件锚点（`node_key.anchor`）和失败关闭占位核验器（`RejectAllDeviceSignatures`）升级为密码学可验证架构：在保证 Windows / macOS / Linux 三平台无缝且无静默降级风险的前提下保管 P-256 私钥，加固持久信任账本防离线篡改能力，并为尚未启动的 WSS 远程网关准备零隐式信任、防重放的设备断言核验协议与强交互 CLI 配对交互。
- **决策**：
  1. **三平台 P-256 密钥保管与 Linux 无桌面密钥环默认拒启守卫**：在 `auriga-platform::keyvault` 实现统一 `PlatformSigningKey`（私钥载体受 `Zeroizing` 与脱敏 `Debug` 保护）：Windows 优先 TPM/KSP（`MS_PLATFORM_CRYPTO_PROVIDER`）并可按策略回退至 DPAPI（`CRYPTPROTECT_UI_FORBIDDEN`，解密出明文后立刻清零 `pbData` 再 `LocalFree`）；macOS 优先 Secure Enclave / Keychain（兼容无签名构建并隔离 `0600` 文件）；Linux 通过无 Shell 管道向 `secret-tool` `stdin` 传密并显式 `drop(stdin)` 关闭写端（带 3 秒超时与进程组回收），无可用 Secret Service 时映射为 `KeyProtectionLevel::DegradedKeyFile` 并**默认拒绝启动**且不遗留脏库，仅当按优先级 `CLI --allow-linux-keyfile-fallback > AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK > <data_dir>/auriga.toml [security].allow_linux_keyfile_fallback` 显式授权时才通过 `O_NOFOLLOW` + `fstat` 校验降级至 `0600` 密钥文件，并在 `HostStatusSnapshot`/`HostDoctorSummary` 明示降级状态。节点 `nodeId` 确定性派生自 P-256 SPKI DER 的 `SHA-256` 前 32 位十六进制字符（`node_<fp[0..32]>`）。
  2. **1A ES256 紧凑型 JWS 短时断言与后置滑窗防重放**：在 `auriga-control-plane::domain::trust` 落地 `P256DeviceSignatureVerifier`，强制核验 `alg == "ES256"`、`typ == "auriga-device+jwt"`、`iss == assertion.device_id`、`aud == expected_node_id`、`spki == 64-hex node_spki_fp`、`scope in {"ws", "blob"}` 及 `16..=64` ASCII 图形 `jti`；使用防整数溢出 `checked_sub`/`checked_add` 检查生命周期上限（`<= 120s`）与 ±60 秒时钟偏移窗；**仅在全字段检查与 ES256 验签全部通过后**才写入有界 FIFO+HashMap 滑窗防重放缓存（容量 `16384`，防 DoS 内存膨胀与前置污染），且 `DeviceAssertion` 全链路强制脱敏 `Debug`。
  3. **定界规范化信任账本签名与启动篡改保留告警**：`ControlStore` 暴露对象安全的 `approve_or_repair_device_record` 与 `revoke_paired_device_record`（接受 `TrustRecordSignFn` 在单写线程独占事务内按严格递增 `auth_generation` 原子签署 `record_signature` 并出错即 `ROLLBACK`）；签名载荷带域分离前缀 `"auriga-trust-record-v1\0"` 与大端 `u32` 长度定界防字段拼接注入；`HeadlessHost` 启动通过 `TrustGate::load_verified_records` 逐条验签，任何篡改/未签名行均拒绝放行但**原样保留在 `control.db` 供审计**，同步累计 `trust_tampered_count` 至 `HostDoctorSummary`/`HostStatusSnapshot` 并输出脱敏 `WARN` 告警；离线与在线 `tauri`/`auri` 均在批准重配后广播 `AuthInvalidationEvent` 触发 `Goodbye(DeviceRevoked/RepairingInvalidated)` 主动踢出旧连接，并支持 `PairedDevices` Watch 实时快照。
  4. **2A 本地强交互配对确认与备份密钥目录隔离**：交付 `auri device list | approve | revoke`（在线优先走本机 Owner IPC，离线时持 `host.lock` 抢锁并用真实节点密钥签发）；`auri device approve` 与 `auri backup restore` 统一强制校验真实 `stdin.is_terminal()` 与物理禁止 `--yes`/`-y`/`--force`/`-f`/`--non-interactive` 绕过参数（其中 `auri device approve` 回显设备标识/角色/分组 SHA-256 指纹并要求人工精确输入 `"APPROVE"`，`auri backup restore` 回显节点身份与模式并要求人工精确输入 `"RESTORE"`）；`backup.rs` 将 `<data_dir>/keys/` 纳入备份输出禁区，并以 `restore_backup_with_policy_and_terminal` 在跨机/丢密钥恢复确认后触发真实 `rotate_node_key` 轮转与 `paired_devices` 清空。
- **影响**：
  - 外部网络监听端口仍按策略保持关闭（`LocalOnlyDisabled`），待 Milestone 4 后续切片接入 WSS/TLS 远程网关与桌面多节点 UI；
  - Linux 无桌面密钥环 CI 环境（`.github/workflows/ci.yml` `ubuntu-latest`）需显式通过 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 授权降级密钥文件存储，而默认拒启行为由清除环境变量的独立集成测试专门守卫。

## ADR-0021 单端口 Direct TLS 1.3 纯协议远程网关、`/blobs` 旁路鉴权与 2A 在线配对窗口

- **状态**：已实现（2026-12-05）
- **背景**：Milestone 4 第二纵向切片（`m4-remote-gateway-and-tls`）需要将远程纯协议接入从关闭占位（ADR-0001 / ADR-0020）升级为可在运行中宿主上按需热开启的真实 Direct TLS 1.3 单端口网络网关：既要在无 CA 依赖的前提下借助 SPKI 公钥固定实现开箱即用抗中间人接入，又必须严守零静态网页、`auriga-remote-gateway` 仅依赖 `auriga-contract` 的传递依赖隔离、以及设备角色严格只取自信任账本的原则。
- **决策**：
  1. **Direct TLS 1.3 Only + `TlsIdentitySigner` 节点自签固定与自定义证书**：在 `auriga-remote-gateway` 显式锁定 `rustls`（`ring` 后端、关闭 `tls12` 与 `aws-lc-rs`）与 `rcgen`/`der`；默认 `SelfSignedSpkiPinned` 通过 `TlsIdentitySigner` 桥接宿主不可导出 P-256 节点密钥并覆写 `SubjectPublicKeyInfo`，使服务端叶证书 SPKI 指纹恒等于节点 `identity_fingerprint`；可选 `CustomCertificate` 要求成对规范化加载 PEM 证书链/私钥并严格提取叶证书 SPKI 指纹用于验签绑定。
  2. **单端口 `hyper` HTTP/1.1 + WSS 控制与双端旁路路由，零静态网页**：默认保持 `LocalOnlyDisabled`，经 `RemoteGatewayPort` 热插拔开关（`remote_status` / `remote_enable` / `remote_disable`）绑定单 TCP 端口提供三条纯协议路径：`/api/access/v1/ws`（5s 握手超时、`256 KiB` 帧硬上限、`open_pre_authenticated_channel` 注册后二次复核防撤销竞态、Ping/Pong 心跳超时 `Goodbye(HeartbeatTimeout)`）、`/api/access/v1/blobs`（先完成设备 `scope == "blob"` JWS 与写权预检 `authorize_blob_write` 再读取体、共享无条件模块 `crates/node/src/blob_read.rs` 执行 `2 MiB` 上限/`Range`/SVG 强降级 `text/plain`、`16 MiB` 分块流式上传中止）、`/api/access/v1/pair`（`8 KiB` 请求上限）；其余任何路径一律返回 `404`/`405` 且零 HTML/JS/CSS 响应。
  3. **动态上下文验签与内存有界 2A 在线配对窗口**：扩展 `DeviceSignatureVerifier::verify_with_context` 绑定动态活跃 TLS SPKI 指纹与 `"ws"`/`"blob"` 作用域（错域或错指纹不污染防重放滑窗）；在控制面落地有界 `PendingPairingRegistry`（32 字节安全随机 `pairingToken` 常量时间比对、滑窗限流、`Pending <= 8` 与 64 条终态轮询缓存分离、防死锁 `device_approve_holding_lock` 先落签名账本再转态），配对审批后轮询仅暴露 `pollToken` 对应单条终态，`PairingRequestsList` 绝不回传 `pollToken`/`pairingToken`。
  4. **交互式 CLI 运维确认、五步停机排空与全链路脱敏**：交付 `auri remote status | enable | disable | pairing-code` 与互斥 `auri device pending` / `auri device approve --request-id <ID>`；`remote enable` 强制检验真实 TTY、回显监听地址/TLS 模式/分组指纹并精确输入 `"ENABLE"`（物理禁 `--yes`/`--force`）；宿主五步停机 Step 1 立即 `stop_accepting()`、Step 2 向活跃远程 WSS 下发 `Goodbye(HostShutdown)` 并 `drain_and_close()` 彻底释放监听端口；`logging.rs` 增补对 `auriga-pair:v1:`、`pairingToken`、`pollToken`、`X-Auriga-Poll-Token` 与 RSA PEM 私钥的脱敏截断。
- **影响**：
  - `auriga-contract`（及前端 `@auriga/contract-client/contract.ts`）新增 6 组远程网关与 2A 配对命令/响应，`HostStatusSnapshot` 新增可选字段 `remoteListenAddr` 与 `remoteTlsSpkiFingerprint`；
  - `auriga-remote-gateway` 工作区传递闭包严格保持仅依赖 `auriga-contract`；`deny.toml` `[bans.skip]` 按既有政策精确登记 `ring 0.17.14` 引入的 `getrandom 0.2.17` 与 `windows-sys 0.52.0` 例外；
  - 为 Milestone 4 后续切片交付桌面多节点客户端与外部移动端对接完成宿主侧协议与网关全部闭环。

## ADR-0022 桌面首次启动二选一引导、纯远程模式、多节点连接池与方案 A+ 网络路由探活

- **状态**：部分被取代（2026-12-08：第 1 条首次引导与纯远程模式已被 [ADR-0027](#adr-0027-桌面端移除首次启动模式引导与纯远程模式统一默认直启本机宿主) 修订移除；第 2、3、4 条多节点连接池、方案 A+ 四源探活与客户端内核继续有效）
- **背景**：Milestone 4 第三纵向切片（`m4-desktop-multinode-and-remote-mode`）需要将 `auri-desktop` 与桌面前端从 M3 的“单本机必附着”模式升级为可同时协同多台远程宿主（且在零本机安装需求下以纯远程形态运行）的跨平台客户端；同时需要解决休眠唤醒与系统网络切换造成的半开死连接僵死问题，而不引入额外网络监听依赖或污染默认无头 `auri` 依赖闭包。
- **决策**：
  1. **零本机残留首次引导与按需热切回本机（`OptionalLocalClientSlot` + `desktop_client.json`）**：未配置工作目录优先进入 `pending_mode_choice`（老用户存在历史 `control.db` 或 CI 传入 `--smoke-exit-after-ready` 维持 `local_host`），支持 `--mode local-host | remote-only` 覆盖运行期而不覆写持久化配置；`remote_only` 严禁创建本机锁/库/`blobs/`、`auri daemon` 与提前生成桌面密钥；用户切回本机时经 `OptionalLocalClientSlot` 遗传主窗口回调立即拉起/附着并踢除同 `nodeId` 远程连接（`self_loopback`）。
  2. **Rust 侧多节点 `RemoteNodePool` 与零凭据隔离**：仅将已锁定的 `rustls`/`tokio-tungstenite`/`hyper` 客户端栈以 `optional = true` 挂载至 `crates/node` `desktop-shell` 特性；`KeyPurpose::DesktopDevice` 独立签发 `sign_jws_es256`、`RemoteNodePool` 严格执行 Direct TLS 1.3 Only SPKI 恒定时间固定、`256 KiB` WSS 硬限、`https://`/`wss://` 2A 配对提交且 `pollToken` 严禁持久化与跨 IPC 暴露；仅 `network_unreachable` 执行有界指数退避重连，`tls_spki_mismatch`/`self_loopback`/`auth_rejected`/`protocol_incompatible` 重连计数严格归零；`auriga-blob` 支持 `/nodes/<nodeId>/<blobId>`（`2 MiB` 流式截断、MIME 白名单、offset-0 魔数复检与零明文落盘），上行附件经 `x-auriga-node-id` 定向分流。
  3. **三平台零新依赖网络路由变动监听与方案 A+ 四源单飞探活**：在 `auriga-platform::net_watch` 复用已锁定 `windows-sys`/`libc` 实现 `NetworkChangeWatcher`（Windows `NotifyIpInterfaceChange` + `NotifyRouteChange2` 先撤销注册再 `join()` 防 UAF、Linux `AF_NETLINK` + `pipe2`、macOS `PF_ROUTE` + `pipe` + `fcntl`，`300 ms` 防抖合并及受限环境优雅降级）；桌面连接池串联 `net_watch`、墙钟跳变（含时间回拨守卫）、`desktop_probe_remote_connections`（联动前端 `online`/`focus`/`visibilitychange` 节流）及 `15s` 常规心跳四路 single-flight 并发发一轮 `2s` Ping，健康节点零中断复用、半开连接秒级断开重连。
  4. **两包纯协议多节点内核与受控远程运维界面**：`@auriga/contract-client` 落地零 DOM/Tauri 的 `MultiNodeSessionManager`；`@auriga/desktop-workbench` 新增引导弹窗、纯远程引导空态、按 `nodeId` 分组会话树、屏蔽 `pairingToken` DOM 残留的配对向导，以及对齐真实 `auriga-contract`（`127.0.0.1:0` 默认值 + `desktop_inspect_tls_cert` 自定义 PEM 预检、短期配对码生成复制、2A 审批与设备撤销）的 `HostOpsPanel` 远程运维区域（`RemoteNotifier` 保留至 M5）。
- **影响**：
  - `auriga-contract` 线上契约与 `auriga-remote-gateway` 零改动；默认无头 `auri` 仍保持零 GUI 与零客户端传输依赖；
  - 全链路新增命令均绑定 `"main"` 窗口最小权限白名单并纳入 Playwright `chromium` + `webkit` 双内核自动化门禁，完成 Milestone 4 全部三纵向切片闭环。

## ADR-0023 非对称混合双轨控制面与多方言驱动底座

- **修订**　[ADR-0038](#adr-0038-后端分层复用与扩展边界) 调整重构目标中的包数量和运行适配层归属。现行七包约束持续到相应迁移落地。

- **状态**：已接受（2026-12-05，随 `harness-transport-and-multi-driver-spi` 实施）
- **修订**：其中“风控熔断/并发信号量与独立 `ShortTtlReadPool`”部分已被 [ADR-0026](#adr-0026-纯粹对接原则与双生命周期-harnessdescriptor-标准接入规范) 取代并清理（`read_pool.rs` 已物理移除）；7-Crate 单向依赖边界、`Native` / `StandardAcp` 模型与跨轨隔离规则继续有效；另经 [ADR-0028](#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点) 进一步收口：`DriverTrack::Auto` 已物理清退，L3 演进为「通用 ACP 默认引擎 + `DriverPluginRegistry` 逻辑插件注册中心」与静态绝对二分选路；2026-12-11 由 [ADR-0029](#adr-0029-多驱动插件化-spi-与-l2l3-方言内核拓扑分层治理) 将原 `watchdog.rs` / `blob_bridge.rs` / `drivers/{acp_backend,codex_app_server_backend}.rs` 进一步拆分为 `registry.rs`、`kernel/`、`topology/` 与独立不可横引的 `drivers/{acp,codex}/`。
- **背景**：在既有的单向 7-Crate 架构下，`crates/harness-driver` 与 `crates/node/src/harness_adapter.rs` 仍与单一标准 ACP 深度耦合，无法隔离新协议状态机演化风险（如后续直连 `codex app-server`、`pi --mode rpc`、`claude stream-json` 及 `agy acp` 并发/风控守卫），也尚未完整收口看门狗审批有限超时、非阻塞软取消兜底、ANSI 免疫委托预筛以及基于 `session_blob_refs` 的附件归属强校验。按治理规范须在不新增第 8 个 Crate 且零修改 `auriga-contract` 线上契约的前提下确立多协议 L1/L2/L3 边界。
- **决策**：
  1. **保持 7-Crate 单向依赖铁律，纵向切分四层职责**：不新增任何 Crate。L1 进程与 JSONL 传输底座（`crates/harness-driver/src/transport/{spawner,framing,router}`）与 L2 横向平铺协议方言引擎（`crates/harness-driver/src/engines/acp/` 等）仅依赖 `auriga-platform` 且零依赖 `auriga-contract`；错误模型去 ACP 命名化为 `DriverError`（附风控/鉴权提示 `DriverErrorHint`，保留 `AcpDriverError` 兼容别名）。
  2. **L1 严格分帧、方言开关与读线程原子钩子**：`transport/framing.rs` 严格仅按 `b'\n'` 切分（仅剥离紧邻单个 `b'\r'`，禁切 `U+2028`/`U+2029`）并在缓冲追加前执行 `4 MiB` 硬上限；`WireEnvelopeCodec::ALLOW_BLANK_LINES` 按方言显式开关（标准 JSON-RPC 2.0 设为 `false` 拒收空行）；`transport/router.rs` 泛化 `RpcCorrelationId::{U64, Str}`、`RpcTimeout::{Bounded, Unbounded}`、同锁在途审批计数 `watch` 与读线程同步钩子 `OnResponseSync`，保证 `ACP-INT-03` 与 `ACP-011` 原子语义。
  3. **L3 宿主多驱动三段式门面、静态定轨与跨轨隔离**：将 `crates/node/src/harness_adapter.rs` 拆分为 `harness_adapter/{mod.rs, spi.rs, read_pool.rs, watchdog.rs, blob_bridge.rs, drivers/acp_backend.rs}`；门面按「统一守卫槽位（风控熔断/并发信号量/`Singleflight` 预留）→ `DriverTrack` 静态选路 → `HarnessDriverBackend`」流水线组织并在 `HeadlessHost::shutdown()` Step 3 排空资源；`DriverTrack::Auto` 仅在建连前静态定轨，严禁运行期报错静默跨轨回退并显式拦截跨轨原生会话标识；`ShortTtlReadPool<C>` 作为可选泛型池按需内部组合。
  4. **标准 ACP 与原生方言双轨分流准则及安全闭环**：官方二进制第一方内置且能力完整者优先复用 `StandardAcp` 轨（如 `agy`、`gemini`、`opencode`、`goose`、`cursor`），依赖第三方桥接转译或原生控制面独占高阶能力者平铺接入 `Native` 轨（如 `codex app-server`、`pi --mode rpc`、`claude stream-json`）；同步落地 `TurnIdleWatchdog` 三元组超时（`harness_approval_timeout: Option<Duration>`）、两阶段非阻塞软取消后台强杀兜底、ANSI `\u001b` 免疫字节预筛 + last-wins `Visitor` 以及通过内部 `HarnessLaunchSpec.root_session_id` 与 `TranscriptStore` 强校验 `session_blob_refs` 归属。
- **影响**：
  - `auriga-contract`、`auriga-platform`、`auriga-remote-gateway` 与前端工作台零改动，7-Crate 单向依赖图保持不变；
  - 为后续 #269 Batch 2、#271 与 #273 提供解耦、可增量平铺的多驱动底座。

## ADR-0024 Milestone 5 协议演进策略复评：维持 `PROTOCOL_VERSION = 1` 严格相等与 `features` 加法能力协商

- **状态**：已采纳（2026-12-05）
- **背景**：按 [ADR-0007](#adr-0007-协议演进发布前自由修改发布后只做加法) 约定，进入 Milestone 5 对接外部移动端与推送中继语义时须复评“是否需要为应对应用商店发版滞后而引入握手多主版本区间协商”；本切片同时新增 `push_target_register` / `push_target_unregister` 指令、`Watch<AttentionDigest>` 信封的必需 `revision` 字段（绑定 HPKE AAD 单调递增）、`PairedDeviceSummary` 可选推送绑定汇总字段及两个能力标记（`attention_digest_hpke_v1`、`push_target_binding_v1`）。
- **决策**：
  1. 维持 `Hello.protocolVersion == PROTOCOL_VERSION (1)` 严格相等与“只做加法”演进规则，**不引入**多主版本区间协商，避免宿主同时维护多套主版本协议状态机与安全准入分叉；确需破坏兼容时提升主版本并明确返回 `ProtocolIncompatible`。
  2. 新增能力统一经 `Hello.features` 与 `Welcome.acceptedFeatures` 做交集协商：仅当连接双方均声明对应特征标记（如 `attention_digest_hpke_v1`、`push_target_binding_v1`）时才启用新增推送目标绑定与 HPKE 加密 `AttentionDigest` 语义；新增可选字段维持 `#[serde(default)]` 与既有线上传输兼容，安全相关枚举继续遵循未知值失败关闭。
  3. M5-1（`m5-remote-notifier-and-hpke`）先行落地控制面、存储与端到端 HPKE 推送契约；面向独立外部仓库 CI 的标准 JSON Schema 导出（`schemars`）与本地模拟协议探针宿主保留在 M5-2 中交付，沿用同一 `features` 协商机制无缝兼容。
- **影响**：
  - `auriga-contract` 继续保持 `PROTOCOL_VERSION = 1` 并通过 `wire_samples.json` 与 `ts-rs` 契约漂移门禁保证向后解析兼容；
  - 外部移动端与推送中继项目通过检查 `Welcome.acceptedFeatures` 即可精准识别节点是否支持 `push_target_binding_v1` 与 `attention_digest_hpke_v1`，无需协调多主版本回退分支。

## ADR-0025 公开协议 JSON Schema 单一真源导出与本地确定性模拟协议探针 `auri probe` 隔离决策

- **状态**：已采纳（2026-12-05）
- **背景**：随着 Milestone 5-1 落地外部推送中继与 HPKE 加密通知链路，独立外部移动端与中继项目需要跨语言消费 Auriga v1 客户端协议的结构定义，并希望在不配置任何外部 AI 凭据与第三方 CLI 的前提下本地联调完整配对、流式增量、子 Agent 审批、慢连接降级恢复与外部原生会话协议流。
- **决策**：
  1. **单一真源 JSON Schema（Draft 2020-12）**：在 `crates/protocol/Cargo.toml` 仅于 `[dev-dependencies]` 引入 `schemars = "1.2.3"`（`default-features = false, features = ["derive", "std"]`），通过 `#[cfg_attr(test, derive(schemars::JsonSchema))]` 与 `TimelineGeneration`/21 个 `#[serde(other)]` 开放枚举的显式实现，在 `cargo test -p auriga-protocol` 中产出并逐字门禁检验 `schemas/protocol/v1/auriga-protocol.v1.schema.json`；严格维持 `auriga-protocol` 生产 `[dependencies]` 与 `auriga-remote-gateway` 零新增外部运行时依赖。
  2. **本地确定性模拟协议探针 `auri probe`**：在 `auriga-host` 新增 `ProbeHarnessPort: HarnessPort` 与隔离 CLI 子命令 `auri probe`，严格复用真实 `HeadlessHost`、`ControlPlaneApp`、`TrustGate`、`SqliteControlStore` 与 Direct TLS 1.3 `RemoteGateway`，仅替换下行驱动为进程内零 AI 凭据/零子进程确定性模拟驱动（覆盖标准 3-delta、`[PROBE_SUBAGENT_APPROVAL]`、`[PROBE_FAIL]`、`[PROBE_LAG]` `560` 帧驱逐 `512` 重放环及外部原生会话分页/预览/登记）；默认仅绑定 `127.0.0.1:0`（未显式传 `--allow-non-loopback` 拒绝非回环监听）、自动建删隔离临时目录、关闭硬件密钥偏好与注入空 `LoginEnvProvider`，并在五步停机后经 `RotatingLogWriter::close_and_disable` 释放日志句柄以保证 Windows/macOS/Linux 三平台目录清理。
- **影响**：
  - 外部项目可直接消费仓内版本化 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 `auri probe` 独立联调，无需逆向或引入多语言手工维护副本；
  - `auri daemon` 与桌面工作台生产运行链路严格保持隔离，绝不激活 `ProbeHarnessPort`。

## ADR-0026 纯粹对接原则与双生命周期 HarnessDescriptor 标准接入规范

- **状态**：已实现（2026-12-07）
- **修订**：2026-12-08 对齐真实源码与长期规格中的 `NativeLifecycle::{SharedServer, SessionProcess}` 枚举变体命名；后续演进在 `CLN-01`（41 类指令）基础上已演进至 **46 类指令**（增补 `host_list_directories`、`host_create_directory`、`harness_config_remove`、`harness_reload_env`、`elicitation_open_url`）；2026-12-09/10 由 [ADR-0028](#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点) 进一步收紧 Harness 管控不变量并已落地收口：废除私加 `-c` 等非入口参数与静态假模型名单、物理分离 Observed/Override 实现新建与常规回合零覆写（含不自动回填覆写默认值、`resume`/`load` 不回环）、分级温和保活升级为 `SessionProcess = 1800s` / `SharedServer = 7200s` + `LRU(8)`（共享守护全空置默认 `1800s` 休眠）、下行选路升级为通用 ACP 默认引擎 + `DriverPluginRegistry` 逻辑插件注册中心、长静默仅软提示不强杀及 `SharedServer` 取消零株连；2026-12-11 由 [ADR-0029](#adr-0029-多驱动插件化-spi-与-l2l3-方言内核拓扑分层治理) 将 `HarnessDescriptor` 的原生存储目录采集规格（`native_storage_dir_spec()`）、插件生命周期钩子与 `declarative_descriptor_for` 声明式边界进一步收口至自描述插件唯一事实来源。
- **背景**：在演进主线合并多方言驱动底座后，早期面向受限实验场景设计的服务端并发进程数门控（`host_concurrency_update`）、跨会话风控熔断锁死（`harness_circuit_reset` / `HarnessCircuitOpen`）、后端只读连接池及客户端 `session_prewarm` 后台预热引入了跨多层协议契约、状态机与 UI 的冗余耦合，且客户端新建会话时尚未与后端声明的 `HarnessCapabilities`（模型与权限档位）全链路对齐。为遵循 Auriga“仅作纯协议控制面与可观测桥接”的纯粹对接定位并沉淀可复用的标准接入规范，须对协议、控制面、宿主、前端及文档做一次原子清退与定型。
- **决策**：
  1. **纯粹对接原则与物理清退范围**：
     - 自 `auriga-contract`（及自动生成的 `contract.ts`、`auriga-protocol.v1.schema.json`、`wire_samples.json`）物理移除 `session_prewarm`、`host_concurrency_update`、`harness_circuit_reset`、`HarnessCircuitOpen`、`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire` 与 `guardrailNotice` 等废弃变体、常量与字段，`CommandPayload` / `CommandResponse` 收敛为 41 类指令；
     - 宿主与控制面全面移除全局并发进程池门控、跨会话风控熔断短路（`401` / `403` / `429` 风控报错仅作为单次运行或调用的脱敏错误分类透传，不阻断同驱动其他会话或后续调用）、闲置暖机驱逐排序、空预热短 TTL 与独立只读连接池；保留宿主启动期异步登录环境 `PATH` 预热（`LoginEnvProvider::spawn_prewarm`）及旧版 `harness-config.json` 未知字段向后容错读取。
  2. **双生命周期声明式 `HarnessDescriptor` 标准接入规范**：
     - 所有内置与新增下行驱动统一经 `auriga-host::harness_adapter::descriptor::HarnessDescriptor` 声明式接入，明确区分 `DriverTrack`（`Native` / `StandardAcp`）、二进制发现规则（显式自定义非批处理路径 > 环境变量 > `PATH`）与双生命周期模型 `NativeLifecycle`：
       - `SharedServer`（对应 `NativeLifecycle::SharedServer`，如 `codex app-server`）：宿主机复用共享多路复用守护进程，外部列表/预览/线程操作走同一守护协程通道，支持全路由空置默认 `1800s` 自动休眠回收；
       - `SessionProcess`（对应 `NativeLifecycle::SessionProcess`，保守默认模型，如标准 ACP `agy`、`pi` 等）：活跃交互会话保持单根独立长连接，而 `external_sessions_list` / `external_session_preview` 只读查询采用“路径规范化后同键 `SingleflightGroup` 去重合并 + 单次查询完成即关闭子进程”策略，零后台只读常驻池；
     - 由驱动自身静态/动态声明 `HarnessCapabilities`（含 `models`、`permissionModes` 与各项超集开关）统一驱动 `SessionConfig` 控制面验证与前端工作台 UI 条件渲染。
  3. **前端能力驱动配置透传（禁止硬编码 CLI 标志）**：
     - 桌面工作台在 `NewSessionModal` 中仅根据选中驱动的 `HarnessCapabilities` 条件渲染模型与权限模式 `@kobalte/core` 选择器（如 `pi` 等声明 `permissionModes: []` 时隐藏选择器并在 `session_create` 传递 `permissionMode: null`）；
     - 初始默认权限由「设置 → Harness」按各驱动真实声明的 `permissionModes` 独立持久化 `defaultPermissionMode`（`harness-config.json`），新建会话时经 `resolveEffectivePermissionModeForHarness(configuredDefaultPermissionMode, capabilities)` 直接回填（未配置时回退驱动自身 `capabilities.defaultPermissionMode`，无 `permissionModes` 时传 `null`），移除跨驱动全局 4 档预设映射并严禁前端拼接任何驱动命令行参数。
- **影响**：
  - 全仓前后端彻底消除 `session_prewarm`、`host_concurrency_update`、`harness_circuit_reset`、并发上限门控与跨会话熔断逻辑，回归极简单向闭环；
  - 后续新增第三方 Harness 只需按 `HarnessDescriptor` + `HarnessDriverBackend` 三步注册，即可天然接入多端协同、空闲静默卸载（默认 `600s`）与工作台/移动端能力自适配。

## ADR-0027 桌面端移除首次启动模式引导与纯远程模式，统一默认直启本机宿主

- **状态**：已采纳（2026-12-08，取代 [ADR-0010](#adr-0010-桌面支持纯远程客户端模式) 并修订 [ADR-0022](#adr-0022-桌面首次启动二选一引导纯远程模式多节点连接池与方案-a-网络路由探活) 第 1 条）
- **背景**：此前桌面端在空数据目录首次启动时进入 `pending_mode_choice` 并弹出阻断式的「选择 Auriga 工作台启动模式」引导弹窗（`StartupModeDialog`），且同时维护了 `remote_only`、`OptionalLocalClientSlot`、`--mode` 参数与前端纯远程空态，增加了首次使用成本与双模式维护复杂度。
- **决策**：
  1. **恒定直启「本机宿主 + 多远程节点」**：移除 `DesktopStartupMode`、`PersistedStartupMode`、`CliStartupModeOverride`、`OptionalLocalClientSlot`、`desktop_select_startup_mode`、`desktop_enable_local_host` 与前端 `StartupModeDialog` / 纯远程空态卡片；`auri-desktop` 冷启动直接初始化存储目录与 `webview-profile/`、拉起或附着本机 `auri daemon`（`LocalOwner`）、初始化桌面设备密钥并自动连接已配对远程节点。
  2. **旧配置静默兼容与权限防回流**：保留 `DesktopClientConfig` 对未知字段的容忍策略，加载旧版包含 `startupMode` 的 `desktop_client.json` 时静默忽略该字段并完整保留 `remoteNodes`（回写时自动清理）；传入已移除的 `--mode` 参数直接返回退出码 `2`；`build.rs`、`capabilities/main.json` 与 `validate_capabilities_json` 当时收紧为 17 个桌面命令并显式拒绝旧启动模式权限回流。后续仅按 [ADR-0049](#adr-0049-windows-主窗口剪贴板只写权限) 增加剪贴板只写命令。
  3. **多节点与无头隔离保持不变**：`RemoteNodePool` 与 `handle_multinode_blob_request` 接收 `Option<Arc<DesktopClientSlot>>` / `Option<&DesktopClientSlot>`（生产恒传 `Some`，测试可传 `None` 验证孤立远端代理边界），保留全部 Direct TLS 1.3 SPKI 固定、2A 配对/审批/撤销、自连回环拦截、跨节点 `auriga-blob`、方案 A+ 四源探活重连及四级 `AccessScope` 裁剪。
- **影响**：
  - 全新空目录与历史目录用户打开桌面工作台均可直达三栏主界面；
  - `auriga-contract`、`auriga-remote-gateway` 与无头 `auri` 零 GUI 依赖边界完全不受影响。

## ADR-0028 Harness 管控六大核心理念、五条防跑偏原则与 [Lens-Harness] 审查靶点

- **补充**　[ADR-0044](#adr-0044-插件与-harness-缓存保护边界) 明确插件场景下如何区分正常任务开销与非必要的缓存失效。
- **修订**　[ADR-0037](#adr-0037-缺陷防复发随修复落实) 取代第 3 项中的复发计数与晋升机制。Harness 静态检查、专项审查和真实线缆验证继续执行。

- **状态**：已实现（2026-12-11，D1–D11 主体已随 `#421–#429` 与 `#428` 验收归档落地闭环；全部 Follow-up——`#460` 标准 ACP 按需单飞前置探测与缓存、`#461` Codex 风控分类透传/运行期覆写跨卸载保持/动态 `supported_efforts`、`#462` Harness 管控 CI 静态硬护栏与错题本闭环、`#420` ACP `url` 模式网页授权安全确认卡与未知反向请求只读诊断提示——均已于 `main` 闭环落地归档，Track-P3 `#419` 完成全量收口）
- **修订**：2026-12-10 完成全仓代码与长期规格 D1–D11 主体收口（清退 `DriverTrack::Auto`、`AURIGA_CODEX_DRIVER`、`AURIGA_CODEX_ACP_CMD`、`DEFAULT_CODEX_MODELS`、`-c thread_unload_delay_secs=5`；落地通用 ACP 默认引擎 + `DriverPluginRegistry`、冷启动按需发现与声明式 `customArgs` 防注入、分级保活 `1800s`/`7200s+LRU(8)`/守护 `1800s` 休眠、`TurnIdleWatchdog` 600s 内存软提示不强杀、审批 `availableDecisions` 原文盲透传、`<data_dir>/runtime/codex-attachments/` 30s 延迟清理与持锁启动扫孤儿、`harness_reload_env` 与白名单平滑换代）；并在 [Harness 管控原则](backend/harness.md) 第 2、5 条确立「看历史零唤醒、禁开机全量拉起风暴；新建会话与驱动配置按需单飞前置探测并缓存真实能力与模型列表」目标口径；同日 `#460` 完成通用标准 ACP 后端（`AcpBackend`）按需单飞 `initialize` 前置探测缓存、`30s` 世代冷却、`<data_dir>/runtime/acp-probe-cwd` 受控中立空目录、停机即时回收、白名单世代失效与同世代非降级合并落地；2026-12-11 随着 `#461`（Codex 细节增强）、`#462`（静态硬护栏）与 `#420`（ACP `url` 模式与只读诊断提示）合入归档，Track-P3（`#419`）全部完成收口；同日由 [ADR-0029](#adr-0029-多驱动插件化-spi-与-l2l3-方言内核拓扑分层治理) 将 L3 插件注册表、自描述钩子、共享内核与拓扑边界的静检硬护栏正式纳入 CI 架构守卫。
- **背景**：随着 Auriga 作为个人统一 Harness 控制面持续通过 Vibe Coding 演进，开发过程中容易出现“贴心补默认值”“私加 CLI 调优参数（如 `-c thread_unload_delay_secs=5`）倒逼卸载”“内置静态假模型名单兜底”“建连期或运行期暗中滑轨至通用 ACP”以及“看门狗长静默强杀健康进程或共享守护取消株连同进程健康会话”等问题。上述倾向会直接破坏原生 Harness 流程、打碎 Harness 本地线程缓存与大模型 Prompt Cache（KV Cache）。
- **决策**：
  1. **确立独立权威专题文档 [Harness 管控原则](backend/harness.md)**：沉淀总纲（「纯控制面与可观测桥接：外围治理、内核零侵入」）、六大核心理念（零干预原生流程、缓存一等公民、常规回合零覆写与 Observed/Override 物理分离、严禁私加非入口参数与暗改环境、能力驱动与诚实边界、外围与内核职责清晰二分）及五条 Vibe Coding 防跑偏原则。
  2. **收敛核心管控硬不变量**：废除私加非入口参数与静态假模型名单；对开放标识（如 `model`）仅做基础安全语法校验，把合法性最终裁决权交还底层 Harness；严格隔离观测态与显式覆写态，确保建态与常规回合未改项零覆写、`resume / load` 恢复仅更新 UI 观测态而绝不回环覆写；静态选路实行绝对二分，缺原生可执行文件直接报错引导而严禁暗中滑轨；活跃回合长静默仅发纯内存态软提示不强杀，且 `SharedServer` 单会话取消超期绝不株连同守护其他健康会话。
  3. **全链路接入 OpenSpec 门禁与校验器**：在 `AGENTS.md`、`openspec/config.yaml`、`openspec/role/{coder,tester,reviewer}.md`、Schema 模板及 `testing/suites/verify-suite.mjs` 全链路挂载 `[Lens-Harness]` 专项审查靶点与真实线缆级零覆写校验要求；同时保持 `docs/governance/pitfalls.md` 至 `docs/governance/hard-rules.md` 的三次复发晋升机制独立纯净。
  4. **过渡期分阶段推进**：本轮仅落地架构宪法与治理门禁，暂不改动 `crates/` 与 `clients/` 业务代码；后续以 `docs/architecture/backend/harness.md` 为标尺执行全仓冲突扫描并拆分为独立 OpenSpec 变更分批对齐，待实现与长期规格闭环后推进本 ADR 至 `已实现`。
- **影响**：
  - 全仓新增唯一权威文档 [docs/architecture/backend/harness.md](backend/harness.md)，并在 `overview.md`、`README.md`、`AGENTS.md` 与 OpenSpec 流程产物建立一致挂载与机器靶点校验；
  - 后续任何涉及下行 Harness 交互的 OpenSpec 变更须绑定 `[Lens-Harness]`，附带出站启动参数与线缆 JSON 对照表并覆盖常规回合零覆写线缆断言；存量代码冲突待后续专项变更逐项收口。

## ADR-0029 多驱动插件化 SPI 与 L2/L3 方言、内核、拓扑分层治理

- **状态**：已采纳（2026-12-11，随 `multi-driver-plugin-architecture` 重构落地）
- **背景**：在 [ADR-0023](#adr-0023-非对称混合双轨控制面与多方言驱动底座) 至 [ADR-0028](#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点) 的持续演进后，`crates/harness-driver` 顶层 `elicitation.rs`/`error.rs` 仍残留特定厂商方言结构体与判定逻辑；同时 `crates/node` 共享模块（`runtime.rs`、`storage_ops.rs`、`descriptor.rs`、`spi.rs`、`harness_guardrails.rs`、`probe_harness.rs`、`harness_adapter/mod.rs`）中分散了原生插件字面量清单、`sweep_orphan_codex_attachments`、`codex_daemon_idle_sleep_timeout` 与 `"codex-thread:"` 等特判，且 `acp_backend.rs`（~3.5k 行）与 `codex_app_server_backend.rs`（~5.7k 行）与 `blob_bridge.rs` 耦合了看门狗、子会话登记、附件校验与进程生命周期胶水，难以在不触碰宿主共享代码的前提下稳健接入更多原生驱动（如未来的 `pi --mode rpc` 或 `claude stream-json`）。
- **决策**：
  1. **L2 协议方言物理隔离**：将协议方言线型、解析与错误特征分别收口至 `crates/harness-driver/src/engines/{acp,codex_app_server}/{elicitation.rs,error.rs}`（`src/elicitation.rs` 与 `src/error.rs` 仅保留协议中立通用模型与 `lib.rs` 对外兼容重导出），禁止方言专属结构回流共用契约层。
  2. **L3 自描述插件注册表唯一事实来源（Single Source of Truth）**：
     - 独立 `harness_adapter/registry.rs` 承载 `DriverPluginRegistry`，由 `drivers::builtin_plugin_registry()` 与 `builtin_catalog_descriptors()` 唯一驱动目录顺序、动态跨轨前缀集合与 `HarnessRuntimeStore::ordered_harness_ids_in_order`；移除 `harness_guardrails.rs` 中的 `BUILTIN_HARNESS_IDS`，将 `descriptor.rs` 收窄为声明式 ACP 工厂 `declarative_builtin_descriptors()` / `declarative_descriptor_for()`；
     - 在 `HarnessDriverPlugin` 新增 `native_session_prefix()`、`on_host_start(&HostStartContext)` 与 `apply_host_options(&PluginHostOptions)`，在 `HarnessDescriptor` 新增 `native_storage_dir_spec()` 驱动 `storage_ops.rs`；宿主启动配置采用三态枚举 `SharedDaemonIdleSleepOverride::{Inherit, After(Duration), Disabled}`，驱动自行通过 `from_env_lookup` 无竞态解析环境变量，且 `runtime.rs` 与 `storage_ops.rs` 保持零插件字面量与零直接驱动导入。
  3. **协议中立内核构件 + 轻量拓扑组合边界（遵循“三次法则”）**：
     - 抽取纯组合层 `harness_adapter/kernel/{watchdog,approvals,subagents,attachments,lifecycle}.rs` 与 `harness_adapter/topology/{session_process,shared_server}.rs`，彻底物理删除 `blob_bridge.rs`、`watchdog.rs` 与单文件 `acp_backend.rs`/`codex_app_server_backend.rs`，拆为互不横引的 `drivers/acp/` 与 `drivers/codex/` 多子模块目录；
     - **取舍（闭包 helper vs. 泛型大模板/大 Trait）**：`topology/session_process.rs` 仅提供 `ResolvedSessionLaunch` 与 3 个接收闭包的普通 `pub(crate)` 函数（`resolve_session_launch`、`open_session_or_close`、`run_ephemeral_session_op`）消除单会话建连与短命操作重复停机回收胶水，避免引入 `ProcessTopology` 大 Trait；同样，`SharedCodexDaemon` 与 `AcpSessionPump` / `CodexSessionPump` 暂保持各自独立非泛型实现，待第二个同类共享守护原生驱动接入时再按真实共性抽取泛型 `SharedServer<D>` / `SessionPump<D>`。
     - **活跃回合等待边界（[#518](https://github.com/lindongfang/Auriga/issues/518)）**：`kernel/turn_wait.rs` 统一静默提示、待决交互和软取消宽限等待，超期时调用驱动提供的窄回调。`kernel/subagents.rs` 在委派事件成功入队后打开发布屏障。ACP 继续负责前台排空、v2 关联窗口及独占进程组回收，Codex 继续负责线程定序及超期会话的路由注销。协议终态与计时器同时就绪时，由各驱动按现有优先级选择。
  4. **CI 静态硬护栏守护物理隔离**：在 `crates/node/tests/harness_governance_rules.rs` 永久强制执行两条静态扫描（均附正负向注入自检）：
     - `host_sources_isolate_registered_native_plugin_literals`（零业务模块白名单，基于动态 `builtin_plugin_registry` 派生的字面量全仓扫描，仅豁免所属 `drivers/<id>/**` 与 `probe_harness.rs` 成对起止标记夹具区）；
     - `drivers_and_engines_never_cross_import`（拦截 `drivers/<x>` 与 `engines/<x>` 同层跨目录互引）。
- **影响**：
  - 全仓保持既有 7-Crate 单向依赖拓扑与 `auriga-contract` 零变更；
  - **新增原生下行驱动最小触点清单（New Native Driver Checklist）**：
    1. **L2 引擎（`crates/harness-driver/src/engines/<id>/`）**：实现纯下行 JSONL/RPC 状态机、`elicitation.rs`、`error.rs` 及编解码/多路复用单测，在 `crates/harness-driver/src/lib.rs` 导出公开类型；
    2. **L3 插件与后端（`crates/harness-runtime/src/harness_adapter/drivers/<id>/`）**：拆层实现 `HarnessDescriptor`（含 `native_storage_dir_spec()`）、`HarnessDriverBackend`（组合复用 `kernel/*` 与 `topology/*`）与 `HarnessDriverPlugin`（声明 `native_session_prefix()`，按需实现 `from_env_lookup`、`on_host_start`、`apply_host_options`），并同步补充跨进程模拟桩集成测试；
    3. **单点注册（`crates/harness-runtime/src/harness_adapter/drivers/mod.rs`）**：声明 `pub mod <id>;` 并在 `builtin_plugin_registry()` 注册唯一 `Arc<dyn HarnessDriverPlugin>` 实例——宿主共享层（`runtime.rs`、`storage_ops.rs`、`spi.rs`、`harness_guardrails.rs`、`harness_adapter/mod.rs`、`probe_harness.rs`）**零修改**，且前述两项 CI 静态硬护栏自动生效护航。

---

## ADR-0030 驱动能力六位细化声明、扩展会话/单轮选项模型与存活探针下沉

- **状态**：已实现（2026-12-12，Issue #498）
- **背景与问题**：
  - 既有 `HarnessCapabilities` 仅暴露模型、权限模式及 `effort/steer/fork/revert/review/diff/usage` 等高层特性，对交互审批（`interactive_approval`）、结构化询问（`elicitation`）、原生恢复（`native_resume`）、外部会话列举/只读预览（`external_sessions` / `external_preview`）以及图像附件（`image_attachments`）缺乏显式能力真值位，且面向未来异构驱动的可发现扩展选项（如 thinking budget、reasoning tokens、context window 等）缺少开放声明载体；
  - `HarnessPort::connection_health(&self, connection_id: &str)` 错误地以连接字符串路由到静态后端，导致始终返回固定 `Ready`，无法感知底层 stdio 管道、多路路由句柄或共享守护进程断连崩溃；
  - 控制面 `set_session_config` 仅返回单一 `ContractErrorCategory`，当标准 ACP `session/set_mode` 成功而紧随的 `session/set_model` 失败时，控制面无法得知已局部落地的维度，导致内存展示与 `SessionsSummary` Watch 出现虚高或漂移；
  - 异步进程派发与声明式描述符多处 `match` 分支均需在不破坏 POSIX 线程模型及 `Single Source of Truth` 的前提下收口。
- **核心决策**：
  1. **契约平滑演进（保持 46 变体枚举封闭）**：
     - 在 `HarnessCapabilities` 增设 6 个 `#[serde(default)]` 细粒度布尔位及 `option_descriptors: Vec<SessionOptionDescriptorWire>`（含开放 `SessionOptionScopeWire::{Session, Turn, Unknown}`、`choices`、`default_value`）；
     - `SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary` 增设 `#[serde(default)] session_options: BTreeMap<String, String>`；`SessionPromptParams` 与 `ExternalSessionPromptParams` 增设 `#[serde(default)] turn_options: BTreeMap<String, String>`。遵循 TS `exactOptionalPropertyTypes: true` 约束，可选字典在 TS 生成时映射为 `sessionOptions?: Record<string, string>`（不含 `| null`），并保持 `Debug` 输出脱敏计数值与 `32 条 / 64B 键 / 512B 值` 及四大保留键冲突强拦截；
     - 控制面对等于 `defaultValue` 的初始选项与单轮 `turnOptions` 执行自动剥离，保障常规操作与原生恢复绝对零隐式覆写；冷态未探测标准 ACP 绝不豁免未声明扩展选项。
  2. **存活探针下沉句柄 & POSIX 防提前 Reap 取舍**：
     - 彻底废弃 `HarnessPort` / `HarnessDriverBackend` 上的 `connection_health(&str)`，将其下沉至活跃句柄 `HarnessSessionHandle::connection_health(&self) -> HarnessConnectionHealth`；
     - ACP 句柄联合校验停机令牌与底层 `StdioPipeRuntime::is_alive()`（`stdin` 关闭标志 + 无侧效/无 reap `exit` 状态）；Codex 句柄联合校验会话停机、共享守护停机、当前 `SharedDaemonInstance::is_shutdown_started()` 及 `CodexThreadRouteHandle::is_connection_alive()`；
     - **取舍（非阻塞 EOF / 管道存活判定 vs. Unix `try_wait()`）**：在 Linux / macOS 上，`is_alive` 严格禁止调用 `ManagedProcessGroup::try_wait()` 提前 reap 子进程组长 PID，以避免在 `terminate_inner` 前触发操作系统复用 PGID 引发群组误杀不变量破坏；
     - **`auriga-proc-spawner` 常驻 4 OS 线程池（取代无界按需线程生成）**：将异步进程启动工坊收敛为 4 条永不退出的固定命名 OS 线程加有界队列，在控制瞬时拉起风暴同时永久护住 Linux `PR_SET_PDEATHSIG` 绑定在恒定存活线程上的安全性不变量。
  3. **局部 Config 落地同步（`SessionConfigApplyError { category, applied_patch }`）**：
     - `set_session_config(&self, patch: &SessionOptionPatch) -> BoxFuture<'_, Result<(), SessionConfigApplyError>>` 要求所有驱动在发往远端前最先拒收未声明的非空扩展选项（返回 `CapabilityUnsupported`）；若多维度顺序应用期间先步已落盘而后续步失败，通过 `applied_patch` 将已生效切片及时合入 `SessionActor` 内存快照并即时广播 `SessionsSummary` Watch，同步返回真实错误分类。
  4. **单数据源、按需演进门禁与前端去硬编码**：
     - `descriptor.rs` 提取 `BUILTIN_DECLARATIVE_DESCRIPTORS` 静态单数据源同时驱动 `declarative_builtin_descriptors()` 与 `declarative_descriptor_for()`；
     - **按需扩展边界门禁（严禁空骨架提前引入）**：明确将 `NativeLifecycle::TurnProcess` 枚举扩展及非 stdio/HTTP-SSE 服务传输（如服务式进程或持久化远端传输）列为「按需演进扩展点」，在无真实接入驱动落地前严禁在控制面或 `host` 引入未使用的空壳结构体或占位代码（`YAGNI`）；
     - 桌面前端集中导出 `FALLBACK_EMPTY_HARNESS_CAPABILITIES`、`formatHarnessDisplayName` 与 `selectFirstEnabledHarnessId`，清除全部非图标 `"codex"` 硬编码特判与全能回退，在 `ComposerDock` 按 `supportsImageAttachments` 前置拒图放行文档，并在 `DirectoryExternalSessions` 通过非阻断能力标识显隐护住未声明驱动的按需尝试行为。
- **影响**：
  - 全仓现有 7-Crate 架构依赖拓扑及 `auriga-contract` 对外向后兼容性零破坏（未知/旧端省略新字段安全反序列化）；
  - 客户端工作台对尚未就绪或离线节点严格遵循最小权限展示（默认门控保守全 `false`），彻底杜绝在无后端授权时虚亮高阶交互按钮。

---

## ADR-0031 跨版本的会话驱动归属与迁移

- **状态** 已采纳（2026-12-12，[#509](https://github.com/lindongfang/Auriga/issues/509)），尚未实现。后续 [#510](https://github.com/lindongfang/Auriga/issues/510) 只实施会话归属记录和校验，不做跨驱动迁移。
- **决策** 新旧驱动各用独立入口。宿主为新会话保存创建时的驱动和配置实例。原入口未变且编号仍有效时照常续聊。切换驱动、配置删除重建、原驱动不可用或旧记录归属不明时，拒绝续聊、派生和回退，保留本地查看和删除，跳过原生删除。
- **问题** 用户在同一工作区用 Pi 的标准 ACP 接口创建了会话 `42`。升级后，另一个接口也能找到 `42`。点「继续」时，怎样保证消息送到原来的对话？删掉自定义配置后用同名连接另一套存储，也会产生这种歧义。这是升级风险推演，尚无 Pi 实机事故结论。

### 现行规则与缺口

| 长期规格 | 已有保证 | 留给历史归属校验的问题 |
| --- | --- | --- |
| [control-store](../../openspec/specs/control-store/spec.md) | [控制库](../../crates/control-store/src/lib.rs) 当前为 v7。自 v4 起，非空原生 ID 按 `(workspace_id, harness_id, native_session_id)` 唯一，归档仍占键。 | [SessionRecord](../../crates/node/src/ports/control_store.rs) 未记录创建时的集成实例、驱动和原生 ID 命名空间。相同三元组可能先后代表两条对话。 |
| [acp-driver](../../openspec/specs/acp-driver/spec.md) | [宿主](../../crates/node/src/harness_adapter/mod.rs) 按当前目录静态选路，同版主 ID、别名和内置 ACP ID 不得冲突。[最长前缀检查](../../crates/harness-runtime/src/harness_adapter/spi.rs) 拦截明显错轨的 ID，裸 ID 交目标驱动校验。 | 目录和前缀只说明今天谁能接收。Pi、agy 来自内置目录，却走标准 ACP。`source`、移除权限、握手成功或能查到同号会话均无法证明历史归属。 |
| [session-execution](../../openspec/specs/session-execution/spec.md) | 已登记的本地历史分页不启动进程。外部预览调用驱动但不落库，外部续聊自动登记或复用。手动硬删除清理本地记录并尽力删除原生会话。 | [外部列表、预览与删除](../../crates/node/src/app/mod.rs) 和 [唤醒、派生与回退](../../crates/node/src/domain/session_hub.rs) 各有入口。只在恢复时检查会漏掉预览、热句柄回退及删除。 |

**不升级也可能遇到的情形** 用户通过自定义入口 `work` 在程序 A 创建对话，随后把这个入口的启动程序改成 B。原连接关闭后再续聊，[宿主按当前配置启动](../../crates/harness-runtime/src/harness_adapter/descriptor.rs)，[ACP 恢复请求](../../crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs) 仍携带 A 返回的编号。两边都用 ACP，前缀检查无法区分。B 即使报告找不到会话，也已收到了旧编号。只有当 B 把它认成另一条有效对话，才进一步产生串话或误删风险。

**已有的升级路径** 在 [`13883ac9`](https://github.com/lindongfang/Auriga/blob/13883ac9e7ce28ee7eda23f77a0ed0610dd9a299/crates/node/src/harness_adapter/mod.rs#L1345-L1372) 中，`codex` 可显式选择标准 ACP，驱动原样传回会话编号。[#457](https://github.com/lindongfang/Auriga/pull/457) 将其固定到原生轨。变更前后控制库都是 v6，不能用库版本反推某行的创建协议。[现有原生驱动](../../crates/harness-runtime/src/harness_adapter/drivers/codex/daemon.rs) 也会接收没有已知前缀的非空编号。这说明存在误投路径，不能据此推定已有用户受影响。

### 方案取舍

| 方案 | 收益 | 成本与局限 |
| --- | --- | --- |
| 只为不同协议分配独立的集成 ID | 现有配置和索引可沿用。保留 `pi`，候选原生入口另取 `pi-rpc`。 | 需要长期保留旧名称。无法识别自定义配置同名重建和存储更换，遇到歧义仍须拒绝。 |
| 只持久记录创建时的归属 | 能记录不同时间创建的会话各自应去哪里。 | 需升级控制库、管理实例生命周期。复用同一个入口还会让新旧配置和旧客户端请求难以区分，已被替换的驱动也无法凭记录恢复。 |
| **独立 ID 加持久绑定（采纳）** | 两个入口可并存，已登记会话按自己的绑定分别核验。 | 需要同时管理入口名称和持久身份。缺少证据的旧会话可能长期无法续聊。 |

工具名称（如 Pi）供人识别。`harnessId` 选择配置入口。[集成实例和原生 ID 命名空间](glossary.md) 分别说明「是哪次接入」和「编号在哪个范围内唯一」。驱动说明「用哪种协议解释这个编号」，需要区分通用 ACP 和具体原生插件，仅记录 `Native` 不足以区分多个插件。Auriga 的 `sessionId` 始终标识本地逻辑会话。

### 兼容判据与场景矩阵

通过现有权限检查后，先比较原驱动与当前入口解析出的驱动。只要驱动变了，继续对话、派生和回退立即终止，不探测两个驱动能否共享会话。同一驱动升级版本、修改显示名或调整默认权限均不等于切换驱动。

对于同一驱动，核对工作区、原配置实例以及原生编号的有效范围。插件别名须解析回原主项，前缀隔离仍然生效。如果原实例连续、编号在该范围内跨重启稳定且格式仍兼容，就按原驱动的实际能力恢复。无需所有驱动新增统一的会话库标识。仅有相同路径、参数或当前配置不足以证明被删除的实例仍在。不得读取凭据、解析厂商私有会话文件或向候选驱动发送旧编号试探。

下表的「拒绝」针对需要驱动的操作。宿主不为被拒请求启动进程、调用驱动、重发、改投另一轨或新建会话冒充恢复。本地查看和删除按下文单独处理。

| 场景 | 如何判定 | 操作结果 |
| --- | --- | --- |
| 同版新增名为 `pi` 的原生插件 | 与内置 ACP ID 冲突，现行注册规则已阻止发布。[`pi-rpc:`](../../crates/harness-runtime/src/harness_adapter/drivers/mod.rs) 仍是预留前缀。 | 保留 `pi` 的 ACP 入口。若将来另设 `pi-rpc`，先排除同名自定义配置或旧记录冲突，不覆盖或自动转换。 |
| 新增独立原生入口，原 ACP 入口仍可用 | 新入口没有改变已绑定的 ACP 配置，原编号仍有效。 | 旧会话继续使用原 ACP 入口，用户可另选新入口新建会话。 |
| 原来通过 ACP 保存 `pi / 42`，同一入口后来切到 Pi 原生驱动 | 即使两个驱动都认识编号 `42`，也已发生驱动切换。 | 旧会话续聊、派生、回退直接报错，不尝试新驱动或自动寻找其他 ACP 入口。 |
| 旧数据库只有裸 ID、带前缀的 ID 或空值 | 裸 ID 没有协议证据。前缀最多约束驱动，无法证明实例。空值表示没有记录原生 ID，无法据此证明从未执行。 | 缺证据的记录保留为归属未明，不自动补绑。旧空值不触发自动新建。新库已明确记录尚未首连的会话可按原绑定首次启动。 |
| 自定义配置移除后同名重建，或路径、参数、环境变化 | 重建产生新实例，即使配置逐字相同。就地变更须重验目标，单改显示名不改变身份。 | 新实例可新建，不能接管旧会话。仅在原实例连续、命名空间仍匹配时允许原路继续。 |
| 驱动停用、缺失、重启或重装 | 停用或缺失期间无法派发。重装后重新检查原实例、驱动兼容性及原生存储。 | 证据齐全可恢复。仅重装了同名程序、存储已重置或旧格式不再兼容时拒绝。原生驱动缺失也不走 ACP。 |
| 同机或跨机恢复备份 | [备份](../../openspec/specs/host-daemon/spec.md) 仅含 `control.db`，不含本机配置、厂商会话库、`transcript.db` 或附件。同机保留节点身份、跨机或丢密钥换身份均无法证明会话归属。 | 恢复后先重验目标，不能用备份覆盖后的记录自行证明连续性。仅展示能与本地会话对应的快照，缺失时如实提示，禁止从别处试读或把快照拼回提示词。 |
| 同工作区两条原生会话都叫 `42`，或同一对象有多个写法 | 独立命名空间可以重号。相同命名空间内，驱动按自身规则判断等价，例如 [Codex](../../crates/harness-runtime/src/harness_adapter/drivers/codex/daemon.rs) 可将 `42` 与 `codex-thread:42` 解为同一线程。 | 独立对象分别登记，等价对象不能重复认领。共享后端、不同入口或相同文本都不足以决定对象是否相同，无法消歧时拒绝。 |

### 操作边界

| 操作 | 归属检查与失败处理 |
| --- | --- |
| 本地查看和整理 | 按 `sessionId` 读取本机历史和子会话列表，允许已有权限内的重命名和不清理目录的归档。均不联络驱动。 |
| 恢复和续聊 | 显式恢复、空闲唤醒、排队输入出队及需建连的配置或审查请求均先核对绑定。根 `SessionActor` 串行裁决，原连接上的在途操作正常收尾。新派发不得借用旧连接或在校验后换到新配置。恢复返回其他对象时关闭新句柄，不覆盖旧绑定。 |
| 外部列举、预览和接管 | 列举仅访问选定的当前入口，只有唯一匹配时才回填 `registeredSessionId`。旧分页游标和并发查询结果不得跨实例复用。预览和 `external_session_prompt`（含不带消息的唤醒）在下行或登记前消除歧义。未登记的新对象按现行规则只读浏览、写时登记。只读查询不写两库。 |
| 派生与回退 | 创建隔离工作目录（Worktree）前先核对源会话，派生成功后为新逻辑会话单独绑定返回的原生 ID。回退的热句柄和冷连接执行相同校验，拒绝时不裁剪历史、不推进时间线代际。 |
| 归属不明、驱动切换、配置删除重建或原驱动不可用时删除 | 按 Auriga 的 `sessionId` 在会话所属宿主上删除本地记录、历史和关联附件，保留最小审计。跳过原生删除和原生归档，不向新旧驱动发送删除请求。例如从 ACP 切到 Pi 原生驱动后，原对话可能仍在 Pi 中。 |
| 原驱动可用且归属已证实时删除 | 沿用本地硬删除和尽力原生删除规则，原生失败不回滚本地删除。 |
| 工作目录清理 | 删除会话不自动删除项目文件。清理受管 Worktree 仍需用户单独勾选 `cleanupWorktree`，并满足原有目录归属、无共享兄弟会话和进程排空条件。 |

普通硬删除可能先删控制记录，清理 Worktree 时则可能先调用原生删除。两条路径都要在清理前确定删除范围。只删本地时，沿用会话停用、关闭订阅、排空写入与清理流程，原生删除调用次数为零。允许原生删除时，固定已核对的目标，并阻止同一原生对象被重新接管，直到删除或替代归档结束。

[现有删除结果](../../crates/protocol/src/responses.rs) 可以表达只删本地。成功时返回 `deleted: true`、`nativeDeleteAttempted: false`、`nativeDeleteSucceeded: false`。本地清理失败不得报告成功。原工作台（`4477b1b0:clients/apps/desktop/src/workbench/DesktopWorkbenchApp.tsx`）在命令成功后移除本地条目，未展示原生删除结果。现行 [Vue 会话操作](../../clients/apps/desktop/vue/actions/management.ts)能区别原生删除尝试失败，未尝试时只提示会话已删除。对未尝试的情况建议提示「已从此节点的 Auriga 删除，未尝试删除原生会话」。原生记录可能再次出现在外部会话列表中。

### 对存储、配置和公开协议的影响

以下是 #510 的实现约束。具体表结构、配置版本和事务接口在该变更的设计中确定。

1. **控制库** 在 `control.db` 保存会话归属。创建时先固定目标，无需启动进程。首次派发前记录已尝试，成功后在单写事务中核对原目标并补齐原生 ID。遇到崩溃或提交回执超时，先重查持久状态，结果未明时禁止当作尚未首连再次新建。外部登记、冲突重查和派生沿用同一判据。结构升级遵守 [只前进迁移](operations.md)，先在线备份，再单事务升级，失败回滚、保留备份并拒启，高版本库零写入拒启。升级保留旧行、原始 ID、归档和审计，不批量猜测归属。
2. **唯一索引** 对已绑定行按「原生 ID 命名空间、驱动规范化后的对象 ID」强制唯一。只有原生方保证按工作区隔离时才把工作区计入命名空间，操作时始终核对工作区。保留原始值供驱动使用，不通用剥前缀。旧三元组改作查找依据并对归属未明的非空旧记录保留唯一约束。新旧行可能指向同一对象时，在同一事务内拒绝冲突，不依赖可空列去重、不覆盖或合并旧行。内存实现、SQLite、新库及升级库保持一致。
3. **既有配置** 保留 [`harness-config.json`](../../crates/node/src/harness_guardrails.rs) 的合法名称、启用状态、程序、参数和权限设置。由宿主为每次接入分配不可复用的实例标识，控制库保存其有效性与移除记录。旧配置和自动发现项首次建立的身份只用于此后的登记。配置文件与控制库不能跨文件原子提交，移除或替换时先禁止旧实例接收新操作，双方匹配后再启用新实例。缺一侧、写入中断或备份回退时阻止误认。运行期进程换代计数不充当持久身份。
4. **公开协议** 沿用 [现有契约](../../crates/protocol/src/lib.rs) 的字段及权限，不改线上 Schema、客户端类型和下行报文。历史操作按 `sessionId` 取宿主绑定，客户端不能指定替代驱动。归属不兼容沿用 `CapabilityUnsupported`，存储不可用返回 `InternalUnavailable`。

**旧客户端的限制** 外部预览和接管按工作区、`harnessId` 和原生 ID 寻址。用户在 A 预览后尚未登记，另一端把同名配置换成 B。此时从旧预览发出的消息与刚选中 B 同号对话的消息可以完全相同，库中也可能一行记录都没有。已知入口被复用又无法区分请求来源时，两种请求都要拒绝。用户可改用独立入口。若要让客户端精确指明实例或发起迁移，须另行确认并按 ADR-0024 协商。

### 显式迁移与确认记录

控制库结构升级只增加记录和校验归属的能力，不改变旧会话的归属。#510 不提供自动或手动的跨驱动迁移。用户需要另一种驱动时，使用独立入口新建会话。将来如需开放显式迁移，须另立变更，先证明新旧原生对象能一一对应、目标兼容且未被占用，再评审备份、并发保护、失败回滚和逐项授权。当前决策不授权迁移任何真实会话。

| 设计取舍 | 确认结果 |
| --- | --- |
| 驱动切换后能否继续对话、派生或回退 | 用户已确认，三项均直接报错，不跨驱动尝试。 |
| 驱动切换后能否删除旧会话 | 用户已确认，允许删除 Auriga 本地记录、历史和关联附件，跳过原生删除。 |
| 是否为新旧驱动保留独立入口，并为新会话持久记录归属 | 用户已确认，两者并用。原入口未变且编号仍有效时照常续聊。 |
| 旧记录认不出来源、配置删除重建或驱动不可用时如何处理 | 用户已确认，保留本地查看和删除，接受部分升级前的会话无法续聊。 |
| 是否开放显式迁移 | 用户已确认，#510 只做归属校验，不做跨驱动迁移。 |

### #510 的实施顺序与验收依据

先用隔离测试重现跨版本风险。旧版通过 ACP 在工作区内创建编号为 `42` 的会话，保留控制库和本地历史。新版重启后让同名入口指向另一个也接受 `42` 的驱动。这样可以验证宿主是否在派发前拦截，避免把对方返回「找不到会话」误算为拦截成功。对照组使用已有明确绑定、原入口不变的记录。两组都用合成数据，无需接入真实 Pi 原生插件。

| 顺序 | 现有验收基础 | #510 需要补充的验证 |
| --- | --- | --- |
| 1. 保存归属 | [控制库 CSTR-007、CSTR-010](../../testing/suites/control-store/tests.md) 和 [备份恢复 DAEM-011](../../testing/suites/host-daemon/tests.md) | 覆盖空库、旧库升级和恢复备份。核对同号对象、配置删除重建和并发登记，确保新旧记录互不覆盖。 |
| 2. 校验每次派发 | [驱动隔离 ACP-066、ACP-084](../../testing/suites/acp-driver/tests.md) 和 [会话执行 SESS-015 至 SESS-017、SESS-022、SESS-023](../../testing/suites/session-execution/tests.md) | 分别记录两侧调用次数。归属不符时，恢复、续聊、外部预览、派生和回退都在下行前失败。对照组可按原能力恢复，切换后的入口也可正常新建。 |
| 3. 验证本地操作 | [历史与删除 SESS-013、SESS-018、SESS-028](../../testing/suites/session-execution/tests.md) 和 [原生删除 ACP-080](../../testing/suites/acp-driver/tests.md) | 先验证历史可读且零进程启动，再删除旧会话。核对本地记录、快照和关联附件已清理，最小审计保留，两个驱动的删除和归档调用均为零，同号新会话不受影响。 |

## ADR-0032 会话卸载与原生恢复能力

- **状态**　已实现。产品取舍见 [#513](https://github.com/lindongfang/Auriga/issues/513)，控制面与工作台分别随 #563（`04e5d6d1`）和 #566（`a6832f3d`）落地。下文保留决策时的实施计划，驱动归属校验的状态另见 ADR-0031。现行规则见[会话执行](../../openspec/specs/session-execution/spec.md#L107)与[工作台提示](../../openspec/specs/desktop-workbench/spec.md#L407)。
- **决策**：允许接入不支持原生恢复的工具。原会话仍在线就正常使用，所有会话沿用现有回收策略。原上下文释放后，用户再次发送时若工具不支持恢复，直接报错，提示用户手动新建。已保存的历史仍可查看。
- **背景**：[会话执行规格](../../openspec/specs/session-execution/spec.md) 要求卸载后透明唤醒。[ACP 驱动规格](../../openspec/specs/acp-driver/spec.md) 和 [ACP-061](../../testing/suites/acp-driver/tests.md#acp-061-acp-握手能力矩阵同世代跨会话隔离部分成功与零覆写) 允许当前连接既不能续接原会话（`resume`），也不能加载原会话（`load`）。原生会话 ID 只能标识恢复目标，历史可读也无法证明工具能找回上下文。

### 取舍与回收条件

| 方案 | 用户体验 | 资源代价 |
|---|---|---|
| 允许临时会话，照常回收（采纳） | 在线期间可连续对话，回收后可能需要手动新建 | 沿用现有预算，无额外常驻进程 |
| 拒绝接入无恢复能力的工具 | 避免使用后才发现无法续聊，但排除了可正常对话的工具 | 不占用这类会话的运行资源 |
| 对临时会话延长或取消空闲回收 | 能减少空闲造成的中断，仍无法抵御崩溃或重启 | 长期占用进程、内存和句柄，还可能推迟要求活跃会话归零的[宿主空闲维护](../../openspec/specs/host-daemon/spec.md) |

**进程寿命**按[现行策略](operations.md)管理。独立进程（`SessionProcess`）默认空闲 30 分钟后回收进程树。共享守护（`SharedServer`）上的会话默认空闲 2 小时后退订，热会话超过 8 个时优先淘汰最久未使用的空闲会话。退订只影响目标路由，守护全空置后的休眠另行计时。空闲计时设为 `0` 时关闭相应定时卸载。

定时卸载和容量淘汰均须由根会话的唯一执行体（`SessionActor`）串行复核。整棵会话树只要有正在执行的回合、待决审批、待答提问或排队输入，就不得自动回收。

**会话持久性**取决于工具能否在原连接失效后恢复同一个原生会话。共享进程仍在运行也可能已释放某条会话。下表的主动释放指卸载该会话的原生资源，不新增释放命令。关闭窗口、客户端掉线、退订时间线和普通归档均不代表原上下文已释放。

### 既有会话的行为矩阵

下表适用于已经建立过原生上下文、且通过 [ADR-0031](#adr-0031-跨版本的会话驱动归属与迁移) 归属校验的会话。归属不明时按该决策拒绝派发，不向其他驱动试探恢复。仅在宿主登记、尚未建立原生会话的新对话，首次输入仍可正常新建，即使工具不支持恢复。

| 能力或本次结果 | 空闲卸载 | 主动释放 | 工具进程崩溃 | 宿主重启 | 用户再次输入 |
|---|---|---|---|---|---|
| 未探测或证据不足 | 照常回收，不为回收启动探测 | 照常释放，能力仍未知 | 连接失效，恢复能力待核实 | 只读历史，按需核实 | 在线就复用，否则按原驱动握手后依下列结果处理 |
| 仅支持 `resume` | 照常卸载 | 释放原连接 | 下次执行时续接 | 按需续接 | 用原 ID 续接成功后发送一次 |
| 仅支持 `load` | 照常卸载 | 释放原连接 | 下次执行时加载 | 按需加载 | 用原 ID 原生加载成功后发送一次 |
| 两者都不支持 | 照常卸载，临时上下文结束 | 临时上下文结束 | 原上下文随进程丢失 | 历史可读，原内存上下文已失效 | 原连接还可用时正常发送，失效且确认不支持恢复时拒绝并提示新建 |
| 原本支持，本次恢复暂时失败 | 不额外保活 | 释放失败连接，保留原 ID | 保留原会话，报告实际故障 | 不自动重试或重发 | 本次报错，用户处理故障后可主动重试原会话 |

标准 ACP 恢复以本次真实握手为准，不能借用目录缓存或其他工作区的结果。两者都支持时优先 `resume`，仅在该方法不支持且已声明 `load` 时才用 `load`。超时、鉴权失败或断连不得触发换方法重试或切换驱动。进程在回合中崩溃时照常报告运行中断，结果不明时不得声称消息未发送。任何恢复或重连都不得自动重发输入。

### 错误与工作台提示

| 后端证据和错误 | 工作台反馈 |
|---|---|
| 原连接有效，或原生恢复成功 | 继续在原会话对话，不额外弹窗 |
| 已无可用原连接，恢复阶段确认两种方法均不可用，返回 `CapabilityUnsupported` | 在用户尝试续聊时提示「当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。」 |
| 恢复时超时或断连，如 `InternalUnavailable` | 提示此次恢复失败，保留原会话供用户主动重试，不宣告上下文永久丢失 |
| `HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted` | 分别提示登录、账号或服务限制、额度或速率限制，按实际原因处理后由用户重试 |
| 旧端缺字段、错误阶段不明或其他操作不支持 | 恢复能力保持未知或原有判断，按实际错误提示，不据此锁定会话 |

[旧版协议](../../openspec/specs/client-protocol/spec.md) 省略 `supportsNativeResume` 时仍按 `false` 解码。该默认值和冷态占位值都不能证明两种方法均不可用。成功协商后的标准 ACP 按对应版本解释，例如 v2 的 `session: {}` 支持续接。宿主负责判断失败发生在哪一步，通过现有 `CommandOutcome::Err` 的 `category` 和脱敏 `message` 返回结果。工作台直接展示提示，不解析文案或仅凭通用错误码判定失效。图片、配置等不支持也可能返回同一错误码。

### 规格衔接与验收范围

- **#515 会话执行**拟修订「人工交互会话空闲静默卸载、透明唤醒与每会话内存基线」，将透明唤醒承诺限定为可原生恢复的会话。重订阅只续接本地时间线，浏览历史不启动工具。需要继续执行时才按需恢复。快照干净、水位有效且无缺口时沿用原代际与连续轮次，脏关闭等仍按原规则换代并通知 `StreamReset`。扩展 [SESS-014、015、036](../../testing/suites/session-execution/tests.md)，覆盖行为矩阵、先订阅或先输入、并发防误回收及共享守护隔离。
- **驱动与输入**沿用 ACP-061。恢复旧会话时若握手确认两种方法均不支持，不发 `session/resume`、`session/load`、`session/new` 或 `session/prompt`。直接发送因恢复失败被拒时不认领临时附件、不写入新轮次。不得拼接展示历史或摘要回灌模型，不得把恢复返回的观测值转成配置覆写。
- **#520 工作台**按上表验证错误提示和旧节点兼容。恢复失败后只有用户主动新建才创建独立会话，不自动带入或发送原草稿，不改动旧历史。本决策不增加特殊保活、预警倒计时、持久化状态或公开协议字段。

## ADR-0033 桌面工作台重构采用 Vue 3

- **状态**　已采纳。按 [D-20](../plans/frontend-integration-prep/decisions-needed.md#d-20-立即清退-solidjs) 应用于唯一桌面入口。
- **背景**　工作台按原型分区迁移，需要将视图交互与可复用的状态规则分开验证。
- **决策**　桌面仅用 Vue 3，由默认构建输出 `dist/web`。预览为单独的开发构建，不进入桌面壳。保留严格 TypeScript、两包边界及跨内核检查。技术选型见[桌面前端架构](frontend/overview.md#1-技术选型)。
- **影响**　取代 ADR-0019 的原前端框架、组件、插件与独立脚本产物约束，保留宿主拓扑、安全边界和供应链要求。清退旧入口不取消整合验收和发布验收。工作台选型和本机偏好分别遵循 ADR-0048、0047。

## ADR-0034 Vue 工作台的操作、状态与后端通信边界

- **状态**　已采纳，适用于 Vue 工作台。
- **背景**　多个模块需要复用协议类型和投影。若同时开放原始传输端口，难以统一检查节点路由、订阅释放和出站覆写。
- **决策**　桌面包内的 `backend` 统一执行后端通信，复用协议客户端内核。`actions` 协调业务操作，`models` 管理状态和规则，`app` 按窗口装配实例并绑定事件，`services` 提供本地平台能力。详见[模块边界](frontend/overview.md#2-两包边界与目录)。
- **影响**　新增一层受限接口及相应依赖检查，允许独立替换传输进行测试。沿用现有协议、宿主裁决和授权范围，不增加工作区包。

## ADR-0035 桌面长期界面偏好由本机 Rust 宿主管理

- **状态**　已被 ADR-0047 取代。
- **背景**　SolidJS 工作台通过 WebView 的 `localStorage` 恢复部分偏好。切换入口时需要继承已有选择，并避免两个入口各自维护长期数据。
- **决策**　本机 Rust 宿主统一管理长期界面偏好，负责存储位置与格式、默认值、校验、版本迁移、并发写入、原子更新和损坏恢复。偏好属于本机桌面，即使按节点区分，也不随当前连接发往远程节点。业务配置和会话数据沿用各自的权威来源。
- **影响**　Vue 通过受限接口读取和提交偏好，只保留运行时投影与临时交互状态，见[界面状态归属与偏好恢复](frontend/state.md#界面状态归属与偏好恢复)。具体宿主接口、存储方案与旧数据迁移流程在实施前通过 OpenSpec 明确。本决策不新增协议字段或授予通用存储权限。

## ADR-0036 Vue 工作台配套技术选型

- **状态**　已采纳，适用于 Vue 工作台。
- **背景**　工作台需要共享低频状态、隔离高频时间线，并在三套主题下复用可访问控件。
- **决策**　采用[前端选型表](frontend/overview.md#1-技术选型)中的状态、样式、组件和虚拟列表方案，沿用 ADR-0033 至 ADR-0035 的模块和数据边界。
- **影响**　依赖版本、许可证、三平台兼容性与安全审查在引入时登记。生产入口按 ADR-0033，配套组件与样式按 ADR-0048。

## ADR-0037 缺陷防复发随修复落实

- **状态**　已采纳，局部修订 ADR-0028。
- **背景**　按复发次数晋升规则需要人工识别和维护同类事件，次数也无法体现单次缺陷的风险。
- **决策**　在修复和审查时依据根因与风险落实防复发措施，优先使用可复现的测试或自动检查。具体职责见 [AGENTS.md](../../AGENTS.md) 与 [OpenSpec 审查职责](../../openspec/role/reviewer.md)。
- **影响**　停止维护观察池与晋升清单，归档时取消计数核对。历史记录由 Git 保留，已有测试、安全边界和独立验收要求保持有效。

## ADR-0038 后端分层复用与扩展边界

- **补充**　[ADR-0045](#adr-0045-插件接入与模块职责) 明确驱动、业务扩展、独立客户端和工作台输入扩展的分工。
- **状态**　已采纳（2026-12-13），用于后端重构设计。当前运行行为与依赖门禁继续按已交付实现执行。
- **驱动与原生协议的职责划分**　按状态的唯一归属划分实现。平台提供受管进程和文件操作原语，协议客户端管理连接内的原生消息与路由，运行库管理实例、有效能力及会话绑定，控制面管理业务会话树和审批裁决。运行库内部接口复用 `harness-api` 的标准契约，第三方驱动无需实现宿主内部接口。具体分工与待迁移实现见[原生协议客户端的职责边界](backend/overview.md#原生协议客户端的职责边界)和[驱动运行库的职责边界](backend/overview.md#驱动运行库的职责边界)。保留 ADR-0023 的传输与方言分层，不改变原生交互、进程回收和授权规则。
- **启动监督的所有权**　原方案由各运行库实例持有独立监督池。后续[平台资源设计](../../openspec/changes/archive/2026-12-14-harden-platform-capabilities/design.md)将创建和回收线程归入进程级共享池，实例按自身责任范围关闭。预算和停机边界见[启动监督与实例责任](backend/platform.md#启动监督与实例责任)。
- **协议层命名**　现有 `auriga-harness-driver` 在目标架构中更名为 `auriga-harness-protocol`，目录为 `crates/harness-protocol`。名称突出原生协议客户端职责，便于与 `harness-api` 的驱动开发接口及 `harness-runtime` 的驱动注册和运行管理区分。保留仅依赖 `auriga-platform` 的工作区边界。
- **职责命名**　独立领域和应用入口优先使用简短的领域名或角色名，如 `protocol`、`extension`、`node`、`desktop`。同一领域有多个包时，用职责区分，如 `harness-api`、`harness-protocol`、`harness-runtime`。同类存储用 `control-store` 和 `transcript-store` 区分数据归属。保留 `remote-gateway`，明确只有远程网络接入经过该网关，统一准入仍归 `control-plane::ingress`。
- **背景**　宿主同时承担驱动运行、存储实现、工作空间操作和节点装配。直接提取现有适配器会让独立工具被迫引入控制面和数据库。移动客户端与飞书通知还需要复用连接能力，并遵循各自的授权范围。
- **决策**　采用[后端目标架构](backend/overview.md#4-分层复用与扩展边界)。保留单节点部署，按独立使用场景划分能力库。节点 SDK 与 `auri` 命令行共用一个 Cargo 包，外部应用通过客户端协议接入，宿主管理的扩展由独立框架协调。局部调整 ADR-0023 中的七包目标与运行适配层位置，保留 ADR-0013 的接口注入、ADR-0018 的包名规则和 ADR-0029 的驱动分层。
- **影响**　减少能力库对宿主的依赖，代价是需要维护跨包接口、类型转换与兼容性检查。本决策不新增角色、事件披露、第三方代码执行权限或数据写入权，不调整桌面入口与前端通信职责。
- **接口取舍**　区分 SDK 公开接口、受限扩展接口和内部装配端口。扩展框架通过宿主获得必要的受限操作，避免直接依赖整个平台库。新增包须说明独立使用者、稳定接口、可单独验证的用例和实际减少的依赖，并核对业务裁决与状态归属仍然唯一。
- **复用边界**　驱动开发者和测试替身需要独立实现接口，因此单设 `harness-api`。业务扩展接口先留在 `extension` 包内，以最小消费者的编译依赖验证隔离。两种角色分别注册，避免共享提供者身份导致隐式授权。节点 SDK 管理实例，应用统一通过授权连接访问业务。配置文件由节点侧适配，运行库无需依赖节点存储布局。

## ADR-0039 可信只读扩展的接收确认与持久化去重

- **状态**　已采纳（2026-12-13），仅决定交付边界，产品实现及验收另见阶段 8。
- **背景**　ADR-0038 将扩展分发与驱动执行隔离。只靠内存队列无法在节点退出后找回未确认投递，进程外业务结果也不受节点控制。
- **决策**　本机所有者显式授权随程序构建的可信扩展。控制面只向已授权接收者披露回合完成、回合失败和等待审批的状态及不透明标识。控制库按接收者记录授权和持久投递状态。框架对同一接收者的发布和调度去重，持久化接收确认后停止重试。外部服务是否处理成功由扩展负责。撤权清理对应积压并取消在途任务。
- **取舍**　每个扩展独立确认，慢接收者需要本地存储空间。接收与确认落库之间发生故障，仍可能以同一事件标识重新送达，扩展须按业务需要保证幂等。既有客户端回放、驱动和移动中继的授权及交付方式保持不变。

## ADR-0040 节点业务数据留在所属节点

- **状态**　已采纳，细化 ADR-0006 的多节点展示和 ADR-0035 的偏好范围。旧桌面入口的远程目录记录仍待调整。
- **背景**　桌面可以同时运行本机节点并访问多个远程节点。即使没有镜像数据库，把远程工作目录按节点编号写入本机偏好，也会在断开或撤权后留下副本。
- **决策**　各节点独立保存和裁决自己的业务数据。客户端按授权按需读取，多节点汇总限于内存。持久化和对外披露须有明确用途、接收方及字段范围，详见[数据权威边界](overview.md#3-核心领域对象与数据权威边界)。
- **取舍**　客户端重启后需重新向所属节点获取远程数据，离线时无法依靠本地副本浏览或修改。保留配对重连所需的最少信息。既有备份恢复、推送和扩展授权范围不变。

## ADR-0041 会话历史与执行记录的粒度及生命周期

- **状态**　已采纳为目标架构。实施范围见[展示历史设计归档](../../openspec/changes/archive/2026-12-14-refactor-transcript-store/design.md)。沿用 ADR-0017 的默认历史保留规则和 ADR-0040 的节点隔离边界。
- **背景**　回看会话需要了解工具执行过程、公开推理和文件变更。仅保留最终回复或截断后的预览会丢失这些信息。
- **决策**　所属节点按会话、回合、稳定条目和大载荷引用保存展示历史。工具输入和输出分开记录，区分公开推理文本与公开摘要，默认完整保留两者，普通历史精简不得移除。现有时间线卡片随历史管理，本阶段不建设用量统计。
- **采集与使用**　沿用 [ADR-0028](#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点)。历史存储只记录正常授权执行中已有的事实，允许记录缺失，不为补齐数据改变原生执行、输入、配置或缓存。历史不得用于重建续聊上下文。未来的独立分析须遵守 [Harness 历史使用边界](backend/harness.md#历史采集与独立分析)。
- **外部导入**　按[数据迁移规则](operations.md#1-数据结构迁移)分别记录创建来源、首次成功纳管时间和历史来源。远程访问不改变来源。未知来源或继承的历史不得自动认定为纯 Auriga 历史，分叉继承规则另行确定。外部导入会话整体排除在模型分析之外，范围见[历史采集与独立分析](backend/harness.md#历史采集与独立分析)。
- **取舍**　保留可追溯的工作过程会增加本机存储。采用无损压缩、节点内去重和工具详情限额控制成本。回退裁剪展示历史，不建立隐藏版本。彻底删除时清理会话关联记录和引用。此决策不启用定时清理，也不授权向模型发送历史。

## ADR-0042 统一节点服务与入站传输

- **状态**　已采纳。控制面四层与远程网关已迁入 Node，原生壳已归入桌面应用。局部调整 ADR-0018 的桌面目录、ADR-0021 的网关包隔离和 ADR-0038 的包划分。现行依赖门禁在替代检查通过前继续有效。
- **背景**　桌面界面与原生壳一起交付，移动 App 和飞书只需节点访问能力。当前[网关适配器](../../crates/node/src/remote_gateway_adapter.rs)还需要在装配后绑定控制面弱引用，混合了管理网关和接收入站请求两种调用方向。
- **决策**　采用 [Desktop、Client、Node 分工](overview.md#三个模块的职责)。桌面壳移入前端应用，保留 Cargo 工作区成员身份。通用节点访问由 Client 提供。将控制面和远程网关并入 Node，由运行时管理监听器，所有控制通道共用准入与业务入口。保留独立协议契约、节点 SDK 和 `auri` 入口。
- **依赖方向**　Client 与 Node 经协议互通，目标是两个 Rust 包在生产依赖图中互不可达。保留 ADR-0038 的节点 SDK 与 CLI 同包安排，管理命令使用本机通信所需的最小能力。共用的协议定义和平台原语各归下层，宿主数据布局归 Node。
- **取舍**　减少跨包回调和装配依赖，代价是需在节点内部验证[隔离边界](security.md#节点合包后的隔离目标)。公开协议、授权来源、远程默认关闭及会话定序保持不变。

## ADR-0043 控制库与展示库独立存储边界

- **状态**　已采纳。延续 ADR-0038 的存储包划分，明确 ADR-0042 的合包范围仅含控制面与远程网关。
- **决策**　保留 `auriga-control-store` 与 `auriga-transcript-store` 两个独立 Rust 包。两者在所属节点进程内运行，分别管理库内事务与迁移。Node 通过[存储端口与适配器](backend/overview.md#双库存储边界)组织读写和跨资源补偿。
- **取舍**　控制记录强调事务一致性，展示历史需要批量写入、缺口处理与大载荷回收。独立包便于分别验证，并保留 Node 生产代码不直接依赖 SQLite 的约束。代价是维护端口与存储记录之间的转换。优化重复映射时保留各自的数据语义、库格式、回执与备份范围。

## ADR-0044 插件与 Harness 缓存保护边界

- **状态**　已采纳（2026-12-14）。细化 ADR-0028 的缓存保护原则。
- **背景**　引用资料会增加输入 Token，执行新任务可能需要启动进程。仅凭这两种现象判断缓存受损，会把正常业务开销误判为插件干预。
- **决策**　允许插件扩展用户表达意图的方式和已获授权的业务流程，保持原生 Harness 执行机制稳定，避免非必要的缓存失效。以同一操作通过常规入口执行时的行为为参照，按[插件的缓存影响判定](backend/harness.md#插件的缓存影响判定)评估额外影响。
- **影响**　工作台、Node 和驱动评审分别核对缓存影响、原生执行、用户意图与授权范围。保留 ADR-0038、ADR-0039 的扩展边界，不改变现有插件权限、数据可见范围或产品行为。

## ADR-0045 插件接入与模块职责

- **状态**　已采纳（2026-12-14）。沿用 ADR-0038 的分层及 ADR-0042 的 Desktop、Client、Node 分工。
- **背景**　同一提供者可能同时提供驱动、通知和消息交互。若全部由扩展框架直接调用驱动、存储和会话内部接口，会重复实现业务裁决，并让无关功能共享权限和故障范围。
- **决策**　保留现有 12 个 Rust 包。按[插件接入分工](backend/overview.md#九类插件的职责分工)选择驱动接口、宿主管理的业务扩展、独立客户端或工作台输入扩展。允许统一管理入口，各项能力分别登记、授权和启停。Node 负责宿主装配与业务裁决，专业模块管理各自的资源和执行过程。
- **取舍**　宿主需要在不同接口间做适配，换取驱动、业务扩展和客户端各自独立复用。新增插件优先复用现有操作。接入方式不授予第三方代码执行、业务写入或数据外发权限，事件投递与缓存保护分别遵循 ADR-0039 和 ADR-0044。

## ADR-0046 节点独立交付与桌面合并安装

- **状态**　已采纳（2026-12-14）。沿用 ADR-0019、ADR-0027 的独立宿主与桌面附着方式，以及 ADR-0042 的模块划分。
- **背景**　服务器只需要后台节点。桌面用户希望一次安装即可使用本机节点，关闭工作台后仍能继续执行任务。
- **决策**　两种[运行形态](backend/platform.md#交付与运行形态)共用同一套 `auri`。节点可独立构建和部署。Windows 桌面安装包同时交付 `auri.exe` 和 `auri-desktop.exe`，两个程序分进程运行。Client 作为库供应用使用。
- **取舍**　节点可以脱离桌面运行，桌面用户无需另装后端。发行时要一并验证程序路径、身份核验和协议兼容性，升级时要处理仍在运行的节点。

## ADR-0047 桌面界面偏好由前端本地保存

- **状态**　已采纳。承接 `fc0232cf:docs/architecture/decisions.md` 中的 ADR-0042，取代 ADR-0035。此处的 ADR-0042 仍定义 Desktop、Client、Node。
- **依据**　Vue 源分支的用户决定和「Vue 前端本机偏好恢复」规格。项目未发布，无需迁入旧前端数据。Rust 壳没有界面偏好读写命令。
- **决策**　遵守 ADR-0040。仅阅读宽度、普通侧栏视图及可确认的本机最近工作目录存入当前 WebView 的 `localStorage`。按 [D-19](../plans/frontend-integration-prep/decisions-needed.md#d-19-仅交付-vue) 取消此前对旧入口记录的兼容读取。Vue 仅访问自己的偏好键，缺失或无效时按项采用默认值，不改动旧存储。远程路径、会话、草稿与凭据不落库。无需新权限或宿主接口。
- **影响**　仅共享同源存储的窗口可恢复这些值，最后成功保存者生效。恢复不回写，失败保留窗口选择并提示。主题、密度等仍按工作台规格处理。

## ADR-0048 Vue 工作台组件与样式

- **状态**　已采纳。按[整合决策 D-09、D-11](../plans/frontend-integration-prep/decisions-needed.md)修订 ADR-0036 的组件、样式与列表选型。生产入口与保留的宿主约束见 ADR-0033。
- **决策**　沿用已有语义 CSS、设计变量、Reka UI、WorkbenchIcon、Pinia 与独立时间线窗口。保留键盘、焦点和跨内核防线。只引入经过核查、构建或运行实际使用的依赖。
- **取舍**　不为匹配早期候选工具重写样式或替换流式索引。组件拆分、全局浮层与包体优化另议。

## ADR-0049 Windows 主窗口剪贴板只写权限

- **状态**　2026-12-24 用户批准。仅修订 ADR-0027 的桌面命令清单，保留旧启动模式禁令。
- **依据**　QA-FINAL-007 在 Windows 真实窗口复现。系统剪贴板被其他进程独占时，WebView2 的写入调用仍可正常返回，页面提示成功而内容未变。仅等待网页接口无法区分这次失败。
- **决定**　在原 17 个桌面命令上仅增加 `desktop_write_clipboard_text`。仅本地 `main` 窗口获 `allow-desktop-write-clipboard-text`，宿主只在 Windows 前台主窗口处理用户显式复制的纯文本，按 UTF-8 计最多 16 MiB。以系统写入结果反馈成功或失败。非 Windows 不开放此原生写入能力。
- **影响**　写入可覆盖系统原内容。界面负责确认用户操作和复制对象，宿主独立校验窗口、前台状态和长度。禁止隐式写入、读取剪贴板、通用插件授权及正文外泄。保留封闭 CSP、导航限制及节点协议。回退时须同步移除调用方、命令和授权，并恢复对应门禁。
