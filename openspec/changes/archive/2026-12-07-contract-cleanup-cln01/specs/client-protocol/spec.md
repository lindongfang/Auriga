## MODIFIED Requirements

### Requirement: Harness 运行时健康、风控熔断契约与本机管理指令

共享通信协议 MUST 仅保留真实上游鉴权/条款/配额公开错误分类（`HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`，移除 `HarnessCircuitOpen`），精简 `HarnessDoctorEntry` 与 `HarnessRuntimeConfigItem`（携带 `capabilities`），并扩展可选 `HostDoctorSummary.harnesses`；协议指令联合 MUST 仅保留本机管理授权的 `harness_config_list` 与 `harness_config_update`，物理移除并发上限、二态熔断与合规建议字段，并零漂移导出至 TS 契约与 JSON Schema（`41` 个 `CommandPayload` 变体）。

#### Scenario: 风控枚举前向兼容、旧版 `HostDoctorSummary` 兼容与指令授权裁剪

- **WHEN** 分别编解码 `harness_config_list`、`harness_config_update` 指令、含 `harnesses`（精简 `HarnessDoctorEntry`）的新版 `HostDoctorSummary`、省略 `harnesses` 的旧版样本及包含 `HarnessAuthRequired` / `HarnessTosRestricted` / `HarnessQuotaExhausted` 与未知错误字符串的样本，并以 `RemoteClient` 调用管理指令时
- **THEN** 全部指令与枚举 MUST 按 `snake_case` / `camelCase` 规则无损往返且未知错误分类退化为 `Unknown`；旧版样本 MUST 正常反序列化为空列表；`RemoteClient` 越权调用 MUST 被控制面返回 `Unauthorized` 拒绝，且生成的 `contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `41` 个闭合 `CommandPayload` 变体）MUST 与 Rust 真源逐字一致

### Requirement: 严守 `256 KiB` 硬上限的工作区文件列表与内联加 Blob 源码读取契约

共享通信协议 MUST 导出 `WORKSPACE_READ_FILE_MAX_BYTES`（`524_288`）与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`131_072`），新增 `workspace_files_list` 与 `workspace_read_file`（支持 `<= 128 KiB` 内联与 `<= 512 KiB` 转只读 Blob 旁路，含二进制/超限与字节数元数据）；敏感结构体 MUST 脱敏 `Debug`，控制面归类 `Ephemeral`、校验 `ClientReadToken` 并委托已装配的工作区只读端口真实执行（未装配工作区适配器时返回 `CapabilityUnsupported`），同步零漂移导出 TS、JSON Schema（`41` 变体）与 `v1` 样本。

#### Scenario: 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移

- **WHEN** 编解码 `workspace_files_list`（含变更统计、`Unknown` 变更类型与 `truncated: true`）和 `workspace_read_file`（分别覆盖内联模式样本与 `blobId` 旁路模式样本，及 `exceedsSizeLimit: true` / `isBinary: true` 状态）、输出全部请求/响应 `Debug` 文本、以四类身份调用控制面接口（覆盖默认未装配适配器的占位回退与已装配工作区只读端口的真实会话校验路径），并运行无更新环境变量的 `ts_bindings`、`json_schema`、`v1/wire_samples.json` 全量回归与前端正负向类型断言时
- **THEN** 全部合法请求/响应与 `v1` 双模式样本 MUST 无损往返；`Debug` 输出 MUST 隐匿所有工作区路径、`pathPrefix`、`content` 与 `baseContent`；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 调用 MUST 归类为 `Ephemeral`、对空白/不存在/并发硬删除会话返回 `InvalidRequest`、在默认未装配适配器下返回 `CapabilityUnsupported` 并在装配真实宿主工作区适配器后返回真实工作区列表与源码读取结果；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `41` 个闭合 `CommandPayload` 变体）MUST 与 Rust 真源逐字一致且前端正负向编译断言零错误通过

## REMOVED Requirements

### Requirement: 会话后台预热强类型指令契约与跨端同步

**Reason**: 遵循纯粹对接原则与无干预运行边界，工作台与控制面已彻底下线后台会话进程预热逻辑（`session_prewarm`），不再在焦点/输入或新建后预拉起空进程，需从公共协议契约物理移除该废弃指令及响应结构。
**Migration**: 客户端不再发送 `session_prewarm`，在用户实际提交首轮提示词时由控制面按需透明创建或恢复原生会话。

### Requirement: 宿主级全局并发进程池向后兼容契约与管理指令

**Reason**: 宿主已全面取消节点级与单驱动并发进程上限门控（改由驱动原生与操作系统生命周期管理），工作台设置中心亦已移除全局并发池卡片与 `host_concurrency_update` 调用，需从协议契约物理清退并发上限常量、字段及 `host_concurrency_update` 指令。
**Migration**: 仅使用 `harness_config_list` 与 `harness_config_update` 管理 `{ harnessId, enabled, customProgram }`；存量 `<data_dir>/harness-config.json` 中历史并发字段在读取时保持向后容忍忽略。
