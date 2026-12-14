# Vue 用户消息引用

## Why

候选可发送引用，历史正文尚缺旧端文件定位入口。

## Success Criteria

- SC1 保留消息原文，识别安全的前置工作区引用。
- SC2 显式点击才读取当前工作区文件并定位，保留返回路径。

## What Changes

为主会话用户消息接入协作区文件页。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 消息文件定位。

## Impact

前端纯解析，复用已有读取权限和入口。

## Exploration

对照旧 MessageCard 与行号选区规则，不把历史记录解释成文件读取授权。
