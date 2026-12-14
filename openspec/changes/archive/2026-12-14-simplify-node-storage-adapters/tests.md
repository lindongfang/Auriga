# Tests

## 共用执行条件与真实边界

以干净受测提交在 Windows、macOS、Linux 分别执行。仓库根目录运行下列命令，核实每项断言与非零用例数。只用独立临时宿主目录、合成记录及动态端口。等待均设超时，失败或取消也须解除屏障、关闭宿主、回收本次子进程与临时文件。缺环境或缺断言记为未验证。

按 ADR-0043、长期规格及 integrate-main-backend 增量验收。宿主测试走真实本机协议入口、会话 Actor、存储适配器及两份 SQLite 文件。仅下行驱动、故障及阻塞时机受控，不验证真实模型、远程链路或界面。下列新增断言须随实现入库。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | NSA-001 |
| proposal.md | Success Criteria | SC2 | NSA-002、NSA-003 |
| proposal.md | Success Criteria | SC3 | NSA-004、NSA-005、NSA-006、NSA-007 |

## Cases

### NSA-001 存储依赖与业务分层

- 用例级别：L1
- 操作步骤：运行 `cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules`。对同一生产检查函数分别传入真实依赖图及仅为控制库增加平台直接边的内存副本，保留各层越界负例。
- 预期结果：真实控制库工作区直接依赖只有协议包，副本明确拒绝平台边。两库闭包均无对方和 Node，Node 生产无直接 rusqlite。业务层不得直接访问具体库或适配器。

### NSA-002 独立验证四个转换方向

- 用例级别：L3
- 操作步骤：运行 `cargo test --locked -p auriga-node --lib`。分别手构端口和库侧的工作区、会话记录，用互异的同类型字段值，覆盖可选项缺省和非空。对四个转换函数逐字段比对独立预期。核查控制适配器内两张字段表与宏展开逻辑。
- 预期结果：每种记录只声明一次映射，两个方向各自穷尽解构与构造，无通配、默认填充或往返自证。任一侧增删字段均无法静默通过。签名、审批、推送、回执与备份元数据仍显式处理。

### NSA-003 控制端口一致性与失败分类

- 用例级别：L5
- 操作步骤：运行 NSA-002 命令及 `cargo test --locked -p auriga-node --test storage_integration`。对内存和真实库执行相同的工作区登记、会话创建与更新、查询、重复创建、无效输入、审批和回执查询。补测双向错误转换、失效授权以及存储不可用，核对协议重试标志与基线。
- 预期结果：两实现的可比记录、修订号和错误一致，真实库重开结果稳定。AlreadyExists、NotFound、InvalidInput 分别保留并归 InvalidRequest，Unavailable 归 InternalUnavailable，重试判定不变。越权不落控制变更，损坏回执不当作未命中。

### NSA-004 历史分页边界与交付复验

- 用例级别：L5
- 操作步骤：运行 NSA-002 命令及 `cargo test --locked -p auriga-node --test transcript_anti_bloat_host`。用真实展示库依次查询无代际、已有代际普通页及跨页拆分同轮的有界正反向页。续读时更换代际，另在交付屏障处撤权或取消请求。
- 预期结果：无代际页代际为空、水位为零、边界显式为零且首尾完整。普通页边界及完整标志均缺省。有界页位置和首尾标志反映真实拆分，续读无重漏，结构化字段保真。旧游标失效，撤权后不交付，取消不会卡住后续查询。

### NSA-005 独立迁移、排空、回滚与备份

- 用例级别：L5
- 操作步骤：运行 NSA-003 的库与集成测试、`cargo test --locked -p auriga-control-store -p auriga-transcript-store` 和 `cargo test --locked -p auriga-node --test m2_lifecycle_external_backup daem_01`。分别打开旧版、故障迁移及过高版本样本，尝试控制库并发打开。写入不同控制、展示与大载荷标记，排空重开，将控制备份恢复至全新目录。
- 预期结果：旧记录分别迁至控制 v9、展示 v7 后可读。失败事务不留部分写入，另一库已提交数据不受影响，高版本文件字节不变。控制库第二写者被拒，关闭后可重开。两写线程排空后各自数据完整，恢复保留控制记录且不含展示正文、展示库及大载荷。

### NSA-006 展示写失败不重做控制操作

- 用例级别：L6
- 操作步骤：运行 `cargo test --locked -p auriga-node --test headless_session_loop`。经真实本机控制入口以固定请求号创建会话，确认登记及回执已提交，随后在同一会话触发受控回合，放行目标事件前用展示库 inject_fail_next_write_for_test 触发实际批写失败。查询缺口，在有效窗口内同主体同键同载荷再次请求创建会话，核对控制记录、应答及执行计数。
- 预期结果：故障确实命中目标会话，展示缺口可见，已生效控制结果保留。重复请求遵循原回执语义，业务副作用只发生一次，后续独立命令正常定序。

### NSA-007 队列饱和期间继续定序与取消

- 用例级别：L6
- 操作步骤：运行 NSA-006 命令及 `cargo test --locked -p auriga-transcript-store --test transcript_integration trns_003`。以 daem_004 为基础，屏障确认展示写线程阻塞并填满队列，保持阻塞，驱动同一会话后续事件并请求取消，限时读取实时流，最后释放并停机重开。
- 预期结果：有队列满与缺口证据。解除阻塞前即可观察后续递增序号和取消处理，未重复派发。释放后正常排空退出，无遗留子进程，缺口不被误报成完整历史。
