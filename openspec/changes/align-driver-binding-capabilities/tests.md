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
| proposal.md | Success Criteria | SC3 | DBND-001、DBND-002、DBND-003、DBND-004、DBND-005、DBND-006、DBND-007、DBND-008 |
| proposal.md | Success Criteria | SC4 | DBND-001、DBND-006、DBND-009、DBND-010、DBND-011 |
| proposal.md | Success Criteria | SC5 | DBND-003、DBND-008、DBND-009、DBND-010、DBND-012 |

## Cases

### DBND-001 声明、显式确认与独立操作

- 用例级别：L5
- 操作步骤：PV1 运行[工厂测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests.rs)和[绑定测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests/revision.rs)，PV2 核对 `node_keeps_delete_outcomes_and_source_workspace`。同一工厂轮换 `None`、显式空集、固定、协商，交叉旧布尔值。重复读描述、目录和目标快照。分别用无源、有效源和不同目标目录请求末尾分叉，独立测带游标列举、受限预览、三种删除结果、审查、回退和恢复。插入缺入口、首次构造才发现反证、协商未知、并发肯定、明确拒绝及临时失败。
  1. 在[受检句柄测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests/denials.rs)声明 `Resume=Fixed`，以支持恢复的驱动创建会话。保留打开快照和原句柄，确认 `supports_native_resume=true`。建连完成后才使 `Driver::contradicts(Resume)` 返回真。对同一驱动、工作区、根与原生标识调用 `confirm_operation`，比较 `observed_capability` 和三处当前投影，即句柄 `effective_capabilities()`、后端 `capabilities_for_binding`、句柄 `current_binding_capabilities`。撤去驱动反证，再次显式确认并用原标识执行 `resume_session`。另在换代清索引后以健康驱动恢复同号，核对新绑定。
  2. 每组另开新绑定，握手同时开启四个开关，依次仅令下列一项为 `Negotiated`，其余三项保持支持。逐项核对 `Approval` 与 `supports_interactive_approval`、`Elicitation` 与 `supports_elicitation`、`FileDiff` 与 `supports_structured_diff`、`Usage` 与 `supports_usage_telemetry`。在本项初始为真时显式确认，令驱动返回 `Unsupported`。重复确认和读取三处当前投影，分项记录实际协商与调用数。
  3. 按 DBND-003、004 的屏障核对并发确认的发布时点。另在只有一个请求且还在等待协商答复时取消该请求，确认已进入驱动且等待已结束，再显式确认。按 DBND-006 区分分叉在协商、入口核验和实际派发阶段的拒绝。
- 预期结果：查询零构造、探测和唤醒。旧工厂沿原判断与转发规则，空声明及缺项不回退，基础会话可用。无源分叉零唤醒。固定项无额外协商，首次构造才发现反证时仅构造一次且零目标派发。同绑定同项并发确认合并，临时失败可再确认，未知不发布支持，恢复未知仍可用原标识尝试一次。每个合法请求派发一次，源目录用于确认，目标、游标、预览边界及删除结果准确。声明型驱动明确否定后同范围重试返回 `CapabilityUnsupported`，零新增构造、探测、恢复和目标调用。
  1. 固定恢复的两次确认均为 `Some(false)`，原句柄观测为 `Unsupported`，三处当前投影均存在且 `supports_native_resume=false`。撤去反证不翻转本绑定的否定，恢复报 `CapabilityUnsupported`，驱动协商、恢复和会话调用均为零。已交付的打开快照仍为真。换代后重新判定，健康恢复仅下行一次。
  2. 四组确认均返回 `Some(false)`，各只协商一次，零会话调用。原句柄仅本项观测为 `Unsupported`，三处投影仅本项开关关闭，其他开关、候选和既有打开快照不变。不能只核对观测枚举。
  3. 同一绑定同项的并发确认共享核验后的结果。未决时不发布肯定，取消未完成的协商不写入确定结论，下一次显式确认可再次协商。已有肯定仍须核对当前入口，入口消失后不得凭缓存派发或新增探测。确认未通过时底层分叉调用为零。

### DBND-002 强度与附件拒绝跨入口生效

