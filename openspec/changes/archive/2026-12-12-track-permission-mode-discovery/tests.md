# Tests

## 共用执行条件与真实边界

- 在仓库根目录对同一提交运行 `cargo test --locked -p auriga-control-plane -p auriga-contract -p auriga-host --lib`。用控制面端口替身记录创建、启动入参、配置下发、提示、关闭及存储写入。每次独立请求使用新请求标识，避免命中幂等重放。
- 跨进程先运行 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run`，再运行 `cargo test --locked -p auriga-host --test driver_model_permission_switch -- --test-threads=2`。其余宿主目标按 `cargo test --locked -p auriga-host --test <目标> <过滤词>` 运行。核对命中用例和断言，单独编译或零匹配不算通过。
- 每组用隔离的临时数据、工作区、日志和登录环境，进程内客户端经握手接入真实 `HeadlessHost`，无需固定端口。按进程号和原生会话标识对照受管子进程实收参数、标准输入输出报文和宿主状态。协议对端由测试程序替代，L5 不涵盖真实厂商服务或工作台表单。成功、失败与取消后关闭客户端和宿主，核对受管进程登记和系统进程表，清理本次临时目录。Windows、macOS、Linux 分别记录，缺平台或入口记 `not-run`。原始记录仅存 `testing/runs/track-permission-mode-discovery/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-execution/spec.md | 权限模式按发现阶段与创建范围校验 | 仅握手允许先登记合法请求 | SESS-057、SESS-058、SESS-062 |
| specs/session-execution/spec.md | 权限模式按发现阶段与创建范围校验 | 首次建连复核并原子应用 | SESS-058、SESS-059、SESS-060、SESS-062 |
| specs/session-execution/spec.md | 权限模式按发现阶段与创建范围校验 | 按工作区和配置世代隔离确认结果 | SESS-059、SESS-060、SESS-061 |

## Cases

### SESS-057 相同能力清单下的创建与冷态更新

- 用例级别：L3/L4
- 操作步骤：让端口对同一份空权限清单分别声明待建连、已确认空和静态权威。改变驱动名称、轨道、审批与提问开关、模型及其默认值，重复提交 `" plan "`、空白模式、合法自定义模型、含控制字符的模型。另用已知 `[plan, edit]` 提交越界值。分别在创建和未唤醒会话的 `session_config_update` 中把合法模式与未声明的 `sessionOptions` 键一同提交，再单独更新合法模式，覆盖显式切回默认值。核对控制面校验与唤醒分支。
- 预期结果：创建均不启动驱动。待建连只登记裁剪后的模式，已确认空及静态空返回 `CapabilityUnsupported`，已知越界、空白模式及非法模型返回 `InvalidRequest`，合法自定义模型不受名单限制。未声明键两处都先返回 `CapabilityUnsupported`，不建工作树、不新增会话、不唤醒、不改原配置。冷态合法更新按当前范围复核，需建连时只打开一次并只应用一次，显式切回默认仍生效。控制面依据端口给出的权限来源裁决，名称、轨道、审批位及列表形状不决定发现阶段。

### SESS-058 仅在新建时返回候选的驱动应用已保存模式

- 用例级别：L5
- 操作步骤：在 `driver_model_permission_switch` 中用 `mock_acp_harness` 的 `agy` 配置，关闭握手候选，仅由 `session/new` 报告含 `plan` 和 `edit` 的枚举及当前值 `edit`。预置临时 `harness-config.json` 的 `defaultPermissionMode` 为 `plan`，连续两次 `harness_config_list`，由协议客户端把读取值显式传给 `session_create.permissionMode`。对照首次唤醒前后快照、`SessionsSummary` 和两轮普通提示的记录。分别用全新宿主重测保存值为 `edit` 和未传权限请求。
- 预期结果：两次查询共一次中立目录 `initialize`，审批可用而模式清单仍空，探针退出。创建成功，进程和请求计数不增加。唤醒后同一进程按顺序收到 `initialize`、`session/new`，仅非默认组在首个 `session/prompt` 前收到一次 `session/set_mode`，其 `sessionId` 对应本次新建，`modeId` 为 `plan`。另外两组模式设置为零，三组模型设置均为零。两轮提示均完成，摘要分别显示 `plan`、`edit`、`edit`，待下发权限清空。

