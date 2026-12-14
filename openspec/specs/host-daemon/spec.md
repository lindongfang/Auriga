# host-daemon Specification

## Purpose

定义 Auriga 跨平台无头守护宿主、`auri` 管理与应急命令行工具、结构化轮转脱敏日志以及 Milestone 1 单会话端到端闭环的对外可观察行为契约，涵盖数据目录选主、五步确定性停机、日志与诊断脱敏、崩溃脏恢复代际隔离、进程内协议测试闭环以及首次性能与资源质量基线验证。

## Requirements

### Requirement: 无头守护启动、选主锁与确定性五步停机

无头守护宿主启动时 MUST 按当前平台标准非特权用户目录校验权限、获取数据目录非阻塞独占锁（`host.lock`）并独占打开核心控制面库，在同一数据目录已有存活宿主时立即报错拒启而不损坏既有数据；持锁启动初始化阶段 MUST 同步安全清扫本实例 `<data_dir>/runtime/codex-attachments/` 中遗留的崩溃孤儿只读临时附件目录（不跟随符号链接，**绝不触碰本实例 `blobs/` 正本或其他并发独立 `--data-dir` 实例的活跃临时副本**）；宿主启动 MUST 优先完成核心控制面准备并绑定监听本机 Owner 通道，Unix 登录环境 `PATH` 快照采集 SHALL 在后台异步预热并在首个 Harness 启动或环境探测需要时按有界超时等待就绪，不得阻塞本机通道冷启动受理；宿主停机 MUST 严格按五步顺序退出并使受管进程组彻底归零。

#### Scenario: 守护启停选主互斥与停机后受管进程组归零

- **WHEN** 对同一数据目录先后启动第二个守护宿主，随后向存活宿主发送停机指令；并在同时运行两个独立 `--data-dir` 宿主实例期间（实例 B 持有活跃 `localImage` 临时图，实例 A 启动前在其自身 `<data_dir>/runtime/codex-attachments/` 预置只读孤儿残渣且保留 `blobs/` 正本）启动实例 A 时
- **THEN** 第二个同目录宿主 MUST 因 `host.lock` 争用立即失败退出而不破坏首宿主数据；实例 A 持锁启动后 MUST 自动解只读清空自身 `codex-attachments` 孤儿残渣且完好保留自身 `blobs/` 正本，同时实例 B 活跃 `localImage` 临时副本 MUST 毫发无损；首个宿主停机后受管进程组彻底归零

#### Scenario: 冷启动优先绑定监听并异步预热登录环境

- **WHEN** 无头守护宿主在登录 Shell 采集需要较长耗时（超过正常通道等待窗口）的环境中启动，客户端并发经本机 Owner 通道请求握手与状态查询，随后再拉起首个 Harness 或查询环境探测摘要时
- **THEN** 本机 Owner 通道 MUST 在登录 Shell 采集完成前即完成监听并响应握手与管理状态查询；后台登录环境快照采集 MUST 在首次拉起 Harness 前按有界超时收敛完成，超时时平稳回退过滤当前环境而不无限阻塞

### Requirement: `auri` 管理与应急命令行及环境诊断

`auri` 命令行工具 MUST 仅暴露管理与应急子命令组（`daemon`、`status`、`stop`、`doctor`、`storage` 等），严禁提供会话交互入口；`auri daemon start`（`--foreground` 或后台拉起）、`auri status` 与 `auri stop` MUST 经本机通道以 `LocalAdmin` 通信；`auri status` 与 `auri doctor` MUST 可见展示当前生效日志级别（`effectiveLogLevel`）与调高状态（`logLevelElevated`），高于默认 `info` 时附带风险提示；`auri doctor` MUST 在离线/在线输出环境、锁状态、通道地址、`PATH` 目录数、Harness 探测与只读存储账单（零密钥/原始 `RUST_LOG`/写库）。

#### Scenario: 通过 `auri` 启停查询无头宿主并输出脱敏诊断

- **WHEN** 启动无头守护宿主后依次执行 `auri status`、`auri doctor`（支持结构化 JSON 输出）与 `auri stop`（含在子命令中传入伪造会话交互指令的负向测试）时
- **THEN** `status` 与 `stop` SHALL 经本机通道完成状态回报与优雅停机；`doctor` MUST 输出完整环境探测摘要且不含任意环境变量值或密钥；非管理类的会话交互子命令 MUST 被立即拒绝

#### Scenario: 通过 `auri` 启停查询无头宿主并输出脱敏诊断与只读存储账单

- **WHEN** 启动无头守护宿主后依次执行 `auri status`、`auri doctor`（支持结构化 JSON 输出）与 `auri stop`，并在无头宿主停止且数据目录尚无快照库的离线状态下运行 `auri doctor --json`（同时验证传入伪造会话交互子命令的负向拒绝）时
- **THEN** `status` 与 `stop` SHALL 经本机通道完成状态回报与优雅停机；`doctor` 在线与离线均 MUST 输出完整环境探测摘要及存储账单/软水位诊断且不含任意环境变量值或密钥；离线缺失快照库时 `doctor` MUST 保持零建库零改写；非管理类的会话交互子命令 MUST 被立即拒绝

### Requirement: 结构化轮转脱敏日志与全链路敏感信息零泄漏

宿主运行时 MUST 初始化结构化日志并写入平台标准日志目录（按单文件大小与保留天数轮转，无头模式同步输出至标准错误）；解析过滤规则时 MUST 提取严格闭合枚举化的最大生效级别（`effectiveLogLevel`）与是否高于默认 `info` 的调高状态（`logLevelElevated`），严禁回显或透传原始 `RUST_LOG` 字符串与模块目标名；私钥、签名断言、能力令牌与环境变量密钥载体 MUST 统一输出脱敏占位符，提示词正文、工具参数与敏感路径在默认日志、公开错误及 `auri doctor` 输出中 MUST 严禁出现。

