# acp-driver 长期验收套件

- 对应长期规格：openspec/specs/acp-driver/spec.md
- Stable IDs: ACP-001, ACP-002, ACP-003, ACP-004, ACP-005, ACP-006, ACP-007, ACP-008, ACP-009, ACP-010, ACP-011, ACP-012, ACP-013, ACP-014, ACP-015, ACP-016, ACP-017, ACP-018, ACP-019, ACP-020, ACP-021, ACP-022, ACP-023, ACP-024, ACP-025, ACP-026, ACP-027, ACP-028, ACP-029, ACP-030, ACP-031, ACP-032, ACP-033, ACP-034, ACP-035
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-codex-acp-interop/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-05-acp-turn-watchdog-and-attachments/tests.md, openspec/changes/archive/2026-12-05-codex-app-server-driver/tests.md, openspec/changes/archive/2026-12-05-harness-transport-and-multi-driver-spi/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/acp-driver/spec.md | 多协议传输底座与宿主多驱动静态选路隔离 | 严格 LF 分帧、方言空行开关、跨轨会话隔离与风控分类 | ACP-026、ACP-027 |
| openspec/specs/acp-driver/spec.md | 受管 Harness 进程组拉起与确定性回收 | 正常关闭与异常挂起进程树回收 | ACP-001、ACP-018 |
| openspec/specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 最高共同协议版本协商与不兼容拒连 | ACP-002、ACP-007、ACP-009、ACP-010、ACP-011、ACP-020 |
| openspec/specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 单行超上限报文拦截防 OOM | ACP-003、ACP-007、ACP-012 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 完整会话生命周期与反向权限审批透传 | ACP-004、ACP-007、ACP-009、ACP-011、ACP-015、ACP-023、ACP-024、ACP-026、ACP-028 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 未知或不支持能力的明确报错与超时收口 | ACP-005、ACP-008、ACP-016、ACP-017、ACP-022、ACP-027、ACP-028 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | ACP v2 插入确认与前台回合终态顺序独立 | ACP-013、ACP-014、ACP-015、ACP-017、ACP-020、ACP-022、ACP-028 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 回合流式看门狗活跃重置、在途审批免计时挂起与未绑定噪声隔离 | ACP-022、ACP-023、ACP-028 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 含 Unicode 转义与非字符串干扰字段的子会话委派热路径保真 | ACP-024、ACP-029 |
| openspec/specs/acp-driver/spec.md | 外部标准 ACP 服务端无版本绑定兼容边界 | Pi 外部标准 ACP 接入与非 ACP 拒绝回收 | ACP-008、ACP-009 |
| openspec/specs/acp-driver/spec.md | 原始扩展保真、大数不失真与诊断脱敏 | 未知扩展字段与大整数原样透传及错误脱敏 | ACP-006、ACP-019 |
| openspec/specs/acp-driver/spec.md | 标准 ACP 原生会话列举与原生删除方法 | 标准 `session/list`、`session/delete` 扩展保真与 `-32601` 能力不支持透传 | ACP-021 |
| openspec/specs/acp-driver/spec.md | 已转正附件块按对端能力分级下行透传与单帧防爆 | 按对端能力与 2 MiB 阈值分级透传图像、文本与资源链接并守住 4 MiB 单帧上限 | ACP-025、ACP-030 |
| openspec/specs/acp-driver/spec.md | 已转正附件块按对端能力分级下行透传与单帧防爆 | 能力不支持、伪造主动载荷与非法或缺失附件的明确拒绝 | ACP-025、ACP-030 |
| openspec/specs/acp-driver/spec.md | Codex App Server 原生协议驱动与无帧头 JSONL 分帧握手 | 无帧头 JSONL、双阶段握手与未知扩展/枚举前向容错 | ACP-031 |
| openspec/specs/acp-driver/spec.md | Codex 原生线程生命周期、无重放同步预览与降级删除 | 原生会话创建/恢复、无重放预览与 delete 优先降级 archive | ACP-032 |
| openspec/specs/acp-driver/spec.md | Codex 原生回合、无损中断保活、四态审批与子智能体委派树 | turn/interrupt 保活复用、宽限期强杀、四态审批与子智能体多路路由 | ACP-033 |
| openspec/specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截 | ACP-034 |
| openspec/specs/acp-driver/spec.md | Codex 双轨静态选路优先级与零静默回退 | Auto 默认优先原生、环境变量回退 ACP 与禁止运行期静默切轨 | ACP-035 |

## Cases

### ACP-001 受管 Harness 进程组拉起与确定性回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 集成测试中执行两组受管进程生命周期校验（先预设 `AURIGA_LOCAL_IPC_TOKEN` 等本机通道变量并确认测试子进程内已剥离）：① **优雅关闭路径**：从临时测试线程（验证经由内部常驻监督线程 `auriga-proc-spawner` 拉起，在 Linux 上不会因调用方异步/临时工作线程退出而触发 `PR_SET_PDEATHSIG` 误杀）建立指向 `v2_full` 模拟 ACP 子进程的 `AcpConnection`，确认调用方临时线程退出后子进程仍存活且可正常完成一次协议交互，随后调用 `AcpConnection::shutdown(grace_timeout)`；② **挂起强杀路径**：拉起 `hang_with_grandchild` 模拟 ACP 子进程（该子进程派生至少一个常驻孙进程并将两者 PID 写入隔离临时文件，随后忽略 `stdin` EOF 与退出信号挂起），调用 `AcpConnection::shutdown(Duration::from_millis(200))` 并在结束后核查操作系统进程表与 `ManagedProcessRegistry`，最后清理临时文件。
- 预期结果：调用方临时线程退出后受管 ACP 子进程保持存活不被误杀，且子进程环境中不含任何本机通道线索变量；优雅路径在关闭 `stdin` 写端后等待子进程自然退出并完整 `join` 全部 3 个专用 I/O 线程无遗留；挂起路径在 `grace_timeout` 到期后立即执行整树强杀，主进程与孙进程均彻底终止且注册表状态清除、进程表无存活孤儿。

### ACP-002 ACP 版本协商与不兼容拒连

- 用例级别：L3/L5
- 操作步骤：分别拉起三种模拟 ACP 子进程桩构建 `AcpConnection` 并执行 `initialize` 握手：① `v2_full` 模式响应 `protocolVersion: 2`；② `v1_fallback` 模式对客户端发起的 `initialize` 显式校验请求确实携带 `protocolVersion: 2` 后，回退响应 `protocolVersion: 1`；③ `unsupported_version` 模式返回不兼容版本号（如 `0` 或 `99`）或握手错误。验证前两种模式的协商结果并在第三种模式报错后核查子进程存活状态与连接清理情况。
- 预期结果：模式①协商锁定为 `AcpProtocolGeneration::V2`；模式②证实客户端请求携带 `protocolVersion: 2` 且自动回退协商为 `AcpProtocolGeneration::V1`，后续会话调用正常运行；模式③立即拒绝建连并返回 `AcpDriverError::ProtocolIncompatible`，同时自动终止并回收该模拟子进程及关联 I/O 线程，无进程残留。

### ACP-003 单行超上限报文拦截防 OOM

- 用例级别：L3/L5
- 操作步骤：拉起 `oversized_line` 模拟 ACP 子进程桩并建立连接，令子进程分块持续向 `stdout` 输出远超单行字节硬上限（`MAX_ACP_LINE_BYTES = 4 MiB`，如持续写入 `8 MiB` 纯 ASCII/UTF-8 字符且全程不包含 `\n` 换行符且不主动等待 EOF 退出），观测读取侧立即报错关闭并触发管道破裂或终止；并另测恰好小于 `4 MiB`（如 `4 MiB - 64` 字节）的合法大 JSON-RPC 换行报文可正常解码，完成后回收子进程与临时资源。
- 预期结果：小于 `4 MiB` 的合法换行报文正常完整解析；当单行未见 `\n` 即突破 `4 MiB` 硬上限时，`acp-stdout-reader` 在未读完整个 `8 MiB` 流前即立刻截断丢弃并向调用方与待决请求发出 `AcpDriverError::LineTooLarge`，连接立即中止关闭并完成子进程树与 I/O 线程回收，进程峰值内存增量受控。

### ACP-004 完整会话生命周期与反向权限审批透传

- 用例级别：L4/L5
- 操作步骤：拉起 `v2_full` 模拟 ACP 子进程桩，注册异步反向权限审批处理回调，依次执行：① `initialize` → `session/new`（带隔离临时工作区 `cwd`）→ `session/prompt`（提交提示词并持续接收流式 `session/update` 增量事件）；② 在提示词执行途中接收模拟子进程反向发出的 `session/request_permission` 请求（含请求 JSON-RPC `id`、原生 `tool_call` 上下文及多个结构化权限 `options` 列表），核验回调收到的原始选项及上下文后回传选定 `AcpPermissionDecision`（并另测取消决策与通过 `session/cancel` 在途取消场景）；③ 使用同一隔离工作区与原生 `session_id` 调用 `session/resume` 与 `session/load` 正向恢复并加载已有会话，确认原样携带扩展字段后再继续发起一轮 `session/prompt` 验证执行延续，最后正常关闭连接并清理临时目录。
- 预期结果：`session/new` 返回有效 `session_id`；`session/prompt` 期间全部流式 `session/update` 事件按发送顺序完整交付；反向 `session/request_permission` 将全部原始 `options` 与扩展上下文无损透传给上层回调，且选定裁决精确按原 JSON-RPC `id` 回写给子进程并推进后续执行；`session/resume` 与 `session/load` 正向恢复与加载成功且后续 `session/prompt` 正常完成；触发 `session/cancel` 时在规定超时内中断当前回合或返回明确取消终态。

### ACP-005 未知或不支持能力的明确报错与超时收口

- 用例级别：L3/L5
- 操作步骤：分别针对两类异常模拟桩执行测试：① 拉起 `missing_capability` 模拟桩，对未声明支持或返回 JSON-RPC `-32601`（Method not found）的 `session/resume` / `session/load` 发起调用；② 拉起 `hang_request` 模拟桩，对 `initialize` 与在途 `session/prompt` 配置短超时窗口（如 `Duration::from_millis(150)`）发起调用，观察超时返回后继续在有效/短超时或断开连接下检查在途请求槽位是否清理且未发生默认放行。
- 预期结果：不支持的 `session/resume` / `session/load` 精确返回 `AcpDriverError::CapabilityUnsupported`，绝不静默返回成功或降级伪造空会话；超时场景在超时阈值附近立即返回明确超时错误并清理待决请求槽位，且未收到的权限审批绝不被默认放行；连接崩溃或断开时所有在途请求立即返回传输关闭错误。

### ACP-006 原始扩展字段与大整数原样透传及错误脱敏

- 用例级别：L1/L3/L5
- 操作步骤：执行两项核验：① 拉起 `v2_full` 模拟桩发送与回显同时携带未知嵌套扩展属性（如 `"x_vendor_meta": {"nested": true}`）以及超出 IEEE 754 `2^53 - 1` 精度的大整数字面量（如 `900719925474099312345`）的 ACP 请求/更新/权限载荷；随后向模拟桩注入包含敏感正文（如 `"PROMPT_SECRET_DO_NOT_LEAK"`、凭据 token）的提示词并诱导其向 `stderr` 输出超长含控制字符错误日志及返回协议错误，检查返回 `AcpDriverError` 的 `Display`/`Debug` 字符串与脱敏摘要；② 执行 `cargo test -p auriga-host --test workspace_dependency_rules` 与 `cargo deny check`。
- 预期结果：返回载荷原样保留所有未知扩展键值与 `900719925474099312345` 原始大整数词法（未失真舍入为 `900719925474099300000`）；`AcpDriverError` 的 `Display`、`Debug` 与 `stderr` 摘要长度严格有界、无控制字符注入且绝不包含提示词正文、工具参数或环境变量凭据；`workspace_dependency_rules` 与 `cargo deny check` 全部通过，证实 `auriga-harness-driver` 传递闭包零 `auriga-contract`（完整 7-Crate 依赖图生效）且新增依赖全量合规。

