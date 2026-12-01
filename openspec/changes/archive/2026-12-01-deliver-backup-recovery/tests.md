# Tests: 交付一致性备份与恢复验证（deliver-backup-recovery）

本文件为变更 `deliver-backup-recovery` 的独立编码前验收测试规格，依据 [OpenSpec 规范](specs/backup-recovery/spec.md) 与 [设计文档](design.md) 编写，覆盖全仓基线编译与 Schema 17 零变更守卫、在线 IPC 与离线独占锁双路径平台一致性快照及排除规则、两阶段清单原子落盘与损坏拒收、原生组件一致性与静止/防漂移守卫、隔离恢复目标强守卫与按清单声明校验（含纯平台恢复与已声明原生缺失/损坏整包失败）、显式授权启用新节点身份与 Schema 17 全量不复活收敛、旧身份/旧请求/运行期控制权归零拦截与原节点正常重启无损对照，以及真实 `acp-remote.exe` 端到端闭环。

## 共用执行条件与真实边界

- 唯一用例编号前缀：`BKR-001` 至 `BKR-009`，全仓唯一且不与既有长期套件或活跃变更重号；`BKR-001` 为全部需求共用的工程构建、OpenSpec 校验、`clippy -D warnings` 与 Schema 17 零变更守卫。本变更全部场景均可通过编译静态检查、Rust 单元/存储/CLI/IPC 集成测试与真实 `acp-remote.exe` 端到端闭环验证，无需人工判断的 `LX` 用例。
- 隔离临时目录与端口边界：所有单测、CLI/IPC 集成测试及端到端验收（`backup_recovery_e2e_acceptance`）必须使用独立的隔离临时 `data_dir`、隔离临时备份输出目录、隔离恢复目标目录、操作系统动态分配的环回监听端口（`127.0.0.1:0`）及基于 `LocalIpcAddress` 派生的当前用户 owner-only Windows Named Pipe；严禁读取、修改或覆盖用户本机真实默认数据目录、真实 `node.sqlite3`、真实 `transcript-cache.sqlite3`、真实 `identity.key`、真实 `~/.codex` / `~/.pi` 原生存储或生产 TLS 凭据。
- Windows 子进程树清理与进程退出边界：凡在测试中拉起 `acp-remote.exe`（原节点、未启用拒启验证、启用后新节点及重启节点）或并发写入辅助子进程的用例，均须纳入 Windows Job Object（参考 `app/tests/session_control_e2e_acceptance.rs` 与 `app/tests/agent_session_tree_e2e_acceptance.rs` 中的 `AstProcessJob` 与 RAII 清理守卫），退出前必须实测确认 `ActiveProcesses == 0`、监听端口与 `.node.lock` / Named Pipe 已完全释放，且全部临时目录可无锁完整删除。
- 原生一致性与可控替身边界：当前尚未证实存在 Codex/Pi 在线一致性原生导出路径，默认 `backup create` 仅生成平台管理包（`native.status = "not_included"`）；验证 `--native-spec` 时仅在隔离沙盒目录使用受控原生文件夹具模拟静止目录与并发写入竞争，严禁以复制 `transcript-cache.sqlite3`、展示快照文本或运行中未静止私有目录冒充原生一致性备份。
- SQLite Schema 17 零变更守卫：本变更严格保持 `app/src/storage.rs` 的 `SCHEMA_VERSION = 17` 不变，严禁新增表结构或改动 Schema 1..17 既有 DDL；启用新目标时必须在单事务内通过 `schema::validate` 与 `PRAGMA foreign_key_check` 校验。
- 证据输出目录：`testing/runs/deliver-backup-recovery/`（由本地测试运行生成，属 `.gitignore` 忽略目录；受跟踪文档仅以行内代码反引号路径提及，严禁建立 Markdown 超链接指向被忽略目录）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/backup-recovery/spec.md | 明确组件与恢复承诺 | 仅平台核心管理备份 | BKR-002、BKR-005、BKR-009 |
| specs/backup-recovery/spec.md | 分别证明一致性 | 备份中断 | BKR-003 |
| specs/backup-recovery/spec.md | 分别证明一致性 | 无法证明原生静止 | BKR-004 |
| specs/backup-recovery/spec.md | 隔离恢复与校验 | 组件损坏 | BKR-003、BKR-006 |
| specs/backup-recovery/spec.md | 隔离恢复与校验 | 仅平台组件恢复成功 | BKR-005、BKR-009 |
| specs/backup-recovery/spec.md | 隔离恢复与校验 | 已声明原生组件缺失 | BKR-006 |
| specs/backup-recovery/spec.md | 恢复不复活副作用、身份与运行期控制权 | 备份包含待审批与客户端信任 | BKR-007、BKR-008、BKR-009 |
| specs/backup-recovery/spec.md | 恢复不复活副作用、身份与运行期控制权 | 较早备份包含旧请求 | BKR-007、BKR-008、BKR-009 |

