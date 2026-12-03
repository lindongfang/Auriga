# Tests: M2-1 多端协同、两级有界幂等、严格权限审批与临时 Blob 租约旁路

## 共用执行条件与真实边界

- **隔离临时数据目录、日志目录与独立连接通道**：所有涉及 `SqliteControlStore`、`TranscriptStore` 与 `HeadlessHost` 的用例均在独立随机临时目录（隔离 `--data-dir`、`--log-dir`、隔离临时工作区及对应测试通道端点）中运行，严禁读写用户本机应用数据目录、生产 `control.db`/`transcript.db` 或真实 `~/.codex` 会话历史。
- **跨进程交互式模拟 ACP 审批子进程与内存替身边界**：控制面与协议层单测（`SESS-*`、`APPR-001`~`APPR-003`、`CSTR-005`~`CSTR-006`）使用可控内存替身（`FakeHarnessPort`、`InMemoryControlStore`、`FakeBlobLeasePort` 等）隔离验证状态机与并发时序；宿主端到端闭环（`DAEM-008`、`DAEM-009`）装配真实 `SqliteControlStore`（`control.db`）、真实 `TranscriptStore`（`transcript.db`、`blobs/`）、`HostHarnessAdapter`、`HostBlobLeaseAdapter` 及仓库内确定性交互式模拟 ACP stdio 子进程桩（不调用真实外部模型网络服务，不伪造 `LX`）。
- **受管进程树与临时资源清理**：每条用例结束、超时或断言失败后，须按序关闭所有测试连接、释放阻塞门闩、触发确定性停机或强杀回收受管 ACP 子进程及全部孙进程并释放 `host.lock`，最后清理临时目录；原始测试日志保存于被 `.gitignore` 忽略的 `testing/runs/m2-collab-idempotency-approvals/` 目录（本文档仅以反引号文本提及）。
- **权威 `clientId` 与测试隔离边界**：测试客户端一律不得自报伪造 `clientId`；多连接并发协同、抢批与幂等隔离通过同时装配进程内 `LocalOwner` 连接与由 `TrustGate` 预授权签发不同 `device_id` `ConnectionGrant` 的多个 `RemoteClient` 连接驱动。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | 严格权限审批与临时 Blob 租约强类型指令契约 | 新增指令、审批卡载荷序列化及 TypeScript 契约同步验证 | PROT-009、PROT-010 |
| specs/control-store/spec.md | 控制面数据库 v2 在线迁移、持久幂等表与审批审计端口 | v1 控制面库升级 v2 及持久幂等与审批审计存储一致性 | CSTR-005、CSTR-006 |
| specs/session-execution/spec.md | `(clientId, requestId)` 两级有界幂等、在途防重与设备撤销主动断连 | 两级有界幂等在途合并、同键异参冲突与设备撤销主动断开 | SESS-007、SESS-008 |
| specs/session-execution/spec.md | 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入 | 多连接免顶号排队执行、动态 Watch 推送与非法附件拦截 | SESS-009、SESS-010 |
| specs/session-transcript/spec.md | 上行临时 `Blob` 单附件硬上限、归属原子转正与孤儿清理 | 临时 Blob 超上限拒绝、防覆写冲突、原子转正与幂等清理边界 | TRNS-006、TRNS-007 |
| specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 多端并发抢批先到唯一生效、原样透传 optionId 与伪造选项拒绝 | APPR-001 |
| specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 会话取消或宿主停机时未决审批自动失败关闭 | APPR-002 |
| specs/permission-approvals/spec.md | 审批来源最小审计持久化与敏感正文脱敏 | 审批裁决先落库最小审计且绝不含敏感正文 | APPR-003 |
| specs/host-daemon/spec.md | 宿主多端协同、持久化跨重启幂等与严格审批端到端闭环 | 宿主装配下的多客户端协同、跨重启持久幂等与严格审批闭环 | DAEM-008、DAEM-009 |

## Cases