### ACP-007 `AgentInfo`/能力保留、单行超上限防御与多 `sessionId` 事件及审批无损透传

- 用例级别：L3/L4/L5
- 操作步骤：在 `crates/harness-driver` 集成测试（`cargo test -p auriga-harness-driver --locked`）中执行三组验证：① **版本协商与元数据观测**：分别拉起响应“支持 v2 且附带可扩展 `AgentInfo`（含 `name`/`title`/`version` 及 `extra` 自定义字段）”、“支持 v2 且 `AgentInfo` 缺失可选 `version` 字段”、“回退 v1 且附带原始 `agentCapabilities`”以及“返回不兼容协议版本（如 `0` 或 `99`）”的模拟 ACP 桩，检查 `AcpConnection::initialize_result()` 与 `negotiated_info()` 返回摘要并在不兼容场景检查子进程状态；② **单行 4 MiB 硬上限回归**：向模拟桩验证 `< 4 MiB` 合法换行 JSON-RPC 正常解析，以及持续发送 `> 4 MiB` 且无 `\n` 数据流时读取侧立即截断报错并回收进程；③ **多 `sessionId` 流式更新与反向审批透传**：在同一条 `AcpConnection` 上执行 `session/new` → `session/prompt`，令模拟桩交替发送主会话 `sessionId` 与派生子会话 `sessionId` 的 `session/update` 通知及两条带不同 `sessionId`、自定义 `options` 和原始扩展字段的 `session/request_permission` 请求，依次验证回调收到的来源 `sessionId`/选项保真与精确按 JSON-RPC `id` 回送裁决（另测在途 `session/cancel`）；④ 运行 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 核验依赖门禁。
- 预期结果：① 驱动正确定版 v2/v1 并完整保留专用可扩展 `AgentInfo`（含 `name`/`title`/`version` 及 `extra`，且缺失 `version` 时不误拒连）与原始 `agentCapabilities`，协议不兼容时返回 `AcpDriverError::ProtocolIncompatible` 并立即终止回收子进程；② 超 `4 MiB` 单行流在无界缓冲前返回 `AcpDriverError::LineTooLarge` 并关闭连接回收进程树；③ 同一连接上主/子不同 `sessionId` 的全部通知与反向审批请求按序无损交付，原始 `options` 与扩展字段零丢失且选定裁决精确回写对应 `id`，`session/cancel` 在超时内中断返回；④ `auriga-harness-driver` 保持零 `auriga-contract` 依赖，工作区依赖门禁通过。

### ACP-008 Pi 外部标准 ACP 无版本绑定兼容、未知委托 `-32601` 隔离与非 ACP 进程树回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 与 `crates/host` 中验证外部标准 ACP 兼容边界：① **无版本绑定 Pi ACP 接入与 `-32601` 隔离**：拉起使用任意非硬编码版本与 `AgentInfo`（如 `name: "pi-acp"`, `version: "0.99.0-custom"`）的合规 v1 ACP 模拟服务端，在 `session/prompt` 执行期间由服务端反向调用未在客户端能力中声明的委托方法（如 `fs/read_text_file`、`terminal/create`），随后继续输出流式文本并结束回合；② **非 ACP / Pi RPC 拒绝与孙进程回收**：分别拉起输出纯终端文本、返回 Pi RPC JSON 格式以及派生存活孙进程且不响应 ACP `initialize` 的异常子进程调用 `connect_acp`，记录建连返回值并在失败后核验 OS 进程表（主进程与孙进程 PID）；③ **不支持能力与超时收口**：验证未声明/返回 `-32601` 的 `session/resume` / `session/load` 返回 `CapabilityUnsupported`，短超时窗口返回超时错并清理待决槽位；④ **宿主 `AURIGA_PI_ACP_CMD` 注册与子身份事件映射**：在 `crates/host` 单元测试中设置隔离环境变量 `AURIGA_PI_ACP_CMD` 与 `AURIGA_PI_ACP_ARGS`（同时验证 JSON 数组与空白切分格式）确认 `HarnessRegistryConfig::from_env` 注册 `"pi"` 入口（禁止 Shell 拼接），并向 `HostHarnessAdapter` 分别输入带非空 `subagentSessionId`/`childSessionId` 的 `subagent_delegated`、异于 `root_native_session_id` 的 `sessionId`，以及 `sessionUpdate: "subagent_delegated"` 但 `subagentSessionId`/`childSessionId` 缺失、为空串 `""` 或纯空白 `"   "` 的异常通知。
- 预期结果：① 合规模拟 Pi ACP 接入不要求任何版本号白名单即正常完成 `initialize` 与多轮流式输出，未声明委托调用严格收到标准 JSON-RPC `-32601`（Method not found）错误响应且不中断同一连接上的流式会话；② 非 ACP 或 Pi RPC 输出进程在建连阶段立即拒连失败，且 `conn.shutdown()` 确定性回收全部受管主进程及孙进程（进程表零残留）；③ 不支持能力返回明确 `CapabilityUnsupported`，超时请求报错收口且不默认放行任何权限；④ `AURIGA_PI_ACP_CMD` 无 Shell 直接装配生效；仅当载荷携带可靠非空非空白子 ID 时方映射子会话与子审批来源，收到 `sessionUpdate: "subagent_delegated"` 但 `subagentSessionId`/`childSessionId` 为空或纯空白时绝不伪造子会话或发射委派事件（保持 `TimelineItemKind::ToolCall` + `subagent_session_id: None`）。

### ACP-009 真实 Codex / Pi ACP 可配置适配器 L6 端到端探针

- 用例级别：L6
- 操作步骤：按侧独立核查环境前提后再决定是否执行：① **Codex 侧**：检查 `AURIGA_CODEX_ACP_CMD` 是否指向存在的真实可执行文件及本地 `~/.codex/auth.json` 等认证凭据是否就绪；② **Pi 侧**：检查 `AURIGA_PI_ACP_CMD`（及可选 `AURIGA_PI_ACP_ARGS`）是否指向存在的真实标准 ACP 可执行文件。任意一侧前置条件缺失时，验收阶段**禁止执行**该侧用例并按侧独立记为 **`not-run`**（记录具体缺失项，严禁以一侧替代另一侧、以模拟桩代签或降级为 `LX`）。同时核查 `crates/host/tests/` 中拆分为两个独立 `#[ignore]` 函数的探针实现——`acp_009_real_codex_acp_probe`（缺失 `AURIGA_CODEX_ACP_CMD` 或 `~/.codex/auth.json` 必须显式 `panic!`）与 `acp_009_real_pi_acp_probe`（缺失 `AURIGA_PI_ACP_CMD` 必须显式 `panic!`），均严禁静默 `return` 造成假阳性。对应侧环境就绪时，使用隔离临时 `--data-dir`、`--log-dir` 与工作区分别执行 `cargo test -p auriga-host -- --ignored acp_009_real_codex_acp_probe --locked` 或 `cargo test -p auriga-host -- --ignored acp_009_real_pi_acp_probe --locked`：拉起 `HeadlessHost` 创建会话并提交简短确定性只读提示词（若真实适配器发出子会话事件或未声明客户端委托请求则核验其归属与 `-32601` 隔离），等待回合终态后执行五步停机，检查 OS 进程表与 `log_dir` 日志内容并清理临时目录。
- 预期结果：① 环境就绪执行的一侧中，驱动观测到真实 `AgentInfo` 与协议版本，正常接收有序非空 `StreamDelta` 与回合终态（若有未声明委托则标准 `-32601` 隔离且不中断主流程），停机后真实适配器进程及全部子孙进程彻底退出归零，日志与错误输出零泄漏凭据或提示词正文；② 当本机缺失 `AURIGA_CODEX_ACP_CMD`（或 `~/.codex/auth.json`）或缺失 `AURIGA_PI_ACP_CMD` 时，若强行触发对应探针函数必各自显式 `panic!` 阻断假阳性，正式验收按 Codex 侧与 Pi 侧各自独立记为 `not-run`。
- Codex ACP v2 主子会话另执行 `cargo test --release -p auriga-host --locked --test headless_session_loop -- --ignored --exact acp_009_real_codex_subagent_tree`。通过真实宿主订阅，核对父子身份绑定、父子模型输出分别归属、严格递增事件序号、终态、进程回收及日志脱敏。

### ACP-010 严格 v2 首帧与不兼容握手回收

- 用例级别：L5
- 操作步骤：在 `auriga-harness-driver` 的 `acp_driver_integration` 目标使用严格 v2 子进程检查首条请求为 `initialize`，且 `protocolVersion` 为 `2`、客户端实现信息使用 `info`，拒绝只含 `clientInfo` 或混入 v1 字段的请求，并检查宣告的可选能力各有实现。返回标准 `info`、`capabilities` 和未知扩展属性，使客户端随后用隔离工作区创建会话。另用独立子进程分别返回不兼容版本和显式握手错误，保持子进程运行以观察回收。
- 预期结果：严格 v2 子进程接受首帧。客户端选择 v2，读出 v2 实现信息、能力和扩展，`session/new` 中的 `cwd` 正确，未配置服务器时省略可选 `mcpServers`。不兼容版本返回明确协议不兼容错误，握手拒绝返回明确失败。失败路径均未派发会话请求，在截止时间内关闭连接并回收子进程树。

### ACP-011 v1 一次降级、MCP 参数和 RPC 终态

- 用例级别：L5
- 操作步骤：用只支持 v1 的确定性子进程收到 v2 `initialize` 后直接响应 `protocolVersion: 1`、`agentInfo` 和 `agentCapabilities`，随后拒绝第二次初始化。分别验证 `session/new`、`session/load` 和沿用能力回退的 `session/resume`，检查原生会话 ID、`cwd` 和每次线上的参数。对连接发出提示词，先发送不同的助手文本增量，再只通过对应提示词 RPC 响应发送 `stopReason: end_turn`。在宿主侧观察完整回合。
- 预期结果：客户端在原连接上接受 v1 降级并读取 v1 实现信息与能力。无服务器时 `session/new` 和 `session/load` 均包含必填的 `mcpServers: []`，包括从 `session/resume` 回退至 `session/load` 的请求。声明且支持原生 `session/resume` 的路径可恢复指定会话。全部助手文本按序交付，RPC `stopReason` 到达后结束且仅结束一次，无需 v2 `messageId` 或 `state_update`。
- 恢复边界：让 v1 `session/load` 在响应前发送至少 257 个历史通知，再发送恢复响应并跑完新回合。历史帧不得堵住响应或进入新回合。

### ACP-012 逐块读取的换行分帧硬上限

- 用例级别：L5
- 操作步骤：在 `acp_driver_integration` 目标运行 `test_acp_003_line_limit_prevents_oom`，覆盖分块发送贴近 `4 MiB` 的合法 UTF-8 JSON-RPC 行和无换行、分块持续越过 `4 MiB` 的数据流。超限桩在跨过限值后保持输出端打开，测试在未发送整段超长载荷、未发送换行且未见 EOF 前等待驱动报错。
- 预期结果：限值内的有效行完整解码。驱动在累计单行越过硬上限时立即返回 `LineTooLarge`，关闭连接并收口在途请求，超限拒绝不依赖换行或 EOF，缓冲不随完整超限载荷增长。

