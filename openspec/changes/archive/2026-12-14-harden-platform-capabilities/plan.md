# Plan

## Execution Model

基线 `ea934a25`，仅使用本地 `codex/platform-capabilities`，保留入口、迁移概览与平台方案。主执行者维护规划，独立 tester 起草 [tests.md](tests.md)，coder 按 [design.md](design.md) 开发和自测。独立 reviewer 分技术安全和规格验收两个视角，不继承开发对话。编码前与集成交付各一次门禁，不在子包间插入独立审查。

## Parallel Assessment

WP1 先固定错误和脱敏边界。WP2 与 WP3 可独立设计，实际共用平台模块导出和测试支撑，单工作树串行合入。WP4 同时消费进程和文件接口，WP5 在消费者迁移后联调。仅独立审阅与验收并行，隔离测试数据和构建输出。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC4 E01～E10 S01～S08 | 无 | coder | crates/platform/src/、crates/client/src/、crates/desktop/src/、docs/architecture/operations.md | 安全错误链、私有包装与消费者兼容 | PV2、PV4 |
| WP2 | SC1 P01～P17 | WP1 | coder | crates/platform/src/ipc.rs、crates/platform/src/process.rs、crates/platform/src/process/、crates/harness-protocol/src/、docs/architecture/backend/platform.md | 整组回收、双预算、同步监督与异步桥 | PV2、PV3 |
| WP3 | SC2、SC3 D01～D16 F01～F12 C01～C17 | WP1 | coder | crates/platform/src/、Cargo.toml、docs/architecture/backend/platform.md | 受控句柄、三平台权限、流式清理及故障注入 | PV2、PV5 |
| WP4 | SC1～SC3 实例收束与附件读写 | WP2、WP3 | coder | crates/harness-runtime/src/、crates/node/src/、crates/node/tests/、docs/architecture/backend/overview.md、docs/architecture/security.md | 探测、守护、暂存、锁与退出路径迁移 | PV3、PV5 |
| WP5 | SC1～SC4 综合验证与交接 | WP4 | coder、独立 tester、独立 reviewer | crates/node/tests/、testing/guides/、openspec/changes/archive/2026-12-14-harden-platform-capabilities/ | 入库探针、开发勾选、集成快照、独立证据 | PV1～PV6 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 稳定类型及旧导入 | PV2、PV4 |
| 2 | WP2 | 先消除失败伪成功 | PV2、PV3 |
| 3 | WP3 | 复核公共导出及系统特性 | PV2、PV5 |
| 4 | WP4 | 消费者与停机共同收口 | PV3、PV5 |
| 5 | WP5 | 全量编译和独立验收共用同一版本 | PV1～PV6 |

## Project Verify

