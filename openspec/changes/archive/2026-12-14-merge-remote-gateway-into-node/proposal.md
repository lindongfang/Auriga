# 分层合入远程网关

## Why

按 ADR-0042、0043 和后端重构第 5 步承接已合入的控制面，消除运行时对完整应用的回绑。

## Success Criteria

用户原文「继续推进第 5 步，将网关分层合入 Node，按计划完成编码和验证，推进到集成交付门禁，暂不考虑前端，不推送。」

- SC1 两入口共用私有 transport::remote，移除独立包并切换网络与证书依赖检查。
- SC2 管理通道串行启停，绑定失败及并发时状态准确，关闭释放端口，本机会话继续。
- SC3 入站仅经窄接口，保持 WSS 准入、配对和附件逐请求鉴权。

## What Changes

迁移源文件、依赖、静态门禁、测试和文档。**BREAKING** 移除内部工作区包 auriga-remote-gateway。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无新增规格。按用户确认修正所有窗口过期后轮询仍可用的差异，返回 404。沿用 remote-gateway、host-daemon 和 device-trust 规格。

## Impact

Node、工作区清单和套件路径。协议、双库、Client、前端和驱动行为不变。

## Exploration

用户已授权后端实施与验证。沿用既有决策与术语，远程监听属于宿主。平台证据独立记录，未发现待决产品取舍。
