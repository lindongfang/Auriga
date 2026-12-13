# 扩展接收兼容与契约生成诊断
## Why
直接解析未来版本 JSON 的 TypeScript 客户端会将陌生事件透传给业务层。ts-rs 12.0.1 对 serde(other) 的重复诊断掩盖其他警告。
## Success Criteria
用户要求“先修复，再合入吧”。先通过独立验收，再走功能分支 PR 和 CI。
- SC1 原始扩展状态经共享传输端口规范化，保留已知值、顺序和其他数据。
- SC2 消除 serde(other) 噪声，保留其他诊断与 Rust 兜底，TS 与 Schema 逐字不变。
## What Changes
- 修复扩展状态接收边界并增加原始 JSON 回归。
- 仅在契约导出时特殊处理开放枚举的兜底变体。
## Capabilities
### New Capabilities
无。
### Modified Capabilities
- `client-protocol` 补充直连 TypeScript 客户端接收场景。
## Impact
仅涉及共享客户端、协议生成测试和文档，无依赖变动。
## Exploration
核对术语表和 ADR-0007。扩展操作只在上行出现，不改授权、上行及 UI。无待决项。