- 用例级别：L5
- 操作步骤：PV1 经 `open_reported` 和 `resume_session` 分组取得支持强度与图片的句柄。用 `prompt_with_effort` 和 `prompt_with_options` 分别只带合法强度，另组用 `prompt`、`prompt_with_effort`、`prompt_with_options` 只带授权附件。让其中一个入口首次返回 `CapabilityUnsupported`，换另一合法档位或附件标识，跨适用入口重试，包括带已拒项的结构化请求与追加。再发普通文本及另一未拒项。对照空白或越界强度、附件越权或超预算、纯文本失败。
  - 在仓库的受检句柄测试中加入实际读取和计数断言。创建组由 `start_session_with_config` 将读取器传入 `open_reported`，恢复组用 `resume_session`。两组都经[工厂的 `ScopedReader`](../../../crates/harness-runtime/src/harness_adapter/factory.rs)及可计数的 `AttachmentAccessGuard`，让驱动使用实际收到的 `AttachmentReader`。以独立临时文件提供 4 字节合成图片数据，核对根、标识、读取上限、字节及含前导空白、换行的正文。分别计数底层目标调用、`read` 和受控打开次数，未读取附件的替身不能证明零读取。
  - 每组依次请求其他会话的标识、以 3 字节上限请求该文件、以 4 字节上限正常读取、以 `prompt_with_effort` 仅带合法附件且强度为空完成读取后由驱动明确拒绝图片。保存这四次计数，换合法标识经 `prompt`、`prompt_with_options`、`steer` 重试，再核对 `prompt_content` 的附件块及普通文本。逐次核对实际目标入口、附件读取和正文，断言随测试代码入库。
- 预期结果：每个独立拒绝组只有首次目标调用。句柄 `effective_capabilities()` 与后端 `capabilities_for_binding` 仅关闭对应开关，强度否定同时清空该绑定 `supported_efforts`。后续含已拒项的合法请求在驱动前被拒，无新增附件读取或部分发送。普通文本和另一维度仍按原文各发一次。参数错误与本地读取拒绝不写入能力否定，纯文本错误不牵连可选项。
  - 两组越权、超预算分别返回 `Unauthorized`、`InvalidRequest`，图片能力不变。正常组只读取并交付指定数据。第四次才收到驱动的 `CapabilityUnsupported`，此时目标调用、读取尝试及受控打开各四次。后续各入口都报 `CapabilityUnsupported`，三项计数均无增量，输出块为零。最后普通文本仅新增一次原文调用，读取和受控打开次数不变。

### DBND-003 结构化入口与已借用视图

- 用例级别：L5
- 操作步骤：PV1 扩展 `same_name_scopes_structured_access_and_preserves_blocks`、`unknown_negotiated_entry_and_explicit_contradiction_are_not_callable`。轮换固定、协商未知或已确认、明确反证、已报告支持但入口缺失。入口有效时先借 `structured()`，通过 `prompt_content` 发送含空白、非 ASCII 字符及扩展原文的有序块并核对增量。另组只用结构化输入，不附加其他能力，令驱动明确拒绝，再用原借用和新查询分别尝试。对照打开后入口消失及旧工厂透明转发。
  1. 在 `factory/tests/denials.rs` 经 `open_reported`、`resume_session` 分组。令 `StructuredContent=Negotiated`，打开时观测为 `Unknown`。保留原句柄，先只读观测、检查入口，再对同一驱动、工作区、根和原生标识两次 `confirm_operation`。在不同新绑定分别注入 `Supported`、`Unsupported`、`CapabilityUnsupported` 错误、暂时错误后再确认支持。记录协商、视图借用、实际下行和输出块。
  2. 另组仍从 `Unknown` 开始，实际入口自打开起即缺失，驱动却协商为支持。再在健康组先借出有效视图，撤去入口，分别以先读观测、先用旧视图发起请求两种顺序验证。对照明确拒绝后同号健康重绑，重新借用并发送有序块。
  3. 创建和恢复分别从 `Unknown` 并发确认两次。按 DBND-004 步骤 6 的时序，在协商返回肯定后、反证及实际结构化入口核验结束前暂停。从另一线程读取原句柄观测并尝试借用 `structured()`。分组保留或撤去真实入口后放行。另在已确认支持后撤去入口，再次显式确认。
- 预期结果：未知不报告支持，反证或缺入口不暴露可用视图，不调用目标。成功组原始块与增量保序，扩展和大整数不失真。声明型单项明确拒绝后 `observed_capability(StructuredContent)` 为 `Unsupported`，新查询不再给出入口，已借视图复用时返回 `CapabilityUnsupported`，零新增下行。普通文本仍可用，不拼接降级，不新增线上能力字段。
  1. 只读不协商。显式确认支持且实际入口存在时返回 `Some(true)`，原句柄报告 `Supported` 并可借出视图，有序块原样实发一次，增量一致。明确否定或缺入口时返回 `Some(false)`，原句柄报告 `Unsupported`，零结构化下行。已知入口缺失时不为计数额外探测，实际进入协商并取得确定答复时，同一绑定的两次确认合计只协商一次。暂时错误不固化，下一次显式确认可重新协商。
  2. 入口撤去后两种顺序都能识别缺失，原视图调用报 `CapabilityUnsupported`，新借用失败。普通文本仍可用，同号健康重绑后新句柄可正常发送一次。
  3. 核验结束前原句柄保持未决，不得借到视图或发送块。两次确认共协商一次，入口仍可用时均返回 `Some(true)`，完成后有序块可原样交付一次。核验时入口已消失则均返回 `Some(false)`，零结构化下行。缓存肯定后入口消失，再确认返回 `Some(false)`，不新增协商。

