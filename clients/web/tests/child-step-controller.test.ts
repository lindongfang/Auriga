import { describe, expect, it, vi } from "vitest";
import { encodeBase64url } from "../src/protocol/jws";
import type { SessionViewOpened, HistoryRequest, HistoryPage } from "../src/management/session-protocol";
import { ChildStepController } from "../src/workbench/child-step-controller";
import { SessionViewDisplay } from "../src/management/session-view-display";
import { extractChildStepDescriptor, hasUnverifiedChildHint, type ChildStepDescriptor } from "../src/views/subagent-step";
import { ViewContentStore } from "../src/views/content-store";
import type { ViewDataFrame } from "../src/views/binary";
import { FakeDocument, FakeElement } from "./support/fake-dom";
import { item as fixtureItem, ref as fixtureRef, record as fixtureRecord, STREAM, SEGMENT } from "./support/timeline-fixtures";

const ID1 = encodeBase64url(new Uint8Array(16).fill(1));
const ID2 = encodeBase64url(new Uint8Array(16).fill(2));
const ID3 = encodeBase64url(new Uint8Array(16).fill(3));

function makePage(overrides: Partial<HistoryPage> = {}): HistoryPage {
  return {
    generationId: "g-child",
    totalTurns: "20",
    firstTurn: "1",
    lastTurn: "10",
    liveTail: false,
    prelude: false,
    continuity: "same_generation",
    relocated: false,
    order: "ascending",
    turnStatus: "provable",
    source: "live",
    olderCursor: null,
    newerCursor: "next-11",
    turns: Array.from({ length: 10 }, (_, i) => ({
      turn: String(i + 1),
      firstPosition: String(i + 1),
    })),
    ...overrides,
  };
}

function makeOpened(streamId: string, page = makePage()): SessionViewOpened {
  return {
    v: 1,
    type: "view.opened",
    requestId: streamId,
    streamId,
    viewEpoch: streamId,
    snapshotRevision: "1",
    capabilities: { opaqueChunks: 1 },
    status: {
      mode: "replay_complete",
      freshness: "current_observation",
      projection: "available",
      join: "proven_native_ids",
      historyIncomplete: false,
      cacheRecoverable: true,
    },
    page,
  };
}

function findButtons(root: FakeElement): FakeElement[] {
  const out: FakeElement[] = [];
  if (root.tagName === "BUTTON") out.push(root);
  for (const child of root.children) {
    if (child instanceof FakeElement) out.push(...findButtons(child));
  }
  return out;
}

function findSelects(root: FakeElement): FakeElement[] {
  const out: FakeElement[] = [];
  if (root.tagName === "SELECT") out.push(root);
  for (const child of root.children) {
    if (child instanceof FakeElement) out.push(...findSelects(child));
  }
  return out;
}