#### Scenario: 轮转日志与诊断输出的敏感样本零泄漏断言

- **WHEN** 在开启无头宿主并传入包含预设密钥样本的环境变量及包含预设敏感秘文样本的提示词执行完整会话与错误触发流程后，检索全部轮转日志文件、标准错误输出与 `auri doctor` 输出时
- **THEN** 日志文件按大小阈值自动轮转，且全部输出文本与诊断 JSON 中 MUST 零出现预设密钥样本与提示词秘文样本

### Requirement: 进程内单会话闭环、强杀脏恢复与 Milestone 1 基线达成

通过进程内双工通道装配宿主并在不新增工作区发布包的前提下，协议测试客户端 MUST 能够以完整本机所有权完成握手并驱动真实标准 ACP 子进程完成创建会话、流式输出、取消与正常重启原代续接；当运行中宿主或存储被模拟异常强杀导致会话残留在活跃脏表时，重启后再次订阅或恢复该会话 MUST 分配全新代际并下发 `StreamReset`，而未激活的干净冷会话 MUST 保持原代际续接；真实 Codex 端到端链路 MUST 通过原生 `codex app-server --stdio` 插件链路（可通过 `AURIGA_CODEX_APP_SERVER_CMD` 或 `PATH` 中的 `codex` 配置）验证（彻底废止已移除的 `AURIGA_CODEX_ACP_CMD`）；同时无头启动、流式增量延迟、空闲资源占用及停机回收耗时 MUST 满足 Milestone 1 性能与资源质量基线。

#### Scenario: 进程内单会话闭环、强杀脏恢复与真实基线实测

- **WHEN** 执行进程内协议测试客户端闭环（覆盖常规流式、强杀重启脏会话换代与干净会话保代、深层超 `120` 字节数据路径启动）并采集 Milestone 1 启动、增量延迟、空闲内存/CPU 与停机计时指标时
- **THEN** 脏会话 MUST 换新代际并下发重置帧、干净会话保持原代续接、深层路径本机通道正常建连；无头启动可连 ≤ `500 ms`、本机流式增量 p95 ≤ `50 ms`、空闲常驻内存 ≤ `50 MB`、空闲 CPU < `1%`、正常停机 ≤ `5 s` 且不响应子进程强杀回收 ≤ `10 s`

#### Scenario: 真实 Codex ACP 可配置适配器 L6 验证

- **WHEN** 在配置有有效 `codex`（或 `AURIGA_CODEX_APP_SERVER_CMD`）及本地认证的环境中执行真实 Codex 原生 `app-server` 单会话流式与子智能体闭环测试（当本地缺少适配二进制或未登录时记 `not-run`）时
- **THEN** 存在二进制与认证时真实 Codex 会话 MUST 经原生插件返回流式输出并在关闭时完整回收进程树；环境缺失时 MUST 如实报告受阻原因而不以模拟替身冒充通过

### Requirement: 宿主多端协同、持久化跨重启幂等与严格审批端到端闭环

顶层宿主运行时 MUST 将下行 ACP 驱动的反向权限请求桥接至控制面 `SessionActor`，将展示快照库的临时 `Blob` 租约能力适配注入控制面端口，并串联信任账本撤销断连广播与孤儿临时 `Blob` 周期清理任务；经进程内双工与受控多客户端连接装配真实无头宿主后，MUST 端到端贯通多客户端免顶号并发排队、并发抢批先到唯一生效、持久指令跨宿主重启幂等重放与最小审计核验，以及临时 `Blob` 暂存、转正与断连清理全流程。

#### Scenario: 宿主装配下的多客户端协同、跨重启持久幂等与严格审批闭环

- **WHEN** 启动装配真实控制面库、展示快照库与模拟交互式 ACP 审批子进程的宿主，先后模拟多客户端并发排队、发起带多选项权限请求并并发抢批、提交携带临时 `Blob` 附件的提示词、以及重启宿主后重放同一持久指令 `(clientId, requestId)` 时
- **THEN** 先到合法审批 MUST 唯一驱动 ACP 子进程继续执行并写入脱敏最小审计；跨重启重放持久指令 MUST 返回先前一致结果而不重复向 Harness 派发；断连未消费临时 `Blob` 被彻底清理且全部日志与审计零敏感正文泄漏

### Requirement: `auri backup` 一致性备份校验与终端强交互隔离恢复

`auri` 命令行工具 MUST 提供 `backup create`、`backup verify` 与 `backup restore` 管理子命令：创建备份时仅打包 `control.db` 并明确排除 `transcript.db` 与 `blobs/`，在无头宿主在线时经本机 `LocalAdmin` 通道触发专用写线程在线热备，离线时持有目录独占锁导出；校验命令 MUST 验证封包格式、SHA-256 摘要与 SQLite 完整性；恢复命令 MUST 拒绝无头宿主运行期间覆盖、**强制要求交互式终端真人输入精确确认词**（非交互终端一律拒绝且严禁提供跳过确认的 CLI 参数），并在隔离临时区校验与按需迁移后按本机节点密钥锚点区分“同机保留节点身份与既配对设备”及“跨机或原密钥缺失时重置全新 `nodeId` 并清空旧 `paired_devices`”。

#### Scenario: 在线/离线一致性备份创建、完整性校验、非交互拒恢复及同机与跨机恢复语义

