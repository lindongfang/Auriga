# Tests

## 共用执行条件与真实边界

- NDC-001 至 NDC-015 全部必验，长期正文归 `acp-driver`，相关 `session-execution` 和 `permission-approvals` 场景只引用编号。按[提案](proposal.md)逐组核对，SC1 对应 001 至 003，SC2 对应 004 至 006，SC3 对应 007 至 009，SC4 对应 010 至 013、015，SC5 对应 013 至 015 及前四组的新旧对照。按此顺序逐类固定样本、切换生产入口、核对差异、清退旧实现。保留原有用例。
- 基线为 `f3455e4717cc08bbf24bfea2f21bcf87d910c7be`。两版分别用隔离构建目录和相同合成输入。先在旧生产代码上运行兼容的回归断言，分别复现 `turn/start` 漏计显式配置、`turn/steer` 漏计目标回合、回合标识被裁剪、两轨图片及 ACP 文本资源在可内联时误降级。记录每项完整请求应有字节数、预算、预期与实收块类型、实收次数及首个失败断言。标识裁剪和副本提前回收分开取证，不让前一个失败掩盖后一个。新接口尚不存在导致的编译失败不能证明缺陷。通知原文可先用两条不同帧证明旧 `Unknown` 无法区分原文。其余行为在两版分别核对同一份独立预期，不向同一会话双发。差异逐项关联规格或设计，不整体更新期望迁就实现。
- 按 [README](../../../README.md#快速开始) 与[驱动一致性指南](../../../testing/guides/driver-conformance.md)准备工具、离线依赖和浏览器。Windows 在同一 PowerShell 进程先执行 `. ./testing/ci/windows-owner.ps1`。从仓库根目录运行，每版的受管程序与测试共用该版 `CARGO_TARGET_DIR`。新增断言与夹具随受测代码入库，按实际测试名、样本分支数与退出码核对命中。下列命令是整组复现入口。
  - 协议和运行库执行 `cargo test --locked -p auriga-harness-protocol -p auriga-harness-runtime --lib`。受管协议执行 `cargo test --locked -p auriga-harness-protocol --test acp_driver_integration --test codex_app_server_mux --test event_stream_transport`。三个自定义入口须在 `main` 的 `tests` 列表登记用例，按输出逐个核名。单组过滤示例为 `cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux -- CMUX-005`，不用 `--list` 或 `--exact` 判断命中。
  - 节点执行 `cargo test --locked -p auriga-node --lib`。受管互操作执行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test standard_acp_interop --test codex_app_server_interop --test m2_lifecycle_external_backup --test elicitation_barrier_e2e --test m2_collab_approvals -- --test-threads=2`。受管配置与公共回归执行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test driver_conformance --test harness_governance_d1_d11_e2e -- --test-threads=2`。
- L5 用真实编码器、收帧器、连接、路由、运行库或宿主适配器直接调用。受限附件从临时测试目录经真实授权入口读取，可在测试内计数。单独连接的原生对端为受管测试程序。L6 从本机所有者客户端经 `HeadlessHost` 统一入口、会话执行体、运行库和协议连接到受管子进程，核对回执、在线事件和适用的本地快照。上行尺寸限制可能先拦截大输入，此时用实际驱动句柄复现完整下行边界，另用能通过上行的附件组合或测试预算走节点。不用上行拒绝证明下行检查生效。
- 所有涉及下行的用例按[设计对照表](design.md#出站启动参数与线缆-json-对照表)检查子进程实收参数、合成环境、握手、请求及回复。按连接在解析前比较原始字节，只对进程号、临时路径和动态编号按实际来源逐项关联。断言未改项零覆写、恢复不回环、无额外启动、探测、重放、重试和热绑定顺序变化。以握手、完成帧、回执或同步屏障界定观察窗口，限时排空后核对零发送与零尾随事件。比较器对副本分别改一字节、交换块、删中段、重复发送、换目标、加入未选配置或重编码未知帧，均须检出。
- 隔离工作区、数据目录、登录环境、端口与进程。成功、异常、取消和超时均只清理本次资源，核对本次子孙进程及受管登记归零。原文仅在隔离夹具内核对。按[脱敏规则](../../../docs/architecture/operations.md#22-脱敏)只保存计数、分类和比较结果至 `testing/runs/centralize-native-driver-codecs/`。Windows、macOS、Linux 在同一干净受测提交分列工具链、特性、命令、测试名、数量、退出码和逐例结论。断言不符记 `failed`，缺环境、缺入口、零命中或只有夹具待机记 `not-run`，必验项未全过不放行。禁用真实账号、真实厂商调用与付费模型，单列 [HAPI-011、冻结的 TRNS-038 与 TSREF-006](../../../docs/plans/backend-refactor/overview.md#专项验证) 未执行，受管结果不能证明实机行为、缓存命中率或补齐前批缺口。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 原生输入按完整请求限制出站帧 | 请求恰好满足预算 | NDC-001、NDC-002、NDC-003、NDC-014、NDC-015 |
| specs/acp-driver/spec.md | 原生输入按完整请求限制出站帧 | 完整参数令输入超限 | NDC-001、NDC-002、NDC-003、NDC-013 |
| specs/acp-driver/spec.md | Codex 未知通知原文仅向显式选择的接收者交付 | 单路接收区分省略与显式空值 | NDC-010、NDC-012、NDC-013、NDC-015 |
| specs/acp-driver/spec.md | Codex 未知通知原文仅向显式选择的接收者交付 | 复用连接只向本次已绑定的接收者交付 | NDC-011、NDC-012、NDC-013、NDC-015 |
| specs/acp-driver/spec.md | Codex 未知通知原文仅向显式选择的接收者交付 | 其他帧和协议错误不借用原文通道 | NDC-010、NDC-011、NDC-012、NDC-013 |

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | 含 Unicode 转义与非字符串干扰字段的子会话委派热路径保真 | NDC-004 |
| openspec/specs/acp-driver/spec.md | 会话调度、反向权限审批透传与未知能力报错 | ACP v2 插入确认与前台回合终态顺序独立 | NDC-005 |
| openspec/specs/acp-driver/spec.md | 双轨单向只读任务规划清单（`PlanChecklist`）映射与脱敏保真 | 双轨计划通知解析、外部噪声隔离、回合原位覆盖与全链路脱敏 | NDC-005、NDC-013 |
| openspec/specs/acp-driver/spec.md | 独立驱动报告配置消费范围 | 恢复及同维度修改 | NDC-006、NDC-014 |
| openspec/specs/acp-driver/spec.md | 独立驱动的资源与内容隔离 | 结构化内容与敏感信息 | NDC-002、NDC-003、NDC-007、NDC-008、NDC-009、NDC-013 |
| openspec/specs/acp-driver/spec.md | 审批和提问的提交回执与取消补偿 | 已提交的响应不产生补偿、未提交的响应只撤销对应请求一次、子代理即时请求与发布取消竞态、停机排空和待决计时恢复 | NDC-007、NDC-008、NDC-009 |
| openspec/specs/acp-driver/spec.md | 原始扩展保真、大数不失真与诊断脱敏 | 未知扩展字段与大整数原样透传及错误脱敏 | NDC-001、NDC-007、NDC-013 |
| openspec/specs/acp-driver/spec.md | 已转正附件块按对端能力分级下行透传与单帧防爆 | 按对端能力与 2 MiB 阈值分级透传图像、文本与资源链接并守住 4 MiB 单帧上限 | NDC-001、NDC-002 |
| openspec/specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截 | NDC-003 |
| openspec/specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 正常终态、取消与连续回合的副本隔离 | NDC-003 |
| openspec/specs/session-execution/spec.md | 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离 | 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝 | NDC-003 |
| openspec/specs/session-execution/spec.md | 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入 | 排队提示词在取消、前序失败、派发失败与停机时的终态留痕 | NDC-003 |
| openspec/specs/session-execution/spec.md | 外部原生会话零副作用浏览与发消息自动登记恢复 | 外部原生会话只读连接池复用、跨会话预览隔离、写接管驱逐与五步停机归零 | NDC-005、NDC-006、NDC-014 |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 多端并发抢批先到唯一生效、原样透传 optionId 与伪造选项拒绝 | NDC-007、NDC-008 |
| openspec/specs/permission-approvals/spec.md | 严格权限审批原样透传、先到唯一裁决与失败关闭 | 原生 `availableDecisions` 动态全量投影、未知规则盲透传与缺失安全兜底 | NDC-008 |

## Cases

### NDC-001 三种请求的字节计数与实收帧对照

- 用例级别：L5
- 操作步骤：经 `acp_driver_integration`、`codex_app_server_mux` 及两包单测分别构造 ACP v1/v2 `session/prompt`、Codex `turn/start` 和 `turn/steer`。输入含首尾空白、引号、反斜线、换行、中文、多个块、嵌套原文扩展和 `900719925474099312345`。覆盖长会话标识、显式模型、沙箱、单轮强度和实际目标回合。以对端收到的完整行去掉分隔符独立计数。未取号时只把顶层请求编号词法替为 `18446744073709551615`，其余字节不变。按该长度构造恰好、少一和多一字节的预算，再用大于硬限的业务预算覆盖 `4 MiB` 边界。穿插重复计长、拒绝和合法调用，检查编号及待响应项。
- 预期结果：计长与实收或守界编号样本逐字节长度相同，含数组逗号、全部参数及扩展。ACP 有 `jsonrpc`，Codex 无。业务预算与硬限取小，等于允许且只发一次，超过时运行库返回 `InvalidRequest` 并零发送。裸协议连接按真实编号检查硬限，越界仍报 `LineTooLarge`。单独计长不取号、不登记请求、无出站活动，下一合法请求编号与未计长对照相同。

### NDC-002 ACP 文本、附件分级及原连接保活

- 用例级别：L5/L6
- 操作步骤：在 `standard_acp_interop` 的 `acp_025`、`acp_030` 路径覆盖两版本的纯文本、转正光栅图、UTF-8 文本和二进制混排。分别令单件与累计内联量等于及超过 `2 MiB`。检查带空格、中文、盘符及共享路径的 URI。切换 `image`、`embeddedContext`、`resourceLink`，用伪装图片的主动文本、未转正、跨根及保留前缀附件走直接句柄和节点。每次拒绝后原连接再发正常文本。
  两轨共用的 L5 临界样本先在宽预算下确认内联块，用同一合成内容、实际媒体类型、Base64 或资源 URI 独立构造预期块，核对其原始编码，再将末块与前置逗号计入 NDC-001 的完整守界信封，记总长为 `L`。不得从已降级的实收帧或被测计长函数反推 `L`。分别以 `L` 和 `L−1` 调用原公开附件入口，并用固定预算加减一个 ASCII 填充字节复测实际发送。选用足够大的预算内 PNG，确保末块含逗号小于 Base64 长度加 64。ACP 另用不需转义的文本，L5 合成附件守卫提供隔离文件句柄和仅供 URI 编码的短绝对路径，确认末块含逗号小于正文长度加 128。实际节点路径另测。为降级组选用能装下的链接，再测链接也超一字节。
- 预期结果：原文与块序不变，图像魔数、Base64、文本资源、链接的名称、大小、媒体类型和路径编码保持正确。旧版图片与短 URI 文本资源在 `L` 的误降级或误拒绝分别命中。修复后 `L` 保留 `image` 或 `resource` 并仅发一次，`L−1` 才按能力改用可装下的 `resource_link` 或明确拒绝。主动文本不当作图片。能力不足报 `CapabilityUnsupported`，非法归属或完整帧超限报 `InvalidRequest`，不读越权内容，不发送部分请求。后续调用在原进程、会话与连接成功。

### NDC-003 Codex 发起和追加分开守界并回收副本

- 用例级别：L5/L6
- 操作步骤：在 `codex_app_server_interop` 复用 `acp_037`、`acp_040` 与 `STAGE-002` 的受控回合。共享守护启动 A、B，混排用户文本、小图、文本附件及需暂存的大图。先在无覆写发起路径用 NDC-002 方法独立编码 `image` 数据 URL 末块，核对 `L`、`L−1` 和连 `localImage` 也装不下三组。另以不再降级的输入分别令仅加入 `model`、`sandboxPolicy`、`effort` 或三者后恰好达限、再超一字节。在独立 L5 样本用测试异步屏障暂停已准备的请求，等同一真实句柄的 `set_session_config` 返回后放行会话泵取出请求。逐次核对附件打开次数、暂存文件和原件。
  保持 A 活跃，由对端返回首尾带空白、内部含引号、反斜线与中文的长回合标识。先在宽预算经 `SessionSteer` 核对原值，另以纯空白标识直调句柄。对合法原值按 NDC-001 独立计长，保持目标不变，仅将正文增加一个 ASCII 字节，分别测完整 `turn/steer` 恰好达限和超一。另以足够预算发送带 `localImage` 的追加，控制回执成功、拒绝、迟到及 `attachment-steer-timeout`。超时组确认对端已实收，保持同一回合活跃超过一个缩短的清理窗口，查副本后再放行原回合终态，复查宽限期内及到期后的副本。夹具的同步文件名用独立安全编号。每次本地失败后 A、B 均继续交互。
  分开验证取消。L6 参照 `queued_prompt_lifecycle` 的 `sess_020`，在真实 Codex 节点首轮已活跃且未放行终态时提交第二条 `SessionPrompt`，从摘要确认 `queuedInputs` 增加后发 `SessionCancel`，核对实收、实时流与历史。L5 运行 `turn_control_codex_cancel_while_turn_start_response_is_held`，在对端已收到 `turn/start` 但扣留回执时调用句柄取消，然后放行回执并继续下一轮。不得写入内部提交状态或假定直接句柄会替节点取消排队请求。
- 预期结果：旧版 `+64` 误降级与显式配置漏计分别命中。无覆写的 `L` 保持内联，`L−1` 改用能装下的 `localImage`，仍超限则整帧拒绝。发起只用泵取出后的一次配置快照，按该快照检查及发送，不重读附件。`[附件 …]` 文本前缀与路径表示不变。纯空白目标报 `InvalidRequest` 且零发送，其他标识仅用 `trim` 判空，计长、实收 `expectedTurnId` 和活跃回合匹配均使用未裁剪的原值。追加恰好达限时在回合结束前仅送达一次，不转新回合。完整发起或追加超限均报 `InvalidRequest`，目标请求零次，发起可再次提交，追加不结束活跃回合。
  未交付副本有界回收。超时组中旧版裁剪导致匹配失败及副本提前清理须能单独检出。已送达但回执未知的副本在原活跃回合全程可读，自该回合终态起保留完整宽限后才清理，迟到回执不清理后续回合。节点取消只中断活跃回合，第二条零下行帧，在实时流和历史各以 `UserPrompt`、`promptStatus=cancelled_queued`、`isComplete=true` 保留原文及独立轮次。已发组取得原回合号后仅一次定向 `turn/interrupt`，只收到一次取消终态，下一轮正常完成。守护、其他路由、永久附件和原件保持可用。

### NDC-004 ACP 同步委派筛选与完整解析一致

- 用例级别：L5/L6
- 操作步骤：沿 `acp_024`、`acp_029` 将同一原始更新交给协议快筛、完整视图、运行库及受管会话。用 64 至 512 KiB 的 `\u001b`、`\u001B` 和 `\u4e2d` 常规增量检查委派慢路径进入次数。在尾部交替用 `"\u0073essionUpdate":"\u0073ubagent_update"` 和普通同名键覆盖，交换顺序，加入嵌套干扰、非字符串、空白及 `null`。分别开关旧委派支持，混入标准 v2 与 `subagent_delegated`，紧接子增量及审批。覆盖父来源缺省、别名回退、未绑定父、自指、试图更换已绑定标准父和外部来源。
- 预期结果：纯常规大帧在委派预筛不分配、不进慢解析，正常增量仍可消费。转义键和值完整解码，同层最后一个键生效，嵌套干扰无效。v2 外层会话为父、内层 `sessionId` 为子，旧委派依次认 `subagentSessionId`、`childSessionId` 并按既有来源回退。筛选与完整解析的有效身份一致。版本或来源不符、无有效子标识均不新增绑定，旧格式缺标识保留既有普通工具回退。合法首个子交互仅在委派发布后交付一次。

### NDC-005 ACP 实时定序和只读预览各守范围

- 用例级别：L5/L6
- 操作步骤：在 `standard_acp_interop` 的 `acp_011`、`acp_013_014`、`acp_017` 及 `m2_lifecycle_external_backup` 的 `sess_016`、`sess_external_preview` 路径分别送入同批更新。切换 v1 回执终态与 v2 确认先到、后到，混入初始和重复 `idle`、另一 `messageId`、重复子终态、未知及类型错误的停止原因。包含用户回显、模型分片、推理、工具、内容数组、嵌套与平铺计划、未知状态、Markdown 勾选和普通文本计划。执行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test plan_checklist_dual_track -- --test-threads=2` 对照两轨根、子、外部计划及跨回合更新。预览在 `session/load` 期间交错目标、已委派子、空来源和外部更新，发送 270、512、513 条短记录及超长中文和转义密集文本，再取消一次读取。
  L5 在内置驱动原始预览收集器，L6 在节点 `external_session_preview` 出口分别计算总长。独立序列化预期条目数组，含括号、逗号和转义，记长度为 `J`。用含需转义字符的非空 `native_session_id`，将完整标识序列化成 JSON 字符串，含引号记长度为 `I`。保持每条不超 4 KiB 且总数低于 512，分别构造 `J` 恰好 160 KiB、超一字节，以及 `J + I` 恰好 160 KiB、超一字节。后一组须确认驱动原数组仍可完整装下。另用单条超长、总量富余的样本验证既有截断标记。
- 预期结果：逐项对照事件种类、键、作用域、顺序、合并方式和完成位。v1 按原回执收束，v2 只在确认关联且有效前台活动回到空闲后结束一次，不重复发布用户回显，子终态不结束根。未知原因归 `unknown`，非法类型按原协议报错。结构化计划及有效勾选生成清单，未知状态保留 `Unknown`，普通计划文本回退推理。同回合计划保留键与锚点并原位替换，下一回合另起锚点，外部计划不重置静默计时。预览仅保留原允许的条目及本次作用域，排除状态和子终态。单条超 4 KiB 按字符边界附 `…[已截断]`，条数最多 512。L5 数组上限为 160 KiB，L6 数组上限为 160 KiB 减 `I`。各层恰好装下且此前无截断时保留全部并返回 `truncated=false`，超一字节时丢弃越界项及后续项并置真。上游已置真时节点即使无需二次裁剪也保留真值。触顶仍排空有界通道，取消和正常结束均释放只读进程，无实时重放或两库写入。

### NDC-006 Codex 历史内容和沙箱观测

- 用例级别：L5/L6
- 操作步骤：通过 `codex_app_server_interop` 与运行库配置、预览单测，向 `thread/read` 返回文本、空项、`image`、`localImage`、未知项、推理摘要和长文本。按 NDC-005 分别测试单条及条数边界、L5 `collect_codex_thread_preview` 的数组 `J`、L6 节点出口的 `J + I` 恰好 160 KiB 和超一字节，以及上游已截断但节点无需再裁剪。`I` 取客户端传入的完整 `codex-thread:` 标识的 JSON 字节数，含引号与转义。让 `thread/start` 与 `thread/resume` 返回字符串、含 `type` 或 `mode` 的对象、二者冲突、非字符串 `type`、未知字符串 `type` 加合法 `mode` 及空值。使用隔离的合成公开配置，核对恢复后的观测、下一轮实收帧和共享守护进程。
- 预期结果：每次预览仅一次目标 `thread/read`，下行线程号去掉协议前缀，`includeTurns` 为真，同一守护无重放或落库。用户文本按原顺序换行，每种图片各一个 `[图片附件]`，无原路径和图片数据。空项与未知项不制造占位，推理优先摘要。两层分别按各自预算保留恰好装下的完整数组，超一则从越界项起丢弃并置 `truncated=true`，节点保留上游截断位。沙箱字符串按原别名归一，优先字符串 `type`，不存在或非字符串时才取 `mode`，未知字符串不推断合法值。只更新观测，不改本地配置、不反写未选项。

### NDC-007 ACP 审批的标识、选项与回写

- 用例级别：L5/L6
- 操作步骤：沿 `acp_driver_integration`、`standard_acp_interop` 的 `acp_015` 和节点审批路径，分别发送含 `toolCallId`、`id` 及多级工具名称的请求。选项混排数字、转义字符串标识、重复显示名、未知 `kind`、嵌套扩展和超 53 位整数。给合法标识搭配异常标签和可用备选名，另测空选项集合、缺标识和未知来源。在协议、统一交互和子进程实收三个位置核对，分别选中非首项及撤销。
  L6 复用 `m2_collab_approvals` 的 `daem_008`。收到有效审批卡后，持会话写权限的客户端先经 `approval_decide` 提交不存在的 `optionId`。等错误返回，检查原卡、待决计数及该原生请求的回复数，再用新命令编号对同一审批标识提交合法选项。另测两个获权客户端竞争及无权管理端请求。
- 预期结果：工具标识与名称沿用 `toolCallId` 优先 `id`、`toolName` 优先 `tool`、`name`、`kind` 的规则及安全回退。协议保留整项原文、顺序和标识词法，异常展示字段不丢合法选项或推断允许。不可用选项集合、无归属或撤销均不产生允许。客户端非法选择返回 `InvalidRequest`，原卡仍为 `Pending`、待决数不减、原生零回复（包括取消）。同卡后续合法选择只生效一次，选中标识保留原类型和字节，提交成功后卡片才结束。抢批仅一方成功，管理端返回 `Unauthorized`，均无额外原生回复。

### NDC-008 Codex 并发审批按请求还原决策

- 用例级别：L5/L6
- 操作步骤：沿 `codex_app_server_mux` 的 `CMUX-004`、`codex_app_server_interop` 的 `acp_036` 和双树委派用例，在同一连接交错根、子和另一绑定的命令执行及文件修改审批。让两项请求的 `d0` 指向不同原文，逆序裁决。覆盖四种标准字符串、执行规则对象、两种网络策略字段拼写及允许、拒绝、未知动作，加入未知对象、转义和嵌套大整数。分别省略、清空 `availableDecisions`，另测对端撤销。L6 按 NDC-007 对合法卡先提交不存在的短号，核对原卡、待决计数与实收，再用新命令编号对同卡选择合法的未知规则项。L5 单独在 `forward_codex_approval` 真实动态决策表路径，由测试交互接收端直接返回表中不存在的短号，不经节点。
- 预期结果：候选按原顺序逐项对应，展示短号只在本请求有效。标准决策及规则分类与基线一致，未知项可选且不暗示允许，展示无规则参数和域名。缺失或空数组仍按 `accept`、`acceptForSession`、`decline`、`cancel` 兜底。L6 非法选择返回 `InvalidRequest`，原卡仍为 `Pending`、待决数不减、原生零回复（包括取消）。同卡后续合法选择仅一次逐字节回写对应决定。只有 L5 直达动态短号表的错误选择返回 `CodexApprovalDecision::Cancel`。已撤销请求无迟到授权，混合委派不向冲突树发布交互。

### NDC-009 双轨结构化提问和提交回执

- 用例级别：L5/L6
- 操作步骤：运行 `elicitation_barrier_e2e`、两包 `elicitation` 和 `reverse_receipt` 相关用例。ACP 发送 `requestedSchema` 的单选、多选、布尔、自由文本及多题 `questions`，Codex 发送重复标签、可补充和空选项题。分别提交、取消并校验原请求编号和答案。仅用合成地址检查 ACP 已准许和被拒绝的链接，不打开网页。对两轨审批和提问分别在子委派发布前、用户答复后至写队列接纳前、接纳后设置屏障，交错对端撤销、写端关闭、回执丢失、暂时背压、超时及停机。
- 预期结果：题目和子归属正确，ACP `accept` 的 `content` 保留标量类型及数组顺序，取消为 `action=cancel`。Codex 按题号还原原标签与补充内容，取消为空 `answers`。链接访问范围不变，拒绝时无待决残留。仅写队列接纳后确认提交，包括显式取消，无补偿。已投递但未提交时先报失败，再向仍可接收的控制面按原编号仅补偿一次。未发布交互无孤卡和补偿。挂起时静默计时暂停，清零后恢复完整窗口，停机可排空且其他会话不受影响。

### NDC-010 单连接显式读取未知通知原帧

- 用例级别：L5
- 操作步骤：在 `codex_app_server_mux` 的单连接受管路径分别用原入口和显式入口独立接收同一组字节。对同一未知方法依次发送省略 `params`、`params:null`、含转义线程标识和嵌套扩展的对象。加入未知顶层字段、空格和制表符、转义键、不同字段顺序、`900719925474099312345`、`1.20e+03` 及字符串内的 U+2028/U+2029。混用 LF、CRLF、跨块和同块多帧，留存第一份结果至后续读取后再比较。暂停并恢复小容量接收端，最后释放结果和接收者。
- 预期结果：旧入口、原观察器和 `parse_line` 保持原通知语义，默认无原帧留存。显式入口对每条未知通知均可只读借用与 `on_frame` 输入完全相同的字节，保留首尾空白、转义、数字词法及省略与空值之别，只剥离传输分隔符。后续读取不覆盖前份结果，单路沿用有界等待，无额外队列、读线程、请求或应答。

### NDC-011 复用路由选择、同名重绑与队列满

- 用例级别：L5
- 操作步骤：在 `codex_app_server_mux` 及 `mux` 单测上，分别用创建和恢复入口给 A 显式开启原文，B 使用旧接口或默认 routed 接口，再交换选择。响应后同批发送根及已确认子的未知通知，并交错无参数、`null`、位置数组、空白、非字符串、重复 `threadId`、未登记和注销后帧。用观察器屏障停在已确认旧绑定、尚未入队处，注销并在测试内同名重绑后放行，另保留一份旧队列积压。再单独填满 A 或关闭其 routed 接收端，持续给 B 送有效通知和审批。
- 预期结果：仅本次命中且显式开启的绑定可读原帧，观察器与接收端见同一份内容及绑定身份。默认绑定只收自己的旧语义。无归属帧零广播、零原帧复制。重绑不继承选择或旧积压，旧结果不能匹配新句柄，新到达的有效帧按新绑定处理。满队列或关闭 routed 接收端只隔离该路，B 继续使用原连接。旧接口仅保留观察器的行为不变。

### NDC-012 原文通道排除其他帧和异常输入

- 用例级别：L5
- 操作步骤：在单路、复用及 `event_stream_transport` 路径穿插已知合法通知、含未知条目的已知通知、成功和错误响应、未知反向请求、空白心跳与合法未知通知。分别在新连接注入非法 UTF-8、损坏 JSON、错误 `jsonrpc` 版本、冲突信封和已知通知的错误参数类型。用未知通知填充至换行前累计 `4 MiB` 及多一字节，分别测试 LF、CRLF 和未换行连续分块。
- 预期结果：已识别通知无原文，响应仅完成对应请求。未知反向请求按原编号只回一次 `-32601`，无原文或误审批，后续正常回合可继续。空白心跳跳过。无效输入沿用 `InvalidPayload`，累计超限立即 `LineTooLarge`，均无原文交付，按原连接错误路径回收。累计长度含紧邻 LF 的可选 CR，等于允许，交付字节剥离该 CR 和 LF。

### NDC-013 原文生命周期、诊断和上行隔离

- 用例级别：L5/L6
- 操作步骤：复用前述样本，为原文顶层、方法、参数、正文、路径、工具、计划、选项、答案、授权链接、启动和环境放入不同标记。用测试内计数或可追踪的所有权断言检查新旧入口复制及释放，覆盖未命中、已知、队列满、接收端丢弃和关闭。检查可格式化类型及外层容器的 `{:?}`、`{:#?}`、错误链、标准错误和诊断，再复核原业务字节。运行 `cargo test --locked -p auriga-harness-api --test privacy` 与两包 `redact` 测试。经节点内置驱动在两条可见增量间插入未知通知，核对会话事件、订阅、历史及重开后的快照。
- 预期结果：默认、非未知及无路由均无原帧副本，显式命中至多一份，观察器不额外复制。消费或丢弃最后一份结果后释放，无独立缓存。调试、日志、错误和断言输出无敏感标记，格式化未清空业务值。内置驱动未开启原文，前后可见增量均到达且顺序正确，未知原文不产生上行、订阅、工作台或持久化内容。

### NDC-014 两种进程模型与原生缓存边界

- 用例级别：L6
- 操作步骤：运行受管配置与公共回归，复核 `driver_conformance`、`dcr_`、`acp_043`、`acp_resume_and_load` 及双树路由。两版各执行冷态、默认新建、两轮、显式单维更新、单轮强度、只读已纳管历史、定向取消、卸载、恢复和下一轮。比较原始启动参数、环境、进程、握手、请求顺序及次数。ACP 覆盖支持恢复、仅加载和均不支持，Codex 同守护并行 A、B，区分仅驻留句柄与原生已保存值，再加入用户重置。核对配置、摘要、事件顺序与进程退出。
- 预期结果：公共用例和虚报能力、缺失中段、重复终态、迟到增量负例均命中。ACP 使用注册参数，空参数样本为 `[]`，v1 新建及恢复含空 `mcpServers`、v2 省略。Codex 默认仅 `app-server --stdio`，每代握手一次，按需探测次数不变。未改项省略或为 `null`，不覆写审批，不追加隐藏内容。恢复无历史补丁，只维持仍有效且已丢失的显式会话项，当前修改或重置优先，单轮不继承。浏览已纳管历史零唤醒，不刷新热绑定。取消只影响目标，ACP 释放独占进程，Codex 仅注销对应路由，B 保持可用，停机归零。

### NDC-015 工作区外新旧消费者与生产路径清退

- 用例级别：L5
- 操作步骤：执行 `node testing/ci/harness-consumers.mjs`，在独立 Cargo 根目录按默认与关闭默认特性编译驱动、协议和注册表并核对生产依赖树。旧协议消费者显式构造并完整解构 `Unknown { method, thread_id }`，无通配穷举旧枚举，保留 `parse_line`、单路连接、配置字面量、观察器、原创建与恢复及两种 routed 签名。新消费者检查单路和复用创建、恢复的只读读取，反例尝试修改借用、伪造路由及默认序列化。执行 `cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered`、`cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`。按四组逐项审查生产调用及旧实现去向，核对 `npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web` 和 `cargo deny check`。
- 预期结果：新旧正例及两个运行示例成功，反例仅因预期的只读、可见性或序列化约束失败。12 个 Rust 包不变，协议客户端工作区生产依赖仅 `platform`，运行库仅依赖该层、`platform` 与 `harness-api`，两驱动不互引。原附件构造入口兼容。无运行库重复信封估算、原生字段解析、第二套路由或新消息队列。附件授权、配置时机、事件映射和提交状态仍由原责任方管理。分层及静态护栏覆盖新位置，客户端协议、生成契约与存储结构不变。真实构建、三平台产品测试、协议契约和 Chromium、WebKit 双内核检查均有通过证据，安全与供应链另行留证。
