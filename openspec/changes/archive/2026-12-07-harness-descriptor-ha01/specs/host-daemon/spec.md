## ADDED Requirements

### Requirement: `auri doctor` 与宿主 `host_doctor` 的三内置驱动声明式诊断与即用即关探测

`auri doctor` 命令行工具与在线控制面 `host_doctor` 诊断 MUST 默认涵盖 `codex`、`pi` 与 `agy` 三类内置 Harness：基于声明式 `HarnessDescriptor` 统一报告二进制发现与启用状态及能力矩阵，本地 `harness-config.json` MUST 仅原子持久化 `{ enabled, customProgram }`（兼容性线上契约字段统一回填安全默认值 `circuitState: Closed`、`activeProcesses: 0`）；`auri doctor --probe-acp` 对已启用且二进制就绪的驱动 MUST 以有界超时执行单次握手探测并立即回收子进程树，全程输出严禁泄漏环境变量值或秘文。

#### Scenario: `auri doctor` 在线/离线输出三内置驱动诊断、`--probe-acp` 即用即关与零凭据泄漏

- **WHEN** 在配置指向仓库模拟 ACP 可执行桩、注入包含合成秘文哨兵的环境变量与含历史并发字段的旧版 `harness-config.json` 后，依次触发 `harness_config_update` + `auri backup create`、离线/在线 `auri doctor --json`、在发生 `401`/`403`/`429` 错误后执行 `auri doctor --probe-acp --json` 与 `host_doctor`，并扫描全部输出与 `auriga.log*` 日志时
- **THEN** 落盘 `harness-config.json` 仅包含 `{ enabled, customProgram }` 且备份归档不混入本机绝对路径；离线与在线诊断准确覆及 `codex`/`pi`/`agy` 三内置驱动并恒报 `circuitState: "closed"`、`activeProcesses: 0`；即使发生历史风控错误，`--probe-acp` 仍正常执行单次有界握手并返回 `acpProbeOk: true` 后立即回收子进程树；全部诊断与日志中合成秘文出现次数严格为 `0`

#### Scenario: 真实 `agy acp` 官方二进制可配置 L6 探针

- **WHEN** 在本地单租户环境显式配置已登录官方 `agy` 可执行入口并执行标记为真实驱动的 L6 端到端探针（当本地缺少 `agy` 二进制或认证时记录 `not-run`）时
- **THEN** 存在官方 `agy` 与认证时会话 MUST 完成真实 ACP 握手与流式输出并在关闭时彻底回收子进程树；环境缺失时 MUST 如实记为 `not-run` 并说明缺口而不以模拟替身冒充通过

## REMOVED Requirements

### Requirement: `auri doctor` 与宿主 `host_doctor` 的 `agy` 诊断与合规部署检测

**Reason**: Issue `#340`（`HA-01`）移除了二态熔断器跳过 `--probe-acp` 的逻辑以及动态网关/SSH 特定合规说教字段，改为基于声明式描述符的三内置驱动一致诊断与即用即关握手探针。

**Migration**: 由本增量新增需求 `` `auri doctor` 与宿主 `host_doctor` 的三内置驱动声明式诊断与即用即关探测 `` 承接，并延续对应稳定测试用例 `DAEM-024` 与 `DAEM-025`。