- **WHEN** 分别在无头宿主在线与离线状态下执行 `auri backup create`、使用 `auri backup verify` 校验完整包与篡改包、在非交互管道终端调用 `auri backup restore`、以及在“同机原密钥锚点存在”与“跨机或丢失锚点”两种隔离环境中通过交互确认输入执行恢复时
- **THEN** 在线与离线备份均 MUST 生成不含 `transcript.db`/`blobs/` 的自包含一致封包；篡改包校验 MUST 明确失败；非交互终端恢复 MUST 立即拒绝且原数据库零字节改写；同机恢复 MUST 保留原 `nodeId` 与 `paired_devices` 记录；跨机或丢锚点恢复 MUST 生成全新 `nodeId`、更新锚点并彻底清空旧 `paired_devices` 记录

### Requirement: 本机 Owner 通道桌面程序核验准入与备选通道保留

守护宿主受理本机 Owner 通道连接时 MUST 核验对端操作系统用户与规范化可执行文件路径；仅当对端用户等于节点所有者、对端可执行文件路径匹配受托桌面程序标识且首帧客户端形态为桌面工作台时，宿主 SHALL 授予包含会话读写与审批资格的 `LocalOwner` 授权；对端为同用户非桌面可执行程序或未通过桌面路径核验时，宿主 MUST 最多授予 `LocalAdmin` 管理权限并拒绝全部会话读写与审批指令；对端属于受管子进程树时 MUST 直接断开；同时系统 SHALL 继续保留进程内双工通道作为桌面拓扑的备选接入路径，并清理移除实验性原型代码与临时特性开关。

#### Scenario: 本机通道按桌面路径核验区分 `LocalOwner` 与 `LocalAdmin` 并拒绝受管进程

- **WHEN** 分别由受托桌面可执行程序、同用户普通 CLI 或伪造声明为桌面形态的非桌面测试程序、以及受管子进程树内进程连接本机 Owner 通道并尝试发起握手与会话读写指令时
- **THEN** 受托桌面程序且自报桌面形态 MUST 获得 `LocalOwner` 授权；伪报桌面形态的非桌面程序 MUST 最多仅获得 `LocalAdmin` 且会话读写指令返回未授权错误；受管子进程树连接 MUST 在完成握手前被拒绝断开

### Requirement: `auri device` 管理与应急命令行及交互式指纹确认

`auri` 命令行工具 MUST 提供 `device list`（支持 `--json`）、`device approve` 与 `device revoke` 子命令；当无头守护进程在线时优先经本机 Owner 通道以 `LocalAdmin` 权限执行，离线时在持有数据目录独占锁前提下直接安全操作控制面存储；执行 `device approve` 时 MUST 严格校验标准输入为真实交互式终端、在终端明确输出目标设备标识、角色与由设备公钥计算得出的 SHA-256 指纹并要求人工键入精确确认词后方可执行，物理禁止提供跳过确认的 CLI 参数，非交互环境调用 MUST 立即拒绝且不得写入任何账本记录。

#### Scenario: 在线与离线执行 `auri device` 管理命令及交互式审批确认

- **WHEN** 分别在无头宿主在线与离线状态下执行 `auri device approve`（附交互式真实终端精确确认词）、`auri device list --json` 与 `auri device revoke`，以及使用非交互管道输入调用 `auri device approve` 时
- **THEN** 交互式确认后审批记录 MUST 原子写入持久化信任账本且通过 `device list` 可见；撤销后对应设备状态立即变更并在宿主在线时向其活跃连接广播 `Goodbye` 断连；非交互输入调用 `device approve` MUST 立即返回失败错误且账本零改动

### Requirement: 密钥保管诊断状态、账本篡改告警与真实密钥备份恢复衔接

无头宿主启动时 MUST 通过平台密钥保管原语加载或初始化节点 P-256 身份密钥，以其确定性派生 `nodeId` 与公钥指纹、为信任账本提供签名与启动验签能力，并默认接入真实 P-256 设备签名核验器（同时在未开启远程网关前仍保持零外部端口绑定）；`auri doctor` MUST 在线及离线输出节点密钥保护级别、降级标记、节点指纹与信任账本篡改记录数且零泄漏私钥材料；`auri backup restore` MUST 以真实节点密钥保管指纹取代占位锚点判定同机保活或跨机/丢密钥重置（生成全新节点密钥与 `nodeId` 并彻底清空旧 `paired_devices`）。

#### Scenario: `auri doctor` 密钥保护诊断与真实密钥驱动的同机及跨机备份恢复

- **WHEN** 启动装配真实密钥保管的无头宿主并执行 `auri doctor --json`，以及分别在“同机原节点密钥保留”与“跨机或原节点密钥丢失”两种场景下经交互终端确认执行 `auri backup restore` 时
- **THEN** `auri doctor` MUST 输出准确的密钥保护级别、降级标记、节点指纹与账本篡改计数且零泄漏私钥原文；同机恢复 MUST 保留原 `nodeId` 与通过节点公钥验签的 `paired_devices`；跨机或丢密钥恢复 MUST 生成全新节点密钥对与 `nodeId` 并彻底清空旧 `paired_devices`

### Requirement: `auri remote` 管理命令行、强交互开启确认与宿主停机排空集成

`auri` MUST 提供 `remote status | enable | disable | pairing-code`、`device pending` 及 `device approve --request-id <ID>` 子命令。`auri device approve` MUST 互斥区分 `--request-id` 在线审批与既有 `--device-id --role --pubkey` 手动审批。`auri remote enable` MUST 仅在真实交互式终端回显监听地址、TLS 模式与 SPKI 指纹并人工键入确认词后开启（禁止跳过参数，非交互立即拒绝）。无头宿主停机 MUST 同步关闭远程网关、发送 `Goodbye(HostShutdown)` 并排空。

#### Scenario: 强交互开启远程网关、获取配对码、审批待审请求与热关闭/停机排空