### PROT-009 新增审批与临时 Blob 指令、载荷往返及 v1 样本兼容性

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 执行单元测试与样本回归（`cargo test -p auriga-contract --locked`）：① 构造并序列化/反序列化 `CommandPayload::ApprovalDecide`（分别覆盖选定自定义 `optionId` 与取消裁决）、`CommandPayload::BlobLeaseRelease` 及对应 `CommandResponse` 变体，核对 `action` 判别字段与属性命名风格；② 构造含多个自定义 `optionId`（含原始 JSON 字面量 `option_id_raw_json` 与完整 `raw_json` 扩展字段）的 `PermissionOptionWire` 与 `TimelineItemKind::ApprovalCard`（分别覆盖 `is_complete: false` 待决与 `is_complete: true` 终态），以及缺失 `queuedInputs` 与 `approvalCard` 字段的既有 v1 `SessionSummary` / `TimelineDelta` JSON 样本执行编解码往返与向后兼容反序列化；③ 读取 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量样本执行往返校验，同时核查 `crates/contract/Cargo.toml` 中未引入任何新增外部运行时依赖（仅保留既有 `serde` 与 `serde_json` 用于 `codec` 同步编解码，公开 DTO 字段不含 `serde_json::value::RawValue`）。
- 预期结果：所有新增指令与响应均精确按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返编解码，`PermissionOptionWire` 完整保留原始 `option_id_raw_json` 词法与 `raw_json` 扩展载荷；缺少新字段的旧版 v1 样本零破坏解码并回填默认值；`wire_samples.json` 全部样本解析通过，`auriga-contract` 保持零新增外部运行时依赖且公开 DTO 零 `RawValue` 暴露。

### PROT-010 TypeScript 契约同步漂移检测与强类型端口正反校验

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked` 验证 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源一致性；随后在 `clients/tests/contract-types.test.ts` 中补充覆盖 `approval_decide` 与 `blob_lease_release` 的 `SessionTransportPort.sendCommand` 正向强类型调用、带审批卡 `TimelineDelta` 与 `SessionSummary.queuedInputs` 类型推导，以及至少一组带有 `// @ts-expect-error` 的负向不匹配参数/响应断言，最后执行 `npm run check:web`。
- 预期结果：`ts_bindings` 漂移检测测试通过退出码为 `0`；`contract.ts` 精确包含 `approval_decide`、`blob_lease_release`、`PermissionOptionWire`、`ApprovalCardPayload` 与 `queuedInputs` 定义；`npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 与边界测试）全绿通过，负向 `// @ts-expect-error` 未触发 TS2578 未使用指令报错。

### CSTR-005 控制面库 v1 在线备份升级 v2、失败回滚与高版本拒启

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录使用显式 SQLite DDL 准备带有真实 `workspaces` 与 `sessions` 数据的真实 `v1`（`PRAGMA user_version = 1`）`control.db`：① 调用 `SqliteControlStore::open` 触发内置迁移升级至 `v2`，检查同目录 `backups/` 生成的在线备份副本是否可用独立只读 SQLite 打开且保留迁移前 `v1` 表结构与数据，核对升级后主库 `PRAGMA user_version`、`workspaces`/`sessions` 既有记录及新建 `command_idempotency`、`approval_audit` 表与唯一/复合索引；② 另取真实 `v1` 副本通过 `open_with_migrations` 注入含部分 DDL 副作用后失败的 `v2` 迁移步骤，验证回滚结果；③ 对空目录全新创建 `control.db` 调用 `SqliteControlStore::open` 核验初始 `user_version == 2`、4 张表均存在且 `backups/` 未生成多余初始备份；④ 将一个 `control.db` 的 `PRAGMA user_version` 设为 `99` 并关闭连接计算字节级 SHA-256，调用 `SqliteControlStore::open` 后再次计算 SHA-256 并检查目录辅助文件，最后关闭所有存储并清理临时目录。
- 预期结果：① 在线备份文件完整可独立读取，主库在单事务内原子升级至 `user_version == 2`，原有工作区与会话记录零丢失且 `command_idempotency`、`approval_audit` 结构与索引完整；② 失败迁移整体回滚，主库 `user_version` 维持 `1`、无半成品表残留且保留备份文件，明确返回 `ControlStoreInitError::MigrationFailed`；③ 全新空库直接初始化至 `v2` 全部 4 张表且无多余备份；④ 高版本库返回 `ControlStoreInitError::IncompatibleNewerSchema` 且文件字节级 SHA-256 零改写、无残留 `-wal`/`-shm` 或多余备份。

### CSTR-006 持久幂等窗口裁剪与审批最小审计在内存替身与 SQLite 间的一致性

