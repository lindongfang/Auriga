import { afterEach, expect, it, vi } from "vitest";
import { readTextBlob } from "../../apps/desktop-workbench/vue/backend/blob";
import { windowTurns } from "../../apps/desktop-workbench/vue/actions/turn";
import { sessionActions } from "../../apps/desktop-workbench/vue/actions/management";
import type { Feed } from "../../apps/desktop-workbench/vue/actions/streams";
import { setup, history, side } from "../support/session-bridge";
import { relativeFile } from "../../apps/desktop-workbench/vue/shared/review";
import { readDocument } from "../../apps/desktop-workbench/vue/features/stage/files";

afterEach(() => { vi.unstubAllGlobals(); });

it("VFIL-003 非法引用、切换会话和撤权后保留原草稿", async () => {
  const f = await setup(true);
  const turns = windowTurns();
  const api = f.directory.sessions("R", f.node().epoch)!;
  const feeds = new Map<string, Feed>();
  const sync = () => turns.sync(f.node(), api, feeds);
  const actions = sessionActions("R", api, () => f.node().sessions, feeds, sync());
  const read = async (id: string) => {
    const pending = actions.read(f.node().sessions.find(r => r.sessionId === id)!);
    f.reply("session_history_page", { ...history(), sessionId: id });
    f.reply("session_subagents_list", { ...side, sessionId: id });
    await pending;
    return actions.turn!;
  };
  const a = await read("s");
  a.edit("draft");
  expect(a.cite("a.ts", 2, 3, "")).toBe(true);
  for (const [start, end] of [[0, 1], [-1, 2], [1.5, 2], [3, 2], [null, 1], [1, null]] as const) {
    expect(a.cite("b.ts", start, end, "invalid")).toBe(false);
  }
  expect(a.cite("../outside", 1, 1, "invalid")).toBe(false);
  const b = await read("b");
  expect(a.cite("stale", 1, 1, "stale")).toBe(false);
  expect(a.state).toMatchObject({ text: "draft", references: ["a.ts:L2-L3"] });
  expect(b.state).toMatchObject({ text: "", references: [] });
  expect(b.cite("b.ts", null, null, "next")).toBe(true);
  f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
  sync();
  expect(b.cite("late", 1, 1, "late")).toBe(false);
  expect(b.state).toMatchObject({ text: "next", references: ["b.ts"] });
  actions.dispose();
  turns.dispose();
  f.dispose();
});

const cap = 512 * 1024;
it.each(["Windows", "Linux", "Macintosh"])("VFIL-001 节点与跨段 UTF-8 %s", async userAgent => {
  vi.stubGlobal("navigator", { userAgent });
  const bytes = new TextEncoder().encode("a".repeat(cap / 2 - 1) + "中" + "z".repeat(cap / 2 - 2));
  let offset = 0;
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    const prefix = userAgent === "Windows" ? "http://auriga-blob." : "auriga-blob://";
    expect(url).toBe(prefix + "localhost/nodes/remote%201/ws-test");
    expect(init.redirect).toBe("error");
    expect(new Headers(init.headers).get("Range")).toBe("bytes=" + offset + "-" + (offset + cap / 2 - 1));
    const response = new Response(bytes.slice(offset, offset + cap / 2), { status: 206,
      headers: { "Content-Range": "bytes " + offset + "-" + (offset + cap / 2 - 1) + "/" + cap } });
    offset += cap / 2;
    return response;
  });
  const data = await readTextBlob("remote 1", "ws-test", new AbortController().signal, cap);
  expect(data === new TextDecoder().decode(bytes)).toBe(true);
  expect(offset).toBe(cap);
});

it.each(["redirect", "range", "over", "aborted"])("VFIL-001 拒绝异常旁路 %s", async fault => {
  vi.stubGlobal("navigator", { userAgent: "Linux" });
  vi.stubGlobal("fetch", async () => fault === "redirect" ? Response.redirect("https://invalid.test") :
    fault === "over" ? new Response(new Uint8Array(cap + 1)) :
      new Response("test", { status: 206, headers: { "Content-Range": "bytes 1-4/5" } }));
  const controller = new AbortController();
  if (fault === "aborted") controller.abort();
  await expect(readTextBlob("R", "id", controller.signal, cap)).rejects.toThrow();
});

it.each(["session", "path", "revoked", "closed", "switched"])("VFIL-001 读取归属 %s", async fault => {
  const f = await setup(true);
  const api = f.directory.sessions("R", f.node().epoch)!;
  const controller = new AbortController();
  const pending = api.readFile("s", "src/a.ts", controller.signal);
  const check = expect(pending).rejects.toThrow();
  if (fault === "revoked") f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
  if (fault === "closed") controller.abort();
  if (fault === "switched") f.switchConnection();
  f.reply("workspace_read_file", { sessionId: fault === "session" ? "b" : "s",
    path: fault === "path" ? "b" : "src/a.ts", content: "private-marker" });
  await check;
  f.dispose();
});

it("VFIL-002 相同路径的历史补丁与工作区隔离", async () => {
  const f = await setup();
  const patch = (text: string) => "@@ -1 +1 @@\n-old\n+" + text + "\n";
  const files = { ...f.actions.review, patch: vi.fn(async () => patch("second")) };
  const load = (truncated: boolean, id: string | null) => readDocument(files, "s", { path: "a", snapshot: {
    path: "a", kind: "update", byteLen: 30, truncated, diffBlobId: id, preview: patch("first") } }, new AbortController().signal);
  expect((await load(false, null)).source).toContain("first");
  expect((await load(true, "df-id")).source).toContain("second");
  expect((await load(true, null)).warning).toContain("缺少");
  expect(files.patch).toHaveBeenCalledTimes(1);
  expect(f.commands()).toHaveLength(1);
  f.dispose();
});

it("VFIL-003 不安全路径不允许引用", () => {
  for (const path of ["", "..", "../x", "src/../x", "C:/x", "/a", "a:b", "a\\b", "bad\nx"]) {
    expect(relativeFile(path)).toBe(false);
  }
});

it.each([true, false])("IID-001 重建工作台后读取最新文件，UUID=%s", async uuid => {
  if (!uuid) vi.stubGlobal("crypto", { getRandomValues: crypto.getRandomValues.bind(crypto) });
  const receipts = new Map<string, { path: string; content: string }>();
  for (const [path, content] of [["a.ts", "v1"], ["a.ts", "v2"], ["b.ts", "B"]] as const) {
    vi.resetModules();
    const fresh = await import("../support/session-bridge");
    const f = await fresh.setup();
    try {
      const api = f.directory.sessions("L", f.node().epoch)!;
      const pending = api.readFile("s", path, new AbortController().signal);
      const frame = f.commands().at(-1)!;
      expect(frame.command).toEqual({ action: "workspace_read_file", payload: { sessionId: "s", path, includeBase: true } });
      const prior = receipts.get(frame.requestId);
      if (!prior) receipts.set(frame.requestId, { path, content });
      f.reply("workspace_read_file", { sessionId: "s", path, content: prior?.content ?? content, byteLen: content.length },
        !!prior && prior.path !== path);
      expect((await pending).content).toBe(content);
      expect(prior).toBeUndefined();
    } finally {
      f.dispose();
    }
  }
  expect(receipts.size).toBe(3);
});
