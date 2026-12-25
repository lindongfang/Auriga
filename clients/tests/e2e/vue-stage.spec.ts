import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("stage-marker")) errors.push(e.type()); });
  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    const remote = { nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client",
      connectionGeneration: 1, acceptedFeatures: [] };
    const rows = [
      { sessionId: "a", title: "Atlas", generation: "g", isRunning: true },
      { sessionId: "b", title: "Paper", generation: "g", isRunning: false, pendingApprovals: 1 },
      { sessionId: "c", title: "Cold", generation: "tg1_boot2_0", isRunning: false },
    ];
    const remoteRows = [
      { sessionId: "a", title: "Atlas", generation: "gR", isRunning: false },
      { sessionId: "r-only", title: "RemoteUniqueTitle", generation: "gR", isRunning: true },
    ];
    let generation = "g";
    let watch = "", stream = "", seq = 6, starts = 0;
    const calls: string[] = [];
    const plan = (text: string) => ({ items: [{ id: "t", text, status: "in_progress" }] });
    const items = [
      { kind: "plan_checklist", planChecklist: plan("old") },
      { kind: "plan_checklist", planChecklist: plan("current") },
      { kind: "file_diff", fileDiff: { files: [{ path: "test.ts", preview: "+ note", truncated: true }] } },
      { kind: "user_prompt", text: "<img src=x>stage-marker" },
      { itemKey: "dup-anchor", kind: "assistant_message", text: "anchor-first-body", anchorSeq: 5, eventSeq: 5 },
      { itemKey: "dup-anchor", kind: "assistant_message", text: "anchor-second-body", anchorSeq: 6, eventSeq: 6 },
    ].map((row, i) => ({ itemKey: "k" + i, turnIndex: 1, text: "", mergeMode: "replace", isComplete: true, ...row,
      stamp: { anchorSeq: "anchorSeq" in row ? (row as { anchorSeq: number }).anchorSeq : i + 1, eventSeq: "eventSeq" in row ? (row as { eventSeq: number }).eventSeq : i + 1, generation: "g" } }));
    const deliver = (frame: object) => emit("server-frame", frame);
    Object.assign(window, {
      stageProbe(mode: string) {
        if (mode === "reset") {
          generation = "other";
          deliver({ type: "stream_reset", subscriptionId: stream, generation });
        }
        if (mode === "update-first-anchor") {
          deliver({
            type: "stream_delta",
            subscriptionId: stream,
            frame: {
              streamId: "a",
              mergeMode: "replace",
              stamp: { generation: "g", eventSeq: ++seq, anchorSeq: 5 },
              delta: { itemKey: "dup-anchor", kind: "assistant_message", textDelta: "anchor-first-UPDATED", isComplete: true, turnIndex: 1 },
            },
          });
        }
        if (mode === "generation") deliver({ type: "watch_update", subscriptionId: watch, revision: 2,
          state: { topic: "sessions_summary", snapshot: rows.map(r => ({ ...r, generation: "other" })) } });
        if (mode === "append") {
          for (let n = 0; n < 85; n++) deliver({ type: "stream_delta", subscriptionId: stream, frame: {
            streamId: "a", mergeMode: "append", stamp: { generation: "g", eventSeq: ++seq, anchorSeq: seq },
            delta: { itemKey: "new-" + seq, kind: "assistant_message", textDelta: "reply", isComplete: true, turnIndex: seq },
          } });
        }
        if (mode === "change") deliver({ type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "a", mergeMode: "replace", stamp: { generation: "g", eventSeq: ++seq, anchorSeq: 2 },
          delta: { itemKey: "k1", kind: "plan_checklist", textDelta: null, planChecklist: plan("updated-" + seq),
            isComplete: false, turnIndex: 1 } } });
        return { starts, calls };
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; subscriptionId: string; target: { kind: string }; requestId: string;
            command: { action: string; payload: { sessionId: string } } } }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") {
            starts++;
            return { ...remote, nodeId: "L", grantedScope: "local_owner", connected: true };
          }
          if (cmd === "desktop_remote_nodes_list") return [remote];
          const f = args.frame;
          if (f.type === "subscribe" && !args.nodeId) {
            if (f.target.kind === "watch") watch = f.subscriptionId;
            else stream = f.subscriptionId;
          }
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          calls.push(action);
          const sessionId = payload.sessionId;
          const gen = sessionId === "a" ? generation : (sessionId === "c" ? "tg1_boot1_1" : null);
          const boundarySeq = sessionId === "a" ? seq : (sessionId === "c" ? 1 : 0);
          const coldItems = [{ itemKey: "ck1", turnIndex: 1, text: "", kind: "plan_checklist",
            mergeMode: "replace", isComplete: true, planChecklist: plan("cold-task"),
            stamp: { anchorSeq: 1, eventSeq: 1, generation: "tg1_boot1_1" } }];
          const current = generation === "g" ? items : [
            { itemKey: "k1", text: "", kind: "plan_checklist", planChecklist: plan("replacement"),
              turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { anchorSeq: 2, eventSeq: 2, generation } },
            { itemKey: "k3", text: "fresh-message", kind: "user_prompt",
              turnIndex: 1, mergeMode: "replace", isComplete: true, stamp: { anchorSeq: 4, eventSeq: 4, generation } },
          ];
          const data = action === "session_list" ? { sessions: args.nodeId === "R" ? remoteRows : rows }
            : action === "workspace_files_list" ? { sessionId, files: [], truncated: false }
            : action === "session_history_page" ? { sessionId, generation: gen,
              items: sessionId === "a" ? current : (sessionId === "c" ? coldItems : []),
              boundarySeq, persistedWatermarkSeq: boundarySeq, firstTurn: gen ? 1 : null, lastTurn: gen ? 1 : null,
              firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null, hasWriteGap: false }
            : { sessionId, generation: gen, subagents: sessionId === "a" && generation === "g" ? [
              { delegationId: "child", subagentSessionId: "research", parentSessionId: sessionId, parentTurnIndex: 1,
                title: "Research", status: "running", parentAnchorSeq: 1, hasHistory: false }] : [] };
          const frame = { type: "command_result", requestId: f.requestId, outcome: { status: "ok", response: { action, data } } };
          if (args.nodeId) emit("remote-server-frame", { nodeId: args.nodeId, connectionGeneration: args.connectionGeneration, frame });
          else deliver(frame);
        },
      },
    });
  });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const probe = (mode = "") => page.evaluate(key => (window as typeof window & {
    stageProbe(value: string): { starts: number; calls: string[] }
  }).stageProbe(key), mode);
  const stage = page.getByRole("complementary", { name: "协作区" });
  const show = async () => {
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await button(page.viewportSize()!.width < 640 ? "打开协作区" : "任务").click();
    await expect(stage).toBeVisible();
  };
  return { stage, show, errors, button, probe };
}

