# Tests

## 共用执行条件与真实边界

- CDRT-001 至 CDRT-009 全部必验。按[提案](proposal.md)覆盖内部调整，主归属 `acp-driver`，交叉核对 [ACP-035、ACP-036](../../../testing/suites/acp-driver/tests.md#L313) 与 [SESS-011](../../../testing/suites/session-execution/tests.md#L128) 的相关约束。保留原有用例及其适用范围。
- 基线 `c7caae438ec822607ef163d63ab18712916167e4` 与 `fd86034a04fbccdff6e9bfd7a4e0d974f04da34b` 仅有上一批验收记录差异。`testing/runs/backend-baseline/batch2-before.txt` 和 `testing/runs/backend-baseline/batch2-legacy.txt` 仅证明旧入口已有覆盖。开发者先在未改生产代码上加 CDRT-005 的受管回归和可用旧入口执行的对照，留存跨树失败断言、实收帧与进程的脱敏统计。修复后同输入、特性和期望复跑。独立验收核对前后测试差异，编译失败、超时或未触发混合通知均不能证明原缺陷。
- 从仓库根目录按 [README](../../../README.md#快速开始) 和[受管测试指南](../../../testing/guides/driver-conformance.md)准备依赖，同一工作树的测试和夹具使用同一构建目录。仅用合成数据和本次构建的受管程序。隔离登录环境、工作区、数据目录、进程登记及所需的本机端口。用有界等待和明确的收发信号控制顺序，排空两侧事件后检查遗漏、重复及迟到项。成功、失败、取消和超时均释放本次资源，核对系统和受管登记中本次进程归零，清理本次临时目录。
- 所有涉及下行的 L5/L6 均按[设计对照表](design.md#出站启动参数与线缆-json-对照表)核对适用阶段。用受管进程实收的启动参数、进程号和完整原始帧逐连接比对，包含通知、辅助请求及无方法名的回复。动态编号按本次请求逐个关联。核对未改项零覆写、恢复不回写观测或历史、无额外探测、启动、重发或热绑定变序。合成原文只在临时夹具内比较，失败只报告类别和计数，禁止打印原始帧、路径、环境或敏感标记。真实账号及付费模型禁用，[真实驱动专项](../../../docs/plans/backend-refactor/overview.md#专项验证)单列 `not-run`，不据此推断模型缓存命中率。
- 独立验收与审查使用同一干净提交。Windows、macOS、Linux 分别记录系统、工具链、提交、命令、特性、用例名、实际执行数、退出码和脱敏结果，存入 `testing/runs/confirm-codex-delegation-routes/`。新增断言随实现入库，核对命令确实命中。仅夹具待机、零匹配、缺环境或入口均记 `not-run`，断言失败记 `failed`，必验项未执行、失败或部分覆盖均不得放行。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | CDRT-001、CDRT-002、CDRT-004、CDRT-005、CDRT-009 |
| proposal.md | Success Criteria | SC2 | CDRT-001、CDRT-004、CDRT-005、CDRT-006 |
| proposal.md | Success Criteria | SC3 | CDRT-002、CDRT-003、CDRT-004、CDRT-007 |
| proposal.md | Success Criteria | SC4 | CDRT-002、CDRT-005、CDRT-007、CDRT-008、CDRT-009 |

## Cases

### CDRT-001 同一通知的来源、登记和确认顺序

- 用例级别：L1/L3
- 操作步骤：执行 `cargo test --locked -p auriga-harness-protocol --lib codex_app_server::mux::tests`。同一连接先登记根 A、B，A 已有子线程 K，B 已有 Y。分别用 `item/started`、`item/completed` 向 A 发送 `collabAgentToolCall`，外层和发送者含不同首尾空白，接收者为 `[" Z ","Y","K","X","Z"," X ",""," ","A","B"]`。在观察器内查询归属，记录原通知和确认顺序，再从队列取值核对。另测 K 自指和回指 A、全部冲突、外层与发送者不符、空列表、普通增量及无绑定外层。检查 `route_notification` 的锁范围和入队路径。
- 预期结果：同一次路由表加锁完成来源核验、登记和结果构造。观察时 X、Z 已归 A，Y 仍归 B。观察器先于队列，二者只各收到一次同一结果，确认值严格为 `Some(["Z","K","X"])`，原通知的空白、重复、拒绝项及其余已解析字段不变。有归属但委派全部拒绝时为 `Some([])`，普通通知为 `None`，无绑定时两端均零投递。无效输入不新增归属。

### CDRT-002 两类入口、同步登记与失败回滚

- 用例级别：L3/L5
- 操作步骤：执行 `cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux`，核对 `main` 的测试列表、逐项输出和总数，包含 CMUX-001 至 CMUX-005、P3HD1 及本批断言。自定义入口仅按首参数子串筛选，定向复核用 `cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux -- CMUX-004`。同连接并存旧、新路由，分别创建及恢复，响应后同批紧跟委派与首个交互。覆盖可解码但 `thread.id` 为空的恢复、无有效根的创建、冲突注册、请求被取消或超时及迟到响应。新入口分别在有、无新观察器时传入旧观察器。
- 预期结果：根在读线程处理响应时登记，恢复可用已请求编号，创建无根则失败。旧观察器与接收端各得未裁剪原通知，新入口仅交付只读结果，单路只有所选的一条有界队列。混用返回 `InvalidPayload`，未分配路由、未发送请求。其他失败按既有分类退出，活跃数回到尝试前，旧路由及在途交互不受损，迟到响应不复活失败绑定。成功组首个交互可答且只答一次。

### CDRT-003 观察重入、同名重绑与慢消费者隔离

- 用例级别：L3/L5
- 操作步骤：复跑 CDRT-001 和 CDRT-002 的入口。让同步观察器重入查询和注销，注销期间重绑同名根。另在旧队列留一条已确认结果，注销后复用根和子线程号，再用另一连接首槽复用相同编号，延迟读取旧结果并逐一调用 `matches_notification`。让 A 挂起审批及提问，分别触发显式注销、句柄释放、通知队列满、丢弃接收端后再投递及传输关闭。用配置容量 1 核对第 16、17 条边界，另查默认容量。让 B 同时收发并检查两路挂起数、取消信号与实收回复。
- 预期结果：回调期间路由表锁与发送端锁均可取得，无死锁或转投。旧结果只匹配旧分配，旧句柄存活性另判，保留结果不阻止资源释放。默认容量 1024，最小 16，超额隔离 A。新入口检测接收端丢弃时关闭本路，旧入口维持原行为。单路关闭清空该路等待，可写且未撤销的挂起请求逐号仅回 `cancel` 或空答案，B 仍可完成。传输关闭则两路均终止、计数归零，无悬挂或重复回写。

### CDRT-004 运行库观察、发布等待与异步转换

- 用例级别：L3/L5
- 操作步骤：执行 `cargo test --locked -p auriga-harness-runtime --lib ::drivers::codex::` 和 `cargo test --locked -p auriga-harness-runtime --lib reverse_receipt`。对照创建和恢复的实际接线，分别在空闲、回合中送入确认 X 且原文另含 Y 的通知，再送全部拒绝、来源不符、旧绑定结果和旧根回合帧。用受控上行队列暂停委派发布，分别紧接 X 的审批或提问，核对观察后的发布信号、事件序列和完成回执。分别解除阻塞、关闭上行、触发停止、等待超时或由对端撤销。复查两个消费者及反向回执测试的登记路径。
  另按 CDRT-005 的空白样本核对线程号比较、反向交互的发布信号查找、直接父级和事件归属。完成通知的 `agentsStates` 以规范键 `X` 给出完成状态，接收者写作 `" X "`，随后再送不同空白写法的 X 终态。当前根回合编号用 `"turn"`，夹入同根旧回合 `" turn "` 的增量和终态，工具调用号和字符串请求号也保留首尾空白。
- 预期结果：仅为 X 建立本绑定的发布信号，重复观察不重置已发布状态。两处均只用本次确认列表，无按原名单二次认领、另排队配对或查询最新归属。委派成功入队后才放行首个交互，阻塞时读线程仍能分流。撤销按请求号和所属路由生效，跨树撤销无效。未成功发布时不得放行或代为同意，等待有界退出。诊断可先于委派，归属仍准确。错绑定不进入消费，旧根回合增量及终态不污染当前回合，保留停止优先级。
  仅在线程绑定、比较、发布信号查找和事件归属时去掉线程号首尾空白。X 的不同写法共用一个发布信号和终态标记，按已确认的 `X` 查 `agentsStates`，委派更新为完成且仅发一次子终态。原通知字段、回合号、工具调用号和回写请求号保持原值，两个根回合编号仍可区分。

### CDRT-005 同一守护两棵会话树的混合委派与首个交互

- 用例级别：L6
- 操作步骤：用 `cargo test --locked -p auriga-node --test mock_codex_app_server --test codex_app_server_interop --test elicitation_barrier_e2e -- routed_ acp_036_ acp_046_codex_ codex_subagent_diagnostic --test-threads=1`，新增混合回归以 `routed_` 筛选。由进程内客户端经 `HeadlessHost`、两棵树各自的 `SessionActor`、运行库及协议客户端到同一个受管 `mock_codex_app_server`，仅替换厂商对端。先用不含空白的线程号独立复现跨树错误。订阅两路，先确认 B 已委派 Y，再让 A 委派 `[X,Y]`，同批无间隔紧跟 X 首次审批。重置隔离样本改为首次提问。两组均交错发送 Y 的审批、提问、未知反向请求和两路增量。按根和子标识收齐事件，由正确会话回复，核对原生编号、两路终态和子会话查询结果。
  独立重跑首次审批、首次提问两组，每组仍用同一连接承载两棵树。外层线程写作 `" A"`，发送者 `"A "`，接收者 `[" X ","Y\t"]`，紧跟的首个审批用 `"X\t"`、首个提问用 `"\tX"`。后续交替使用 `"X "`、`" X"` 发送子增量和终态，根增量和终态分别用 `"A\t"`、`"\tA"`。夹入带空白根线程号的旧回合帧，并交错送入 Y 的交互和诊断。分组记录实收回复与事件。
- 预期结果：修复前可在 A 观察到误认 Y 的委派，单独 CMUX-004 可同时通过。修复后两根同一进程、一次握手，A 仅有 X，B 仅有 Y，无跨树委派、卡片、正文、诊断或侧表记录。各树独立递增定序，首次待决卡在本树对应委派后出现且仅一次，状态更新不计作新请求。Y 的未知请求回一次 `-32601`，脱敏诊断只进 B。逐号核对决策和答案，两个根都正常完结且无尾随串流。
  两种空白对照与各自普通组的归属、顺序和次数一致。X 的委派先于首次审批或提问，交互可正常答复，原生决策和答案字节不变。X 的增量和唯一子终态均归 A 下的同一个 X，Y 只归 B。旧回合无展示或提前结束，当前根增量可见且只由当前回合终态正常收尾。

### CDRT-006 多次委派、嵌套和无效来源

- 用例级别：L5/L6
- 操作步骤：复用 CDRT-005 的 `routed_` 入口及 `cargo test --locked -p auriga-node --lib sess_011_`。在同一根回合让工具调用一对 X 发送开始、重传与完成，工具调用二再次委派 X，再由 X 委派 Z。交错子增量与重复子终态，按委派键和父作用域汇总流中更新。另发外层 A 却声称 B 发起、X 回指 A、自指、空标识、全冲突及无路由样本。对从未绑定的线程分别发送审批、提问和未知反向请求。
- 预期结果：同一条目和子线程的 `collab:{id}:{child}` 仅更新同一记录，允许多帧更新。两次不同工具调用保留两个独立委派，根父级在 Node 归一到业务根，Z 的直接父级为 X。子终态仅发布一次且不终止根回合。无效来源不建立委派、等待或虚构子节点，未绑定请求分别收到取消、空答案和 `-32601`，不向任意会话广播。

### CDRT-007 卸载恢复、定向取消和守护换代

- 用例级别：L6
- 操作步骤：执行 `cargo test --locked -p auriga-node --test mock_codex_app_server --test codex_app_server_interop -- routed_ acp_035_ acp_036_ acp_052_ issue_426_ --test-threads=1`。在双树受管链路上卸载 A，保留 B，注销后、重新绑定前发送旧线程迟到帧，再按原编号恢复 A 并测试首个合法委派与交互。另测 A 正常中断及忽略中断跨越宽限期，两组均保持 B 活跃。结合已有复用连接断开与守护换代回归，检查失败尝试的根登记、回调、事件通道和新尝试之间的隔离。
- 预期结果：先注销本地 A，再按目标退订，无绑定期间的帧不投递。恢复只接收本次绑定的确认结果，无旧等待、诊断或答复遗留。中断仅针对 A 的当前回合一次，正常取消后可复用，超时仅目标失败。B 与后续健康会话继续使用同一守护。只有既定故障或换代分支可更换实例，旧代和失败尝试不能污染新绑定，不新增业务重试或补建。

### CDRT-008 原生报文、缓存边界与错误脱敏

- 用例级别：L5/L6
- 操作步骤：执行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2 --nocapture`、`cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test codex_app_server_interop --test harness_governance_d1_d11_e2e -- issue461_codex_risk_errors d4_d5_d7_ --test-threads=1` 及 `cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact`。结合 CDRT-002、CDRT-005 和 CDRT-007 的完整实收记录，逐项比对创建、两轮输入、释放恢复、审批选择与取消。为只读结果的原通知、标识和确认项设置不同合成标记，检查常规及展开调试输出和错误链。
- 预期结果：默认 Codex 仅 `app-server --stdio`，显式测试注册按声明启动。逐连接只握手一次，`model/list`、退订及其他辅助帧的次数与时机符合基线。仅按用户选择交付配置，恢复不带历史覆写，常规回合未改维度省略或为 `null`。输入空白、多字节、结构化顺序及原生审批扩展、大整数词法完整。无额外模型调用、配置、历史重放、驱动切换或热绑定顺序变化。未知方法、鉴权、策略及配额错误分类保留，结果调试仅含类型和计数，公开输出无标记。

### CDRT-009 工作区外兼容与工程门禁

- 用例级别：L3/L5
- 操作步骤：执行 `node testing/ci/harness-consumers.mjs`，在协议消费者中以完整旧字段字面量构造 `CodexThreadRouteConfig`，显式标注原回调和两种旧方法的 `mpsc::Receiver<CodexServerNotification>`。另编译新方法、借用访问器与句柄匹配调用，核查公开重导出和结果的可见性。运行 `cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`。按[工程入口](../../../README.md#快速开始)核对 `npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web` 和 `cargo deny check` 的实际结果。
- 预期结果：独立驱动、协议及注册表消费者在默认与关闭路径依赖默认特性时共六组离线编译和生产依赖树均通过。旧调用无需补字段或改签名，新结果不允许外部构造、修改或序列化，不暴露路由表。保留 12 个 Rust 包和既有依赖方向，协议层工作区生产依赖仅有平台，运行库不依赖 Node，无新增产品依赖或锁文件变化。分层、驱动治理、真实构建、三平台产品测试、协议契约及 Chromium、WebKit 双内核检查均通过，安全和供应链分别留证。
