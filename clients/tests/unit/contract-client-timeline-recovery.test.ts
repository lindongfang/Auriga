import { describe, expect, it } from "vitest";
import {
  FrameSessionTransport,
  MultiNodeSessionStore,
  TimelineIndex,
  PROTOCOL_VERSION,
  applyHistoryPage,
  applyInitialHistory,
  applyStreamDelta,
  applySubagentsList,
  buildRenderBlocks,
  collectSessionTreePendingGates,
  createEmptySessionTimeline,
  createStreamWithRecovery,
  extractBlobReferences,
  parseStructuredDiff,
  recoverLaggedStream,
  summarizeLargeOutput,
  type ClientFrame,
  type CursorStreamFrame,
  type ElicitationCardPayload,
  type FileDiffPayload,
  type HelloFrame,
  type PlanChecklistPayload,
  type RawFrameChannel,
  type ServerFrame,
  type SessionTransportPort,
  type SessionHistoryPageParams,
  type SessionHistoryPageResult,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineHistoryItem,
  type TurnUsagePayload,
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
  it("跨多轮 StreamLagged 恢复：先退订旧流、按共同边界与必要轮范围翻页、刷新已展开子会话、hasWriteGap 有界收敛", async () => {
    const sent: ClientFrame[] = [];
    const frameListeners = new Set<(f: ServerFrame) => void>();
    const historyCalls: SessionHistoryPageParams[] = [];
    let gapScope: string | null | false = false;
    const fixed = {
      recoveryId: "snapshot", boundarySeq: 15, firstTurnComplete: true, lastTurnComplete: true,
      requiredScopes: [{requiredFromTurn:1,requiredThroughTurn:2},{subagentSessionId:"subagent-1",requiredFromTurn:0,requiredThroughTurn:0}],
    };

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
                      ...fixed, firstTurn:0, lastTurn:0,sessionId: p.sessionId,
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
                      hasWriteGap: gapScope === "subagent-1",
                    },
                  },
                },
              });
              return;
            }
            // 主会话两页倒序分页：第 1 页返回最新轮（11..15，全局水位 15 已 >= 12），第 2 页返回 6..10
            const pageData: SessionHistoryPageResult =
              !p.continuation
                ? {
                    ...fixed,firstTurn:2,lastTurn:2,nextContinuation:"before",sessionId: p.sessionId,
                    generation: GEN1,
                    subagentSessionId: null,
                    items: [
                      makeHistItem(11, 11, "m-11", "msg-11", { turnIndex: 2 }),
                      makeHistItem(15, 15, "m-15", "msg-15", { turnIndex: 2 }),
                    ],
                    nextCursorTurn: 1,
                    persistedWatermarkSeq: 15,
                    hasWriteGap: gapScope === null,
                  }
                : {
                    ...fixed,firstTurn:1,lastTurn:1,sessionId: p.sessionId,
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

    for (const [scope, high] of [[false, false], ["subagent-1", false], [null, false], [false, true]] as const) {
      gapScope = scope;
      const notices: string[] = [];
      const stream = createStreamWithRecovery({
        transport, sessionId: "sess-1", initialCursor: {generation: GEN1,lastEventSeq: 5},
        createRequestId: () => "more-" + ++reqCounter,
        getExpandedSubagentIds: () => ["subagent-1"],
        onDelta: () => {}, onReset: () => {}, onRecovered: () => { notices.push("commit"); },
        onGap: () => { notices.push("gap"); },
      });
      const before = sent.filter(f => f.type === "subscribe");
      emit({ type: "stream_lagged", subscriptionId: before.at(-1)!.subscriptionId,
        notice: { generation: GEN1, watermarkEventSeq: high ? 16 : 12 } });
      await new Promise(r => setTimeout(r, 0));
      const success = scope === false && !high;
      expect(notices).toEqual([success ? "commit" : "gap"]);
      expect(stream.getAppliedSeq()).toBe(success ? 15 : 5);
      expect(sent.filter(f => f.type === "subscribe")).toHaveLength(before.length + Number(success));
      stream.stop();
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
        createdAtMs: null,
        diagnosticNotice: null,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[read_file] a.ts",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
        fileDiff: null,
        turnUsage: null,
        compactedAtMs: null,
        payloadRawBytes: null,
        planChecklist: null,
        elicitationCard: null,
      },
      {
        itemKey: "t2",
        anchorSeq: 2,
        lastItemEventSeq: 2,
        createdAtMs: null,
        diagnosticNotice: null,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[grep] foo",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
        fileDiff: null,
        turnUsage: null,
        compactedAtMs: null,
        payloadRawBytes: null,
        planChecklist: null,
        elicitationCard: null,
      },
      {
        itemKey: "t3",
        anchorSeq: 3,
        lastItemEventSeq: 3,
        createdAtMs: null,
        diagnosticNotice: null,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[list_files] src/",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
        fileDiff: null,
        turnUsage: null,
        compactedAtMs: null,
        payloadRawBytes: null,
        planChecklist: null,
        elicitationCard: null,
      },
      {
        itemKey: "t4",
        anchorSeq: 4,
        lastItemEventSeq: 4,
        createdAtMs: null,
        diagnosticNotice: null,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[bash] npm test",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
        fileDiff: null,
        turnUsage: null,
        compactedAtMs: null,
        payloadRawBytes: null,
        planChecklist: null,
        elicitationCard: null,
      },
      {
        itemKey: "t5",
        anchorSeq: 5,
        lastItemEventSeq: 5,
        createdAtMs: null,
        diagnosticNotice: null,
        turnIndex: 0,
        kind: "tool_call" as const,
        isComplete: true,
        text: "[read_file] single.ts",
        subagentSessionId: null,
        delegation: null,
        approvalCard: null,
        promptStatus: null,
        fileDiff: null,
        turnUsage: null,
        compactedAtMs: null,
        payloadRawBytes: null,
        planChecklist: null,
        elicitationCard: null,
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

  it("VTOOL-001 资源标识按协议字符集完整匹配，不截取非法长串或路径前缀", () => {
    const start = "auriga-blob://localhost/";
    const windows = "http://auriga-blob.localhost/";
    const min = "a".repeat(15) + "-";
    const max = "b".repeat(63) + "-";
    const exact = "c".repeat(64);
    for (const scheme of [start, windows]) {
      expect(extractBlobReferences(scheme + min)).toEqual([min]);
      expect(extractBlobReferences(scheme + max)).toEqual([max]);
      expect(extractBlobReferences("(" + scheme + exact + ").")).toEqual([exact]);
      expect(extractBlobReferences(scheme + min + "。")).toEqual([min]);
      for (const suffix of ["-", "-d", "X", "_", ".txt", "/part", "\\part", "%20", "?next", "#part",
        "+extra", "@extra", ":80", "&tail", "=more", "中"]) {
        expect(extractBlobReferences(scheme + exact + suffix)).toEqual([]);
      }
      expect(extractBlobReferences("other-" + scheme + min)).toEqual([]);
      expect(extractBlobReferences("链接：" + scheme + min + "， 继续")).toEqual([min]);
      expect(extractBlobReferences("`" + scheme + exact + "`")).toEqual([exact]);
    }
    expect(extractBlobReferences(start + min + " " + windows + min + "\n" + start + max)).toEqual([min, max]);
  });

  it("PROT-025 投影器透传 promptStatus：applyHistoryPage 与 applyStreamDelta（replace/append）", () => {
    let state = createEmptySessionTimeline("node-a", "sess-1", GEN1);
    const hist: SessionHistoryPageResult = {
      sessionId: "sess-1",
      generation: GEN1,
      persistedWatermarkSeq: 5,
      boundarySeq: 5,
      hasWriteGap: false,
      firstTurn: 1,
      lastTurn: 2,
      firstTurnComplete: true,
      lastTurnComplete: true,
      nextContinuation: null,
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
    state = applyHistoryPage(state, hist, { updateCursorTurn: true });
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

describe("WKBN-021: 全字段结构化投影、显式 null 保护与主子会话树待决门禁聚合冒泡", () => {
  const sampleFileDiff: FileDiffPayload = {
    itemId: "turn-diff",
    totalRawBytes: 128,
    files: [
      {
        path: "src/app.ts",
        kind: "update",
        movePath: null,
        byteLen: 128,
        preview: "@@ -1 +1 @@\n-old\n+new",
        truncated: false,
        diffBlobId: "df-0123456789abcdef",
      },
    ],
  };

  const sampleTurnUsage: TurnUsagePayload = {
    last: {
      inputTokens: 1200,
      cachedInputTokens: 800,
      cacheWriteInputTokens: 100,
      outputTokens: 320,
      reasoningOutputTokens: 64,
      totalTokens: 1520,
    },
    total: {
      inputTokens: 4800,
      cachedInputTokens: 2400,
      cacheWriteInputTokens: 300,
      outputTokens: 1200,
      reasoningOutputTokens: 200,
      totalTokens: 6000,
    },
    modelContextWindow: 200000,
  };

  const samplePlanChecklist: PlanChecklistPayload = {
    title: "执行计划",
    items: [
      { id: "p1", text: "补齐结构化字段", status: "completed" },
      { id: "p2", text: "实现全树门禁冒泡", status: "in_progress" },
    ],
  };

  const sampleElicitationCard: ElicitationCardPayload = {
    elicitationId: "elicit-1",
    mode: "form",
    status: "pending",
    allowCustomInput: true,
    subagentSessionId: null,
    submittedAnswer: null,
    questions: [
      {
        id: "q1",
        shortStem: "测试策略",
        prompt: "请选择需要执行的测试级别",
        multiSelect: false,
        options: [
          { id: "opt-unit", label: "仅单测", description: "快速验证", recommended: false },
          { id: "opt-full", label: "单测 + E2E", description: "全量回归", recommended: true },
        ],
      },
    ],
  };

  it("历史分页与实时 append/replace 完整透传 6 个新增结构化字段，显式 null 不清零既有载荷且保留冷态元数据", () => {
    let state = createEmptySessionTimeline("node-a", "sess-struct", GEN1);

    // 1. 历史分页注入携带全字段的历史条目与缺省字段回落 null 的条目
    state = applyHistoryPage(state, {
      sessionId: "sess-struct",
      generation: GEN1,
      subagentSessionId: null,
      persistedWatermarkSeq: 10,
      hasWriteGap: false,
      nextCursorTurn: null,
      items: [
        {
          stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 2 },
          turnIndex: 0,
          itemKey: "hist-default-null",
          kind: "assistant_message",
          mergeMode: "replace",
          isComplete: true,
          text: "plain",
        },
        {
          stamp: { generation: GEN1, eventSeq: 4, anchorSeq: 4 },
          turnIndex: 0,
          itemKey: "hist-compacted-diff",
          kind: "file_diff",
          mergeMode: "replace",
          isComplete: true,
          text: "changed src/app.ts",
          compactedAtMs: 1700000000000,
          createdAtMs: 1765260120000,
          payloadRawBytes: 8192,
          fileDiff: sampleFileDiff,
          turnUsage: sampleTurnUsage,
          planChecklist: samplePlanChecklist,
          elicitationCard: sampleElicitationCard,
        },
      ],
    });

    const defaulted = state.mainItems.find((i) => i.itemKey === "hist-default-null");
    expect(defaulted?.fileDiff).toBeNull();
    expect(defaulted?.turnUsage).toBeNull();
    expect(defaulted?.compactedAtMs).toBeNull();
    expect(defaulted?.createdAtMs).toBeNull();
    expect(defaulted?.payloadRawBytes).toBeNull();
    expect(defaulted?.planChecklist).toBeNull();
    expect(defaulted?.elicitationCard).toBeNull();

    const histRich = state.mainItems.find((i) => i.itemKey === "hist-compacted-diff");
    expect(histRich?.fileDiff).toEqual(sampleFileDiff);
    expect(histRich?.turnUsage).toEqual(sampleTurnUsage);
    expect(histRich?.compactedAtMs).toBe(1700000000000);
    expect(histRich?.createdAtMs).toBe(1765260120000);
    expect(histRich?.payloadRawBytes).toBe(8192);
    expect(histRich?.planChecklist).toEqual(samplePlanChecklist);
    expect(histRich?.elicitationCard).toEqual(sampleElicitationCard);

    // 2. 对已有条目发送显式 null 的后续增量，不得清零已有非空载荷，且保留 compactedAtMs 与 payloadRawBytes
    state = applyStreamDelta(state, {
      streamId: "sess-struct",
      stamp: { generation: GEN1, eventSeq: 11, anchorSeq: 4 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "hist-compacted-diff",
        kind: "file_diff",
        turnIndex: 0,
        isComplete: true,
        textDelta: "changed src/app.ts (patched)",
        subagentSessionId: null,
        fileDiff: null,
        turnUsage: null,
        planChecklist: null,
        elicitationCard: null,
        createdAtMs: 1765260999000,
      },
    });

    const afterNullDelta = state.mainItems.find((i) => i.itemKey === "hist-compacted-diff");
    expect(afterNullDelta?.text).toBe("changed src/app.ts (patched)");
    expect(afterNullDelta?.fileDiff).toEqual(sampleFileDiff);
    expect(afterNullDelta?.turnUsage).toEqual(sampleTurnUsage);
    expect(afterNullDelta?.compactedAtMs).toBe(1700000000000);
    expect(afterNullDelta?.createdAtMs).toBe(1765260120000);
    expect(afterNullDelta?.payloadRawBytes).toBe(8192);
    expect(afterNullDelta?.planChecklist).toEqual(samplePlanChecklist);
    expect(afterNullDelta?.elicitationCard).toEqual(sampleElicitationCard);

    // 3. 新建条目通过 append 与 replace 实时增量写入，并验证后继显式 null 不清除
    state = applyStreamDelta(state, {
      streamId: "sess-struct",
      stamp: { generation: GEN1, eventSeq: 12, anchorSeq: 6 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "live-plan",
        kind: "plan_checklist",
        turnIndex: 1,
        isComplete: false,
        textDelta: "plan",
        subagentSessionId: null,
        planChecklist: samplePlanChecklist,
        createdAtMs: 1765260200000,
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-struct",
      stamp: { generation: GEN1, eventSeq: 13, anchorSeq: 6 },
      mergeMode: "append",
      coalesced: false,
      delta: {
        itemKey: "live-plan",
        kind: "plan_checklist",
        turnIndex: 1,
        isComplete: true,
        textDelta: " done",
        subagentSessionId: null,
        planChecklist: null,
        createdAtMs: 1765260888000,
      },
    });
    const livePlan = state.mainItems.find((i) => i.itemKey === "live-plan");
    expect(livePlan?.compactedAtMs).toBeNull();
    expect(livePlan?.createdAtMs).toBe(1765260200000);
    expect(livePlan?.payloadRawBytes).toBeNull();
    expect(livePlan?.planChecklist).toEqual(samplePlanChecklist);

    state = applyStreamDelta(state, {
      streamId: "sess-struct",
      stamp: { generation: GEN1, eventSeq: 14, anchorSeq: 7 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "live-usage",
        kind: "turn_usage",
        turnIndex: 1,
        isComplete: true,
        textDelta: "",
        subagentSessionId: null,
        turnUsage: sampleTurnUsage,
        fileDiff: sampleFileDiff,
        elicitationCard: sampleElicitationCard,
      },
    });
    const liveUsage = state.mainItems.find((i) => i.itemKey === "live-usage");
    expect(liveUsage?.turnUsage).toEqual(sampleTurnUsage);
    expect(liveUsage?.fileDiff).toEqual(sampleFileDiff);
    expect(liveUsage?.elicitationCard).toEqual(sampleElicitationCard);
  });

  it("collectSessionTreePendingGates 支持根/子/孙三层去重排序、祖先冒泡、终态退场与环引用有界防御", () => {
    let state = createEmptySessionTimeline("node-a", "sess-tree", GEN1);

    // 通过 subagentIndex 注册一级子会话 sub-1，通过 delegation 卡片注册二级孙会话 sub-1-1
    state = applySubagentsList(state, {
      sessionId: "sess-tree",
      generation: GEN1,
      subagents: [
        {
          delegationId: "del-sub-1",
          subagentSessionId: "sub-1",
          parentSessionId: "sess-tree",
          parentAnchorSeq: 2,
          parentTurnIndex: 0,
          title: "一级子会话",
          status: "running",
          hasHistory: true,
        },
      ],
    });

    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 5, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "sub1-del-grand",
        kind: "subagent_delegation",
        turnIndex: 0,
        isComplete: false,
        textDelta: "delegate grandchild",
        subagentSessionId: "sub-1",
        delegation: {
          delegationId: "del-sub-1-1",
          subagentSessionId: "sub-1-1",
          parentSessionId: "sub-1",
          parentToolCallId: "tc-del",
          title: "二级孙会话",
          status: "running",
        },
      },
    });

    // 根会话待决审批（anchorSeq=8）与待决提问（anchorSeq=9）
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 10, anchorSeq: 8 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "root-appr-1",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "审批根命令",
        subagentSessionId: null,
        approvalCard: {
          approvalId: "appr-root",
          toolCallId: "tc-root",
          toolName: "bash",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: null,
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 11, anchorSeq: 9 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "root-elicit-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "根提问",
        subagentSessionId: null,
        elicitationCard: {
          ...sampleElicitationCard,
          elicitationId: "elicit-root",
          status: "pending",
          subagentSessionId: null,
        },
      },
    });

    // 同序号更深层去重测试：appr-dup 同时出现在主时间线（depth=0, seq=12）与 sub-1（depth=1, seq=12），应取更深层 sub-1
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 12, anchorSeq: 20 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "dup-appr-shallow",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "浅层投影",
        subagentSessionId: null,
        approvalCard: {
          approvalId: "appr-dup",
          toolCallId: "tc-dup",
          toolName: "read_file",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: null,
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 12, anchorSeq: 3 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "dup-appr-deep",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "子会话投影",
        subagentSessionId: "sub-1",
        approvalCard: {
          approvalId: "appr-dup",
          toolCallId: "tc-dup",
          toolName: "read_file",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: "sub-1",
        },
      },
    });

    // 一级子会话额外同 anchorSeq 的两个待决审批测试字典序排序（a-item < b-item）
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 13, anchorSeq: 5 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "sub1-appr-b",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "sub1 b",
        subagentSessionId: "sub-1",
        approvalCard: {
          approvalId: "appr-sub1-b",
          toolCallId: "tc-sub1-b",
          toolName: "write_file",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: "sub-1",
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 14, anchorSeq: 5 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "sub1-appr-a",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "sub1 a",
        subagentSessionId: "sub-1",
        approvalCard: {
          approvalId: "appr-sub1-a",
          toolCallId: "tc-sub1-a",
          toolName: "write_file",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: "sub-1",
        },
      },
    });

    // 二级孙会话（sub-1-1）待决审批与待决提问
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 15, anchorSeq: 2 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "grand-appr-1",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "孙审批",
        subagentSessionId: "sub-1-1",
        approvalCard: {
          approvalId: "appr-grand",
          toolCallId: "tc-grand",
          toolName: "shell",
          status: "pending",
          selectedOptionId: null,
          options: [],
          subagentSessionId: "sub-1-1",
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 16, anchorSeq: 3 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "grand-elicit-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: "孙提问",
        subagentSessionId: "sub-1-1",
        elicitationCard: {
          ...sampleElicitationCard,
          elicitationId: "elicit-grand",
          status: "pending",
          subagentSessionId: "sub-1-1",
        },
      },
    });

    const gates1 = collectSessionTreePendingGates(state);
    // 排序：depth 升序 -> anchorSeq 升序 -> itemKey 字典序
    expect(gates1.pendingApprovals.map((e) => [e.depth, e.itemKey])).toEqual([
      [0, "root-appr-1"],
      [1, "dup-appr-deep"],
      [1, "sub1-appr-a"],
      [1, "sub1-appr-b"],
      [2, "grand-appr-1"],
    ]);
    expect(gates1.pendingElicitations.map((e) => [e.depth, e.itemKey])).toEqual([
      [0, "root-elicit-1"],
      [2, "grand-elicit-1"],
    ]);
    // sub-1 计数 = sub-1 自身(3) + 孙子 sub-1-1(1) = 4
    expect(gates1.pendingApprovalCountBySubagent).toEqual({
      "sub-1": 4,
      "sub-1-1": 1,
    });
    // sub-1 提问计数 = 孙子 sub-1-1(1) 向上冒泡 = 1
    expect(gates1.pendingElicitationCountBySubagent).toEqual({
      "sub-1": 1,
      "sub-1-1": 1,
    });

    // 终态覆盖退场：较低序号的旧 pending 不覆盖高序号，较高序号的 approved / submitted / cancelled 立即退场
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 20, anchorSeq: 2 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "grand-appr-1",
        kind: "approval_card",
        turnIndex: 0,
        isComplete: true,
        textDelta: "已批准",
        subagentSessionId: "sub-1-1",
        approvalCard: {
          approvalId: "appr-grand",
          toolCallId: "tc-grand",
          toolName: "shell",
          status: "approved",
          selectedOptionId: "allow_once",
          options: [],
          subagentSessionId: "sub-1-1",
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 21, anchorSeq: 3 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "grand-elicit-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: true,
        textDelta: "已提交",
        subagentSessionId: "sub-1-1",
        elicitationCard: {
          ...sampleElicitationCard,
          elicitationId: "elicit-grand",
          status: "submitted",
          subagentSessionId: "sub-1-1",
          submittedAnswer: {
            answers: [{ questionId: "q1", selectedOptionIds: ["opt-full"] }],
            customNote: null,
          },
        },
      },
    });
    state = applyStreamDelta(state, {
      streamId: "sess-tree",
      stamp: { generation: GEN1, eventSeq: 22, anchorSeq: 9 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "root-elicit-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: true,
        textDelta: "已跳过",
        subagentSessionId: null,
        elicitationCard: {
          ...sampleElicitationCard,
          elicitationId: "elicit-root",
          status: "cancelled",
          subagentSessionId: null,
        },
      },
    });

    const gates2 = collectSessionTreePendingGates(state);
    expect(gates2.pendingApprovals.some((e) => e.approvalId === "appr-grand")).toBe(false);
    expect(gates2.pendingElicitations).toEqual([]);
    expect(gates2.pendingApprovalCountBySubagent).toEqual({ "sub-1": 3 });
    expect(gates2.pendingElicitationCountBySubagent).toEqual({});

    // 异常环状父子索引防御：自环与 sub-a -> sub-b -> sub-a 相互环引用，有界终止且不抛错
    const cyclicState = applySubagentsList(
      createEmptySessionTimeline("node-a", "sess-cyclic", GEN1),
      {
        sessionId: "sess-cyclic",
        generation: GEN1,
        subagents: [
          {
            delegationId: "d-self",
            subagentSessionId: "sub-self",
            parentSessionId: "sub-self",
            parentAnchorSeq: 1,
            parentTurnIndex: 0,
            title: "self-loop",
            status: "running",
            hasHistory: false,
          },
          {
            delegationId: "d-a",
            subagentSessionId: "sub-a",
            parentSessionId: "sub-b",
            parentAnchorSeq: 2,
            parentTurnIndex: 0,
            title: "a",
            status: "running",
            hasHistory: false,
          },
          {
            delegationId: "d-b",
            subagentSessionId: "sub-b",
            parentSessionId: "sub-a",
            parentAnchorSeq: 3,
            parentTurnIndex: 0,
            title: "b",
            status: "running",
            hasHistory: false,
          },
        ],
      },
    );
    const cyclicWithCards = applyStreamDelta(
      applyStreamDelta(cyclicState, {
        streamId: "sess-cyclic",
        stamp: { generation: GEN1, eventSeq: 1, anchorSeq: 1 },
        mergeMode: "replace",
        coalesced: false,
        delta: {
          itemKey: "cyc-self-appr",
          kind: "approval_card",
          turnIndex: 0,
          isComplete: false,
          textDelta: "self",
          subagentSessionId: "sub-self",
          approvalCard: {
            approvalId: "appr-self",
            toolCallId: "tc-self",
            toolName: "bash",
            status: "pending",
            selectedOptionId: null,
            options: [],
            subagentSessionId: "sub-self",
          },
        },
      }),
      {
        streamId: "sess-cyclic",
        stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 2 },
        mergeMode: "replace",
        coalesced: false,
        delta: {
          itemKey: "cyc-a-appr",
          kind: "approval_card",
          turnIndex: 0,
          isComplete: false,
          textDelta: "a",
          subagentSessionId: "sub-a",
          approvalCard: {
            approvalId: "appr-a",
            toolCallId: "tc-a",
            toolName: "bash",
            status: "pending",
            selectedOptionId: null,
            options: [],
            subagentSessionId: "sub-a",
          },
        },
      },
    );

    const cyclicGates = collectSessionTreePendingGates(cyclicWithCards);
    expect(cyclicGates.pendingApprovals).toHaveLength(2);
    expect(cyclicGates.pendingApprovalCountBySubagent["sub-self"]).toBe(1);
    expect(cyclicGates.pendingApprovalCountBySubagent["sub-a"]).toBe(1);
    expect(cyclicGates.pendingApprovalCountBySubagent["sub-b"]).toBe(1);
  });

  it("Issue #420 (D10b): diagnosticNotice 历史与流式归并完整透传且 url 模式待决门禁可采集退场", () => {
    let state = createEmptySessionTimeline("node-a", "sess-d10b", GEN1);
    state = applyHistoryPage(state, {
      sessionId: "sess-d10b",
      generation: GEN1,
      subagentSessionId: null,
      persistedWatermarkSeq: 2,
      hasWriteGap: false,
      nextCursorTurn: null,
      items: [
        {
          stamp: { generation: GEN1, eventSeq: 2, anchorSeq: 1 },
          turnIndex: 0,
          itemKey: "t0:diag:1",
          kind: "diagnostic_notice",
          mergeMode: "replace",
          isComplete: true,
          text: "",
          diagnosticNotice: {
            noticeId: "diag-1",
            kind: "unsupported_reverse_request",
            method: "experimental/futurePrompt",
            summary: "已回送 -32601",
            subagentSessionId: null,
          },
        },
      ],
    });
    expect(state.mainItems[0]?.diagnosticNotice?.method).toBe("experimental/futurePrompt");

    // 显式 diagnosticNotice: null 的增量不清零既有诊断信息
    state = applyStreamDelta(state, {
      streamId: "sess-d10b",
      stamp: { generation: GEN1, eventSeq: 3, anchorSeq: 1 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "t0:diag:1",
        kind: "diagnostic_notice",
        turnIndex: 0,
        isComplete: true,
        textDelta: null,
        diagnosticNotice: null,
      },
    });
    expect(state.mainItems[0]?.diagnosticNotice?.noticeId).toBe("diag-1");

    // url 模式待决卡片被 collectSessionTreePendingGates 统计，提交后退场
    state = applyStreamDelta(state, {
      streamId: "sess-d10b",
      stamp: { generation: GEN1, eventSeq: 4, anchorSeq: 2 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "elicitation:el-url-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: false,
        textDelta: null,
        elicitationCard: {
          elicitationId: "el-url-1",
          mode: "url",
          status: "pending",
          questions: [],
          allowCustomInput: false,
          subagentSessionId: null,
          submittedAnswer: null,
          urlAuth: {
            scheme: "https",
            displayOrigin: "https://oauth.example.com",
            displayHost: "oauth.example.com",
            displayPath: "/authorize",
            hasQueryParams: true,
            message: "请完成授权",
            browserOpened: false,
          },
        },
      },
    });
    const pendingGates = collectSessionTreePendingGates(state);
    expect(pendingGates.pendingElicitations).toHaveLength(1);
    expect(pendingGates.pendingElicitations[0]?.elicitationCard.mode).toBe("url");

    state = applyStreamDelta(state, {
      streamId: "sess-d10b",
      stamp: { generation: GEN1, eventSeq: 5, anchorSeq: 2 },
      mergeMode: "replace",
      coalesced: false,
      delta: {
        itemKey: "elicitation:el-url-1",
        kind: "elicitation_card",
        turnIndex: 0,
        isComplete: true,
        textDelta: null,
        elicitationCard: {
          elicitationId: "el-url-1",
          mode: "url",
          status: "submitted",
          questions: [],
          allowCustomInput: false,
          subagentSessionId: null,
          submittedAnswer: null,
          urlAuth: {
            scheme: "https",
            displayOrigin: "https://oauth.example.com",
            displayHost: "oauth.example.com",
            displayPath: "/authorize",
            hasQueryParams: true,
            message: "请完成授权",
            browserOpened: true,
          },
        },
      },
    });
    expect(collectSessionTreePendingGates(state).pendingElicitations).toHaveLength(0);
  });
});

