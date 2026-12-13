import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error") errors.push(e.text()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const initial = { sessionId: "s", generation: "g", title: "测试对话", archived: false };
    let rows = [initial];
    const commands: string[] = [];
    let fault = "";
    const deferred: (() => void)[] = [];
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string;
          frame: { type: string; requestId: string; command: { action: string; payload: typeof initial & {
            cursorTurn: number | null; includeArchived: boolean } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote, { ...remote, nodeId: "N", label: "受限", grantedScope: "remote_notifier" }];
          const f = args.frame;
          if (f.type === "subscribe" || f.type === "unsubscribe") return;
          const { action, payload } = f.command;
          commands.push(action);
          let data: object = {};
          let failed = false;
          switch (action) {
            case "session_list": data = { sessions: rows.filter(r => !r.archived || payload.includeArchived) }; break;
            case "harness_config_list":
              data = { harnesses: [{ enabled: false, harnessId: "off" }, { enabled: true, harnessId: "Custom" }] }; break;
            case "session_create":
              rows.push({ ...initial, sessionId: "created", title: payload.title });
              data = { sessionId: "created" }; break;
            case "session_rename":
              rows = rows.map(r => r.sessionId === payload.sessionId ? { ...r, title: payload.title } : r);
              data = rows.find(r => r.sessionId === payload.sessionId)!; break;
            case "session_archive":
              rows = rows.map(r => r.sessionId === payload.sessionId ? { ...r, archived: payload.archived } : r);
              data = payload; break;
            case "session_delete_hard":
              rows = rows.filter(r => r.sessionId !== payload.sessionId);
              data = { sessionId: payload.sessionId, deleted: true }; break;
            case "session_subagents_list":
              data = { sessionId: payload.sessionId, generation: "g", subagents: [{ delegationId: "a" }] }; break;
            case "session_history_page": {
              failed = fault === "fail";
              const first = payload.cursorTurn === null;
              data = { sessionId: payload.sessionId, generation: "g", persistedWatermarkSeq: 20,
                hasWriteGap: fault === "gap", nextCursorTurn: first ? 9 : null,
                items: Array.from({ length: 10 }, (_, i) => {
                  const n = first ? i + 10 : i;
                  return { itemKey: String(n), turnIndex: n, kind: i === 2 ? "tool_call" : "user_prompt",
                    text: i === 2 ? "" : (args.nodeId ?? "L") + n + "<img src=x>" + "X".repeat(120),
                    stamp: { anchorSeq: n + 1, eventSeq: n + 1, generation: "g" } };
                }) };
              break;
            }
            default: throw new Error("unexpected " + action);
          }
          const reply = () => {
            const frame = { type: "command_result", requestId: f.requestId, outcome: failed
              ? { status: "err", message: "test", category: "internal_unavailable" }
              : { status: "ok", response: { action, data } } };
            if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, frame });
            else emit("server-frame", frame);
          };
          if (fault === "hold" && ["session_history_page", "session_create"].includes(action)) deferred.push(reply);
          else reply();
        },
      },
      manageProbe(mode: string) {
        fault = mode;
        if (mode === "release") deferred.splice(0).forEach(reply => reply());
        if (mode === "disconnect") emit("remote-node-state", { ...remote, status: "disconnected" });
        if (mode === "revoke") emit("remote-node-state", { ...remote, connectionGeneration: 2, grantedScope: "remote_notifier" });
        return commands;
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  await expect(page.getByRole("button", { name: "管理会话" })).toHaveCount(2);
  const probe = (mode: string) => page.evaluate(m =>
    (window as Window & { manageProbe?: (value: string) => string[] }).manageProbe!(m), mode);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const enter = (name: string) => page.getByRole("region", { name, exact: true }).getByRole("button", { name: "管理会话" }).click();
  const check = async () => {
    expect(errors).toEqual([]);
    expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth && document.body.scrollHeight <= innerHeight)).toBe(true);
  };
  return { button, enter, probe, check };
}

for (const width of [1280, 390]) {
  test("VSMS-006 会话管理 " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, enter, probe, check } = await candidate(page);
    const dialog = page.getByRole("dialog");
    await enter("本机");
    await button("新建会话").click();
    await page.getByLabel("工作目录").fill("/sample");
    await button("Custom").click();
    await page.getByLabel("会话标题").fill("新增");
    await probe("hold");
    await button("确认新建会话").dblclick();
    await probe("release");
    await button("新增").click();
    await button("重命名").click();
    await page.getByLabel("会话标题").fill("修改后");
    await button("确认重命名").click();
    await button("修改后").click();
    for (const label of ["归档", "彻底删除"]) {
      await button(label).click();
      await expect(dialog).toContainText("修改后");
      if (label === "彻底删除") await expect(dialog).toContainText("不可撤销");
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
      await expect(button(label)).toBeFocused();
      await button(label).click();
      await button(label === "归档" ? "确认归档会话" : "确认彻底删除").click();
      await expect(button("修改后")).toHaveCount(0);
      if (label === "归档") {
        await button("已归档").click();
        await button("修改后").click();
        await button("恢复会话").click();
        await button("确认恢复会话").click();
        await button("修改后").click();
      }
    }
    await check();
    await button("返回摘要").click();
    await enter("远端");
    await button("测试对话").click();
    await button("彻底删除").click();
    const calls = await probe("revoke");
    await expect(dialog).toHaveCount(0);
    await expect(page.getByRole("region", { name: "远端" })).toContainText("无会话读取权限");
    expect(calls.filter(c => /create|rename|archive|delete/.test(c))).toEqual([
      "session_create", "session_rename", "session_archive", "session_archive", "session_delete_hard",
    ]);
    await check();
  });

  test("VSMS-007 历史快照 " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, enter, probe, check } = await candidate(page);
    await enter("本机");
    await probe("gap");
    await button("测试对话").click();
    await expect(page.getByRole("alert")).toContainText("缺口");
    await expect(page.getByText("历史快照 · 子会话 1")).toBeVisible();
    await expect(page.getByText("工具调用")).toBeVisible();
    await expect(page.locator("img")).toHaveCount(0);
    const first = page.locator("article").filter({ hasText: "L10<img" });
    const y = (await first.boundingBox())!.y;
    await button("加载更早消息").click();
    await expect(page.locator("article")).toHaveCount(20);
    expect(Math.abs((await first.boundingBox())!.y - y)).toBeLessThan(2);
    await probe("fail");
    await button("重新读取").click();
    await expect(page.getByRole("alert")).toContainText("读取失败");
    await probe("");
    await button("重新读取").click();
    await expect(first).toBeVisible();
    await check();
    await probe("hold");
    await button("重新读取").click();
    await button("返回列表").click();
    await button("返回摘要").click();
    await enter("远端");
    await probe("");
    await button("测试对话").click();
    await expect(page.locator("article").first()).toContainText("R10");
    await probe("release");
    await expect(first).toHaveCount(0);
    const commands = await probe("disconnect");
    await expect(page.locator("article")).toHaveCount(0);
    expect([...new Set(commands)].sort()).toEqual(["session_history_page", "session_list", "session_subagents_list"]);
    await check();
  });
}