### DBND-004 模型、权限与按作用域拒绝选项

- 用例级别：L5
- 操作步骤：PV1 经真实注册表对照打开时反证和运行期拒绝。
  1. 声明 `Models` 为 `Negotiated`，分别用空初始配置 `open_reported` 创建和 `resume_session` 恢复。令驱动同时给出非空 `models`、`default_model`、另一个真实 `initial_model`，句柄 `observed_capability(Models)` 明确为 `Unsupported`。未请求修改前即比较返回的 `session_capabilities`、句柄 `effective_capabilities()`、`capabilities_for_binding`、作用范围匹配的目录和同驱动另一受支持绑定。再提交合法模型修改。对照协商 `Unknown`、`Supported` 但模型候选为空并修改合法自定义模型。每组统计底层句柄的模型观测读取次数，反复查询后每次打开仍只允许读取一次。
  2. 用支持各项的新绑定分别发送单一模型、单一权限模式、单个会话键及单个回合键。前三组经 `set_session_config` 返回 `CapabilityUnsupported` 加空生效报告，回合键经 `prompt_with_options` 单独拒绝。每个作用域准备两个不同合法键及多个值。用同键另一合法值重试，再请求其他键、另一作用域和无关维度。同名会话键和回合键按两种顺序各测一次，拒绝原校验可实发的首项，再向两个作用域分别请求默认及非默认值。复核保留键、非法字符、候选越界、未声明键和条数、字节限值。
  3. 沿用 DBND-003 的创建、恢复和目标四元组。令 `Models=Negotiated`，打开时观测为 `Unknown`，模型候选和默认值非空，`initial_model` 取另一真实值。保留打开快照和原句柄，先尝试合法自定义模型，再分组令 `confirm_operation` 明确确认支持或不支持，各确认两次。复核原句柄、目标、目录及另一绑定，重试同一自定义模型。分别统计底层观测、协商及实际设置次数。
  4. 创建和恢复分别令 `Options=Negotiated`，握手发布两个会话键和两个回合键，各允许默认 D 和非默认 V。先借出有效结构化视图，再两次显式确认整项不支持。分别用 D、V 经 `set_session_config` 提交会话键，经 `prompt_with_options` 和已借视图的 `prompt_content` 提交回合键，另测非法值和错作用域。对比 DBND-001 的三处投影、目录、另一绑定、普通文本与无关维度。
  5. 另组整项确认支持，只让单个合法键首次实发被拒。复测其余键、同名异域的首项规则、另一绑定与同号健康重绑。分列整项与单键的观测、描述数和实发次数。
  6. 沿用步骤 3 的创建与恢复组，令同一目标的两个 `confirm_operation` 共享一次协商。测试驱动在 `negotiate(Models)` 的 `yield_now().await` 之后才置答复标志并返回 `Supported`。只在答复后的 `contradicts(Models)` 核验中触发有界屏障，排除第二个请求的前置查询。分别在驱动回调内同步读取、从独立执行线程读取原句柄的 `observed_capability(Models)` 和 `accepts_retained_model()`，并在核验结束前尝试 `set_session_config` 修改合法自定义模型。核实实际读写已发生，再放行回调返回反证。对照同一时序下无反证、协商直接否定、暂时失败后重试及 DBND-006 的过期记录。完成后核对两次确认、三处投影、完整设置回执和次数，再显式重试。
- 预期结果：创建和恢复时已知 `Unsupported` 的目标从首次可读起，三处快照均无模型候选和默认值，真实 `initial_model` 原样保留，`accepts_retained_model()` 为 `Some(false)`。模型修改返回 `CapabilityUnsupported`，实际设置零次，不追加协商。目录保持原有候选范围，另一绑定不收窄。`Unknown` 不记否定，保留意图查询为 `None`，支持且候选为空时自定义模型实发一次。步骤 2 各独立组仅首次实发，明确拒绝后只清空目标对应候选及默认值，或仅移除被拒作用域及键的描述。合法重试返回 `CapabilityUnsupported`，同名另一描述保留但原错作用域仍返回 `InvalidRequest`。不记录选项值，不因单键拒绝禁用全部 `Options`，其他合法键原样可用，本地校验不产生新否定。
  - 模型未决时首次设置报 `CapabilityUnsupported` 加空报告，零设置，不自行协商或重发。显式肯定后原句柄观测为 `Supported`，保留意图为 `Some(true)`，合法设置实发一次。明确否定后原句柄观测为 `Unsupported`，保留意图为 `Some(false)`，仅当前目标和句柄的模型候选及默认值清空，重试仍报 `CapabilityUnsupported` 加空报告，零设置。两组打开快照、真实初始观测、目录原有范围和另一绑定不变，每次打开底层观测只读一次，每组有效确认只协商一次。
  - 整项明确否定时两次确认均为 `Some(false)`，共协商一次，句柄观测为 `Unsupported`。三处当前投影均无选项描述。原合法键的 D、V 在各适用入口均报 `CapabilityUnsupported`，配置回执为空，零设置、零发送，不剥掉键后误发文本。原非法值和错作用域仍按原描述校验。单键拒绝只收窄该作用域的该键，整项仍支持，其他合法键可正常实发。两组均保留目录原有范围、普通文本和其他维度，另一绑定及同号健康重绑不继承旧拒绝。
  - 步骤 6 的协商肯定在当前记录、反证及入口核验完成前不可见。回调与独立线程均读到 `Unknown`、`None`，未决设置报 `CapabilityUnsupported` 加空报告，底层零设置，不得因回调重入而挂起。反证组两次确认均为 `Some(false)`，合计一次协商，原句柄为 `Unsupported`、`Some(false)`，三处当前投影的模型候选及默认值均清空，重试仍为空报告且零设置。无反证组两次均为 `Some(true)`，合计一次协商，完成后显式重试才交付一次原补丁。两组已交付的打开快照、真实初始观测、目录及另一绑定均不变。