## Cases

### BKR-001 全仓工程构建、OpenSpec 校验、Schema 17 零变更与 `clippy -D warnings` 守卫

- 用例级别：L1/L2
- 操作步骤：在干净工作区依次执行 `npm run check`（涵盖 `npm run check:spec`、`npm run check:web`、`npm run check:rust`，含 `cargo fmt --manifest-path app/Cargo.toml --all --check`、`cargo clippy --manifest-path app/Cargo.toml --all-targets --locked -- -D warnings` 与 `cargo test --manifest-path app/Cargo.toml --all-targets --locked`）、`npm run build:rust` 与 `git diff --check`；同时核查 `app/Cargo.toml`、`app/Cargo.lock`、`clients/web/package.json`、`app/src/storage.rs` 及 `app/src/session_storage/` 差异与 `SCHEMA_VERSION` 常量。
- 预期结果：`npm run check`、`npm run build:rust` 与 `git diff --check` 全部以退出码 `0` 通过，`clippy` 零告警；`SCHEMA_VERSION` 严格保持为 `17`，Schema 1..17 全部 DDL 与表结构零修改、`clients/web/package.json` 保持零新增运行时依赖且无未审查锁文件漂移。

### BKR-002 平台一致性快照（在线 IPC 与离线独占锁双路径 `VACUUM INTO`）及敏感/缓存排除校验

- 用例级别：L3/L4
- 操作步骤：在隔离 `data_dir` 中初始化 Schema 17 `node.sqlite3`、加密 `identity.key`、配置 TLS 私钥文件与 `canonical_origin`/`listen`/`transcript_cache` 参数，向同目录 `transcript-cache.sqlite3` 写入高熵特征串 `BKR_EXCLUDED_TRANSCRIPT_9F2A1C`，并在运行中节点内存建立活跃 `SessionControlState`（含已接管主会话与待发内存队列正文 `BKR_EXCLUDED_QUEUE_4C81D0`）；分别执行：（1）在线路径：保持节点运行（持有 `.node.lock`），调用 `acp-remote --config <toml> backup create --output <online-dir> --json` 走 owner-only Windows Named Pipe IPC `backup_snapshot`（并额外构造非匹配 SID/非法路径穿越/目标父目录为符号链接的 IPC 探测请求验证服务端 `LocalIpcAddress::verify_peer` 与路径守卫）；（2）离线路径：停机释放 `.node.lock` 后调用 `acp-remote --config <toml> backup create --output <offline-dir> --json` 走 `DataDirectory::acquire` 独占锁与 `VACUUM INTO`；随后对两个导出包执行文件枚举、二进制特征扫描、`manifest.json` 校验与导出 SQLite 只读自检。
- 预期结果：两条路径均以退出码 `0` 成功，拒绝任何非 owner SID、路径穿越或符号链接 IPC 目标；导出目录仅含 `manifest.json`（`manifest_version = 1`、`completion_state = "complete"`、`source_node.control_plane_schema_version = 17`）、`platform/config-snapshot.json`（`tls_key_excluded: true` 且无私钥内容）与 `platform/node.sqlite3`；`recovery_promise` 明确 `platform_management_included = true`、`native_sessions_included = false`、`restores_chat_history_or_model_context = false`、`transcript_cache_excluded = true`、`ephemeral_control_state_excluded = true`、`identity_private_key_excluded = true`，`exclusions` 完整包含 7 类排除项；导出的 `platform/node.sqlite3` 通过 `PRAGMA integrity_check == 'ok'`、`PRAGMA foreign_key_check` 为空、`PRAGMA user_version == 17`、`schema::validate` 与 `node_meta.node_id` 一致性检查，不含 `transcript_sessions`/`transcript_records`/`transcript_turns` 表，且全备份目录与数据库二进制扫描 `BKR_EXCLUDED_TRANSCRIPT_9F2A1C`、`BKR_EXCLUDED_QUEUE_4C81D0`、TLS 私钥与 `identity.key` 密文/明文均命中 `0` 次。

