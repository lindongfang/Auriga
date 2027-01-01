# 003 节点自包含运行时决策

状态为 Draft。

## 背景

Auriga 的定位是面向多节点的 AI Harness 控制与编排工作台。客户端（桌面、Web 网页端与手机 Web/PWA）可以同时连接多个独立的后台节点，用户在选定节点上：
1. 阶段 1（V0.1）：直接与节点上的 Harness（Codex CLI / Pi）对话并处理远程多步骤工具审批；
2. 阶段 2（V0.2）：组织同一节点内的多 Harness 委派与有序群聊；
3. 阶段 3（V0.3）：定义、运行和监督结构化任务流程，并支持在审批/失败点切入底层会话对话纠偏。

此前 [002 流程编排架构决策](002-workflow-orchestration.md)（已 `Superseded`）将编排放到节点之外的中央控制面并引入 `auriga-execution-host`，扩大了范围。后续进一步按三阶段需求完成了模块裁剪与统一插件 SPI 底架演进（详见 [004 架构裁剪与模块边界决策](004-architecture-pruning-and-boundaries.md) 与 [005 统一插件 SPI、对等内置插件与节点四层底架决策](005-plugin-spi-and-node-kernel.md)）。

## 决策

### 1. 每个后台节点是完整的自包含后端制品（`auriga-node`）

无头与一体部署统一由单个二进制 `auriga-node` 承载（首版面向 Windows，后续经 `auriga-platform` 扩展 Linux/macOS）。它在同一进程内按四层正交架构装配：

```text
auriga-node
├── bootstrap/                  # 唯一组合根与重启恢复编排器（唯一允许静态装配内置插件）
├── gateway/                    # 节点唯一对外入口：配对双凭证与 ws-ticket 鉴权、受控 CORS、HTTP API、WS cursor、可选内嵌 Web/PWA
├── domains/
│   ├── direct/                 # [阶段 1] 直接对话与原生会话接管
│   ├── collaboration/          # [阶段 2 增量，一期不建] GroupRoom、room_sequence 有序消息总线、防死循环护栏
│   └── workflow/               # [阶段 3 增量，一期不建] WorkflowTemplate、TaskPlan、WorkflowRun、DAG、Loop 与 Checkpoint
├── kernel/                     # [阶段 1 建齐，三阶段共用]
│   ├── store/                  # 唯一允许 rusqlite：SQLite WAL 单写入者 WriteTx、幂等与恢复端口
│   ├── events/                 # 复合游标 (node_boot_id, node_sequence) 定序与双分区有界环形缓冲
│   ├── workspace/              # opaque workspace_id 白名单、Git diff 与 Git Worktree 回收台账
│   ├── runtime/                # PluginHost 节点门面与观察者计数
│   ├── session/                # ManagedSession、Turn/Lease、SessionControlMode、SessionOwnerHook
│   └── approval/               # 独立 4-Scope 幂等审批引擎与阶段 3 纠偏防撞锁
├── auriga-harness              # 零品牌逻辑通用插件宿主（PluginHost + GuardedPlugin + 外部子进程桥）
├── crates/plugins/{codex,pi}   # 对等独立内置官方插件（仅依赖 auriga-plugin-spi + auriga-platform）
├── auriga-plugin-spi           # 零 tokio 纯契约单一真相源与严格 LF 切帧器
└── auriga-platform             # 唯一 OS FFI / unsafe 隔离层（Windows Job Object、AF_UNIX IPC、路径守卫、密钥）
```

`auriga-node::gateway` 是该节点对外的唯一入口；业务模块与内核底座严禁暴露或依赖 HTTP/Axum 类型。

### 2. 三阶段共享同一 `ManagedSession` 与单节点绑定原则

- 直接对话（`direct`）、群聊成员（`group_member`）和流程步骤（`workflow_step`）在节点内统一映射为 `ManagedSession`。
- 每个会话、群聊和流程实例在创建时绑定唯一 `node_id`，其所有回合、审批、工作树和产物均留在所属节点。节点之间无控制连接，不跨节点传递消息、DAG、上下文或产物。
- 未来若确有跨节点迁移需求，仅新增显式 export / import / handoff 合同，不改变节点自包含核心模型。