### DBND-005 组合失败、无效回执与暂时错误

- 用例级别：L5
- 操作步骤：PV1 复跑 `dcr_001` 至 `dcr_003`。配置分别注入合法非空部分或全部生效、额外键、同键异值、合法与越界混合。以下组合和重试在创建与恢复各执行一组，完整实参与计数断言随 PV1 入库。
  1. 在[受检句柄测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests/denials.rs)让实际接收请求的驱动逐笔比对完整参数。分别为两个会话键和两个回合键选用可区分的合法值，在各自作用域同时提交两键。另测模型加权限、强度加附件、纯追加和带附件的 `steer`、结构化输入叠加附件或强度或回合键。每次组合只返回笼统不支持，随后同一绑定逐项按原值单独重试。核对配置补丁、含前导空白及换行的正文、附件标识及顺序、目标回合号、强度、单轮选项、结构化块序及增量。
  2. 对单一合法强度分别注入 `InvalidRequest`、`Unauthorized`、`InternalUnavailable`，之后用原值重试。另以有界屏障确认请求已实际进入驱动，暂停答复后取消或令等待超时，核对等待已结束，再改为另一合法档位重试。为比较器提供调用名和次数不变、只改键值、作用域、正文或目标的反例。原始参数只在合成夹具内存中比较，输出仅保留次序、计数及差异类别。
- 预期结果：单独追加遭明确拒绝仅关闭 `Steer`。带附件追加失败后纯追加与图片都能各成功一次。其他组合、非空合法回执及非能力错误均不收窄，不拆分、补发或按错误文案和已生效项补集推断。两个会话键组合拒绝一次后，两键各单独实发成功一次，共三次调用。单项暂时失败或取消后，下一次合法请求实发一次。合法报告和原错误保留，越界整份转为 `InternalUnavailable` 与空报告，不更新状态。旧、新工厂的创建和恢复四组原回执对照每组仍实际交付 61 次。
  - 每组组合只收到一次完整请求，各单项重试只收到对应原值一次。双会话键及模型加权限两组分别按顺序核对三个完整补丁，组合拒绝回执为空。双回合键、附件、追加及结构化组与实际输入逐项一致，结构化拒绝无输出增量。每个非能力错误组均收到两次相同的完整请求。取消组首次已派发，第二次只带新档位，合计两次且无后台补发。参数差异反例均能检出，只有相同方法名或次数不能通过。

### DBND-006 目录候选、迟到响应与绑定容量

- 用例级别：L5
- 操作步骤：PV1 复用 `old_fork_denial_cannot_cross_rebind`、`capacity_`、`anonymous_opens_` 和 `last_release_bounds_idle_cache_`。让目录基线、同工作区 A 与 B 的握手候选可区分。A 分项拒绝后对比 `capabilities()`、`session_capabilities_for` 限定与非限定工作区、目标查询及已借句柄。交换驱动名、实例、工作区、根和原生标识。用屏障阻塞 A 的输入或配置拒绝，原标识重绑及先换代再重绑各一组，新绑定成功后释放旧请求和租约。另测在途肯定晚于否定、过期打开、无根无原生标识及超过闲置上限。
  - 复用 `old_fork_denial_cannot_cross_rebind` 的屏障。令 `ForkLatest=Negotiated`，无目标目录为 `false`，冷态源四元组首次确认 `true`，记录不同的源与目标工作区。用原生标识经 `fork_from_workspace` 显式分叉，确认已进入 `fork_latest` 后，分别保持原记录、同号重绑、换代清空索引、换代后同号重绑。放行原调用返回 `CapabilityUnsupported`，另组返回临时错误。放行前、旧调用结束和旧租约释放后各查一次目标，核对真实协商和派发次数。PV2 的对应节点摘要见 DBND-007。
  - 另以已打开且握手支持分叉的目标经 `fork_with_denial_check` 分组测试首次协商明确否定、必需的 `fork_api` 在核验时消失、确认成功后实际派发遭拒。分别在确认开始后和已派发后阻塞，沿用上组的原记录、同号替换及换代对照。核对返回的拒绝核验能否匹配原驱动、源工作区、根、原生标识和发起记录，错配任一项并复核。另测参数错误、临时失败、取消、超时及缺少明确证据。按 DBND-003、004 在协商答复后、核验完成前同号替换或换代，再放行旧肯定。
