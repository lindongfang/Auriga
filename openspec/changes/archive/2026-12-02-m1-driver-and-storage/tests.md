# Tests

## 共用执行条件与真实边界

- **隔离临时数据与日志目录**：所有平台进程、ACP 下行驱动与双轨 SQLite 存储测试均必须在各自独立创建的临时根目录（如测试专用随机临时目录及隔离的 `data_dir`、`log_dir`、`blobs_dir`、`backups/`）中执行，严禁读写用户真实应用数据目录、原生会话库或宿主生产配置。
- **受管进程树、I/O 线程与 SQLite 文件清理**：每条用例结束、失败或断言中止时，均须按序关闭标准输入管道、等待或强杀回收全部受管子进程及子孙进程、等待 `auriga-harness-driver` 专用 I/O 线程与存储单写线程退出并释放文件句柄与独占文件锁，最后清理临时目录与 SQLite 数据库文件（含 `-wal`、`-shm` 与 `.tmp-*` 临时文件）。
- **模拟子进程桩与真实边界**：M1-2 阶段使用仓库内确定性模拟 ACP stdio JSON-RPC 2.0 子进程桩（通过受控测试环境开关拉起测试二进制自身进入同步 stdio 模拟 Harness 模式）代替真实 Codex CLI 进行三平台自动化验证；真实 Codex CLI 的 L6 端到端联调与宿主异步闭环留待 M1-3 验收，不在本变更中虚构覆盖。
- **本地运行日志与供应链边界**：本地测试详细输出与运行证据保存于被 `.gitignore` 忽略的 `testing/runs/m1-driver-and-storage/` 目录（本文档仅以行内反引号文本提及），不写入用例正文；全仓依赖方向门禁与 `cargo deny check` 需同步验证新增依赖的合规性与跨平台白名单边界。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 自动剥离本机通道环境变量并按受管进程树登记 | PLAT-006 |
| specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 标准输入管道双向通信与写端关闭投递 EOF | PLAT-013 |
| specs/host-platform/spec.md | 受管子进程组无 Shell 拉起与确定性回收 | 确定性回收含子孙进程的受管进程树 | PLAT-007 |
| specs/acp-driver/spec.md | 受管 Harness 进程组拉起与确定性回收 | 正常关闭与异常挂起进程树回收 | ACP-001 |
| specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 最高共同协议版本协商与不兼容拒连 | ACP-002 |
| specs/acp-driver/spec.md | ACP 版本协商与有界换行 JSON-RPC 分帧 | 单行超上限报文拦截防 OOM | ACP-003 |
| specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 完整会话生命周期与反向权限审批透传 | ACP-004 |
| specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 未知或不支持能力的明确报错与超时收口 | ACP-005 |
| specs/acp-driver/spec.md | 原始扩展保真、大数不失真与诊断脱敏 | 未知扩展字段与大整数原样透传及错误脱敏 | ACP-006 |
| specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | TRNS-001 |
| specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 时间窗批量合并及 Append 与 Replace 语义保持 | TRNS-002 |
| specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 队列满与写入失败时零阻塞标记写入缺口 | TRNS-003 |
| specs/session-transcript/spec.md | 会话级活跃脏表隔离与崩溃恢复水位读取 | 脏表精准隔离崩溃会话与损坏库保守降级 | TRNS-004 |
| specs/session-transcript/spec.md | 大载荷原子存储、路径安全校验与硬删除空间回收 | 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收 | TRNS-005 |
| specs/control-store/spec.md | 控制面存储运行期独占打开与单写线程序列化 | 运行期独占锁定拒绝并发写入及有序停机释放 | CSTR-001 |
| specs/control-store/spec.md | 只前进版本化迁移与高版本降级保护 | 迁移前在线备份成功升级与失败原子回滚 | CSTR-002 |
| specs/control-store/spec.md | 只前进版本化迁移与高版本降级保护 | 高版本控制面数据库零触碰拒启 | CSTR-003 |
| specs/control-store/spec.md | 工作区与会话记录类型化端口及双轨存储装配 | 内存替身与真实 SQLite 实现语义一致及恢复降级适配 | CSTR-004 |

