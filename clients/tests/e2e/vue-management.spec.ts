import { expect, test, type Page } from "@playwright/test";
import type { SessionCreatedResult, SessionMutationAck, TimelineGenerationToken } from "@auriga/contract-client";

async function candidate(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push(e.type()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const initial = { sessionId: "s", generation: "g", title: "测试对话", archived: false };
    type Row = typeof initial & { harnessId?: string; workspacePath?: string };
    const byNode = new Map<string, Row[]>();
    const commands: string[] = [];
    const writes: string[] = [];
    const ids = new Set<string>();
    let fault = "";
    const deferred: ((reject: boolean) => void)[] = [];
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; command: { action: string; payload: typeof initial & {
            cursorTurn: number | null; includeArchived: boolean; harnessId: string; workspacePath: string } } } }) {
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
          const node = args.nodeId ?? "L";
          let rows: Row[] = byNode.get(node) ?? [initial];
          const write = ["session_rename", "session_archive", "session_delete_hard"].includes(action);
          if (write) {
            if (!f.requestId || ids.has(f.requestId)) throw Error("会话写入请求号缺失或重复");
            ids.add(f.requestId);
            const op = action === "session_archive" ? action + "/" + String(payload.archived) : action;
            writes.push(node + "/" + op);
          }
          let data: object = {};
          let failed = false;
          const refusal = write && fault.startsWith("reject/") ? fault.slice(7) : "";
          if (!refusal) switch (action) {
            case "session_list": data = { sessions: rows.filter(r => !r.archived || payload.includeArchived) }; break;
            case "harness_config_list":
              data = { harnesses: [{ enabled: false, harnessId: "off" }, { enabled: true, harnessId: "Custom" }] }; break;
            case "session_create": {
              const receipt = { sessionId: "created", generation: "g" as TimelineGenerationToken } satisfies SessionCreatedResult;
              rows.push({ ...initial, ...receipt, title: payload.title,
                harnessId: payload.harnessId, workspacePath: payload.workspacePath });
              data = receipt;
              break;
            }
            case "session_rename":
              if (fault !== "write" || node === "L") {
                rows = rows.map(r => r.sessionId === payload.sessionId ? { ...r, title: payload.title } : r);
              }
              data = { sessionId: payload.sessionId } satisfies SessionMutationAck; break;
            case "session_archive":
              rows = rows.map(r => r.sessionId === payload.sessionId ? { ...r, archived: payload.archived } : r);
              data = payload; break;
            case "session_delete_hard":
              rows = rows.filter(r => r.sessionId !== payload.sessionId);
              data = { sessionId: payload.sessionId, deleted: true }; break;
            case "session_subagents_list": {
              const turn = fault === "older-index" || fault === "mixed-index" ? 4 : 12;
              const completed = { delegationId: "a", subagentSessionId: "child-a", parentSessionId: payload.sessionId,
                parentTurnIndex: turn, parentAnchorSeq: turn + 1, title: "A", status: "completed", hasHistory: false };
              const active = { ...completed, delegationId: "b", subagentSessionId: "child-b", parentTurnIndex: 5,
                parentAnchorSeq: 6, title: "B", status: "running" };
              data = { sessionId: payload.sessionId, generation: "g",
                subagents: fault === "empty-index" ? [] : fault === "mixed-index" ? [completed, active] : [completed] };
              break;
            }
            case "session_history_page": {
              failed = fault === "fail";
              const first = payload.cursorTurn == null;
              data = { sessionId: payload.sessionId, generation: "g", boundarySeq: 20, persistedWatermarkSeq: 20,
                firstTurn: first ? 10 : 0, lastTurn: first ? 19 : 9,
                firstTurnComplete: true, lastTurnComplete: true, nextContinuation: null,
                hasWriteGap: fault === "gap", nextCursorTurn: first ? 9 : null,
                items: Array.from({ length: 10 }, (_, i) => {
                  const n = first ? i + 10 : i;
                  return { itemKey: String(n), turnIndex: n, kind: i === 2 ? "tool_call" : "user_prompt",
                    mergeMode: "replace", isComplete: true,
                    text: i === 2 ? "" : (args.nodeId ?? "L") + n + "<img src=x>" + "X".repeat(120),
                    stamp: { anchorSeq: n + 1, eventSeq: n + 1, generation: "g" } };
                }) };
              break;
            }
            default: throw new Error("unexpected " + action);
          }
          byNode.set(node, rows);
          const reply = (reject = false) => {
            const frame = { type: "command_result", requestId: f.requestId, outcome: failed || reject || refusal
              ? { status: "err", message: "private-marker", category: refusal || "internal_unavailable" }
              : { status: "ok", response: { action, data } } };
            if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
            else emit("server-frame", frame);
          };
          if ((fault === "hold" && ["session_history_page", "session_create"].includes(action)) ||
              (fault === "write" && write) ||
              (fault === "reads" && (action === "harness_config_list" || (action === "session_list" && payload.includeArchived)))) deferred.push(reply);
          else reply();
        },
      },
      manageProbe(mode: string) {
        if (mode === "writes") return writes;
        fault = mode;
        if (mode === "release-old" || mode === "reject-old") {
          if (deferred.length !== 2) throw new Error("应有两笔挂起写入");
          deferred.shift()!(mode === "reject-old");
        }
        if (mode === "release" || mode === "reject") {
          const queue = deferred.splice(0);
          if (!queue.length) throw new Error("没有挂起的请求");
          queue.forEach(reply => reply(mode === "reject"));
        }
        if (mode === "reconnect") emit("remote-node-state", { ...remote, connectionGeneration: 2 });
        if (mode === "disconnect") emit("remote-node-state", { ...remote, status: "disconnected" });
        if (mode === "revoke") emit("remote-node-state", { ...remote, connectionGeneration: 2, grantedScope: "remote_notifier" });
        return commands;
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const pop = page.locator(".node-popover");
  await button("切换节点").click();
  await expect(pop.locator("button.node-pick")).toHaveCount(2);
  await button("切换节点").click();
  const probe = (mode: string) => page.evaluate(m =>
    (window as Window & { manageProbe?: (value: string) => string[] }).manageProbe!(m), mode);
  const enter = async (name: string) => {
    if (!(await pop.isVisible())) await button("切换节点").click();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true }).click();
  };
  const check = async () => {
    expect(errors).toEqual([]);
    expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth && document.body.scrollHeight <= innerHeight)).toBe(true);
  };
  return { button, enter, probe, check };
}