### ACP-013 严格 v2 先确认后终态

- 用例级别：L5
- 操作步骤：经宿主向严格 v2 子进程发送提示词。先发送同会话 `session/prompt` 成功响应，结果仅含 `messageId`。随后分阶段发送根会话初始 `idle`（带可识别的停止原因）、用户回显、根会话 `running`、至少两个带来源 `messageId` 的非空助手文本增量。保持根会话前台活跃直到确认这些增量已按序到达，再发送根会话 `idle` 和 `stopReason: end_turn`，随后发送重复 `idle`。
- 预期结果：成功确认、初始 `idle` 和用户回显都不会结束回合。助手侧只交付两段助手文本，保持到达顺序与来源标识，用户回显不会形成助手输出。有效的根会话 `running` 到 `idle` 迁移之后交付唯一 `end_turn`，其序号晚于本轮所有助手增量。重复 `idle` 无新增终态。

### ACP-014 严格 v2 先终态后确认并隔离会话信号

- 用例级别：L5
- 操作步骤：提示词前发送根会话空闲快照。第一轮延迟响应，发送初始或重复 `idle`、另一会话的活动和终态、根会话 `requires_action`、与延迟响应 `messageId` 一致的 `user_message_chunk`、根会话模型文本及 `idle(end_turn)`。发送原因不同的重复 `idle` 后才回复提示词。第二轮先确认，再发送过时或属于其他会话的状态，随后发送匹配当前 `messageId` 的 `user_message`、本轮根会话活动、文本和终态。
- 预期结果：第一轮的初始快照、其他会话状态和未确认的真实终态均不会提前结束回合。确认到达后释放已记录的首个有效根会话终态，停止原因保持 `end_turn`，终态恰好一次。第二轮不消费前一轮快照或其他会话状态，仅自身有效根会话迁移结束回合，文本和唯一终态各自归属对应轮次。
- 自主活动对照：先结束未包含本次插入消息的根会话自主活动，再插入并确认当前提示词。已有活动先行结束不得提前释放提交。发送当前消息及对应的活动终态后才能结束当前回合。
- 积压对照：在提示词提交前经 stdio 注入超过一次缓冲容量的有界旧增量，宿主完成入队确认并继续交付真实回合。对仍活跃的自主根活动先发取消，再提交新一轮。桩确认前一活动 `idle(cancelled)` 前没有新提示词，且新一轮由自身确认、文本和终态结束。
- 审批阻塞对照：自主活动发起根审批并停在 `requires_action`，此时本机可接收下一提示词并裁决旧审批。旧活动结束后，新提示词才写入下行。取消仍在等待的下一提示词时，子进程仅收到旧活动取消，下一提示词在本地收口。

### ACP-015 完整权限往返与有界取消

- 用例级别：L5
- 操作步骤：严格 v2 子进程在提示词后发送 `session/request_permission`，带 JSON-RPC ID、`title`、`subject: {type: "tool_call", toolCall: ...}`、结构化选项及扩展。驱动侧断言原始字段，宿主侧检查投影后的审批卡，裁决第二项后检查子进程收到的精确回包。另触发反向审批取消，以及提示词确认前和确认后的运行取消。
- 预期结果：原请求 ID、完整选项及主体扩展在驱动边界保真，宿主展示可识别的操作和全部选项，回包使用原 JSON-RPC ID 和精确选项 ID。反向审批取消使用原 ID 返回 `outcome: cancelled` 且不携带选项。两种运行取消顺序均释放当前回合并产生唯一取消结果。
- 子会话权限对照：在同一次写入中发送根会话建立响应、标准 v2 `subagent_update` 和来自该子会话的 `session/request_permission`。审批卡须晚于委派发布并保持子身份，适配器须收到原请求 ID 与选项。重复子终态只生效一次，未知父会话声明与原生 ID 未登记的审批均不得进入根会话。
- 取消竞态对照：收到 Auriga 上行提示词入队确认后立即发取消，此时 ACP 桩仍未发插入确认。用子进程检查 `cancel` 位于被取消的 `prompt` 之后。确认前取消的 `-32800` 若尚有活动则等待取消终态或关闭连接。对端发送 `$/cancel_request` 精确关闭一张卡并用原请求 ID 回复一次；第二个待决请求仍可独立裁决。
- 审批归属与提交对照：`session/new` 响应后紧接的根审批卡可裁决。其他原生会话的审批以原 ID 回复 `cancelled`，根会话不创建卡片。对端取消可结束一直挂起的回调。驱动未提交本地选项时，卡片与最终审计均为取消且不保留选项，本地裁决返回失败。分别核验批准与取消的审计定案结果，并保留写入失败不得放行的断言。
- 审计定案恢复对照：准备写入成功，驱动提交选项后分别注入定案写入和持久幂等写入不可用。客户端裁决仍返回已应用，订阅方收到已批准卡片。存储不可用时同键同参仍重放已应用，同键异参返回冲突。存储恢复后同键重放补写持久结果，后台任务定案同一条审计行，Harness 只收到一次授权回复。

### ACP-016 不支持能力和 RPC 等待超时

- 用例级别：L5
- 操作步骤：在 `acp_driver_integration` 目标运行 `test_acp_005_unsupported_and_timeouts` 并覆盖各自独立的子进程分支。令一端未声明恢复或加载能力，另一端在声明能力后对对应方法响应 `-32601`。分别扣住 `initialize`、会话创建或恢复请求以及提示词确认响应，令各请求跨过其配置窗口；在提示词超时分支同时检查待决审批结果。
- 预期结果：未声明或方法不可用返回明确 `CapabilityUnsupported`，无伪造会话或成功。各个无响应请求按其截止时间返回明确超时，待决请求得到收口且未审批权限不会默认放行。初始化失败回收受管连接，宿主提示词失败后的连接隔离按 ACP-017 判定。

### ACP-017 v2 失效回合与旧连接隔离

- 用例级别：L5
- 操作步骤：用独立宿主会话分别进入真实会话泵并设置回合截止时间。① 确认后发根会话初始 `idle`、`running`、匹配确认 ID 的 `user_message` 和另一会话的 `idle`。再发根会话文本以确认前序已消费，断言仍在途，扣住有效终态至超时。② 已发同一消息和有效根会话终态，扣住提示词确认至超时。③ 在确认前和确认后分别关闭 stdio。④ 分别发送缺少 `messageId`、只含 v1 `stopReason` 的 v2 成功响应和格式错误的状态更新。让旧子进程尝试发迟到帧，并通过新连接开始独立回合。
- 预期结果：①②以明确超时失败结束，③以明确传输关闭失败结束，④以明确协议失败结束，任何分支均无成功终态。每个失败回合交付一个结果，关闭失效连接并回收进程。晚到确认、增量及终态无法完成或污染新连接上的回合，新回合凭自身的有效确认和终态完成。
- 对照终态：额外发送有效的 `idle(error)` 和原因缺失、`null`、未知的 `idle`。前者只产出失败结果，后者释放回合并记录明确未知原因，下一提示仍可入队和完成。
- 帧错误对照：v2 在提交确认后发送超限无换行行或畸形 RPC 信封，分别观察到帧超限和无效报文原因，且宿主不靠在途 RPC 才能收到此错误。

### ACP-018 正常停机和挂起整树回收回归

- 用例级别：L5
- 操作步骤：在 `acp_driver_integration` 目标运行 `test_acp_001_lifecycle_and_reap`，分别通过正常协商连接启动可在 stdin 关闭后主动退出的仓库子进程，以及派生常驻子进程且忽略关闭的仓库子进程。停机前记录实际本例进程身份并确认工作进程及派生进程已存活；用配置的宽限期关闭连接，核对进程、驱动任务和受管注册表。
- 预期结果：响应关闭的子进程在输入关闭后于宽限期内退出，相关 I/O 任务收口。挂起路径在宽限期后按有界截止回收主子进程及全部后代，受管注册表无本例残留。通过条件以观察到退出和任务收口为准。

### ACP-019 结构化载荷、未知扩展和诊断脱敏回归

- 用例级别：L5
- 操作步骤：在 `acp_driver_integration` 目标以 `test_acp_006_raw_extensions_bignum_and_redaction` 为基线，分别用合规 v1 和 v2 报文往返结构化提示内容，并在实现信息或能力、会话结果、会话更新与审批上下文中放置嵌套的未知扩展和 `900719925474099312345`。让子进程向宿主发送无文本的结构化内容、空文本、正常助手文本和用户回显，在驱动原始边界及控制面分别观测。用合成的提示词、工具参数和凭据哨兵触发含控制字符及超长输出的错误路径，检查对外错误与诊断摘录。
- 预期结果：驱动原始边界保持结构化内容、未知键及大整数词法，结构化载荷不会被扁平化为字符串。控制面的助手文本增量只来自非空助手文本，空文本、非文本载荷及用户回显不会生成伪助手文本。错误的 `Display`、`Debug` 和诊断输出有界，无控制字符注入或合成敏感哨兵泄漏。

### ACP-020 真实已认证 Codex 模型单会话 L6

- 用例级别：L6
- 操作步骤：沿用长期套件 `DAEM-007` 的现有命令入口，在新工作区以 `cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_007_real_codex_acp_e2e` 运行唯一实际用例。执行前由运行者确认 `AURIGA_CODEX_ACP_CMD` 指向可无 Shell 拉起的真实固定版本 Codex ACP 适配器，固定并记录实际选择的 Codex CLI 版本（可通过 `CODEX_PATH`），仅用 `codex login status` 验证该 CLI 已登录。参考组合为 `codex-acp` 2.13.0 和 Codex CLI 0.172.0。Windows 如适配器只提供 JS 入口，使用工作区外显式调用 `node.exe` 与入口脚本的无 Shell 启动器。用隔离的 `--data-dir`、`--log-dir` 和工作区拉起宿主，经 `LocalOwner` 创建一个 Codex 会话并订阅后送出一条无工具提示，要求仅回复 `OK`。在同一整体截止内收集模型增量、终态与首次终态后的有界观察结果，记录运行中的适配器和 Codex 子孙进程身份，关闭宿主后核对全部退出。检查本次 Auriga 日志及错误输出是否包含完整提示词、凭据值或认证载荷，记录脱敏结论。
- 预期结果：恰好执行一个探针。真实 v2 适配器和已认证 Codex 模型服务完成握手和回合，至少一个非空助手 `StreamDelta`，助手文本按序拼接后恰为 `OK`。该会话事件序号严格递增，全部助手增量先于唯一的正常 `end_turn`，无工具调用或额外终态。停机或失败后无本例进程残留，日志及错误无完整提示词或认证素材。缺少适配器、CLI、认证或模型服务等外部前提时如实标记 `not-run` 和原因，强行调用探针仍需显式失败。协议、输出、终态、超时、清理或脱敏断言失败均记 `failed`，零用例、静默跳过及模拟输出均不能记 `passed`。
- 协议交叉证据：从本次实际 L6 连接的结构化脱敏诊断确认请求首选 v2、对端选择 v2、收到有效插入确认、根会话按 `end_turn` 到达 `idle`，以及工具更新计数为零。并将这些断言与上行文本、序号、终态个数和进程回收一起检查。
- 观测超时后等待已有所有者完成停机并核对操作系统进程身份，再移除临时目录。回收失败产生独立失败结果。
- 使用同一观测清理逻辑连接确定性挂起子进程，强制触发观测超时。验证整树退出后才允许清理，且观测超时与回收失败可以分别报告。