it("TSREF-003/004 主子各一万项中断后按位置继续，应用前不推进", async () => {
  const perScope = 10_000;
  const requests = new Set<string>();
  const transport = {
    async sendCommand(_id: string, action: string, params: SessionHistoryPageParams) {
      if (action === "session_subagents_list") return { generation: GEN1, sessionId: "sess-1" };
      const child = params.subagentSessionId ?? null;
      const index = Number(params.continuation?.split("-").at(-1) ?? "0");
      const key = String(child) + "-" + index;
      expect(requests.has(key)).toBe(false);
      requests.add(key);
      const start = child ? perScope + index * 1000 : (9 - index) * 1000;
      return {
        sessionId: "sess-1", generation: GEN1, subagentSessionId: child, recoveryId: "group",
        requiredScopes: [null, "child"].map(subagentSessionId =>
          ({ subagentSessionId, requiredFromTurn: 1, requiredThroughTurn: 1 })),
        firstTurn: 1, lastTurn: 1, firstTurnComplete: child ? index === 0 : index === 9,
        lastTurnComplete: child ? index === 9 : index === 0,
        nextContinuation: index < 9 ? String(child) + "-" + (index + 1) : null,
        hasWriteGap: false, persistedWatermarkSeq: 20_000, boundarySeq: 20_000,
        items: Array.from({ length: 1000 }, (_, i) => {
          const seq = start + i + 1;
          return makeHistItem(seq, seq, "reused-key", "item", { subagentSessionId: child });
        }),
      } satisfies SessionHistoryPageResult;
    },
  } as unknown as SessionTransportPort;
  let result = await recoverLaggedStream({
    transport, sessionId: "sess-1", localAppliedSeq: 0, expandedSubagentIds: ["child"],
    createRequestId: () => String(requests.size), maxPages: 3,
    notice: { generation: GEN1, watermarkEventSeq: 20_000 },
  });
  let pauses = 0;
  while (result.outcome === "paused") {
    expect(requests.size).toBe(++pauses * 3);
    result = await result.resume();
  }
  expect(pauses).toBe(6);
  if (result.outcome !== "recovered") throw new Error(result.outcome);
  expect(result.pagesChronological).toHaveLength(10);
  expect(result.subagentPages).toHaveLength(10);
  let state = createEmptySessionTimeline("node-a", "sess-1", GEN1);
  for (const page of [...result.pagesChronological, ...result.subagentPages]) {
    state = applyHistoryPage(state, page, { updateCursorTurn: false });
    expect(state.lastEventSeq).toBe(0);
  }
  const anchors = [...state.mainItems, ...state.subagentTimelines.child!.items].map(it => it.anchorSeq);
  expect(anchors).toEqual(Array.from({ length: perScope * 2 }, (_, i) => i + 1));
  expect(result.resumeEventSeq).toBe(20_000);
  for (const [index,anchor] of [9001,1,10001,20000].entries()){
    const frame=makeDelta(20001+index,anchor,"reused-key","new",{mergeMode:"replace",subagentSessionId:anchor>10000?"child":null});
    state=applyStreamDelta(state,frame);
    state=applyStreamDelta(state,frame);
  }
  for (const page of [...result.pagesChronological,...result.subagentPages]) {
    state=applyHistoryPage(state,page,{updateCursorTurn:false});
  }
  expect([...state.mainItems,...state.subagentTimelines.child!.items].filter(it=>it.text==="new").map(it=>it.anchorSeq)).toEqual([1,9001,10001,20000]);
});

