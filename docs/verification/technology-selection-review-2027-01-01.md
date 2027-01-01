# 技术选型审查记录

状态为 Draft。

## 目标

审查 Auriga 以 Rust 为核心的技术选型，判断当前组合是否适合多节点任务编排、远程监督、Harness 插件和任务恢复，并记录需要调整的边界。

## 范围和结论

本次按 L3 设计审查处理。结论是 Rust 继续作为 `auriga-node` 的核心实现。首发组合需要收紧为以下边界。

| 范围 | 首发建议 | 判断 |
| --- | --- | --- |
| 节点运行时 | Rust stable、Tokio、Axum | 保留。适合长驻进程、并发 I/O、进程监督和单二进制部署 |
| 前端 | React、TypeScript、Vite | 保留。流程图、日志、终端、审批和多窗格工作台更适合 Web 技术栈 |
| 桌面端 | Tauri 2 | 保留。桌面端可携带本机 `auriga-node` sidecar |
| 移动端 | PWA 先行，Tauri mobile 通过真机切片验证 | 调整。移动端先做远程控制面，不把节点进程放入手机 |
| 控制协议 | HTTPS JSON 命令，SSE 或带 cursor 的 WSS 事件流 | 调整。Web/PWA/移动端不把 mTLS 作为唯一认证路径 |
| 节点存储 | SQLite WAL、单写入者、文件区和 Blob 引用 | 保留。`rusqlite` 只能在专用 writer task 或 blocking 线程中使用 |
| Harness 插件 | 签名子进程、stdio JSON-RPC、受限权限 | 保留。签名不等于沙箱，必须增加运行时限制 |
| 不可信扩展 | 可选 Wasmtime/WASI Component | 后置。只给能力受限的纯扩展逻辑，不替代需要 TTY、进程或本地 SDK 的 Harness |
| 消息系统 | 首版不引入 Kafka、NATS、Redis | 保留。出现跨节点交付或独立消费者后再引入 |
| 数据库升级 | 触发后迁移 PostgreSQL | 后置。触发条件包括多副本、高可用、多租户共享事实或实测写入瓶颈 |

## 关键修正

### Web/PWA 连接

浏览器 WebSocket API 不能由页面脚本任意提供客户端证书，也不支持通过构造器设置任意握手头。浏览器可以使用系统或企业策略安装的证书，但这不适合作为跨平台产品的默认配对体验。

建议把命令和事件分开。命令使用 HTTPS JSON，并以短期 token、设备配对或 OIDC 保护。事件使用 SSE 或 WSS，并通过 cursor 重放。桌面原生客户端和节点之间可以继续支持 mTLS。公网远程访问若属于首发范围，需要增加只负责连接和认证的 relay 或反向连接。relay 不拥有流程事实。

### SQLite 写入边界

SQLite WAL 允许读写并行，但同一时刻仍只有一个 writer。WAL 也不适用于网络文件系统。所有 command inbox、journal append、projection、outbox 和 lease 更新应经过一个 writer task，并在同一事务中提交。日志、转录和产物放在本地文件区，数据库只保存引用、索引和状态事实。

### 插件信任边界

签名子进程可以验证来源，不能限制插件对节点账户、环境变量、工作区和网络的访问。插件启动策略需要显式的环境变量白名单、argv 约束、工作区 scope、资源上限、超时、心跳、进程组清理和平台沙箱。Unix、Windows 和 macOS 需要分别验证进程树终止与权限限制。

### Harness 生命周期

`pause`、`resume`、`cancel`、`fork` 和 `handoff` 在不同 Harness 中没有统一语义。能力合同应使用有语义的枚举和结果记录，例如协作暂停、检查点恢复、强制终止和不支持。运行状态机保存请求、确认、超时和最终结果，不能只保存布尔能力。

### 多 Harness 群聊

产品需求要求平台管理消息有序传递、任务分工和过程监控。平台应拥有显式的 `CollaborationMessage`、`WorkItem`、`RouteDecision`、投递序号、ack、幂等键和权限范围。Harness 仍拥有自己的 prompt、上下文和内部重试。两层边界需要在需求文件中明确，否则“平台负责编排”和“Harness 自己管理协作”会互相冲突。

## 方案比较

| 方案 | 优点 | 代价 | 判断 |
| --- | --- | --- | --- |
| Rust 节点、React/TypeScript 前端、Tauri 桌面、SQLite、本地插件 | 单一节点语言、静态制品、进程和文件边界清晰、适合 local-first | Rust 异步和跨平台进程语义需要较强工程约束 | 推荐 |
| Go 节点、React/Tauri Rust 壳 | 网络服务开发成本较低，进程生态成熟 | 节点和桌面壳形成双语言边界，平台能力与共享类型需要额外 IPC | 只有团队 Go 经验明显更强或控制面先于本地节点时考虑 |
| TypeScript 全栈、Electron 或 Capacitor | 迭代快，类型可共享 | 长任务恢复、进程资源限制、单二进制分发和桌面安全边界更复杂 | 不建议作为节点核心 |

## 首个垂直切片

先实现一个 `auriga-node` 进程和一个真实 Harness。切片必须覆盖以下行为。

1. stdio JSON-RPC 的 fake Harness 和一个真实 Harness 适配器
2. 静态 DAG、fan-out、join、一次重试和一个审批点
3. 一个 SQLite writer task，所有状态和事件经过同一入口
4. command idempotency、lease epoch fencing 和事件 cursor 重放
5. 前端断线、节点重启和重复事件的恢复
6. Web/PWA、Tauri desktop 和移动浏览器的连接与认证矩阵
7. 进程树取消、超时、心跳丢失、stdout 污染和大事件背压
8. 工作区隔离、插件越权访问、密钥泄露和网络访问的负向测试

## 验证结果

| 检查 | 结果 | 说明 |
| --- | --- | --- |
| `npm run verify` | PASS | Node.js 初始化项目的格式、Lint、类型、密钥、依赖、测试和构建全部通过 |
| Rust workspace | NOT RUN | 当前仓库没有 Cargo workspace、Rust crate 或节点进程 |
| 真实 Harness 集成 | NOT RUN | 当前没有 Harness 适配器 |
| SQLite 恢复和故障注入 | NOT RUN | 当前没有 writer task、journal 或恢复循环 |
| 浏览器和移动端连接矩阵 | NOT RUN | 当前没有 Gateway、认证流程或移动制品 |
| 性能基准 | NOT RUN | 当前没有可测的运行规模、事件速率和延迟目标 |

## 依据

- [Tokio 官方文档](https://tokio.rs/tokio/tutorial)
- [Axum 文档](https://docs.rs/axum/latest/axum/)
- [SQLite WAL 文档](https://www.sqlite.org/wal.html)
- [Tauri 2 官方说明](https://v2.tauri.app/blog/tauri-20/)
- [Tauri 移动插件开发文档](https://v2.tauri.app/develop/plugins/develop-mobile/)
- [MDN WebSocket API](https://developer.mozilla.org/en-US/docs/Web/API/WebSocket)
- [WebAssembly Component Model WIT](https://component-model.bytecodealliance.org/design/wit.html)

## 当前判断

这是设计审查结论，不是运行时性能结论。当前最优路径是保留 Rust 节点和 SQLite local-first，把浏览器认证、移动端交付、插件沙箱和单写入者恢复作为首个垂直切片的硬验收项。没有这些验证前，不能把现有 Node.js 门禁结果描述为 Rust 技术选型已验证。
