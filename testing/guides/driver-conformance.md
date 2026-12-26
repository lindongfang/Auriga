# 跨驱动一致性测试

在仓库根目录运行以下命令。前两个目标构建受管测试程序，第三个目标通过宿主适配器与它们进行标准输入输出通信。无需登录真实 CLI。

```sh
cargo test -p auriga-node --locked --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2
cargo test -p auriga-node --locked --test workspace_dependency_rules --test harness_governance_rules
cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib redact
cargo test --locked -p auriga-harness-protocol --test acp_driver_integration -- ACP-006
node testing/ci/harness-consumers.mjs
```

同一机器上有多个工作树同时编译时，给每条命令加上 `--target-dir target`（置于 `--` 前），让测试只查找本工作树构建的受管程序。

## 如何读结果

[三平台 CI](../../.github/workflows/ci.yml) 中 Windows 经 [check:rust](../../package.json)、Linux 和 macOS 经工作区集成测试自动执行一致性目标。查找 `[driver-conformance]`。每种驱动运行四项公共测试，另有虚报能力负例与声明式 ACP 启动测试，共十项受管测试。再核对三项[事件负例](../../crates/node/tests/driver_conformance/events.rs)对缺少中段、重复终态和迟到增量的检查。总计十三项。核对测试名称与退出码，零匹配或只看到夹具的 standby 提示均无效。

宿主事件按实际顺序逐项核对。标准 ACP 普通回复包含三段根会话增量。Codex 夹具的启动回执和 `turn/started` 通知各产生一次相同编号的开始事件，回复进程号来自本次启动。每回合须满足各自的审批、增量和唯一终态预期。释放句柄后限时排空接收端，拒绝所有尾随事件。

`frames` 统计子进程实收的全部帧。逐连接核对进程、请求编号、方法、参数、通知及审批回复，包括握手、模型列表和取消订阅。`formatted=false` 与 `formatted=true` 分别在直接启动、先格式化命令和注册表后启动，核对同一合成输入的原始字节。声明式样本还核对参数顺序、空参数、环境覆写、透传及内部通信线索剥离。ACP-006 在子进程内另查多块输入、空白、扩展与大整数字面量。只保留计数和断言类别，原始帧随临时目录释放。

[工作区外消费者检查](../ci/harness-consumers.mjs) 需要本地已缓存锁文件依赖。它分别为独立驱动、协议客户端、注册表示例和旧接口调用方建立 Cargo 根目录。启用和关闭路径依赖的默认特性各执行一次离线编译与依赖树检查，共八行 `harness consumer passed`。另核对独立驱动、注册表与旧调用方的六行 `executed`。旧调用方禁止弃用警告，主项和别名共两次取实例，只构造一次，标准 ACP 拒绝取实例。两套协议消费者反例各拒绝六次。生产代码和公开示例只走受检入口。

| 检查 | 标准 ACP（每会话一个进程） | Codex（共享守护进程） |
| --- | --- | --- |
| 选路、能力与恢复 | 同一注册依次协商 resume、仅 load、均不支持。最后一组实际得到 `CapabilityUnsupported`，无恢复或补建请求 | 原生轨道，按原线程恢复。协议无 ACP 动态收缩分支 |
| 启动与常规回合 | 测试程序零参数，新建、恢复和两次提示逐帧比较 | 仅 `app-server --stdio`，恢复返回的新观测值不得进入下一轮 |
| 审批与取消 | 选中数字 42 保留数字类型，另一次明确取消 | 用短标识选择未知决策，原始大整数和嵌套对象完整返回，另一次明确取消 |
| 取消隔离与退出 | 仅中断目标会话，另一进程完成回合 | 仅中断目标线程，同一守护上的另一会话完成回合 |

`profile=false-claim` 同时声明 resume 和 load。只有对端实收两个原生请求、驱动返回明确不支持且公共比较器识别出矛盾时，才会出现 `mismatch=detected`。普通用例遇到相同偏差会失败。每行的 `reaped` 是关闭后核过系统进程列表与受管登记的进程数。`not-run` 后附未执行原因。各平台分别留证。真实工具另按 [实机验收](harness-verification.md) 执行，单独记录环境、结果或未运行原因。

## 外部 Rust 源码迁移