it.each([
  { declared: 0, start: 0, outcome: "recovered" },
  { declared: null, start: 0, outcome: "recovered" },
  { declared: 1, start: 0, outcome: "gap" },
  { declared: 0, start: 1, outcome: "gap" },
])("IVW-009 预算暂停后仍按令牌续读，复核声明的 $declared 轮和实际 $start 轮", async ({ declared, start, outcome }) => {
  const calls: SessionHistoryPageParams[] = [];
  let deliver!: (frame: ServerFrame) => void;
  const transport = new FrameSessionTransport({
    preAuthorizedWelcome: async () => welcome(),
    onFrame(handler) { deliver = handler; return () => {}; },
    async send(frame) {
      if (frame.type !== "command" || frame.command.action !== "session_history_page") return;
      calls.push(frame.command.payload);
      const first = calls.length === 1;
      const turns = first ? [2] : start === 0 ? [0] : [0, 1];
      const data: SessionHistoryPageResult = {
        sessionId: "sess-1", generation: GEN1, recoveryId: "fixed", boundarySeq: 8,
        requiredScopes: [{ requiredFromTurn: 0, requiredThroughTurn: 2 }],
        firstTurn: turns[0]!, lastTurn: turns.at(-1)!, firstTurnComplete: true, lastTurnComplete: true,
        nextContinuation: first ? "opaque" : null, nextCursorTurn: first ? declared : null,
        hasWriteGap: false, persistedWatermarkSeq: 10,
        items: turns.map(turnIndex => makeHistItem(6 + turnIndex, 6 + turnIndex, "same", "item", { turnIndex })),
      };
      queueMicrotask(() => deliver({ type: "command_result", requestId: frame.requestId,
        outcome: { status: "ok", response: { action: "session_history_page", data } } }));
    },
  });
  await transport.handshake(hello());
  const paused = await recoverLaggedStream({
    transport, sessionId: "sess-1", localAppliedSeq: 5, maxPages: 1,
    createRequestId: () => String(calls.length), notice: { generation: GEN1, watermarkEventSeq: 8 },
  });
  if (paused.outcome !== "paused") throw new Error(paused.outcome);
  expect(calls).toHaveLength(1);
  expect((await paused.resume()).outcome).toBe(outcome);
  expect(calls).toHaveLength(2);
  expect(calls[1]).toMatchObject({ recoveryId: "fixed", continuation: "opaque" });
  expect(calls[1]).not.toHaveProperty("cursorTurn");
});