## Cases

### PLAT-006 自动剥离本机通道环境变量并按受管进程树登记

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在测试进程环境中预设 `AURIGA_LOCAL_IPC_ENDPOINT`、`AURIGA_LOCAL_IPC_TOKEN` 与 `AURIGA_OWNER_CHANNEL` 等本机通道线索变量，构造包含 Shell 元字符参数（如 `"; echo injected"` 与 `"%PATH%"`）的 `ManagedProcessSpec` 并通过 `ManagedProcessRegistry` 拉起跨平台测试子进程（子进程向临时文件回写其接收到的完整参数列表与环境变量键名后等待通知或短暂停留），在子进程存活期间调用 `registry.is_pid_managed(child_pid)` 与对无关父/兄弟 PID 的查询，待子进程结束后清理临时文件。
- 预期结果：子进程按字面量原样收到全部参数（未经 Shell 解释展开）；子进程继承的环境变量中完全不存在任何本机通道线索变量；子进程存活期间 `registry.is_pid_managed(child_pid)` 返回 `true`，而父进程及非受管进程 PID 返回 `false`。

### PLAT-007 确定性回收含子孙进程的受管进程树

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：通过 `ManagedProcessSpec` 与 `ManagedProcessRegistry` 拉起测试受管子进程，由该子进程继续派生至少一层常驻孙进程并将子进程 PID 与孙进程 PID 写入隔离临时文件；确认 `is_pid_managed` 对子进程与孙进程均返回 `true` 后，调用 `ManagedProcessGroup::terminate_and_wait(Duration::from_secs(2))` 执行确定性回收，回收返回后核查操作系统进程表中子进程与孙进程是否仍存活以及 `is_pid_managed` 状态，最后清理临时文件。
- 预期结果：`terminate_and_wait` 在宽限窗口内完成返回；子进程与全部派生的孙进程均已被操作系统彻底终止并完成等待（Windows Job Object 与 Unix `-pgid` 均无残留孤儿进程），且 `is_pid_managed` 对原主进程及孙进程 PID 均返回 `false`。

