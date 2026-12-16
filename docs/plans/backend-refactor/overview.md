# 后端模块重构计划

以 `ad013b39` 的 [12 个 Rust 包](../../architecture/backend/overview.md#41-模块职责与依赖方向)为起点。先解决不同驱动共用一套接口时的路由、配置和能力差异，再用插件接入和两种运行形态验证边界。保留包划分，按可独立验证、可单独回退的调用路径安排改动。已有接口能满足要求的模块只补验证。

2026-12-16 阶段交接见[整合候选基线](integration-baseline.md)和[遗留问题与环境验证](remaining-issues.md)。下文保留原实施顺序与验收要求。各批实际结果及独立结论由对应活动变更记录。

## 实施路线

每批按[模块清单](#逐模块重构清单)选定调用路径，核对适用的[活动变更](../../../openspec/changes/)。没有对应变更时，按 [OpenSpec 流程](../../../openspec/config.yaml)准备本批变更，明确范围、接口兼容性、用例和回退方案，通过编码前门禁再实施。若要修改产品行为、授权或数据归属，先明确差异并取得确认。

| 阶段 | 进入条件 | 主要交付 | 退出条件 |
|---|---|---|---|
| 0　固定基线 | 选定本批调用路径，按需查[关联归档](#关联归档与验证范围) | 记录受测提交、构建特性、依赖图、可重复输入与脱敏结果。区分已知失败和缺失环境 | 同一组样本能对比改动前后的请求次数、参数、事件和资源归属。已有问题有复现步骤或明确的证据缺口 |
| 1　驱动交互 | 阶段 0 的驱动样本可复用 | 分三批完成[脱敏、路由、配置回执](#首批交付)，对应联合方案第 1 至 3 步 | 无敏感标记泄露。混合委派不串会话。合法部分成功及时同步，异常回执不写入配置，恢复不重放过期值 |
| 2　驱动适配 | 连接内归属和配置处理有稳定的对照用例 | 按[联合方案](harness-protocol-runtime.md#2-实施顺序)第 4 至 6 步迁移编解码，统一能力查询和调用入口 | 每类消息只有一条生产解析路径。新旧消费者均可编译，原生报文、审批回传、请求次数和两种进程模型符合约定 |
| 3　插件接入验证 | 独立驱动和只读订阅均能单独运行，节点授权与回执可用 | 用同一提供者在同一节点完成[双重注册与撤权](#插件接入验证) | 交换注册顺序结果一致。停用或故障只影响目标能力。后台任务在桌面退出后继续，测试入口不进入生产接口 |
| 4　部署与交付 | Node 可独立构建，Client 可独立连接，桌面能附着本机节点 | 产出独立节点和[Windows 桌面安装包](#构建与打包)，执行[运行形态验收](#运行形态验收) | 用实际发行产物验证无头启动、全新安装、重连、升级及卸载。保留版本、安装路径核验结果和任务连续性证据 |

**并行关系**　阶段 1、2 是驱动改造主线。阶段 0 后，平台与工作空间的进程回收、双库故障恢复、客户端断线续接、阶段 3 的订阅用例和阶段 4 的打包准备可并行。驱动入口切换后，用新入口复跑阶段 3 的联调。最终安装验证使用包含本次改动的候选产物，无须等待 Vue 切换或九类插件全部上线。

**变更边界**　按调用路径交付，接口、直接消费者和对应回归用例一起切换。仅复核的模块先跑现有用例，出现可复现差异时定位到责任方修正。涉及同一节点适配器的改动依次合入，分别保留可回退的提交。

## 逐模块重构清单

表中的阶段表示主要投入时点。沿链接进入实现和回归入口。驱动内部的代码迁移与接口清退见[联合方案](harness-protocol-runtime.md#模块内部调整)。

| 模块 | 阶段 | 内部调整与保留边界 | 验收入口与结果 |
|---|---|---|---|
| `harness-api` | 0、2 | 保留 [capability](../../../crates/harness-api/src/capability.rs) 的声明与观测分离、`history` 的可选操作、`session` 的配置和交互契约。驱动差异先用现有声明与选项表达 | 用[独立驱动](../../../crates/harness-api/examples/independent.rs)验证新旧消费者。基础对话无需实现分叉，未提供声明与显式空声明有不同结果，明确拒绝时零唤醒 |
| `harness-protocol` | 1、2 | 在 [Codex 分流器](../../../crates/harness-protocol/src/engines/codex_app_server/mux.rs)判定子线程归属。由各协议编码器处理内容块、帧长度、更新、审批和未知通知 | [多路复用测试](../../../crates/harness-protocol/tests/codex_app_server_mux.rs)与 [ACP 集成测试](../../../crates/harness-protocol/tests/acp_driver_integration.rs)覆盖首帧、冲突路由、原文和大整数 |
| `harness-runtime` | 1、2 | `factory` 校验配置回执和能力，`drivers` 消费协议判定。保留 `registry` 选路、`topology` 资源归属及 `kernel` 通用逻辑 | [绑定测试](../../../crates/harness-runtime/src/harness_adapter/factory/tests/revision.rs)与[驱动一致性检查](../../../testing/guides/driver-conformance.md)验证查询和执行一致、换代隔离及定向取消 |
| `node` | 1、3、4 | `runtime` 装配资源，`harness_adapter` 转换回执，[会话执行体](../../../crates/node/src/domain/session_hub.rs)按字段管理显式配置，`extensions` 接入授权和投递。保留统一准入与根会话串行裁决 | [配置切换](../../../crates/node/tests/driver_model_permission_switch.rs)核对快照和广播，[嵌入生命周期](../../../crates/node/tests/embedded_lifecycle.rs)核对目录独占、失败回收和停机 |
| `platform` | 0 起并行 | 复核 [spawner](../../../crates/platform/src/process/spawner.rs) 的进程级监督与实例票据、`fs` 的目录证明和清理。调用方误用先在调用方修正 | [监督测试](../../../crates/platform/tests/supervision.rs)与[受控目录测试](../../../crates/platform/tests/controlled.rs)覆盖接管前取消、实例关闭互不影响和目录替换 |
| `workspace` | 0 起并行 | [文件查询](../../../crates/workspace/src/files.rs)和[工作树](../../../crates/workspace/src/worktree.rs)复用 [GitHost](../../../crates/workspace/src/git.rs)。复核同仓库排队、进程登记和清理前归属 | [工作树隔离](../../../crates/node/tests/git_worktree_isolation.rs)与[文件访问](../../../crates/node/tests/workspace_fs_sandbox.rs)区分查询失败和空集，验证后代回收、文件占用、不误删和不重放写命令 |
| `control-store` | 0、3 | 复核 `receipt`、`receipt_keys` 和旧回执迁移。[扩展授权](../../../crates/control-store/src/extensions.rs)与回执同事务写入，`recovery` 保持身份隔离。沿用[控制库规格](../../../openspec/specs/control-store/spec.md) | [控制库测试](../../../crates/control-store/src/tests.rs)与授权事务测试覆盖同键异参、失败回滚、旧库恢复、撤权后重放和跨节点隔离 |
| `transcript-store` | 0 起并行 | 对照[展示快照规格](../../../openspec/specs/session-transcript/spec.md)复核 `store` 的缺口、分段与续读，`blob` 管引用。[Node 适配器](../../../crates/node/src/snapshot_adapter.rs)区分接收、提交和排空 | [展示历史验证](../../../testing/guides/transcript-store.md)覆盖主子分页、旧页迟到、缺口继承与共享附件。浏览历史不唤醒驱动 |
| `extension` | 3 | [api](../../../crates/extension/src/api.rs) 保持独立，`runtime` 管注册与按接收者投递。[Node 适配器](../../../crates/node/src/extensions.rs)连接授权与持久化。仅增加联调所需的测试装配 | [投递测试](../../../crates/extension/tests/dispatch.rs)与[只读订阅](../../../crates/node/tests/read_only_extensions.rs)验证慢接收者、重启重投、持久确认、撤权及迟到确认 |
| `protocol` | 0、4 | 在 `commands`、`responses` 固定命令与回执样本。对照 [JSON Schema](../../../crates/protocol/src/json_schema.rs) 和 [TypeScript](../../../crates/protocol/src/ts_bindings.rs) 导出，保留公开契约 | [协议测试](../../../crates/protocol/src/tests.rs)拒绝非法帧。纯内部调整不改变既有线上样本，新增线上语义单列兼容方案 |
| `client` | 0、4 | [client](../../../crates/client/src/client.rs) 管请求与订阅，`local` 管本机传输，`remote/access` 和 `remote/pump` 管远程访问和收发。保留桌面已有的 TypeScript 请求管理 | [独立消费者](../../../testing/ci/client-consumers.mjs)验证特性组合。[多节点测试](../../../clients/apps/desktop/src-tauri/tests/m4_desktop_multinode_and_remote_mode.rs)验证握手一次、Watch 全量恢复、时间线按已应用位置续接、未确认命令不重发 |
| `desktop` | 4 | [原生壳](../../../clients/apps/desktop/src-tauri/)负责附着和窗口。发行构建组合两个可执行程序，普通桌面不链接 Node，`in-process` 仅显式启用 | [桌面壳测试](../../../clients/apps/desktop/src-tauri/tests/m3_desktop_shell.rs)验证冷启动和热附着。另用安装后的程序核对身份与版本，重开桌面不打断任务 |

## 首批交付

建议先做调试输出脱敏，避免后续协议对照时将敏感数据写入诊断记录。以下三项分别交付，先用合成输入补充回归测试。

1. **启动配置与协议调试输出**　检查 [ACP 参数与更新](../../../crates/harness-protocol/src/engines/acp/protocol.rs)、[启动参数及注册表](../../../crates/harness-runtime/src/harness_adapter/mod.rs)的嵌套调试输出。用合成标记覆盖路径、正文、参数和环境值。只保留必要分类和计数，对照测试驱动收到的字节，确认输入和启动参数不变。
2. **共享连接上的委派与审批**　在同一个 Codex 连接上建 A、B 两棵树，A 的通知同时包含新子线程和已属于 B 的子线程。沿[协议登记和运行库消费](harness-protocol-runtime.md#41-codex-原生线程归属p0)验证委派、紧随的审批与注销后迟到消息。共同交付分流器、事件适配和回归测试，回退也保持成对。
3. **配置部分成功与恢复**　按[配置报告校验](harness-protocol-runtime.md#51-配置报告校验p0)覆盖新旧独立工厂和内置驱动。对照本次实发补丁，分别注入合法子集、额外字段和同键异值。经[节点桥接](../../../crates/node/src/harness_adapter/bridge.rs)检查非法结果不会变成已生效配置。另测初始值只驻留旧句柄、用户随后修改同一维度并由原生保存、卸载再恢复的顺序。若仍重放初始值，单独调整 Node 的配置保留逻辑。

三项共用[驱动一致性检查](../../../testing/guides/driver-conformance.md)和[缓存影响判据](../../architecture/backend/harness.md#插件的缓存影响判定)。比较相同用户操作的启动次数、握手次数、实际输入和配置增量，不为补充观测额外建会话或触发恢复。

## 插件接入验证

按[九类插件的职责分工](../../architecture/backend/overview.md#九类插件的职责分工)核对四种接入方式。阶段 3 以同一节点的双重注册为交付项。其余场景复用现有授权接口或测试替身，记录尚缺的能力，交给对应产品变更。

1. **装配**　[独立驱动示例](../../../crates/harness-runtime/examples/registered.rs)与[只读订阅测试](../../../crates/node/tests/read_only_extensions.rs)各自运行只能验证一侧。在同一个测试节点中，经[工厂注册入口](../../../crates/node/src/harness_adapter/mod.rs)和[订阅装配入口](../../../crates/node/src/extensions.rs)接入同一提供者的两种身份。测试注入限 `test-support`，生产构建保留原有注册范围。
2. **运行**　复用 [ROEXT-002](../../../testing/suites/read-only-extensions/tests.md#roext-002-同一提供者的两种身份)，交换注册顺序。先无授权运行一轮，后由本机所有者只授权一种状态。在活跃回合中分别触发接收超时、撤权、停用订阅和桌面退出。再停用驱动，改用另一个驱动产生已授权事件。
3. **核对**　分别记录原生回合终态、驱动实例和接收计数。未授权时零投递，撤权后旧积压不复活，停用订阅不中断回合，停用驱动不改变扩展授权。独立重启后已持久确认的投递不再发送。

| 接入方式 | 覆盖的插件 | 最小验证场景 |
|---|---|---|
| 驱动接口 | Harness 驱动 | 仅依赖 `harness-api` 实现驱动，分别声明支持末尾分叉与不支持分叉。交换驱动名后，结果仍只取决于能力及实际入口 |
| 宿主管理的业务扩展 | 业务事件订阅、消息通知、会话导出、工作空间集成、宿主管理的自动化工作流 | 可信接收者只接收已授权状态，模拟超时、重启和撤权。用测试替身分别核对历史快照、目录范围和任务授权，验证订阅权不授予正文读取、文件写入或任务执行权 |
| 独立客户端 | 双向消息渠道、独立服务运行的自动化工作流 | 提交既有授权命令并模拟断线，核对同一请求不重复执行。客户端重新连接必须重新授权，提醒身份不能提交命令或批准请求 |
| 工作台输入 | 输入辅助与快捷命令、上下文与资源提供者 | 用 `/` 选择命令、`@` 选择角色作为交互样例。检查预览、取消、显式提交及原生输入保真。交互实现随工作台专项安排 |

按 [ADR-0045](../../architecture/decisions.md#adr-0045-插件接入与模块职责)，动态加载第三方代码、通知外发、扩展读取会话正文或新增写权限分别立项，不随重构开放。

## 三个模块的整合顺序

按 [Desktop、Client、Node 分工](../../architecture/overview.md#三个模块的职责)从无界面场景向桌面场景验证。依赖检查按[模块准入表](../../architecture/dependencies.md#节点整合后的模块准入)区分生产构建、测试与可选特性。

1. **Node 单独运行**　核对[内部隔离](../../architecture/security.md#节点合包后的隔离目标)、[分层门禁](../../../crates/node/tests/node_layer_rules.rs)与[存储边界](#存储边界验收)。本机、远程和进程内控制通道均应拒绝绕过握手，撤权切断对应连接。关闭网关只释放远程资源，本机会话继续。
2. **Client 访问 Node**　先运行[客户端解耦验收](#客户端解耦验收)，再用独立客户端连接无头节点，核对权限、附件及重连恢复。受限提醒中继只能收到加密提醒，不能读取正文或提交审批。
3. **Desktop 组合交付**　利用前两步产物完成[运行形态验收](#运行形态验收)。桌面壳路径与双内核检查见[桌面工程迁移](../frontend-refactor/overview.md#desktop-工程迁移)。

### 构建与打包

Windows 安装包独立交付。[Tauri 配置](../../../clients/apps/desktop/src-tauri/tauri.conf.json)关闭内置组包。第 8 批已建立[独立的当前用户 MSI 构建和回读入口](../../../testing/guides/windows-node-desktop.md)，记录工具版本、命令、输入程序与输出校验值。实装及维护仍须按[运行形态验收](#运行形态验收)和[第 8 批用例](../../../openspec/changes/package-windows-node-desktop/tests.md)核实。

| 产物 | 构建与组装 | 切换条件 |
|---|---|---|
| 独立节点 | 在不构建前端的环境中执行 `cargo build --locked --release -p auriga-node --bin auri`。保留该目标平台的节点产物 | 核对无桌面图形依赖。在无桌面环境下完成启动、状态查询、授权接入与有序停机 |
| Windows 桌面程序 | 从同一受测提交构建工作台资源与普通 `auri-desktop.exe`。保留原生壳身份、窗口权限和资源路径 | 核对没有启用 `in-process`。开发目录联编与[桌面回归](../frontend-refactor/overview.md#desktop-工程迁移)通过 |
| Windows 安装包 | 用一个安装包将桌面程序与该次独立构建的 `auri.exe` 放入同一目录。核对[桌面查找节点](../../../clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs)和[节点查找桌面](../../../crates/node/src/runtime.rs)的名称与路径 | 在隔离机器上从安装包安装，核对实际启动程序的路径、版本及身份。产品版本分别记录，协议兼容性由握手裁决 |

### 运行形态验收

按[交付与运行形态](../../architecture/backend/platform.md#交付与运行形态)分别验证独立节点和安装后的桌面程序。

1. **无头节点**　只部署节点，验证远程访问默认关闭。本机 CLI 仍能管理节点，显式开启远程访问后由已配对的独立客户端接入，关闭远程访问不影响本地任务。
2. **Windows 全新安装**　在未预装 `auri` 的机器上只运行一次桌面安装包。核对两个可执行文件的名称与目录，启动工作台并验证本机节点自动拉起、身份核验和 `LocalOwner` 握手。使用安装后的程序完成验证，避免开发目录或 `PATH` 中的程序掩盖漏打包。
3. **已有节点和桌面重启**　在同一数据目录已有活跃任务时启动、退出并重开工作台。核对节点进程、会话代际和受管子进程保持不变，任务进度可继续观测。另测锁被占用且通道不可达、桌面身份不符、协议主版本不兼容，确认不会重复拉起节点或绕过核验。
4. **桌面升级**　覆盖旧节点仍在运行且有活跃任务的情况。检查安装包能识别正在使用的程序，升级桌面时不强停节点。需要替换节点程序时，单独验证有序停机、更新后重新附着及节点身份保持。更新未完成时保留可用的原程序组合，避免混用不兼容的程序。
5. **卸载与重装**　使用隔离目录和合成数据验证程序文件与用户数据分开处理。卸载不得静默终止活跃任务或删除会话、密钥、配置和用户工作区。核对重装后可识别原数据。升级中断、卸载遇到活跃节点时的具体交互在打包变更中确定。

### 客户端解耦验收

1. **入口与路径**　用同一隔离目录验证桌面和 CLI 能发现正确端点，数据库、锁和大载荷布局由 [Node](../../../crates/node/src/host_paths.rs) 管理。复核应用入口的日志脱敏、密钥策略来源和 Linux 降级条件。
2. **附件传输**　对照[节点读取实现](../../../crates/node/src/blob_read.rs)和[桌面只读实现](../../../clients/apps/desktop/src-tauri/src/blob_read.rs)验证授权、上传、分段读取、限额、超时、断开清理与展示降级。
3. **依赖图**　检查 Cargo 普通依赖的传递闭包，Node 与 Client 互不可达，Client 不含两个存储包。覆盖同包的 `auri` 管理入口，不能仅将引用从库源码移到二进制源码。单独核对测试依赖和特性合并。
4. **最小构建**　用[工作区外消费者](../../../testing/ci/client-consumers.mjs)关闭默认特性，分别编译纯本机、纯远程和两者组合。检查纯远程不带宿主数据库布局与本机附着，纯本机不引入客户端 TLS 和 WebSocket 栈。验证桌面远程连接、附件及重连。无头节点独立构建，区分网关所需的服务端 TLS 与客户端依赖。

### 存储边界验收

- **依赖**　按[双库存储边界](../../architecture/backend/overview.md#双库存储边界)检查两个存储包互不依赖且均不依赖 Node。验证 `control-store` 仅直接依赖工作区中的 `protocol`，Node 生产代码不直接依赖 `rusqlite`，业务层经端口读写。
- **数据与事务**　对照[控制库用例](../../../testing/suites/control-store/tests.md)和[展示历史用例](../../../testing/suites/session-transcript/tests.md)核对 Node 适配器与两库记录。审批、签名、回执与展示分页语义保持显式。在隔离测试目录分别验证旧库可读、独立迁移、写线程排空和事务回滚。核对控制库独占打开、备份恢复不包含展示库与大载荷。对照适配前后的记录、错误类别和重试语义。
- **部分失败**　模拟控制操作已生效、展示写入失败，验证展示缺口可见、原命令未重复执行。验证展示队列拥塞不阻塞会话定序。发现记录失真时回退适配改动，保留原存储包和数据格式。

## 接口隔离与配置验收

| 核对对象 | 核对方式与通过条件 |
|---|---|
| 公共协议与原生协议 | 用最小消费者验证 `protocol` 可独立编解码和拒绝非法帧，检查依赖闭包未引入网络传输、异步运行时、数据库或日志实现。单独验证 `harness-protocol` 的建连和请求关联 |
| 节点 SDK | 核对[公开接口](../../../crates/node/src/lib.rs)，测试和内部装配使用专用入口。外部示例完成建节点、启动、连接、授权访问和关闭。通过公开签名审查与反向编译用例验证不能从 SDK 取得控制面、存储或信任闸门。验证进程内通道拒绝缺少握手或越权的业务请求。同一目录保持独占，实例隔离测试不扩展同进程多节点的支持承诺 |
| 扩展开发接口 | 用工作区外项目仅消费 `extension::api`，独立编译并检查实际特性与依赖树。无需启动管理器，不编译扩展运行管理和任务调度依赖。分别核对默认特性和显式启用 `runtime` 时的依赖 |
| 双重注册 | 同一提供者分别注册驱动与业务扩展。验证驱动注册不授予事件访问权，扩展授权不授予原生进程控制权。停用扩展、撤权或注入投递故障后，驱动仍能完成活跃回合 |

以[配置与实例](../../architecture/backend/overview.md#配置与实例)为依据，分别检查配置文件、运行库生效配置和活跃实例快照。

- 写入或原子替换失败时，原文件仍可读，失败的更新不得被报告为已保存或已生效。
- 文件提交成功后注入新实例启动失败，分别核对保存、应用和启动结果，重启后检查实际读回的配置。回退或保留策略由对应规格明确。
- 切换配置时保留活跃旧会话，验证仅规定字段触发换代，旧实例按原快照完成回合，新实例按生效配置启动。
- 并发提交两个更新，延迟较早请求的完成通知，验证旧结果不能覆盖较新的已提交状态。
- 分别模拟文件缺失、不可读和内容损坏，核对诊断和恢复分支。不得将读取失败误作首次初始化并覆盖原文件。具体恢复行为在实施前核对规格。

按[只读扩展规格](../../../openspec/specs/read-only-extensions/spec.md)验证仅向事件发生时在线、已订阅且已授权的接收者广播。没有符合条件的接收者时不补发。已持久化的有效投递按接收者独立重试至确认。分别测试接口版本不兼容、积压、撤权、恢复与重启。

## 跨资源故障验证

在隔离数据目录注入故障，检查中途退出后重启与重复请求的结果。

- 会话已登记而历史写入失败，或运行中展示落盘失败。区分尚无消息与已发生写入缺口，核对控制操作仍可执行。另测跨根会话读取附件、临时引用、预算超限和异常重启清扫，清理只处理受管副本。
- 历史已删除而控制记录删除失败。检查部分完成状态可识别，重试不误删其他会话的附件。
- 工作树已创建而会话创建失败，或原生会话已创建而绑定持久化失败。检查补偿仅处理本次创建的受管资源，不重复创建或接管其他实例。
- 在原生建会话成功但绑定未提交、输入已受理但幂等结果未提交时分别终止宿主。重启后用同一请求标识及参数重试，检查原生调用次数，缺少结果记录不能单独触发重发。
- 注入审批答复已交付但审计收尾失败、驱动收到请求后断线、原生删除成功但本地清理中断。分别检查不会重复裁决、不会把未知误判为未执行、只续做尚未完成且安全的清理。预登记、核对手段与未知结果如何呈现由各自规格确定。

## 关联归档与验证范围

下表用于按调用路径查找[历史变更](../../../openspec/changes/archive/)。需要复用用例或核实覆盖范围时，查对应归档的 `plan.md`，定位原任务时再查 `tasks.md`。例如，调试输出脱敏可直接从[第 1 步的定向检查](harness-protocol-runtime.md#执行入口)入手，无需先核查桌面迁移或补跑存储专项。

归档结论只适用于原受测提交、平台和实际执行的用例。保留部分覆盖（`partial`）和未运行（`not-run`）的记录。本批复验受影响的用例，无关缺口留在对应专项跟踪。

| 范围 | 关联变更 | 复核重点 |
|---|---|---|
| 应用与访问 | `relocate-desktop-shell`、`decouple-client-node`、`consolidate-client-runtime`、`extract-client-node-access`、`isolate-entry-logging-key-policy` | 原生壳构建、独立客户端、单次握手、附件、重连、日志及密钥策略。浏览器测试和原生窗口分开取证 |
| 节点边界 | `isolate-node-layers`、`merge-control-plane-into-node`、`merge-remote-gateway-into-node` | 生产和测试导出、授权唯一签发、远程传输依赖、网关启停与会话定序 |
| 存储与工作空间 | `simplify-node-storage-adapters`、`harden-workspace-git` | 对照 NSA-001 至 NSA-007 及工作空间 PV1 至 PV5 补 Linux、macOS 验证。跟踪 Windows 并行回收，区分自然失败和故障注入 |
| 跨模块整合 | `integrate-main-backend` | 按 IMB-001 至 IMB-028 逐项核对证据与审查结论，单列未覆盖的操作系统、真实驱动、性能和供应链检查 |

### 专项验证

- **独立驱动**　按[驱动契约归档](../../../openspec/changes/archive/2026-12-13-refine-harness-api/plan.md)保留 `verify-harness-api-live` 待办。先定位两次 Codex 错误终态，再按 [HAPI-011](../../../testing/suites/acp-driver/tests.md#hapi-011-真实原生与-acp-链路)和[实机指南](../../../testing/guides/harness-verification.md)验证真实 ACP 与 Codex 的两轮发送、定向取消、卸载、恢复及零覆写。分平台核对跨节点同名驱动、权限组合和共享守护回收，单独记录敏感字段外发检查与供应链复核。
- **平台与控制库**　对照[平台验收记录](../../../openspec/changes/archive/2026-12-14-harden-platform-capabilities/plan.md)补充不同属主的目录访问和三平台回收证据。按[回执验收记录](../../../openspec/changes/archive/2026-12-13-control-store-receipts/plan.md)复核各类回执实际落库、等待取消、故障注入和带扩展记录的旧库恢复。
- **展示历史**　[实机变更](../../../openspec/changes/verify-transcript-real-environment/design.md)保持冻结。TRNS-038 需要经授权的脱敏实际负载，TSREF-006 需要真实回合授权。模拟结果不能替代实机数据。

## 合入与回退

每批在对应变更的验收记录中列明目标模块、排除项、受影响的调用入口、对照用例及结果、旧路径去向和回退单元。标明哪些只完成了模拟验证、哪些已用真实环境确认。跨模块问题追到首次产生错误结果的模块，避免在多个消费者分别修补。

- 从[仓库检查入口](../../../README.md)按改动范围选择 `npm run check:spec`、`npm run check:rust`、`npm run check:web` 和构建检查。核对[工作区依赖](../../../crates/node/tests/workspace_dependency_rules.rs)、[节点分层](../../../crates/node/tests/node_layer_rules.rs)及[驱动护栏](../../../crates/node/tests/harness_governance_rules.rs)。跨系统行为在 Windows、macOS、Linux 分开记录。
- 审查公开签名、重导出、默认特性和最小特性的依赖闭包。用工作区外消费者编译受影响的接口，避免工作区特性合并掩盖缺失依赖。对照变更前后的真实运行行为，分别记录独立编译、模拟测试、真实驱动与独立验收证据。
- 每个 PR 都应能独立构建和验证。在实际切换调用方时同步修改依赖门禁、测试路径和架构现状，核对旧实现无剩余调用后再清退。临时适配器标明移除条件，不保留两套写入、授权或调度路径。
- 若出现协议漂移、授权扩大、跨会话干扰或数据不一致，暂停依赖该步骤的迁移，定位首个偏离基线的改动。代码回退按依赖逆序提交回退 PR，复跑同一场景。纯迁移不改变数据库版本、配置格式或原生会话标识。
- 若确需持久格式变化，单列变更并先验证兼容与恢复路径。禁止以降级数据库、清空用户数据或重发结果未知的原生请求作为回退手段。
