# 后端整合候选基线与阶段核对

2026-12-16，`codex/backend-refactor-20261215`。**可启动 Vue 工程基座、模拟接线及已有协议的受控联调。八批集成交付均为 `blocked`，不能据此切换生产入口、归档或发布。** 本文核对[总计划](overview.md)与[驱动联合方案](harness-protocol-runtime.md)的本轮结果。后续复核以各活动变更的原始记录为准，问题统一索引在[遗留问题与环境验证](remaining-issues.md)。

| 参照点 | 版本与适用范围 |
|---|---|
| 实际起点 | `08422674e58501ac63599b0e24ec42cbba7a865f`。总计划中的 `ad013b39` 是模块划分参考点 |
| 第 8 批独立验收 | `8f24bc94d8d862eb2d9da31b661ea41879b54498`。对应普通节点、现有桌面、测试和构建输入 |
| 独立复审 | `e641738c69c4dc7df8decc5550f5d5a023ca8d72`。仅多第 8 批验收记录 |
| **建议整合基线** | **`acab407a9a8e5c1354f313049113e42b3a060e5e`**。包含第 5 至 8 批补证及第 8 批复审。相对受测实现仅四份 `plan.md` 变化。后续收尾报告与索引提交不改变上述产品输入 |

## 整合前的判断