it("DQA-01 旧代重启错误通过无代际查询重新发现宿主当前代", async () => {
  const sent: ClientFrame[] = [];
  const listeners = new Set<(f: ServerFrame) => void>();
  const emit = (f: ServerFrame) => listeners.forEach(l => l(f));
  const transport = new FrameSessionTransport({
    preAuthorizedWelcome: async () => welcome(),
    onFrame(h) { listeners.add(h); return () => listeners.delete(h); },
    async send(frame) {
      sent.push(frame);
      if (frame.type !== "command" || frame.command.action !== "session_history_page") return;
      const p = frame.command.payload;
      queueMicrotask(() => emit({type: "command_result", requestId: frame.requestId,
        outcome: p.generation === GEN1
          ? { status:"err", category:"internal_unavailable", message:"history_restart_required" }
          : { status:"ok", response:{action:"session_history_page",data:{
              sessionId:"sess-1",generation: GEN2, boundarySeq:2,firstTurnComplete:true,lastTurnComplete:true,
              items:[],nextCursorTurn:null,persistedWatermarkSeq:2,hasWriteGap:false,
          }}},
      }));
    },
  });
  await transport.handshake(hello());
  const outcomes: string[] = [];
  const stream = createStreamWithRecovery({
    transport, sessionId:"sess-1", initialCursor:{generation:GEN1,lastEventSeq:8},
    createRequestId: () => String(sent.length), onDelta:()=>{},
    onReset: g => { outcomes.push(g); }, onRecovered:()=>{outcomes.push("stale");},
    onError: e => { outcomes.push(e.message); },
  });
  emit({type:"stream_lagged",subscriptionId:sent.find(f=>f.type==="subscribe")!.subscriptionId,
    notice:{generation:GEN1,watermarkEventSeq:12}});
  await new Promise(r=>setTimeout(r,0));
  expect(outcomes).toEqual([GEN2]);
  expect(stream.getAppliedSeq()).toBe(0);
  expect(sent.filter(f=>f.type==="subscribe").at(-1)?.target).toMatchObject({resumeCursor:{generation:GEN2,lastEventSeq:0}});
  stream.stop();
});
it("DQA-03 缺固定边界或未证实完整的页面不能推进", () => {
  for (const fields of [{boundarySeq:20,firstTurnComplete:true},{boundarySeq:20,firstTurnComplete:true,lastTurnComplete:false},{boundarySeq:20},{firstTurnComplete:true},{}]) {
    expect(applyHistoryPage(createEmptySessionTimeline("node-a","sess-1",GEN1),{
      sessionId:"sess-1", generation:GEN1, items:[], nextCursorTurn:null,
      persistedWatermarkSeq:20,hasWriteGap:false,...fields,
    }).lastEventSeq).toBe(0);
  }
});
it("DQA-03 首屏拆分轮只有完整接缝链允许一次推进", () => {
  const base = createEmptySessionTimeline("node-a", "sess-1", GEN1);
  const pages = [3, 2, 1].map(seq => ({
    sessionId: "sess-1", generation: GEN1, items: [makeHistItem(seq, seq, "m", String(seq))],
    firstTurn: 1, lastTurn: 1, firstTurnComplete: seq === 1, lastTurnComplete: seq === 3,
    nextContinuation: seq > 1 ? "pos-" + seq : null, nextCursorTurn: null,
    persistedWatermarkSeq: 21, boundarySeq: 20, hasWriteGap: false,
  }));
  expect(applyInitialHistory(base, pages.slice(0, 2))).toBeNull();
  expect(applyInitialHistory(base, pages.slice(1))).toBeNull();
  expect(applyInitialHistory(base, [{ ...pages[0]!, lastTurnComplete: null }, ...pages.slice(1)])).toBeNull();
  expect(applyInitialHistory(base, [pages[0]!, { ...pages[1]!, lastTurnComplete: true }, pages[2]!])).toBeNull();
  expect(applyInitialHistory(base, pages)?.lastEventSeq).toBe(20);
  expect(applyInitialHistory(base, pages)?.mainItems.map(item => item.text)).toEqual(["1", "2", "3"]);
  expect(base.lastEventSeq).toBe(0);
});
it("DQA-02 主子预览追加保留续读入口并淘汰旧修订", () => {
  for (const subagentSessionId of [null,"child"]) {
    let state=applyHistoryPage(createEmptySessionTimeline("node-a","sess-1",GEN1),{
      sessionId:"sess-1",generation:GEN1,subagentSessionId,nextCursorTurn:null,persistedWatermarkSeq:1,hasWriteGap:false,
      items:[{...makeHistItem(1,1,"m","preview",{subagentSessionId}),details:[
        {field:"message",revision:"1-1-0",status:"available",rawBytes:65536},
      ]}],
    });
    const current=()=>subagentSessionId ? state.subagentTimelines.child!.items[0]! : state.mainItems[0]!;
    state=applyStreamDelta(state,makeDelta(2,1,"m","tail",{subagentSessionId}));
    expect(current().text).toBe("preview");
    expect(current().details?.[0]).toMatchObject({revision:"1-2-0",status:"available"});
    state=applyStreamDelta(state,makeDelta(3,1,"m","full",{subagentSessionId,mergeMode:"replace"}));
    expect(current().text).toBe("full");
    expect(current().details?.length ?? 0).toBe(0);
  }
});

