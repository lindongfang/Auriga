/**
 * 独立高保真内存模拟传输驱动（非 Tauri 浏览器预览 & Playwright 双内核端到端验收专用）。
 *
 * 直接基于 `@auriga/contract-client` 的 `FrameSessionTransport` + `RawFrameChannel` 运行，
 * 确保控制帧格式、并发 `Command`、单调 `Watch`、`CursorStream` 增量与 `SessionActor` 语义一致。
 */

import {
  FrameSessionTransport,
  PROTOCOL_VERSION,
  type AccessScope,
  type ApprovalCardPayload,
  type ClientFrame,
  type CommandAction,
  type CommandPayload,
  type CommandResponse,
  type RawFrameChannel,
  type ServerFrame,
  type SessionSummary,
  type SubagentIndexEntry,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineHistoryItem,
  type WelcomeFrame,
} from "@auriga/contract-client";

export interface RecordedCommandCall {
  readonly requestId: string;
  readonly action: CommandAction;
  readonly payload: unknown;
}

export interface MockHostTestHandle {
  getCommandCalls(): readonly RecordedCommandCall[];
  getReleasedBlobIds(): readonly string[];
  getSpawnedProcessCount(): number;
  setApprovalDelayMs(delayMs: number): void;
  injectXssSamples(sessionId?: string): void;
  injectWideOverflowSamples(sessionId?: string): void;
  pushDeltaItem(
    sessionId: string,
    itemKey: string,
    text: string,
    eventSeqOverride?: number,
  ): void;
  startStreamBurst(sessionId?: string, count?: number): void;
  stopStreamBurst(): void;
  resolveApprovalRemotely(
    sessionId: string,
    approvalId: string,
    outcome: "approved" | "cancelled",
    selectedOptionId?: string | null,
  ): void;
  setSessionsSummary(nextSessions: readonly SessionSummary[]): void;
}

declare global {
  interface Window {
    __aurigaMockHost?: MockHostTestHandle;
  }
}

const GEN_ALPHA = "gen-alpha-1" as TimelineGenerationToken;
const GEN_BETA = "gen-beta-1" as TimelineGenerationToken;
const GEN_ARCHIVED = "gen-archived-1" as TimelineGenerationToken;

function buildSampleLongOutput(): string {
  const lines = Array.from({ length: 34 }, (_, idx) => `stdout line ${idx + 1}: check ok`);
  return [
    "[bash] cargo test -p auriga-host",
    ...lines,
    "完整日志已保存：auriga-blob://localhost/blob-0123456789abcdef",
  ].join("\n");
}

function buildSampleDiffOutput(): string {
  return [
    "[edit_file] 更新 src/workbench/DesktopWorkbenchApp.tsx",
    "```diff",
    "--- a/src/workbench/DesktopWorkbenchApp.tsx",
    "+++ b/src/workbench/DesktopWorkbenchApp.tsx",
    "@@ -10,3 +10,4 @@",
    " export function DesktopWorkbenchApp() {",
    "-  const mode = 'legacy';",
    "+  const mode = 'workbench';",
    "+  const strict = true;",
    " }",
    "```",
  ].join("\n");
}

function makeApprovalCard(
  approvalId: string,
  toolCallId: string,
  toolName: string,
  subagentSessionId: string | null,
  optionCount: 4 | 2,
): ApprovalCardPayload {
  const fourOptions = [
    {
      optionId: "allow_once",
      optionIdRawJson: '"allow_once"',
      label: "仅本次允许",
      kind: "allow_once",
      rawJson: '{"optionId":"allow_once","name":"仅本次允许","kind":"allow_once"}',
    },
    {
      optionId: "allow_always",
      optionIdRawJson: '"allow_always"',
      label: "始终允许",
      kind: "allow_always",
      rawJson: '{"optionId":"allow_always","name":"始终允许","kind":"allow_always"}',
    },
    {
      optionId: "reject_once",
      optionIdRawJson: '"reject_once"',
      label: "本次拒绝",
      kind: "reject_once",
      rawJson: '{"optionId":"reject_once","name":"本次拒绝","kind":"reject_once"}',
    },
    {
      optionId: "reject_always",
      optionIdRawJson: '"reject_always"',
      label: "永久拒绝",
      kind: "reject_always",
      rawJson: '{"optionId":"reject_always","name":"永久拒绝","kind":"reject_always"}',
    },
  ];
  const twoOptions = [
    {
      optionId: "approve_read",
      optionIdRawJson: '"approve_read"',
      label: "授权读取目录",
      kind: "allow_once",
      rawJson: '{"optionId":"approve_read","name":"授权读取目录","kind":"allow_once"}',
    },
    {
      optionId: "deny_read",
      optionIdRawJson: '"deny_read"',
      label: "拒绝读取",
      kind: "reject_once",
      rawJson: '{"optionId":"deny_read","name":"拒绝读取","kind":"reject_once"}',
    },
  ];
  return {
    approvalId,
    toolCallId,
    toolName,
    status: "pending",
    selectedOptionId: null,
    options: optionCount === 4 ? fourOptions : twoOptions,
    subagentSessionId,
  };
}

