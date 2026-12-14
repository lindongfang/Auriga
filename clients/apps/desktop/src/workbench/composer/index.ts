/**
 * F-05 弹性输入坞、能力选择器、工作区 `@` 引用浮层与排队/转向控制器统一导出。
 */

export {
  canonicalHarnessLabel,
  computePlanBarSummary,
  detectAtMentionTrigger,
  extractInlineHandTypedRefs,
  extractLatestPlanChecklist,
  filterEligibleAtFiles,
  formatByteSize,
  formatEffortMeta,
  formatWorkspaceChangeLabel,
  hasComposerPayload,
  isBinaryWorkspaceFile,
  mergeMentionChips,
  middleTruncateWorkspacePath,
  parseWorkspaceRefSpec,
  resolveCapabilityGateState,
  resolveComposerActionState,
  resolveComposerLockState,
  resolveEnterSubmitMode,
  resolveTopDisconnectBannerState,
  stripAtQueryOnSelect,
  validateAttachmentFile,
  buildOutboundPromptPayload,
  type CapabilityGateState,
  type ComposerActionMode,
  type ComposerActionState,
  type ComposerLockReason,
  type ComposerLockState,
  type EnabledHarnessOption,
  type PlanBarSummary,
  type QueuedPromptDisplayItem,
  type TopDisconnectBannerState,
  type WorkspaceFileCandidate,
} from "./composer-model.js";
export {
  ComposerStatusStack,
  ComposerSurfaceBanners,
  type ComposerStatusStackProps,
  type ComposerSurfaceBannersProps,
} from "./ComposerStatusStack.js";
export { CapabilitySelectors, type CapabilitySelectorsProps } from "./CapabilitySelectors.js";
export { DriverForkPopover, type DriverForkPopoverProps } from "./DriverForkPopover.js";
export { AtMentionPopover, type AtMentionPopoverProps } from "./AtMentionPopover.js";
export { ComposerChipsBar, type ComposerChipsBarProps } from "./ComposerChipsBar.js";
export { ComposerActionGroup, type ComposerActionGroupProps } from "./ComposerActionGroup.js";
export {
  ComposerDock,
  type ComposerDockProps,
  type OutboundComposerPrompt,
} from "./ComposerDock.js";
export { ComposerPreview, type ComposerPreviewMetrics } from "./ComposerPreview.js";
