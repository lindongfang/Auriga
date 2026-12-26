# Auriga 产品核心竞争力与体验对标分析

> **文档状态**：产品定位、竞争力拆解与基线体检记录（整理日期：2026-12-24）。本文用于明确 Auriga 相对原生 Harness 客户端及同类工具的竞争策略、三大底线现状核查与高价值演进抓手，**不代表规划项已交付**，也不替代现行 [产品规格](../../openspec/specs/) 或 [架构决策记录](../architecture/decisions.md)。后续落地项须按 [OpenSpec 变更流程](../../openspec/config.yaml) 拆分为独立变更推进。

> 下文的现状和缺口沿用 2026-12-24 调研结论，路径已按主干更新。实施前需按当时版本复核。

## 1. 核心命题：如何真正“优于原生 Harness”

截至 2026 年底，头部 Harness 原生客户端（如 Codex CLI 的 TUI Workspace / 子代理并列 / Review、Codex Desktop App 的多会话 / Worktree / Diff 审阅以及官方 VS Code 扩展）已经相当成熟，且与 Auriga 一样直接建立在 `codex app-server` 之上。这意味着：

- **仅做“套壳聊天 + 单机 Worktree + 看 Diff”只是追平，不是竞争力**；
- **靠私改提示词、暗插流程或代理总结去显得“比原生聪明”会破坏 Prompt Cache 与原生推理上限，得不偿失**。

因此，Auriga 的核心竞争力必须建立在**两层结构**上：

1. **底线层（绝不输给原生）**：在协议能力覆盖、内核纯净度（零额外 Token 与性能损耗）和原生会话双向互通上达到与原生 **100% 等价**，消除用户切换心理负担；
2. **超越层（原生做不到或不愿做的降维打击）**：依托 [总体系统架构](../architecture/overview.md) 与 [Harness 管控原则](../architecture/backend/harness.md) 构建的跨平台控制面底座，在**多节点统一指挥、高并发与子 Agent 操控、跨平台工程可靠性、零唤醒永久快照审计、离桌私有协同与跨 Harness 同场作战**五个维度形成结构性壁垒。

---

## 2. 驱动与协议策略：双轨并行 + 开放插件，不押单一路径

### 2.1 先厘清关键事实：ACP vs 原生协议（`app-server` / RPC）的损耗边界

选择标准 ACP 还是原生 `app-server`/RPC，经常被误以为会影响大模型推理成本与速度。按分层拆解，真实影响边界如下：

| 维度 | 协议层差异是否有损耗 | 实质影响与根因 |
| --- | --- | --- |
| **模型推理 Token / Prompt Cache / 生成速度** | **无额外损耗** | 两者都是本地 stdio JSON-RPC 控制面信令，均不干预 Harness 内部 System Prompt、工具集与对话上下文（前提：严守 [Harness 管控原则](../architecture/backend/harness.md) 零覆写、零私加参数、不改写输入） |
| **本机进程资源与冷启动延迟** | **取决于进程形态** | 共享常驻守护（如 `codex app-server` 单进程复用多会话）显著优于按会话拉起独立进程；ACP 侧单连接单会话的额外开销主要在内存与冷启，不在模型侧 |
| **控制面体验与原生超集能力** | **核心差距所在** | ACP 只覆盖行业最小公约数；原生 `app-server`/RPC 才能无损承接 `turn/steer`、`thread/fork`、`thread/revert`、`review/start`、动态审批规则、精准 Token/Cache 遥测与结构化工具状态 |

### 2.2 Auriga 的分层接入矩阵（区分现状与规划）

Auriga 不把所有 Harness 强行塞进 ACP 最小公约数，也不为所有长尾工具承担全量原生维护成本，而是采用**“高频主力原生插件 + 通用 ACP 兜底 + 开放外部插件”**的组合策略：

