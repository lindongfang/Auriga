// EG-08 真实宿主专属测试：
// - VSMS-004 / VSMS-005 / IVW-009：真实多轮历史分页、写入缺口、跨节点同键冷读、迟到旧页隔离、令牌过期与主动重读
// - VMSG-001：真实宿主 4096 内联 / 4097 引用 / 跨 64 KiB 原文复制、已完成助手消息复制、挂起末段切会话保护与剪贴板拒绝
// - WKBN-003：真实宿主主子结构化消息、外置详情与子代理只读分页
// - WKBN-005：真实宿主共享队列、停止、两图删一转正重开读回与归档/硬删除确认
import { Buffer } from "node:buffer";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { expect } from "@playwright/test";
import { digest, test } from "./bridge.mjs";

const button = (scope, name) => scope.getByRole("button", { name, exact: true });
const timeline = (page, scope = "main") => page.getByLabel(scope === "main" ? "消息时间线" : "子代理对话", { exact: true });

// 两张合法 1x1 PNG（像素不同，确保内容与 SHA-256 区分且通过真实宿主媒体与头校验）
const PNG_REMOVE = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
  "base64",
);
const PNG_KEEP = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYPgPAAEDAQAIicLsAAAAASUVORK5CYII=",
  "base64",
);

test("VSMS-004/VSMS-005/IVW-009 真实宿主 12 轮历史分页、写缺口、跨节点同键冷读、迟到旧页隔离与令牌过期主动重读", async ({ page, host }) => {
  const { workspace, gate } = await host.start;
  host.workspace = workspace;
  host.gate = gate;
  await host.connect();
  const { sessionId, generation } = await host.command("session_create", {
    workspacePath: workspace, harnessId: "codex", title: "multi-page",
  });
  const other = await host.command("session_create", {
    workspacePath: workspace, harnessId: "codex", title: "other-cold",
  });
  host.session = sessionId;
  host.generation = generation;

  // 在真实宿主写入 12 轮独立回合（超出每页 10 轮，构造真实 backward_from_latest 跨页）
  for (let i = 0; i < 12; i++) {
    const text = `real-turn-${String(i).padStart(2, "0")}`;
    await host.command("session_prompt", { sessionId, text, attachmentBlobIds: [] });
    await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
      .sessions.find(s => s.sessionId === sessionId)?.isRunning).toBe(false);
  }
  await host.command("session_prompt", { sessionId: other.sessionId, text: "other-session-only-msg", attachmentBlobIds: [] });
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === other.sessionId)?.isRunning).toBe(false);
  await host.flush();
  await host.wait("disconnected", "disconnect");
  await host.connect();

  // 预配置远端节点 R，其同 sessionId 会话用于验证跨节点同键冷读隔离
  const remote = {
    nodeId: "R", label: "远端", status: "connected", connected: true,
    connectionGeneration: 1, grantedScope: "remote_client", acceptedFeatures: [],
    protocolVersion: 1, productVersion: "0.1.0",
  };
  host.remoteNodes = [remote];
  host.remoteResponder = async (body, nodeId, connectionGeneration) => {
    if (body.type !== "command") return;
    const { action, payload } = body.command;
    const sid = payload?.sessionId ?? sessionId;
    const data = action === "session_list"
      ? { sessions: [{ sessionId: sid, title: "远端同号冷读", workspacePath: "/remote", generation: "g-remote", isRunning: false, harnessId: "codex", archived: false, capabilities: {} }] }
      : action === "session_history_page"
      ? { sessionId: sid, generation: "g-remote", firstTurn: 0, lastTurn: 0, firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, nextContinuation: null, boundarySeq: 1, persistedWatermarkSeq: 1, hasWriteGap: false,
        items: [{ itemKey: "r-0", kind: "user_prompt", turnIndex: 0, text: "remote-cold-only", isComplete: true, mergeMode: "replace", stamp: { generation: "g-remote", anchorSeq: 1, eventSeq: 1 } }] }
      : action === "session_subagents_list" ? { sessionId: sid, generation: "g-remote", subagents: [] }
      : {};
    await host.emit("remote-server-frame", {
      nodeId, connectionGeneration,
      frame: { type: "command_result", requestId: body.requestId, outcome: { status: "ok", response: { action, data } } },
    });
  };

  await host.installPageBindings();
  await page.goto("/");
  await host.openSession("multi-page");

  // 1) 冷开会话首屏：严格只发 backward_from_latest 每页 10 轮且零流订阅/零写入
  await expect(timeline(page)).toContainText("real-turn-11");
  expect(host.subscriptions).toBe(0);
  expect(host.writes()).toEqual([]);
  const firstPage = host.pages.find(p => p.sessionId === sessionId);
  expect(firstPage?.nextCursorTurn).not.toBeNull();

  // 2) 令牌/位置过期（history_restart_required）负例：不静默退回首页，保留已载入内容并可显式点击「重新读取」或继续翻页
  host.holdHistoryPage = frame => frame.outcome?.response?.data?.sessionId === sessionId;
  await button(page, "加载更早消息").click();
  await expect.poll(() => host.heldHistoryPages.length).toBe(1);
  host.holdHistoryPage = undefined;
  await host.releaseHistoryPage(0, { category: "internal_unavailable", message: "history_restart_required" });
  await expect(page.getByRole("alert")).toContainText(/读取失败|重新读取/);
  await expect(timeline(page)).toContainText("real-turn-11");
  await expect(timeline(page)).not.toContainText("real-turn-00");
  // 点击「重新读取」主动重读真实宿主快照，恢复正常后翻页加载全部 12 轮
  const callsBeforeReload = host.calls.filter(c => c.action === "session_history_page").length;
  await button(page, "重新读取").click();
  await expect.poll(() => host.calls.filter(c => c.action === "session_history_page").length).toBe(callsBeforeReload + 1);
  await expect(page.getByRole("alert")).toHaveCount(0);

  // 3) 点击「加载更早消息」直至翻完所有 12 轮且不再请求
  await button(page, "加载更早消息").click();
  await expect(timeline(page)).toContainText("real-turn-00");
  await expect(button(page, "加载更早消息")).toHaveCount(0);
  const pageCalls = host.calls.filter(c => c.action === "session_history_page" && c.payload.sessionId === sessionId);
  expect(pageCalls[0].payload.direction).toBe("backward_from_latest");
  expect(pageCalls[0].payload.turnsPerPage).toBe(10);
  expect(pageCalls.at(-1).payload.cursorTurn).toBe(firstPage.nextCursorTurn);
  expect(host.writes()).toEqual([]);

  // 4) 迟到旧页隔离：挂起 multi-page 主动重读的真实返回，切至同节点另一真实会话 other-cold，放行旧页不得覆盖当前视图
  host.holdHistoryPage = frame => frame.outcome?.response?.data?.sessionId === sessionId;
  await button(page, "工作区详情").click();
  await button(page, "重新读取").click();
  await page.keyboard.press("Escape");
  await expect.poll(() => host.heldHistoryPages.length).toBe(1);
  host.holdHistoryPage = undefined;
  await host.openSession("other-cold");
  await expect(timeline(page)).toContainText("other-session-only-msg");
  await expect(timeline(page)).not.toContainText("real-turn-11");
  await host.releaseHistoryPage(0);
  await expect(timeline(page)).toContainText("other-session-only-msg");
  await expect(timeline(page)).not.toContainText("real-turn-11");

  // 5) 跨节点同 ID 冷读隔离（切换到远端同 sessionId，不混入本机 12 轮历史）
  await button(page, "切换节点").click();
  await page.locator(".node-popover").getByRole("region", { name: "远端", exact: true })
    .getByRole("button", { name: "远端", exact: true }).click();
  await button(page, "远端同号冷读").click();
  await expect(timeline(page)).toContainText("remote-cold-only");
  await expect(timeline(page)).not.toContainText("real-turn-11");

  // 6) 切回本机后向真实宿主注入写入缺口（pause -> prompt -> gap），验证真实宿主 hasWriteGap=true 与前端可读缺口识别
  await button(page, "切换节点").click();
  await page.locator(".node-popover").getByRole("region", { name: "本机", exact: true })
    .getByRole("button", { name: "本机", exact: true }).click();
  host.child.stdin.write("pause\n");
  await host.command("session_prompt", { sessionId, text: "turn-causes-gap", attachmentBlobIds: [] });
  host.child.stdin.write("gap\n");
  await host.flush();
  const gapPage = await host.command("session_history_page", {
    sessionId, generation, turnsPerPage: 10, direction: "backward_from_latest",
  });
  expect(gapPage.hasWriteGap).toBe(true);
  await host.openSession("multi-page");
  await expect(page.getByText(/写入缺口|历史不完整|缺口/)).toBeVisible();
  // 浏览器端浏览与重读全程零额外写入
  expect(host.writes()).toEqual([]);
});

