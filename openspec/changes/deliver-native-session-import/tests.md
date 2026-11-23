# Tests: 外部原生会话显式纳管（deliver-native-session-import）

本文件为变更 `deliver-native-session-import` 的独立编码前验收测试规格，依据 [OpenSpec 规范](specs/native-session-import/spec.md) 与 [设计文档](design.md) 编写，覆盖只读浏览与显式 `session.import` 分离、无 `session/list` 回退、同来源跨配置 Per-Root 单飞与写事务幂等、V1 `loadSession` 与 `resume_only` 缺口保留、外部续写重导快照代际同步、子目标主树继承、结构化外部写入占用识别、加载后失败确认释放回滚、Web 分层与行预算约束及双浏览器/隔离 `CODEX_HOME` 端到端闭环。

## 共用执行条件与真实边界

- 唯一用例编号前缀：`NSI-001` 至 `NSI-015`，不与既有长期套件或活跃变更重号；`NSI-001` 与 `NSI-002` 为全部需求共用的工程构建、Schema/依赖守卫与 Web 分层结构门禁；本变更全部场景均可通过单测、静态/协议探针、真实 WSS 集成、Vitest 与 Edge 浏览器端到端验证，不设 `LX` 用例。
- 隔离运行环境与端口：每个 Rust WSS 集成测试与 E2E 用例必须使用独立临时 `data_dir`（同时隔离存放 `node.sqlite3` 与 `transcript-cache.sqlite3`）、操作系统动态分配的环回端口（`127.0.0.1:0`）、受控临时工作区及独立无痕浏览器上下文；严禁读取或修改用户本机真实默认数据目录、真实 `node.sqlite3`/`transcript-cache.sqlite3`、真实 `~/.codex`/`~/.pi` 原生会话或生产凭据。
- Windows 子进程树清理基线：凡启动 `acp-remote.exe`、受控 ACP 测试 peer、Edge 浏览器或真实 Codex CLI / `@agentclientprotocol/codex-acp` 的测试，均必须纳入 Windows Job Object（参考 `app/tests/session_control_e2e_acceptance.rs` 与 `app/tests/agent_session_tree_e2e_acceptance.rs` 中的 `AstProcessJob` 与 RAII 清理守卫）并在停机时调用 `TranscriptCacheStore::shutdown()`，断言退出前确认 `ActiveProcesses == 0`、端口释放且临时目录可无锁移除。
- 受控 ACP peer 与真实隔离 `CODEX_HOME` 边界：受控 ACP peer（测试自有 Node.js 替身）仅用于精确验证平台协议与状态机合同（含 `occupancy_detection`、结构化占用 `RemoteError`、V1 `loadSession`、无 `session/list`、`resume_only`、`pure_memory` 及加载后回滚故障注入），不得冒充真实 Codex Harness 通过证据；`NSI-015` 必须驱动独立临时 `CODEX_HOME`（仅复制认证所需 `auth.json` 与脱敏 `config.toml`）下的真实 Codex CLI 与 `@agentclientprotocol/codex-acp`，若本机缺少可用 Codex 可执行文件/认证凭据或本地 `@agentclientprotocol/codex-acp` 版本未实现外部占用检测等特定能力，则如实记录已测真实子项与具体 `not-run` 原因，严禁用模拟替身顶替签署通过。
- Schema 与受保护前端夹具红线：`node.sqlite3` 保持零 Schema 变更（`app/src/session_storage/schema.rs` 维持 `schema_version = 15`，零新增表或历史表改动），不新增私有 `.jsonl` 读取器或拷贝动作；`clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护前端夹具文件必须保持字节与 SHA-256 摘要零改动。
- 证据输出目录：`testing/runs/deliver-native-session-import/`（由本地测试脚本生成，属 `.gitignore` 忽略目录；受跟踪文档统一仅使用行内代码反引号路径提及，严禁建立 Markdown 超链接指向被忽略目录）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/native-session-import/spec.md | 浏览与平台执行纳管分离 | 选择已有外部原生会话查看或纳管继续 | NSI-004、NSI-013、NSI-014、NSI-015 |
| specs/native-session-import/spec.md | 浏览与平台执行纳管分离 | 无原生列表能力 | NSI-003、NSI-005、NSI-013、NSI-014 |
| specs/native-session-import/spec.md | 范围内唯一执行绑定 | 并发纳管加载同一外部原生会话 | NSI-003、NSI-006、NSI-010、NSI-014 |
| specs/native-session-import/spec.md | 范围内唯一执行绑定 | 不同启动配置并发纳管 | NSI-007、NSI-010、NSI-014 |
| specs/native-session-import/spec.md | 纳管重新校验原生状态与快照同步 | 无标准重放但支持原生上下文恢复时纳管 | NSI-008、NSI-013、NSI-014 |
| specs/native-session-import/spec.md | 纳管重新校验原生状态与快照同步 | 释放回外部 CLI 操作后重新纳管 | NSI-009、NSI-014、NSI-015 |
| specs/native-session-import/spec.md | 外部占用与纳管失败 | 检测到外部写入占用 | NSI-003、NSI-011、NSI-013、NSI-014、NSI-015 |
| specs/native-session-import/spec.md | 外部占用与纳管失败 | 加载后后续步骤失败 | NSI-012、NSI-013、NSI-014 |

## Cases

### NSI-001 全仓工程构建、规格合规与 Schema/依赖守卫验证

- 用例级别：L5
- 操作步骤：在干净本地工作区依次执行 `npm run check`（涵盖 `npm run check:spec`、`npm run check:web`、`npm run check:rust`）、`npm run build:rust` 与 `git diff --check`，并核对 `app/Cargo.toml`、`app/Cargo.lock`、`clients/web/package.json` 及 `app/src/session_storage/schema.rs` 差异与初始化后的 `node.sqlite3` `sqlite_master` 表清单。
- 预期结果：`npm run check`、`npm run build:rust` 与 `git diff --check` 全部以退出码 `0` 通过；`clients/web/package.json` 保持零运行时 `dependencies`，无未经审查的 Rust 外部依赖或锁文件漂移；`app/src/session_storage/schema.rs` 维持 `schema_version = 15` 且 `node.sqlite3` 零新增表或历史表结构改动。

### NSI-002 Web 分层 DAG、零 HTML 注入、文件行数预算与受保护夹具静态检查

- 用例级别：L5
- 操作步骤：在仓库根目录运行结构校验探针 `testing/probes/deliver-native-session-import/web-structure.py`（基于 `testing/probes/deliver-agent-session-tree/web-structure.py` 扩展校验新增纳管模块），检查 `clients/web/src/` 下 Layer 0（`views/*`、`protocol/*`）→ Layer 1（`pairing/*`、`management/*`，含 `management/session-protocol/import.ts` 与 `management/native-import-view.ts`）→ Layer 2（`workbench/*`，含 `workbench/native-import-controller.ts`）→ Layer 3（`main.ts`）导入方向、禁用的 DOM HTML 注入 API（`innerHTML`、`outerHTML`、`insertAdjacentHTML`）、逐文件行数上限、`management/session-protocol.ts` 仅含 `+export` 增量及 `shared-view-controller.ts` 未被修改，并比对 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护夹具文件字节与 SHA-256。
- 预期结果：全模块依赖图强连通环与跨层反向依赖数均为 `0`；全源码零 `innerHTML`、`outerHTML`、`insertAdjacentHTML` 调用；`main.ts <= 250` 行、`management/session-protocol.ts <= 120` 行（diff 仅含 `+export `）、`shared-view-controller.ts` 保持未修改且 `<= 650` 行，所有 `workbench/*.ts`、`management/session-protocol/*.ts`、`management/native-import-view.ts` 与 `management/source-session-view.ts` 均 `<= 650` 行；`FIXTURE-SHA256.md` 6 个受保护夹具文件字节大小与 SHA-256 摘要 100% 保持不变。

### NSI-003 ACP 能力声明、结构化占用识别、V1 `loadSession`、无主控制权原子申领与 `session.import` 闭集线缆单测

- 用例级别：L5
- 操作步骤：执行 Rust 单元与 Web 协议测试校验以下核心契约：（1）`app/src/adapters/acp/mod.rs` 与 `strategy.rs` 对 `Capabilities.occupancy_detection` 的解析（仅当初始化能力明确声明标准化占用检测字段时置 `true`，省略或非标准字段时为 `false`）；（2）`app/src/adapters/acp/transport/reader.rs` `Response::RemoteError { code, occupied }`、`app/src/application/native_dispatch/ports.rs` `NativeIncoming::RemoteError` 与 `app/src/adapters/acp/native_dispatch.rs` 将结构化占用错误映射为 `DispatchError::ExternalSessionOccupied` 与 `NativeProtocolFailure::ExternalSessionOccupied`，并在 `app/src/adapters/acp/native_views/replay.rs` 与恢复拒收路径校验遇到占用错误时不调用 `observer.on_resume_rejected` 也不写入 `remote_missing_keys`；（3）`Version::V1` 下 `standard_replay`（`loadSession`）平台恢复加载支持及 `!capabilities.list` 下按显式 ID 发起恢复加载的允许性；（4）`app/src/application/session_control.rs` `SessionControlCoordinator::claim_if_uncontrolled` 在无主状态与已有活跃控制者状态下的原子行为；（5）`app/src/management_ws/session_protocol.rs` 与 `clients/web/src/management/session-protocol/{wire-codec.ts,import.ts}` 对 `session.import` 请求（`selection`、`nativeSessionId`、可选 `takeControl`）与 `SessionImportOutcome` 响应的闭集对象解析（含未知字段、空 `nativeSessionId` 与非法枚举值拒绝测试）。
- 预期结果：`Capabilities.occupancy_detection` 仅在显式标准能力声明时为 `true`；结构化占用信号精确收敛为 `ExternalSessionOccupied` 且绝不触发 `on_resume_rejected` 或标记 `remote_missing_keys`（非占用错误仍保持既有不可恢复语义）；`Version::V1` `loadSession` 与无 `session/list` 显式 ID 恢复加载可正常构造与放行；`SessionControlCoordinator::claim_if_uncontrolled` 仅在 `controller_client_id.is_none()` 时原子授予初始控制权并递增 `control_epoch`，已有控制者时原样保留原控制权与代际且不静默夺权；`session.import` 闭集线缆解析器在 Rust 与 Web 两端对合法载荷 100% 往返一致，任何未知字段、空串或非法字段均被确定性拒绝。

### NSI-004 只读浏览与显式 `session.import` 分离及既有控制权保护测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（真实 HTTPS/WSS + `node.sqlite3` + `transcript-cache.sqlite3` + 受控 ACP peer）上预置外部原生会话 S1，并在受控隔离沙盒内放置未授权访问哨兵 `.jsonl` 文件；依次执行：（1）客户端 A 对 S1 执行只读浏览（分别覆盖命中本地快照离线查看与无快照只读重放预览），随后在未调用 `session.import` 或未持控制权时尝试发送输入/批准操作；（2）客户端 A 调用 `session.import`（`takeControl: false`）后再尝试 `input.register`，接着通过 `session.import`（`takeControl: true`）或 `session.control.takeover` 取得控制权并提交新输入；（3）在客户端 A 持有 S1 控制权期间，客户端 B 浏览 S1 并带 `takeControl: true` 发起 `session.import`；核查私有 `.jsonl` 文件访问计数与目录扫描情况。
- 预期结果：步骤（1）只读浏览不触发 `session.import`、不授予写控制权（`controllerClientId = null`、`controlEpoch = "0"`），写操作与批准均被拦截（`session_not_controlled`）；步骤（2）`session.import(takeControl: false)` 完成平台纳管并注册目标但保持无主只读态，待无主下带 `takeControl: true`（或显式 `takeover`）授予控制权后方可执行写操作；步骤（3）客户端 B 传入 `takeControl: true` 的 `session.import` 返回最新目标与客户端 A 的控制权快照，严禁抢占客户端 A 的活跃控制权；全过程零读取、零拷贝或解析私有 `.jsonl` 文件。

### NSI-005 无 `session/list`（`!capabilities.list`）回退按标识导入与 `pure_memory` 拒绝测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上挂载两类未声明 `session/list`（`capabilities.list = false`）的受控 ACP peer（并在受控环境变量设置模拟 `CODEX_HOME`/`PI_HOME` 私有会话目录哨兵）：（A）支持 `standard_replay`（覆盖 V1 `loadSession` 与 V2 `session/resume`）或 `resume_only` 的无列表来源；（B）既无 `standard_replay` 也无 `resume` 的 `pure_memory` 来源。分别测试目录/来源列表请求与显式传入 `sourceId + workspaceId + profile + nativeSessionId` 调用 `session.import`，并核对错误码、私有目录访问记录与受限边界信号。
- 预期结果：对无列表来源请求列表发现返回明确的受限提示边界（`unsupported_capability`）且不扫描 `CODEX_HOME` 等私有目录伪造列表；组（A）通过显式 `sourceId + nativeSessionId` 发起 `session.import` 成功建立平台执行归属并返回对应 `loadState`；组（B）`pure_memory` 来源明确拒绝 `session.import` 并精确返回错误码 `"pure_memory_unimportable"`，不分配容量名额，也不扫描厂商私有目录。

### NSI-006 双可信客户端并发 `session.import` 的数据库幂等与 Per-Root 单飞协调测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（真实 HTTPS/WSS + `node.sqlite3`）上配对可信客户端 A 与 B，在目标原生会话 `(source_id, native_session_id)` 尚未写入 `product_targets` 时于受控 ACP peer 首次加载 RPC 前设置同步屏障（`loadBarrier`），令客户端 A 与 B 同时并发调用 `session.import`（分别测试双方均传 `takeControl: true` 及一方 `true` 一方 `false` 的交错组合），释放屏障后检查 `product_targets` 行数、peer 收到的加载 RPC 次数、`session.capacity.inspect` 槽位占用、`singleflightJoined` 标志及双端控制快照。
- 预期结果：`app/src/session_storage/node_configuration/management.rs::register_target_inner` 在 `BEGIN IMMEDIATE` 写事务内查重并幂等复用既有目标，彻底消除并发 `UNIQUE(source_id, native_id)` 竞态错误；`SessionImportCoordinator` Per-Root Singleflight 将同源同根并发加载合并为 `1` 次平台加载 RPC 与最多 `1` 个 50-槽位名额占用，后入并发请求返回 `singleflightJoined = true` 与相同的 `targetId`；全树至多产生 `1` 个控制者，另一客户端收到一致控制快照并处于只读观察/非控状态。

### NSI-007 同接入来源多启动配置并发 `session.import` 与跨来源非法选区拒绝测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 的同一个 `source_id` 下注册两个不同启动配置入口（`Profile P1` 与 `Profile P2`）并关联有效工作区：（1）通过 `P1` 与 `P2` 对同一 `source_id + native_session_id` 在加载屏障下并发发起 `session.import`；（2）在 `P1` 加载激活后由 `P2` 再次调用 `session.import`；（3）负向与跨来源对照：传入不属于声明 `source_id` 的工作区/配置组合调用 `session.import`，并另建独立 `source_id_2` 测试相同短原生 ID 的独立协调。
- 预期结果：组（1）（2）同 `source_id` 下不同启动配置入口统一按 `(source_id, native_session_id)` 协调唯一平台归属，至多占用 `1` 个 50-槽位名额且至多存在 `1` 个平台写入进程；组（3）非法或跨来源工作区/配置选区被 `validate_source_selection` 拒绝并返回 `"invalid_selection"`，而两个不同显式 `source_id` 各自独立管理同名短 ID，不自动跨来源合并。

### NSI-008 无标准重放仅支持 `session/resume`（`resume_only`）纳管、快照保留与缺口诚实标注测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上配置仅支持 `session/resume` 不支持 `standard_replay`（`!standard_replay && resume`）的受控 ACP peer：（A）预先在 `transcript-cache.sqlite3` 写入 2 轮已观测展示快照后由外部模拟未观测追加对话；（B）无既有本地展示快照。分别对（A）（B）以 `takeControl: true` 发起 `session.import`，随后由控权客户端提交一条新用户输入并捕获发送给 ACP peer 的全部请求载荷，检查返回字段、展示快照与新轮次衔接。
- 预期结果：组（A）（B）均允许显式纳管建立平台执行归属，返回 `loadState = "loaded_resume_only"` 与 `historyGap = true`；组（A）返回 `syncOutcome = "snapshot_preserved_with_gap"` 且完整保留既有 2 轮快照而不编造缺失前文，组（B）返回 `syncOutcome = "cache_uninitialized"`；控权端发送新输入后节点仅向 peer 发送原生 `session/resume` 与本次新输入（严禁将快照文本拼回模型 Prompt 冒充上下文），且后续交互复用唯一平台归属。

### NSI-009 释放资源后外部 CLI 续写并重新 `session.import` 的快照代际刷新与无伪造事实测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上分别对（1）支持 `standard_replay` 的 peer 与（2）`resume_only` peer 完成首次纳管与 2 轮平台对话后，调用 `native.release.register` + `native.release` 释放平台资源；随后绕过节点由外部模拟 CLI 对同一原生会话续写第 3、4 轮对话（含工具调用输出），再返回平台对该 `source_id + native_session_id` 重新发起 `session.import`，检查 `transcript-cache.sqlite3` 快照代际与 `node.sqlite3` 平台表（请求登记、队列、审批与审计）。
- 预期结果：组（1）重新纳管按同一原生身份恢复并等待重放写库完成，返回 `loadState = "loaded_replayable"`、`syncOutcome = "snapshot_resynced"`、`historyGap = false`，在 `transcript-cache.sqlite3` 生成涵盖全部 4 轮外部增量的新快照代际覆盖旧快照，且 `node.sqlite3` 中零新增伪造的平台 `Run`、队列指令或审批记录；组（2）`resume_only` 重新纳管返回 `loadState = "loaded_resume_only"`、`syncOutcome = "snapshot_preserved_with_gap"`、`historyGap = true`，如实标注外部变更缺口而不伪造增量快照。

### NSI-010 子目标直接 `session.import`、建边落库刷新与 50 槽位主树容量/控制继承测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上验证两类子目标纳管路径：（1）主根会话 `R1` 已加载并由客户端 A 持控（`controlEpoch = "1"`），peer 发出 `subagent_update` 建立 `R1 -> C1` 后立即（在异步建边观察未落盘前）直接对子会话 `C1` 调用 `session.import`（包含 50 槽位仅余 `0` 空闲名额的边界验证）；（2）构造根已被删除、父子血缘缺失/断链或跨树/跨来源的未验证子目标直接调用 `session.import`，随后在拒绝后调用无需加载的目录与状态查询接口。
- 预期结果：组（1）`app/src/application/native_dispatch/source_tree.rs` 调用 `flush_source_tree_observations` 等待在途异步建边落盘后核验根树，合法子目标 `C1` 复用根 `R1` 的 50-槽位名额（名额占用增量为 `0`），`SessionImportOutcome` 返回 `isChild = true`、`parentTargetId` 与 `rootTargetId`，并完整继承主根控制权（`controllerClientId = A`、`controlEpoch = "1"`）；组（2）异常子目标均被拒绝实际加载并精确返回 `"session_tree_unverified"`（零槽位消耗与零进程拉起），同时保留无需加载且有权的查询能力。

### NSI-011 结构化外部写入占用检测、禁止误标不可恢复与锁解除后重导成功测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上分别挂载（A）初始化声明标准占用检测能力（`occupancy_detection = true`）且已缓存前序有效快照的受控 ACP peer，令其对加载 RPC 返回结构化外部写入占用错误（`occupied: true`）；（B）未声明外部占用检测能力（`occupancy_detection = false`）的正常可恢复 peer。对组（A）执行 `session.import` 后检查错误码、既有展示快照与 `remote_missing` / `native_recovery_state` 状态；随后解除 peer 外部占用锁再次发起 `session.import`；并对组（B）发起 `session.import` 检查 `concurrencyAdvisory`。
- 预期结果：组（A）外部占用期间 `session.import` 拒绝纳管并返回 `"external_session_occupied"`，绝不强行改写原生状态、绝不标记会话为 `NativeUnrecoverable`（`is_remote_missing == false`）且不清除既有展示快照；外部占用锁清除后再次发起 `session.import` 成功恢复并刷新快照，响应携带 `concurrencyAdvisory = "occupancy_detection_available"`；组（B）成功响应准确携带 `concurrencyAdvisory = "no_occupancy_detection"`，不虚报存在外部占用检测。

### NSI-012 加载后 Phase 2 失败回滚协调所有权释放与关闭未确认收敛测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上针对 `SessionImportCoordinator` Phase 2（原生加载已成功之后、快照同步/控制权/审计收尾前）注入故障触发两类分支：（1）Phase 2 失败且底层资源关闭可正常确认；（2）Phase 2 失败且对端阻塞关闭确认（关闭超时/未确认）；检查失败期间的协调占位、50 主会话名额计数、`capacity_closed` + `release_installed_target` + `SessionControlCoordinator::clear_on_capacity_closed` 执行状态、外部原生文件存续，以及分支（1）重试与分支（2）关闭阻塞解除后的收敛状态。
- 预期结果：分支（1）当前协调所有者保留占位直到确认完成 `capacity_closed`、`release_installed_target` 与 `SessionControlCoordinator::clear_on_capacity_closed` 归零运行期控制权并归还 50-槽位名额后返回明确失败，绝不遗留无人管理资源，后续重试可正常成功；分支（2）关闭未确认时协调器精确返回 `"import_cleanup_unconfirmed"` 并持续保留容量与协调占位以防孤儿进程/容量错账，直到关闭收敛后释放；两分支均绝不删除外部原生历史。

### NSI-013 Web 纳管协议/视图/控制器 Vitest 单测与真实 Edge 浏览器时间线 DOM 回归测试

- 用例级别：L5
- 操作步骤：创建并运行 `clients/web/tests/native-import.test.ts` 与全量 `npm run check:web`，测试 `clients/web/src/management/session-protocol/import.ts`、`clients/web/src/management/native-import-view.ts`、`clients/web/src/workbench/native-import-controller.ts` 与 `clients/web/src/management/error-messages.ts`（覆盖只读浏览 vs 显式纳管及可选初始控制权勾选、他人持控时保留只读提示且不夺权、`!capabilities.list` 受限边界展示与按 `sourceId + nativeSessionId` 导入表单、`historyGap` 缺口提示、`concurrencyAdvisory` 提示、`external_session_occupied` / `pure_memory_unimportable` / `import_cleanup_unconfirmed` 中文错误映射及恶意 HTML 字符串转义）；随后运行真实 Edge 浏览器时间线 DOM 回归 `node clients/web/qa/timeline/browser.mjs`。
- 预期结果：`clients/web/tests/native-import.test.ts` 与 `npm run check:web`（`tsc --noEmit`、Vitest 全量测试、`vite build`）全部以退出码 `0` 通过；`clients/web/qa/timeline/browser.mjs` 回归在真实 Edge 浏览器中全部通过且零 `pageerror` 与零外部网络请求；所有不可信文本仅经 `textContent` 安全呈现、零脚本注入执行。

### NSI-014 受控双浏览器真实 `acp-remote.exe` 与内嵌生产 Web 端到端全链路验收

- 用例级别：L6
- 操作步骤：基于真实构建产出的 `acp-remote.exe`（内嵌生产静态 Web 资源）运行集成验收 `app/tests/native_session_import_e2e_acceptance.rs`（驱动两个独立无痕 Edge 浏览器 `Client A` 与 `Client B`、受控 ACP peer 与 Windows Job Object）：（1）`Client A` 先只读浏览外部原生会话验证写操作拦截，再通过 UI 发起 `session.import`（启用初始接管控制权）并成功发送新输入；（2）`Client B` 接入同一共享视图并由双端演练并发导入同一未加载目标，验证至多一次加载与他人持控时不夺权；（3）测试无 `session/list`（`!capabilities.list`）按来源和原生 ID 显式导入，以及 `resume_only` 保留快照与外部缺口提示；（4）释放资源后由外部模拟 CLI 追加轮次，再经平台 UI 重新 `session.import` 刷新最新快照；（5）端到端演练外部写入占用拒绝（`"external_session_occupied"` 后解锁成功）与加载后故障回滚（`"import_cleanup_unconfirmed"` / 释放清理）路径；最后停止节点并核查控制台错误、临时目录与 Job Object。
- 预期结果：真实 `acp-remote.exe` + 生产静态 Web + 双 Edge 浏览器端到端全部链路验证通过，双端控制台与 `pageerror` 数为 `0`，UI 完整区分浏览、显式纳管、客户端控制权、历史缺口与占用检测状态；测试退出后 Windows Job Object 校验 `ActiveProcesses == 0`，端口释放且临时 `data_dir` 完整删除。

### NSI-015 隔离 `CODEX_HOME` 真实 Codex CLI 端到端实测与凭据零泄漏探针

- 用例级别：L6
- 操作步骤：参照 `app/tests/agent_session_tree_e2e_acceptance.rs` 的 `prepare_isolated_codex` / `verify_ast016_no_secret_leaks` 与 Windows Job Object 机制，仅复制认证所需 `auth.json` 与脱敏 `config.toml` 至独立临时 `CODEX_HOME`，驱动真实 `acp-remote.exe`、内嵌生产 Web 与本机真实 Codex CLI / `@agentclientprotocol/codex-acp`：（1）先以独立真实 Codex CLI 在隔离 `CODEX_HOME` 创建多轮原生会话并退出，再在真实 Web 端浏览并通过 `session.import`（含 `takeControl: true`）显式纳管该原生会话并继续一轮对话；（2）通过平台释放资源后再次以独立真实 Codex CLI 续写该原生会话并退出，随后返回平台重新 `session.import` 验证最新快照代际刷新；（3）实测检验本地 `@agentclientprotocol/codex-acp` 是否支持标准外部占用检测信号（若缺失真实 Codex 环境/有效凭据或本地 `@agentclientprotocol/codex-acp` 不支持外部占用检测等特定能力，则按规则如实记录已测真实子项与 `not-run` 原因，绝不以受控 peer 替代）；（4）扫描节点 stdout/stderr、`node.sqlite3`、`transcript-cache.sqlite3`、审计记录与管理错误载荷，验证 `auth.json` 凭据零泄漏并检查 Job Object 进程归零。
- 预期结果：真实外部创建 -> 平台显式纳管接续 -> 释放后外部续写 -> 平台重导刷新链路在真实 Codex CLI 与生产 Web 端验证通过（若缺少本地可用 Codex 环境/凭据或上游版本未提供特定能力如外部占用协议信号，则对应子项如实记为 `not-run` 并附实测版本证据）；`auth.json` 敏感凭据扫描命中次数严格为 `0`（零泄漏至日志、错误响应或展示快照）；测试退出后 Windows Job Object `ActiveProcesses == 0` 且临时 `CODEX_HOME` 与 `data_dir` 完全清理。