- 预期结果：打开结果只反映打开时。目录布尔值在匹配范围保守汇总，原目录模型、权限、强度候选、选项及默认值均不因会话拒绝被删改。B 及其他范围保留自身能力且能执行。新绑定不继承旧拒绝，旧结果只回旧调用方，释放旧租约不覆盖新记录。同一绑定的在途肯定不能翻转已明确的否定。过期打开关闭未接纳句柄，匿名句柄独立，闲置记录不超过既有 1024 项，活跃与在途不被驱逐，按键记录受已发布描述约束。等待或驱动回调不占用否定记录锁。
  - 冷态分叉的发起记录仍有效时，明确拒绝仅影响该源目标，再试零新增调用。替换或清空后旧错误如实返回，不能凭冷态基线或同号相等改写新记录。新绑定能独立完成一次合法分叉。临时错误后可以再试。无多余建会话、隐式恢复或兄弟绑定变化。
  - 热态分叉三处明确拒绝均能按从确认开始持有的源记录核验。协商拒绝、入口消失两组实际分叉零次，已派发组一次。核验只在原目标及原记录仍有效且该项已明确否定时成立，错配、同号替换、换代、驱逐或缺证据均不能更新。不得为核验重新按标识取得另一租约或追加协商。参数错误、临时失败、取消和超时不形成否定。过期确认不向新记录发布肯定，等待及驱动回调期间不占用索引或结果表锁。

### DBND-007 真实节点的输入、排队与目标摘要

