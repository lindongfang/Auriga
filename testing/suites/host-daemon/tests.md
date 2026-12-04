# host-daemon 长期验收套件

- 对应长期规格：openspec/specs/host-daemon/spec.md
- Stable IDs: DAEM-001, DAEM-002, DAEM-003, DAEM-004, DAEM-005, DAEM-006, DAEM-007, DAEM-008, DAEM-009, DAEM-010, DAEM-011, DAEM-013, DAEM-014, DAEM-015, DAEM-016
- Source definitions: openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-03-codex-acp-interop/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-04-m3-desktop-shell-and-foundation/tests.md, openspec/changes/archive/2026-12-04-m4-keyvault-trust-and-pairing/tests.md

## 共用执行条件与真实边界

- **隔离临时数据目录、日志目录与独立通道端点**：所有无头守护进程与端到端测试均必须在各自独立创建的随机临时目录（`--data-dir`、`--log-dir`、独立临时工作区及基于该隔离目录派生的独立 `LocalOwnerEndpoint`）中执行，严禁读写用户真实本地应用数据目录、生产配置、真实 `control.db` / `transcript.db` 或原生 `~/.codex` 会话历史。
- **受管进程树与测试进程清理**：每条用例结束、超时或断言失败中止时，均须按序关闭测试客户端连接与 `stdin` 写端、触发停机或整树强杀回收全部受管 Harness 主进程及子孙进程、等待 `HeadlessHost` / `auri` 子进程与 SQLite 专用写线程彻底退出释放 `host.lock`（通过进程句柄等待与 PID 存活核验确认归零），并删除所有临时目录与短路径 Unix Domain Socket 残留。
- **确定性模拟 ACP 子进程桩与真实 Codex L6 边界**：三平台（Windows / macOS / Linux）自动化闭环通过仓库内确定性跨进程模拟 ACP stdio JSON-RPC 2.0 二进制桩验证真实 OS 进程、管道、进程组与存储交互；真实 Codex ACP 端到端链路独立保留为 `DAEM-007`（L6，`#[ignore]`），测试函数体缺少前置条件时必须显式 `panic!`（严禁静默 `return` 报 `ok` 假阳性），验收执行前先核查环境变量 `AURIGA_CODEX_ACP_CMD` 与本地认证凭据，缺失时**不触发执行**并如实记为 `not-run`，绝不以模拟替身冒充通过或降级转为 `LX`。
- **Release 串行基准与本地运行日志边界**：`DAEM-006` 性能与资源质量基线为独立 `#[ignore]` Release 串行基准测试，仅在 `cargo build --release -p auriga-host --locked` 后以 `--release -- --ignored daem_006_ --test-threads=1 --nocapture`（对应 `PV7`）执行，不混入 Debug 并行测试集；详细测试输出与性能采样原始数据保存于被 `.gitignore` 忽略的 `testing/runs/m1-headless-session-loop/` 目录（本文档仅以行内反引号路径提及，严禁写入 Markdown 超链接或用例执行结果）。

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/host-daemon/spec.md | 无头守护启动、选主锁与确定性五步停机 | 守护启停选主互斥与停机后受管进程组归零 | DAEM-001 |
| openspec/specs/host-daemon/spec.md | 无头守护启动、选主锁与确定性五步停机 | 冷启动优先绑定监听并异步预热登录环境 | DAEM-013 |
| openspec/specs/host-daemon/spec.md | `auri` 管理与应急命令行及环境诊断 | 通过 `auri` 启停查询无头宿主并输出脱敏诊断 | DAEM-002 |
| openspec/specs/host-daemon/spec.md | 结构化轮转脱敏日志与全链路敏感信息零泄漏 | 轮转日志与诊断输出的敏感样本零泄漏断言 | DAEM-003 |
| openspec/specs/host-daemon/spec.md | 进程内单会话闭环、强杀脏恢复与 Milestone 1 基线达成 | 进程内单会话闭环、强杀脏恢复与真实基线实测 | DAEM-004、DAEM-005、DAEM-006 |
| openspec/specs/host-daemon/spec.md | 进程内单会话闭环、强杀脏恢复与 Milestone 1 基线达成 | 真实 Codex ACP 可配置适配器 L6 验证 | DAEM-007、ACP-020 |
| openspec/specs/host-daemon/spec.md | 宿主多端协同、持久化跨重启幂等与严格审批端到端闭环 | 宿主装配下的多客户端协同、跨重启持久幂等与严格审批闭环 | DAEM-008、DAEM-009 |
| openspec/specs/host-daemon/spec.md | `auri backup` 一致性备份校验与终端强交互隔离恢复 | 在线/离线一致性备份创建、完整性校验、非交互拒恢复及同机与跨机恢复语义 | DAEM-010、DAEM-011 |
| openspec/specs/host-daemon/spec.md | 本机 Owner 通道桌面程序核验准入与备选通道保留 | 本机通道按桌面路径核验区分 `LocalOwner` 与 `LocalAdmin` 并拒绝受管进程 | DAEM-014 |
| openspec/specs/host-daemon/spec.md | `auri device` 管理与应急命令行及交互式指纹确认 | 在线与离线执行 `auri device` 管理命令及交互式审批确认 | DAEM-015 |
| openspec/specs/host-daemon/spec.md | 密钥保管诊断状态、账本篡改告警与真实密钥备份恢复衔接 | `auri doctor` 密钥保护诊断与真实密钥驱动的同机及跨机备份恢复 | DAEM-016 |

