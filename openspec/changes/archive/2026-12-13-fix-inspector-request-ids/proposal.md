# 代码审阅读取使用独立请求号

## Why

桌面模块重载后 ws-read-1 从头计数。同一节点保留旧内存回执时，相同参数会重放旧内容，不同参数会冲突。

## Success Criteria

- SC1 同节点同主体跨工作台重载，保持旧请求窗口，重读已修改文件取得新正文，读取另一文件不冲突。
- SC2 生产工作台与审阅实时读取共用安全随机请求号生成器，每次新查询独立，缺少 randomUUID 时仍使用 Web Crypto，原帧重传语义不变。

## What Changes

提取已有生成器，移除审阅自增序号，补充生产调用链回归。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。遵循 client-protocol 已有桌面新请求约束。

## Impact

限桌面工作台和客户端测试，无协议、依赖、持久化和授权变化。

## Exploration

已核对 docs/architecture/protocol.md 幂等规则及工作台生产调用点。重启指桌面运行上下文重建，节点和身份不变。测试使用受控传输保留旧键，避免访问用户文件。
