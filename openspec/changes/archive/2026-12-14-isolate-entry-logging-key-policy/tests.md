# Tests

## 共用执行条件与真实边界

同一干净提交分 Windows、macOS、Linux 记录命中数与结论。使用临时目录、测试密钥、合成标记，环境仅注入受管子进程或解析函数。采用真实 Cargo 消费者、Rust 模块和文件系统，Linux 无密钥环用受控替身，不启动真实 Harness。网络限回环临时端口，成功、失败或取消均回收本次进程树、句柄及临时资源。缺平台、入口或零命中记 `not-run`，脱敏日志留在 `testing/runs/isolate-entry-logging-key-policy/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | 应用入口日志和密钥策略隔离 | 独立客户端和两个应用入口 | ELP-001、ELP-002、ELP-003、ELP-004 |
| specs/host-platform/spec.md | 应用入口日志和密钥策略隔离 | 附件访问职责保持 | ELP-005、ELP-006 |

## Cases

### ELP-001 独立消费者与生产依赖

- 用例级别：L3
- 操作步骤：运行 `node testing/ci/client-consumers.mjs`，分别构建无特性、local、remote、local+remote、native 和默认消费者。每组单独尝试导入 Client 的 logging、keyvault。运行 `cargo test -p auriga-node --test workspace_dependency_rules`，核对生产依赖树及订阅器、配置读取调用点。
- 预期结果：六组正例均成功，传输和纯远程签名入口可用。每个负例因指定模块不可导入失败。Client 不引入 tracing-subscriber、Node、Desktop 或双库，native 仍启用两种传输。Client 和平台均不安装全局订阅器、不解析应用日志和降级配置，不跨包包含应用源码。

### ELP-002 两端日志生命周期

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node -p auriga-desktop -p auriga-platform logging`。隔离进程分别初始化两端日志，检查默认参数、合法分目标 RUST_LOG 和非法值。用小轮转阈值、过期归档和超过十次轮转写入可见事件及合成令牌、OAuth 查询串。关闭后删除活动文件，再通过旧句柄写入。
- 预期结果：默认 info、10 MiB、7 天，合法过滤生效，非法值回退 info。Node 诊断保留生效级别和调高标志，不含原始过滤串。两端各写原定文件，过期归档清除且最多保留十份，普通事件可查，活动文件、归档和启用的标准错误镜像均无敏感标记。关闭释放句柄，迟到写入不重建文件。

### ELP-003 两个应用使用同一组降级策略输入

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node -p auriga-desktop keyvault`。两端分别组合显式开启参数、AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK 和临时 auriga.toml 的 [security] allow_linux_keyfile_fallback。测试参数开启且其他来源拒绝、环境与配置相反、空白或无效环境、带注释的布尔配置、错误分区、带引号字符串和文件缺失。检查传入平台的策略及三种保护等级映射。
- 预期结果：显式开启必允许。未开启时环境 1 或 true 允许，0 或 false 拒绝，忽略首尾空白与大小写。环境缺失、空白或无效才回退配置，仅正确分区的有效布尔真值允许。保护等级逐项保持，只有 DegradedKeyFile 表示密钥环不可用。

### ELP-004 平台执行显式策略并隔离身份

- 用例级别：L5
- 操作步骤：三平台运行 `cargo test -p auriga-platform plat_017`，在两个临时目录分别生成、重载节点与桌面设备身份并验签。Linux 另运行 `cargo test -p auriga-platform plat_018`，在密钥环不可用时分别传入拒绝与允许策略，复核宽权限文件和符号链接。
- 预期结果：四个槽位指纹互异，各自重载稳定且验签成功。Windows 使用 DPAPI，macOS 隔离测试不代签真实硬件。Linux 默认拒绝，显式允许时仅接受安全的 0600 普通文件并报告降级，错误和调试输出无私钥。

### ELP-005 双端附件契约

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-desktop local_and_remote_reads_agree_on_ranges_and_active_content`，对两端使用相同合法标识及非法路径、空文件、8 字节和超过 2 MiB 的文件。比较后缀、开放区间、超长、反向、多段及越界 Range，检查 PNG、HTML、SVG 与非文本样本。
- 预期结果：标识判定一致，非法路径不打开。8 字节的 bytes=-3 对应 5–7，bytes=7- 对应 7–7。大文件从零起超长区间截到 2097151，空文件无有效区间，反向、多段及起点越界均拒绝。PNG 识别为 image/png，纯文本 HTML 和 SVG 降为 text/plain，非文本为 application/octet-stream。

### ELP-006 桌面只读和共享删除

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-desktop desk_005`、`cargo test -p auriga-desktop desk_012` 与 `cargo test -p auriga-platform open_readonly_share_delete`。对照主窗口和非主窗口、非法方法、无区间超限与合法分段，检查响应头、正文和宿主侧写入路径。持有只读句柄时删除测试文件并重读。
- 预期结果：非主窗口 403、非法方法 405、无区间超限 413，合法分段 206 且 Content-Range 与正文一致，保留 nosniff。桌面读取不修改文件，写入和授权由宿主执行，远程请求按节点隔离。删除成功，旧句柄仍可读，新打开报告不存在。