test("VMSG-001 真实宿主 4096 内联、4097 引用、跨 64 KiB 与已完成助手原文复制、挂起切换保护及剪贴板拒绝", async ({ page, host }) => {
  await page.addInitScript(() => {
    let deny = false;
    const writes = [];
    Object.defineProperty(globalThis.navigator, "clipboard", {
      value: {
        writeText: async text => {
          if (deny) throw new Error("clipboard-private-marker");
          writes.push(text);
        },
      },
    });
    Object.assign(globalThis, {
      hostClipboard(mode) {
        if (mode === "deny") deny = true;
        if (mode === "allow") deny = false;
        return writes;
      },
    });
  });

  const inline4096 = "  " + "k".repeat(4092) + "  ";
  expect(Buffer.byteLength(inline4096)).toBe(4096);
  const boundary4097 = "  " + "m".repeat(4090) + "中  ";
  expect(Buffer.byteLength(boundary4097)).toBe(4097);
  const long64k = "  " + "x".repeat(65532) + "海中间标记" + "y".repeat(2000) + "  ";
  expect(Buffer.byteLength(long64k)).toBeGreaterThan(65536);

  await host.seed(inline4096);
  // 再经真实宿主写入一条 4097 字节（单段引用边界）与一条跨 64 KiB 消息，以及一条用于切换隔离的辅助会话
  const sibling = await host.command("session_create", {
    workspacePath: host.workspace, harnessId: "codex", title: "copy-sibling",
  });
  for (const text of [boundary4097, long64k]) {
    await host.command("session_prompt", { sessionId: host.session, text, attachmentBlobIds: [] });
    await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
      .sessions.find(s => s.sessionId === host.session)?.isRunning).toBe(false);
  }
  await host.flush();
  const verifyPage = await host.command("session_history_page", {
    sessionId: host.session, generation: host.generation, turnsPerPage: 10, direction: "backward_from_latest",
  });
  const ref4097 = verifyPage.items.find(i => i.kind === "user_prompt" && i.details?.[0]?.rawBytes === 4097);
  expect(ref4097).toBeTruthy();
  expect(ref4097.details[0].field).toBe("message");
  expect(Buffer.byteLength(ref4097.text)).toBeLessThanOrEqual(1024);
  expect(sibling.sessionId).toBeTruthy();
  await host.reconnect();

  const clip = mode => page.evaluate(m => globalThis.hostClipboard(m), mode);
  // 浏览阶段零详情读取、零剪贴板写入
  expect(host.reads).toHaveLength(0);
  expect(await clip()).toEqual([]);

  const articles = timeline(page).getByRole("article");
  const firstUser = articles.nth(0);
  const firstAssistant = articles.nth(1);
  const user4097 = articles.nth(2);
  const user64k = articles.nth(4);
  const input = page.getByLabel("消息正文", { exact: true });
  await input.fill("preserved-draft-during-copy");

  // 1) 4096 字节内联用户消息复制：零 history_detail 请求，逐字节保真含首尾空格
  await firstUser.hover();
  await button(firstUser, "复制消息").click();
  await expect(firstUser.getByRole("status")).toHaveText("已复制");
  expect(host.reads).toHaveLength(0);
  expect((await clip())[0] === inline4096).toBe(true);

  // 2) 未收到 item/completed 的流式助手消息不得展示已完成消息操作栏（规格：流式助手无已完成消息操作）
  await expect(firstAssistant).toContainText("accepted");
  await expect(button(firstAssistant, "复制消息")).toHaveCount(0);

  // 3) 4097 字节边界用户消息复制：恰好触发 1 次真实 history_detail，逐字节保真（含首尾空白与多字节“中”）
  await user4097.hover();
  await button(user4097, "复制消息").click();
  await expect(user4097.getByRole("status")).toHaveText("已复制");
  expect(host.reads).toHaveLength(1);
  expect(host.reads[0].offset).toBe(0);
  expect(host.reads[0].size).toBe(4097);
  expect((await clip())[1] === boundary4097).toBe(true);

  // 4) 跨 64 KiB 引用消息复制：真实宿主连续返回多段，逐字节保真且不改主输入框草稿
  const readsBefore64k = host.reads.length;
  await user64k.hover();
  await button(user64k, "复制消息").click();
  await expect(user64k.getByRole("status")).toHaveText("已复制");
  expect(host.reads.length - readsBefore64k).toBeGreaterThanOrEqual(2);
  expect((await clip())[2] === long64k).toBe(true);
  await expect(input).toHaveValue("preserved-draft-during-copy");

  // 5) 挂起 64 KiB 末段读取期间切换会话，放行后不得向剪贴板写入
  const clipCountBeforeSwitch = (await clip()).length;
  host.hold = read => read.offset > 0;
  await user64k.hover();
  await button(user64k, "复制消息").click();
  await expect.poll(() => host.held.length).toBe(1);
  host.hold = undefined;
  await host.openSession("copy-sibling");
  await host.release(0);
  expect((await clip()).length).toBe(clipCountBeforeSwitch);

  // 6) 已完成助手消息原文复制（真实宿主通过受控驱动 replace 门闩发出 item/completed，isComplete=true）
  host.signal("replace");
  await host.command("session_prompt", {
    sessionId: sibling.sessionId, text: "browser-transcript-stream", attachmentBlobIds: [],
  });
  await expect.poll(() => existsSync(join(host.gate, "ready-0"))).toBe(true);
  host.signal("go-0");
  await expect.poll(() => existsSync(join(host.gate, "ready-1"))).toBe(true);
  host.signal("go-1");
  await expect.poll(() => existsSync(join(host.gate, "ready-2"))).toBe(true);
  host.signal("go-2");
  await expect.poll(() => existsSync(join(host.gate, "ready-3"))).toBe(true);
  await host.flush();
  await button(page, "工作区详情").click();
  await button(page, "重新读取").click();
  await page.keyboard.press("Escape");
  const completedAssistant = timeline(page).getByRole("article").filter({ hasText: "replacement-main" }).first();
  await expect(completedAssistant).toBeVisible();
  await completedAssistant.hover();
  await button(completedAssistant, "复制消息").click();
  await expect(completedAssistant.getByRole("status")).toHaveText("已复制");
  expect((await clip()).at(-1) === "replacement-main").toBe(true);
  // 放行剩余门闩让辅助会话正常完成
  host.signal("go-3");
  host.signal("go-4");

  // 7) 切回主会话核验原草稿仍在，并测试剪贴板写入拒绝（不泄漏敏感标记）
  await host.openSession("browser");
  await expect(input).toHaveValue("preserved-draft-during-copy");
  await clip("deny");
  await firstUser.hover();
  await button(firstUser, "复制消息").click();
  await expect(firstUser.getByRole("status")).toContainText("复制失败");
  await expect(page.locator("body")).not.toContainText("clipboard-private-marker");
  await expect(input).toHaveValue("preserved-draft-during-copy");
});