- 用例级别：L3/L4/L5
- 操作步骤：在隔离临时目录同时实例化 `InMemoryControlStore` 与 `SqliteControlStore`（v2），以相同操作序列与受控逻辑时钟 `now_ms` 驱动两者：① 写入一条 `(client_id, request_id, fingerprint_a, outcome_a, t0)` 持久幂等记录，依次在窗口内校验同键同参重放、同键不同 `fingerprint_b` 冲突，以及将时钟推进超过 24 小时窗口（及构造单 `client_id` 写入超过 512 条记录）后校验窗口静默淘汰行为；② 调用 `record_approval_audit` 写入带 `(session_id, approval_id, decision, selected_option_id, source_channel, source_actor, decided_at_ms)` 的最小审计记录并查询核对字段，随后以相同 `(session_id, approval_id)` 再次调用 `record_approval_audit` 触发唯一约束碰撞，最后停机清理临时目录。
- 预期结果：`InMemoryControlStore` 与 `SqliteControlStore` 的 `readiness().schema_version` 均等于 `2`，在同键同参重放一致返回 `outcome_a`、同键异参返回冲突错、超 24 小时或超 512 条旧记录被静默淘汰允许重新执行，以及首次审批审计落盘后同 `(session_id, approval_id)` 重复写入确定性拒绝冲突等方面语义完全一致。

### SESS-007 两级有界幂等、权威 clientId 隔离与在途并发防重合并

