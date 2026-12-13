# harness-protocol 与 harness-runtime 联合调整方案

**状态**　待实施。代码基线为本地 `main` 的 `ea934a25`，包含 #576 的驱动契约调整。下文列出迁移目标和验收条件，不代表功能已交付。承接[后端模块迁移计划](overview.md)和 [ADR-0038](../../architecture/decisions.md#adr-0038-后端分层复用与扩展边界)。职责以[原生协议客户端](../../architecture/backend/overview.md#原生协议客户端的职责边界)和[驱动运行库](../../architecture/backend/overview.md#驱动运行库的职责边界)为准。行为以[驱动规格](../../../openspec/specs/acp-driver/spec.md)、[会话执行规格](../../../openspec/specs/session-execution/spec.md)和实施时适用的增量规格为准。

**目标**　让每项原生消息只由对应协议实现解释，每条连接的原生路由归属只有一个判定来源。运行库以确认后的结果执行驱动适配，平台统一保障进程与文件操作。迁移期间遵守 [Harness 管控原则](../../architecture/backend/harness.md)，保持原生输入、缓存、授权范围和持久化行为。

## 1. 涉及模块与交付范围

| 模块 | 本轮范围 | 完成判据 |
|---|---|---|
| [platform](../../../crates/platform/src) | **直接调整**。接收常驻进程启动监督、受控目录和平台文件操作 | 保持同步边界和零工作区依赖，无驱动名、协议模型或会话策略 |
| [harness-protocol](../../../crates/harness-protocol/src) | **直接调整**。统一原生消息构造、解析、连接内路由、交互回写、错误分类与原文保护 | 可独立建连，工作区传递依赖仅有 `platform` |
| [harness-runtime](../../../crates/harness-runtime/src) | **直接调整**。迁移重复实现，保留驱动装配、能力管理、实例与会话绑定、事件转换、回合和临时资源管理 | 工作区依赖仅有以上两包和 `harness-api`，注册表直调和节点接入遵守同一执行契约 |
| [node](../../../crates/node/src/harness_adapter) | **联调与验证**。核对端口转换、启动装配、目录注入和测试夹具，必要时调整桥接与静态检查 | 不在桥接层补写原生解析或另存路由表，跨驱动测试覆盖两条轨道 |
| [harness-api](harness-api.md) | **兼容验证**。复用公开能力、会话、附件、错误和配置结果类型 | 独立驱动示例及旧工厂可编译，不要求第三方实现运行库内部接口 |
| [control-plane](../../../crates/control-plane/src/domain/session_hub.rs) | **消费端回归**。验证审批裁决、配置记录、会话卸载与事件定序。旧覆写残留另列后续工作 | 不向运行库转移用户意图、授权或会话树状态 |

本轮不新增包，不调整上行 `protocol`、客户端消息、数据库结构或前端行为。`transcript-store` 继续管理附件正本与引用，节点只传受限访问能力。若某项必须修改公开契约、产品行为或数据权威，先明确兼容路径和对应规格，再单独评审。暂不引入字段级配置生命周期，也不提前抽象通用共享守护池。

## 2. 实施顺序

每步先补能暴露当前差距的用例，再提供目标接口、切换调用方、删除旧实现。每次合入都须能独立编译和验证。新旧接口可短期并存，禁止同时执行两次原生操作或维护两份可写归属状态。

| 阶段 | 交付内容 | 进入下一阶段前核对 |
|---|---|---|
| A　基线与脱敏 | 固定 ACP、Codex 和独立驱动样本，先修复两个包的敏感调试输出，补跨树冲突回归 | 记录迁移前的请求次数、输入字节、路由和资源计数。样本只用合成数据 |
| B　平台原语 | 下沉启动监督与目录安全操作，同步切换协议层和运行库调用点 | 三平台验证创建线程寿命、取消回收、目录隔离与文件占用 |
| C　路由归属 | 优先修复跨树冲突，在同一变更切换 Codex 分流器与运行库消费者 | 冲突不能产生错误委派，合法首帧不能丢失，其他会话继续运行 |
| D　协议编解码 | 按输入、更新与预览、审批与提问、未知通知逐项迁移 | 每项比较原生报文与统一事件，撤掉对应旧解析器后再迁下一项 |
| E　运行库执行契约 | 收紧配置回执、能力否定与实例访问，整理展示适配 | 注册表直调、节点桥接和旧驱动兼容用例通过 |
| F　整体验收 | 清退临时桥接，核对依赖、静态护栏、跨驱动与真实进程证据 | 分别记录自动化、实机、平台覆盖和未验证项 |

