# Tests

## 共用执行条件与真实边界

- 在同一个干净受测提交上从仓库根目录执行。先用 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 构建测试对端。下文宿主集成测试用 `cargo test --locked -p auriga-host --test <目标> <过滤词>` 分别执行，逐项确认实际用例数与断言，零匹配记为未验证。
- 缺省操作使用最小 trait 实现和调用计数，集成测试使用实际宿主、标准输入输出上的 JSON 请求及受管模拟对端。启动参数、请求内容、进程和本地存储均由测试直接观测。厂商程序、实际模型及远端缓存命中率不在模拟证据覆盖范围内。使用隔离数据目录、工作区和环境，结束、失败或取消时回收受管进程树及临时资源。按平台报告结果，缺环境记 `not-run`，脱敏日志放在 `testing/runs/add-optional-driver-defaults/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 可选会话操作的默认拒绝 | 缺省可选操作明确拒绝 | ACP-078 |
| specs/acp-driver/spec.md | 可选会话操作的默认拒绝 | 既有驱动继续按声明处理会话操作 | ACP-079、ACP-080、ACP-081 |
| specs/acp-driver/spec.md | Codex 原生线程生命周期、无重放同步预览与降级删除 | 原生会话创建/恢复、无重放预览与 delete 优先降级 archive | ACP-080、ACP-081 |

## Cases

### ACP-078 最小驱动和控制面端口的缺省拒绝

- 用例级别：L3/L5
- 操作步骤：运行 `cargo test --locked -p auriga-host --lib optional_session_operations` 和 `cargo test --locked -p auriga-control-plane --lib optional_session_operations`。分别用未覆写四项可选操作的 `HarnessDriverBackend` 和 `HarnessPort` 最小实现，传入有效工作区、标识和非空游标，调用恢复、列举、预览和删除。对比调用前后的启动计数，宿主侧同时核对隔离进程注册表，检查缺省体没有下行调用。已有 fork/revert 默认方法同样用有效输入检验。改动前用同一最小实现复现缺少必实现方法的编译错误。
- 预期结果：两个最小实现可编译，各操作均精确返回 `Err(CapabilityUnsupported)`。启动计数和受管进程数无变化，零下行发送，无改为新建、清除游标后重试、返回空页/预览或删除布尔成功的行为。缺省实现不新增能力广告。`start_session` 和会话句柄的 `prompt`、`cancel`、`shutdown` 仍为必实现。

### ACP-079 能力声明、请求参数与跨驱动隔离

- 用例级别：L5
- 操作步骤：运行 `driver_model_permission_switch` 的 `acp_061_`、`codex_app_server_interop` 的 `acp_061_codex_boundary_flags`、`driver_isolation_and_concurrency` 的 `cross_native_plugin_longest_prefix_isolation`，以及 `m2_lifecycle_external_backup` 的 `sess_016_`、`sess_017_`、`sess_018_`。在能力完整及缺失的 ACP 对端上比对握手能力与报告结果，使用第一页返回的游标取第二页并针对指定标识预览，观测不支持时的错误、首次接管失败时的本地登记及支持时的本地和原生删除结果。核对原生插件与 ACP 的路由和转发计数。
- 预期结果：标准 ACP 按 `resume || load`、`list`、`load` 分别报告恢复、列举、预览能力；Codex 沿用原生能力声明。分页保留游标和工作区，预览只取目标会话，已实现能力按对端契约执行，缺失能力按对应入口明确返回错误。接管恢复失败撤销临时登记。ACP 原生删除成功与 `-32601` 分别反映为 `nativeDeleteSucceeded: true` 和 `false`，两者均能完成本地删除。跨轨标识在转发前拒绝，其他驱动无新增派发或进程。

### ACP-080 Codex 删除和归档按实际结果回报

- 用例级别：L5
- 操作步骤：运行 `codex_app_server_interop` 的 `acp_035_` 和 `acp_051_`。用现有模拟对端依次注入 `delete`、`archive_only`、`none` 和 `error`，比对适配器返回值及对端实收的 `thread/delete`、`thread/archive` 顺序、次数和 `threadId`。复用 ACP-051 的共享守护与受管 Worktree 会话，在 `archive_only` 下从 Owner 客户端发出 `SessionDeleteHard`，断言协议回包、Worktree 清理和同守护其他会话的后续回合。改动前运行归档结果断言，确认旧行为报错发生在原生删除结果。
- 预期结果：`thread/delete` 直接成功返回 `Ok(true)`，零归档。首次 `-32601` 时仅向同一原生 `threadId` 发一次 `thread/archive`，成功仅返回 `Ok(false)`。双 `-32601` 返回 `CapabilityUnsupported`，其他删除错误继续传播且零归档。经实际归档回退后，硬删除回包为 `deleted: true`、`nativeDeleteAttempted: true`、`nativeDeleteSucceeded: false`。同代列举、同步预览、新建、恢复和一元操作复用一个共享守护及一次握手，预览无流式重放；会话句柄卸载发送 `thread/unsubscribe`，Worktree 清理完成且同一守护中的健康会话继续运行。

### ACP-081 双轨真实进程参数和恢复后常规回合零覆写

- 用例级别：L5
- 操作步骤：运行 `harness_governance_d1_d11_e2e` 的 `d1_plugin_routing` 与 `d2_d3_empty_model`、`agy_acp_guardrails` 的 `acp_031_`、`standard_acp_interop` 的 `acp_resume_and_load` 和 `acp_028_`、`codex_app_server_interop` 的 `acp_036_` 与 `issue_426_`。核对受管对端记录的实收参数与 JSON，对照默认建会话、显式改模型、首轮、卸载恢复和下一轮，分别核对 ACP 直接恢复和 `load` 回退。运行 `cargo test --locked -p auriga-host --test harness_governance_rules --test workspace_dependency_rules`。
- 预期结果：默认 Codex 仅接收 `app-server --stdio`，agy 仅接收 `acp`，声明式自定义参数按原有边界逐项传递。新建和常规回合未改配置保持省略或 `null`，显式改动只下发该项。恢复复用原会话或线程标识，`thread/resume`、`session/resume` 或 `session/load` 报告的观测值不进入下一轮覆写，ACP 无额外设置请求，无额外进程或探测污染既有缓存。双轨取消及停机仍能按原生命周期清理，其他共享会话不受株连。静态护栏通过。
