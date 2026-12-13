# Spec Delta

## ADDED Requirements

### Requirement: Vue 桌面单入口与跨平台工程边界

工作区 MUST 仅包含纯协议客户端和桌面工作台两个前端包。桌面以 Vue 3 构建，维持单向模块边界、严格类型、五道样式防线和三平台 CI。

#### Scenario: 干净安装与单入口构建

- **WHEN** 从干净检出安装、构建并启动桌面
- **THEN** MUST 仅从 dist/web 装配 Vue 工作台，不依赖 SolidJS、Kobalte、旧插件或模拟宿主，旧预览参数不能装配其他入口。协议包不依赖 DOM 或桌面壳，反向导入和原始 HTML 注入须被检查拦截。

#### Scenario: 双内核与原生桌面回归

- **WHEN** 在 Windows、macOS、Linux 运行桌面检查
- **THEN** MUST 验证桌面编译、原生冷启动和热附着。Chromium、WebKit 验证安全区、受控弹窗焦点、样式层次、受限滚动与防溢出。版本回退必须能用旧制品访问兼容测试数据，再次升级后仍能读取历史和本机偏好。

## REMOVED Requirements

### Requirement: 桌面前端 SolidJS 工具链、五道样式防线与双内核自动化门禁

**Reason**: 生产框架切换。
**Migration**: Vue 桌面单入口与跨平台工程边界承接工程与样式约束。

### Requirement: Vue 独立预览与旧生产入口隔离

**Reason**: 过渡入口退役。
**Migration**: 正式入口使用真实桌面桥，测试夹具仅在测试中注入。