- **WHEN** 在非交互管道终端调用 `auri remote enable`（含喂入确认词的管道测试），随后在真实交互式终端执行 `auri remote enable` 并精确确认、运行 `auri remote status --json` 与 `auri remote pairing-code --json`，在线提交待审后通过 `auri device pending --json` 与交互式 `auri device approve --request-id <ID>` 批准（同时校验混传 `--request-id` 与 `--device-id` 参数、缺参、离线调用 `--request-id` 拒绝以及既有 `--device-id --role --pubkey` 手动审批模式正常），再执行 `auri remote disable` 与 `auri stop`（含存在活跃远程 WSS 会话与共存本机连接时的停机测试）时
- **THEN** 非交互 `auri remote enable` MUST 立即失败退出且不监听任何外部端口，CLI 参数面 MUST 物理不包含 `--yes`/`--force`；`auri device approve` 混传两组参数、任一组参数不完整或离线使用 `--request-id` MUST 返回参数/状态错误并退出，同时既有 `--device-id` 手动审批在线与离线模式保持兼容；交互确认后网关 MUST 立即绑定端口开启服务且 `status`/`pairing-code` 输出准确指纹与配对信息；在线审批后配对设备可立即连入；`auri remote disable` 与宿主五步停机均 MUST 向所有活跃连接发送 `Goodbye(HostShutdown)` 并完整排空释放端口，且所有日志与诊断输出零泄漏密钥、JWS 与配对令牌

### Requirement: 无头宿主空闲期周期性快照存储微步自愈与下行安全隔离

无头守护宿主 MUST 在受生命周期取消令牌管理的后台维护调度中，按可配置冷却周期检查当前活跃会话状态；仅当控制面活跃会话计数归零时，宿主 SHALL 在不阻塞异步事件循环的前提下触发展示快照库的有界微步空闲维护（增量页回收与 WAL 截断），并在收到宿主停机信号时立即确定性取消退出而不遗留后台任务；同时宿主共享的 `Blob` 下行安全读取端点（服务桌面协议与远程附件旁路）MUST 放行未压缩的内联提取光栅图像附件切片读取，并对仅用于内部压缩正文存储的文本外置前缀予以隔离拒绝读取。

#### Scenario: 活跃期间跳过、空闲归零自动触发自愈、停机取消及下行端点前缀隔离

- **WHEN** 装配真实存储与控制面的无头宿主先后处于“存在活跃会话”与“会话卸载归零后等待一个短维护周期”两种运行状态（随后执行确定性停机），同时通过共享 `Blob` 下行读取入口分别请求提取落盘的 `cm-*` 图像字节区间与内部压缩存储的 `tz-*` 文本外置标识时
- **THEN** 存在活跃会话期间宿主 MUST 跳过存储自愈维护；当活跃会话归零经过维护周期后宿主 SHALL 自动完成有界空间自愈且停机时维护任务按时退出零残留；共享 `Blob` 读取入口对 `cm-*` 图像 MUST 返回正确魔数 MIME 与 `206 Range` 字节切片，对内部 `tz-*` 标识 MUST 隔离拒绝返回未找到

### Requirement: 本地配置驱动的可选后台自动冷态折叠与安全并发调度

无头守护宿主 MUST 支持从数据目录 `<data_dir>/auriga.toml` `[storage]` 节读取分层冷态折叠与纯提示性软水位配置，其中后台自动冷态折叠 MUST 默认关闭（`auto_compact_enabled = false`），全部间隔与阈值配置 MUST 经下限钳制与防溢出校验；当用户显式开启后台自动冷态折叠时，受宿主生命周期取消令牌管理的后台任务仅在控制面活跃会话计数归零（`active_sessions == 0`）且不存在活跃脏会话时方可执行超期归档会话与超期完结子代理的无损过程折叠，绝不触发自动淘汰，且在收到宿主停机信号时 MUST 立即确定性取消退出而不遗留后台任务。

#### Scenario: 默认关闭自动折叠、显式开启后仅空闲归零按超期阈值触发及停机取消

- **WHEN** 分别验证默认配置（未开启自动折叠）的宿主在空闲等待后不改写历史、以及在 `<data_dir>/auriga.toml` 显式启用 `[storage] auto_compact_enabled = true` 并设置超期天数后观测宿主先处于活跃会话期跳过折叠、待会话空闲卸载归零后于调度窗口内自动完成冷态过程折叠（同时保留全部 L0 对话与超期内条目）并执行确定性停机时
- **THEN** 默认配置下冷态历史 MUST 保持原样不被后台改写；显式启用时活跃会话期间 MUST 跳过自动折叠，空闲归零后仅超期目标过程条目被自动折叠且停机时后台调度立即退出零残留

### Requirement: 跨权限存储账单脱敏、冷态瘦身控制面准入与 `auri storage` 维护命令

控制面与宿主运行时 MUST 按连接权限裁决存储指令：`LocalOwner`、`LocalAdmin` 与经授权的 `RemoteClient` 允许调用 `storage_stats` 与 `storage_compact_cold`（其中 `RemoteClient` 视图下 MUST 脱敏隐匿宿主机本地绝对路径），`RemoteNotifier` MUST 一律拒绝；扫描已知外部原生目录时 MUST 跳过符号链接、应用有界深度与条目上限并仅作软水位提示；`auri storage stats` 与 `auri storage compact` MUST 在线走本机 Owner IPC、离线持非阻塞目录独占锁执行并在锁冲突时拒绝并发写库。

#### Scenario: 跨权限账单路径脱敏、`RemoteNotifier` 拦截、防符号链接循环及 `auri storage` 在线离线锁边界

