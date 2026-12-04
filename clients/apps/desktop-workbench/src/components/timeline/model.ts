/**
 * L2-2 受控安全消息、子 Agent 展开与严格权限审批原语模型。
 *
 * 分层约束：
 * 1. 允许依赖 `@auriga/contract-client` 与 `../styles/*`，严禁反向导入 `../../workbench/*`；
 * 2. 严禁使用 innerHTML 渲染任何 ACP 消息、Diff、工具输出或子 Agent 内容；
 * 3. 时间线条目协议结构由 Rust `crates/contract` 单一真源生成，工具晚完成时按稳定条目键原位更新首次 anchorSeq 位置。
 */

export type { TimelineItemKind, TimelineItemModel } from "@auriga/contract-client";
export * from "./helpers.js";
