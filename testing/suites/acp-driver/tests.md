# acp-driver 长期验收套件

- 对应长期规格：openspec/specs/acp-driver/spec.md
- Stable IDs: ACP-001, ACP-002, ACP-003, ACP-004, ACP-005, ACP-006
- Source definitions: openspec/changes/archive/2026-12-02-m1-driver-and-storage/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/acp-driver/spec.md | 受管 Harness 进程组拉起与确定性回收 | 正常关闭与异常挂起进程树回收 | ACP-001 |
| openspec/specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 最高共同协议版本协商与不兼容拒连 | ACP-002 |
| openspec/specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 单行超上限报文拦截防 OOM | ACP-003 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 完整会话生命周期与反向权限审批透传 | ACP-004 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 未知或不支持能力的明确报错与超时收口 | ACP-005 |
| openspec/specs/acp-driver/spec.md | 原始扩展保真、大数不失真与诊断脱敏 | 未知扩展字段与大整数原样透传及错误脱敏 | ACP-006 |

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
