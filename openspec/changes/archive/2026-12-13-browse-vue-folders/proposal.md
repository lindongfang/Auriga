# Vue 工作目录选择

## Why

新建会话只能手输路径，缺少既有本机和远端目录选择及创建操作。

## Success Criteria

- SC1 跨平台目录导航和路径回填。
- SC2 显式创建单层目录、校验和错误恢复。
- SC3 嵌套焦点、节点权限与迟到回执隔离。

## What Changes

为 Vue 新建会话补齐受控目录浏览和新建文件夹。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 既有目录能力迁移至 Vue 候选。

## Impact

复用现有节点命令，保留手输和生产入口。

## Exploration

不新增接口，不访问本机偏好，不引入系统路径选择器。
