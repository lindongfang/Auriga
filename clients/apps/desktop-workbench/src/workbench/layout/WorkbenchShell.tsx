/**
 * L2-3 平台中立可拖拽三栏弹性工作台壳层（`WorkbenchShell`）。
 *
 * 提供：
 * - 跨桌面安全区适配的无边框拖拽顶栏（仅保留左栏开关、品牌标识、居中 ⌘K/Ctrl+K 触发器与右栏开关 ⌘J/Ctrl+J）；
 * - 可拖拽调宽（左栏 240..=360px 默认 276px；右栏 240..=640px 默认 288px）与双击复位；
 * - `<1140px` 自动收起右栏、`<768px` 左栏转浮层抽屉与实色半透明遮罩；
 * - 全局 LIFO `Escape` 焦点栈与 `StartupModeDialog` / `CloseGuard` / `RawInspectorDrawer` / `RemoteNotifier` 标准挂接。
 */

import {
  Show,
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
import { RawInspectorDrawer } from "../../components/RawInspectorDrawer.js";
import { Icon } from "../../components/ui/Icon.js";
import {
  applyDesktopThemeAttributes,
  formatShortcutHint,
  type DesktopPlatformTag,
  type ThemeScheme,
} from "../../styles/theme.js";
import type { CloseGuardSummary } from "../platform-port.js";
import { StartupModeDialog } from "../StartupModeDialog.js";
import { EscapeStackProvider } from "./escape-context.js";
import { createEscapeStack, type EscapeStackController } from "./escape-stack.js";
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

/** 启动引导对话框挂接配置。 */
export interface ShellStartupModeSlotProps {
  readonly open: boolean;
  readonly busy: boolean;
  readonly errorMessage: string | null;
  readonly onSelectMode: (mode: "local_host" | "remote_only") => void;
}

/** 窗口关闭活跃任务守护弹窗挂接配置。 */
export interface ShellCloseGuardSlotProps {
  readonly summary: CloseGuardSummary | null;
  readonly busy?: boolean | undefined;
  readonly onConfirm: () => void;
  readonly onCancel: () => void;
}

/** 原始 ACP 载荷检查器抽屉挂接配置。 */
export interface ShellRawInspectorSlotProps {
  readonly open: boolean;
  readonly item: ProjectedTimelineItem | null;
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
  readonly sidebar?: JSX.Element | undefined;
  readonly main: JSX.Element;
  readonly rightPanel?: JSX.Element | undefined;
  readonly modals?: JSX.Element | undefined;
  readonly restrictedView?: JSX.Element | undefined;

  /** 外围守护组件标准挂接参数。 */
  readonly startupModeDialog?: ShellStartupModeSlotProps | undefined;
  readonly closeGuard?: ShellCloseGuardSlotProps | undefined;
  readonly rawInspector?: ShellRawInspectorSlotProps | undefined;

  /** 可选受控宽度与开关状态（省略时由壳层内部自持）。 */
  readonly leftOpen?: boolean | undefined;
  readonly onLeftOpenChange?: ((open: boolean) => void) | undefined;
  readonly rightOpen?: boolean | undefined;
  readonly onRightOpenChange?: ((open: boolean) => void) | undefined;
  readonly leftWidth?: number | undefined;
  readonly onLeftWidthChange?: ((width: number) => void) | undefined;
  readonly rightWidth?: number | undefined;
  readonly onRightWidthChange?: ((width: number) => void) | undefined;

  /** 顶栏与快捷键回调。 */
  readonly commandPlaceholder?: string | undefined;
  readonly onOpenCommandPalette?: (() => void) | undefined;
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

export function WorkbenchShell(props: WorkbenchShellProps) {
  const stack = untrack(() => props.escapeStack) ?? createEscapeStack();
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
  const isRestricted = createMemo(() => isRestrictedNotifierScope(props.grantedScope));

  const leftOpen = createMemo(() =>
    props.leftOpen !== undefined ? props.leftOpen : internalLeftOpen(),
  );
  const rightOpen = createMemo(() => {
    if (isNarrow()) return false;
    return props.rightOpen !== undefined ? props.rightOpen : internalRightOpen();
  });
  const leftWidth = createMemo(() =>
    clampLeftSidebarWidth(
      props.leftWidth !== undefined ? props.leftWidth : internalLeftWidth(),
    ),
  );
  const rightWidth = createMemo(() =>
    clampRightPanelWidth(
      props.rightWidth !== undefined ? props.rightWidth : internalRightWidth(),
    ),
  );

  const setLeftOpen = (next: boolean): void => {
    if (props.onLeftOpenChange) {
      props.onLeftOpenChange(next);
    }
    if (props.leftOpen === undefined) {
      setInternalLeftOpen(next);
    }
  };

  const setRightOpen = (next: boolean): void => {
    autoCollapsedRight = false;
    if (props.onRightOpenChange) {
      props.onRightOpenChange(next);
    }
    if (props.rightOpen === undefined) {
      setInternalRightOpen(next);
    }
  };

  const setLeftWidth = (next: number): void => {
    const clamped = clampLeftSidebarWidth(next);
    if (props.onLeftWidthChange) {
      props.onLeftWidthChange(clamped);
    }
    if (props.leftWidth === undefined) {
      setInternalLeftWidth(clamped);
    }
  };

  const setRightWidth = (next: number): void => {
    const clamped = clampRightPanelWidth(next);
    if (props.onRightWidthChange) {
      props.onRightWidthChange(clamped);
    }
    if (props.rightWidth === undefined) {
      setInternalRightWidth(clamped);
    }
  };

  const hasRightPaneSlot = createMemo(
    () => props.rightPanel !== undefined || props.onRightOpenChange !== undefined,
  );

  // 同步文档根节点平台与三套主题属性
  createEffect(() => {
    if (typeof document !== "undefined") {
      applyDesktopThemeAttributes(document.documentElement, props.platform, props.theme);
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
    if (!props.startupModeDialog?.open) {
      return;
    }
    const unregister = stack.push({
      id: "workbench-shell:startup-mode-dialog",
      tier: "modal",
      onEscape: () => {
        // 首次启动模式引导必须由用户明确二选一，不可用 Escape 跳过
      },
    });
    onCleanup(unregister);
  });

  createEffect(() => {
    const guard = props.closeGuard;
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
    const inspector = props.rawInspector;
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

    const onResize = () => {
      const prevWidth = viewportWidth();
      const nextWidth = window.innerWidth;
      if (prevWidth === nextWidth) {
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
        if (props.onRightOpenChange) {
          props.onRightOpenChange(true);
        }
        if (props.rightOpen === undefined) {
          setInternalRightOpen(true);
        }
      } else if (reconciled.rightOpen !== currentVis.rightOpen) {
        if (props.onRightOpenChange) {
          props.onRightOpenChange(reconciled.rightOpen);
        }
        if (props.rightOpen === undefined) {
          setInternalRightOpen(reconciled.rightOpen);
        }
      }
    };

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // 若存在已展开的第三方/Kobalte 弹出层且当前栈顶非显式接管的 floating_menu，
        // 主动放行交由其自身的冒泡 DismissableLayer 优先收起下拉框。
        if (hasExpandedExternalPopperLayer() && stack.snapshot()[0]?.tier !== "floating_menu") {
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

      const lower = event.key.toLowerCase();
      if (lower === "k" && !isRestricted() && props.onOpenCommandPalette) {
        event.preventDefault();
        props.onOpenCommandPalette();
        return;
      }
      if (lower === "b" && !isRestricted()) {
        event.preventDefault();
        setLeftOpen(!leftOpen());
        return;
      }
      if ((lower === "j" || lower === "i") && !isRestricted() && hasRightPaneSlot()) {
        event.preventDefault();
        setRightOpen(!rightOpen());
      }
    };

    window.addEventListener("resize", onResize);
    window.addEventListener("keydown", onKeyDown, { capture: true });

    onCleanup(() => {
      window.removeEventListener("resize", onResize);
      window.removeEventListener("keydown", onKeyDown, { capture: true });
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

  const cmdShortcutLabel = createMemo(() => formatShortcutHint(props.platform, "K"));
  const rightShortcutLabel = createMemo(() => formatShortcutHint(props.platform, "J"));

  return (
    <EscapeStackProvider stack={stack}>
      <div
        class={draggingSide() ? "aw-shell aw-resizing-panes" : "aw-shell"}
        data-testid={props.testId ?? "workbench-shell"}
        data-viewport-mode={viewportMode()}
        data-restricted-scope={isRestricted() ? "remote_notifier" : "false"}
      >
        {/* 无边框平台中立拖拽顶栏（仅保留左栏开关、品牌标识、⌘K 搜索触发器、右栏开关 ⌘J） */}
        <header
          class="aw-topbar"
          data-tauri-drag-region=""
          data-testid="aw-topbar"
        >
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
            <div class="aw-brand-group" data-tauri-drag-region="">
              <span class="aw-brand-badge">
                <Icon name="auriga-brand" size={14} />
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
                onClick={() => props.onOpenCommandPalette?.()}
              >
                <span class="aw-cmd-trigger-text">
                  <Icon name="search" size={14} />
                  <span class="aw-cmd-trigger-label">
                    {props.commandPlaceholder ?? "搜索项目会话、工作区文件或输入命令..."}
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
        </header>

        {/* 顶栏下方全局提示/熔断告警横幅插槽 */}
        <Show when={props.topBanner}>
          <div class="aw-top-banner-slot" data-testid="aw-top-banner-slot">
            {props.topBanner}
          </div>
        </Show>

        {/* RemoteNotifier 受限视图分流 vs 常规三栏工作区 */}
        <Show
          when={!isRestricted()}
          fallback={
            <section
              class="aw-restricted-view"
              data-testid="aw-remote-notifier-view"
            >
              <Show
                when={props.restrictedView}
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
                {props.restrictedView}
              </Show>
            </section>
          }
        >
          <div class="aw-workspace" data-testid="aw-workspace">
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
                <div class="aw-slot-scroll">{props.sidebar}</div>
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
              {props.main}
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

            {/* 右侧面板 */}
            <Show when={!isNarrow() && rightOpen() && hasRightPaneSlot()}>
              <aside
                class="aw-right-panel"
                style={{ width: `${rightWidth()}px` }}
                aria-label="工作区文件与子代理检视"
                data-testid="aw-right-panel"
              >
                <div class="aw-slot-scroll">{props.rightPanel}</div>
              </aside>
            </Show>
          </div>
        </Show>

        {/* 全局模态层插槽 */}
        <Show when={props.modals !== undefined}>
          <div class="aw-modal-layer" data-testid="aw-modal-layer">
            {props.modals}
          </div>
        </Show>

        {/* 标准外围守护挂接：首次启动引导 */}
        <Show when={props.startupModeDialog}>
          {(dialog) => (
            <StartupModeDialog
              open={dialog().open}
              busy={dialog().busy}
              errorMessage={dialog().errorMessage}
              onSelectMode={dialog().onSelectMode}
            />
          )}
        </Show>

        {/* 标准外围守护挂接：活跃回合关窗守卫 */}
        <Show when={props.closeGuard}>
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
        <Show when={!isRestricted() ? props.rawInspector : undefined}>
          {(inspector) => (
            <RawInspectorDrawer
              open={inspector().open}
              item={inspector().item}
              onClose={inspector().onClose}
            />
          )}
        </Show>
      </div>
    </EscapeStackProvider>
  );
}
