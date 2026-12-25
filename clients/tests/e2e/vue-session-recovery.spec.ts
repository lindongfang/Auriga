import { expect, test, type Page } from "@playwright/test";
import { markdown, observeDisplay, sample } from "../support/display-boundary";
import { gateItems } from "../support/gate-data";

type Action = "ended" | "otherUnsupported" | "temporary" | "tos" | "quota" | "auth" | "unsafe" | "holdSuccess" | "hold" | "release" | "lost" | "offline" | "online" | "activeDisconnect" | "deleteSession" | "inspect";
type Request = { sessionId?: string; text?: string; attachmentBlobIds?: string[]; title?: string; harnessId?: string;
  workspacePath?: string; blobId?: string; approvalId?: string };
type Observed = { calls: string[]; prompts: { node: string; payload: Request }[]; created: Request[];
  decisions: { node: string; payload: Request }[]; files: string[];
  uploads: string[]; watches: string[]; follows: string[]; retries: number };
type Update = { anchor: number; delta: object };

// 只替代桌面命令和订阅对端，浏览器通过工作台真实编辑框发送。独立核对原生实收。
async function prepare(page: Page, scenario: "recovery" | "display" | "background" = "recovery") {
  const errors: string[] = [];
  page.on("pageerror", () => errors.push("page"));
  page.on("console", m => { if (m.type() === "error" || m.text().includes("private-marker")) errors.push("console"); });
  const initial = scenario === "background" ? "同名会话" : "本机旧会话";
  await page.addInitScript(({ display, background, initial }) => {
    const handlers = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => handlers.get(listeners.get("auriga://" + name)!)!({ payload });
    const local = { nodeId: "L", connected: true, grantedScope: "local_owner", protocolVersion: 1,
      productVersion: "0.1.0", acceptedFeatures: [] };
    const remote = { nodeId: "R", label: "远端", connectionGeneration: 1, grantedScope: "remote_client",
      status: "connected", acceptedFeatures: [], protocolVersion: 1, productVersion: "0.1.0" };
    const base = { generation: "g", workspacePath: "/sample", isRunning: false, harnessId: "Custom", archived: false };
    const old = { ...base, sessionId: "same", title: initial, capabilities: { supportsNativeResume: true } };
    const localRows = [{ ...old, isRunning: background }, { ...old, sessionId: "other", title: "本机另一会话" }];
    const remoteRows = [{ ...base, sessionId: "same", title: background ? initial : "远端同号会话" }];
    let created: (typeof base & { sessionId: string; title: string }) | undefined;
    const log: Observed = { calls: [], prompts: [], decisions: [], files: [], uploads: [], created: [], watches: [], follows: [], retries: 0 };
    const calls: { nodeId: string; action: string; payload: Request }[] = [];
    let next: Action = "inspect";
    let release: (() => void) | undefined;
    let stream = "", seq = 1;
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      displayCalls: () => calls,
      backgroundUpdate({ anchor, delta }: Update) {
        if (!stream) throw Error("本机原会话未订阅");
        emit("server-frame", { type: "stream_delta", subscriptionId: stream, frame: {
          streamId: "same", mergeMode: anchor === 1 ? "append" : "replace",
          stamp: { generation: "g", eventSeq: ++seq, anchorSeq: anchor },
          delta: { turnIndex: 1, itemKey: anchor === 1 ? "history" : "gate-" + anchor, ...delta },
        } });
      },
      recoveryTest(mode: Action) {
        if (mode === "offline") emit("remote-node-state", { ...remote, status: "disconnected", disconnectCategory: "network_unreachable" });
        if (mode === "activeDisconnect") emit("remote-node-state", { ...remote, status: "disconnected", grantedScope: null, disconnectCategory: "auth_rejected" });
        if (mode === "deleteSession") {
          remoteRows.splice(0, remoteRows.length);
          emit("remote-node-state", { ...remote, connectionGeneration: 2 });
        }
        if (mode === "online") emit("remote-node-state", { ...remote, connectionGeneration: 2 });
        if (mode === "lost") emit("host-disconnected", "private-marker");
        if (mode === "release") {
          if (!release) throw new Error("未捕获旧请求");
          release();
          release = undefined;
        }
        if (["ended", "otherUnsupported", "temporary", "tos", "quota", "auth", "unsafe", "holdSuccess", "hold"].includes(mode)) next = mode;
        return log;
      },
      __TAURI_INTERNALS__: {
        transformCallback(fn: (event: unknown) => void) { handlers.set(handlers.size + 1, fn); return handlers.size; },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number;
          frame: { type: string; requestId: string; subscriptionId: string; command: { action: string; payload: Request };
            target: { kind: string; topic: string; streamId: string } } }, opts?: { headers: Record<string, string> }) {
          if (cmd === "plugin:event|listen") { listeners.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten" || cmd === "desktop_probe_remote_connections") return;
          if (cmd === "desktop_bootstrap_state") return local;
          if (cmd === "desktop_remote_nodes_list") return [remote];
          if (cmd === "desktop_reconnect_host") {
            if (++log.retries === 1) throw new Error("private-marker");
            return local;
          }
          if (cmd === "desktop_stage_ephemeral_blob") {
            const blobId = opts!.headers["x-auriga-blob-id"]!;
            const targetNode = opts!.headers["x-auriga-node-id"];
            if (!(args instanceof Uint8Array) || !["L", "R"].includes(targetNode ?? "") || !blobId) throw Error();
            log.uploads.push(blobId);
            return { blobId, isEphemeral: true, byteLen: args.byteLength };
          }
          const f = args.frame;
          const node = args.nodeId ?? "L";
          if (f.type === "subscribe") {
            if (f.target.kind === "watch") log.watches.push(node + "/" + f.target.topic);
            if (f.target.kind === "cursor_stream") {
              log.follows.push(node + "/" + f.target.streamId);
              if (node === "L" && f.target.streamId === "same") stream = f.subscriptionId;
            }
            return;
          }
          if (f.type === "unsubscribe") {
            if (node === "L" && f.subscriptionId === stream) stream = "";
            return;
          }
          if (f.type !== "command") throw Error("意外控制帧");
          const { action, payload } = f.command;
          log.calls.push(action);
          if (display) calls.push({ nodeId: node, action, payload });
          const reply = (data: object, category?: string, message?: string) => {
            const frame = { type: "command_result", requestId: f.requestId, outcome: category
              ? { status: "err", category, message } : { status: "ok", response: { action, data } } };
            if (args.nodeId) emit("remote-server-frame", { nodeId: node, connectionGeneration: args.connectionGeneration, frame });
            else emit("server-frame", frame);
          };
          const { sessionId } = payload;
          const live = background && node === "L" && sessionId === "same";
          switch (action) {
            case "session_list": return reply({ sessions: args.nodeId ? remoteRows : created ? [...localRows, created] : localRows });
            case "session_subagents_list": return reply({ sessionId, generation: "g", subagents: [] });
            case "session_history_page": return reply({ sessionId, generation: "g", firstTurn: 1, lastTurn: 1,
              firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null,
              boundarySeq: 1, persistedWatermarkSeq: 1, hasWriteGap: false,
              items: [{ kind: display || background ? "assistant_message" : "user_prompt", mergeMode: "replace",
                text: "历史-" + node + "-" + sessionId + (display && !args.nodeId ? " " + display.markdown : "") +
                  (background && !live ? "\n阅读位置".repeat(48) : ""),
                itemKey: "history", turnIndex: 1, isComplete: !live, stamp: { generation: "g", anchorSeq: 1, eventSeq: 1 } }] });
            case "harness_config_list": return reply({ harnesses: [{ harnessId: "Custom", enabled: true, capabilities: { supportsExternalSessions: true, supportsExternalPreview: true } }] });
            case "external_sessions_list": return reply({ sessions: [{ workspacePath: "/sample", harnessId: "Custom", nativeSessionId: "ext-1", title: "ExternalReadOnly" }] });
            case "external_session_preview": return reply({ nativeSessionId: "ext-1", truncated: false, items: [{ kind: "user_prompt", text: "ext-only-preview" }] });
            case "blob_lease_release": return reply({ accepted: true });
            case "session_delete_hard": return reply({ sessionId, deleted: true });
            case "session_create":
              log.created.push(payload);
              created = { ...base, sessionId: "new", title: payload.title! };
              return reply({ sessionId: "new", generation: "g" });
            case "workspace_files_list":
              log.files.push(node + "/" + sessionId);
              return reply({ sessionId, files: [{ path: "draft.ts" }], truncated: false });
            case "approval_decide":
              log.decisions.push({ node, payload });
              return reply({ sessionId, approvalId: payload.approvalId, applied: true });
            case "workspace_read_file": return reply({ sessionId, path: "draft.ts", isBinary: false, exceedsSizeLimit: false,
              content: "const local = 1;", baseContent: "const local = 0;" });
            case "session_prompt": {
              log.prompts.push({ node, payload });
              const outcome = next;
              next = "inspect";
              if (outcome === "holdSuccess") {
                release = () => reply({ sessionId, runId: "accepted" });
                return;
              }
              if (outcome === "hold") {
                release = () => reply({}, "capability_unsupported", "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。");
                return;
              }
              if (outcome === "ended") return reply({}, "capability_unsupported",
                "当前工具不支持会话恢复，原会话已结束。请新建会话继续使用，历史记录仍可查看。");
              if (outcome === "otherUnsupported") return reply({}, "capability_unsupported", "private-marker-other-cap");
              if (outcome === "temporary") return reply({}, "internal_unavailable", "本次会话恢复失败，请稍后重试原会话。");
              if (outcome === "tos") return reply({}, "harness_tos_restricted", "Harness 触发服务条款或账号限制 (403/ToS)");
              if (outcome === "quota") return reply({}, "harness_quota_exhausted", "Harness 触发配额或速率上限 (429)");
              if (outcome === "auth") return reply({}, "harness_auth_required", "Harness 凭证未认证 (401)");
              if (display && outcome === "unsafe") return reply({}, "internal_unavailable", display.refused);
              if (outcome === "unsafe") return reply({}, "internal_unavailable", "private-marker<img src=x>" + "x".repeat(480));
              return reply({ sessionId, runId: "r" });
            }
            default: throw Error("意外命令 " + action);
          }
        },
      },
    });
  }, { display: scenario === "display" ? { markdown, refused: sample.refused } : null, background: scenario === "background", initial });
  const probe = (mode: Action = "inspect") => page.evaluate(m =>
    (window as typeof window & { recoveryTest(mode: Action): Observed }).recoveryTest(m), mode);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const status = page.locator(".dock-status");
  const input = page.getByRole("textbox", { name: "消息正文", exact: true });
  const list = async () => {
    if (await button("返回列表").isVisible() && !await button("切换节点").isVisible()) await button("返回列表").click();
    await expect(button("切换节点")).toBeVisible();
  };
  const select = async (title: string) => {
    await list();
    await button(title).click();
    await expect(page.locator(".chat-resume-hint")).toBeVisible();
    await expect(input).toBeVisible();
    const articles = page.locator("article");
    await expect(scenario === "background" ? articles.first() : articles).toContainText("历史-");
  };
  const switchNode = async (name: string) => {
    await list();
    await button("切换节点").click();
    await page.locator(".node-popover").getByRole("region", { name, exact: true })
      .getByRole("button", { name, exact: true }).click();
  };
  const check = async () => {
    await expect(page.locator("body")).not.toContainText("private-marker");
    expect(await page.evaluate(() => [document.documentElement, ...document.querySelectorAll(".dock,.dock-status,.modal")]
      .filter(el => el.scrollWidth > el.clientWidth).map(el => el.className))).toEqual([]);
    expect((await probe()).calls.filter(c => !["session_list", "session_history_page", "session_subagents_list",
      "harness_config_list", "session_create", "session_prompt", "workspace_files_list", "workspace_read_file",
      "external_sessions_list", "external_session_preview", "blob_lease_release", "session_delete_hard",
      ...(scenario === "background" ? ["approval_decide"] : [])].includes(c))).toEqual([]);
    expect(errors).toEqual([]);
  };
  await page.goto("/");
  await expect(button(initial)).toBeVisible();
  await select(initial);
  return { probe, button, input, status, list, select, switchNode, check };
}

