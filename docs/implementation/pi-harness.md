# Pi 的 ACP 启动配置

节点启动原生 Windows PE 程序。模板选用 Node 的绝对路径，并把已安装的 pi-acp 入口作为第一个独立参数。适配器随后使用 PATH 解析本机 Pi 并启动 RPC 子进程。节点与适配器之间使用 ACP，适配器与 Pi 之间使用 Pi RPC。

示例配置位于 [windows-node.json](../../testing/probes/pi-harness/profiles/windows-node.json)。替换 Node、适配器和隔离目录的占位路径时，对每个字符串分别进行 UTF-16LE 编码，再使用带填充的 Base64。参数数组中的引号属于参数内容。环境变量名和值分别编码。Base64 可以还原原文，请勿将凭据写入模板。

探针的 npm 依赖锁定 pi-acp，包声明 MIT 许可证，上游为 [svkozak/pi-acp](https://github.com/svkozak/pi-acp)。本机 Pi 由操作者维护。探针显式设置临时 HOME、用户配置目录与 Pi 状态和会话目录，并仅继承基本 Windows 命令解析环境。用户状态比对覆盖目录成员和文件元数据，普通文件还比对 SHA-256，快照遍历符号链接和目录联接的目标，并按真实目录路径防止循环。auth.json 只比对大小和修改时间，内容完整性标记为 `unverified`。握手、Edge 和配对工具通过独立监督进程启动，Windows Job 持续持有整个进程树，清理时核验活动进程数为零。

当前实测适配器在两种握手提议下均选择 ACP v1。它声明会话列举、加载、删除和图片输入。音频、嵌入上下文、HTTP/SSE MCP 均未获支持；握手未声明 resume 或 close。无凭据时可以列举空会话，加载未知引用会返回 -32602，创建会话会返回 -32000。在线验收另外使用临时隔离的模型配置。

## 适配器边界

审查发现依赖锁对应的适配器实现将 ACP resource 输入的 URI、文本或二进制长度拼入模型消息字符串。结构在适配器处丢失。构造会话时保存 mcpServers，此版本未将它们传递给 Pi RPC。Pi 在本机执行工具；在已审查的适配器代码中未发现对客户端文件和终端方法的调用。权限分支从 Pi 的 extension_ui_request 转入 requestPermission，普通工具调用本身不能证明有 ACP 审批请求。本机 Pi 1.6.0 配合 pi-acp@0.0.35 的在线实测中，模型按 resource 中的标记修改了隔离工作区文件，返回已完成的工具更新、结构化 diff 和助手消息。该轮反向文件、终端及审批请求都是 0。工作区扩展另外调用 ctx.ui.confirm，客户端收到 session/request_permission，选择 yes 后扩展记录了批准结果。

受控传输测试为两条独立连接分别构造 Combo-A 和 Combo-B 能力响应，验证 resume/close 随当前连接重新计算。控制端明确发送 session/cancel 并分别完成两个会话的 prompt 响应。真实 Pi 在线回合收到 session/cancel 后返回 cancelled，随后同一会话的 /session 返回 end_turn。另建 S2 后，S1 仍能执行触发扩展审批的工具回合。关闭第一组进程并重新建立连接后，session/load 回放了用户、助手及工具更新，两组 Job 的活动进程计数均归零。

供应链审查以探针目录的 npm 锁文件为复核入口。所选 pi-acp 来自上游 npm 包，锁文件保存下载源和完整性摘要；覆盖 zod 的解析版本仅作用于该探针。本次高危阈值审计报告 0 个漏洞。Node 端通过 CreateProcessW 启动原生 PE，工作目录选择、程序路径、各个参数和环境分别传递。ACP 初始化没有声明文件系统或终端委托能力。切换 Pi 或适配器后应重新采集握手及能力记录。