- 用例级别：L6
- 操作步骤：PV2 复用[节点工厂接入](../../../crates/node/tests/driver_model_permission_switch/receipts.rs)，经 `InProcessProtocolClient::connect_local_owner` 完成两条本机所有者连接各自的 `Hello`，订阅 `SessionsSummary`。每次用新请求号复测，另以 `send_command_with_id` 重放同号同参。下文同号重绑指沿用原生会话标识。核对 `session_configs()`、`live_summaries()`、`SessionList`、订阅、时间线、入队数和驱动实发记录。
  1. 创建同驱动 A、B，浏览已纳管历史后发言。分别让 A 的单一强度、图片或回合键在直接和排队派发时遭拒。活跃回合用原生回合号核对纯追加和组合拒绝。对照实际句柄无有效快照、另一绑定被拒令目录更保守。复跑 `queued_prompt_dispatch_failure_`、`control_plane_steer_fork_revert_review_`、`control_plane_busy_guards_`。
  2. 新绑定分别按 `[Session K, Turn K]`、`[Turn K, Session K]` 发布同名描述，两者都允许默认值 D 和非默认值 V。先证实首项可发、另一作用域非法。会话在前时用 `SessionConfigUpdate` 令 K 的 V 实发后被拒。回合在前时分两组让 `SessionPrompt` 携 K 的 V 直接被拒，或在健康回合中成功入队、待前轮结束后携原键值实际派发被拒。每组在否定已可见后，分别空闲直发及占用一个正常回合且队列有空位时提交 `turn_options` 中 K 的 D、V。另带可认领的临时附件复测，拒绝后附件仍未认领。排空当前回合，检查是否误发剥掉默认键的纯文本，再以另一合法键证明队列仍可用。
  3. 经[外部会话入口](../../../crates/node/src/app/external.rs)做两组交叉重试。目录与目标均声明回合 K，默认 D，另允许 V。先用 `ExternalSessionPrompt` 传 `text: None` 和空选项登记并恢复，取得 `session_id`。`SessionPrompt` 用该编号，`ExternalSessionPrompt` 用同一驱动、规范化后相同的工作区和原生标识。两入口依次各发一次带 D 的健康正文，核实外部响应为同一编号且 `newly_registered=false`，驱动实收两次原文且均无 K 覆写。待空闲后，两组分别由普通和外部入口仅带 K 的 V 实发并遭明确拒绝。确认目录仍保留 K 和 D，目标已拒 K。先换另一入口，再用原入口，分别在空闲和健康回合中队列有空位时重试 D、V。每项另带独立临时附件复测，拒绝后用 `blob_lease_release` 核实仍可释放，排空后按正文标记核对时间线和驱动实收。
  4. 复跑 `sess_017_external_prompt_auto_register_rollback_and_canonical_dedup_e2e`。对未登记原生标识经外部入口提交非法键、错作用域、越界值、未声明键及 `text: None` 携选项，核对登记前的校验结果、登记写入与恢复次数。另用合法参数令首次登记后的恢复失败，检查补偿完成后再以同一标识健康重试。
  5. 用支持 `Steer` 协商的已启用工厂开启活跃回合，确认当前绑定 `supports_steer=true`、冷态为 `false`。连接一发不带附件的 `SessionSteer`，在驱动已收到、尚未答复处阻塞。连接二经 `HarnessReloadEnv` 指定该驱动，核对 `reloaded_harness_ids` 命中且目标原记录已失效，`capabilities_for_binding` 只返回 `Some` 冷态基线。再放行旧调用返回 `CapabilityUnsupported`，使旧句柄否定和冷态值同为 `false`。读取摘要及修订，结束原回合后按原标识卸载、重绑并再次追加。另组保留同一绑定不换代，放行同一拒绝作阳性对照。
  6. PV1、PV2 同时核对受检句柄的当前目标只读核验。逐一错配驱动、工作区、根及原生标识，再对照同标识替换记录、换代清空索引、匿名无目标与旧工厂默认实现。只有索引中的当前活跃记录与发起租约相同且目标完全匹配才提供该记录的投影。其他组均无目标证据，不能以旧句柄和冷态值相同替代核验。
  7. 在[节点绑定测试](../../../crates/node/tests/driver_model_permission_switch/bindings.rs)用独立会话复现步骤 2 的两种顺序。保留无关描述，先让首项 V 实发被拒，核对热态两种作用域。之后分别执行 `unload_session`、经驱动事件通道发送 `HarnessStreamEvent::Failed`、关闭所有驱动事件发送端令 `recv()` 返回 `None`。后两组保留会话执行体，忙时等待原回合失败或取消终态，另测空闲断连。用有界屏障确认旧句柄已释放，不能以断开上层客户端替代驱动事件中断。
  8. 每组在下次发言前先读历史、配置和摘要。用 `SessionPrompt` 和同原生标识、规范化后相同工作区的 `ExternalSessionPrompt` 交叉提交 D、V。外部入口另设目录允许回合 K、目标原描述为会话 K 在前的组，确保经过目标校验。各用独立临时附件复测，释放前检查附件仍为临时态且会话引用数为零，再执行 `blob_lease_release`。逐次核对恢复、认领、入队、时间线和实际下行。
  9. 在[重绑测试](../../../crates/node/tests/driver_model_permission_switch/bindings/reconnect.rs)中令目录与原握手均按 `[Turn K, Session K]` 发布，默认 D，另允许 V。分别从健康打开后直接卸载、V 实发被拒后立即卸载、V 被拒后卸载并同号显式健康恢复再卸载开始。每条路径分别由 `SessionPrompt` 和相同原生标识、规范化后相同工作区的 `ExternalSessionPrompt` 以新请求号提交 D、V，作为触发下次自动恢复的首个请求。让新握手保持原描述、反转首项、删除 K 或只把默认值改为 V。每组分别测纯正文和独立可认领附件，按步骤 8 核对临时态、引用数、历史、队列及下行。以本次请求前的计数为基准，核对原生标识、恢复次数、描述顺序及每次实收的原文和完整键值。另组先同号显式恢复再提交 D、V，复核健康重绑后的忙时排队及排空实际派发。保留外部登记前校验及首次失败补偿对照。
     - 对照含隐藏键的未过滤原描述、未隐藏任何键的会话原描述、缺少描述时的冷态能力查询。分别提交语法错误、原错作用域及越界值，另带合法 `high` 验证校验先于强度确认。原合法组令 `Effort=Negotiated` 确认支持并打开目标，核对后续选项校验和派发使用同一新握手。再用无选项的普通发言对照。
  10. 按 DBND-006 设置 `ForkLatest=Negotiated`，源已发布 `supports_fork=true`。卸载后重新订阅，经连接一对已有原生标识的会话发 `SessionFork`，`use_worktree` 等可选参数留空。进入驱动后阻塞，连接二分别不换代、经 `HarnessReloadEnv` 换代并确认已启用的目标命中且旧记录失效。记录放行前的摘要与修订，再令原分叉明确拒绝。另测成功、临时失败及同号替换。分列卸载、断连、重订阅和换代自身的通知及修订。
     - 另以已建连、空闲且有原生标识的热态源，先核对运行库目标和节点均为 `supports_fork=true`，该项尚未协商。保留源句柄，连接一发 `SessionFork` 且 `use_worktree=false`。在首次 `negotiate(ForkLatest)` 已进入、`fork_latest` 尚未派发时暂停，连接二读摘要与修订。分组返回 `Ok(Unsupported)`、`Err(CapabilityUnsupported)`、`Err(InternalUnavailable)`。另组在屏障内由连接二执行 `HarnessReloadEnv`，核对 `reloaded_harness_ids` 命中且原记录已失效，再放行旧否定。对照核验时必需入口消失及实际分叉才返回明确拒绝。核对目标查询、`session_configs()`、`live_summaries()`、`SessionList`、新订阅初值、既有订阅变化和修订，再用新请求号重试。分别计数协商、实际分叉、恢复及新增记录。
  11. 令 `Effort=Negotiated`，已打开的 A、B 均支持 `high` 且候选非空。卸载 A 后重新订阅，显式发仅携 `high` 的 `SessionPrompt`，令目标确认不支持，再请求一次。对比四个节点读口、目标查询、目录及 B。另测冷态肯定、暂时失败和空白参数。
