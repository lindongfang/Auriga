# 节点自包含流程编排核对记录

日期为 2027-01-01。

## 任务等级

本任务按 L3 处理。它调整节点部署边界、流程状态所有权、前端多节点接入和 Harness 执行边界。

## 读取内容

- `docs/requirements/README.md`
- `docs/requirements/001-workflow-orchestration.md`
- `docs/decisions/001-auriga-technology-selection.md`
- `docs/decisions/003-node-owned-orchestration.md`
- `docs/architecture/auriga-architecture.md`
- `docs/architecture/auriga-backend.md`
- `docs/architecture/auriga-crate-boundaries.md`
- `docs/architecture/auriga-frontend-backend.md`
- `docs/architecture/auriga-frontend-modules.md`
- `docs/architecture/auriga-local-first.md`
- `docs/architecture/auriga-module-boundaries.md`
- `docs/architecture/auriga-topology.md`
- `docs/architecture/auriga-workflow-orchestration.md`

## 已执行

| 检查 | 结果 | 证据 |
| --- | --- | --- |
| 需求范围 | PASS | 前端多节点接入、选择节点编排、节点运行和监控已写入 `001-workflow-orchestration.md` |
| 节点边界 | PASS | 每个 `auriga-node` 都包含 Gateway、Orchestrator、Scheduler、Harness、Workspace 和存储 |
| 多节点接入 | PASS | `auriga-client` 维护多个节点连接、活动节点、订阅和缓存隔离 |
| 流程所有权 | PASS | WorkflowTemplate、TaskPlan、WorkflowRun、WorkItem、Attempt 和事件事实保存在目标节点 |
| 单节点运行 | PASS | `WorkflowRun.node_id` 在创建时确定，所有 WorkItem 和 Attempt 继承该绑定 |
| 节点隔离 | PASS | 节点之间没有 DAG、任务命令、上下文或产物传递 |
| Harness 边界 | PASS | `auriga-harness` 负责节点内插件、session、原生协议和用量事实 |
| 执行宿主收敛 | PASS | `auriga-execution-host` 降级为 `auriga-node` 内部 `execution-runtime`，不再是独立制品 |
| 部署形态 | PASS | 保留 `auriga-desktop` 和 `auriga-node` 两种制品，移除中央 `auriga-server` |
| 技术栈 | PASS | Rust、Tokio、React、Tauri 2、SQLite WAL、mTLS WebSocket、Serde JSON 和 stdio JSON-RPC 保持 |
| 文档空白检查 | PASS | 29 个 Markdown 文件无行尾空白 |
| `npm run verify` | PASS | format、lint、typecheck、secret-scan、deps:check、test 和 build 全部通过 |
| 真实 Harness 集成测试 | NOT RUN | 当前没有 Auriga 客户端、节点或 Harness 实现 |
| 节点重启恢复测试 | NOT RUN | 需要实现节点 writer、journal、lease 和 fake Harness |

## 结论

之前的设计把多节点接入误解为跨节点流程，属于范围扩大。当前架构已修正为节点自包含模型。前端只负责多节点连接、节点切换、流程编辑、命令提交和监督展示。每个节点独立拥有流程编排、Harness 和本地数据。

## 剩余风险

- 每个节点的 SQLite 需要单写入者、事务边界和重启恢复实现
- 多节点连接的设备授权、证书撤销和远程网络路径尚未实现
- 当前没有跨节点迁移能力，未来需要时应单独设计 export、import 或 handoff 合同
- Web、PWA 和移动端的断线通知和敏感操作确认需要单独验证

## 命令记录

```text
npm run verify
结果为 PASS。format、lint、typecheck、secret-scan、deps:check、test 和 build 全部通过。
```
