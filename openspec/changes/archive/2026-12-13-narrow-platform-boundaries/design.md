# 宿主原语与上层策略

## Context

见 proposal.md。十四包已有 workspace 和宿主适配器。desktop 的 in-process 可选，默认附着仍需相同目录、锁和日志。

## Goals / Non-Goals

保留三平台行为及客户端线缆兼容。排除新增传输、权限、驱动启动变更和数据库迁移。

## Decisions

### 共享契约

- client 的远程认证模块用工作区已有 base64 构造紧凑 JWS，保持 ES256、auriga-device+jwt、iss/aud/spki/iat/exp/jti/scope 的顺序、转义及无填充编码。platform 仅签输入字节并保留 SPKI、指纹及 nodeId 派生，分组由 client 提供给 CLI 和桌面。服务端仍按账本裁权，Hello、TrustGate 和网关闭包不变。
- platform 解析浏览器可安全调用的 Web 地址，保留协议、控制字符、长度、凭据、主机端口等检查与禁止非回环明文打开的防线。harness-protocol 负责 ACP 授权白名单、原因码、安全提示、去查询及片段展示。node 使用同一校验重新检查原文后无 Shell 打开。保持控制面本地主体、待处理交互与串行裁决，不将 URL 写入错误和日志。
- workspace 保留 Git 白名单、绝对路径参数、超时回收、根边界和布局展示，node 适配，控制面决定绑定与清理。不再搬一次已有执行器。以依赖门禁及源码检查防止职责回流。
- client 的 native 本机附着支持共享 HostPaths，node 与 desktop 复用。仅规划路径和准备目录，库写入仍归各 store。避免 desktop 默认链接 node 或引入新包。保留非特权检查、空路径拒绝、control.db、transcript.db、blobs、host.lock，按原顺序排除 blobs 与 transcript.db。平台保留系统默认目录、属性与占位文件操作。

## Risks / Trade-offs

- 授权校验分叉 → 解析与调用前共享实现，用非法输入及脱敏回归。
- 原生附着增加布局知识 → 以 native 隔离，验证默认客户端及桌面无进程内宿主配置。
- 平台差异 → 本机验证与异平台未执行分列，不代签。

## Migration Plan

仓内调用与门禁一起切换。回退整组提交即可，无数据迁移。

## 出站启动参数与线缆 JSON 对照表

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 启动 | 沿用原驱动入口及参数 | 授权解析不参与启动 |
| 新建、turn/start、resume、load | 未改维度仍为 null 或省略 | Observed 不写入 Override，恢复不回环 |
| ACP 外部授权 | 保留既有请求关联和回复字段 | 仅移动入站解析，不改出站序列化 |