test.afterEach(async ({ page }) => {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
    document.documentElement.scrollHeight <= innerHeight)).toBe(true);
});

test("VSTG-001 五区主题、断点与草稿", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const { button, show, stage, errors, probe } = await candidate(page);
  await expect(button("Atlas")).toContainText("运行中");
  await expect(button("Paper")).toContainText("待审批");
  const search = page.getByLabel("搜索当前节点");
  // VSTG-001：远端节点 R 注入同名会话 Atlas 与独有会话 RemoteUniqueTitle，本机搜索绝不跨节点串搜
  await search.fill("RemoteUniqueTitle");
  await expect(page.getByText("没有匹配的会话")).toBeVisible();
  await search.fill("atl");
  await expect(button("Atlas")).toHaveCount(1);
  await expect(button("Paper")).toHaveCount(0);
  await search.press("Escape");
  await expect(button("Paper")).toBeVisible();
  await button("Atlas").click();
  const input = page.getByLabel("消息正文");
  await input.fill("draft");
  const colors = new Set<string>();
  for (const name of ["daylight", "obsidian", "slate"]) {
    colors.add(await page.locator(".sidebar").evaluate(el => getComputedStyle(el).backgroundColor));
    await button("切换主题 · " + name).click();
  }
  expect(colors.size).toBe(3);
  const rightRailBtns = page.getByRole("navigation", { name: "右侧协作导航轨" }).getByRole("button");
  await expect(rightRailBtns).toHaveCount(3);
  expect(await rightRailBtns.evaluateAll(els => els.map(el => el.getAttribute("aria-label")))).toEqual(["文件", "任务", "子代理"]);
  await show();
  for (const name of ["调整会话栏", "调整协作区"]) {
    const divider = page.getByRole("separator", { name });
    const box = (await divider.boundingBox())!;
    const size = await divider.getAttribute("aria-valuenow");
    await page.mouse.move(box.x + .5, box.y + 35);
    await page.mouse.down();
    await page.mouse.move(box.x + 24, box.y + 35);
    await page.mouse.up();
    await expect(divider).not.toHaveAttribute("aria-valuenow", size!);
  }
  for (const width of [1140, 1139, 809, 808, 390]) {
    await page.setViewportSize({ width, height: 600 });
    await expect(page.getByRole("separator", { includeHidden: true })).toHaveCount(Number(width >= 809) + Number(width >= 1140));
    if (width < 1140) await expect(page.locator(".chat")).toHaveAttribute("inert", "");
  }
  await stage.getByRole("button", { name: "关闭协作区" }).press("Escape");
  await button("返回列表").click();
  await button("Atlas").click();
  await show();
  await page.keyboard.press("Escape");
  await expect(button("打开协作区")).toBeFocused();
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(input).toHaveValue("draft");
  expect((await probe()).starts).toBe(1);
  expect(errors).toEqual([]);
});

