import { describe, expect, it } from "vitest";
import {
  FrameSessionTransport,
  MultiNodeSessionStore,
  PROTOCOL_VERSION,
  applyHistoryPage,
  applyStreamDelta,
  buildRenderBlocks,
  createEmptySessionTimeline,
  createStreamWithRecovery,
  extractBlobReferences,
  parseStructuredDiff,
  recoverLaggedStream,
  summarizeLargeOutput,
  type ClientFrame,
  type CursorStreamFrame,
  type HelloFrame,
  type RawFrameChannel,
  type ServerFrame,
  type SessionHistoryPageParams,
  type SessionHistoryPageResult,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineHistoryItem,
  type WelcomeFrame,
} from "@auriga/contract-client";

const GEN1 = "gen-1" as TimelineGenerationToken;
const GEN2 = "gen-2" as TimelineGenerationToken;

function hello(): HelloFrame {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0",
    clientKind: "local_workbench",
    features: [],
  };
}

function welcome(nodeId = "node-a"): WelcomeFrame {
  return {
    nodeId,
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0",
    grantedScope: "local_owner",
    acceptedFeatures: [],
  };
}

function makeDelta(
  seq: number,
  anchorSeq: number,
  itemKey: string,
  textDelta: string | null,
  opts?: {
    readonly generation?: TimelineGenerationToken;
    readonly mergeMode?: "append" | "replace";
    readonly kind?: TimelineDelta["kind"];
    readonly isComplete?: boolean;
    readonly subagentSessionId?: string | null;
    readonly turnIndex?: number;
  },
): CursorStreamFrame<TimelineDelta> {
  return {
    streamId: "sess-1",
    stamp: {
      generation: opts?.generation ?? GEN1,
      eventSeq: seq,
      anchorSeq,
    },
    mergeMode: opts?.mergeMode ?? "append",
    coalesced: false,
    delta: {
      itemKey,
      kind: opts?.kind ?? "assistant_message",
      turnIndex: opts?.turnIndex ?? 1,
      isComplete: opts?.isComplete ?? false,
      textDelta,
      subagentSessionId: opts?.subagentSessionId ?? null,
    },
  };
}

function makeHistItem(
  seq: number,
  anchorSeq: number,
  itemKey: string,
  text: string,
  opts?: {
    readonly generation?: TimelineGenerationToken;
    readonly mergeMode?: "append" | "replace";
    readonly subagentSessionId?: string | null;
    readonly turnIndex?: number;
  },
): TimelineHistoryItem {
  return {
    stamp: {
      generation: opts?.generation ?? GEN1,
      eventSeq: seq,
      anchorSeq,
    },
    turnIndex: opts?.turnIndex ?? 1,
    itemKey,
    kind: "assistant_message",
    mergeMode: opts?.mergeMode ?? "append",
    isComplete: true,
    text,
    subagentSessionId: opts?.subagentSessionId ?? null,
  };
}

