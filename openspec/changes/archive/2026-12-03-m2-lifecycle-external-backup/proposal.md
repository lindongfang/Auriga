# Proposal

## Why

Milestone 1 与 Milestone 2 前两期切片（M2-1、M2-2）已交付单会话闭环、多端免顶号并发协同、严格审批、两级幂等与主子会话树侧表分页，但仍缺少人工会话连续空闲自动释放底层进程与无感恢复、外部原生会话只读浏览与自动登记恢复、会话归档与级联硬删除以及 `auri backup` 一致性备份与隔离恢复，Milestone 2 质量基线也尚未完成“每活跃主会话额外宿主内存 ≤ 5 MB”与“3600s 空闲卸载与无感恢复”实测验收。本变更一次性补齐上述能力并完成 Milestone 2 全部收口。

## Success Criteria

- SC1：人工交互主会话连续无运行、无待决审批且无排队输入达到配置阈值（默认 `3600s`，配置 `0` 可关闭）后，宿主静默关闭底层受管进程组并清理干净脏标卸载内存 `SessionActor`；再次发送提示词或重连时透明调用 `session/resume` 唤醒原会话，保持时间线代际与轮次连续，且空闲定时与并发唤醒之间无 TOCTOU 竞争误杀。
- SC2：支持通过标准 ACP `session/list` 与只读 `session/load` 零副作用浏览外部原生会话列表与内容摘要（绝不提前写入 `control.db` 或 `transcript.db`，且在返回后即时回收临时连接子进程树）；仅当用户向外部原生会话发起提示或显式恢复时在 `control.db` 自动登记工作区与会话记录并沿用 `session/resume` 接入；对不支持的 ACP 方法明确返回能力不支持错误。
- SC3：支持会话归档/取消归档（隐藏或显示于默认会话列表，零进程拉起）以及彻底硬删除：停用在线 `SessionActor` 并回收受管进程组，向活跃 `CursorStream` 订阅者下发 `SubscriptionClosed(SessionDeleted)`，严格排空 FIFO 写队列后硬删除 `transcript.db` 时间线/子表/磁盘 `blobs/` 并执行增量空间回收，从 `control.db` 删除会话记录（保留脱敏最小审计 `approval_audit`），并尽力调用原生 `session/delete`；支持 `session_list` 查询已登记会话列表。
- SC4：落地 `control.db` v3 → v4 只前进版本迁移（新增持久化节点身份表 `node_identity`、可信设备表 `paired_devices` 及外部原生会话唯一索引），并交付 `auri backup create | verify | restore`：备份包仅打包 `control.db` 排除 `transcript.db` 与 `blobs/`；宿主运行期经本机 `LocalAdmin` RPC 在线热备，离线持目录锁导出；恢复强制要求交互式终端真人输入精确口令确认（物理无 `--yes` 绕过后门，非交互终端无条件拒绝）；按 ADR-0016 区分同机密钥匹配保留原节点身份与配对表，以及跨机或原密钥缺失时自动重置新节点身份并清空旧 `paired_devices`。
- SC5：保持 7-Crate 工作区零新增第三方依赖及全部单向依赖/四层目录门禁通过；更新 `auriga-contract` 强类型指令契约、`wire_samples.json` 与 `ts-rs` 同步 `contract.ts`，保持 `@auriga/contract-client` 严格 TypeScript 编译与边界门禁全绿。
- SC6：在 Release 模式下完成 Milestone 2 剩余质量基线首次实测验收：每活跃主会话额外宿主内存 ≤ `5 MB`（`PV7` 串行采样多活跃会话 RSS 增量均摊验证）、`3600s` 默认策略与缩时空闲卸载无感恢复验证通过，全链路日志与诊断脱敏零泄漏。

## What Changes