### ACP-021 标准 `session/list`、`session/delete` 扩展保真与 `-32601` 能力不支持透传

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 测试（`cargo test -p auriga-harness-driver --locked`）中拉起跨进程模拟 ACP stdio 子进程桩验证新方法与错误边界：① **标准 `session/list` 与扩展保真**：发送带 `cwd` 与分页 `cursor` 的 `AcpConnection::session_list`，令模拟桩返回多条 `AcpListedSession`（含 `sessionId`、`cwd`、`title`、`updatedAt`）与 `nextCursor`，并在载荷中附带未知嵌套扩展字段（如 `"x_vendor_list": {"tag": 7}`）与超 IEEE 754 `2^53 - 1` 精度的大整数字面量（`900719925474099312345`）；② **标准 `session/delete`**：发送 `AcpConnection::session_delete`（含扩展字段），测试返回 `deleted: Some(true)` 与无 `deleted` 字段的合法响应；③ **`-32601` 能力不支持透传与超时收口**：切换至返回 JSON-RPC `-32601`（Method not found）的模拟桩以及挂起超时的模拟桩，分别调用 `session_list` 与 `session_delete`；④ 每段调用完成后均确定性执行 `conn.shutdown()` 并核验 OS 进程表与 `crates/harness-driver/Cargo.toml` 依赖约束，清理临时文件。
- 预期结果：① `session_list` 与 `session_delete` 成功响应无损保留所有标准字段、未知扩展键值与 `900719925474099312345` 原始大整数词法；② 对端返回 `-32601` 时均精确返回 `AcpDriverError::CapabilityUnsupported`（绝不静默返回空列表或成功），超时场景及时返回超时错误并清理待决槽位；③ `conn.shutdown()` 后模拟子进程及关联 I/O 线程全部回收归零；④ `auriga-harness-driver` 保持零 `auriga-contract` 依赖与零新增第三方依赖。

### ACP-022 拆分 RPC 超时模型与 v1/v2 流式看门狗活跃重置及 `ACP-016`/`ACP-017` 隔离回归

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：使用隔离临时 `--data-dir`、`--log-dir` 与工作区，在 `crates/harness-driver`（`acp_driver_integration`）与 `crates/host`（`codex_acp_interop` 等）拉起跨进程确定性模拟 ACP stdio 子进程桩，校验配置默认值（`harness_request_timeout = 30s`、`harness_turn_idle_timeout = 300s`、`harness_suspend_timeout_during_approval = true` 及误设 `Duration::ZERO` 时钳制至最小正数 `1ms` 防假超时）后，缩时配置较短的 `request_timeout`（如 `300ms`）与更长的 `turn_idle_timeout`（如 `1.2s`）执行四组验证：① **控制面与便捷入口短超时保持**：分别扣住 `initialize`、`session/new`、`session/resume`、`session/load`、`session/list`、`session/delete`、直调 `AcpConnection::session_prompt` 以及 ACP v2 `session/prompt` 插入确认响应（覆盖 `ACP-016` `"unsupported"`/`"timeout"` 与 `ACP-017` `"no-ack"`）超过 `request_timeout` 但小于 `turn_idle_timeout`，同时验证未声明或返回 `-32601` 时的能力报错；② **ACP v1 解除驱动固定截止与看门狗托底**：拉起协商为 v1 的模拟桩，令整轮 `session/prompt` 耗时超过 `2.5 * request_timeout`（期间按小于 `turn_idle_timeout` 的间隔连续推送多段有效根会话 `session/update` 增量）后返回 `stopReason: "end_turn"`，并另测 v1 静默停滞超过 `turn_idle_timeout` 的超时收口；③ **ACP v2 `await_turn` 与 `drain_foreground` 重置与噪声隔离**：在 v2 模拟桩上依次执行（a）插入确认后连续间隔推送根会话与已登记子会话的有效增量，总时长超过 `request_timeout` 且超过单次 `turn_idle_timeout` 后送达 `idle(end_turn)`；（b）已有自主前台活动占线时提交下一提示词进入 `drain_foreground`，旧活动在超过 `request_timeout` 期间持续推送有效更新后回到 `idle`，再放行新提示词完成；（c）验证仅发送未绑定外部 `sessionId` 更新/终态的 `"foreign-idle"` 与彻底无进展空转超时场景；④ 运行既有长期回归 `ACP-016` 与 `ACP-017` 全量隔离断言并执行停机清理，核验日志脱敏与进程表。
- 预期结果：① 控制面握手/元数据 RPC、直调 `AcpConnection::session_prompt` 与 v2 插入确认均严格在 `request_timeout` 窗口内返回超时错误而不等待 `turn_idle_timeout`，不支持方法明确返回 `CapabilityUnsupported`；② v1 长回合在有效流式进展驱动下顺利完成并按序交付全部增量与唯一 `TurnFinished { stop_reason: "end_turn" }`，静默停滞则在 `turn_idle_timeout` 到期时由上层看门狗精准终止并清理；③ v2 `await_turn` 与 `drain_foreground` 在收到根会话或已登记子会话有效更新时持续重置看门狗并保持前后活动顺序隔离与唯一终态，未绑定噪声（`"foreign-idle"`）绝不重置看门狗并在窗口到期时超时失败、关闭旧连接并回收失效进程树（`!is_pid_managed(old_pid)`），且后续新连接可正常建立新回合；④ `ACP-016` 与 `ACP-017` 全部回归断言零退化，停机后受管 PID 与 I/O 线程归零，日志无敏感正文泄漏。

### ACP-023 全协议主子在途审批免计时挂起、归零重起算与未绑定来源隔离

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录与工作区中启动 `HeadlessHost` 与模拟 ACP stdio 子进程桩，缩时配置 `request_timeout = 300ms`、`turn_idle_timeout = 600ms` 且默认启用 `harness_suspend_timeout_during_approval = true`，执行五组验证：① **v1/v2 主子在途审批挂起、归零重起算与防锁死**：分别在 ACP v1 根会话、ACP v2 根会话（含 v2 根会话处于 `state_update: "requires_action"` 并伴随真实 `session/request_permission` 请求挂起）以及 ACP v2 已登记子会话执行期间发出合法 `session/request_permission`，先静默等待超过 `2 * turn_idle_timeout` 确认未超时断连，再提交选定审批裁决；随后分为两路核验：（a）正常路径静默等待接近但小于 `turn_idle_timeout`（如 `450ms`）后继续推送流式增量直至正常终态；（b）防锁死路径在 v2 `requires_action` 伴随的审批提交裁决归零后，对端**不发送 `"running"`** 且此后持续静默超过 `turn_idle_timeout`，确认不会永久锁死；另单独向 v2 根会话仅发送 `state_update: "requires_action"` 而不发起任何 `session/request_permission` 并静默超过 `turn_idle_timeout`；同步覆盖 `drain_foreground` 等待旧自主活动期间触发合法审批的场景；② **多并发审批与 `$/cancel_request` 计数同步**：在同一回合连续发起两条合法审批请求，观测 `AcpConnection::subscribe_pending_permissions()` 从 `0 -> 1 -> 2`，由对端发送 `$/cancel_request` 取消第一条（`2 -> 1`）后再静默等待超过 `turn_idle_timeout`，随后裁决第二条使计数归零（`1 -> 0`）并观测完整 `turn_idle_timeout` 重新起算，同时并发高频插入/取消/裁决验证 `watch` 计数与 `PendingPermissions` 同锁一致性；③ **未绑定来源审批防误挂起**：在回合空闲期间向宿主注入来源 `sessionId` 既不匹配根会话也不匹配已委派子会话的 `session/request_permission`，继续静默等待跨越 `turn_idle_timeout`；④ **显式关闭开关兼容 `ACP-017` `"approval-timeout"`**：设置 `harness_suspend_timeout_during_approval = false` 运行 `"approval-timeout"` 场景直至超时收口；⑤ 检查 `SqliteControlStore` 审批审计表、`HeadlessHost::shutdown` 与受管进程表。
- 预期结果：① 启用审批免计时时，v1 根会话、v2 根会话（处于 `requires_action` 并伴随真实 `session/request_permission` 请求）与已登记子会话的在途审批期间及 `drain_foreground` 挂起审批期间均暂停看门狗到期触发；审批裁决提交归零后看门狗立即按完整 `turn_idle_timeout` 重新起算，正常路径等待 `450ms` 不会假超时并顺利完成回合，主/子审批卡状态与审计最终裁决严格与下行提交回执一致；防锁死路径中，v2 `requires_action` 伴随的审批提交裁决归零后，即使对端不发送 `"running"` 且此后静默超过 `turn_idle_timeout`，看门狗也按完整 `turn_idle_timeout` 重新起算并最终超时失败收口（绝不永久锁死）；对端仅发送 `state_update: "requires_action"` 而未发任何 `session/request_permission` 时绝不挂起看门狗，窗口到期正常超时收口；② 多审批仅在全部合法待决 `session/request_permission` 计数归零后恢复计时并重置完整窗口，`$/cancel_request` 按原 JSON-RPC `id` 回复 `cancelled` 且不干扰其余待决审批；③ 未绑定来源的非法审批直接按原 `id` 回复 `cancelled`、不创建审批卡、不递增 `subscribe_pending_permissions()` 计数且绝不挂起看门狗，窗口到期正常超时失败；④ 关闭免计时开关时 `"approval-timeout"` 精确在 `turn_idle_timeout` 超时失败，未决审批卡收口为 `Cancelled`（无 `selected_option_id`、审计无 `Selected`）并回收进程树，100% 兼容既有 `ACP-017`；⑤ 停机后无任何受管进程残留。

### ACP-024 `observe_delegation` 字节级短路预筛、热路径转义保真与 `ACP-015` 子树回归

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host` 单元测试与 `codex_acp_interop` 集成测试中使用隔离工作区与模拟 ACP stdio 桩执行四组验证：① **普通高频增量短路基准对照**：构造并发发送大量不含 `"subagent_"` 且不含 `"\\u"` 的常规 `session/update` 通知（覆盖 `agent_message_chunk`、`agent_thought_chunk`、`tool_call`、`state_update`、`user_message_chunk` 等）输入 `NativeSessionRoute::observe_delegation`，核对短路返回行为与子会话注册表状态；② **Unicode 转义与 JSON 转义载荷**：发送 `"sessionUpdate": "\u0073ubagent_delegated"`、`"sessionUpdate": "subagent_\u0075pdate"`，以及 `sessionId` / `subagentSessionId` / `childSessionId` / `parentSessionId` 包含合法 JSON 转义（如 `\"`、`\\`、`\u002d`）和前后空白字符的有效标准 v2 与传统委派通知；③ **非字符串/`null` 混合干扰字段与畸形委派边界**：同帧混杂 `"sessionId": 123`、`"parentSessionId": null`、`"meta": {"arr": [1, true]}` 但携带有效 `"subagentSessionId": "child-mixed"`，以及分别测试缺失子 ID、空串 `""`、纯空白 `"   "`、数值子 ID（如 `42`）、与根/父会话同名或未知父会话的畸形委派通知；④ **端到端委派路由与 `ACP-015` 子树回归**：在真实 `HeadlessHost` 会话泵中验证上述 Unicode 转义/混合干扰委派后的子会话文本增量归属与子会话 `session/request_permission` 路由，并运行完整 `ACP-015` 回归（标准 v2 `subagent_update` 父子绑定与重复终态幂等、子审批晚于委派发布、确认前后取消竞态与审计定案恢复），最后停机清理。
- 预期结果：① 不含 `"subagent_"` 与 `"\\u"` 的普通增量全部经字节级短路返回，不误注册任何子会话；② Unicode 转义形式与带 JSON 转义字符的有效委派及混杂非字符串/`null`/对象干扰字段的有效委派均被轻量解析无损识别，正确去除首尾空白并登记子会话归属，后续子会话文本与反向权限审批精准路由至对应子会话；③ 缺失、空串、纯空白、数值类型子 ID 及未知父会话委派均被安全拒绝，绝不伪造子会话或放行越权审批（`subagent_delegated` 无有效子 ID 时按原规则降级为 `TimelineItemKind::ToolCall` 且 `subagent_session_id: None`）；④ `ACP-015` 全套权限往返与子树回归全部通过，停机后受管进程归零。

