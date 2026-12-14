import { expect, type Page } from "@playwright/test";

export async function candidate(page: Page, commands = false, prompts: string[] = []) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("file-marker")) errors.push(e.type()); });
  await page.addInitScript(({ rich, prompts }: { rich: boolean; prompts: string[] }) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const row = { sessionId: "a", title: "Atlas", gitBranch: "feat/sessions", workspacePath: "/sample",
      generation: "g", isRunning: rich, capabilities: { supportsReview: rich } };
    const files = ["src/a.ts", "slow", "removed", "binary", "large", "blob", "@scope/a.ts", "scope/a.ts"].map(path => ({
      path, changeKind: path === "removed" ? "deleted" : "modified",
    }));
    if (rich) {
      for (let i = 0; i < 90; i++) files.push({ path: "long-list/" + i + ".ts", changeKind: "modified" });
      for (const path of ["../unsafe", "/root", "test.PNG", "C:/temp", "src/example#L4", "broken"]) files.push({ path, changeKind: "modified" });
      Object.assign(files.find(f => f.path === "binary")!, { isBinary: true });
    }
    const calls: string[] = [];
    const ids: string[] = [];
    let release: (() => void) | undefined;
    let copied = "";
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text: string) => { copied = text; } } });
    const base = Array.from({ length: 22 }, (_, i) => "row-" + (i + 1)).join("\n");
    const content = base.replace("row-2\n", "file-marker<img src=x>\n").replace("row-19", "changed");
    const patch = "@@ -1 +1 @@\n-old\n+past\n";
    const nativeFetch = window.fetch;
    window.fetch = async (url, init) => {
      if (!String(url).includes("/nodes/L/")) return nativeFetch(url, init);
      const text = String(url).endsWith("/new") ? "新版正文" : String(url).endsWith("/old") ? "旧版正文" : patch;
      return new Response(text);
    };
    const targets: string[] = [];
    let listing: { files: { path: string; changeKind?: string }[]; changesAvailable?: boolean; truncated: boolean; totalCount: number } | undefined;
    let delay = false, delayFiles = false, failure = false;
    Object.assign(window, {
      fileMode(mode: string, truncated: boolean) {
        listing = {
          files: [mode === "changed" ? { path: "src/a.ts", changeKind: "modified" } : { path: "src/a.ts" }],
          ...(mode === "unknown" ? {} : { changesAvailable: mode !== "unavailable" }),
          truncated, totalCount: truncated ? 20 : 1,
        };
      },
      archiveMode(mode: string) {
        if (mode === "lost" || mode === "revoked") emit("remote-node-state", { ...remote,
          connectionGeneration: 2, status: mode === "lost" ? "disconnected" : "connected",
          grantedScope: mode === "lost" ? "remote_client" : "remote_notifier" });
        delay = mode === "delay";
        delayFiles = mode === "files";
        failure = mode === "fail";
      },
      fileProbe(releaseSlow: boolean) {
        if (releaseSlow) release?.();
        return { calls, copied, targets, ids };
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string;
          frame: { type: string; subscriptionId: string; target: { kind: string }; requestId: string;
            command: { action: string; payload: { sessionId: string; path: string; includeBase: boolean; includeArchived?: boolean } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return rich ? [
            remote, { ...remote, nodeId: "N", label: "通知端", grantedScope: "remote_notifier" },
          ] : [];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          calls.push(action);
          ids.push(f.requestId);
          const { sessionId, path } = payload;
          const node = args.nodeId ?? "L";
          targets.push([node, action, sessionId, path].join("/"));
          const deliver = (frame: object) => args.nodeId
            ? emit("remote-server-frame", { nodeId: node, frame }) : emit("server-frame", frame);
          const data = action === "session_list" ? { sessions: payload.includeArchived
            ? [{ ...row, archived: true, title: node === "R" ? "Remote archive" : "Stored", sessionId: "arch", gitBranch: "archived/demo", isRunning: false },
               ...(rich ? [{ ...row, title: "Stale", archived: true }] : [])]
            : [node === "R" ? { ...row, gitBranch: "remote/feat", isRunning: false } : row, { ...row, title: "Other", sessionId: "b" }] }
            : action === "session_history_page" ? { sessionId, generation: "g", persistedWatermarkSeq: prompts.length + 1, boundarySeq: prompts.length + 1, firstTurnComplete: true, lastTurnComplete: true,
              nextCursorTurn: null, hasWriteGap: false, items: [{ itemKey: "diff", kind: "file_diff", text: "",
                turnIndex: 1, stamp: { generation: "g", eventSeq: 1, anchorSeq: 1 },
                fileDiff: { files: [{ path: "src/a.ts", preview: "", kind: "update", truncated: true, diffBlobId: "df" }] } },
                ...prompts.map((text, i) => ({ itemKey: "p" + i, kind: text.startsWith("[Build]") ? "tool_call" : text.startsWith("@assistant.") ? "assistant_message" : "user_prompt",
                  text, turnIndex: i + 2, isComplete: true, stamp: { generation: "g", eventSeq: i + 2, anchorSeq: i + 2 } }))] }
            : action === "session_subagents_list" ? { sessionId, generation: "g", subagents: [] }
            : action === "workspace_files_list" ? { sessionId, files: rich && sessionId === "b" ? [{ path: "only-b.ts" }] : files, truncated: true, ...listing }
            : { sessionId, path, isBinary: path === "binary", exceedsSizeLimit: path === "large",
              ...(path === "blob" ? { contentBlobId: "new", baseContentBlobId: "old" } :
              { content: path === "removed" ? "" : path === "slow" ? "late" : content,
                baseContent: payload.includeBase ? base : null }) };
          const reply = () => deliver({ type: "command_result", requestId: f.requestId,
            outcome: { status: "ok", response: { action, data } } });
          if (path === "broken" || rich && failure && (payload.includeArchived || action === "workspace_files_list")) {
            deliver({ type: "command_result", requestId: f.requestId, outcome: { status: "err", category: "invalid_request", message: "file-marker" } });
          } else if (rich && ((delay && payload.includeArchived) || (delayFiles && action === "workspace_files_list"))) {
            release = reply;
          } else if (path === "slow") release = reply;
          else reply();
        },
      },
    });
  }, { rich: commands, prompts });
  await page.goto("/");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await page.getByRole("region", { name: "本机" }).getByRole("button", { name: "管理会话" }).click();
  await button("Atlas").click();
  await expect(button(commands ? "停止跟随" : "跟随")).toBeVisible();
  const probe = (release = false) => page.evaluate(r => (window as Window & {
    fileProbe(release: boolean): { calls: string[]; copied: string; targets: string[]; ids: string[] }
  }).fileProbe(r), release);
  const stage = page.locator(".stage");
  const open = async (tab = "文件") => {
    if (page.viewportSize()!.width < 640) {
      await button("打开协作区").click();
      await stage.getByRole("button", { name: tab, exact: true }).click();
    } else await button(tab).click();
  };
  return { open, button, errors, probe, stage };
}
