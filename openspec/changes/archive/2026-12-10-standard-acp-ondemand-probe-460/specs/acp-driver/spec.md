# Spec Delta: acp-driver

## ADDED Requirements

### Requirement: 标准 ACP 按需单飞前置能力探测缓存与零落盘护栏

在列表刷新（`harness_config_list`）时，宿主 MUST 仅对已启用且就绪、当前世代未探测且不在冷却窗内的标准 ACP 驱动执行 `Singleflight` 合并的短超时（`min(request_timeout, 5s)`）`initialize` 探测，提取能力写入世代缓存后立即回收进程树；探针 `cwd` MUST 绑定受控中立空目录（`<data_dir>/runtime/acp-probe-cwd`）且严禁调用 `session/new`；失败或超时 MUST 进入默认 `30s` 世代冷却，白名单变更或 `harness_reload_env` SHALL 立即失效缓存与冷却，停机 MUST 即时中止回收。仅 `session/new` 返回候选集的驱动在底层建连时 MUST 同步观测能力并零覆写，且同世代空 `initialize` MUST NOT 降级覆盖既有非空能力。

#### Scenario: 按需单飞前置探测、受控中立空目录、失败冷却与白名单世代失效

- **WHEN** 依次执行以下验证：（1）在零历史会话状态下并发发起多次 `harness_config_list` 查询已就绪的标准 ACP 驱动（分别测试 `initialize` 声明候选集与慢握手场景），并校验子进程 `cwd`、线上 RPC 方法及 OS 受管进程残留；（2）在缓存命中状态下再次刷新以及仅修改 `displayName` 后刷新；（3）分别让标准 ACP 驱动在 `initialize` 阶段返回握手错误或超过探测超时窗口，随后在冷却期内重复刷新，再等待缩时冷却过期并修改 `customArgs` 或执行 `harness_reload_env` 后刷新；（4）在慢握手探测进行中触发 `HeadlessHost::shutdown()`；以及（5）基于探测出的默认值以 `None` 或传入相同默认值创建会话并发送首轮 `session/prompt` 时
- **THEN** 场景（1）并发请求 MUST 合并为严格 `1` 次 `initialize` 握手（零 `session/new`），探针 `cwd` MUST 为 `<data_dir>/runtime/acp-probe-cwd` 且探测结束后 OS 进程表受管 PID 归零，真实 `models` 与 `permissionModes` 立即返回；场景（2）命中缓存与非白名单变更 MUST 保持 `0` 新增子进程拉起；场景（3）失败与超时后在冷却期内重复刷新 MUST 保持 `0` 新增拉起，冷却过期或白名单换代（`customArgs` / `harness_reload_env`）后立即失效并重新探测最新能力；场景（4）停机取消 MUST 立即中断探测并回收全部受管进程；场景（5）常规建会话与首轮 `session/prompt` 线缆报文 MUST 保持 `0` 次 `session/set_model` 与 `0` 次 `session/set_mode`

#### Scenario: 仅在 `session/new` 返回候选集的 ACP 驱动 0 Token 建连同步与非降级缓存保护

- **WHEN** 针对 `initialize` 不声明 `models`/`modes`、仅在 `session/new` 扩展字段返回候选集与默认项的标准 ACP 驱动依次执行：（1）首次调用两次 `harness_config_list`；（2）订阅 `SessionsSummary` 后执行 `session_create`（零子进程）并通过 `session_resume` 仅建立底层会话（不发送任何 `session/prompt`）；（3）不修改配置直接发送首轮 `session/prompt`，以及另建会话在首轮发送前显式执行 `session_config_update` 切换后发送首轮消息；以及（4）在同世代下对已发现非空能力的该驱动调用仅返回空 `initialize` 的 `probe_single_acp_handshake_for_doctor` 后再次查询 `harness_config_list` 时
- **THEN** 场景（1）第 1 次 `harness_config_list` 仅发起 `1` 次 `initialize` 握手且零 `session/new`，第 2 次命中缓存零拉起；场景（2）在 `0` 轮 `session/prompt`（0 模型 Token 消耗）下 `SessionsSummary` Watch MUST 立即同步非空 `capabilities` 与只读观测态 `model` / `permissionMode`；场景（3）未改配置的首轮 `session/prompt` MUST 保持零 `session/set_model`/`session/set_mode` 覆写，显式 `session_config_update` 后仅下发用户显式改动项；场景（4）同世代空 `initialize` 探针 MUST NOT 降级清除已由 `session/new` 发现的真实 `models` 与 `permissionModes`