### BKR-003 两阶段 `manifest.json` 落盘、备份中断未完成态拒收及清单摘要篡改校验

- 用例级别：L3/L4
- 操作步骤：在隔离目录上构造并执行三组异常校验：（1）输出目录守卫：向非空目录、与源 `data_dir` 重合或互为父子路径、以及符号链接/Windows reparse point 路径执行 `backup create`；（2）两阶段写入与备份中断：通过故障注入/中断钩子使备份在写入初期 `completion_state = "incomplete"` 后或组件自检阶段前中止，检查磁盘残留 `manifest.json` 状态，并对该中断目录与手工构造的 `completion_state = "failed"` 目录分别执行 `acp-remote backup verify --backup <dir> --json` 与 `acp-remote restore verify --backup <dir> --target-dir <iso> --json`；（3）清单与组件损坏：基于一份完整备份副本，分别篡改 `platform/config-snapshot.json` 字节、`platform/node.sqlite3` 字节、修改 `manifest.json` 的 `sha256` 或 `size_bytes`、删除 `platform/node.sqlite3`、将任一排除常量置为 `false`、或在备份目录中放入违禁 `identity.key` 或 `transcript-cache.sqlite3` 文件，逐一运行 `backup verify` 与 `restore verify`。
- 预期结果：第（1）组输出目录守卫全部拒绝执行且不覆盖任何既有文件；第（2）组中断备份绝不产出 `completion_state = "complete"`（保持 `"incomplete"` 或 `"failed"`），`backup verify` 与 `restore verify` 均以非零退出码拒收并明确报告备份未完成/不可用；第（3）组所有摘要不符、长度不符、组件缺失、排除常量违规或违禁文件均被精确识别，返回非零退出码并清楚指出受损组件及影响，绝不报告完整恢复成功。

### BKR-004 原生组件一致性与静止守卫（禁止展示快照冒充、禁止未静止来源、双阶段防并发漂移）

- 用例级别：L4
- 操作步骤：在隔离沙盒目录上为 `acp-remote --config <toml> backup create --output <dir> --native-spec <spec.json> --json` 构造四组原生规格测试：（1）禁止展示快照冒充：将 `transcript-cache.sqlite3`、源 `data_dir` 内部文件或含 `transcript_sessions`/`transcript_records`/`transcript_turns` 表的 SQLite 文件作为原生来源；（2）静止与路径安全守卫：分别传入 `consistency_mode = "unsupported"`、`quiescence_attested = false`、`source_lock_dir` 指向正被 `.node.lock` 占用的运行中节点、以及含符号链接/Windows reparse point/路径穿越的原生目录；（3）双阶段指纹并发写入漂移：在复制前全量扫描与复制后二次全量扫描的拦截窗口内，向原生源目录并发执行新增文件、删除文件或改写文件内容；（4）合法静止对照：在无锁占用、白名单沙盒目录、`quiescence_attested = true` 且前后扫描完全静止的受控原生目录上执行备份。
- 预期结果：第（1）（2）组均在备份前置守卫阶段被确定性拒绝并标为失败，绝不生成 `completion_state = "complete"` 清单，明确禁止将展示快照库或未证明静止来源当作一致性原生备份；第（3）组在复制后二次全量扫描比对文件列表、字节长度与 SHA-256 时捕获内容漂移，立即判定“无法排除外部并发写入”，将原生组件标为失败并拒产 `"complete"` 清单；第（4）组通过全部守卫生成 `"complete"` 清单，包含 `native.status = "included"`、每个 `NativeScopeManifestEntry` 完整文件 `sha256`/`size_bytes` 及写入 `native/<scope>/` 的一致性副本。

