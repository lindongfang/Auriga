import { describe, expect, test } from "vitest";
import {
  PROTOCOL_VERSION,
  type TimelineItemKind,
} from "@auriga/contract-client";
import { MAX_INLINE_BLOB_BYTES } from "../../apps/desktop-workbench/src/components/timeline/helpers.js";
import {
  createMockWorkbenchTransport,
  parseMockBootOptionsFromSearch,
} from "../../apps/desktop-workbench/src/workbench/mock-transport.js";

function makeHello() {
  return {
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0",
    clientKind: "local_workbench" as const,
    features: ["cursor_stream", "sessions_summary"],
  };
}

describe("Harness 全行为样式 Showcase Mock 开关与数据夹具", () => {
  test("默认非 showcase 模式下会话清单与 Blob 钩子保持原样零破坏", async () => {
    const defaultOpts = parseMockBootOptionsFromSearch("?multinode=1");
    expect(defaultOpts.showcase).toBe(false);

    const mock = createMockWorkbenchTransport("local_owner", defaultOpts);
    await mock.transport.handshake(makeHello());

    const listRes = await mock.transport.sendCommand("req-list-default", "session_list", {
      includeArchived: true,
    });
    expect(listRes.sessions.map((s) => s.sessionId)).toEqual([
      "sess-alpha",
      "sess-beta",
      "sess-archived",
    ]);

    const bridgeControl = mock.host.createBridgeTestControl();
    expect(bridgeControl.onLoadBlobRange).toBeUndefined();
    expect(mock.host.readMockBlobRange).toBeUndefined();
  });

  test("开启 showcase=1 后注入展示会话并覆盖全部 11 类 TimelineItemKind 与边界态", async () => {
    const showcaseOpts = parseMockBootOptionsFromSearch("?multinode=1&showcase=1");
    expect(showcaseOpts.showcase).toBe(true);

    const mock = createMockWorkbenchTransport("local_owner", showcaseOpts);
    await mock.transport.handshake(makeHello());

    const listRes = await mock.transport.sendCommand("req-list-showcase", "session_list", {
      includeArchived: true,
    });
    const ids = listRes.sessions.map((s) => s.sessionId);
    expect(ids).toContain("sess-showcase-harness");
    expect(ids).toContain("sess-showcase-agy");
    expect(ids).toContain("sess-showcase-empty");

    const latestPage = await mock.transport.sendCommand(
      "req-showcase-p1",
      "session_history_page",
      {
        sessionId: "sess-showcase-harness",
        generation: null,
        subagentSessionId: null,
        direction: "backward_from_latest",
        cursorTurn: null,
        turnsPerPage: 20,
      },
    );
    expect(latestPage.nextCursorTurn).toBe(0);

    const olderPage = await mock.transport.sendCommand(
      "req-showcase-p0",
      "session_history_page",
      {
        sessionId: "sess-showcase-harness",
        generation: latestPage.generation,
        subagentSessionId: null,
        direction: "backward_from_latest",
        cursorTurn: latestPage.nextCursorTurn,
        turnsPerPage: 20,
      },
    );
    expect(olderPage.nextCursorTurn).toBeNull();

    const allItems = [...olderPage.items, ...latestPage.items];
    const observedKinds = new Set<TimelineItemKind>(allItems.map((it) => it.kind));
    const expectedKinds: readonly TimelineItemKind[] = [
      "user_prompt",
      "assistant_message",
      "reasoning_block",
      "tool_call",
      "subagent_delegation",
      "approval_card",
      "file_diff",
      "turn_usage",
      "plan_checklist",
      "elicitation_card",
      "unknown",
    ];
    for (const kind of expectedKinds) {
      expect(observedKinds.has(kind)).toBe(true);
    }

    // 关键边界态覆盖校验
    expect(allItems.some((it) => it.promptStatus === "cancelled_queued")).toBe(true);
    expect(allItems.some((it) => it.kind === "tool_call" && !it.isComplete)).toBe(true);
    expect(
      allItems.some(
        (it) => it.kind === "tool_call" && it.isComplete && it.text.includes("error:"),
      ),
    ).toBe(true);
    expect(
      allItems.some(
        (it) =>
          it.kind === "approval_card" &&
          it.approvalCard?.approvalId === "appr-showcase-patch-2",
      ),
    ).toBe(true);
    expect(
      allItems.some(
        (it) =>
          it.kind === "elicitation_card" &&
          it.elicitationCard?.elicitationId === "elicit-showcase-skip",
      ),
    ).toBe(true);
    expect(
      allItems.some(
        (it) =>
          it.kind === "subagent_delegation" &&
          it.delegation?.status === "running",
      ),
    ).toBe(true);
    expect(
      allItems.some(
        (it) =>
          it.kind === "subagent_delegation" &&
          it.delegation?.status === "failed",
      ),
    ).toBe(true);

    // 验证标准 ACP 退化会话与空引导态会话
    const agySess = listRes.sessions.find((s) => s.sessionId === "sess-showcase-agy");
    expect(agySess?.harnessId).toBe("agy");
    expect(agySess?.capabilities.supportsSteer).toBe(false);
    expect(agySess?.capabilities.supportsFork).toBe(false);
    expect(agySess?.capabilities.supportsRevert).toBe(false);

    const emptyPage = await mock.transport.sendCommand(
      "req-showcase-empty",
      "session_history_page",
      {
        sessionId: "sess-showcase-empty",
        generation: null,
        subagentSessionId: null,
        direction: "backward_from_latest",
        cursorTurn: null,
        turnsPerPage: 10,
      },
    );
    expect(emptyPage.items).toEqual([]);
  });

  test("showcase=1 下内存 Blob 分片桩与主子审批/提问/分页交互闭环", async () => {
    const showcaseOpts = parseMockBootOptionsFromSearch("?multinode=1&showcase=1");
    const mock = createMockWorkbenchTransport("local_owner", showcaseOpts);
    await mock.transport.handshake(makeHello());

    // 1. 验证超大工具日志 Blob Range 分片与 >256 KiB 总体积
    const bridgeControl = mock.host.createBridgeTestControl();
    expect(bridgeControl.onLoadBlobRange).toBeDefined();
    const firstChunk = await bridgeControl.onLoadBlobRange?.(
      "auriga-preview",
      "blob-showcase-huge01",
      0,
      65535,
    );
    expect(firstChunk).not.toBeNull();
    expect(firstChunk?.status).toBe(206);
    expect(firstChunk?.contentRange).toMatch(/^bytes 0-65535\/\d+$/);
    const totalBytes = Number(firstChunk?.contentRange?.split("/")[1] ?? "0");
    expect(totalBytes).toBeGreaterThan(MAX_INLINE_BLOB_BYTES);

    // 2. 验证运行中子 Agent 两页正序分页加载
    const subPage0 = await mock.transport.sendCommand(
      "req-sub-p0",
      "session_history_page",
      {
        sessionId: "sess-showcase-harness",
        generation: null,
        subagentSessionId: "sub-showcase-running",
        direction: "forward_from_oldest",
        cursorTurn: null,
        turnsPerPage: 10,
      },
    );
    expect(subPage0.nextCursorTurn).toBe(1);
    expect(
      subPage0.items.some(
        (it) =>
          it.kind === "approval_card" &&
          it.approvalCard?.approvalId === "appr-showcase-sub-1",
      ),
    ).toBe(true);

    const subPage1 = await mock.transport.sendCommand(
      "req-sub-p1",
      "session_history_page",
      {
        sessionId: "sess-showcase-harness",
        generation: null,
        subagentSessionId: "sub-showcase-running",
        direction: "forward_from_oldest",
        cursorTurn: subPage0.nextCursorTurn,
        turnsPerPage: 10,
      },
    );
    expect(subPage1.nextCursorTurn).toBeNull();
    expect(subPage1.items.length).toBeGreaterThan(0);

    // 3. 验证主会话与子会话审批、多子题提问与跳过均能真实裁决
    const decideMain = await mock.transport.sendCommand(
      "req-decide-main",
      "approval_decide",
      {
        sessionId: "sess-showcase-harness",
        approvalId: "appr-showcase-patch-2",
        decision: { outcome: "selected", optionId: "approve_read" },
      },
    );
    expect(decideMain.applied).toBe(true);

    const decideSub = await mock.transport.sendCommand(
      "req-decide-sub",
      "approval_decide",
      {
        sessionId: "sess-showcase-harness",
        approvalId: "appr-showcase-sub-1",
        decision: { outcome: "cancelled" },
      },
    );
    expect(decideSub.applied).toBe(true);

    const skipElicit = await mock.transport.sendCommand(
      "req-elicit-skip",
      "elicitation_respond",
      {
        sessionId: "sess-showcase-harness",
        elicitationId: "elicit-showcase-skip",
        decision: { kind: "cancelled" },
      },
    );
    expect(skipElicit.status).toBe("cancelled");
  });
});
