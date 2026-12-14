/**
 * F-04 对话时间线套件独立双内核联调与验证页面（挂载于 `/?conversation-preview=1`）。
 *
 * 严格遵循：
 * - 不修改冻结的 `DesktopWorkbenchApp.tsx` 与 `mock-transport.ts`；
 * - 复用 `WorkbenchShell` + `createWorkbenchStore` + `createMockWorkbenchTransport` 真实数据流，
 *   并在不更改后端夹具的前提下注入流式未闭合代码块、补丁审批、失败工具与取消排队等演示增量；
 * - 完整开放 `RawInspectorDrawer`、`TurnFileChangesCard` 审阅回调、`Fork` 与 `Revert` 回执观测。
 */

import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import {
  createStreamWithRecovery,
  makeSessionKey,
  type CursorStreamFrame,
  type ElicitationDecisionInput,
  type FileDiffEntry,
  type ManagedStreamSubscription,
  type PermissionDecisionInput,
  type ProjectedTimelineItem,
  type TimelineDelta,
  type TimelineGenerationToken,
} from "@auriga/contract-client";
import type { ChatDisplayMode } from "../../components/timeline/density.js";
import type { BlobRangeLoader } from "../../components/timeline/helpers.js";
import {
  THEME_METADATA,
  THEME_SCHEMES,
  type CanonicalThemeScheme,
} from "../../styles/theme.js";
import { WorkbenchShell } from "../layout/WorkbenchShell.js";
import {
  createMockWorkbenchTransport,
  parseMockScopeFromSearch,
} from "../mock-transport.js";
import {
  createDesktopBridgePort,
  detectBrowserDefaultPlatform,
} from "../platform-port.js";
import { createWorkbenchStore, historyPosition } from "../workbench-store.js";
import { ConversationCanvas } from "./ConversationCanvas.js";

function makeStreamDeltaFrame(
  sessionId: string,
  gen: TimelineGenerationToken,
  eventSeq: number,
  anchorSeq: number,
  delta: TimelineDelta,
): CursorStreamFrame<TimelineDelta> {
  return {
    streamId: sessionId,
    stamp: { generation: gen, eventSeq, anchorSeq },
    mergeMode: "replace",
    coalesced: false,
    delta,
  };
}