export function parseMockScopeFromSearch(search: string): AccessScope {
  const scope = new URLSearchParams(search).get("scope");
  switch (scope) {
    case "local_admin":
    case "remote_client":
    case "remote_notifier":
    case "unknown":
    case "local_owner":
      return scope;
    default:
      return "local_owner";
  }
}

export function createMockWorkbenchTransport(
  grantedScope: AccessScope = "local_owner",
): { readonly transport: FrameSessionTransport; readonly host: MockHostTestHandle } {
  const nodeId = "auriga-preview";
  const frameListeners = new Set<(frame: ServerFrame) => void>();
  const commandCalls: RecordedCommandCall[] = [];
  const releasedBlobIds: string[] = [];
  let approvalDelayMs = 0;
  let watchRevision = 1;
  let eventSeqCounter = 200;
  let nextAnchorSeq = 200;
  let sessionSeq = 1;
  let spawnedProcessCount = 0;
  let burstTimer: ReturnType<typeof setInterval> | null = null;

  const watchSubscriptions = new Map<string, string>();
  const streamSubscriptions = new Map<string, string>();

  let sessions: SessionSummary[] = [
    {
      sessionId: "sess-alpha",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: "codex",
      title: "Alpha 工作台集成会话",
      generation: GEN_ALPHA,
      isRunning: false,
      pendingApprovals: 3,
      queuedInputs: 0,
      archived: false,
    },
    {
      sessionId: "sess-beta",
      workspacePath: "D:/Workspace/Docs",
      harnessId: "pi",
      title: "Beta 历史只读排查",
      generation: GEN_BETA,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: false,
    },
    {
      sessionId: "sess-archived",
      workspacePath: "D:/Workspace/Legacy",
      harnessId: "codex",
      title: "已归档旧会话",
      generation: GEN_ARCHIVED,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: true,
    },
  ];

  // Alpha 会话两页主历史（Turn 0 为较早页，Turn 1 为最新页）
  const alphaOlderItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "alpha-u0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "请先检索现有桌面桥接实现，参考 [规范文档](https://example.com/spec)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "alpha-r0",
      kind: "reasoning_block",
      mergeMode: "replace",
      isComplete: true,
      text: "思考步骤：先只读检索 crates/host/src/desktop 与 clients/ 目录结构。",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 3, anchorSeq: 3 },
      turnIndex: 0,
      itemKey: "alpha-ro-1",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] crates/host/src/desktop/attached_pipe.rs (ok)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 4, anchorSeq: 4 },
      turnIndex: 0,
      itemKey: "alpha-ro-2",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[grep] forward_server_frame_to_main (3 matches)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 5, anchorSeq: 5 },
      turnIndex: 0,
      itemKey: "alpha-ro-3",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[list_files] clients/apps/desktop-workbench/src/",
      subagentSessionId: null,
    },
  ];

  const alphaLatestItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 10, anchorSeq: 10 },
      turnIndex: 1,
      itemKey: "alpha-bash-long",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleLongOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 11, anchorSeq: 11 },
      turnIndex: 1,
      itemKey: "alpha-ro-single",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] single-after-bash.ts",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 12, anchorSeq: 12 },
      turnIndex: 1,
      itemKey: "alpha-diff",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleDiffOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 13, anchorSeq: 13 },
      turnIndex: 1,
      itemKey: "alpha-sub-del-1",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "委派安全审查子 Agent",
      subagentSessionId: null,
      delegation: {
        delegationId: "del-sub-1",
        subagentSessionId: "sub-sec-1",
        parentSessionId: "sess-alpha",
        parentToolCallId: "tc-sub-1",
        title: "安全与协议巡检子 Agent",
        status: "completed",
      },
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 14, anchorSeq: 14 },
      turnIndex: 1,
      itemKey: "alpha-appr-main",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "请求执行高风险命令",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-main-4",
        "tc-main-exec",
        "run_command: cargo build",
        null,
        4,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 16, anchorSeq: 16 },
      turnIndex: 1,
      itemKey: "alpha-appr-sub",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "子会话请求读取凭证目录",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-sub-2",
        "tc-sub-read",
        "inspect_config",
        "sub-sec-1",
        2,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 17, anchorSeq: 17 },
      turnIndex: 1,
      itemKey: "alpha-appr-cancel",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "待本地取消审批卡片",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-local-cancel",
        "tc-local-cancel",
        "write_temp_file",
        null,
        2,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 18, anchorSeq: 18 },
      turnIndex: 1,
      itemKey: "alpha-huge-blob",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] 超大日志输出 (>256KiB)\n请按 Range 分片拉取：auriga-blob://localhost/blob-huge0123456789",
      subagentSessionId: null,
    },
  ];

  const sub1Page0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 30, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "sub1-step-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话第 1 页：开始核查 CSP 与导航白名单。",
      subagentSessionId: "sub-sec-1",
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 31, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "sub1-nested-del",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "嵌套派发孙子验证器",
      subagentSessionId: "sub-sec-1",
      delegation: {
        delegationId: "del-nested-2",
        subagentSessionId: "sub-nested-2",
        parentSessionId: "sub-sec-1",
        parentToolCallId: "tc-nested",
        title: "嵌套 WebKit 核验子 Agent",
        status: "completed",
      },
    },
  ];

  const sub1Page1: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 32, anchorSeq: 3 },
      turnIndex: 1,
      itemKey: "sub1-step-2",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话第 2 页：全部核验通过。",
      subagentSessionId: "sub-sec-1",
    },
  ];

  const nestedSubPage0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 40, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "nested-step-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "嵌套子会话步骤：WebKit overflow 检查通过。",
      subagentSessionId: "sub-nested-2",
    },
  ];

  const betaItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_BETA, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "beta-msg-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "Beta 会话首屏快照已从 transcript.db 只读加载（零活跃进程）。\n\n```ts\nexport const ready = true;\n```",
      subagentSessionId: null,
    },
  ];

  const mainHistoryBySession = new Map<string, TimelineHistoryItem[][]>([
    ["sess-alpha", [alphaOlderItems, alphaLatestItems]],
    ["sess-beta", [betaItems]],
    ["sess-archived", []],
  ]);

  const subagentsBySession = new Map<string, SubagentIndexEntry[]>([
    [
      "sess-alpha",
      [
        {
          delegationId: "del-sub-1",
          subagentSessionId: "sub-sec-1",
          parentSessionId: "sess-alpha",
          parentAnchorSeq: 13,
          parentTurnIndex: 1,
          parentToolCallId: "tc-sub-1",
          title: "安全与协议巡检子 Agent",
          status: "completed",
          hasHistory: true,
        },
      ],
    ],
  ]);

  const emitFrame = (frame: ServerFrame) => {
    for (const listener of frameListeners) {
      listener(frame);
    }
  };

  const broadcastSessionsSummary = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "sessions_summary") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: { topic: "sessions_summary", snapshot: [...sessions] },
        });
      }
    }
  };

  const broadcastHostStatus = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "host_status") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: {
            topic: "host_status",
            snapshot: {
              nodeId,
              protocolVersion: PROTOCOL_VERSION,
              productVersion: "0.1.0-preview",
              activeSessions: sessions.filter((s) => !s.archived).length,
              remoteGatewayEnabled: false,
            },
          },
        });
      }
    }
  };

  const emitStreamDelta = (
    streamId: string,
    delta: TimelineDelta,
    mergeMode: "append" | "replace",
    anchorSeq: number,
  ) => {
    const sess = sessions.find((s) => s.sessionId === streamId);
    const generation = sess?.generation ?? GEN_ALPHA;
    eventSeqCounter += 1;
    for (const [subId, targetStreamId] of streamSubscriptions) {
      if (targetStreamId === streamId) {
        emitFrame({
          type: "stream_delta",
          subscriptionId: subId,
          frame: {
            streamId,
            stamp: {
              generation,
              eventSeq: eventSeqCounter,
              anchorSeq,
            },
            mergeMode,
            coalesced: false,
            delta,
          },
        });
      }
    }
  };

  const respondOk = (requestId: string, response: CommandResponse) => {
    emitFrame({
      type: "command_result",
      requestId,
      outcome: { status: "ok", response },
    });
  };

  const handleCommand = (requestId: string, command: CommandPayload) => {
    commandCalls.push({
      requestId,
      action: command.action,
      payload: command.payload,
    });

    const requireOwner = () => {
      if (grantedScope !== "local_owner" && grantedScope !== "remote_client") {
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "unauthorized",
            message: "当前作用域无会话写权限",
          },
        });
        return false;
      }
      return true;
    };

    switch (command.action) {
      case "host_status":
        respondOk(requestId, {
          action: "host_status",
          data: {
            nodeId,
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0-preview",
            activeSessions: sessions.filter((s) => !s.archived).length,
            remoteGatewayEnabled: false,
          },
        });
        return;

      case "session_list": {
        const list = command.payload.includeArchived
          ? sessions
          : sessions.filter((s) => !s.archived);
        respondOk(requestId, {
          action: "session_list",
          data: { sessions: [...list] },
        });
        return;
      }

      case "session_create": {
        if (!requireOwner()) return;
        sessionSeq += 1;
        spawnedProcessCount += 1;
        const newId = `sess-created-${sessionSeq}`;
        const newGen = `gen-created-${sessionSeq}` as TimelineGenerationToken;
        const createdSummary: SessionSummary = {
          sessionId: newId,
          workspacePath: command.payload.workspacePath,
          harnessId: command.payload.harnessId,
          title: command.payload.title ?? `会话 ${sessionSeq}`,
          generation: newGen,
          isRunning: false,
          pendingApprovals: 0,
          queuedInputs: 0,
          archived: false,
        };
        sessions = [createdSummary, ...sessions];
        mainHistoryBySession.set(newId, [[]]);
        respondOk(requestId, {
          action: "session_create",
          data: { sessionId: newId, generation: newGen },
        });
        broadcastSessionsSummary();
        return;
      }

      case "session_history_page": {
        const p = command.payload;
        if (p.subagentSessionId === "sub-sec-1") {
          const turn = p.cursorTurn ?? 0;
          const items = turn === 0 ? sub1Page0 : sub1Page1;
          respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_ALPHA,
              subagentSessionId: "sub-sec-1",
              items,
              nextCursorTurn: turn === 0 ? 1 : null,
              persistedWatermarkSeq: 40,
              hasWriteGap: false,
            },
          });
          return;
        }
        if (p.subagentSessionId === "sub-nested-2") {
          respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_ALPHA,
              subagentSessionId: "sub-nested-2",
              items: nestedSubPage0,
              nextCursorTurn: null,
              persistedWatermarkSeq: 40,
              hasWriteGap: false,
            },
          });
          return;
        }
        const pages = mainHistoryBySession.get(p.sessionId) ?? [[]];
        const targetIdx =
          p.cursorTurn === null || p.cursorTurn === undefined
            ? Math.max(0, pages.length - 1)
            : Math.max(0, Math.min(pages.length - 1, p.cursorTurn));
        const items = pages[targetIdx] ?? [];
        const nextCursorTurn = targetIdx > 0 ? targetIdx - 1 : null;
        const sess = sessions.find((s) => s.sessionId === p.sessionId);
        respondOk(requestId, {
          action: "session_history_page",
          data: {
            sessionId: p.sessionId,
            generation: sess?.generation ?? GEN_ALPHA,
            subagentSessionId: null,
            items,
            nextCursorTurn,
            persistedWatermarkSeq: 15,
            hasWriteGap: false,
          },
        });
        return;
      }

      case "session_subagents_list": {
        const p = command.payload;
        const sess = sessions.find((s) => s.sessionId === p.sessionId);
        respondOk(requestId, {
          action: "session_subagents_list",
          data: {
            sessionId: p.sessionId,
            generation: sess?.generation ?? GEN_ALPHA,
            subagents: subagentsBySession.get(p.sessionId) ?? [],
          },
        });
        return;
      }

      case "session_prompt": {
        if (!requireOwner()) return;
        const p = command.payload;
        spawnedProcessCount += 1;
        const existing = sessions.find((s) => s.sessionId === p.sessionId);
        const wasRunning = existing?.isRunning ?? false;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId
            ? {
                ...s,
                isRunning: true,
                queuedInputs: wasRunning ? s.queuedInputs + 1 : s.queuedInputs,
              }
            : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_prompt",
          data: { sessionId: p.sessionId, runId: `run-${++eventSeqCounter}` },
        });
        const anchor = ++nextAnchorSeq;
        emitStreamDelta(
          p.sessionId,
          {
            itemKey: `user-${anchor}`,
            kind: "user_prompt",
            turnIndex: 2,
            isComplete: true,
            textDelta: p.text,
            subagentSessionId: null,
          },
          "replace",
          anchor,
        );
        return;
      }

      case "session_cancel": {
        if (!requireOwner()) return;
        const p = command.payload;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId
            ? { ...s, isRunning: false, queuedInputs: 0 }
            : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_cancel",
          data: { accepted: true },
        });
        return;
      }

      case "approval_decide": {
        if (!requireOwner()) return;
        const p = command.payload;
        const finishDecide = () => {
          const isSelected = p.decision.outcome === "selected";
          const cardMeta =
            p.approvalId === "appr-main-4"
              ? {
                  itemKey: "alpha-appr-main",
                  anchorSeq: 14,
                  baseCard: makeApprovalCard(
                    "appr-main-4",
                    "tc-main-exec",
                    "run_command: cargo build",
                    null,
                    4,
                  ),
                }
              : p.approvalId === "appr-local-cancel"
                ? {
                    itemKey: "alpha-appr-cancel",
                    anchorSeq: 17,
                    baseCard: makeApprovalCard(
                      "appr-local-cancel",
                      "tc-local-cancel",
                      "write_temp_file",
                      null,
                      2,
                    ),
                  }
                : {
                    itemKey: "alpha-appr-sub",
                    anchorSeq: 16,
                    baseCard: makeApprovalCard(
                      "appr-sub-2",
                      "tc-sub-read",
                      "inspect_config",
                      "sub-sec-1",
                      2,
                    ),
                  };
          emitStreamDelta(
            p.sessionId,
            {
              itemKey: cardMeta.itemKey,
              kind: "approval_card",
              turnIndex: 1,
              isComplete: true,
              textDelta: null,
              subagentSessionId: null,
              approvalCard: {
                ...cardMeta.baseCard,
                status: isSelected ? "approved" : "cancelled",
                selectedOptionId:
                  p.decision.outcome === "selected" ? p.decision.optionId : null,
              },
            },
            "replace",
            cardMeta.anchorSeq,
          );
          sessions = sessions.map((s) =>
            s.sessionId === p.sessionId
              ? { ...s, pendingApprovals: Math.max(0, s.pendingApprovals - 1) }
              : s,
          );
          broadcastSessionsSummary();
          respondOk(requestId, {
            action: "approval_decide",
            data: {
              sessionId: p.sessionId,
              approvalId: p.approvalId,
              applied: true,
            },
          });
        };
        if (approvalDelayMs > 0) {
          setTimeout(finishDecide, approvalDelayMs);
        } else {
          finishDecide();
        }
        return;
      }

      case "blob_lease_release": {
        if (!requireOwner()) return;
        releasedBlobIds.push(command.payload.blobId);
        respondOk(requestId, {
          action: "blob_lease_release",
          data: { accepted: true },
        });
        return;
      }

      case "session_archive": {
        if (!requireOwner()) return;
        const p = command.payload;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId ? { ...s, archived: p.archived } : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_archive",
          data: { sessionId: p.sessionId, archived: p.archived },
        });
        return;
      }

      case "session_delete_hard": {
        if (!requireOwner()) return;
        const p = command.payload;
        sessions = sessions.filter((s) => s.sessionId !== p.sessionId);
        mainHistoryBySession.delete(p.sessionId);
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_delete_hard",
          data: {
            sessionId: p.sessionId,
            deleted: true,
            nativeDeleteAttempted: false,
            nativeDeleteSucceeded: false,
          },
        });
        return;
      }

      default:
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "capability_unsupported",
            message: `Mock 宿主暂未实现指令：${command.action}`,
          },
        });
    }
  };

  const welcomeFrame: WelcomeFrame = {
    nodeId,
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-preview",
    grantedScope,
    acceptedFeatures: ["cursor_stream", "sessions_summary"],
  };

  const channel: RawFrameChannel = {
    preAuthorizedWelcome: async () => welcomeFrame,
    async send(frame: ClientFrame): Promise<void> {
      if (frame.type === "subscribe") {
        if (frame.target.kind === "watch") {
          watchSubscriptions.set(frame.subscriptionId, frame.target.topic);
          queueMicrotask(() => {
            if (frame.target.kind === "watch" && frame.target.topic === "sessions_summary") {
              broadcastSessionsSummary();
            } else if (frame.target.kind === "watch" && frame.target.topic === "host_status") {
              broadcastHostStatus();
            }
          });
        } else {
          streamSubscriptions.set(frame.subscriptionId, frame.target.streamId);
        }
        return;
      }
      if (frame.type === "unsubscribe") {
        watchSubscriptions.delete(frame.subscriptionId);
        streamSubscriptions.delete(frame.subscriptionId);
        return;
      }
      if (frame.type === "command") {
        queueMicrotask(() => {
          handleCommand(frame.requestId, frame.command);
        });
      }
    },
    onFrame(handler) {
      frameListeners.add(handler);
      return () => {
        frameListeners.delete(handler);
      };
    },
  };

  const transport = new FrameSessionTransport(channel);

  const host: MockHostTestHandle = {
    getCommandCalls: () => [...commandCalls],
    getReleasedBlobIds: () => [...releasedBlobIds],
    getSpawnedProcessCount: () => spawnedProcessCount,
    setApprovalDelayMs: (delayMs) => {
      approvalDelayMs = delayMs;
    },
    injectXssSamples: (sessionId = "sess-alpha") => {
      sessions = sessions.map((s) =>
        s.sessionId === sessionId
          ? { ...s, title: '<img src=x onerror="window.__aurigaXss=2">XSS标题' }
          : s,
      );
      broadcastSessionsSummary();
      const a1 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-msg-${a1}`,
          kind: "assistant_message",
          turnIndex: 3,
          isComplete: true,
          textDelta: [
            '<script>window.__aurigaXss=1</script>',
            '<img src=x onerror="window.__aurigaXss=2">',
            '<svg><script>window.__aurigaXss=3</script></svg>',
            "点击 [evil](javascript:window.__aurigaXss=4)",
            "或 data:text/html,<script>window.__aurigaXss=5</script>",
          ].join("\n"),
          subagentSessionId: null,
        },
        "replace",
        a1,
      );
      const a2 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-tool-${a2}`,
          kind: "tool_call",
          turnIndex: 3,
          isComplete: true,
          textDelta: [
            "[bash] xss output",
            "```diff",
            "--- a/xss.txt",
            "+++ b/xss.txt",
            "@@ -1,1 +1,2 @@",
            "-safe",
            '+<script>window.__aurigaXss=6</script>',
            "```",
          ].join("\n"),
          subagentSessionId: null,
        },
        "replace",
        a2,
      );
      const a3 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-appr-${a3}`,
          kind: "approval_card",
          turnIndex: 3,
          isComplete: false,
          textDelta: "XSS 审批卡片测试",
          subagentSessionId: null,
          approvalCard: {
            approvalId: `appr-xss-${a3}`,
            toolCallId: `tc-xss-${a3}`,
            toolName: '<img src=x onerror="window.__aurigaXss=7">bad_tool',
            status: "pending",
            selectedOptionId: null,
            options: [
              {
                optionId: "allow_once",
                optionIdRawJson: '"allow_once"',
                label: '<script>window.__aurigaXss=8</script>允许',
                kind: "allow_once",
                rawJson: "{}",
              },
            ],
            subagentSessionId: null,
          },
        },
        "replace",
        a3,
      );
    },
    injectWideOverflowSamples: (sessionId = "sess-alpha") => {
      const longToken = `WIDE_UNBREAKABLE_${"X".repeat(220)}_END`;
      sessions = sessions.map((s) =>
        s.sessionId === sessionId ? { ...s, title: longToken } : s,
      );
      broadcastSessionsSummary();
      const anchor = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `wide-msg-${anchor}`,
          kind: "assistant_message",
          turnIndex: 3,
          isComplete: true,
          textDelta: `${longToken}\n\n\`\`\`ts\nconst overflow = "${"Y".repeat(240)}";\n\`\`\``,
          subagentSessionId: null,
        },
        "replace",
        anchor,
      );
    },
    pushDeltaItem: (sessionId, itemKey, text, eventSeqOverride) => {
      const anchor = ++nextAnchorSeq;
      const sess = sessions.find((s) => s.sessionId === sessionId);
      const generation = sess?.generation ?? GEN_ALPHA;
      const seq = eventSeqOverride ?? ++eventSeqCounter;
      for (const [subId, targetStreamId] of streamSubscriptions) {
        if (targetStreamId === sessionId) {
          emitFrame({
            type: "stream_delta",
            subscriptionId: subId,
            frame: {
              streamId: sessionId,
              stamp: { generation, eventSeq: seq, anchorSeq: anchor },
              mergeMode: "replace",
              coalesced: false,
              delta: {
                itemKey,
                kind: "assistant_message",
                turnIndex: 3,
                isComplete: true,
                textDelta: text,
                subagentSessionId: null,
              },
            },
          });
        }
      }
    },
    startStreamBurst: (sessionId = "sess-alpha", count = 80) => {
      if (burstTimer !== null) {
        clearInterval(burstTimer);
      }
      const anchor = ++nextAnchorSeq;
      const itemKey = `burst-msg-${anchor}`;
      let tick = 0;
      burstTimer = setInterval(() => {
        tick += 1;
        emitStreamDelta(
          sessionId,
          {
            itemKey,
            kind: "assistant_message",
            turnIndex: 4,
            isComplete: tick >= count,
            textDelta: tick % 4 === 0 ? `replace-frame-${tick} ` : `chunk-${tick} `,
            subagentSessionId: null,
          },
          tick % 4 === 0 ? "replace" : "append",
          anchor,
        );
        sessions = sessions.map((s) =>
          s.sessionId === sessionId
            ? { ...s, isRunning: tick < count, queuedInputs: tick % 3 }
            : s,
        );
        broadcastSessionsSummary();
        if (tick >= count && burstTimer !== null) {
          clearInterval(burstTimer);
          burstTimer = null;
        }
      }, 15);
    },
    stopStreamBurst: () => {
      if (burstTimer !== null) {
        clearInterval(burstTimer);
        burstTimer = null;
      }
    },
    resolveApprovalRemotely: (sessionId, approvalId, outcome, selectedOptionId = null) => {
      const cardItemKey =
        approvalId === "appr-main-4" ? "alpha-appr-main" : "alpha-appr-sub";
      const baseCard =
        approvalId === "appr-main-4"
          ? makeApprovalCard("appr-main-4", "tc-main-exec", "run_command: cargo build", null, 4)
          : makeApprovalCard("appr-sub-2", "tc-sub-read", "inspect_config", "sub-sec-1", 2);
      emitStreamDelta(
        sessionId,
        {
          itemKey: cardItemKey,
          kind: "approval_card",
          turnIndex: 1,
          isComplete: true,
          textDelta: null,
          subagentSessionId: null,
          approvalCard: {
            ...baseCard,
            status: outcome,
            selectedOptionId: outcome === "approved" ? (selectedOptionId ?? "allow_once") : null,
          },
        },
        "replace",
        approvalId === "appr-main-4" ? 14 : 16,
      );
      sessions = sessions.map((s) =>
        s.sessionId === sessionId
          ? { ...s, pendingApprovals: Math.max(0, s.pendingApprovals - 1) }
          : s,
      );
      broadcastSessionsSummary();
    },
    setSessionsSummary: (nextSessions) => {
      sessions = [...nextSessions];
      broadcastSessionsSummary();
    },
  };

  if (typeof window !== "undefined") {
    window.__aurigaMockHost = host;
  }

  return { transport, host };
}