## Cases

### DAEM-001 无头守护选主互斥与确定性五步停机后受管进程组归零

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 下开展互斥与停机回归：① 启动首宿主 A 守护进程并确认 `host.lock` 与本机通道就绪，在 A 存活期间对同一 `--data-dir` 启动第二个宿主 B（同时由独立线程尝试直接打开同一 `control.db` 写入）；② 在宿主 A 上保持一条活跃订阅并拉起模拟 ACP 子进程验证两轮停机（可优雅退出子进程与派生常驻孙进程且忽略 `stdin` EOF 挂起的子进程），分别发送 `auri stop` 与 `HostShutdown` 停机信号，停机后核查进程表（宿主、主子进程及孙进程 PID）、`active_dirty_sessions`、`host.lock` 与新宿主 C 重启抢锁，最后清理临时目录。
- 预期结果：第二个宿主 B 与并发写 `control.db` 均立即因锁争用失败退出；宿主 A 严格按五步完成停机：停止受理新连接、活跃连接收到 `ServerFrame::Goodbye { reason: DisconnectReason::HostShutdown }` 后关闭、`SessionActor` 收敛且受管主子进程与孙进程 PID 在 OS 进程表全部退出归零、双轨写线程排空并清空脏表、释放 `host.lock` 且宿主 C 正常重启抢锁。

### DAEM-002 `auri` 管理命令闭环、`LocalAdmin` 通道权限边界与非管理入口拒斥

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中执行完整 `auri` CLI 集成测试：① **离线状态核查**：在未启动守护时执行 `auri status --data-dir <dir>` 与 `auri doctor --data-dir <dir> --log-dir <dir> --harness <existing_bin> --harness auri-missing-bin --json`；② **后台启停与在线诊断**：执行 `auri daemon start --data-dir <dir> --log-dir <dir>`（内部通过 `spawn_detached_daemon` 后台分离启动并探测就绪返回 `0`），随后依次执行 `auri status --data-dir <dir> --json`、`auri daemon status --data-dir <dir> --json`、`auri doctor --data-dir <dir> --log-dir <dir> --harness <existing_bin> --harness auri-missing-bin --json` 与 `auri stop --data-dir <dir>`；③ **本机通道权限边界与 CLI 负向校验**：重启测试宿主后，用测试客户端连接本机 Owner 通道（分别以 `ClientKind::LocalAdminCli` 及故意自报伪装 `ClientKind::LocalWorkbench` 握手），核验 `Welcome.grantedScope` 并向其发送 `SessionCreate`、`SessionPrompt`、`Subscribe(WatchTopic::SessionsSummary)` 与 `Subscribe(CursorStream)`；同时执行 `auri --help` 并依次调用 `auri session`、`auri prompt`、`auri approve` 等伪造会话交互子命令（以及检查 `device`/`remote`/`backup` 占位提示），最后清理进程与临时目录。
- 预期结果：① 离线 `auri status` 返回非零退出码并清晰提示守护未运行；离线/在线 `auri doctor --json` 均返回合法 JSON（退出码 `0`）且严格符合冻结 Schema（包含 `os`、`arch`、`dataDirOk`、`dataDir`、`logDir`、`lockActive`、`localEndpoint`、`pathEntriesCount`、`keyringAvailable` 与 `harnessProbes` 存在/缺失状态，不含任何环境变量值或密钥正文）；② `auri daemon start` 在就绪后退出码为 `0` 且父测试调用不阻塞，在线 `status` 返回有效 `HostStatusSnapshot` JSON，`auri stop` 优雅停止宿主、退出码为 `0` 且 `host.lock` 已释放；③ 本机 Owner 通道即使自报 `ClientKind::LocalWorkbench` 仍严格仅获授 `AccessScope::LocalAdmin`（或在交叉校验下被拒），且发起的任意 `SessionCreate`/`SessionPrompt` 均返回 `CommandOutcome::Err { category: Unauthorized, .. }`，发起的 `Subscribe(SessionsSummary)`/`Subscribe(CursorStream)` 均返回 `ServerFrame::SubscriptionRejected { subscription_id, category: Unauthorized, .. }`；`auri --help` 严禁列出会话/提示词/审批命令，伪造会话子命令一律以退出码 `2` 被拒绝。

