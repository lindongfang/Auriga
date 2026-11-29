# Tests: 外部原生会话显式纳管（deliver-native-session-import）

本文件为变更 `deliver-native-session-import` 的独立编码前验收测试规格，依据 [OpenSpec 规范](specs/native-session-import/spec.md) 与 [设计文档](design.md) 编写，覆盖只读浏览与显式 `session.import` 分离、无 `session/list` 回退、同来源跨配置 Per-Root 单飞与写事务幂等、V1 `loadSession` 与 `resume_only` 缺口保留、外部续写重导快照代际同步、子目标主树继承、结构化外部写入占用识别、加载后失败四步确认释放回滚、Schema 15 → 16 增量受管根迁移、Web 分层与行预算约束及双浏览器/隔离 `CODEX_HOME` 端到端闭环。

## 共用执行条件与真实边界

- 唯一用例编号前缀：`NSI-001` 至 `NSI-015`，不与既有长期套件或活跃变更重号；`NSI-001` 与 `NSI-002` 为全部需求共用的工程构建、Schema/依赖守卫与 Web 分层结构门禁；本变更全部场景均可通过单测、静态/协议探针、真实 WSS 集成、Vitest 与 Edge 浏览器端到端验证，不设 `LX` 用例。
- 隔离运行环境与端口：每个 Rust WSS 集成测试与 E2E 用例必须使用独立临时 `data_dir`（同时隔离存放 `node.sqlite3` 与 `transcript-cache.sqlite3`）、操作系统动态分配的环回端口（`127.0.0.1:0`）、受控临时工作区及独立无痕浏览器上下文；严禁读取或修改用户本机真实默认数据目录、真实 `node.sqlite3`/`transcript-cache.sqlite3`、真实 `~/.codex`/`~/.pi` 原生会话或生产凭据。
- Windows 子进程树清理基线：凡启动 `acp-remote.exe`、受控 ACP 测试 peer、Edge 浏览器或真实 Codex CLI / `@agentclientprotocol/codex-acp` 的测试，均必须纳入 Windows Job Object（参考 `app/tests/session_control_e2e_acceptance.rs` 与 `app/tests/agent_session_tree_e2e_acceptance.rs` 中的 `AstProcessJob` 与 RAII 清理守卫）并在停机时调用 `TranscriptCacheStore::shutdown()`，断言退出前确认 `ActiveProcesses == 0`、端口释放且临时目录可无锁移除。
- 受控 ACP peer 与真实隔离 `CODEX_HOME` 边界：受控 ACP peer（测试自有 Node.js 替身）仅用于精确验证平台协议与状态机合同（含 `occupancy_detection`、结构化占用 `RemoteError`、V1 `loadSession`、无 `session/list`、`resume_only`、`pure_memory` 及加载后四步回滚故障注入），不得冒充真实 Codex Harness 通过证据；`NSI-015` 必须驱动独立临时 `CODEX_HOME`（仅复制认证所需 `auth.json` 与脱敏 `config.toml`）下的真实 Codex CLI 与 `@agentclientprotocol/codex-acp`，若本机缺少可用 Codex 可执行文件/认证凭据或本地 `@agentclientprotocol/codex-acp` 版本未实现外部占用检测等特定能力，则如实记录已测真实子项与具体 `not-run` 原因，严禁用模拟替身顶替签署通过。
- Schema 增量迁移与受保护前端夹具红线：`node.sqlite3` 仅允许 Schema 15 → 16 严格增量迁移（在 `app/src/session_storage/native_import_schema.rs` 新增严格表 `node_imported_native_roots` 并将 `app/src/storage.rs` `SCHEMA_VERSION` 推进至 `16`），严禁改动 Schema 1..15 任何既有历史表结构或行数据，不新增私有 `.jsonl` 读取器或拷贝动作；`clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护前端夹具文件必须保持字节与 SHA-256 摘要零改动。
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

### NSI-001 全仓工程构建、规格合规与 Schema 15→16 增量迁移/依赖守卫验证

- 用例级别：L5
- 操作步骤：在干净本地工作区依次执行 `npm run check`（涵盖 `npm run check:spec`、`npm run check:web`、`npm run check:rust`）、`npm run build:rust` 与 `git diff --check`；运行 `app/src/session_storage/tests.rs` 中的 `v15 -> v16` 增量迁移数据保留测试与迁移事务故障回滚测试；核对 `app/Cargo.toml`、`app/Cargo.lock`、`clients/web/package.json`、`app/src/storage.rs` 与 `app/src/session_storage/{schema.rs,native_import_schema.rs}` 差异及初始化/迁移后 `node.sqlite3` 的 `sqlite_master`、`pragma_table_list` 与 `PRAGMA foreign_key_check`。
- 预期结果：`npm run check`、`npm run build:rust` 与 `git diff --check` 全部以退出码 `0` 通过；`clients/web/package.json` 保持零运行时 `dependencies` 且无未经审查的 Rust 外部依赖或锁文件漂移；`SCHEMA_VERSION` 升至 `16`，相较 Schema 15 仅增量新增严格表 `node_imported_native_roots`（通过 `native_import_schema::validate` 校验无影子对象/额外索引/触发器与外键完整性），Schema 1..15 全部历史表结构与迁移前既有行数据 100% 零改动保留，且迁移事务中途故障可完整回滚至 v15 无残留对象。

### NSI-002 Web 分层 DAG、零 HTML 注入、文件行数预算与受保护夹具静态检查

- 用例级别：L5
- 操作步骤：在仓库根目录运行结构校验探针 `testing/probes/deliver-native-session-import/web-structure.py`（基于 `testing/probes/deliver-agent-session-tree/web-structure.py` 扩展，并以 `6bd3e713` 作为受控文件的 `git diff` 基准），检查 `clients/web/src/` 下 Layer 0（`views/*`、`protocol/*`）→ Layer 1（`pairing/*`、`management/*`，含 `management/session-protocol/import.ts` 与 `management/native-import-view.ts`）→ Layer 2（`workbench/*`，含 `workbench/native-import-controller.ts`）→ Layer 3（`main.ts`）导入方向、禁用 DOM HTML 注入 API（`innerHTML`、`outerHTML`、`insertAdjacentHTML`）、逐文件行数上限、`management/session-protocol.ts` 仅含 `+export` 增量、`shared-view-controller.ts` 未被修改、`source-session-controller.ts` 与 `management-workbench.ts` 相对 `6bd3e713` 的增量行数，并逐文件比对 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护夹具字节与 SHA-256。
- 预期结果：全模块依赖图强连通环与跨层反向依赖数均为 `0`；全源码零 `innerHTML`、`outerHTML`、`insertAdjacentHTML` 调用；相对基准 `6bd3e713`，`shared-view-controller.ts` 保持零改动（`<= 650` 行），`management/session-protocol.ts <= 120` 行且增量仅含 `+export `，`source-session-controller.ts` 与 `management-workbench.ts` 各自净增/变更均 `<= 10` 行且总量 `<= 650` 行，`main.ts <= 250` 行，所有 `workbench/*.ts`、`management/session-protocol/*.ts`、`management/native-import-view.ts` 与 `management/source-session-view.ts` 均 `<= 650` 行；`FIXTURE-SHA256.md` 6 个受保护夹具文件字节大小与 SHA-256 摘要 100% 保持不变。

### NSI-003 ACP 能力声明、结构化占用全链透传、V1 `loadSession`、原子无主申领与 `session.import` 闭集线缆单测

- 用例级别：L5
- 操作步骤：执行 Rust 单元与 Web 协议测试校验以下契约：（1）`app/src/adapters/acp/model.rs` 与 `strategy.rs` 对 `Capabilities.occupancy_detection` 解析（仅在初始化能力明确声明标准化占用检测字段时置 `true`，否则为 `false`）；（2）`app/src/adapters/acp/transport.rs` / `transport/reader.rs` `Response::RemoteError { code, occupied }`（仅 `-32042` 或 `error.data.occupied == true` / `reason` 属闭集枚举时置 `occupied = true`，不做文案猜测），并验证全部模式匹配端（`source_sessions.rs`、`shared_view_read.rs`、`native_dispatch.rs`、`native_views/replay.rs`）与 `observation.rs` / `runtime.rs` `LifecycleResponseValue::Error { code, occupied }` → `source.rs` / `read_source.rs` 全链编译及语义（占用错误映射为 `DispatchError::ExternalSessionOccupied` 与 `NativeProtocolFailure::ExternalSessionOccupied`，且跳过 `observer.on_resume_rejected` 与 `remote_missing_keys.push`）；（3）`Strategy::load_for_execution`（`strategy.rs` / `native_dispatch.rs::reserve_resume`）在 `Version::V2` 发 `session/resume`、在 `Version::V1 && !resume && standard_replay` 发 `session/load` 绑定 `RequestKind::Resume` → `Response::Resumed`、在 `Version::V1 && resume` 发 `session/resume`，以及 `!capabilities.list` 允许按显式 ID 加载；（4）`app/src/application/session_control.rs` `SessionControlCoordinator::claim_if_uncontrolled` 传入预先确立的 `root_target_id` 在无主与他控状态下的原子行为；（5）`app/src/management_ws/{session_protocol.rs,session_commands.rs}` 与 `clients/web/src/management/{session-protocol/wire-codec.ts,session-protocol/import.ts,protocol.ts,error-messages.ts}` 对闭集 `session.import` 请求（6 字段 `SourceLaunchSelectionInput` + `nativeSessionId` + 可选 `takeControl`）、`SessionImportOutcome`（含 `parentTargetId: string | null` 与严格 7 字段 `SessionControlSnapshot`，不得出现 `controlState` 等多余字段）及 4 个新错误码（`"external_session_occupied"`、`"pure_memory_unimportable"`、`"import_cleanup_unconfirmed"`、`"invalid_selection"`）的校验。
- 预期结果：`Capabilities.occupancy_detection` 仅在显式标准声明时为 `true`；`RemoteError { code, occupied }` 通过 `LifecycleResponseValue::Error { code, occupied }` 全链无损透传且所有匹配点编译与语义零回归，占用错误精确映射为 `ExternalSessionOccupied` 而不触发 `on_resume_rejected` 或写入 `remote_missing_keys`（非占用拒收仍保持原语义）；`Strategy::load_for_execution` 正确路由 `V1` `loadSession` 与 `V2` `session/resume`；`claim_if_uncontrolled` 仅在 `controller_client_id.is_none()` 时原子写入 `root_target_id`、授予控制权并递增 `control_epoch` 再发射事件，已有他控时原封保留；`session.import` 闭集解析器严格校验 6 字段 `SourceLaunchSelectionInput` 与 7 字段 `SessionControlSnapshot`（拒绝 `controlState` 或任意未知字段），合法载荷与 4 新错误码在 Rust 与 Web 间 100% 往返一致。

### NSI-004 只读浏览与显式 `session.import` 分离及既有控制权保护测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（真实 HTTPS/WSS + `node.sqlite3` + `transcript-cache.sqlite3` + 受控 ACP peer）上预置外部原生会话 S1，并在受控隔离沙盒内放置未授权访问哨兵 `.jsonl` 文件；依次执行：（1）客户端 A 对 S1 执行只读浏览（分别覆盖命中本地快照离线查看与无快照只读重放预览），检查 `node_imported_native_roots` 与控制快照，并尝试未纳管/未持控提交 `input.register` 或审批；（2）客户端 A 调用 `session.import`（`takeControl: false`）后再尝试 `input.register`，接着通过 `session.import`（`takeControl: true`）或 `session.control.takeover` 取得控制权并提交新输入；（3）在客户端 A 持有 S1 控制权期间，客户端 B 浏览 S1 并带 `takeControl: true` 发起 `session.import`；核查私有 `.jsonl` 文件访问计数与目录扫描情况。
- 预期结果：步骤（1）只读浏览不触发 `session.import`、不写入 `node_imported_native_roots`、不授予写控制权（`controllerClientId = null`、`controlEpoch = "0"`），写操作与批准均被拦截（`session_not_controlled`）；步骤（2）`session.import(takeControl: false)` 登记目标与 `node_imported_native_roots` 纳管根但保持无主只读态，待无主下带 `takeControl: true`（原子预填 `root_target_id`）或显式 `takeover` 授予控制权后方可执行写操作；步骤（3）客户端 B 传入 `takeControl: true` 的 `session.import` 返回最新目标与客户端 A 的 7 字段 `SessionControlSnapshot`，严禁抢占客户端 A 的活跃控制权；全过程零读取、零拷贝或解析私有 `.jsonl` 文件。

### NSI-005 无 `session/list`（`!capabilities.list`）回退按标识导入与零名额 `probe_source_read` 拒绝 `pure_memory` 测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上挂载两类未声明 `session/list`（`capabilities.list = false`）的受控 ACP peer（并在受控环境变量设置模拟 `CODEX_HOME`/`PI_HOME` 私有会话目录哨兵）：（A）支持 `standard_replay`（覆盖 V1 `loadSession` 与 V2 `session/resume`）或 `resume_only` 的无列表来源；（B）既无 `standard_replay` 也无 `resume` 的 `pure_memory` 来源。分别测试目录/来源列表请求与显式传入 6 字段 `SourceLaunchSelectionInput + nativeSessionId` 调用 `session.import`，重点核查组（B）在 `probe_source_read` 预检阶段的 `session.capacity.inspect` 占用数、`product_targets` / `node_imported_native_roots` 行数、错误码与私有目录访问记录。
- 预期结果：对无列表来源请求列表发现返回明确的受限提示边界（`unsupported_capability`）且不扫描 `CODEX_HOME` 等私有目录伪造列表；组（A）通过显式 6 字段 `selection + nativeSessionId` 发起 `session.import` 成功建立平台执行归属并返回对应 `loadState`；组（B）Phase 1 预检通过零名额 `probe_source_read`（仅运行到 ACP `initialize`）识别 `pure_memory` 后立即拒绝 `session.import` 并精确返回 `"pure_memory_unimportable"`，全过程 `50` 槽位容量占用增量严格为 `0`、零写入 `product_targets` / `node_imported_native_roots`，且零扫描厂商私有目录。

### NSI-006 双可信客户端并发 `session.import` 的写事务幂等（含 `TargetEvidence` 同步）与 Per-Root 单飞协调测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（真实 HTTPS/WSS + `node.sqlite3`）上配对可信客户端 A 与 B，在目标原生会话 `(source_id, native_session_id)` 尚未写入 `product_targets` 与 `node_imported_native_roots` 时于受控 ACP peer 首次加载 RPC 前设置同步屏障（`loadBarrier`），令客户端 A 与 B 同时并发调用 `session.import`（分别测试双方均传 `takeControl: true` 及一方 `true` 一方 `false` 的交错组合），释放屏障后检查 `product_targets` / `node_imported_native_roots` / `node_catalog_commands` 账证一致（含 `register_target_inner` 幂等命中时的 `TargetEvidence` 同步）、peer 日志中的执行加载 RPC 次数与重放 RPC 次数（`NodeNativeViewsService::sync_imported_replay`）、`session.capacity.inspect` 槽位占用、`singleflightJoined` 标志及双端控制快照。
- 预期结果：`app/src/session_storage/node_configuration/management.rs::register_target_inner` 在 `BEGIN IMMEDIATE` 写事务内查重复用并校验一致 `workspace_id`，并发抢先插入命中时同步更新 `op.set_effect(TargetEvidence)` 为实际 `target_id`（零 `UNIQUE(source_id, native_id)` 失败或目录账证不一致），`product_targets` 与 `node_imported_native_roots` 各仅产生 1 条唯一记录；`SessionImportCoordinator` Per-Root Singleflight 将同源同根并发加载合并为至多 `1` 次平台执行加载 RPC（`session/resume` 或 V1 `session/load`）与至多 `<= 1` 次展示快照重放同步（`NodeNativeViewsService::sync_imported_replay`），至多占用 `1` 个 50-槽位名额；后入并发等待者返回 `singleflightJoined = true` 与相同的 `targetId`；全树至多 `1` 个客户端取得初始控制权，另一客户端收到一致的 7 字段控制快照且保持只读/非控状态。

### NSI-007 同接入来源多启动配置并发 `session.import`（`node_target_launch_selection` 复用）与跨来源/工作区冲突拒绝测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 的同一个 `source_id` 下注册两个不同启动配置入口（`Profile P1` 与 `Profile P2`）并关联工作区 `W1`（另建工作区 `W2` 与独立 `source_id_2`）：（1）在 `(source_id, native_session_id)` 尚无 `node_target_launch_selection` 时通过 `P1` 与 `P2` 在加载屏障下并发发起 `session.import`；（2）在 `P1` 已提交 `target.bind` 并激活活跃 `SourceSlot` 后，由 `P2` 再次调用 `session.import`；（3）负向与跨来源对照：传入不属于声明 `source_id` 的无效/跨来源 6 字段 `SourceLaunchSelectionInput` 调用 `session.import`；对已存在绑定到 `W1` 的同 `(source_id, native_session_id)` 改传另一工作区 `W2` 发起 `session.import`；并在 `source_id_2` 测试相同短原生 ID 的独立协调。
- 预期结果：组（1）（2）同 `source_id` 首次导入自动提交一次 `target.bind` 写入 `node_target_launch_selection` 打通 `SELECT_CONFIGURATION`；第二配置 `P2` 复用既有 `target_id` 与既定 `target.bind`（绝不重复提交 `target.bind` 触发 `CatalogError::Conflict`），且复用已有协调归属而不启动第二个 `SourceSlot` 或第二个平台写入进程，50-槽位占用至多 `1` 槽；组（3）非法或跨来源 6 字段 `SourceLaunchSelectionInput` 被拒绝并返回 `"invalid_selection"`，已绑定目标的工作区冲突被拒绝并返回 `"request_conflict"`，而不同 `source_id_2` 各自独立管理同名短 ID、互不自动合并。

### NSI-008 无标准重放仅支持 `session/resume`（`resume_only`）纳管、快照保留与缺口诚实标注测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上配置仅支持 `session/resume` 不支持 `standard_replay`（`!standard_replay && resume`）的受控 ACP peer：（A）预先在 `transcript-cache.sqlite3` 写入 2 轮已观测展示快照后由外部模拟未观测追加对话；（B）无既有本地展示快照。分别对（A）（B）以 `takeControl: true` 发起 `session.import`，随后由控权客户端提交一条新用户输入并捕获发送给 ACP peer 的全部请求载荷，检查返回字段、展示快照与新轮次衔接。
- 预期结果：组（A）（B）均允许显式纳管建立平台执行归属与 `node_imported_native_roots` 根记录，返回 `loadState = "loaded_resume_only"` 与 `historyGap = true`；组（A）跳过强制重放，返回 `syncOutcome = "snapshot_preserved_with_gap"` 且完整保留既有 2 轮快照而不编造缺失前文，组（B）返回 `syncOutcome = "cache_uninitialized"`；控权端发送新输入后节点仅向 peer 发送原生 `session/resume` 与本次新输入（严禁将快照文本拼回模型 Prompt 冒充上下文），且后续交互复用唯一平台归属。

### NSI-009 释放资源后外部 CLI 续写并重新 `session.import` 的快照代际刷新与无伪造事实测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上分别对（1）支持 `standard_replay` 的 peer（覆盖 V2 `session/resume` + `replayFrom` 与 V1 `session/load`）与（2）`resume_only` peer 完成首次纳管与 2 轮平台对话后，调用 `native.release.register` + `native.release` 释放平台资源；随后绕过节点由外部模拟 CLI 对同一原生会话续写第 3、4 轮对话（含工具调用输出），再返回平台对该 `source_id + native_session_id` 重新发起 `session.import`，检查 `transcript-cache.sqlite3` 快照代际与 `node.sqlite3` 平台表（请求登记、队列、审批与审计）。
- 预期结果：组（1）重新纳管按同一原生身份恢复并通过 `NodeNativeViewsService::sync_imported_replay` 触发重放且等待 `wait_pending_replay_persist` / `notify_synced_rebound` 完成写库，返回 `loadState = "loaded_replayable"`、`syncOutcome = "snapshot_resynced"`、`historyGap = false`，在 `transcript-cache.sqlite3` 生成涵盖全部 4 轮外部增量的新快照代际覆盖旧快照，且 `node.sqlite3` 中零新增伪造的平台 `Run`、队列指令或审批记录；组（2）`resume_only` 重新纳管返回 `loadState = "loaded_resume_only"`、`syncOutcome = "snapshot_preserved_with_gap"`、`historyGap = true`，如实标注外部变更缺口而不伪造增量快照。

### NSI-010 子目标直接 `session.import`、建边落库刷新与 50 槽位主树容量/控制继承及未确认创建冲突测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上验证两类子目标纳管路径：（1）主根会话 `R1` 已加载并由客户端 A 持控（`controlEpoch = "1"`），peer 发出 `subagent_update` 建立 `R1 -> C1` 后立即（在异步建边观察未落盘前）直接对子会话 `C1` 调用 `session.import`（包含 50 槽位仅余 `0` 空闲名额的边界验证）；（2）构造根已被删除、父子血缘缺失/断链、跨树/跨来源的未验证子目标，以及尚处于 `create_operation IS NOT NULL AND root_verified = 0` 的未确认平台创建目标分别调用 `session.import`，并在拒绝后调用无需加载的目录与状态查询接口。
- 预期结果：组（1）`app/src/application/native_dispatch/source_tree.rs` 调用 `flush_source_tree_observations` 等待在途异步建边落盘后核验统一根谓词（`node_session_capacity(root_verified=1)` 或 `node_imported_native_roots`），合法子目标 `C1` 复用根 `R1` 的 50-槽位名额（名额占用增量为 `0` 且绝不将子会话写入 `node_imported_native_roots`），`SessionImportOutcome` 返回 `isChild = true`、`parentTargetId`（直属父 ID）与 `rootTargetId`，并完整继承主根控制权（`controllerClientId = A`、`controlEpoch = "1"`）；组（2）异常子目标及未确认创建冲突目标均被拒绝实际加载并精确返回 `"session_tree_unverified"`（零槽位消耗与零进程拉起），同时保留无需加载且有权的查询能力。

### NSI-011 结构化外部写入占用检测、禁止误标不可恢复与锁解除后重导成功测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上分别挂载（A）初始化声明标准占用检测能力（`occupancy_detection = true`）且已缓存前序有效快照的受控 ACP peer，令其对加载 RPC 返回结构化外部写入占用错误（`-32042` 或 `data.occupied: true` / `data.reason = "session_occupied"`）；（B）未声明外部占用检测能力（`occupancy_detection = false`）的正常可恢复 peer。对组（A）执行 `session.import` 后检查错误码、既有展示快照、`remote_missing` / `native_recovery_state` 状态及 `node_imported_native_roots`；随后解除 peer 外部占用锁再次发起 `session.import`；并对组（B）发起 `session.import` 检查 `concurrencyAdvisory`。
- 预期结果：组（A）外部占用期间 `session.import` 拒绝纳管并返回 `"external_session_occupied"`，绝不强行改写原生状态、绝不标记会话为 `NativeUnrecoverable`（`is_remote_missing == false`，未调用 `on_resume_rejected`）且不清除既有展示快照；外部占用锁清除后再次发起 `session.import` 成功恢复并刷新快照，响应携带 `concurrencyAdvisory = "occupancy_detection_available"`；组（B）成功响应准确携带 `concurrencyAdvisory = "no_occupancy_detection"`，不虚报存在外部占用检测。

### NSI-012 加载后 Phase 2 失败四步回滚序、无 `close` 独享/共享收敛与已加载会话防误杀测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime` 上验证四组加载后 Phase 2（原生加载已成功之后、快照同步/控制权/审计收尾前）失败与取消分支：（1）对此前未加载目标在新建立原生资源后注入 Phase 2 故障（分别覆盖 `capabilities.close == true` 与 `!capabilities.close` 独享整源 `SourceSlot` 两条路径）；（2）在 `!capabilities.close` 且同一 `SourceSlot` 正共享运行另一健康兄弟会话时注入 Phase 2 故障，以及对 `capabilities.close == true` 注入关闭写屏障/超时（关闭未确认）；（3）在分支（1）四步回滚完成并删除本次暂存的 `node_imported_native_roots` 后，立即对同一目标再次发起 `session.import`；（4）在目标已被既有加载会话健康持有的前提下，对后续汇入或重导入请求注入 Phase 2 失败/取消。核查四步执行顺序、`node_session_capacity`（`physically_closed` / `released`）、`node_native_resource_bindings`、`session.capacity.inspect` `occupied` 计数、`SessionControlCoordinator::clear_on_capacity_closed` 与外部原生历史文件。
- 预期结果：分支（1）严格按四步顺序执行：① `release_installed_target`（或 `!capabilities.close` 独享整源 `close_source_for_rollback` 停机并置 `lifecycle = 'closed'/'released'`；若仅占容量则 `close_capacity_only`）→ ② `join_capacity_reads` → ③ `capacity_closed`（`physically_closed = 1` 并调用 `SessionControlCoordinator::clear_on_capacity_closed` 归零控制权）→ ④ `release_rolled_back_import_capacity`（在 `BEGIN IMMEDIATE` 内二次核实 `physically_closed = 1` 且无活跃 `node_native_resource_bindings` 后才置 `released = 1`）并清除本次暂存 `node_imported_native_roots` 行；分支（2）共享 `!capabilities.close` 源或关闭未确认时，绝不误杀兄弟会话或伪造 `released = 1`，精确返回 `"import_cleanup_unconfirmed"` 并保守维持占位；分支（3）回滚收敛后 `50` 槽位 `occupied` 真实回落且立即重试 `session.import` 无 `Conflict` 通过 `reserve_capacity` 并成功完成纳管；分支（4）原有已加载会话、容量槽位与活跃控制权丝毫不受干扰、绝不被误拆；全过程绝不删除外部原生历史。

### NSI-013 Web 纳管协议/视图/控制器 Vitest 单测与真实 Edge 浏览器时间线 DOM 回归测试

- 用例级别：L5
- 操作步骤：创建并运行 `clients/web/tests/native-import.test.ts` 与全量 `npm run check:web`，测试 `clients/web/src/management/session-protocol/import.ts`（复用 6 字段 `sourceSelection`、7 字段 `parseSessionControlSnapshot` 及 `parentTargetId: string | null`）、`clients/web/src/management/native-import-view.ts`、`clients/web/src/workbench/native-import-controller.ts` 与 `clients/web/src/management/{protocol.ts,error-messages.ts}`（覆盖只读浏览 vs 显式纳管及可选初始控制权勾选、他人持控时由 `controllerClientId !== null` 派生只读提示且不夺权、`!capabilities.list` 受限边界展示与按 `sourceId + nativeSessionId` 导入表单、`historyGap` 缺口提示、`concurrencyAdvisory` 提示、`"external_session_occupied"` / `"pure_memory_unimportable"` / `"import_cleanup_unconfirmed"` / `"invalid_selection"` 中文错误映射及恶意 HTML 字符串转义）；随后运行真实 Edge 浏览器时间线 DOM 回归 `node clients/web/qa/timeline/browser.mjs`。
- 预期结果：`clients/web/tests/native-import.test.ts` 与 `npm run check:web`（`tsc --noEmit`、Vitest 全量测试、`vite build`）全部以退出码 `0` 通过；`clients/web/qa/timeline/browser.mjs` 回归在真实 Edge 浏览器中全部通过且零 `pageerror` 与零外部网络请求；所有不可信文本仅经 `textContent` 安全呈现、零脚本注入执行。

### NSI-014 受控双浏览器真实 `acp-remote.exe` 与内嵌生产 Web 端到端全链路验收

- 用例级别：L6
- 操作步骤：基于真实构建产出的 `acp-remote.exe`（内嵌生产静态 Web 资源）运行集成验收 `app/tests/native_session_import_e2e_acceptance.rs`（驱动两个独立无痕 Edge 浏览器 `Client A` 与 `Client B`、受控 ACP peer 与 Windows Job Object）：（1）`Client A` 先只读浏览外部原生会话验证写操作拦截，再通过 UI 发起 `session.import`（启用初始接管控制权）并成功发送新输入；（2）`Client B` 接入同一共享视图并由双端演练并发导入同一未加载目标，验证至多一次加载与他人持控时不夺权；（3）测试无 `session/list`（`!capabilities.list`）按来源和原生 ID 显式导入，以及 `resume_only` 保留快照与外部缺口提示；（4）释放资源后由外部模拟 CLI 追加轮次，再经平台 UI 重新 `session.import` 刷新最新快照；（5）端到端演练外部写入占用拒绝（`"external_session_occupied"` 后解锁成功）与加载后故障回滚（`50` 名额归还重导及共享/未确认回滚返回 `"import_cleanup_unconfirmed"`）路径；最后停止节点并核查控制台错误、临时目录与 Job Object。
- 预期结果：真实 `acp-remote.exe` + 生产静态 Web + 双 Edge 浏览器端到端全部链路验证通过，双端控制台与 `pageerror` 数为 `0`，UI 完整区分浏览、显式纳管、客户端控制权、历史缺口与占用检测状态；测试退出后 Windows Job Object 校验 `ActiveProcesses == 0`，端口释放且临时 `data_dir` 完整删除。

### NSI-015 隔离 `CODEX_HOME` 真实 Codex CLI 端到端实测与凭据零泄漏探针

- 用例级别：L6
- 操作步骤：参照 `app/tests/agent_session_tree_e2e_acceptance.rs` 的 `prepare_isolated_codex` / `verify_ast016_no_secret_leaks` 与 Windows Job Object 机制，仅复制认证所需 `auth.json` 与脱敏 `config.toml` 至独立临时 `CODEX_HOME`，驱动真实 `acp-remote.exe`、内嵌生产 Web 与本机真实 Codex CLI / `@agentclientprotocol/codex-acp`：（1）先以独立真实 Codex CLI 在隔离 `CODEX_HOME` 创建多轮原生会话并退出，再在真实 Web 端浏览并通过 `session.import`（含 `takeControl: true`）显式纳管该原生会话并继续一轮对话；（2）通过平台释放资源后再次以独立真实 Codex CLI 续写该原生会话并退出，随后返回平台重新 `session.import` 验证最新快照代际刷新；（3）实测检验本地 `@agentclientprotocol/codex-acp` 是否支持标准外部占用检测信号（若缺失真实 Codex 环境/有效凭据或本地 `@agentclientprotocol/codex-acp` 不支持外部占用检测等特定能力，则按规则如实记录已测真实子项与 `not-run` 原因，绝不以受控 peer 替代）；（4）扫描节点 stdout/stderr、`node.sqlite3`、`transcript-cache.sqlite3`、审计记录与管理错误载荷，验证 `auth.json` 凭据零泄漏并检查 Job Object 进程归零。
- 预期结果：真实外部创建 -> 平台显式纳管接续 -> 释放后外部续写 -> 平台重导刷新链路在真实 Codex CLI 与生产 Web 端验证通过（若缺少本地可用 Codex 环境/凭据或上游版本未提供特定能力如外部占用协议信号，则对应子项如实记为 `not-run` 并附实测版本证据）；`auth.json` 敏感凭据扫描命中次数严格为 `0`（零泄漏至日志、错误响应或展示快照）；测试退出后 Windows Job Object `ActiveProcesses == 0` 且临时 `CODEX_HOME` 与 `data_dir` 完全清理。