it("TSREF-008 同代主首屏推进时旧子页需要补读，不能复用旧续页位置", () => {
  const base = createEmptySessionTimeline("node-a", "sess-1", GEN1);
  const first = { sessionId: "sess-1", generation: GEN1, items: [], nextCursorTurn: null,
    boundarySeq: 20, persistedWatermarkSeq: 20, hasWriteGap: false, firstTurnComplete: true, lastTurnComplete: true };
  const before = applyHistoryPage(base, {
    ...first, subagentSessionId: "child", nextCursorTurn: 10, nextContinuation: "old",
    items: [makeHistItem(1, 1, "m", "preview", {subagentSessionId: "child"})],
  });
  expect(before.subagentTimelines.child?.hasLoadedHistory).toBe(true);
  const after = applyInitialHistory(before, [first])!;
  expect(after.subagentTimelines.child).toMatchObject({
    hasLoadedHistory: false, nextCursorTurn: null, nextContinuation: null, items: [{text:"preview"}],
  });
  expect(before.subagentTimelines.child?.hasLoadedHistory).toBe(true);
});

it("TSREF-004 keeps separate anchors when executions reuse an item key", () => {
  let state = applyHistoryPage(createEmptySessionTimeline("node-a", "sess-1", GEN1), {
    sessionId: "sess-1",
    generation: GEN1,
    subagentSessionId: null,
    items: [makeHistItem(1, 1, "shared", "history"), makeHistItem(2, 2, "shared", "history")],
    nextCursorTurn: null,
    persistedWatermarkSeq: 2,
    hasWriteGap: false,
  });
  for (const [seq, anchor] of [[3, 1], [4, 2], [5, 2]] as const) {
    state = applyStreamDelta(state, makeDelta(seq, anchor, "shared", "x"));
  }
  expect(state.mainItems.map(i => [i.anchorSeq, i.text, i.lastItemEventSeq])).toEqual([
    [1, "historyx", 3],
    [2, "historyxx", 5],
  ]);
});