- **全局阻塞项 E**　目前没有确认会阻止 Vue 基座或 v1 协议接入的产品缺陷。无需先改协议、增设客户端或替换桌面架构。开工仍须按[前端首批范围](../frontend-refactor/overview.md#首批变更范围)锁定原入口、工作区差异与回退条件，另走前端变更的编码前门禁。本轮没有实施 Vue。
- **局部限制与待决事项**　[BR-01](remaining-issues.md#br-01) 关乎数据一致性。认领已提交而执行登记失败时，已存在的会话可能有正式图片引用却没有对应消息。没有证据表明发生了越权、已提交正文丢失或重复下发。可先联调正常路径及失败提示。**在承诺失败后能自动释放或复用原图之前，需要决定正式引用的保留与补偿语义**。建议保留现行保护，另行设计有依据的补偿，禁止界面自行删引用、改号重发。未改变产品规则。
- **分场景限制**　清理未结束时的同主体重连、Windows 长工作目录、Linux 桌面、普通远端授权和安装维护分别见 [BR-02](remaining-issues.md#br-02)、[BR-05](remaining-issues.md#br-05)、[BR-08](remaining-issues.md#br-08)、[BR-15](remaining-issues.md#br-15)、[BR-16](remaining-issues.md#br-16)。这些场景各自的验收仍受阻。启动指标、资源波动、全历史扫描均保留原判据，未作为跨平台通过依据。

## 第 0 至 8 批

A 表示在所述版本和场景已验证。B 表示已有实现或验证入口但缺实际环境。C 表示已知失败或限制。D 表示计划要求的工作尚未做完，须区分产品缺实现和缺验收动作。E 表示会阻断相应整合工作的缺陷。一个批次可以有多个状态。下表以最终独立逐例结果为口径，包含原轮明确沿用的未变部分。各行链接可回查版本、交接、问题表与原始证据文件名。

八批逐例表共 **103 例，79 通过、9 失败、15 未执行或未执行完**。这是不同受测提交的逐批计数，含 HDBG-010、CDRT-009 两项跨平台汇总，未将缺失的两平台各例重复叠加。第 3 批按规则止于集成 R1，另七批均完成集成 R2。验收和代码检视分别记账。

| 批次及依据 | 计划目标、落地与旧路径 | 独立验收、检视及剩余工作 | 对 Vue 的影响 |
|---|---|---|---|
| [0 固定基线](../../../openspec/changes/redact-harness-debug-output/plan.md#阶段-0-对照) A、B | 固定 12 包依赖、两轨原生字节、握手、计数与回收样本。Windows 依赖、分层、治理 18/7/14 项，驱动一致性 7 项，四包 99 项通过，工作树真实时限 1 项默认忽略。另有六种 Client 组合及工作区外消费者 | 主执行者对照，未另设独立批次签字。驱动三包跨目标编译通过，原生证据另列 | 仍以原公开协议和旧入口为行为参照，不按旧框架组织新代码 |
| [1 调试脱敏](../../../openspec/changes/redact-harness-debug-output/plan.md#verification-results) A、B | 启动描述、协议交互、错误和测试断言改用受限输出，删除会展开正文的格式化路径。实收参数、消息和事件保真 | `fd86034a`，HDBG-001～009 通过，010 跨平台整体 `not-run`。原版 Windows 在线依赖补验已过。R1 → R2 通过，HD-T/S 全闭环 | 显示已有分类，不把日志或原生正文作为界面数据源 |
| [2 共享委派](../../../openspec/changes/confirm-codex-delegation-routes/plan.md#verification-results) A、B | Codex 由连接分流器一次确认接收集合，消费、审批、子终态共用。删除运行库的二次推断，保留 ACP 自身父子检查 | `74b4adde`，CDRT-001～008 通过，009 跨平台整体 `not-run`。R2 的 CR-S05 经实收逐字节反例同轮关闭，R1 → R2 两视角通过，CR 系列及 CDRT-IT01 已关闭 | 依服务端会话树展示，不从通知原文推断归属 |
| [3 配置回执](../../../openspec/changes/validate-driver-config-receipts/plan.md#verification-results) A、B | 逐键值核对本次实际提交，分别同步已应用、待恢复和观测状态。取消整份旧设置重放，兼容旧工厂 | `1574ad19`，Windows DCR-001～010 通过。3 项集成 minor 原轮关闭。R1 两视角通过，未触发 R2。在线补验已过，DCR-IQA-01 未解 | 异常空回执不能视为未执行。以快照刷新，未改项保持省略或空值 |
| [4 原生编解码](../../../openspec/changes/centralize-native-driver-codecs/plan.md#verification-results) A、B | 输入及长度、更新、预览、审批提问和未知通知归协议层。清退旧估算和二次解析，运行库保留交互与附件暂存 | `a325ab77`，Windows NDC-001～015 通过。中间版 4 项失败有原证，IS04 等已关闭。R1 → R2 通过，在线补验已过，NDC-R1-ENV-01 保留 | 结构化内容、未知项和拒绝按公开类型处理，不解析厂商私有帧 |
| [5 能力与实例](../../../openspec/changes/align-driver-binding-capabilities/plan.md#集成-r2-独立复审) A、B、C | 作用域、协商与否定按当前绑定核对。重连后首发、暂存和审批重新裁决，附件转正按整批期限与事务结果决定。保留旧工厂、别名与只读入口 | `62ad4e35`，Windows DBND-001～012 通过。`3c2cd3c1` 的 Q11/S15 在 `a49ece5d` 关闭，007、008 经后续复验通过，六轮回修至 Q16/Q17，R1 → R2 通过。登记失败限制和长路径另列 | 换节点、会话或绑定后丢弃过期选项。区分临时附件和已认领引用 |
| [6 驱动整体验收](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#集成交付-r1-独立验收) A、B、C | 核对生产依赖与旧入口，修正本机半帧、背压、共享停机截止与断连清理顺序。保留有消费者的兼容层 | `64109ca8`，Windows HINTG-001～005、009～014、016 通过，006/015/019/020 失败，007/008/017/018 未执行完。共 12/4/4。T01～02、S01～02 关闭，R1 → R2 通过，Q01～04 仍 open | 严格区分断连、停机、软提示与终态。不得因静默自动再发 |
| [7 插件独立授权](../../../openspec/changes/verify-independent-extension-lifecycles/plan.md#独立集成验收) A、B、C | 同一提供者的驱动、只读订阅在同节点交换注册顺序。验证撤权、持久去重、重启和重放。装配探针限 `test-support`，生产注册范围未扩张 | `b3d45ed5`，Windows DREG-001～010、012 通过，013 失败，011/014 未完整执行。共 11/1/2。T01～04、S01～06 关闭，R1 → R2 通过 | 订阅权、驱动能力及业务授权独立。保留显式提交和撤权后的重新准入 |
| [8 节点与桌面交付](../../../openspec/changes/package-windows-node-desktop/plan.md#集成-r2-独立复审) A、B、C | 独立 CLI 节点、普通双进程、Windows 图形附着失败提示、双库长路径入口与 Windows 当前用户 MSI 组包、维护互斥及恢复检查。显式嵌入独立构建 | `8f24bc94`，Windows NPKG-008/009 通过，002/005/006/007 失败，001/003/004/010～013 未执行。共 2/4/7。R1 至 R1e 后 R2 通过，T01～10、S01～10、Q03/04 关闭，Q01/02/05/06 仍 open | 进入工作台前可能已附着失败。关窗不等于停节点，重开须恢复授权状态和会话进度 |

## 已实现边界与尚缺交付

1. **12 包边界**　驱动接口、原生协议和运行库负责声明、原生数据与绑定。Node 负责授权和会话裁决，Platform 负责进程和系统通道。Workspace、Extension、Protocol、Client 复用现有生产能力，分别有工作树、双注册、契约、消费者回归。控制库和展示库仍在节点本地分置，桌面通过 Client 接入。没有为凑齐模块改动重写现有功能。详见[逐模块范围](overview.md#逐模块重构清单)与[依赖、旧路径实查](../../../openspec/changes/verify-driver-integration-boundaries/plan.md#wp1-生产入口与旧路径)。
2. **兼容保留**　公开重导出、旧工厂默认实现、旧观察者、主项和别名仍有使用者。`HarnessSessionHandle::current_binding_capabilities` 默认返回 `None`，仅当句柄能证明是当前绑定才给出结果。目录候选不能替代会话握手。旧裸实例入口受调用规则约束。测试屏障、双身份注入、计时及故障安装包只供测试。未发现仍应从生产路径移除的临时双写或重复原生调用。`harness-api` 契约规模另行评估，见 [BR-19](remaining-issues.md#br-19)。
3. **D 的范围**　八份 [tasks.md](../../../openspec/changes/) 共 100 项，已勾选 88 项，未勾选的 12 项均为集成验证或门禁。第 1～3 批和第 5、7 批各 5.1，第 4 批 6.1，第 6 批 4.1，第 8 批 4.1～4.5。未发现原定且已批准的整项产品实现空缺。仍缺总计划要求的实机归因、普通授权后接入、跨平台运行、实装及维护全流程和相应签字。原计划要求的长目录完整恢复尚未满足，按 C 保留故障。跨资源中断点未逐项取到同版证据的部分见 [BR-17](remaining-issues.md#br-17)。
4. **未纳入产品**　九类插件是职责边界。动态加载、第三方通知外发、向扩展开放正文或新增写权限均不随本轮交付。测试双注册不构成生产插件市场。Vue 替换、旧工作台清退和已冻结的真实展示库专项各自按原范围处理。

## Vue 接入清单

| 接入面 | 现有条件与关键变化 | 接线和验证重点 |
|---|---|---|
| [公共协议](../../architecture/protocol.md)和[契约源](../../../crates/protocol/src/lib.rs) | `PROTOCOL_VERSION = 1`。对比实际起点，Protocol、公开 JSON Schema、生成的 TypeScript 类型和契约客户端源码未改。内部驱动接口的新增方法未进入线缆协议 | 每条连接由所属传输完成一次 Hello/Welcome。依 `grantedScope` 与 `acceptedFeatures` 判断准入及能力，主版本由握手裁决。提醒身份不能审批或发业务命令 |
| [Rust Client](../../../crates/client/Cargo.toml) 与 [@auriga/contract-client](../../../clients/packages/contract-client/src/index.ts) | Rust Client 只新增测试依赖，沿用纯本机、纯远端和双传输入口。契约包已有类型、请求、订阅、恢复、多节点与时间线投影 | 按[统一通信入口](../../architecture/frontend/overview.md#25-后端通信统一入口)只让窗口级 `backend` 持有完整端口。复用 `SessionTransportPort` 与 `HostPlatformPort`。组件仅取得受限动作。发起时固定节点与会话，切换视图不能改变请求目的地 |
| [Tauri 主窗口](../../../clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs) 与[附着状态](../../../clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs) | 普通桌面由 Rust 附着，`desktop_bootstrap_state` 提供 `connected`、`backing`、`nodeId`、权限、能力及可选 `localHost`。分别展示桌面与宿主的产品、协议版本。Windows 在 WebView 启动前附着失败可由原生层提示 | 主窗口既有命令包括 `desktop_send_frame`、`desktop_remote_send_frame`、`desktop_reconnect_host`。对接 `auriga://server-frame`、`auriga://host-disconnected`、`auriga://close-guard-active`，卸载注销监听。不要另发首帧或使用新的系统权限。保留[窗口白名单](../../../clients/apps/desktop/src-tauri/capabilities/main.json)、内容安全策略和导航限制 |
| [订阅与恢复](../../architecture/protocol.md#客户端恢复) | Command 提交操作，Watch 覆盖全量状态，CursorStream 按代际和序号传递增量。节点可在工作台缺席时继续执行 | 重连先确认身份及授权，重订 Watch。仅按同一节点和流最后**已应用**的游标续接。代际只比较相等。`stream_reset` 清旧游标、待合并内容与过期请求结果。结果未知先核实，禁止盲重发。以 [DREG-012](../../../openspec/changes/verify-independent-extension-lifecycles/tests.md#dreg-012-独立客户端重连与工作台显式提交) 的已收 5、已应用 4 为对照 |
| [会话与驱动能力](../../architecture/backend/harness.md#驱动能力的前后端分工) | 目录能力、会话协商和已生效选项各有范围。合法部分成功会同步，非法报告整份拒收。切换、卸载、重绑、否定或迟到结果可能改变可用项 | 按节点、会话和当前有效数据渲染。区分未知、不支持、暂时失败、显式重置和未改动。模型、强度、审查、分叉、附件均不按厂商硬编码。浏览与恢复不触发额外探测或把观测值回写，保留结构化输入、交互和审批原归属 |
| [附件与展示](../../architecture/protocol.md#大载荷旁路) | `desktop_stage_ephemeral_blob` 暂存，读取与分段走受权旁路，远程走 Rust 代理。展示写入缺口、未发送和已提交是不同状态 | 取消草稿只释放仍属本主体的临时项。发送后按实际回执、租约和会话刷新决定后续状态。处理断连与过期，禁止直接打开数据库、删除正式引用或因历史缺口重发原操作 |
| [双进程与交付](../../../testing/guides/windows-node-desktop.md) | 普通 `auri-desktop` 不链接 Node。先连已有节点，仅在锁和端点条件允许时按受托路径拉起同目录 `auri`。`in-process` 须显式选用。Windows 两入口先检查维护状态 | 关窗使用已有关闭确认，和停止节点分开。锁被占、身份不符、版本不兼容时明确失败。重开核对原节点身份、会话代际和在途任务。生产资源仍为 `../dist/web`，Tauri 内置组包关闭，Windows 使用独立 `package:windows` 及 `check:package:windows` 入口 |

## 收尾核对与发布边界

- [第 8 批受测版工程证据](../../../openspec/changes/package-windows-node-desktop/plan.md#受测输入及工程验收)包含 Windows 构建、Rust 完整检查 89 组累计 2176 次通过、50 次忽略，客户端三组 21/14/8 项及各一例文档测试。现有工作台静态检查 14、单测 206、Chromium 和 WebKit 各 58 例通过。两组各 15 件 MSI 完成回读，未实装。以上均为原版本证据，含重复调用，未验证 Vue。
- 依赖准入与两项 npm 审计在受测版通过。各批公告库刷新失败和后续同版补证并列。全历史扫描仍失败，见 [BR-07](remaining-issues.md#br-07)。[Linux 客体诊断](../../../openspec/changes/package-windows-node-desktop/plan.md#linux-发行构建与桌面渲染初查)保留渲染失败，网页双内核通过不代替三平台桌面。
- 本轮回填后逐批运行 `node testing/suites/verify-suite.mjs --change <变更名>`，八批 103 例结构有效。`npm run check:spec` 通过，覆盖 8 个活动变更、1 个冻结变更、114 个归档及 13 套长期用例，543 例映射 376/376 场景。已检查 `git diff --check` 和受测版本到候选版本的实际差异。此处不新增验收签字。
- 正式发布前由[环境验证清单](remaining-issues.md#环境验证清单)回到相应变更的 `tests.md`、`plan.md` 与 `tasks.md`。缺项补齐、失败由原提出者或合规接替者核验、同一受测版必验与独立结论全部满足后，方可依[仓库流程](../../../openspec/config.yaml)办理后续交付。当前所有正式门禁状态不变。