## 3. 平台原语与资源归属

### 3.1 常驻进程启动监督

[现有启动池](../../../crates/harness-protocol/src/transport/spawner.rs)同时管理四条常驻线程、等待队列和 Tokio 异步回执。[平台进程实现](../../../crates/platform/src/process.rs)规定 Linux 长生命周期进程的创建线程必须持续存活。按以下方式拆分。

- `platform` 提供可实例化、可显式关闭的监督池类型，负责有界队列、受管进程创建、所有权移交及工作线程回收。保持同步接口，支持非阻塞入队与结果回调，错误使用平台类型。平台不持有进程级静态单例。
- 每个 `harness-runtime` 实例持有自己的池并向协议层注入启动能力，节点协调运行库停机。独立协议消费者由其装配入口持有池，确保创建线程覆盖被管理进程的完整寿命。
- **预算待确认**　现行四条常驻线程、64 个启动许可是进程级基线。实施前须明确多实例的总上限、实例配额和饱和处理并验证资源占用，不能按实例直接倍增预算。许可仅限制启动阶段，不限制存活进程或推理并发。
- `harness-protocol` 保留异步等待、取消通知、错误映射和管道接管。保留现有公开异步入口作为薄适配，避免改变独立消费者。等待队列容量时不得阻塞异步执行线程。协议握手失败只关闭本次连接。
- 明确取消发生在入队前、排队中、创建后未交付三种情况。已取消的排队请求应跳过，已启动但无人接收的进程必须由持有方回收。不能因等待者丢弃而提前释放仍占队列的容量。成功交付后由连接持有资源，关闭或停机通过平台回收。

