# 工作台按宿主来源管理 Harness

## Why

#548 已统一宿主解析，但工作台仍会把内置 ACP 标为声明式添加，并在来源纠正后隐藏空参数编辑框。#508 需补齐工作台适配以解除 #510 的前置依赖。

## Success Criteria

- SC1 检查 HarnessesTab 添加目录项仍按 driverTrack 猜 source 的问题，按来源、参数能力及 removable 正确呈现，验证内置保护、自定义项、旧节点兼容和远端只读。
- SC2 仅改相关配置逻辑与测试，保留现有视觉结构，不做设置中心重构、不动会话入口及输入区。按范围完成双内核验收。不动 docs/prototypes、Fork 和 #535。

## What Changes

- 目录添加交由宿主判定来源和默认参数，自定义添加保留明确声明。
- 分开判断来源徽标、启动参数输入框与移除入口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 细化 Harness 配置页的回包兼容与写请求。

## Impact

仅桌面设置、模拟传输与前端测试。保持 HarnessConfigUpdateParams、静态选路、存储与依赖不变。

## Exploration

依据用户本轮范围、#508 和 #548 已归档设计。术语沿用术语表的集成实例定义，本次无新增架构决策。契约未设独立参数开关，沿用标准 ACP 参数编辑与已有参数回显。