以下均从工作树根运行。按 [用例](tests.md) 的真实入口及断言核对实际执行数和输出，零匹配不通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change harden-platform-capabilities`、`npm run check:spec` | 单变更及全仓结构、映射、链接全绿 |
| PV2 | `cargo test -p auriga-platform -p auriga-harness-protocol --locked` | PLAT-101～PLAT-115 中平台、传输与编译失败断言，逐平台验证 |
| PV3 | `cargo test -p auriga-harness-runtime -p auriga-node --locked` | DAEM-038、DAEM-101、DAEM-102、ACP-037、ACP-102、STAGE-001～STAGE-006，实例隔离、可写副本与旧只读清扫 |
| PV4 | 按 README 完成桌面构建前置，`cargo test -p auriga-client -p auriga-desktop --locked` | T12、T13 配对、轮询、日志、嵌套脱敏与显式取值 |
| PV5 | `cargo test -p auriga-node --test workspace_dependency_rules --test harness_governance_rules --locked`、`npm run check`、`npm run build:rust` | 依赖方向、三平台编译、协议合同、静态分析、Chromium 与 WebKit 回归分别核实。按 CI 另跑 `cargo deny check`、`npm audit --audit-level=high`、`npm --prefix clients audit --audit-level=high`，安全和供应链另记证据 |
| PV6 | 按 tests.md 执行 ACP-106（L5）、ACP-107（L6） 及全部 L6 入口 | 核对实进程与真实下行帧，模拟与真实 Harness 分列 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 身份、句柄、回滚、预算 [Lens-Security] 授权及脱敏 [Lens-Harness] 出站与隔离 [Lens-Contract] 帧与错误 [Lens-Governance] 范围和验收真伪 | PV1 通过，两视角有效高危清零，若出现有效高危须 R1 销单再经唯一 R2 冷审 | passed | `4f7f4ada`，R1 -> R2 (clean-pass)。Tech/Sec、Spec/QA 原审查者分别核销三项 major，独立冷审双视角均零新增 blocker/major，PV1 通过 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA | [Lens-Platform] 三平台实测与超时责任 [Lens-Security] 副本与正本 [Lens-Harness] 实际参数及线缆 [Lens-Contract] 兼容 [Lens-Governance] 反例和执行证据 | 同一干净 SHA 验收通过，按相同两步规则关闭高危 | passed | R08 在 `ebe536a0` 通过 Windows 独立复验及原双视角增量复核。R01～R07 在 `75eee6c5` 完成 Windows 范围独立验收及双视角复核。此前用户确认的 Windows 范围，`76a3cb37` 独立 tester 与 Tech/Sec、Spec/QA 原 R2 双视角均通过。R1 -> R2，局部遗漏同会话复核关闭，未运行项见下表 |

## 复审增量

用户确认 R01 在运行中与停机后均自动恢复，R02 保持原授权强度，R03 保留内部错误并维持公开合同，R04 以真实旧版目录验证。R03 同步隔离文件系统类型。R05 将实机治理断言移至 node 测试，R06 收窄异步入口，R07 复核真实连接回执。原受测快照及 TEST-110 结论保留，不能替代修订后的验收。按 WP2、WP4 的 R01 优先，再执行 R02、R03 和依赖前三项的 R04。独立 tester 与两位原 reviewer 按新提交增量复测及复核，未执行项仍按原范围单列。

## Main E2E

```yaml
mode: required
```

由独立 tester 使用两个隔离数据目录、临时工作区和独立端口启动真实节点，走桌面配对和轮询、驱动建连及恢复、大图出站、取消和停机。验证同一用户改写副本不污染永久数据，关闭 A 时 B 可用，最终核对进程、管道、目录锁及本次测试残留。禁止操作用户真实数据。

## Risks

按平台区分 API 不支持、权限不足和环境缺失。只用同步屏障控制竞态。未确认资源不得通过清零恢复。缺工具、系统、凭据或真实驱动记 not-run，不能用替身结果代签。

## Handoff

编码前门禁通过后，由非测试起草者实施。核心反例先在基线复现，记录命令及失败原因。开发与验收代码入库后以 `git status --short` 为空且 `git rev-parse HEAD` 固定的本地提交交接，保留 2.1 未勾选并停手。独立验收与检视并行，问题由提出者按稳定 ID 销单。原始日志仅存 `testing/runs/harden-platform-capabilities/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| TS-01 | R1 Tech/Sec | major | ea934a25 | 身份不确定可能放行本机连接 | 4f7f4ada | closed | 三态核验与 PLAT-105 原审查者复核通过 |
| TS-02 | R1 Tech/Sec | major | ea934a25 | 共享临时根不满足私有父目录条件 | 4f7f4ada | closed | 首层专用规则与 PLAT-107 原审查者复核通过 |
| QA-01 | R1 Spec/QA | major | ea934a25 | 探测与恢复断言混用方言 | 4f7f4ada | closed | 分轨线缆表与 ACP-107 原审查者复核通过 |
| TS-I01 | R1 Tech/Sec | major | aefaa24b | 并发关闭未共享结果 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I02 | R1 Tech/Sec | major | aefaa24b | 回滚失败仍等待读写线程 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I03 | R1 Tech/Sec | major | aefaa24b | 同步创建迟到仍可接管 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I04 | R1 Tech/Sec | major | aefaa24b | 运行时退出票据仍存活 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I05 | R1 Tech/Sec | major | aefaa24b | 未知驱动进入历史清扫 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I06 | R1 Tech/Sec | blocker | aefaa24b | Unix 登记前对端核验窗口 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I07 | R1 Tech/Sec | major | aefaa24b | 附件等待退出后继续写入 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TS-I08 | R1 Tech/Sec | major | aefaa24b | 中立目录分类丢失 | 957fb7d0 | closed | 原审查者增量复核通过 |
| DQA-01 | R1 Spec/QA | blocker | aefaa24b | 父目录可伪造清扫权限 | ad331a3d | closed | 原审查者增量复核通过 |
| DQA-02 | R1 Spec/QA | blocker | aefaa24b | Pi 手工连接掩盖生产探测 | 957fb7d0 | closed | 原审查者增量复核通过 |
| DQA-03 | R1 Spec/QA | major | aefaa24b | 回滚与遍历边界缺反例 | 957fb7d0 | closed | 原审查者增量复核通过 |
| DQA-04 | R1 Spec/QA | major | aefaa24b | Windows 危险父允许替换 | 957fb7d0 | closed | 原审查者增量复核通过 |
| TEST-110 | tester | major | aefaa24b | 无凭据删除未知子树 | ad331a3d | closed | 用户授权接任 tester 独立核销，fd6b230b 复测通过 |
| TEST-DAEM-007 | 接任 tester | major | fd6b230b | 原生驱动被要求发出标准 ACP 专用日志 | 02bfbed9 | closed | 原 tester 核实原生诊断与进程回收成功，两位 R2 审查人增量通过 |
| DQA-R2-01 | R2 Spec/QA | blocker | 2de69114 | 恢复帧原生标识仅判非空 | 326bfba4 | closed | 逐帧核对原始标识，原审查者增量核销，三项实机通过 |
| TEST-DAEM-007B | 开发实机 | major | 02bfbed9 | 助手完整快照被当作增量重复追加 | 6d31fb9b | closed | 两位审查者复核及独立 tester 3 项复测通过，临时模型下 DAEM-007 和 ACP-038 实机通过 |
| TEST-R01-COUNT | tester、双视角 | major | b6d72130 | 分路漏计与慢组饥饿，关联 R01-TS1、DQA-R2-03 | c27333c5 | closed | 逐件出队与慢组实测 |
| R02-TS1 | 双视角 | blocker | b6d72130 | 任意路径扩大历史授权，关联 DQA-R2-02 | c27333c5 | closed | 编译期清单与普通锁反例 |
| R03-TS1 | Tech/Sec | major | b6d72130 | 最终交付及创建系统码丢失 | c27333c5 | closed | 透传及替换回归 |
| R04-TS1 | 双视角 | major | b6d72130 | 升级缺少消费者直接证据，关联 DQA-R2-05 | c27333c5 | closed | 旧根零启动及新根实际建会话 |
| DQA-R2-06 | Spec/QA | major | b6d72130 | 部分创建计入成功 | c27333c5 | closed | 部分失败不计入 |
| R07-TS1 | 双视角 | major | b6d72130 | 关闭未穿过真实协议，关联 DQA-R2-04 | 994ae8c2 | closed | 两轨握手及同伴交互 |
| R08 | 用户复审 | major | 377e4065 | Windows 未绑定 Job 的挂起进程终止后若确认失败，重复终止可能阻断后续收束 | ebe536a0 | closed | P15、P16、T04-C 两路原句柄确认、真实停机及放锁 |
| R01 | 用户复审 | blocker | 7140e56a | 生产宿主缺少两路回收恢复 | c27333c5 | closed | 真实宿主停机及运行中恢复 |
| R02 | 用户复审 | major | 7140e56a | 平台保留驱动目录业务规则 | 75eee6c5 | closed | 保留 TEST-110 强度 |
| R03 | 用户复审 | major | 7140e56a | 消费者丢失结构化失败 | c27333c5 | closed | 内部类型及公开脱敏 |
| R04 | 用户复审 | major | 7140e56a | 缺真实旧版升级验证 | c27333c5 | closed | 旧版生成、新版接管 |
| R05 | 用户复审 | major | 2f87a953 | 协议层业务验收与进程级样本 | c27333c5 | closed | 实例注入与并发隔离 |
| R06 | 用户复审 | major | 2f87a953 | 异步桥公开面过宽 | b6d72130 | closed | 私有适配、取消及接管 |
| R07 | 用户复审 | major | 2f87a953 | 真实连接级关闭证据不足 | 994ae8c2 | closed | 真实关闭与恢复分报 |