### ACP-025 已转正附件块分级下行透传、安全拒绝、跨平台 URI 与工作区依赖门禁

- 用例级别：L1/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 与 `crates/host` 中使用隔离 `blobs_dir`（覆盖含空格与 Unicode 路径，以及跨平台盘符与 UNC 路径单元测试）、`HeadlessHost`、控制面 `BlobLeasePort` 暂存转正流程及捕获下行 `session/prompt` 原始 JSON 行的模拟 ACP stdio 桩执行五组验证：① **对端能力解析**：校验 `AcpConnection::prompt_capabilities()` 对缺失 `promptCapabilities`（默认 `image = false, embedded_context = false, resource_link = true`）、v2 `capabilities.promptCapabilities`、v1/回退 `agentCapabilities.promptCapabilities` 以及显式声明 `"resourceLink": false` 时的精确解析；② **能力与阈值分级透传（`<= 2 MiB` 与降级边界）**：先将测试字节写入控制面暂存并转正获得合法 `attachment_blob_ids`，向声明支持 `image + embeddedContext + resourceLink` 的模拟桩分别提交（a）`<= 2 MiB` 合法光栅图（PNG/JPEG/GIF/WebP，含误导文件名）与整文件合法 UTF-8 文本；（b）`> 2 MiB`（`2 MiB + 1` 字节）大附件、0 字节文件、前 `4 KiB` 为合法 UTF-8 但后续含非法 UTF-8 字节的二进制文件、普通二进制文件，以及单个 `<= 2 MiB` 但多附件累计编码后逼近 `MAX_OUTGOING_PROMPT_FRAME_BYTES`（`3.75 MiB`）的组合提交；③ **跨平台 `file://` URI 编码验证**：在含空格、Unicode、Windows 盘符路径（`\\?\C:\dir name\中文\...`）、Windows UNC 路径（`\\?\UNC\server\share\...`）、Unix 路径（含路径段普通冒号 `:` 编码为 `%3A`）及 `canonicalize` 失败时的相对路径补全场景下核验 `path_to_file_uri` 与出站 `resource_link` 的 `uri` 字段；④ **两层独立拒绝边界验证且保留健康连接**：**④a 适配器直调边界（绕过控制面 `claim_for_session`）**：直接向活跃健康会话的 `AcpHarnessSessionHandle::prompt` 传入路径穿越 `../`、内部保留前缀 `tz-*`、不存在的 `blob_id` 以及未注入 `blobs_dir`（`None`），验证每次拒绝后在同一连接提交正常文本回合仍顺利完成；**④b `HeadlessHost` 端到端链路**：对伪造扩展名但魔数为 `<svg>` / `<html>` / `<?xml` 的主动文本载荷（分别测试仅支持 `image`+`resourceLink`、支持 `embeddedContext` 与全关闭三种对端）、能力不支持组合（如大图但 `resourceLink = false`，或光栅图但 `image = false && resourceLink = false`）、以及即使全部降级 `resource_link` 仍超 `3.75 MiB`/`4 MiB` 预算的批量附件，**每次使用新暂存并转正的独立 `blob_id`** 通过真实 `HeadlessHost` 提交，每次拒绝后立即在同一原会话提交一条合法普通文本提示词并检查日志/错误输出；⑤ **工作区依赖与零变动门禁**：核对 `auriga-contract`、`clients/` 与 `Cargo.toml`/`Cargo.lock` 零变更，并执行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`。
- 预期结果：① `AcpPromptCapabilities` 按协商代际与回退键准确反映对端能力及基线默认值；② `<= 2 MiB` 合法光栅图组装为标准 ACP `image` 块（Base64 + 魔数 MIME），整文件合法 UTF-8 文本组装为标准 `resource` 块（`uri` + `text/plain; charset=utf-8` + 正文）；超 `2 MiB`、0 字节、后段非 UTF-8、普通二进制及逼近帧预算的附件自动降级为标准 `resource_link`（含合法 `file://` URI、安全 MIME、`name`、`size`），所有出站单行 JSON-RPC 帧均严格小于 `4 MiB` 硬上限且零静默丢弃；③ 跨平台 `file://` URI（含空格/Unicode、Windows 盘符保留 `:` 与 UNC、Unix 路径段普通冒号 `:` 编码为 `%3A` 以及相对路径补全）均符合 RFC 8089 / RFC 3986 规范；④ **④a 适配器直调边界**：`validate_blob_id` 路径穿越与 `tz-*` 保留前缀校验、缺失文件 `NotFound -> InvalidRequest` 以及未注入 `blobs_dir` 返回 `InternalUnavailable` 均在适配器层真实拦截生效（未被控制面提前屏蔽），且随后同连接正常文本回合顺利完成；**④b `HeadlessHost` 端到端链路**：SVG/HTML/XML 主动载荷绝不被伪装为图像 MIME 走 `image` 块下发；能力不支持返回 `ContractErrorCategory::CapabilityUnsupported`；超帧预算批量附件在写入下行管道前被拒绝并返回 `ContractErrorCategory::InvalidRequest`；上述所有错误与日志均不泄漏附件正文或文件路径，且均未销毁原健康会话连接（紧随其后的正常文本提示词在同一连接成功完结）；⑤ `workspace_dependency_rules --locked` 全绿，验证 `auriga-control-plane` 与 `auriga-transcript` 维持零互依且工作区 7-Crate 单向依赖与零新依赖要求严格成立。

### ACP-026 L1 严格 LF 分帧、方言空行开关、关联键、`DriverError` 风控提示与读线程同步钩子原子性

- 用例级别：L1/L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 单元测试与 `acp_driver_integration`、`codex_acp_interop` 中执行五组核验：① **严格 `\n` 分帧与 `4 MiB` 分配前拦截**：向 `transport::framing` 字节流分帧器及跨进程子进程桩分别写入包含 Unicode 行分隔符 `U+2028` / `U+2029` 的合法 JSON 帧（含跨读分片边界）、带单个前导 `\r\n` 与双 `\r\r\n` 结尾的行，以及持续输出无 `\n` 且超 `MAX_FRAME_BYTES`（`4 MiB`）的连续字节段；② **方言 `ALLOW_BLANK_LINES` 开关**：分别以 `StandardJsonRpc2`（`ALLOW_BLANK_LINES = false`）与开启空行容忍的方言配置（如 `ALLOW_BLANK_LINES = true`）向传输路由投递纯空行及空白心跳行后紧接合法 JSON-RPC 帧；③ **`RpcCorrelationId` 与 `RpcTimeout` 分级**：在 `transport::router` 测试 `RpcCorrelationId::U64` 整数零堆分配请求与 `RpcCorrelationId::Str` 字符串 ID 请求并发回传路由，并验证 `RpcTimeout::Bounded` 超时触发与 `RpcTimeout::Unbounded` 不提前截断；④ **`DriverError` 协议中立风控分类与兼容别名**：验证 `AcpDriverError` 类型别名兼容模式匹配，并对含鉴权失败、限流 `429`/rate-limit、配额耗尽、策略受限与普通故障及敏感凭据哨兵的 `DriverError` 调用 `risk_hint()` 与 `Display`/`Debug` 检查；⑤ **读线程同步钩子原子性与 `ACP-INT-03`/`ACP-011` 回归**：利用 `on_response_sync` 与 `ReaderSyncState { after_session_established }` 及同锁 `PendingPermissionRegistry` / `watch::Receiver<usize>`，复现 `session/new` 成功响应后同一次写入紧跟根审批或已委派子审批，以及 v1 `session/load` 前 257+ 历史通知回放后接续新回合，运行 `acp_int_03_*`、`acp_011_*` 与 `ACP-001`..`ACP-012` 集成测试后清理进程与临时目录。
- 预期结果：① 含 `U+2028` / `U+2029` 的合法 JSON 帧保持整行完整而不被误截断，单前导 `\r` 正确剥离而双 `\r\r\n` 仅剥离紧邻 `\n` 的单个 `\r`；超 `4 MiB` 流在向行缓冲区分配拷贝前即返回 `DriverError::LineTooLarge { limit }` 并中止连接回收子进程；② `StandardJsonRpc2` 收到空行立即触发 `DriverError::InvalidPayload` 断连（守住 `ACP-017`），而 `ALLOW_BLANK_LINES = true` 方言安全跳过空行并完整解码后续帧；③ `RpcCorrelationId::U64` 与 `Str` 均精准关联对应待决请求，`Bounded`/`Unbounded` 行为符合预期；④ `DriverError::risk_hint()` 精准映射 `AuthInvalid`、`RateLimited`、`QuotaExceeded`、`PolicyRestricted` 与 `None`，`Display`/`Debug` 严格脱敏不泄漏敏感哨兵，且 `AcpDriverError` 兼容既有调用方；⑤ `session/new` / `session/resume` / `session/load` 响应在 `stdout` 同步读线程当场原子绑定原生路由并置位 `after_session_established = true`，紧邻同批审批精准归属主/子会话且 `watch` 计数与注册表同锁一致，`acp_int_03_*`、`acp_011_*` 与 `ACP-001`..`ACP-012` 全量回归零退化，停机后受管 PID 与 I/O 线程归零。

### ACP-027 L3 多驱动 SPI、`DriverTrack` 静态定轨与跨轨隔离、`ShortTtlReadPool` 淘汰、停机排空与 7-Crate 依赖门禁