function indexPage(scope: string | null, items: TimelineHistoryItem[]): SessionHistoryPageResult {
  return {
    sessionId: "sess-1", generation: GEN1, subagentSessionId: scope, items,
    firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null,
    persistedWatermarkSeq: 2, boundarySeq: 2, hasWriteGap: false,
  };
}

function loadPage(index: TimelineIndex, page: SessionHistoryPageResult, moveCursor = true) {
  const ticket = index.begin({ kind: "history", scope: page.subagentSessionId ?? null });
  expect(index.complete(ticket, page, moveCursor)).toBe(true);
}

it("IMB-QA-02 共享索引按执行锚点更新同名条目，旧页不覆盖后续增量", () => {
  const index = new TimelineIndex("node-a", "sess-1", GEN1);
  const page = indexPage(null, [
    makeHistItem(1, 1, "shared", "history"), makeHistItem(2, 2, "shared", "history"),
  ]);
  loadPage(index, page);
  for (const [seq, anchor] of [[3, 1], [4, 2], [5, 2]] as const) {
    index.apply(makeDelta(seq, anchor, "shared", "x"));
  }
  loadPage(index, page);
  expect(index.range(null, 0, 2).items.map(i => [i.anchorSeq, i.text, i.lastItemEventSeq])).toEqual([
    [1, "historyx", 3], [2, "historyxx", 5],
  ]);
});