for (const outcome of ["release", "reject"]) {
  test("VSMS-003 同节点重连后交付旧回执 " + outcome, async ({ page }) => {
    const { button, enter, probe, check } = await candidate(page);
    await enter("远端");
    await button("测试对话").click();
    await page.locator(".tree-leaf").filter({ hasText: "测试对话" }).locator(".row-more-btn").click();
    await button("重命名").click();
    await page.getByLabel("会话标题").fill("旧操作");
    await probe("write");
    await button("确认重命名").click();
    await expect(button("提交中…")).toBeVisible();
    await probe("disconnect");
    await expect(page.getByRole("alert")).toContainText("操作结果未知");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await probe("reconnect");
    await enter("远端");
    await button("测试对话").click();
    await page.locator(".tree-leaf").filter({ hasText: "测试对话" }).locator(".row-more-btn").click();
    await button("重命名").click();
    const field = page.getByLabel("会话标题");
    await field.fill("新连接草稿");
    const calls = await probe(outcome);
    expect(calls.filter(action => action === "session_rename")).toHaveLength(1);
    await expect(field).toHaveValue("新连接草稿");
    await button("取消").click();
    await expect(button("测试对话")).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.getByText("会话已重命名")).toHaveCount(0);
    await check();
  });
}

async function lifecycleDialog(page: Page, kind: string) {
  const context = await candidate(page);
  const { button, enter } = context;
  const more = async (name: string) => {
    await page.locator(".tree-leaf").filter({ hasText: "测试对话" }).locator(".row-more-btn").click();
    await page.locator(".session-popover").getByRole("button", { name, exact: true }).click();
  };
  await enter("远端");
  await more(kind === "恢复" ? "归档" : kind);
  if (kind === "恢复") {
    await button("确认归档会话").click();
    await expect(button("测试对话")).toHaveCount(0);
    await button("归档").click();
    await button("测试对话").click();
    await button("恢复会话").click();
  }
  return { ...context, more, confirm: button(kind === "彻底删除" ? "确认彻底删除" : "确认" + kind + "会话") };
}

