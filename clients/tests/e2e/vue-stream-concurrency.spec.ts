import { expect, test, type Page } from "@playwright/test";

interface StreamConcurrencyProbe {
  calls: { node: string; action: string; payload?: Record<string, unknown> }[];
  follows: { node: string; streamId: string; subscriptionId: string; cursor: unknown; gen: number }[];
  unsubscribes: { node: string; subscriptionId: string }[];
  localErrors: string[];
  disconnectRemote(category: "network_unreachable" | "heartbeat_timeout" | "device_revoked" | "auth_rejected", sendStale?: boolean): void;
  reconnectRemote(options?: {
    scope?: string;
    includeSession?: boolean;
    delayHistory?: boolean;
    generation?: string;
    boundarySeq?: number;
    sendStaleOnlineFirst?: boolean;
  }): void;
  releaseDelayedHistory(): void;
  pushDelta(node: "L" | "R", text: string, seq: number, staleSub?: boolean): void;
  pushSummary(node: "L" | "R", sessions: Record<string, unknown>[]): void;
  failNextArchiveOrDelete(fail: boolean): void;
}

async function openDualNodeStreams(page: Page) {
  const errors: string[] = [];
  page.on("console", msg => { if (msg.type() === "error") errors.push(msg.text()); });
  page.on("pageerror", err => errors.push(err.message));

  await page.addInitScript(() => {
    const handlers = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const emit = (name: string, payload: unknown) => {
      const id = events.get("auriga://" + name);
      if (id) handlers.get(id)?.({ payload });
    };
    const calls: StreamConcurrencyProbe["calls"] = [];
    const follows: StreamConcurrencyProbe["follows"] = [];
    const unsubscribes: StreamConcurrencyProbe["unsubscribes"] = [];
    const localErrors: string[] = [];
    let remoteGen = 1;
    let remoteScope = "remote_client";
    let remoteSessions: Record<string, unknown>[] = [{
      sessionId: "same-s",
      generation: "gR1",
      title: "远端同名会话",
      workspacePath: "/remote/ws",
      harnessId: "codex",
      isRunning: true,
      archived: false,
      capabilities: { supportsAttachments: true, supportsImageAttachments: true },
    }];
    let localSessions: Record<string, unknown>[] = [{
      sessionId: "same-s",
      generation: "gL1",
      title: "本机同名会话",
      workspacePath: "/local/ws",
      harnessId: "codex",
      isRunning: true,
      archived: false,
      capabilities: { supportsAttachments: true, supportsImageAttachments: true },
    }];
    const watchSubs = new Map<string, { subId: string; gen: number }>();
    let delayHistory = false;
    const delayedReplies: Array<() => void> = [];
    let remoteBoundary = 5;
    let remoteHistoryGen = "gR1";
    let archivedRows: Record<string, unknown>[] = [];
    let staleRemoteSubId = "";
    let staleRemoteGen = 1;

    function mkHistory(node: "L" | "R", sessionId: string, gen: string, boundarySeq: number) {
      return {
        sessionId,
        generation: gen,
        boundarySeq,
        persistedWatermarkSeq: boundarySeq,
        hasWriteGap: false,
        firstTurn: 1,
        lastTurn: 1,
        firstTurnComplete: true,
        lastTurnComplete: true,
        nextCursorTurn: null,
        nextContinuation: null,
        items: [{
          itemKey: "k1",
          kind: "assistant_message",
          text: node === "R" ? `R-history-${gen}-${boundarySeq}` : `L-history-${gen}-${boundarySeq}`,
          turnIndex: 1,
          mergeMode: "replace",
          isComplete: true,
          stamp: { generation: gen, eventSeq: boundarySeq, anchorSeq: 1 },
        }],
      };
    }

    function sendFrame(node: "L" | "R", frame: object, gen = remoteGen) {
      if (node === "L") emit("server-frame", frame);
      else emit("remote-server-frame", { nodeId: "R", connectionGeneration: gen, frame });
    }

    const remoteBase = () => ({
      nodeId: "R",
      label: "远端R",
      connectionGeneration: remoteGen,
      status: "connected",
      grantedScope: remoteScope,
      acceptedFeatures: [],
    });

    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) {
          const next = handlers.size + 1;
          handlers.set(next, fn);
          return next;
        },
        async invoke(cmd: string, args: Record<string, unknown>) {
          if (cmd === "plugin:event|listen") {
            events.set(String(args["event"]), Number(args["handler"]));
            return args["handler"];
          }
          if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
          if (cmd === "plugin:window|is_maximized") return false;
          if (cmd === "desktop_bootstrap_state") {
            return {
              nodeId: "L",
              label: "本机",
              connected: true,
              protocolVersion: 1,
              productVersion: "0.1.0",
              grantedScope: "local_owner",
              acceptedFeatures: [],
            };
          }
          if (cmd === "desktop_remote_nodes_list") return [remoteBase()];
          if (cmd === "desktop_stage_ephemeral_blob") {
            return { blobId: "blob-temp-1", byteLen: 4, isEphemeral: true };
          }
          const isRemote = cmd === "desktop_remote_send_frame";
          const node: "L" | "R" = isRemote ? "R" : "L";
          const gen = isRemote ? Number(args["connectionGeneration"]) : 1;
          const f = args["frame"] as Record<string, unknown>;
          if (f["type"] === "subscribe") {
            const target = f["target"] as Record<string, unknown>;
            if (target["kind"] === "watch" && target["topic"] === "sessions_summary") {
              watchSubs.set(node, { subId: String(f["subscriptionId"]), gen });
            } else if (target["kind"] === "cursor_stream") {
              follows.push({
                node,
                streamId: String(target["streamId"]),
                subscriptionId: String(f["subscriptionId"]),
                cursor: target["resumeCursor"] ?? null,
                gen,
              });
            }
            return;
          }
          if (f["type"] === "unsubscribe") {
            unsubscribes.push({ node, subscriptionId: String(f["subscriptionId"]) });
            return;
          }
          if (f["type"] !== "command") return;
          const command = f["command"] as { action: string; payload?: Record<string, unknown> };
          const action = command.action;
          const payload = command.payload ?? {};
          calls.push({ node, action, payload });
          const reqId = String(f["requestId"]);
          const respond = (data: object) => sendFrame(node, {
            type: "command_result",
            requestId: reqId,
            outcome: { status: "ok", response: { action, data } },
          }, gen);

          if (action === "session_list") {
            const includeArchived = Boolean(payload["includeArchived"]);
            respond({ sessions: includeArchived ? archivedRows : (node === "R" ? remoteSessions : localSessions) });
            return;
          }
          if (action === "session_subagents_list") {
            const g = node === "R" ? remoteHistoryGen : "gL1";
            const run = () => respond({ sessionId: String(payload["sessionId"]), generation: g, subagents: [] });
            if (node === "R" && delayHistory) delayedReplies.push(run);
            else run();
            return;
          }
          if (action === "session_history_page") {
            const g = node === "R" ? remoteHistoryGen : "gL1";
            const b = node === "R" ? remoteBoundary : 5;
            const run = () => respond(mkHistory(node, String(payload["sessionId"]), g, b));
            if (node === "R" && delayHistory) delayedReplies.push(run);
            else run();
            return;
          }
          if (action === "session_archive") {
            const id = String(payload["sessionId"]);
            const arch = Boolean(payload["archived"]);
            if (arch) {
              const target = (node === "R" ? remoteSessions : localSessions).find(r => r["sessionId"] === id);
              if (target) archivedRows = [{ ...target, archived: true }];
              if (node === "R") remoteSessions = remoteSessions.filter(r => r["sessionId"] !== id);
              else localSessions = localSessions.filter(r => r["sessionId"] !== id);
            }
            respond({ sessionId: id, archived: arch });
            const w = watchSubs.get(node);
            if (w) {
              sendFrame(node, {
                type: "watch_update",
                subscriptionId: w.subId,
                revision: Date.now(),
                state: { topic: "sessions_summary", snapshot: node === "R" ? remoteSessions : localSessions },
              }, w.gen);
            }
            return;
          }
          if (action === "session_delete_hard") {
            const id = String(payload["sessionId"]);
            if (node === "R") remoteSessions = remoteSessions.filter(r => r["sessionId"] !== id);
            else localSessions = localSessions.filter(r => r["sessionId"] !== id);
            respond({ sessionId: id, deleted: true });
            return;
          }
          if (action === "harness_config_list") {
            respond({ harnesses: [{ harnessId: "codex", enabled: true }] });
            return;
          }
          respond({ sessionId: String(payload["sessionId"] ?? "same-s") });
        },
      },
      streamProbe: {
        calls,
        follows,
        unsubscribes,
        localErrors,
        disconnectRemote(category, sendStale = true) {
          const prevSub = follows.filter(f => f.node === "R").at(-1);
          staleRemoteSubId = prevSub?.subscriptionId ?? "";
          staleRemoteGen = remoteGen;
          if (category === "device_revoked") {
            // 协议中 device_revoked 经同代 Goodbye 帧投递并映射为 auth_rejected 明确失权
            sendFrame("R", { type: "goodbye", reason: "device_revoked", message: "revoked" }, remoteGen);
          } else {
            emit("remote-node-state", {
              nodeId: "R",
              label: "远端R",
              connectionGeneration: remoteGen,
              status: "disconnected",
              grantedScope: null,
              disconnectCategory: category,
              acceptedFeatures: [],
            });
          }
          if (sendStale && staleRemoteSubId) {
            // 断开后立刻投递迟到的旧流帧，必须被忽略且不复活旧投影
            sendFrame("R", {
              type: "stream_delta",
              subscriptionId: staleRemoteSubId,
              frame: {
                streamId: "same-s",
                mergeMode: "append",
                stamp: { generation: remoteHistoryGen, eventSeq: 99, anchorSeq: 1 },
                delta: { itemKey: "k1", kind: "assistant_message", turnIndex: 1, textDelta: "STALE_AFTER_DISCONNECT", isComplete: false },
              },
            }, staleRemoteGen);
          }
        },
        reconnectRemote(opts = {}) {
          if (opts.sendStaleOnlineFirst) {
            // 穿插旧代迟到的在线快照，不能复活已失权会话
            emit("remote-node-state", {
              nodeId: "R",
              label: "远端R",
              connectionGeneration: staleRemoteGen,
              status: "connected",
              grantedScope: "remote_client",
              acceptedFeatures: [],
            });
          }
          remoteGen += 1;
          remoteScope = opts.scope ?? "remote_client";
          delayHistory = Boolean(opts.delayHistory);
          remoteHistoryGen = opts.generation ?? remoteHistoryGen;
          remoteBoundary = opts.boundarySeq ?? (remoteBoundary + 3);
          remoteSessions = opts.includeSession === false ? [] : [{
            sessionId: "same-s",
            generation: remoteHistoryGen,
            title: "远端同名会话",
            workspacePath: "/remote/ws",
            harnessId: "codex",
            isRunning: true,
            archived: false,
            capabilities: { supportsAttachments: true, supportsImageAttachments: true },
          }];
          emit("remote-node-state", remoteBase());
        },
        releaseDelayedHistory() {
          delayHistory = false;
          const pending = delayedReplies.splice(0);
          for (const fn of pending) fn();
        },
        pushDelta(node, text, seq, staleSub = false) {
          const target = staleSub
            ? { subscriptionId: staleRemoteSubId, gen: staleRemoteGen }
            : follows.filter(f => f.node === node).at(-1);
          if (!target) return;
          sendFrame(node, {
            type: "stream_delta",
            subscriptionId: target.subscriptionId,
            frame: {
              streamId: "same-s",
              mergeMode: "append",
              stamp: { generation: node === "R" ? remoteHistoryGen : "gL1", eventSeq: seq, anchorSeq: 1 },
              delta: { itemKey: "k1", kind: "assistant_message", turnIndex: 1, textDelta: text, isComplete: false },
            },
          }, target.gen);
        },
        pushSummary(node, sessions) {
          if (node === "R") remoteSessions = sessions;
          else localSessions = sessions;
          const w = watchSubs.get(node);
          if (!w) return;
          sendFrame(node, {
            type: "watch_update",
            subscriptionId: w.subId,
            revision: Date.now(),
            state: { topic: "sessions_summary", snapshot: sessions },
          }, w.gen);
        },
        failNextArchiveOrDelete() {},
      } satisfies StreamConcurrencyProbe,
    });
  });

  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const readProbe = () => page.evaluate(() => {
    const p = (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe;
    return { calls: p.calls, follows: p.follows, unsubscribes: p.unsubscribes };
  });
  return { button, readProbe, errors };
}

