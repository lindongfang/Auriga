# Vue 驱动管理

## Context

依据既有驱动来源和参数规格，以及 docs/architecture/backend/harness.md 中的零隐式覆写、按能力显示、显式环境重载。配置读取和写入仅经现有本机管理连接。

## Goals / Non-Goals

SC1、SC2、SC3。不修改启动或下行协议，不运行安装命令、登录或模型探测，不支持配置凭据。旧生产不动。

## Decisions

- 宿主提供已集成项和可发现目录。来源不从轨道推断。只读安装提示不提供执行操作。选择管理页才请求本机数据，离开即释放编辑态，版本和连接校验拦截过期回执。
- 配置保留显示名、启用状态、程序路径、真实权限选项及适用的参数字段。目录新增不传来源和参数，声明式自定义明确标识。拒绝批处理程序及控制字符，使用 JSON 字符串数组编辑参数，逐项保留空格和边界，按宿主 UTF-8 限制检查 64 项、每项 1024 字节和名称 128 字节。旧记录缺失可选字段时不推测授权，未修改参数不写回。展示高危权限提示。
- 移除必须明确可移除且非内置并二次确认。重载环境仅显式执行。所有结果检查回执身份及连接，成功后重新读取，结果未知不自动重试，刷新前不重复提交。日志和提示不显示参数、路径或错误原文。

### 出站启动参数与线缆 JSON 对照表

| 操作 | 线缆 JSON | 进程与下行影响 |
|---|---|---|
| 查看 | `harness_config_list {}` | 不发建会话或预热，能力与探测由宿主管理 |
| 添加目录项 | `harness_config_update {harnessId, enabled}` | 省略 source、customArgs，宿主选择原生默认参数 |
| 自定义 | `harness_config_update {harnessId, enabled, source: "declarative_acp", customProgram, displayName, customArgs}` | 仅显式路径和参数，不自动拼接 CLI 参数 |
| 编辑 | `harness_config_update {harnessId, enabled, customProgram, defaultPermissionMode}` | 只提交已保存配置或用户选择，未修改的可选参数省略，原生默认不从观测回写 |
| 移除、重载 | `harness_config_remove {harnessId}`、`harness_reload_env {}` | 仅显式请求，不改变会话启动及 turn/start，不注入环境变量 |

- R1 修订。原先断连关闭设置时同步释放了未确认写入状态。离开驱动页或断连时将尚未取得回执的写入提示交给窗口，避免误报纯读取及写入成功后的回读。明确拒绝与未确认结果分别处理。

## Risks / Trade-offs

只读引导不能替用户安装或登录，模拟桥不证明真实重载结果。配置实际生效由宿主裁决。

## Migration Plan

核对旧设置测试和新候选线缆，保留实机待验标记。
