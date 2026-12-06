# Spec Delta: host-daemon

## ADDED Requirements

### Requirement: 工作区沙箱只读文件检视、按需 Git 变更统计与自适应内联加 Blob 源码读取

无头守护宿主 MUST 为已登记会话提供严格受限于其规范工作区物理根目录的只读文件检视与源码读取：控制面校验 `ClientReadToken` 并解析可信工作区路径；宿主沙箱拦截路径穿越、外链逃逸、`.git` 目录、二进制及超 `512 KiB` 大文件；文件列表通过无 Shell 受管 `GIT_OPTIONAL_LOCKS=0` 有界采集变更统计，施加变更优先有界截断确保控制帧 `< 256 KiB`；源码读取按 `<= 128 KiB` 内联或短期只读 `ws-*` Blob 旁路返回（防越权认领并纳入过期 GC），全程日志零泄露路径与正文。

#### Scenario: 沙箱防穿越、外部软链与 Junction 逃逸、`.git` 屏蔽、体积与二进制拦截及权鉴隔离

- **WHEN** 分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 发起 `workspace_files_list` / `workspace_read_file`，并构造 `../` 路径穿越、绝对路径、`.git/config` 内部路径、指向工作区外部目标的符号链接与目录 Junction、悬空软链、超过 `512 KiB` 的文本文件以及包含 `NUL` 字节或非合法 UTF-8 的二进制文件时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；不存在或并发硬删除会话 MUST 返回 `InvalidRequest`；所有路径穿越、外部软链/Junction 逃逸、悬空软链与 `.git` 路径 MUST 被拦截拒绝而不泄露外部文件内容；超 `512 KiB` 文件 MUST 返回 `exceedsSizeLimit: true` 且不读取全文；含 `NUL` 或非 UTF-8 文件 MUST 返回 `isBinary: true` 且不返回文本正文

#### Scenario: 按需无 Shell 受管 Git 变更统计、非 Git 安全降级、重型目录过滤与变更优先有界截断

- **WHEN** 针对包含 `Added`、`Modified`（含增删行数）、`Deleted` 文件及重型目录（`.git`、`node_modules`、`target`）的 Git 仓库（含无 `HEAD` 空仓库与含中文/空格路径）、非 Git 普通目录以及超出列表条目或字节预算的超大工作区调用 `workspace_files_list`（分别覆盖 `changedOnly: true/false` 与 `pathPrefix` 过滤）时
- **THEN** Git 仓库 MUST 返回准确变更类型与 `additions`/`deletions` 统计并自动跳过重型构建目录；非 Git 目录 MUST 安全降级为普通深度受限文件列表（`changedOnly: true` 返回空列表）；超出预算的超大工作区 MUST 100% 优先保留变更文件并仅截断未变更背景文件且置 `truncated: true`，经线协议帧编码后的实际响应字节数 MUST 严格低于 `256 KiB` 硬上限

#### Scenario: `<= 128 KiB` 内联与 `128..=512 KiB` 短期只读 `ws-*` Blob 旁路、共享下行读取、越权隔离、自动 GC 与零日志泄露

- **WHEN** 分别读取小文本文件（`<= 128 KiB`）、单份或双份各 `220 KiB`（`includeBase: true` 合计 `440 KiB`）大文本文件及已删除文件（`includeBase: true`），随后经共享 `Blob` 下行读取入口读取生成的 `ws-*` 标识，客户端尝试对 `ws-*` 调用会话附件认领或释放，到期后运行宿主的过期 Blob 清理并扫描全程内存/轮转日志时
- **THEN** 小文件 MUST 内联返回且零 `ws-*` 落盘；大文件与双份大文本 MUST 写入 `ws-*` 短期只读 Blob 并返回 `contentBlobId`/`baseContentBlobId`（对应内联字段为 `None`、控制帧远低于 `256 KiB`），已删除文件返回空当前文本与 `HEAD` 基线；共享下行读取端点 MUST 正常返回 `200 OK`、`text/plain; charset=utf-8` 与逐字节一致原文；客户端尝试转正或释放 `ws-*` MUST 被拒绝且客户端断连清理不得误删 `ws-*`；TTL 到期后清理任务 MUST 彻底回收 `ws-*` 并使后续读取返回 `NotFound`；全部 `tracing` 日志与公开错误中 MUST 零出现预设敏感工作区路径与源码正文
