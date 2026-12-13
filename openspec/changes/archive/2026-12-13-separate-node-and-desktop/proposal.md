# Proposal

## Why

[阶段 7](../../../../docs/plans/backend-refactor/overview.md) 要求分离无头节点和桌面构建，收紧嵌入程序可获得的节点能力。

## Success Criteria

用户要求按计划继续推进到阶段 7，待决产品语义另行确认。

- SC1 工作区十三包。auriga-node 无图形依赖，管理命令 auri 及守护行为不变。
- SC2 普通 auriga-desktop 仅直接使用 client、platform、protocol。显式 in-process 才可接入节点。附着、自动拉起、重连、关窗连续性、握手复用、证书校验、窗口权限、附件安全保持不变。
- SC3 节点 SDK 只公开配置、启停、身份和连接信息及经过统一准入的协议通道。外部应用验证目录锁、失败回收、授权操作、停机与反向编译。

## What Changes

迁移包、拆分二进制与桌面原生模块，更新门禁、工具、规格与定位。内部装配及测试单独访问原组件。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- desktop-shell 桌面和无头构建的物理隔离。

## Impact

Cargo、CI、原生桌面与测试路径、Rust 库导出。不改变线上帧、数据布局、权限和前端通信分工。

## Exploration

依据 ADR-0038 与桌面规格。单进程多节点承诺和扩展框架留待确认。
