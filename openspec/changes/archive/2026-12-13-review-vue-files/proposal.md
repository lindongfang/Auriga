# Vue 工作区文件审阅

## Why

协作区已接入历史预览，尚不能读取工作区正文或选择代码回到草稿。

## Success Criteria

- SC1 双源加载和回执隔离。
- SC2 只读历史与实时审阅、导航和搜索。
- SC3 新版选区引用和焦点恢复。

## What Changes

在 Vue 候选接入只读文件审阅。抽取现有纯 TypeScript 差异算法为双入口共享模块。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 增加 Vue 协作区文件场景。

## Impact

候选界面、读接口、共享差异算法与门禁测试。无新依赖和宿主协议修改。

## Exploration

用户确认将审阅迁入协作区，权限和数据来源保持现状。未下发完整补丁时明确提示。