describe("ChildStepController cascading tree state and routing", () => {
  it("expands Turn-1 ascending (default 10, custom 5), routes frames by streamId, propagates 3-level immediate parent, marks shared-session scope, and cleans up streams recursively", async () => {
    const doc = new FakeDocument() as unknown as Document;
    const target = { kind: "target", targetId: ID1 } as const;
    const readHistoryPage = vi.fn<(_req: HistoryRequest) => Promise<SessionViewOpened>>();
    const closeSessionView = vi.fn(async (_id: string) => undefined);
    const detachSessionStream = vi.fn((_id: string) => undefined);
    const sendSessionViewCredit = vi.fn();

    const controller = new ChildStepController({
      getDocument: () => doc,
      readHistoryPage,
      closeSessionView,
      detachSessionStream,
      sendSessionViewCredit,
      rootSessionId: "root-native",
    });

    const childSid = "root-native:subagent:worker-1";
    const grandSid = "root-native:subagent:grand-1";

    const descriptorA: ChildStepDescriptor = {
      anchorId: 1n,
      kind: "delegation",
      childSessionIds: [childSid],
      senderSessionId: "root-native",
      promptSummary: "First task",
      titleText: "spawnAgent worker-1",
      statusText: "已完成",
    };
    const descriptorB: ChildStepDescriptor = {
      anchorId: 2n,
      kind: "delegation",
      childSessionIds: [childSid],
      senderSessionId: "root-native",
      promptSummary: "Second task",
      titleText: "followup worker-1",
      statusText: "已完成",
    };

    const rootPort = controller.createRootPort(target);
    const handleA = rootPort.mountStep(doc, descriptorA);
    const handleB = rootPort.mountStep(doc, descriptorB);
    const elA = handleA.element as unknown as FakeElement;
    const elB = handleB.element as unknown as FakeElement;

    // Repeated delegations share worker-1 -> explicit shared-session scope boundary notice
    expect(elA.textContent).toContain("同一子会话");
    expect(elB.textContent).toContain("同一子会话");

    // Step A expands Turn 1..5 using custom page size "5"
    const selectsA = findSelects(elA);
    selectsA.at(-1)!.value = "5";
    const expandBtnA = findButtons(elA).find((b) => b.textContent.includes("展开子会话"))!;
    readHistoryPage.mockResolvedValueOnce(
      makeOpened(
        ID2,
        makePage({
          firstTurn: "1",
          lastTurn: "5",
          turns: Array.from({ length: 5 }, (_, i) => ({
            turn: String(i + 1),
            firstPosition: String(i + 1),
          })),
        }),
      ),
    );
    expandBtnA.click();
    await vi.waitFor(() => expect(readHistoryPage).toHaveBeenCalledTimes(1));
    expect(readHistoryPage.mock.calls[0]?.[0]).toEqual({
      target,
      child: childSid,
      parent: "root-native",
      turns: "5",
      mode: { kind: "first" },
    });

    // Routes snapshot_end frame to ID2
    const endFrame: ViewDataFrame = {
      type: "data",
      streamId: ID2,
      packetSequence: 1n,
      recordId: 1n,
      byteOffset: 0n,
      totalLength: 0n,
      kind: "snapshot_end",
      last: true,
      payload: new Uint8Array(0),
    };
    expect(controller.acceptViewFrame(endFrame)).toBe(true);
    expect(controller.acceptViewFrame({ ...endFrame, streamId: ID3 })).toBe(false);

    // Next page on Step A
    const newerBtnA = findButtons(elA).find((b) => b.textContent.includes("更新"))!;
    readHistoryPage.mockResolvedValueOnce(
      makeOpened(
        ID3,
        makePage({
          firstTurn: "6",
          lastTurn: "10",
          olderCursor: "prev-5",
          newerCursor: "next-11",
        }),
      ),
    );
    newerBtnA.click();
    await vi.waitFor(() => expect(readHistoryPage).toHaveBeenCalledTimes(2));
    expect(closeSessionView).toHaveBeenCalledWith(ID2);
    expect(readHistoryPage.mock.calls[1]?.[0]).toEqual({
      target,
      child: childSid,
      parent: "root-native",
      turns: "5",
      mode: { kind: "continue", direction: "newer", cursor: "next-11" },
    });

    // Feed real ACP V2 subagent_update frame into Step A's active stream ID3 -> renders nested Level 3 grandchild card!
    const rawSubagent = JSON.stringify({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: childSid,
        update: {
          sessionUpdate: "subagent_update",
          sessionId: grandSid,
          title: "Grandchild",
          state: { state: "running" },
        },
      },
    });
    const rawBytes = new TextEncoder().encode(rawSubagent);
    expect(
      controller.acceptViewFrame({
        type: "data",
        streamId: ID3,
        packetSequence: 1n,
        recordId: 50n,
        byteOffset: 0n,
        totalLength: BigInt(rawBytes.length),
        kind: "original_raw",
        last: true,
        payload: rawBytes,
      }),
    ).toBe(true);
    const projBytes = fixtureItem(
      9n,
      1n,
      1n,
      50n,
      {
        name: { knowledge: "known", raw: fixtureRef(50n, rawSubagent, `"${grandSid}"`) },
        title: { knowledge: "known", raw: fixtureRef(50n, rawSubagent, '"Grandchild"') },
        status: { knowledge: "deferred", raw: fixtureRef(50n, rawSubagent, '{"state":"running"}') },
      },
      "subagent",
    ).bytes();
    expect(
      controller.acceptViewFrame({
        type: "data",
        streamId: ID3,
        packetSequence: 2n,
        recordId: 51n,
        byteOffset: 0n,
        totalLength: BigInt(projBytes.length),
        kind: "item_projection",
        last: true,
        payload: projBytes,
      }),
    ).toBe(true);

    readHistoryPage.mockResolvedValueOnce(makeOpened(ID1));
    const nestedExpandBtns = findButtons(elA).filter((b) => b.textContent.includes("展开子会话"));
    expect(nestedExpandBtns.length).toBeGreaterThanOrEqual(1);
    nestedExpandBtns.at(-1)!.click();
    await vi.waitFor(() => expect(readHistoryPage).toHaveBeenCalledTimes(3));
    expect(readHistoryPage.mock.calls[2]?.[0]).toEqual({
      target,
      child: grandSid,
      parent: childSid,
      turns: "10",
      mode: { kind: "first" },
    });

    // Collapsing Step A closes both Step A's active stream and grandchild streams recursively!
    expandBtnA.click();
    expect(closeSessionView).toHaveBeenCalledWith(ID3);
    expect(closeSessionView).toHaveBeenCalledWith(ID1);
  });

  it("extracts agentsStates thread keys from wait delegation and avoids false hints on empty receiverThreadIds", () => {
    const store = new ViewContentStore(STREAM);
    const subRaw = JSON.stringify({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "root 1",
        update: {
          sessionUpdate: "subagent_update",
          sessionId: "root%201:subagent:w1",
          title: "Child",
          state: { state: "idle" },
        },
      },
    });
    const waitRaw = JSON.stringify({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "root 1",
        update: {
          sessionUpdate: "tool_call_update",
          toolCallId: "wait-1",
          title: "wait",
          status: "completed",
          rawInput: { receiverThreadIds: [], agentsStates: { w1: { status: "completed" } } },
        },
      },
    });
    const emptyWaitRaw = JSON.stringify({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId: "root 1",
        update: {
          sessionUpdate: "tool_call_update",
          toolCallId: "wait-empty",
          title: "wait",
          status: "completed",
          rawInput: { receiverThreadIds: [] },
        },
      },
    });

    store.accept(fixtureRecord("original_raw", 1n, subRaw));
    store.accept(fixtureItem(1n, 1n, 1n, 1n, {
      name: { knowledge: "known", raw: fixtureRef(1n, subRaw, '"root%201:subagent:w1"') },
      title: { knowledge: "known", raw: fixtureRef(1n, subRaw, '"Child"') },
    }, "subagent"));
    store.accept(fixtureRecord("original_raw", 2n, waitRaw));
    store.accept(fixtureItem(2n, 2n, 2n, 2n, {
      title: { knowledge: "known", raw: fixtureRef(2n, waitRaw, '"wait"') },
      rawInput: { knowledge: "deferred", raw: fixtureRef(2n, waitRaw, '{"receiverThreadIds":[],"agentsStates":{"w1":{"status":"completed"}}}') },
    }, "delegation"));
    store.accept(fixtureRecord("original_raw", 3n, emptyWaitRaw));
    store.accept(fixtureItem(3n, 3n, 3n, 3n, {
      title: { knowledge: "known", raw: fixtureRef(3n, emptyWaitRaw, '"wait"') },
      rawInput: { knowledge: "deferred", raw: fixtureRef(3n, emptyWaitRaw, '{"receiverThreadIds":[]}') },
    }, "tool"));

    const items = store.items(SEGMENT);
    const waitDescriptor = extractChildStepDescriptor(store, items[1]!, SEGMENT);
    expect(waitDescriptor?.childSessionIds).toEqual(["root%201:subagent:w1"]);
    expect(hasUnverifiedChildHint(store, items[2]!)).toBe(false);
    store.dispose();
  });

  it("preserves childStepPort across SessionViewDisplay staging rebind for post-rebind segments", () => {
    const doc = new FakeDocument() as unknown as Document;
    const mountStep = vi.fn((owner: Document, _descriptor: ChildStepDescriptor) => ({
      element: owner.createElement("div"),
      update: vi.fn(),
      dispose: vi.fn(),
    }));
    const initialOpened: SessionViewOpened = {
      ...makeOpened(ID1),
      page: undefined,
    };
    const reboundOpened: SessionViewOpened = {
      ...makeOpened(ID2),
      page: undefined,
    };
    const display = new SessionViewDisplay(doc, initialOpened, {
      credit: vi.fn(),
      detach: vi.fn(),
      childStepPort: {
        mountStep,
      },
    });
    expect(
      display.beginStagingRebind(reboundOpened, {
        credit: vi.fn(),
        detach: vi.fn(),
      }),
    ).toBe(true);
    display.acceptStagedFrame({
      type: "data",
      streamId: ID2,
      packetSequence: 1n,
      recordId: 1n,
      byteOffset: 0n,
      totalLength: 0n,
      kind: "snapshot_end",
      last: true,
      payload: new Uint8Array(),
    });

    const rawBytes = new TextEncoder().encode(
      JSON.stringify({
        jsonrpc: "2.0",
        method: "session/update",
        params: {
          sessionId: "root 1",
          update: {
            sessionUpdate: "subagent_update",
            sessionId: "root%201:subagent:w1",
            title: "Worker 1",
            state: { state: "idle" },
          },
        },
      }),
    );
    const rawStr = new TextDecoder().decode(rawBytes);
    const projBytes = fixtureItem(
      1n,
      1n,
      1n,
      1n,
      {
        name: { knowledge: "known", raw: fixtureRef(1n, rawStr, '"root%201:subagent:w1"') },
        title: { knowledge: "known", raw: fixtureRef(1n, rawStr, '"Worker 1"') },
      },
      "subagent",
    ).bytes();

    display.accept({
      type: "data",
      streamId: ID2,
      packetSequence: 2n,
      recordId: 1n,
      byteOffset: 0n,
      totalLength: BigInt(rawBytes.length),
      kind: "original_raw",
      last: true,
      payload: rawBytes,
    });
    display.accept({
      type: "data",
      streamId: ID2,
      packetSequence: 3n,
      recordId: 2n,
      byteOffset: 0n,
      totalLength: BigInt(projBytes.length),
      kind: "item_projection",
      last: true,
      payload: projBytes,
    });

    expect(mountStep).toHaveBeenCalledTimes(1);
    expect(mountStep.mock.calls[0]?.[1]?.childSessionIds).toEqual([
      "root%201:subagent:w1",
    ]);
    display.dispose();
  });
});
