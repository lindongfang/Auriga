/**
 * L2-3 平台中立可拖拽三栏弹性工作台壳层（`WorkbenchShell`）。
 *
 * 提供：
 * - 跨桌面安全区适配的无边框拖拽顶栏（仅保留左栏开关、品牌标识、居中 ⌘K/Ctrl+K 触发器与右栏开关 ⌘J/Ctrl+J）；
 * - 可拖拽调宽（左栏 240..=360px 默认 276px；右栏 240..=640px 默认 288px）与双击复位；
 * - `<1140px` 自动收起右栏、`<768px` 左栏转浮层抽屉与实色半透明遮罩；
 * - 全局 LIFO `Escape` 焦点栈与 `CloseGuard` / `RawInspectorDrawer` / `RemoteNotifier` 标准挂接。
 */

import {
  Show,
  children,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
  untrack,
  type JSX,
} from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { ConfirmDialog } from "../../components/ConfirmDialog.js";
import { RawInspectorDrawer, type RawInspectorDrawerProps } from "../../components/RawInspectorDrawer.js";
import { Icon } from "../../components/ui/Icon.js";
import {
  applyDesktopThemeAttributes,
  formatShortcutHint,
  type DesktopPlatformTag,
  type ThemeScheme,
} from "../../styles/theme.js";
import type { CloseGuardSummary } from "../platform-port.js";
import { EscapeStackProvider } from "./escape-context.js";
import { createEscapeStack, type EscapeStackController } from "./escape-stack.js";
import { ShellLayoutContext } from "./layout-context.js";
import {
  LEFT_SIDEBAR_DEFAULT_WIDTH,
  LEFT_SIDEBAR_MAX_WIDTH,
  LEFT_SIDEBAR_MIN_WIDTH,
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
} from "./layout-model.js";

/** 窗口关闭活跃任务守护弹窗挂接配置。 */
export interface ShellCloseGuardSlotProps {
  readonly summary: CloseGuardSummary | null;
  readonly busy?: boolean | undefined;
  readonly onConfirm: () => void;
  readonly onCancel: () => void;
}

/** 原始 ACP 载荷检查器抽屉挂接配置。 */
export interface ShellRawInspectorSlotProps {
  readonly readDetail?: RawInspectorDrawerProps["readDetail"];
  readonly open: boolean;
  readonly item: ProjectedTimelineItem | null;
  readonly onClose: () => void;
}

/** Windows 无边框单顶栏窗口控制三键配置。 */
export interface ShellWindowControlsProps {
  readonly maximized: boolean;
  readonly onMinimize: () => void;
  readonly onToggleMaximize: () => void;
  readonly onClose: () => void;
}

/** `WorkbenchShell` 组件外部插槽与受控状态接口。 */
export interface WorkbenchShellProps {
  readonly platform: DesktopPlatformTag;
  readonly theme: ThemeScheme;
  readonly grantedScope?: string | null | undefined;
  readonly testId?: string | undefined;
  readonly escapeStack?: EscapeStackController | undefined;

  /** 三栏与外围标准插槽。 */
  readonly topBanner?: JSX.Element | undefined;
  readonly activityBar?: JSX.Element | undefined;
  readonly sidebar?: JSX.Element | undefined;
  readonly main: JSX.Element;
  readonly rightPanel?: JSX.Element | undefined;
  readonly modals?: JSX.Element | undefined;
  readonly restrictedView?: JSX.Element | undefined;

  /** 可选显式开关：用于外层已传递 `rightPanel` 属性但动态禁用右栏入口的场景（不触发 getter）。 */
  readonly hasRightPanel?: boolean | undefined;

  /** Windows 无边框单顶栏自绘窗口三键（仅在 Windows 桌面运行时传入）。 */
  readonly windowControls?: ShellWindowControlsProps | undefined;

