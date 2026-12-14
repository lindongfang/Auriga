# Proposal

## Why

独立 Rust SDK 的远程写入无期限，协议错误与断开混合，已用编号随连接增长。桌面连接泵与 SDK 各自处理帧容易出现差异。

## Success Criteria

> 在 codex/desktop-client-node-boundaries 独立工作树提交优化方案并继续实施，保留 Vue 现场

- SC1 不新增 Cargo 包。提供 Client 自有连接类型，桌面与独立 SDK 共用帧校验、控制帧处理、限时写入及失败分类。保留一次握手和独立最小构建。
- SC2 区分确定未发送、写入中断、等待中断、协议不兼容、撤权和取消等待，未确认命令不重发。
- SC3 分离在途与历史编号，支持调用方显式配置数量和字节上限，保持迟到隔离及同连接防复用。

## What Changes

- 将裸流封入 RemoteConnection，迁移桌面连接泵，保留原连接类型名称作为迁移入口。
- **BREAKING** 直接操作底层 WebSocket 的消费者改用连接方法。错误枚举新增分类，穷举匹配须更新。
- 编号预算由调用方显式启用，保留既有默认行为。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `client-protocol` 新增 Rust 客户端控制通道和连接内编号管理要求，不改变线上帧。

## Impact

涉及 crates/client、桌面远程连接池、外部消费者编译检查与回归测试。上个解耦变更继续独立验收。配对与附件操作下沉、入口日志、密钥策略和 Node 分层按后续计划进行，不改数据库、授权、Vue 或 Harness。

## Exploration

用户确认[优化顺序](../../../../docs/plans/backend-refactor/overview.md)及分支。按[术语表](../../../../docs/architecture/glossary.md)与既有客户端边界复核，无新架构决策。未获确认的有限默认值不启用。本次只增加可选限制，不替换调用方编号，不允许同连接复用。