### DAEM-003 结构化日志按大小轮转与预设敏感样本全链路零泄漏

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 下配置小单文件轮转阈值（如 `1024 B`，最大保留份数如 `5` 份，禁用 ANSI 输出）启动无头宿主，注入以下三类预设高辨识度敏感样本：① 环境变量样本 `AURIGA_TEST_SECRET_KEY=AURIGA_SECRET_ENV_VAL_998877` 与本机通道线索变量 `AURIGA_LOCAL_IPC_TOKEN=AURIGA_IPC_SECRET_001122`；② 会话提示词秘文样本 `"AURIGA_PROMPT_SECRET_DO_NOT_LEAK_445566"`；③ 模拟 Harness 错误/工具参数秘文样本 `"AURIGA_TOOL_SECRET_112233"`。依次执行会话创建、提示词流式输出、诱导 Harness 返回含敏感文本的错误（使控制面返回公开错误）、触发一次 `Unauthorized` 错误、校验 `Redacted<T>` 的 `Debug`/`Display` 实现并运行 `auri doctor --json`；收集 `log_dir` 下所有 `auriga.log` 与 `auriga.log.*` 轮转文件、宿主 `stderr` 全部捕获输出、`auri doctor` 输出及公开 `CommandOutcome::Err` 消息进行全量检索，结束后停机并清理临时文件。
- 预期结果：`log_dir` 下成功生成当前日志 `auriga.log` 与至少 1 个轮转归档文件（`auriga.log.1`..），单文件大小与保留文件数量受轮转策略约束，且 `stderr` 同步包含无 ANSI 转义符的脱敏结构化日志；在全部日志文件、轮转归档、`stderr` 输出、`auri doctor` 诊断 JSON 及公开错误消息中，预设样本 `"AURIGA_SECRET_ENV_VAL_998877"`、`"AURIGA_IPC_SECRET_001122"`、`"AURIGA_PROMPT_SECRET_DO_NOT_LEAK_445566"` 与 `"AURIGA_TOOL_SECRET_112233"` 的出现次数均严格等于 `0`；`Redacted<T>` 统一输出 `"[REDACTED]"`，日志中仅出现不透明 `session_id` 而无提示词正文。

### DAEM-004 进程内单会话流式闭环、取消与正常重启原代续接

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host/tests/` 中使用仅测试编译的 `InProcessProtocolClient`（直连 `ControlPlaneApp::open_in_process_channel()`，完整经过 `auriga_contract::codec` 长度前缀编解码与 `Hello(LocalWorkbench)` → `Welcome(LocalOwner)` 握手）驱动装配了 `SqliteControlStore`、`TranscriptStore` 与 `HostHarnessAdapter`（配置指向仓库内确定性模拟 ACP 二进制）的无头宿主：① 创建隔离工作区并发送 `SessionCreate`；② 订阅 `CursorStream`（`resume_cursor: None`）并发送 `SessionPrompt`，实时接收全部 `StreamDelta` 直至回合完成；③ 发送第二轮 `SessionPrompt` 触发可挂起长响应后在途发送 `SessionCancel`；④ 验证 `control.db` 持久化记录（工作区与绑定 `native_session_id` 的会话）与 `transcript.db` 落盘记录后，执行正常五步停机并重启宿主，在重启后对同一会话以先前 `generation` 与 `last_event_seq` 检查恢复状态与原代续接，最后停机并清理临时目录。
- 预期结果：测试客户端未引入任何新工作区发布 Crate，握手精确获授 `AccessScope::LocalOwner`；首轮流式输出的全部 `StreamDelta` 按序号严格单调递增到达且拼接文本与模拟 ACP 输出完全一致；在途 `SessionCancel` 成功受理并中断模拟子进程当前回合、投递 `is_complete: true` 终态；`control.db` 准确绑定 `native_session_id`；正常停机重启后 `SnapshotRecoverySource` 返回 `SessionDirtyState::Clean` 且该会话保持原 `TimelineGeneration` 与已落盘水位续接（未发生虚假换代）。

### DAEM-005 异常强杀重启脏会话换代、干净冷会话保代与深层路径闭环

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在长度超过 `120` 字节的深层临时 `--data-dir` 与 `--log-dir` 下使用 `crates/host/tests/` 内的**仅测试编译自举子进程桩**（测试环境门控入口在测试子进程内装配 `HeadlessHost` + `InProcessProtocolClient`，绝不在生产 `auri`、`HeadlessHost` 或 `TrustGate` 添加任何绕过 `LocalAdmin` 的后门）：① 在自举子进程内建立两个会话——会话 A 激活并写入流式增量直至处于 `active_dirty_sessions` 活跃未排空状态（记录 `gen_a_old`、`seq_a`），会话 B 完成一次短回合后通过 `SnapshotWriteSink::flush_session_clean`（及 `TranscriptStore` 排空）转为干净冷会话（记录 `gen_b_old`、`seq_b`），并将两会话标识与水位写入隔离临时状态文件后进入等待态；② 外层测试先经本机 Owner 通道在超 `120` 字节路径下完成 `HostStatus` 探测，随后直接调用 OS 进程强制终止（`Child::kill` / `TerminateProcess`）强杀该自举宿主进程模拟异常断电，回收测试残留模拟 ACP 子进程（保留 `transcript.db` 脏表与 `control.db`）；③ 在同一深层 `--data-dir` 重新装配宿主与测试客户端，分别恢复并订阅会话 A（持 `(gen_a_old, seq_a)`）与会话 B（持 `(gen_b_old, seq_b)`）并再测一次本机通道连通，最后停机清理临时目录。
- 预期结果：① 超 `120` 字节深层数据目录下本机通道在强杀前后均正常绑定与建连（Unix 套接字路径 `< 104` 字节）；② 强杀后重启，内核已自动释放陈旧 `host.lock`，新宿主顺利启动；③ 脏会话 A 恢复后分配全新代际 `gen_a_new != gen_a_old` 且订阅端在任何新事件之前精确收到 `ServerFrame::StreamReset { generation: gen_a_new }`；④ 干净冷会话 B 恢复后保持 `SessionDirtyState::Clean` 与原代际 `gen_b_old` 续接（不触发换代 `StreamReset`）。

### DAEM-006 Milestone 1 性能与资源质量基线首次实测

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：作为独立 `#[ignore = "DAEM-006: M1 release performance baseline"]` Release 串行基准测试，按 `PV7` 先执行 `cargo build --release -p auriga-host --locked`，再在隔离临时 `--data-dir` 与 `--log-dir` 中执行 `cargo test --release -p auriga-host -- --ignored daem_006_ --test-threads=1 --nocapture` 对当前主机硬件实测 5 项基线（将机器配置概要与原始采样序列保存至本地 `testing/runs/m1-headless-session-loop/`）：① **无头启动可连耗时**（连续冷启 5 轮测量从拉起 Release `auri` 到本机通道完成 `Hello`/`Welcome` + `HostStatus` 的挂钟毫秒数）；② **本机流式增量延迟 p95**（驱动模拟 ACP 输出至少 100 条增量，逐帧采集下游增量发出至客户端通道收到 `StreamDelta` 的单向延迟并计算 p95）；③ **空闲常驻内存**（无头宿主无活跃会话静置 3 秒后调用 `auriga_platform::process::sample_process_metrics` 采集 3 次 `rss_bytes`）；④ **空闲宿主 CPU 占用**（无活跃连接与会话状态下连续 5 秒窗口调用 `sample_process_metrics` 计算 `cpu_time` 增量与挂钟时间比值）；⑤ **确定性停机与强杀回收耗时**（各测 3 轮：正常/优雅子进程下 `auri stop` 到 `host.lock` 释放与进程退出耗时；挂起且带孙进程子进程下停机触发至进程树全部退出耗时）。结束后清理所有进程与临时目录。
- 预期结果：5 项 Milestone 1 基线指标在 Release 串行实测中全部达标：① 无头启动可连耗时 ≤ `500 ms`；② 本机流式增量延迟 `p95` ≤ `50 ms`；③ 空闲常驻内存 ≤ `50 MB`；④ 空闲宿主 CPU 占用 `< 1%`；⑤ 正常停机耗时 ≤ `5 s`，不响应子进程强杀回收耗时 ≤ `10 s`（全部原始采样记录归档至 `testing/runs/m1-headless-session-loop/`）。