- 用例级别：L3/L5
- 操作步骤：在 `crates/control-plane` 测试中构造挂载 `FakeHarnessPort`（支持手动挂起/放行 `create_session` / `prompt`）与可注入故障的 `ControlStore` 的 `ControlPlaneApp`，经 `ingress::serve_connection` 与 `TrustGate` 建立 `LocalOwner` 与已配对 `RemoteClient` 连接：① 配置 `FakeHarnessPort` 挂起 `SessionCreate`，在同一 `LocalOwner` 连接上并发发送两条携带完全相同 `(request_id, params)` 的 `SessionCreate` 请求（同时覆盖高并发 `join!` 竞争同步占位路径），随后放行 Harness 并比对两条返回结果；② 使用同一 `request_id` 但不同工作区/标题参数再发送一次 `SessionCreate`；③ 由另一次配对的 `RemoteClient`（不同权威 `client_id`）使用相同 `request_id` 发送 `SessionCreate`；④ 发送超过内存有界 LRU 容量（128 条）的 `Ephemeral` 指令（`HostStatus`、`BlobLeaseRelease`），校验最旧键被淘汰且 `ControlStore` 持久幂等表未写入任何 `Ephemeral` 记录；⑤ 注入 `ControlStore` 瞬态 `InternalUnavailable` 错误测试失败后，关闭故障开关再用同一 `request_id` 与参数重试，完成后关闭任务。
- 预期结果：① 并发同键同参 `SessionCreate` 仅向 `FakeHarnessPort` 派发 `1` 次实际执行，两条在途请求合并等待并收到字节语义完全一致的 `CommandOutcome::Ok`；② 同 `clientId` 同 `requestId` 异参请求立即返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`；③ 不同权威 `clientId` 连接复用相同 `requestId` 各自独立执行互不串扰；④ `Ephemeral` 指令仅走容量 128 的内存 LRU 去重而不落持久表；⑤ 瞬态 `InternalUnavailable` 失败不写持久幂等与内存 LRU 缓存，后续同键合法重试正常成功。

### SESS-008 设备撤销与重配对推进代际时连接注册表主动 Goodbye 断连

- 用例级别：L4/L5
- 操作步骤：装配绑定 `TrustGate` 与 `ConnectionRegistry` 的 `ControlPlaneApp`：① 配对设备 `dev-1` 并由 `TrustGate::admit_remote` 建立持有旧认证代际 `gen_1` 的在线 `RemoteClient` 连接（同时挂接一条长期 `Subscribe(WatchTopic::SessionsSummary)` 与一条 `LocalOwner` 对照连接），随后通过 `TrustGate::revoke_device("dev-1")` 撤销该设备；② 为另一已配对设备 `dev-2` 建立基于旧代际的在线连接并再次执行 `TrustGate::approve_pairing` 推进至新代际 `gen_2`；③ 在模拟高频广播导致 `broadcast` 接收通道触发 `RecvError::Lagged` 的极端条件下撤销第 3 个在线设备 `dev-3`，并在断连窗口内尝试通过旧句柄提交指令，最后关闭测试任务。
- 预期结果：① `revoke_device("dev-1")` 后，对应在线连接立即收到 `ServerFrame::Goodbye`（携带撤销原因）并终止活跃订阅与连接任务，而 `LocalOwner` 对照连接不受影响；② 重配对推进代际 `gen_2` 时，`dev-2` 旧代际连接同样立即收到 `Goodbye` 主动踢出；③ 即使发生 `broadcast` `Lagged`，`ConnectionRegistry` 兜底遍历扫描与 `dispatch_command` 的 `TrustGate::is_grant_current` 二道防线仍能彻底踢出并拦截 `dev-3` 旧连接。

### SESS-009 多连接免顶号共享输入队列与动态 Watch 修订增量推送

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 中配置 `SessionResourcePolicy { max_queued_inputs_per_session: 2, .. }`，通过 `LocalOwner` 创建会话并建立另一条持有 `SessionWriteToken` 的已授权 `RemoteClient` 连接及一条订阅 `WatchTopic::SessionsSummary` 与 `WatchTopic::HostStatus` 的观察连接：① 配置 `FakeHarnessPort` 挂起首轮 `SessionPrompt` 执行；② 先由 `LocalOwner` 提交 Prompt A 使会话处于运行中，随后在无显式锁抢占下交替由 `RemoteClient` 与 `LocalOwner` 连续向同一会话提交 Prompt B、Prompt C（填满容量 2 的队列），再提交第 3 个排队请求 Prompt D 验证超限拦截；③ 逐轮放行 `FakeHarnessPort` 完成各轮执行，全程记录执行顺序、各次 `WatchUpdate` 的 `revision` 与 `SessionsSummary` 中的运行态、`queuedInputs` 和 `pendingApprovals` 字段值，结束后关闭连接。
- 预期结果：两个连接无需顶号抢锁即可向同一会话入队；Prompt B、C 进入唯一 `SessionActor` 有界共享输入队列并在 Prompt A 完成后严格按 FIFO 顺序依次唤醒执行，超出队列容量 `2` 的 Prompt D 被明确拒绝返回 `InvalidRequest`；观察连接持续收到 `revision` 严格单调递增的 `WatchUpdate`，准确反映运行中、`queuedInputs` 增减与最终归零状态。

### SESS-010 控制面 BlobLeasePort 租约接入、非法附件拦截与断连自动清理

- 用例级别：L3/L5
- 操作步骤：在 `crates/control-plane` 测试中构建带探针记录的 `FakeBlobLeasePort` 与 `ControlPlaneApp`（同时核查 `auriga-control-plane/Cargo.toml` 不含 `auriga-transcript`）：① 为 `LocalOwner` 暂存合法临时 `blob-valid-1`，由另一客户端 `RemoteClient` 暂存归属于 `RemoteClient` 的 `blob-other-1`，另预设已过期 `blob-expired-1`；② 由 `LocalOwner` 分别提交携带 `blob-other-1`（越权）、`blob-expired-1`（过期）、`"../bad"`（格式非法）与未注册 `blob-missing-1` 的 `SessionPrompt`，记录是否调用 `FakeHarnessPort::prompt`；③ `LocalOwner` 提交携带 `blob-valid-1` 的合法 `SessionPrompt` 验证转正并执行；④ 对同一个 `client_id`（`RemoteClient`）建立两条并发连接，暂存 `blob-orphan-1` 后先断开第 1 条连接确认未误清，再断开第 2 条连接使该 `client_id` 活跃连接数归零（同时测试 `BlobLeaseRelease` 幂等释放与同连接内释放），结束后清理任务。
- 预期结果：① 所有携带非法、不存在、过期或越权 `blobId` 的 `SessionPrompt` 均在送入 `SessionActor` 与 `FakeHarnessPort` 前被立即拒绝返回 `CommandOutcome::Err { category: ContractErrorCategory::InvalidRequest, .. }`；② 合法 `blob-valid-1` 经 `BlobLeasePort::claim_for_session` 转正后正常派发提示词执行；③ 当 `RemoteClient` 首条连接断开而尚有同 `client_id` 连接在线时不误删 `blob-orphan-1`，待该 `client_id` 活跃连接数归零时自动触发 `BlobLeasePort::release_owner_leases` 清理未转正 `blob-orphan-1` 而不影响已转正 `blob-valid-1`。

### TRNS-006 上行临时 Blob 单附件字节硬上限、防覆写冲突与原子归属转正

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`（配置可控单附件测试上限与默认 `16 MiB` 上限验证）：① 构造大小恰好等于上限与超过上限 `+ 1 B` 的临时附件载荷调用 `stage_ephemeral_blob`，检查返回值及 `blobs/` 目录和 `blobs` 表状态；② 客户端甲暂存两个合法未过期临时 `Blob`（`blob-a1`、`blob-a2`），客户端乙尝试用同一 `blob-a1` 标识执行 `stage_ephemeral_blob` 覆写碰撞，再由客户端乙另行暂存 `blob-b1`，甲另暂存已过期 `blob-expired`；③ 分别调用 `claim_for_session` 执行：组合 `[blob-a1, blob-b1]`（含他人归属）、组合 `[blob-a1, blob-expired]`（含已过期）与组合 `[blob-a1, blob-missing]`（含不存在），随后以独立 SQLite 查询 `blobs` 表中 `blob-a1` 的状态；④ 最后对合法组合 `[blob-a1, blob-a2]` 执行 `claim_for_session("sess-1", "client-a", now)` 并查表确认 `is_ephemeral == 0`、`expires_at_ms IS NULL` 且尝试以 `blob-a1` 再次临时覆写被拒，结束后停机清理临时目录。
- 预期结果：① 恰好等于上限的临时附件写入成功且校验 `sha256_hex`，超上限 `+ 1 B` 在写入落盘前立即返回载荷超限错误，`blobs/` 与数据库均无半截残留；② 乙以碰撞 `blob-a1` 覆写及对已转正 `blob-a1` 碰撞写入均在改写磁盘文件前被拒绝，甲原载荷字节与归属丝毫不损；③ 任一越权、过期或缺失组合触发 `claim_for_session` 整体失败报错并原子回滚，`blob-a1` 保持未转正临时态而非部分绑定；④ 合法组合 `[blob-a1, blob-a2]` 在单写线程原子事务内统一转为 `sess-1` 持久附件（`is_ephemeral = 0` 且 `expires_at_ms = NULL`）。