| 轨道 | 定位 | 当前状态 | 演进方向（待排期） |
| --- | --- | --- | --- |
| **内置原生插件** | 为高频主力、且上游提供比 ACP 更丰富稳定机器协议的 Harness 吃满超集能力 | **已落地**：`codex`（原生 `codex app-server --stdio` 共享守护插件） | 持续推进主力原生矩阵：按 [Pi RPC 评估](pi-rpc-assessment.md) 复评条件推进 `pi` 原生 RPC 接入；持续跟踪 Antigravity（`agy`）上游机器接口演进（截至 2026-12，其 CLI 仅公开 `agy acp` 稳定机器入口，`agy server` 尚无公开稳定 RPC 契约，当前先以 ACP 稳态承载） |
| **标准 ACP 通用引擎** | 覆盖官方以 ACP 为唯一稳定机器接口或长尾生态的 Harness，实现低成本开箱即用 | **已落地**：标准 ACP v1/v2 通用驱动（支持 `agy`、`pi`、标准 ACP 代理等） | 保持协议兼容与无副作用单飞探测，不与原生插件静默滑轨混用 |
| **外部插件扩展** | 开放驱动扩展能力，避免主仓背负全生态适配包袱 | **基础契约演进中**：见 [ACP 驱动长期契约](../../openspec/specs/acp-driver/spec.md) | 计划以 `omp` 等作为外部插件对接标杆，验证并沉淀开放插件机制 |

### 2.3 同类方案对照与定向借鉴

以重终端 / 重 ACP 路线的开源项目（如 Tern）作为参照，Auriga 的相对优势与值得定向吸纳的亮点十分清晰：

- **Auriga 的结构性优势**：
  - 并非被迫全走 ACP 降维，主力 Harness 可走原生插件吃满超集能力；
  - 桌面端内置 **4 档过程展示密度**（`expanded / all / compact / zen`），工具详情深浅由用户按场景切换，不绑死单一路线；
  - 控制面、展示快照与安全信任底座独立成体系，支持三平台桌面工作台与多节点统一管理。
- **值得定向吸纳的两项体验标杆（规划增强）**：
  1. **跨会话 / 跨节点待介入速答交互**：多并发会话或嵌套子 Agent 触发审批/提问时，支持不切离当前主上下文的原地浮层速答（带节点强标识、完整原文核验、防误触短暂延迟与全键盘流转）；
  2. **端到端远程排障体检体验**：在现有 `auri doctor` 与前端远程配对基础上，把排障诊断细化到连通路径、TLS/SPKI 校验、推送可达性、端到端往返延迟与明确故障归因，为外部移动伴侣生态树立体验标杆。

---

## 3. 底线层核查：当前是否守住“绝不输给原生”？（以 Codex 为标杆）

*本节基于 2026-12-23 对本仓库后端、前端及上游 `openai/codex` `app-server-protocol` 源码的逐项核查结果整理。*

### 3.1 三大底线总览

| 底线层 | 当前状态 | 核心结论 |
| --- | --- | --- |
| **底线 1：协议能力零阉割、紧跟上游** | **🟡 部分守住** | 后端超集协议很扎实，但存在**工具完成后输出被占位文本覆盖**、**`session_steer` 前端未接**、**上游新反向请求/运维事件缺口** |
| **底线 2：内核纯净度 100% 等价** | **🟢 基本守住** | CI 静态护栏、零覆写与共享守护落地最稳，仅剩**按模型拆分 `effort`** 与 **观测态完整展示** 两处细节毛刺 |
| **底线 3：来去自由、零锁定** | **🟡 单向打通，双向断层** | 发现、零重放预览与接管续聊已打通，但**接管不回填历史**、**在原生 CLI 续聊回切会丢中间轮次**、`rename/unarchive` 未回写原生 |

### 3.2 底线 1：协议能力零阉割、紧跟上游

