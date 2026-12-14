# Proposal

## Why

Desktop 仍直接拼装配对与附件请求。独立远程 Rust 客户端若复用设备断言，还必须启用本机平台特性。多个调用方各自实现同一协议，容易在签名范围、指纹固定和错误处理上产生偏差。

## Success Criteria

> 在 codex/desktop-client-node-boundaries 独立工作树提交优化方案并继续实施，保留 Vue 现场

- SC1 仅启用 remote 的外部消费者可解析节点地址和配对码，提交并单次查询配对，无需平台密钥、Node 或 Desktop。
- SC2 调用方提供签名能力，Client 构造既有设备断言。保留固定指纹、权限、撤权与敏感值脱敏边界。
- SC3 远程附件下载和暂存统一经 Client，保持区间、大小、回执校验、节点代际隔离与桌面安全展示。

## What Changes

- 向现有 auriga-client 增加节点访问操作，沿用原线上协议和桌面入口。
- 桌面负责设备密钥、配置、轮询、连接调度和安全展示，移除重复的网络请求构造。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `client-protocol` 增加纯远程 Rust 客户端的节点访问接口与隔离约束。

## Impact

涉及 Client、Desktop Rust、独立消费者及测试。基于 ef72f0b1，前两项变更保留独立验收。无新增工作区包，不改变服务端、数据库、Vue、Harness、日志或密钥策略。

## Exploration

依据用户确认的分支及继续优化要求，按[第 2b 步](../../../../docs/plans/backend-refactor/overview.md)推进。已核对[术语](../../../../docs/architecture/glossary.md)和[安全模型](../../../../docs/architecture/security.md)。沿用现有架构决策，签名接口形态属于实现细节。