### PLAT-013 标准输入管道双向通信与写端关闭投递 EOF

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/platform` 集成测试中配置 `ManagedProcessSpec`（`stdin: ProcessStdio::Piped`、`stdout: ProcessStdio::Piped`、`stderr: ProcessStdio::Piped`），通过 `ManagedProcessRegistry::spawn_captured` 拉起读取标准输入至 EOF 并将每行回显至标准输出的受管测试子进程；分别验证：① 获取 `SpawnedManagedProcess.stdin`（`Some(File)`），写入多条请求行并 `flush()` 后从 `stdout` 读取响应；② 在子进程阻塞读取下一行期间 `drop(stdin)` 显式关闭父侧写端；③ 在 Windows 上核查父侧写端句柄不可继承（仅读端纳入 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 白名单）、在 Unix 上核查父侧写端带有 `FD_CLOEXEC`（若子进程继续派生孙进程，父侧关闭写端不会因孙进程继承写端而阻塞 EOF）。测试结束后等待子进程退出并清理进程组与临时资源。
- 预期结果：子进程完整收到全部请求行并按序通过 `stdout` 管道返回响应；父侧关闭 `stdin` 写端后，子进程标准输入在毫秒级立即收到 EOF（读返回 `0` 字节）并正常退出（退出码 `0`），不挂起等待超时；三平台均无句柄或文件描述符泄漏。

### ACP-001 受管 Harness 进程组拉起与确定性回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-protocol` 集成测试中执行两组受管进程生命周期校验（先预设 `AURIGA_LOCAL_IPC_TOKEN` 等本机通道变量并确认测试子进程内已剥离）：① **优雅关闭路径**：从临时测试线程（验证经由内部常驻监督线程 `auriga-proc-spawner` 拉起，在 Linux 上不会因调用方异步/临时工作线程退出而触发 `PR_SET_PDEATHSIG` 误杀）建立指向 `v2_full` 模拟 ACP 子进程的 `AcpConnection`，确认调用方临时线程退出后子进程仍存活且可正常完成一次协议交互，随后调用 `AcpConnection::shutdown(grace_timeout)`；② **挂起强杀路径**：拉起 `hang_with_grandchild` 模拟 ACP 子进程（该子进程派生至少一个常驻孙进程并将两者 PID 写入隔离临时文件，随后忽略 `stdin` EOF 与退出信号挂起），调用 `AcpConnection::shutdown(Duration::from_millis(200))` 并在结束后核查操作系统进程表与 `ManagedProcessRegistry`，最后清理临时文件。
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
- 操作步骤：执行两项核验：① 拉起 `v2_full` 模拟桩发送与回显同时携带未知嵌套扩展属性（如 `"x_vendor_meta": {"nested": true}`）以及超出 IEEE 754 `2^53 - 1` 精度的大整数字面量（如 `900719925474099312345`）的 ACP 请求/更新/权限载荷；随后向模拟桩注入包含敏感正文（如 `"PROMPT_SECRET_DO_NOT_LEAK"`、凭据 token）的提示词并诱导其向 `stderr` 输出超长含控制字符错误日志及返回协议错误，检查返回 `AcpDriverError` 的 `Display`/`Debug` 字符串与脱敏摘要；② 执行 `cargo test -p auriga-node --test workspace_dependency_rules` 与 `cargo deny check`。
- 预期结果：返回载荷原样保留所有未知扩展键值与 `900719925474099312345` 原始大整数词法（未失真舍入为 `900719925474099300000`）；`AcpDriverError` 的 `Display`、`Debug` 与 `stderr` 摘要长度严格有界、无控制字符注入且绝不包含提示词正文、工具参数或环境变量凭据；`workspace_dependency_rules` 与 `cargo deny check` 全部通过，证实 `auriga-harness-protocol` 传递闭包零 `auriga-protocol`（完整 7-Crate 依赖图生效）且新增依赖全量合规。

### TRNS-001 增量回收模式建库与高版本库防降级保护

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录下：① 首次以 `TranscriptStore::open` 初始化全新的 `transcript.db`，执行只读 SQLite PRAGMA 检查（`auto_vacuum`、`journal_mode`、`synchronous`、`foreign_keys`、`user_version`）并核查 `transcript_sessions`、`transcript_events`、`active_dirty_sessions` 与 `blobs` 建表及索引是否存在，写入包含上游签发 `TimelineGeneration` 与 `event_seq` 的测试记录并确认未自行生成代际或序号；② 另备一个已写入历史行且将 `PRAGMA user_version` 设为高于当前版本（如 `99`）的 `transcript.db` 文件，记录打开前的字节级 SHA-256 摘要，随后尝试调用 `TranscriptStore::open` 并再次计算文件 SHA-256 及读取原有历史行，最后关闭实例并清理临时目录。
- 预期结果：新建库 `PRAGMA auto_vacuum` 为 `2`（`INCREMENTAL`）、`PRAGMA journal_mode` 为 `wal`、`PRAGMA user_version` 为 `1` 且全部核心表与索引创建完整；高版本库打开立即返回 `TranscriptError::IncompatibleNewerSchema`，原库文件字节级 SHA-256 与所有历史数据行保持完全不变（零抹除、零重建、无多余写回）。