- **WHEN** 分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 发起 `storage_stats` 与 `storage_compact_cold` 调用（含外部原生目录内构造符号链接循环与超软水位阈值条件），并随后分别在宿主在线、宿主离线与第三方已持有目录锁状态下运行 `auri storage stats` 与 `auri storage compact` 时
- **THEN** `RemoteNotifier` 的两项请求均 MUST 返回未授权错误且零修改存储；`RemoteClient` 收到的 `storage_stats` 响应 MUST 脱敏隐匿宿主机本地绝对路径并正确返回软水位告警；原生目录扫描 MUST 在跳过符号链接循环与有界上限内安全收敛完成；`auri storage` 在线时经本机 IPC 返回结果，离线独占无锁时安全完成只读统计或加锁冷态瘦身并释放锁，遇其他宿主持锁时 MUST 立即报错拒绝并发改写

### Requirement: `auri doctor` 与宿主 `host_doctor` 的三内置驱动声明式诊断与即用即关探测

`auri doctor` 与 `host_doctor` MUST 基于 `DriverPluginRegistry` 与声明式配置索引输出纯接线及能力诊断（不含并发/熔断冗余字段）；本地 `harness-config.json` 持久化声明式字段，支持声明式项移除（内置返 `removed: false`）与 `harness_reload_env`；`--probe-acp` 与 `--harness` 有界单次探测并立即回收进程树，全程零泄漏秘文或参数。

#### Scenario: `auri doctor` 在线/离线输出三内置驱动诊断、`--probe-acp` 即用即关与零凭据泄漏

- **WHEN** 在配置指向仓库模拟可执行桩、注入包含合成秘文哨兵的环境变量与含历史并发字段的旧版 `harness-config.json` 后，依次触发 `harness_config_update`（含声明式集成与 `customArgs`）+ `harness_reload_env` + `auri backup create`、离线/在线 `auri doctor --json`、在发生 `401`/`403`/`429` 错误后执行 `auri doctor --probe-acp --json` 与 `host_doctor`，并扫描全部输出、数据库与 `auriga.log*` 日志时
- **THEN** 落盘 `harness-config.json` 兼容保留并正确更新声明式字段且备份归档不混入本机绝对路径；离线与在线诊断准确反映已集成原生插件与声明式 ACP 驱动且无并发或熔断冗余字段；`harness_reload_env` 仅允许本机管理调用（远程返回 `Unauthorized`），递增环境修订号并使后续新子进程继承新环境；`--probe-acp` 仍正常执行单次有界握手并返回 `acpProbeOk: true` 后立即回收子进程树；全部诊断、数据库与日志中合成秘文与敏感命令行参数出现次数严格为 `0`

#### Scenario: 真实 `agy acp` 官方二进制可配置 L6 探针

- **WHEN** 在本地单租户环境显式配置已登录官方 `agy` 可执行入口并执行标记为真实驱动的 L6 端到端探针（当本地缺少 `agy` 二进制或认证时记录 `not-run`）时
- **THEN** 存在官方 `agy` 与认证时会话 MUST 完成真实 ACP 握手与流式输出并在关闭时彻底回收子进程树；环境缺失时 MUST 如实记为 `not-run` 并说明缺口而不以模拟替身冒充通过

### Requirement: 推送绑定脱敏展示、HPKE 日志脱敏与无头端到端加密提醒闭环

`auri device list`（含人类可读文本与 `--json` 输出）MUST 脱敏展示已配对客户端的推送绑定就绪状态及受管目标计数摘要，绝不暴露原始 HPKE 公钥或可关联真实设备身份的敏感路由细节；宿主结构化脱敏工具 `redact_sensitive_text` MUST 覆盖 `hpkePublicKeyB64` 等新增密钥/公钥键名模式；装配真实控制存储、签名信任账本、Direct TLS 1.3 远程网关与多客户端连接的无头宿主 MUST 端到端支持真实 `RemoteClient` 绑定登记、双 `RemoteNotifier` 作用域隔离接收、桌面工作台（`LocalOwner`）抢批引发 `alert -> silent` 状态跃迁、客户端/中继撤销即时停发断连及全目录日志脱敏零泄漏。

#### Scenario: `auri device list` 脱敏展示与无头多端 HPKE 摘要全链路验收

- **WHEN** 启动装配真实存储、密钥保管与 Direct TLS 1.3 远程网关的无头宿主，分别通过 `RemoteClient` 注册 HPKE 推送目标、由两台 `RemoteNotifier` 订阅 `WatchTopic::AttentionDigest`、经 `LocalOwner` 与 `RemoteClient` 触发待决审批并由桌面端抢批关闭、随后撤销设备与执行跨机恢复，并运行 `auri device list --json` 及扫描全目录轮转日志与诊断输出时
- **THEN** `auri device list` MUST 准确输出脱敏绑定标记与计数而不含原始 HPKE 公钥或敏感凭据；目标中继 MUST 收到 `alert` 与随后的 `silent` 定长 HPKE 密文并可由真实客户端私钥解密核验；非目标中继与无关流式增量期间零帧下发；全目录日志、诊断与错误输出 MUST 零泄漏 HPKE 公钥/私钥及提示词正文

### Requirement: 本地模拟协议探针宿主隔离边界与确定性剧本

`auri` MUST 提供本地模拟协议探针宿主命令 `auri probe`，复用真实守护装配、控制面状态机、信任闸门、工作区沙箱适配器与 Direct TLS 1.3 网关并注入零凭据确定性探针后端；`auri probe` 默认 MUST 创建隔离临时目录（含只读小文件与超 `128 KiB` 样本）并停机清理，默认仅监听 `127.0.0.1:0` 且输出单行脱敏就绪 JSON；探针后端 MUST 声明 `HarnessCapabilities` 与运行时 `session_config_update` 能力，覆盖常规流、主子审批、`Failed`、`StreamLagged`、外部会话、`PlanChecklist`、多题 `Elicitation` 与工作区源码读取。

