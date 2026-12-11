/**
 * F-01 独立壳层自检与双内核 E2E 验证视图（挂载于 `/?shell-preview=1`）。
 *
 * 用于在正式根入口切换（#316 I-01）合入前，对三主题设计令牌、平台安全区、
 * 单色矢量图标库、三栏可拖拽分隔条、窄视口抽屉零溢出与 LIFO `Escape` 焦点栈
 * 及外围守护标准插槽进行独立交互与自动化验收。
 */

import { For, Show, createMemo, createSignal, onMount, untrack } from "solid-js";
import type { ProjectedTimelineItem } from "@auriga/contract-client";
import { PlatformSelect } from "../../components/PlatformSelect.js";
import { SelectField, type SelectFieldOption } from "../../components/SelectField.js";
import { DriverIcon, ICON_NAMES, Icon } from "../../components/ui/index.js";
import {
  THEME_METADATA,
  THEME_SCHEMES,
  type CanonicalThemeScheme,
  type DesktopPlatformTag,
} from "../../styles/theme.js";
import type { CloseGuardSummary } from "../platform-port.js";
import { useEscapeHandler } from "./escape-context.js";
import { WorkbenchShell } from "./WorkbenchShell.js";

const PREVIEW_SELECT_OPTIONS: readonly SelectFieldOption[] = [
  { value: "alpha", label: "选项 Alpha" },
  { value: "beta", label: "选项 Beta" },
];

const SAMPLE_TIMELINE_ITEM: ProjectedTimelineItem = {
  itemKey: "preview-item-1",
  anchorSeq: 1,
  lastItemEventSeq: 1,
  turnIndex: 0,
  kind: "assistant_message",
  isComplete: true,
  text: "Auriga F-01 Shell Preview Payload",
  subagentSessionId: null,
  delegation: null,
  approvalCard: null,
  promptStatus: null,
  fileDiff: null,
  turnUsage: null,
  compactedAtMs: null,
  createdAtMs: null,
  payloadRawBytes: null,
  planChecklist: null,
  elicitationCard: null,
  diagnosticNotice: null,
};

declare global {
  interface Window {
    __aurigaShellPreviewMetrics?: () => {
      readonly rightInitCount: number;
      readonly rightMountCount: number;
      readonly modalsInitCount: number;
      readonly modalsMountCount: number;
    };
  }
}

function PreviewRightPanel(props: {
  readonly wideLines: readonly string[];
  readonly onInit: () => void;
  readonly onMountReport: () => void;
}) {
  untrack(() => props.onInit());
  onMount(() => {
    props.onMountReport();
  });

  return (
    <div style={{ padding: "12px", display: "flex", "flex-direction": "column", gap: "8px" }}>
      <div style={{ display: "flex", "align-items": "center", gap: "6px", "font-weight": 600 }}>
        <Icon name="code-2" size={15} />
        <span>右侧代码与子代理面板插槽</span>
      </div>
      <For each={props.wideLines}>
        {(line) => (
          <div class="tl-code-block" style={{ "font-size": "12px" }}>
            {line}
          </div>
        )}
      </For>
    </div>
  );
}