- **已守住**：
  - 后端完整对接 `thread/start|resume|list|read|delete|archive|unsubscribe`、`model/list`、`turn/start(effort)`、`turn/interrupt`、`turn/steer`、`thread/fork`、`thread/revert`（并由测试锁死严禁降级 `thread/rollback`）、`review/start`、`collabAgentToolCall` 四重校验子代理路由、动态 `availableDecisions` 审批、`item/tool/requestUserInput` 提问、`turn/plan/updated`、`turn/diff/updated`、`item/fileChange/patchUpdated` 与 `thread/tokenUsage/updated`；
  - 前端已接通 `effort` 选择、`session_fork`、`session_revert`、`session_review`、`elicitation_respond` 卡片与子代理浏览面板。
- **已核实的待补缺口**：
  1. **【P0】工具调用完成时命令与输出被占位文本覆盖**：`crates/harness-runtime/src/harness_adapter/drivers/codex/session.rs` 运行期流式追加 `CommandExecutionOutputDelta`，但 `ItemCompleted` 时对 `CommandExecution`（以及 `FileChange` / `McpToolCall` / `DynamicToolCall` / `WebSearch`）发出 `DeltaMergeMode::Replace` 覆盖为 `"终端命令 (completed)"` 等占位摘要，丢弃了协议层已解析的 `command`、`aggregated_output` 与 `exit_code`。前端 `toolPages` 分页拉取能力已就绪，需补齐后端完整投射与归档。
  2. **【P0】`session_steer` 前后端断层**：驱动、控制面与 TS 契约均已就绪并上报 `supports_steer: true`，但桌面端（`clients/apps/desktop/vue/backend/api/index.ts` 与 `actions/turn.ts`）尚未接入调用，运行中发消息目前只能排队等待回合结束，无法像原生端那样实时插话纠偏。
  3. **【P1】`initialize` 实验能力位核对**：`crates/harness-protocol/src/engines/codex_app_server/connection.rs` 与 `mux.rs` 默认发送 `experimental_api: false`，而上游 `item/tool/requestUserInput`、`item/plan/delta`、`collaborationMode/list` 等仍带实验门控，需结合实机版本核实并按需协商。
  4. **【P1】上游高频新能力追平清单**：
     - 服务端反向请求：`item/permissions/requestApproval`（动态额外权限申请）、`mcpServer/elicitation/request`（MCP Server 提问/授权）；
     - 高频会话与诊断能力：`thread/compact/start` 与 `thread/compacted` / `ContextCompaction` 展示、`skills/list`、`mcpServerStatus/list`、`account/rateLimits/read` & `updated`，以及 `model/rerouted` / `warning` / `configWarning` / `windows/worldWritableWarning` 等通知提示（当前落入未知通知被静默忽略）。

### 3.3 底线 2：内核纯净度 100% 等价

- **已守住**：
  - `crates/node/tests/harness_governance_rules.rs` 通过源码静态扫描与冷态测试锁死：最小启动参数白名单、零私加配置/提示词/权限参数、纯冷态零假模型名单、原生缺失绝不回退 ACP、方言隔离与驱动零横向导入；
  - `thread/start`、`thread/resume`、`turn/start` 严格分离观测态与显式覆写态，`approval_policy` 恒不隐式覆写；共享单进程守护、中立空 `cwd`、单会话软取消隔离均已落地。
- **已核实的细微毛刺**：
  1. **【P1】`supported_efforts` 需按模型维度拆分**：`crates/harness-runtime/src/harness_adapter/drivers/codex/config_toml.rs` 目前把 `model/list` 中全部模型支持的 `reasoning_effort` 合并为扁平并集，切换不同模型时存在暴露不支持档位的风险，应改为按模型精准映射。
  2. **【P2】观测态展示补全**：`thread/start` 已观测到原生生效的 `approval_policy` 与 `reasoning_effort`（目前仅记录 debug 日志），尚未透出到界面，用户暂无法直观看到当前会话原生审批策略。

### 3.4 底线 3：来去自由、零锁定

