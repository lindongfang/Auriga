# 将桌面生产入口切换至 Vue

## Why

双入口已完成候选开发。用户要求正式采用 Vue 并清退旧代码，避免同时维护两个工作台。

## Success Criteria

- SC1 干净安装后仅构建 Vue 正式桌面，旧框架及临时入口不可达，保留协议与样式边界。
- SC2 双内核验证真实入口的连接、五区布局、输入、审批、协作、设置与销毁。保持本机偏好与远程数据边界。
- SC3 三平台检查和 Windows 同一 Release 可执行文件升级、回退、再升级有可核对记录。

## What Changes

以受测 Vue 工作台接管根路径，移除 SolidJS、独立预览、候选配置和已替代用例，迁移必要的静态与运行回归。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- desktop-shell 桌面前端工具链与单入口。
- desktop-workbench 工作台布局、消息渲染与真实宿主接入。

## Impact

涉及 clients、桌面检查、CI、测试与开发文档。不改协议、权限、宿主数据库或驱动。

## Exploration

用户明确要求正式切换，远程目录只在当前连接内存中有效。当前不生成安装器，用户确认按实际 Release 可执行文件验证回退，启用打包后另验安装器。
