# Harness 配置页兼容设计

## Context

见 [提案](proposal.md) 与 [宿主解析](../archive/2026-12-12-separate-harness-integration-routing/design.md)。目录只给轨道及推荐参数，运行项提供可选来源和移除标志，空参数和 false 可省略。

## Goals / Non-Goals

使设置页与宿主的可信分类一致。保持现有组件、布局和入口，排除宿主、协议、进程及会话改动。

## Decisions

在 settings-helpers 提取目录请求和条目展示判断，HarnessesTab 复用。目录保留 ID、名称、启用、空路径与空模式，省略来源与参数，避免依赖旧客户端兼容分支。自定义表单沿用显式来源与校验。模拟传输按夹具的内置身份赋予保护，不从轨道推导。

运行项只按 source 显示自定义徽标。参数输入沿用声明式和已有非空参数，并覆盖 capabilities.driverTrack 为 standard_acp 的内置项，包括无默认参数的 Pi。未知或缺失来源不猜测，移除要求可编辑、回调存在、removable 严格为 true 且来源非内置。远端维持现有隐藏及写入保护。

### 出站启动参数与线缆 JSON 对照表

| 阶段 | 载荷 | Observed / Override 隔离 |
| --- | --- | --- |
| 目录添加及保存 | harness_config_update | 目录 defaultArgs 仅供参考，普通保存无参数草稿省略 customArgs，显式清空传空数组 |
| 子进程与回合 | 沿用 Codex app-server --stdio、Pi 空参数、agy acp | 设置页不发下行 RPC，建会话、turn/start 未改项省略或 null，resume/load 无回环 |

## Risks / Trade-offs

旧节点可省略目录或权限字段，按空目录和无移除权降级。模拟传输验证 UI 和请求，真实派发仍以宿主既有验收为准。