- **已守住**：外部会话发现（`thread/list`）、零重放只读预览（`thread/read` + 预算裁剪）、登记接管（`external_session_prompt` + `ExternalBrowser.vue`）全链路打通，且新建/续聊直接落原生 rollout，随时可回原生 CLI `resume`。
- **已核实的待补缺口**：
  1. **【P0】外部接管历史断层与双向回切失步**：`crates/node/src/app/external.rs` 在接管外部原生会话时仅绑定 `native_session_id` 并唤醒，不将既有历史轮次水合写入 `transcript.db`——导致预览后的历史在主时间线中变空；同时若用户在原生 CLI 续聊数轮后再切回 Auriga，本地缺少从原生 `thread/read` 按需补齐增量历史的能力。
  2. **【P1】外部预览工具详情偏粗**：`crates/harness-runtime/src/harness_adapter/drivers/codex/preview.rs` 同样将工具项折叠为状态占位句，需随 `session.rs` 一并补齐详情投影。
  3. **【P2】元数据回写不对称**：重命名与取消归档尚未同步调用上游 `thread/name/set` 与 `thread/unarchive`，切回原生客户端时标题与归档态不同步。

---

## 4. 超越层：Auriga 优于原生客户端的五大结构性护城河

守住底线后，Auriga 真正拉开代差的，是原生单厂商客户端受限于定位或架构**做不到、或不愿做**的五个战场：

| 核心战场 | 原生客户端（CLI / Desktop App）的固有天花板 | Auriga 已落地底座 | 持续打透方向（规划） |
| --- | --- | --- | --- |
| **1. 三平台平权 + 多节点统一指挥** | 桌面体验常偏单平台、单机绑定；跨 Windows 开发机、macOS 笔记本与无头 Linux 服务器只能靠多个 SSH 窗口割裂操作 | Win / macOS / Linux 同等交付；单一桌面工作台同时连接本机与多台无头远程节点，按节点汇总会话、跨机审阅 Diff、`/blobs` 旁路传大文件且远程零落库 | 强化多节点统一待办聚合与端到端远程连通体检 |
| **2. 高并发多会话与子 Agent 工业级操控** | 并行开多 Worktree 与嵌套子 Agent 时，易陷入找审批难、切屏丢焦点、终端刷屏过长、单会话挂死难隔离 | 整棵主子会话树共享单一 `SessionActor` 串行定序、关窗不断任务、单会话取消不株连共享守护；前端具备 4 档过程展示密度（`zen` 永不隐藏审批/提问/错误）与五区一屏联动 | 补齐**跨会话/跨节点待介入速答浮层**、Diff 选行一键带行号引用回填；结合 [Idea 模式探索](idea-mode-exploration.md) 承接“灵感 → Todo → 多独立主会话协同” |
| **3. 跨平台工程可靠性与 Windows Worktree** | Windows 下高频并发与 Worktree 回收极易遭遇文件句柄占用和孤儿进程残留 | 中立空 `cwd` 共享守护 + `thread/unsubscribe` 解绑 + 平台层 Job Object / 进程组确定性回收 + 句柄短重试 + 附件宽限回收 | 持续固化三平台真实并发与 Worktree 清理回归用例 |
| **4. 零唤醒永久本地快照与可审计控制面** | 翻查历史往往依赖拉起原生线程或解析内部日志，缺少跨工作区安全审批审计与可控离线备份 | `transcript.db` 永久本地快照实现**零进程唤醒毫秒秒开**；`control.db` 保留最小安全审批审计（记录谁在哪个端批准了什么）；`auri backup` 一致性离线备份 | 补齐工具完整输出与外部历史水合，让快照信息完整度对齐原生 |
| **5. 离桌私有协同 + 跨 Harness 同场作战** | 原生远程多绑定厂商云环境（脱离本地真实环境与私有代码）；且单厂商客户端永远只服务自家一家 Harness | 本地真实环境运行 + 零中心 Direct TLS/SPKI + HPKE 加密 `AttentionDigest` 远程提醒；同一套工作台、快捷键与审阅流纳管多家 Harness | 落地 [待规划事项](backlog.md) 的**活跃任务 Keep Awake 防休眠**；通过内置原生插件 + ACP + 外部插件实现同仓库多 Worktree 跨 Harness 并行与独立交叉审阅 |