function injectPreviewEnhancementDeltas(
  store: ReturnType<typeof createWorkbenchStore>,
  nodeId: string,
  sessionId: string,
): void {
  const existing = store.state.timelinesByKey[makeSessionKey(nodeId, sessionId)];
  if (!existing || !existing.generation) {
    return;
  }
  const gen = existing.generation;
  let seq = existing.lastEventSeq + 100;

  // 1. 已取消排队的用户消息（验证 cancelled_queued 徽章与不可重编辑守卫）
  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 23, {
      itemKey: "preview-user-cancelled",
      kind: "user_prompt",
      turnIndex: 1,
      isComplete: true,
      textDelta: "已取消排队的临时问题",
      subagentSessionId: null,
      promptStatus: "cancelled_queued",
    }),
  );

  // 2. 可重新编辑的常规用户消息（携带结构化 @path:Lstart-Lend 芯片）+ 带 CRLF、多语言词法高亮、危险链接与流式未闭合围栏的助手回复 + 同轮 TurnUsage
  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 24, {
      itemKey: "preview-user-turn2",
      kind: "user_prompt",
      turnIndex: 2,
      isComplete: true,
      textDelta:
        "[引用工作区文件: @src/app.ts:L12-L21]\n\n请输出流式代码示例、校验链接安全并提供补丁审批",
      subagentSessionId: null,
      createdAtMs: 1_765_260_120_000,
    }),
  );

  const richAssistantMarkdown = [
    "已汇总安全规则与词法高亮样例，请查看 [安全文档](https://example.com/docs#anchor) 与降级链接 [危险脚本](javascript:window.__aurigaXss=99) 以及 data:text/html,<script>window.__aurigaXss=100</script>",
    "",
    "```bash",
    "curl https://example.com/api#frag --silent # Shell 注释仅在空白后生效",
    "export TOKEN_LIMIT=64",
    "```",
    "",
    "```css",
    ":root { --bg-canvas: #151519; color: #38bdf8cc; /* hex 不误判为注释 */ }",
    "```",
    "",
    "```python",
    "def check_gate(items: list[str]) -> bool:",
    "    return len(items) > 0",
    "```",
    "",
    "```rust",
    "pub fn stream_preview(count: usize) -> bool {",
    '    let status = "streaming";',
  ].join("\r\n");

  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 25, {
      itemKey: "preview-asst-streaming-code",
      kind: "assistant_message",
      turnIndex: 2,
      isComplete: true,
      textDelta: richAssistantMarkdown,
      subagentSessionId: null,
      createdAtMs: 1_765_260_180_000,
    }),
  );

  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 26, {
      itemKey: "preview-usage-turn2",
      kind: "turn_usage",
      turnIndex: 2,
      isComplete: true,
      textDelta: "Turn 2 Usage",
      subagentSessionId: null,
      turnUsage: {
        last: {
          inputTokens: 2100,
          cachedInputTokens: 1400,
          cacheWriteInputTokens: 80,
          outputTokens: 640,
          reasoningOutputTokens: 120,
          totalTokens: 2740,
        },
        total: {
          inputTokens: 3600,
          cachedInputTokens: 2300,
          cacheWriteInputTokens: 200,
          outputTokens: 1020,
          reasoningOutputTokens: 200,
          totalTokens: 4620,
        },
      },
    }),
  );

  // 3. 运行中/失败工具（验证 Zen 模式下永不隐藏）与带耗时/长命令的短输出工具样例
  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 27, {
      itemKey: "preview-tool-error",
      kind: "tool_call",
      turnIndex: 2,
      isComplete: true,
      textDelta: "[bash] cargo check\nerror: failed to verify sandbox",
      subagentSessionId: null,
    }),
  );

  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 27, {
      itemKey: "preview-tool-timed",
      kind: "tool_call",
      turnIndex: 2,
      isComplete: true,
      textDelta: [
        "[bash] cargo test --workspace --all-targets --all-features --locked -- --test-threads=2 --nocapture (1.42s)",
        "running 12 tests",
        "test result: ok. 12 passed; 0 failed",
      ].join("\n"),
      subagentSessionId: null,
    }),
  );

  // 4. 补丁形态待决审批卡（验证 command vs patch 双形态）
  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 28, {
      itemKey: "preview-appr-patch",
      kind: "approval_card",
      turnIndex: 2,
      isComplete: false,
      textDelta: [
        "请求应用安全补丁：",
        "```diff",
        "--- a/src/policy.ts",
        "+++ b/src/policy.ts",
        "@@ -1,2 +1,3 @@",
        "-export const strict = false;",
        "+export const strict = true;",
        "+export const allowScriptHref = false;",
        "```",
      ].join("\n"),
      subagentSessionId: null,
      approvalCard: {
        approvalId: "appr-patch-preview",
        toolCallId: "tc-patch-preview",
        toolName: "apply_patch: src/policy.ts",
        status: "pending",
        selectedOptionId: null,
        options: [
          {
            optionId: "allow_once",
            optionIdRawJson: '"allow_once"',
            label: "允许应用补丁",
            kind: "allow_once",
            rawJson: "{}",
          },
          {
            optionId: "reject_once",
            optionIdRawJson: '"reject_once"',
            label: "拒绝",
            kind: "reject_once",
            rawJson: "{}",
          },
        ],
        subagentSessionId: null,
      },
    }),
  );

  // 5. 第二张独立提问卡（用于验证跳过态立即终态锁定）
  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 29, {
      itemKey: "preview-elicit-skip",
      kind: "elicitation_card",
      turnIndex: 2,
      isComplete: false,
      textDelta: "是否附加性能基准",
      subagentSessionId: null,
      elicitationCard: {
        elicitationId: "elicit-skip-preview",
        mode: "form",
        status: "pending",
        allowCustomInput: false,
        subagentSessionId: null,
        submittedAnswer: null,
        questions: [
          {
            id: "q-bench",
            shortStem: "性能基准",
            prompt: "是否在 CI 中顺带运行性能基线采样？",
            multiSelect: false,
            options: [
              { id: "bench-yes", label: "是，采样 5 次", description: null, recommended: true },
              { id: "bench-no", label: "否，跳过", description: null, recommended: false },
            ],
          },
        ],
      },
    }),
  );

  // 6. 乱序 6+ 项审批卡（含超长文案、空 label 默认中文补齐、未知 kind 与多个 allow_always 收纳）
  store.mergeStreamDelta(
    nodeId,
    makeStreamDeltaFrame(sessionId, gen, ++seq, 30, {
      itemKey: "preview-appr-overflow-6",
      kind: "approval_card",
      turnIndex: 2,
      isComplete: false,
      textDelta: "git push origin feat/p3-fe1-validation",
      subagentSessionId: null,
      approvalCard: {
        approvalId: "appr-overflow-6",
        toolCallId: "tc-overflow-6",
        toolName: "exec_command: git push",
        status: "pending",
        selectedOptionId: null,
        options: [
          {
            optionId: "reject_forever",
            optionIdRawJson: '"reject_forever"',
            label: "",
            kind: "reject_always",
            rawJson: "{}",
          },
          {
            optionId: "always_prefix_git",
            optionIdRawJson: '"always_prefix_git"',
            label: "始终允许所有 git 子命令在当前受管工作区内自动放行执行且不再重复询问",
            kind: "allow_always",
            rawJson: "{}",
          },
          {
            optionId: "custom_fallback_opt",
            optionIdRawJson: '"custom_fallback_opt"',
            label: "仅查看参数详情",
            kind: "custom_future_kind",
            rawJson: "{}",
          },
          {
            optionId: "always_exact_push",
            optionIdRawJson: '"always_exact_push"',
            label: "始终允许此推送命令",
            kind: "allow_always",
            rawJson: "{}",
          },
          {
            optionId: "reject_single",
            optionIdRawJson: '"reject_single"',
            label: "",
            kind: "reject_once",
            rawJson: "{}",
          },
          {
            optionId: "always_session",
            optionIdRawJson: '"always_session"',
            label: "本会话始终允许",
            kind: "allow_always",
            rawJson: "{}",
          },
          {
            optionId: "allow_single_long",
            optionIdRawJson: '"allow_single_long"',
            label: "仅本次允许执行当前远程推送命令并记录到审计日志中以便后续核对",
            kind: "allow_once",
            rawJson: "{}",
          },
        ],
        subagentSessionId: null,
      },
    }),
  );

  if (
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("d10b") === "1"
  ) {
    store.mergeStreamDelta(
      nodeId,
      makeStreamDeltaFrame(sessionId, gen, ++seq, 101, {
        itemKey: "preview-diag-d10b-unk",
        kind: "diagnostic_notice",
        turnIndex: 3,
        isComplete: true,
        textDelta: null,
        subagentSessionId: null,
        diagnosticNotice: {
          noticeId: "diag-d10b-unk",
          kind: "unsupported_reverse_request",
          method: 'experimental/unknown<img src=x onerror="window.__xssDiag=1">',
          summary: '已返回 JSON-RPC -32601（只读提示）<script>window.__xssDiag=2</script>',
          subagentSessionId: null,
        },
      }),
    );
    store.mergeStreamDelta(
      nodeId,
      makeStreamDeltaFrame(sessionId, gen, ++seq, 102, {
        itemKey: "preview-diag-d10b-blocked",
        kind: "diagnostic_notice",
        turnIndex: 3,
        isComplete: true,
        textDelta: null,
        subagentSessionId: null,
        diagnosticNotice: {
          noticeId: "diag-d10b-blocked",
          kind: "blocked_external_url_auth",
          method: null,
          summary: '已拦截非安全协议 URL：<img src=x onerror="window.__xssDiag=3">',
          subagentSessionId: null,
        },
      }),
    );
  }
}

