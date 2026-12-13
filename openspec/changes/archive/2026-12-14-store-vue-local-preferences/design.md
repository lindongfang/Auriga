# 当前 WebView 内的有限偏好存储

## Context

现有 SolidJS 键为 auriga.workbench.readingWidthPx、auriga.workbench.sidebarViewMode 和 auriga.desktop.nodeRecentWorkspaces.v1。用户要求本地前端负责。

## Goals / Non-Goals

保留桌面偏好与回退路径。不存储草稿、正文、附件、业务配置、认证信息和服务响应，不提供通用存储服务。

## Decisions

登记 ADR-0038 替代 ADR-0035。只在候选应用装配受限读写逻辑。使用当前 WebView 同源 localStorage，每项新版键缺失时同步回读旧值，不在启动或恢复时写入。新版损坏时安全降级，保留旧值和原始记录。仅显式修改或有效的新建成功回执更新对应键。按节点分键读写路径，校验并去重，绝不跨节点推荐；用户选择后只回填，仍需显式确认。存储不可用时保留窗口内状态、显示未保存反馈。固定文案不泄露错误正文。没有异步读取回写竞态。

## Risks / Trade-offs

不同 WebView 配置目录不共享；同键多窗口以最后一次成功写入为准，不做实时跨窗口同步。旧版回退沿用原值。

## Migration Plan

保留三个旧键原值，无清空、覆盖或回写。测试覆盖旧值继承、重载、错误和节点隔离。