### TRNS-002 时间窗批量合并及 Append 与 Replace 语义保持

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（设置明确时间窗如 `flush_window = 50 ms`、`max_batch_size = 64`）：① 在单个刷新窗口内向同一 `(root_session_id, generation_1, anchor_seq = 10)` 连续投递 3 条 `DeltaMergeMode::Append` 增量（`"Hello "`, `"Auriga"`, `"!"`），待首轮落盘后跨批次再向同一锚点 `10` 投递 `Append(" More")`；② 向同一 `(root_session_id, generation_1, anchor_seq = 11)` 先投递 `Replace("draft")`，再在同窗口内投递 `Append(" v2")`，待落盘后跨批次再向锚点 `11` 投递 `Append(" final")`（验证粘滞保持 `Replace` 且不覆盖丢失 `"draft v2"`）；③ 向同会话另一代际 `generation_2` 的相同 `anchor_seq = 10` 写入事件；④ 向 `generation_1` 至少写入 4 个不同 `turn_index`（如 `turn_index = 1..=4`）的事件并排空后，以 `limit = 2` 分别调用只读 `query_turns_page`（`ForwardFromFirst` 正序翻页与 `BackwardFromLatest` 倒序翻页）验证多页顺序与游标不重不漏，同时确认运行期零拉起外部子进程。
- 预期结果：锚点 `10` 在首轮与跨批追加后仅保留单条记录且正文完整为 `"Hello Auriga! More"`；锚点 `11` 在窗口内合并为 `"draft v2"`、跨批追加后完整为 `"draft v2 final"`，且 `merge_mode` 始终粘滞保持 `Replace`；`generation_2` 与 `generation_1` 按复合主键严格隔离互不覆盖；`query_turns_page`（`limit = 2`）按 `ForwardFromFirst` 返回 `[1,2] -> [3,4]`、按 `BackwardFromLatest` 返回 `[3,4] -> [1,2]` 精确分页且全程零拉起外部进程。

### TRNS-003 队列满与写入失败时零阻塞标记写入缺口

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录配置小容量有界队列的 `TranscriptStore`（例如 `queue_capacity = 2`）执行两条独立验证路径并同步检查正常对照会话：① **队列饱和路径**：在写线程持锁/批处理模拟阻塞窗口内以突发循环快速提交超过队列容量的实时增量事件（如 `64` 条），统计每次上游提交调用耗时与返回的 `WriteAcceptance` 状态；② **后台落盘写失败路径**：使用全新干净会话通过受控测试写事务故障注入开关（如 `fail_next_write`）触发后台 SQLite 落盘失败，上游正常投递增量事件并记录耗时与后续 `recovery_snapshot` 结果（并检查同一代际下后续写入不会将 `has_write_gap` 清零，以及 `shutdown()` 重启后缺口标志仍持久保留），最后清理临时目录。
- 预期结果：① 队列饱和路径中超额投递均在微秒至亚毫秒级非阻塞立即返回 `Ok(WriteAcceptance::DroppedWithWriteGap)`；② 后台落盘写失败路径中上游投递零阻塞不卡死调用线程、不 panic，且写失败发生后对应会话的 `recovery_snapshot` 精确标记 `has_write_gap == true`（同一代际后续写入及正常停机重启后绝不被覆写回 `false`），而未受影响的正常对照会话仍保持 `has_write_gap = false`。

### TRNS-004 脏表精准隔离崩溃会话与损坏库保守降级

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录打开 `TranscriptStore`：① 在独立测试子进程中激活会话 A 与冷会话 B，写入事件后仅对会话 B 调用 `flush_session_clean("B")` 完成落盘与清脏表，保持会话 A 在 `active_dirty_sessions` 中处于未排空活跃态，随后该测试子进程在不调用 `shutdown()` 与 `flush_session_clean("A")` 的情况下直接异常退出（`_exit` / 终止进程）；在主测试进程重新打开同一 `transcript.db`，分别调用 `recovery_snapshot("A")` 与 `recovery_snapshot("B")`；② 另取隔离副本截断或覆写 `transcript.db` 文件头为随机垃圾字节（以及测试库文件完全缺失场景），调用恢复读取接口并观测耗时与返回值，完成后清理临时文件。
- 预期结果：重启后仅会话 A 的恢复状态为 `DirtyUnclosed`（以触发控制面换代），而冷会话 B 仍精确保持 `Clean` 与原 `TimelineGeneration` 及最后已落盘 `last_event_seq`；面对损坏或缺失的 `transcript.db`，恢复查询无阻塞且不向上抛 panic，保守降级返回不可用/报错由适配层映射为强制换代。

