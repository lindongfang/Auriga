# host-daemon Delta Specification

## ADDED Requirements

### Requirement: `auri remote` 管理命令行、强交互开启确认与宿主停机排空集成

`auri` MUST 提供 `remote status | enable | disable | pairing-code`、`device pending` 及 `device approve --request-id <ID>` 子命令。`auri device approve` MUST 互斥区分 `--request-id` 在线审批与既有 `--device-id --role --pubkey` 手动审批。`auri remote enable` MUST 仅在真实交互式终端回显监听地址、TLS 模式与 SPKI 指纹并人工键入确认词后开启（禁止跳过参数，非交互立即拒绝）。无头宿主停机 MUST 同步关闭远程网关、发送 `Goodbye(HostShutdown)` 并排空。

#### Scenario: 强交互开启远程网关、获取配对码、审批待审请求与热关闭/停机排空

- **WHEN** 在非交互管道终端调用 `auri remote enable`（含喂入确认词的管道测试），随后在真实交互式终端执行 `auri remote enable` 并精确确认、运行 `auri remote status --json` 与 `auri remote pairing-code --json`，在线提交待审后通过 `auri device pending --json` 与交互式 `auri device approve --request-id <ID>` 批准（同时校验混传 `--request-id` 与 `--device-id` 参数、缺参、离线调用 `--request-id` 拒绝以及既有 `--device-id --role --pubkey` 手动审批模式正常），再执行 `auri remote disable` 与 `auri stop`（含存在活跃远程 WSS 会话与共存本机连接时的停机测试）时
- **THEN** 非交互 `auri remote enable` MUST 立即失败退出且不监听任何外部端口，CLI 参数面 MUST 物理不包含 `--yes`/`--force`；`auri device approve` 混传两组参数、任一组参数不完整或离线使用 `--request-id` MUST 返回参数/状态错误并退出，同时既有 `--device-id` 手动审批在线与离线模式保持兼容；交互确认后网关 MUST 立即绑定端口开启服务且 `status`/`pairing-code` 输出准确指纹与配对信息；在线审批后配对设备可立即连入；`auri remote disable` 与宿主五步停机均 MUST 向所有活跃连接发送 `Goodbye(HostShutdown)` 并完整排空释放端口，且所有日志与诊断输出零泄漏密钥、JWS 与配对令牌