it("IMB-QA-03 主子同轮续读位置独立，刷新不覆盖，零号游标有效", () => {
  const index = new TimelineIndex("node-a", "sess-1", GEN1);
  const main = indexPage(null, [makeHistItem(1, 1, "shared", "first")]);
  const child = indexPage("child", [makeHistItem(2, 2, "shared", "child", { subagentSessionId: "child" })]);
  loadPage(index, { ...main, nextContinuation: "main", firstTurnComplete: false });
  loadPage(index, { ...child, nextContinuation: "sub", lastTurnComplete: false });
  loadPage(index, main, false);
  expect(index.snapshot().mainNextContinuation).toBe("main");
  expect(index.snapshot().subagentTimelines.child?.nextContinuation).toBe("sub");
  loadPage(index, { ...main, nextCursorTurn: 0 });
  expect(index.snapshot().mainNextContinuation).toBeNull();
  expect(index.snapshot().mainNextCursorTurn).toBe(0);
  expect(index.snapshot().subagentTimelines.child?.nextContinuation).toBe("sub");
});

it("IMB-TECH-02 主子域不拼接截断的预览，完整替换才移除引用", () => {
  const index = new TimelineIndex("node-a", "sess-1", GEN1);
  for (const subagentSessionId of [null, "child"]) {
    const page = indexPage(subagentSessionId, [{
      ...makeHistItem(1, 1, "m", "preview", { subagentSessionId }),
      details: [{ field: "message", revision: "1-1-0", status: "available", rawBytes: 65536 }],
    }]);
    loadPage(index, { ...page, boundarySeq: 1, persistedWatermarkSeq: 1 });
    const item = () => index.read(subagentSessionId, "m", 1).item!;
    index.apply(makeDelta(2, 1, "m", "tail", { subagentSessionId }));
    expect(item().text).toBe("preview");
    expect(item().details?.[0]).toMatchObject({ revision: "1-2-0", rawBytes: null });
    index.apply(makeDelta(3, 1, "m", "full", { subagentSessionId, mergeMode: "replace" }));
    expect(item().text).toBe("full");
    expect(item().details?.length ?? 0).toBe(0);
  }
});

it("IMB-QA-04 换代清除子域，迟到的主子分页均不能恢复旧代", () => {
  const index = new TimelineIndex("node-a", "sess-1", GEN1);
  const child = {
    ...indexPage("child", [makeHistItem(2, 2, "c", "old", { subagentSessionId: "child" })]),
    nextContinuation: "sub", lastTurnComplete: false,
  };
  loadPage(index, child);
  expect(index.snapshot().subagentTimelines.child?.hasLoadedHistory).toBe(true);
  const mainRequest = index.begin({ kind: "history", scope: null });
  const childRequest = index.begin({ kind: "history", scope: "child" });
  index.reset(GEN2);
  expect(index.snapshot().subagentTimelines.child).toBeUndefined();
  expect(index.complete(mainRequest, indexPage(null, [makeHistItem(1, 1, "m", "old")]))).toBe(false);
  expect(index.complete(childRequest, child)).toBe(false);
  expect(index.complete(index.begin({ kind: "history", scope: "child" }), child)).toBe(false);
  expect(index.generation).toBe(GEN2);
  expect(index.snapshot().mainItems).toEqual([]);
  expect(index.snapshot().subagentTimelines.child).toBeUndefined();
});