### TRNS-005 合法大载荷原子写入、区间读取、路径防穿越与硬删除回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`：① 传入合法 `blob_id`（满足 `16..=64` 位 `[a-z0-9-]`）与有效二进制载荷调用 `put_blob`（分别创建关联会话 X 的持久 `Blob`、已过期 `ephemeral` 临时 `Blob` 与未过期 `ephemeral` 临时 `Blob`，并在 `blobs/` 预设一个修改时间早于宽限阈值的孤儿 `.tmp-orphan` 文件），同时向会话 X 写入足以跨越多个 SQLite 数据库页（如至少 `64 KiB` 负载）的时间线事件（同时向保留会话 Y 写入独立事件），随后使用 `read_blob_range` 读取指定字节偏移与长度切片并核对 `sha256_hex`；② 分别传入 `../escape`、`a/b`、`a\b`、`C:\evil`、含 `\0` 空字节及超长/过短的非法 `blob_id` 调用写入与读取接口；③ 调用 `purge_expired_ephemeral_blobs(now_ms)`；④ 调用 `delete_session_hard("X")` 彻底删除会话 X，检查删除前后 SQLite `PRAGMA freelist_count`、数据库表记录、磁盘 `blobs/` 文件以及保留会话 Y 数据完整性，最后清理临时目录。
- 预期结果：合法 `Blob` 写入 `sha256_hex` 精确匹配、经 `sync_all` + 原子重命名落盘且 `read_blob_range` 返回字节与偏移切片完全一致；全部非法 `blob_id` 均立即返回校验错误且目录外未产生任何文件操作；`purge_expired_ephemeral_blobs` 精准删除已过期临时文件与表行并清理孤儿 `.tmp-*`（保留未过期项）；`delete_session_hard("X")` 单事务清空会话 X 在 `transcript_events`、`transcript_sessions`、`active_dirty_sessions` 与 `blobs` 中的所有行并删除对应磁盘文件，且通过 `PRAGMA incremental_vacuum` 实测回收多页释放的空闲页（释放阶段存在非零空闲页，真空回收后 `freelist_count` 降至 `0` 或显著下降，保留会话 Y 完整不受影响）。

### CSTR-001 运行期独占锁定拒绝并发写入及有序停机释放

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `SqliteControlStore`，提交若干工作区与会话创建记录并确认落盘；在 `SqliteControlStore` 保持运行打开期间，在独立连接（及独立子进程打开同一 `control.db`）上尝试执行写事务（如 `INSERT INTO workspaces ...`）并校验 `PRAGMA locking_mode`；随后调用 `SqliteControlStore::shutdown()` 执行有序停机（排空在途队列请求并 `join()` 专用 `auriga-control-writer` 写线程），停机返回后由新的 `SqliteControlStore` 实例重新打开同一 `control.db` 并查询先前写入的工作区与会话记录，结束后停机并清理临时目录。
- 预期结果：运行期间外部独立连接向同一 `control.db` 发起的任何写入尝试均被 SQLite `EXCLUSIVE` 独占锁立即拒绝报错（返回锁冲突错误 `SQLITE_BUSY` / 不可写），不影响既有数据；调用 `shutdown()` 后所有已受理请求完整落盘、写线程彻底退出并释放文件锁；新实例可立即重新独占打开且先前提交的全部数据完整持久可读。

