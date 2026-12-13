# Tests

## 共用执行条件与真实边界

在同一干净提交上执行 PV1 `cargo test -p auriga-control-plane --locked`、PV2 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 和 plan.md 的 PV3 全仓检查。记录平台、实际执行数和失败项，逐项确认下列测试被执行。零匹配不能通过，缺环境记 `not-run`。仅将脱敏日志保存在 `testing/runs/split-control-plane-use-cases/`。

PV1 使用真实控制面，协议测试走进程内通道，恢复竞态直接驱动会话中心。存储和驱动由测试替身控制，结论限于控制面调度，不证明真实驱动互操作。全仓检查使用隔离目录和独立端口，退出或取消时仅清理本轮临时资源和受管进程。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | CPS-001、CPS-002 |
| proposal.md | Success Criteria | SC2 | CPS-003、CPS-004、CPS-005、CPS-006 |
| proposal.md | Success Criteria | SC3 | CPS-001、CPS-007 |

## Cases

### CPS-001 用例拆分与单向依赖

- 用例级别：L5
- 操作步骤：运行 PV1 的 `control_plane_internal_directories_enforce_one_way_layering` 和 PV2。对照拆分前后的文件清单和模块声明，核对扫描器覆盖新增文件，追踪工作空间、会话、授权、运维入口及监督、队列、交互和回放的调用方。
- 预期结果：各职责移入对应私有模块，应用层无反向入口引用，跨模块辅助方法至多对必要的父模块可见。监督仍管理原实例，队列、交互和回放共用原执行体状态及事件循环，无新增定序器或业务裁决者。两项门禁均通过。

### CPS-002 统一握手与授权

- 用例级别：L5
- 操作步骤：核查 PV1 的 `sess_003`、`trust_gate_derives_remote_scope_from_paired_registry_not_from_hello_claim`、`revocation_and_repairing_invalidate_existing_remote_grants` 和 `b07_control_plane_delegates_trusted_workspace_path_guards_and_auth`。分别提交超时、非 Hello、版本冲突和自报扩大权限的连接，复用撤销前授权并对照合法工作空间访问。
- 预期结果：前三种连接无法进入业务分发，远程权限仅取自登记，旧授权失效，合法请求仍受路径检查。核对签发点仅在 `domain::trust`，无绕过 TrustGate 的新入口。

### CPS-003 同根并发恢复与共享队列

- 用例级别：L5
- 操作步骤：核查 PV1 的 `sess_049` 和 `sess_009`。在干净快照下暂停根记录读取，并发发起准备和订阅，观察两个等待者后放行。连续提交两条输入，交错发送主子同名条目并从多端观察队列。
- 预期结果：仅发布一个根实例，等待者清零，沿用原代际、序号水位和下一轮次。主子增量归属独立且共享严格递增的根序号。各端看到一致的排队顺序，输入不重发。

### CPS-004 交互竞争与取消

- 用例级别：L5
- 操作步骤：核查 PV1 的 `appr_001`、`appr_002`、`appr_004`、`sess_012`。先伪造选项，再由两端竞争同一审批，覆盖子会话即时应答。分别在待决时取消、断开驱动和停机，对照单个子会话正常完成。
- 预期结果：伪造应答无效，首个有效裁决仅向下游生效一次，审计与裁决一致。中断后待决项关闭且不会自动放行。取消覆盖整棵运行树，单个子会话结束不影响兄弟。

### CPS-005 回放边界与慢连接

- 用例级别：L5
- 操作步骤：核查 PV1 的 `sess_005`、`sess_006`。分别用环内水位、落后于回放环的水位和旧代际重订阅，同时让慢端积压并由健康端取消。
- 预期结果：环内只补缺失增量，序号连续且无重复。越界与换代分别遵循原有 `StreamLagged`、`StreamReset` 语义，慢端不阻塞健康端接收取消终态。

### CPS-006 卸载、重建和停机排序

- 用例级别：L5
- 操作步骤：核查 PV1 的 `sess_047_recovery_continues_cancelled_unload_and_waits_for_clean_flush`、`sess_047_late_snapshot_after_unload_cannot_replace_rebuilt_actor` 和 `sess_048`。取消卸载发起者，阻塞旧驱动关闭并请求重建，再释放屏障。另测迟到快照和恢复等待期间停机。
- 预期结果：旧驱动完成关闭、快照刷净后才完成重建，关闭及原生恢复各一次，迟到结果不能替换新实例。停机唤醒等待者，排空卸载并拒绝新准入。

### CPS-007 公共接口与全仓回归

- 用例级别：L6
- 操作步骤：对照本阶段基线核查控制面导出、公开方法签名、端口及包依赖差异。执行 PV1 至 PV3，沿进程内客户端握手、授权、会话输入、审批应答、事件订阅到关闭核对对应集成测试与断言。
- 预期结果：原调用方无需迁移，控制面未新增公开类型、端口或依赖方向。握手授权后才可操作，客户端收到唯一裁决和有序事件，连接按原路径关闭。控制面、工作区边界及全仓必跑项均通过。