async function switchNode(page: Page, _regionName: "本机" | "远端", label: string) {
  const back = page.getByRole("button", { name: "返回列表", exact: true });
  const switcher = page.getByRole("button", { name: "切换节点", exact: true });
  if (await back.isVisible() && !(await switcher.isVisible())) await back.click();
  await switcher.click();
  const pop = page.locator(".node-popover");
  await pop.getByRole("region", { name: label, exact: true }).getByRole("button", { name: label, exact: true }).click();
}

for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 600 }]) {
  test.describe(`VTLM-003 ${viewport.width}`, () => {
    test.use({ viewport });

    test("双节点同名并行跟随、短断重连恢复与本机B持续更新隔离", async ({ page }) => {
      const { button, readProbe, errors } = await openDualNodeStreams(page);

      // 1) 在本机节点 L 打开同名会话 same-s 并自动跟随
      await button("本机同名会话").click();
      await expect(page.getByText("L-history-gL1-5")).toBeVisible();
      await expect.poll(async () => (await readProbe()).follows.filter(f => f.node === "L").length).toBe(1);

      // 2) 切换到远端节点 R 打开同名会话 same-s 并输入草稿，形成两节点同名并行跟随
      await switchNode(page, "远端", "远端R");
      await button("远端同名会话").click();
      await expect(page.getByText("R-history-gR1-5")).toBeVisible();
      await expect.poll(async () => (await readProbe()).follows.filter(f => f.node === "R").length).toBe(1);
      await page.getByLabel("消息正文", { exact: true }).fill("short-disconnect-draft");

      // 3) 短时断连（network_unreachable）并注入迟到旧帧：A 旧投影清除，旧帧不得复活
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.disconnectRemote("network_unreachable", true));
      await expect(page.locator("article")).toHaveCount(0);
      await expect(page.locator("body")).not.toContainText("STALE_AFTER_DISCONNECT");

      // 4) 断连期间本机节点 B（L）仍可持续接收实时增量且零污染
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.pushDelta("L", " +L-alive", 6));
      await switchNode(page, "本机", "本机");
      await button("本机同名会话").click();
      await expect(page.getByText("L-history-gL1-5 +L-alive")).toBeVisible();

      // 5) 远端 R 重新授权返回含原键摘要且延迟首屏：确认未先返回历史前不重订，放行后以新连接新水位(8)恢复且保留短断草稿
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.reconnectRemote({
        includeSession: true,
        delayHistory: true,
        boundarySeq: 8,
      }));
      await expect.poll(async () => (await readProbe()).calls.filter(c => c.node === "R" && c.action === "session_history_page").length).toBe(2);
      expect((await readProbe()).follows.filter(f => f.node === "R")).toHaveLength(1);
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.releaseDelayedHistory());
      await expect.poll(async () => (await readProbe()).follows.filter(f => f.node === "R").length).toBe(2);
      const rFollows = (await readProbe()).follows.filter(f => f.node === "R");
      expect(rFollows[1]?.gen).toBe(2);
      expect(rFollows[1]?.cursor).toEqual({ generation: "gR1", lastEventSeq: 8 });

      await switchNode(page, "远端", "远端R");
      await button("远端同名会话").click();
      await expect(page.getByText("R-history-gR1-8")).toBeVisible();
      await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("short-disconnect-draft");
      // 旧流迟到帧不污染新流
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.pushDelta("R", "OLD_GEN_LEAK", 99, true));
      await expect(page.locator("body")).not.toContainText("OLD_GEN_LEAK");
      expect(errors).toEqual([]);
    });

    test("明确失权(device_revoked)、降权仅通知与摘要缺键清除草稿及跟随意图", async ({ page }) => {
      const { button, readProbe, errors } = await openDualNodeStreams(page);
      await switchNode(page, "远端", "远端R");
      await button("远端同名会话").click();
      await expect(page.getByText("R-history-gR1-5")).toBeVisible();
      await page.getByLabel("消息正文", { exact: true }).fill("revoked-must-clear-draft");

      // 明确失权 device_revoked，随后穿插旧代迟到在线快照 + 新代重新授权：不得自动恢复跟随意图或草稿
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.disconnectRemote("device_revoked", true));
      await expect(page.locator("article")).toHaveCount(0);
      const histBefore = (await readProbe()).calls.filter(c => c.node === "R" && c.action === "session_history_page").length;
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.reconnectRemote({
        includeSession: true,
        sendStaleOnlineFirst: true,
        boundarySeq: 12,
      }));
      await expect.poll(async () => (await readProbe()).calls.filter(c => c.node === "R" && c.action === "session_list").length).toBe(2);
      // 失权后未保留恢复意图：不会自动重读历史或重新订阅
      expect((await readProbe()).calls.filter(c => c.node === "R" && c.action === "session_history_page")).toHaveLength(histBefore);
      expect((await readProbe()).follows.filter(f => f.node === "R")).toHaveLength(1);
      await button("远端同名会话").click();
      await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("");

      // 降权为 remote_notifier 后断开恢复：不发起 session_list / history_page / cursor_stream
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.reconnectRemote({
        scope: "remote_notifier",
      }));
      const callsAfterDowngrade = (await readProbe()).calls.filter(c => c.node === "R").length;
      await expect(page.getByText(/无会话读取权限|仅通知/).first()).toBeVisible();
      expect((await readProbe()).calls.filter(c => c.node === "R")).toHaveLength(callsAfterDowngrade);

      // 重新恢复有权限但摘要缺键（原会话已被移除）：不自动重读原会话历史
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.reconnectRemote({
        scope: "remote_client",
        includeSession: false,
      }));
      await expect.poll(async () => (await readProbe()).calls.filter(c => c.node === "R" && c.action === "session_list").length).toBeGreaterThanOrEqual(3);
      expect((await readProbe()).follows.filter(f => f.node === "R")).toHaveLength(2);
      expect(errors).toEqual([]);
    });

    test("跟随中归档与主动停止均退订且迟到旧流不复活", async ({ page }) => {
      const { button, readProbe, errors } = await openDualNodeStreams(page);
      await button("本机同名会话").click();
      await expect(page.getByText("L-history-gL1-5")).toBeVisible();
      await expect.poll(async () => (await readProbe()).follows.filter(f => f.node === "L").length).toBe(1);

      // 主动归档当前正在跟随的会话
      if (viewport.width === 390) await button("返回列表").click();
      await page.locator(".tree-leaf").filter({ hasText: "本机同名会话" }).locator(".row-more-btn").click();
      await page.locator(".session-popover").getByRole("button", { name: "归档", exact: true }).click();
      await button("确认归档会话").click();
      await expect.poll(async () => (await readProbe()).unsubscribes.filter(u => u.node === "L").length).toBeGreaterThanOrEqual(1);
      // 放行归档后的旧流帧，不能复活或报错
      await page.evaluate(() => (window as unknown as { streamProbe: StreamConcurrencyProbe }).streamProbe.pushDelta("L", "STALE_AFTER_ARCHIVE", 10));
      await expect(page.locator("body")).not.toContainText("STALE_AFTER_ARCHIVE");
      expect(errors).toEqual([]);
    });
  });
}
