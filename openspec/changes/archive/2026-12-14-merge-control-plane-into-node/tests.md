# Tests

## 共用执行条件与真实边界

在同一干净提交的 Windows、macOS、Linux 仓库根目录执行。CPN-001 覆盖 SC1，CPN-002、003 覆盖 SC3，CPN-004 至 006 覆盖 SC2，CPN-007 验证增量场景。执行 `cargo test --locked -p auriga-node`，核对各例实际命中的测试名、数量和断言。零命中不能算通过。缺环境记 `not-run`，脱敏日志存入 `testing/runs/merge-control-plane-into-node/`。

每例使用临时宿主目录、测试设备与测试证书，监听回环随机端口。成功、失败和取消时都关闭连接、回收所建进程树并清理临时资源。L6 使用实际 Node、进程内通道、本机 Owner IPC（进程间通信）及远程 WSS（加密 WebSocket），只替换下行模型服务。L5 用可控驱动与存储制造并发和故障。模拟服务的协议断言不代表真实厂商验收。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-execution/spec.md | 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离 | 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝 | CPN-001、CPN-002、CPN-003、CPN-004、CPN-005、CPN-006、CPN-007 |

## Cases

### CPN-001 节点两入口同源与生产依赖隔离

- 用例级别：L1/L3
- 操作步骤：运行 `cargo build --locked -p auriga-node --lib --bin auri`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules`。对照 Cargo 元数据、锁文件、两入口实际装入的模块路径和 `cargo tree --locked -p auriga-node -e normal,features`。检查现行架构、长期套件和 CI 中的执行命令，运行 `npm run check:spec`。
- 预期结果：库与 CLI 编译同一份四层源码，旧控制面成员及依赖消失，现行命令能命中迁移后的测试。网关的生产工作区依赖闭包仅含协议，双库互不依赖且均不依赖 Node，Node 无直接生产 rusqlite 依赖，与 Client 在生产图互不可达。生产构建未启用测试导出。

### CPN-002 四层方向、端口与信任签发编译边界

- 用例级别：L1/L3
- 操作步骤：运行 CPN-001 的分层门禁和 `cargo test --locked -p auriga-node --doc`，核对真实两入口及违规样例。用合法 SDK 消费者和信任模块内部签发作正向对照，再编译模块外构造授权与令牌、复制令牌、普通消费者访问四层以及启用 `test-support` 后调用签发函数的反例，核查失败位置。
- 预期结果：合法路径通过。逆向导入、经别名或重导出绕过端口直达数据库或下行实现均触发门禁。仅 `domain::trust` 可签发 `ConnectionGrant` 与能力令牌，可见性不宽于 `pub(in crate::domain::trust)`。令牌不可 Clone 或 Copy。反例因目标权限或类型约束失败，旧包名无法解析不算有效反例。

### CPN-003 HPKE 摘要加密与测试解密隔离

- 用例级别：L1/L5
- 操作步骤：核对生产依赖和模块扫描结果，运行 `control_layers_enforce_direction_and_crypto_scope`、`trst_008` 及 `cargo test --locked -p auriga-node --test m5_remote_notifier_and_hpke`。对照其他层引用、生产解密与合法加密样例，用测试接收端解密委托设备的通知。
- 预期结果：Node 生产代码仅在 `domain::trust` 校验公钥、`domain::hpke_digest` 加密，违规样例被拒。解密辅助仅由测试编译。受托方收到可验证密文，外层无敏感正文，未受托方不收该摘要，通知角色无会话写权。

### CPN-004 三种控制通道均拒绝跳过首帧握手

- 用例级别：L5/L6
- 操作步骤：执行 `sess_003` 及 Node 通道集成测试。分别打开进程内、Owner IPC、WSS 原始控制连接，在自动握手之前直接发送合法格式的业务命令。每个通道另建新连接，发送合法 Hello 并读 Welcome 后再发权限内请求。以受控时钟验证 5 秒握手超时和主版本不兼容，核对远程声明与账本角色不符的拒绝路径。
- 预期结果：三种通道各自关闭非 Hello 连接，无 Welcome、业务执行或订阅注册。超时、版本不兼容与角色冒用均拒绝。合法连接各完成一次统一握手并可使用授权内能力，远程权限来自账本。

### CPN-005 撤权主动断连与失效授权复核

- 用例级别：L5/L6
- 操作步骤：运行 `m4_remote_gateway_and_tls` 中的 Owner IPC 与 WSS 联合订阅测试及信任回归。保持本机与已配对远程订阅在线，从本机撤销远程设备，不发送新远程请求即等待断连。通过本机再次修改订阅对象，尝试用已撤销设备重新握手。另在受控入口保留旧授权，推进认证代际后发起请求。
- 预期结果：撤权触发 Goodbye 并断开目标长订阅，无撤权后的新内容送达。旧授权复核失败且不触发下行业务，已撤销设备无法重连。本机仍收到更新。

### CPN-006 主子树审批竞争、取消与审计

- 用例级别：L5
- 操作步骤：运行迁移后的 `appr_001`、`appr_002`、`appr_004` 及补充竞争用例。在同一根会话下分别触发主会话和带子会话标识的审批，对每张卡让本机与远程客户端用不同请求 ID 并发提交有效裁决。核对驱动确认、卡片终态与审计。另起待批，在取消、驱动断开及宿主停机后检查迟到裁决。
- 预期结果：每个审批 ID 仅一次应用、一次驱动答复，审计终态与获胜决定一致，主子归属正确且事件由同一根顺序发布。其他请求不能再次生效。未决审批随取消或故障安全关闭，无迟到放行。

### CPN-007 根会话写权限、冷态能力与活跃回合定序

- 用例级别：L5/L6
- 操作步骤：按 SESS-022 执行迁入 Node 的入口及会话测试和 `cargo test --locked -p auriga-node --test codex_app_server_interop`。用 LocalOwner、RemoteClient、LocalAdmin、RemoteNotifier 分别调用带 effort 的 SessionPrompt 与 ExternalSessionPrompt、SessionSteer、SessionFork、SessionReview。冷态切换驱动握手能力后重试 effort、fork、review。无回合和活跃时分别插话，模拟服务先接收再返回 activeTurnNotSteerable 并继续原流。忙碌、有排队输入及空闲时分别派生和审查，核对源与派生快照，分别等待审查完成和在途取消。
- 预期结果：后两角色均获 Unauthorized，下行调用为零。前两角色按握手刷新后的能力裁决。无回合插话被拒，活跃插话直发且 expectedTurnId 等于权威原生回合 ID，拒收仅使该请求返回 InvalidRequest，原流持续至完成。忙碌或排队时不可派生或审查。空闲派生获得独立逻辑与原生会话、独立代际，源时间线与快照不变。审查进入常规回合与看门狗监管，完成和取消均回到空闲。