for (const selected of [false, true]) {
  test(`VSTG-001 VI-060 ${selected ? "会话" : "未选会话"}抽屉阻止键盘操作背景，Esc 恢复入口`, async ({ page }) => {
    await page.setViewportSize({ width: 809, height: 720 });
    const { button, stage, errors } = await candidate(page);
    if (selected) {
      await button("Atlas").click();
      await expect(page.locator(".chat-resume-hint")).toBeVisible();
    }
    const trigger = button("任务");
    await trigger.press("Enter");
    const panel = stage.locator(selected ? ".panel" : ".stage-standby-panel");
    await expect(panel).toBeFocused();
    for (const key of ["Tab", "Shift+Tab"]) {
      await page.keyboard.press(key);
      await expect(panel).toBeFocused();
    }
    await expect(page.locator(".right-rail")).toHaveAttribute("inert", "");
    await page.keyboard.press("Escape");
    await expect(stage).toHaveCount(0);
    await expect(trigger).toBeFocused();
    await trigger.press("Enter");
    await expect(stage).toBeVisible();
    await page.setViewportSize({ width: 1280, height: 800 });
    await expect(trigger).toBeEnabled();
    await trigger.click();
    await expect(stage).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}

test("VSTG-001 VI-060 VI-062 窄窗抽屉键盘循环、相邻页签不挡焦点并还焦", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 720 });
  const { button, stage, errors } = await candidate(page);
  await button("Atlas").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  const trigger = button("打开协作区");
  await trigger.press("Enter");
  const close = stage.getByRole("button", { name: "关闭协作区" });
  await expect(close).toBeFocused();
  await page.keyboard.press("Tab");
  const file = stage.getByRole("button", { name: "文件", exact: true });
  await expect(file).toBeFocused();
  const next = '.stage-compact-tabs .compact-tab-btn:focus-visible + [aria-pressed="true"]';
  await expect(stage.locator(next)).toHaveText("任务");
  await expect(file).toHaveCSS("outline-width", "2px");
  await expect(file).toHaveCSS("outline-offset", "1px");
  await expect(file).toHaveCSS("outline-style", "solid");
  const rect = (await file.boundingBox())!;
  // 半像素位置在高分屏上可正好对齐设备像素，先截取直边再在原图中定位完整的两列 CSS 像素。
  const clip = { x: Math.floor(rect.x + rect.width), y: Math.round(rect.y + rect.height / 2) - 5, width: 4, height: 10 };
  const image = await page.screenshot({ clip, animations: "disabled" });
  const covered = await file.evaluate(async (el, { png, start }) => {
    const bytes = Uint8Array.from(atob(png), c => c.charCodeAt(0));
    const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d")!;
    ctx.drawImage(bitmap, 0, 0);
    const dpr = devicePixelRatio;
    const data = ctx.getImageData(Math.round(start * dpr), 0, 2 * dpr, bitmap.height).data;
    bitmap.close();
    ctx.fillStyle = getComputedStyle(el).outlineColor;
    ctx.fillRect(0, 0, 1, 1);
    const color = ctx.getImageData(0, 0, 1, 1).data;
    return data.every((v, i) => v === color[i % 4]);
  }, { png: image.toString("base64"), start: rect.x + rect.width + 1 - clip.x });
  expect(covered).toBe(true);
  await page.keyboard.press("Shift+Tab");
  await expect(close).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  expect(errors).toEqual([]);
});

