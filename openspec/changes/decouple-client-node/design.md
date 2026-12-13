# Design

## Context

见 [proposal](proposal.md)。迁移前 node/Cargo.toml 为库和 auri 一起启用 Client native。Client 的 local、remote、附件和密钥模块常开，native 只额外控制路径和日志。桌面 attached_pipe 仍用完整 HostPaths 探锁，remote_pool 直接持有 WebSocket 并执行 HTTP 握手。迁移前工作区白名单允许 Node → Client。

## Goals / Non-Goals

按 [客户端访问边界](../../../docs/architecture/backend/overview.md#客户端访问边界)隔离编译依赖，同时保持现行桌面、独立 Rust 消费者和无头管理路径可用。仅做第 2 步。不改公开帧、权限、存储、下行驱动、前端业务、节点 SDK 的实例控制范围或桌面目录。

## Decisions

### 路径、附着与入口

[host-platform 增量](specs/host-platform/spec.md)取代共享布局责任，保留三个既有场景，PLAT-001、PLAT-002、PLAT-003、PLAT-025、PLAT-029 的测试入口随之迁移。Node 内部承接 HostPaths 的完整实现、非特权与空路径检查、目录准备、macOS 排除云备份和锁生命周期。NodeConfig、runtime、storage_ops、CLI 与测试一起切换，外部集成测试经 test-support 取布局。Desktop 仅准备自身配置、日志、WebView 及所需根目录，Client local 只用根目录计算通信端点。默认目录和显式覆盖保持一致。

保留[现行附着策略](../../../docs/architecture/backend/platform.md)的两个桌面兼容点。Node 定义锁名与只读附件定位规则，Desktop 原生壳仅保留现有 host.lock 短暂试锁及只读附件定位消费，用同一目录的跨进程测试锁定这两处约定。不得把完整 HostPaths 搬到桌面、协议或平台。先连再试锁，成功立即释放再拉起，竞争时只退避，超时报错且不删锁。Node 最终抢锁并独占创建和清理。保留现有同用户只读文件模式，避免新增旁路协议、端口或授权路径。

auri 仍在 Node 包，通过现有平台本机流和协议编解码完成 LocalAdminCli 管理交互，禁止调用内部业务代替握手。指纹分组由各展示入口保持相同输入输出样本。Node 自有日志模块与 keyvault_adapter，桌面保留 native 日志和密钥适配入口。逐项对照原重导出及调用者，保留 Linux 显式降级顺序（命令行、环境、配置、默认拒绝）、保护等级、轮转和脱敏。入口初始化全局日志，嵌入库不抢占全局订阅器。平台只提供原有系统、脱敏和通信原语，禁止下沉 tracing 或配置解析。用共享测试向量约束两个入口的策略差异。

### 附件契约

node/src/internal.rs 迁移前实际重导出 Client blob_read，node/src/blob_read.rs 未接入模块树。以正在编译的实现和测试为准，核对差异后替换旧文件并显式接入 Node，覆盖网关及 harness_adapter 的既有读取调用。Client 删除磁盘布局和文件读取，桌面 blob_protocol 消费同用户只读定位，继续校验主窗口与 Origin、合法 ID、共享删除句柄、单区间、2 MiB 响应界限、安全魔数与响应头。纯范围计算与类型判定共用一致性向量，远程只经所属节点 HTTPS 请求，禁止失败回落本机。

上传请求留在 Client local，监听与处理留 Node。协议 sideband 保留元数据、响应与纯限额，平台仅抽取按标签构造端点和可取消限时读原语。两端对照 b- 加 16 位十六进制标签、4096 字节元数据、16 MiB 附件及 5 秒 I/O 窗口。分配前校验，沿用受管进程拒绝、TrustGate 签发和权威租约归属，提交前失败释放流与未提交暂存资源。原 test-support 上传重导出迁至测试调用侧，禁止靠普通可选依赖把 Client 带回 Node。

读超时不能覆盖写满或刷新阻塞。上传头、元数据、正文共用调用方的绝对写截止时间（默认 5 秒），复用平台 write_client_until，响应读沿用有界读取。Node 对成功、拒绝等全部响应的头和正文共享 5 秒写截止时间与停机标志。平台将既有非阻塞写循环扩展至服务端，Unix 使用独占流的非阻塞写，Windows 对已接收字节管道的服务端句柄单独设置 PIPE_NOWAIT，不能直接套用仅处理 Client 的分支。Windows 实测向 64 KiB 管道一次写入 512 KiB 会超时，每次最多提交 32 KiB，部分写只推进已写字节，零进展时限时等待，检查取消和剩余时间，不重置期限。设置失败、超时或取消即关闭该短连接并回收线程。

旁路直接写未缓冲流，不再调用会等待对端读完的 Windows FlushFileBuffers。成功响应写完按既有正常关闭路径释放，不调用丢弃尾帧的强制断开。用真实慢读者验证尾帧完整，用拒读者验证停机无挂起。暂存成功即以服务端租约为准，响应丢失不撤销、不自动重发，未引用者依既有期限清理，已转正者保持有效。控制通道的刷新策略不在改动范围。

### 传输与状态契约

保留默认本机加远程以兼容现有调用，native 聚合两者并开启原生工具，桌面显式选择组合。关闭默认时 local 单独启用平台 IPC，remote 单独启用 TLS 1.3、固定公钥指纹、WSS 与 HTTPS。按引用拆分 client.rs 的传输实现、事件循环、签名与测试，公共请求状态不依赖具体流。远程签名由调用方提供，PlatformSigningKey 的签名辅助与 keyvault 在默认组合及 native 保持可用，纯 remote 只接收调用者构造的设备断言，不引用平台附着模块。无特性核心也须可编译。

将 remote_pool 的套接字读写、心跳、错误分类、配对与附件 HTTP 传输封入 Client remote，使用已有工作区依赖。桌面保留设备签名、节点选择、回调、生命周期和重连调度。每条控制连接经 ingress 一次 Hello，校验 Welcome 版本、节点与授权后移交通道。桌面 TypeScript 侧复用已握手状态，独立 Rust 调用使用自身请求表。按节点和连接代际隔离请求、订阅及迟到回包，Watch 重新取快照，时间线仅用同节点同会话同流已应用游标。断线未确认命令结果未知，不重发。保留撤权断连、网关默认关闭、账本授权、设备断言作用域与单一 SessionActor。

### 集成检视后的桥接约束

连接池为连接尝试分配池内单调代际，移除再添加也不复用。Tauri 内部事件及上行调用携带该值，收发两端核对节点和代际，异步任务还须核对运行实例。预握手复用等待同一次监听安装完成。代际不进入线上协议或用作授权凭据。

写入 Ping 前开始计时，任何待写消息均受探活期限和取消约束。超时或取消直接丢弃连接，避免半开连接继续等待关闭握手。

### 依赖检查

现有 load_metadata_graphs 将除自身开发依赖外的声明混入同一集合，extract_resolve_edges 也未过滤依赖类别。保留全声明检查，用包 ID 遍历 resolve.nodes[].deps，按 dep_kinds 中存在普通边的条件纳入生产图，混合边不能被 dev 掩盖。另列 Node 到 Client 的开发边，仅供 m5_remote_notifier_and_hpke 等真实客户端测试和上传夹具使用。分别编译非测试 auri（通过路径引入 internal 与 management）与测试入口（重导出 test_support）。

收紧 workspace_dependency_rules 的直接白名单并分别从两个包遍历普通传递边，含别名、目标条件和同包二进制。独立检查开发边与 test-support，保持网关、双库、平台及桌面 in-process 例外现有检查。三平台原生作业以独立空工作区消费者逐个解析特性，分别实编公开接口、检查禁用接口不可见和 cargo tree -e normal。对照 workspace 全特性和测试编译，避免特性合并掩盖遗漏。无头单建库和 auri，允许网关服务端 TLS。用反例图证明禁边检测能失败。

## Risks / Trade-offs

- [同用户只读定位约定漂移] → 用 Node 真实落盘结果驱动桌面读取，拒绝把测试两端都替换为自制布局。
- [网络依赖清退过早] → 桌面先切换并回归连接、重连与附件，再删无生产调用的直接依赖，单列测试需要。
- [跨平台差异] → 分开记录三平台编译与运行结果，缺环境标 not-run。

## Migration Plan

先加检查夹具与兼容样本，再迁宿主工具、附件与同包 CLI，移除生产边并收紧门禁。拆特性、切换桌面并清理依赖，更新引用和拓扑。失败按相反顺序回退对应代码、清单与门禁，旧检查在替代检查通过前保持有效。无数据库、设备凭据或公开协议迁移。