## Verification Results

### R08 集成验收（2026-12-14）

受测提交 `ebe536a0c1f1f244fdba4398e35d73782b3d4ee7`。独立 Windows tester 复测 29 项通过，Tech/Sec、Spec/QA 原审查者均通过。R08 按既有 P15、P16、T04-C 核销。

- 在 Windows 实际创建两个挂起进程，测试在绑定前注入失败，使其保持未绑定且不恢复主线程。首次终止后注入排空查询失败。修复前两个进程共请求终止 15 次，8 秒内未收束。修复后仅请求 2 次，10 次连续复跑通过。故障持续期间真实停机超时仍保留两份登记和目录锁。解除故障后两路各确认 1 件，锁可重新取得。
- 以原句柄确认退出，覆盖首次查询失败、请求被拒后已退出、仍未退出、复查失败和超时。修复复测时还发现分路在途和回队间可能短暂漏计，已在对应队列锁内同步计数。证据见 `testing/runs/harden-platform-capabilities/r08-red.log`、`r08-green.log` 及 `tester-ebe536a0-*.log`。
- 本次增量执行平台全特性测试、协议库 46 项、宿主进程回归 6 项、双路批量恢复、DESK-005、治理 14 项、依赖 15 项、工作区 Clippy、平台默认编译、Linux 和 macOS 平台包交叉 Clippy 及规格检查。全仓 Rust 完整测试及计费实机沿用下方原提交记录。原生平台和非属主限制不变。

