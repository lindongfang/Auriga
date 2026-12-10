## MODIFIED Requirements

### Requirement: 无头守护启动、选主锁与确定性五步停机

无头守护宿主启动时 MUST 按当前平台标准非特权用户目录校验权限、获取数据目录非阻塞独占锁（`host.lock`）并独占打开核心控制面库，在同一数据目录已有存活宿主时立即报错拒启而不损坏既有数据；持锁启动初始化阶段 MUST 同步安全清扫本实例 `<data_dir>/runtime/codex-attachments/` 中遗留的崩溃孤儿只读临时附件目录（不跟随符号链接，**绝不触碰本实例 `blobs/` 正本或其他并发独立 `--data-dir` 实例的活跃临时副本**）；宿主启动 MUST 优先完成核心控制面准备并绑定监听本机 Owner 通道，Unix 登录环境 `PATH` 快照采集 SHALL 在后台异步预热并在首个 Harness 启动或环境探测需要时按有界超时等待就绪，不得阻塞本机通道冷启动受理；宿主停机 MUST 严格按五步顺序退出并使受管进程组彻底归零。

#### Scenario: 守护启停选主互斥与停机后受管进程组归零

- **WHEN** 对同一数据目录先后启动第二个守护宿主，随后向存活宿主发送停机指令；并在同时运行两个独立 `--data-dir` 宿主实例期间（实例 B 持有活跃 `localImage` 临时图，实例 A 启动前在其自身 `<data_dir>/runtime/codex-attachments/` 预置只读孤儿残渣且保留 `blobs/` 正本）启动实例 A 时
- **THEN** 第二个同目录宿主 MUST 因 `host.lock` 争用立即失败退出而不破坏首宿主数据；实例 A 持锁启动后 MUST 自动解只读清空自身 `codex-attachments` 孤儿残渣且完好保留自身 `blobs/` 正本，同时实例 B 活跃 `localImage` 临时副本 MUST 毫发无损；首个宿主停机后受管进程组彻底归零

#### Scenario: 冷启动优先绑定监听并异步预热登录环境

- **WHEN** 无头守护宿主在登录 Shell 采集需要较长耗时（超过正常通道等待窗口）的环境中启动，客户端并发经本机 Owner 通道请求握手与状态查询，随后再拉起首个 Harness 或查询环境探测摘要时
- **THEN** 本机 Owner 通道 MUST 在登录 Shell 采集完成前即完成监听并响应握手与管理状态查询；后台登录环境快照采集 MUST 在首次拉起 Harness 前按有界超时收敛完成，超时时平稳回退过滤当前环境而不无限阻塞

### Requirement: 进程内单会话闭环、强杀脏恢复与 Milestone 1 基线达成

通过进程内双工通道装配宿主并在不新增工作区发布包的前提下，协议测试客户端 MUST 能够以完整本机所有权完成握手并驱动真实标准 ACP 子进程完成创建会话、流式输出、取消与正常重启原代续接；当运行中宿主或存储被模拟异常强杀导致会话残留在活跃脏表时，重启后再次订阅或恢复该会话 MUST 分配全新代际并下发 `StreamReset`，而未激活的干净冷会话 MUST 保持原代际续接；真实 Codex 端到端链路 MUST 通过原生 `codex app-server --stdio` 插件链路（可通过 `AURIGA_CODEX_APP_SERVER_CMD` 或 `PATH` 中的 `codex` 配置）验证（彻底废止已移除的 `AURIGA_CODEX_ACP_CMD`）；同时无头启动、流式增量延迟、空闲资源占用及停机回收耗时 MUST 满足 Milestone 1 性能与资源质量基线。

#### Scenario: 进程内单会话闭环、强杀脏恢复与真实基线实测

- **WHEN** 执行进程内协议测试客户端闭环（覆盖常规流式、强杀重启脏会话换代与干净会话保代、深层超 `120` 字节数据路径启动）并采集 Milestone 1 启动、增量延迟、空闲内存/CPU 与停机计时指标时
- **THEN** 脏会话 MUST 换新代际并下发重置帧、干净会话保持原代续接、深层路径本机通道正常建连；无头启动可连 ≤ `500 ms`、本机流式增量 p95 ≤ `50 ms`、空闲常驻内存 ≤ `50 MB`、空闲 CPU < `1%`、正常停机 ≤ `5 s` 且不响应子进程强杀回收 ≤ `10 s`

#### Scenario: 真实 Codex ACP 可配置适配器 L6 验证

- **WHEN** 在配置有有效 `codex`（或 `AURIGA_CODEX_APP_SERVER_CMD`）及本地认证的环境中执行真实 Codex 原生 `app-server` 单会话流式与子智能体闭环测试（当本地缺少适配二进制或未登录时记 `not-run`）时
- **THEN** 存在二进制与认证时真实 Codex 会话 MUST 经原生插件返回流式输出并在关闭时完整回收进程树；环境缺失时 MUST 如实报告受阻原因而不以模拟替身冒充通过

### Requirement: `auri doctor` 与宿主 `host_doctor` 的三内置驱动声明式诊断与即用即关探测

`auri doctor` 与 `host_doctor` MUST 基于 `DriverPluginRegistry` 与声明式配置索引输出纯接线及能力诊断（不含并发/熔断冗余字段）；本地 `harness-config.json` 持久化声明式字段，支持声明式项移除（内置返 `removed: false`）与 `harness_reload_env`；`--probe-acp` 与 `--harness` 有界单次探测并立即回收进程树，全程零泄漏秘文或参数。

#### Scenario: `auri doctor` 在线/离线输出三内置驱动诊断、`--probe-acp` 即用即关与零凭据泄漏

- **WHEN** 在配置指向仓库模拟可执行桩、注入包含合成秘文哨兵的环境变量与含历史并发字段的旧版 `harness-config.json` 后，依次触发 `harness_config_update`（含声明式集成与 `customArgs`）+ `harness_reload_env` + `auri backup create`、离线/在线 `auri doctor --json`、在发生 `401`/`403`/`429` 错误后执行 `auri doctor --probe-acp --json` 与 `host_doctor`，并扫描全部输出、数据库与 `auriga.log*` 日志时
- **THEN** 落盘 `harness-config.json` 兼容保留并正确更新声明式字段且备份归档不混入本机绝对路径；离线与在线诊断准确反映已集成原生插件与声明式 ACP 驱动且无并发或熔断冗余字段；`harness_reload_env` 仅允许本机管理调用（远程返回 `Unauthorized`），递增环境修订号并使后续新子进程继承新环境；`--probe-acp` 仍正常执行单次有界握手并返回 `acpProbeOk: true` 后立即回收子进程树；全部诊断、数据库与日志中合成秘文与敏感命令行参数出现次数严格为 `0`

#### Scenario: 真实 `agy acp` 官方二进制可配置 L6 探针

- **WHEN** 在本地单租户环境显式配置已登录官方 `agy` 可执行入口并执行标记为真实驱动的 L6 端到端探针（当本地缺少 `agy` 二进制或认证时记录 `not-run`）时
- **THEN** 存在官方 `agy` 与认证时会话 MUST 完成真实 ACP 握手与流式输出并在关闭时彻底回收子进程树；环境缺失时 MUST 如实记为 `not-run` 并说明缺口而不以模拟替身冒充通过
