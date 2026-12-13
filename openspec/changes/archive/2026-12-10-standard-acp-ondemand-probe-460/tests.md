# Tests: 标准 ACP 驱动按需单飞前置能力探测与缓存（#460）

## 共用执行条件与真实边界

- 全部跨进程与单元验证均使用独立隔离的临时 `--data-dir`、`--log-dir`（禁用 ANSI）、隔离工作区目录与可控 `LoginEnvProvider` 快照，绝不触碰用户真实配置、数据库或 `~/.codex`、`~/.gemini` 等外部认证目录；测试结束或宿主机停机后须确定性清理临时目录并确认受管进程树彻底回收。
- 跨进程验收依托真实 `HeadlessHost`、`ControlPlaneApp`、`SessionHub`、`HostHarnessAdapter`、`AcpBackend`、`ManagedProcessRegistry` 及进程内协议通道（`InProcessProtocolClient`），搭配纯净编译态 `mock_acp_harness` 子进程桩执行真实标准输入/输出 JSON-RPC 线缆交互与 OS 进程表（`live_os_process_ids`）残留核验，不以内部内存 mock 替代跨进程探针生命周期与线缆报文断言。
- 探针工作目录统一绑定宿主机受控中立空目录 `<data_dir>/runtime/acp-probe-cwd`（无持久化目录的纯内存模式下回退至独立临时目录并于 `AcpBackend::drop` 清理），严禁使用宿主当前工作目录或业务工作区，且探测阶段严禁发起 `session/new` 与 `session/prompt`。
- 失败冷却窗口默认值为 `30s`、单次探测超时受限于 `min(request_timeout, 5s)`；用例中为控制测试总耗时允许对冷却窗与请求超时进行受控缩时配置，但须同时核验默认常量边界与缩时后的完整状态机流转。
- 原始运行日志与校验证据另存至本地被 Git 忽略目录 `testing/runs/standard-acp-ondemand-probe-460/`，精简摘要回填 `plan.md` 的 `Verification Results` 节。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 标准 ACP 按需单飞前置能力探测缓存与零落盘护栏 | 按需单飞前置探测、受控中立空目录、失败冷却与白名单世代失效 | ACP-057 |
| specs/acp-driver/spec.md | 标准 ACP 按需单飞前置能力探测缓存与零落盘护栏 | 仅在 `session/new` 返回候选集的 ACP 驱动 0 Token 建连同步与非降级缓存保护 | ACP-058 |

## Cases

### ACP-057 标准 ACP 按需单飞前置 `initialize` 探测、受控中立空目录、失败冷却、白名单世代失效与零覆写回归

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-runtime/src/harness_adapter/drivers/acp_backend.rs` 单元测试与 `crates/host/tests/driver_model_permission_switch.rs` 跨进程集成测试中配置隔离 `--data-dir`、`--log-dir`、工作区目录、诱饵凭据环境快照及可控 `mock_acp_harness` 桩（支持探针 `cwd` 与 RPC 方法落盘记录、`initialize` 延迟/握手失败注入与动态能力文件），在零历史会话状态下依次执行五组验证：① **按需单飞探测与受控中立空目录**：核验单次探测超时上限 `min(request_timeout, 5s)` 与默认 `30s` 冷却常量，同时配置已启用且就绪的标准 ACP 驱动（包含声明 `initialize` 候选集及慢握手场景）与停用/未安装驱动，并发发起多次 `harness_config_list` 查询，并同步校验无持久化目录纯内存模式下临时探针目录在 `AcpBackend::drop` 的清理行为；② **命中缓存与非白名单字段变更零重探**：在缓存命中后再次调用 `harness_config_list`，再通过 `harness_config_update` 仅修改非白名单字段（`displayName`、`defaultPermissionMode`）后再次查询 `harness_config_list`；③ **失败/超时冷却窗与白名单换代失效**：配置测试缩时冷却窗口，分别让 `mock_acp_harness` 在 `initialize` 阶段返回握手错误与阻塞超过 `min(request_timeout, 5s)` 超时上限，在冷却期内连续重复调用 `harness_config_list`；随后分别执行（a）等待缩时冷却过期后刷新；（b）仍在冷却期内通过 `harness_config_update` 修改 `customProgram` / `customArgs`（并对照停用再启用）或调用 `harness_reload_env` 递增世代后立即刷新（同步核查旧世代慢探针完成时不污染新世代缓存）；④ **停机取消立即中止与进程树回收**：令 `mock_acp_harness` 在 `initialize` 阶段持续挂起，发起探测期间触发 `HeadlessHost::shutdown()`（取消 `shutdown_token`）并检测 `ManagedProcessRegistry` 与 OS 进程表（`live_os_process_ids`）；⑤ **默认配置建会话零覆写线缆断言与门禁检查**：基于探测得到的真实默认模型与权限模式，分别以 `(model: None, permission_mode: None)` 与显式传入相同默认值执行 `session_create`（核验零子进程），随后各自发送首轮 `session/prompt`，收集完整线缆日志并运行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`。
- 预期结果：① 停用或未就绪驱动零拉起；并发 `harness_config_list` 按 `(harness_id, generation)` 严格合并为 `1` 次 `initialize` 握手（零 `session/new`、零 `session/prompt`，启动参数仅最小协议入口且已剥离 `AURIGA_LOCAL_IPC_*`），探针 `cwd` 精确绑定宿主机 `<data_dir>/runtime/acp-probe-cwd`（纯内存兜底目录随 `AcpBackend::drop` 清理完毕），探测结束后受管 PID 从 `ManagedProcessRegistry` 与 OS 进程表完全归零，真实 `models`、`permissionModes` 与只读默认值立即返回（`supports_effort == false`）；② 缓存命中与仅改 `displayName`/`defaultPermissionMode` 后 `harness_config_list` 保持 `0` 次新增子进程拉起；③ 握手失败或超时后进入对应世代冷却窗，冷却期内重复 `harness_config_list` 保持 `0` 次拉起；冷却过期或由 `customProgram`、`customArgs`、`harness_reload_env` 触发 `bump_harness_generation` 后立即失效并在下次刷新重探最新能力，旧世代迟到探针结果被原子丢弃；④ 停机取消在取消到达后立即中断探测且不记录失败冷却，全部受管进程树（含派生后代）即刻退出归零；⑤ 基于探测默认值以 `None` 或相同默认值建会话并发送首轮 `session/prompt` 时，线缆报文严格保持 `0` 次 `session/set_model` 与 `0` 次 `session/set_mode`；日志及数据目录零诱饵凭据泄漏，`workspace_dependency_rules` 全绿通过。