### R01～R07 集成验收（2026-12-14）

最终受测快照 `75eee6c51a2cf94f81293c4410129711d71c8d18`。独立 tester、Tech/Sec 和 Spec/QA 针对同一干净提交完成增量复测、修复影响复核和销单。未归档。Linux 与 macOS 原生执行按用户要求暂缓，Windows 普通非属主实际访问缺第二个授权用户。三项均为 not-run。

| 受测版本 | 独立验收及证据 |
| --- | --- |
| `b6d72130` | 首次复核未通过。发现批量出队导致漏计与饥饿、授权来源不足、最终交付和系统码丢失、升级与连接验证缺口及部分创建误计。保留 Findings 原编号。 |
| `c27333c5` | Windows 独立增量 33 项通过。首件占满 500 ms 时两件均可见，后件在下一轮先完成。旧根两次接管零启动，新根实际握手和建会话产生两次启动。交付替换保留原故障，部分创建不计成功。 |
| `994ae8c2` | 独立复跑真实管道与连接 5 项。双轨分别注入终止失败及终止后排空查询失败。核实首等待者取消、同伴交互、并发重入及恢复后原回执不变。 |
| `75eee6c5` | 全仓检查发现原通用层硬编码插件标识，改由内置插件申报。独立复验治理 14 项、清单和运行库隔离 3 项、D11 及旧版升级 2 项通过。原样本 7 个保留对象元数据及合成内容摘要不变。见 `tester-75eee6c5-*.log`。 |