#### Scenario: `auri probe` 启动隔离、安全绑定校验、确定性剧本响应与确定性停机回收

- **WHEN** 分别验证① 试图向 `auri probe` 传入非回环监听地址（如 `0.0.0.0:0`）而未显式允许非回环标志；② 在未配置任何 AI 凭据或外部 Harness 二进制的纯隔离环境下不指定外部数据目录启动 `auri probe` 并读取其标准输出就绪 JSON，随后通过就绪 JSON 中的短期配对码完成设备 2A 配对并在同一节点分别演练常规提示词、`[PROBE_SUBAGENT_APPROVAL]` 子审批剧本、`[PROBE_FAIL]` 异常失败剧本、`[PROBE_LAG]` 超缓冲连续流触发 `StreamLagged`、外部原生会话列表与预览请求、`[PROBE_PLAN_CHECKLIST]` 任务清单渐进更新与回放、`[PROBE_ELICITATION]` 多题结构化提问挂起与单次裁决继续/取消、`session_config_update` 模型与权限切换，以及基于 `workspace_dir` 发起 `workspace_files_list` 与 `workspace_read_file`（覆盖 `<= 128 KiB` 内联与 `> 128 KiB` `ws-*` Blob 旁路读取），最后触发停机信号或 `host_shutdown` 时
- **THEN** 未获显式许可的非回环地址绑定 MUST 在启动阶段立即报错拒绝；正常启动的 `auri probe` MUST 在无需任何外部 AI 凭据下返回完整脱敏就绪 JSON（绝不暴露私钥原文，`scenarios` 完整列出全部已注册剧本）并创建隔离硬件开关关闭的数据环境与示例工作区文件；全部确定性协议剧本（含 `PlanChecklist` 与多题 `Elicitation` 挂起/裁决及 `session_config_update`）MUST 通过真实控制面、沙箱与网关精确驱动对应事件、单次裁决屏障、`StreamLagged` 历史补齐与内联/Blob 源码读取；收到停机指令或中断信号后宿主 MUST 确定性释放监听端口、目录锁并彻底清除自建临时探针目录

### Requirement: 模拟外部移动端、推送中继与桌面端三方协同及并发抢批总验收闭环

基于真实无头宿主运行时与模拟探针后端的端到端系统 MUST 支持 `LocalOwner`、`RemoteClient` 与 `RemoteNotifier` 三方同连同一宿主节点：活跃会话期间提交输入 MUST 遵循 `SessionActor` 免顶号串行排队（且排队出队派发失败时控制面 MUST 同步更新异常关注状态）；对同一待决子审批并发抢批 MUST 先到唯一生效并触发 `RemoteNotifier` 按 `alert -> silent` 下发经客户端真实 HPKE 私钥验真的定长加密信封；设备撤销 MUST 同步级联清理与断连，全目录日志与错误输出 MUST 零泄漏敏感凭据。

#### Scenario: 三方同连免顶号排队、并发抢批 `alert -> silent`、`StreamLagged` 与日志全链路零泄漏

- **WHEN** 经控制面单元测试验证排队出队派发失败同步异常关注状态并核验 `PushTargetRecord` 调试脱敏后，启动隔离 `auri probe` 节点并由 `RemoteClient`（绑定 `RemoteNotifier`）与 `LocalOwner` 三方同连，依次演练① `LocalOwner` 与 `RemoteClient` 交错输入验证免顶号串行排队；② 触发 `[PROBE_SUBAGENT_APPROVAL]` 生成 `alert` 摘要经真实 HPKE 私钥解密验真后由双端并发抢批裁决并解密 `silent` 消角标信封；③ 演练 `[PROBE_LAG]` `StreamLagged` 恢复与 `[PROBE_FAIL]` 异常 `alert`；④ 撤销设备与停机后全量扫描日志与错误输出时
- **THEN** 控制面单测与三方协同全程 MUST 无死锁、无丢消息、并发抢批严格互斥（先到成功、后到明确报错且无虚假 `alert`）；`RemoteNotifier` 仅接收所属作用域定长 `450` 字符密文且客户端私钥正确验真；慢流恢复与撤销断连按规范收口；停机回收后全目录日志与错误输出中预设提示词、HPKE 公私钥及紧凑 JWS 出现次数严格为 `0`

### Requirement: 工作区沙箱只读文件检视、按需 Git 变更统计与自适应内联加 Blob 源码读取

无头守护宿主 MUST 为已登记会话提供严格受限于其规范工作区物理根目录的只读文件检视与源码读取：控制面校验 `ClientReadToken` 并解析可信工作区路径；宿主沙箱拦截路径穿越、外链逃逸、`.git` 目录、二进制及超 `512 KiB` 大文件；文件列表通过无 Shell 受管 `GIT_OPTIONAL_LOCKS=0` 有界采集变更统计，施加变更优先有界截断确保控制帧 `< 256 KiB`；源码读取按 `<= 128 KiB` 内联或短期只读 `ws-*` Blob 旁路返回（防越权认领并纳入过期 GC），全程日志零泄露路径与正文。

#### Scenario: 沙箱防穿越、外部软链与 Junction 逃逸、`.git` 屏蔽、体积与二进制拦截及权鉴隔离

- **WHEN** 分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 发起 `workspace_files_list` / `workspace_read_file`，并构造 `../` 路径穿越、绝对路径、`.git/config` 内部路径、指向工作区外部目标的符号链接与目录 Junction、悬空软链、超过 `512 KiB` 的文本文件以及包含 `NUL` 字节或非合法 UTF-8 的二进制文件时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；不存在或并发硬删除会话 MUST 返回 `InvalidRequest`；所有路径穿越、外部软链/Junction 逃逸、悬空软链与 `.git` 路径 MUST 被拦截拒绝而不泄露外部文件内容；超 `512 KiB` 文件 MUST 返回 `exceedsSizeLimit: true` 且不读取全文；含 `NUL` 或非 UTF-8 文件 MUST 返回 `isBinary: true` 且不返回文本正文

