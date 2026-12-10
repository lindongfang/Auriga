/**
 * L2-3 工作台壳层布局与全局 `Escape` 焦点栈统一导出入口。
 */

export {
  EscapeStackProvider,
  useEscapeHandler,
  useEscapeStack,
  useOptionalEscapeStack,
  type EscapeStackProviderProps,
} from "./escape-context.js";
export {
  ESCAPE_PASS_THROUGH,
  createEscapeStack,
  type EscapeDispatchResult,
  type EscapeEntry,
  type EscapeEventTargetLike,
  type EscapeKeyboardEventLike,
  type EscapeStackController,
  type EscapeStackSnapshotItem,
  type EscapeTier,
} from "./escape-stack.js";
export {
  LEFT_SIDEBAR_DEFAULT_WIDTH,
  LEFT_SIDEBAR_MAX_WIDTH,
  LEFT_SIDEBAR_MIN_WIDTH,
  MOBILE_DRAWER_BREAKPOINT,
  RIGHT_AUTO_COLLAPSE_BREAKPOINT,
  RIGHT_PANEL_DEFAULT_WIDTH,
  RIGHT_PANEL_MAX_WIDTH,
  RIGHT_PANEL_MIN_WIDTH,
  clampLeftSidebarWidth,
  clampRightPanelWidth,
  classifyViewportMode,
  computeDragWidth,
  isRestrictedNotifierScope,
  reconcilePaneVisibilityOnResize,
  resolveInitialPaneVisibility,
  type PaneVisibilityState,
  type ViewportMode,
} from "./layout-model.js";
export {
  ShellLayoutContext,
  useShellLayout,
  type ShellLayoutContextValue,
} from "./layout-context.js";
export {
  WorkbenchShell,
  type ShellCloseGuardSlotProps,
  type ShellRawInspectorSlotProps,
  type ShellWindowControlsProps,
  type WorkbenchShellProps,
} from "./WorkbenchShell.js";
export { WorkbenchShellPreview } from "./WorkbenchShellPreview.js";