实机证据保留在原受测 `c27333c5`，共 6 项，由独立 tester 复核。Pi 默认与显式 low 各 5 次请求和 5 次创建，原生标识一致、续聊和图片通过。Codex 恢复及共享取消各 1 次请求和 1 次创建，共享取消覆盖两个会话及 3 个回合，错误帧计数 0。双方各自验证双节点缓存。Codex 两次按授权临时切换模型，结束后逐字节确认原配置恢复。后续变更仅补测试故障注入、回归和插件清扫范围申报，按增量复核沿用实机记录，未重复计费。

开发复跑中 DESK-005 停滞，探针主进程退出后显式归还组和管道，后续复跑通过。最终 `npm run check:rust`、`npm run check:spec`、平台 Linux x86_64 与 macOS arm64 交叉 Clippy 均通过。日志在 `testing/runs/harden-platform-capabilities/`，含 `rust-75eee6c5.log`。前端双内核和供应链沿用前期结果，未将交叉检查记为原生实测。

### R01～R07 开发交接（2026-12-14）

- R01 宿主测试先复现解除故障后 12 秒仍不恢复。接入实例恢复线程后，运行期每路 8 件、停机期每路 9 件均自动确认。超时期间另取目录锁失败，收束后可重新取得。R07 真实标准管道的首等待者取消、并发重入、故障回执不随资源恢复改变及另一连接独立关闭通过。
- R02 普通锁不授权清扫。旧夹具首次失败后改用与宿主相同的注册目录范围。D11 多实例及旧孤儿清扫通过。R03 结构化字段、准入分型与 R06 私有异步桥单测通过。R05 真实连接并行采样及失败请求分报通过。
- R04 临时导出 ea934a25，旧版宿主通过替身生成三个运行目录和 1 MiB 只读副本，退出后重新取得锁。手工兼容目录只放未知文件。新版清理已确认的只读孤儿，拒用继承权限的目录。重复启动后剩余 7 项比对无变化。新根探测与交付通过。见[复测指南](../../../../testing/guides/harness-verification.md)。
- 开发阶段 Windows 工作区 Clippy 与库单测通过。首次全量集成链接耗尽磁盘，清理本工作树增量缓存后关闭增量编译重跑。既有平台限制继续单列。以上未代签独立门禁。

### 修订前的 Windows 集成验收（2026-12-14）

受测提交 `76a3cb37ed78074a8a39de9258fdc769e9a521fd`，独立测试与两位原审查者共用干净快照。以下记录为修订前的增量，原始失败和此前同范围通过记录保留在下方。Linux 和 macOS 原生运行按用户指示暂缓，PLAT-108 真实普通非属主访问没有第二个已授权的用户入口，用户要求保留未运行。三项均为 not-run，不计入通过数。

