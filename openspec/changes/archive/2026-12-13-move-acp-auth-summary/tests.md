# Tests

## 共用执行条件与真实边界

在仓库根目录使用锁定依赖，对照基线 `3150544e` 的 `crates/harness-protocol/src/engines/acp/external_auth.rs`。测试使用合成敏感标记、隔离临时目录、回环随机端口及受管模拟驱动进程，结束或取消后回收进程树与临时资源。使用真实管道收发 JSON，浏览器端口用记录器，不启动真实浏览器或厂商服务。零命中、缺环境或跳过的检查分列为 not-run。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | AUTHMSG-001 |
| proposal.md | Success Criteria | SC2 | AUTHMSG-001、AUTHMSG-002、AUTHMSG-003 |

## Cases

### AUTHMSG-001 协议错误、稳定原因码与依赖边界

- 用例级别：L1/L3
- 操作步骤：运行 `cargo check --workspace --all-targets --locked`、`cargo test -p auriga-harness-protocol --lib --locked` 与 `cargo test -p auriga-node --test workspace_dependency_rules --locked`。逐项比对十个错误变体、reason_code 和 Display，搜索协议库原提示及仓内旧方法调用，检查平台校验与依赖清单差异。
- 预期结果：编译和门禁通过。十种错误均保持无载荷，原因码与基线逐一相同且互异，Display 仅返回原因码。协议库无原中文提示及 safe_summary 接口，仓内调用已迁移。平台安全校验不变，协议库工作区依赖仅 platform。

### AUTHMSG-002 拦截提示逐字一致与主子会话隔离

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-harness-runtime --lib --locked`。逐一对照基线十条提示，向 ACP 适配器的 blocked_url_auth_observer 输入错误通知，覆盖缺失、空白、主会话、已登记子会话、未知会话及主路由未初始化时带非空标识的通知。核对通道中事件内容及条数。
- 预期结果：私有映射仅接收错误枚举，十种提示含空格和标点均逐字一致。缺失、空白和主会话标识分别只产生一个 subagent_session_id 为 None 的 BlockedExternalUrlAuth，已登记子会话仅发至对应子标识。未知会话和未初始化时带标识的通知不发事件。摘要无原始地址、查询值或片段。

### AUTHMSG-003 授权取消、权限及下行线缆回归

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-node --test elicitation_barrier_e2e d10b --locked`、`cargo test -p auriga-node --test harness_governance_d1_d11_e2e --locked`、`cargo test -p auriga-node --test standard_acp_interop acp_resume_and_load_refresh_observed_without_loopback_override --locked` 和 `cargo test -p auriga-control-plane --lib url --locked`。沿模拟驱动、协议解析、运行时、控制面至客户端检查危险链接和合法授权的完成与取消，检索私密标记，核对启动参数与实际请求帧。
- 预期结果：危险链接立即回复 cancel，不增加待决项，仅投射脱敏只读诊断。合法授权仅 LocalOwner 可打开与裁决，确认或取消保留原请求关联及 accept 或 cancel 回复，完整链接与私密标记不进入诊断、日志、存储和外发事件。启动无多余非入口参数，常规新建与 turn/start 的未改项省略或为 null，resume/load 后首轮不回传观测值，不因授权提示引入额外重启、探测或提示前缀变更。