### DAEM-007 真实 Codex ACP 可配置适配器 L6 端到端闭环

- 用例级别：L6
- 操作步骤：沿用 ACP-020 配置真实适配器与已认证的 Codex CLI，执行 `daem_007_real_codex_acp_e2e` 的独立验收。
- 预期结果：同一次探针满足 ACP-020 的实际协商、文本、终态、进程回收和脱敏断言。缺少外部前提时记录 `not-run` 及具体原因。

### DAEM-008 真实无头宿主多端协同排队、严格审批闭环与跨重启持久幂等重放

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区启动装配真实 `SqliteControlStore`、`TranscriptStore`、`HostHarnessAdapter`、`HostBlobLeaseAdapter` 与仓库内交互式模拟 ACP 审批子进程（支持收到提示词后向宿主发送多自定义选项 `session/request_permission` 并等待响应后完成输出）的 `HeadlessHost`，接入 `InProcessProtocolClient`（`LocalOwner`）与经 `TrustGate` + `open_pre_authorized_channel` 接入的 `RemoteClient`：① 使用固定 `(request_id_create, params)` 创建工作区与会话，并发送一条 `Ephemeral` 指令（`HostStatus`）检查持久化表；② 两个客户端并发向同一会话入队提示词（含敏感样本 `"AURIGA_E2E_SECRET_778899"`），待模拟 ACP 子进程发起反向权限审批后由 `LocalOwner` 提交伪造 `optionId` 再由两客户端并发抢批合法 `optionId`，待先到方驱动模拟 ACP 子进程继续执行并输出终态；③ 执行五步确定性停机后在同一 `--data-dir` 重新装配启动新宿主，分别以原 `(LocalOwner, request_id_create)`、原 `(client, request_id_prompt)` 及同 `request_id_create` 但不同参数的请求重放发送，核对 `control.db`（`command_idempotency`、`approval_audit`）、模拟 ACP 启动/派发计数文件与日志内容，最后停机清理进程树与临时目录。
- 预期结果：① `Ephemeral` 指令 `HostStatus` 不在 `control.db` `command_idempotency` 落盘；② 伪造 `optionId` 被拒斥，并发抢批严格先到唯一生效并精确原样回送原始 `optionId` 驱动 ACP 子进程正常输出回合终态；③ 宿主五步停机受管进程树退出归零并释放 `host.lock`；④ 跨重启重放先前已完成的 `SessionCreate`/`SessionPrompt` 直接返回与重启前一致的结果，**零重复拉起或派发至 ACP 子进程**，同键异参重放返回 `InvalidRequest`；⑤ `control.db` `approval_audit` 完整记录最小来源审计，全量日志与审计零出现 `"AURIGA_E2E_SECRET_778899"`。