export function ConversationPreview() {
  const scope =
    typeof window !== "undefined"
      ? parseMockScopeFromSearch(window.location.search)
      : "local_owner";
  const mock = createMockWorkbenchTransport(scope);
  const transport = mock.transport;
  const store = createWorkbenchStore();
  const [platform] = createSignal(detectBrowserDefaultPlatform());
  const bridge = createDesktopBridgePort(
    platform,
    mock.host.createBridgeTestControl(),
  );

  const [theme, setTheme] = createSignal<CanonicalThemeScheme>("obsidian");
  const [displayMode, setDisplayMode] = createSignal<ChatDisplayMode>("all");
  const [loadingOlder, setLoadingOlder] = createSignal(false);
  const [inspectedItem, setInspectedItem] =
    createSignal<ProjectedTimelineItem | null>(null);
  const [lastActionNote, setLastActionNote] = createSignal<string>(
    "就绪：正在展示 F-04 主/子共用对话时间线预览",
  );

  let reqSeq = 0;
  let streamSub: ManagedStreamSubscription | null = null;
  let unsubSessions: (() => void) | null = null;
  const nextReqId = () => `f04-prev-${++reqSeq}`;

  onCleanup(() => {
    streamSub?.stop();
    unsubSessions?.();
    transport.dispose("ConversationPreview 卸载");
  });

  onMount(() => {
    void (async () => {
      const welcome = await transport.handshake({
        protocolVersion: 1,
        productVersion: "0.1.0",
        clientKind: "local_workbench",
        features: ["cursor_stream", "sessions_summary", "host_status"],
      });
      store.setConnected(welcome.nodeId, welcome.grantedScope);
      unsubSessions = transport.subscribeWatch("sessions_summary", (frame) => {
        store.setSessions(frame.state, welcome.nodeId);
      });
      const list = await transport.sendCommand(nextReqId(), "session_list", {
        includeArchived: false,
      });
      store.setSessions(list.sessions, welcome.nodeId);
      const targetSid =
        list.sessions.find((s) => s.sessionId === "sess-alpha")?.sessionId ??
        list.sessions[0]?.sessionId;
      if (!targetSid) {
        return;
      }
      const enableD10b =
        typeof window !== "undefined" &&
        new URLSearchParams(window.location.search).get("d10b") === "1";
      if (enableD10b) {
        mock.host.injectUrlElicitationCard(
          targetSid,
          "preview-elicit-url-d10b",
          {
            elicitationId: "elicit-url-d10b",
            mode: "url",
            status: "pending",
            allowCustomInput: false,
            subagentSessionId: null,
            submittedAnswer: null,
            questions: [],
            urlAuth: {
              scheme: "https",
              displayOrigin: "https://auth.example.com",
              displayHost: "auth.example.com",
              displayPath: "/oauth/authorize",
              hasQueryParams: true,
              message: "请在宿主机浏览器完成 OAuth 授权",
              browserOpened: false,
            },
          },
          "请在宿主机浏览器完成 OAuth 授权",
        );
      }
      store.selectSession(targetSid, welcome.nodeId);
      const [firstPage, subagents] = await Promise.all([
        transport.sendCommand(nextReqId(), "session_history_page", {
          sessionId: targetSid,
          generation: null,
          subagentSessionId: null,
          direction: "backward_from_latest",
          cursorTurn: null,
          turnsPerPage: 10,
        }),
        transport.sendCommand(nextReqId(), "session_subagents_list", {
          sessionId: targetSid,
          generation: null,
          parentSessionId: null,
        }),
      ]);
      store.mergeHistoryPage(welcome.nodeId, firstPage);
      store.mergeSubagentsList(welcome.nodeId, subagents);
      injectPreviewEnhancementDeltas(store, welcome.nodeId, targetSid);

      const tl =
        store.state.timelinesByKey[makeSessionKey(welcome.nodeId, targetSid)];
      streamSub = createStreamWithRecovery({
        transport,
        sessionId: targetSid,
        initialCursor: tl?.generation
          ? { generation: tl.generation, lastEventSeq: tl.lastEventSeq }
          : null,
        createRequestId: nextReqId,
        getExpandedSubagentIds: () => {
          const cur =
            store.state.timelinesByKey[makeSessionKey(welcome.nodeId, targetSid)];
          return cur ? Object.keys(cur.subagentTimelines) : [];
        },
        onDelta: (frame) => {
          store.mergeStreamDelta(welcome.nodeId, frame);
        },
        onReset: async (newGen) => {
          store.resetGeneration(welcome.nodeId, targetSid, newGen);
        },
        onRecovered: () => {},
      });
    })();
  });

  const activeSession = createMemo(
    () =>
      store.state.sessions.find(
        (s) => s.sessionId === store.state.selectedSessionId,
      ) ?? null,
  );

  const activeTimeline = createMemo(() => {
    const sid = store.state.selectedSessionId;
    if (!sid) {
      return null;
    }
    return (
      store.state.timelinesByKey[makeSessionKey(store.state.nodeId, sid)] ?? null
    );
  });

  const forceReadOnly =
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("readonly") === "1";

  const canInteract = createMemo(
    () =>
      !forceReadOnly &&
      (store.state.grantedScope === "local_owner" ||
        store.state.grantedScope === "remote_client"),
  );

  const loadBlobRange: BlobRangeLoader = async (blobId, start, endInclusive) => {
    return bridge.loadBlobRange(store.state.nodeId, blobId, start, endInclusive);
  };

  const handleLoadOlder = async () => {
    const tl = activeTimeline();
    if (!tl || (tl.mainNextCursorTurn === null && tl.mainNextContinuation == null) || loadingOlder()) {
      return;
    }
    setLoadingOlder(true);
    try {
      const expectedGeneration = tl.generation;
      const older = await transport.sendCommand(
        nextReqId(),
        "session_history_page",
        {
          sessionId: tl.sessionId,
          generation: tl.generation,
          subagentSessionId: null,
          direction: "backward_from_latest",
          ...historyPosition(tl.mainNextCursorTurn, tl.mainNextContinuation),
          turnsPerPage: 10,
        },
      );
      store.mergeHistoryPage(store.state.nodeId, older, { expectedGeneration });
      setLastActionNote(`已加载更早历史页（共 ${older.items.length} 条）`);
    } finally {
      setLoadingOlder(false);
    }
  };

  const handleLoadSubagent = async (subagentSessionId: string) => {
    const tl = activeTimeline();
    if (!tl) {
      return;
    }
    const expectedGeneration = tl.generation;
    const page = await transport.sendCommand(nextReqId(), "session_history_page", {
      sessionId: tl.sessionId,
      generation: tl.generation,
      subagentSessionId,
      direction: "backward_from_latest",
      cursorTurn: null,
      turnsPerPage: 10,
    });
    store.mergeHistoryPage(store.state.nodeId, page, { expectedGeneration });
  };

  const handleLoadMoreSubagent = async (subagentSessionId: string) => {
    const tl = activeTimeline();
    const sub = tl?.subagentTimelines[subagentSessionId];
    if (!tl || !sub || (sub.nextCursorTurn === null && sub.nextContinuation == null)) {
      return;
    }
    const expectedGeneration = tl.generation;
    const page = await transport.sendCommand(nextReqId(), "session_history_page", {
      sessionId: tl.sessionId,
      generation: tl.generation,
      subagentSessionId,
      direction: "backward_from_latest",
      ...historyPosition(sub.nextCursorTurn, sub.nextContinuation),
      turnsPerPage: 10,
    });
    store.mergeHistoryPage(store.state.nodeId, page, { expectedGeneration });
  };

  const handleDecideApproval = async (
    approvalId: string,
    decision: PermissionDecisionInput,
  ) => {
    const sid = store.state.selectedSessionId;
    if (!sid) {
      return;
    }
    if (approvalId === "appr-patch-preview" || approvalId === "appr-overflow-6") {
      const tl = activeTimeline();
      const targetItem = tl?.mainItems.find(
        (it) => it.kind === "approval_card" && it.approvalCard?.approvalId === approvalId,
      );
      if (tl?.generation && targetItem?.approvalCard) {
        store.mergeStreamDelta(
          store.state.nodeId,
          makeStreamDeltaFrame(
            sid,
            tl.generation,
            tl.lastEventSeq + 1,
            targetItem.anchorSeq,
            {
              itemKey: targetItem.itemKey,
              kind: "approval_card",
              turnIndex: targetItem.turnIndex,
              isComplete: true,
              textDelta: null,
              subagentSessionId: null,
              approvalCard: {
                ...targetItem.approvalCard,
                status: decision.outcome === "cancelled" ? "cancelled" : "approved",
                selectedOptionId:
                  decision.outcome === "selected" ? decision.optionId : null,
              },
            },
          ),
        );
      }
      setLastActionNote(`预览审批 ${approvalId} 已裁决：${decision.outcome}`);
      return;
    }
    await transport.sendCommand(nextReqId(), "approval_decide", {
      sessionId: sid,
      approvalId,
      decision,
    });
    setLastActionNote(`审批 ${approvalId} 已提交：${decision.outcome}`);
  };

  const handleRespondElicitation = async (
    elicitationId: string,
    decision: ElicitationDecisionInput,
  ) => {
    const sid = store.state.selectedSessionId;
    if (!sid) {
      return;
    }
    if (elicitationId === "elicit-skip-preview") {
      const tl = activeTimeline();
      const targetItem = tl?.mainItems.find(
        (it) => it.itemKey === "preview-elicit-skip",
      );
      if (tl?.generation && targetItem?.elicitationCard) {
        store.mergeStreamDelta(
          store.state.nodeId,
          makeStreamDeltaFrame(
            sid,
            tl.generation,
            tl.lastEventSeq + 1,
            targetItem.anchorSeq,
            {
              itemKey: targetItem.itemKey,
              kind: "elicitation_card",
              turnIndex: targetItem.turnIndex,
              isComplete: true,
              textDelta: null,
              subagentSessionId: null,
              elicitationCard: {
                ...targetItem.elicitationCard,
                status: decision.kind === "cancelled" ? "cancelled" : "submitted",
                submittedAnswer:
                  decision.kind === "submit"
                    ? {
                        answers: decision.answers,
                        customNote: decision.customNote ?? null,
                      }
                    : null,
              },
            },
          ),
        );
      }
      setLastActionNote(`提问 ${elicitationId} 已处理：${decision.kind}`);
      return;
    }
    await transport.sendCommand(nextReqId(), "elicitation_respond", {
      sessionId: sid,
      elicitationId,
      decision,
    });
    setLastActionNote(`提问 ${elicitationId} 已提交：${decision.kind}`);
  };

  const handleOpenElicitationUrl = async (elicitationId: string) => {
    const sid = store.state.selectedSessionId;
    if (!sid) {
      return;
    }
    await transport.sendCommand(nextReqId(), "elicitation_open_url", {
      sessionId: sid,
      elicitationId,
    });
    setLastActionNote(`外部授权 ${elicitationId} 已请求打开浏览器`);
  };

  const handleOpenFileDiff = (entry: FileDiffEntry) => {
    setLastActionNote(`已触发文件审阅：${entry.path}`);
  };

  const handleForkFromItem = (item: ProjectedTimelineItem) => {
    setLastActionNote(`已触发单条回复 Fork：${item.itemKey}`);
  };

  const handleRevertMessage = async (
    item: ProjectedTimelineItem,
    nextText: string,
  ) => {
    setLastActionNote(
      `已确认对话回退并重发（磁盘不变）：${item.itemKey} -> ${nextText}`,
    );
  };

  const handleForkWorktree = () => {
    setLastActionNote("已触发工作区拓扑 Fork 新 Worktree");
  };

  return (
    <WorkbenchShell
      platform={platform()}
      theme={theme()}
      grantedScope={store.state.grantedScope}
      testId="conversation-preview-shell"
      leftOpen={false}
      rightOpen={false}
      hasRightPanel={false}
      rawInspector={{
        open: inspectedItem() !== null,
        item: inspectedItem(),
        onClose: () => setInspectedItem(null),
      }}
      main={
        <div class="conv-preview-container">
          <div class="conv-preview-toolbar">
            <div class="conv-preview-themes">
              <span class="tl-meta-muted">主题：</span>
              <For each={THEME_SCHEMES}>
                {(id) => (
                  <button
                    type="button"
                    class={
                      theme() === id
                        ? "desktop-button tl-btn-compact tl-btn-active"
                        : "desktop-button tl-btn-compact"
                    }
                    data-testid={`conv-preview-theme-${id}`}
                    onClick={() => setTheme(id)}
                  >
                    {THEME_METADATA[id].label}
                  </button>
                )}
              </For>
            </div>
            <span
              class="conv-preview-action-note tl-meta-muted"
              data-testid="conv-preview-action-note"
            >
              {lastActionNote()}
            </span>
          </div>

          <ConversationCanvas
            nodeLabel="本机节点 (Local)"
            nodeKind="local"
            nodeConnected={store.state.connected}
            session={activeSession()}
            timeline={activeTimeline()}
            canInteract={canInteract()}
            isLocalOwner={store.state.grantedScope === "local_owner"}
            displayMode={displayMode()}
            loadingOlder={loadingOlder()}
            durationLabel="1.8s"
            supportsFork={activeSession()?.capabilities.supportsFork ?? true}
            supportsRevert={activeSession()?.capabilities.supportsRevert ?? true}
            onChangeDisplayMode={setDisplayMode}
            onLoadOlderHistory={handleLoadOlder}
            onSilentPrefetchSubagent={handleLoadSubagent}
            onExpandSubagent={handleLoadSubagent}
            onLoadMoreSubagent={handleLoadMoreSubagent}
            onDecideApproval={handleDecideApproval}
            onRespondElicitation={handleRespondElicitation}
            onOpenElicitationUrl={handleOpenElicitationUrl}
            loadBlobRange={loadBlobRange}
            onInspectRaw={(item) => {
              setInspectedItem(item);
              setLastActionNote(`已打开 RawInspector：${item.itemKey}`);
            }}
            onOpenFileDiff={handleOpenFileDiff}
            onOpenFileRef={(refSpec) =>
              setLastActionNote(`已点击文件引用芯片：${refSpec}`)
            }
            onForkWorktree={handleForkWorktree}
            onForkFromItem={handleForkFromItem}
            onRevertMessage={handleRevertMessage}
            onCopyCode={(code) =>
              setLastActionNote(`已复制代码块 (${code.length} 字符)`)
            }
            onCopyMessage={(item) =>
              setLastActionNote(`已复制消息：${item.itemKey}`)
            }
            onCopyText={(text) =>
              setLastActionNote(`已复制路径：${text}`)
            }
          />
          <Show when={!activeTimeline()}>
            <div class="tl-meta-muted" style={{ padding: "12px" }}>
              正在初始化时间线预览…
            </div>
          </Show>
        </div>
      }
    />
  );
}