### BKR-005 隔离恢复目标强守卫与纯平台清单恢复校验（不访问真实原生存储且未启用拒启）

- 用例级别：L5
- 操作步骤：基于包含 `product_targets.native_id` 等原生引用的纯平台完整备份包（`native.status = "not_included"`）执行 `acp-remote restore verify --backup <dir> --target-dir <target> --json`：（1）目标路径守卫：尝试恢复到非空目录、与 `--backup` 目录或配置 `data_dir` 重合/互为父子的路径、以及符号链接/Windows reparse point 目录；（2）纯平台隔离恢复：在完全独立的新隔离空白目录（不存在真实原生存储、无 `~/.codex`/`~/.pi` 目录、无 `transcript-cache.sqlite3`）上执行 `restore verify`（核查 `restore-verification.json`、`node.sqlite3` ACL 与 Schema 17 校验，并确认绝不生成 `identity.key` 或 `transcript-cache.sqlite3`、绝不访问真实原生目录或拉起外部 Harness 进程）；（3）启动拦截：对已完成 `restore verify` 但尚未执行 `restore activate` 的隔离目标目录直接调用 `identity::initialize` 或尝试启动节点服务。
- 预期结果：第（1）组全部非法目标路径被确定性拒绝；第（2）组以退出码 `0` 完成，`<target-dir>/restore-verification.json` 明确记录 `overall_status = "platform_only_verified"`、`activatable = true`、`restores_chat_history_or_model_context = false`、`native = "not_included"` 并明示原生会话历史与模型上下文未恢复，`<target-dir>/node.sqlite3` 具有 owner-only ACL 且通过 `PRAGMA integrity_check`、`PRAGMA foreign_key_check`、`PRAGMA user_version == 17`、`schema::validate` 与 `node_meta` 一致性检验，`product_targets.native_id` 等原生引用保留为当前不可解析的历史元数据，零访问真实原生路径且零生成 `identity.key`；第（3）组节点启动被 `IdentityError::KeyMissing` 确定性拦截。

### BKR-006 声明含原生组件的完整恢复与缺失或损坏整包失败守卫（SR-005）

- 用例级别：L5
- 操作步骤：使用 `BKR-004` 产出的声明 `native.status = "included"` 备份包运行 `acp-remote restore verify --backup <dir> --target-dir <target> --json`：（1）完整包校验：在无损备份包上运行恢复校验，检查 `<target-dir>/native-restored/<scope_id>/` 全部文件与 `restore-verification.json`；（2）缺失与损坏注入：在保持 `platform/` 完好且 `manifest.json` 仍声明 `native.status = "included"` 的前提下，分别构造：① 删除 `native/<scope>/` 下的声明文件；② 删除整个原生 scope 目录或置空必要原生范围声明；③ 篡改原生副本内某文件字节导致与清单 SHA-256/长度不符；④ 注入跨目录相对路径 `..` 越界项；逐一运行 `restore verify` 并检查退出码、`restore-verification.json` 及源 `manifest.json` 文件哈希。
- 预期结果：第（1）组以退出码 `0` 通过，平台组件与声明的原生范围均校验无误并完整落盘至 `<target-dir>/native-restored/<scope_id>/`；第（2）组全部故障场景均返回非零退出码，`restore-verification.json` 保留 `platform_management` 校验分项状态同时强制标记 `native = "failed"`、`overall_status = "failed"`、`activatable = false`，绝不将缺失或损坏的原生组件静默降级或改写 `manifest.json` 伪装为仅平台包恢复成功（源 `manifest.json` 字节保持 100% 不变）。

### BKR-007 显式授权启用（`restore activate --confirm-new-identity`）原子收敛 Schema 17 全部状态表