  /** 可选受控宽度与开关状态（省略时由壳层内部自持）。 */
  readonly leftOpen?: boolean | undefined;
  readonly onLeftOpenChange?: ((open: boolean) => void) | undefined;
  readonly rightOpen?: boolean | undefined;
  readonly onRightOpenChange?: ((open: boolean) => void) | undefined;
  readonly leftWidth?: number | undefined;
  readonly onLeftWidthChange?: ((width: number) => void) | undefined;
  readonly rightWidth?: number | undefined;
  readonly onRightWidthChange?: ((width: number) => void) | undefined;

  /** 外围守护组件标准挂接参数。 */
  readonly closeGuard?: ShellCloseGuardSlotProps | undefined;
  readonly rawInspector?: ShellRawInspectorSlotProps | undefined;

  /** 顶栏与快捷键回调。 */
  readonly commandPlaceholder?: string | undefined;
  readonly onOpenCommandPalette?: (() => void) | undefined;
  readonly onToggleSettings?: (() => void) | undefined;
}

function readWindowWidth(): number {
  return typeof window !== "undefined" ? window.innerWidth : 1280;
}

/**
 * 检测当前是否存在已展开且未显式接入 `EscapeStack` 的 Kobalte / ARIA 浮动弹出层，
 * 防止捕获阶段监听截胡下拉菜单自身的 `DismissableLayer` 关闭逻辑。
 */
function hasExpandedExternalPopperLayer(): boolean {
  if (typeof document === "undefined") {
    return false;
  }
  return (
    document.querySelector(
      '[data-popper-positioner], [role="listbox"][data-expanded], [role="menu"][data-expanded]',
    ) !== null
  );
}

/**
 * 在 `<EscapeStackProvider>` 内部仅求值一次可空 JSX 插槽（避免 SolidJS getter 重复构造子组件）。
 * 若插槽求值结果为非空值，则渲染对应容器包裹节点。
 */
function SingleRenderSlot(props: {
  readonly content: JSX.Element | undefined;
  readonly class: string;
  readonly testId: string;
}) {
  const resolved = children(() => props.content);
  return (
    <Show when={resolved() !== undefined}>
      <div class={props.class} data-testid={props.testId}>
        {resolved()}
      </div>
    </Show>
  );
}

/**
 * 受限视图插槽包装器：仅在受限视图挂载时单次求值自定义 `restrictedView`，缺省渲染安全提示卡。
 */
function RestrictedViewSlot(props: {
  readonly content: JSX.Element | undefined;
}) {
  const resolved = children(() => props.content);
  return (
    <Show
      when={resolved() !== undefined}
      fallback={
        <div class="aw-restricted-card">
          <div class="aw-restricted-header">
            <Icon name="radio" size={16} />
            <span>RemoteNotifier 受限只读中继视图</span>
          </div>
          <p class="aw-restricted-desc">
            当前连接以 <code>remote_notifier</code> 权限接入，仅允许中继通知摘要；会话目录、时间线正文与宿主管控面板已按安全边界隐藏。
          </p>
        </div>
      }
    >
      {resolved()}
    </Show>
  );
}

interface WorkbenchShellBodyProps {
  readonly shellProps: WorkbenchShellProps;
  readonly stack: EscapeStackController;
}

