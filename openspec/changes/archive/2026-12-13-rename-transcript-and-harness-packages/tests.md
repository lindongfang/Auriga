# Tests

## 共用执行条件与真实边界

先验证存储更名，再验证协议更名。每步记录提交、独立构建目录、实际用例数和断言结果，集成时在同一干净提交复验。只用临时目录、合成历史和隔离的受管进程，成功、异常和取消后均回收本轮进程树和临时资源。脱敏记录存于 `testing/runs/rename-transcript-and-harness-packages/`。缺环境或零命中记 `not-run`。

存储使用真实 SQLite 与文件系统。下行使用真实宿主或协议库、子进程和标准输入输出，对端为可控协议桩，采集子进程实际收到的参数和逐行 JSON。此证据不代表真实厂商工具或在线模型验收。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/session-transcript/spec.md | `transcript.db` v5 架构无损迁移与回合锚点/Diff/Usage 持久化 | v5 建库、v1–v4 单事务无损迁移、高版本只读拒启与 Anchors/Diff/Usage 存取 | TRNS-025、TRNS-026、TRNS-028 |
| specs/session-transcript/spec.md | 受管只读 `df-` Diff Blob 写入与原子 `revert_session_turns` 换代裁剪 | 保留前缀防抢占、`df-` Blob 登记及 `revert_session_turns` 原子裁剪与独占垃圾回收 | TRNS-026、TRNS-027 |
| specs/acp-driver/spec.md | Codex App Server 原生超集协议指令与遥测通知解析 | 原生超集 RPC 线格式往返、`-32601` 精确映射与遥测通知容错脱敏 | ACP-096、ACP-097、ACP-098 |

## Cases

### TRNS-025 空库、历史版本和未来版本的打开边界

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-transcript-store`，核对空库、v1 至 v5 各版带历史库和 v7 拒启用例。对照迁移事务边界及拒启前后文件字节。新库写入锚点、Diff、Usage 和首次非空创建时间，再以空值和不同时间更新，分页并关闭重开。
- 预期结果：空库建为 v6，各旧版在单事务内升到 v6，旧历史完整且旧行创建时间为空。分页与冷恢复保留锚点、Diff、Usage 和首次非空时间。v7 明确拒启且文件字节不变。

### TRNS-026 更名前写入的历史与附件原位读取

- 用例级别：L6
- 操作步骤：从基准提交 `757d6903` 导出旧源码，用临时消费者调用旧存储包，在空目录写入有唯一标记的历史和关联二进制附件，排空写线程后退出。记录会话、代际、条目标识、附件标识、内容及相对位置。另起仅使用新存储实现的消费者打开同一目录，按原标识分页、恢复并读取附件。禁止重新导入或补写数据。
- 预期结果：原 `transcript.db` 仍为 v6，原 `blobs/` 下的附件按原引用逐字节可读，历史顺序、标识和正文一致，未另建替代库。任一读取失败即停止后续更名。

### TRNS-027 Diff 附件归属和回退事务

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-transcript-store --test superset_v5_and_revert`。先从临时附件接口抢占 `df-` 标识，再由宿主写入两轮带独占 Diff 附件、锚点的历史。以 `before_turn_index = 1` 回退，检查分页、引用表、文件和占用统计，并核对写入排空失败分支。
- 预期结果：抢占返回 `InvalidBlobId`。成功时新代际只保留第 0 轮事件、子代理索引和锚点，创建时间不变，水位和下一轮索引按前缀重置。保留附件登记为 `diff`、可读且计为非孤儿，裁剪轮独占文件和引用清除。排空失败不发布半完成的新代际。

### TRNS-028 两步更名各自的构建与隔离护栏

- 用例级别：L5
- 操作步骤：每步执行 `cargo metadata --locked --format-version 1`、`cargo build --locked --workspace` 和 `cargo test --locked -p auriga-host --test workspace_dependency_rules --test harness_governance_rules`。比较基准清单、锁文件、依赖图及扫描根实际命中的源码，核对当前文档命令和路径。
- 预期结果：七包数量不变，宿主消费对应新包，已迁移包无旧别名或重复版本。存储包工作区依赖仅 protocol、platform，下行包工作区传递依赖仅 platform，远程网关仅 protocol。双库隔离和驱动护栏覆盖新目录，不因空扫描误过。无新增依赖、客户端协议或 TypeScript 变动。

### ACP-096 原生请求、异常映射与遥测脱敏

- 用例级别：L5
- 操作步骤：执行 `cargo test --locked -p auriga-harness-protocol`，对照协议往返与跨进程收帧，依次检查显式 effort、steer、fork、revert 和四种 review 目标。对 revert 返回 `-32601`，穿插带扩展字段的 Diff、补丁、含大数的用量和回退通知及未知变体，再发送有效响应。以合成路径、补丁和提示词标记核查错误输出。
- 预期结果：Codex 出站帧省略 `jsonrpc`，`turn/start` 只携带显式配置，`turn/steer` 使用活跃 `expectedTurnId`，`thread/fork` 关联正确，`thread/revert` 使用 `threadId` 和 `beforeTurnId`，仅返回 `CapabilityUnsupported`，无 rollback 重试。`review/start` 四种目标均为 inline。已知通知解析正确，未知扩展不打断后续响应，日志、Display 和 Debug 均不含标记。

### ACP-097 实收参数、初始化身份与恢复后的零覆写

- 用例级别：L6
- 操作步骤：先运行 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 构建两个模拟进程的可执行文件，再运行 `cargo test --locked -p auriga-host --test harness_governance_d1_d11_e2e` 和协议包的 `acp_driver_integration`、`codex_app_server_mux` 集成测试。从受管子进程核对原始参数、ACP 初始化和新建会话。令对端返回非默认模型及配置，分别走 Codex resume 和 ACP resume/load，比较恢复前后普通回合与仅显式调整 effort 的对照帧。
- 预期结果：Codex 实收仅 `app-server --stdio`，声明式 ACP 逐项保留入口参数及空格，无额外参数或隐式环境改写。ACP 初始化 `params.info.name` 精确为 `auriga-harness-driver`。新建仅传必要绑定，恢复复用原生标识。常规 `turn/start` 与 `session/prompt` 未改配置均省略或为 null，无额外配置调用、观测值回传或重复提示词前缀。显式 effort 仅影响目标维度和会话。

### ACP-098 单连接取消与进程回收

- 用例级别：L5
- 操作步骤：运行协议包的 `codex_app_server_mux`、`acp_driver_integration` 与 `event_stream_transport` 测试。在同一受管连接交错两会话请求，取消其中一个并让另一个继续收帧，检查反向权限请求取消和最终关闭。
- 预期结果：取消仅终止对应请求，另一会话保持正确关联并可继续使用原连接，无串帧、额外拉起或重放。待决权限请求可结束，关闭后本轮进程树无残留。