**停机**　按[平台停机顺序](../../architecture/backend/platform.md#3-异步运行时任务所有权与确定性停机)停止受理新启动，处理或取消排队项，收敛创建中的请求，确认未交付进程和已移交给连接的受管进程组均完成回收后，再唤醒并等待所有监督线程退出。禁止先退出 Linux 创建线程。

**验收**　覆盖队列饱和、取消后持续提交、单个启动阻塞、临时调用线程退出、握手失败与停机。验证 Linux 创建线程存活，三平台均无孤儿进程、重复回收或残留管道。 同进程启动两套运行库，让 A 的队列饱和后关闭 A，验证 B 已有进程、队列和后续启动正常。反复创建、关闭实例后核对线程、许可和句柄回到基线，并记录并发峰值。

### 3.2 中立目录与附件暂存

[ACP 探针](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs)和 [Codex 守护](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/daemon.rs)目前主要创建并规范化路径，未完整确认目录为空。[附件暂存](../../../crates/harness-runtime/src/harness_adapter/kernel/attachments.rs)还直接处理 Unix 权限并忽略部分失败。

| 下沉到平台 | 留在运行库 |
|---|---|
| 复用[路径原语](../../../crates/platform/src/paths.rs)，补齐受控根目录内的真实目录校验、链接与重解析点防护、访问权限和只读文件处理 | 指定目录用途、允许的根、是否必须为空、附件预算、暂存时机、清理范围及延迟 |
| 在创建、使用与清理时核对资源归属，平台相关失败返回可区分的错误 | 探针和守护启动前验证中立目录。创建失败、目录污染、路径越界或必要权限设置失败时拒绝使用，禁止回退到用户工作区 |

保留 `runtime/acp-probe-cwd` 和 `runtime/codex-empty-cwd` 的用途。内存模式临时目录须能确认由本次运行创建。只清理确认拥有的资源，禁止递归清空未知目录。附件暂存目录允许存在其他活跃回合的文件，不套用空目录规则。保留宿主锁保护、按回合隔离及 Codex 大图延迟清理，不改原生卸载参数。

**验收**　覆盖已有非空目录、符号链接、Windows 重解析点、权限失败、并发创建、目录被替换、只读与占用文件。失败不得启动错误目录下的进程，也不得删除已有文件或其他回合的附件。

## 4. 连接内路由与消息保真

### 4.1 Codex 原生线程归属（P0）

[分流器](../../../crates/harness-protocol/src/engines/codex_app_server/mux.rs)拒绝跨树抢占，但仍可能把包含冲突接收者的原始通知交给观察器。[运行库观察器](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs)和[事件转换](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/session.rs)会再次按局部集合登记子线程。两套判断存在分歧风险。

1. 协议客户端在读线程处理委派时，在同一临界区校验外层来源、发送者、接收者和当前连接的路由绑定，逐个确认合法接收者。保留响应同步登记及失败回滚。
2. 将本次确认的接收者及所属路由随通知交给适配器，或提供等价的绑定内只读结果。锁外调用观察器，不允许异步消费时按可复用的裸标识重新查归属。原始通知与确认结果分开保留。
3. 运行库只为已确认的子线程维护事件发布顺序、待答交互和终态去重。删除从原始接收者列表再次授予归属的路径。原生标识与 Auriga 标识的转换仍在适配器完成。
4. 协议层处理无路由、重复请求、对端撤回及提交确认。控制面核验答复者、请求和选项，业务会话树仍由唯一根会话执行体定序。

**验收**　同一连接建立 A、B 两棵树。A 的一条通知同时声明合法新子线程和已属于 B 的子线程。只允许前者在 A 发布委派，后者的审批、提问和诊断仍归 B。覆盖伪造来源、自指、嵌套委派、首个审批紧随通知、注销后尾帧、重绑及慢消费者。未知反向请求仍返回 `-32601`，只读诊断不泄漏参数。

### 4.2 编解码迁移清单

| 现有实现 | 迁入 `harness-protocol` | `harness-runtime` 保留 |
|---|---|---|
| [ACP 方言适配](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/dialect.rs)、[附件内核](../../../crates/harness-runtime/src/harness_adapter/kernel/attachments.rs) | 文本、图片、资源和链接块构造，消息信封与编码长度计算共用原生编码器 | 按能力和预算选择发送形式，读取已授权附件。禁止静默注入或用隐藏文本模拟不支持的能力 |
| [ACP 会话](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/session.rs)、[预览](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/preview.rs) | 更新类型、委派来源、计划及结构化字段的解析，实时与预览共用原生视图 | 转换统一事件，控制预览条数、字节预算和截断状态 |
| [ACP 审批](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/approvals.rs)、[Codex 审批](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs) | 工具元数据、选项标识、决策结构与答复编码。提供原文和只读语义 | 生成统一交互选项，按请求保留选项与原文映射，转交答复并区分收到答复与原生提交成功 |
| [Codex 配置适配](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/config_toml.rs)、[预览](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/preview.rs) | 原生响应中沙箱字段和历史条目结构解析 | 将原生观测映射为驱动状态。厂商公开配置仅按白名单只读发现，不读取凭据、不反写、不生成覆写 |

发送前预算检查与实际写入按相同的版本、字段、转义和帧上限计算。尚未分配请求标识时可用保守上界，禁止为估算分配真实请求、触发握手或发送报文。保留 ACP 大体积更新的快速筛选、转义键和重复键处理。

### 4.3 原文与脱敏（P0 / P1）

- **P0 调试输出**　[ACP 参数和更新](../../../crates/harness-protocol/src/engines/acp/protocol.rs)以及[运行库启动配置与注册表](../../../crates/harness-runtime/src/harness_adapter/mod.rs)可经派生 `Debug` 输出合成敏感值。逐层检查嵌套类型、错误和诊断，限制为安全类型、计数或长度。用唯一合成标记验证正文、工具参数、路径、启动参数、环境值、审批原文及授权链接均不可见。禁止把完整原文写进测试快照。
- **P1 未知通知**　[Codex 通知解析](../../../crates/harness-protocol/src/engines/codex_app_server/protocol.rs)当前对未知通知仅保留方法名和线程标识。优先增加兼容的原文接收入口，使用受保护的原始 JSON 保留未知字段、嵌套扩展及大整数词法。核查公开枚举的构造与穷举匹配，避免直接改坏旧消费者。保真不等于授予能力或对外披露，原文不得自动进入日志、客户端事件或展示库。
- **展示分工**　协议层返回稳定错误分类、原因码和经校验的授权信息。上层适配脱敏诊断和展示摘要。迁移[错误文案](../../../crates/harness-protocol/src/error.rs)与[链接展示规则](../../../crates/harness-protocol/src/engines/acp/external_auth.rs)时不扩大原始链接访问范围。纯展示标题和截断文案若依赖客户端契约变更，单列后续处理。

**验收**　覆盖空白与换行、非 ASCII 文本、JSON 转义、帧上限前后、未知通知与未知反向请求、超过 `2^53` 的整数和原生决策逐字节回写。保留已声明的全部选项，不因解析展示标签失败而丢项或推断允许。

## 5. 运行库执行契约

### 5.1 配置报告校验（P0）

[会话适配器](../../../crates/harness-runtime/src/harness_adapter/factory/session.rs)目前直接返回驱动的配置更新结果。[节点桥接](../../../crates/node/src/harness_adapter/bridge.rs)继续传递已生效补丁。应在交付给调用方前校验报告，覆盖独立驱动、内置适配器与兼容路径，避免只在节点入口检查。

- 创建阶段沿用 [初始化消费契约](harness-api.md#初始化配置由驱动报告p0)，只表达全量生效或全量延迟。空补丁成功不清除控制面暂存项，非空消费结果不明时不得猜测或补发。
- 运行期更新和建连后补发均以**本次实际发送的补丁**为准。部分失败时逐项核对模型、权限模式及每个会话选项的键和值。合法子集原样上报，新增键或改值按契约异常处理，不采信非法报告，不以观测值补齐，不自动重试。
- 控制面保留配置意图和状态写入权。初始配置仅驻留句柄、后续同维度修改由原生持久化时，旧保留值可能残留。该问题在控制面后续调整，单独验证恢复后不会重放旧值。

### 5.2 能力与实例入口（P1）

[有效能力计算](../../../crates/harness-runtime/src/harness_adapter/factory/effective.rs)和[绑定观测](../../../crates/harness-runtime/src/harness_adapter/factory/binding.rs)继续区分旧工厂、静态声明和协商结果。检查推理强度、结构化输入、附件及配置路径，使查询结果与实际执行一致。

| 结果 | 处理与验证 |
|---|---|
| 入口缺失或有明确证据表明单项能力不支持 | 只收窄对应能力和绑定，后续查询同步反映，重复请求不再唤醒。重绑或换代后旧请求不能写入新绑定 |
| 参数错误、暂时失败或组合请求无法归因 | 保留错误，不把所有相关能力一起禁用。若现有错误类型无法区分，保留不确定性并记录契约缺口 |
| 未声明新接口、声明空集、动态观测未知 | 分别沿用旧判断、拒绝未声明项、按已有操作语义协商。恢复未知时保留既有尝试路径，不引入后台探测 |

核对 [内部后端接口](../../../crates/harness-runtime/src/harness_adapter/spi.rs)和[实例工厂](../../../crates/harness-runtime/src/harness_adapter/factory.rs)中的 `independent_driver()`。先检查外部消费者，再选择收窄、弃用或提供受检替代入口。不得以仓库内无调用为由直接破坏公共接口。

## 6. 验证与回退

实施前按 [OpenSpec 配置](../../../openspec/config.yaml)核对变更流程。以下命令在仓库根目录执行，受管测试程序与测试使用同一构建目录。迁移静态检查时同步覆盖新路径，不放宽原来的禁止项。

```sh
cargo test --locked -p auriga-platform -p auriga-harness-protocol -p auriga-harness-runtime -p auriga-harness-api
cargo run --locked -p auriga-harness-api --example independent
cargo run --locked -p auriga-harness-runtime --example registered
cargo test --locked -p auriga-node --test workspace_dependency_rules --test harness_governance_rules
cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2
cargo test --locked -p auriga-control-plane --lib
```

按[跨驱动一致性指南](../../../testing/guides/driver-conformance.md)核对用例实际执行及进程实收报文。另用工作区外消费者分别编译最小驱动、独立协议客户端和注册表调用。Windows、macOS、Linux 各自记录系统、提交、执行命令、退出码和脱敏证据。

| 回归场景 | 必须保持的结果 |
|---|---|
| 冷启动、只读历史、并发刷新、失败冷却 | 浏览零唤醒，ACP 探针只握手并回收，同世代合并并发且空结果不冲掉有效候选，实际会话不借用其他连接的能力 |
| 创建、两轮发送、修改单项、释放与恢复 | 只发送用户显式增量，保留正文与结构化输入，恢复认原生，禁止回灌展示历史。仅在明确不支持恢复且确认可加载时改用加载 |
| 共享守护并发、长静默、定向取消、换代 | 静默仅内存提示，审批挂起暂停计时，取消超时只隔离目标路由。无关设置不换代，旧代在途回合排空，新代不接收旧响应 |
| 真实 ACP 与 Codex | 按[实机指南](../../../testing/guides/harness-verification.md)独立验证，衔接 [HAPI-011 遗留验证](harness-api.md#6-后续验证)。记录错误终态及脱敏计数，模拟通过不能代替实机或独立验收 |

**回退**　每批将接口、消费者及回归测试一起交付。发生兼容性退化时按依赖逆序撤回对应批次。路由判定与消费必须成对回退，严禁同时启用两套登记。保留已验证的脱敏和安全拒绝措施，涉及越权或泄漏风险时停止发布。回退不得切换驱动轨道、重发未知结果的请求、重建原生会话或清理用户数据。
