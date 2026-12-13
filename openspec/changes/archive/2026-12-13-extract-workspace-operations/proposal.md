# Proposal

## Why

按 [后端迁移计划](../../../../docs/plans/backend-refactor/overview.md) 阶段 2 独立复用 Git 与受限文件操作。去掉平台包对仓库语义的承担和宿主对文件读取实现的独占。

## Success Criteria

用户要求「按计划继续推进到阶段 7，待决产品语义另行确认」。本次交付阶段 2，保持所有现行产品行为。

- SC1 先对照仓库探测的规范路径、分支、非仓库和错误，再切换创建与清理。校验创建失败补偿、共享目录保护和进程排空约束。
- SC2 文件列表、Git 变更、受限内容读取、目录浏览创建可在工作区外独立调用。保留大小限制、越界拒绝、二进制判断、控制帧预算及大文件只读引用。
- SC3 八包图仅增加 workspace 到 platform、host 到 workspace。操作系统接口和受管进程归 platform。控制面端口和授权不变，普通节点无图形依赖。

## What Changes

- **BREAKING** 原 auriga_platform::worktree 调用者切换到 auriga_workspace::worktree。
- 宿主保留登录环境、授权后的端口适配、协议转换、帧预算和临时附件登记。新包不提供连接、鉴权或清理时机裁决。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。现有 host-platform、session-execution 和客户端规格继续约束行为。

## Impact

影响工作区、platform、host、测试和架构现状。无协议、数据库、配置或授权变化。

## Exploration

已核对 ADR-0038、术语表、平台生命周期和工作树规格。仅迁移已有实现。新的产品行为与 SDK 兼容承诺不在本次范围。
