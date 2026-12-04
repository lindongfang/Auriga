# host-daemon Delta Specification

## ADDED Requirements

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
