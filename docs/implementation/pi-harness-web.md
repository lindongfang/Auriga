# 从 Web 表单配置 Pi

先在运行节点的机器上确定 Node PE 和 pi-acp 入口的绝对路径。将前者填入 executable，后者单独占一行参数。将隔离的 Pi 配置、会话和临时目录写入环境字段。目录及程序均需由节点进程账户访问。

通用表单为每次发布生成一份 recipe。当前适配器在收到 v2 提议时仍协商到 v1，因此 wire 选 1。若只发布 wire 2，setup 阶段的协议版本与协商结果不同，策略返回 ConfigurationVersionMismatch。已在真实节点上通过同源 Web 表单以 wire 1 安装、绑定，读取空会话列表并收到无凭据新建错误 -32000。同一真实节点用第二份 wire 2 配置执行新建，页面显示 terminal / refused / protocol。受控策略测试另行确认 ConfigurationVersionMismatch；页面仅暴露协议失败分类。两种表单选择都经过 Vitest。

通用表单生成空的 mcp_servers 和 extra。底层 format 1 文件可以表示这些字段；节点仍会验证保留键以及协议能力。使用当前适配器时将附加目录留空。表单中的路径和参数对应节点所在机器。

现场还用 wire 1 单独发布了带附加工作目录的配置。页面同样显示 terminal / refused / protocol；对应节点策略测试可把该拒绝定位到适配器未声明 additionalDirectories。页面的这一分类信息不足以单独判定是哪一项配置导致失败。

在线验证使用 Pi 1.6.0、pi-acp@0.0.35、独立临时节点及包含 V1 `loadSession` 执行加载回退与显式纳管（`session.import`）的节点基线。Web 新建返回原生会话 ID 后随即执行发现得到空列表：Pi 在首次用户或助手消息出现前不会将会话落盘，且 `pi-acp` 的发现只枚举已落盘会话文件，跨进程调用 `session/load` 加载未落盘空会话会返回 `-32602`。

在 Windows 上，节点登记工作目录生成的 `canonicalPath` 带 `\\?\` 前缀，而 `pi-acp` 的 `session/list` 按严格字符串比对 `header.cwd === params.cwd`（Pi 落盘的 `cwd` 不含 `\\?\`）。在 Web 表单的 `Launch Path` 填入标准 Windows 绝对路径（不含 `\\?\`）后，已落盘的隔离 Pi 会话可通过“登记发现”被识别，再经“显式纳管”（`loaded_replayable` + 取得初始控制权）打开已纳管会话视图。随后提交输入触发隔离扩展 `session/request_permission`，经页面刷新（WSS 断线重连）保持同一待审批请求并裁决 `0. allow_once (yes)` 交付完成，再发送编辑指令使 Pi 内置工具修改工作区文件并完成回复。
