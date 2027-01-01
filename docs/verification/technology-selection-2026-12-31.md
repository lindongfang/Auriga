# 技术选型验证记录

状态为 Superseded。节点自包含的最新核对见 `docs/verification/workflow-orchestration-2027-01-01.md`。

日期为 2026-12-31。

## 任务等级

本任务按 L3 处理。它定义本地客户端的状态边界、节点协议、插件边界、权限边界和未来 relay 边界。

## 目标

为本地客户端 Auriga 选择轻量的 Rust 技术底座，并把远程节点、恢复和同步假设转成可执行的验证门。

## 已执行

| 检查 | 结果 | 证据 |
| --- | --- | --- |
| 用户边界修正 | PASS | Auriga 建模为薄前台，后台节点可独立部署并拥有权威数据，不再假设中央服务 |
| 读取三个架构候选 | PASS | `docs/architecture/_arena/candidate-1`、`candidate-2`、`candidate-3` |
| 独立架构审查 | SUPERSEDED | 三份候选都按服务端控制面建模，用户澄清后不再作为最终依据 |
| 选型和拓扑文档整理 | PASS | `docs/decisions/001-auriga-technology-selection.md`、`docs/architecture/auriga-topology.md` |
| 模块划分 | DEFERRED | 用户暂不满意，等待真实 Harness 垂直切片后再确定 |
| 独立节点部署边界 | PASS | `auriga-execution-host` 拥有 Harness 进程、工作区、attempt journal 和 artifact spool |
| Harness 原生边界 | PASS | 平台只管理命令、审批、生命周期、顺序和展示，原生 Prompt、上下文、工具和重试留在 Harness |
| 数据本地归属 | PASS | 会话、文件、产物和运行数据留在各自节点，前台只保存跨节点控制元数据和引用 |
| 显式配置 patch | PASS | 设计要求使用 `Unset`、`Set` 和 `Clear`，未修改字段不进入命令 payload |
| 原生会话交接 | PASS | 设计要求保存 `HarnessSessionRef`，优先使用原生 `resume`、`fork` 和 handoff |
| 缓存保护 | PASS | 设计要求保持 Harness 进程和会话存活，避免无关重启、重复探测和上下文前缀变化 |
| `npm run verify` | PASS | format、lint、typecheck、secret-scan、deps:check、test 和 build 全部通过 |
| 新增 Markdown 空白检查 | PASS | 两个新增文档没有行尾空白 |
| 真实 Harness 集成测试 | NOT RUN | 当前没有 Auriga 客户端和节点实现 |
| 远程节点连通性测试 | NOT RUN | 需要先实现独立部署的 `auriga-execution-host` 和 mTLS WebSocket |
| 故障注入和恢复测试 | NOT RUN | 需要先实现 SQLite writer task 和 fake node |
| 性能基准 | NOT RUN | 当前没有可测的任务规模、节点数量或事件延迟 |

## 结论

最终选型改为 Tauri 2 薄前台、前台跨节点编排器、各节点自己的 SQLite 和文件区、签名子进程插件以及可独立部署的 `auriga-execution-host`。前台直接用 mTLS WebSocket 连接多个节点，节点之间没有控制连接。节点断线时继续执行并缓存事件。PostgreSQL、NATS、Kafka、Redis 和公网 relay 都移到后续需求。模块划分保持待定。

当前结论是设计判断，不是运行时性能测量。SQLite 并发写入、远程断线恢复、跨平台打包和 Harness 能力差异必须在实现阶段按决策记录中的验证门复核。

## 命令记录

```text
npm run verify
结果为 PASS。format、lint、typecheck、secret-scan、deps:check、test 和 build 全部通过。

PowerShell Markdown whitespace check
结果为 PASS。两个新增文档没有行尾空白。
```

## 剩余风险

- 本地客户端对公网不可达。需要公网远程控制时必须增加 relay、VPN 或反向连接方案。
- 每个节点的 SQLite 只有一个写入者。writer task 必须成为代码结构中的硬边界。前台只保存跨节点控制元数据。
- 远程节点的工作区和产物不会自动出现在客户端，必须定义同步和引用策略。
- 客户端离线期间节点继续执行会增加对账复杂度。cursor、lease epoch 和 artifact manifest 必须一起验证。
- Harness 的暂停和恢复语义可能不一致。节点能力发现必须暴露降级行为。
- Tauri mobile 支持需要在目标设备和插件集合上单独验证。