function PreviewEscapeLab(props: {
  readonly floatingMenuOpen: boolean;
  readonly inactiveFloatingRegistered: boolean;
  readonly modalSubstateOpen: boolean;
  readonly modalOpen: boolean;
  readonly inlineEditOpen: boolean;
  readonly modalSelectVal: string;
  readonly onModalSelectChange: (v: string) => void;
  readonly onCloseFloatingMenu: () => void;
  readonly onCloseModalSubstate: () => void;
  readonly onCloseModal: () => void;
  readonly onCloseInlineEdit: () => void;
  readonly onInit: () => void;
  readonly onMountReport: () => void;
}) {
  untrack(() => props.onInit());
  onMount(() => {
    props.onMountReport();
  });

  useEscapeHandler(() =>
    props.inactiveFloatingRegistered
      ? {
          id: "preview:inactive-floating-menu",
          tier: "floating_menu",
          isActive: () => false,
          onEscape: () => {
            // 停用态条目绝不应被触发，也不应阻止未入栈 Kobalte 浮层放行
          },
        }
      : null,
  );

  useEscapeHandler(() =>
    props.floatingMenuOpen
      ? {
          id: "preview:floating-menu",
          tier: "floating_menu",
          onEscape: props.onCloseFloatingMenu,
        }
      : null,
  );

  useEscapeHandler(() =>
    props.modalSubstateOpen
      ? {
          id: "preview:modal-substate",
          tier: "modal_substate",
          onEscape: props.onCloseModalSubstate,
        }
      : null,
  );

  useEscapeHandler(() =>
    props.modalOpen
      ? {
          id: "preview:modal",
          tier: "modal",
          onEscape: props.onCloseModal,
        }
      : null,
  );

  useEscapeHandler(() =>
    props.inlineEditOpen
      ? {
          id: "preview:inline-edit",
          tier: "inline_edit",
          onEscape: props.onCloseInlineEdit,
        }
      : null,
  );

  return (
    <>
      <Show when={props.modalOpen}>
        <div class="aw-modal-backdrop" data-testid="preview-modal">
          <div class="aw-modal-card" style={{ padding: "16px", gap: "10px" }}>
            <div style={{ display: "flex", "justify-content": "space-between", "align-items": "center" }}>
              <strong>测试模态框（Tier 3）</strong>
              <button
                type="button"
                class="desktop-button"
                data-testid="preview-close-modal-btn"
                onClick={() => props.onCloseModal()}
              >
                关闭
              </button>
            </div>
            <SelectField
              options={PREVIEW_SELECT_OPTIONS}
              value={props.modalSelectVal}
              onChange={props.onModalSelectChange}
              ariaLabel="模态框内测试下拉"
              testId="preview-modal-select"
            />
            <Show when={props.modalSubstateOpen}>
              <div
                class="aw-popover-surface"
                style={{ padding: "10px" }}
                data-testid="preview-modal-substate"
              >
                模态框内二级搜索/选行子态（Tier 2）
              </div>
            </Show>
          </div>
        </div>
      </Show>

      <Show when={props.floatingMenuOpen}>
        <div
          class="aw-popover-surface"
          style={{
            position: "fixed",
            top: "52px",
            right: "20px",
            padding: "10px 12px",
            "z-index": 90,
          }}
          data-testid="preview-floating-menu"
        >
          浮动下拉菜单（Tier 1）
        </div>
      </Show>
    </>
  );
}