- 用例级别：L5
- 操作步骤：在通过 `restore verify` 的隔离目标 `node.sqlite3` 中预先注入完整的 Schema 17 活跃与待决测试数据集（包含 `node_meta`、`product_control` 原 `request_epoch` 与非零 `time_floor_ms`、`clients` 含 `trusted` 与 `revoked` 行、`node_state`、`node_request_registrations`/`node_request_operations` 含 `phase = 'applying'`、`product_commands` 含 `accepted`/`dispatching`、`product_approvals`/`product_deliveries`/`product_delivery_attempts` 分别覆盖 `pending`/`not_sent`/`claimed` 且含带 attempt 与不带 attempt 两条分支、`node_approval_requests`/`node_approval_commands`/`node_approval_invalidations` 含无决策无失效行及 `registered` 命令、`node_session_delete_operations` 覆盖 `accepted`/`coordinating`/`dispatching`、`node_native_release_operations` 覆盖 `registered`/`releasing`、`node_source_session_operations` 含 `owned`、`node_catalog_commands` 含 `registered` 与非空 `intent_cipher`、`node_native_source_instances`/`node_native_resource_bindings`/`node_native_write_attempts`/`node_native_dispatch_slots` 含未关闭/未释放/`armed`/占槽行、以及 `node_launch_profiles` 旧加密 `protected_payload`）；先验证未传 `--confirm-new-identity`、目标 `activatable == false`、或目标已存在 `identity.key` 时命令拒绝执行；再验证单事务中途注入失败时的原子回滚与临时密钥清理；最后正常执行 `acp-remote restore activate --target-dir <isolated-dir> --confirm-new-identity --json`，检查全表收敛结果、生成的新密钥以及 `schema::validate` 与 `PRAGMA main.foreign_key_check`。
- 预期结果：缺少确认标记、`activatable == false` 或已存在密钥时均以非零退出码拒绝且不改变任何状态；事务注入失败时全部表记录回滚至启用前状态且无残留 `identity.key` 或临时密钥文件；正常启用以退出码 `0` 生成全新 ECDSA P-256 `NodeIdentity` 并原子写入 `<isolated-dir>/identity.key`，且满足：（1）`node_meta` 写入全新 `node_id` 与新 `public_key`（严格不同于原节点），旧 `node_launch_profiles.protected_payload` 校验 fail-closed；（2）`product_control` 生成全新 22 字符 `request_epoch` 且 `time_floor_ms = 0`；（3）全部 `clients` 原 `trusted` 行变为 `revoked`、`auth_generation = auth_generation + 1` 且 `revoked_at` 非空，`node_state.revision` 递增；（4）全部 `node_request_registrations` 与 `node_session_delete_operations` 置 `retired = 1` 并写入 `node_retired_request_identities`（分别对应 `namespace='input'`/`'delete'`/`'release'`），`applying` 置 `interrupted`；（5）`product_commands` 的 `accepted`/`dispatching` 置 `expired` 与 `claim_id = NULL`；（6）`product_approvals` `pending` 置 `invalid`、无 attempt 的交付置 `suppressed` 且有 attempt 的 `claimed` 与对应 `product_delivery_attempts` 同步置 `unknown`，无决策且无失效记录的 `node_approval_requests` 插入 `reason = 'node_restart'` 失效记录，`registered` 审批命令置 `rejected`/`source_invalid`；（7）删除/释放/源操作/目录命令/实例/绑定/写尝试均按设计表收敛，`node_catalog_commands.intent_cipher = NULL`，`node_native_dispatch_slots` 行数为 `0`；（8）`security_audit` 追加一条不含正文 `action = 'backup.restore.activated', outcome = 'activated'` 审计；（9）`schema::validate` 与 `PRAGMA main.foreign_key_check` 100% 通过无任何约束冲突。

### BKR-008 隔离启用后旧信任/旧审批/较早备份旧请求/运行期控制权归零拒绝与原节点正常重启保留去重对照