test("WKBN-003/WKBN-005 真实宿主主子受控呈现、共享队列、两图删一转正重开读回与归档硬删除确认", async ({ page, host }) => {
  await host.seed("browser-transcript-stream");

  // 1) WKBN-003：验证主子受控呈现与子代理只读视图无独立取消按钮
  await button(page, "子代理").click();
  const panel = page.locator(".agent-browser");
  await expect(panel.locator("button.agent")).toHaveCount(1);
  await panel.locator("button.agent").click();
  await expect(timeline(page, "child")).toBeVisible();
  await expect(page.locator(".stage").getByRole("button", { name: "停止" })).toHaveCount(0);
  await button(page, "关闭协作区").click();

  // 2) WKBN-005 真正独立的双客户端连接并发共享队列竞争与跨客户端临时附件隔离
  const peer = await host.openChannel({
    channel: "wkbn005-peer",
    role: "remote_client",
    deviceId: "wkbn005-peer-client",
  });
  expect(peer.welcome.grantedScope).toBe("remote_client");
  expect(peer.clientId).toBe("device:wkbn005-peer-client");

  // 跨客户端临时附件隔离：peer 暂存的临时附件 default(local:owner) 既读不到(404)也不能释放，peer 断连后自动清理
  const peerBlobId = "00b5000000000001";
  const peerStaged = await peer.stageBlob({ blobId: peerBlobId, mediaType: "image/png", bytes: PNG_REMOVE });
  expect(peerStaged.ownerClientId).toBe("device:wkbn005-peer-client");
  expect((await host.readBlob(peerBlobId)).status).toBe(404);
  expect((await peer.readBlob(peerBlobId)).status).toBe(200);
  expect((await host.commandRaw("blob_lease_release", { blobId: peerBlobId })).status).toBe("err");

  const input = page.getByLabel("消息正文", { exact: true });
  await input.fill("queue-from-window-a");
  // 浏览器主连接（local:owner）与独立远端连接（device:wkbn005-peer-client）并发向同一 SessionActor 入队
  const [, peerQueueAck] = await Promise.all([
    button(page, "排队").click(),
    peer.command("session_prompt", {
      sessionId: host.session, text: "queue-from-peer-client", attachmentBlobIds: [],
    }),
  ]);
  expect(peerQueueAck.sessionId).toBe(host.session);
  await expect(input).toHaveValue("");
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === host.session)?.queuedInputs).toBe(2);
  // 首轮驱动仍挂起，未被双客户端入队抢占
  expect(host.driver()).toEqual([digest("browser-transcript-stream")]);

  // 关闭独立 peer 连接后，确认其未转正临时附件被真实宿主自动清理，且不影响 default 主通道
  await peer.close();
  await expect.poll(async () => (await host.inspectBlobs([peerBlobId]))[0])
    .toMatchObject({ blobId: peerBlobId, existsInDb: false, fileExists: false });

  // 浏览器端点击停止发送真实 session_cancel，释放驱动门闩核对停机与取消
  await button(page, "停止").click();
  for (let i = 0; i <= 4; i++) host.signal("go-" + i);
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === host.session)?.isRunning).toBe(false);
  expect(host.calls.some(c => c.action === "session_cancel" && c.payload.sessionId === host.session)).toBe(true);

  // 3) WKBN-005 同批两张真实 PNG 附件：暂存 -> 删一释放租约 -> 另一张转正 -> 重开会话读回逐字节一致
  await page.getByLabel("选择附件").setInputFiles([
    { name: "img-remove.png", mimeType: "image/png", buffer: PNG_REMOVE },
    { name: "img-keep.png", mimeType: "image/png", buffer: PNG_KEEP },
  ]);
  await expect(button(page, "img-remove.png 移除附件")).toBeVisible();
  await expect(button(page, "img-keep.png 移除附件")).toBeVisible();
  await expect.poll(() => host.stagedBlobs.length).toBe(2);
  const blobRemove = host.stagedBlobs[0].blobId;
  const blobKeep = host.stagedBlobs[1].blobId;
  const beforeRemove = await host.inspectBlobs([blobRemove, blobKeep]);
  expect(beforeRemove).toEqual([
    expect.objectContaining({ blobId: blobRemove, existsInDb: true, isEphemeral: true, refCount: 0, fileExists: true }),
    expect.objectContaining({ blobId: blobKeep, existsInDb: true, isEphemeral: true, refCount: 0, fileExists: true }),
  ]);

  // 移除第一张：触发真实 blob_lease_release，库行与磁盘文件立即清理；第二张不受影响
  await button(page, "img-remove.png 移除附件").click();
  await expect(button(page, "img-remove.png 移除附件")).toHaveCount(0);
  await expect.poll(() => host.calls.filter(c => c.action === "blob_lease_release" && c.payload.blobId === blobRemove).length)
    .toBe(1);
  await expect.poll(async () => (await host.inspectBlobs([blobRemove]))[0])
    .toMatchObject({ blobId: blobRemove, existsInDb: false, fileExists: false });
  expect((await host.inspectBlobs([blobKeep]))[0]).toMatchObject({
    blobId: blobKeep, existsInDb: true, isEphemeral: true, refCount: 0, fileExists: true,
  });

  // 提交第二张图片，验证真实转正（isEphemeral=false, rootSessionId=host.session, refCount>=1, fileExists=true）
  await input.fill("keep-second-image");
  await button(page, "发送").click();
  await expect(input).toHaveValue("");
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === host.session)?.isRunning).toBe(false);
  await host.flush();
  const afterCommit = await host.inspectBlobs([blobRemove, blobKeep]);
  expect(afterCommit[0]).toMatchObject({ blobId: blobRemove, existsInDb: false, fileExists: false });
  expect(afterCommit[1]).toMatchObject({
    blobId: blobKeep,
    existsInDb: true,
    isEphemeral: false,
    rootSessionId: host.session,
    fileExists: true,
  });
  expect(afterCommit[1].refCount).toBeGreaterThanOrEqual(1);

  // 断开重连并重新打开会话后，已转正图片仍可通过真实宿主 read_blob 逐字节读回
  await host.wait("disconnected", "disconnect");
  await host.emit("host-disconnected", { reason: "reopen blob check" });
  await button(page, "重新连接宿主").click();
  await host.openSession("browser");
  const readBack = await host.readBlob(blobKeep);
  expect(readBack.status).toBe(200);
  expect(Buffer.from(readBack.bytesB64, "base64").equals(PNG_KEEP)).toBe(true);

  // 4) WKBN-005 归档会话与彻底删除确认（取消不写、确认仅删除目标会话）
  const extra = await host.command("session_create", {
    workspacePath: host.workspace, harnessId: "codex", title: "to-delete-host",
  });
  await host.command("session_archive", { sessionId: extra.sessionId, archived: true, cleanupWorktree: false });
  await button(page, "归档").click();
  const row = page.locator(".tree-leaf").filter({ hasText: "to-delete-host" });
  await expect(row).toBeVisible();
  await row.locator(".row-more-btn").click();
  await page.locator(".session-popover").getByRole("button", { name: "彻底删除", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "彻底删除" })).toBeVisible();
  // 先取消：零 session_delete_hard 调用，会话仍在
  await button(page, "取消").click();
  expect(host.calls.filter(c => c.action === "session_delete_hard")).toHaveLength(0);
  await expect(row).toBeVisible();
  // 再确认删除：仅删除目标会话，原主会话保持完整
  await row.locator(".row-more-btn").click();
  await page.locator(".session-popover").getByRole("button", { name: "彻底删除", exact: true }).click();
  await button(page, "确认彻底删除").click();
  await expect(row).toHaveCount(0);
  const delCalls = host.calls.filter(c => c.action === "session_delete_hard");
  expect(delCalls).toHaveLength(1);
  expect(delCalls[0].payload.sessionId).toBe(extra.sessionId);
  const remaining = await host.command("session_list", { includeArchived: false });
  expect(remaining.sessions.some(s => s.sessionId === host.session)).toBe(true);
});