test("IVS-005 HINTG-016 Vue 本机显示与拒绝回执计数", async ({ page, baseURL }) => {
  const finish = await observeDisplay(page, baseURL);
  const { input, probe, status } = await prepare(page, "display");
  await probe("unsafe");
  await input.fill(sample.draft);
  await input.press("Enter");
  await status.filter({ hasText: "先核对会话记录" }).waitFor();
  await finish("L", "same");
});

for (const width of [1280, 390]) test.describe("会话恢复 " + width, () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test("VPRD-004 三份草稿隔离，后台流和审批不抢焦点或跳转，引用只发给原会话", async ({ page }) => {
    const { input, probe, select, switchNode, list, button, check } = await prepare(page, "background");
    const reader = page.locator(".reader");
    const chip = button("@draft.ts");
    const send = (anchor: number, delta: object) => page.evaluate(change =>
      (window as typeof window & { backgroundUpdate(event: Update): void }).backgroundUpdate(change), { anchor, delta });
    const gate = (anchor: number, status = "pending") => send(anchor, {
      kind: "approval_card", textDelta: "echo " + anchor, isComplete: true,
      approvalCard: { ...gateItems()[0].approvalCard, approvalId: "approval-" + anchor, status,
        ...(status === "approved" ? { selectedOptionId: "id 1" } : {}) },
    });
    const assertForeground = async (history: string, draft: string, anchor: number, textDelta: string) => {
      await expect(reader).toContainText(history);
      await input.fill(draft);
      await expect(input).toBeFocused();
      await reader.evaluate(async el => {
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        el.scrollTop = 120;
      });
      expect(await reader.evaluate(el => el.scrollTop > 0 && el.scrollTop + el.clientHeight < el.scrollHeight)).toBe(true);
      const retained = await input.evaluateHandle(el => {
        const box = el as HTMLTextAreaElement;
        const reader = document.querySelector(".reader")!;
        box.setSelectionRange(1, 4);
        const top = reader.scrollTop;
        let blurred = false;
        box.addEventListener("blur", () => { blurred = true; }, { once: true });
        return async () => {
          await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
          return { focused: !blurred && document.activeElement === box, selection: [box.selectionStart, box.selectionEnd],
            retained: reader.isConnected && top > 0 && top === reader.scrollTop };
        };
      });
      for (const update of [() => send(1, { kind: "assistant_message", textDelta, isComplete: false }), () => gate(anchor)]) {
        await update();
        expect(await retained.evaluate(read => read())).toEqual({ focused: true, selection: [1, 4], retained: true });
        await expect(input).toHaveValue(draft);
        await expect(reader).toContainText(history);
        await expect(reader).not.toContainText("后台输出");
        await expect(page.locator(".notice,.decision")).toHaveCount(0);
      }
      await retained.dispose();
      await check();
    };

    await expect(reader).toContainText("历史-L-same");
    await input.fill("原会话草稿");
    await select("本机另一会话");
    await expect(input).toHaveValue("");
    await input.fill("@");
    await expect(page.locator(".choices button")).toHaveText("draft.ts");
    await input.press("Enter");
    await expect(chip).toBeVisible();
    await assertForeground("历史-L-other", "第二份草稿", 3, "\n**后台输出一**");
    await expect(chip).toBeVisible();
    await list();
    // VSBR-002 规定运行优先于待审。实际待审批数由返回后的时间线核对。
    await expect(button("同名会话")).toContainText("运行中");
    await switchNode("远端");
    await select("同名会话");
    await expect(input).toHaveValue("");
    await expect(chip).toHaveCount(0);
    await assertForeground("历史-R-same", "远端独立草稿", 5,
      "\n后台输出二 <img src=x onerror=alert(1)> [危险](javascript:bad)\n```ts\nconst n = 1");
    await list();
    await expect(button("同名会话")).not.toContainText(/运行中|待审批/);
    await switchNode("本机");
    await expect(button("同名会话")).toContainText("运行中");
    await select("同名会话");
    await expect(input).toHaveValue("原会话草稿");
    await expect(chip).toHaveCount(0);
    await expect(reader.locator("strong")).toHaveText("后台输出一");
    await expect(reader).toContainText("后台输出二 <img");
    await expect(reader.locator("a,img,script,[onerror]")).toHaveCount(0);
    await expect(reader.locator(".tok-kw")).toHaveText("const");
    await expect(reader.locator(".streaming")).toHaveText("输出中…");
    await expect(page.locator(".notice")).toContainText("待审批 2");
    const before = await probe();
    expect(before).toMatchObject({ follows: ["L/same"], files: ["L/other"], decisions: [], prompts: [], uploads: [] });
    expect(before.calls.filter(c => !["session_list", "session_history_page", "session_subagents_list", "workspace_files_list"].includes(c))).toEqual([]);
    const first = reader.locator(".decision").filter({ hasText: "echo 3" });
    const second = reader.locator(".decision").filter({ hasText: "echo 5" });
    await first.getByRole("button", { name: "取消本轮" }).click();
    await expect(first.getByRole("button", { name: "取消本轮" })).toBeDisabled();
    const cancel = { node: "L", payload: { sessionId: "same", approvalId: "approval-3", decision: { outcome: "cancelled" } } };
    expect((await probe()).decisions).toEqual([cancel]);
    await gate(3, "cancelled");
    await expect(first).toContainText("已取消");
    await expect(page.locator(".notice")).toContainText("待审批 1");
    await second.getByRole("button", { name: /允许.*id 1/ }).click();
    await expect(second.getByRole("button", { name: /允许.*id 1/ })).toBeDisabled();
    const approve = { node: "L", payload: { sessionId: "same", approvalId: "approval-5",
      decision: { outcome: "selected", optionId: "id 1" } } };
    expect((await probe()).decisions).toEqual([cancel, approve]);
    await gate(5, "approved");
    await expect(second).toContainText("已裁决 · 允许");
    await expect(page.locator(".notice,.decision button")).toHaveCount(0);
    await select("本机另一会话");
    await expect(input).toHaveValue("第二份草稿");
    await expect(chip).toBeVisible();
    await button("发送").click();
    await expect(input).toHaveValue("");
    await expect(chip).toHaveCount(0);
    await select("同名会话");
    await expect(input).toHaveValue("原会话草稿");
    await switchNode("远端");
    await select("同名会话");
    await expect(reader).toContainText("历史-R-same");
    await expect(reader).not.toContainText("后台输出");
    await expect(page.locator(".notice,.decision")).toHaveCount(0);
    await expect(input).toHaveValue("远端独立草稿");
    const after = await probe();
    expect(after.prompts).toEqual([{ node: "L", payload: { sessionId: "other",
      text: "[引用工作区文件: @draft.ts]\n\n第二份草稿", attachmentBlobIds: [] } }]);
    expect(after.decisions).toEqual([cancel, approve]);
    expect(after).toMatchObject({ created: [], uploads: [], files: ["L/other"] });
    await check();
  });

  test("WKBN-052 提交未决时审阅不能改稿，成功后保留待追加问题", async ({ page }) => {
    const { input, probe, button, check } = await prepare(page);
    await page.getByLabel("选择附件").setInputFiles({ name: "sent.txt", mimeType: "text/plain", buffer: Buffer.from("example") });
    const remove = button("sent.txt 移除附件");
    await expect(remove).toBeEnabled();
    await input.fill("已提交的正文");
    await probe("holdSuccess");
    await input.press("Enter");
    await expect(input).not.toBeEditable();
    await expect(remove).toBeDisabled();
    if (width < 640) {
      await button("打开协作区").click();
      await page.locator(".stage").getByRole("button", { name: "文件", exact: true }).click();
    } else await button("文件").click();
    await expect(button("draft.ts")).toBeVisible();
    await expect(button("引用文件 · draft.ts")).toHaveCount(0);
    await button("draft.ts").click();
    await expect(button("引用整份文件")).toBeDisabled();
    await button("新版第 1 行").click();
    await expect(button("引用回对话")).toBeDisabled();
    const question = page.getByLabel("追问问题");
    await question.fill("保留追问");
    await expect(button("追问选区")).toBeDisabled();
    await question.press("Enter");
    await expect(input).toHaveValue("已提交的正文");
    const sent = await probe("release");
    expect(sent.uploads).toHaveLength(1);
    expect(sent.prompts).toEqual([{ node: "L", payload: {
      sessionId: "same", text: "已提交的正文", attachmentBlobIds: sent.uploads,
    } }]);
    await expect(input).toHaveValue("");
    await expect(remove).toHaveCount(0);
    await expect(question).toHaveValue("保留追问");
    await button("追问选区").click();
    await expect(input).toHaveValue("保留追问");
    await expect(input).toBeFocused();
    await expect(button("@draft.ts:L1")).toBeVisible();
    expect((await probe()).prompts).toEqual(sent.prompts);
    await check();
  });

  test("WKBN-052 账号限制、同类别区分与非契约异常分类展示", async ({ page }) => {
    const { input, probe, status, check } = await prepare(page);
    await input.fill("保留文本");
    for (const [mode, expected, forbidden] of [
      ["otherUnsupported", "宿主拒绝", "请新建会话"],
      ["tos", "服务条款或账号限制 (403/ToS)", "请新建会话"],
      ["quota", "配额或速率上限 (429)", "请新建会话"],
      ["auth", "凭证未认证 (401)", "请新建会话"],
    ] as const) {
      await probe(mode);
      await input.press("Enter");
      await expect(status).toContainText(expected);
      await expect(status).not.toContainText(forbidden);
      await expect(status).not.toContainText("private-marker");
      await expect(input).toHaveValue("保留文本");
    }
    await check();
  });

  test("WKBN-053 上下文结束后手动新建，回看旧历史，再核对并重试", async ({ page }) => {
    const { button, probe, select, list, input, status, check } = await prepare(page);
    await expect(page.locator(".chat-resume-hint")).toContainText("支持原生恢复");
    await list();
    await button("新建会话").click();
    await expect(page.getByRole("dialog")).toContainText("空闲回收");
    await check();
    await button("取消").click();
    expect(await probe()).toMatchObject({ created: [], prompts: [] });
    await select("本机旧会话");
    await input.fill("旧草稿");
    await probe("ended");
    await input.press("Enter");
    await expect(status).toContainText("请新建会话");
    await expect(input).toHaveValue("旧草稿");
    await expect(page.locator("article")).toContainText("历史-L-same");
    expect(await probe()).toMatchObject({ created: [], prompts: [{ node: "L", payload: { sessionId: "same", text: "旧草稿" } }] });
    await list();
    await button("新建会话").click();
    await button("Custom").click();
    await page.getByLabel("工作目录", { exact: true }).fill("/sample");
    await page.getByLabel("会话标题", { exact: true }).fill("主动新建");
    await button("确认新建会话").click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await select("主动新建");
    await expect(input).toHaveValue("");
    await expect(status).toBeEmpty();
    await expect(page.locator(".chat-resume-hint")).toContainText("恢复能力未知");
    const afterCreate = await probe();
    expect(afterCreate.created).toEqual([{ harnessId: "Custom", workspacePath: "/sample", title: "主动新建" }]);
    expect(afterCreate.prompts).toHaveLength(1);
    await select("本机旧会话");
    await expect(input).toHaveValue("旧草稿");
    await expect(status).toContainText("请新建会话");
    await select("主动新建");
    await input.fill("手动重试");
    await probe("temporary");
    await input.press("Enter");
    await expect(status).toContainText("本次会话恢复失败，请稍后重试原会话。");
    await expect(status).toContainText("先核对会话记录");
    await expect(input).not.toBeEditable();
    await expect(input).toHaveValue("手动重试");
    await input.press("Enter");
    expect((await probe()).prompts).toHaveLength(2);
    await check();
    await expect(page.locator("article")).toContainText("历史-L-new");
    await button("已核对").click();
    await expect(input).toBeEditable();
    await input.press("Enter");
    await expect(input).toHaveValue("");
    await expect(status).toBeEmpty();
    const final = await probe();
    expect(final.prompts.map(p => [p.node, p.payload.sessionId, p.payload.text])).toEqual([
      ["L", "same", "旧草稿"], ["L", "new", "手动重试"], ["L", "new", "手动重试"],
    ]);
    expect(final.created).toHaveLength(1);
    await check();
  });

  test("WKBN-053 非白名单长错误不露出正文，不自动重发", async ({ page }) => {
    const { input, probe, status, check } = await prepare(page);
    await input.fill("保留草稿");
    await probe("unsafe");
    await input.press("Enter");
    await expect(status).toContainText("先核对会话记录");
    await expect(status.locator("img")).toHaveCount(0);
    await expect(status).not.toContainText("x".repeat(50));
    await expect(input).toHaveValue("保留草稿");
    await expect(input).not.toBeEditable();
    expect(await probe()).toMatchObject({ created: [], prompts: [{ node: "L", payload: { text: "保留草稿" } }] });
    await check();
  });

  test("WKBN-054 本机和远端同号，短暂断开后各自恢复草稿", async ({ page }) => {
    const { switchNode, input, probe, select, button, check } = await prepare(page);
    await input.fill("本机稿");
    await switchNode("远端");
    await select("远端同号会话");
    await expect(input).toHaveValue("");
    await input.fill("远端稿");
    await probe("offline");
    await expect(input).toHaveCount(0);
    await expect(page.locator(".standby-state")).toContainText("已断开");
    await expect(button("发送")).toHaveCount(0);
    await probe("online");
    await select("远端同号会话");
    await expect(input).toHaveValue("远端稿");
    await switchNode("本机");
    await select("本机旧会话");
    await expect(input).toHaveValue("本机稿");
    expect(await probe()).toMatchObject({ created: [], prompts: [], retries: 0 });
    await check();
  });

  test("WKBN-054 未确认的发送只发一次，原订阅重连，旧回执不得覆盖新稿", async ({ page }) => {
    const { button, probe, select, input, status, check } = await prepare(page);
    await button("工作区详情").click();
    await button("跟随").click();
    await page.keyboard.press("Escape");
    await expect.poll(async () => (await probe()).follows).toEqual(["L/same"]);
    await page.getByLabel("选择附件").setInputFiles({ name: "held.txt", mimeType: "text/plain", buffer: Buffer.from("example") });
    const remove = button("held.txt 移除附件");
    await expect(remove).toBeEnabled();
    await input.fill("等待确认");
    await probe("hold");
    await input.press("Enter");
    await expect(input).not.toBeEditable();
    await expect(remove).toBeDisabled();
    await input.press("Enter");
    await select("本机另一会话");
    await input.fill("另一个草稿");
    await select("本机旧会话");
    await expect(input).not.toBeEditable();
    const before = await probe();
    expect(before.uploads).toHaveLength(1);
    expect(before.prompts).toEqual([{ node: "L", payload: { sessionId: "same", text: "等待确认", attachmentBlobIds: before.uploads } }]);
    await probe("lost");
    await expect(input).toHaveCount(0);
    const reconnect = button("重新连接宿主");
    await expect(reconnect).toBeVisible();
    await reconnect.click();
    await expect(page.getByText(/本机重连失败/)).toBeVisible();
    expect((await probe()).retries).toBe(1);
    await reconnect.click();
    await expect(reconnect).toHaveCount(0);
    await expect.poll(async () => (await probe()).follows).toEqual(["L/same", "L/same"]);
    await select("本机旧会话");
    await expect(input).toHaveValue("等待确认");
    await expect(input).not.toBeEditable();
    await expect(status).toContainText("先核对会话记录");
    await expect(remove).toHaveCount(0);
    await expect(page.locator("article")).toContainText("历史-L-same");
    await button("已核对").click();
    await input.fill("重连后的新稿");
    await probe("release");
    await select("本机另一会话");
    await expect(input).toHaveValue("另一个草稿");
    await select("本机旧会话");
    await expect(input).toHaveValue("重连后的新稿");
    await expect(status).toBeEmpty();
    const after = await probe();
    expect(after.retries).toBe(2);
    expect(after.watches.filter(s => s.startsWith("L/"))).toEqual([
      "L/host_status", "L/sessions_summary", "L/host_status", "L/sessions_summary",
    ]);
    expect(after.prompts).toEqual(before.prompts);
    expect(after.created).toEqual([]);
    expect(after.uploads).toEqual(before.uploads);
    expect(after.calls).not.toContain("blob_lease_release");
    await check();
  });

  test("WKBN-054 主动断开不复活附件租约、浏览历史零工具启动且外部只读预览可进退", async ({ page }) => {
    const { switchNode, select, input, probe, button, list, check } = await prepare(page);
    // 1) 远端挂暂存附件后主动断开，重新上线后原草稿与附件租约均不复活
    await switchNode("远端");
    await select("远端同号会话");
    await input.fill("远端主动断开稿");
    await page.getByLabel("选择附件").setInputFiles({ name: "remote-temp.txt", mimeType: "text/plain", buffer: Buffer.from("r") });
    await expect(button("remote-temp.txt 移除附件")).toBeVisible();
    await probe("activeDisconnect");
    await expect(input).toHaveCount(0);
    await probe("online");
    await select("远端同号会话");
    await expect(input).toHaveValue("");
    await expect(button("remote-temp.txt 移除附件")).toHaveCount(0);
    // 2) 切回本机，确认外部只读预览进退同屏组合，无普通会话恢复提示或新增权限入口，浏览历史全程零工具启动
    await switchNode("本机");
    await list();
    await button("目录更多 · /sample").click();
    await button("浏览 / 导入外部会话…").click();
    await button("ExternalReadOnly 只读预览").click();
    await expect(page.getByText("ext-only-preview")).toBeVisible();
    await expect(page.locator(".chat-resume-hint")).toHaveCount(0);
    await button("返回列表").click();
    await select("本机旧会话");
    await expect(page.locator("article")).toContainText("历史-L-same");
    const calls = (await probe()).calls;
    expect(calls.some(c => ["session_prewarm", "harness_reload_env", "session_create"].includes(c))).toBe(false);
    await check();
  });
});