#### Scenario: 按需无 Shell 受管 Git 变更统计、非 Git 安全降级、重型目录过滤与变更优先有界截断

- **WHEN** 针对包含 `Added`、`Modified`（含增删行数）、`Deleted` 文件及重型目录（`.git`、`node_modules`、`target`）的 Git 仓库（含无 `HEAD` 空仓库与含中文/空格路径）、非 Git 普通目录以及超出列表条目或字节预算的超大工作区调用 `workspace_files_list`（分别覆盖 `changedOnly: true/false` 与 `pathPrefix` 过滤）时
- **THEN** Git 仓库 MUST 返回准确变更类型与 `additions`/`deletions` 统计并自动跳过重型构建目录；非 Git 目录 MUST 安全降级为普通深度受限文件列表（`changedOnly: true` 返回空列表）；超出预算的超大工作区 MUST 100% 优先保留变更文件并仅截断未变更背景文件且置 `truncated: true`，经线协议帧编码后的实际响应字节数 MUST 严格低于 `256 KiB` 硬上限

#### Scenario: `<= 128 KiB` 内联与 `128..=512 KiB` 短期只读 `ws-*` Blob 旁路、共享下行读取、越权隔离、自动 GC 与零日志泄露

- **WHEN** 分别读取小文本文件（`<= 128 KiB`）、单份或双份各 `220 KiB`（`includeBase: true` 合计 `440 KiB`）大文本文件及已删除文件（`includeBase: true`），随后经共享 `Blob` 下行读取入口读取生成的 `ws-*` 标识，客户端尝试对 `ws-*` 调用会话附件认领或释放，到期后运行宿主的过期 Blob 清理并扫描全程内存/轮转日志时
- **THEN** 小文件 MUST 内联返回且零 `ws-*` 落盘；大文件与双份大文本 MUST 写入 `ws-*` 短期只读 Blob 并返回 `contentBlobId`/`baseContentBlobId`（对应内联字段为 `None`、控制帧远低于 `256 KiB`），已删除文件返回空当前文本与 `HEAD` 基线；共享下行读取端点 MUST 正常返回 `200 OK`、`text/plain; charset=utf-8` 与逐字节一致原文；客户端尝试转正或释放 `ws-*` MUST 被拒绝且客户端断连清理不得误删 `ws-*`；TTL 到期后清理任务 MUST 彻底回收 `ws-*` 并使后续读取返回 `NotFound`；全部 `tracing` 日志与公开错误中 MUST 零出现预设敏感工作区路径与源码正文

### Requirement: 宿主机受控只读直接子目录浏览与 `~` 家目录路径展开

宿主平台层 MUST 支持 `~` 与 `~/...`（含 Windows `~\...`）本机用户主目录前缀展开（不展开 `~otheruser`），并将展开能力接入跨平台 `canonicalize_workspace_path`（同时服务目录浏览与 `session_create`），同时提供零弹窗跨平台根目录枚举；无头守护宿主装配的 `HostWorkspaceFsAdapter` MUST 实现 `host_list_directories` 受控直接子目录浏览：缺省路径定位宿主主目录或可用根目录，仅枚举直接子目录并经元数据探测 `.git` 标记（兼容标准仓库目录与 Worktree `.git` 文件），绝不读取任何文件内容、绝不拉起外部子进程，并受条目数、扫描数与 `< 256 KiB` 帧预算封顶且全程日志零泄漏。

#### Scenario: 宿主 `~` 展开、直接子目录与 `.git` 标记枚举、四角色权限边界及日志零泄漏

- **WHEN** 在跨平台路径单元测试及装配真实 `HeadlessHost` 的宿主集成测试中依次执行：① 检验 `expand_tilde_path`、`canonicalize_workspace_path`（对 `~`、`~/...` 与普通/无效路径）及 `list_host_root_dirs`；② 构造包含标准 Git 子目录、Worktree `.git` 文件子目录、普通子目录、隐藏目录及含敏感正文普通文件的测试根目录，分别以 `LocalOwner`、`RemoteClient`、`RemoteNotifier` 与 `LocalAdmin` 调用 `host_list_directories`（覆盖缺省 `path: None`、`~` 路径、普通文件路径、不存在路径与控制字符路径）及 `~` 路径下的 `session_create`；③ 停机并扫描全目录 `tracing` 轮转日志时
- **THEN** 路径规范化与 `session_create` MUST 正确将 `~` / `~/...` 展开为规范物理路径（`~otheruser` 不误展开）；`host_list_directories` 对合法目录 MUST 仅返回非隐藏优先的直接子目录并准确标记标准/Worktree `isGitRepo`，绝不返回普通文件或 `.git` 自身，对不存在、文件目标或含 `\0` 路径 MUST 返回 `InvalidRequest`，对 `RemoteNotifier` 与 `LocalAdmin` MUST 返回 `Unauthorized`；停机后日志目录中敏感目录名与文件内容正文出现次数 MUST 严格为 `0`

### Requirement: 宿主机受控单层目录创建、跨平台名称校验与安全错误映射