### TRNS-007 临时 Blob 幂等显式释放、按连接批量清理与 TTL 孤儿回收

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录打开 `TranscriptStore`：① 客户端甲暂存临时 `blob-tmp-1`、`blob-tmp-2`、`blob-claimed-1` 与已过期 `blob-ttl-expired`，并将 `blob-claimed-1` 通过 `claim_for_session` 转正为会话 `sess-1` 的持久附件；② 由客户端乙尝试调用 `release_ephemeral("blob-tmp-1", "client-b")` 越权释放，再由甲对 `blob-tmp-1` 连续两次调用 `release_ephemeral("blob-tmp-1", "client-a")`；③ 甲尝试调用 `release_ephemeral("blob-claimed-1", "client-a")`；④ 调用 `release_owner_leases("client-a")` 模拟客户端甲断连清理，核对 `blob-tmp-2` 与持久 `blob-claimed-1` 的数据库行和磁盘文件；⑤ 推进逻辑时钟超过 `blob-ttl-expired` 过期时间并调用 `purge_expired_ephemeral_blobs(now_ms)`，最后停机清理临时目录。
- 预期结果：① 乙越权释放 `blob-tmp-1` 被拒绝报错；甲首次释放成功删除 `blob-tmp-1` 库行与磁盘文件，第二次重复释放保持幂等（不报错）且无副作用；② 已转正的 `blob-claimed-1` 在显式释放（保护拒绝）与 `release_owner_leases("client-a")` 断连批量清理中均不得被误删；③ `blob-tmp-2` 在断连批量清理后库行与物理文件彻底消失；④ `purge_expired_ephemeral_blobs` 精确删除过期 `blob-ttl-expired` 库行与文件，持久附件与未过期项完整保留。

### APPR-001 严格权限审批原样透传 optionId、伪造选项拒斥与多端先到唯一裁决