- 用例级别：L1/L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host` 单测、集成测试与工作区依赖门禁中执行五组核验：① **`DriverTrack` 静态定轨与禁止运行期静默跨轨回退**：向 `HostHarnessAdapter` 分别配置 `DriverTrack::Auto`、`DriverTrack::StandardAcp` 与 `DriverTrack::Native`（注入可控多轨测试后端桩），模拟在 `Auto` 建连前选定主轨后于运行期首轮 RPC 或回合返回可恢复/协议错误，核对是否发生向备轨静默重试；另测试 `Auto` 建连阶段失败的错误处理；② **跨轨 `native_session_id` 隔离校验**：对 `StandardAcp` 轨分别传入带原生方言保留前缀（`auriga-native:...`、`codex-thread:...`、`pi-rpc:...`）的 `native_session_id` 调用恢复、预览或删除，以及在 `Native` 轨传入非对应方言或标准 ACP 标识（按 `validate_native_session_track_isolation` 规则），观测返回错误类别与下行后端调用次数；③ **`ShortTtlReadPool<C>` 容量与 TTL 淘汰及并发槽位**：构造有界容量（如上限 `2`）与短 TTL（如 `100ms`）的 `ShortTtlReadPool<C>`，依次插入 `3` 个不同键连接、等待 TTL 超期后再分别触发 `evict_by_key`、`evict_all` 与异步 `shutdown`，并验证三段式门面（预留风控熔断守卫槽位、按 `harness_id` 并发 `Semaphore` 与只读 `Singleflight`）并发只读调用与透传行为；④ **`HeadlessHost::shutdown()` Step 3 排空**：在 `HeadlessHost` 活跃会话与只读缓存均有受管子进程和连接池条目时调用 `HeadlessHost::shutdown().await`，记录 Step 3 执行前后 `harness_adapter.shutdown()` 排空状态与 OS 受管进程表；⑤ **7-Crate 单向依赖与零修改门禁**：核对 `auriga-contract`、`auriga-platform`、`auriga-remote-gateway`、`clients/` 与 `Cargo.toml`/`Cargo.lock` 零变更，运行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`。
- 预期结果：① `DriverTrack::Auto` 仅在建连前静态定轨一次；运行期任何 RPC 或回合错误均原样向上传播，严禁静默切换轨道重试（备轨建连/调用计数严格为 `0`）；② 跨轨 `native_session_id` 在进入后端前即被 `validate_native_session_track_isolation` 拦截并返回 `ContractErrorCategory::CapabilityUnsupported`，下行后端未收到任何越轨请求；③ `ShortTtlReadPool<C>` 严格按容量淘汰最旧条目、按 TTL 过期裁剪，并在 `evict_by_key` / `evict_all` / `shutdown` 后彻底关闭释放连接资源，三段式门面并发守卫无死锁或泄漏；④ `HeadlessHost::shutdown()` Step 3 确定性排空 `harness_adapter` 后端及连接池，停机后受管 PID 与 I/O 线程归零；⑤ `workspace_dependency_rules --locked` 全绿，验证工作区保持严格 7-Crate 单向依赖、`auriga-harness-driver` 零依赖 `auriga-contract`、`auriga-control-plane` 与 `auriga-transcript` 零互依。

### ACP-028 `TurnIdleWatchdog` 三元组超时、两阶段非阻塞软取消与 `ACP-016`/`ACP-017`/`ACP-022`/`ACP-023` 回归

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host` 单元测试与 `codex_acp_interop` 等集成测试中执行四组核验：① **`HeadlessHostConfig` 三元组配置与 `TurnIdleWatchdog` 纯状态机**：验证默认配置（`harness_request_timeout = 30s`、`harness_turn_idle_timeout = 300s`、`harness_approval_timeout = None`）及 `with_approval_timeout` / 兼容包装 `with_suspend_timeout_during_approval(bool)` 语义映射；对 `TurnIdleWatchdog` 分别测算（a）`approval_timeout: None` 下 `sync_pending_approvals(0 -> 1 -> 0)` 的挂起（`is_suspended() == true`）与归零后完整 `turn_idle_timeout` 重起算；（b）`approval_timeout: Some(dur)` 下进入待决审批切换为 `dur` 有限倒计时及归零重置；（c）合法 `reset_on_activity()` 刷新空闲截止；（d）仅未绑定外部事件时不调用重置；② **端到端三元组与有限审批超时**：在 `HeadlessHost` 中缩时配置 `request_timeout = 300ms`、`turn_idle_timeout = 800ms`，分别测试 `harness_approval_timeout = None`（审批等待 `> 2 * turn_idle_timeout` 不误杀、裁决归零后按 `800ms` 重起算并在 `requires_action` 无后续 `"running"` 时防永久锁死）与 `harness_approval_timeout = Some(Duration::from_millis(250))`（覆盖合法审批超期触发审批超时失败、以及设置与 `turn_idle_timeout` 一致执行 `ACP-017` `"approval-timeout"` 场景）；③ **两阶段非阻塞软取消**：设置短宽限期（如 `200ms`）并在真实 `SessionActor` + `AcpSessionPump` 中提交长回合后由本地发起取消：（a）**正常软收口分支**：对端收到 `session/cancel` 后在 `80ms` 内回报 `idle(cancelled)`，记录 `cancel()` 返回耗时并继续同会话新回合；（b）**僵死进程强杀分支**：对端模拟桩完全忽略 `session/cancel` 且持续挂起（派生常驻孙进程写入 PID 文件），记录 `cancel()` 调用瞬间返回耗时（需远小于宽限期且不阻塞 `SessionActor` 处理状态查询/停机消息），随后等待宽限期届满，核验后台泵、`AcpConnection` 与 OS 进程表；④ **全量既有超时与并发回归**：执行 `ACP-016`、`ACP-017`、`ACP-022`、`ACP-023` 与 `m2_*` 回归并清理进程与临时目录。
- 预期结果：① `HeadlessHostConfig` 默认三元组与兼容构造器映射准确；`TurnIdleWatchdog` 在 `None` 下挂起计时、归零重起算、在 `Some(dur)` 下按有限窗口倒计时，不因 `requires_action` 锁死；② 端到端链路中，`None` 策略合法审批不误超时而未绑定来源审批绝不挂起看门狗；`Some(dur)` 有限超时精准触发审批超时失败并回收失效连接，兼容跑通 `ACP-017` `"approval-timeout"`（未决卡收口 `Cancelled`、审计无 `Selected`）；控制 RPC 与 v2 插入确认严格遵循短 `request_timeout`；③ 两阶段软取消中 `cancel()` 仅推送 `session/cancel` 与唤醒通知即在毫秒级非阻塞返回 `Ok(())`（耗时远低于宽限期，不阻塞 `SessionActor`）；正常分支在宽限期内收敛并清零宽限计时器以复用热连接；僵死分支在宽限期届满后由后台泵异步调用 `conn.shutdown().await` 强杀整棵受管进程组（主进程与孙进程均彻底终止，注册表零残留）并收口会话；④ `ACP-016`、`ACP-017`、`ACP-022`、`ACP-023` 与 `m2_*` 回归全部零退化通过。

### ACP-029 `observe_delegation` ANSI `\u001b` 与非 ASCII Unicode 转义免疫零分配预筛及 last-wins `Visitor` 慢路径保真

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host` 单元测试与 `codex_acp_interop` 集成测试中执行三组核验：① **ANSI `\u001b` 与非 ASCII Unicode 转义免疫零分配字节预筛**：构造高频且大体积（如单帧 `64 KiB`–`512 KiB`）的常规 `session/update` JSON 载荷（覆盖 `agent_message_chunk`、`agent_thought_chunk`、`tool_call`、`state_update`、`user_message_chunk` 与 `plan`），在正文中填充密集 ANSI 终端控制序列（`\u001b[38;5;196m...` 与 `\u001b[0m`）以及非 ASCII Unicode 转义（如 `\u4e2d\u6587`）且不含 `"subagent_"` 与其他 ASCII `\u00XX` 转义，输入 `NativeSessionRoute::observe_delegation`，核对零分配字节预筛直接短路跳过 JSON 解析且不误登记子会话；② **last-wins `Visitor` 慢路径保真（含尾部转义覆盖键与嵌套干扰对象）**：在同组测试中构造（a）大体积 `\u001b` 前缀叠加尾部 Unicode 转义重复覆盖键的载荷（如前部为 `"sessionUpdate": "agent_message_chunk"` 与大段 `\u001b` 终端输出，末尾覆写键为 `"\u0073essionUpdate":"\u0073ubagent_update"` 或 `"\u0073ubagent_delegated"`，并混杂嵌套干扰对象 `"meta":{"nested":{"sessionUpdate":"ignored"}}`）；（b）键名/值含 ASCII `\u00XX` 转义（如 `"\u0073essionUpdate"`、`"\u0073ubagent_delegated"`、`"subagent_\u0075pdate"`）；（c）混杂非字符串/`null`/数组干扰字段（如 `"sessionId": 123`、`"parentSessionId": null`、`"extra": {"arr": [1, true]}`）但含有效 `"subagentSessionId"` 与 JSON 转义的合法委派；（d）缺失、空串、纯空白、数值子 ID 或未知父会话的畸形委派；③ **端到端委派路由与 `ACP-015`/`ACP-024` 回归**：经真实 `HeadlessHost` 会话泵混发上述大体积 ANSI/非 ASCII `\u4e2d` 常规更新与尾部转义覆盖键/嵌套干扰委派及后续子会话增量/子审批，并运行 `ACP-015` 与 `ACP-024` 完整回归后停机清理。
- 预期结果：① 仅含 `\u001b` 与非 ASCII Unicode 转义（如 `\u4e2d`）且不含 `"subagent_"` 与非 ESC ASCII `\u00XX` 转义的常规大体积载荷全部经零分配字节预筛直接短路跳过 JSON 解析，零误注子会话；② 含大体积 `\u001b` + 尾部 Unicode 转义重复覆盖键（如末尾 `"\u0073essionUpdate":"\u0073ubagent_update"`）、嵌套干扰对象、键名/值 ASCII 转义及混杂非字符串/`null` 干扰字段的载荷均安全降级进入 last-wins `Visitor` 慢路径解析，100% 无损识别真实 `subagent_delegated` 与 `subagent_update` 委派并去除空白/完成转义解码（尾部覆盖键正确覆盖前值且不被嵌套干扰对象误导），畸形与无有效子身份委派严格拒绝绝不伪造；③ 端到端链路中子会话文本增量与反向权限审批精确路由至对应子会话，`ACP-015` 与 `ACP-024` 回归全绿，停机后受管 PID 归零。

### ACP-030 基于 `root_session_id` + `session_blob_refs` 的附件强归属校验、预算降级与 `ACP-025` 回归

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/transcript`、`crates/control-plane` 与 `crates/host`（含 `codex_acp_interop`）中使用隔离 `blobs_dir` 与 `transcript.db` 执行四组核验：① **`root_session_id` 装配与 `TranscriptStore` 归属核验**：验证 `SessionActor` 启动/恢复向 `HarnessLaunchSpec.root_session_id` 填入 `Some(session_id)`（外部只读列举/预览/删除操作填入 `None`），并直接针对 `TranscriptStore::is_claimed_session_attachment(root_session_id, blob_id)` 分别测试（a）合法归属当前根会话且 `storage_kind = 'attachment' AND is_ephemeral = 0 AND compression = 'none'` 的记录；（b）未关联当前会话、属于其他根会话、`storage_kind != 'attachment'`、`is_ephemeral = 1` 与 `compression != 'none'` 的记录；② **缺失依赖（`InternalUnavailable`）与跨会话越权/非法 ID（`InvalidRequest`）双边界兼容覆盖**：涵盖 `codex_acp_interop.rs` 中 `acp_025_4a` 的两段式边界——第一段验证未注入 `blobs_dir == None` 或 `transcript_store == None` 时直接拦截；第二段创建会话 A 与会话 B，在 `blobs_dir` 与 `transcript_store` 均就绪且注入 `TranscriptStore` + `claim_for_session` + `root_session_id: Some(...)`（同时另有 `root_session_id: None` 对照）的真实 `HeadlessHost` / `HostHarnessAdapter` 中，以会话 A 发起分别携带会话 B 合法已转正附件 `blob_B`、未转正临时 Blob、`tz-*`、`cm-*`、路径穿越 `../` 与不存在 Blob ID 的提示词提交，每次拒绝后立即在会话 A 提交正常文本回合，检查模拟桩未收到任何下行 `session/prompt` 与日志脱敏情况；③ **多附件累计内联总预算降级与超限拒绝**：覆盖 `codex_acp_interop.rs` 中 `verify_acp025_degrade_and_overbudget_cases` 与 `BlobPromptBudget` 可配预算——先向声明支持 `image + embeddedContext + resourceLink` 的模拟桩一次提交 `1_950_008 B + 1_310_043 B` 两枚合法已转正附件（总计超出标准 `2 MiB` 累计内联预算，并另测自定义低预算），再提交全部降级为 `resource_link` 仍超出单行安全上限的批量附件，并覆盖主动载荷（SVG/HTML/XML 伪装扩展名）与能力不支持组合；④ **`ACP-025` 全量回归与停机清理**：跑通 `ACP-025` 全量场景（跨平台 `file://` URI、两层独立拒绝与原健康连接保留），停机核对受管进程归零与零敏感泄露。
- 预期结果：① `SessionActor` 正确下传 `root_session_id`，`TranscriptStore::is_claimed_session_attachment` 严格仅对当前根会话已转正、未压缩、非临时 `attachment` 返回 `true`，其余全部返回 `false`；② 当 `blobs_dir == None` 或 `transcript_store == None` 时明确返回 `ContractErrorCategory::InternalUnavailable`；当 `blobs_dir` 与 `transcript_store` 均已就绪但 `root_session_id == None` 或 `is_claimed_session_attachment == false`（跨会话越权 `blob_B`、`cm-*`、`tz-*`、未转正临时 Blob、路径穿越及不存在 Blob）时在写入下行连接与读取磁盘前一律返回 `ContractErrorCategory::InvalidRequest`（`acp_025_4a` 两段均真实触发对应拦截，无绕过守卫假阳性），零磁盘文件内容读取、零日志敏感泄露，且原健康会话连接保持完好（紧随其后的正常文本回合成功完成）；③ `1_950_008 B + 1_310_043 B` 组合中第 1 项按内联块透传、第 2 项因累计超 `2 MiB` 内联预算自动降级为标准 `resource_link`（含合法 `file://` URI、安全 MIME、`name`、`size`），所有出站单行 JSON-RPC 帧均严格小于 `4 MiB` 硬上限；主动载荷绝不走 `image` 块，能力不支持返回 `CapabilityUnsupported`，全部降级仍超 `resource_link` 单帧上限的批量附件返回 `ContractErrorCategory::InvalidRequest` 且不中断健康会话；④ `ACP-025` 全量回归通过，停机后受管 PID 与 I/O 线程归零。

