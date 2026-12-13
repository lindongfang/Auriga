# 控制库回执设计

## Context

见 proposal.md。v7 的 outcome_json 来自 domain/ops.rs 对整个 CommandOutcome 的序列化，扩展事务用 json_set 补计数。改名可在静默期取到含 idleWarning 的摘要。

## Goals / Non-Goals

将可重放事实与当前状态分开，保持单写线程和现有准入。无旧线缆适配、无下行参数或驱动生命周期调整，无跨库分布式事务。

## Decisions

### 集成审查后的约束

- IT-01、QA-I01、AT-01。初读与刷新共用每节点读取令牌，订阅使未完成读取中的未归档部分失效，重连还须核对连接实例。驱动配置到达后按当前已接纳的列表选择会话。用可控的延迟应答在两个浏览器内核验证。
- IR2-01。真实订阅只含未归档项，不能代替全量查询。列表与订阅乱序时按连接和节点核验最近一次查询，只从其结果补入归档项，重号时以较新的活动项为准。模拟端采用相同的订阅范围。
- IT-02。载荷摘要不涵盖外部清单。只读校验同时读取库内节点标识和指纹，不一致时拒绝，未登记身份的旧库不能凭清单保留回执，恢复时轮换身份。
- QA-I02、AT-02。由两个临时宿主经握手创建，分组删除源与派生会话，重启后重放三个请求。恢复沿用真实宿主备份用例，核验恢复后同键创建的标识。

### 操作清单

下表每行列出成功 data 的允许字段及首次与重放共用的示例值。沿用 action，未列出的运行期命令不写。所有行的确定性失败统一保存错误类别和受限提示码，例如 InvalidRequest 对应固定非法请求提示，首次与重放使用同一安全提示，禁止直接保存 message。保留既有分类与必要的可操作提示。新增命令须经穷尽匹配或清单测试。

| action | 结果字段和重放样例 |
| --- | --- |
| session_create | sessionId=S, generation=tg1_0000000000000001_0000000000000001 |
| session_rename、session_config_update | sessionId=S |
| session_archive | sessionId=S, archived=true |
| session_delete_hard | sessionId=S, deleted=true, nativeDeleteAttempted=false, nativeDeleteSucceeded=false |
| session_prompt | sessionId=S, runId=R |
| session_cancel | accepted=true（库内以取消成功重建） |
| session_steer | sessionId=S, runId=R, turnId=T |
| session_fork | sourceSessionId=S, forkedSessionId=F, generation=tg1_0000000000000001_0000000000000001 |
| session_revert | sessionId=S, generation=tg1_0000000000000001_0000000000000002, revertedToTurnIndex=1, filesystemUnchanged=true |
| session_review | sessionId=S, runId=R, generation=tg1_0000000000000001_0000000000000001 |
| external_session_prompt | sessionId=S, generation=tg1_0000000000000001_0000000000000001, runId=R 或空, newlyRegistered=true |
| approval_decide | sessionId=S, approvalId=A, applied=true |
| elicitation_respond | sessionId=S, elicitationId=E, status 为原确认枚举 |
| device_approve | deviceId=D, authGeneration=2, role=notifier |
| device_revoke | deviceId=D, revoked=true, authGeneration=3 或空 |
| pairing_request_decide | requestId=P, status 为裁决枚举, approvedDevice 为空或仅 deviceId=D, authGeneration=2, role=notifier |
| push_target_register | pushTargetId=Q, notifierDeviceId=D, updatedAtMs=1 |
| push_target_unregister | removed=true, pushTargetId=Q 或空 |
| read_only_extension 的 enable/disable/grant/revoke | extensionId=X, version=1, subscriptions 和 grants 为声明与获准事件枚举列表, enabled=true, pending=1, received=0, failures=0, enqueueErrors=0；库内另记提交 revision |

改名和配置只发 sessionId，订阅修订号决定当前状态，缺摘要时重新查询。创建能力从摘要获得。版本 1 同步更新生成物、模拟端及真实消费端。ReceiptUnavailable 用于不可安全重建结果，提示核实，断线与切节点禁止自动续发。

依据 device-trust 的单向降权契约保留实际授予角色，禁止从申请值推断。CLI 的当前设备详情按需查询，不将完整设备摘要存入回执。回执错误 ReceiptUnavailable 的线上值为 receipt_unavailable。控制库直接启用工作区已有 serde 与 serde_json，限封闭库内类型及一次性转换，不向线上类型添加存储职责。

### 去重与权限

先由 ingress 和 TrustGate 复核授权与命令权限。保留 (client_id, request_id) 主键、原指纹、created_at_ms，类别与版本不入键。主体依据来自有效授权，本机与远程分域，远程绑定已核验的设备公钥摘要与角色，重配同主体且仍有权限才可读。持久、在途和未落库审批均先防异参冲突，再检查主体，无法证明一致时不得共享结果。撤权连接断开。单节点 24 小时、每客户端 512 条默认上限不变，启动与低负载分批清理，逻辑过期独立判断。

控制面端口与控制库各自定义封闭结果，node 显式转换。库内增加 kind、receipt_version、主体依据和严格解码载荷，拒绝未知版本、字段和类别错配。内存替身同语义。扩展 status 保留双窗口检查，变更在单事务内校验 revision、更新策略、取得计数并写最终回执，返回已提交值，任一失败回滚。发布标记不随命令淘汰。

### 生命周期

硬删除保留限期最小结果及独立审批审计，分叉两端标识不级联删除。恢复只在隔离区操作，同身份按类别清除扩展回执、授权和积压，异身份轮换时清空全部回执、配对与绑定，校验通过后安装，保留原库备份。备份之后的结果未知。

## Risks / Trade-offs

- 外部副作用无法由库事务回滚 → InternalUnavailable 瞬态不缓存，已应用审批继续内存保护与补写，其他写失败告知结果未知，禁止客户端自动重发。
- 异常泄漏 → WorkspaceRecord、设备、回执和查找结果自定义脱敏调试，错误只给阶段与稳定分类。禁止记录原始 SQL、路径、目标、正文和 JSON。
- 旧失败无 action → 专门旧失败类别按原指纹去重，不猜测成功或主体。未知归属的旧失败在恢复时禁止披露、仅保留去重标记。

## Migration Plan

v7 到 v8 先在线备份再单事务重建表。仅迁移模块按旧结构解码成功与失败并提取允许字段，旧扩展无 revision 时显式记录历史未知。无法证实旧主体的记录保留去重保护并返回不可用。损坏或无法安全转换回滚拒启，过新版本不写。原备份按原轮转规则本地保管，恢复副本走相同迁移。仅在临时目录验证，不操作用户数据。

## 出站启动参数与线缆 JSON 对照表

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
| --- | --- | --- |
| 首次建会话 | 保持现有最小入口及用户显式配置，未改项 null 或省略 | 移除上行能力字段不改变下行建态 |
| turn/start、session/prompt、resume、load | 原协议，未修改维度 null 或省略 | 观测值留在实时摘要，恢复不回环 |
| 静默改名、回执重放 | 无启动、无下行帧 | 不清提醒，不触发驱动或二次应用配置 |
