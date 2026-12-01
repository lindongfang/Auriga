# 架构决策记录（ADR）

本文按时间顺序记录 Auriga 已确认的架构决策。每条记录说明背景、决策、影响与状态；产品行为规则仍以 `openspec/specs/` 为权威，总体结构见 [总体系统架构](overview.md)，排期见 [能力地图与同步路线图](capability-map.md)。

约定：

- 新的架构级决策（模块边界、数据权威、协议语义、安全边界、里程碑顺序）先在此登记，再修改对应架构文档；实现细节放在对应 OpenSpec 变更的设计文档中。
- 状态取值：`提议`、`已采纳`、`已实现`、`已取代（由 ADR-xxxx 取代）`。
- 已有记录不改写结论；决策变化时新增记录并把旧记录标为已取代。

## ADR-0001 远程权限范围以信任账本为准，准入统一经 `TrustGate`

- **状态**：已实现（2026-12-02）
- **背景**：原远程窄端口按对端在 `Hello` 中自报的 `clientKind` 决定权限范围，且控制面没有从“认证证明”到 `ConnectionGrant` 的公开入口。
- **决策**：`control-plane::trust::TrustGate` 为唯一准入入口；本机连接比对平台读取的对端操作系统用户与节点所有者，远程连接按配对登记确定角色并核验设备签名，`clientKind` 只做交叉校验；撤销或重新配对推进认证代际，使既有授权失效。设备签名密码学实现落地前，远程准入失败关闭。
- **影响**：`remote-gateway` 的 `RemoteBackend` 只负责 `authenticate(Hello, DeviceAssertion)` 并返回不透明会话句柄；`platform` 的对端凭据核验结果以 `LocalPeerEvidence` 交给控制面。

## ADR-0002 路线图按纵向切片推进，远程接入后移

- **状态**：已采纳（2026-12-02）
- **背景**：原路线图按层推进（平台与存储 → 控制面与远程网关 → 桌面），第一个端到端闭环要到第二个里程碑末尾才出现；远程网关与推送服务的外部消费方尚未启动。
- **决策**：Milestone 1 交付三平台 CLI 单会话端到端闭环；Milestone 2 完整本机控制面；Milestone 3 桌面工作台；远程接入、推送与协议探针宿主移至 Milestone 4，由外部项目启动触发。桌面拓扑（双模式或始终附着守护进程）由并行的 Tauri 原型验证后决定。
- **影响**：Milestone 1 设计必须先定案 Harness 进程与连接复用粒度、续传数据源（`SessionActor` 有界回放环优先）、`control.db` 单写线程批量提交模型与快照合并落盘窗口。

## ADR-0003 时间线代际改为宿主级不透明令牌，取消预写代际租约

- **状态**：已实现（2026-12-02）
- **背景**：原方案要求启用新 `generation` 前先写入 `control.db` 的 `max_allocated_generation`，造成 `control.db` 与 `transcript.db` 的跨库时序耦合；而代际在客户端与恢复逻辑中只做相等比较。
- **决策**：`generation` 改为与 `controlEpoch` 同构的不透明令牌（宿主启动随机标识 + 运行期全局单调计数），由宿主级分配器签发；快照存在、干净关闭且无写入缺口时沿用原代际，否则分配新代际。`control-plane` 通过 `snapshot` 端口读取恢复依据，不再依赖 `transcript`。
- **影响**：代际失去可比较大小的语义（调试时不能直接看出先后）；宿主启动标识必须取自操作系统随机源（Milestone 1 由 `platform` 提供）；线上 `generation` 为字符串，TypeScript 类型为 `TimelineGenerationToken`。