- 用例级别：L5
- 操作步骤：在完成 `BKR-007` 显式启用的隔离新目标上启动隔离 `NodeRuntime`（挂载受控 ACP peer 统计实际派发次数），同时以未改动原 `data_dir` 的原节点执行正常停机与重启作为对照：（1）使用备份前原节点的受信客户端密钥尝试连接新目标 WSS 并发起管理命令与控制权接管；（2）在新目标节点上查询所有会话初始 `SessionControlState`，并分别提交来自较早备份的旧 `request_id`（模拟“备份缺少后来已发生管理结果”的旧输入、旧删除、旧释放及旧待决审批裁决与旧目录命令安装请求）；（3）验证旧 `node_launch_profiles` 在新节点不可触发外部进程启动；（4）在对照原节点正常重启后，核查原 `node_id`、`request_epoch`、`time_floor_ms`、原有 `trusted` 客户端认证继续生效、原内存队列与 `SessionControlState` 重启归零，以及原节点向自身提交重启前已完成 `request_id` 的幂等去重响应。
- 预期结果：隔离启用后的新目标节点 100% 拒绝原节点的旧客户端接入（认证失败）；所有会话 `SessionControlState` 初始处于未接管归零状态，不恢复任何未发队列正文或自动发送输入；所有旧审批不可裁决，所有来自较早备份的旧请求因 `retired = 1` / `node_retired_request_identities` / 独立新 `request_epoch` 被确定性拒绝，受控 ACP peer 收到的重放派发/执行次数严格为 `0`；旧启动配置 fail-closed；对照原节点正常重启后 100% 保留原 `node_id`、`request_epoch`、`time_floor_ms`、已信任客户端及历史去重事实，无任何回归退化。

### BKR-009 真实 `acp-remote.exe` 端到端闭环（在线/离线备份、隔离恢复校验、显式启用与原节点无损重启）

- 用例级别：L6
- 操作步骤：使用真实编译产出的 `acp-remote.exe` 编写并运行独立端到端验收测试 `cargo test --manifest-path app/Cargo.toml --test backup_recovery_e2e_acceptance`（所有 `acp-remote.exe` 子进程纳入 Windows Job Object 并配备 RAII 守卫）：（1）启动原节点 `acp-remote.exe`（隔离临时 `data_dir_orig` 与动态端口 `127.0.0.1:0`），建立客户端配对信任、写入管理事实（输入登记、待决审批、删除/释放记录），并在独立 `transcript-cache.sqlite3` 写入高熵特征串 `BKR_E2E_CACHE_SECRET_5512`；（2）在原节点运行期间执行 `acp-remote --config <orig_toml> backup create --output <online_backup> --json` 验证在线 IPC 快照，随后优雅停机原节点再执行离线 `backup create --output <offline_backup> --json`，对两个备份目录执行 `backup verify` 与全盘二进制扫描（验证零 `identity.key`、零 TLS 私钥、零 `BKR_E2E_CACHE_SECRET_5512`）；（3）对隔离新目录 `data_dir_iso` 执行 `restore verify --backup <offline_backup> --target-dir <data_dir_iso> --json`，直接用 `data_dir_iso` 尝试启动 `acp-remote.exe` 验证被 `KeyMissing` 拒启；（4）执行 `restore activate --target-dir <data_dir_iso> --confirm-new-identity --json` 后以 `data_dir_iso` 启动新节点 `acp-remote.exe`：核对新节点 `/api/pairing/info` 或状态中的 `nodeId` 与原节点不同、原节点旧客户端访问被拒、旧请求/旧审批重放被拒、会话控制权初始归零、且允许新客户端通过全新配对流程接入新节点；（5）重新启动原节点 `acp-remote.exe`（`data_dir_orig`），核对原 `nodeId` 不变、原客户端仍可直接认证通过且原有去重保护生效；（6）所有节点优雅停机后检查 Windows Job Object `ActiveProcesses == 0` 并递归删除全部临时目录。
- 预期结果：真实 `acp-remote.exe` 在线 IPC 与离线独占锁备份、校验、隔离恢复、未启用拒启、显式启用新身份与新节点启动、旧信任/旧请求拒收、新端配对可用以及原节点无损重启全链路 100% 通过；全备份包二进制扫描零私钥、零展示快照特征串泄漏；测试退出前 Windows Job Object `ActiveProcesses == 0`，全部端口释放且临时目录可无锁完整清理，详细执行日志落盘于本地被忽略的 `testing/runs/deliver-backup-recovery/`。