for (const kind of ["归档", "恢复", "彻底删除"]) {
  for (const [category, reason] of [
    ["unauthorized", "权限不足"], ["invalid_request", "请求无效"],
    ["capability_unsupported", "不支持"], ["internal_unavailable", "结果未知"],
  ] as const) {
    test("IVW-003/VSMS-003 " + kind + " 拒绝原因与未确认 " + category, async ({ page }) => {
      const { probe, confirm, check } = await lifecycleDialog(page, kind);
      await probe("reject/" + category);
      await confirm.click();
      const alert = page.getByRole("alert").filter({ hasText: "核对" }).first();
      await expect(alert).toBeVisible();
      await expect(alert).toContainText(category === "internal_unavailable" ? "结果未知" : "拒绝");
      expect(await alert.innerText()).toContain(reason);
      expect(await alert.ariaSnapshot()).toContain(reason);
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(page.locator(".side-status, .side-alert, .detail-warning")
        .filter({ hasText: /会话已(归档|恢复|删除)/ })).toHaveCount(0);
      await expect(page.locator("body")).not.toContainText("private-marker");
      expect(await page.locator("body").ariaSnapshot()).not.toContain("private-marker");
      expect(await probe("writes")).toEqual(kind === "恢复" ? ["R/session_archive/true", "R/session_archive/false"]
        : [kind === "归档" ? "R/session_archive/true" : "R/session_delete_hard"]);
      await check();
    });
  }

  for (const outcome of ["release-old", "reject-old"]) {
    test("IVW-003/VSMS-003 " + kind + "派发后断连 " + outcome, async ({ page }) => {
      const { button, enter, probe, check, more, confirm } = await lifecycleDialog(page, kind);
      await probe("write");
      await confirm.click();
      await expect(button("提交中…")).toBeVisible();
      const sent = kind === "恢复" ? ["R/session_archive/true", "R/session_archive/false"]
        : [kind === "归档" ? "R/session_archive/true" : "R/session_delete_hard"];
      await expect.poll(() => probe("writes")).toEqual(sent);
      await probe("disconnect");
      await expect(page.getByRole("alert")).toContainText("操作结果未知");
      await expect(page.getByRole("dialog")).toHaveCount(0);

      await probe("reconnect");
      await enter("本机");
      await more("重命名");
      const field = page.getByLabel("会话标题");
      await field.fill("本机新名");
      await probe("write");
      await button("确认重命名").click();
      await expect(button("提交中…")).toBeVisible();
      const expected = [...sent, "L/session_rename"];
      await expect.poll(() => probe("writes")).toEqual(expected);
      await probe(outcome);
      await expect(field).toHaveValue("本机新名");
      await expect(button("提交中…")).toBeVisible();
      await expect(page.getByRole("alert")).toHaveCount(0);
      await expect(page.getByText(/会话已(归档|恢复|删除)/)).toHaveCount(0);
      await probe("release");
      await expect(button("本机新名")).toBeVisible();
      expect(await probe("writes")).toEqual(expected);
      await check();
    });
  }
}