describe("WKBN-002: CursorStream 恢复协调器、多节点隔离与时间线投影", () => {
  it("跨多轮 StreamLagged 恢复：先退订旧流、按 minPageEventSeq<=localAppliedSeq+1 翻页、刷新已展开子会话、hasWriteGap 有界收敛", async () => {
    const sent: ClientFrame[] = [];
    const frameListeners = new Set<(f: ServerFrame) => void>();
    const historyCalls: SessionHistoryPageParams[] = [];

    const channel: RawFrameChannel = {
      preAuthorizedWelcome: async () => welcome("node-a"),
      async send(frame) {
        sent.push(frame);
        if (frame.type === "command" && frame.command.action === "session_history_page") {
          const p = frame.command.payload;
          historyCalls.push(p);
          queueMicrotask(() => {
            if (p.subagentSessionId === "subagent-1") {
              emit({
                type: "command_result",
                requestId: frame.requestId,
                outcome: {
                  status: "ok",
                  response: {
                    action: "session_history_page",
                    data: {
                      sessionId: p.sessionId,
                      generation: GEN1,
                      subagentSessionId: "subagent-1",
                      items: [
                        makeHistItem(14, 1, "sub-msg-1", "subagent refreshed", {
                          subagentSessionId: "subagent-1",
                          turnIndex: 0,
                        }),
                      ],
                      nextCursorTurn: null,
                      persistedWatermarkSeq: 99,
                      hasWriteGap: false,
                    },
                  },
                },
              });
              return;
            }
            // 主会话两页倒序分页：第 1 页返回最新轮（11..15，全局水位 15 已 >= 12），第 2 页返回 6..10
            const pageData: SessionHistoryPageResult =
              p.cursorTurn === null || p.cursorTurn === undefined
                ? {
                    sessionId: p.sessionId,
                    generation: GEN1,
                    subagentSessionId: null,
                    items: [
                      makeHistItem(11, 11, "m-11", "msg-11", { turnIndex: 2 }),
                      makeHistItem(15, 15, "m-15", "msg-15", { turnIndex: 2 }),
                    ],
                    nextCursorTurn: 1,
                    persistedWatermarkSeq: 15,
                    hasWriteGap: false,
                  }
                : {
                    sessionId: p.sessionId,
                    generation: GEN1,
                    subagentSessionId: null,
                    items: [
                      makeHistItem(6, 6, "m-6", "msg-6", { turnIndex: 1 }),
                      makeHistItem(10, 10, "m-10", "msg-10", { turnIndex: 1 }),
                    ],
                    nextCursorTurn: null,
                    persistedWatermarkSeq: 15,
                    hasWriteGap: false,
                  };
            emit({
              type: "command_result",
              requestId: frame.requestId,
              outcome: {
                status: "ok",
                response: { action: "session_history_page", data: pageData },
              },
            });
          });
        } else if (
          frame.type === "command" &&
          frame.command.action === "session_subagents_list"
        ) {
          queueMicrotask(() => {
            emit({
              type: "command_result",
              requestId: frame.requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "session_subagents_list",
                  data: {
                    sessionId: "sess-1",
                    generation: GEN1,
                    subagents: [
                      {
                        delegationId: "del-1",
                        subagentSessionId: "subagent-1",
                        parentSessionId: "sess-1",
                        parentAnchorSeq: 4,
                        parentTurnIndex: 0,
                        title: "Subagent 1",
                        status: "running",
                        hasHistory: true,
                      },
                    ],
                  },
                },
              },
            });
          });
        }
      },
      onFrame(handler) {
        frameListeners.add(handler);
        return () => frameListeners.delete(handler);
      },
    };
    const emit = (f: ServerFrame) => {
      for (const l of frameListeners) l(f);
    };

    const transport = new FrameSessionTransport(channel);
    await transport.handshake(hello());

    let reqCounter = 0;
    const receivedDeltas: number[] = [];
    const resets: TimelineGenerationToken[] = [];
    const recoveredResults: SessionHistoryPageResult[] = [];
    const subPagesRefreshed: SessionHistoryPageResult[] = [];

    const managed = createStreamWithRecovery({
      transport,
      sessionId: "sess-1",
      createRequestId: () => `rec-${++reqCounter}`,
      getExpandedSubagentIds: () => ["subagent-1"],
      onDelta: (frame) => receivedDeltas.push(frame.stamp.eventSeq),
      onReset: (newGen) => {
        resets.push(newGen);
      },
      onRecovered: (res) => {
        recoveredResults.push(...res.pagesChronological);
        subPagesRefreshed.push(...res.subagentPages);
      },
    });

    const firstSub = sent.find((f) => f.type === "subscribe");
    if (!firstSub || firstSub.type !== "subscribe") throw new Error("missing first sub");
    const subId1 = firstSub.subscriptionId;

    // 收到 1, 2, 重复 2, 5 -> localAppliedSeq = 5
    emit({ type: "stream_delta", subscriptionId: subId1, frame: makeDelta(1, 1, "m-1", "a") });
    emit({ type: "stream_delta", subscriptionId: subId1, frame: makeDelta(2, 2, "m-2", "b") });
    emit({ type: "stream_delta", subscriptionId: subId1, frame: makeDelta(2, 2, "m-2", "b-dup") });
    emit({ type: "stream_delta", subscriptionId: subId1, frame: makeDelta(5, 5, "m-5", "e") });
    expect(receivedDeltas).toEqual([1, 2, 5]);
    expect(managed.getAppliedSeq()).toBe(5);

    // 注入 StreamLagged { generation: GEN1, watermarkEventSeq: 12 }
    emit({
      type: "stream_lagged",
      subscriptionId: subId1,
      notice: { generation: GEN1, watermarkEventSeq: 12 },
    });

    // 等待异步恢复完成并重新订阅
    await new Promise((r) => setTimeout(r, 20));

    // 先退订旧订阅，再两页补齐 6..10 和 11..15，再刷新 subagent-1，最后以 lastEventSeq=15 重续
    expect(sent.some((f) => f.type === "unsubscribe" && f.subscriptionId === subId1)).toBe(true);
    expect(recoveredResults).toHaveLength(2);
    expect(recoveredResults[0]?.items.map((i) => i.stamp.eventSeq)).toEqual([6, 10]);
    expect(recoveredResults[1]?.items.map((i) => i.stamp.eventSeq)).toEqual([11, 15]);
    expect(subPagesRefreshed).toHaveLength(1);
    expect(subPagesRefreshed[0]?.subagentSessionId).toBe("subagent-1");

    const resub = sent.filter((f) => f.type === "subscribe")[1];
    expect(resub?.type).toBe("subscribe");
    if (resub?.type === "subscribe" && resub.target.kind === "cursor_stream") {
      expect(resub.target.resumeCursor).toEqual({
        generation: GEN1,
        lastEventSeq: 15,
      });
    }

    // 下发 StreamReset -> 触发回调并清零水位
    if (resub?.type === "subscribe") {
      emit({
        type: "stream_reset",
        subscriptionId: resub.subscriptionId,
        generation: GEN2,
      });
    }
    expect(resets).toEqual([GEN2]);
    expect(managed.getCurrentGeneration()).toBe(GEN2);
    expect(managed.getAppliedSeq()).toBe(0);
    managed.stop();

    // 验证 hasWriteGap: true 时有界收敛不死循环
    const gapChannel: RawFrameChannel = {
      preAuthorizedWelcome: async () => welcome("node-gap"),
      async send(frame) {
        if (frame.type === "command" && frame.command.action === "session_history_page") {
          queueMicrotask(() => {
            for (const l of gapListeners) {
              l({
                type: "command_result",
                requestId: frame.requestId,
                outcome: {
                  status: "ok",
                  response: {
                    action: "session_history_page",
                    data: {
                      sessionId: "sess-1",
                      generation: GEN1,
                      subagentSessionId: null,
                      items: [],
                      nextCursorTurn: 99,
                      persistedWatermarkSeq: 10,
                      hasWriteGap: true,
                    },
                  },
                },
              });
            }
          });
        }
      },
      onFrame(h) {
        gapListeners.add(h);
        return () => gapListeners.delete(h);
      },
    };
    const gapListeners = new Set<(f: ServerFrame) => void>();
    const gapTransport = new FrameSessionTransport(gapChannel);
    await gapTransport.handshake(hello());
    let gapCalls = 0;
    const gapRes = await recoverLaggedStream({
      transport: gapTransport,
      sessionId: "sess-1",
      notice: { generation: GEN1, watermarkEventSeq: 20 },
      localAppliedSeq: 2,
      createRequestId: () => `gap-${++gapCalls}`,
    });
    expect(gapCalls).toBe(1);
    expect(gapRes.outcome).toBe("recovered");
    if (gapRes.outcome === "recovered") {
      expect(gapRes.hasWriteGap).toBe(true);
    }
    expect(historyCalls.length).toBeGreaterThanOrEqual(3);
  });

  it("MultiNodeSessionStore 严格按 (nodeId, sessionId) 隔离，单调快照替换绝不误拼接且子水位不污染主游标", () => {
    const store = new MultiNodeSessionStore();

    // 两个节点拥有相同的 sessionId: "sess-1"
    store.applyStreamDelta("node-a", makeDelta(3, 3, "msg-1", "hello-A"));
    store.applyStreamDelta("node-b", makeDelta(1, 1, "msg-1", "hello-B", { generation: GEN2 }));

    expect(store.get("node-a", "sess-1")?.mainItems[0]?.text).toBe("hello-A");
    expect(store.get("node-a", "sess-1")?.generation).toBe(GEN1);
    expect(store.get("node-b", "sess-1")?.mainItems[0]?.text).toBe("hello-B");
    expect(store.get("node-b", "sess-1")?.generation).toBe(GEN2);

    // 验证 applyHistoryPage 对 mergeMode === "append" 的完整快照执行整体替换（绝不 += 重复拼接）
    // 以及先收实时 eventSeq=12 后到旧历史快照 eventSeq=11 不覆盖回退
    let state = createEmptySessionTimeline("node-a", "sess-1", GEN1);
    state = applyStreamDelta(
      state,
      makeDelta(10, 10, "msg-10", "first-", { mergeMode: "append" }),
    );
    state = applyHistoryPage(state, {
      sessionId: "sess-1",
      generation: GEN1,
      subagentSessionId: null,
      items: [makeHistItem(10, 10, "msg-10", "first-merged", { mergeMode: "append" })],
      nextCursorTurn: null,
      persistedWatermarkSeq: 10,
      hasWriteGap: false,
    });
    expect(state.mainItems.find((i) => i.itemKey === "msg-10")?.text).toBe("first-merged");

    state = applyStreamDelta(
      state,
      makeDelta(12, 10, "msg-10", "-live12", { mergeMode: "append" }),
    );
    expect(state.mainItems.find((i) => i.itemKey === "msg-10")?.text).toBe("first-merged-live12");
    expect(state.lastEventSeq).toBe(12);

    // 旧快照 eventSeq=11 晚到，不得覆盖 12 的正文
    state = applyHistoryPage(state, {
      sessionId: "sess-1",
      generation: GEN1,
      subagentSessionId: null,
      items: [makeHistItem(11, 10, "msg-10", "stale-11", { mergeMode: "append" })],
      nextCursorTurn: null,
      persistedWatermarkSeq: 11,
      hasWriteGap: false,
    });
    expect(state.mainItems.find((i) => i.itemKey === "msg-10")?.text).toBe("first-merged-live12");

    // 子会话分页带更高 persistedWatermarkSeq: 99，绝不能误推进主会话 lastEventSeq
    state = applyHistoryPage(state, {
      sessionId: "sess-1",
      generation: GEN1,
      subagentSessionId: "subagent-1",
      items: [
        makeHistItem(20, 1, "sub-msg-1", "sub-step", {
          subagentSessionId: "subagent-1",
          turnIndex: 0,
        }),
      ],
      nextCursorTurn: null,
      persistedWatermarkSeq: 99,
      hasWriteGap: false,
    });
    expect(state.lastEventSeq).toBe(12);
    expect(state.subagentTimelines["subagent-1"]?.items[0]?.text).toBe("sub-step");

    // anchorSeq 乱序插入与 Replace 语义校验
    state = applyStreamDelta(
      state,
      makeDelta(14, 5, "msg-anchor-5", "mid-draft", { mergeMode: "replace" }),
    );
    state = applyStreamDelta(
      state,
      makeDelta(15, 5, "msg-anchor-5", "mid-final", {
        mergeMode: "replace",
        isComplete: true,
      }),
    );
    expect(state.mainItems.map((i) => i.anchorSeq)).toEqual([5, 10]);
    expect(state.mainItems[0]?.text).toBe("mid-final");
    expect(state.mainItems[0]?.isComplete).toBe(true);

    // 主会话与多子会话（subagent-1 / subagent-2）实时 applyStreamDelta 交错隔离校验（R1-SQ-5）
    state = applyStreamDelta(
      state,
      makeDelta(21, 1, "sub1-live", "sub1-live-text", { subagentSessionId: "subagent-1" }),
    );
    state = applyStreamDelta(
      state,
      makeDelta(22, 1, "sub2-live", "sub2-live-text", { subagentSessionId: "subagent-2" }),
    );
    expect(state.subagentTimelines["subagent-1"]?.items.map((i) => i.itemKey)).toContain(
      "sub1-live",
    );
    expect(state.subagentTimelines["subagent-2"]?.items.map((i) => i.itemKey)).toEqual([
      "sub2-live",
    ]);
    expect(state.mainItems.some((i) => i.itemKey === "sub2-live")).toBe(false);

    // 显式 null 的 approvalCard / delegation 不得清空已有元数据（R1-TS-4）
    state = applyStreamDelta(state, {
      streamId: "sess-1",
      stamp: { generation: GEN1, eventSeq: 23, anchorSeq: 30 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "appr-keep",
        kind: "approval_card",
        turnIndex: 2,
        isComplete: false,
        textDelta: "审批",
        subagentSessionId: null,
        approvalCard: {
          approvalId: "appr-1",
          toolCallId: "tc-1",
          toolName: "bash",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: null,
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-1",
      stamp: { generation: GEN1, eventSeq: 24, anchorSeq: 30 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "appr-keep",
        kind: "approval_card",
        turnIndex: 2,
        isComplete: false,
        textDelta: "审批更新",
        subagentSessionId: null,
        approvalCard: null,
      },
    });
    expect(state.mainItems.find((i) => i.itemKey === "appr-keep")?.approvalCard?.approvalId).toBe(
      "appr-1",
    );
  });

  it("createStreamWithRecovery 在 lagged 恢复换代时捕获异步 onReset 异常交 onError 处理（R1-TS-3）", async () => {
    const listeners = new Set<(f: ServerFrame) => void>();
    const sent: ClientFrame[] = [];
    const channel: RawFrameChannel = {
      preAuthorizedWelcome: async () => welcome("node-reset-err"),
      async send(frame) {
        sent.push(frame);
        if (frame.type === "command" && frame.command.action === "session_history_page") {
          queueMicrotask(() => {
            for (const l of listeners) {
              l({
                type: "command_result",
                requestId: frame.requestId,
                outcome: {
                  status: "ok",
                  response: {
                    action: "session_history_page",
                    data: {
                      sessionId: "sess-1",
                      generation: GEN2,
                      subagentSessionId: null,
                      items: [],
                      nextCursorTurn: null,
                      persistedWatermarkSeq: 1,
                      hasWriteGap: false,
                    },
                  },
                },
              });
            }
          });
        }
      },
      onFrame(h) {
        listeners.add(h);
        return () => listeners.delete(h);
      },
    };
    const transport = new FrameSessionTransport(channel);
    await transport.handshake(hello());

    const capturedErrors: Error[] = [];
    const sub = createStreamWithRecovery({
      transport,
      sessionId: "sess-1",
      initialCursor: { generation: GEN1, lastEventSeq: 1 },
      createRequestId: () => "req-reset-err",
      onDelta: () => {},
      onReset: async () => {
        throw new Error("async-reset-boom");
      },
      onRecovered: () => {},
      onError: (err) => capturedErrors.push(err),
    });

    const firstSub = sent.find((f) => f.type === "subscribe");
    if (firstSub?.type === "subscribe") {
      for (const l of listeners) {
        l({
          type: "stream_lagged",
          subscriptionId: firstSub.subscriptionId,
          notice: { generation: GEN1, watermarkEventSeq: 5 },
        });
      }
    }
    await new Promise((r) => setTimeout(r, 20));
    expect(capturedErrors.some((e) => e.message.includes("async-reset-boom"))).toBe(true);
    sub.stop();
  });

  it("buildRenderBlocks 自动折叠连续 >= 2 条只读探索工具、parseStructuredDiff 解析结构化行并提取合法 auriga-blob", () => {
    const items = [
      {
        itemKey: "t1",
        anchorSeq: 1,
        lastItemEventSeq: 1,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[read_file] a.ts",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
      },
      {
        itemKey: "t2",
        anchorSeq: 2,
        lastItemEventSeq: 2,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[grep] foo",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
      },
      {
        itemKey: "t3",
        anchorSeq: 3,
        lastItemEventSeq: 3,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[list_files] src/",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
      },
      {
        itemKey: "t4",
        anchorSeq: 4,
        lastItemEventSeq: 4,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[bash] npm test",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
      },
      {
        itemKey: "t5",
        anchorSeq: 5,
        lastItemEventSeq: 5,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[read_file] single.ts",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
      },
    ];

    const blocks = buildRenderBlocks(items);
    expect(blocks).toHaveLength(3);
    expect(blocks[0]?.kind).toBe("readonly_tool_group");
    if (blocks[0]?.kind === "readonly_tool_group") {
      expect(blocks[0].items.map((i) => i.itemKey)).toEqual(["t1", "t2", "t3"]);
    }
    expect(blocks[1]?.kind).toBe("item");
    expect(blocks[2]?.kind).toBe("item");

    const diffBlocks = parseStructuredDiff([
      "```diff",
      "--- a/src/app.ts",
      "+++ b/src/app.ts",
      "@@ -10,3 +10,3 @@",
      " const x = 1;",
      "-const y = 2;",
      "+const y = 3;",
      "```",
    ].join("\n"));
    expect(diffBlocks).toHaveLength(1);
    expect(diffBlocks[0]?.header).toBe("src/app.ts");
    expect(diffBlocks[0]?.lines.some((l) => l.type === "del" && l.oldLineNumber === 11)).toBe(
      true,
    );
    expect(diffBlocks[0]?.lines.some((l) => l.type === "add" && l.newLineNumber === 11)).toBe(
      true,
    );

    const refs = extractBlobReferences(
      "output saved at auriga-blob://localhost/blob-0123456789abcdef and http://auriga-blob.localhost/bad..id",
    );
    expect(refs).toEqual(["blob-0123456789abcdef"]);

    const summary = summarizeLargeOutput(Array.from({ length: 40 }, (_, i) => `line-${i}`).join("\n"));
    expect(summary.isTruncated).toBe(true);
    expect(summary.totalLines).toBe(40);
  });

  it("PROT-025 投影器透传 promptStatus：applyHistoryPage 与 applyStreamDelta（replace/append）", () => {
    let state = createEmptySessionTimeline("node-a", "sess-1", GEN1);
    const hist: SessionHistoryPageResult = {
      sessionId: "sess-1",
      generation: GEN1,
      persistedWatermarkSeq: 5,
      subagentSessionId: null,
      items: [
        {
          stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 2 },
          turnIndex: 1,
          itemKey: "hist-cancelled",
          kind: "user_prompt",
          mergeMode: "replace",
          isComplete: true,
          text: "queued-hist",
          subagentSessionId: null,
          promptStatus: "cancelled_queued",
        },
        {
          stamp: { generation: GEN1, eventSeq: 3, anchorSeq: 3 },
          turnIndex: 2,
          itemKey: "hist-unknown",
          kind: "user_prompt",
          mergeMode: "replace",
          isComplete: true,
          text: "future-status",
          subagentSessionId: null,
          promptStatus: "unknown",
        },
      ],
      nextCursorTurn: null,
    };
    state = applyHistoryPage(state, hist, true);
    expect(state.mainItems.find((i) => i.itemKey === "hist-cancelled")?.promptStatus).toBe(
      "cancelled_queued",
    );
    expect(state.mainItems.find((i) => i.itemKey === "hist-unknown")?.promptStatus).toBe(
      "unknown",
    );

    state = applyStreamDelta(state, {
      streamId: "sess-1",
      stamp: { generation: GEN1, eventSeq: 6, anchorSeq: 4 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "live-cancelled",
        kind: "user_prompt",
        turnIndex: 3,
        isComplete: true,
        textDelta: "live-q",
        subagentSessionId: null,
        promptStatus: "cancelled_queued",
      },
    });
    expect(state.mainItems.find((i) => i.itemKey === "live-cancelled")?.promptStatus).toBe(
      "cancelled_queued",
    );

    state = applyStreamDelta(state, {
      streamId: "sess-1",
      stamp: { generation: GEN1, eventSeq: 7, anchorSeq: 4 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "live-cancelled",
        kind: "user_prompt",
        turnIndex: 3,
        isComplete: true,
        textDelta: "",
        subagentSessionId: null,
      },
    });
    expect(state.mainItems.find((i) => i.itemKey === "live-cancelled")?.promptStatus).toBe(
      "cancelled_queued",
    );

    state = applyStreamDelta(state, {
      streamId: "sess-1",
      stamp: { generation: GEN1, eventSeq: 8, anchorSeq: 4 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "live-cancelled",
        kind: "user_prompt",
        turnIndex: 3,
        isComplete: true,
        textDelta: "replaced",
        subagentSessionId: null,
        promptStatus: null,
      },
    });
    expect(state.mainItems.find((i) => i.itemKey === "live-cancelled")?.promptStatus).toBeNull();
  });
});
