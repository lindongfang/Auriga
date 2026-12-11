# Spec Delta: desktop-workbench

## ADDED Requirements

### Requirement: 桌面工作台接入图像/外部会话能力边界并清除非图标领域硬编码 `"codex"` 特判

桌面工作台 `@auriga/desktop-workbench` MUST 保守默认新增能力位为 `false`：`ComposerDock` 依据 `supportsImageAttachments` 前置过滤与拒收图片同时放行文档附件；外部会话弹窗以非阻断态势标识支持与不支持列举/预览/恢复的驱动并兼容既有 `WKBN-029` 切换降级检查；除品牌视觉图标映射与测试夹具外，全工作台非图标业务源码 MUST 消除 `"codex"` 硬编码特判，改由公共通用驱动解析与首项可用驱动推导。

#### Scenario: 图像附件能力边界前端拦截、外部会话能力提示及全组件去 `"codex"` 特判验证

- **WHEN** 在 Vitest 单元测试与 Playwright 双内核 E2E 中运行：（1）在选中驱动声明 `supportsImageAttachments: false`（但允许文档附件）与 `supportsImageAttachments: true` 两种状态下分别触发图片选择/粘贴及普通文本文件选择；（2）打开目录外部会话弹窗校验支持与不支持 `supportsExternalSessions`/`supportsExternalPreview` 驱动的能力标记及 `WKBN-029` 切换降级兼容；（3）仅配置自定义驱动（不含 `"codex"`）打开新建弹窗、派生分支弹窗、检查器、外部预览及设置页，并运行前端类型/Lint/安全静态检查时
- **THEN** 场景（1）`supportsImageAttachments: false` 下 `<input accept>` 不包含 `image/*` 且选择/粘贴图片立即提示不支持并阻止上传（文档附件不受影响），`true` 时完整支持图片发送；场景（2）能力标签清晰反映外部列举/预览支持状态且既有降级查看流程保持可达；场景（3）非 `"codex"` 环境下默认选用首个可用驱动且展示/分支命名自然泛化，Vitest、`eslint-plugin-solid`、`tsc`、前端安全护栏与 Playwright Chromium/WebKit 双内核套件全绿通过
