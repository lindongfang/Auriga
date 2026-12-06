# Spec Delta: client-protocol

## MODIFIED Requirements

### Requirement: 严守 `256 KiB` 硬上限的工作区文件列表与内联加 Blob 源码读取契约

共享通信协议 MUST 导出 `WORKSPACE_READ_FILE_MAX_BYTES`（`524_288`）与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES`（`131_072`），新增 `workspace_files_list` 与 `workspace_read_file`（支持 `<= 128 KiB` 内联与 `<= 512 KiB` 转只读 Blob 旁路，含二进制/超限与字节数元数据）；敏感结构体 MUST 脱敏 `Debug`，控制面归类 `Ephemeral`、校验 `ClientReadToken` 并委托已装配的工作区只读端口真实执行（未装配工作区适配器时返回 `CapabilityUnsupported`），同步零漂移导出 TS、JSON Schema（`44` 变体）与 `v1` 样本。

#### Scenario: 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移

- **WHEN** 编解码 `workspace_files_list`（含变更统计、`Unknown` 变更类型与 `truncated: true`）和 `workspace_read_file`（分别覆盖内联模式样本与 `blobId` 旁路模式样本，及 `exceedsSizeLimit: true` / `isBinary: true` 状态）、输出全部请求/响应 `Debug` 文本、以四类身份调用控制面接口（覆盖默认未装配适配器的占位回退与已装配工作区只读端口的真实会话校验路径），并运行无更新环境变量的 `ts_bindings`、`json_schema`、`v1/wire_samples.json` 全量回归与前端正负向类型断言时
- **THEN** 全部合法请求/响应与 `v1` 双模式样本 MUST 无损往返；`Debug` 输出 MUST 隐匿所有工作区路径、`pathPrefix`、`content` 与 `baseContent`；控制面对 `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 调用 MUST 归类为 `Ephemeral`、对空白/不存在/并发硬删除会话返回 `InvalidRequest`、在默认未装配适配器下返回 `CapabilityUnsupported` 并在装配真实宿主工作区适配器后返回真实工作区列表与源码读取结果；`contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `44` 个闭合 `CommandPayload` 变体）MUST 与 Rust 真源逐字一致且前端正负向编译断言零错误通过
