/**
 * WKBN-025（双源加载、生产适配器、不可变快照、目录聚合与子代理归并部分）：
 * 直接验证：
 * - 生产路径 `createHostBlobTextLoader(hostPort)`（`resolveBlobUrl` 三平台 URL、`AbortSignal` 透传、非 2xx 报错、字节上限拦截）；
 * - `loadLiveWorkspaceFile` 内联 vs Blob 旁路透明切换、单侧内联+另一侧 Blob 并行回退、`isBinary` / `exceedsSizeLimit` 拦截短路、并发 `AbortSignal` 竞态隔离；
 * - `loadSnapshotFileDiff` 内联 `preview` 与 `truncated && diffBlobId` 旁路加载及与实时工作区完全隔离；
 * - `buildWorkspaceFileTree` / `filterWorkspaceFileTree` 变更筛选、关键字自动展开与折叠目录色点聚合；
 * - `deriveSubagentInspectorEntries` 状态/门禁/关联文件归并。
 */

import { describe, expect, test, vi } from "vitest";
import {
  createEmptySessionTimeline,
  type FileDiffPayload,
  type HostPlatformPort,
  type SessionSummary,
  type SessionTransportPort,
  type TimelineGenerationToken,
  type WorkspaceReadFileResult,
} from "@auriga/contract-client";
import {
  buildWorkspaceFileTree,
  createHostBlobTextLoader,
  deriveSubagentInspectorEntries,
  filterWorkspaceFileTree,
  flattenWorkspaceTreeFiles,
  isAbortError,
  loadLiveWorkspaceFile,
  loadSnapshotFileDiff,
  mergeAskDraftText,
  resolveFileRefTarget,
  type BlobTextLoader,
} from "../../apps/desktop-workbench/src/workbench/inspector/inspector-model.js";

const GEN = "gen-test-1" as TimelineGenerationToken;

describe("workbench/inspector-model — createHostBlobTextLoader 生产适配器", () => {
  test("按 (nodeId, blobId) 构造平台 URL、透传 AbortSignal 并校验 HTTP 状态与字节上限", async () => {
    const resolveCalls: Array<{ nodeId: string; blobId: string }> = [];
    const hostPortWin: HostPlatformPort = {
      resolveBlobUrl: (nodeId, blobId) => {
        resolveCalls.push({ nodeId, blobId });
        return `http://auriga-blob.localhost/${encodeURIComponent(nodeId)}/${encodeURIComponent(blobId)}`;
      },
    };

    const controller = new AbortController();
    const fetchMock = vi.fn<typeof fetch>(async (input, init) => {
      expect(input).toBe("http://auriga-blob.localhost/local/blob-1");
      expect(init?.signal).toBe(controller.signal);
      return new Response("const ok = true;\n", {
        status: 200,
        headers: { "content-length": "17" },
      });
    });

    const loaderWin = createHostBlobTextLoader(hostPortWin, {
      fetchImpl: fetchMock,
      maxBytes: 1024,
    });
    const text = await loaderWin("local", "blob-1", controller.signal);
    expect(text).toBe("const ok = true;\n");
    expect(resolveCalls).toEqual([{ nodeId: "local", blobId: "blob-1" }]);

    // macOS / Linux 自定义 scheme URL 形式及非 2xx 错误拦截。
    const hostPortMac: HostPlatformPort = {
      resolveBlobUrl: (nodeId, blobId) =>
        `auriga-blob://localhost/${nodeId}/${blobId}`,
    };
    const loader404 = createHostBlobTextLoader(hostPortMac, {
      fetchImpl: async (input) => {
        expect(input).toBe("auriga-blob://localhost/remote-1/missing");
        return new Response("Not Found", { status: 404, statusText: "Not Found" });
      },
    });
    await expect(loader404("remote-1", "missing")).rejects.toThrow("404");

    // 超出字节上限拦截。
    const loaderLimit = createHostBlobTextLoader(hostPortMac, {
      maxBytes: 10,
      fetchImpl: async () => new Response("0123456789abcdef", { status: 200 }),
    });
    await expect(loaderLimit("local", "too-big")).rejects.toThrow("超出安全读取上限");

    // 预设已中止信号提前抛 AbortError，不触发 fetch。
    const aborted = new AbortController();
    aborted.abort();
    const neverFetch = vi.fn<typeof fetch>();
    const loaderAbort = createHostBlobTextLoader(hostPortMac, {
      fetchImpl: neverFetch,
    });
    await expect(
      loaderAbort("local", "blob-x", aborted.signal),
    ).rejects.toMatchObject({ name: "AbortError" });
    expect(neverFetch).not.toHaveBeenCalled();
  });
});