### DAEM-009 真实宿主临时 Blob 暂存转正、断连/周期孤儿清理与全仓门禁无退化

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配完整 `HeadlessHost`（含 `HostBlobLeaseAdapter` 与可配置短周期 TTL 回收任务）：① 客户端甲暂存合法临时 `blob-keep` 并附带于 `SessionPrompt` 送入模拟 ACP 会话执行，同时暂存未消费的 `blob-conn-orphan`，随后断开客户端甲连接；② 客户端乙暂存短 TTL 临时 `blob-ttl-expired` 后等待超过 TTL 及周期清理任务触发；③ 核对 `blobs/` 磁盘文件目录与 `transcript.db` `blobs` 表中上述 3 个 `Blob` 的留存状态，停机后清理临时目录；④ 在仓库根目录依次执行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test -p auriga-control-plane control_plane_internal_directories_enforce_one_way_layering --locked` 与 `cargo test --workspace --doc --locked`（覆盖 13 个防伪造令牌 `compile_fail` doctest）。
- 预期结果：① 已随 `SessionPrompt` 转正的 `blob-keep` 在原连接断开及周期 TTL 任务运行后仍完整保留；② 未转正的 `blob-conn-orphan` 在客户端甲连接数归零断开时即被清理删盘，过期的 `blob-ttl-expired` 在周期清理触发后彻底从数据库与 `blobs/` 目录清除；③ 全仓 7-Crate 单向依赖门禁、控制面四层内部目录门禁与全部 workspace doctest（含 13 个 `compile_fail` 防伪造令牌边界测试）全部通过退出码为 `0`。

### DAEM-010 `auri backup create | verify` 在线/离线一致封包、排除快照与篡改/超限校验

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 中启动 `HeadlessHost` 并写入工作区、会话、`node_identity`、`paired_devices`、多页 `transcript.db` 与 `blobs/` 载荷，然后执行真实 CLI 与封包校验：① **授权边界与自覆写保护**：分别通过已预授权的 `RemoteClient` 与 `RemoteNotifier` 通道发送 `HostBackupCreate` 验证权限拦截，同时验证 `LocalAdmin` 与 `LocalOwner` 通道均被允许；尝试通过 `HostBackupCreate` IPC 与 `auri backup create --data-dir <dir> --output <dir>/control.db` 验证禁止覆写运行期 `control.db`、`node_key.anchor` 等文件保护；② **在线热备与白盒校验**：在宿主运行持锁期间执行真实 `auri backup create --data-dir <dir> --output <bak_online>`（通过本机 `LocalAdmin` 通道在线导出），随后调用 `auri backup verify --input <bak_online>`，并白盒解析封包头魔数（`AURIGABK\x00\x01`）、Manifest JSON（`excludes_transcript_db == true`、`control_schema_version == 4`、`control_db_sha256`、`node_id`、`identity_fingerprint`）与独立 SQLite 负载内容；③ **离线持锁备份**：优雅停机宿主后执行 `auri backup create --data-dir <dir> --output <bak_offline>` 并运行 `auri backup verify --input <bak_offline>`（另在全新无 `control.db` 空目录运行离线备份验证拒绝空建库）；④ **篡改与超限负向测试**：分别构造“篡改 Payload 1 字节”、“修改魔数头”、“将 Manifest 长度头设为 `65537` 字节超上限防 OOM”、“Manifest 置 `excludes_transcript_db: false`”与“将 Payload `user_version` 设为 `99` **并同步重算更新合法 Manifest 长度与 `control_db_sha256`**（确保穿过摘要校验命中版本兼容检查）”的 5 类异常包文件，逐一运行 `auri backup verify` 验证结果并清理临时目录。
- 预期结果：① `RemoteClient` 与 `RemoteNotifier` 调用 `HostBackupCreate` 均返回 `Unauthorized`，`LocalAdmin` 与 `LocalOwner` 获准执行；指向当前 `control.db` 等核心文件的自覆写目标立即拒绝；② 在线热备与离线持锁备份均返回退出码 `0` 生成自包含一致单文件包，严禁包含 `transcript.db` 或 `blobs/`，空目录拒绝隐式建库；③ 合法包 `auri backup verify` 全部退出码 `0` 且导出 SQLite 可独立只读打开；④ 全部 5 类篡改或非法封包均以非零退出码明确报错失败（第 5 类错误输出明确命中版本不兼容语义），不触发大内存分配 OOM 且不残留临时文件。

### DAEM-011 `auri backup restore` 非交互拒启、运行期拒覆写、终端强确认、同机/跨机恢复及全链路脱敏

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 准备已包含基准 `control.db`（记录恢复前字节级 SHA-256）、`node_key.anchor`、既有 `transcript.db` 及两份合法备份包（包含非空 `paired_devices` 记录的 `bak_v4`、不含 `paired_devices` 的旧版 `bak_v3`）开展恢复验证：① **真实 CLI 非交互拒绝与防绕过参数检查**：尝试向真实 `auri backup restore` 传递 `--yes` / `--force` 参数；随后在非交互重定向管道（包括 `stdin` 为空及通过管道喂入 `"RESTORE\n"` 的非 TTY 进程）运行 `auri backup restore --data-dir <dir> --input <bak_v4>`，核对退出码及恢复前后 `control.db`、`-wal`、`-shm`、`node_key.anchor` 的 SHA-256；② **运行期锁冲突与错误口令拒绝**：保持无头宿主运行占用 `DirectoryLock`，以模拟交互终端入口 `restore_backup_with_terminal` 输入 `"RESTORE"` 执行恢复；停机宿主后通过 `restore_backup_with_terminal` 输入错误确认词（`"yes"` 与空行）；③ **同机保留恢复**：离线删除原库一条非身份会话记录并保留同指纹 `node_key.anchor`，对 `bak_v4` 经 `restore_backup_with_terminal` 精确输入 `"RESTORE"` 恢复，核查 `control.db.pre-restore.<ts>` 备份留存、陈旧 `-wal`/`-shm` 清理、`node_id` 与全部 `paired_devices` 记录保留及既有 `transcript.db` 物理完整留存；④ **跨机/丢锚点与 v3 迁移恢复**：移除或更换 `node_key.anchor` 后，**分别**对包含非空 `paired_devices` 的 `bak_v4` 以及旧版 `bak_v3` 经 `restore_backup_with_terminal` 精确输入 `"RESTORE"` 执行跨机恢复，检查各自生成的全新 `node_id` 与新指纹、`node_key.anchor` 同步更新、`paired_devices` 从非零真实清零为 `0` 行、`v3 -> v4` 自动迁移、重启后 `WelcomeFrame.nodeId` 对齐权威新 `node_id` 及临时目录清理；⑤ **全链路脱敏与架构门禁**：在备份与错误路径注入预设敏感样本检查日志/CLI 错误零泄漏，并运行 `workspace_dependency_rules` 与四层单向门禁，最后清理临时目录。
- 预期结果：① `--yes`/`--force` 不存在并被 CLI 解析以退出码 `2` 拒绝；非交互终端（即使管道喂入 `"RESTORE\n"`）一律立即报错拒绝，原 `control.db`、`-wal`、`-shm` 与 `node_key.anchor` 字节级 SHA-256 严格零改写；② 宿主运行中及错误口令均拒绝恢复且零损坏原库；③ 同机恢复留存 `.pre-restore.<ts>`、清除陈旧 `-wal`/`-shm`、完整还原原 `nodeId` 与全部 `paired_devices` 记录且保持外部 `transcript.db` 物理未删；④ 跨机/丢锚点恢复对 `bak_v4` 与 `bak_v3` 均完成隔离区校验与按需 `v3 -> v4` 迁移、生成全新 `nodeId` 与 `identity_fingerprint`、同步更新 `node_key.anchor` 并在重启后反映于 `Welcome.nodeId`、且将原非空 `paired_devices` 彻底清空至 `0` 行，无临时目录残留；⑤ 预设敏感样本在 CLI 错误与日志中零出现，工作区与控制面依赖门禁全部通过。

### DAEM-013 冷启动优先绑定本机监听与异步登录环境按需收敛

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中配置受控测试入口（`HeadlessHost` 装配可控延迟 `LoginEnvProvider` 并在 Unix 真实路径同时测试慢速/挂起采集脚本，记录详细时序到 `testing/runs/m3-desktop-shell-and-foundation/`）：① **慢速采集不阻塞握手**：注入模拟耗时 `1.2 s` 才返回完整 `PATH` 与测试标记的登录环境采集任务，拉起无头宿主并立即测量从启动开始经本机 Owner 通道完成建连、`Hello`/`Welcome` 握手与 `HostStatus` 查询的挂钟耗时；② **首发 Harness 与 `HostDoctor` 按需收敛**：在后台预热尚未返回或刚完成临界窗口内，立即发起 `SessionCreate` + `SessionPrompt` 拉起仓库内输出自身继承环境变量的模拟 ACP 探针，并经本机通道发送 `CommandPayload::HostDoctor` 查询 `HostDoctorSummary.path_entries_count`，核查后台采集调用总次数与 Harness 实得环境；③ **采集挂起超时兜底与停机回收**：分别验证两组边界——（a）将模拟登录环境采集设为挂起 `> 10 s` 触发内部 `Duration::from_secs(3)` 有界超时，随后发起 `SessionCreate` + `SessionPrompt` 与 `CommandPayload::HostDoctor` 验证回退至过滤后的当前进程环境且非零 `path_entries_count` 在有界窗口收敛返回（无 Tokio runtime 阻塞或 panic）；（b）在后台采集挂起期间立即触发宿主五步停机，核查采样进程组退出归零，停机后清理全部受管进程与临时目录。
- 预期结果：① 即使登录环境采集持续 `1.2 s` 以上，本机 Owner 通道仍在采集完成前（如 `≤ 500 ms`）完成监听绑定并正常响应握手与 `HostStatus`（不阻塞桌面冷启动附着）；② 后台登录环境采集全程仅执行 `1` 次（`OnceCell` 单次预热），首次拉起 Harness 按需等待该采集收敛后将完整登录 `PATH` 注入受管子进程，且 `CommandPayload::HostDoctor` 非阻塞返回更新后的 `HostDoctorSummary.path_entries_count`；③ 当登录 Shell 挂起时，宿主在约 `3 s` 有界超时后平稳回退至过滤后的当前进程环境继续拉起 Harness 与返回 `HostDoctorSummary` 摘要（不无限挂起、不崩溃、零泄漏敏感环境变量值），且采集期间触发停机时后台采样进程组彻底退出归零。

### DAEM-014 本机 Owner 通道桌面路径核验准入矩阵、受管进程树拒绝与 `InProcessHost` 保留

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区启动 `HeadlessHost`（测试配置中将 `trusted_desktop_executables` 指向经编译的测试桌面客户端桩路径 A，另起一组不配置受托路径即白名单为空的对照组）：① **受托桌面 + `LocalWorkbench`**：由可执行文件 A 连接本机 Owner 通道发送 `Hello(ClientKind::LocalWorkbench)`，记录 `Welcome.grantedScope` 并执行 `SessionCreate`、`SessionPrompt` 与 `Subscribe(CursorStream)`；② **非受托同用户程序伪报 `LocalWorkbench`**：由另一不同路径的同用户可执行文件 B（以及向空白名单对照组连接）连接同一本机通道故意发送 `Hello(ClientKind::LocalWorkbench)`，记录 `Welcome.grantedScope` 并依次发送 `SessionCreate`、`SessionPrompt`、`ApprovalDecide` 与 `Subscribe(SessionsSummary)` / `Subscribe(CursorStream)`，同时尝试设置环境变量测试是否存在后门绕过；③ **受托路径但非桌面形态**：由可执行文件 A 发送 `Hello(ClientKind::LocalAdminCli)` 验证权限降级；④ **受管子进程树拦截**：由宿主通过 `ManagedProcessRegistry` 拉起受管模拟子进程（即使复制自路径 A 或其孙进程）尝试连接本机 Owner 通道；⑤ **`InProcessHost` 备选保留验证**：通过 `ControlPlaneApp::open_in_process_channel()`（`InProcessProtocolClient`）在同一宿主逻辑下验证进程内 `LocalOwner` 会话闭环并检查 `TrustGate` 已移除 `S1VerifiedDesktop`，最后停机清理进程树与临时目录。
- 预期结果：① 仅可执行文件 A 且自报 `ClientKind::LocalWorkbench` 精确获授 `AccessScope::LocalOwner`，可执行全部会话创建、输入与流式订阅；② 非受托程序 B（及空白名单下任意外连）即便伪报 `LocalWorkbench` 也严格最多获授 `AccessScope::LocalAdmin`（环境变量无法覆盖白名单），其全部会话读写与订阅请求均返回 `Unauthorized`；③ 可执行文件 A 自报 `LocalAdminCli` 同样仅获授 `AccessScope::LocalAdmin`；④ 受管子进程树连接在完成握手前即被 `LocalOwnerListener` 识别拒绝断开；⑤ `InProcessHost` 进程内通道仍完整可用且无 `S1VerifiedDesktop` 残留。

### DAEM-015 `auri device list | approve | revoke` 在线/离线管理、强交互终端确认与撤销 `Goodbye` 断连

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir` 与 `--log-dir` 中测试真实 `auri` CLI（`crates/host/src/bin/auri.rs`）及带隔离策略的交互式终端注入入口 `approve_device_with_policy_and_terminal`（Linux 无桌面密钥环下同步验证未授权拒启与显式 `--allow-linux-keyfile-fallback` / `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 放行）：① **强交互防绕过与非法输入负向**：对真实 `auri device approve` 传入 `--yes` / `--force` / `--non-interactive` 探测参数存在性；在非交互重定向管道（包括空输入及通过管道喂入 `"APPROVE\n"` 的非 TTY 子进程）执行 `auri device approve --data-dir <dir> --device-id dev-1 --role client --pubkey-b64 <valid_spki_b64>`；通过 `approve_device_with_policy_and_terminal` 分别传入错误确认词（`"yes"`、`"approve"` 小写与空行）以及传入非法 Base64 或非 P-256 公钥；② **离线持锁审批与列表查询**：在宿主停机状态下，分别验证先通过 `approve_device_with_policy_and_terminal`（传入 `prefer_hardware: false`，确认终端输出明确回显了 `dev-1`、`client` 与由公钥计算的 SHA-256 指纹并键入 `"APPROVE"`）写入账本，再运行真实 CLI `auri device list --data-dir <dir> --json` 核查结构与指纹；③ **在线 IPC 审批、撤销与活跃连接 `Goodbye` 踢出**：后台启动 `HeadlessHost`（`keyvault_prefer_hardware = false`），首先通过独立离线持锁管理函数入口（如 `approve_device_offline_locked`）直接抢占 `host.lock` 验证“宿主运行期拒绝直接离线篡改账本”的互斥边界，再执行真实 CLI `auri device list --data-dir <dir> --json` 与 `auri device revoke --data-dir <dir> --device-id dev-1 --json` 验证在线经本机 Owner 通道 `LocalAdmin` 成功；再为 `dev-2` 批准配对并建立活跃远程测试连接（通过 `TrustGate::admit_remote` + `open_pre_authorized_channel`），随后执行在线 `approve_device_with_policy_and_terminal` 重配对 `dev-2` 并用另一活跃连接测试在线 `auri device revoke --data-dir <dir> --device-id dev-2`，观察活跃连接帧与后续重连拒绝；结束后停机清理进程树与临时目录。
- 预期结果：① `--yes`/`--force` 等跳过参数不存在并被 CLI 以退出码 `2` 拒绝；非交互管道（即使喂入 `"APPROVE\n"`）一律立即报错拒绝，错误确认词与非法公钥均拒绝写入，`control.db` 账本零改动；② 交互终端明确回显设备标识、角色与 SHA-256 公钥指纹，键入精确 `"APPROVE"` 后成功签名落库，离线/在线 `auri device list --json` 均可观测到对应设备、指纹、角色与 `tamperedRecordCount == 0`；③ 在线撤销与重配对在持久落库后实时向持有旧代际的活跃连接下发 `Goodbye { reason: DeviceRevoked | RepairingInvalidated }` 并断开，且后续重连撤销设备立即返回 `Unauthorized`。

### DAEM-016 `HeadlessHost` 真实密钥保管接入、`auri doctor` 密钥/篡改诊断、真实密钥驱动同机/跨机恢复及全链路脱敏

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir`（配置小轮转阈值 `1024 B`、禁用 ANSI；Linux 无密钥环 CI 同时覆盖未授权拒启与 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` / `--allow-linux-keyfile-fallback` 显式授权）下启动装配真实 `auriga-platform::keyvault`（`keyvault_prefer_hardware = false`）与 `P256DeviceSignatureVerifier` 的 `HeadlessHost`：① **真实密钥启动与零端口核验**：检查启动生成的权威 `nodeId`（`node_<fp[0..32]>`）与 `WelcomeFrame.nodeId`、`HostStatusSnapshot.identityFingerprint` / `keyProtection` 一致，检查 `HostStatusSnapshot.remoteGatewayEnabled == false` 且宿主进程未绑定任何外部监听端口；② **`auri doctor --json` 密钥与篡改诊断**：在线及离线运行 `auri doctor --data-dir <dir> --log-dir <dir> --json` 核查 `keyringAvailable`、`keyProtection`、`keyDegraded`、`identityFingerprint` 与 `trustTamperedCount == 0`；再停机离线向 `paired_devices` 注入 1 条损坏签名记录后启动宿主并重跑 `auri doctor --json`；③ **真实密钥驱动的同机与跨机 `auri backup restore`**：清理篡改记录并重新批准 1 条带合法 `record_signature` 的设备记录后执行 `auri backup create` 生成备份包 `bak_trusted`（随后确认 `bak_trusted` Manifest 不含 `transcript.db` 与私钥，且备份输出目标落入 `<data_dir>/keys/` 会被拒绝）；（a）**同机恢复**：保持原平台节点密钥不动，离线删除一个非身份测试会话后通过 `restore_backup_with_policy_and_terminal`（传入 `prefer_hardware: false` 隔离策略）输入 `"RESTORE"` 恢复 `bak_trusted`，启动宿主验证原 `nodeId`、公钥指纹及带签名 `paired_devices` 完整保活并能继续通过 ES256 JWS 认证；（b）**跨机/丢密钥恢复**：删除或隔离替换为另一干净密钥保管槽位（模拟跨机/原密钥丢失），经 `restore_backup_with_policy_and_terminal` 输入 `"RESTORE"` 恢复 `bak_trusted`，验证生成全新 P-256 节点密钥对、全新 `nodeId` 与新指纹，且原非空 `paired_devices` 被彻底清空至 `0` 行（同时保留既有 `transcript.db`）；④ **全链路脱敏断言**：全量扫描所有 `auriga.log*` 轮转文件、宿主 `stderr`、`auri doctor --json`、CLI 错误文本及 `TrustGate` 篡改 `WARN` 日志，检索预设私钥/密文/JWS/环境变量敏感样本，停机后清理所有临时目录。
- 预期结果：① `HeadlessHost` 启动由真实平台密钥派生 `nodeId` 与指纹、`P256DeviceSignatureVerifier` 生效且无外部网络端口暴露；② 在线/离线 `auri doctor --json` 准确返回 `keyProtection`、`keyDegraded`、`identityFingerprint` 与 `trustTamperedCount`（篡改后精准上报 `1`）；③ 同机恢复保留原 `nodeId` 与已配对设备且恢复后设备仍可通过真实 ES256 验签；跨机/丢密钥恢复触发 `rotate_node_key` 产生全新节点密钥与 `nodeId` 并将旧 `paired_devices` 清零；④ 所有日志轮转文件、`stderr`、`auri doctor` 与错误文本中敏感私钥编码、`compact_jws` 原文与环境变量样本出现次数严格为 `0`。