### CSTR-002 迁移前在线备份成功升级与失败原子回滚

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录准备初始 `user_version = 1` 且已存有真实工作区与会话记录的 `control.db`：① 通过受控迁移注册表（`open_with_migrations`）注入合法增量迁移步骤（`v1 -> v2`，新增兼容列/测试表并更新结构版本至 `2`），执行打开并重复验证多轮迁移时的备份轮转上限（保留最近有界份数如 `5` 份）；检查同目录 `backups/` 下生成的在线备份文件是否可被独立 SQLite 只读打开且包含迁移前完整数据，并核验主库 `user_version == 2` 与原业务行完整；② 另取 `v1` 库注入含多条语句的失败迁移步骤（第 1 条实际建表 `CREATE TABLE test_v2_partial(id INTEGER)` 产生结构副作用，第 2 条触发约束错误或非法 SQL 失败），调用 `open_with_migrations` 并检查返回错误、主库精确内容与 `user_version`、`test_v2_partial` 是否被回滚清除以及备份文件留存，完成后清理临时目录。
- 预期结果：常规升级先通过 `rusqlite::backup::Backup` 生成独立完整可打开的在线备份副本（超限旧备份按时间有序轮转清理，总数不超上限），并在单个 `BEGIN IMMEDIATE` 事务内原子推进版本号至 `2`、保留全部既有数据；失败迁移触发全事务回滚，主库 `user_version` 仍为 `1`、`test_v2_partial` 表不存在且无任何半成品结构残缺，迁移前在线备份文件完整保留且明确返回 `ControlStoreInitError::MigrationFailed` 拒绝启动。

### CSTR-003 高版本控制面数据库零触碰拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录创建一个非空有效的 SQLite `control.db`（包含表数据），以独立连接将 `PRAGMA user_version` 置为高于当前程序支持版本的值（如 `99`）并关闭写连接（确保非 WAL 零辅助文件基准状态）；计算打开前该文件及目录快照的完整字节 SHA-256 哈希，随后调用 `SqliteControlStore::open` 尝试打开该文件，记录返回错误后再次计算原 `control.db` 文件的字节 SHA-256 哈希并列举所在目录文件，最后清理临时目录。
- 预期结果：`SqliteControlStore::open` 立即拒绝打开并返回 `ControlStoreInitError::IncompatibleNewerSchema`；拒启前后 `control.db` 的内容字节级 SHA-256 哈希完全一致（零字节改写、未切换为 WAL 或修改文件头页），且目录内未残留任何新创建的 `-wal`、`-shm` 或备份文件。

### CSTR-004 内存替身与真实 SQLite 实现语义一致及恢复降级适配

- 用例级别：L3/L4/L5
- 操作步骤：在隔离临时目录执行两项对照与适配验证：① 使用完全相同的一组领域调用序列同时驱动 `InMemoryControlStore` 与 `SqliteControlStore`（覆盖 `readiness()`、`register_workspace` 同一规范化物理路径幂等重注册、同 `workspace_id` 不同路径冲突校验以及传入空 `workspace_id` 或空 `canonical_path` 触发 `InvalidInput`、`get_workspace`、`list_workspaces`、`create_session`（含引用不存在工作区时的外键/引用校验失败）、`get_session`、`list_sessions(false/true)` 含归档过滤、`update_session_title` 更新及对不存在会话更新返回 `NotFound`），逐项比对返回值与 `ControlStoreError` 映射结果；② 构建 `HostSnapshotRecoveryAdapter` 分别绑定：正常排空干净的 `TranscriptStore`、存在 `has_write_gap` 或残留在 `active_dirty_sessions` 的 `TranscriptStore`、以及文件损坏/不可读/底层故障的快照库，调用 `SnapshotRecoverySource::recovery_state`，完成后停机并清理临时目录。
- 预期结果：`InMemoryControlStore` 与 `SqliteControlStore` 在所有正向持久结果、幂等行为、冲突拒绝与 `NotFound`/`InvalidInput`/`AlreadyExists` 错误类型上语义完全一致；`HostSnapshotRecoveryAdapter` 对健康库精确映射对应 `SnapshotWatermark` 与 `SessionDirtyState`，而在 `transcript.db` 损坏或读取故障时无阻塞、不 panic，保守降级返回 `SnapshotRecoveryState::unavailable()`（`watermark: None` 与 `SessionDirtyState::DirtyUnclosed`）。
