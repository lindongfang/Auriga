## MODIFIED Requirements

### Requirement: 本地模拟协议探针宿主隔离边界与确定性剧本

`auri` MUST 提供本地模拟协议探针宿主命令 `auri probe`，复用真实守护装配、控制面状态机、信任闸门、工作区沙箱适配器与 Direct TLS 1.3 网关并注入零凭据确定性探针后端；`auri probe` 默认 MUST 创建隔离临时目录（含只读小文件与超 `128 KiB` 样本）并停机清理，默认仅监听 `127.0.0.1:0` 且输出单行脱敏就绪 JSON；探针后端 MUST 声明 `HarnessCapabilities` 与运行时 `session_config_update` 能力，覆盖常规流、主子审批、`Failed`、`StreamLagged`、外部会话、`PlanChecklist`、多题 `Elicitation` 与工作区源码读取。

#### Scenario: `auri probe` 启动隔离、安全绑定校验、确定性剧本响应与确定性停机回收

- **WHEN** 分别验证① 试图向 `auri probe` 传入非回环监听地址（如 `0.0.0.0:0`）而未显式允许非回环标志；② 在未配置任何 AI 凭据或外部 Harness 二进制的纯隔离环境下不指定外部数据目录启动 `auri probe` 并读取其标准输出就绪 JSON，随后通过就绪 JSON 中的短期配对码完成设备 2A 配对并在同一节点分别演练常规提示词、`[PROBE_SUBAGENT_APPROVAL]` 子审批剧本、`[PROBE_FAIL]` 异常失败剧本、`[PROBE_LAG]` 超缓冲连续流触发 `StreamLagged`、外部原生会话列表与预览请求、`[PROBE_PLAN_CHECKLIST]` 任务清单渐进更新与回放、`[PROBE_ELICITATION]` 多题结构化提问挂起与单次裁决继续/取消、`session_config_update` 模型与权限切换，以及基于 `workspace_dir` 发起 `workspace_files_list` 与 `workspace_read_file`（覆盖 `<= 128 KiB` 内联与 `> 128 KiB` `ws-*` Blob 旁路读取），最后触发停机信号或 `host_shutdown` 时
- **THEN** 未获显式许可的非回环地址绑定 MUST 在启动阶段立即报错拒绝；正常启动的 `auri probe` MUST 在无需任何外部 AI 凭据下返回完整脱敏就绪 JSON（绝不暴露私钥原文，`scenarios` 完整列出全部已注册剧本）并创建隔离硬件开关关闭的数据环境与示例工作区文件；全部确定性协议剧本（含 `PlanChecklist` 与多题 `Elicitation` 挂起/裁决及 `session_config_update`）MUST 通过真实控制面、沙箱与网关精确驱动对应事件、单次裁决屏障、`StreamLagged` 历史补齐与内联/Blob 源码读取；收到停机指令或中断信号后宿主 MUST 确定性释放监听端口、目录锁并彻底清除自建临时探针目录
