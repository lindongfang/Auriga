# permission-approvals 长期验收套件

- 对应长期规格：openspec/specs/permission-approvals/spec.md
- Stable IDs: APPR-001, APPR-002, APPR-003, APPR-004, APPR-005, APPR-006
- Source definitions: openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 多端并发抢批先到唯一生效、原样透传 optionId 与伪造选项拒绝 | APPR-001、APPR-004 |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 原生 `availableDecisions` 动态全量投影、未知规则盲透传与缺失安全兜底 | APPR-006 |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 子 Agent 委派后 0ms 瞬时并发审批不丢单与父取消连带关闭 | APPR-004 |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 会话取消或宿主停机时未决审批自动失败关闭 | APPR-002、APPR-004 |
| openspec/specs/permission-approvals/spec.md | 审批来源最小审计持久化与敏感正文脱敏 | 审批裁决先落库最小审计且绝不含敏感正文 | APPR-003、APPR-005 |

## Cases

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

### APPR-004 子 Agent `0ms` 瞬时并发审批零丢单登记、抢批唯一裁决与子回合/父取消精准 fail-close

- 用例级别：L4/L5
- 操作步骤：在 `crates/control-plane`（`FakeHarnessPort`）与 `crates/host`（`HeadlessHost` + `mock_acp_harness`）中同时建立 `LocalOwner`、已授权 `RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 4 条连接并订阅事件流：① 在同一输出批次中由 Harness 发射子 Agent 委派事件（`sub-1`、`sub-2`）并在 `0ms` 零间隔立即并发发出归属于 `sub-1`、`sub-2` 及根主会话的 3 条反向 `session/request_permission` 请求（各带不同自定义 `PermissionOptionWire` 与原始 `option_id_raw_json`）；② 核对订阅端收到的 3 张 `ApprovalCard` 卡片，先用 `LocalAdmin`/`RemoteNotifier` 尝试裁决，再用 `LocalOwner` 提交伪造 `optionId`；③ 令 `LocalOwner` 与 `RemoteClient` 并发（`join!`）对 `sub-1` 审批提交不同合法 `optionId`，核查回送给 `sub-1` 的响应与后到者错误；④ 在 `sub-2` 与根会话审批仍处于待决态时（再另行补充一条已并发派发且挂起未决审批的 `sub-3`），先触发单个子会话 `SubagentTurnFinished("sub-2")`，核验 `sub-2`、`sub-3` 与根会话各自待决审批及 `ApprovalCard` 状态；随后再对根主会话发送 `SessionCancel`（并在独立子序列测试驱动连接断开与宿主确定性停机），结束后停机清理临时目录。
- 预期结果：① 3 条 `0ms` 并发审批经唯一根 `SessionActor` 内存同步路径 100% 零丢单登记，订阅端收到的 `ApprovalCard` 精确携带各自 `subagentSessionId`（`Some("sub-1")`、`Some("sub-2")`、`None`）及完整原始选项；② `LocalAdmin`/`RemoteNotifier` 返回 `Unauthorized`，伪造 `optionId` 返回 `InvalidRequest` 且不消费待决审批；③ 并发抢批中严格仅最先通过串行校验者返回 `Ok` 并将精确 `option_id_raw_json` 回送给 `sub-1` 对应请求（仅 1 次响应），后到者返回 `InvalidRequest`；④ 单一子会话 `SubagentTurnFinished("sub-2")` 仅 fail-close `sub-2` 对应待决子审批（回送 `Cancelled` 并推终态卡片），**绝不误关**根会话或其他并发子会话 `sub-3` 的待决审批；⑤ 根主会话 `SessionCancel`（及驱动断开、宿主停机路径）立即使全部剩余未决主/子审批自动 fail-close 回送 `Cancelled`、推送 `ApprovalCard` `is_complete: true` 并使 `pendingApprovals` 归零。

### APPR-005 `control.db` v2→v3 迁移、子会话最小审计先落库后回送与敏感正文零泄漏

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在隔离临时目录执行存储迁移与宿主审计闭环两项验证：① **v2 → v3 迁移与防降级验证**：准备真实 `v2`（`PRAGMA user_version = 2`）`control.db`（含既有 `workspaces`、`sessions`、`command_idempotency` 与 `approval_audit` 行），调用 `SqliteControlStore::open` 升级至 `v3`，检查 `backups/` 在线备份独立可读性、主库 `user_version == 3`、`approval_audit.subagent_session_id` 新增列及旧行完整性；另取 `v2` 副本通过 `open_with_migrations` 注入部分 DDL 后失败的迁移测试回滚与备份保留，再测 `user_version = 99` 高版本零字节 SHA-256 拒启；同时以带 `Some("sub-audit-1")`、`None` 以及非法空/纯空白 `Some("")` / `Some("  ")` 的 `ApprovalAuditRecord` 调用 `validate_approval_audit_record` 与 `record_approval_audit`，比对 `InMemoryControlStore` 与 `SqliteControlStore` 语义一致性；② **先落库后回送与全链路脱敏**：启动装配 `SqliteControlStore`（v3）与脱敏 `RotatingLogWriter` 的 `HeadlessHost`，使用携带提示词秘文 `"AURIGA_M22_PROMPT_SECRET_8811"` 与工具参数秘文 `"AURIGA_M22_TOOL_SECRET_9922"` 的主会话与子会话（`subagent_session_id = "sub-audit-1"`）触发反向审批：先注入 `record_approval_audit` 写失败开关提交合法 `ApprovalDecide` 核查 Harness 是否收到响应，关闭故障开关后由已授权 `RemoteClient` 完成主/子审批裁决，最后只读查询 `control.db` `approval_audit` 全表并扫描全部日志文件与公开错误输出，清理临时目录。
- 预期结果：① `control.db` 在线备份完整可读、单事务原子升至 `v3`（失败回滚保 `v2`、高版本零字节 SHA-256 不变拒启）；`InMemoryControlStore` 与 `SqliteControlStore` 的 `readiness().schema_version` 均为 `3`，且空/纯空白 `subagent_session_id`（`Some("")` / `Some("  ")`）在 `validate_approval_audit_record` 中双端统一返回 `ControlStoreError::InvalidInput` 拒绝；② 审计写失败时拒绝向 Harness 回送放行裁决；写成功后方才回送 Harness，且 `approval_audit` 精准落盘 `session_id`、可选 `subagent_session_id`（主会话为 `NULL`，子会话为 `"sub-audit-1"`）、`approval_id`、`decision`、`selected_option_id`、`source_channel`、`source_actor` 与 `decided_at_ms`；③ `control.db`、`auriga.log*` 及公开错误中 `"AURIGA_M22_PROMPT_SECRET_8811"` 与 `"AURIGA_M22_TOOL_SECRET_9922"` 出现次数均严格为 `0`。

### APPR-006 D10a 原生 `availableDecisions` 动态全量投影、未知规则与大整数盲透传原样回写及缺失安全兜底 4 项

- 用例级别：L4/L5（Windows/macOS/Linux）
- 操作步骤：在 `crates/harness-protocol` 单测、`crates/host/tests/codex_app_server_interop.rs`（`approval_matrix` 断言补强）与 `crates/host/tests/harness_governance_d1_d11_e2e.rs` 中装配真实 `HeadlessHost`（`SqliteControlStore` + `TranscriptStore` + `HostHarnessAdapter` + `mock_codex_app_server`），同时建立 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 连接执行四组验证：① **新版 `availableDecisions` 零丢项投影与大整数/嵌套规则盲透传**：配置 `mock_codex_app_server` 在 `item/commandExecution/requestApproval` 与 `item/fileChange/requestApproval` 携带包含标准字符串选项、复杂规则对象（如 `acceptWithExecpolicyAmendment`、`applyNetworkPolicyAmendment`）及未知自定义规则对象含超 IEEE 754 `2^53 - 1` 大整数 `{"futureRule":{"seq":900719925474099312345,"nested":true}}`（同时附带敏感命令上下文哨兵）的 `availableDecisions`（覆盖根线程与 `0ms` 瞬时委派子线程并发审批）；核查前端/控制面收到的 `ApprovalCard.options` 数量、`kind` 归类与原始字段（断言无敏感命令上下文泄漏至选项展示字段）；② **伪造拒斥、多端抢批与词法原样盲透传回写**：先用 `LocalAdmin`/`RemoteNotifier` 尝试裁决及 `LocalOwner` 提交伪造 `optionId` 验证不消费；随后令 `LocalOwner` 与 `RemoteClient` 并发（`tokio::join!`）抢批该未知自定义规则 `optionId`，核查 `mock_codex_app_server` 实际收到的 JSON-RPC 响应原文、审计表 `approval_audit` 与先到唯一生效性；③ **老版本缺失 `availableDecisions` 安全兜底 4 项**：配置 `mock_codex_app_server` 发送省略 `availableDecisions` 的审批请求，核查 `ApprovalCard.options` 精确包含 `accept`、`acceptForSession`、`decline`、`cancel` 4 项 `option_id` 集合并验证裁决正常回写；④ **取消与宿主停机自动失败关闭**：在存在待决动态审批（含子审批）时分别执行 `session_cancel` 与 `HeadlessHost::shutdown()`，核对向下行回写取消决策、启动参数纯洁性与常规回合零覆写。
- 预期结果：① 新版 `availableDecisions` 100% 零丢项投影为 `PermissionOptionWire` 列表（每项携带薄 `kind` 归类供展示，未知自定义规则保持 `kind: None` 且绝不丢弃），敏感命令正文零泄漏；② 越权与伪造选项均被拒绝且不消费待决审批；多端并发抢批严格仅先到者成功，回写至 `mock_codex_app_server` 的 JSON 原文 **100% 词法无损盲透传原始自定义规则对象与精确大整数字面量 `900719925474099312345`**（绝不截断或转科学计数），`approval_audit` 先落库后回写；③ 缺失 `availableDecisions` 时精确安全兜底生成 `{"accept", "acceptForSession", "decline", "cancel"}` 4 项并正常完成裁决；④ 父取消与宿主停机时全部未决主/子审批立即自动失败关闭回送取消裁决，受管进程树归零。