export function WorkbenchShellPreview() {
  const params =
    typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;
  const initialScope = params?.get("scope") ?? "local_owner";
  const initialRawOpen = params?.get("raw") === "1";
  const enableWinControlsPreview = params?.get("winControls") === "1";

  let rightInitCount = 0;
  let rightMountCount = 0;
  let modalsInitCount = 0;
  let modalsMountCount = 0;

  if (typeof window !== "undefined") {
    window.__aurigaShellPreviewMetrics = () => ({
      rightInitCount,
      rightMountCount,
      modalsInitCount,
      modalsMountCount,
    });
  }

  const [platform, setPlatform] = createSignal<DesktopPlatformTag>("tauri-windows");
  const [theme, setTheme] = createSignal<CanonicalThemeScheme>("obsidian");
  const [grantedScope, setGrantedScope] = createSignal<string>(initialScope);

  const [floatingMenuOpen, setFloatingMenuOpen] = createSignal(false);
  const [inactiveFloatingRegistered, setInactiveFloatingRegistered] = createSignal(false);
  const [modalSubstateOpen, setModalSubstateOpen] = createSignal(false);
  const [modalOpen, setModalOpen] = createSignal(false);
  const [inlineEditOpen, setInlineEditOpen] = createSignal(false);
  const [activeTurnRunning, setActiveTurnRunning] = createSignal(true);
  const [wideLines, setWideLines] = createSignal<string[]>([]);
  const [iconStrokeWidth, setIconStrokeWidth] = createSignal(1.5);

  const [closeGuardSummary, setCloseGuardSummary] = createSignal<CloseGuardSummary | null>(null);
  const [closeGuardBusy, setCloseGuardBusy] = createSignal(false);
  const [closeGuardOutcome, setCloseGuardOutcome] = createSignal<string | null>(null);
  const [rawInspectorOpen, setRawInspectorOpen] = createSignal(initialRawOpen);
  const [cmdOpenCount, setCmdOpenCount] = createSignal(0);
  const [winMaximized, setWinMaximized] = createSignal(false);
  const [winActionLog, setWinActionLog] = createSignal<string>("none");
  const [sidebarSelectVal, setSidebarSelectVal] = createSignal("alpha");
  const [modalSelectVal, setModalSelectVal] = createSignal("alpha");

  const iconCount = createMemo(() => ICON_NAMES.length);

  return (
    <WorkbenchShell
      platform={platform()}
      theme={theme()}
      grantedScope={grantedScope()}
      windowControls={
        enableWinControlsPreview && platform() === "tauri-windows"
          ? {
              maximized: winMaximized(),
              onMinimize: () => setWinActionLog("minimize"),
              onToggleMaximize: () => {
                setWinMaximized((v) => !v);
                setWinActionLog((prev) => (prev === "maximize" ? "restore" : "maximize"));
              },
              onClose: () => setWinActionLog("close"),
            }
          : undefined
      }
      onOpenCommandPalette={() => {
        setCmdOpenCount((c) => c + 1);
        setModalOpen(true);
      }}
      sidebar={
        <div style={{ padding: "12px", display: "flex", "flex-direction": "column", gap: "10px" }}>
          <div style={{ display: "flex", "align-items": "center", gap: "8px", "font-weight": 600 }}>
            <Icon name="folder-tree" size={15} />
            <span>三栏左栏插槽</span>
          </div>
          <div style={{ display: "flex", "align-items": "center", gap: "8px" }}>
            <DriverIcon providerId="codex" testId="driver-icon-codex" />
            <DriverIcon providerId="agy" testId="driver-icon-agy" />
            <DriverIcon providerId="pi" testId="driver-icon-pi" />
            <Icon
              name="sparkles"
              size={14}
              label="状态标识"
              testId="preview-labeled-icon"
            />
            <Icon
              name="search"
              size={16}
              strokeWidth={iconStrokeWidth()}
              testId="preview-dynamic-stroke-icon"
            />
            <span class="tl-meta-muted" data-testid="preview-icon-count">
              图标数：{iconCount()}
            </span>
          </div>
          <SelectField
            options={PREVIEW_SELECT_OPTIONS}
            value={sidebarSelectVal()}
            onChange={setSidebarSelectVal}
            ariaLabel="左栏测试下拉"
            testId="preview-sidebar-select"
          />
          <For each={wideLines()}>
            {(line) => (
              <div class="tl-code-block selectable-content" style={{ "font-size": "12px" }}>
                {line}
              </div>
            )}
          </For>
        </div>
      }
      main={
        <div
          class="aw-slot-scroll selectable-content"
          style={{ padding: "16px", display: "flex", "flex-direction": "column", gap: "12px" }}
        >
          <div style={{ display: "flex", "flex-wrap": "wrap", gap: "8px", "align-items": "center" }}>
            <PlatformSelect value={platform()} onChange={setPlatform} />
            <For each={THEME_SCHEMES}>
              {(scheme) => (
                <button
                  type="button"
                  class={
                    theme() === scheme
                      ? "desktop-button desktop-button-primary"
                      : "desktop-button"
                  }
                  data-testid={`preview-theme-${scheme}`}
                  onClick={() => setTheme(scheme)}
                >
                  {THEME_METADATA[scheme].label}
                </button>
              )}
            </For>
            <span class="wb-pill wb-pill-run" data-testid="preview-running-badge">
              {activeTurnRunning() ? "后台回合运行中" : "已停止"}
            </span>
            <span class="tl-meta-muted" data-testid="preview-cmd-count">
              cmd={cmdOpenCount()}
            </span>
            <Show when={enableWinControlsPreview}>
              <span class="tl-meta-muted" data-testid="preview-win-ctrl-action">
                {winActionLog()}
              </span>
            </Show>
          </div>

          <div style={{ display: "flex", "flex-wrap": "wrap", gap: "8px" }}>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-open-stack-btn"
              onClick={() => {
                setModalOpen(true);
                setModalSubstateOpen(true);
                setFloatingMenuOpen(true);
                setInlineEditOpen(true);
              }}
            >
              打开多层 Escape 栈
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-toggle-floating-btn"
              onClick={() => setFloatingMenuOpen((v) => !v)}
            >
              切换浮动菜单
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-register-inactive-floating-btn"
              onClick={() => setInactiveFloatingRegistered(true)}
            >
              注册停用态浮层
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-bump-stroke-btn"
              onClick={() => setIconStrokeWidth(3.2)}
            >
              切换图标线宽
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-inject-wide-btn"
              onClick={() =>
                setWideLines((prev) => [
                  ...prev,
                  `UNBREAKABLE_${"A".repeat(180)}_END`,
                ])
              }
            >
              注入超宽长字符串
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-open-close-guard-btn"
              onClick={() => {
                setCloseGuardBusy(false);
                setCloseGuardSummary({
                  activeRuns: 1,
                  pendingApprovals: 1,
                  shouldWarn: true,
                });
              }}
            >
              触发关窗守卫
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-open-close-guard-busy-btn"
              onClick={() => {
                setCloseGuardBusy(true);
                setCloseGuardSummary({
                  activeRuns: 1,
                  pendingApprovals: 1,
                  shouldWarn: true,
                });
              }}
            >
              触发忙碌关窗守卫
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-open-inspector-btn"
              onClick={() => setRawInspectorOpen(true)}
            >
              打开 RawInspector
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-open-inspector-with-menu-btn"
              onClick={() => {
                setRawInspectorOpen(true);
                setFloatingMenuOpen(true);
              }}
            >
              叠加检查器与浮层
            </button>
            <button
              type="button"
              class="desktop-button"
              data-testid="preview-toggle-notifier-btn"
              onClick={() =>
                setGrantedScope((s) => (s === "remote_notifier" ? "local_owner" : "remote_notifier"))
              }
            >
              切换受限视图
            </button>
            <Show when={activeTurnRunning()}>
              <button
                type="button"
                class="desktop-button desktop-button-danger"
                data-testid="preview-stop-run-btn"
                onClick={() => setActiveTurnRunning(false)}
              >
                手动停止运行
              </button>
            </Show>
          </div>

          <Show when={inlineEditOpen()}>
            <div data-testid="preview-inline-edit">行内编辑态（Tier 4）</div>
          </Show>

          <Show when={closeGuardOutcome()}>
            {(outcome) => <div data-testid="preview-close-guard-outcome">{outcome()}</div>}
          </Show>

          <input
            type="text"
            class="desktop-input"
            data-testid="preview-focus-input"
            placeholder="测试栈空时 Escape 仅失焦..."
          />

          <For each={wideLines()}>
            {(line) => (
              <div class="tl-code-block" style={{ "font-size": "12px" }}>
                {line}
              </div>
            )}
          </For>
        </div>
      }
      rightPanel={
        <PreviewRightPanel
          wideLines={wideLines()}
          onInit={() => {
            rightInitCount += 1;
          }}
          onMountReport={() => {
            rightMountCount += 1;
          }}
        />
      }
      modals={
        <PreviewEscapeLab
          floatingMenuOpen={floatingMenuOpen()}
          inactiveFloatingRegistered={inactiveFloatingRegistered()}
          modalSubstateOpen={modalSubstateOpen()}
          modalOpen={modalOpen()}
          inlineEditOpen={inlineEditOpen()}
          modalSelectVal={modalSelectVal()}
          onModalSelectChange={setModalSelectVal}
          onCloseFloatingMenu={() => {
            setFloatingMenuOpen(false);
          }}
          onCloseModalSubstate={() => {
            setModalSubstateOpen(false);
          }}
          onCloseModal={() => {
            setModalOpen(false);
          }}
          onCloseInlineEdit={() => {
            setInlineEditOpen(false);
          }}
          onInit={() => {
            modalsInitCount += 1;
          }}
          onMountReport={() => {
            modalsMountCount += 1;
          }}
        />
      }
      closeGuard={{
        summary: closeGuardSummary(),
        busy: closeGuardBusy(),
        onCancel: () => {
          setCloseGuardOutcome("cancelled");
          setCloseGuardSummary(null);
        },
        onConfirm: () => {
          setCloseGuardOutcome("confirmed");
          setCloseGuardBusy(false);
          setCloseGuardSummary(null);
        },
      }}
      rawInspector={{
        open: rawInspectorOpen(),
        item: SAMPLE_TIMELINE_ITEM,
        onClose: () => setRawInspectorOpen(false),
      }}
    />
  );
}
