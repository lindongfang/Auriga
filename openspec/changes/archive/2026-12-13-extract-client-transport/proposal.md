# Proposal

## Why

[后端迁移计划](../../../../docs/plans/backend-refactor/overview.md)允许阶段 6 基于稳定协议提前准备。本机控制通道和远程固定公钥的安全连接只能由桌面层直接使用，独立 Rust 客户端需要复用它们。

## Success Criteria

用户要求「按计划继续推进到阶段 7，待决产品语义另行确认」。本次交付客户端传输和独立 Rust 协议调用。

- SC1 独立应用只引入 auriga-client 即可经本机和远程连接节点。工作区闭包仅 protocol、platform。桌面使用同一底层通道，不引入第二套握手或订阅。
- SC2 每条新连接只发一次 Hello，核对版本、节点与授权，断开旧授权失效。按请求标识关联命令结果，禁止重发未知结果。受限中继只可订阅获准的加密摘要。
- SC3 订阅、退订、重连和重置均按现行契约处理。Watch 重新取得全量，时间线按节点和流只携带已应用游标，拒绝重复应用、跨节点或跨代复用。

## What Changes

抽出客户端传输及协议状态。保留桌面自动拉起、前端工作台连接管理、多节点配置与重连调度。更新依赖门禁、验收与文档。

## Capabilities

### New Capabilities

无新增终端行为。

### Modified Capabilities

无。沿用 client-protocol、desktop-shell、device-trust 与现有 Watch、时间线规格。

## Impact

Rust 客户端、桌面传输接线、工作区依赖与测试。无新协议帧、用户界面、授权、落库或第三方包。

## Exploration

按 ADR-0038、客户端协议、安全模型与桌面规格。保持当前所有服务端准入路径。