describe("workbench/inspector-model — 实时双源加载与竞态隔离", () => {
  test.each(["a.ts", "b.ts"])("IID-001 reload reads fresh %s with the old window intact", async path => {
    const receipts = new Map<string, WorkspaceReadFileResult>();
    const ids: string[] = [];
    let version = "v1";
    const send = vi.fn(async (id: string, action: string, payload: { path: string }) => {
      expect(action).toBe("workspace_read_file");
      expect(payload).toEqual({ sessionId: "s1", path: payload.path, includeBase: true });
      const hit = receipts.get(id);
      if (hit) {
        if (hit.path !== payload.path) throw new Error("InvalidRequest");
        return hit;
      }
      const content = payload.path === "a.ts" ? version : "B";
      const result = {
        sessionId: "s1", path: payload.path, content, byteLen: content.length,
        isBinary: false, exceedsSizeLimit: false, baseByteLen: 0,
      };
      receipts.set(id, result);
      return result;
    });
    const readAfterReload = async (file: string) => {
      vi.resetModules();
      const model = await import("../../apps/desktop-workbench/src/workbench/inspector/inspector-model.js");
      const doc = await model.loadLiveWorkspaceFile({
        transport: { sendCommand: send as unknown as SessionTransportPort["sendCommand"] },
        sessionId: "s1", nodeId: "local", path: file, loadBlobText: vi.fn(),
      });
      ids.push(send.mock.calls.at(-1)![0]);
      return doc.lines[0]?.text;
    };
    expect(await readAfterReload("a.ts")).toBe("v1");
    version = "v2";
    const frame = send.mock.calls[0]!;
    expect((await send(...frame)).content).toBe("v1");
    await expect(send(frame[0], frame[1], { ...frame[2], path: "b.ts" })).rejects.toThrow("InvalidRequest");
    expect(receipts.size).toBe(1);
    expect(await readAfterReload(path)).toBe(path === "a.ts" ? "v2" : "B");
    expect(new Set(ids).size).toBe(2);
    expect(receipts.size).toBe(2);
  });

  test.each([true, false])("IID-002 concurrent live reads and cancellation with UUID=%s", async uuid => {
    let sequence = 0;
    const randomUUID = vi.fn(() => "uuid-" + ++sequence);
    let sample = 0;
    const getRandomValues = vi.fn((bytes: Uint8Array) => bytes.fill(++sample));
    vi.stubGlobal("crypto", { randomUUID: uuid ? randomUUID : undefined, getRandomValues });
    try {
      const send = vi.fn<(id: string) => Promise<WorkspaceReadFileResult>>(async () => ({
        sessionId: "s1", path: "a.ts", content: "a", isBinary: false,
        exceedsSizeLimit: false, byteLen: 1, baseByteLen: 0,
      }));
      const read = (signal?: AbortSignal) => loadLiveWorkspaceFile({
        transport: { sendCommand: send as unknown as SessionTransportPort["sendCommand"] },
        sessionId: "s1", nodeId: "local", path: "a.ts", loadBlobText: vi.fn(), signal,
      });
      const cancelled = new AbortController();
      cancelled.abort();
      await expect(read(cancelled.signal)).rejects.toMatchObject({ name: "AbortError" });
      expect(send).not.toHaveBeenCalled();
      const active = new AbortController();
      const first = read(active.signal);
      const second = read();
      active.abort();
      await expect(first).rejects.toMatchObject({ name: "AbortError" });
      expect((await second).lines[0]?.text).toBe("a");
      expect(send).toHaveBeenCalledTimes(2);
      expect(randomUUID).toHaveBeenCalledTimes(uuid ? 2 : 0);
      expect(getRandomValues).toHaveBeenCalledTimes(uuid ? 0 : 2);
      for (const [bytes] of getRandomValues.mock.calls) expect(bytes).toHaveLength(16);
      expect(send.mock.calls.map(([id]) => id)).toEqual(
        uuid ? ["uuid-1", "uuid-2"] : ["01".repeat(16), "02".repeat(16)],
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  function makeReadTransport(
    handler: (path: string) => WorkspaceReadFileResult,
  ): Pick<SessionTransportPort, "sendCommand"> {
    return {
      sendCommand: (async (_reqId, action, payload) => {
        if (action !== "workspace_read_file") {
          throw new Error(`Unexpected action: ${String(action)}`);
        }
        const p = payload as { path: string };
        return handler(p.path);
      }) as SessionTransportPort["sendCommand"],
    };
  }

  test("内联直返不请求 Blob，大文件与单侧 Blob 指针并行通过 loadBlobText 拉取", async () => {
    const blobCalls: string[] = [];
    const loadBlobText: BlobTextLoader = async (nodeId, blobId, signal) => {
      expect(signal?.aborted).toBe(false);
      blobCalls.push(`${nodeId}:${blobId}`);
      if (blobId === "blob-cur") return "export const v = 2;\n";
      if (blobId === "blob-base") return "export const v = 1;\n";
      throw new Error(`Unknown blob ${blobId}`);
    };

    const transport = makeReadTransport((path) => {
      if (path === "small.ts") {
        return {
          sessionId: "s1",
          path,
          content: "const small = 1;\n",
          baseContent: "const small = 0;\n",
          contentBlobId: null,
          baseContentBlobId: null,
          isBinary: false,
          exceedsSizeLimit: false,
          byteLen: 17,
          baseByteLen: 17,
        };
      }
      // 模拟协议帧省略 content（undefined）走 contentBlobId 且 base 走 baseContentBlobId。
      return {
        sessionId: "s1",
        path,
        contentBlobId: "blob-cur",
        baseContentBlobId: "blob-base",
        isBinary: false,
        exceedsSizeLimit: false,
        byteLen: 200_000,
        baseByteLen: 200_000,
      };
    });

    const inlineDoc = await loadLiveWorkspaceFile({
      transport,
      nodeId: "local",
      sessionId: "s1",
      path: "small.ts",
      changeKindHint: "modified",
      loadBlobText,
    });
    expect(inlineDoc.sourceKind).toBe("inline");
    expect(inlineDoc.additions).toBe(1);
    expect(inlineDoc.deletions).toBe(1);
    expect(blobCalls).toEqual([]);

    const controller = new AbortController();
    const blobDoc = await loadLiveWorkspaceFile({
      transport,
      nodeId: "local",
      sessionId: "s1",
      path: "large.ts",
      changeKindHint: "modified",
      loadBlobText,
      signal: controller.signal,
    });
    expect(blobDoc.sourceKind).toBe("blob");
    expect(blobDoc.lines.map((l) => l.text)).toEqual(["export const v = 2;"]);
    expect(blobCalls).toEqual(["local:blob-cur", "local:blob-base"]);
  });

  test("单侧内联已删文件触发 baseContentBlobId 独立拉取，二进制与超限文件提前短路", async () => {
    const blobCalls: string[] = [];
    const loadBlobText: BlobTextLoader = async (_n, blobId) => {
      blobCalls.push(blobId);
      return "const deletedOld = true;\n";
    };

    const transport = makeReadTransport((path) => {
      if (path === "deleted-large-base.ts") {
        return {
          sessionId: "s1",
          path,
          content: "",
          baseContent: null,
          contentBlobId: null,
          baseContentBlobId: "blob-old-deleted",
          isBinary: false,
          exceedsSizeLimit: false,
          byteLen: 0,
          baseByteLen: 200_000,
        };
      }
      if (path === "img.png") {
        return {
          sessionId: "s1",
          path,
          content: null,
          baseContent: null,
          contentBlobId: "should-not-fetch",
          baseContentBlobId: null,
          isBinary: true,
          exceedsSizeLimit: false,
          byteLen: 4096,
          baseByteLen: null,
        };
      }
      return {
        sessionId: "s1",
        path,
        content: null,
        baseContent: null,
        contentBlobId: "should-not-fetch-2",
        baseContentBlobId: null,
        isBinary: false,
        exceedsSizeLimit: true,
        byteLen: 600_000,
        baseByteLen: null,
      };
    });

    const delDoc = await loadLiveWorkspaceFile({
      transport,
      nodeId: "local",
      sessionId: "s1",
      path: "deleted-large-base.ts",
      changeKindHint: "deleted",
      loadBlobText,
    });
    expect(blobCalls).toEqual(["blob-old-deleted"]);
    expect(delDoc.changeKind).toBe("deleted");
    expect(delDoc.deletions).toBe(1);
    expect(delDoc.splitPairs[0]?.left?.text).toBe("const deletedOld = true;");

    const binDoc = await loadLiveWorkspaceFile({
      transport,
      nodeId: "local",
      sessionId: "s1",
      path: "img.png",
      loadBlobText,
    });
    expect(binDoc.isBinary).toBe(true);
    expect(binDoc.sourceKind).toBe("guarded");

    const hugeDoc = await loadLiveWorkspaceFile({
      transport,
      nodeId: "local",
      sessionId: "s1",
      path: "big.log",
      loadBlobText,
    });
    expect(hugeDoc.exceedsSizeLimit).toBe(true);
    expect(blobCalls).toEqual(["blob-old-deleted"]);
  });

  test("切换取消时 AbortController 抛出 AbortError 阻止过期结果污染", async () => {
    const controller = new AbortController();
    const transport: Pick<SessionTransportPort, "sendCommand"> = {
      sendCommand: (async () => {
        controller.abort();
        return {
          sessionId: "s1",
          path: "slow.ts",
          content: "stale",
          baseContent: null,
          contentBlobId: null,
          baseContentBlobId: null,
          isBinary: false,
          exceedsSizeLimit: false,
          byteLen: 5,
          baseByteLen: null,
        };
      }) as SessionTransportPort["sendCommand"],
    };

    try {
      await loadLiveWorkspaceFile({
        transport,
        nodeId: "local",
        sessionId: "s1",
        path: "slow.ts",
        loadBlobText: async () => "never",
        signal: controller.signal,
      });
      expect.unreachable("应抛出 AbortError");
    } catch (err) {
      expect(isAbortError(err)).toBe(true);
    }
  });
});

describe("workbench/inspector-model — 不可变快照、目录树与子代理归并", () => {
  test("loadSnapshotFileDiff 透明消费内联 preview 与 diffBlobId 且保持不可变隔离", async () => {
    const payload: FileDiffPayload = {
      itemId: "turn-diff-1",
      totalRawBytes: 2400,
      files: [
        {
          path: "src/inline.ts",
          kind: "update",
          movePath: null,
          byteLen: 180,
          truncated: false,
          diffBlobId: null,
          preview: [
            "@@ -10,2 +10,2 @@",
            "-const a = 1;",
            "+const a = 2;",
            " export { a };",
          ].join("\n"),
        },
        {
          path: "src/big-patch.ts",
          kind: "update",
          movePath: null,
          byteLen: 2220,
          truncated: true,
          diffBlobId: "df-snap-1",
          preview: "truncated...",
        },
      ],
    };

    const bundle = await loadSnapshotFileDiff({
      turnEventId: "evt-turn-1",
      payload,
      nodeId: "local",
      loadBlobText: async (_n, blobId) => {
        expect(blobId).toBe("df-snap-1");
        return [
          "@@ -50,2 +50,3 @@",
          " const base = true;",
          "+const snapshotOnly = 'immutable';",
          " return base;",
        ].join("\n");
      },
    });

    expect(bundle.files.map((f) => f.path)).toEqual(["src/inline.ts", "src/big-patch.ts"]);
    const inlineDoc = bundle.docsByPath["src/inline.ts"];
    const blobDoc = bundle.docsByPath["src/big-patch.ts"];
    expect(inlineDoc?.sourceKind).toBe("snapshot_preview");
    expect(inlineDoc?.lines[0]).toEqual({ lineNumber: 10, text: "const a = 2;" });
    expect(blobDoc?.sourceKind).toBe("snapshot_blob");
    expect(blobDoc?.lines.map((l) => l.lineNumber)).toEqual([50, 51, 52]);
  });

  test("目录树构建、会话变更筛选、关键字自动展开与折叠目录变更色点聚合", () => {
    const tree = buildWorkspaceFileTree([
      { path: "src/a/mod.ts", changeKind: "modified", additions: 3, deletions: 1 },
      { path: "src/a/add.ts", changeKind: "added", additions: 5, deletions: 0 },
      { path: "src/a/del.ts", changeKind: "deleted", additions: 0, deletions: 4 },
      { path: "docs/readme.md", changeKind: null, additions: null, deletions: null },
    ]);

    const srcDir = tree.find((n) => n.kind === "dir" && n.name === "src");
    expect(srcDir?.kind).toBe("dir");
    if (srcDir?.kind === "dir") {
      expect(srcDir.stats).toEqual({
        changedCount: 3,
        modifiedCount: 1,
        addedCount: 1,
        deletedCount: 1,
        additions: 8,
        deletions: 5,
      });
    }

    const changedOnly = filterWorkspaceFileTree(tree, { changedOnly: true, query: "" });
    expect(flattenWorkspaceTreeFiles(changedOnly).map((f) => f.path)).toEqual([
      "src/a/add.ts",
      "src/a/del.ts",
      "src/a/mod.ts",
    ]);

    const byQuery = filterWorkspaceFileTree(tree, { changedOnly: false, query: "readme" });
    expect(flattenWorkspaceTreeFiles(byQuery).map((f) => f.path)).toEqual([
      "docs/readme.md",
    ]);
  });

  test("deriveSubagentInspectorEntries 归并子代理状态、门禁与关联文件", () => {
    const timeline = createEmptySessionTimeline("local", "sess-1", GEN);
    timeline.subagentIndex.push({
      delegationId: "del-1",
      subagentSessionId: "sub-1",
      parentSessionId: "sess-1",
      parentAnchorSeq: 10,
      parentTurnIndex: 1,
      parentToolCallId: null,
      title: "审查代码",
      status: "running",
      hasHistory: true,
    });
    timeline.subagentTimelines["sub-1"] = {
      subagentSessionId: "sub-1",
      items: [
        {
          itemKey: "sa-diff-1",
          anchorSeq: 1,
          lastItemEventSeq: 1,
          turnIndex: 1,
          kind: "file_diff",
          isComplete: true,
          text: "修改文件",
          subagentSessionId: "sub-1",
          delegation: null,
          approvalCard: null,
          promptStatus: null,
          fileDiff: {
            itemId: "turn-diff",
            totalRawBytes: 120,
            files: [
              {
                path: "src/app.ts",
                kind: "update",
                movePath: null,
                byteLen: 120,
                preview: "",
                truncated: false,
                diffBlobId: null,
              },
            ],
          },
          turnUsage: null,
          planChecklist: null,
          elicitationCard: null,
        },
        {
          itemKey: "sa-apr-1",
          anchorSeq: 2,
          lastItemEventSeq: 2,
          turnIndex: 1,
          kind: "approval_card",
          isComplete: false,
          text: "审批",
          subagentSessionId: "sub-1",
          delegation: null,
          approvalCard: {
            approvalId: "apr-sa-1",
            toolCallId: "tc-1",
            toolName: "shell_exec",
            status: "pending",
            selectedOptionId: null,
            options: [],
            subagentSessionId: "sub-1",
          },
          promptStatus: null,
          fileDiff: null,
          turnUsage: null,
          planChecklist: null,
          elicitationCard: null,
        },
      ],
      nextCursorTurn: null,
      loadedBackward: false,
    };

    const session: SessionSummary = {
      sessionId: "sess-1",
      workspacePath: "/repo",
      harnessId: "agy",
      title: "Demo",
      generation: GEN,
      status: "running",
      activeTurnId: "t1",
      capabilities: {
        supportsFork: true,
        supportsRevert: true,
        supportsModelSelect: true,
        supportsPermissionModes: true,
        supportsMidTurnSteer: true,
        supportsReview: true,
        supportsStructuredDiff: true,
        supportsUsageTelemetry: true,
        models: ["gemini-2.5-pro"],
        defaultModel: "gemini-2.5-pro",
        permissionModes: [],
        defaultPermissionMode: null,
      },
      model: "gemini-2.5-pro",
      permissionMode: null,
      queuedPromptsCount: 0,
      archived: false,
      worktreePath: null,
      worktreeBranch: null,
      updatedAtMs: 1,
    };

    const entries = deriveSubagentInspectorEntries(timeline, session);
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({
      subagentSessionId: "sub-1",
      driverId: "agy",
      modelLabel: "gemini-2.5-pro",
      pendingApprovals: 1,
      touchedFiles: ["src/app.ts"],
    });
  });

  test("deriveSubagentInspectorEntries 从 subagentTimelines 兜底补齐嵌套孙代理委派", () => {
    const timeline = createEmptySessionTimeline("local", "sess-nested", GEN);
    timeline.subagentTimelines["sub-parent"] = {
      subagentSessionId: "sub-parent",
      items: [
        {
          itemKey: "parent-del-child",
          anchorSeq: 4,
          lastItemEventSeq: 4,
          turnIndex: 0,
          kind: "subagent_delegation",
          isComplete: true,
          text: "嵌套孙代理",
          subagentSessionId: "sub-parent",
          delegation: {
            delegationId: "del-child",
            subagentSessionId: "sub-grandchild",
            parentSessionId: "sub-parent",
            parentToolCallId: "tc-child",
            title: "孙代理核验",
            status: "running",
          },
          approvalCard: null,
          promptStatus: null,
          fileDiff: null,
          turnUsage: null,
          compactedAtMs: null,
          createdAtMs: null,
          payloadRawBytes: null,
          planChecklist: null,
          elicitationCard: null,
        },
      ],
      nextCursorTurn: null,
      loadedBackward: false,
    };

    const entries = deriveSubagentInspectorEntries(timeline, null);
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({
      subagentSessionId: "sub-grandchild",
      parentSessionId: "sub-parent",
      title: "孙代理核验",
      status: "running",
    });
  });

  test("mergeAskDraftText 合并追问正文与 resolveFileRefTarget 解析 @path:Lstart-Lend 定位坐标", () => {
    expect(mergeAskDraftText("", "  检查边界条件  ")).toBe("检查边界条件");
    expect(mergeAskDraftText("已有第一段问题\n", "第二处选区问题")).toBe(
      "已有第一段问题\n第二处选区问题",
    );
    expect(mergeAskDraftText("已有草稿", "   ")).toBe("已有草稿");

    expect(resolveFileRefTarget("@src/app.ts:L12-L21")).toEqual({
      path: "src/app.ts",
      selection: { start: 12, end: 21 },
    });
    expect(resolveFileRefTarget("src/app.ts:l5")).toEqual({
      path: "src/app.ts",
      selection: { start: 5, end: 5 },
    });
    expect(resolveFileRefTarget("README.md")).toEqual({
      path: "README.md",
      selection: null,
    });
    expect(resolveFileRefTarget("src/app.ts:L0")).toEqual({
      path: "src/app.ts",
      selection: null,
    });
  });
});
