## ADDED Requirements

### Requirement: `auri doctor` 与宿主 `host_doctor` 的 `agy` 诊断与合规部署检测

`auri doctor` 命令行工具与在线控制面 `host_doctor` 诊断 MUST 默认涵盖 `codex`、`pi` 与 `agy` 三类内置 Harness：离线及在线状态下报告二进制发现状态、已启用状态、配置并发上限与当前活跃进程数、熔断器状态及原因，以及本地单租户 vs 远程/无头节点环境下的 BYOK 合规建议（当宿主已开启远程网关或处于无头远程部署模式时，针对 `agy` 上报推荐商业 API Key 通道提示）；`auri doctor --probe-acp` 仅在非熔断态下以有界超时执行单次 ACP 握手探测并立即回收子进程树（熔断态跳过探测）；所有诊断文本与 JSON 输出 MUST 严禁泄漏任何环境变量值、凭证路径或秘文。

#### Scenario: `auri doctor` 在线/离线输出 `agy` 诊断、熔断跳过探测与零凭据泄漏

- **WHEN** 在配置有 `agy` 模拟二进制且注入包含预设密钥样本的环境变量后，分别在宿主离线状态、在线正常状态（含远程网关开启与关闭对比）及 `agy` 处于熔断开启状态时执行 `auri doctor --json`（含 `--probe-acp`）与控制面 `host_doctor` 时
- **THEN** 诊断报告 MUST 准确输出 `agy` 二进制探测结果、并发配额、熔断状态及随远程网关状态切换的部署建议；熔断态执行 `--probe-acp` MUST 跳过子进程拉起；全部输出文本与 JSON MUST 零出现环境变量值或任意秘文样本

#### Scenario: 真实 `agy acp` 官方二进制可配置 L6 探针

- **WHEN** 在本地单租户环境显式配置已登录官方 `agy` 可执行入口并执行标记为真实驱动的 L6 端到端探针（当本地缺少 `agy` 二进制或认证时记录 `not-run`）时
- **THEN** 存在官方 `agy` 与认证时会话 MUST 完成真实 ACP 握手与流式输出并在关闭时彻底回收子进程树；环境缺失时 MUST 如实记为 `not-run` 并说明缺口而不以模拟替身冒充通过