### ACP-031 无帧头 JSONL 分帧、双阶段握手、未知扩展/枚举前向容错与 `-32601`/风控脱敏

- 用例级别：L1/L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 单元测试与跨进程集成测试（`engines/codex_app_server` + `transport::framing`/`router`）中执行四组验证：① **无帧头 JSONL 与严格 `\n` 分帧硬上限**：以 `CodexAppServerCodec`（`WireDialect::HeaderlessJsonRpc`、`ALLOW_BLANK_LINES = true`）对接跨进程 Mock `codex app-server` 桩，向入站流分别发送省略 `"jsonrpc"` 字段的帧、显式携带 `"jsonrpc": "2.0"` 的帧、显式携带非法 `"jsonrpc": "1.0"` 的帧、纯空行与空白心跳行、跨读取分片且内含 `U+2028`/`U+2029` 的合法文本帧，以及持续输出无 `\n` 且超 `MAX_FRAME_BYTES`（`4 MiB`）的字节流，同时校验出站请求与通知是否省略 `"jsonrpc"` 字段；② **双阶段握手与失败整树回收**：分别拉起（a）严格校验先收到 `initialize { clientInfo }`、再收到无 `id` 且无 `params` 的 `{"method":"initialized"}` 通知后才放行 `thread/start` 的合规 Mock 桩；（b）在 `initialize` 响应阶段直接拒绝、返回畸形帧、未完成握手即关闭 `stdout` 或派生常驻孙进程后挂起超时（设置短 `request_timeout` 如 `200ms`）的异常桩，失败后核查操作系统进程表与 `ManagedProcessRegistry`；③ **防御性 `serde` 前向容错与大数保真**：令服务端在 `initialize`、回合通知与 `ThreadItem` 载荷中附带未知实验通知方法名（如 `"experimental/telemetry"`）、未知 `ThreadItem` 类型（如 `"experimentalFutureItem"`）、未知 `CodexTurnStatus` / `CollabAgentStatus` / `CollabAgentTool` 枚举值、多层未知嵌套扩展字段（如 `"x_codex_meta": {"nested": true}`）以及超出 IEEE 754 `2^53 - 1` 精度的大整数字面量（`900719925474099312345`），观察后续已知回合事件是否持续正常解码推进；④ **`-32601` 精确映射与风控脱敏**：对返回 JSON-RPC `-32601` 的方法校验错误映射，并对含鉴权失败、`429`/rate-limit、配额耗尽、策略受限以及合成提示词正文、文件路径、Diff 片段、控制字符与环境密钥哨兵的协议错误和 `stderr` 输出检查 `risk_hint()` 及 `Display`/`Debug` 脱敏结果，最后确定性关闭连接并清理临时文件。
- 预期结果：① `CodexAppServerCodec` 放行省略 `"jsonrpc"` 与 `"jsonrpc": "2.0"` 的入站帧及空行心跳，拒绝非法 `"jsonrpc": "1.0"`，出站帧均省略 `"jsonrpc"`；含 `U+2028`/`U+2029` 的合法帧完整解析而不被误截断；超 `4 MiB` 无换行流在分配整行缓冲区前即返回 `DriverError::LineTooLarge` 并立即中止连接、回收进程；② 合规桩严格按 `initialize` -> `{"method":"initialized"}` 完成双阶段握手并成功接续 `thread/start`；握手拒连、断流或超时均在截止时间内报错，主进程及派生孙进程彻底终止、`ManagedProcessRegistry` 零残留且 I/O 线程完整回收；③ 未知实验通知方法、未知 `ThreadItem`、未知枚举变体及未知扩展字段全部被安全兜底忽略或经 `extra` 保留，`900719925474099312345` 原样保留原始数字词法，绝不导致连接断开；④ `-32601` 精确映射为 `DriverError::CapabilityUnsupported`，其余错误精准保留 `risk_hint()` 风控提示，且错误 `Display`/`Debug` 与日志摘要长度有界、无控制字符注入、零泄漏提示词/路径/Diff/密钥哨兵。

### ACP-032 原生线程生命周期、`codex-thread:` 前缀、无重放同步预览、`delete` 降级 `archive` 与短 TTL 只读池

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host/tests/codex_app_server_interop.rs` 与 `crates/host` 单元测试中使用隔离工作区、`--data-dir`、`--log-dir` 及确定性 Mock `codex app-server` 桩执行四组验证：① **`codex-thread:` 幂等编解码与 `OnResponseSync` 原子绑定**：经 `HostHarnessAdapter` / `CodexAppServerBackend` 在 `"codex"` 原生轨道调用 `start_session`（`thread/start { cwd }`）与 `resume_session`（`thread/resume { threadId, cwd }`），核对上行 `OpenedHarnessSession.native_session_id` 格式、下发给子进程的剥离前缀后真实 `threadId`（包括对已带 `codex-thread:` 前缀输入防重复拼接 `codex-thread:codex-thread:`），并模拟 `thread/start` 成功响应同一次 `stdout` 写入紧跟反向审批请求验证读线程同步绑定；② **无流式重放分页列举与同步预览**：向 Mock 桩注入多条历史线程与回合条目（含 `Thread.updatedAt: i64` Unix 秒与分页 `cursor`/`nextCursor`），在短 TTL 只读池配置（如 `400ms`，另对照 `Duration::ZERO` 禁用模式与 `with_external_read_warmer_ttl` / `cancel_read_warmer_now`）下依次执行 `list_external_sessions`（`thread/list`）翻页与 `preview_external_session`（`thread/read { threadId, includeTurns: true }`），记录 Mock 桩拉起进程次数/PID、是否发送任何流式重放事件以及返回的摘要条目；③ **缓存驱逐与 `HeadlessHost::shutdown()` Step 3 排空**：在只读池存在热连接时，分别触发 `start_session`、`resume_session`、`delete_native_session`、`set_command`（切换命令代际）及等待短 TTL 到期后再查询，最后在活跃会话与只读缓存均有受管进程时调用 `HeadlessHost::shutdown().await`；④ **`delete_native_session` 三模式降级矩阵**：分别对接（a）支持 `thread/delete`；（b）`thread/delete` 返回 `-32601` 且支持 `thread/archive`；（c）`thread/delete` 与 `thread/archive` 均返回 `-32601`；（d）`thread/delete` 返回非 `-32601` 错误（如权限拒绝或超时）四种 Mock 桩调用 `delete_native_session("codex-thread:<id>")`。
- 预期结果：① 上层返回的 `native_session_id` 统一幂等冠以 `codex-thread:` 前缀，下行 RPC 剥离前缀还原真实 `threadId`；`OnResponseSync` 在 `stdout` 读线程收到 `thread.id` 当场原子绑定根路由，紧邻到达的同批审批精准归属根线程；② `list_external_sessions` 与 `preview_external_session` 仅通过单次一元 `thread/list` 与 `thread/read(includeTurns: true)` 返回完整分页摘要与回合条目（零流式事件重放、零启动会话泵），同工作区连续只读操作命中 `ShortTtlReadPool` 复用同一受管进程 PID，禁用 `Duration::ZERO` 时每次独立拉起并关闭；③ 新建/恢复/删除/命令切换、`cancel_read_warmer_now` 与 TTL 到期均准确驱逐并关闭旧只读连接；`HeadlessHost::shutdown()` Step 3 排空后活跃与只读受管进程及 I/O 线程全部归零；④ 删除操作在模式（a）直接成功且 `thread/archive` 调用计数为 `0`；模式（b）仅在 `-32601` 时降级 `thread/archive` 返回成功；模式（c）返回 `ContractErrorCategory::CapabilityUnsupported`；模式（d）直接传播真实错误且绝不错误降级调 `thread/archive`。

### ACP-033 原生回合、`TurnIdleWatchdog`、`turn/interrupt` 保活复用与宽限期强杀、四态审批及 `collabAgentToolCall`

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host/tests/codex_app_server_interop.rs` 中以缩时超时参数（`request_timeout = 300ms`、`turn_idle_timeout = 800ms`、`soft_cancel_grace_timeout = 250ms`）在真实 `HeadlessHost` + `SessionActor` + `CodexAppServerBackend` 中执行五组验证：① **回合提交超时、活跃重置、条目投影与噪声隔离**：先后验证（a）扣住 `turn/start` 确认响应超过 `request_timeout`；（b）正常运行期交错发送根 `threadId` 的 `agentMessage`（及 `delta`）、`reasoning`、`commandExecution`、`fileChange`、`mcpToolCall`/`dynamicToolCall`/`webSearch`/`plan` 增量直至 `turn/completed(status: "completed")`，且整体持续超过单次 `turn_idle_timeout`；（c）在仅持续注入未绑定外部 `threadId` 的噪声通知/终态期间静默跨越 `turn_idle_timeout`；② **`turn/interrupt` 非阻塞保活复用与宽限期超期强杀**：提交长回合后由本地调用 `cancel()`，记录 `cancel()` 返回耗时与 `SessionActor` 并发状态查询响应情况，随后分别跑两路分支：（a）Mock 桩收到 `turn/interrupt { threadId, turnId }` 后在 `80ms` 内返回 `turn/completed(status: "interrupted")`，记下进程 PID 并在同一会话继续发起第二轮提示词完成输出；（b）Mock 桩派生常驻孙进程写入 PID 文件并完全忽略 `turn/interrupt` 直至跨越 `soft_cancel_grace_timeout`；③ **双向四态审批、`response_committed`、`serverRequest/resolved` 与越权/未知方法隔离**：在回合执行中由 Mock 桩分别以 `int64` 与 `string` 两种 `ServerRequest.id` 发起 `item/commandExecution/requestApproval` 与 `item/fileChange/requestApproval`（含 `accept`、`acceptForSession`、`decline`、`cancel` 四态决策及审计表写核验），并行测试（a）未绑定来源 `threadId` 的越权审批请求；（b）连续两条合法待决审批中对端下发 `serverRequest/resolved { requestId, threadId }` 撤回第一条后继续等待并裁决第二条；（c）对端下发未实现的反向 `ServerRequest`（如 `"experimental/clientQuery"`）；④ **`approval_timeout` 三元组策略**：在 `approval_timeout = None` 下合法待决审批等待 `> 2 * turn_idle_timeout` 后提交裁决并再等 `450ms` 完成回合；在 `approval_timeout = Some(250ms)` 下挂起合法审批直至超时收口；⑤ **`collabAgentToolCall` 子智能体委派与发布栅栏**：令 Mock 桩在同批/连续帧发送 `collabAgentToolCall`（覆盖 `receiverThreadIds`、`agentsStates` 状态 `pendingInit`/`running`/`completed`/`interrupted`/`errored`/`shutdown`/`notFound`）并紧邻推送该子 `threadId` 的增量与反向审批请求，随后发送子线程终态并继续根线程输出直至根 `turn/completed`。
- 预期结果：① `turn/start` 无响应严格在 `request_timeout` 内超时失败；根与已发布子线程合法增量持续重置 `TurnIdleWatchdog`，跨总时长正常完结并精确投影 `AssistantMessage`、`ReasoningBlock`、`ToolCall`（敏感命令参数脱敏，不把 `collabAgentToolCall` 混入普通 `ToolCall`）；未绑定噪声绝不重置看门狗并在窗口到期时超时失败回收进程；② `cancel()` 在毫秒级非阻塞返回 `Ok(())` 且不阻塞 `SessionActor`；保活分支发出 `TurnFinished { stop_reason: "cancelled" }` 后进程组存活，第二轮提示词复用**同一 PID** 进程组顺利完成；强杀分支在宽限期届满后异步强杀整棵受管进程组（主进程与孙进程均彻底终止）并以 `HarnessStreamEvent::Failed` 收口（绝不发 `TurnFinished`）；③ 控制面精确呈现四态候选项并按原 `id`（`int64` 或 `string`）回传精确决策字符串及完成 `response_committed` 审计定案；未绑定越权审批立即直写 `{"id":<raw_id>,"result":{"decision":"cancel"}}`、不建卡且不挂起看门狗；`serverRequest/resolved` 精确撤回对应待决卡并同步刷新待决计数（仅全部归零后才恢复看门狗倒计时）；未实现 `ServerRequest` 精确回复 `-32601` 且维持会话存活；④ `approval_timeout = None` 审批期间挂起不误杀、归零后按完整 `turn_idle_timeout` 重起算；`Some(250ms)` 精准触发审批超时失败、未决卡收口取消且回收进程组；⑤ `collabAgentToolCall` 严格按发布栅栏先发 `SubagentDelegated` 再放行对应子 `threadId` 增量与审批（状态映射精确一致），子线程终态仅发一次幂等 `SubagentTurnFinished` 而绝不误结束根回合。

