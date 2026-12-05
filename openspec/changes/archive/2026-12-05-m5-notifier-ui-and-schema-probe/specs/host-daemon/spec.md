## ADDED Requirements

### Requirement: 本地模拟协议探针宿主隔离边界与确定性剧本

`auri` MUST 提供面向外部移动端、中继与联调测试的本地模拟协议探针宿主启动子命令 `auri probe`，严格复用真实无头守护装配链路、控制面状态机、信任闸门与 Direct TLS 1.3 远程网关，并在进程内注入零 AI 凭据与零外部子进程的确定性探针后端；`auri probe` 默认 MUST 自动建立隔离临时目录并在退出时五步停机清理，默认 MUST 仅监听 `127.0.0.1:0`（未显式允许 SHALL 拒绝非回环绑定），启动就绪后 MUST 向 `stdout` 输出单行脱敏就绪 JSON，且探针后端 MUST 覆盖常规流式、主子审批、`Failed`、`StreamLagged` 及外部原生会话只读与登记剧本。

#### Scenario: `auri probe` 启动隔离、安全绑定校验、确定性剧本响应与确定性停机回收

- **WHEN** 分别验证① 试图向 `auri probe` 传入非回环监听地址（如 `0.0.0.0:0`）而未显式允许非回环标志；② 在未配置任何 AI 凭据或外部 Harness 二进制的纯隔离环境下不指定外部数据目录启动 `auri probe` 并读取其标准输出就绪 JSON，随后通过就绪 JSON 中的短期配对码完成设备 2A 配对并在同一节点分别向模拟后端提交常规提示词、`[PROBE_SUBAGENT_APPROVAL]` 子审批剧本、`[PROBE_FAIL]` 异常失败剧本、`[PROBE_LAG]` 超缓冲连续流触发 `StreamLagged` 及外部原生会话列表与预览请求，最后触发停机信号或 `host_shutdown` 时
- **THEN** 未获显式许可的非回环地址绑定 MUST 在启动阶段立即报错拒绝；正常启动的 `auri probe` MUST 在无需任何外部 AI 凭据下返回完整脱敏就绪 JSON（绝不暴露私钥原文）并创建隔离硬件开关关闭的数据环境；全部五类确定性协议剧本 MUST 通过真实控制面与网关精确驱动对应事件、子审批挂起与 `StreamLagged` 历史补齐；收到停机指令或中断信号后宿主 MUST 确定性释放监听端口、目录锁并彻底清除自建临时探针目录

### Requirement: 模拟外部移动端、推送中继与桌面端三方协同及并发抢批总验收闭环

基于真实无头宿主运行时与模拟探针后端的端到端系统 MUST 支持 `LocalOwner`、`RemoteClient` 与 `RemoteNotifier` 三方同连同一宿主节点：活跃会话期间提交输入 MUST 遵循 `SessionActor` 免顶号串行排队（且排队出队派发失败时控制面 MUST 同步更新异常关注状态）；对同一待决子审批并发抢批 MUST 先到唯一生效并触发 `RemoteNotifier` 按 `alert -> silent` 下发经客户端真实 HPKE 私钥验真的定长加密信封；设备撤销 MUST 同步级联清理与断连，全目录日志与错误输出 MUST 零泄漏敏感凭据。

#### Scenario: 三方同连免顶号排队、并发抢批 `alert -> silent`、`StreamLagged` 与日志全链路零泄漏

- **WHEN** 经控制面单元测试验证排队出队派发失败同步异常关注状态并核验 `PushTargetRecord` 调试脱敏后，启动隔离 `auri probe` 节点并由 `RemoteClient`（绑定 `RemoteNotifier`）与 `LocalOwner` 三方同连，依次演练① `LocalOwner` 与 `RemoteClient` 交错输入验证免顶号串行排队；② 触发 `[PROBE_SUBAGENT_APPROVAL]` 生成 `alert` 摘要经真实 HPKE 私钥解密验真后由双端并发抢批裁决并解密 `silent` 消角标信封；③ 演练 `[PROBE_LAG]` `StreamLagged` 恢复与 `[PROBE_FAIL]` 异常 `alert`；④ 撤销设备与停机后全量扫描日志与错误输出时
- **THEN** 控制面单测与三方协同全程 MUST 无死锁、无丢消息、并发抢批严格互斥（先到成功、后到明确报错且无虚假 `alert`）；`RemoteNotifier` 仅接收所属作用域定长 `450` 字符密文且客户端私钥正确验真；慢流恢复与撤销断连按规范收口；停机回收后全目录日志与错误输出中预设提示词、HPKE 公私钥及紧凑 JWS 出现次数严格为 `0`