- 预期结果：浏览不增加构造、探测、恢复或热度。热态仅当前有效目标及对应句柄的实际否定能收窄 A 涉及的已发布字段，B 不受影响。步骤 2 中会话在前时，两种回合值均仍报 `InvalidRequest`，回合在前时均报 `CapabilityUnsupported`。原本已接纳的首个排队请求实际派发一次，失败及后续取消终态沿原规则。步骤 3 的交叉组各仅实发一次 V，两入口后续忙闲重试 D、V 均报 `CapabilityUnsupported`。上述同一绑定的同名与交叉组重试均在剥默认和入队前拒绝，零新增认领、入队、用户消息或派发，无纯文本误发，不回滚或重开已有会话。外部登记前未声明键报 `CapabilityUnsupported`，其余非法组报 `InvalidRequest`，均零登记、零恢复。首次登记后恢复失败只回滚新建记录与内存状态，健康重试能重新登记。换代组原错误原样返回，旧请求不重发、不改当前能力、不产生能力修订或收窄通知，重绑后追加成功一次。未换代组只收窄对应项。正常忙闲和换代自身的通知单列，不能用其掩盖误更新。仅有目录、冷态快照、旧句柄或组合错误均不收窄。冷态显式操作仍按目标确认。同请求号同参不重复执行，拒绝追加不中断原回合，越权和忙碌拒绝零下行。
  - 卸载或驱动中断后，浏览仍零新增构造、探测和唤醒。原错误回合 D、V 仍报 `InvalidRequest`，按保留的原始描述在恢复前拒绝，零新增恢复、认领、入队、用户消息与派发。不得误发剥掉默认值的正文。原合法回合不得因剩余的同名描述被改判为 `InvalidRequest`。同一仍有效的拒绝绑定继续报 `CapabilityUnsupported`。
  - 步骤 9 三条路径和两入口均先按原描述首项校验，语法错误或原描述足以判定的错作用域及越界值报 `InvalidRequest`，零新增强度协商、恢复、认领、入队、用户消息或下行。缺少描述时沿用冷态能力查询。原合法请求保留完整键值直到本次实际握手，只恢复一次且不继承旧拒绝。强度确认已打开目标时复用该句柄。无选项请求不额外探测、恢复、覆写或重发。
  - 仅按本次握手的首条描述校验并剥默认。保持原描述时 D 恰发一次原文且无 K 覆写，V 恰发一次原文及完整原键值。仅默认值改为 V 时，D 必须携原键值交付一次，V 只发一次原文且无 K 覆写。直接及排队组均核实实际派发。反转首项或删除 K 时分别报 `InvalidRequest` 或 `CapabilityUnsupported`，D、V 均零新增认领、引用、入队、用户消息或派发，附件仍为临时态且可释放。不能剥键误发纯文本，也不能等到写入历史、认领附件后才由受检句柄拒绝。
  - 冷态分叉的两组明确拒绝均原样返回，各一次协商、一次分叉、零恢复，失败不新增分叉记录。未换代组只收窄原目标并更新修订，再试零新下行。换代组的摘要、能力修订及订阅不因旧拒绝变化，同号替换亦不受旧结果影响。健康新记录可独立成功分叉，临时失败不固化。
  - 热态首次协商的两种明确拒绝均返回 `CapabilityUnsupported`。原目标及活跃句柄仍匹配发起记录时，运行库目标与四个节点读口均关闭分叉，既有订阅收到收窄，仅真实变化更新能力修订。重试仍拒绝，两次合计一次协商、零恢复、零底层分叉、零新增会话及工作树。入口消失与实际派发拒绝同样核对当前记录和读口，按 DBND-006 分列派发次数。临时失败及协商期间换代导致原记录失效时均返回 `InternalUnavailable`，不凭冷态 `false` 更新当前摘要，不发拒绝通知、不增能力修订。两组各自健康重试成功，合计各两次协商、一次实际分叉、零恢复。已进入底层分叉后的旧错误仍按原规则返还。
  - 冷态强度两次均报 `CapabilityUnsupported`，共一次协商、零恢复、零发言。`session_configs()`、`live_summaries()`、`SessionList`、订阅与目标查询均为 `supports_effort=false` 且 `supported_efforts` 为空。B 与目录原有候选范围不变，首次可见收窄后重试无新增能力修订。冷态肯定可按握手结果原样发送，暂时失败不形成否定，空白参数不协商。