- 用例级别：L4/L5
- 操作步骤：装配带有可控反向权限审批钩子的 `FakeHarnessPort`、`InMemoryControlStore` 与 `ControlPlaneApp`，并同时建立 `LocalOwner`、已授权 `RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 4 条连接（均订阅相关事件与状态流）：① 启动会话运行并由 `FakeHarnessPort` 发起含 3 个自定义 `PermissionOptionWire`（含字符串与非字符串原始 JSON `option_id_raw_json` 及完整 `raw_json` 扩展字段）的反向审批请求；② 核对 `LocalOwner` 与 `RemoteClient` 收到的 `ApprovalCard` 时间线增量（含经合流器合并后的卡片字段）；③ 先由 `LocalAdmin` 与 `RemoteNotifier` 分别发送 `ApprovalDecide`；④ 由 `LocalOwner` 发送带不存在/伪造 `optionId` 的 `ApprovalDecide`；⑤ 随后令 `LocalOwner` 与 `RemoteClient` 并发（同时 `join!`）发送不同合法 `optionId` 的 `ApprovalDecide`，最后再补发一次迟到的 `ApprovalDecide`，结束并清理连接。
- 预期结果：① 订阅端收到的 `ApprovalCard` 完整无损透传全部 `PermissionOptionWire`、`option_id_raw_json` 词法与脱敏工具上下文；② `LocalAdmin` 与 `RemoteNotifier` 请求在鉴权边界即被拒斥返回 `ContractErrorCategory::Unauthorized`；③ 伪造 `optionId` 请求返回 `ContractErrorCategory::InvalidRequest` 且**不消费**待决审批；④ 并发抢批中严格仅最先通过串行校验的一方返回 `Ok` 并原样将选定选项的 `option_id_raw_json` 回送 `FakeHarnessPort`（Harness 仅收到 1 次决策），后到抢批方与补发请求均返回 `InvalidRequest` 而不触发重复回送，同时 `ApprovalCard` 更新为 `is_complete: true`。

### APPR-002 会话取消、驱动断开与宿主停机时未决审批自动失败关闭

- 用例级别：L4/L5
- 操作步骤：在 `ControlPlaneApp` 与 `FakeHarnessPort` 上执行三条独立失败关闭路径验证：① **会话取消路径**：发起运行并使 `SessionActor` 挂起待决审批 A，由 `LocalOwner` 发送 `SessionCancel`；② **驱动异常断开路径**：发起新会话挂起待决审批 B 后，主动丢弃/关闭 `FakeHarnessPort` 事件与控制通道模拟子进程异常退出；③ **宿主停机路径**：发起新会话挂起待决审批 C 后，触发 `ControlPlaneApp` 确定性停机广播与 `SessionActor` 退出流程。全程记录送回 Harness 审批 `oneshot` 通道的决策枚举及订阅端收到的 `ApprovalCard` 终态增量与 `WatchUpdate`。
- 预期结果：三条路径中所有未决审批（A、B、C）均在对应事件发生后立即向 Harness 回调送回 `Cancelled`（绝不默认放行或超时误授权限），订阅端同步收到 `ApprovalCard` `is_complete: true` 终止更新，且 `SessionsSummary` 中 `pendingApprovals` 归零。

### APPR-003 审批裁决先落库最小审计、写入失败安全阻断与全链路零敏感泄漏

- 用例级别：L4/L5
- 操作步骤：在隔离临时目录装配挂载 `SqliteControlStore`（真实 `control.db`）与带可注入写失败开关测试桩的控制面运行时，启用结构化脱敏日志收集器：① 使用包含高辨识度提示词秘文 `"AURIGA_APPR_PROMPT_SECRET_991122"` 与工具参数秘文 `"AURIGA_APPR_TOOL_ARG_SECRET_334455"` 的会话触发反向权限审批，先注入一次 `record_approval_audit` 写失败开关并由 `LocalOwner` 提交合法 `ApprovalDecide`，核查 Harness 是否收到响应；② 关闭写失败开关后由已授权 `RemoteClient`（设备 `dev-audit-1`）重新提交合法 `ApprovalDecide` 完成审批；③ 只读打开 `control.db` 查询 `approval_audit` 全部列内容，并扫描全部宿主结构化日志文件与公开响应消息，最后停机清理临时目录。
- 预期结果：① 审计写失败时控制面拒绝向 Harness 回送放行裁决（严格维持“先审计落库、后回送 Harness”不变量）；② 审计落库成功后方才回送 Harness，且 `approval_audit` 仅持久化 `session_id`、`approval_id`、`decision`、`selected_option_id`、`source_channel`（`"remote_wss"`）、`source_actor`（`"device:dev-audit-1"`）与 `decided_at_ms` 最小审计字段；③ `approval_audit` 全表、全部日志文件及公开错误中 `"AURIGA_APPR_PROMPT_SECRET_991122"` 与 `"AURIGA_APPR_TOOL_ARG_SECRET_334455"` 出现次数均严格为 `0`。

### DAEM-008 真实无头宿主多端协同排队、严格审批闭环与跨重启持久幂等重放

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时 `--data-dir`、`--log-dir` 与临时工作区启动装配真实 `SqliteControlStore`、`TranscriptStore`、`HostHarnessAdapter`、`HostBlobLeaseAdapter` 与仓库内交互式模拟 ACP 审批子进程（支持收到提示词后向宿主发送多自定义选项 `session/request_permission` 并等待响应后完成输出）的 `HeadlessHost`，接入 `InProcessProtocolClient`（`LocalOwner`）与经 `TrustGate` + `open_pre_authorized_channel` 接入的 `RemoteClient`：① 使用固定 `(request_id_create, params)` 创建工作区与会话，并发送一条 `Ephemeral` 指令（`HostStatus`）检查持久化表；② 两个客户端并发向同一会话入队提示词（含敏感样本 `"AURIGA_E2E_SECRET_778899"`），待模拟 ACP 子进程发起反向权限审批后由 `LocalOwner` 提交伪造 `optionId` 再由两客户端并发抢批合法 `optionId`，待先到方驱动模拟 ACP 子进程继续执行并输出终态；③ 执行五步确定性停机后在同一 `--data-dir` 重新装配启动新宿主，分别以原 `(LocalOwner, request_id_create)`、原 `(client, request_id_prompt)` 及同 `request_id_create` 但不同参数的请求重放发送，核对 `control.db`（`command_idempotency`、`approval_audit`）、模拟 ACP 启动/派发计数文件与日志内容，最后停机清理进程树与临时目录。
- 预期结果：① `Ephemeral` 指令 `HostStatus` 不在 `control.db` `command_idempotency` 落盘；② 伪造 `optionId` 被拒斥，并发抢批严格先到唯一生效并精确原样回送原始 `optionId` 驱动 ACP 子进程正常输出回合终态；③ 宿主五步停机受管进程树退出归零并释放 `host.lock`；④ 跨重启重放先前已完成的 `SessionCreate`/`SessionPrompt` 直接返回与重启前一致的结果，**零重复拉起或派发至 ACP 子进程**，同键异参重放返回 `InvalidRequest`；⑤ `control.db` `approval_audit` 完整记录最小来源审计，全量日志与审计零出现 `"AURIGA_E2E_SECRET_778899"`。

### DAEM-009 真实宿主临时 Blob 暂存转正、断连/周期孤儿清理与全仓门禁无退化

- 用例级别：L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录装配完整 `HeadlessHost`（含 `HostBlobLeaseAdapter` 与可配置短周期 TTL 回收任务）：① 客户端甲暂存合法临时 `blob-keep` 并附带于 `SessionPrompt` 送入模拟 ACP 会话执行，同时暂存未消费的 `blob-conn-orphan`，随后断开客户端甲连接；② 客户端乙暂存短 TTL 临时 `blob-ttl-expired` 后等待超过 TTL 及周期清理任务触发；③ 核对 `blobs/` 磁盘文件目录与 `transcript.db` `blobs` 表中上述 3 个 `Blob` 的留存状态，停机后清理临时目录；④ 在仓库根目录依次执行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`、`cargo test -p auriga-control-plane control_plane_internal_directories_enforce_one_way_layering --locked` 与 `cargo test --workspace --doc --locked`（覆盖 13 个防伪造令牌 `compile_fail` doctest）。
- 预期结果：① 已随 `SessionPrompt` 转正的 `blob-keep` 在原连接断开及周期 TTL 任务运行后仍完整保留；② 未转正的 `blob-conn-orphan` 在客户端甲连接数归零断开时即被清理删盘，过期的 `blob-ttl-expired` 在周期清理触发后彻底从数据库与 `blobs/` 目录清除；③ 全仓 7-Crate 单向依赖门禁、控制面四层内部目录门禁与全部 workspace doctest（含 13 个 `compile_fail` 防伪造令牌边界测试）全部通过退出码为 `0`。
