/**
 * 底部悬浮弹性输入坞（Composer Dock）核心视图组件。
 *
 * 严格遵守：
 * - 零 `innerHTML`、零原生 `<select>`、零硬编码 CLI 权限参数；
 * - 全部能力选择器、同驱动分叉与 `session_steer` 100% 由 `HarnessCapabilities` 权威门控；
 * - 草稿正文、`@` 引用芯片与待发附件通过注入回调与 `workbench-store` 按复合会话键隔离读写；
 * - 单点委托附件租约释放，避免重复派发 `blob_lease_release`。
 */

import { Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import type {
  HarnessCapabilities,
  PlanChecklistPayload,
  RemoteDisconnectCategory,
} from "@auriga/contract-client";
import { Icon } from "../../components/ui/index.js";
import type { DesktopPlatformTag } from "../../styles/theme.js";
import { useEscapeHandler } from "../layout/index.js";
import type {
  PendingAttachmentChip,
  WorkspaceMentionChip,
} from "../workbench-store.js";
import { AtMentionPopover } from "./AtMentionPopover.js";
import { CapabilitySelectors } from "./CapabilitySelectors.js";
import { ComposerActionGroup } from "./ComposerActionGroup.js";
import { ComposerChipsBar } from "./ComposerChipsBar.js";
import { ComposerStatusStack, ComposerSurfaceBanners } from "./ComposerStatusStack.js";
import { DriverForkPopover } from "./DriverForkPopover.js";
import {
  buildOutboundPromptPayload,
  composerFileAccept,
  detectAtMentionTrigger,
  extractInlineHandTypedRefs,
  filterEligibleAtFiles,
  hasComposerPayload,
  mergeMentionChips,
  resolveCapabilityGateState,
  resolveComposerLockState,
  resolveEnterSubmitMode,
  stripAtQueryOnSelect,
  validateAttachmentFile,
  type EnabledHarnessOption,
  type QueuedPromptDisplayItem,
  type WorkspaceFileCandidate,
} from "./composer-model.js";

export interface OutboundComposerPrompt {
  readonly text: string;
  readonly attachmentBlobIds: string[];
  readonly effort: string | null;
}

export interface ComposerDockProps {
  /** 用于识别会话切换并复位局部浮层/折叠状态的复合键。 */
  readonly scopeKey: string;
  readonly recoveryNotice?: string | null;
  readonly promptPending?: boolean;
  readonly promptError?: string | null;
  readonly onDismissPromptError?: () => void;
  readonly nodeId: string;
  readonly sessionId: string | null;
  readonly platform: DesktopPlatformTag;
  readonly nodeLabel: string;
  readonly nodeConnected: boolean;
  readonly isRemoteNode: boolean;
  readonly disconnectCategory?: RemoteDisconnectCategory | null | undefined;
  readonly disconnectReason?: string | null | undefined;
  readonly reconnecting?: boolean | undefined;
  readonly canWrite: boolean;
  readonly archived: boolean;
  readonly isRunning: boolean;
  readonly activeTurn: boolean;
  readonly blockedOnUser: boolean;
  readonly isExternalPreview: boolean;

  /** 会话绑定驱动与能力声明。 */
  readonly harnessId: string;
  readonly capabilities: HarnessCapabilities;
  readonly enabledHarnesses: readonly EnabledHarnessOption[];
  readonly currentModel: string | null | undefined;
  readonly currentPermissionModeId: string | null | undefined;

  /** 上方状态栈：任务进度条与服务端只读排队展示。 */
  readonly planChecklist: PlanChecklistPayload | null;
  readonly queuedCount: number;
  readonly queuedItems?: readonly QueuedPromptDisplayItem[] | undefined;

  /** 由 `workbench-store` 按复合键隔离提供的草稿、引用芯片与待发附件。 */
  readonly draftText: string;
  readonly mentions: readonly WorkspaceMentionChip[];
  readonly attachments: readonly PendingAttachmentChip[];

  /** 工作区候选文件与可控测试注入选项。 */
  readonly workspaceFiles: readonly WorkspaceFileCandidate[];
  readonly onEnsureWorkspaceFiles?: (() => void) | undefined;
  readonly onOpenFileRef?: ((refPath: string) => void) | undefined;

  /** 草稿/芯片变更回调（委托给 Store）。 */
  readonly onDraftTextChange: (nextText: string) => void;
  readonly onAddMention: (chip: WorkspaceMentionChip) => void;
  readonly onRemoveMention: (path: string) => void;
  readonly onUploadAttachment: (file: File) => Promise<PendingAttachmentChip> | PendingAttachmentChip;
  /** 单点委托 Store 移除附件并触发 `blob_lease_release`。 */
  readonly onRemoveAttachment: (blobId: string) => void;

  /** 下行协议动作回调。 */
  readonly onChangeModel: (nextModel: string) => Promise<void> | void;
  readonly onChangePermissionMode: (nextPermissionModeId: string) => Promise<void> | void;
  readonly onSendPrompt: (payload: OutboundComposerPrompt) => Promise<void> | void;
  readonly onSteerPrompt: (payload: OutboundComposerPrompt) => Promise<void> | void;
  readonly onCancelRun: () => Promise<void> | void;
  readonly onUnarchive: () => Promise<void> | void;
  readonly onRegisterExternal: () => Promise<void> | void;
  readonly onSendExternal: (payload: OutboundComposerPrompt) => Promise<void> | void;
  readonly onReconnectNode?: (() => void) | undefined;
  readonly onForkSameDriver?: (() => void) | undefined;
  readonly onLaunchCrossDriverWorktree?: ((targetHarnessId: string) => void) | undefined;
  readonly onOpenHarnessSettings?: (() => void) | undefined;
  readonly onEffortChange?: ((effort: string | null) => void) | undefined;
  readonly onRegisterFocusHandle?:
    | ((handle: { readonly focusProgrammatically: () => void; readonly focusUser: () => void }) => void)
    | undefined;
  /** 是否作为中部画布底部的悬浮渐隐叠层渲染。 */
  readonly overlay?: boolean | undefined;
  /** 是否显示锚定于输入坞上方的「最新输出」回底胶囊。 */
  readonly showScrollToBottom?: boolean | undefined;
  readonly onScrollToBottom?: (() => void) | undefined;
  readonly onDockHeightChange?: ((height: number) => void) | undefined;
}

const DEFAULT_PLACEHOLDER =
  "输入指令让 Agent 编写或排查代码，输入 @ 引用项目文件，支持 Ctrl+V 粘贴截图... (Enter 发送，Shift+Enter 换行)";
const BLOCKED_GATE_SUBMIT_ERROR =
  "当前存在待确认提问或待审批门禁，请先处理待决事项或点击「取消本轮」后再发送";

export function ComposerDock(props: ComposerDockProps) {
  let dockRef: HTMLDivElement | undefined;
  let textareaRef: HTMLTextAreaElement | undefined;
  let fileInputRef: HTMLInputElement | undefined;
  let attachmentWrapRef: HTMLDivElement | undefined;
  let surfaceRef: HTMLDivElement | undefined;

  const [selectedEffortByScope, setSelectedEffortByScope] = createSignal<
    Record<string, string>
  >({});
  const [forkMenuOpen, setForkMenuOpen] = createSignal(false);
  const [attachmentMenuOpen, setAttachmentMenuOpen] = createSignal(false);
  const [atMentionOpen, setAtMentionOpen] = createSignal(false);
  const [atMentionQuery, setAtMentionQuery] = createSignal("");
  const [atMentionStartPos, setAtMentionStartPos] = createSignal(-1);
  const [atMentionSelectedIdx, setAtMentionSelectedIdx] = createSignal(0);
  const [submitting, setSubmitting] = createSignal(false);
  const [inlineError, setInlineError] = createSignal<string | null>(null);

  const gateState = createMemo(() =>
    resolveCapabilityGateState(
      props.capabilities,
      props.currentModel,
      selectedEffortByScope()[props.scopeKey],
      props.currentPermissionModeId,
    ),
  );

  createEffect(() => {
    const g = gateState();
    props.onEffortChange?.(g.showEffortSelector ? g.effectiveEffort : null);
  });

  const eligibleAtFiles = createMemo(() =>
    filterEligibleAtFiles(props.workspaceFiles, atMentionQuery()),
  );

  const allEligibleFilesForExtract = createMemo(() =>
    filterEligibleAtFiles(props.workspaceFiles, ""),
  );

  const hasDraft = createMemo(() =>
    hasComposerPayload(props.draftText, props.mentions, props.attachments),
  );

  const lockState = createMemo(() =>
    resolveComposerLockState({
      archived: props.archived,
      nodeConnected: props.nodeConnected,
      canWrite: props.canWrite,
    }),
  );
  const isEditingLocked = createMemo(() => lockState().isLocked || props.promptPending === true);
  const isBlockedWithoutRunning = createMemo(
    () => !props.isExternalPreview && props.blockedOnUser && !props.isRunning,
  );

  onMount(() => {
    props.onRegisterFocusHandle?.({
      focusProgrammatically: () => {
        textareaRef?.focus();
      },
      focusUser: () => {
        textareaRef?.focus();
      },
    });

    const reportDockHeight = () => {
      if (!dockRef || !props.onDockHeightChange) {
        return;
      }
      props.onDockHeightChange(Math.ceil(dockRef.getBoundingClientRect().height));
    };

    reportDockHeight();
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined" && dockRef) {
      observer = new ResizeObserver(() => {
        reportDockHeight();
      });
      observer.observe(dockRef);
    }

    onCleanup(() => {
      observer?.disconnect();
      props.onDockHeightChange?.(0);
    });
  });

  const autoResizeTextarea = () => {
    if (!textareaRef) {
      return;
    }
    textareaRef.style.height = "auto";
    const bounded = Math.min(144, Math.max(48, textareaRef.scrollHeight));
    textareaRef.style.height = `${bounded}px`;
  };

  // 会话切换时关闭浮层与清理临时提示并刷新文本框高度
  createEffect(
    on(
      () => props.scopeKey,
      () => {
        setForkMenuOpen(false);
        setAttachmentMenuOpen(false);
        setAtMentionOpen(false);
        setAtMentionQuery("");
        setAtMentionStartPos(-1);
        setAtMentionSelectedIdx(0);
        setInlineError(null);
        queueMicrotask(() => {
          autoResizeTextarea();
        });
      },
    ),
  );

  // 归档/离线/只读锁定生效时立即折叠所有输入坞浮层
  createEffect(() => {
    if (isEditingLocked()) {
      setForkMenuOpen(false);
      setAttachmentMenuOpen(false);
      setAtMentionOpen(false);
    }
  });

  // 阻塞门禁解除或后台进入运行态后自动清理门禁拦截提示
  createEffect(() => {
    if (!isBlockedWithoutRunning() && inlineError() === BLOCKED_GATE_SUBMIT_ERROR) {
      setInlineError(null);
    }
  });

  // 文本变动时保持自适应高度
  createEffect(
    on(
      () => props.draftText,
      () => {
        queueMicrotask(() => {
          autoResizeTextarea();
        });
      },
    ),
  );

  // 匹配列表长度变化时确保选中游标不越界
  createEffect(() => {
    const len = eligibleAtFiles().length;
    if (len === 0) {
      setAtMentionSelectedIdx(0);
    } else if (atMentionSelectedIdx() >= len) {
      setAtMentionSelectedIdx(0);
    }
  });

  // 附件菜单挂载 EscapeStack 与外部点击关闭
  useEscapeHandler(() =>
    attachmentMenuOpen()
      ? {
          id: "composer-attachment-popover",
          tier: "floating_menu",
          onEscape: () => {
            setAttachmentMenuOpen(false);
          },
        }
      : null,
  );

  createEffect(() => {
    if (!attachmentMenuOpen() || typeof document === "undefined") {
      return;
    }
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (attachmentWrapRef && target instanceof Node && !attachmentWrapRef.contains(target)) {
        setAttachmentMenuOpen(false);
      }
    };
    document.addEventListener("pointerdown", handlePointerDown);
    onCleanup(() => {
      document.removeEventListener("pointerdown", handlePointerDown);
    });
  });

  // `@` 工作区引用浮层在外部点击或焦点移出输入坞容器（如弹出命令中心）时自动收起
  createEffect(() => {
    if (!atMentionOpen() || typeof document === "undefined") {
      return;
    }
    const handleOutsideEvent = (event: Event) => {
      const target = event.target;
      if (surfaceRef && target instanceof Node && !surfaceRef.contains(target)) {
        setAtMentionOpen(false);
      }
    };
    document.addEventListener("pointerdown", handleOutsideEvent);
    document.addEventListener("focusin", handleOutsideEvent);
    onCleanup(() => {
      document.removeEventListener("pointerdown", handleOutsideEvent);
      document.removeEventListener("focusin", handleOutsideEvent);
    });
  });

  const handleSelectAtFile = (file: WorkspaceFileCandidate) => {
    if (isEditingLocked()) {
      return;
    }
    const curText = props.draftText;
    const startPos = atMentionStartPos();
    const cursorPos = textareaRef?.selectionStart ?? curText.length;

    if (startPos >= 0) {
      const stripped = stripAtQueryOnSelect(curText, startPos, cursorPos);
      props.onDraftTextChange(stripped.nextText);
      queueMicrotask(() => {
        if (textareaRef) {
          textareaRef.focus();
          const targetPos = Math.min(stripped.nextCursorPos, textareaRef.value.length);
          textareaRef.setSelectionRange(targetPos, targetPos);
        }
      });
    }

    const normPath = file.path.replace(/\\/g, "/").replace(/^\.\//, "");
    props.onAddMention({
      path: normPath,
      label: normPath.split("/").pop() ?? normPath,
      changeKind: file.changeKind ?? null,
    });
    setAtMentionOpen(false);
    setAtMentionQuery("");
    setAtMentionStartPos(-1);
    setAtMentionSelectedIdx(0);
  };

  const handleTriggerAtButton = () => {
    if (isEditingLocked()) {
      return;
    }
    setForkMenuOpen(false);
    setAttachmentMenuOpen(false);
    props.onEnsureWorkspaceFiles?.();

    const curText = props.draftText;
    const cursor = textareaRef?.selectionStart ?? curText.length;
    const prevChar = cursor > 0 ? curText[cursor - 1] ?? "" : "";
    const needSpace = cursor > 0 && !/\s/.test(prevChar);
    const insert = (needSpace ? " " : "") + "@";
    const nextText = curText.slice(0, cursor) + insert + curText.slice(cursor);
    const nextCursor = cursor + insert.length;

    props.onDraftTextChange(nextText);
    setAtMentionStartPos(nextCursor - 1);
    setAtMentionQuery("");
    setAtMentionSelectedIdx(0);
    setAtMentionOpen(true);

    queueMicrotask(() => {
      if (textareaRef) {
        textareaRef.focus();
        textareaRef.setSelectionRange(nextCursor, nextCursor);
      }
    });
  };

  const processIncomingFiles = async (rawFiles: readonly File[]) => {
    if (isEditingLocked() || rawFiles.length === 0) {
      return;
    }
    setInlineError(null);
    const scopeKey = props.scopeKey;
    for (const file of rawFiles) {
      if (scopeKey !== props.scopeKey || isEditingLocked()) return;
      const check = validateAttachmentFile(file, undefined, props.capabilities);
      if (!check.ok) {
        setInlineError(check.message);
        continue;
      }
      try {
        await props.onUploadAttachment(file);
      } catch (err) {
        if (scopeKey !== props.scopeKey) return;
        setInlineError(err instanceof Error ? err.message : String(err));
      }
    }
  };

  const handlePaste = (event: ClipboardEvent) => {
    if (isEditingLocked()) {
      return;
    }
    const dt = event.clipboardData;
    if (!dt) {
      return;
    }
    const collected: File[] = [];
    if (dt.items && dt.items.length > 0) {
      for (const item of Array.from(dt.items)) {
        if (item.kind === "file") {
          const f = item.getAsFile();
          if (f) {
            collected.push(f);
          }
        }
      }
    } else if (dt.files && dt.files.length > 0) {
      collected.push(...Array.from(dt.files));
    }

    if (collected.length === 0) {
      return;
    }
    event.preventDefault();
    const stamp = new Date().toTimeString().slice(0, 8).replace(/:/g, "");
    const normalized = collected.map((f, idx) => {
      if (f.name && f.name !== "image.png") {
        return f;
      }
      const isImg = (f.type || "").toLowerCase().startsWith("image/");
      const ext = isImg ? "png" : "bin";
      const fileName = `pasted-${stamp}${idx > 0 ? `-${idx + 1}` : ""}.${ext}`;
      return new File([f], fileName, { type: f.type || "application/octet-stream" });
    });
    void processIncomingFiles(normalized);
  };

  const handleDispatch = async (mode: "auto" | "steer") => {
    if (
      props.archived ||
      !props.nodeConnected ||
      !props.canWrite ||
      submitting() ||
      props.promptPending ||
      !hasDraft()
    ) {
      return;
    }

    if (isBlockedWithoutRunning()) {
      setInlineError(BLOCKED_GATE_SUBMIT_ERROR);
      return;
    }

    setInlineError(null);
    setAtMentionOpen(false);
    setForkMenuOpen(false);
    setAttachmentMenuOpen(false);

    const extracted = extractInlineHandTypedRefs(
      props.draftText,
      allEligibleFilesForExtract(),
    );
    const finalMentions = mergeMentionChips(props.mentions, extracted.extractedChips);
    const outbound = buildOutboundPromptPayload({
      cleanedText: extracted.cleanedText,
      mentions: finalMentions,
      attachments: props.attachments,
      requireNonEmptyText: props.isExternalPreview,
    });

    if (!outbound.text && outbound.attachmentBlobIds.length === 0) {
      return;
    }

    const effortValue = gateState().showEffortSelector
      ? gateState().effectiveEffort
      : null;

    const steering = props.activeTurn && mode === "steer" && gateState().supportsSteer;
    const tracked = props.promptPending !== undefined && !props.isExternalPreview && !steering;
    if (!tracked) setSubmitting(true);
    try {
      if (props.isExternalPreview) {
        await props.onSendExternal({
          text: outbound.text,
          attachmentBlobIds: outbound.attachmentBlobIds,
          effort: effortValue,
        });
        return;
      }
      if (steering) {
        await props.onSteerPrompt({
          text: outbound.text,
          attachmentBlobIds: outbound.attachmentBlobIds,
          effort: effortValue,
        });
        return;
      }
      await props.onSendPrompt({
        text: outbound.text,
        attachmentBlobIds: outbound.attachmentBlobIds,
        effort: effortValue,
      });
    } catch (err) {
      setInlineError(err instanceof Error ? err.message : String(err));
    } finally {
      if (!tracked) setSubmitting(false);
    }
  };

  const handleCancelActiveTurn = async () => {
    if (!props.canWrite || !props.nodeConnected || props.archived || props.isExternalPreview) {
      return;
    }
    setInlineError(null);
    setSubmitting(true);
    try {
      await props.onCancelRun();
    } catch (err) {
      setInlineError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleSafeCtrlC = (event: KeyboardEvent): boolean => {
    if (
      !event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      event.shiftKey ||
      event.key.toLowerCase() !== "c"
    ) {
      return false;
    }
    if (
      !props.canWrite ||
      !props.nodeConnected ||
      props.archived ||
      props.isExternalPreview ||
      !props.activeTurn ||
      hasDraft()
    ) {
      return false;
    }
    const windowSelection =
      typeof window !== "undefined" ? (window.getSelection?.()?.toString() ?? "") : "";
    if (windowSelection.length > 0) {
      return false;
    }
    if (
      textareaRef &&
      textareaRef.selectionStart !== textareaRef.selectionEnd
    ) {
      return false;
    }
    event.preventDefault();
    void handleCancelActiveTurn();
    return true;
  };

  const handleTextareaKeyDown = (event: KeyboardEvent) => {
    // 严格保护 IME 输入法组词期间按键，禁止误提交或误关浮层
    if (event.isComposing || event.keyCode === 229) {
      return;
    }

    if (handleSafeCtrlC(event)) {
      return;
    }

    if (isEditingLocked()) {
      return;
    }

    if (atMentionOpen()) {
      const matches = eligibleAtFiles();
      if (matches.length > 0) {
        if (event.key === "ArrowDown") {
          event.preventDefault();
          setAtMentionSelectedIdx((prev) => (prev + 1) % matches.length);
          return;
        }
        if (event.key === "ArrowUp") {
          event.preventDefault();
          setAtMentionSelectedIdx((prev) => (prev - 1 + matches.length) % matches.length);
          return;
        }
        if (event.key === "Enter" || event.key === "Tab") {
          event.preventDefault();
          const chosen = matches[atMentionSelectedIdx()];
          if (chosen) {
            handleSelectAtFile(chosen);
          }
          return;
        }
      }
      if (event.key === "Escape") {
        // 若存在上层 EscapeStack 会优先处理，否则在此安全闭合浮层
        setAtMentionOpen(false);
        return;
      }
    }

    if (event.key === "Enter") {
      const submitMode = resolveEnterSubmitMode({
        metaKey: event.metaKey,
        ctrlKey: event.ctrlKey,
        shiftKey: event.shiftKey,
        activeTurn: props.activeTurn,
        supportsSteer: gateState().supportsSteer,
        isRunning: props.isRunning,
        blockedOnUser: props.blockedOnUser,
      });
      if (submitMode === "newline") {
        return;
      }
      event.preventDefault();
      if (submitMode === "blocked") {
        setInlineError(BLOCKED_GATE_SUBMIT_ERROR);
        return;
      }
      void handleDispatch(submitMode === "steer" ? "steer" : "auto");
    }
  };

  const placeholderText = createMemo(() => {
    switch (lockState().reason) {
      case "archived":
        return "当前会话已归档（只读锁定），点击右下角「取消归档后继续」恢复编辑与发送…";
      case "offline":
        return "当前节点离线（已锁定编辑），请等待恢复或点击上方「立即重连」…";
      case "readonly":
        return "当前连接处于只读权限范围（已锁定编辑、配置修改与附件上传）…";
      default:
        break;
    }
    if (props.isExternalPreview) {
      return "输入首条消息按 Enter 直接发送并接管，或点击右侧「登记并接管」…";
    }
    if (isBlockedWithoutRunning()) {
      return "当前存在待确认提问或待审批门禁，请先完成上方裁决或点击「取消本轮」…";
    }
    return DEFAULT_PLACEHOLDER;
  });

  const forkDisabledTitle = createMemo(() => {
    switch (lockState().reason) {
      case "archived":
        return "已归档会话锁定中";
      case "offline":
        return "当前节点离线，不可分叉或新建会话";
      case "readonly":
        return "只读权限模式下不可分叉或新建会话";
      default:
        return undefined;
    }
  });

  return (
    <div
      ref={dockRef}
      class={props.overlay ? "awc-dock awc-dock-overlay" : "awc-dock"}
      data-testid="composer-dock"
      data-overlay={props.overlay ? "true" : "false"}
    >
      <div class="awc-wrapper" data-testid="composer-wrapper">
        <Show when={props.showScrollToBottom && props.onScrollToBottom}>
          <div
            class="awc-scroll-bottom-anchor"
            data-testid="composer-scroll-bottom-anchor"
          >
            <button
              type="button"
              class="conv-scroll-bottom-pill awc-scroll-bottom-pill"
              data-testid="conv-scroll-bottom-pill"
              onClick={() => props.onScrollToBottom?.()}
            >
              <Icon name="arrow-down" size={13} />
              <span>最新输出</span>
            </button>
          </div>
        </Show>

        <ComposerStatusStack
          scopeKey={props.scopeKey}
          planChecklist={props.planChecklist}
          isActiveTurn={props.activeTurn}
        />

        <div
          ref={surfaceRef}
          class="awc-surface"
          data-testid="composer-surface"
          onKeyDown={(e) => {
            if (e.target !== textareaRef) {
              void handleSafeCtrlC(e);
            }
          }}
        >
          <AtMentionPopover
            open={atMentionOpen() && !isEditingLocked()}
            query={atMentionQuery()}
            matches={eligibleAtFiles()}
            selectedIndex={atMentionSelectedIdx()}
            onSelectFile={handleSelectAtFile}
            onClose={() => setAtMentionOpen(false)}
          />

          <ComposerSurfaceBanners
            nodeConnected={props.nodeConnected}
            nodeLabel={props.nodeLabel}
            disconnectCategory={props.disconnectCategory}
            disconnectReason={props.disconnectReason}
            reconnecting={props.reconnecting}
            onReconnectNode={props.onReconnectNode}
            queuedCount={props.queuedCount}
            queuedItems={props.queuedItems}
          />

          <ComposerChipsBar
            mentions={props.mentions}
            attachments={props.attachments}
            archived={props.archived}
            locked={isEditingLocked()}
            onOpenFileRef={props.onOpenFileRef}
            onRemoveMention={props.onRemoveMention}
            onRemoveAttachment={props.onRemoveAttachment}
          />

          <div class="awc-input-wrap">
            <textarea
              ref={textareaRef}
              rows={2}
              class="awc-textarea"
              data-testid="composer-input"
              aria-label="提示词输入框"
              disabled={isEditingLocked()}
              value={props.draftText}
              placeholder={placeholderText()}
              onInput={(e) => {
                if (isEditingLocked()) {
                  e.currentTarget.value = props.draftText;
                  return;
                }
                const nextText = e.currentTarget.value;
                props.onDraftTextChange(nextText);

                const cursor = e.currentTarget.selectionStart ?? nextText.length;
                const trigger = detectAtMentionTrigger(nextText, cursor);
                if (trigger) {
                  props.onEnsureWorkspaceFiles?.();
                  setAtMentionStartPos(trigger.startPos);
                  setAtMentionQuery(trigger.query);
                  setAtMentionSelectedIdx(0);
                  setAtMentionOpen(true);
                } else {
                  setAtMentionOpen(false);
                }

                autoResizeTextarea();
              }}
              onKeyDown={(e) => handleTextareaKeyDown(e)}
              onPaste={(e) => handlePaste(e)}
            />
          </div>

          <Show when={props.recoveryNotice && !props.promptError}>
            <div class="awc-recovery" data-testid="session-recovery">{props.recoveryNotice}</div>
          </Show>
          <Show when={props.promptError || inlineError()}>
            {(msg) => (
              <div class="awc-inline-error" role="alert" data-testid="composer-inline-error">
                <span class="awc-inline-error-text">{msg()}</span>
                <button
                  type="button"
                  class="awc-inline-error-close"
                  aria-label="关闭错误提示"
                  onClick={() => props.promptError ? props.onDismissPromptError?.() : setInlineError(null)}
                >
                  <Icon name="x" size={12} />
                </button>
              </div>
            )}
          </Show>

          <div class="awc-toolbar" data-testid="composer-toolbar">
            <div class="awc-toolbar-left" data-testid="composer-toolbar-left">
              <DriverForkPopover
                harnessId={props.harnessId}
                supportsFork={gateState().supportsFork}
                isExternalPreview={props.isExternalPreview}
                archived={props.archived}
                disabled={isEditingLocked()}
                disabledTitle={forkDisabledTitle()}
                isRemoteNode={props.isRemoteNode}
                enabledHarnesses={props.enabledHarnesses}
                open={forkMenuOpen()}
                onToggleOpen={() => {
                  if (isEditingLocked() || props.isExternalPreview) return;
                  setAttachmentMenuOpen(false);
                  setAtMentionOpen(false);
                  setForkMenuOpen((prev) => !prev);
                }}
                onClose={() => setForkMenuOpen(false)}
                onForkSameDriver={props.onForkSameDriver}
                onLaunchCrossDriverWorktree={props.onLaunchCrossDriverWorktree}
                onOpenHarnessSettings={props.onOpenHarnessSettings}
              />

              <CapabilitySelectors
                harnessId={props.harnessId}
                capabilities={props.capabilities}
                currentModel={props.currentModel}
                currentEffort={selectedEffortByScope()[props.scopeKey]}
                currentPermissionModeId={props.currentPermissionModeId}
                disabled={isEditingLocked()}
                onChangeModel={(nextModel) => {
                  if (isEditingLocked()) return;
                  setInlineError(null);
                  void Promise.resolve(props.onChangeModel(nextModel)).catch((err) => {
                    setInlineError(err instanceof Error ? err.message : String(err));
                  });
                }}
                onChangeEffort={(nextEffort) => {
                  if (isEditingLocked()) return;
                  setSelectedEffortByScope((prev) => {
                    if (nextEffort === null) {
                      if (!Object.prototype.hasOwnProperty.call(prev, props.scopeKey)) {
                        return prev;
                      }
                      const next = { ...prev };
                      delete next[props.scopeKey];
                      return next;
                    }
                    return {
                      ...prev,
                      [props.scopeKey]: nextEffort,
                    };
                  });
                }}
                onChangePermissionMode={(nextPermId) => {
                  if (isEditingLocked()) return;
                  setInlineError(null);
                  void Promise.resolve(props.onChangePermissionMode(nextPermId)).catch((err) => {
                    setInlineError(err instanceof Error ? err.message : String(err));
                  });
                }}
              />

              <button
                type="button"
                class="awc-icon-btn"
                data-testid="composer-at-btn"
                aria-label="引用工作区代码文件"
                title="引用工作区代码文件 (@)"
                disabled={isEditingLocked()}
                onClick={() => handleTriggerAtButton()}
              >
                <Icon name="at-sign" size={14} />
              </button>

              <div ref={attachmentWrapRef} class="awc-icon-btn-wrap">
                <button
                  type="button"
                  class="awc-icon-btn"
                  data-testid="composer-upload-btn"
                  aria-label="上传附件或粘贴截图"
                  title="上传外部附件或粘贴报错截图 (Ctrl+V)"
                  disabled={isEditingLocked()}
                  onClick={(e) => {
                    e.stopPropagation();
                    if (isEditingLocked()) return;
                    setForkMenuOpen(false);
                    setAtMentionOpen(false);
                    setAttachmentMenuOpen((prev) => !prev);
                  }}
                >
                  <Icon name="paperclip" size={14} />
                  <Show when={props.attachments.length > 0}>
                    <span class="awc-att-dot" data-testid="composer-att-dot" />
                  </Show>
                </button>

                <input
                  ref={fileInputRef}
                  type="file"
                  multiple
                  disabled={isEditingLocked()}
                  accept={composerFileAccept(props.capabilities.supportsImageAttachments)}
                  class="awc-hidden-file-input"
                  data-testid="composer-file-input"
                  onChange={(e) => {
                    const files = Array.from(e.currentTarget.files ?? []);
                    e.currentTarget.value = "";
                    void processIncomingFiles(files);
                  }}
                />

                <Show when={attachmentMenuOpen() && !isEditingLocked()}>
                  <div class="awc-popover" data-testid="composer-attachment-popover">
                    <div class="awc-popover-head">
                      <div class="awc-popover-title-row">
                        <span>
                          {props.capabilities.supportsImageAttachments
                            ? "上传本地附件或粘贴截图（上限 16 MiB）"
                            : "上传本地文档附件（当前驱动不支持图片，上限 16 MiB）"}
                        </span>
                      </div>
                    </div>
                    <div class="awc-popover-list">
                      <button
                        type="button"
                        class="awc-popover-item"
                        data-testid="composer-pick-native-file-btn"
                        onClick={() => {
                          setAttachmentMenuOpen(false);
                          fileInputRef?.click();
                        }}
                      >
                        <span class="awc-popover-item-main">
                          <Icon name="upload" size={14} class="awc-chip-ref-icon" />
                          <span class="awc-popover-item-title">
                            {props.capabilities.supportsImageAttachments
                              ? "从本机选择图片 / 文件..."
                              : "从本机选择文档附件..."}
                          </span>
                        </span>
                      </button>
                    </div>
                  </div>
                </Show>
              </div>
            </div>

            <ComposerActionGroup
              platform={props.platform}
              archived={props.archived}
              nodeConnected={props.nodeConnected}
              canWrite={props.canWrite}
              activeTurn={props.activeTurn}
              blockedOnUser={props.blockedOnUser}
              isRunning={props.isRunning}
              isExternalPreview={props.isExternalPreview}
              hasDraft={hasDraft()}
              supportsSteer={gateState().supportsSteer}
              busy={submitting() || Boolean(props.promptPending)}
              onUnarchive={() => {
                setInlineError(null);
                setSubmitting(true);
                void Promise.resolve(props.onUnarchive())
                  .catch((err) => {
                    setInlineError(err instanceof Error ? err.message : String(err));
                  })
                  .finally(() => setSubmitting(false));
              }}
              onCancelRun={() => void handleCancelActiveTurn()}
              onSubmitPrimary={() => void handleDispatch("auto")}
              onSubmitSteer={() => void handleDispatch("steer")}
              onRegisterExternal={() => {
                if (!props.canWrite || !props.nodeConnected || submitting()) return;
                setInlineError(null);
                setSubmitting(true);
                void Promise.resolve(props.onRegisterExternal())
                  .catch((err) => {
                    setInlineError(err instanceof Error ? err.message : String(err));
                  })
                  .finally(() => setSubmitting(false));
              }}
            />
          </div>
        </div>
      </div>
    </div>
  );
}
