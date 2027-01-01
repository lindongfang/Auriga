# Pi 共享宿主验证

2027-01-01，L3。对应[需求 002](../requirements/002-direct-session-and-remote-approval.md#验收表)中的 Pi 会话、交互、缓存与中断。用户授权了阶段 1 开发。合并前请复核插件、宿主及 Windows Job Object 的最终差异。

## 复跑

在仓库根目录运行。SDK 集成命令要求本机装有官方托管版 Pi。本次为 Windows、Pi 1.12.0、Node.js 22.20.0。

```powershell
npm run verify
node --test test/pi-driver.test.mjs
cargo test --locked -p auriga-platform closing_job
node crates/plugins/auriga-plugin-pi/host/sdk-check.mjs
```

本工作区在公共 SPI 接口上通过 `npm run verify` 全部 8 项检查，Rust 30 项和 Node 25 项测试通过，无失败和跳过。第一次离线安装时禁用了安装脚本，导致缺少 ast-grep 二进制文件。用 `npm rebuild @ast-grep/cli --offline` 恢复后重跑。独立驱动验证不代替合并后的节点与客户端验收。

## 实测

[SDK 测试](../../crates/plugins/auriga-plugin-pi/host/sdk-check.mjs)在 `target` 下创建临时资料目录，设置 `PI_OFFLINE=1`，只对回环地址发起模型请求。使用真实 Pi CLI、SDK、Rust 插件和 Node 宿主。回环服务器返回预置流式数据，测试结束后清理临时目录。

- 首个模型请求的系统消息和工具声明在同一个工作区下序列化，原生 CLI 和宿主的 SHA-256 一致。本次为 `6c57c5fc48f22b78ab27b102edaf59f4e50ab046700afc34d57667bb3b0f6331`。临时工作区路径会变，复跑时比较同一轮两份请求。
- 发现回环模型和本地 Skill。新建会话收到 `Bound`、含 U+2028 和 U+2029 的回复、用量和 `Finished(Completed)`。Skill 与文本附件在原生历史中展开。
- 在不信任目录内配置其他 `sessionDir`，新会话仍写入全局默认目录。碰撞目录的会话被过滤。只读测试另验 v2 文件在工作目录不存在时仍可读取且字节不变。
- CLI 续写同一会话后收到 `ExternalUpdated`，下一轮保留 CLI 追加内容。写入期间插入另一条父链，宿主报告 `Diverged`。
- 新建会话首次落盘后，在首轮仍执行命令时以另一会话 ID 接管同一原生文件。初版未阻止第二个写入者。改为在宿主创建原生会话时即记录其 ID，复测收到“Pi 会话已有活跃写入者”。
- 两个会话共用宿主。中断 A 正在运行的 shell 工具后，命令子进程 PID 已失效，A 收到 `Finished(Cancelled)`，B 正常完成。独立 Job 测试验证关闭句柄后宿主和孙进程退出。
- 信任目录下，两个会话的测试扩展先确认再编辑。A 中断后取消未答编辑器，B 收到提交的文本。单测另验超时、AbortSignal、重放和非法选项。

## 切片 3 审查后复测

2027-01-01，在同步新 SPI 的独立工作区复测。命令和结果如下。

- `node --test test/pi-driver.test.mjs` 通过 5 项。单条及累计超过 5 MiB 的历史均经严格 LF 解码和 UTF-8 分片还原，保留换行、引号、反斜线、中文与多字节字符。历史正文排除思考块。自动压缩按下一轮生效，未指定时沿用，显式清除时恢复本次打开会话时的原生设置。
- `cargo test --locked -p auriga-plugin-pi` 通过 2 项，含分片错位与长度不符拒绝、自动压缩能力声明。
- `node crates/plugins/auriga-plugin-pi/host/sdk-check.mjs` 通过。初次把大消息直接追加到分叉测试文件时读到损坏的 JSON，改用独立临时会话文件后连续两轮通过。Rust 逐字比对超过 5 MiB 的正文，并确认原文件字节不变。第二次 CLI 续写通知送至新回合，旧观察者释放。停止观察后仍能中断活跃会话。扩展超时收到对应请求的 `TimedOut`，主动中断收到 `Dismiss`。最后一轮 CLI 与 SDK 的系统消息和工具 SHA-256 均为 `4a5ad01af33c0088eebda711d36353ce045d0607cd1d7672d58cf5be5051b80b`。
- `npm run verify` 通过依赖检查，在公共 SPI 的 `direct.rs` 新增 `unobserve` 方法处因格式差异停止。单独运行 `npm run lint`、`npm run typecheck`、`npm run arch:check` 和 `npm run secret-scan` 均通过。此轮未单独运行全仓构建和全仓测试，跨模块兼容性待集成工作区复验。

## 限制

本轮没有使用付费模型、手机真机和外网，也未验证所有第三方扩展、图片附件或手动压缩。受信任扩展与 Pi 工具都使用本机账户权限，Pi 无工具审批门禁与 OS 沙箱。宿主只保证顺次切换，检测到同时写入会告警，无法阻止外部进程写文件。原生单条提示支持一个 Skill。宿主单帧上限为 4 MiB，历史按字节分片，整次响应共用 30 秒等待期限。读取及重组仍需容纳完整历史的内存。