### DBND-008 节点配置、卸载与重绑

- 用例级别：L6
- 操作步骤：PV2 使用 DBND-007 的真实节点、双连接和各读口，复跑 `dcr_004` 至 `dcr_006`、`sess_041`，核对命令返回时的配置、修订、在线状态和订阅收敛值。
  1. 通过 `SessionCreate` 后首次普通发言及卸载后原标识恢复，分别注入 DBND-004 的 `Models` 协商反证、`Unknown` 和支持但空候选三组。打开后先读快照与订阅，再用 `SessionConfigUpdate` 修改合法自定义模型，比较目录和另一受支持绑定的前后读数、真实观测及实际设置次数。
  2. 对 DBND-007 中同名 K 的两种顺序，首项已被拒后分别在空闲和健康回合进行中用 `SessionConfigUpdate` 请求 K 的 D、V。对照另一已声明会话键正常修改，并检查 `SessionPrompt` 直接、排队和排空后的实际派发记录。核对两个作用域的描述与既有设置。
  3. 分别修改模型、权限及各会话键，覆盖 DBND-004、DBND-005 的回执矩阵与旧工厂。创建时交付 A，运行期改为 B，分别选择持久、易失、部分成功和重置。卸载后用原标识恢复，加入当次修改 C 及恢复后设置失败。复测旧绑定拒绝、卸载、重开、新摘要与下一次合法调用。
  4. 按 DBND-007 步骤 7 的两序及卸载、驱动失败事件、驱动事件通道直接关闭三种路径，分别在失败前、热态拒绝后、卸载或断开后、同号重新接纳后读取会话配置、观测值、待交付项、保留项、在线摘要与订阅。各组以 `SessionConfigUpdate` 分别请求 K 的 D、V，并从发言入口反向提交回合 K。对照无关合法会话键，分列失败事件自身的时间线。
  5. 按 DBND-007 步骤 9 复核健康卸载、拒绝后立即卸载和拒绝后同号健康恢复再卸载。以同一原生标识分别恢复相同描述、反转首项、移除 K 或仅修改回合默认值。逐次检查握手中同名描述的顺序、默认值、恢复请求原始参数、会话设置调用及两种发言入口的回合实际输入。对照冷态允许暂存的合法会话修改、重置及健康重绑后首次显式修改。
- 预期结果：创建和恢复时模型明确不支持的目标从打开后首份快照及摘要起不公布模型候选及默认值，真实 `initial_model` 仍可见，合法修改报 `CapabilityUnsupported` 且零模型调用，不改变目录及其他绑定。未知不记为否定，待确认的易失模型不自动重发，支持但空候选时合法自定义模型成功一次。步骤 2 的同一热态绑定中，同名 K 仅移除首项描述，另一描述保留。两种会话值在会话首项被拒后均报 `CapabilityUnsupported`，回合首项被拒后均报 `InvalidRequest`，拒绝不派发、不改设置、不增加队列，回合路径满足 DBND-007。仅真实目标发生可见收窄时更新能力，不伪造配置成功。合法非空报告先同步确认项再返回原错误，越界报告零更新、零重试。旧工厂无快照时不清空现有值。初始只交付非默认显式项，延迟项只补一次。恢复请求不带历史覆写，恢复后仅补仍有效的易失项，B 已持久化时不重放 A，C 或重置优先，单轮不继承。失败句柄关闭，仅原生恢复确认持久化的生效项可保留。旧结果不影响重绑能力、设置和调用。
  - 两个作用域都不得因为剩余描述或剥默认而获得原来没有的调用权。热态原合法键已拒时报 `CapabilityUnsupported`，错误作用域仍报 `InvalidRequest`。拒绝后用户设置、待交付项和保留项不变，零新增设置、入队、认领和派发。冷态按原规则暂存的合法会话修改不计为原生设置，不以收窄后的摘要改判作用域。
  - 同号重绑按新握手裁决，不继承旧拒绝。会话配置的合法 V 恰好交付一次，D 按原重置语义处理。错误作用域和未声明键分别报 `InvalidRequest` 和 `CapabilityUnsupported`。回合 K 按 DBND-007 的新默认值及首项校验，错误不新增消息、认领或派发，成功也不得把回合值写成会话设置、待交付项或保留项。恢复请求无历史覆写，未请求的模型、权限和单轮设置不补发。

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