按 [D-14](../../docs/plans/frontend-integration-prep/decisions-needed.md#d-14-外部-rust-驱动的源码迁移点)，#582 的 `45d15eef` 是编译外部 Rust 驱动时的源码迁移点。包版本仍为 `0.1.0`。仅凭版本号无法判断是否要迁移，请核对依赖实际提交。`HarnessStreamEvent::Delta` 的两个新增字段在 Rust 字面量构造和完整模式匹配中必须处理。

- 构造普通本地执行且没有额外展示事实的增量时，按[独立示例](../../crates/harness-api/examples/independent.rs)传 `background: false` 和 `display: None`。已有真实事实的调用方应按来源保留标记和允许展示的内容。不要推断字段、补配模型或回填历史。
- 完整模式匹配须检查两个字段。只读取部分字段的代码可使用 Rust 的 `..`，仍须区分后台活动及普通执行，不能将后台活动计作本地回合。不能忽略枚举的新分支或透出原始帧。未提供可选声明的驱动继续适用[原有运行时规则](../../openspec/specs/acp-driver/spec.md#requirement-独立驱动的声明与执行一致)。

在仓库根目录运行以下检查。需要本地有 `3150544e`、`45d15eef` 及其父提交、`d194c78e` 的 Git 对象、已缓存的锁定依赖与独立的可写临时目录。避免用当前示例覆盖冻结输入。

```sh
node testing/suites/acp-driver/hapi-compat.mjs
cargo run -p auriga-harness-api --example independent --locked
cargo test -p auriga-node --locked --test workspace_dependency_rules --test harness_governance_rules
node testing/ci/harness-consumers.mjs
```

[HAPI-001](../../openspec/changes/archive/2026-12-26-integrate-vue-workbench/tests.md#hapi-001-冻结旧消费者和依赖边界) 的原样消费者在 `e20b27c2` 必须成功。对 #582、后端基线和当前树分别列出原样消费者的实际失败，检查缺失字段、报错位置与错误分类。同一组接口上固定 #582 示例必须原样通过。每一行都使用独立 Cargo 包、路径依赖、独立锁、旧结构体字面量和枚举穷举。缺对象、其他错误或样本被改写均不能证明迁移符合预期。检查脚本成功仅表示新旧行为均已按判据复现，不能据此把旧源码编译失败改记为通过。另核对本树的声明、实例与握手行为。

## 启动名额与跨实例关闭

```sh
cargo test --locked -p auriga-platform --features test-support --test supervision -- --test-threads=1 --nocapture
cargo test --locked -p auriga-platform --features test-support --lib plat_104_all_handoffs -- --ignored --test-threads=1
```

在[平台监督测试](../../crates/platform/tests/supervision.rs)中单独核对 `hintg_003_`。B 先取得一组管道。A 占住四条创建线程并排入 60 件后，B 的下一件原样退回。关闭 A 但还没放行创建线程时，另一枚探针仍须得到 `Busy`，B 用原管道发 42 并实际收到回显。仅放开一条线程，等 60 件取消项离队，再重投带标记的原请求。第二次回显应带原标记。检查 A 的 4 件迟到创建均回收、队列零启动，B 实际创建 2 次，两个实例最终排空。128 槽的交接和失败回收另进程执行，不能由启动饱和结果推断。

核对消费者时，分别执行 `cargo tree --locked -e normal -p <包>` 和 `cargo check --locked -p <包>`，保留默认、关闭默认及全部特性三组。平台和驱动 API 无工作区生产依赖，驱动协议仅依赖平台，驱动运行库只引入平台、驱动 API 和驱动协议。客户端与节点互不可达，常规桌面无节点。按[依赖门禁](../../crates/node/tests/workspace_dependency_rules.rs)同时核对常规节点与桌面的展示库测试特性隔离。旧工厂、旧通知接收方式及[旧目录清扫](harness-verification.md#windows-旧目录升级验证)各有兼容用途，分别按公开调用、实收路由和目录归属判定。

## Codex 共享连接的委派归属

```sh
cargo test --locked -p auriga-harness-protocol --lib -- codex_app_server::mux::tests reverse_thread_probe single_session_unknown_server_request unknown_notification_uses_only_a_named
cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux
cargo test --locked -p auriga-harness-runtime --lib -- ::drivers::codex:: reverse_receipt
cargo test --locked -p auriga-node --test mock_codex_app_server --test codex_app_server_interop -- routed_ acp_036_ acp_052_ --test-threads=1 --nocapture
```

[分流器](../../crates/harness-protocol/src/engines/codex_app_server/mux.rs)的 `thread_start_routed` 和 `thread_resume_routed` 返回只读结果。`notification()` 保留原通知，`confirmed_receivers()` 仅对委派返回本次确认列表。空列表代表全拒。`matches_notification` 只检查是否同一次绑定，另用 `is_registered` 查当前状态。旧入口继续投递未裁剪通知。新入口的旧 `notification_observer` 必须留空，观察器通过单独参数提供。

用[双树夹具](../../crates/node/tests/codex_app_server_interop/routed.rs)核对受管进程实收记录。先让 B 委派 Y，再由 A 同时委派 X 和 Y。普通组与空白组各跑首次审批和首次提问，四组均须 `foreign_delegations=0`、`foreign_rows=0`，各有两次创建、两次模型查询、两次回合、两次退订和四次答复。混合委派只在输入端出现，A 的步骤和子索引只含 X。仅运行 `CMUX-004` 无法检出运行库重新认领 Y。

嵌套组逐键核对重传与完成、同一子线程的两次独立委派、直接父级及子终态。保留重复终态样本，另外两组只由 `agentsStates` 的规范键或空白键结束 X。空白交互组对未知反向请求使用 JSON 转义线程号。三组 `routed_nested_unknown` 分别使用普通数组、转义数组和无关对象，均须按请求号回复 `-32601`，两棵树的诊断数均为零。卸载组通过宿主驱动端口验证中断目标、解绑后迟到请求的取消和原编号恢复。

[报文对照](../../crates/node/tests/codex_app_server_interop/routed/wire.rs)逐连接核对完整请求、输入、工作目录、编号和原始应答。两组提问各验证 `rejected_wire_changes=7`，覆盖额外输入块、额外字段、错误目录、重复请求号、额外答案、等价转义和重复应答。恢复组另改错恢复目标。实收正文仅在临时目录中核对，报告只保留计数和结果。工作区外消费者另用 `node testing/ci/harness-consumers.mjs` 检查两套签名及只读边界。

## 配置回执与恢复

Windows 先在运行测试的 PowerShell 进程中执行 `. ./testing/ci/windows-owner.ps1`，并将 `CARGO_TARGET_DIR` 指向当前工作树的 `target`。定向复现命令如下。

```sh
cargo test --locked -p auriga-harness-runtime --lib -- dcr_ --nocapture
cargo test --locked -p auriga-node --lib -- resume_unknown resume_drops_revoked consumed_initial_patch sess_040 sess_065 sess_066
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test codex_app_server_interop -- dcr_ sess_041 acp_043 issue461_codex --test-threads=1 --nocapture
```

1. [运行库工厂](../../crates/harness-runtime/src/harness_adapter/factory/tests/receipts.rs)分声明与未声明、创建与恢复四组。每组验收 61 次实际交付。合法子集保留原类别，混入任一未发键或异值时整份拒收。另查显式空声明、旧接口转发和过期句柄关闭。
2. [节点用例](../../crates/node/tests/driver_model_permission_switch/receipts.rs)在命令返回时核对快照、在线状态与修订，再读取独立连接的摘要。相同可见状态可合并通知。分别核对初始值和运行期值的持久性、每个键的保留范围、失效与暂时未知的能力，以及 38 组建连失败后的关闭和下一次恢复。桥接后用两种调试格式检查补丁、错误和结果，再核对业务值。
3. [原生对照](../../crates/node/tests/driver_model_permission_switch/native_receipts.rs)按进程记录解析前的输入。显式空参数测试程序核对环境透传、覆写和内部通信变量剥离。ACP 三组分步对照各收 4、3、4 帧，两种恢复各收 10 帧。Codex 原子更新组收 9 帧，两组双线程分别收 30 帧，含守护休眠后的新连接。总计 100 帧、12 个进程。逐项核对原始字节、顺序、目标、编号和进程回收。四组恢复各须检出多发请求、错误目标、错误配置值、裁剪空白和额外配置五种变化。

对照前后版本时用相同测试代码和不同的构建目录。另跑本指南开头的公共用例，覆盖默认参数、审批、取消、隔离及大整数保真。日志和失败摘要只保留类别、计数及比较结果。受管子进程可验证请求与生命周期，真实厂商缓存命中率须另取证。

## 独立驱动的能力与进程回收

```sh
cargo test --locked -p auriga-harness-runtime --lib -- harness_adapter::factory::tests dbnd_012
cargo test --locked -p auriga-node -p auriga-transcript-store --lib -- dbnd_007_claim_
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch -- dbnd_007_claim_ --test-threads=2 --nocapture
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test m2_lifecycle_external_backup -- --test-threads=2 --nocapture dbnd_ acp_057 acp_058 acp_061 sess_058 sess_059 sess_061 sess_014 sess_015 sess_016 sess_external_preview_frame_budget_ sess_017 sess_018 dcr_007 dcr_008
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test elicitation_barrier_e2e --test codex_app_server_interop -- --test-threads=2 d10b_ issue461_codex_risk_errors_
```

- [工厂用例](../../crates/harness-runtime/src/harness_adapter/factory/tests/denials.rs)按绑定核对实际调用。非法值、组合错误、临时失败和带生效项的回执不扩大否定。单项明确拒绝后跨入口重试，新增下行调用应为零。旧句柄与新绑定、目录与具体会话分别比对。
- [并发确认](../../crates/harness-runtime/src/harness_adapter/factory/tests/denials/confirmation.rs)在驱动答复后暂停反证核验，从同步回调和独立线程核实原句柄仍未决。组合及重试在测试内逐次比对完整参数，只输出差异位置。分叉分别统计协商拒绝、入口消失与实发后拒绝，前两者实际分叉为零。
- [等待者接手](../../crates/harness-runtime/src/harness_adapter/factory/tests/denials/confirmation/handoff.rs)先核实请求已排队，分别取消首个请求或返回临时失败。在接手前和入口回调期间制造明确否定、同号替换或换代。失效和否定组各只协商一次，健康组含接手共两次。即使最终结论相同，多一次探测也失败。
- [节点用例](../../crates/node/tests/driver_model_permission_switch/bindings.rs)核对两个所有者连接看到的配置、会话列表和摘要。普通输入和外部续聊交叉重试时，在剥离默认值前校验原描述和目标能力。另查附件临时状态与引用数、排队、同号重放、换代屏障和重绑。
- [自动恢复](../../crates/node/tests/driver_model_permission_switch/bindings/reconnect.rs)分别测健康卸载、拒绝后卸载和健康重绑后再卸载。交叉两种入口、附件有无、两个原值及四种握手，共 96 组。拒绝时比对实际历史及临时附件的零引用，成功时核对原文与本次握手要求的覆写。
- [冷态目录查询](../../crates/node/tests/driver_model_permission_switch/bindings/catalog.rs)让目录与握手的同名顺序或强度候选不同。分别在配置变动、旧端口查询、空描述预检、再次卸载后检查下一条输入及四个读口。直接修改会话键后连续发两条普通消息，逐次核对完整列表、观测、暂存、保留项和真实配置下行。缺描述与隐藏键分开验证。
- [新握手准入](../../crates/node/tests/driver_model_permission_switch/bindings/handshake.rs)交叉检查强度 72 组、审查 12 组、首次打开及暂存重试 16 组、图片 80 组。比较原登记和首次登记、拒绝后的附件临时状态、原连接释放、入队、执行登记和紧随的无覆写发言。审查返回相同错误时仍要区分是否调用驱动，以[执行体登记计数](../../crates/node/src/tests.rs)和后续运行号交叉核实。
- [热会话换代](../../crates/node/tests/driver_model_permission_switch/bindings/dispatch.rs)保留原连接，分别在重载前后制造首次单项拒绝。观察执行登记屏障、四个能力读口、消息、临时附件、排队、后续运行号及同号重绑。普通正文不新增目录读取，已登记外部入口的选项预检单列。另查[三种打开路径](../../crates/node/tests/driver_model_permission_switch/bindings/catalog.rs)和[实际附件读取次数](../../crates/harness-runtime/src/harness_adapter/factory/tests/denials/attachments.rs)。
- [追加输入](../../crates/node/tests/driver_model_permission_switch/bindings/steering.rs)用不同原生回合、两张逆序图片和不同准入主体，逐一核对实收标识、引用归属和原流连续性。同号同参、同号改正文和调换图片分别核验。用[执行体邮箱对照](../../crates/node/src/tests.rs)区分未接手与已送达后的应答丢失，联合认领批次和驱动调用数判断有无重投。
- [慢写与到期](../../crates/node/tests/driver_model_permission_switch/bindings/claims.rs)始终等到原请求返回，分别检查应答时、写线程排空后及独立库重开后的临时态、归属、物理文件与引用。直发、排队、追加按实际主体复查。以[有界写队列](../../crates/node/tests/driver_model_permission_switch/bindings/queue.rs)和[事务观察点](../../crates/node/tests/driver_model_permission_switch/bindings/transactions.rs)区分阻塞任务未执行、队满未送入、写线程已接收、初检完成和已经暂写。超过五秒但尚未取得提交资格时只能撤销，放行后原临时附件仍可释放或由原主体重新提交。
- [租约时钟](../../crates/node/tests/driver_model_permission_switch/bindings/lease_time.rs)在独立测试库按最早到期前一毫秒、恰好到期、到期后分别对照单图及混批。核对事务检查时刻与提交前复核，交换最早到期项，不把引用记录时间当作提交时间。真实等待期间跨期另测，不改系统时间。
- [迟到回执](../../crates/node/tests/driver_model_permission_switch/bindings/commit.rs)用测试库的延迟外键约束使目标事务在提交时实际失败，逐一核实回滚、成功、原回执和同根顺序。[停机](../../crates/node/tests/driver_model_permission_switch/bindings/closing.rs)检查目录锁与同一次关闭的再次等待。[执行登记](../../crates/node/tests/driver_model_permission_switch/bindings/admission.rs)与原生拒绝分别记录，核对提交、消息、登记、入队出队、实际次数和完整标识顺序。原请求接手后丢失应答不触发重投。
- [初始同名选项](../../crates/node/tests/driver_model_permission_switch/bindings/initial.rs)经显式打开和首次发言各测 32 组。与[注册表直调](../../crates/harness-runtime/src/harness_adapter/factory/tests/receipts.rs)分别检查同名首项、不同作用域、无默认值和越界。核实创建实收、实际补交、观测、待交付及主动重置，避免仅凭列表推断已生效。
- [进程检查](../../crates/node/tests/support/process_identity.rs)按进程号和[系统创建标识](../../crates/platform/src/process.rs)逐件对照启动记录与进程表。Windows 取创建时间原始 `FILETIME`，Linux 取 `/proc/<pid>/stat` 第 22 字段的启动时钟滴答数，macOS 取 `proc_bsdinfo` 的启动秒及微秒合成的微秒数。Unix 另排除僵尸进程。日志写入时刻不能代替创建标识。同号且任一侧身份未知时保留残留判定，枚举错误单独失败。
- `launches` 和 `identities` 必须逐组相等。原生回执组分别为 ACP 7 次启动、31 帧，Codex 5 次启动、69 帧。外部只读会话在不支持、调用错误、超时三个阶段累计检查 5、7、9 条启动记录。累计数包含先前启动，不要相加。用挂起探针同时检出受管登记与实际存活，再核实停机排空。
- 授权测试用记录型浏览器端口。分别核对回环地址的端口、路径截断、查询标记，以及只有本机所有者可向浏览器交付完整地址。错误分类、原因码、展示摘要和调试输出单独比对。证据只记录类别及断言结果。

## 桌面外置驱动的跨平台核对

NPKG-007 在三平台分别运行[直连检查](../ci/windows/verify-desktop-drivers.mjs)。向本机 Node.js 依次传入脚本、本轮私有目录、同版 `mock_acp_harness` 和 `mock_codex_app_server` 的绝对路径。用本次 Cargo 的 `compiler-artifact` 定位两件程序并核实摘要。[替身](../../crates/node/tests/fixtures/desktop/mod.rs)只有在专用目录、映像名称、本轮说明和原生参数 `acp` 或 `app-server --stdio` 同时匹配时才启用。逐件核对握手、回合、主动恢复和未改项零覆写。单独记录普通发行节点与桌面的实收。

[环境对照](../../crates/node/tests/fixtures/desktop/observation.rs)以入口实际继承的非敏感字段为准。Windows 依次取 `PATH`、`PATHEXT`、`OS`、`PROCESSOR_ARCHITECTURE`，Linux 和 macOS 只取 `PATH`，保留缺少 Windows 专用变量的原生环境。普通节点按本次生效的登录环境核对。将本轮随机标记和适用字段值用零字节分隔，按 UTF-8 计算 SHA-256，仅在各自私有目录的 `environment.sha256` 写入小写十六进制摘要，不带换行。证据只留匹配结果。仅在隔离反例逐项改变、置空或删除应有字段，确认两件替身都以环境不匹配拒绝。Windows 另用临时父进程清除搜索路径，防止 Node.js 自动补回。不得修改产品环境或增加探测。

普通窗口另按[桌面核对指南](windows-node-desktop.md)分段核实。Linux 和 macOS 在节点启动前启用独立的系统进程事件观测，覆盖本轮两件映像从创建到退出。按实际路径、映像摘要、进程号和系统创建标识逐次与实收对账，包含短命的初探以及错参、空参未留日志的启动。关窗与重开期间不得新增启动或探测。首次停机后、同根再启前、恢复后停机及最终清理时逐件核实已退出，排除异根同名进程。额外启动、身份不明、观测丢失或残留均不能通过，清理后保留原失败。缺少本机环境或独立观测条件时对应项记 `not-run`，交叉编译、直连日志和间隔采样均无法证明零启动或完整退出。

## 同一提供者的驱动与只读订阅

先用空的专用 `CARGO_TARGET_DIR` 隔离本版程序，每组都构建两条轨道的受管夹具。若复用构建缓存，按 [Cargo 测试目标](../../crates/node/Cargo.toml)核对本次生成的可执行文件。[测试程序定位](../../crates/node/tests/support/mod.rs)会在相邻文件中选时间最新的同名前缀。目录内存在多个版本时，将本次 Cargo 报告的测试程序和两份夹具复制到同一空目录，逐个核对摘要，在 `crates/node` 运行，保留原构建的 CLI。测试特性仅用于隔离样本，不能据此判断普通构建有哪些入口。

```sh
node testing/ci/extension-consumers.mjs
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test read_only_extensions --test m5_remote_notifier_and_hpke -- dreg_ --test-threads=1
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch -- dreg_ hintg_008_owner_eof --test-threads=1 --nocapture
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test harness_governance_d1_d11_e2e -- dreg_006 d4_d5_d7 d8_idle --test-threads=1 --nocapture
```

- [工作区外消费者](../ci/extension-consumers.mjs)使用已缓存依赖。默认及启用 `runtime` 时均运行订阅示例，后者才能导入注册表。普通节点先编译合法入口，再逐项核对不可用的测试接口、错误位置及诊断号，最后用单独的测试特性程序验证相应符号。
- [双注册](../../crates/node/tests/read_only_extensions/dual.rs)分别让驱动与订阅先登记。核对两名接收者的实际回调和确认记录。[最后连接](../../crates/node/tests/read_only_extensions/lifecycle.rs)在通道结束后、重连前检查唯一终态。[附件对照](../../crates/node/tests/driver_model_permission_switch/bindings/owner.rs)将旧清理返回前的并发接入另列，记录新暂存的行和文件是否仍在。
- [共享进程](../../crates/node/tests/harness_governance_d1_d11_e2e/extension_traffic.rs)分别检查容量两侧的注销顺序、线程回收和守护休眠。核对两组实收、确认和原定时点。等待超过判别窗口时保留失败或缺证原因，禁止扩大容差。[输入对照](../../crates/node/tests/driver_model_permission_switch/acp_subscriptions.rs)与[Vue 双内核工作台](../../clients/tests/e2e/vue-dreg.spec.ts)共享 [DREG-012 的两份正文](../../clients/tests/e2e/dreg-composer.json)，分别检查工作台提交和受控子进程实收。命令、角色选择只由测试替身提供。

## 同进程重复创建和释放

从仓库根目录使用 Windows 上的 PowerShell 7 运行 `./testing/ci/driver-resource-cycles.ps1`。先将 `CARGO_TARGET_DIR` 指向本版独立目录。运行中独占构建目标，不与其他计时用例重叠。脚本用同版 Release 目标在[单一进程](../../crates/node/tests/process_recovery.rs)复用双驱动协商、未确认终止和排空故障回归，核对另一轨实际请求，再关闭宿主和重获锁。每轮静置 12 秒后由观察者读取线程号、线程创建时间和句柄数，核对四条创建线程、一条回收线程和 `auriga-spawn-notify` 的身份。前三轮预热，后六轮逐一与第三轮比较，禁止靠最终平均值抵销中间的多余句柄或新增线程。需同时核实脚本退出码、九次采样和两个受管程序在执行前后的摘要。

在单独的 PowerShell 7 进程执行并从父进程记录退出码。先核对脚本的线程角色、同号不同创建时间和单句柄增长反例。采样只输出已知类别和本次测试内的线程号、创建时刻。Tokio 工作线程与临时阻塞线程可能同名。逐轮对照角色、身份和存续范围，不能由名称推断泄漏，也不豁免任何身份。缺轮、共享组身份变化、产物不一致或进程采样失败均保留缺口。

其他系统使用同一 `--ignored --exact hintg_006_process_resource_cycles --nocapture --test-threads=1` 入口，从测试进程的标准输出逐次等候 `HINTG-006 round=N drained=true unlocked=true`。每次用系统工具记录该进程线程身份及文件描述符，再经标准输入回送对应的十进制轮号和换行。每次应答限 30 秒。只有 Rust 断言通过而没有系统观测记录，不能证明跨轮资源恢复。

## 管理连接与会话停机

### 区分首次初始化、常规冷启动和在线附着

单独运行 `cargo test --release --locked -p auriga-node --test headless_session_loop -- --ignored --exact startup::hintg_015_initial_restart_and_live_attach --test-threads=1 --nocapture`。只使用一个新合成数据目录。先记录两库尚不存在时的首次初始化。确认已退出、重获锁且两库存在后，复用同一目录做五次进程冷启动。每轮另对仍存活的同一进程新建一次本机管理连接。两种启动均从创建进程前计至收到匹配的状态回执，沿用原探测间隔。在线附着只计新建连接、握手和状态查询。逐轮在内存核对节点身份、指纹与保护级别，只输出类别、次数、是否一致和耗时。

三组分别保留。首次初始化仍以 DAEM-006 独占五轮原始结果判定。此处的本机管理连接不含启动桌面、窗口或工作台可交互的耗时，桌面按[原有指标](../../docs/architecture/operations.md#3-性能与资源质量基线)另测。

### 分段读写、背压和关闭

从仓库根目录执行。Windows 在同一进程先加载 `. ./testing/ci/windows-owner.ps1`。两版分开设置 `CARGO_TARGET_DIR`，每版使用自己的受管测试程序。下面的测试只使用合成内容和临时数据根。

```sh
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run
cargo test --locked -p auriga-node --lib -- hintg_015_ sess_003_ sess_004_ sess_006_ sess_010_ revocation_and_repairing_invalidate_existing_remote_grants --test-threads=1
cargo test --locked -p auriga-node --test headless_session_loop --test embedded_lifecycle --test driver_model_permission_switch -- hintg_015_ hintg_008_ hintg_006_ daem_002_ desk_017_shutdown_with_full_reply_queue dbnd_007_claim_host_shutdown --test-threads=1 --nocapture
cargo test --locked -p auriga-node --test m2_collab_approvals -- daem_009_ --test-threads=1
cargo test --locked -p auriga-node --test m4_remote_gateway_and_tls -- rmtg_004_2a_ trst_009_ daem_018_ --test-threads=1
```

- [分段收发](../../crates/node/tests/headless_session_loop/framing.rs)分别暂停在帧头和正文。检查首帧总期限、拒绝后连接结束、连续请求的响应与实际准入次数。十条新管理连接按握手和状态回复分别记录客户端、读入、入队、取出与写完的时点。只在测试宿主订阅阶段与计数，不能记录帧正文。单个调用的回执时间包含客户端读取等待。
- [双向背压](../../crates/node/tests/headless_session_loop/backpressure.rs)用[确定的拒绝帧](../../crates/node/tests/support/local_pump.rs)建立部分写入、256 件满出站和下一件未取得槽位，另有 64 件满入站和 1 件待交付。常态停读超过 500 毫秒再恢复，须收齐全部回复。另用单槽位测试让帧出队后首次可见的停机期限已过，确认客户端收到零字节。取消时冻结已入队清单。两种取消顺序均对照可写与不可写，核对剩余字节、一次告别、关闭、线程退出及重获目录锁。持续停读到期组单列调度延迟，不能用一次写入成功重计期限。进程内 64 槽另验。
- [多慢端](../../crates/node/tests/headless_session_loop/backpressure.rs)逐条准入，关联本宿主登记顺序和各自帧泵。持续停读、原帧推进、跨帧后再受阻分开核对。只有取出下一帧的慢端应腾出一次告别槽。按实际写头与冻结字节核对到期后的可见前缀及通道结束。核实首次登记到截止正好 500 毫秒，广播、取槽、写前检查和再次等待沿用该时刻。用实际轨迹的副本检出统一延至 750 毫秒及重复广播续期。
- [断开与重连](../../crates/node/tests/driver_model_permission_switch/bindings/owner.rs)用两个独立运行时，分别暂停最后一条旧连接的阻塞任务和异步返回，保留接收端。只在看到通道结束后重连。核查旧临时附件、其他主体、重新暂存、实际提交、下行与重开后的正式引用。未等旧连接结束就并发重连的旧窗口不在此结论内。
- [同一宿主交错](../../crates/node/tests/driver_model_permission_switch/bindings/shutdown.rs)中，A 使用满管理通道，B 经另一条所有者连接直发、排队或追加两图。每路均测提交、延迟外键失败，交叉 A 是否恢复读取。B 为最后一条所有者连接，展示库取得提交资格后暂停超过五秒。外层先等 150 毫秒。两条通道均须独立收尾，后台仍持锁并等同一次事务，第三个数据根继续服务。放行后核对控制库和展示库排空、锁重获、逐图引用、排队终态及执行次数。告别后结果未知的命令不能重发。

按[宿主基线](../suites/host-daemon/tests.md)及[会话基线](../suites/session-execution/tests.md)独占串行运行 Release 用例。常规构建和集成构建可能在同一路径生成不同特性的 `auri`。每次构建后立即记录特性和摘要，计时前后核实实际程序。在每轮计时停止后只记录该次 `HostStatus` 的身份保护类别，不另发请求，也不记录标识或指纹。正式启动断言失败时，另跑 `cargo test --release --locked -p auriga-node --test headless_session_loop -- --ignored --exact hintg_015_release_delivery_and_reap_diagnostic --test-threads=1 --nocapture`。仅作未触达尾段的独立诊断。三轮均用[启动记录和组登记](../../crates/node/tests/headless_session_loop/management_tree.rs)验证父进程与孙进程实际存活，单有挂起标记必须不能通过。五会话卸载和恢复按启动记录 5、5、10 分别核对，最后一组包含第二组。两阶段均须实际重获目录锁。

## 原生编解码与原文交付

在仓库根目录执行。Windows 在同一 PowerShell 进程先加载 `. ./testing/ci/windows-owner.ps1`。两版分目录编译，受管程序与测试共用各自版本的目标目录。旧版只复制接口兼容的测试及夹具。按命中名称和数量核对，自定义入口按第一个子串筛选，不能用零命中证明通过。

```sh
cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib
cargo test --locked -p auriga-harness-protocol --test acp_driver_integration --test codex_app_server_mux --test event_stream_transport
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test codex_app_server_interop --test standard_acp_interop --test m2_lifecycle_external_backup --test elicitation_barrier_e2e --test m2_collab_approvals --test plan_checklist_dual_track -- --test-threads=2
cargo test --locked -p auriga-node --test harness_governance_rules --test node_layer_rules --test workspace_dependency_rules
node testing/ci/harness-consumers.mjs
```

| 用例 | 如何核对 |
| --- | --- |
| NDC-001 至 003 | [受管输入](../../crates/node/tests/codex_app_server_interop/codec.rs)按实收编号定位原始帧，再按最大编号核算业务预算。分别验证 ACP 两个版本、Codex 发起与追加的恰好及多一字节边界。检查排队期间的配置变化、两种取消时机、附件原件和副本回收。 |
| NDC-004 至 006 | 同组大帧、重复键和转义键分别走委派快筛、实时、重放与[历史预览](../../crates/node/tests/codex_app_server_interop/codec_preview.rs)。区分运行库的数组上限与节点再扣除标识后的上限。沙箱观测后核对下一次实收请求。 |
| NDC-007 至 009 | [审批用例](../../crates/node/tests/codex_app_server_interop/codec_approval.rs)区分客户端错选后原卡仍待决与驱动收到无效短号后取消。校验选项、决策和提问答案的原始表示、作用域、撤销及提交顺序。 |
| NDC-010 至 013 | [原帧夹具](../../crates/harness-protocol/tests/codex_app_server_mux/frames.rs)核对单路、共享创建与恢复，区分省略和显式空值。验证分帧、背压、重绑、错误、反向请求、复制及释放。重编码后的副本必须与原文不同。用内置驱动检查可见增量之间的未知帧不进入订阅、历史或重开结果。 |
| NDC-014、015 | 复跑本指南的公共用例、委派归属和配置回执对照。逐帧比较顺序、次数、目标及未选配置。对实收副本逐项改动字节、交换块、删除中段、重复发送、改目标和加入配置，确认每项被检出。[静态检查](../../crates/node/tests/harness_governance_rules/native_codecs.rs)防止原生解析回流。工作区外正反例在两种特性组合下验证兼容、只读借用及可见性。 |

独立消费者可选择 `connect_codex_app_server_with_unknown_frames`、`thread_start_with_unknown_frames` 或 `thread_resume_with_unknown_frames`。只在结果存活时借用 `unknown_frame()`。敏感字节仅在隔离夹具中比较，诊断只记录分类和计数。受管程序不能证明真实厂商缓存命中率。跨平台执行和真实厂商专项分别留证。

## 新驱动如何接入

1. 在 [夹具模块](../../crates/node/tests/driver_conformance/fixtures.rs) 实现 [Fixture](../../crates/node/tests/driver_conformance/mod.rs)。声明轨道、进程形态、异轨标识、最小启动参数、握手能力组合和审批预期。用 `starts` 和 `reply` 给出回合开始与文本增量的有序期望。恢复方法列表留空表示不支持，仍会实际尝试恢复。声明的能力要与当前连接返回值核对。
2. 提供隔离配置、触发输入、协议预期与进程实收记录。用 `setup` 绑定受管程序与临时环境，按需用 `prepare` 设置工作区握手。通过 `handshake`、`after_open` 和 `release` 提供各阶段的报文预期。记录所有进程的 PID 和启动参数，将进程号、制表符和一帧原始输入按行写入临时目录的 `wire`。原始审批只在临时夹具内比较。若需要新的受管程序，按 [宿主测试目标](../../crates/node/Cargo.toml) 登记，复用 [公共测试支持](../../crates/node/tests/support/mod.rs) 定位程序，定向命令一并构建它。
3. 在 [公共测试模块](../../crates/node/tests/driver_conformance/mod.rs) 顶部的 `pub(super) use fixtures::{...}` 中导出夹具类型。在 [测试入口](../../crates/node/tests/driver_conformance.rs) 引入该类型并加一行 `suite!(模块名, 夹具类型);`。保留公共操作与判据，在方言专项里检验独有操作。复跑上述命令并检查新增的四项结果。

**生产接入时的公共模块检查**如下。仅加入测试夹具不需要修改生产代码。

| 位置 | 何时需要改动 |
| --- | --- |
| [描述符](../../crates/harness-runtime/src/harness_adapter/descriptor.rs) | 现有声明式 ACP 可直接配置。新增内置 ACP 条目时维护内置描述符清单 |
| [内置驱动注册](../../crates/harness-runtime/src/harness_adapter/drivers/mod.rs) | 内置原生驱动实现[运行库内部接口](../../crates/harness-runtime/src/harness_adapter/spi.rs)，登记唯一标识与前缀，认领已有保留前缀时同步移出未认领清单 |
| [独立驱动](../../crates/harness-api/examples/independent.rs) | 实现 `harness-api` 公开契约，用[注册示例](../../crates/harness-runtime/examples/registered.rs)验证工厂接入，无须实现运行库内部接口 |
| [驱动治理](../../crates/node/tests/harness_governance_rules.rs) | 复核最小协议入口白名单、纯净冷态、固定选路与方言隔离。确有新通信入口时才补充精确允许值和负例 |
| [依赖门禁](../../crates/node/tests/workspace_dependency_rules.rs) | 按[模块职责表](../../docs/architecture/backend/overview.md#41-模块职责与依赖方向)分别核对驱动契约、原生协议客户端和运行库的依赖上限。宿主负责与控制面端口适配 |

## 保留的专项

[驱动套件](../suites/acp-driver/tests.md) 与 [会话执行套件](../suites/session-execution/tests.md) 继续维护原编号和完整步骤。下表仅列相关的定向回归子集。每个条目的第一词是测试目标，第二词是过滤词。以选路检查为例，保留两个受管程序的构建目标并运行以下命令。

```sh
cargo test -p auriga-node --locked --test mock_acp_harness --test mock_codex_app_server --test codex_app_server_interop -- acp_038_dual_track --test-threads=2
```

| 已有用例 | 宿主测试目标与过滤词 | 额外验证 |
| --- | --- | --- |
| ACP-027、ACP-038、ACP-084 | `driver_isolation_and_concurrency cross_native_plugin`、`codex_app_server_interop acp_038_dual_track` | 前缀归属与原生故障不切轨 |
| ACP-061 | `driver_model_permission_switch acp_061` | 目录和多工作区并发握手隔离 |
| ACP-043、ACP-077、ACP-081、ACP-085、SESS-034、SESS-062 | `standard_acp_interop acp_resume_and_load`、`codex_app_server_interop issue_426`、`harness_governance_d1_d11_e2e d2_d3` | 控制面恢复、观测刷新、显式变更 |
| ACP-015、ACP-036 | `standard_acp_interop acp_015`、`codex_app_server_interop acp_036` | 审批时序、看门狗及共享守护取消边界 |
