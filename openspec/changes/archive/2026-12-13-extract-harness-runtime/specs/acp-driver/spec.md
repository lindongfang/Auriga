## MODIFIED Requirements

### Requirement: 多协议传输底座与宿主多驱动静态选路隔离

下行驱动传输管道 MUST 仅按 `b'\n'`（剥离可选单个前导 `b'\r'`）切分 JSONL 字节帧并保持 `4 MiB` 分配前硬上限，严禁将 `U+2028` / `U+2029` 视作行边界；传输编码器 MUST 按协议方言显式开关空行容忍策略，标准 JSON-RPC 2.0 轨道 MUST 拒收空行并触发格式错误断连；驱动错误 MUST 提供协议中立的风控/鉴权分类提示。宿主通过 `auriga-harness-runtime` 装配运行库内置的通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心，按「命中已注册原生插件 100% 走原生、未注册走通用标准 ACP」执行静态绝对二分选路，严禁运行期单次请求报错时静默跨轨回退，且 MUST 拒绝明显属于他轨格式的原生会话标识；停机时 MUST 排空多驱动后端资源。

#### Scenario: 严格 LF 分帧、方言空行开关、跨轨会话隔离与风控分类

- **WHEN** 下行标准 JSON-RPC 2.0 管道分别收到包含 `U+2028`/`U+2029` 字符的合法 JSON 行、连续空行心跳以及协议层受限错误；或调用方在命中原生插件后建连失败或向标准 ACP 轨道传入明确属于他轨前缀的原生会话标识时
- **THEN** 严格 `\n` 分帧 MUST 将含 `U+2028`/`U+2029` 的行保持完整而不提前截断，标准 JSON-RPC 2.0 空行 MUST 触发 `InvalidPayload` 断连（开启空行容忍的方言则安全跳过），错误分类提示 MUST 准确保留风控或鉴权语义，且宿主 MUST 严禁运行期静默跨轨回退并在传入跨轨会话标识时返回 `CapabilityUnsupported`

### Requirement: DriverPluginRegistry 绝对二分选路与零暗中滑轨

宿主下行驱动选路 MUST 由 `auriga-harness-runtime` 统一管理，仅保留内置通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心：
1. 凡命中 `DriverPluginRegistry` 中已注册原生插件的 `harnessId`（如 `"codex"`），建连、回合与只读请求 MUST 100% 路由至对应原生插件（如 `codex app-server --stdio`）；原生二进制缺失、未就绪或运行期返回协议错误时，宿主 MUST 直接报错引导，严禁滑轨回退至通用标准 ACP；
2. 未命中原生插件的 `harnessId`（含 `pi`、`agy` 与声明式自定义集成）一律路由至通用标准 ACP 默认引擎；
3. 生产宿主 MUST 彻底清退 `DriverTrack::Auto`、`AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 环境变量逻辑；对 `codex-thread:` 与 `acp:` 跨轨会话标识的隔离拦截继续严格生效。

#### Scenario: Auto 默认优先原生、环境变量回退 ACP 与禁止运行期静默切轨

- **WHEN** 分别执行以下测试：（1）`harnessId == "codex"` 命中已注册原生插件（覆盖二进制存在、二进制缺失/禁用及注入已废弃环境变量 `AURIGA_CODEX_DRIVER=acp` / `AURIGA_CODEX_ACP_CMD`）；（2）未注册在原生插件表的自定义声明式 `harnessId`（如 `"custom-acp"`）；（3）`"codex"` 原生建连或 `thread/start` 返回协议错误；（4）向 `StandardAcp` 传入 `codex-thread:` ID 或向 `Native` 传入 `acp:` ID 时
- **THEN** 场景（1）100% 静态路由至 Codex 原生插件（缺失直接报错、废弃环境变量完全被忽略）；场景（2）全部路由至通用标准 ACP 默认引擎；场景（3）直接返回失败绝不滑轨切换；场景（4）前置拦截并返回 `CapabilityUnsupported`