- 扩展 `auriga-contract`：新增 `session_list`、`session_archive`、`session_delete_hard`、`external_sessions_list`、`external_session_preview`、`external_session_prompt`、`host_backup_create` 共 7 个强类型指令与响应模型；为 `SessionSummary` 增补前向兼容字段 `archived: bool`；更新线上样本回归与 TypeScript 契约生成。
- 扩展 `auriga-harness-driver`：新增标准 ACP `session/list` 与 `session/delete` 无损 JSON-RPC 载荷编解码及调用方法，保持 `-32601` 精确映射 `CapabilityUnsupported`。
- 扩展 `auriga-transcript`：在 `TranscriptWatermark` 中补充基于持久化最大轮次计算的 `next_turn_index`，供干净唤醒恢复续接轮次索引而不发生条目键碰撞。
- 扩展 `auriga-control-plane`：扩展 `ControlStore`、`HarnessPort`、`SnapshotWatermark` 与 `SnapshotWriteSink::delete_session_hard`；在 `SessionHub` 落地两阶段防 TOCTOU 空闲定时卸载、原代际续轮次透明唤醒、外部原生会话自动登记恢复及彻底硬删除广播 `SessionStreamEvent::Deleted`；在 `ControlPlaneApp` 与 `domain::ops` 完成 7 项新指令编排与持久化/瞬态分级。
- 扩展 `auriga-host`：升级 `SqliteControlStore` 至 v4（只前进迁移 `node_identity`、`paired_devices` 及原生会话索引，新增在线一致性导出）；在 `HostSnapshotWriteAdapter` FIFO 队列中序列化 `delete_session_hard`；在 `HostHarnessAdapter` 实现短生命周期外部列表/预览/原生删除并确保进程树归零；落地 `crates/host/src/backup.rs` 与 `auri backup create | verify | restore`；增设每活跃会话内存与空闲卸载 Release 基准测试。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `client-protocol`: 新增会话列表、归档、彻底硬删除、外部原生会话浏览/预览/自动登记提示、宿主在线备份 7 类强类型指令及 `SessionSummary.archived` 前向兼容字段，同步 TypeScript 契约。
- `acp-driver`: 扩展标准 ACP `session/list` 与 `session/delete` 无损协议编解码及调用方法，严格透传方法不支持错误。
- `session-transcript`: 展示快照恢复水位补充 `next_turn_index` 供唤醒续接轮次而不碰撞。
- `control-store`: 升级 `control.db` 至结构版本 v4（只前进迁移新增 `node_identity`、`paired_devices` 与外部原生会话唯一索引），并补齐会话归档、硬删除、原生标识检索、在线备份与节点身份重置端口及纯内存参考实现语义。
- `session-execution`: 新增人工交互会话默认 `3600s`（`0` 可关）防 TOCTOU 空闲静默卸载与透明 `session/resume` 唤醒、外部原生会话零副作用只读浏览与发消息自动登记恢复、会话归档/级联硬删除及 `SubscriptionClosed(SessionDeleted)` 下发，完成每活跃主会话额外宿主内存 ≤ 5 MB 基线验收。
- `host-daemon`: 交付 `auri backup create | verify | restore` 一致性备份（仅打包 `control.db` 排除 `transcript.db`）与隔离恢复（运行期走在线热备、离线持目录锁、非交互终端拒绝恢复、同机保配对与跨机重置节点身份清空旧配对表）。

## Impact

- Rust 工作区受影响包：`crates/contract`、`crates/harness-driver`、`crates/transcript`、`crates/control-plane`、`crates/host`（含 `auri` CLI 二进制与 `crates/host/tests/`）。
- 前端工作区受影响包：`clients/packages/contract-client`（`contract.ts` 与命令映射断言）。
- 长期规格与测试套件：`openspec/specs/` 与 `testing/suites/` 下对应的 6 个能力域将在变更归档时同步更新。
- 第三方依赖：无任何新增 Cargo 或 NPM 依赖。

## Exploration

- 用户已明确指示“开始推动 M2-3”，并按 `docs/roadmap.md`、`docs/architecture/{decisions,operations,protocol,security,platform}.md` 收口 Milestone 2 全部剩余能力。
- 关键设计依据已在仓库权威文档定案：
  1. 空闲卸载与取消 `session.import` 向导、取消 50 会话上限与 `30天/10GiB` 淘汰的决策以 ADR-0017 为准（默认 `3600s`，`0` 关闭）；
  2. 一致性备份与跨机/密钥丢失后重生成节点身份并清空 `paired_devices` 的恢复语义以 ADR-0016 为准，且备份默认排除 `transcript.db` 与 `blobs/`；
  3. 硬件密钥保管（TPM/CNG/Secure Enclave）属于 Milestone 4 交付范围，本变更在宿主数据目录维护独立的 `node_key.anchor` 锚点文件作为可替代接口前置校验本机身份连续性，不提前引入 Milestone 4 硬件加密依赖。
- 术语复核：严格遵循 `docs/glossary.md` 中“根主会话 / 原生会话 / 归档 / 彻底删除 / 展示快照库 / 控制面库”术语定义。