---

## 5. 演进优先级路线图（建议拆分节奏）

> 以下按“先堵底线失血点 → 再打穿高频核心手感 → 最后放大生态壁垒”排序，具体排期与范围以对应 OpenSpec 变更定义为准。

### P0：先消除所有“体感不如原生”的硬伤
1. **Codex 工具详情与输出完整保留**：修复 `codex/session.rs` 与 `codex/preview.rs` 中工具项完成时覆盖命令原文、退出码与输出的问题，接入现有 `toolPages` 分页与结构化展示。
2. **前端接入 `session_steer`**：在 `ComposerDock` 与会话输入动作中提供活跃回合“实时插话纠偏（Steer）”与“排队发送（Queue）”的清晰交互。
3. **外部接管与双向回切历史同步**：支持在外部会话接管及按需同步时，基于 `thread/read` 将原生已有轮次只读水合/增量补齐至 `transcript.db`。

### P1：打磨“高于原生一个世代”的招牌操控体验
1. **跨会话 / 跨节点待介入速答浮层**：不切离当前上下文完成跨节点审批/提问处理（节点强标识 + 完整原文 + 短暂防误触门禁 + 全键盘流转）。
2. **审阅回填闭环**：巩固单回合文件变更 → 右侧 `code-review` → 选行一键带路径/行号引用提问的零阻力交互。
3. **Codex 上游新能力与模型维度对齐**：补齐 `item/permissions/requestApproval`、`mcpServer/elicitation/request`、`thread/compact/start`、`skills/list`、`mcpServerStatus/list`、`account/rateLimits/*`、`model/rerouted`/告警通知，以及按模型拆分 `supported_efforts` 和实机核对 `experimental_api`。
4. **离桌不断链与排障闭环**：推进 [待规划事项](backlog.md) 的三平台 Keep Awake 防休眠守卫，细化 `auri doctor` 远程端到端连通与推送诊断。

### P2：扩张多 Harness 与复杂任务协同壁垒
1. **驱动生态矩阵完善**：推进主力原生插件矩阵（按复评条件评估 `pi` 原生 RPC、持续跟踪 `agy` 机器接口）并基于 `harness-api` 打造 `omp` 外部插件范例。
2. **原生元数据双向同步**：补齐 `thread/name/set`、`thread/unarchive` 回写，以及观测态 `approval_policy` 界面展示。
3. **上层多会话任务协同**：与 [Idea 模式与多会话协同探索](idea-mode-exploration.md) 衔接，把“跨 Harness 并行实现 + 剥离作者推理的独立交叉审查”落成轻快日常工作流。

---

## 6. 竞争红线（绝不做的事）

无论功能如何演进，以下四条红线不可触碰（同时受 [Harness 管控原则](../architecture/backend/harness.md) 与 [安全模型](../architecture/security.md) 约束）：

1. **绝不污染内核推理**：不私改 System Prompt、不私加非协议入口 CLI 调优参数、不破坏原生 Prompt Cache。
2. **绝不假恢复、不盲重试**：不把 `transcript.db` 展示快照拼回提示词冒充原生恢复，不自动重发有外部副作用的输入。
3. **绝不牺牲安全换便利**：不代用户自动盲批权限、不弱化远程 TLS/SPKI 与设备信任边界、不把私密代码和提示词经由第三方中心服务器中转。
4. **绝不重型化失焦**：不把桌面控制面做成重型知识库、重型看板或黑盒自动编排状态机，始终保持轻量、确定、人机权责清晰的驾驶舱手感。
