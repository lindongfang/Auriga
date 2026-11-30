# Tests: 交付原生会话删除与自有缓存清理（deliver-session-data-lifecycle）

本文件为变更 `deliver-session-data-lifecycle` 的独立编码前验收测试规格，依据 [OpenSpec 规范](specs/session-data-lifecycle/spec.md) 与 [设计文档](design.md) 编写，覆盖 ACP 原生删除三态能力与范围守卫、单会话控制权删除冻结与只读拒绝、固定范围级联授权与外部新增重确认、前置协调与运行中释放保护、确认删除同步擦除展示快照与重复重试幂等、交付未知与前后存储故障防补发、外部删除后显式同步与 `STC-008` 兼容回归、平台拥有缓存与临时上传隔离回收、最小不含正文审计与预算限流、SQLite Schema 16 → 17 增量迁移及元数据墓碑安全清理、Web 分层预算与双浏览器/真实 `codex-acp` / `pi-acp` 能力实测闭环。

## 共用执行条件与真实边界

- 唯一用例编号前缀：`SDL-001` 至 `SDL-015`，不与既有长期套件或活跃变更重号；`SDL-001` 与 `SDL-002` 为全部需求共用的工程构建、Schema/依赖守卫与 Web 分层结构门禁；本变更全部场景均可通过单元测试、静态/协议探针、真实 WSS 集成、Vitest 与 Edge 浏览器端到端验证，不设 `LX` 用例。
- 隔离运行环境与端口：每个 Rust WSS 集成测试（`session_data_lifecycle_wss_cases`）与 E2E 用例（`session_data_lifecycle_e2e_acceptance`）必须使用独立临时 `data_dir`（同时隔离存放 `node.sqlite3` 与 `transcript-cache.sqlite3`）、操作系统动态分配的环回端口（`127.0.0.1:0`）、受控临时工作区及独立无痕浏览器上下文；严禁读取或修改用户本机真实默认数据目录、真实 `node.sqlite3`/`transcript-cache.sqlite3`、真实 `~/.codex`/`~/.pi` 原生会话或生产凭据。
- Windows 子进程树清理基线：凡启动 `acp-remote.exe`、受控 ACP 测试 peer、Edge 浏览器或真实 `codex-acp` / `pi-acp` 的测试，均必须纳入 Windows Job Object（参考 `app/tests/session_control_e2e_acceptance.rs` 与 `app/tests/agent_session_tree_e2e_acceptance.rs` 中的 `AstProcessJob` 与 RAII 清理守卫）并在停机时调用 `TranscriptCacheStore::shutdown()`，退出前必须实测确认 `ActiveProcesses == 0`、端口释放且临时目录可无锁完整移除。
- 受控 ACP peer 与真实 Harness 能力观测边界：受控 ACP peer（测试自有 Node.js 替身）仅用于精确验证平台协议与状态机合同（含 `VerifiedFixedScope`、`Unsupported`、`UnverifiedScope`、`-32043`/`data.scopeChanged`、`-32004`/`data.notFound`、`dispatch_unknown` 超时断连、运行中释放失败及四步协调故障注入），绝不冒充真实 Harness 删除通过证据；`SDL-015` 必须驱动独立隔离环境下的本机真实 `codex-acp` 与 `pi-acp` 观测握手能力，如实核验当前真实版本仅声明 `"delete": {}`（缺固定范围守卫）从而被平台判定为 `UnverifiedScope` 并禁用删除入口，若本机缺失某个可观测适配器或认证环境则如实记对应真实观测子项为 `not-run` 与具体原因，绝不以受控替身顶替。
- SQLite Schema 16 → 17 与受保护前端夹具红线：`node.sqlite3` 仅允许 Schema 16 → 17 严格增量迁移（在 `app/src/session_storage/data_lifecycle_schema.rs` 新增严格表 `node_session_delete_operations`、`node_session_delete_audit` 与 `node_retired_request_identities` 并将 `app/src/storage.rs` `SCHEMA_VERSION` 推进至 `17`），严禁改动 Schema 1..16 任何既有历史表结构或行数据；元数据清理绝不删除 `clients`、`node_meta`、`node_state`、`security_audit` 或破坏 `node_session_automatic_releases` 重启校验锚点；`clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护前端夹具文件必须保持字节与 SHA-256 摘要零改动。
- 证据输出目录：`testing/runs/deliver-session-data-lifecycle/`（由本地测试脚本生成，属 `.gitignore` 忽略目录；受跟踪文档统一仅使用行内代码反引号路径提及，严禁建立 Markdown 超链接指向被忽略目录）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-data-lifecycle/spec.md | 只提供显式原生删除 | 原生删除不支持 | SDL-003、SDL-004、SDL-014 |
| specs/session-data-lifecycle/spec.md | 只提供显式原生删除 | 只读客户端尝试删除他人控制中的活跃会话 | SDL-003、SDL-005、SDL-014、SDL-015 |
| specs/session-data-lifecycle/spec.md | 只提供显式原生删除 | 父删除影响子会话 | SDL-006、SDL-014、SDL-015 |
| specs/session-data-lifecycle/spec.md | 删除授权绑定固定范围 | 确认后外部新增子会话 | SDL-006、SDL-014、SDL-015 |
| specs/session-data-lifecycle/spec.md | 删除授权绑定固定范围 | 查询后仍可能扩大级联范围 | SDL-003、SDL-004、SDL-014、SDL-015 |
| specs/session-data-lifecycle/spec.md | 协调成功后删除 | 运行中释放失败 | SDL-007、SDL-015 |
| specs/session-data-lifecycle/spec.md | 结果、展示快照擦除与重复请求 | 确认删除同步擦除展示快照与重复重试幂等 | SDL-008、SDL-015 |
| specs/session-data-lifecycle/spec.md | 结果、展示快照擦除与重复请求 | 删除结果已清理 | SDL-013 |
| specs/session-data-lifecycle/spec.md | 结果、展示快照擦除与重复请求 | 删除交付未知 | SDL-008 |
| specs/session-data-lifecycle/spec.md | 结果、展示快照擦除与重复请求 | 删除前后发生管理存储故障 | SDL-009 |
| specs/session-data-lifecycle/spec.md | 结果、展示快照擦除与重复请求 | 外部客户端删除后显式同步 | SDL-010、SDL-015 |
| specs/session-data-lifecycle/spec.md | 仅清理平台拥有缓存 | 展示快照到期淘汰不影响原生会话与共享附件 | SDL-011 |
| specs/session-data-lifecycle/spec.md | 最小删除审计 | 删除后查审计 | SDL-012、SDL-014、SDL-015 |
| specs/session-data-lifecycle/spec.md | 管理记录清理不改变请求资格 | 清理与旧请求重试并发 | SDL-013 |
| specs/session-data-lifecycle/spec.md | 管理记录清理不改变请求资格 | 清理候选尚有核验责任 | SDL-013 |

## Cases

### SDL-001 全仓工程构建、规格合规与 Schema 16→17 增量迁移及重启锚点保留守卫

- 用例级别：L1/L2
- 操作步骤：在干净本地工作区依次执行 `npm run check`（涵盖 `npm run check:spec`、`npm run check:web`、`npm run check:rust`）、`npm run build:rust` 与 `git diff --check`；运行 `app/src/session_storage/` 迁移单测覆盖 `v16 -> v17` 增量建表、迁移前既有行数据与外键锚点（含 `node_session_automatic_releases`、`clients`、`security_audit`）保留、迁移事务中途注入故障回滚以及 `validate_empty_identity`（`current >= 17`）；核对 `app/Cargo.toml`、`app/Cargo.lock`、`clients/web/package.json`、`app/src/storage.rs` 与 `app/src/session_storage/{schema.rs,data_lifecycle_schema.rs}` 差异及迁移后 `node.sqlite3` 的 `sqlite_master`、`pragma_table_list` 与 `PRAGMA foreign_key_check`。
- 预期结果：`npm run check`、`npm run build:rust` 与 `git diff --check` 全部以退出码 `0` 通过；`clients/web/package.json` 保持零运行时 `dependencies` 且无未经审查的 Rust 外部依赖或锁文件漂移；`SCHEMA_VERSION` 升至 `17`，相较 Schema 16 仅增量新增严格表 `node_session_delete_operations`、`node_session_delete_audit`（含 `node_session_delete_audit_expiry` 索引及 `retain_until_ms - recorded_at_ms >= 2592000000` 检查约束）与 `node_retired_request_identities`，Schema 1..16 全部历史表结构与迁移前既有行数据 100% 零改动保留，`node_session_automatic_releases` 重启校验完全通过，`PRAGMA foreign_key_check` 结果为空，且迁移中途故障可完整回滚至 v16 无残留影子对象。

### SDL-002 Web 分层 DAG、零 HTML 注入、文件行数预算与受保护浏览器夹具静态检查

- 用例级别：L1/L2
- 操作步骤：在仓库根目录运行结构校验探针 `python testing/probes/deliver-session-data-lifecycle/web-structure.py`（以 `4144a44f77e6c3bd82e1daf215b746d01e968bbb` 作为受控代码文件的 `git diff` 基准，其与最新规划 commit 之间仅含纯规划文档差异），检查 `clients/web/src/` 下 Layer 0（`views/*`、`protocol/*`）→ Layer 1（`pairing/*`、`management/*`，含 `management/session-protocol/lifecycle.ts` 与 `management/session-delete-view.ts`）→ Layer 2（`workbench/*`，含 `workbench/session-delete-controller.ts`）→ Layer 3（`main.ts`）导入方向、禁用 DOM HTML 注入 API（`innerHTML`、`outerHTML`、`insertAdjacentHTML`）、逐文件行数上限、`main.ts` 零改动、`management/session-protocol.ts` 仅含 `+export ` 增量、`workbench/shared-view-controller.ts`（处理 `native_session_not_found` 清空旧视图与 spec）、`workbench/management-workbench.ts`（接入 `SessionDeleteController`）及 `workbench/source-session-controller.ts`（零改动或轻量挂载）总行数，并逐文件比对 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护夹具字节长度与 SHA-256 摘要。
- 预期结果：全模块依赖图强连通环与跨层反向依赖数均为 `0`；全源码零 `innerHTML`、`outerHTML`、`insertAdjacentHTML` 调用；相对代码基准 `4144a44f77e6c3bd82e1daf215b746d01e968bbb`，`main.ts` 保持零改动（`<= 250` 行），`management/session-protocol.ts`（`<= 120` 行）增量仅含 `+export `，`workbench/shared-view-controller.ts`、`workbench/management-workbench.ts`、`workbench/source-session-controller.ts` 以及全部 `workbench/*.ts`、`management/session-protocol/*.ts`、`management/session-delete-view.ts` 均严格 `<= 650` 行；`FIXTURE-SHA256.md` 6 个受保护夹具文件字节长度与 SHA-256 摘要 100% 保持不变。

### SDL-003 ACP 删除三态能力解析、结构化错误透传、控制权删除冻结与 WSS 闭集线缆契约单测

- 用例级别：L3/L4
- 操作步骤：执行 Rust 单元与 Web 协议测试校验以下契约：（1）`app/src/adapters/acp/model.rs::Capabilities` 对 `delete` 与 `delete_scope_guard` 解析（分别测试 V1 `agentCapabilities.sessionCapabilities` 与 V2 `capabilities.session` 仅存在对象本身而无 `delete`、声明 `"delete": {}` 无范围守卫、以及显式声明 `scopeGuard: true` / `fixedScope: true` 三种载荷，验证 `NativeDeleteCapability` 精确映射为 `Unsupported`、`UnverifiedScope`、`VerifiedFixedScope`）；（2）`app/src/adapters/acp/transport.rs` / `transport/reader.rs` `Response::RemoteError` 对 `scope_changed`（`-32043` 或 `data.scopeChanged == true`）与 `not_found`（`-32004`、`data.notFound == true` 或 `-32602` 配合明确 not-found `reason`/`message`，且验证 `occupied == true` 时 `not_found` 严格为 `false`）的解析及全匹配点透传；（3）`app/src/application/session_control.rs` `begin_delete_freeze`、`complete_delete_freeze`、`abort_delete_freeze` 在有主/无主/epoch 不匹配及冻结期内对 `takeover`、`claim_initial`、`claim_if_uncontrolled`、`authorize_controlled`、`verify_input_consume`、`verify_approval_decide` 的拦截行为；（4）`app/src/management_ws/{session_protocol.rs,session_commands.rs}` 与 `clients/web/src/management/{session-protocol/lifecycle.ts,protocol.ts,error-messages.ts}` 对 5 个闭集 WSS action（`session.delete.preview`、`session.delete.execute`、`session.delete.status`、`session.delete.audit.list`、`lifecycle.maintenance.run`）及 6 个新错误码（`delete_scope_unverified`、`delete_scope_changed`、`delete_in_progress`、`delete_outcome_unknown`、`native_session_not_found`、`audit_storage_constrained`）的严格 `camelCase` 与 `DecimalU64` 编解码（拒绝多余未知字段与非法类型）。
- 预期结果：`Capabilities` 绝不因 `capabilities.session` 存在默认置 `delete = true`，`NativeDeleteCapability` 三态边界 100% 准确；`RemoteError` 的 `scope_changed` 与 `not_found` 仅在结构化条件命中时置位且 `occupied == true` 互斥保护生效；`SessionControlCoordinator` 删除冻结期间全部竞争控制与消费校验方法均被明确拒绝，完成后控制权归零；5 个新增 WSS action 与 6 个错误码在 Rust 与 Web 间严格闭集往返 100% 一致，任何未知字段或非法数值均确定性报错拒绝。

### SDL-004 原生删除不支持与范围守卫未验证拒绝及无隐藏功能验证

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（真实 HTTPS/WSS + `node.sqlite3` + `transcript-cache.sqlite3`，运行 `session_data_lifecycle_wss_cases`）上分别挂载（A）未声明原生删除能力（`NativeDeleteCapability::Unsupported`）的受控 ACP peer，与（B）声明 `"delete": {}` 但无固定范围守卫（`NativeDeleteCapability::UnverifiedScope`）的受控 ACP peer，且先在两类来源建立含本地展示快照的会话与沙盒私有 `.jsonl` 文件哨兵；客户端依次调用 `session.delete.preview`、`session.delete.execute`，并在组（B）构造“派发前二次查询子树结果与授权集合恰好一致、仅依赖平台输入冻结但 peer 未声明固定范围守卫”的对照；同时检索全部 WSS action 集合是否包含任何隐藏/取消隐藏接口。
- 预期结果：组（A）`session.delete.preview` 明确标注不可用，`session.delete.execute` 拒绝执行并精确返回 `"unsupported_capability"`；组（B）即使派发前查询集合一致且平台已冻结输入，`session.delete.execute` 仍确定性拒绝执行并返回 `"delete_scope_unverified"`，明确说明原生接口无法保证查询与删除之间不扩大级联范围；两组中受控 peer 收到的 `session/delete` RPC 次数严格为 `0`，本地 `transcript-cache.sqlite3` 展示快照与私有 `.jsonl` 哨兵文件字节完好无损，且节点不存在任何会话隐藏/取消隐藏接口。

### SDL-005 活跃主会话单会话控制权保护与删除冻结并发控制测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases` + 支持 `VerifiedFixedScope` 的受控 ACP peer）上配对客户端 A 与 B，分别执行：（1）客户端 A 接管主会话 S1 写控制权（`controlEpoch = "1"`）并维持活跃加载与运行任务，只读客户端 B 尝试调用 `session.delete.execute` 删除 S1，以及客户端 A 传入过期 `expectedControlEpoch = "0"` 发起删除，随后由客户端 B 调用 `session.delete.preview` 与 `session.control.inspect`（并核验既有 `session.control.changed` 广播）查明当前控制者；（2）主会话 S2 处于空闲未加载且无有效控制者（经 `expire_unloaded` 到期或初始无主）时，客户端 A 对 S2 发起删除并在协调屏障停留在 `deleting_operation` 冻结期内，并发测试：客户端 B 发起第二次 `session.delete.execute`、客户端 B 调用 `session.control.takeover`、客户端 A/B 提交 `input.register` 或审批决策；随后解除协调屏障完成 S2 删除。
- 预期结果：步骤（1）只读客户端 B 与携带过期 `expectedControlEpoch` 的请求均被确定性拒绝，`ok: false` 错误响应帧严格遵循 `parseCommandResult` 返回 `{ "code": "session_not_controlled" }`（`result: null`，不在错误帧内嵌快照）；随后 `session.delete.preview`（`ok: true` 结果中的 `control` 字段）、`session.control.inspect` 与 `session.control.changed` 广播精确指明当前持有控制权的客户端 A 7 字段 `SessionControlSnapshot`，S1 原生工作继续运行零中断、peer 收到 `session/delete` 次数为 `0`；步骤（2）无主空闲会话 S2 允许受信客户端 A 排他进入删除冻结，冻结期内客户端 B 二次删除精确返回 `"delete_in_progress"`，并发 `takeover`、输入消费与审批裁决均被冻结拦截，最终至多触发 1 次 `session/delete`。

### SDL-006 固定范围级联授权、外部新增子会话失效重确认与派发前 `scope_digest` 复核

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases` + `VerifiedFixedScope` 受控 ACP peer）上构造父会话 P 与已有子会话 C1，且设置“父删除固有级联子会话”的预览边界：（1）客户端以新 `requestId` 漏选确认级联子会话 `C1` 或传入不匹配 `scopeDigest` 发起 `session.delete.execute`；（2）客户端调用 `session.delete.preview` 取得 `[P, C1]` 与 `scopeDigest_1` 并提交合法授权；在 `flush_source_tree_observations` 复核前或派发屏障内，外部模拟新增子会话 C2（覆盖平台观察到新子边 `P -> C2` 以及 peer 对 `session/delete` 返回结构化 `-32043` / `data.scopeChanged: true` 两条路径）；（3）范围失效后用原 `requestId` 改传不同摘要重试，以及重新调用 `session.delete.preview` 取得 `[P, C1, C2]` 与 `scopeDigest_2` 后以新 `requestId` 提交确认。
- 预期结果：步骤（1）新 `requestId` 漏选确认级联子会话 `C1` 或摘要不符时精确拒绝并返回 `"delete_scope_changed"`（区别于同 `requestId` 携带不同摘要重试时的 `"request_conflict"`），不伪装为仅删父会话；步骤（2）外部新增 `C2` 导致派发前集合与 `scopeDigest_1` 不一致或 peer 返回 `scope_changed` 时，原授权立即置 `phase = 'scope_changed_rejected'` 并解除控制权冻结，返回 `"delete_scope_changed"`，绝不按旧授权继续派发或自动纳入 `C2`；步骤（3）原 `requestId` 在变更摘要后不再重放旧副作用（同 `requestId` 不同摘要拒为 `"request_conflict"`），重新预览返回完整 `[P, C1, C2]` 与 `scopeDigest_2` 并以新 `requestId` 确认后方可执行删除。

### SDL-007 删除前置执行协调停止、资源释放失败保护与共享未持 `close` 来源不误杀

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases`）上验证三组前置协调路径：（1）目标会话 P 正在执行长任务、持有待决审批、存在内存待发队列项与关联未完成上传（`input_upload`），发起 `session.delete.execute` 并对受控 peer 注入“运行中停止/释放超时或失败”故障；（2）在无 `session/close`（`!capabilities.close`）的同一共享 `SourceSlot` 上同时挂载目标会话 P 与健康兄弟会话 S_sibling（正运行活跃任务），对 P 发起 `session.delete.execute`；（3）对支持可控释放的会话 P（及未关闭子会话 C1）解除释放阻塞后发起 `session.delete.execute`。全程核查 `session/delete` 派发时机、队列/上传清理状态、`node_session_capacity`、S_sibling 存活状态及控制权冻结状态。
- 预期结果：组（1）释放失败时协调在 Step 5 终止，记录 `phase = 'failed_before_dispatch'` 并解除删除冻结，节点继续保持对运行中资源的管理与容量占用（`released = 0`），绝不报告删除完成，受控 peer 收到的 `session/delete` 次数严格为 `0`；组（2）共享 `!capabilities.close` 源因无法单独安全关闭 P 而不误杀兄弟会话，P 的删除失败退出并保留协调责任，兄弟会话 S_sibling 全程保持活跃且正常完成任务（零误杀）；组（3）仅在待发队列项与关联上传被清理、在途执行/审批已停止且 `release_installed_target` → `join_capacity_reads` → `capacity_closed` 全部确认释放后，才可靠进入 `dispatching` 派发 `session/delete`。

### SDL-008 原生确认删除同步擦除展示快照、重复请求幂等与删除交付未知不重发

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases` + `VerifiedFixedScope` 受控 ACP peer）上分别执行：（1）对已缓存包含高熵唯一特征字符串（如 `SDL_SECRET_MARKER_7E3A91`）多轮展示快照的父会话 P 及级联子会话 C1 完成协调并让受控 peer 确认 `session/delete` 成功，检查 `transcript-cache.sqlite3`（WAL Checkpoint 后二进制扫描与 SQL 查询）、内存 `AcpSourceViews` 活跃视图及 `session.control.changed` 广播；随后由原客户端使用相同 `(actorId, actorAuthGeneration, requestId, scopeTargets, scopeDigest)` 连续重试 2 次 `session.delete.execute`；（2）另建会话 P2，在 `phase = 'dispatching'` 写入 `node.sqlite3` 后，让受控 peer 吞掉响应触发超时/传输断连，随后分别测试同 `requestId` 重试以及依据能力核验结果。
- 预期结果：组（1）原生确认成功后 `node_session_delete_operations` 立即落盘 `phase = 'native_confirmed'`，`transcript-cache.sqlite3` 中 P 与 C1 的快照及分块数据被同步彻底擦除（盘内二进制扫描特征串命中数为 `0`），活跃 `AcpSourceViews` 已封存失效（`seal_target` + `clear_hybrid_preloaded`），控制权归零并广播 `session.control.changed`，`snapshot_purge_state = 'completed'`；后续同身份重试直接返回原删除事实，peer 收到的 `session/delete` 总次数严格保持为 `1`；组（2）超时/断连后立即落盘 `phase = 'dispatch_unknown'` 并精确返回 `"delete_outcome_unknown"`，绝不自动重发 `session/delete`（总派发次数保持 `1`），且绝不以清除本地展示快照伪装原生删除成功（P2 展示快照不被当作成功证据抹除）。

### SDL-009 删除前后发生核心管理存储故障隔离、局部快照/审计故障补偿与不补发原生删除

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases`）上通过 SQLite 故障触发器/可控存储钩子验证四类存储故障：（1）派发前核心管理存储失败：`accepted` 登记或 `phase = 'dispatching'` 提交事务失败；（2）派发确认后结果写入故障：受控 peer 已返回 `session/delete` 成功确认，注入 SQLite 故障使 `native_confirmed` 回写失败；（3）原生确认并写回 `native_confirmed` 后注入展示快照库写入锁/擦除失败故障，观察 `snapshot_purge_state` 与告警，随后解除快照库故障并调用 `lifecycle.maintenance.run`；（4）原生确认并写回 `native_confirmed` 后注入 `node_session_delete_audit` 写入/约束受限故障，观察 `audit_warning_code` 与返回值。
- 预期结果：组（1）派发前核心管理存储失败时立即中止，受控 peer 收到的 `session/delete` 次数严格为 `0`；组（2）原生确认后核心结果写回失败时，分别保留/明确报告已发生原生确认与结果保存故障，绝不因保存失败自动补发第二次 `session/delete`；组（3）快照擦除失败置 `snapshot_purge_state = 'failed_pending_retry'` 并发出明确告警而不补发 `session/delete`，待快照库恢复后通过 `lifecycle.maintenance.run` 成功补偿清除遗留快照并收敛至 `completed`；组（4）附加审计写入受限记录 `audit_warning_code` 告警而不推翻已确认的原生删除事实、不触发重试 `session/delete`。

### SDL-010 外部客户端删除后显式同步淘汰快照与 `STC-008` 非显式同步兼容回归

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases`）及 Web `SharedViewController` 上预设已缓存有效展示快照的会话 S1 与 S2：（1）外部 CLI 绕过平台直接删除原生会话 S1（受控 peer 在后续加载/同步返回结构化 `-32004`、`data.notFound == true` 或 `-32602` 配合明确 not-found reason，且 `occupied == false`），用户在平台触发显式原生同步刷新（`view.open` / `view.open_source` 且 `reason = "explicit_refresh"`）打开 S1，校验服务端返回与 Web 端 `SharedViewController` 处理状态，随后再次打开并尝试发送新输入；（2）对照验证 `STC-008` 兼容路径：对 S2 触发非显式同步常规执行恢复失败（`on_resume_rejected`）及常规非 `not_found` `RemoteError`，以及校验当 peer 返回 `occupied == true` 时对 `not_found` 标志的互斥处理。
- 预期结果：步骤（1）显式刷新收到 `not_found == true` 后服务端精确返回 `"native_session_not_found"`，立即调用 `purge_deleted_native_session` 淘汰 S1 在 `transcript-cache.sqlite3` 中的本地展示快照并封存失效离线/活跃共享视图；Web 端 `SharedViewController` 在 `ExplicitRefresh` 收到 `"native_session_not_found"` 时同步调用 `disposeSharedViews()` 与 `clearSharedSourceViewSpec()`，立即移除页面旧视图及 stale 状态，不在 UI 假装仍可恢复；步骤（2）非显式同步常规恢复拒绝仍按 `STC-008` 既定契约标记 `NativeUnrecoverable` 并保留只读展示快照（`STC-008` 零回归），且当 `occupied == true` 时 `not_found` 严格保持 `false`、绝不误删本地快照。

### SDL-011 展示快照 30 天 / 10 GiB 隔离淘汰、平台临时上传/草稿回收与原生数据/共享附件无损验证

- 用例级别：L3/L4
- 操作步骤：在隔离 `data_dir` 与受控 Harness 附件沙盒目录上执行：（1）使用可控时钟注入 `TranscriptCacheStore`，分别验证 30 天超期（`> 2_592_000_000 ms`）淘汰与超出 `10 GiB` 上限淘汰（同时覆盖存在活跃加载槽与活跃读租约的保护对象），并检查 Harness 侧原生会话文件、跨会话共享原生附件文件及受控 peer 是否收到任何 `session/delete`；（2）构造两个原生会话 S1 与 S2 共同引用沙盒内同一原生共享附件字节（`SHARED_ATTACHMENT_BLOB`），分别执行：① 淘汰 S1 展示快照；② 经平台授权对 S1 发起原生删除（peer 按原生语义仅删除 S1）；核查 S2 原生会话记录与共享附件文件内容；（3）测试 `app/src/node/input_upload.rs` 的 `release_after_guard`（核实键已被清理）与 `reclaim_idle_uploads(max_idle)`，覆盖带活跃读取引用（`uses > 0`）的平台临时上传与 `uses == 0` 超期未引用临时上传及 `CatalogBufferSlot` 草稿，并通过 `lifecycle.maintenance.run` (`scope = "uploads"` 与 `"transcript_cache"`) 触发验证。
- 预期结果：展示快照 30 天到期或 10 GiB 超限淘汰仅清理 `transcript-cache.sqlite3` 中无有效引用且非活跃加载的平台自有快照，零调用原生 `session/delete`、零触碰 Harness 原生会话与共享原生附件；S1 被淘汰或经平台原生删除后，未删会话 S2 的原生数据与 `SHARED_ATTACHMENT_BLOB` 字节 100% 完好无损；`release_after_guard` 不再残留已释放键，`reclaim_idle_uploads` 精确仅回收 `uses == 0` 的超期平台临时上传与草稿而完整保留仍在读取的缓冲。

### SDL-012 最小不含正文删除审计记录、敏感正文零保留与预算限流告警测试

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases`）上让会话 P（含高熵用户消息 `AUDIT_NO_USER_BODY_8811`、助手回复 `AUDIT_NO_ASSIST_BODY_7722`、工具输出 `AUDIT_NO_TOOL_BODY_6633` 及附件引用）及级联子会话 C1 由客户端 A 完成授权删除后：（1）分别由已授权客户端（A 及同节点受信审计查询端）与未授权/已撤销客户端调用 `session.delete.audit.list` 与 `session.delete.status`（覆盖 `cursor` 分页与 `limit` 边界）；（2）查询并全字段扫描 `node_session_delete_audit` 与 `node_session_delete_operations` 的全部列值（包含 `opaque_targets_json`、`scope_digest`、`request_digest`、`stage_outcome`、`retain_until_ms`）；（3）验证 `management_audit_budget` 三表（`node_management_audit`、`node_approval_audit`、`node_session_delete_audit`）联合 `AUDIT_LIMIT = 100_000` 容量清理：分别构造“存在已过 `retain_until_ms` 且 `retention_hold = 0` 行”与“三表合计数达到上限且全部带 `retention_hold = 1` 不可清理”两类场景。
- 预期结果：有权客户端通过 `session.delete.audit.list` 与 `session.delete.status` 准确获取操作者 `actor_id`、`source_id`、`root_target_id`、不透明目标集合、授权范围、请求摘要、`stage_outcome` 与分步结果（可清晰判断“谁在何时删了什么范围及结果”），未授权/已撤销客户端被明确拒绝；全表扫描 `AUDIT_NO_USER_BODY_8811`、`AUDIT_NO_ASSIST_BODY_7722`、`AUDIT_NO_TOOL_BODY_6633` 命中次数严格为 `0`（绝无法从审计恢复正文）；三表联合预算清理先释放到期无 hold 行，满额且全部带 `retention_hold = 1` 时明确返回 `audit_constrained = true` / `audit_storage_constrained` 告警而不静默丢弃受保护记录。

### SDL-013 核心管理元数据分离安全清理、墓碑拦截旧请求重放并发与核验责任/身份锚点保护

- 用例级别：L5
- 操作步骤：在隔离 `NodeRuntime`（`session_data_lifecycle_wss_cases` + 直接存储并发事务测试）上构造四组核心管理记录，并将保留期时钟推进至超越普通保留阈值（覆盖“30 天已过展示快照规则但管理未收敛”、“已过管理保留期且已收敛”、“已过管理保留期但仍处于活跃执行/审批交付待核验/`dispatch_unknown`/容量未释放”）：（1）验证展示快照库 30 天 / 10 GiB 规则不用于核心管理命令、审批或审计表清理；（2）对已过管理保留期且已彻底收敛的输入与删除记录，在 `prune_converged_metadata` `BEGIN IMMEDIATE` 事务屏障下并发向网关/存储提交对应旧 `(namespace, actor_id, actor_auth_generation, request_id)` 重试请求（分别覆盖清理前查询命中、事务提交并发竞争、以及清理彻底完成之后重试）；（3）对仍关联未完结执行、审批交付、`dispatch_unknown` 待核验或资源责任未结的超时候选记录运行清理器；（4）清理完成并触发 `lifecycle.maintenance.run` (`scope = "metadata"`) 后，核查 `clients`（含已配对和已撤销客户端）、`node_meta`、`node_state`、`security_audit` 与 `node_session_automatic_releases` 及其外键引用的根目标锚点行，并关闭重启 `NodeRuntime` 验证启动恢复与 `validate_empty_identity`。
- 预期结果：展示快照规则与管理清理严格解耦；并发清理与旧请求重试无论发生在清理前、事务并发窗口还是清理后，均**零派发副作用**（清理后通过 `node_retired_request_identities` 墓碑与 `retired = 1` 确定性返回 `RegistryError::Retired` / 拒绝旧身份，绝不因主/附表记录被清理而重新受理或自动换 ID 重发）；仍承担核验或资源责任的候选记录 100% 完整保留（不被年龄或容量淘汰）；`clients`、`node_meta`、`node_state`、`security_audit` 及 `node_session_automatic_releases` 引用锚点零误删，节点关闭并重启校验 100% 通过无任何启动异常或外键错误。

### SDL-014 Web 删除协议/视图/控制器 Vitest 单测与真实 Edge 浏览器时间线 DOM 回归测试

- 用例级别：L5
- 操作步骤：创建并运行 `clients/web/tests/session-delete.test.ts` 与全量 `npm run check:web`（`tsc --noEmit`、Vitest 全量测试、`vite build`），校验 `clients/web/src/management/session-protocol/lifecycle.ts`、`clients/web/src/management/session-delete-view.ts`、`clients/web/src/workbench/session-delete-controller.ts` 与 `clients/web/src/management/{protocol.ts,error-messages.ts}`：覆盖无原生删除或 `UnverifiedScope` 时禁用删除入口并展示明确说明、绝无“隐藏会话”按钮、他人控制活跃会话时禁用/拒绝对话提示当前控制者客户端、含级联子会话的固定范围与摘要预览确认弹窗、收到 `delete_scope_changed` 时自动失效旧确认并重拉预览、`delete_outcome_unknown` / `native_session_not_found` / `audit_storage_constrained` 中文错误映射、审计面板展示最小非正文审计列表以及不可信字符串（`<script>`/`onerror`）仅通过 `textContent` 安全渲染；随后运行真实 Edge 浏览器时间线 DOM 回归 `node clients/web/qa/timeline/browser.mjs`。
- 预期结果：`clients/web/tests/session-delete.test.ts` 与 `npm run check:web` 全部以退出码 `0` 通过；`clients/web/qa/timeline/browser.mjs` 在真实 Edge 浏览器中全部通过且零 `pageerror` 与零外部网络请求；所有不可信字符串零脚本注入执行，UI 绝不出现隐藏会话入口或仅删快照冒充原生删除的误导文案。

### SDL-015 受控双浏览器真实 `acp-remote.exe` 端到端闭环、真实 `codex-acp`/`pi-acp` 握手能力实测与 Windows 进程树/凭据零泄漏验证

- 用例级别：L6
- 操作步骤：基于真实构建产出的 `acp-remote.exe`（内嵌生产静态 Web 资源）运行端到端集成验收 `cargo test --manifest-path app/Cargo.toml --test session_data_lifecycle_e2e_acceptance`（驱动两个独立无痕 Edge 浏览器 `Client A` 与 `Client B`、受控 `VerifiedFixedScope` ACP peer 与 Windows Job Object）：（1）`Client A` 持控活跃会话 S1 时，`Client B` 尝试触发删除验证 UI 与服务端拒绝并提示 `Client A`；（2）针对存在级联子会话的父会话 P，演练预览固定范围、确认后外部新增子会话导致旧授权失效（`delete_scope_changed`）并重新预览确认；（3）演练目标仍在执行释放失败保留管理责任，释放障碍解除后再次删除确认成功、观察页面展示快照与内存视图立即清空、同请求重试幂等以及通过面板查询 `session.delete.audit.list` 无正文审计；（4）外部模拟删除后在 UI 触发显式刷新同步消除旧快照，随后触发 `lifecycle.maintenance.run` 并重启 `acp-remote.exe` 验证 `node_session_automatic_releases` 与 `clients`/`security_audit` 完整；（5）在独立隔离环境（参照 `app/tests/codex_acp_probe.rs` 与 `testing/probes/pi-harness/`）驱动本机真实 `codex-acp` 与 `pi-acp` 执行 ACP 握手观测 `delete` / `delete_scope_guard` 实际能力声明并核对平台将其映射为 `UnverifiedScope`（如本机缺少某适配器可执行文件或有效环境则如实记对应真实观测子项为 `not-run` 与原因，绝不以受控 peer 顶替）；（6）扫描节点 stdout/stderr、`node.sqlite3`、`transcript-cache.sqlite3`、审计记录与响应载荷验证敏感凭据零泄漏，并检查 Job Object。
- 预期结果：真实 `acp-remote.exe` + 内嵌生产 Web + 双 Edge 浏览器端到端全部受控链路验证通过，双端控制台与 `pageerror` 数为 `0`，节点重启校验正常且核心身份/撤销/启动锚点零损失；本机真实 `codex-acp` / `pi-acp` 握手能力观测报告准确记录真实版本声明（若无固定范围守卫则平台实测禁用删除并返回 `delete_scope_unverified`，缺失本地环境则如实记 `not-run`）；敏感凭据扫描命中次数严格为 `0`；测试退出后 Windows Job Object 校验 `ActiveProcesses == 0`、端口释放且临时 `data_dir` 完整删除。