test("VSMS-003 取消配置和切换节点后交付旧归档列表", async ({ page }) => {
  const { button, enter, probe } = await candidate(page);
  await enter("远端");
  await probe("reads");
  await button("新建会话").click();
  await expect(page.getByText("正在读取配置…")).toBeVisible();
  await button("取消").click();
  await button("归档").click();
  await expect(page.getByText("正在读取列表…")).toBeVisible();
  await enter("本机");
  await probe("");
  await button("新建会话").click();
  await page.getByLabel("工作目录").fill("/new");
  await probe("reject");
  await expect(page.getByLabel("工作目录")).toHaveValue("/new");
  await expect(button("Custom")).toBeVisible();
  await button("取消").click();
  await expect(button("测试对话")).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("VSMS-007 VI-094 首屏外的子代理计数随历史索引重读更新", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const { button, enter, probe, check } = await candidate(page);
  await enter("本机");
  await probe("older-index");
  await button("测试对话").click();
  const rail = button("子代理");
  const badge = rail.locator(".rail-run-badge");
  const reread = async (mode: string) => {
    await probe(mode);
    await button("工作区详情").click();
    await button("重新读取").click();
    await page.keyboard.press("Escape");
  };
  // 父委派在第 4、5 轮，当前页只有 10…19 轮。无需上翻、跟随或等待新事件。
  await expect(rail).toHaveAttribute("data-rail-tip", "子代理（共 1 个）");
  await expect(badge).toHaveText("1");
  await rail.click();
  await expect(page.locator(".agent-browser button.agent")).toHaveCount(1);
  await expect(button("A · completed")).toBeVisible();
  await rail.click();
  await reread("empty-index");
  await expect(rail).toHaveAttribute("data-rail-tip", "子代理（共 0 个）");
  await expect(badge).toHaveCount(0);
  await reread("mixed-index");
  await expect(rail).toHaveAttribute("data-rail-tip", "子代理（1 个运行中，共 2 个）");
  await expect(badge).toHaveText("1");
  await rail.click();
  await expect(page.locator(".agent-browser button.agent")).toHaveCount(2);
  await expect(button("B · running")).toBeVisible();
  const commands = await probe("");
  expect(commands.filter(cmd => cmd === "session_subagents_list")).toHaveLength(3);
  expect(commands.filter(cmd => cmd === "session_history_page")).toHaveLength(3);
  await check();
});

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
    const rowMore = (title: string) => page.locator(".tree-leaf").filter({ hasText: title }).locator(".row-more-btn");
    await rowMore("新增").click();
    await button("重命名").click();
    await page.getByLabel("会话标题").fill("修改后");
    await button("确认重命名").click();
    for (const label of ["归档", "彻底删除"]) {
      const moreBtn = rowMore("修改后");
      await moreBtn.click();
      await page.locator(".session-popover").getByRole("button", { name: label, exact: true }).click();
      await expect(dialog).toContainText("修改后");
      if (label === "彻底删除") await expect(dialog).toContainText("不可撤销");
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
      await expect(moreBtn).toBeFocused();
      await moreBtn.click();
      await page.locator(".session-popover").getByRole("button", { name: label, exact: true }).click();
      await button(label === "归档" ? "确认归档会话" : "确认彻底删除").click();
      await expect(button("修改后")).toHaveCount(0);
      if (label === "归档") {
        await button("归档").click();
        await button("修改后").click();
        await button("恢复会话").click();
        await button("确认恢复会话").click();
      }
    }
    await check();
    await enter("远端");
    await button("测试对话").click();
    if (width === 390) await button("返回列表").click();
    await rowMore("测试对话").click();
    await page.locator(".session-popover").getByRole("button", { name: "彻底删除", exact: true }).click();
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
    if (width === 1280) {
      await expect(button("子代理")).toHaveAttribute("data-rail-tip", "子代理（共 1 个）");
    }
    await button("工作区详情").click();
    await expect(page.getByRole("dialog", { name: "工作区详情" })).toContainText("历史快照");
    await page.keyboard.press("Escape");
    await expect(page.getByText("工具调用")).toBeVisible();
    await expect(page.locator("img")).toHaveCount(0);
    const first = page.locator("article").filter({ hasText: "L10<img" });
    const reader = page.getByLabel("消息时间线", { exact: true });
    // 新打开的快照先显示末轮。先完成用户滚动，避免把点击时的自动滚动算作历史前插偏移。
    await expect(page.locator("article").filter({ hasText: "L19<img" })).toBeInViewport();
    await expect(first).not.toBeInViewport();
    await reader.hover();
    await page.mouse.wheel(0, -(await reader.evaluate(el => el.scrollHeight)));
    await expect.poll(() => reader.evaluate(el => el.scrollTop)).toBeLessThan(1);
    await expect(button("加载更早消息")).toBeInViewport({ ratio: 1 });
    await expect(first).toBeInViewport();
    const y = (await first.boundingBox())!.y;
    await button("加载更早消息").click();
    await expect(page.locator("article")).toHaveCount(20);
    expect(Math.abs((await first.boundingBox())!.y - y)).toBeLessThan(2);
    await expect(first).toBeInViewport();
    await probe("fail");
    await button("工作区详情").click();
    await button("重新读取").click();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("alert")).toContainText("读取失败");
    await probe("");
    await button("重新读取").click();
    await expect(first).toBeVisible();
    await check();
    await probe("hold");
    await button("工作区详情").click();
    await button("重新读取").click();
    await page.keyboard.press("Escape");
    await button("返回列表").click();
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
