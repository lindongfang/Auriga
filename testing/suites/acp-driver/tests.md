# acp-driver 长期验收套件

- 对应长期规格：openspec/specs/acp-driver/spec.md
- Stable IDs: ACP-001, ACP-002, ACP-003, ACP-004, ACP-005, ACP-006, ACP-007, ACP-008, ACP-009, ACP-010
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/acp-driver/spec.md | 受管 Harness 进程组拉起与确定性回收 | 正常关闭与异常挂起进程树回收 | ACP-001 |
| openspec/specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 最高共同协议版本协商与不兼容拒连 | ACP-002、ACP-007、ACP-009 |
| openspec/specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 单行超上限报文拦截防 OOM | ACP-003、ACP-007 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 完整会话生命周期与反向权限审批透传 | ACP-004、ACP-007、ACP-009 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 未知或不支持能力的明确报错与超时收口 | ACP-005、ACP-008 |
| openspec/specs/acp-driver/spec.md | 原始扩展保真、大数不失真与诊断脱敏 | 未知扩展字段与大整数原样透传及错误脱敏 | ACP-006 |
| openspec/specs/acp-driver/spec.md | 外部标准 ACP 服务端无版本绑定兼容边界 | Pi 外部标准 ACP 接入与非 ACP 拒绝回收 | ACP-008、ACP-009 |
| openspec/specs/acp-driver/spec.md | 标准 ACP 原生会话列举与原生删除方法 | 标准 `session/list`、`session/delete` 扩展保真与 `-32601` 能力不支持透传 | ACP-010 |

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

### ACP-010 标准 `session/list`、`session/delete` 扩展保真与 `-32601` 能力不支持透传

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-driver` 测试（`cargo test -p auriga-harness-driver --locked`）中拉起跨进程模拟 ACP stdio 子进程桩验证新方法与错误边界：① **标准 `session/list` 与扩展保真**：发送带 `cwd` 与分页 `cursor` 的 `AcpConnection::session_list`，令模拟桩返回多条 `AcpListedSession`（含 `sessionId`、`cwd`、`title`、`updatedAt`）与 `nextCursor`，并在载荷中附带未知嵌套扩展字段（如 `"x_vendor_list": {"tag": 7}`）与超 IEEE 754 `2^53 - 1` 精度的大整数字面量（`900719925474099312345`）；② **标准 `session/delete`**：发送 `AcpConnection::session_delete`（含扩展字段），测试返回 `deleted: Some(true)` 与无 `deleted` 字段的合法响应；③ **`-32601` 能力不支持透传与超时收口**：切换至返回 JSON-RPC `-32601`（Method not found）的模拟桩以及挂起超时的模拟桩，分别调用 `session_list` 与 `session_delete`；④ 每段调用完成后均确定性执行 `conn.shutdown()` 并核验 OS 进程表与 `crates/harness-driver/Cargo.toml` 依赖约束，清理临时文件。
- 预期结果：① `session_list` 与 `session_delete` 成功响应无损保留所有标准字段、未知扩展键值与 `900719925474099312345` 原始大整数词法；② 对端返回 `-32601` 时均精确返回 `AcpDriverError::CapabilityUnsupported`（绝不静默返回空列表或成功），超时场景及时返回超时错误并清理待决槽位；③ `conn.shutdown()` 后模拟子进程及关联 I/O 线程全部回收归零；④ `auriga-harness-driver` 保持零 `auriga-contract` 依赖与零新增第三方依赖。