test("VSTG-001 未选会话与跨启动冷历史会话均可点击右侧三标签", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const { button, stage, errors } = await candidate(page);
  for (const label of ["文件", "任务", "子代理"]) {
    await button(label).click();
    await expect(stage).toBeVisible();
    await expect(stage).toContainText("尚未选择会话");
  }
  await button("子代理").click();
  await expect(stage).toHaveCount(0);
  await button("Cold").click();
  await expect(page.locator(".chat-resume-hint")).toBeVisible();
  await button("任务").click();
  await expect(stage).toContainText("cold-task");
  await button("文件").click();
  await expect(stage).toContainText("没有匹配的文件");
  await button("子代理").click();
  await expect(stage).toContainText("暂无子代理");
  expect(errors).toEqual([]);
});

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VSTG-002 协作数据随主会话更新", async ({ page }) => {
    const { button, show, stage, errors, probe } = await candidate(page);
    await button("Atlas").click();
    await show();
    await expect(stage).toContainText("current");
    await probe("change");
    await expect(stage).toContainText("updated-7");
    await button("文件").click();
    await stage.getByRole("tab", { name: "变更" }).click();
    await expect(stage).toContainText("预览已截断");
    await stage.locator("summary").click();
    await expect(stage).toContainText("+ note");
    await button("子代理").click();
    await expect(stage).toContainText("Research");
    await button("关闭协作区").click();
    await probe("change");
    await show();
    await expect(stage).toContainText("updated-8");
    await button("关闭协作区").click();
    await button("返回列表").click();
    await button("Paper").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await button(width === 390 ? "打开协作区" : "任务").click();
    await probe("change");
    await expect(stage).toContainText("暂无任务清单");
    expect((await probe()).calls.every(a => ["session_list", "session_history_page", "session_subagents_list", "workspace_files_list"].includes(a))).toBe(true);
    expect(errors).toEqual([]);
  });

  test("VSTG-002/003 流先换代后复用同键", async ({ page }) => {
    const { button, stage, probe, show, errors } = await candidate(page);
    await button("Atlas").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await page.locator("article").filter({ hasText: "stage-marker" }).press("Shift+F10");
    await button("检查消息数据").press("Enter");
    await expect(stage).toContainText("stage-marker");
    await probe("reset");
    await expect(page.getByText("fresh-message", { exact: true })).toBeVisible();
    await expect(stage).toHaveCount(0);
    await probe("generation");
    await show();
    await expect(stage).toContainText("replacement");
    await expect(stage).not.toContainText("current");
    await button("关闭协作区").click();
    await page.locator("article").filter({ hasText: "fresh-message" }).press("Shift+F10");
    await button("检查消息数据").press("Enter");
    await expect(stage).toContainText("fresh-message");
    await expect(stage).not.toContainText("stage-marker");
    expect(errors).toEqual([]);
  });

  test("VSTG-003 来源卸载后返回当前详情", async ({ page }) => {
    const { button, stage, probe } = await candidate(page);
    await button("Atlas").click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    const article = page.locator("article").filter({ hasText: "stage-marker" });
    await article.press("Shift+F10");
    await button("检查消息数据").press("Enter");
    await expect(stage).toBeVisible();
    await probe("append");
    await expect(article).toHaveCount(0);
    await button("关闭协作区").click();
    await expect(page.getByRole("region", { name: "会话详情" })).toBeFocused();
  });

  test("VSTG-003 消息检查安全与还焦", async ({ page }) => {
    const { button, stage, errors, probe } = await candidate(page);
    await button("Atlas").click();
    const article = page.locator("article").filter({ hasText: "stage-marker" });
    await article.click({ button: "right" });
    await button("检查消息数据").press("Escape");
    await expect(article).toBeFocused();
    await article.press("Shift+F10");
    await button("检查消息数据").press("Enter");
    await expect(stage.locator("code")).toContainText("<img src=x>stage-marker");
    await expect(stage).toContainText("未提供完整原始载荷");
    await expect(page.locator("img[src=x]")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(article).toBeFocused();
    await article.click({ button: "right" });
    await button("检查消息数据").click();
    await expect(stage).toBeVisible();
    await probe("generation");
    await expect(stage).toHaveCount(0);
    expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain("stage-marker");
    expect(errors).toEqual([]);
  });

  test("VSTG-003 同代同键异锚双条目：检查第二行时更新第一行不改变选中锚点 JSON", async ({ page }) => {
    const { button, stage, errors, probe } = await candidate(page);
    await button("Atlas").click();
    const secondAnchor = page.locator("article").filter({ hasText: "anchor-second-body" });
    await expect(secondAnchor).toHaveCount(1);
    await secondAnchor.press("Shift+F10");
    await button("检查消息数据").press("Enter");
    const inspector = stage.locator(".inspect-json");
    await expect(inspector).toBeVisible();
    const before = JSON.parse((await inspector.textContent()) ?? "{}");
    expect(before).toMatchObject({ itemKey: "dup-anchor", anchorSeq: 6, text: "anchor-second-body" });

    // 更新同键第一锚点（anchorSeq: 5）：时间线第一行变化，但检查器选中内容仍精确保持第二锚点
    await probe("update-first-anchor");
    await expect(page.getByText("anchor-first-UPDATED", { exact: true })).toBeVisible();
    const after = JSON.parse((await inspector.textContent()) ?? "{}");
    expect(after).toMatchObject({ itemKey: "dup-anchor", anchorSeq: 6, text: "anchor-second-body" });
    expect(await inspector.textContent()).not.toContain("anchor-first-UPDATED");
    expect(errors).toEqual([]);
  });
});