### ACP-034 原生附件安全透传（`image` Data URL、受控临时 `localImage` 清理与主动载荷/越权拦截）

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host/src/harness_adapter/blob_bridge.rs` 单测与 `crates/host/tests/codex_app_server_interop.rs` 集成测试中配置隔离 `blobs_dir`、`transcript.db`、`AttachmentAccessGuard` 与可控 `BlobPromptBudget`（另测试 `blobs_dir == None` / `attachment_guard == None` 与 `root_session_id == None` 对照分支），执行四组核验：① **归属强校验与越权拦截**：创建会话 A 与会话 B，在会话 A 中分别提交携带会话 B 已转正附件 `blob_B`、未转正临时 Blob、`tz-*`、`cm-*`、路径穿越 `../` 及不存在 Blob ID 的提示词，每次被拒后紧接在会话 A 发送普通文本提示词，检查 Mock 子进程收到的入站帧及日志内容；② **预算内小图 `image` Data URL 与合法 UTF-8 文本**：在会话 A 提交已转正且在预算内的 PNG/JPEG/GIF/WebP 小图（故意使用无扩展名或不同名存盘以验证魔数嗅探）与合法 UTF-8 文本附件，采集 Mock 桩收到的 `turn/start` `params.input`；③ **超预算大图受控临时 `localImage` 生成与双路径确定性清理**：提交超出内联预算（或使单帧逼近 `MAX_FRAME_BYTES`）的已转正合法光栅图（如大 PNG/JPEG），检查生成的临时文件所在目录（对比工作区目录）、文件名安全扩展名、只读文件属性及 `localImage { path }` 载荷，并分别测试（a）回合结束后正常 `HeadlessHost::shutdown()`；（b）会话中途异常关闭或句柄 `Drop`（含 Windows 上等待子进程树回收后清理只读临时文件），核查受控临时文件及临时目录残留情况；④ **主动载荷防伪装与超限文本拒绝**：提交伪造 `.png`/`.jpg` 扩展名的 SVG/HTML/XML 主动载荷、非 UTF-8 未知二进制附件以及超出预算的超大文本附件，观察错误类别、是否下发下行进程、日志脱敏及紧随其后的正常文本回合表现。
- 预期结果：① 缺失 `blobs_dir`/`attachment_guard` 时返回 `ContractErrorCategory::InternalUnavailable`；`root_session_id == None` 或越权 `blob_B`/未转正/`tz-*`/`cm-*`/路径穿越/不存在 Blob 在读盘与写入下行管道前即返回 `ContractErrorCategory::InvalidRequest`，Mock 桩未收到任何 `turn/start` 且活跃连接保持健康，紧随的普通文本回合成功完成；② 预算内光栅图按魔数 MIME 构造 `{"type":"image","url":"data:<mime>;base64,..."}`，合法 UTF-8 文本构造附加 `{"type":"text","text":"..."}`（不含本机绝对磁盘路径泄漏），单行 JSON 帧严格小于 `4 MiB`；③ 超预算大图仅在 `std::env::temp_dir()` 下会话独占受控临时目录生成带匹配魔数扩展名的只读副本并以 `{"type":"localImage","path":"<temp_path>"}` 下发，用户工作区零污染；无论正常停机还是异常中断/`Drop`，所有受控临时文件与目录均被 100% 确定性删除归零（Windows 无文件锁占用遗留）；④ SVG/HTML/XML 主动载荷绝不被伪装为 `image`/`localImage`，无法安全映射或超限附件在发往下行前明确返回 `InvalidRequest`/`CapabilityUnsupported` 且零静默丢弃、健康会话不中断、日志无附件正文或路径泄漏。

### ACP-035 双轨静态选路优先级、零静默回退、跨轨隔离、依赖门禁与真实本机 `codex app-server` L6 探针

- 用例级别：L1/L4/L5/L6（Windows/macOS/Linux）
- 操作步骤：在 `crates/host` 单元测试、`codex_app_server_interop.rs` 与全工作区检查中执行五组验证：① **静态双轨选路优先级矩阵**：通过无竞态 `HarnessRegistryConfig::from_lookup` 与可控多轨测试后端验证对 `"codex"` 的选路：（a）`DriverTrack::Auto` + 显式 `AURIGA_CODEX_APP_SERVER_CMD`（及 `AURIGA_CODEX_APP_SERVER_ARGS`）；（b）`DriverTrack::Auto` + 未显式注册 ACP 命令且隔离 `LoginEnvSnapshot` `PATH` 可见 `codex` 可执行文件；（c）显式设置 `AURIGA_CODEX_DRIVER=acp` 或 `DriverTrack::StandardAcp`（即使同时存在 `codex` 可执行文件或原生命令）；（d）仅显式注册 ACP 命令（如 `AURIGA_CODEX_ACP_CMD` 或 `HarnessRegistryConfig::register("codex", mock_acp)`）且无原生命令；（e）显式设置 `AURIGA_CODEX_DRIVER=native` / `app-server`；② **禁止运行期静默跨轨回退**：在 `DriverTrack::Auto` 建连前静态选定 `Native` 轨（同时挂载记录调用次数的 `StandardAcp` 备轨桩），分别使原生轨在握手、`thread/start`、`thread/list`、`turn/start` 返回协议错误或非零退出（并反向测试选定 `StandardAcp` 后报错），统计备轨建连与方法调用次数；③ **跨轨 `native_session_id` 前置拦截**：向 `StandardAcp` 轨传入 `codex-thread:<id>`、向 `Native` 轨传入 `acp:<id>` 调用 `resume_session` / `preview_external_session` / `delete_native_session`，核验拦截错误类别与后端调用次数；④ **7-Crate 依赖门禁、零修改基线与长期回归**：核对 `auriga-contract`、`auriga-platform`、`auriga-transcript`、`auriga-control-plane`、`auriga-remote-gateway`、`clients/` 与第三方 Cargo 依赖零变动，执行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test -p auriga-harness-driver --locked`、`cargo test -p auriga-host --test codex_acp_interop --locked`、`cargo test -p auriga-host --test codex_app_server_interop --locked` 及完整 `ACP-001`..`ACP-030` 回归；⑤ **真实本机 `codex app-server --stdio` L6 端到端探针**：按两项独立 `#[ignore]` 子探针（均要求缺失外部前提时强行执行必显式 `panic!` 阻断假阳性，严禁静默 `return`）分别核查本机环境（隔离临时 `--data-dir`、`--log-dir` 与工作区）：（a）**进程生命周期与无回放读删子探针**：核查真实 `codex` 可执行文件是否存在并支持 `app-server --stdio`，就绪时执行 `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored acp_035_real_codex_app_server_lifecycle_probe` 完成 `initialize` -> `initialized`、`thread/list`、`thread/start`、`thread/read(includeTurns: true)` 与 `thread/delete`（或 `-32601` 降级 `thread/archive`）；（b）**已登录真实模型回合子探针**：额外核查 `codex login status` / 有效认证凭据就绪后执行 `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored acp_035_real_codex_app_server_turn_probe`，提交无工具简短提示词要求回复 `OK`；任一子探针前提缺失时正式验收禁止执行该子探针并独立记为 `not-run`（记录缺失项），停机后核查 OS 进程表与脱敏日志。
- 预期结果：① 选路优先级严格符合规范：情况（a）（b）（e）静态选定 `Native`（`CodexAppServerBackend`），情况（c）（d）静态选定 `StandardAcp`（`AcpBackend`，保护既有 `codex_acp_interop.rs` 零退化）；② 选定轨道后运行期任何握手、RPC 或回合错误均原样向上返回，备轨调用次数严格为 `0`（零静默切轨）；③ 跨轨 `native_session_id` 在进入后端前 100% 拦截并返回 `ContractErrorCategory::CapabilityUnsupported`（后端调用次数为 `0`）；④ `workspace_dependency_rules --locked` 与全部单测/集成回归全绿，证实 7-Crate 单向依赖、`auriga-harness-driver` 零 `auriga-contract`、零新增第三方依赖及 `ACP-001`..`ACP-030` 零退化；⑤ 真实 L6 环境就绪执行的子探针中，驱动完整完成原生双阶段握手、同步分页预览/删除及（凭据就绪时）非空 `StreamDelta` 与唯一正常终态，停机后真实 `codex` 及子孙进程全部归零且日志零泄漏提示词或凭据；缺真实 `codex` 或凭据时强行触发探针显式 `panic!`，正式验收按子探针独立准确记为 `not-run`。
