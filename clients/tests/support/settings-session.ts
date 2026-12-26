import { expect, type Page } from "@playwright/test";
import type { SessionCreatedResult, TimelineGenerationToken } from "@auriga/contract-client";

export async function setup(page: Page, extraRemote = false) {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("page"));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push("console"); });
  await page.addInitScript((extra) => {
    const handlers = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: object) => handlers.get(events.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", connectionGeneration: 1, addedAtMs: 10, status: "connected",
      grantedScope: "remote_client", acceptedFeatures: [] };
    const source = { sessionId: "a", generation: "g", title: "Alpha", workspacePath: "/project", harnessId: "first",
      gitBranch: "main", capabilities: { supportsFork: true }, isRunning: false, archived: false,
      worktreePath: "/managed/alpha", isWorktree: true, worktreeCleaned: false };
    const calls: object[] = [];
    const sessions = new Map<string, object[]>();
    const writes: string[] = [];
    let deny = false;
    let creation = "";
    let finish: (() => void) | undefined;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => {
      if (deny) throw Error("private-marker");
      writes.push(text);
    } } });
    Object.assign(window, {
      isTauri: true,
      settingsProbe(mode: string) {
        if (mode === "fail" || mode === "hold") creation = mode;
        if (mode === "finish") finish?.();
        if (mode === "deny") deny = true;
        if (mode === "replace") emit("remote-node-state", { ...remote, connectionGeneration: 2, addedAtMs: 20 });
        return { calls, writes, storage: localStorage.length + sessionStorage.length };
      },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (e: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; command: { action: string; payload: { sessionId: string; harnessId: string } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner",
            productVersion: "2.1.4", protocolVersion: 1, connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote,
            ...(extra ? [{ ...remote, nodeId: "Q", label: "远端二" }] : []), { ...remote, nodeId: "N", label: "通知端", grantedScope: "remote_notifier" }];
          const f = args.frame;
          if (f.type !== "command") return;
          calls.push({ node: args.nodeId ?? "L", ...f.command });
          const { action, payload } = f.command;
          if (action === "session_create" && creation === "fail") throw Error("private-marker");
          if (action === "session_create" && creation === "hold") await new Promise<void>(resolve => { finish = resolve; });
          const node = (args.nodeId ?? "L") + "/" + args.connectionGeneration;
          const receipt = { sessionId: "new-" + f.requestId, generation: "new" as TimelineGenerationToken } satisfies SessionCreatedResult;
          if (action === "session_create") sessions.set(node, [...(sessions.get(node) ?? []), { ...receipt,
            workspacePath: "/returned", harnessId: payload.harnessId, title: null, archived: false, isRunning: false }]);
          const data = action === "session_list" ? { sessions: [source, ...(sessions.get(node) ?? [])] }
            : action === "session_create" ? receipt
            : action === "harness_config_list" ? { harnesses: [{ harnessId: "first", enabled: true }] }
            : action === "session_history_page" ? { sessionId: payload.sessionId, generation: null, nextCursorTurn: null,
              boundarySeq: 0, persistedWatermarkSeq: 0, hasWriteGap: false, items: [], nextContinuation: null,
              firstTurn: null, lastTurn: null, firstTurnComplete: true, lastTurnComplete: true }
            : action === "session_subagents_list" ? { sessionId: payload.sessionId, generation: null, subagents: [] }
            : {};
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
          else emit("server-frame", frame);
        },
      },
    });
  }, extraRemote);
  await page.goto("http://127.0.0.1:4175");
  const probe = (mode = "") => page.evaluate(key => (window as Window & { settingsProbe?(mode: string): {
    calls: { node: string; action: string; payload: object }[]; writes: string[]; storage: number } }).settingsProbe!(key), mode);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const openNodes = async () => {
    const pop = page.locator(".node-popover");
    if (!(await pop.isVisible())) await button("切换节点").click();
    return pop;
  };
  const enter = async (name: string) => {
    const pop = await openNodes();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true }).click();
  };
  const settings = async (name: string) => {
    const pop = await openNodes();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name: "设置", exact: true }).click();
  };
  const checkErrors = () => expect(errors).toEqual([]);
  const check = async () => {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      [...document.querySelectorAll('[role="dialog"], .page')].every(el => el.scrollWidth <= el.clientWidth))).toBe(true);
    expect((await probe()).storage).toBe(0);
    checkErrors();
  };
  return { button, enter, probe, settings, check, checkErrors };
}