### SESS-059 首次复核失败回收与同范围再次创建

- 用例级别：L4/L5
- 操作步骤：用独立动态端口及跨进程对端覆盖已登记 `plan` 后新建成功但本连接无模式、只有 `edit`、包含 `plan` 但设置返回 `-32601` 三组。通过首轮提示唤醒，比较失败前后的原生绑定、时间线、下行请求和句柄。前两组紧接着在同驱动、同世代、同规范路径的等效写法下用新请求标识重建，再对照不传模式的创建。回归 `sess_034` 的修正重试。
- 预期结果：三组依次返回 `CapabilityUnsupported`、`InvalidRequest`、`CapabilityUnsupported`。设置请求分别为零、零、一次，无提示下行。新句柄关闭，进程退出，保留已登记的逻辑会话，不绑定原生标识、不写失败回合。前两组再次创建在登记前直接返回各自原错误，新增会话和进程均为零。不带模式仍可创建，越界修正后可正常执行。

### SESS-060 缺少本连接快照时拒绝借用目录与历史

- 用例级别：L4
- 操作步骤：令动态端口的目录和历史连接都含目标模式，分别在创建时待建连、同范围已知支持两种条件下请求非默认模式。让可提前消费配置的启动替身记录实参，返回 `opened.session_capabilities = None`，即使 `initial_permission_mode` 恰好等于请求值。另测本次快照明确排除所选模式。对照仅实现原有能力查询、无打开快照的静态端口。
- 预期结果：动态请求不随启动参数提前生效。缺快照返回 `CapabilityUnsupported`，本次非空枚举越界返回 `InvalidRequest`。均关闭新句柄，不调用设置和提示，不产生原生绑定或失败回合。缺失快照也不形成已确认空结论。静态端口可按自身声明接受合法模式，启动已应用时零重复设置。

### SESS-061 工作区、新工作树与配置世代分别取证

- 用例级别：L4/L5
- 操作步骤：固定驱动和世代，在 A 成功新建并确认无模式，在 B 确认支持 `plan` 且默认 `edit`，再向两边请求 `plan`。另以 B 的默认项 `edit` 在首次使用的 C 请求，令 C 支持但默认不同。对照同路径不同驱动和从 A 创建的全新工作树。让中立探针、恢复或加载响应与工作区新建结果相反。用 `harness_reload_env` 或命令变更换代，测试旧代新建结果在新代记录相反结论后才返回。用分代缓存单测控制写入顺序，配合跨进程核对实际创建。
- 预期结果：A 前置拒绝，B 接受并在建连时复核，C 不会因目录默认值丢失请求，确认后下发一次。新驱动和新工作树不继承 A 的拒绝，按各自实际连接判定。探针、恢复、加载、失败建连都不能替换新建结论。换代后旧范围不再生效，旧代迟到结果不能覆盖新代，新代同范围后续请求按新结论裁决。无需追加工作区探针。

### SESS-062 双轨启动、恢复、取消和客户端契约回归

- 用例级别：L3/L5
- 操作步骤：运行 `driver_model_permission_switch` 的 `acp_057`、`acp_058`、`acp_061`，`agy_acp_guardrails` 的 `acp_031`，`harness_governance_d1_d11_e2e` 的 `d2_d3`，`standard_acp_interop` 的 `acp_resume_and_load` 和 `codex_app_server_interop` 的 `issue_426`。在探测挂起时取消宿主。核对契约库往返、TypeScript 与 JSON Schema 漂移检查，以及未修改配置的新建、常规两轮和恢复后首轮实收报文。
- 预期结果：探测单飞、停机取消回收、目录保留候选及本连接隔离分别成立。启动只含必要入口和用户参数，无额外模型、权限标志或环境覆写。默认 `session/new` 与 `thread/start` 仅带必要工作区等字段，常规 `session/prompt`、`turn/start` 未改模型、权限、推理强度及工作区省略或为 `null`。`session/resume`、`session/load`、`thread/resume` 的新观测值只更新展示，后续无配置回传、额外设置请求或历史回灌。线上 `HarnessCapabilities` 与生成契约不新增发现字段，旧样本仍可读取。