| 范围 | 结果及证据 |
| --- | --- |
| 独立验收 | 平台全特性 81 项、隔离 2 项、缓存 5 项、协议审计 5 项，共 93 项通过。另核对共享取消、Pi 与 Codex 缓存及两份 Pi 续聊实机记录，共 5 项通过。日志 `tester-76a3cb37-*.log`。 |
| PLAT-101～105 | 初始化回滚、容量与接管、等待及作业对象查询失败、终止失败和重试。两个实例各保留 64 个失败交接槽，饱和时拒绝新件。A 重试后 B 的 64 份责任保留，再分别排空。 |
| PLAT-106～110 | 并发独占只成功一次。Windows 受保护权限覆盖创建、写入、追加、刷新、枚举、遍历、读写属性、重开与删除。拒用危险父目录、宽松及缺权目录，不自动修复。覆盖新建、写入、刷新、验证失败补偿、读者阻止回滚、硬链接与旧只读恢复失败。查询分类使用受控错误码，访问拒绝与非属主实际登录测试分列。 |
| PLAT-111～112 | 中断与预算耗尽后不重置余额，保留未完成计数，新批次继续。31 层、512 个文件，543 个采样点，较基线最多增加 64 个句柄、569344 字节进程私有内存。结合取消、占用、停机等待及锁回归核对责任。 |
| ACP-107 共享取消 | `codex-shared-76a3cb37.log` 记录一次启动、一次握手、两个会话和三次提示。A 已输出，B 请求写出后仅中断 A。B 正常回复 OK，关闭 A 后 B 继续得到 READY。参数、环境、提示文本及目标检查通过，停机后无残留。临时使用用户授权的 gpt-6.2-sol，逐字节核实配置恢复。 |
| ACP-107 缓存 | `cache-pi-76a3cb37.log` 和 `cache-codex-76a3cb37.log` 各通过一项。每个驱动两个宿主分别四路并发刷新和热读，累计握手依次为 1、2、2。Codex 每实例只发一次 model/list，Pi 仅初始化。无建会话或推理。另核对单个等待方取消、代次变更与跨实例隔离。 |
| ACP-107 Pi | `pi-wire-76a3cb37.log`、`pi-low-wire-76a3cb37.log` 各通过一项。首轮、流式取消、列表与预览、同 ID 恢复、续聊和识图均通过。默认无设置，low 仅发送一次且恢复匹配。Pi 仅声明 load，session/resume 未声明，未计实测通过。 |
| 全仓回归 | `npm run check:rust` 完整复跑退出码 0，见 `rust-clean-76a3cb37.log`。首次 DAEM-033 等待宿主响应超时，单组两项和随后全仓复跑均通过，未定位首次超时根因。格式、全仓 Clippy、单变更和全仓规格检查通过。平台包 Linux x86_64、macOS arm64 交叉 Clippy 通过。 |

### 前期验证记录

本轮补验按用户指示跳过 Linux、macOS 原生测试，普通非属主实际访问因没有另一个授权用户入口保留 not-run。Windows 属主与错误分支、双轨能力缓存、共享取消由独立 tester 在补测快照上复核。PLAT-108 初测发现父目录权限查询把不支持归为普通查询失败，目标查询也有不同映射。两处统一分类后复测。

隔离运行 PLAT-104 和 PLAT-111 时，分别执行 `cargo test -p auriga-platform --all-features --locked --lib plat_104_all_handoffs -- --ignored --test-threads=1` 与 `cargo test -p auriga-platform --all-features --locked --lib plat_111_peak -- --ignored --test-threads=1 --nocapture`。后者是遍历中采样的句柄和进程私有字节相对基线增量，不等于对所有文件系统的内存上界证明。

开发自测在 Windows 普通用户环境执行，完整输出留在 `testing/runs/harden-platform-capabilities/`。独立验收以提交后的干净快照为准。用户同意跳过 Linux 与 macOS 原生运行，仍记录为 not-run，不折算为通过。

