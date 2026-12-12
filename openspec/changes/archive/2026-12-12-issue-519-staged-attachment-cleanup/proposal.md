# Proposal

## Why

#495 已将文件暂存下沉到共享内核。Codex 会话泵仍维护一套延迟清理句柄，迟到的 `turn/steer` 回执还会单独派生清理任务，导致回合终态和会话退出无法统一回收。

## Success Criteria

用户要求「拉取最新代码后，推进issue 519」。范围按 [#519](https://github.com/lindongfang/Auriga/issues/519) 确定。

- SC1 正常终态和取消后保留默认 30 秒宽限期。缩时验证副本不会提前删除，重复清理安全，连续两个回合的副本各按自己的窗口清理。
- SC2 停机和下行断连均可收束会话清理任务。清理遇文件占用时有界重试，冷启动仍只清扫本实例受控目录中的孤儿。
- SC3 保全原文件和永久 Blob，保留附件归属校验、出站报文、暂存格式及标准 ACP 直传方式。

## What Changes

- 会话使用共享附件内核拥有的临时文件清理组件。正常和迟到的附件清理均登记在同一个会话级任务集合。
- 会话关闭时结束任务接纳、等待已启动的清理，再处理会话暂存目录。仍被占用的副本由启动清扫兜底。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `acp-driver` 的 Codex 原生附件安全透传需求，明确取消、回合隔离与异常退出的清理行为，补记 #495 已上线的暂存路径和兼容清扫。

## Impact

涉及 `kernel/attachments.rs`、`drivers/codex/session.rs` 及附件生命周期回归。沿用现有目录布局、启动清扫、下行协议和依赖。

## Exploration

[总单 #505](https://github.com/lindongfang/Auriga/issues/505) 与 #519 将范围落在宿主下行暂存治理。核对 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 与 [术语表](../../../../docs/architecture/glossary.md)，使用现有回合、会话及 Blob 术语。无新增架构决策。
