/**
 * 三栏弹性布局宽度钳位、视口断点响应与 `RemoteNotifier` 受限分流纯逻辑模型。
 */

/** 左侧栏默认宽度及合法拖拽区间（px）。 */
export const LEFT_SIDEBAR_DEFAULT_WIDTH = 276;
export const LEFT_SIDEBAR_MIN_WIDTH = 240;
export const LEFT_SIDEBAR_MAX_WIDTH = 360;

/** 右侧面板默认宽度及合法拖拽区间（px）。 */
export const RIGHT_PANEL_DEFAULT_WIDTH = 288;
export const RIGHT_PANEL_MIN_WIDTH = 240;
export const RIGHT_PANEL_MAX_WIDTH = 640;

/** 视口宽度响应式断点（px）。 */
export const RIGHT_AUTO_COLLAPSE_BREAKPOINT = 1140;
export const MOBILE_DRAWER_BREAKPOINT = 768;

/** 工作台视口密度模式。 */
export type ViewportMode = "wide" | "compact" | "narrow";

/** 左右栏当前展开状态。 */
export interface PaneVisibilityState {
  readonly leftOpen: boolean;
  readonly rightOpen: boolean;
}

function clampFinite(value: number, min: number, max: number, fallback: number): number {
  if (!Number.isFinite(value)) {
    return fallback;
  }
  return Math.round(Math.min(max, Math.max(min, value)));
}

/** 将左侧栏宽度钳位在 `240..=360px` 之间。 */
export function clampLeftSidebarWidth(width: number): number {
  return clampFinite(
    width,
    LEFT_SIDEBAR_MIN_WIDTH,
    LEFT_SIDEBAR_MAX_WIDTH,
    LEFT_SIDEBAR_DEFAULT_WIDTH,
  );
}

/** 将右侧面板宽度钳位在 `240..=640px` 之间。 */
export function clampRightPanelWidth(width: number): number {
  return clampFinite(
    width,
    RIGHT_PANEL_MIN_WIDTH,
    RIGHT_PANEL_MAX_WIDTH,
    RIGHT_PANEL_DEFAULT_WIDTH,
  );
}

/** 根据拖拽起始宽度与水平指针位移计算钳位后的目标宽度。 */
export function computeDragWidth(
  side: "left" | "right",
  startWidth: number,
  deltaX: number,
): number {
  if (side === "left") {
    return clampLeftSidebarWidth(startWidth + deltaX);
  }
  return clampRightPanelWidth(startWidth - deltaX);
}

/** 按当前视口宽度划分壳层响应模式（`<768` 抽屉、`768..1139` 收起右栏、`>=1140` 标准三栏）。 */
export function classifyViewportMode(viewportWidth: number): ViewportMode {
  if (!Number.isFinite(viewportWidth)) {
    return "wide";
  }
  if (viewportWidth < MOBILE_DRAWER_BREAKPOINT) {
    return "narrow";
  }
  if (viewportWidth < RIGHT_AUTO_COLLAPSE_BREAKPOINT) {
    return "compact";
  }
  return "wide";
}

/** 计算给定初始视口宽度下的默认左右栏展开态。 */
export function resolveInitialPaneVisibility(viewportWidth: number): PaneVisibilityState {
  const mode = classifyViewportMode(viewportWidth);
  if (mode === "narrow") {
    return { leftOpen: false, rightOpen: false };
  }
  if (mode === "compact") {
    return { leftOpen: true, rightOpen: false };
  }
  return { leftOpen: true, rightOpen: true };
}

/**
 * 在视口尺寸变化跨越断点时协调左右栏展开状态：
 * - `<1140px` 自动收起右栏；
 * - `<768px` 左栏切换为浮层抽屉并默认收起；
 * - 从 `<768px` 恢复至桌面宽度时自动恢复固定左栏。
 */
export function reconcilePaneVisibilityOnResize(
  current: PaneVisibilityState,
  prevViewportWidth: number,
  nextViewportWidth: number,
): PaneVisibilityState {
  const prevMode = classifyViewportMode(prevViewportWidth);
  const nextMode = classifyViewportMode(nextViewportWidth);
  if (prevMode === nextMode) {
    return current;
  }

  if (nextMode === "narrow") {
    return { leftOpen: false, rightOpen: false };
  }
  if (nextMode === "compact") {
    return {
      leftOpen: prevMode === "narrow" ? true : current.leftOpen,
      rightOpen: false,
    };
  }
  return {
    leftOpen: prevMode === "narrow" ? true : current.leftOpen,
    rightOpen: current.rightOpen,
  };
}

/** 判断当前权限作用域是否属于仅允许通知中继的 `RemoteNotifier` 受限视图。 */
export function isRestrictedNotifierScope(scope: string | null | undefined): boolean {
  return scope === "remote_notifier";
}
