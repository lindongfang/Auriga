# Vue 子代理协作

## Why

协作区目前只能展示历史子代理摘要。用户需要阅读委派过程、核对文件变更并返回当前对话。

## Success Criteria

- SC1 子历史按子标识和代际隔离。
- SC2 四档密度、复制与统一取消提示。
- SC3 快照往返与焦点。

## What Changes

在 Vue 协作区复用现有消息和快照审阅。保持旧生产。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 增加子代理详情与返回场景。

## Impact

候选、测试、迁移对照，无协议或宿主修改。

## Exploration

用户已确认协作检查归协作区。按现有协议按需读取子历史，不推测未下发的委派数据。
