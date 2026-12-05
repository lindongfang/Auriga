## MODIFIED Requirements

### Requirement: `auri` 管理与应急命令行及环境诊断

`auri` 命令行工具 MUST 仅暴露管理与应急子命令组（`daemon`、`status`、`stop`、`doctor`、`storage` 等），严禁提供会话创建、提示词输入、流式查看或权限审批入口；`auri daemon start`（默认经平台分离原语后台拉起无头宿主并经本机通道以 `LocalAdmin` 探测就绪，或经 `--foreground` 在前台直接运行宿主主循环）、`auri status` 与 `auri stop` MUST 通过本机 Owner 通道以 `LocalAdmin` 权限与无头宿主通信；`auri doctor` MUST 在本机离线或在线状态下汇总操作系统与架构、数据与日志目录就绪状态、锁状态、本机通道地址、生效检索 `PATH` 目录数、目标 Harness 可执行文件探测状态以及纯只读节点存储账单与软水位提示（不含环境变量值、密钥正文或自动改写/新建存储文件）。

#### Scenario: 通过 `auri` 启停查询无头宿主并输出脱敏诊断

- **WHEN** 启动无头守护宿主后依次执行 `auri status`、`auri doctor`（支持结构化 JSON 输出）与 `auri stop`（含在子命令中传入伪造会话交互指令的负向测试）时
- **THEN** `status` 与 `stop` SHALL 经本机通道完成状态回报与优雅停机；`doctor` MUST 输出完整环境探测摘要且不含任意环境变量值或密钥；非管理类的会话交互子命令 MUST 被立即拒绝

#### Scenario: 通过 `auri` 启停查询无头宿主并输出脱敏诊断与只读存储账单

- **WHEN** 启动无头守护宿主后依次执行 `auri status`、`auri doctor`（支持结构化 JSON 输出）与 `auri stop`，并在无头宿主停止且数据目录尚无快照库的离线状态下运行 `auri doctor --json`（同时验证传入伪造会话交互子命令的负向拒绝）时
- **THEN** `status` 与 `stop` SHALL 经本机通道完成状态回报与优雅停机；`doctor` 在线与离线均 MUST 输出完整环境探测摘要及存储账单/软水位诊断且不含任意环境变量值或密钥；离线缺失快照库时 `doctor` MUST 保持零建库零改写；非管理类的会话交互子命令 MUST 被立即拒绝

## ADDED Requirements

### Requirement: 本地配置驱动的可选后台自动冷态折叠与安全并发调度

无头守护宿主 MUST 支持从数据目录 `<data_dir>/auriga.toml` `[storage]` 节读取分层冷态折叠与纯提示性软水位配置，其中后台自动冷态折叠 MUST 默认关闭（`auto_compact_enabled = false`），全部间隔与阈值配置 MUST 经下限钳制与防溢出校验；当用户显式开启后台自动冷态折叠时，受宿主生命周期取消令牌管理的后台任务仅在控制面活跃会话计数归零（`active_sessions == 0`）且不存在活跃脏会话时方可执行超期归档会话与超期完结子代理的无损过程折叠，绝不触发自动淘汰，且在收到宿主停机信号时 MUST 立即确定性取消退出而不遗留后台任务。

#### Scenario: 默认关闭自动折叠、显式开启后仅空闲归零按超期阈值触发及停机取消

- **WHEN** 分别验证默认配置（未开启自动折叠）的宿主在空闲等待后不改写历史、以及在 `<data_dir>/auriga.toml` 显式启用 `[storage] auto_compact_enabled = true` 并设置超期天数后观测宿主先处于活跃会话期跳过折叠、待会话空闲卸载归零后于调度窗口内自动完成冷态过程折叠（同时保留全部 L0 对话与超期内条目）并执行确定性停机时
- **THEN** 默认配置下冷态历史 MUST 保持原样不被后台改写；显式启用时活跃会话期间 MUST 跳过自动折叠，空闲归零后仅超期目标过程条目被自动折叠且停机时后台调度立即退出零残留

### Requirement: 跨权限存储账单脱敏、冷态瘦身控制面准入与 `auri storage` 维护命令

控制面与宿主运行时 MUST 按连接权限裁决存储指令：`LocalOwner`、`LocalAdmin` 与经授权的 `RemoteClient` 允许调用 `storage_stats` 与 `storage_compact_cold`（其中 `RemoteClient` 账单响应 MUST 脱敏隐匿宿主机本地绝对路径），`RemoteNotifier` MUST 一律拒绝；扫描已知外部原生目录时 MUST 跳过符号链接、应用有界深度与条目上限并仅作软水位提示；`auri storage stats` 与 `auri storage compact` MUST 在线走本机 Owner IPC、离线持非阻塞目录独占锁执行并在锁冲突时拒绝并发写库。

#### Scenario: 跨权限账单路径脱敏、`RemoteNotifier` 拦截、防符号链接循环及 `auri storage` 在线离线锁边界

- **WHEN** 分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 发起 `storage_stats` 与 `storage_compact_cold` 调用（含外部原生目录内构造符号链接循环与超软水位阈值条件），并随后分别在宿主在线、宿主离线与第三方已持有目录锁状态下运行 `auri storage stats` 与 `auri storage compact` 时
- **THEN** `RemoteNotifier` 的两项请求均 MUST 返回未授权错误且零修改存储；`RemoteClient` 收到的 `storage_stats` 响应 MUST 脱敏隐匿宿主机本地绝对路径并正确返回软水位告警；原生目录扫描 MUST 在跳过符号链接循环与有界上限内安全收敛完成；`auri storage` 在线时经本机 IPC 返回结果，离线独占无锁时安全完成只读统计或加锁冷态瘦身并释放锁，遇其他宿主持锁时 MUST 立即报错拒绝并发改写
