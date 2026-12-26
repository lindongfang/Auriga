# Tests

## 共用执行条件与真实边界

依据[提案](proposal.md)、[设计](design.md)及[插件接入验证](../../../docs/plans/backend-refactor/overview.md#插件接入验证)，DREG-001 至 DREG-014 全部必验。本变更声明 `skip_specs: true`，用例按 SC1 至 SC4 关联。PV1 至 PV6 对应 `plan.md` 中的执行组。

- Windows、macOS、Linux 各用同一干净受测提交，记录提交号、工具链、目标、特性、命令、实际命中名称和数量、退出码及逐例证据。逐例分别列出正向操作、负向对照、适用的故障命中点及清理结果。仅命中名称、未到目标断言、零命中、用例被忽略或缺平台、属主、终端及执行入口时，对应分项记 `not-run`。实际结果不符合预期记 `failed`，所有必验分支都有实证才可记 `passed`。跨平台编译不能替代当地运行。按[验收指南](../../../testing/README.md)隔离本次数据根、测试密钥、工作区、回环端口、进程和编译目录，所有等待有上限，异常或取消也释放屏障、排空任务、回收本次进程树并清理临时资源。
- 先按[快速开始](../../../README.md#快速开始)准备依赖。为本次受测版本单设空的 `CARGO_TARGET_DIR`，同一组预构建与运行沿用该目录。Windows 在同一 PowerShell 进程加载 `. ./testing/ci/windows-owner.ps1`。从仓库根目录执行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run`。先确认两种模拟程序均来自该目录，尤其检查 PV3 的双节点用例。仅使用本次构建的受管程序和合成数据，关闭实机覆盖项。预构建、模拟进程自行启动或其他批次的执行数量均不算本批命中。按[脱敏约束](../../../docs/architecture/operations.md#22-脱敏)只在临时夹具内比较原文，`testing/runs/verify-independent-extension-lifecycles/` 只留计数、分类与比较结果。禁用真实厂商、账号、付费模型和外发。实机 HAPI-011、冻结的 TRNS-038 与 TSREF-006 另记未执行。
- L1 检查构建、分层和公开接口。L5 直接调用真实受检注册表、投递管理、去重服务和存储端口。节点 L6 从 `Node` 或 `HeadlessHost` 的未握手通道，经首帧 `Hello`、统一准入、命令、会话执行体、运行库、控制库与实际接收任务验证。独立工厂是仅依赖驱动接口的可控实现，第二驱动走受管 ACP 子进程的实际标准输入输出。分别报告工厂调用与子进程实收报文。不得预签授权、手发终态或直接写投递表代替节点链路。L5 允许单独注入故障和迟到结果。
- 每次记录节点、会话、代际、回合、驱动实例、接收者、事件标识与授权世代的对应关系。确认受众在线、命令已提交或回调已进入后再切换状态。用同批正常接收者、写入屏障及到期后账本共同证明零投递。`received` 统计本次进程内进入回调的次数，确认以 `extension_delivery.accepted` 和重开后的取件结果为准。用端口、在线备份或停机后只读检查，不在运行期间从另一连接改库。同一所有者的两条连接和重连共用同一客户端标识。跨连接与重启使用互异请求号，状态查询也不例外，仅在明确重放或冲突步骤复用指定键。

**复用与缺口**

1. PV1 运行 `auriga-extension` 的 `dispatch`（启用 `runtime`）和 `auriga-node` 的 `read_only_extensions`、`embedded_lifecycle`、`m5_remote_notifier_and_hpke`。PV2 复跑驱动运行库单元测试及 `driver_model_permission_switch`、`driver_conformance`、`driver_isolation_and_concurrency`。PV2、PV3 分别核实 [`harness_governance_d1_d11_e2e`](../../../crates/node/tests/harness_governance_d1_d11_e2e.rs) 中的共享守护组和静默改名组。对照 [ROEXT-002](../../../testing/suites/read-only-extensions/tests.md#roext-002-同一提供者的两种身份)及[原验收范围](../archive/2026-12-13-add-read-only-extensions/plan.md)。`roext_002_validation` 只检查扩展登记，[工厂夹具](../../../crates/node/tests/driver_model_permission_switch/receipts.rs)在启动后注册，[现有探针](../../../crates/node/src/extensions.rs)能观察内置接收者和改动受众，单独增加 `Recipient` 不会向 `Registry` 登记接收任务。DREG-001 至 DREG-006 需补同一节点的可复跑对照，测试装配仅限 `test-support`。两种顺序均须观测真实登记点，单独交换对象构造、探针设置或命令发送顺序无效。
2. PV3 复跑 `auriga-control-store`、`auriga-node --lib` 及节点的 `storage_integration`、`m2_lifecycle_external_backup`、`read_only_extensions`。回环远端权限另核 PV1。依据 [CSTR-011 至 CSTR-015](../archive/2026-12-13-control-store-receipts/tests.md)及[验收遗漏](../archive/2026-12-13-control-store-receipts/plan.md)补 DREG-007 至 DREG-011。现有全量样本只往返类型与 JSON，等待取消使用内存端口，部分回滚测试用内存 SQLite。既有 v7、两种 v8 和现版备份分开验证，须补带旧扩展记录的实际恢复。按本分支 `auriga-node` 内部控制面和 12 包执行。
3. PV4 至 PV6 覆盖 DREG-012 至 DREG-014，结合 PV1 的真实连接核对现有调用路径。对缺少产品入口的工作流、导出、消息渠道与输入选择，仅验证现有授权边界和测试替身，逐项标出替身位置及产品缺口。不增加生产插件、动态加载、外发或写入权限，不涉及前端框架迁移。测试交接时将新增自动化的实际目标和过滤名写入验收计划，在同一受测提交复跑，旧归档结果不直接计入。

**先后关系与独立计数**

- DREG-001 先确认一次性装配、原表冲突及两种登记顺序。两序分别以独立根执行 DREG-002、004、005。每个故障分支分别建立所需授权和初始积压，独立核算前后差值。重启沿用原数据根，每次在启动线程以相同标识和声明注入新对象，旧对象保留最终计数供比较。
- 在同一宿主内记录每次 `register_factory` 与 `Registry::register` 的实际返回、顺序和所接纳的对象。核实两种身份不共用授权、取消令牌或接收队列，业务授权仍由节点裁决。仅为已接纳的测试扩展声明生成匹配的 `Recipient`，使用宿主停机令牌的子令牌，和该订阅者共享 `received` 计数。冲突注入在 `Registry::start` 消耗注册表前完成。
- 两种登记顺序下均由 `Registry::start` 启动的真实接收任务调用 `Outbox::online`。节点的 [`Broadcast::connect`](../../../crates/node/src/domain/extensions.rs) 会登记在线状态并返回令牌。只旁路记录本次成功返回或已上线的实际效果，不能由测试先调用这两个入口占位。`Probe::ready` 早于任务启动，`subscribed` 还要求有效授权，均不能单独证明未授权时已在线。再以授权后的实际接收确认可达。原夹具手动 `bus.connect` 只用于 L5 受众竞争。
- 按实例分记描述符读取、`create`、握手、打开会话、实际输入、取消、句柄释放与后端 `shutdown`。无预热、无换代且保持同一后端时，首次实际使用构造一次。每次提交分别对照命令结果、实际输入次数和会话流。接收者按进入 `receive`、返回的异步任务完成或回收、最大并发、确认提交及持久取件分别记数。被拒对象允许读取声明，核实零实例构造、零业务调用、零接收，且不残留工作任务。
- 协商对照保留首帧与应答的特性集合和实际授权角色。进程内入口只接纳工作台身份。本机管理需走真实本机传输显式构造 `LocalAdminCli` 握手，远端角色按 [m5 的连接夹具](../../../crates/node/tests/m5_remote_notifier_and_hpke.rs)用 `connect_authenticated_ws` 和 `WsPeerCreds.features`。均限本机回环及合成配对。`InProcessProtocolClient::connect_local_owner`、默认管理端及未带特性的远端连接只作未协商对照。
- DREG-007 的普通样本与 DREG-008、010 的端口组可独立准备。四种扩展成功回执须取得 DREG-009 的事务证据，DREG-011 的恢复后对照沿用同一判据。DREG-012 复用 DREG-002 的身份和 DREG-006 的原生实收，DREG-013、014 在同一集成提交复核。

**DREG-002、003 的逐序授权与诊断（DREG-S04、DREG-T01、DREG-S01）**

- 按[观察条件](design.md#首次集成复核后的观察条件)分别启动工厂先、接收者先的节点 A、B。每序都向实际双登记的同名对象发送请求。保留内置 `counter` 对照。先由已协商所有者成功查询和授权，随后分别以命令作首帧、未协商的所有者、已协商的本机管理员和两种已配对回环角色执行适用的查询与变更。除首帧拒绝外，分别用新键和已成功的所有者键，逐条核对协商、权限、DREG-002 的具体错误及连接结果。每次拒绝后由合法所有者用新键核对当前状态，结合账本确认策略、修订、授权和回调不变，合法所有者仍能操作。
- 错误节点方向 A→B、B→A 都要命中，分别用对端节点标识在本端发送。两端还各自拒绝未知扩展、未声明类别和未知枚举。既检验旧键不能绕过输入校验，也检验拒绝的新键改正后可用。逐序保留四阶段完成数、失败与待批实收、授权后审批和取消对照。仅改变被动对照节点的登记顺序不计命中。
- 每序在隔离进程内先按[日志入口](../../../crates/node/src/logging.rs)安装进程级真实写入器，使用新日志目录并覆盖节点及异步工作线程。核实合成标记确实到达各自的输入、原生或错误源。记录本次宿主初始化、工作线程处理及排空停机三类真实诊断的命中数。工作线程可用隔离的[入队故障](../../../crates/node/src/extensions.rs)触发真实分类日志，须同时证实故障命中，另保留正常投递。等宿主和任务收尾，关闭写入器，再扫描当前及轮转文件和已捕获的诊断输出。每类至少一条且全部敏感标记零命中。只报告类别与计数。
- 以空输出、无关旧日志、仅测试代码输出或缺任一必需阶段作反例，检查器应逐一拒绝。再在合成副本加入标记，确认能检出。实际捕获缺失记 `not-run`，真实输出泄露标记记 `failed`。分离子进程时核实父进程确实调用指定子用例、子用例实际完成且退出成功。

**DREG-004、005、009 的普通请求号（DREG-T04）**

按节点和主体保留跨连接、重启的已用键记录，核对 [Owner::connect](../../../crates/node/tests/read_only_extensions.rs) 和 [owner](../../../crates/node/tests/read_only_extensions/owner.rs) 两条入口。逐次记录实际发送的普通 `Status`，包括等待轮询、入队故障恢复、确认前异常退出后的两次重开、显式恢复后的查询和授权撤回后重启。每次新分配的键均须唯一。用连接计数器重置导致两次普通 `status-1` 的记录作反例，检查器必须检出。故意占键、等待、冲突和重放另列键及用途。保留状态先占 `status-2` 再变更、变更先占再查状态两向 `InvalidRequest`，不能随普通查询换号而丢失冲突。

**DREG-004、005 的分支对照**

| 条件 | 观察与判据 |
| --- | --- |
| 撤权后重复发布和迟到确认 | L5 经新发布器或存储入口再次提交同一稳定来源，核实确实进入发布去重逻辑。对照投递行、尝试次数、到期时间和世代。发布器提前按游标退出、`finish` 返回成功均不足以证明实际更新行数。 |
| 最后一条普通连接断开 | 复用 [hintg_008_owner_eof_precedes_reconnect_after_cleanup](../../../crates/node/tests/driver_model_permission_switch/bindings/owner.rs)。计数 `2→1` 不清租约，`1→0` 暂停清理返回，读端此时不能提前结束。清理返回且通道结束后再以同主体重连至 1，核实旧临时文件及元数据已清、已认领与其他主体的附件保留、新暂存可认领。重开核实文件和引用。 |
| 旧通道结束前同主体并发重连 | 单列这个既有窗口，记录实际覆盖、重连与清理先后及新暂存去向。未观察到时记 `not-run` 并注明范围。本批不改变此窗口的产品规则或另设放行条件。与普通断开后重连分别记录，不互相推断。 |
| 宿主停机 | 复用 `hintg_015_stalled_admin_cannot_cancel_won_attachment_claims` 和 `hintg_015_full_embedded_queue_delivers_one_goodbye_when_reading_resumes`。仅停机允许提早释放通道，收尾期恢复可写时核实一次 `Goodbye`，持续阻塞时按宿主共享的 500 毫秒发送预算分别核对各通道进度与释放。旧任务仍须等清理及已取得提交资格的事务按实际成败结束，不能由通道结束推断已提交。 |
| 异常退出 | 既有子进程分支预置账本后在确认提交前退出，单列为中断窗口证据。接收端按稳定标识保存独立的测试业务结果与去重记录，内存 `Received` 不作跨重启证明。常规重启用节点实际产生的同一事件，比较回调、写库与接收端独立去重记录。桌面断开只覆盖连接生命周期，安装后的原生窗口退出留给交付专项。 |

**DREG-004 的接收时限与原受众（DREG-T03、DREG-S03、DREG-S04）**

1. 两序各记录同一事件首次进入 [receive](../../../crates/node/tests/read_only_extensions/receiver.rs)、挂起任务实际回收和原标识重入三个单调时刻。用首段测[五秒接收超时](../../../crates/extension/src/runtime.rs)，排除建会话、前置回合、其他事件和后续退避。单独确认挂起者尚未正常返回，期限前仍在途且未重入，期限后原等待端关闭、迟到确认不能送达，最大并发为一。另一事件可先完成，不得把它认作原标识的重试。
2. 事先选定小于 500 毫秒的观测容差，使四、五、六秒三个区间互不重叠。在五秒窗口前确认仍挂起，窗口结束前确认已回收。记录两侧采样、回收耗时以及到同标识重入的间隔。明确提前或延后记 `failed`，调度或缺样使区间无法区分记 `not-run`。用四秒回收加一秒退避、六秒回收两种时间轨迹核实判据均能检出。单独对照主动 `Retry`，按存储时间验证首次一秒到期前不可取、到期可取及六十秒上限，不以总耗时替代任一段。
3. 两序分别令同名接收者在线且待批事件已入队，另有当时离线的接收者。确认挂起后才上线对照者、解决审批并让原接收者返回 `Retry`。核实原标识重入一次、尝试数与确认落库，离线者无该行。再发新审批，确认对照者已可进入新受众。保留真实接收任务与 L5 手动上线的分工。

**DREG-006 的共享守护对照**

PV2 复用 `d4_d5_d7_tiered_idle_reclaim_shared_lru8_and_session_process_1800s_e2e` 的受管 Codex 子进程和节点实际[热绑定队列](../../../crates/node/src/domain/session_hub/supervision.rs)。容量和计时使用独立数据根，各做两组。核实实际采用 `SharedServer` 和容量 8 的策略。保持配置、输入、显式设置、原生请求次序约束和浏览时机一致。对照组不管理扩展，目标保持默认禁用，零投递。处理组由协商 `read_only_extensions_v1` 的 `LocalOwner` 真实启用并授予完成事件，穿插撤销、停用、重新启用和再授权。逐段核对策略修订、授权世代、回调与确认行。获准期间必须有本组真实回合的持久确认，未获准期间的回合不交付也不补发。

| 分支 | 操作与可观察结果 |
| --- | --- |
| 容量达到 8 及越界 | 保持一个待审批回合活跃，依次让会话 S1 至 S9 各完成一轮。活跃项加 S1 至 S7 恰为 8，无注销。引入 S8、S9 时分别只注销 S1、S2 一次。记录每次建连和 `thread/unsubscribe` 的实际目标与时点。越界前浏览最老空闲项，处理组同时穿插授权变更。保留一次延迟注销与正常查询重叠的对照，确认唯一预期的 `thread/list` 及原淘汰顺序。 |
| 路由与恢复 | 浏览已卸载的 S1 和仍热的 S3，按游标订阅、退订和断开，只读操作无原生请求。随后显式提交给 S1，`thread/resume` 指向原线程，游标代际不变且序号前进，只淘汰 S3。对 S4 再提交并放行原待批回合，两者使用原路由且各完成一次。同一共享进程存活，无误取消。建连后不同根的启动与注销不强求固定相对顺序。 |
| 未超容量的线程回收 | 单独启动一个共享会话，不制造容量压力，不主动卸载。仅用测试配置缩短 `shared_server_idle_reclaim_override` 和 `shared_daemon_idle_sleep_timeout`。从该线程最后一次实际活动起算空闲期，期间浏览已纳管历史，处理组还切换授权。原期限前绑定保留，到期只注销该线程一次，原守护仍在。 |
| 未超容量的守护休眠 | 从最后一条绑定解除且在途操作归零起另计[守护休眠](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/daemon.rs)。期间再浏览，处理组再执行扩展管理。原休眠期限前守护存活，到期原进程退出且受管登记清除。休眠后浏览不唤醒，显式提交才按需启动一个新实例，恢复原线程并只发送一次输入。 |

两段计时各记录单调时钟起点、实际生效时长、干预时刻与回收时刻。预先确定调度和观测容差，在期限中段完成干预，使原期限与从干预重新起算的期限区间不重叠。分别核对原期限前仍保留、原期限附近已回收且早于重新起算的期限。用同组无管理对照和各段原起点识别提前或推迟。明确偏移记 `failed`，窗口重叠、调度抖动或采样缺失导致无法区分时记 `not-run`。不能仅凭合计耗时或最终退出判断两段计时。对照进程启动记录、系统进程与宿主登记，正常及异常收尾均回收本组实例。

**DREG-006 的唤醒前登记核对（DREG-T02、DREG-S05）**

在[未超容量两组](../../../crates/node/tests/harness_governance_d1_d11_e2e/extension_traffic.rs)分别取本宿主的 [process_registry().snapshot()](../../../crates/platform/src/process/spawner.rs)。保留线程四秒、守护五秒和各段原有 650 毫秒容差。原守护活跃和休眠临界前，单进程登记数为 1，系统进程身份匹配。按原时点与容差核实进程退出及宿主排空，要求 `registered=0`、`resources=0`、`drained()` 为真。浏览后、显式唤醒前再取一次，仍为空且无新启动。唤醒后只登记新实例，最终停机再查排空。单列进程退出和登记清除时刻，不能重置计时或借唤醒、停机消除旧登记。在已无系统进程的快照副本中分别保留一项登记或一项资源，检查器都须拒绝。

**DREG-007 的静默改名步骤**

1. 用 D8 的受管 ACP 进程暂停后续输出。由观察连接订阅 `SessionsSummary`，收到目标会话的 `idle_warning` 后重新订阅，确认提醒仍在，记录当前标题及修订。两条写连接均经 `Hello` 取得同一所有者身份。
2. 在本节点仅针对该合成请求键设置有界测试屏障。首个改名为乙的请求取得执行资格后暂停，第二条连接同键同参提交。旁路记录[去重服务](../../../crates/node/src/domain/ops.rs)的 `AcquireSlot::Leader` 和 `AcquireSlot::Waiter`，确认后者已取得同键通知接收端再放行。不得在锁内等待，超时或异常也要释放。仅有 `tokio::join!` 或两份相同结果不足以证明重叠。
3. 在继续发命令前，核对该键派发次数、两份回执以及观察连接从原标题到乙的更新。逐帧记录同一订阅的修订，单列初始全量和无关更新，不合并重复帧。只出现一次改为乙的实时更新，静默提醒仍在。另键改丙并观察成功，再重放乙，标题保持丙。放行新进度，确认提醒在回合结束前消退。保留原 D8 的历史与控制库脱敏检查，损坏回执反例另用独立键，不破坏需要重放的正常样本。

**DREG-007 的独立清单**

| 分类 | 持久操作 |
| --- | --- |
| 设备、配对与推送 | `DeviceApprove`、`DeviceRevoke`、`PairingRequestDecide`、`PushTargetRegister`、`PushTargetUnregister` |
| 会话 | `SessionCreate`、`SessionRename`、`SessionConfigUpdate`、`SessionPrompt`、`SessionCancel`、`SessionSteer`、`SessionFork`、`SessionRevert`、`SessionReview`、`SessionArchive`、`SessionDeleteHard` |
| 答复与外部会话 | `ApprovalDecide`、`ElicitationRespond`、`ExternalSessionPrompt` |
| 只读扩展变更 | `ReadOnlyExtension` 下的 `Enable`、`Disable`、`Grant`、`Revoke` 四项。`Status` 单列运行期反例。 |

**DREG-007、009 的逐键重放后核对（DREG-S02）**

- 适用于[扩展变更回执](../../../crates/node/tests/read_only_extensions/receipts.rs)。保留 DREG-007 普通回执的独立预期及 D8 对照。重启后依次重放 `on`、`failed`、`K`、`cut`，再以新操作成功撤销剩余类别并停用，末组逐一重放上述四键及 `reject`、`off`。先排空本组应确认的投递。每个键在重放前留存当前状态和独立副本，收到响应后立即用新查询号核对当前授权、旧令牌取消状态、按原世代实际准入及接收计数，再经控制库写线程对新路径调用 `backup_online_to_path`，只读打开新副本。完成比较后才执行下一个键或业务变更。
- 每次响应等于该键首次的精简回执，包括当时的计数。首组重放 `K` 时原完成类令牌仍已取消，不能以原世代重新准入，尚有效的失败类令牌不被取消。停用后各键均不能恢复授权。逐键对照重放前后该扩展的策略、修订、授权世代、发布与投递行、尝试和确认状态，及全部已有回执的键、摘要、类别、版本、载荷与首次时间，均不得变化。对照接收者不受影响，旧积压不复活。
- 用更改末键首次时间、修订、授权或投递的合成副本逐项验证比较器。用仍持有历史响应但当前准入错误的对照检出复权。重用事前副本、只看整组结束状态或漏查最后一键均不算覆盖。保留故障回滚、同键异参、撤权后真实发布和回执淘汰后独立去重步骤。

**DREG-011 的样本及终端前提**

- 对每版合成原库先关库，再取独立副本，分别交直接升级和恢复入口。v7 已有扩展表，回执为 `outcome_json`。主线 v8 保留旧回执并有 `session_provenance` 和 `transcript_recovery`，植入已知恢复水位。已类型化的开发 v8 带 `receipt_version`，原布局缺这两张表。v9 为无需迁移的对照。更早无扩展表的样本只作兼容回归。按各版可表达字段植入同一组有效键、业务行和投递，保留可比的封包前后差异。
- [离线备份](../../../crates/node/src/backup.rs)的 `create_offline_backup` 会先打开并迁移旧库。历史封包须从未经过当前写入口的副本生成，可在包内测试调用 `seal_backup_bundle` 或沿用 `daem_011` 的旧封包做法。封包解出后先只读比对 `user_version`、表列、样本行、身份、清单版号和摘要，确认尚未升级。封包格式版本与控制库结构版本分列。签名、密钥和目录仅用本轮隔离样本。缺失密钥组确认无可匹配的旧身份锚点，不能只凭换目录判定身份变化。

| 入口 | 前提与操作 | 证据 |
| --- | --- | --- |
| 自动化合成终端 | 以 `restore_backup_with_terminal` 或含策略的 `restore_backup_with_policy_and_terminal` 注入 `is_terminal=true` 和 `Cursor`，分别输入正确确认词 `RESTORE`、错误确认词和空输入，另测锁冲突、清单不符及暂存清理失败。 | 核对实际暂存迁移、身份判定、清理及安装，单列成功与每项拒绝。输入替身不能验证命令行进程的终端识别。 |
| 真实命令行拒绝 | 复用 `daem_011_auri_backup_restore_tty_lock_same_cross_v3_and_redaction_e2e`，运行本版 `auri`，分别用空标准输入、管道传入正确确认词、`--yes`、`--force`。 | 非终端即拒绝，两个非法参数分别以参数错误码 2 退出。原控制库字节及测试密钥指纹必须不变。 |
| 真实交互终端成功 | 按[宿主恢复要求](../../specs/host-daemon/spec.md)用本版 `auri backup verify --input <包>`，停止本轮隔离目标宿主并确认目录锁已释放，再于真实交互终端运行 `auri backup restore --data-dir <隔离根> --input <包>`。核对模式后由操作者本人准确输入 `RESTORE`。同身份、跨身份与缺失测试密钥分别取证。 | 核实成功退出及重开后的身份和数据，记录实际入口、源版本、确认方式、模式与退出码。缺真实终端、人工确认或隔离密钥条件时，对应项记 `not-run`，保留合成组和命令行拒绝组的独立结论。 |

**DREG-013 的 Windows 长路径复验归属**

[首次集成验收](plan.md#集成-r1-首次独立验收)的长路径失败按 `DAEM-005-R1-WIN-LONG`、`HINTG-Q03` 保留，由第 8 批修复后交原提出者复验。每个受测版本使用各自的受管工作程序，沿用原就绪时限和强杀恢复步骤，分开固定实际数据根 237、238、264、282 字节。逐根核对两库创建、写前日志、实际写入、就绪、强杀后只读脏标与重开恢复，记录失败阶段、退出码和清理。记录实际根长，不能由临时目录前缀推算。237 为成功对照，238 重点核查展示库写前日志，264 和 282 分别核查控制库启动。直接工作进程诊断与完整恢复分别取证，短根通过不抵消原失败。本批保留 DREG-011 真人终端、不同属主及三平台原生验证前提。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | DREG-001、DREG-002、DREG-003 |
| proposal.md | Success Criteria | SC2 | DREG-004、DREG-005、DREG-006 |
| proposal.md | Success Criteria | SC3 | DREG-007、DREG-008、DREG-009、DREG-010、DREG-011、DREG-013 |
| proposal.md | Success Criteria | SC4 | DREG-001、DREG-003、DREG-006、DREG-012、DREG-013、DREG-014 |

## Cases

### DREG-001 同一提供者交换注册顺序，拒绝冲突后仍由原对象执行

- 用例级别：L5/L6
- 操作步骤：先占用隔离数据根，预建同根和新根配置。在同一运行时线程用 `observe_next_start` 设置 `NEXT`，同步启动并确认因同根锁冲突拒启。中间不让出线程，立即以新根无探针启动，查 `catalog_harness_ids` 和协商后的扩展状态。另在新根显式重新注入作正对照。另用两新根，以同一合法短名分别登记独立的 `DriverFactory` 与 `Subscriber`。一轮在[适配器](../../../crates/node/src/harness_adapter/mod.rs)就绪后先登记工厂，另一轮在[扩展注册](../../../crates/extension/src/runtime.rs)成功后经同一宿主登记工厂。向原表尝试重复标识、内置名、保留及已占用前缀、错误轨道和标识为空白的描述符。按 `roext_002_validation` 补接口版本上下越界、合法标识 64 字节与超限 65 字节、空版本、空或重复订阅，以及同接口不同实现版本的另一合法标识。
- 预期结果：对照[启动入口](../../../crates/node/src/runtime.rs)核实 `HeadlessHost::start_inner` 一进入就取走 `NEXT`，早于 `startup_endpoints`、目录锁及身份初始化，每次启动只取一次。拒启后下一宿主没有旧工厂，旧扩展状态报 `InvalidRequest`，遗留对象和探针均未进入下一宿主，既有内置项可用。显式重装后两侧均可用。两表各自按契约拒绝冲突，扩展侧对重复、非法或版本不兼容声明分别返回 `Duplicate`、`Invalid` 或 `Incompatible`，不替换原对象、不残留受众。登记时无驱动实例、原生唤醒或默认授权。两序实际登记顺序相反。按 DREG-002、004、005 逐项比较，归一化随机标识和时间后，原对象的执行、投递、终态与回收一致。

### DREG-002 真实入口只向已授权类别交付

- 用例级别：L6
- 操作步骤：将[节点扩展测试](../../../crates/node/tests/read_only_extensions.rs)中 `Owner` 的宿主和固定 `agy` 输入参数化。用 `LocalWorkbench` 首帧 `Hello`，核对 `Welcome.granted_scope` 为 `LocalOwner` 且双方协商 `read_only_extensions_v1`。令目标声明全部三类，另备始终获准的完成接收者，按默认、仅启用、仅授予 `TurnCompleted`、撤销四阶段各向已登记的同名驱动提交一条 `SessionPrompt` 并等其成功终态。另在具备对应类别授权的对照组生成实际失败、待审批、获准后完成和取消。另开连接以命令作首帧。分别用未协商所有者，以及显式协商的 `LocalAdmin`、回环加密连接的 `RemoteClient` 和 `RemoteNotifier` 查状态、变更、复用已有状态与授权请求号。所有者另测错误节点、未知扩展、给只声明完成事件的接收者授予其他类别、未知操作与类别枚举。
- 预期结果：未先握手时收到 `Goodbye(Unauthorized)` 并结束连接。未协商报 `InvalidRequest`，已协商且无权报 `Unauthorized`，均不得先返回缓存结果。错误目标或类别报 `InvalidRequest`，策略和其他节点均不变。未知枚举不占键，改正后同号可用。初态禁用且无授权。目标完成回调增量依次为 0、0、1、0，对照各一次，同一事件标识一致，历史事件不补发。失败和待审批各仅向获准接收者投递对应类别，取消不算完成，合法答复后实际完成另计。每次分别核对终态、驱动实收、受众、回调和账本。

### DREG-003 最小披露与业务权限分离

- 用例级别：L5/L6
- 操作步骤：按[只读扩展契约](../../specs/read-only-extensions/spec.md)分别授权三种状态，保留未授权对照。将不同合成标记放入正文、路径、工具输入输出、命令、模拟凭据、原生扩展和失败详情。检查完整接收对象、状态查询、投递表、诊断和错误。让仅依赖默认 `auriga-extension` 的外部消费者先合法读取事件，再逐项尝试从回调参数获取历史、文件写入、任务提交、审批、驱动控制及外发接口。对照既有授权入口，使用受限业务替身。以隔离临时区内的目录甲及相邻目录乙作样本，固定操作与内容，分别在仅有订阅权和另具甲内显式写权时尝试写入甲、乙各一处。记录授权裁决、实际写入次数和文件前后内容的比对结果。历史快照、任务派发、审批和外发各用一组独立授权正例及仅订阅反例验证计数。外发仅用本地计数替身，不发送数据。复跑 `m5_remote_notifier_and_hpke` 的 `daem_027` 并补消息提交、审批拒绝。
- 预期结果：[`Event`](../../../crates/extension/src/api.rs) 仅有不透明的 `id` 和获准的 `kind`，扩展侧、诊断和错误均无敏感标记。授权一类不改变其他类别或接收者。合法消费者可构建，各反例单独因缺少目标接口编译失败。仅订阅时甲、乙均拒绝且文件不变。另授甲内写权后，甲内仅一次写入且内容匹配，乙仍拒绝且不变。其他业务操作各自获准时计数加一，仅订阅或超范围调用均为零。只有当前获权主体能提交或裁决。提醒身份仅获自身加密信封。测试替身不证明恶意进程内代码已隔离，也不证明外部送达。

### DREG-004 活跃回合中的超时、撤权、停用和迟到确认

- 用例级别：L5/L6
- 操作步骤：对目标授予两类，挂起上一条完成事件的接收任务，另留同类积压及正常接收者。下一回合在驱动已收到输入、终态未放行处设屏障。分别触发 5 秒超时、`Retry`、单类撤销和全停用，在回合仍活跃时核对正常接收者及绑定，放行终态再发一轮。复跑 `roext_005_008_cancel_timeout_and_panic_are_isolated`、`roext_005_014_frozen_audience_and_late_receipts` 和 `roext_005_inflight_revoke_and_shutdown`。在受众冻结尚未入队、已取件尚未进入回调、回调已进入三处分别撤权。对照另一仍获权类别，再启用、再授权，重复发布旧来源，对旧世代分别送迟到成功与失败。另测发生审批时离线、入队后审批已解决和 `roext_012_sqlite_failure_does_not_fail_session` 的入队故障。
- 预期结果：目标回调最多一个在途，超时后回收，重试沿用原标识。按存储时间比较到期前和到期时取件，L5 给定时间核实首次退避 1 秒、上限 60 秒。单类撤销只清该类，另一类继续接收。停用清全部授权和旧投递，未开始的被拒、已开始的被取消。迟到结果不改新世代或已确认行。离线时不入队，上线或再授权不补发。已入队的待审批事件即使后来获答也按原标识重试到确认或授权失效。入队失败时 `enqueue_errors` 增加，未留下部分提交的发布或投递记录，恢复后新事件可交付。正常接收者能先行确认，各回合仍按原绑定产生唯一预期终态，无额外取消、重启或重发。

### DREG-005 桌面连接退出、单个驱动关闭及节点重启

- 用例级别：L6
- 操作步骤：以 `register_alias` 为同名驱动 A 登记别名。让同名接收者甲和对照乙均获完成授权，先确认 A 和受管 ACP 驱动 B 都能完成回合、积压已排空。两条工作台连接分别提交和订阅观察，均取得 `LocalOwner` 且登记于 `local:owner`。驱动 A 已收到输入时仅关闭发起方发送端，保留接收端，通过 `active_client_connection_count` 确认登记由 2 降至 1 再放行。待前一回合完成且甲乙确认后，仅余的工作台再向 A 提交新回合，在驱动实收后暂停终态。关闭最后一条连接的发送端，保留并排空读端，等登记由 1 降至 0、普通清理返回且通道结束。保持宿主运行、无客户端连接，再放行终态。在重新握手前用驱动记录、接收计数及宿主存储端口或内部在线备份核对本轮完成和确认，随后同一主体重连。两种登记顺序均执行。按共用分支表另验附件清理及停机。释放 A 的活动句柄后用 `HarnessConfigUpdate` 停用 A，以新请求号尝试新操作。仅在测试中从原注册表用 `backend_for` 取得 A 主项后端，释放表锁后走[原单后端关闭](../../../crates/harness-runtime/src/harness_adapter/factory.rs)，覆盖别名及其后宿主停机。B 再完成一回合。核实本轮甲确认已落库、乙已收到但挂起，队列无其他待发项。在乙超时前正常停机，同根重启让乙成功确认，再同根重启。另复用 `roext_009_011_013_restart_and_restore` 的确认前异常退出分支。
- 预期结果：第一条断连不清共享租约、不取消任务或授权，观察者看到原代际唯一终态。最后一条连接退出后无需重连触发，A 的新输入实收一次，原回合只完成一次，宿主、原驱动实例和绑定保持，甲乙各收到同一新事件一次且两行 `accepted=1`。重连后原会话代际、终态及授权不变，无重复输入、取消、派发、接收或再次授权。配置停用使 A 新操作被拒、无额外构造，不能据此计为实例关闭。已构造的 A 实例在单后端关闭时恰关一次，别名与全局停机不重复关闭。B 仍能执行，原订阅、修订和世代不变。甲乙收到相同标识，停机回收回调并排空写线程，目录可重开。记录 B 的实际进程回收，禁止以宿主全局关闭替代 A 的单独关闭。首次重启甲零重发，乙在无新故障下仅该项按原标识重试一次，确认后再重启均为零。对照 `accepted` 和逐接收者 `next_extension(id, i64::MAX)`。异常退出允许重复接收，独立接收端持久去重后业务效果一次。

### DREG-006 驱动名交换、原生输入与缓存对照

- 用例级别：L5/L6
- 操作步骤：复用[独立工厂](../../../crates/node/src/harness_adapter/independent_tests.rs)和[运行库分叉测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests.rs)。以两个名称交换支持末尾分叉和显式不支持的实现，另测声明支持但缺入口。查询后显式请求同一有效来源。按[驱动一致性指南](../../../testing/guides/driver-conformance.md)跑 `driver_conformance` 与 `driver_model_permission_switch` 的[原生回执组](../../../crates/node/tests/driver_model_permission_switch/native_receipts.rs)，核实 `dcr_007`、`dcr_008` 与独立、共享进程均命中。按[出站对照表](design.md#出站启动参数与线缆-json-对照表)对同一受管 ACP 任务分别关闭和启用订阅，保持工作区、配置与会话阶段一致，实收两轮、卸载后恢复及下一轮，穿插只读浏览与扩展启停。另按共用条件中的共享守护对照，执行受管 Codex 的容量组与未超容量计时组，分别比较有无扩展管理时的实收、显式设置、原线程恢复及生命周期。定向取消与显式换代单独运行，对照独立与共享进程。复用 `dbnd_001_dispatch_three_bridge_paths_keep_the_identity_of_the_opened_handle`、`dbnd_007_dispatch_only_declared_receivers_check_their_own_projection` 和 `dbnd_007_dispatch_same_owner_is_required_for_the_whole_steer`。另以 `HarnessReloadEnv` 主动换代并保留旧绑定。
- 预期结果：查询不构造实例。支持且有入口时只调目标一次，不支持或缺入口返回 `CapabilityUnsupported`，明确否定后不重复唤醒。名称与扩展状态不影响能力。逐进程比对实际参数、环境透传与内部通信变量剥离、握手和请求次序。ACP 使用登记参数。共享守护组按默认入口实收 `app-server --stdio`，`dcr_008` 另按显式登记的空参数实收 `[]`，均无隐式追加。按进程和线程映射归一化随机标识及时间，对照两组完整请求、握手和探测次数，授权投递不改变实际注销目标、回收期限或守护休眠期限。`session/prompt`、`turn/start` 内容、块序、空白和原生审批答复保真，未改配置为 `null` 或省略。`session/resume`、`session/load` 和 `thread/resume` 不带历史覆写。观测值、已原生保存项与单轮选项不回填，仅按契约补已丢失且仍有效的显式项，本次修改或重置优先。订阅启停或只读浏览不引起额外探测、注入、重启、换代、空闲时间刷新或热绑定次序变化，取消仅影响目标。显式换代时旧句柄按原握手裁决，拒绝观测不污染新绑定。区分未声明与显式空声明，定向追加输入全程属于原回合。此对照不推断厂商缓存命中率。

### DREG-007 逐类持久回执实际写库与重放

- 用例级别：L5/L6
- 操作步骤：将清单与 [command_operation_meta](../../../crates/node/src/domain/ops.rs)、[回执样本](../../../crates/node/src/receipt.rs)和[存储类别](../../../crates/control-store/src/receipt.rs)逐项互查。19 种普通操作分别取合法成功、适用的空值和各分支，另测确定失败、仅判重标记及运行期查询。用原命令、真实参数和主体摘要、窗口内时间，经宿主转换及端口交磁盘 SQLite 写线程，关库只读核对原始行。重开后新建去重服务，固定原主体与命令重放，另在业务状态变化后重放。四项扩展成功均走 DREG-009 的真实授权事务，扩展确定失败另验。复用 `sess_026`、`cstr_011` 和 PV3 的 `d8_idle_soft_warning_resubscribe_mid_turn_clear_and_zero_transcript_e2e`。按共用条件中的静默改名步骤证明两条已握手的所有者连接确实同时在途。另在允许更新配置时用独立键修改配置，确认生效后换键改变同一维度。正常重启后同号同参重放首次改名及配置请求，另验同键异参。
- 预期结果：逐项记录原始键、摘要、首次时间、`kind`、`receipt_version=1`、允许字段、重开结果及派发次数。以独立预期核对，普通确定失败归 `Failure`，扩展失败按 `ReadOnlyExtension` 归类且载荷保留扩展归属。仅判重标记无业务结果，查询不落持久表。创建与分叉保留代际，改名和配置只确认会话标识，取消仅 `accepted=true`，设备及配对批准保留获准身份、代际与角色。回执无实时摘要、静默提醒、自由文本错误、正文、路径、密钥或整帧。静默期首次改名只派发一次、只产生一次该标题变更，两个调用者得到相同的精简确认，每键只有一条磁盘记录。提醒由实时进度清除，不进展示历史。合法重放返回原精简结果，无再次派发或更新，保留后改的标题与配置，同键异参报 `InvalidRequest`。类型往返、真实磁盘端口及节点命令分开取证。

### DREG-008 两种存储的在途等待、异参与损坏回执

- 用例级别：L5
- 操作步骤：将 `waiter_cancellation_and_per_tier_eviction`、`another_subject_cannot_wait_for_or_replay_a_result`、`cross_window_conflicts_in_both_directions` 和 `sess_007_two_tier_idempotency_concurrent_coalescing_and_client_isolation` 的步骤分别接内存控制端口及磁盘库。在处理器内设屏障，确认同键同参只有一位执行者、两位调用者均已等待，取消其中一位等待者再放行。换客户端同号、同客户端换会话、参数或操作，穿插瞬态与持久键。经端口用显式时间验证已持久项到期前与到期时、每客户端写至第 512 和 513 条时的保留键及分层淘汰，另跑 `sess_073_074_ephemeral_keys_do_not_wait_for_sqlite_writer`。复用 `cstr_012_corrupt_receipt_does_not_become_a_miss`、`cstr_017` 和 `cstr_018`，在停机磁盘副本注入未知版本、类别错配、多余字段及损坏载荷。两端均测不可用标记、空白结果标识、错误目标和不可能的字段组合，分别同参与异参访问。
- 预期结果：只执行一次，幸存等待者得到同一结果，取消等待不取消执行、不滞留在途键。不同客户端独立。窗口内同键异参先报 `InvalidRequest`，同参但结果不可用报 `ReceiptUnavailable`，无泄露或再次派发。内存端口只验可表达的类型，磁盘格式损坏单列。重放不续期，默认已持久项满 24 小时过期，每客户端上限 512 条，淘汰不影响其他有效键。瞬态预检不等待 SQLite 写线程。核实保留键、淘汰键和磁盘重开后索引一致。

### DREG-009 授权修订、投递计数与回执同事务

- 用例级别：L5/L6
- 操作步骤：复用 `cstr_013_receipt_failure_rolls_back_policy`、`roext_004_012_rollback_does_not_lose_pending_or_publish_partially` 和 `roext_003_004_owner_negotiation_and_restart`。对[真实变更事务](../../../crates/control-store/src/extensions.rs)分别用内存 SQLite 和磁盘 SQLite，给两类别留不同失败次数与积压，另留已确认行。变更其中一类以区分变更前后的计数。独立制造旧修订、策略更新后失败、更新后重读计数失败、回执插入失败和提交前中止。记录命中点及影响行数，排除仅预检失败。去除故障、刷新修订后用原键重试。节点经协商启用、用 K 授权、另键撤销、正常重启，由同一所有者在有效窗口内同参重放 K，再用 K 改授另一合法类别。另验停用、`Status` 与变更请求双向占键、淘汰命令回执后重复发布原事件。
- 预期结果：失败时策略、世代、积压、修订、回执与键索引共同保留原值，无成功响应或错误取消。重试成功仅提交一次、修订加一。返回、落库及重放的 `pending`、`failures` 分别等于原事务内该扩展未确认行数和这些行的 `attempts` 之和。当前进程 `received` 另计。K 只重放原精简确认，新键查询仍已撤销，旧积压不复活，新事件不投递给已撤权者。双向占键和同键异参均报 `InvalidRequest`，发布去重独立于命令淘汰。内存控制端口没有完整扩展账本，两种 SQLite 事务须各自取证。

### DREG-010 回执写入故障与主体连续性

- 用例级别：L5/L6
- 操作步骤：用内存与文件控制端口复用 `sess_074_index_failure_does_not_dispatch`、`appr_003` 和 `cstr_015_repair_checks_current_permission_and_public_key_before_replay`。分别令预检失败、处理器瞬态失败、审批已交付后写失败、普通外部动作后写失败，记录派发、实际答复、审计和补写次数。按 `cstr_015_016_two_nodes_delete_either_end_and_replay` 在两个隔离节点同号创建和分叉，分别硬删除源或派生会话，重启重放创建、分叉和删除，另核最小审批审计。L5 在执行中、已交付待补写与已持久三个时点分别控制并发和失败。L6 由所有者按现有入口批准、撤销并重配回环测试设备，使用同一设备标识重新握手，覆盖同公钥同角色、换公钥、换角色或失去权限，另用本机同号对照。分别记录两个层级实际命中。
- 预期结果：预检失败零派发，瞬态 `InternalUnavailable` 不缓存。已交付审批由进程内防重至补写成功，原时间保留，审计与答复各一次。普通写失败明示结果未知，不自动重发或推断外部动作回滚。节点和客户端分别判重，硬删除后只返回原精简回执，最小审批审计保留，不重建会话或改动关联会话和另一节点。撤权后原连接失效，新连接先校验当下权限。无权先拒绝。当前有权时，参数不同报 `InvalidRequest`，同参仍有权但主体不连续报 `ReceiptUnavailable`，不可旁听在途结果或代补旧审批。同一公钥与角色经重新授权后可按原主体重放，旧连接授权不能复用。

### DREG-011 带历史扩展的旧库前向升级和显式恢复

- 用例级别：L5/L6
- 操作步骤：复用 `cstr_014_v7_receipts_are_projected_or_the_whole_migration_rolls_back`、`v8_variants_preserve_receipts_and_transcript_state` 和[恢复夹具](../../../crates/node/src/backup.rs)。按前述版本和终端分组，分别直接启动、普通重启和从原始封包恢复。覆盖历史授权、已确认及待发事件、普通和扩展成功与失败回执、旧摘要、不可证明的主体及已有水位。另测备份失败、无法转换、中途迁移失败、过高版本、暂存清理失败和清单不符。对照 `cstr_002` 的有界备份轮转和 `cstr_003` 的高版拒启。核对升级前备份、首次分发前的恢复库、旧键重放、重新授权后的新旧事件、目标原库和源封包。
- 预期结果：直接升级旧版先在线备份再原子升至 v9，现版无需迁移。普通重启保留有效授权和未确认项。保留可用键、原时间、业务行、已知修订与已有水位。旧扩展回执缺修订时为 `None`，不回填当前策略修订。归属不明的旧失败及无可靠主体的结果只判重。显式恢复清空扩展策略、授权、投递、发布及可识别的扩展回执与键索引，再授权不补发。相同身份保留节点标识、有效普通回执与验签合法的配对，身份重置换新节点及密钥并清空全部旧回执、配对与推送绑定。控制备份排除展示库和附件。备份失败不迁移，迁移错误回滚拒启且保留已有备份，高版文件字节不变。终端拒绝、校验或清理失败均不安装，原库及测试密钥不变。成功时保留已有目标原库副本，源封包不变，不能从中推断备份后动作结果。

### DREG-012 独立客户端重连与工作台显式提交

- 用例级别：L5/L6
- 操作步骤：按 PV4 运行 `auriga-client --all-features`、工作区外客户端和桌面 `m4_desktop_multinode_and_remote_mode`。区分客户端 `recovery_over_real_frames`、桌面模拟端 `dcn_009_wss_replays_only_watch_and_applied_cursor` 与 PV1 中 `m5_remote_notifier_and_hpke` 的 `cltr_007_local`、`cltr_007_remote` 真宿主组。以 `Client::connect_in_process` 或受信本机 `local::handshake(LocalWorkbench)` 进入已协商的所有者路径，回环远端使用已配对设备获准的会话命令。在宿主已受理命令、客户端尚未收到应答时断开，记录实际执行数和帧数。分别重连同节点、变更权限与切换节点，设定已收到而未应用的最后一帧作游标反例。提醒身份分别从客户端与节点直接协议尝试提交和审批。从 `npm run check:web` 核实两种内核都命中[Vue 显式提交用例](../../../clients/tests/e2e/vue-dreg.spec.ts)及[现行判据](../archive/2026-12-26-integrate-vue-workbench/tests.md) `WKBN-036`、`WKBN-037` 的相关[配置](../../../clients/tests/e2e/vue-config.spec.ts)、[输入](../../../clients/tests/e2e/vue-prompts.spec.ts)和[输入边界](../../../clients/tests/e2e/vue-input-boundary.spec.ts)断言。用替身预览 [`/` 命令和 `@` 角色](../../../clients/tests/e2e/dreg-composer.json)，分取消、确认、下一轮不选三组，将确认内容从现有输入入口与 DREG-006 的[手输对照](../../../crates/node/tests/driver_model_permission_switch/acp_subscriptions.rs)。
- 预期结果：每条连接一次握手并重新授权，只恢复同节点仍获准的订阅，已退订或越权项为零，另一节点不继承。状态先取全量，时间线只从已应用游标续接。结果未知时零自动重发，原动作只执行一次。客户端拒绝时`sent_frames()` 增量为零，直接协议另证节点拒绝，提醒身份不能读正文、提交或审批。预览与取消零提交、零预热，显式提交只发送一次所见内容，出站正文与同内容手输一致，后续不重复注入。现有 `@` 文件引用、角色与命令替身、实际下行分列，不据此宣称选择器、角色库或双向渠道已交付。

### DREG-013 平台、工作空间与双库并行回归

- 用例级别：L5/L6
- 操作步骤：按[并行范围](../../../docs/plans/backend-refactor/overview.md#关联归档与验证范围)复用[工作空间 PV1 至 PV5](../archive/2026-12-14-harden-workspace-git/plan.md)的适用检查及 [NSA-001 至 NSA-007](../archive/2026-12-14-simplify-node-storage-adapters/tests.md)。按 PV5 运行平台、工作空间与展示存储组，旧入口按当前 `auriga-node` 的实际目标复核。补跑 `cargo test --locked -p auriga-node --all-features --test git_worktree_isolation --test workspace_fs_sandbox --test headless_session_loop --test transcript_anti_bloat_host`。连同 DREG-007、014，核实 `supervision`、`controlled`、`nsa_006_snapshot_failure_preserves_create_receipt`、`daem_004_transcript_backpressure_and_clean_shutdown_process_reap` 和展示存储的 `trns_003_queue_full_and_write_failure_nonblocking_gap` 实际命中。按[平台归档](../archive/2026-12-14-harden-platform-capabilities/plan.md)使用隔离的不同属主目录，单列 Windows 占用与并行回收。当前属主脚本不能证明不同系统属主场景。按[展示历史指南](../../../testing/guides/transcript-store.md)仅跑受控样本。
- 预期结果：接管前取消和关闭只回收目标实例及其后代，目录替换、属主不符不误清理。同仓库排队可取消，查询失败区别于空集，文件占用、补偿和重启不误删、不重放写命令。自然失败与注入分记。两库独立迁移、排空和回滚，控制库独占至退出。展示写失败可见缺口，控制命令不重做，队列满时仍能定序和取消。主子分页、迟到旧页、重启缺口及共享附件归属不串会话，查已纳管历史零唤醒。缺不同属主或原生系统证据单列，不能用交叉编译填补。

### DREG-014 生产装配、工作区外消费者与交付检查

- 用例级别：L1/L5
- 操作步骤：执行 `cargo build --locked -p auriga-node --bin auri`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`、`node testing/ci/harness-consumers.mjs`、`node testing/ci/client-consumers.mjs`。按 [ROEXT-001](../../../testing/suites/read-only-extensions/tests.md#roext-001-工作区外独立开发)在工作区外以[订阅示例](../../../crates/extension/examples/subscriber.rs)独立构建默认及 `runtime` 两组，另用相同的 `auriga_extension::runtime::Registry` 导入对照默认拒绝和开启后可用，查看 `cargo tree -e normal,build,features`。检查默认 Node 公共签名和生产目录，由独立外部消费者先构建合法入口，再逐项导入测试注入入口，记录失败的确切原因，排除依赖解析或工具缺失。核对 `production_node_excludes_transcript_test_controls`、`desktop_only_embeds_a_node_when_requested` 及 `extension_sdk_has_no_runtime_or_host_dependencies`。按[工程检查](../../../package.json)执行 `node testing/suites/verify-suite.mjs --change verify-independent-extension-lifecycles`，并完成 PV6 的规格、Rust、前端和供应链检查，核对协议样本、生成物、双内核和三平台结果。
- 预期结果：默认扩展接口独立编译，无运行管理与异步调度依赖，显式开启才可运行。生产节点仍仅装配既有 `counter`、`completion-counter` 及原驱动范围，测试探针、注入和单后端测试入口不可导入，无动态安装。12 包依赖方向不变，控制库工作区直接依赖仅协议包，双库互不依赖，Node 生产不直接操作 SQLite，Client 与 Node 生产互不可达，普通桌面不链接 Node。无头构建、实际编译、格式、静态门禁、契约、Chromium 与 WebKit 均分项通过。供应链、独立审查及实际安装另列证据，不能用本组模拟或联编代签。
