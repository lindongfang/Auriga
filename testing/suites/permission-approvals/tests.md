# permission-approvals 长期验收套件

- 对应长期规格：openspec/specs/permission-approvals/spec.md
- Stable IDs: APPR-001, APPR-002, APPR-003
- Source definitions: openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 多端并发抢批先到唯一生效、原样透传 optionId 与伪造选项拒绝 | APPR-001 |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 会话取消或宿主停机时未决审批自动失败关闭 | APPR-002 |
| openspec/specs/permission-approvals/spec.md | 审批来源最小审计持久化与敏感正文脱敏 | 审批裁决先落库最小审计且绝不含敏感正文 | APPR-003 |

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
