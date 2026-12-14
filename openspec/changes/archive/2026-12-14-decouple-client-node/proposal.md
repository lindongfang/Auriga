# Proposal

## Why

Node 为同包管理命令和宿主工具链接了完整 Client，使无头服务与客户端传输选型相互牵制。先解除这条依赖，后续才能独立检查节点内部合包的影响。

## Success Criteria

> 先推进第 2 步 Client 与 Node 解耦，覆盖同包 auri CLI、HostPaths、日志与密钥、附件旁路和 blob_read、传输特性与独立最小构建、生产依赖闭包门禁。

- SC1 三平台检查 Node（含同包 auri）与 Client 普通依赖传递闭包互不可达，Client 不含两个存储包。独立验证无头构建、测试依赖与特性合并。
- SC2 工作区外关闭默认特性分别构建 local、remote 和组合消费者。纯本机无客户端 TLS、WebSocket 栈，纯远程无本机附着和宿主布局，原 native 使用方有迁移路径。
- SC3 同一隔离根下桌面与 CLI 附着同一节点，只有 Node 管理宿主布局与锁。指纹展示、日志初始化与脱敏、密钥策略及 keyvault 导出保持兼容。
- SC4 确认 blob_read 编译归属并清除死副本。本机上传、分段读取、限额、超时与断开清理保持有效，远程附件保留鉴权与范围语义。
- SC5 桌面通过 Client 完成本机和远程每条连接一次握手，按节点隔离请求和订阅，断线从已应用位置恢复，未确认命令不重发。验证远程连接、附件和重连后清退冗余网络依赖。

保留协议、权限、业务与数据权威，两个存储包独立。排除 Desktop 目录迁移、Node 内部合包、双库优化、Harness 联合重构、回执与展示历史模型、Vue 功能及飞书或 App 接入。

## What Changes

- 让同包 CLI 仅组合协议和平台本机通信原语，剥离 Node 对 Client 工具与附件实现的引用。
- 拆分客户端传输特性，迁移桌面调用，补充独立构建和反向依赖回归检查。
- **BREAKING** 仓库内使用 Client 宿主布局字段的 Rust 调用方须同步迁移，保留 native 特性兼容入口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `host-platform` 将共享宿主布局调整为 Node 负责布局，附着端按相同系统根发现端点。

## Impact

涉及 crates 下 client、node、desktop、platform、protocol 的模块边界、Cargo 清单与锁文件、工作区门禁、持续集成和架构文档。调整 host-platform 的布局责任，保持 client-protocol、host-daemon、desktop-shell、device-trust、remote-gateway 的现行行为，不变更线缆或磁盘格式。

## Exploration

用户指定先做[整合顺序第 2 步](../../../../docs/plans/backend-refactor/overview.md#客户端解耦验收)。[ADR-0042 与 ADR-0043](../../../../docs/architecture/decisions.md#adr-0042-统一节点服务与入站传输)已确定同包 CLI 和独立双库，排除拆 CLI 包及合库。复核[术语表](../../../../docs/architecture/glossary.md)，沿用现有术语，现行 host-platform 明定共享布局，本变更按已授权的第 2 步以增量规格取代这项分工。无新增架构决策或阻断性未知。具体特性映射和检查方式为本提案的实现选择，待独立审查。
