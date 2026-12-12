## ADDED Requirements

### Requirement: Harness 轨道与集成来源独立解析

宿主 MUST 以同一静态解析结果提供有效描述符、实际协议轨道和集成来源。集成来源 MUST 由宿主目录归属决定，移除权限 MUST 根据可信来源判定。实际协议轨道 MUST 与选定后端一致。

#### Scenario: 目录诊断探测和会话操作采用一致驱动

- **WHEN** 查询目录、运行配置或诊断，执行能力探测、新建、恢复及外部只读请求
- **THEN** Codex MUST 使用原生轨，Pi、agy 和自定义项 MUST 使用通用标准 ACP，内置项和自定义项 MUST 使用各自有效描述符及其合法配置，常规启动和恢复继续遵守原有下行入口与覆写规则

#### Scenario: 本机集成配置按可信来源保护

- **WHEN** 加载带有旧版或缺失来源字段的配置，查询清单，或本机管理员发出添加、更新及移除请求，或远端尝试修改配置
- **THEN** 内置项 MUST 报告 `builtin_plugin` 和 `removable: false`，自定义项 MUST 报告 `declarative_acp` 和 `removable: true`；篡改来源以覆盖内置项或伪装自定义项 MUST 返回 `InvalidRequest`，内置移除 MUST 返回 `removed: false`，自定义移除 MUST 生效，远端写配置 MUST 被拒绝且远端视图维持脱敏；旧客户端对内置 ACP 项提交的纯目录默认添加 MUST 归一化为内置集成并保留同名现有配置

#### Scenario: 目录不可读或驱动轨道冲突时失败关闭

- **WHEN** 驱动目录或命令注册表不可读，描述符与后端轨道冲突，或原生驱动缺失及启动失败
- **THEN** 装配或支持错误响应的调用 MUST 显式返回对应错误，并对原生故障保持通用 ACP 派发次数为零。已接管的后端 MUST 仍可在宿主停机时回收