- Red Check 在修改前运行 `cargo test -p auriga-platform --test output`，启动参数和底层错误链的标记检查均失败。终止故障注入下，第二次调用误报成功。修改后重跑，另覆盖失败槽保留、显式重试、组长先退和未知对端拒绝。
- PV1 至 PV4 已跑单变更和全仓规格检查、平台包全特性测试、协议层、运行库、节点、客户端、桌面配对和轮询。平台集成测试需开启 test-support，忽略的受管子进程夹具只由父测试调用。附件测试覆盖改写隔离、身份替换、写入回滚、过期预算、等待者退出和持锁启动清扫。
- PV5 已跑构建、全目标检查、Clippy、依赖方向 15 例、驱动治理 14 例、cargo deny 与两处 npm audit。共享构建目录出现其他工作树接口后改用工作树内 target。首次全仓测试中断在 DAEM-027，该组加有界停机后单独及并发复测通过。前端 189 项单测通过，双内核 110 项直接通过、4 项重试通过。完整复跑见 `check-final.log`。Linux x86_64 和 macOS arm64 仅对平台包交叉编译及 Clippy。
- PV6 首轮实机通过 Codex ACP-038 生命周期、Pi 1.6.0 原生 get_state、独立 pi-acp 0.0.36 的 ACP-009 和 ACP-044、agy ACP-044 与空会话恢复。无独立认证推理账号，真实多轮推理、显式设置及完整取消恢复链路 not-run。受管替身和关联断言不抵实机。未在所有系统上逐项注入故障，未验证完整资源峰值和全部权限组合。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PLAT-110 | 独立 tester | aefaa24b | failed | TEST-110 外部探针可删除未知子树 |
| PLAT-115、DAEM-038、ACP-037、STAGE-001、STAGE-005 | 独立 tester | aefaa24b | passed | 编译、配对、D11、脏重启及对应入口 |
| PLAT-101～105 | 独立 tester | aefaa24b | partial | 组合异常、65 件、取消、接管、失败重试、组长先退和归属拒绝 |
| PLAT-106～109 | 独立 tester | aefaa24b | partial | 非法名、替换、目录回退、属主改写、写失败回滚，非属主 not-run |
| PLAT-111～114 | 独立 tester | aefaa24b | partial | 预算、占用、接收方退出、依赖门禁、分类与日志 |
| DAEM-101、DAEM-102 | 独立 tester | aefaa24b | partial | 持锁至组确认、隔离与孤儿保护 |
| ACP-102、ACP-106、ACP-107 | 独立 tester | aefaa24b | partial | 归属、预算、停机、插话、取消、断连与占用。真实双轨无提示探针通过，认证链路 not-run |
| PLAT-101～112、ACP-106 | 独立增量 tester | ad331a3d | partial | 平台 49 项单测、16 项集成、6 项编译失败文档测试和 7 项附件测试通过。含同一锁跨用途拒绝、读中取消和关闭。物理 TPM 和子进程夹具未单独运行，链接分支未证实 |
| ACP-107 | 开发实机 | ad331a3d | failed | Pi 空白隔离配置下握手成功、短连接回收归零，session/new 返回 HarnessAuthRequired。后续推理未运行，见 `pi-matrix.log` |

| ACP-107 | 本地 Pi 实机，独立 tester 核对 | fd6b230b | partial | 用户授权使用本机已有登录，工作区及宿主数据临时隔离。默认与显式 low 两次 real_acp_matrix 均通过，另有 real_acp_new_fields 通过。详情见下文 |
| PLAT-110 | 接任 tester | fd6b230b | partial | TEST-110 具体回归通过。History 编译失败测试 1 项通过，普通目录不能调用私有 sweep（E0624）。异常、链接与平台组合未全部验证，见 `tester-fd6b230b-history.log` |

| ACP-107 真实续聊 | 实机执行、独立 tester 核验 | 326bfba4 | partial | Codex 多轮、Pi 默认配置与 Pi 显式 low 三例各跑一项，均通过原生标识和出站检查，未覆盖全部缓存与共享取消场景 |

### 326bfba4 实机增量

