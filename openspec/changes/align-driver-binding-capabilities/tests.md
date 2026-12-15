# Tests

## 共用执行条件与真实边界

- [提案](proposal.md)按 `skip_specs: true` 关联 SC1 至 SC5。DBND-001 至 DBND-012 全部必验。复用[驱动套件](../../../testing/suites/acp-driver/tests.md)、[会话套件](../../../testing/suites/session-execution/tests.md)、[配置回执约束](../validate-driver-config-receipts/specs/acp-driver/spec.md)和[原生输入与通知约束](../centralize-native-driver-codecs/specs/acp-driver/spec.md)。新增断言随实现入库，按 `plan.md` 的 PV1 至 PV5 从仓库根目录执行。已有用例名是复测入口，须核实新增场景实际命中。
- 在基线 `f2f9c01e7c6ce982614270a5b644607b4ded0ac2` 和修复版分别用独立构建目录运行同一组兼容断言，保存失败类别、计数及版本。先复现单项被重复派发、已借用的结构化入口仍可调用、带附件追加误封、模型观测与候选冲突、节点仍发布过期能力，以及 Windows 仅按进程号判定导致的误报。另以同名键两种顺序和换代屏障检验仅靠过滤后描述或冷态基线判断的反例。进程对照用确定的身份样本验证旧判断，不以偶发碰号、超时、编译失败或重跑通过推断历史原因。已符合约定的路径保留正反对照。
- 独立工厂使用可控制结果与时序的内存驱动，经真实注册表、受检后端和句柄，按绑定分别记录构造、协商、创建、恢复、目标调用、附件读取、取消和关闭。每次重试均由测试显式发起。节点端使用 `HeadlessHost`、真实入口和会话执行体，替换驱动及浏览器等外部依赖。两轨另跑真实受管子进程。工厂无内置线缆协议，方法计数不能代替实收报文。
- 所有涉及下行的 L5/L6 均按[出站对照表](design.md#出站启动参数与线缆-json-对照表)核对适用阶段。比较同一任务的实际启动参数、环境、输入原文、块序、目标、配置增量、请求次数和进程行为。未改项零覆写，恢复不回填观测与历史，无额外探测、拆分、重试、重启、暗换驱动或热绑定重排。按[驱动一致性指南](../../../testing/guides/driver-conformance.md)隔离合成登录环境、数据、工作区、端口和进程，使用有界同步屏障并排空事件。成功、失败、取消和超时都清理本次资源。敏感内容仅在隔离夹具内比较，错误、日志和证据只留脱敏类别、计数及差异。禁止访问真实厂商、账号与付费模型，[实机专项](../../../docs/plans/backend-refactor/overview.md#专项验证)另列 `not-run`，不推断实际缓存命中率。
- 独立验收和审查对准同一干净提交。Windows 在同一 PowerShell 进程先执行 `. ./testing/ci/windows-owner.ps1`，Linux 按[持续集成配置](../../../.github/workflows/ci.yml)准备虚拟显示。Windows、macOS、Linux 分别记录系统、工具链、提交、命令、特性、命中名称与数量、退出码及限制，证据放在 `testing/runs/align-driver-binding-capabilities/`。PV5 核实工程构建、原生测试、协议契约、Chromium 与 WebKit、供应链各自结果，独立审查另记。静态检查和交叉编译不能代替原生执行。仅夹具待机、零匹配、缺环境或入口记 `not-run`，断言失败记 `failed`，缺少任何必验覆盖均不得放行。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | DBND-001、DBND-002、DBND-003、DBND-004、DBND-006、DBND-007、DBND-008、DBND-009、DBND-010、DBND-011 |
| proposal.md | Success Criteria | SC2 | DBND-002、DBND-003、DBND-004、DBND-005、DBND-007、DBND-008、DBND-010 |
| proposal.md | Success Criteria | SC3 | DBND-002、DBND-003、DBND-004、DBND-005、DBND-006、DBND-007、DBND-008 |
| proposal.md | Success Criteria | SC4 | DBND-001、DBND-006、DBND-009、DBND-010、DBND-011 |
| proposal.md | Success Criteria | SC5 | DBND-003、DBND-008、DBND-009、DBND-010、DBND-012 |

## Cases

### DBND-001 声明、显式确认与独立操作

- 用例级别：L5
- 操作步骤：PV1 运行[工厂测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests.rs)和[绑定测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests/revision.rs)，PV2 核对 `node_keeps_delete_outcomes_and_source_workspace`。同一工厂轮换 `None`、显式空集、固定、协商，交叉旧布尔值。重复读描述、目录和目标快照。分别用无源、有效源和不同目标目录请求末尾分叉，独立测带游标列举、受限预览、三种删除结果、审查、回退和恢复。插入缺入口、首次构造才发现反证、协商未知、并发肯定、明确拒绝及临时失败。
- 预期结果：查询零构造、探测和唤醒。旧工厂沿原判断与转发规则，空声明及缺项不回退，基础会话可用。无源分叉零唤醒。固定项无额外协商，首次构造才发现反证时仅构造一次且零目标派发。同绑定同项并发确认合并，临时失败可再确认，未知不发布支持，恢复未知仍可用原标识尝试一次。每个合法请求派发一次，源目录用于确认，目标、游标、预览边界及删除结果准确。声明型驱动明确否定后同范围重试返回 `CapabilityUnsupported`，零新增构造、探测、恢复和目标调用。

### DBND-002 强度与附件拒绝跨入口生效

- 用例级别：L5
- 操作步骤：PV1 经 `open_reported` 和 `resume_session` 分组取得支持强度与图片的句柄。用 `prompt_with_effort` 和 `prompt_with_options` 分别只带合法强度，另组用 `prompt`、`prompt_with_effort`、`prompt_with_options` 只带授权附件。让其中一个入口首次返回 `CapabilityUnsupported`，换另一合法档位或附件标识，跨适用入口重试，包括带已拒项的结构化请求与追加。再发普通文本及另一未拒项。对照空白或越界强度、附件越权或超预算、纯文本失败。
- 预期结果：每个独立拒绝组只有首次目标调用。句柄 `effective_capabilities()` 与后端 `capabilities_for_binding` 仅关闭对应开关，强度否定同时清空该绑定 `supported_efforts`。后续含已拒项的合法请求在驱动前被拒，无新增附件读取或部分发送。普通文本和另一维度仍按原文各发一次。参数错误与本地读取拒绝不写入能力否定，纯文本错误不牵连可选项。

### DBND-003 结构化入口与已借用视图

- 用例级别：L5
- 操作步骤：PV1 扩展 `same_name_scopes_structured_access_and_preserves_blocks`、`unknown_negotiated_entry_and_explicit_contradiction_are_not_callable`。轮换固定、协商未知或已确认、明确反证、已报告支持但入口缺失。入口有效时先借 `structured()`，通过 `prompt_content` 发送含空白、非 ASCII 字符及扩展原文的有序块并核对增量。另组只用结构化输入，不附加其他能力，令驱动明确拒绝，再用原借用和新查询分别尝试。对照打开后入口消失及旧工厂透明转发。
- 预期结果：未知不报告支持，反证或缺入口不暴露可用视图，不调用目标。成功组原始块与增量保序，扩展和大整数不失真。声明型单项明确拒绝后 `observed_capability(StructuredContent)` 为 `Unsupported`，新查询不再给出入口，已借视图复用时返回 `CapabilityUnsupported`，零新增下行。普通文本仍可用，不拼接降级，不新增线上能力字段。

### DBND-004 模型、权限与按作用域拒绝选项

- 用例级别：L5
- 操作步骤：PV1 经真实注册表对照打开时反证和运行期拒绝。
  1. 声明 `Models` 为 `Negotiated`，分别用空初始配置 `open_reported` 创建和 `resume_session` 恢复。令驱动同时给出非空 `models`、`default_model`、另一个真实 `initial_model`，句柄 `observed_capability(Models)` 明确为 `Unsupported`。未请求修改前即比较返回的 `session_capabilities`、句柄 `effective_capabilities()`、`capabilities_for_binding`、作用范围匹配的目录和同驱动另一受支持绑定。再提交合法模型修改。对照协商 `Unknown`、`Supported` 但模型候选为空并修改合法自定义模型。每组统计底层句柄的模型观测读取次数，反复查询后每次打开仍只允许读取一次。
  2. 用支持各项的新绑定分别发送单一模型、单一权限模式、单个会话键及单个回合键。前三组经 `set_session_config` 返回 `CapabilityUnsupported` 加空生效报告，回合键经 `prompt_with_options` 单独拒绝。每个作用域准备两个不同合法键及多个值。用同键另一合法值重试，再请求其他键、另一作用域和无关维度。同名会话键和回合键按两种顺序各测一次，拒绝原校验可实发的首项，再向两个作用域分别请求默认及非默认值。复核保留键、非法字符、候选越界、未声明键和条数、字节限值。
- 预期结果：创建和恢复时已知 `Unsupported` 的目标从首次可读起，三处快照均无模型候选和默认值，真实 `initial_model` 原样保留，`accepts_retained_model()` 为 `Some(false)`。模型修改返回 `CapabilityUnsupported`，实际设置零次，不追加协商。目录保持原有候选范围，另一绑定不收窄。`Unknown` 不记否定，保留意图查询为 `None`，支持且候选为空时自定义模型实发一次。运行期各独立组仅首次实发，明确拒绝后只清空目标对应候选及默认值，或仅移除被拒作用域及键的描述。合法重试返回 `CapabilityUnsupported`，同名另一描述保留但原错作用域仍返回 `InvalidRequest`。不记录选项值，不禁用全部 `Options`，其他合法键原样可用，本地校验不产生新否定。

### DBND-005 组合失败、无效回执与暂时错误

- 用例级别：L5
- 操作步骤：PV1 分组对比纯追加和携带附件的 `steer`，核对目标回合。另测强度加附件、多个回合键、结构化输入加附件或强度或回合键、模型加权限、多个会话键。组合请求只返回笼统不支持，随后同一绑定逐项单独成功。配置分别注入合法非空部分或全部生效、额外键、同键异值、合法与越界混合。单一请求另注入 `InvalidRequest`、权限拒绝、临时不可用及可控超时或取消，之后重新请求。复跑 `dcr_001` 至 `dcr_003`。
- 预期结果：单独追加遭明确拒绝仅关闭 `Steer`。带附件追加失败后纯追加与图片都能各成功一次。其他组合、非空合法回执及非能力错误均不收窄，不拆分、补发或按错误文案和已生效项补集推断。合法报告和原错误保留，越界整份转为 `InternalUnavailable` 与空报告，不更新状态。旧、新工厂的创建和恢复四组原回执对照每组仍实际交付 61 次。

### DBND-006 目录候选、迟到响应与绑定容量

- 用例级别：L5
- 操作步骤：PV1 复用 `old_fork_denial_cannot_cross_rebind`、`capacity_`、`anonymous_opens_` 和 `last_release_bounds_idle_cache_`。让目录基线、同工作区 A 与 B 的握手候选可区分。A 分项拒绝后对比 `capabilities()`、`session_capabilities_for` 限定与非限定工作区、目标查询及已借句柄。交换驱动名、实例、工作区、根和原生标识。用屏障阻塞 A 的输入或配置拒绝，原标识重绑及先换代再重绑各一组，新绑定成功后释放旧请求和租约。另测在途肯定晚于否定、过期打开、无根无原生标识及超过闲置上限。
- 预期结果：打开结果只反映打开时。目录布尔值在匹配范围保守汇总，原目录模型、权限、强度候选、选项及默认值均不因会话拒绝被删改。B 及其他范围保留自身能力且能执行。新绑定不继承旧拒绝，旧结果只回旧调用方，释放旧租约不覆盖新记录。同一绑定的在途肯定不能翻转已明确的否定。过期打开关闭未接纳句柄，匿名句柄独立，闲置记录不超过既有 1024 项，活跃与在途不被驱逐，按键记录受已发布描述约束。等待或驱动回调不占用否定记录锁。

### DBND-007 真实节点的输入、排队与目标摘要

- 用例级别：L6
- 操作步骤：PV2 复用[节点工厂接入](../../../crates/node/tests/driver_model_permission_switch/receipts.rs)，经 `InProcessProtocolClient::connect_local_owner` 完成两条本机所有者连接各自的 `Hello`，订阅 `SessionsSummary`。每次用新请求号复测，另以 `send_command_with_id` 重放同号同参。核对 `session_configs()`、`live_summaries()`、`SessionList`、订阅、时间线、入队数和驱动实发记录。
  1. 创建同驱动 A、B，浏览已纳管历史后发言。分别让 A 的单一强度、图片或回合键在直接和排队派发时遭拒。活跃回合用原生回合号核对纯追加和组合拒绝。对照实际句柄无有效快照、另一绑定被拒令目录更保守。复跑 `queued_prompt_dispatch_failure_`、`control_plane_steer_fork_revert_review_`、`control_plane_busy_guards_`。
  2. 新绑定分别按 `[Session K, Turn K]`、`[Turn K, Session K]` 发布同名描述，两者都允许默认值 D 和非默认值 V。先证实首项可发、另一作用域非法。会话在前时用 `SessionConfigUpdate` 令 K 的 V 实发后被拒。回合在前时分两组让 `SessionPrompt` 携 K 的 V 直接被拒，或在健康回合中成功入队、待前轮结束后携原键值实际派发被拒。每组在否定已可见后，分别空闲直发及占用一个正常回合且队列有空位时提交 `turn_options` 中 K 的 D、V。另带可认领的临时附件复测，拒绝后附件仍未认领。排空当前回合，检查是否误发剥掉默认键的纯文本，再以另一合法键证明队列仍可用。
  3. 经[外部会话入口](../../../crates/node/src/app/external.rs)做两组交叉重试。目录与目标均声明回合 K，默认 D，另允许 V。先用 `ExternalSessionPrompt` 传 `text: None` 和空选项登记并恢复，取得 `session_id`。`SessionPrompt` 用该编号，`ExternalSessionPrompt` 用同一驱动、规范化后相同的工作区和原生标识。两入口依次各发一次带 D 的健康正文，核实外部响应为同一编号且 `newly_registered=false`，驱动实收两次原文且均无 K 覆写。待空闲后，两组分别由普通和外部入口仅带 K 的 V 实发并遭明确拒绝。确认目录仍保留 K 和 D，目标已拒 K。先换另一入口，再用原入口，分别在空闲和健康回合中队列有空位时重试 D、V。每项另带独立临时附件复测，拒绝后用 `blob_lease_release` 核实仍可释放，排空后按正文标记核对时间线和驱动实收。
  4. 复跑 `sess_017_external_prompt_auto_register_rollback_and_canonical_dedup_e2e`。对未登记原生标识经外部入口提交非法键、错作用域、越界值、未声明键及 `text: None` 携选项，核对登记前的校验结果、登记写入与恢复次数。另用合法参数令首次登记后的恢复失败，检查补偿完成后再以同一标识健康重试。
  5. 用支持 `Steer` 协商的已启用工厂开启活跃回合，确认当前绑定 `supports_steer=true`、冷态为 `false`。连接一发不带附件的 `SessionSteer`，在驱动已收到、尚未答复处阻塞。连接二经 `HarnessReloadEnv` 指定该驱动，核对 `reloaded_harness_ids` 命中且目标原记录已失效，`capabilities_for_binding` 只返回 `Some` 冷态基线。再放行旧调用返回 `CapabilityUnsupported`，使旧句柄否定和冷态值同为 `false`。读取摘要及修订，结束原回合后按原标识卸载、重绑并再次追加。另组保留同一绑定不换代，放行同一拒绝作阳性对照。
  6. PV1、PV2 同时核对受检句柄的当前目标只读核验。逐一错配驱动、工作区、根及原生标识，再对照同标识替换记录、换代清空索引、匿名无目标与旧工厂默认实现。只有索引中的当前活跃记录与发起租约相同且目标完全匹配才提供该记录的投影。其他组均无目标证据，不能以旧句柄和冷态值相同替代核验。
- 预期结果：浏览不增加构造、探测、恢复或热度。只有当前有效目标及对应句柄的实际否定能收窄 A 涉及的已发布字段，B 不受影响。会话在前时，两种回合值均仍报 `InvalidRequest`，回合在前时均报 `CapabilityUnsupported`。原本已接纳的首个排队请求实际派发一次，失败及后续取消终态沿原规则。交叉组各仅实发一次 V，两入口后续忙闲重试 D、V 均报 `CapabilityUnsupported`。同名与交叉组的重试均在剥默认和入队前拒绝，零新增认领、入队、用户消息或派发，无纯文本误发，不回滚或重开已有会话。外部登记前未声明键报 `CapabilityUnsupported`，其余非法组报 `InvalidRequest`，均零登记、零恢复。首次登记后恢复失败只回滚新建记录与内存状态，健康重试能重新登记。换代组原错误原样返回，旧请求不重发、不改当前能力、不产生能力修订或收窄通知，重绑后追加成功一次。未换代组只收窄对应项。正常忙闲和换代自身的通知单列，不能用其掩盖误更新。仅有目录、冷态快照、旧句柄或组合错误均不收窄。冷态显式操作仍按目标确认。同号不重复执行，拒绝追加不中断原回合，越权和忙碌拒绝零下行。

### DBND-008 节点配置、卸载与重绑

- 用例级别：L6
- 操作步骤：PV2 使用 DBND-007 的真实节点、双连接和各读口，复跑 `dcr_004` 至 `dcr_006`、`sess_041`，核对命令返回时的配置、修订、在线状态和订阅收敛值。
  1. 通过 `SessionCreate` 后首次普通发言及卸载后原标识恢复，分别注入 DBND-004 的 `Models` 协商反证、`Unknown` 和支持但空候选三组。打开后先读快照与订阅，再用 `SessionConfigUpdate` 修改合法自定义模型，比较目录和另一受支持绑定的前后读数、真实观测及实际设置次数。
  2. 对 DBND-007 中同名 K 的两种顺序，首项已被拒后分别在空闲和健康回合进行中用 `SessionConfigUpdate` 请求 K 的 D、V。对照另一已声明会话键正常修改，并检查 `SessionPrompt` 直接、排队和排空后的实际派发记录。核对两个作用域的描述与既有设置。
  3. 分别修改模型、权限及各会话键，覆盖 DBND-004、DBND-005 的回执矩阵与旧工厂。创建时交付 A，运行期改为 B，分别选择持久、易失、部分成功和重置。卸载后用原标识恢复，加入当次修改 C 及恢复后设置失败。复测旧绑定拒绝、卸载、重开、新摘要与下一次合法调用。
- 预期结果：创建和恢复时模型明确不支持的目标从打开后首份快照及摘要起不公布模型候选及默认值，真实 `initial_model` 仍可见，合法修改报 `CapabilityUnsupported` 且零模型调用，不改变目录及其他绑定。未知不记为否定，待确认的易失模型不自动重发，支持但空候选时合法自定义模型成功一次。同名 K 仅移除首项描述，另一描述保留。两种会话值在会话首项被拒后均报 `CapabilityUnsupported`，回合首项被拒后均报 `InvalidRequest`，拒绝不派发、不改设置、不增加队列，回合路径满足 DBND-007。仅真实目标发生可见收窄时更新能力，不伪造配置成功。合法非空报告先同步确认项再返回原错误，越界报告零更新、零重试。旧工厂无快照时不清空现有值。初始只交付非默认显式项，延迟项只补一次。恢复请求不带历史覆写，恢复后仅补仍有效的易失项，B 已持久化时不重放 A，C 或重置优先，单轮不继承。失败句柄关闭，仅原生恢复确认持久化的生效项可保留。旧结果不影响重绑能力、设置和调用。

### DBND-009 注册别名、旧消费者与生产调用约束

- 用例级别：L3/L5
- 操作步骤：PV1、PV2 覆盖主项、别名、重复标识、前缀冲突和两个独立注册表。分别从主项与别名并发首次打开，完成一次合法和一次拒绝调用，定向取消一侧再按 `unique_backends()` 排空。PV4 运行 `node testing/ci/harness-consumers.mjs` 与 `independent`、`registered` 两个公开示例。工作区外分别启用、关闭默认特性，检查最小驱动、协议客户端和注册表依赖树。在隔离旧消费者按原签名调用 `independent_driver()` 两次并禁止弃用警告。新消费者只经受检路径，给静态门禁提供方法调用、限定路径和方法引用反例及原定义正例。
- 预期结果：冲突不破坏已注册项，主项与别名共用一个后端，只构造一次、按实例关闭一次，接入身份与权限不混用。取消不影响兄弟会话，未知健康不触发重启。独立注册表互不影响，冷查询不构造。旧签名仍按需构造并返回同一实例，非独立后端保持原拒绝。新旧外部消费者编译通过，另有运行证据核对构造与派发。`open` 仅接受空配置，`open_reported` 照实报告。公开示例和生产路径无裸实例调用，反例逐一被检出。现有 12 包、依赖方向、协议及可见性保持不变。

### DBND-010 ACP 独占与 Codex 共享进程实收

- 用例级别：L6
- 操作步骤：PV2、PV3 用同版 `mock_acp_harness`、`mock_codex_app_server` 跑 `driver_conformance`、`dcr_007`、`dcr_008`、`acp_061`、`d2_d3`、`d4_d5_d7`、`d8_`、`d9_` 及两轨互操作。经宿主运行冷启动、两轮、单项修改、审批、双会话定向取消、超时、卸载、恢复和换代。按连接逐帧对比启动参数、过滤后环境、握手、辅助请求、输入、答复和注销，核对审批原文、大整数、预算边界及错误后另一会话。对比较器输入副本改目标、添覆写或重复一帧。
- 预期结果：ACP 空参数样本为 `[]`，v1 带空 `mcpServers`、v2 省略，仅显式修改时按原序设置，原标识优先 `resume`，仅明确不支持且允许时改 `load`。Codex 默认仅 `app-server --stdio`，同代共享一次握手，按线程收发，单轮强度不延续。恢复不注入历史，输入不被改写，审批答复原样，超限拒绝不误封能力。静默仅提示，取消只影响目标，旧代排空，健康兄弟继续收发。独占进程与共享路由分别按期回收。实收比较器能检出每种改动，虚报恢复负例确实检出矛盾。

### DBND-011 探针、外部只读进程回收与进程号复用

- 用例级别：L5/L6
- 操作步骤：运行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test m2_lifecycle_external_backup -- --test-threads=2` 和 `cargo test --locked -p auriga-platform --features test-support --test supervision`。逐项执行下列两条退出检查和身份对照，分别记录单次与累计检查命中数。
  1. 在[探针组](../../../crates/node/tests/driver_model_permission_switch.rs)核对 `acp_057` 的并发单飞、失败冷却、超时、换代、挂起时停机和 `assert_no_managed_or_recorded_pids_alive` 的全部调用方，包括 `acp_058`、`acp_061`、`sess_058`、`sess_059`、`sess_061`。同时查受管登记和系统进程表。
  2. 在[外部会话组](../../../crates/node/tests/m2_lifecycle_external_backup.rs)核对 `sess_016_external_sessions_zero_side_effect_270_preview_and_unsupported_e2e` 的单次列表、并发预览、跨会话隔离、逐个退出与 `assert_all_logged_pids_dead` 累计退出检查。依次注入 `AURIGA_MOCK_UNSUPPORTED_EXTERNAL`、`AURIGA_MOCK_EXTERNAL_RPC_ERROR`、`AURIGA_MOCK_EXTERNAL_TIMEOUT_MS`，每次先运行健康列表，再检查失败后的全部历史启动记录。恢复健康后继续写接管、创建、删除及停机。复跑共用检查的 `sess_014`、`sess_015`、`sess_external_preview_frame_budget_`、`sess_017`、`sess_018`，保持纯编号日志对其他消费者可读。另核对 `DAEM-012` 的同一日志读取与退出检查兼容，常规组不计为已执行该忽略的 Release 性能专项。
  3. Windows 由 [ACP 夹具](../../../crates/node/tests/mock_acp_harness.rs)与 [Codex 夹具](../../../crates/node/tests/mock_codex_app_server.rs)在每次启动记录自身进程号时一并提供创建身份。经[原生回执对照](../../../crates/node/tests/driver_model_permission_switch/native_receipts.rs)的 `Capture::read` 实跑 `dcr_007`、`dcr_008`。逐轨将 ACP 的 `spawn`、Codex 的 `PID=` 与各自创建身份逐次匹配，核实两轨都进入 `assert_no_managed_or_recorded_pids_alive`，同时核对 `is_pid_managed`、系统快照、参数、环境与原始请求。按既有样本分别核对 ACP 7 个进程、31 帧和 Codex 5 个进程、69 帧，零身份命中不得按总进程数通过。
  4. Windows 枚举时同步取当前身份，包含查询程序自身，统一 UTC 及可比较精度。两条退出检查分别用受控样本覆盖同号同创建身份、同号不同创建身份、精度内不可区分、任一侧身份缺失、身份查询失败、系统枚举失败及已退出编号消失。两轨各删去一个启动身份的测试副本，保留进程号并令系统仍报告同号，确认不能按元数据缺失跳过。加入同号多次启动且其中一次仍活跃的累计记录。另让一个本次实际受管进程保持存活，验证能报残留，再正常回收并复查。
- 预期结果：同代并发冷探只握手一次，不建会话。冷却及无关设置不重探。标准 ACP 外部同键并发只启动一次，顺序调用即用即关，列表和预览零落库，无跨会话内容。三类错误依次为 `CapabilityUnsupported`、`InternalUnavailable`、`InternalUnavailable`，各次退出与累计检查均有效，不妨碍后续调用。仅当编号消失或确认同号为另一创建身份时，原进程的系统检查才能通过。仍有受管残留、同号身份相同或不可区分、编号仍在但身份不明均不得判定已退出，枚举失败不得视为空表。不得只比对最后一条记录、等查询程序退出后补查、扩大名称豁免、放宽原期限或结束无关进程。Windows 只读身份采样限于 `platform` 的 `test-support`，Unix 保留原检查。最终本实例票据、进程组和待回收数归零，其他实例仍可用。

### DBND-012 错误分类、授权摘要与诊断可见范围

- 用例级别：L3/L6
- 操作步骤：PV1 至 PV4 对照 `DriverErrorHint`、`safe_label`、`safe_error_hint_notice`、`ExternalAuthUrlError::reason_code` 和 `blocked_url_summary`，复跑 `issue461_codex_risk_errors_`、`d10b_url_mode_`、`d10b_unknown_reverse_request_`、`dcr_009`。给鉴权、政策、速率、额度、普通错误及合法 HTTPS、回环 HTTP、非法链接分别嵌入独立合成标记，包含查询、片段、超长路径和非默认端口。经节点用非所有者及本机所有者尝试打开，浏览器端口用记录型替身。核对普通与多行调试、嵌套错误、日志、订阅、历史及持久化结果。
- 预期结果：类别与原因码稳定，上层只消费结构化结果和经校验的展示字段，不从文案回推。兼容访问器可用，展示路径按原界限截断且无查询和片段，查询标志及端口准确。只有获准的本机打开路径收到完整合法链接，拒绝不消费待决卡片，危险链接安全取消。未知请求保持原错误及只读诊断，不增加待处理项。敏感标记零泄漏，无重试、改轨、额外进程、配置或跨会话影响。