### ACP-058 仅在 `session/new` 返回候选集的标准 ACP 驱动 0 Token 建连同步、单维切换与同世代非降级保护

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/host/tests/driver_model_permission_switch.rs` 中启动隔离 `HeadlessHost`（隔离 `--data-dir`、`--log-dir`、工作区与诱饵环境快照），配置 `initialize` 不声明 `models`/`modes`、仅在 `session/new` 响应 `extra` 字段返回候选集与默认项的 `mock_acp_harness` 驱动桩（记录所有入站 `cwd` 与 JSON-RPC 方法及参数），依次执行四组验证：① **前置两次 `harness_config_list` 零 `session/new` 与缓存命中**：首次连续调用两次 `harness_config_list`，统计 `mock_acp_harness` 收到的 `initialize`、`session/new` 与 `session/prompt` 调用次数与探针 `cwd`；② **`SessionsSummary` 订阅、`session_create` 零子进程与 `session_resume` 0 Token 建连同步**：通过第二个客户端订阅 `WatchTopic::SessionsSummary`，调用 `session_create`（`model: None, permission_mode: None`）核验零子进程拉起；随后通过控制面 `session_resume`（`host.app().session_hub().resume_session_only(&session_id)`）仅建立底层会话（不发送任何 `session/prompt`），观测 `SessionsSummary` Watch 增量、线缆事件及后续 `harness_config_list`；③ **未改配置首轮零覆写 vs 显式 `session_config_update` 单维下发**：对上述已建连会话 A 不改配置直接发送首轮 `session/prompt`；另建会话 B 完成建连后，在首轮发送前调用 `session_config_update` 仅修改其中一维（如仅切换 `model` 至非默认候选模型、`permission_mode: None`）后再发送首轮 `session/prompt`，收集线缆日志校验 `session/set_model` 与 `session/set_mode` 报文；④ **同世代空 `initialize` 诊断探针非降级保护与停机清理**：在同世代下对已发现非空能力的该驱动调用仅返回空 `initialize` 的 `probe_single_acp_handshake_for_doctor`（校验其 `cwd` 为 `<data_dir>/runtime/acp-probe-cwd` 且支持停机取消），随后再次调用 `harness_config_list` 与 `capabilities` 查询；最后执行 `HeadlessHost::shutdown()` 并扫描 OS 进程表与日志/数据目录。
- 预期结果：① 第 1 次 `harness_config_list` 仅在 `<data_dir>/runtime/acp-probe-cwd` 发起严格 `1` 次 `initialize` 握手且 `0` 次 `session/new`、`0` 次 `session/prompt`，第 2 次命中同世代空探测缓存保持 `0` 新增拉起；② `session_create` 保持 `0` 子进程；经 `session_resume` 建连后在 `0` 轮 `session/prompt`（0 模型 Token 消耗）下 `SessionsSummary` Watch 立即同步非空 `capabilities`（完整 `models` 与 `permissionModes`）及只读观测态 `model` / `permissionMode` 默认值；③ 会话 A 未改配置发送首轮 `session/prompt` 时线缆保持 `0` 次 `session/set_model` 与 `0` 次 `session/set_mode`；会话 B 显式 `session_config_update` 后仅下发用户实际修改的维度，未改维度 `0` 下发且首轮 `session/prompt` 正常完成；④ 同世代执行空 `initialize` 的 `probe_single_acp_handshake_for_doctor` 后，`harness_config_list` 与 `capabilities` 完整保留已由 `session/new` 发现的非空 `models`、`defaultModel`、`permissionModes` 与 `defaultPermissionMode`（`merge_capabilities_preserving_richer` 零降级覆盖）；停机后全部受管 PID 归零且零诱饵凭据泄漏。
