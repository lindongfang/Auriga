# Tests

## 共用执行条件与真实边界

锁定同一干净集成提交。每例使用独立临时数据根、随机端口、合成标记、受管进程和测试仓库，结束、取消或失败时回收本例资源。L5 用故障注入与受控时钟验证组件，L6 使用真实入口、进程或集成构建，外部替身与实机分记。按平台核实非零断言及实际计数，缺环境记 not-run，脱敏日志仅存 `testing/runs/integrate-main-backend/`。主线历史记录不可代签。

| 判据 | 主验用例 |
| --- | --- |
| SC1 | IMB-001 至 IMB-003 |
| SC2 | IMB-004 至 IMB-012、IMB-027、IMB-028 及 IMB-002 的 CI 矩阵 |
| SC3 | IMB-014 至 IMB-026 |
| SC4 | IMB-001、IMB-002、IMB-013、IMB-014、IMB-018 至 IMB-020、IMB-028 |

#583 的四份增量随 harden-workspace-git 保留，由 IMB-027、IMB-028 补充集成验证。其原用例与源提交逐项对照，单列排除的 Vue 路径。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截 | IMB-012 |
| specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 正常终态、取消与连续回合的副本隔离 | IMB-012 |
| specs/acp-driver/spec.md | Codex 原生附件安全透传（image Data URL 与受控临时 localImage） | 会话退出、有界回收与宿主持锁启动清扫 | IMB-012 |
| specs/client-protocol/spec.md | 持久命令的唯一精简回执 | 迟到的成功确认与结果不可用 | IMB-014 |
| specs/client-protocol/spec.md | 桌面请求标识的生成与复用 | 重启后重复操作 | IMB-014 |
| specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 双方向分片与并发修改 | IMB-018 |
| specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 位置失效与详情限制 | IMB-019 |
| specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 下行增量超出整帧预算后的单订阅恢复 | IMB-020 |
| specs/client-protocol/spec.md | `HarnessCapabilities` 能力协商契约与运行视图扩展 | 能力清单向后兼容往返与旧版样本解码 | IMB-013 |
| specs/client-protocol/spec.md | 会话重命名与运行配置动态切换强类型指令契约 | `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权 | IMB-013、IMB-016 |
| specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 静默期间改名及重放 | IMB-016 |
| specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 异参冲突与结果不可用 | IMB-015 |
| specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 扩展变更原子提交与恢复 | IMB-017 |
| specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 开发库迁移与节点身份隔离 | IMB-017 |
| specs/control-store/spec.md | 持久命令回执的隔离与生命周期 | 硬删除后的有限重放 | IMB-017 |
| specs/control-store/spec.md | 回执与原命令的语义一致性 | 合法结构中存在错配 | IMB-015 |
| specs/host-daemon/spec.md | 实例启动范围关闭与收束 | 停机与提交及迟到结果竞争 | IMB-006 |
| specs/host-daemon/spec.md | 实例启动范围关闭与收束 | 运行中及停机期间的实例回收恢复 | IMB-006 |
| specs/host-daemon/spec.md | 实例启动范围关闭与收束 | 共享启动池的独立宿主 | IMB-006 |
| specs/host-platform/spec.md | 有界启动监督和明确接管 | 部分初始化和创建异常 | IMB-004 |
| specs/host-platform/spec.md | 有界启动监督和明确接管 | 启动饱和与竞争唤醒 | IMB-004 |
| specs/host-platform/spec.md | 有界启动监督和明确接管 | 投递与接管竞争 | IMB-005 |
| specs/host-platform/spec.md | 有界启动监督和明确接管 | 交接预算与回收故障 | IMB-005 |
| specs/host-platform/spec.md | 进程组回收证据与责任 | 组长退出和终止失败 | IMB-005 |
| specs/host-platform/spec.md | 受控资源创建与交付 | 路径与独占冲突 | IMB-007 |
| specs/host-platform/spec.md | 受控资源创建与交付 | 中立目录与附件复核 | IMB-007 |
| specs/host-platform/spec.md | 受控资源创建与交付 | 私有权限与失败回滚 | IMB-007 |
| specs/host-platform/spec.md | 授权清理与迟到副作用 | 递归范围和身份保护 | IMB-008 |
| specs/host-platform/spec.md | 授权清理与迟到副作用 | 占用和部分完成 | IMB-008 |
| specs/host-platform/spec.md | 授权清理与迟到副作用 | 同步调用超过等待期限 | IMB-008 |
| specs/host-platform/spec.md | 平台错误与敏感输出 | 结构化处置与嵌套诊断 | IMB-009 |
| specs/host-platform/spec.md | 平台错误与敏感输出 | 敏感包装与桌面传参 | IMB-009 |
| specs/session-execution/spec.md | 持久和瞬态命令共享请求键 | 跨窗口同键异参 | IMB-015 |
| specs/session-execution/spec.md | 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播 | `session_rename` 权限隔离、标题归一化脱敏、状态校验与零进程执行 | IMB-016 |
| specs/session-execution/spec.md | 会话重命名持久幂等执行、标题归一化脱敏与摘要实时广播 | `session_rename` 跨连接 `SessionsSummary` 实时广播与持久幂等跨重启重放 | IMB-016 |
| specs/session-execution/spec.md | 会话运行配置动态切换串行校验、权限拦截与摘要广播 | `session_config_update` 权限矩阵、能力与枚举校验、幂等重放及 `SessionsSummary` 实时广播 | IMB-010、IMB-011、IMB-016 |
| specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 分级拒收与异步失败 | IMB-021 |
| specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 排空和异常重启 | IMB-021 |
| specs/session-transcript/spec.md | 主子写入确认与回退连续性 | 回退合并缺口和执行隔离 | IMB-022 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 执行事实及公开块往返 | IMB-024 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 分段追加与独立读取预算 | IMB-025 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 共享对象与失效引用 | IMB-026 |
| specs/session-transcript/spec.md | 结构化历史和只读引用 | 旧数据与来源可信度 | IMB-023 |
| specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库与高版本库防降级保护 | IMB-023 |
| specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2 无损升级 v3 与高版本库防降级保护 | IMB-023 |
| specs/session-transcript/spec.md | 独立展示快照库初始化、永久保留与版本防降级 | 增量回收模式建库、v1/v2/v3 无损升级 v4 与高版本库防降级保护 | IMB-023 |
| specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 时间窗批量合并及 Append 与 Replace 语义保持 | IMB-024 |
| specs/session-transcript/spec.md | 有界时间窗批量合并落盘与零阻塞缺口降级 | 队列满与写入失败时零阻塞标记写入缺口 | IMB-021 |
| specs/session-transcript/spec.md | 会话级活跃脏表隔离与崩溃恢复水位读取 | 脏表精准隔离崩溃会话与损坏库保守降级 | IMB-021 |
| specs/session-transcript/spec.md | 单条目落盘硬上限与首尾窗口截断防爆 | 重型过程条目单批及跨批滑动截断与核心对话免截断 | IMB-025 |
| specs/session-transcript/spec.md | 下行重型文本 Zstd 透明外置与内联 Base64 媒体去重落盘 | 内联光栅图去重落盘、主动载荷拒绝提取与下行文本外置透明还原边界 | IMB-025 |
| specs/session-transcript/spec.md | L1 冷态过程条目无损折叠与幂等空间回收 | 冷态折叠仅压缩目标过程条目、豁免 L0 与图像、安全清理独占 `tz-*` 并保持幂等 | IMB-026 |
| specs/session-transcript/spec.md | `transcript.db` v5 架构无损迁移与回合锚点/Diff/Usage 持久化 | v5 建库、v1–v4 单事务无损迁移、高版本只读拒启与 Anchors/Diff/Usage 存取 | IMB-023 |
| specs/session-transcript/spec.md | 单向只读 `PlanChecklist` 快照原位持久化、抗膨胀预算与冷态压缩兼容 | `PlanChecklist` 写入、同锚点同批/跨批 `Replace` 原位合并、抗膨胀裁剪、冷态豁免与回退分页还原 | IMB-024 |

## Cases

### IMB-001 来源与交付边界

- 用例级别：L6
- 操作步骤：按 design 源表逐一比较 git show -M 与对应本地提交，按路径和代码块核对自动合并、重命名、排除项及锁文件。对照 0603e4e4、主工作树状态和 main 引用，核对索引、历史归档路径及 #583 活动目录。
- 预期结果：#577、581、582、578、584、583 依次可追溯且例外有理由。ADR-0041 至 0043 并存，无 #579 独有审批修复、测试、偏好决策或 Vue 切换。混合提交保留共享改动，Vue 时间线、请求号调用点、文件视图及专属测试、性能验收另列。无重复归档或覆盖其他工作树。

### IMB-002 构建与生产闭包

- 用例级别：L6
- 操作步骤：运行 node testing/ci/client-consumers.mjs、npm run check 和 npm run build:rust，单构建 Node、auri、默认及进程内 Desktop，比较 cargo tree -e normal 与全特性测试图。核对三平台工作流、重型任务触发条件和 Chromium、WebKit 下 SolidJS 连接及断线恢复。
- 预期结果：外部纯本机无客户端 TLS 和 WebSocket，纯远程无本机附着，组合可用。Client 与 Node 生产互不可达，默认壳无 Node，CLI 仍与 Node 同包。Client 无双库与宿主路径策略，Node 无直接 SQLite，控制库只依赖工作区 protocol，两库互不依赖。分层及 Harness 门禁保留，任务并行无漏跑，两个内核与原生壳分别有证据。

### IMB-003 统一入口与隔离

- 用例级别：L6
- 操作步骤：启动两个临时宿主，CLI 与桌面发现同端点。经本机、远程、显式进程内连接验证缺首帧、合法 Hello、未授权、撤权和全过期配对。并发主子审批、重复决定、远程池断开重连，核查日志、指纹、密钥接口及远端数据目录。
- 预期结果：每条连接只握手一次，授权只来自 TrustGate 和账本，拒绝非法首帧与撤权访问，过期窗口返回 404。每棵树单一 SessionActor 串行且审批只裁决一次，重连按已应用位置重订阅，节点、请求和订阅不串用。远端零会话落库，指纹稳定，日志无秘密。

### IMB-004 创建池饱和与唤醒

- 用例级别：L5
- 操作步骤：注入第三线程失败、单线程阻塞和投递异常。用屏障占满四个创建和六十排队，取消排队项和首位等待者，在检查与订阅之间释放许可，再接管超过 64 个轻量实例。
- 预期结果：初始化失败等待已建线程退出，无半开放服务。四条常驻线程不因回调或投递异常损失，阻塞时其他线程推进。第 65 个在途请求立即退还，只有未接收且有效者重投。取消项出队前占位且不启动，许可只还一次，无丢唤醒或已接管数量限制。

### IMB-005 交接和整组回收

- 用例级别：L5
- 操作步骤：逐阶段取消、丢投递结果、退出运行时及令接管与取消竞争，耗尽独立交接额度。让组长先退、握手失败、终止失败、身份丢失，比较等待、关闭及析构。Linux 另让调用线程先退。
- 预期结果：分阶段计数守恒，仅取得管道及组者接管，握手失败只影响该连接。独立有界回收不等启动许可，只有未产资源、接管或整组确认才还额度，故障和恢复均唤醒。保留失败责任与句柄，身份不明停止重试且拒绝 Owner 连接。线程退出不误杀。

### IMB-006 双实例停机与故障恢复

- 用例级别：L6
- 操作步骤：共享创建池的 A、B 分别运行受管进程及暂存操作。关闭 A 同时提交、接管、迟投递并令文件和进程回收失败，放弃等待后解除故障。分别在运行中与停机中复测，观察锁与排空时间线。
- 预期结果：第一步关闭 A 准入，唤醒并取消排队，已受理资源仍归 A。连接关已接管组，其余自动按实例限时退避分批恢复并记录两路结果，无身份不重试。第三步归零前保持锁且不排空存储，超时报未完成。B 可继续运行和新建，冷启动只清本实例确认孤儿。

### IMB-007 独占创建与权限

- 用例级别：L5
- 操作步骤：在临时根测试绝对、越界、链接、重解析、设备、管道、硬链接、同名、规范化失败和随机失败。交换父目录，污染或禁止枚举探针中立目录。在写入刷新及交付前检查身份和权限，模拟权限回滚失败。
- 预期结果：不覆盖旧件，允许复用须重验。临时根校验属主和粘滞位，随机独占且碰撞有界。污染与枚举失败分报，不清空或回退。驱动隔离、会话独占，交付前关闭写柄。Unix 目录 0700、文件 0600，Windows 仅启动普通用户有效读写、无多余继承及只读属性，远程不换身份。权限不足、查询失败、不支持及回滚结果分报，仅回收确认新件。

### IMB-008 清理授权与迟到结果

- 用例级别：L5
- 操作步骤：在夹具内请求清理空目标、根别名、非空目录、未知项、替换项和链接，注入占用、遍历失败、深宽超限和创建、写、改权、删除超时后成功。
- 预期结果：文件与空目录授权不升级，递归须有独占或历史身份依据，逐项复核，不跟随链接。共享截止、句柄、内存、工作量与样本上限，只重试身份未变的瞬态错误，失败恢复权限。删除、确认缺失、跳过、失败、未完成、截断和总量未知分别报告。超时停止调度，原执行者跟踪交付或回收，无重复操作。

### IMB-009 结构化错误和脱敏

- 用例级别：L5
- 操作步骤：依次触发范围关闭、取消、容量暂忙与持续耗尽、路径、权限、清理和未知副作用错误。用标记串检查普通及美化 Debug、Display、错误链、嵌套快照，编译负例访问敏感包装并检查桌面配对与轮询。
- 预期结果：无需解析文案可判阶段、类别、系统码、责任、完成与重试依据。容量不足不重启驱动。无命令、路径、凭据、环境或正文泄露，包装即使内部不可格式化也显示 [REDACTED]，禁止字段直取、自动解引用、隐式转换与明文序列化，仅必要传参处显式读取。

### IMB-010 探测与真实管道断言

- 用例级别：L5
- 操作步骤：经生产启动器连接记录实际 argv、环境差异和 stdio 帧的受控子进程，并发探测、显式改单维、常规建会话、两轮、恢复和取消。让返回的观测配置与默认值不同，断言实际发出的 JSON。
- 预期结果：Codex 仅 app-server --stdio，initialize 后 initialized，按需 model/list。ACP 仅声明入口与显式 customArgs，探针只 initialize。无额外调优或暗改环境，剥离本机线索。冷启动无风暴，同键单飞缓存，跨节点隔离。thread/start、session/new 仅必需 cwd 与显式项，turn/start 和 session/prompt 未改 model、effort、cwd、sandboxPolicy、approvalPolicy 均省略或 null。thread/resume 用 threadId，session/resume 或仅不支持时 session/load 用 sessionId、绑定 cwd 与必需字段，恢复及下一轮无观测值回传或隐式 set_model、set_mode。

### IMB-011 真机协议与缓存隔离

- 用例级别：L6
- 操作步骤：按 testing/guides/harness-verification.md 分轨用已授权真实 Codex 和标准 ACP，经 Client、Node、驱动至原生 CLI 执行 IMB-010 同组线缆断言。对两个会话并发发起回合，取消其一，恢复另一个后继续输入。
- 预期结果：在实际进程参数和出站帧上逐项满足 IMB-010，默认和恢复后均零覆写，模型列表命中缓存不重复探测，原生上下文延续，无历史回灌、额外提示前缀、切轨或共享守护误杀。分列 resume 和 load 实测，无法观察的线路及展示历史专项实机仍独立记录。

### IMB-012 附件旁路和分回合清理

- 用例级别：L6
- 操作步骤：本机上传、分段 blob_read 并模拟超时和断开。通过 Node 向受控 Codex 连发小图、文本、大图、伪装 SVG、HTML、跨根、未转正、cm-*、tz-*。修改交付件，对连续两轮分别正常结束、取消，注入迟回执、超时、旧终态及占用，断连停机后持锁再启动。
- 预期结果：小图为 Data URL，合法文本仅 text，非法归属和内部标识出站前拒绝，连接健康。大图为 runtime/staged-attachments/codex 下安全后缀私有独立 localImage，工作区与系统临时目录无副本。各轮自终态保留 30 秒后独立幂等清理，迟回执不串轮。退出收束任务，短占用恢复，持续占用有界留待持锁清扫当前和旧版孤儿。原件、永久 Blob、其他实例与活跃副本不变。

### IMB-013 版本与回执合同

- 用例级别：L5
- 操作步骤：用 Rust、Schema、共享 TypeScript 交叉验证所有请求与响应、未知 action、旧版能力与历史样本、完整模型、危险权限模式及默认项，核对生成差异。
- 预期结果：协议 v1 双向各 48 个闭合变体，包括 history_detail。action 为 snake_case，属性为 camelCase。改名及配置只确认 sessionId，创建另有 generation，设备及配对内设备只含 deviceId、authGeneration 和实际 role。Doctor、RuntimeConfig 和 Summary 完整往返，旧能力保守空列表与空默认值，缺恢复证据不推断完整。

### IMB-014 迟到回执和桌面重启

- 用例级别：L6
- 操作步骤：从当前桌面入口两个窗口向真实节点创建、查询和改名，重启重做相同及不同配置。甲改乙再改丙，延迟乙确认，注入 ReceiptUnavailable 和断线未知结果，切换节点和主体。
- 预期结果：每次新操作及查询使用新随机号，只有同节点同主体原请求重传可复用，无旧键误命中。订阅仍为丙，提醒不被旧回执覆盖。未知结果提示核实，无自动补发、跨节点续发或重复执行。

### IMB-015 持久与瞬态键隔离

- 用例级别：L5
- 操作步骤：两个方向复用同键异参，保持控制库写锁发独立瞬态请求。并发同参、换客户端、撤权、重启、到期和超容量后重试。分别植入损坏、未知版本、仅去重、重配失联、类别错、目标错、空标识及组合不可能的回执。
- 预期结果：授权先于重放，跨窗口有效键异参返回 InvalidRequest，同参异常返回 ReceiptUnavailable，无原结果泄露或再派发。持久键重启有效，瞬态仅内存不等写锁，淘汰窗口独立，其他客户端不冲突。

### IMB-016 改名与配置串行执行

- 用例级别：L6
- 操作步骤：经双连接订阅 SessionsSummary，分别以 LocalOwner、授权 RemoteClient、LocalAdmin、RemoteNotifier 操作。试空白或不存在及删除中 ID、空白及缺省标题、控制字符、200 字符及超限、归档改名、空配置、归档配置、未知模型、能力缺失和越界模式。静默期并发同键改名，允许状态更新配置，模拟切换失败、重启重放。
- 预期结果：后两身份 Unauthorized，非法输入 InvalidRequest，不支持维度 CapabilityUnsupported。标题去首尾空白，空值清除，归档不变，改名不启动或恢复驱动。自定义合法模型可用，串行仅发显式维度，失败不脏写。每键写入或切换一次，重放只返 sessionId，订阅修订递增。提醒仅由实时事件清除，回执无摘要、提醒及载荷，错误、日志与 Debug 无标题路径。

### IMB-017 控制库迁移与扩展事务

- 用例级别：L5
- 操作步骤：对隔离旧库、无法转换和过新库核对备份、索引与字节。同身份、跨机及丢密钥恢复，两个节点用同键。扩展授权提交时注入回执写失败，重放后恢复备份。审批后硬删除并重试创建和分叉，再推动时钟与容量。
- 预期结果：先备份再原子迁移，失败回滚拒启，过新不改。原库及备份保留，同身份保留普通有效回执，轮换副本清旧键，节点隔离。授权及事务计数回执同成败，重放不恢复旧权，恢复清扩展授权、积压及其回执而发布去重独立。硬删留最小审计及限期精简确认，不重建或影响关联会话，到期或超量淘汰。

### IMB-018 双向轮内恢复

- 用例级别：L5
- 操作步骤：构造主倒序、子正序、空域和超大单轮，按 recoveryAfterSeq、targetSeq、expandedScopes 首读，子域携 recoveryId，按 continuation 拼页。限制轮次、条数、编码和解压量，页间追加和替换，再混传 cursorTurn。覆盖 #582 的 TSREF-004（对照 11e02c3b:clients/tests/unit/timeline-index.test.ts 第 106 行）。在 clients/tests/unit/contract-client-timeline-recovery.test.ts 使用共享投影 createEmptySessionTimeline、applyHistoryPage 和 applyStreamDelta，不引入 #579 的 TimelineIndex。向同代主域写入两条 itemKey 为 shared、文本为 history、anchorSeq 分别为 1 和 2 的历史，依次以 (eventSeq, anchorSeq) 为 (3,1)、(4,2)、(5,2) 追加 x。先在修复前运行 npm --prefix clients run test:unit -- tests/unit/contract-client-timeline-recovery.test.ts -t TSREF-004，再在修复后原样复跑，留存脱敏的先红后绿证据。
- 预期结果：各域 generation、水位、缺口、边界、恢复号、所需首尾轮和头尾完整标记准确，空域两端 null。未完轮有下一位置，游标互斥。固定边界、页内正序、按稳定键无重漏，变化经增量衔接或明确要求重读。TSREF-004 修复前因同域复用键的锚点混淆而断言失败，修复后实际执行通过，缺依赖、编译失败或零用例不算复现。mainItems 恰有两条，按 (anchorSeq, text, lastItemEventSeq) 核对为 (1, historyx, 3) 与 (2, historyxx, 5)，两条文本和末次事件序号独立。

### IMB-019 详情和位置复验

- 用例级别：L5
- 操作步骤：跨节点、根、作用域、代际、方向和边界复用续读位置，耗尽最小条目预算、丢快照或换修订。按会话、代际、子域、条目、字段、修订及偏移读取消息、公开推理、工具输入输出与差异，分段中途撤权或解除引用，重试同键及并发等待。
- 预期结果：未授权统一 unauthorized，错位及超限为 invalid_request 下 history_position_invalid 和 history_limit，修订或快照失效为 internal_unavailable 下 history_restart_required。无回首页或空转。dataBase64 逐段按原字节 nextOffset 还原且 status 正确，返回及解压独立有界。逐次复验，拒绝路径、Blob、附件和媒体，完整补丁及附件只经授权旁路。

### IMB-020 单订阅超帧恢复

- 用例级别：L6
- 操作步骤：在真实 Client 与 Node 间开两个订阅，受控驱动产生实时及回放封装后恰达和超过 256 KiB 的增量，延迟提交、制造缺口、换代、断开并投递迟到页，再用同代完整历史恢复。
- 预期结果：无超限帧或静默截断，超限仅目标收 StreamLagged 并以 lagged 关闭。保留应用位置，首读有界异步等待，不阻塞旁路订阅，超时为 internal_unavailable 下 history_wait_timeout。缺口和超时明确未恢复，丢弃旧页。同代实际补齐再续订，正文完整无重漏，输入及执行各一次。

### IMB-021 两级拒收与崩溃

- 用例级别：L5
- 操作步骤：混排两个根主子事件、登记和排空，分别堵塞两级队列、阻断批提交、退出写线程、使排空或缺口登记失败和超时。A 活跃 B 已排空时异常退出，另测库缺失和损坏。
- 预期结果：保序有界无旁路，首级微秒级非阻塞拒收，后续失败报告全部受影响根、代际与未确认范围，审批和实时流继续。接收不作提交。后续成功及正常关闭不消缺口，未确认不清脏。重启仅 A 脏，B 保持水位与代际，坏库返回不可用且控制面继续。

### IMB-022 回退及代际隔离

- 用例级别：L5
- 操作步骤：封闭排空旧执行，保留轮 0、1，裁剪 2、3。将内存和库内缺口分别置于 2、1、两处及未知位置，注入前缀提交失败，比较立即分页和重启，再删除复用索引并送迟到和重复事件。
- 预期结果：仅缺轮 2 可清，其他继承。水位、前缀和缺口同事务且提交后更新内存，失败不半切换。重启结果一致，旧事件不写入。

### IMB-023 版本与来源保真

- 用例级别：L5
- 操作步骤：新建库、逐个迁移 v1 至 v6 副本，故障中断重开并对 v8 比较文件及旁日志。恢复含缺时间、来源、预览和未完成记录的备份，写入锚点、Diff、Usage 和重复时间戳，换代分页。
- 预期结果：WAL、增量回收、v7 索引完整，迁移单事务保留子表、引用、折叠信息与历史，v8 字节不变无辅助文件。锚点、差异、用量及首次非空时间稳定，旧空值仍空。创建来源、首次纳管、外部继承分别表达，损失与未完成标识保留，预览不补成正本。

### IMB-024 结构化历史及计划

- 用例级别：L5
- 操作步骤：同锚点同批和跨批追加、替换再追加。主子重复工具、测试、构建、审批、提问、公开推理和摘要分别写入。计划由完成改为待办再传超量多字节清单，冷折叠、回退和只读分页。
- 预期结果：单锚点保留最终覆盖语义及最新序号，分次事实、状态、时间与观测值保真，裁决只读，推理文本、摘要与未知有别。计划各留最新，完成标记可回退，条数与字段有界，合法 UTF-8 且 JSON 至多 16 KiB，折叠和换代后仍可还原。读取零驱动拉起。

### IMB-025 外置与预算

- 用例级别：L5
- 操作步骤：单批及跨批追加超长 UTF-8 工具输入输出、Unknown、消息、推理、差异和关键状态。跨会话重复内联 PNG、伪装 SVG 和错误魔数。测列表、分页与分段读取，破坏外置文件或压低解压限额，观察写入字节。
- 预期结果：过程字段独立保留合法首尾和精确累计丢弃数。核心、公开推理与差异免普通截断，可完整还原，异常明示。PNG 单物理件各自引用，伪装不提取。Zstd 仅复用一致对象，行内紧凑预览，追加不反复重写全量。列表不解压，页预算不足给分段引用，损坏保留引用并标缺口，预览降级不阻断整页。

### IMB-026 引用与冷态折叠

- 用例级别：L5
- 操作步骤：构造归档、活跃脏、未刷写根及截止前后已完结与运行中子域，混合共享和独享 tz-*、cm-* 与上行附件。两次折叠，分叉、回退、租约过期、硬删并模拟物理清理失败后重启。
- 预期结果：仅目标重型过程折叠，跳过计数正确，时间、首尾和原字节量保留，二次零改写。核心、推理、子表、计划和图片不折叠。仅末引用解除才回收并推进空间回收。每次按节点、类别、归属、权限和租约或正式引用验证，转正附件仍可读，末引用解除立即拒读且重启重试清理。

### IMB-027 工作树归属及补偿

- 用例级别：L6
- 操作步骤：按 11e02c3b 的 harden-workspace-git 中 host-platform 与 session-execution 增量，在临时真实仓库和非仓库并发建两树、原生分叉、重启。测非法或冲突分支、失败补偿、共享绑定、仅布局、主仓、失联登记、未解绑消失、同次解绑残留、替换及预算耗尽，分别关闭和开启 cleanupWorktree。
- 预期结果：非法分支零进程，冲突明确，归属字段重启保留且脱敏。独立写入不污染主仓。关闭清理保留目录，共享拒绝。只有互斥下排空 Actor 和在途卸载、确认归属后才从主仓移除并核实解绑，完成标记幂等。补偿和残留仅处理同次可证明对象，缺证或失败脱敏报告，保留其他登记。

### IMB-028 受管 Git 与文件清单

- 用例级别：L6
- 操作步骤：按同一活动变更 host-daemon、client-protocol 增量，对工作树及文件查询注入挂起子孙、受管连接、截断输出、停机、清单或统计独立失败。新旧客户端交换 changesAvailable 为 true、false、缺省和非法 null 的空集、截断及长路径样本。
- 预期结果：无 Shell，绝对路径参数数组，禁交互与可选锁。握手前拒绝受管连接，进程组与管道限时回收，执行错误和回收确认分报，停机后无迟发。截断数据不采信，清单失败保留有界普通列表或仅变更空集并标不可用，统计失败保留类别不造行数。新端区分三态、拒绝 null，仅成功未截断空集代表无变化，旧端可忽略字段。控制帧严格小于 256 KiB。