无头守护宿主装配的 `HostWorkspaceFsAdapter` MUST 实现 `host_create_directory` 受控单层目录创建能力：规范化并校验 `parentPath`（支持 `~` 与 `~/...` 展开）为已存在物理目录，严格拦截空名/纯空白、`.`、`..`、路径分隔符（`/`、`\`）、`\0`/控制字符、跨平台非法字符（`< > : " | ? *`）、尾部点或空格、超长名（`> 255` 字节）及 Windows 保留设备名（`CON`、`PRN`、`AUX`、`NUL`、`COM1`–`COM9`、`LPT1`–`LPT9` 含扩展名形式），仅使用非递归单层创建原语创建子目录（绝不做隐式跨层递归创建，绝不拉起外部子进程），并将重名已存在与无写入权限准确映射为脱敏中文错误，同时在全链路 `tracing` 日志与错误文案中保持敏感路径与目录名零泄漏。

#### Scenario: 宿主受控单层目录创建、非法名与重名/只读拦截、四角色鉴权、联动建会话与日志零泄漏

- **WHEN** 在单元测试及装配真实 `HeadlessHost` 的宿主沙箱集成测试中依次执行：① 由 `LocalOwner`（覆盖绝对路径与 `~/<tmp>`）和 `RemoteClient` 调用 `host_create_directory` 创建单层子目录，随后调用 `host_list_directories` 与 `session_create`；② 提交空名/空白、`.`、`..`、`a/b`、`a\b`、`bad\0name`、`bad:ads`、`CON`/`nul.txt`/`COM1`、尾部点或空格、超长名称、已存在同名目录、同名文件占位、不存在父目录、普通文件充当父目录及（非 root Unix 下）只读父目录请求；③ 分别以 `RemoteNotifier` 与 `LocalAdmin` 通道调用 `host_create_directory`；④ 停机并全量扫描轮转 `tracing` 日志目录时
- **THEN** 合法单层创建 MUST 成功返回规范化的 `{ path, name, parentPath }`，新建目录立即可被 `host_list_directories` 枚举并可用于 `session_create` 启动会话；所有非法目录名、非法父目录、重名冲突与只读父目录 MUST 被精确拒绝、不在磁盘产生越界或多层目录且返回对应脱敏中文提示；`RemoteNotifier` 与 `LocalAdmin` MUST 返回 `Unauthorized` 且磁盘零创建目录；停机后轮转日志目录中敏感父路径与新建目录名哨兵出现次数 MUST 严格为 `0`

### Requirement: 驱动配置读取失败拒启与保存后启动失败隔离

宿主 MUST 仅将不存在的 harness-config.json 作为全新目录处理。已有配置不可读或损坏时 MUST 保留原文件并拒绝整个节点启动，错误不得包含配置内容。新配置已保存后首次驱动启动失败 MUST 单独报告失败并保留已保存配置，旧实例 MUST 继续使用自己的快照。

#### Scenario: 配置读取失败后修复重试

- **WHEN** 节点启动时配置不存在、可读且兼容、已有但不可读或解析失败，再修复失败项并重试
- **THEN** 仅缺失按首次启动处理，兼容配置正常加载，读取或解析失败时不开放节点服务、不覆盖原配置并释放目录锁，修复后可以重新启动

#### Scenario: 保存成功后新实例启动失败

- **WHEN** 活跃实例运行期间提交新配置，首次按新配置启动驱动失败，随后重启节点
- **THEN** 配置保存成功与驱动启动失败分别可见，不回滚已保存配置，不打断旧实例或覆盖其快照，重启读取已保存的新配置

### Requirement: 工作区 Git 受管执行与故障降级

宿主 MUST 对文件查询和工作树操作统一实施本机受管子进程身份检查、限时和限量执行，停机时拒绝新启动并排空在途进程组与管道。文件检视 MUST 在 Git 不可用时保留授权范围内的普通文件访问。

#### Scenario: 两类 Git 操作受管且有界退出
- **WHEN** 文件查询或工作树命令运行期间子进程尝试连接本机 Owner 通道，随后发生超时、输出溢出、后代持管或宿主停机
- **THEN** 宿主 MUST 在握手前拒绝受管连接，禁止采信截断的机器输出，有界回收整个进程组和管道，停机完成后无在途或迟发 Git 命令

#### Scenario: 查询失败保留普通文件与独立行数降级
- **WHEN** 对普通目录、Git 缺失或仓库探测及状态查询失败的工作区分别请求完整列表与仅变更列表，或仅行数统计失败
- **THEN** 清单不可用时宿主 MUST 返回有界普通列表或仅变更空集并标记不可用，仅统计失败时 MUST 保留成功取得的变更类型且不伪造行数

### Requirement: 实例启动范围关闭与收束

宿主 MUST 在五步停机开始时原子关闭本实例启动范围，在第三步核清本范围所有在途启动、受管进程组与未完成文件处置，确认归零后才进入存储排空和释放目录锁。

#### Scenario: 停机与提交及迟到结果竞争

- **WHEN** 等待容量、提交、排队、创建、投递、接管或回收时开始停机
- **THEN** 唤醒等待者并取消排队项，关闭前已受理的请求计入本实例，关闭后拒绝提交和新接管。迟到结果受监督回收，已接管组由连接关闭。超时或失败仍保留责任与锁并反馈未完成

#### Scenario: 运行中及停机期间的实例回收恢复

- **WHEN** 当前实例在运行中或停机期间有已接管组或未接管交接槽回收失败
- **THEN** 宿主 MUST 按实例自动分批、限时并退避恢复两类仍具安全处置依据的失败资源，记录分路尝试、实际结果与未完成状态。身份未确认时禁止重试。等待者超时或退出不终止恢复责任，确认归零前保留目录锁，故障消失后无需测试或调用方直接触发平台重试

#### Scenario: 共享启动池的独立宿主

- **WHEN** 两个数据目录的实例共享启动池且其中一个关闭
- **THEN** 仅等待关闭实例的资源，另一实例的在途、后续启动和已运行进程不受取消或全池停机影响。持锁启动清扫仅限本实例确认归属的当前及旧版孤儿，保留活跃回合、其他实例与永久附件
