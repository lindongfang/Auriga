# Spec Delta: desktop-workbench

## ADDED Requirements

### Requirement: Codex 超集原生内联代码审查（session_review）受控交互入口

桌面工作台 MUST 基于当前选中会话所属驱动的能力标记 `capabilities.supportsReview`、连接写权限、节点在线态、非归档态与非外部只读预览态提供 `session_review` 原生内联代码审查交互入口（严禁硬编码驱动名称）；用户可通过右栏检视面板或 `⌘K` 命令中心打开基于 `@kobalte/core/dialog` 与全局 LIFO `Escape` 焦点栈的受控审查弹窗（零原生 `<select>`），选择 `uncommittedChanges`、`baseBranch`、`commit` 或 `custom` 四类标准 `ReviewTargetWire` 并发起 `session_review`，由主时间线实时承接审查流输出与 `FileDiff` 结果；当会话处于忙碌回合、有排队输入或有待决审批/追问时 MUST 按控制面互斥规则禁用触发并提示原因。

#### Scenario: 能力权威门控、四类目标受控弹窗与双内核全链路交互闭环

- **WHEN** 在 Vitest 单元测试与 Playwright `chromium` / `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口）依次验证：① 对 `supportsReview: true` 的活跃空闲可写会话，从右栏文件面板「启动代码审查」入口与 `⌘K` 命令中心条目分别唤起 `SessionReviewModal`，测试 `Esc` 关闭与空输入校验拦截，并依次提交 `uncommittedChanges`、`baseBranch`、`commit`（含可选标题）与 `custom` 四类 `ReviewTargetWire`；② 切换至 `supportsReview: false`（`pi` / `agy`）会话、只读作用域（`remote_notifier`）、外部只读预览会话、已归档会话及离线节点；③ 切换至活跃运行中/排队/待决审批或追问会话
- **THEN** ① 可写且支持审查的空闲会话 MUST 成功派发 `session_review` 并在主时间线实时渲染内联审查文本流与 `FileDiff` 卡片；② 不支持审查、只读作用域、外部预览、已归档或离线节点下，右栏与 `⌘K` 中的代码审查入口 MUST 严格隐藏且绝不误触发；③ 活跃运行中、排队输入或存在待决审批/追问时入口保持禁用并明确提示等待当前回合或待决交互完成；④ 全部新增 UI 与样式 MUST 满足零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零水平溢出与零控制台未捕获报错