- 受测快照 `326bfba472aa496ec4f6381b22dd409b83b1bf13`。在 `2de69114` 发现恢复帧标识仅检查非空，`6f45ace6` 逐帧核对时 Codex 返回 wire=false。该次日志尾行退出码被后续 Git 命令覆盖，以失败断言为准。宿主标识带命名空间，按现有解码规则还原后核验通过。两位原审查者增量复核通过。
- Codex CLI 0.172.0 原生链路在临时默认 gpt-6.2-sol 下得到 OK、READY，同一 threadId 恢复后再次得到 READY。宿主未附加模型参数。每次临时切换后都按字节检查本机配置已恢复。默认 gpt-6.3-astra 的失败仍保留。见 `codex-wire-326bfba4.log`。
- Pi 的默认与单项设置样本均完成首轮、增量后取消、列表、预览、同一标识恢复后续聊和图片识别。仅显式样本发送一次 low 模式设置，恢复后值一致且无模式重发。Pi 声明支持 load，未声明 resume。三次关闭未见受管进程残留。见 `pi-wire-326bfba4.log` 与 `pi-low-wire-326bfba4.log`。
- 三例均为 wire=true。独立 tester 复跑审计和矩阵单测各 4 项均通过，见 `tester-326bfba4-*.log`。最终快照全仓 Clippy 和格式检查通过。按用户授权使用本机登录和临时工作区，未保存帧原文。两条轨道的全部环境差异、缓存与共享取消并未在本次实机逐项验证。Windows 全部异常、权限及资源峰值矩阵未覆盖，Linux 和 macOS 原生执行依用户要求跳过。当时门禁未通过，后续补验证据与结论见本节开头。

### 历次复测记录

2026-12-14 复测基于 `fd6b230b`，与受测 `ad331a3d` 仅差本文档。Pi 通过独立 pi-acp 适配器运行合成请求。首轮 OK、收到增量后取消、会话列表命中、预览保留首轮回复、相同原生 ID 恢复、续聊 READY 和蓝色图片识别均通过，三个阶段关闭后受管进程均为零。握手声明支持 load、未声明 resume。建会话后解析出 4 个模式。第二次仅显式设置会话思考强度 low，回执成功，日志显示恢复值匹配。独立 tester 核查断言和脱敏日志 `pi-local-fd6b230b.log`、`pi-fields-fd6b230b.log`、`pi-mode-low-fd6b230b.log`。恢复值匹配由日志核实。真实推理测试没有逐帧核验零覆写、缓存或共享取消，不能据此判定整个 ACP-107 通过。

Codex CLI 0.172.0 通过登录检查。用户授权在临时工作区使用本机登录。独立 tester 确认 ACP-038 回合探针未收到正常终态，DAEM-007 回合观测失败、回收成功，旧诊断误要求 acp_negotiated。ACP-044 能力检查通过，仅验证完成通知，不证明回复成功。独立 CLI 临时会话使用原配置及 model/list 声明的默认模型均返回模型不支持，见 `codex-direct-fd6b230b.log` 与 `codex-explicit-default-fd6b230b.log`。这只说明外部前提存在问题，不能倒推出宿主全部行为正确。

在 `02bfbed9` 上，原配置下独立复测 DAEM-007 回合失败、原生诊断与回收通过。独立 CLI 对照 gpt-6.2-sol 得到 OK。用户授权仅在复测时切换 Codex 本机默认值，执行后逐字节核实原配置恢复。临时模型下 ACP-038 成功，DAEM-007 精确回复断言失败。测试将完整 Replace 帧和前置 Append 片段拼接。按消息标识合并后复测，精确 OK 断言通过。

首轮独立验收有 397 项 Windows 自动化和 3 项无提示实机通过。详见 `testing/runs/harden-platform-capabilities/tester-aefaa24b-*.log` 和 `testing/runs/harden-platform-capabilities/tester-ad331a3d-*.log`。增量测试仅覆盖部分分支，原 tester 会话中断，用户于 2026-12-14 授权接任人员按独立复测结果结案。

开发全仓首轮复跑在 SESS-016 的模拟进程存活断言失败。单项重跑通过。后续 DESK-002 冷启动出现持锁但管道尚不可达，单组重跑通过。该次失败遗留的测试守护进程占用可执行文件，经核对程序与隔离目录后正常停机。`ad331a3d` 完整 `npm run check:rust` 返回 0，包含上述两项、D11 和脏重启，见 `rust-clean.log`。两项间歇失败的触发原因尚未确定。该提交平台包 Linux x86_64 与 macOS arm64 全目标全特性 Clippy 均通过，未运行原生测试。