function WorkbenchShellBody(bodyProps: WorkbenchShellBodyProps) {
  const stack = untrack(() => bodyProps.stack);
  const initialWidth = readWindowWidth();
  const initialVisibility = resolveInitialPaneVisibility(initialWidth);

  const [viewportWidth, setViewportWidth] = createSignal(initialWidth);
  const [internalLeftOpen, setInternalLeftOpen] = createSignal(initialVisibility.leftOpen);
  const [internalRightOpen, setInternalRightOpen] = createSignal(initialVisibility.rightOpen);
  const [internalLeftWidth, setInternalLeftWidth] = createSignal(LEFT_SIDEBAR_DEFAULT_WIDTH);
  const [internalRightWidth, setInternalRightWidth] = createSignal(RIGHT_PANEL_DEFAULT_WIDTH);
  const [draggingSide, setDraggingSide] = createSignal<"left" | "right" | null>(null);

  let autoCollapsedRight = false;

  const viewportMode = createMemo(() => classifyViewportMode(viewportWidth()));
  const isNarrow = createMemo(() => viewportMode() === "narrow");
  const isRestricted = createMemo(() =>
    isRestrictedNotifierScope(bodyProps.shellProps.grantedScope),
  );

  const leftOpen = createMemo(() =>
    bodyProps.shellProps.leftOpen !== undefined
      ? bodyProps.shellProps.leftOpen
      : internalLeftOpen(),
  );
  const rightOpen = createMemo(() => {
    if (isNarrow()) return false;
    return bodyProps.shellProps.rightOpen !== undefined
      ? bodyProps.shellProps.rightOpen
      : internalRightOpen();
  });
  const leftWidth = createMemo(() =>
    clampLeftSidebarWidth(
      bodyProps.shellProps.leftWidth !== undefined
        ? bodyProps.shellProps.leftWidth
        : internalLeftWidth(),
    ),
  );
  const rightWidth = createMemo(() =>
    clampRightPanelWidth(
      bodyProps.shellProps.rightWidth !== undefined
        ? bodyProps.shellProps.rightWidth
        : internalRightWidth(),
    ),
  );

  const setLeftOpen = (next: boolean): void => {
    if (bodyProps.shellProps.onLeftOpenChange) {
      bodyProps.shellProps.onLeftOpenChange(next);
    }
    if (bodyProps.shellProps.leftOpen === undefined) {
      setInternalLeftOpen(next);
    }
  };

  const setRightOpen = (next: boolean): void => {
    autoCollapsedRight = false;
    if (bodyProps.shellProps.onRightOpenChange) {
      bodyProps.shellProps.onRightOpenChange(next);
    }
    if (bodyProps.shellProps.rightOpen === undefined) {
      setInternalRightOpen(next);
    }
  };

  const setLeftWidth = (next: number): void => {
    const clamped = clampLeftSidebarWidth(next);
    if (bodyProps.shellProps.onLeftWidthChange) {
      bodyProps.shellProps.onLeftWidthChange(clamped);
    }
    if (bodyProps.shellProps.leftWidth === undefined) {
      setInternalLeftWidth(clamped);
    }
  };

  const setRightWidth = (next: number): void => {
    const clamped = clampRightPanelWidth(next);
    if (bodyProps.shellProps.onRightWidthChange) {
      bodyProps.shellProps.onRightWidthChange(clamped);
    }
    if (bodyProps.shellProps.rightWidth === undefined) {
      setInternalRightWidth(clamped);
    }
  };

  // 使用属性存在性检测与显式开关判定右栏及活动栏可用性，严禁提前读取插槽 getter 引发幽灵实例化
  const hasRightPaneSlot = createMemo(() => {
    if (bodyProps.shellProps.hasRightPanel !== undefined) {
      return bodyProps.shellProps.hasRightPanel;
    }
    return (
      bodyProps.shellProps.onRightOpenChange !== undefined ||
      "rightPanel" in bodyProps.shellProps
    );
  });
  const hasActivityBarSlot = createMemo(() => "activityBar" in bodyProps.shellProps);

  // 同步文档根节点平台与三套主题属性
  createEffect(() => {
    if (typeof document !== "undefined") {
      applyDesktopThemeAttributes(
        document.documentElement,
        bodyProps.shellProps.platform,
        bodyProps.shellProps.theme,
      );
    }
  });

  // 注册窄视口抽屉至全局 LIFO Escape 焦点栈
  createEffect(() => {
    if (!isNarrow() || !leftOpen() || isRestricted()) {
      return;
    }
    const unregister = stack.push({
      id: "workbench-shell:mobile-sidebar",
      tier: "modal",
      onEscape: () => {
        setLeftOpen(false);
      },
    });
    onCleanup(unregister);
  });

  // 注册外围守护模态层至全局 Escape 栈，防止按键穿透误操作
  createEffect(() => {
    const guard = bodyProps.shellProps.closeGuard;
    if (!guard || guard.summary === null) {
      return;
    }
    const unregister = stack.push({
      id: "workbench-shell:close-guard",
      tier: "modal",
      onEscape: () => {
        if (!guard.busy) {
          guard.onCancel();
        }
      },
    });
    onCleanup(unregister);
  });

  createEffect(() => {
    const inspector = bodyProps.shellProps.rawInspector;
    if (isRestricted() || !inspector || !inspector.open || inspector.item === null) {
      return;
    }
    const unregister = stack.push({
      id: "workbench-shell:raw-inspector",
      tier: "modal",
      onEscape: () => {
        inspector.onClose();
      },
    });
    onCleanup(unregister);
  });

  // 监听视口宽度变化与全局快捷键（捕获阶段优先调度 EscapeStack）
  onMount(() => {
    if (typeof window === "undefined") {
      return;
    }

    const syncViewportWidth = (nextWidth: number) => {
      const prevWidth = viewportWidth();
      if (!Number.isFinite(nextWidth) || nextWidth <= 0 || prevWidth === nextWidth) {
        return;
      }
      const prevMode = classifyViewportMode(prevWidth);
      const nextMode = classifyViewportMode(nextWidth);
      const currentVis = { leftOpen: leftOpen(), rightOpen: rightOpen() };
      const reconciled = reconcilePaneVisibilityOnResize(currentVis, prevWidth, nextWidth);

      if (prevMode === "wide" && nextMode !== "wide" && currentVis.rightOpen) {
        autoCollapsedRight = true;
      }

      setViewportWidth(nextWidth);

      if (reconciled.leftOpen !== currentVis.leftOpen) {
        setLeftOpen(reconciled.leftOpen);
      }

      if (nextMode === "wide" && prevMode !== "wide" && autoCollapsedRight) {
        autoCollapsedRight = false;
        if (bodyProps.shellProps.onRightOpenChange) {
          bodyProps.shellProps.onRightOpenChange(true);
        }
        if (bodyProps.shellProps.rightOpen === undefined) {
          setInternalRightOpen(true);
        }
      } else if (reconciled.rightOpen !== currentVis.rightOpen) {
        if (bodyProps.shellProps.onRightOpenChange) {
          bodyProps.shellProps.onRightOpenChange(reconciled.rightOpen);
        }
        if (bodyProps.shellProps.rightOpen === undefined) {
          setInternalRightOpen(reconciled.rightOpen);
        }
      }
    };

    const onResize = () => {
      const rootWidth = document.documentElement?.clientWidth ?? 0;
      syncViewportWidth(rootWidth > 0 ? rootWidth : window.innerWidth);
    };

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // 仅检视首个激活态（active === true）条目的层级；
        // 避免停用态 floating_menu 阻塞未入栈 Kobalte 下拉层放行。
        const topActiveTier = stack.snapshot().find((item) => item.active)?.tier;
        if (hasExpandedExternalPopperLayer() && topActiveTier !== "floating_menu") {
          return;
        }
        stack.handleKeyDown(event);
        return;
      }

      if (event.isComposing) {
        return;
      }

      const hasMod = event.metaKey || event.ctrlKey;
      if (!hasMod || event.altKey) {
        return;
      }

      // 阻断性外围守护弹窗（关窗守卫）打开时屏蔽底层快捷键面板与栏切换
      const isBlockingGuardOpen =
        bodyProps.shellProps.closeGuard !== undefined &&
        bodyProps.shellProps.closeGuard.summary !== null;
      if (isBlockingGuardOpen) {
        return;
      }

      const triggerOpenCommandPalette = () => {
        if (!bodyProps.shellProps.onOpenCommandPalette) {
          return;
        }
        // 打开全局命令中心前互斥关闭全部底层浮动菜单（如 @ 文件引用浮层），保障 Escape LIFO 退栈顺序
        stack.dismissTier("floating_menu");
        bodyProps.shellProps.onOpenCommandPalette();
      };

      const triggerToggleSettings = () => {
        if (!bodyProps.shellProps.onToggleSettings) {
          return;
        }
        stack.dismissTier("floating_menu");
        bodyProps.shellProps.onToggleSettings();
      };

      const lower = event.key.toLowerCase();
      if (
        !event.shiftKey &&
        (event.key === "," || event.code === "Comma") &&
        bodyProps.shellProps.onToggleSettings
      ) {
        event.preventDefault();
        triggerToggleSettings();
        return;
      }
      if (lower === "k" && !isRestricted() && bodyProps.shellProps.onOpenCommandPalette) {
        event.preventDefault();
        triggerOpenCommandPalette();
        return;
      }
      if (lower === "b" && !isRestricted()) {
        event.preventDefault();
        setLeftOpen(!leftOpen());
        return;
      }
      if (
        (lower === "j" || lower === "i") &&
        !isRestricted() &&
        !isNarrow() &&
        hasRightPaneSlot()
      ) {
        event.preventDefault();
        setRightOpen(!rightOpen());
      }
    };

    window.addEventListener("resize", onResize);
    window.addEventListener("keydown", onKeyDown, { capture: true });

    let resizeObserver: ResizeObserver | null = null;
    const rootEl = typeof document !== "undefined" ? document.documentElement : null;
    if (typeof ResizeObserver !== "undefined" && rootEl) {
      resizeObserver = new ResizeObserver((entries) => {
        const entryWidth = Math.round(entries[0]?.contentRect.width ?? 0);
        const fallbackWidth = rootEl.clientWidth > 0 ? rootEl.clientWidth : window.innerWidth;
        syncViewportWidth(entryWidth > 0 ? entryWidth : fallbackWidth);
      });
      resizeObserver.observe(rootEl);
    }

    onCleanup(() => {
      window.removeEventListener("resize", onResize);
      window.removeEventListener("keydown", onKeyDown, { capture: true });
      resizeObserver?.disconnect();
    });
  });

  // 分隔条拖拽状态管理（在 unmount 时确保清理）
  let cleanupDragListeners: (() => void) | null = null;
  onCleanup(() => {
    cleanupDragListeners?.();
    cleanupDragListeners = null;
  });

  const startDragSash = (side: "left" | "right", event: PointerEvent): void => {
    if (event.button !== 0 || typeof window === "undefined") {
      return;
    }
    event.preventDefault();
    cleanupDragListeners?.();

    const startX = event.clientX;
    const startWidth = side === "left" ? leftWidth() : rightWidth();
    setDraggingSide(side);

    const onPointerMove = (moveEvent: PointerEvent) => {
      const nextWidth = computeDragWidth(side, startWidth, moveEvent.clientX - startX);
      if (side === "left") {
        setLeftWidth(nextWidth);
      } else {
        setRightWidth(nextWidth);
      }
    };

    const stopDrag = () => {
      setDraggingSide(null);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", stopDrag);
      window.removeEventListener("pointercancel", stopDrag);
      cleanupDragListeners = null;
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", stopDrag);
    window.addEventListener("pointercancel", stopDrag);
    cleanupDragListeners = stopDrag;
  };

  const handleSashKeyDown = (side: "left" | "right", event: KeyboardEvent): void => {
    const step = event.shiftKey ? 24 : 12;
    if (event.key === "Home") {
      event.preventDefault();
      if (side === "left") setLeftWidth(LEFT_SIDEBAR_DEFAULT_WIDTH);
      else setRightWidth(RIGHT_PANEL_DEFAULT_WIDTH);
      return;
    }
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") {
      return;
    }
    event.preventDefault();
    const delta = event.key === "ArrowRight" ? step : -step;
    if (side === "left") {
      setLeftWidth(leftWidth() + delta);
    } else {
      setRightWidth(rightWidth() - delta);
    }
  };

  const cmdShortcutLabel = createMemo(() =>
    formatShortcutHint(bodyProps.shellProps.platform, "K"),
  );
  const rightShortcutLabel = createMemo(() =>
    formatShortcutHint(bodyProps.shellProps.platform, "J"),
  );

  return (
    <ShellLayoutContext.Provider
      value={{
        isNarrow,
        hasExternalActivityBar: () =>
          hasActivityBarSlot() && !isNarrow() && !isRestricted(),
      }}
    >
      <div
        class={draggingSide() ? "aw-shell aw-resizing-panes" : "aw-shell"}
        data-testid={bodyProps.shellProps.testId ?? "workbench-shell"}
        data-viewport-mode={viewportMode()}
        data-restricted-scope={isRestricted() ? "remote_notifier" : "false"}
      >
        {/* 无边框平台中立拖拽顶栏（仅保留左栏开关、品牌标识、⌘K 搜索触发器、右栏开关 ⌘J 与 Windows 自绘窗口三键） */}
        <header class="aw-topbar" data-tauri-drag-region="" data-testid="aw-topbar">
          <div class="aw-topbar-left" data-tauri-drag-region="">
            <Show when={!isRestricted()}>
              <button
                type="button"
                class="aw-icon-btn"
                title="折叠/展开左侧边栏"
                aria-label="折叠/展开左侧边栏"
                aria-pressed={leftOpen()}
                data-testid="aw-toggle-sidebar-btn"
                onClick={() => setLeftOpen(!leftOpen())}
              >
                <Icon name="panel-left" size={16} />
              </button>
            </Show>
            <div class="aw-brand-group" data-tauri-drag-region="deep">
              <span class="aw-brand-badge">
                <Icon name="auriga-brand" size={26} />
              </span>
              <span class="aw-brand-name">Auriga</span>
            </div>
          </div>

          <div class="aw-topbar-center" data-tauri-drag-region="">
            <Show when={!isRestricted()}>
              <button
                type="button"
                class="aw-cmd-trigger"
                title="打开全局命令与搜索面板"
                data-testid="aw-open-cmd-btn"
                onClick={() => {
                  stack.dismissTier("floating_menu");
                  bodyProps.shellProps.onOpenCommandPalette?.();
                }}
              >
                <span class="aw-cmd-trigger-text">
                  <Icon name="search" size={14} />
                  <span class="aw-cmd-trigger-label">
                    {bodyProps.shellProps.commandPlaceholder ??
                      "搜索项目会话、工作区文件或输入命令..."}
                  </span>
                </span>
                <kbd class="aw-kbd" data-testid="aw-cmd-kbd">
                  {cmdShortcutLabel()}
                </kbd>
              </button>
            </Show>
          </div>

          <div class="aw-topbar-right" data-tauri-drag-region="">
            <Show when={!isRestricted() && !isNarrow() && hasRightPaneSlot()}>
              <button
                type="button"
                class="aw-icon-btn"
                title="切换右侧代码与子代理面板"
                aria-label="切换右侧代码与子代理面板"
                aria-pressed={rightOpen()}
                data-testid="aw-toggle-right-btn"
                onClick={() => setRightOpen(!rightOpen())}
              >
                <Icon name="panel-right" size={16} />
                <kbd class="aw-kbd aw-kbd-right" data-testid="aw-right-kbd">
                  {rightShortcutLabel()}
                </kbd>
              </button>
            </Show>
          </div>

          <Show when={bodyProps.shellProps.windowControls}>
            {(ctrl) => (
              <div
                class="aw-window-controls"
                data-tauri-drag-region="false"
                data-no-drag=""
                data-testid="aw-window-controls"
              >
                <button
                  type="button"
                  class="aw-win-ctrl-btn"
                  data-testid="aw-win-minimize-btn"
                  aria-label="最小化窗口"
                  title="最小化"
                  onClick={() => ctrl().onMinimize()}
                >
                  <Icon name="window-minimize" size={12} />
                </button>
                <button
                  type="button"
                  class="aw-win-ctrl-btn"
                  data-testid="aw-win-maximize-btn"
                  aria-label={ctrl().maximized ? "还原窗口" : "最大化窗口"}
                  title={ctrl().maximized ? "还原" : "最大化"}
                  onClick={() => ctrl().onToggleMaximize()}
                >
                  <Icon
                    name={ctrl().maximized ? "window-restore" : "window-maximize"}
                    size={12}
                  />
                </button>
                <button
                  type="button"
                  class="aw-win-ctrl-btn is-close"
                  data-testid="aw-win-close-btn"
                  aria-label="关闭窗口"
                  title="关闭"
                  onClick={() => ctrl().onClose()}
                >
                  <Icon name="window-close" size={12} />
                </button>
              </div>
            )}
          </Show>
        </header>

        {/* 顶栏下方全局提示/状态告警横幅插槽（单次求值） */}
        <Show when={"topBanner" in bodyProps.shellProps}>
          <SingleRenderSlot
            content={bodyProps.shellProps.topBanner}
            class="aw-top-banner-slot"
            testId="aw-top-banner-slot"
          />
        </Show>

        {/* RemoteNotifier 受限视图分流 vs 常规三栏工作区 */}
        <Show
          when={!isRestricted()}
          fallback={
            <section class="aw-restricted-view" data-testid="aw-remote-notifier-view">
              <RestrictedViewSlot content={bodyProps.shellProps.restrictedView} />
            </section>
          }
        >
          <div class="aw-workspace" data-testid="aw-workspace">
            {/* 宽屏/中屏最左侧垂直活动栏插槽（<768px 窄视口收起外置固定条，改在左栏抽屉内部切换） */}
            <Show when={!isNarrow() && hasActivityBarSlot()}>
              <SingleRenderSlot
                content={bodyProps.shellProps.activityBar}
                class="aw-activity-bar-slot"
                testId="aw-activity-bar-slot"
              />
            </Show>

            {/* 窄视口左栏抽屉实色半透明遮罩 */}
          <Show when={isNarrow() && leftOpen()}>
            <div
              class="aw-sidebar-backdrop"
              data-testid="aw-sidebar-backdrop"
              onClick={() => setLeftOpen(false)}
            />
          </Show>

          {/* 左侧栏（宽屏固定栏 / <768px 浮层抽屉） */}
          <Show when={leftOpen()}>
            <aside
              class={isNarrow() ? "aw-sidebar aw-sidebar-drawer" : "aw-sidebar"}
              style={{ width: `${leftWidth()}px` }}
              aria-label="项目与会话导航"
              data-testid="aw-left-sidebar"
            >
              <div class="aw-slot-scroll">{bodyProps.shellProps.sidebar}</div>
            </aside>
          </Show>

          {/* 左侧拖拽分隔条 */}
          <Show when={!isNarrow() && leftOpen()}>
            <div
              class="aw-sash"
              role="separator"
              tabIndex={0}
              aria-orientation="vertical"
              aria-label="调整左侧栏宽度"
              aria-valuemin={LEFT_SIDEBAR_MIN_WIDTH}
              aria-valuemax={LEFT_SIDEBAR_MAX_WIDTH}
              aria-valuenow={leftWidth()}
              title="拖拽调整左栏宽度 · 双击复位 (276px)"
              data-testid="aw-sash-left"
              data-dragging={draggingSide() === "left" ? "true" : "false"}
              onPointerDown={(ev) => startDragSash("left", ev)}
              onDblClick={() => setLeftWidth(LEFT_SIDEBAR_DEFAULT_WIDTH)}
              onKeyDown={(ev) => handleSashKeyDown("left", ev)}
            />
          </Show>

          {/* 中央主画布 */}
          <main class="aw-main" data-testid="aw-main-canvas">
            {bodyProps.shellProps.main}
          </main>

          {/* 右侧拖拽分隔条 */}
          <Show when={!isNarrow() && rightOpen() && hasRightPaneSlot()}>
            <div
              class="aw-sash"
              role="separator"
              tabIndex={0}
              aria-orientation="vertical"
              aria-label="调整右侧面板宽度"
              aria-valuemin={RIGHT_PANEL_MIN_WIDTH}
              aria-valuemax={RIGHT_PANEL_MAX_WIDTH}
              aria-valuenow={rightWidth()}
              title="拖拽调整右侧面板宽度 · 双击复位 (288px)"
              data-testid="aw-sash-right"
              data-dragging={draggingSide() === "right" ? "true" : "false"}
              onPointerDown={(ev) => startDragSash("right", ev)}
              onDblClick={() => setRightWidth(RIGHT_PANEL_DEFAULT_WIDTH)}
              onKeyDown={(ev) => handleSashKeyDown("right", ev)}
            />
          </Show>

          {/* 右侧面板（仅在展开时单次求值与挂载，严禁在收起/窄视口/受限态幽灵实例化） */}
          <Show when={!isNarrow() && rightOpen() && hasRightPaneSlot()}>
            <aside
              class="aw-right-panel"
              style={{ width: `${rightWidth()}px` }}
              aria-label="工作区文件与子代理检视"
              data-testid="aw-right-panel"
            >
              <div class="aw-slot-scroll">{bodyProps.shellProps.rightPanel}</div>
            </aside>
          </Show>
        </div>
      </Show>

      {/* 全局模态层插槽（单次求值） */}
      <Show when={"modals" in bodyProps.shellProps}>
        <SingleRenderSlot
          content={bodyProps.shellProps.modals}
          class="aw-modal-layer"
          testId="aw-modal-layer"
        />
      </Show>

      {/* 标准外围守护挂接：活跃回合关窗守卫 */}
      <Show when={bodyProps.shellProps.closeGuard}>
        {(guard) => (
          <ConfirmDialog
            open={guard().summary !== null}
            testId="close-guard-confirm-dialog"
            title="后台仍有活跃任务或待决审批"
            description={`当前存在 ${guard().summary?.activeRuns ?? 0} 个运行中任务、${guard().summary?.pendingApprovals ?? 0} 项待决审批。确认关闭窗口后，后台宿主与活跃任务将继续在后台运行。`}
            confirmLabel={guard().busy ? "正在关闭…" : "仍要关闭窗口"}
            cancelLabel="取消"
            danger={false}
            busy={guard().busy}
            onCancel={guard().onCancel}
            onConfirm={guard().onConfirm}
          />
        )}
      </Show>

      {/* 标准外围守护挂接：原始 ACP 载荷检查器抽屉（RemoteNotifier 受限视图物理屏蔽） */}
      <Show when={!isRestricted() ? bodyProps.shellProps.rawInspector : undefined}>
        {(inspector) => (
          <RawInspectorDrawer
            open={inspector().open}
            item={inspector().item}
            readDetail={inspector().readDetail}
            onClose={inspector().onClose}
          />
        )}
      </Show>
      </div>
    </ShellLayoutContext.Provider>
  );
}

export function WorkbenchShell(props: WorkbenchShellProps) {
  const stack = untrack(() => props.escapeStack) ?? createEscapeStack();
  return (
    <EscapeStackProvider stack={stack}>
      <WorkbenchShellBody shellProps={props} stack={stack} />
    </EscapeStackProvider>
  );
}