### 3. 数据所有权红线（Harness 存正文，Auriga 只存最小控制元数据）

| 数据类别 | 权威所有者 | 归属规则 |
| --- | --- | --- |
| 对话正文、Prompt、上下文压缩、工具原始上下文与原生缓存 | **目标节点的 Harness 原生存储** | **严禁复制到 `node.db`**；按需通过驱动原生接口回源投影，保障终端 CLI ↔ Auriga 无感切换 |
| 实时流式输出（token delta、思考流、实时命令输出块） | **运行期瞬时流** | 不写 `node.db`，仅留节点内存有界环形缓冲推送 WebSocket 事件流；长离线超窗后按原生历史回源拉齐 |
| 节点配置、授权工作区白名单、配对设备及刷新凭证哈希 | 目标节点 `store` (`node.db`) | 节点单写入者维护，支持按设备一键吊销 |
| `ManagedSession` 索引、`Turn` 生命周期、`ApprovalRequest` 与审计、控制面事件 journal、阶段 2 群聊路由元数据、阶段 3 流程模板/计划/运行与检查点索引 | 目标节点 `store` (`node.db`) | 控制面唯一事实源，重启后驱动诚实恢复 |
| 完整工具日志、大 diff、检查点内容与产物原文件 | 目标节点本地文件区 / 工作区 Git | 数据库仅存引用，前端按需经 HTTP GET 获取 |
| 多节点目录、当前活动节点、设备刷新凭证引用、前端视图缓存与草稿 | `auriga-client` 与前端 | 不拥有任务事实；按 `node_id` 严格隔离 |

### 4. 断线、外部续聊与节点重启诚实语义

- **复合游标与断线补帧**：实时事件游标采用 **`(node_boot_id, node_sequence)`**（节点每次启动生成新 `node_boot_id`）。客户端断线期间节点与 Harness 继续执行，中途触发的审批持久化挂起在 `ApprovalQueue`；短断线且 `node_boot_id` 未变、未超出内存缓冲窗口时按序号无缝补帧；若 `node_boot_id` 变化或超窗，节点下发显式 `RESET_REQUIRED` 信号，触发客户端拉取最新控制快照并按需向 Harness 原生历史回源拉齐。
- **终端外部续聊同步**：Codex 通过共享官方 `app-server daemon` 实时广播终端对话；Pi 对前端当前订阅查看的 `.jsonl` 文件提供按需轻量文件监听（变更时推送 `session_external_updated`），并在打开会话/重连同步时以 `stat(mtime, size)` 兜底校验。
- **节点进程重启/崩溃**：通过 `auriga-platform` Job Object 清理 Auriga 独占子进程树（官方共享 Codex daemon 独立托管不连坐），启动恢复循环将重启前仍处于 `running` / `waiting_approval` / `waiting_input` 的回合诚实标记为 `interrupted` 并递增 `lease_epoch` 使旧未决审批失效；`node.db` 内的 Worktree 回收台账继续推进未完成的 `pending_cleanup` 目录清理；用户可基于 Harness 原生 `resume` 续接上下文。

### 5. 部署形态自由组合

- **前后端一体部署（默认）**：`auriga-node` 内嵌或通过 `--web-dir` 挂载纯净 Web/PWA 构建产物（`apps/web`），单进程即提供 Control API 与 Web/手机端。
- **后端纯无头自部署**：`auriga-node --no-web` 关闭内置静态页，仅暴露 HTTP Control API 与 WebSocket 事件流。
- **桌面端**：`apps/desktop`（Tauri 2 薄壳，含桌面专用前端产物）可选携带本机 `auriga-node` sidecar，也可纯远程连接多台节点。

## 影响

- 废弃独立 `auriga-execution-host`、`auriga-server` 及过早拆分的 `auriga-gateway` / `auriga-orchestrator` / `auriga-scheduler` 独立 crate。
- 全部三阶段需求统一收敛到 `auriga-node` 单节点模型与 `ManagedSession` 底座上增量演进。
- 详细裁剪依据、统一插件 SPI、节点四层边界与未来拆包触发条件见 [004 架构裁剪与模块边界决策](004-architecture-pruning-and-boundaries.md) 与 [005 统一插件 SPI、对等内置插件与节点四层底架决策](005-plugin-spi-and-node-kernel.md)。
