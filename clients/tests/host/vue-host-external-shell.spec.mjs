// EG-08 真实宿主专属测试：
// - WKBN-007 / WKBN-029 / VEXT-003：真实宿主零自动外部扫描、分页、只读预览退出零写与带正文一次接管
// - WKBN-039 / VPRM-004 / VEXT-001：真实宿主生产根五区装配、分组设置、同宿主四角色真实授权/拒绝/撤权隔离与重连单守护
// - VPRM-004：真实宿主普通会话认领前/后 capability_unsupported、本地中止、迟到拒绝与库盘引用核对
// - VEXT-003：真实宿主外部会话认领前/后 capability_unsupported、已登记正式引用保持与重选接管
import { Buffer } from "node:buffer";
import { expect } from "@playwright/test";
import { digest, test } from "./bridge.mjs";

const button = (scope, name) => scope.getByRole("button", { name, exact: true });
const timeline = page => page.getByLabel("消息时间线", { exact: true });

// 不同内容的合法 1x1 PNG，用于验证多图认领前后与读回字节比对
const PNG_A = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
  "base64",
);
const PNG_B = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYPgPAAEDAQAIicLsAAAAASUVORK5CYII=",
  "base64",
);
const PNG_C = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGBgAAAABQABpfZFQAAAAABJRU5ErkJggg==",
  "base64",
);

test("WKBN-007/WKBN-029/VEXT-003 真实宿主零自动外部扫描、预览退出零写与带正文一次接管", async ({ page, host }) => {
  await host.openCold({ createSession: true, title: "ext-host" });
  const calls = name => host.calls.filter(c => c.action === name);

  // 1) 初启与打开主窗全程零 external_sessions_list 与零驱动启动
  await host.openSession("ext-host");
  expect(calls("external_sessions_list")).toHaveLength(0);
  expect(host.driver()).toEqual([]);

  // 2) 显式进入外部浏览与分页，打开只读预览后 Esc 退出：零落库、零写命令、零驱动回合
  const more = page.getByRole("button", { name: /^目录更多 · / });
  await more.click();
  await button(page, "浏览 / 导入外部会话…").click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await button(page, "加载更多").click();
  await page.getByRole("button", { name: /第二页摘要/ }).click();
  await expect(page.getByText("历史回答", { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(more).toBeFocused();
  expect(calls("external_session_prompt")).toHaveLength(0);
  expect(host.writes()).toEqual([]);
  expect(host.driver()).toEqual([]);
  expect((await host.inspectSession({ nativeSessionId: "ext-thr-2" })).exists).toBe(false);

  // 3) 再次进入只读预览：空白正文禁止发送并接管；补有效正文后一次接管并跟随真实驱动回执
  await more.click();
  await button(page, "浏览 / 导入外部会话…").click();
  await button(page, "加载更多").click();
  await page.getByRole("button", { name: /第二页摘要/ }).click();
  const adoptInput = page.getByLabel("接管消息正文", { exact: true });
  await adoptInput.fill("   ");
  await expect(button(page, "发送并接管")).toBeDisabled();
  const body = "real-host-adopt-message";
  await adoptInput.fill(body);
  await expect(button(page, "发送并接管")).toBeEnabled();
  await button(page, "发送并接管").click();

  await expect(timeline(page).getByText(body, { exact: true })).toBeVisible();
  await expect(timeline(page).getByText("accepted", { exact: true })).toBeVisible();
  expect(calls("external_session_prompt")).toHaveLength(1);
  expect(calls("external_session_prompt")[0].payload.text).toBe(body);
  expect(calls("external_session_prompt")[0].payload).not.toHaveProperty("effort");
  await expect.poll(() => host.driver()).toEqual([digest(body)]);
  const reg = await host.inspectSession({ nativeSessionId: "ext-thr-2" });
  expect(reg.exists).toBe(true);
  expect(reg.harnessId).toBe("codex");
});

test("WKBN-039/VPRM-004 真实宿主生产根五区装配、分组设置、仅通知隔离、重连单守护与明确撤权清稿", async ({ page, host }) => {
  await host.seed("shell-initial");

  // 在同一个真实 HeadlessHost 上打开全部三类非 Owner 真实授权通道（全部经 TrustGate 裁决，零模拟响应）
  const adminCh = await host.openChannel({ channel: "admin", role: "local_admin" });
  const rcCh1 = await host.openChannel({ channel: "rc-1", role: "remote_client", deviceId: "shell-rc-dev" });
  const rnCh = await host.openChannel({ channel: "rn-1", role: "remote_notifier", deviceId: "shell-rn-dev" });
  expect(adminCh.welcome.grantedScope).toBe("local_admin");
  expect(rcCh1.welcome.grantedScope).toBe("remote_client");
  expect(rnCh.welcome.grantedScope).toBe("remote_notifier");

  // 1) 同宿主四角色真实 TrustGate 授权与越权拒绝矩阵（含 WKBN-039 与 VEXT-001）
  expect((await adminCh.commandRaw("host_doctor", {})).status).toBe("ok");
  expect((await adminCh.commandRaw("harness_config_list", {})).status).toBe("ok");
  expect((await adminCh.commandRaw("session_list", { includeArchived: false })).category).toBe("unauthorized");
  expect((await adminCh.commandRaw("external_sessions_list", { workspacePath: host.workspace, harnessId: "codex" })).category).toBe("unauthorized");
  expect((await adminCh.commandRaw("session_prompt", { sessionId: host.session, text: "nope", attachmentBlobIds: [] })).category).toBe("unauthorized");
  await expect(adminCh.stageBlob({ blobId: "00ad000000000001", mediaType: "image/png", bytes: PNG_A }))
    .rejects.toMatchObject({ category: "unauthorized" });
  expect((await adminCh.readBlob("00ad000000000001")).status).toBe(403);

  const rcList = await rcCh1.commandRaw("session_list", { includeArchived: false });
  expect(rcList.status).toBe("ok");
  expect(rcList.response.data.sessions.some(s => s.sessionId === host.session)).toBe(true);
  expect((await rcCh1.commandRaw("external_sessions_list", { workspacePath: host.workspace, harnessId: "codex" })).status).toBe("ok");
  expect((await rcCh1.commandRaw("storage_stats", {})).status).toBe("ok");
  expect((await rcCh1.commandRaw("host_doctor", {})).category).toBe("unauthorized");
  expect((await rcCh1.commandRaw("host_shutdown", {})).category).toBe("unauthorized");
  expect((await rcCh1.commandRaw("harness_config_update", { harnessId: "codex", enabled: false })).category).toBe("unauthorized");

  expect((await rnCh.commandRaw("session_list", { includeArchived: false })).category).toBe("unauthorized");
  expect((await rnCh.commandRaw("external_sessions_list", { workspacePath: host.workspace, harnessId: "codex" })).category).toBe("unauthorized");
  expect((await rnCh.commandRaw("session_prompt", { sessionId: host.session, text: "nope", attachmentBlobIds: [] })).category).toBe("unauthorized");
  expect((await rnCh.commandRaw("storage_stats", {})).category).toBe("unauthorized");
  expect((await rnCh.commandRaw("host_doctor", {})).category).toBe("unauthorized");
  await expect(rnCh.stageBlob({ blobId: "00rn000000000001", mediaType: "image/png", bytes: PNG_A }))
    .rejects.toMatchObject({ category: "unauthorized" });
  expect((await rnCh.readBlob("00rn000000000001")).status).toBe(403);

  // 将真实的同宿主远程通道挂载到前端多节点目录（零模拟响应）
  const rcDesc = host.bindRemoteChannel("R-client", rcCh1, { label: "远端客户", connectionGeneration: 1 });
  const rnDesc = host.bindRemoteChannel("R-noti", rnCh, { label: "仅通知端", connectionGeneration: 1 });
  await host.emit("remote-node-state", rcDesc);
  await host.emit("remote-node-state", rnDesc);

  // 2) 生产根无启动模式弹窗、五区装配完整、设置分组按 local_owner 权限齐全
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByLabel("消息时间线", { exact: true })).toBeVisible();
  await expect(page.getByLabel("消息正文", { exact: true })).toBeVisible();
  await button(page, "设置").click();
  const settings = page.getByRole("dialog");
  await expect(settings).toContainText("外观");
  await expect(settings).toContainText("节点连接");
  await expect(settings).toContainText("存储空间");
  await expect(settings).toContainText("运行诊断");
  await page.keyboard.press("Escape");

  // 3) 仅通知远端节点无会话管理入口且零远程命令；远端真实通道同号会话独立草稿隔离
  const input = page.getByLabel("消息正文", { exact: true });
  await input.fill("local-real-draft");
  await button(page, "切换节点").click();
  const pop = page.locator(".node-popover");
  await expect(pop.getByRole("region", { name: "仅通知端", exact: true })).toContainText("无会话读取权限");
  await expect(pop.getByRole("region", { name: "仅通知端", exact: true }).getByRole("button", { name: "仅通知端", exact: true })).toHaveCount(0);
  await pop.getByRole("region", { name: "远端客户", exact: true }).getByRole("button", { name: "远端客户", exact: true }).click();
  await button(page, "browser").click();
  await expect(input).toHaveValue("");
  await input.fill("remote-revoked-draft");
  // 远端客户在设置中心不可见本机宿主运维入口
  await button(page, "设置").click();
  await expect(page.getByRole("dialog")).not.toContainText("运行诊断");
  await expect(page.getByRole("dialog")).not.toContainText("网关服务");
  await page.keyboard.press("Escape");

  // 4) VPRM-004 真实撤销已配对设备：宿主主动下发真实 Goodbye(device_revoked) 并踢断连接 -> 清除远端草稿 -> 无重配对无法重连 -> 新配对重连不复活旧草稿
  const revoked = await host.revokeDevice("shell-rc-dev");
  expect(revoked.revoked).toBe(true);
  await expect.poll(() => rcCh1.closed).toBe(true);
  expect(rcCh1.frames.some(f => f.type === "goodbye" && f.reason === "device_revoked")).toBe(true);
  await expect(page.locator(".standby-state")).toContainText(/撤销|失权|权限|断开/);

  // 真实 TrustGate 拒绝已撤销设备以 autoPair=false 重连
  await expect(host.openChannel({
    channel: "rc-denied", role: "remote_client", deviceId: "shell-rc-dev", autoPair: false,
  })).rejects.toMatchObject({ category: "unauthorized" });

  // 重新配对并建立新一代真实连接（generation=2）：切回后此前被撤权清除的草稿绝不得复活
  const rcCh2 = await host.openChannel({
    channel: "rc-2", role: "remote_client", deviceId: "shell-rc-dev", autoPair: true,
  });
  const rcDesc2 = host.bindRemoteChannel("R-client", rcCh2, { label: "远端客户", connectionGeneration: 2 });
  await host.emit("remote-node-state", rcDesc2);
  await button(page, "切换节点").click();
  await pop.getByRole("region", { name: "远端客户", exact: true }).getByRole("button", { name: "远端客户", exact: true }).click();
  await button(page, "browser").click();
  await expect(input).toHaveValue("");

  // 5) 切回本机真实会话，断线重连后保留短断草稿，且仅维护唯一一套订阅
  await button(page, "切换节点").click();
  await pop.getByRole("region", { name: "本机", exact: true }).getByRole("button", { name: "本机", exact: true }).click();
  await host.openSession();
  await expect(input).toHaveValue("local-real-draft");
  const subsBefore = host.subscriptions;
  await host.wait("disconnected", "disconnect");
  await host.emit("host-disconnected", { reason: "short network drop" });
  await button(page, "重新连接宿主").click();
  await expect.poll(() => host.subscriptions).toBe(subsBefore + 1);
  await host.openSession();
  await expect(input).toHaveValue("local-real-draft");
  // 仅通知节点全程零远程命令（含零 external_sessions_list）
  expect(host.remoteCalls.filter(c => c.nodeId === "R-noti")).toEqual([]);
  await adminCh.close();
  await rcCh2.close();
  await rnCh.close();
});

test("VPRM-004 真实宿主普通会话认领前/后 capability_unsupported、本地中止、迟到拒绝与库盘引用核对", async ({ page, host }) => {
  await host.openCold({ createSession: true, title: "vprm-main" });
  const second = await host.command("session_create", {
    workspacePath: host.workspace, harnessId: "codex", title: "vprm-other",
  });
  await host.openSession("vprm-main");
  const input = page.getByLabel("消息正文", { exact: true });
  const picker = page.getByLabel("选择附件");
  const dockStatus = page.locator(".dock-status");

  // 1) 派发前本地中止：上传两图，派发前移除其一，核实真实释放租约并清理库行与磁盘
  await picker.setInputFiles([
    { name: "abort-a.png", mimeType: "image/png", buffer: PNG_A },
    { name: "abort-b.png", mimeType: "image/png", buffer: PNG_B },
  ]);
  await expect.poll(() => host.stagedBlobs.length).toBe(2);
  const [abortA, abortB] = host.stagedBlobs.slice(0, 2).map(b => b.blobId);
  await button(page, "abort-a.png 移除附件").click();
  await expect.poll(() => host.calls.filter(c => c.action === "blob_lease_release" && c.payload.blobId === abortA).length).toBe(1);
  await expect.poll(async () => (await host.inspectBlobs([abortA]))[0])
    .toMatchObject({ blobId: abortA, existsInDb: false, fileExists: false });
  await button(page, "abort-b.png 移除附件").click();
  await expect.poll(async () => (await host.inspectBlobs([abortB]))[0])
    .toMatchObject({ blobId: abortB, existsInDb: false, fileExists: false });

  // 2) 认领前（before_claim -> thread/start -32601 -> capability_unsupported）
  await picker.setInputFiles([
    { name: "pre-1.png", mimeType: "image/png", buffer: PNG_A },
    { name: "pre-2.png", mimeType: "image/png", buffer: PNG_B },
  ]);
  await expect.poll(() => host.stagedBlobs.length).toBe(4);
  const [pre1, pre2] = host.stagedBlobs.slice(2, 4).map(b => b.blobId);
  await host.setClaimBarrier({
    id: "vprm-pre", phase: "before_claim", target: { sessionId: host.session }, once: true,
  });
  await input.fill("before-claim-text");
  const releasesBeforePre = host.calls.filter(c => c.action === "blob_lease_release").length;
  await button(page, "发送").click();
  await expect(dockStatus).toContainText(/重新选择|不支持|拒绝/);
  // 客户端：正文保留、两旧附件标“需重新选择”、零自动释放
  await expect(input).toHaveValue("before-claim-text");
  await expect(page.getByRole("button", { name: "预览附件 pre-1.png · 需重新选择", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "预览附件 pre-2.png · 需重新选择", exact: true })).toBeVisible();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(releasesBeforePre);
  // 真实节点库与磁盘：认领前拒绝，两临时行未转正且磁盘仍在
  expect(await host.inspectBlobs([pre1, pre2])).toEqual([
    expect.objectContaining({ blobId: pre1, existsInDb: true, isEphemeral: true, rootSessionId: null, refCount: 0, fileExists: true }),
    expect.objectContaining({ blobId: pre2, existsInDb: true, isEphemeral: true, rootSessionId: null, refCount: 0, fileExists: true }),
  ]);
  // 移除未确认旧附件不得发 blob_lease_release；重选新图后仅传新租约 ID 并成功转正
  await button(page, "pre-1.png 移除附件").click();
  await button(page, "pre-2.png 移除附件").click();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(releasesBeforePre);

  await picker.setInputFiles([{ name: "fresh-ok.png", mimeType: "image/png", buffer: PNG_C }]);
  await expect.poll(() => host.stagedBlobs.length).toBe(5);
  const freshOk = host.stagedBlobs[4].blobId;
  await button(page, "发送").click();
  await expect(input).toHaveValue("");
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === host.session)?.isRunning).toBe(false);
  await host.flush();
  const okPrompt = host.calls.filter(c => c.action === "session_prompt").at(-1);
  expect(okPrompt.payload.attachmentBlobIds).toEqual([freshOk]);
  expect((await host.inspectBlobs([freshOk]))[0]).toMatchObject({
    blobId: freshOk, existsInDb: true, isEphemeral: false, rootSessionId: host.session, refCount: 1, fileExists: true,
  });

  // 3) 认领后（after_claim -> 真实原子转正后 turn/start -32601 -> 相同 capability_unsupported）
  await picker.setInputFiles([
    { name: "post-1.png", mimeType: "image/png", buffer: PNG_A },
    { name: "post-2.png", mimeType: "image/png", buffer: PNG_B },
  ]);
  await expect.poll(() => host.stagedBlobs.length).toBe(7);
  const [post1, post2] = host.stagedBlobs.slice(5, 7).map(b => b.blobId);
  await host.setClaimBarrier({
    id: "vprm-post",
    phase: "after_claim",
    target: { sessionId: host.session, promptContains: "after-claim-text" },
    once: true,
  });
  await input.fill("after-claim-text");
  const releasesBeforePost = host.calls.filter(c => c.action === "blob_lease_release").length;
  await button(page, "发送").click();
  await expect(dockStatus).toContainText(/重新选择|不支持|拒绝/);
  await expect(page.getByRole("button", { name: "预览附件 post-1.png · 需重新选择", exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "预览附件 post-2.png · 需重新选择", exact: true })).toBeVisible();
  await expect(input).toHaveValue("after-claim-text");
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(releasesBeforePost);
  // 真实节点库与磁盘：认领后拒绝，post-1 / post-2 已转正且既有正式引用 freshOk 保持不变
  expect(await host.inspectBlobs([freshOk, post1, post2])).toEqual([
    expect.objectContaining({ blobId: freshOk, existsInDb: true, isEphemeral: false, rootSessionId: host.session, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: post1, existsInDb: true, isEphemeral: false, rootSessionId: host.session, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: post2, existsInDb: true, isEphemeral: false, rootSessionId: host.session, refCount: 1, fileExists: true }),
  ]);
  // 验证真实宿主拒绝释放已转正正式附件
  expect((await host.commandRaw("blob_lease_release", { blobId: post1 })).category).toBe("invalid_request");
  await button(page, "post-1.png 移除附件").click();
  await button(page, "post-2.png 移除附件").click();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(releasesBeforePost);

  // 4) 切会话迟到拒绝：装 holdUntilRelease 屏障 -> 命中后切到第二会话 -> 放行拒绝 -> 新会话零污染，原会话保留文本与需重选
  await picker.setInputFiles([{ name: "late-reject.png", mimeType: "image/png", buffer: PNG_A }]);
  await expect.poll(() => host.stagedBlobs.length).toBe(8);
  const lateBlob = host.stagedBlobs[7].blobId;
  await host.setClaimBarrier({
    id: "vprm-late",
    phase: "after_claim",
    target: { sessionId: host.session, promptContains: "late-reject-text" },
    holdUntilRelease: true,
    once: true,
  });
  await input.fill("late-reject-text");
  await button(page, "发送").click();
  const hit = await host.waitClaimBarrierHit("vprm-late", 10000);
  expect(hit.hit).toBe(true);
  expect(hit.method).toBe("turn/start");
  // 切到第二会话并录入独立草稿，随后放行原会话迟到拒绝
  await host.openSession("vprm-other");
  await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("");
  await page.getByLabel("消息正文", { exact: true }).fill("other-session-clean-draft");
  await host.releaseClaimBarrier("vprm-late");
  await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("other-session-clean-draft");
  // 切回原会话：确认原正文保留、迟到拒绝附件标“需重新选择”、库中正式引用完好
  await host.openSession("vprm-main");
  await expect(page.getByLabel("消息正文", { exact: true })).toHaveValue("late-reject-text");
  await expect(page.getByRole("button", { name: "预览附件 late-reject.png · 需重新选择", exact: true })).toBeVisible();
  expect(await host.inspectBlobs([freshOk, lateBlob])).toEqual([
    expect.objectContaining({ blobId: freshOk, existsInDb: true, isEphemeral: false, rootSessionId: host.session, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: lateBlob, existsInDb: true, isEphemeral: false, rootSessionId: host.session, refCount: 1, fileExists: true }),
  ]);
  expect(second.sessionId).toBeTruthy();
  await host.clearClaimBarriers();
});

async function verifyInitialExternalTakeoverRejection(page, host, phase) {
  await host.openCold({ createSession: true, title: `vext-seed-${phase}` });
  await host.openSession(`vext-seed-${phase}`);

  const more = page.getByRole("button", { name: /^目录更多 · / });
  await more.click();
  await button(page, "浏览 / 导入外部会话…").click();
  await button(page, "加载更多").click();
  await page.getByRole("button", { name: /第二页摘要/ }).click();
  await expect(page.getByText("历史回答", { exact: true })).toBeVisible();

  await page.getByLabel("选择接管附件").setInputFiles([
    { name: "ext-pre-1.png", mimeType: "image/png", buffer: PNG_A },
    { name: "ext-pre-2.png", mimeType: "image/png", buffer: PNG_B },
  ]);
  await expect.poll(() => host.stagedBlobs.length).toBe(2);
  const [extPre1, extPre2] = host.stagedBlobs.slice(0, 2).map(b => b.blobId);

  const barrierId = `vext-initial-${phase}`;
  expect((await host.inspectSession({ nativeSessionId: "ext-thr-2" })).exists).toBe(false);
  await host.setClaimBarrier({
    id: barrierId,
    phase,
    target: { nativeSessionId: "ext-thr-2" },
    holdUntilRelease: true,
    once: true,
  });

  const adoptInput = page.getByLabel("接管消息正文", { exact: true });
  const body = `ext-initial-${phase}-body`;
  await adoptInput.fill(body);
  const relBefore = host.calls.filter(c => c.action === "blob_lease_release").length;
  await button(page, "发送并接管").click();

  // 核实真实屏障命中、方法、external_session_prompt 请求关联与在途库盘状态
  const hit = await host.waitClaimBarrierHit(barrierId, 10_000);
  const firstCalls = host.calls.filter(c => c.action === "external_session_prompt");
  const inflightBlobs = await host.inspectBlobs([extPre1, extPre2]);
  const inflightSession = await host.inspectSession({ nativeSessionId: "ext-thr-2" });
  await host.releaseClaimBarrier(barrierId);

  expect(hit.hit).toBe(true);
  expect(hit.method).toBe(phase === "before_claim" ? "thread/resume" : "turn/start");
  expect(firstCalls).toHaveLength(1);
  expect(firstCalls[0].payload.attachmentBlobIds).toEqual([extPre1, extPre2]);
  for (const blob of inflightBlobs) {
    expect(blob).toMatchObject({
      existsInDb: true,
      isEphemeral: phase === "before_claim",
      refCount: phase === "before_claim" ? 0 : 1,
      fileExists: true,
    });
    if (phase === "after_claim") {
      expect(inflightSession.exists).toBe(true);
      expect(blob.rootSessionId).toBe(inflightSession.sessionId);
    }
  }

  // 按 requestId 精确关联真实拒绝类别 capability_unsupported，并校验界面提示、正文保留与零自动释放
  await expect.poll(
    () => host.events.find(e => e.requestId === firstCalls[0].requestId)?.outcome?.category,
  ).toBe("capability_unsupported");
  await expect(page.locator(".ext-alert").first()).toContainText(/重新选择|拒绝/);
  await expect(adoptInput).toHaveValue(body);
  await expect(button(page, "发送并接管")).toBeDisabled();
  await expect(button(page, "需重新选择 · ext-pre-1.png · 移除")).toBeVisible();
  await expect(button(page, "需重新选择 · ext-pre-2.png · 移除")).toBeVisible();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(relBefore);

  // 真实库与磁盘：认领前保持未转正临时态；认领后首次登记回滚且正式行、引用与文件均清除（记录 pendingGc 不作虚报）
  await host.flush();
  const afterBlobs = await host.inspectBlobs([extPre1, extPre2]);
  const afterSession = await host.inspectSession({ nativeSessionId: "ext-thr-2" });
  expect(afterSession.exists).toBe(false);
  for (const blob of afterBlobs) {
    if (phase === "before_claim") {
      expect(blob).toMatchObject({
        existsInDb: true,
        isEphemeral: true,
        rootSessionId: null,
        refCount: 0,
        fileExists: true,
      });
    } else {
      expect(blob).toMatchObject({
        existsInDb: false,
        refCount: 0,
        fileExists: false,
      });
      expect(typeof blob.pendingGc).toBe("boolean");
    }
  }

  // 移除未确认旧图（零释放）并重选新图完成接管登记，再次提交只携带新租约标识并逐字节读回一致
  await button(page, "需重新选择 · ext-pre-1.png · 移除").click();
  await button(page, "需重新选择 · ext-pre-2.png · 移除").click();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(relBefore);

  await page.getByLabel("选择接管附件").setInputFiles([
    { name: "ext-ok.png", mimeType: "image/png", buffer: PNG_C },
  ]);
  await expect.poll(() => host.stagedBlobs.length).toBe(3);
  const extOk = host.stagedBlobs[2].blobId;
  await expect(button(page, "发送并接管")).toBeEnabled();
  await button(page, "发送并接管").click();

  await expect(timeline(page).getByText(body, { exact: true })).toBeVisible();
  await expect(timeline(page).getByText("accepted", { exact: true })).toBeVisible();
  const adoptCalls = host.calls.filter(c => c.action === "external_session_prompt");
  expect(adoptCalls).toHaveLength(2);
  expect(adoptCalls.at(-1).payload.attachmentBlobIds).toEqual([extOk]);
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(relBefore);

  const regInfo = await host.inspectSession({ nativeSessionId: "ext-thr-2" });
  expect(regInfo.exists).toBe(true);
  const extSid = regInfo.sessionId;
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === extSid)?.isRunning).toBe(false);
  await host.flush();
  expect((await host.inspectBlobs([extOk]))[0]).toMatchObject({
    blobId: extOk,
    existsInDb: true,
    isEphemeral: false,
    rootSessionId: extSid,
    refCount: 1,
    fileExists: true,
  });
  const extOkRead = await host.readBlob(extOk);
  expect(extOkRead.status).toBe(200);
  expect(Buffer.from(extOkRead.bytesB64, "base64").equals(PNG_C)).toBe(true);

  return { extSid, extOk };
}

test("VEXT-003 真实宿主首次外部接管认领后 capability_unsupported、登记回滚与重选提交", async ({ page, host }) => {
  await verifyInitialExternalTakeoverRejection(page, host, "after_claim");
  await host.clearClaimBarriers();
});

test("VEXT-003 真实宿主外部会话认领前/后 capability_unsupported、已登记正式引用保持与重选接管", async ({ page, host }) => {
  // 1) 未登记外部会话（ext-thr-2）首次 external_session_prompt 认领前拒绝（before_claim -> thread/resume -32601）与重选登记
  const { extSid, extOk } = await verifyInitialExternalTakeoverRejection(page, host, "before_claim");

  // 2) 已登记外部会话（newly_registered == false）：退出跟随并安全卸回冷态后，从列表重新冷开该已登记外部会话，
  //    再对照认领前（thread/resume -32601）与认领后（turn/start -32601），既有正式引用 extOk 均完好保留
  const extTitle = (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === extSid)?.title;
  expect(extTitle).toBeTruthy();
  await button(page, "工作区详情").click();
  await button(page, "停止跟随").click();
  await page.keyboard.press("Escape");
  await button(page, "返回列表").click();
  await host.setClaimBarrier({
    id: "vext-reg-pre",
    phase: "before_claim",
    target: { sessionId: extSid },
    unloadBeforeArm: true,
    once: true,
  });
  await host.openSession(extTitle);

  const mainInput = page.getByLabel("消息正文", { exact: true });
  const mainPicker = page.getByLabel("选择附件");

  await mainPicker.setInputFiles([{ name: "reg-pre.png", mimeType: "image/png", buffer: PNG_A }]);
  await expect.poll(() => host.stagedBlobs.length).toBe(4);
  const regPre = host.stagedBlobs[3].blobId;
  await mainInput.fill("reg-ext-before-claim");
  await button(page, "发送").click();
  await expect(page.getByRole("button", { name: "预览附件 reg-pre.png · 需重新选择", exact: true })).toBeVisible();
  expect(await host.inspectBlobs([extOk, regPre])).toEqual([
    expect.objectContaining({ blobId: extOk, existsInDb: true, isEphemeral: false, rootSessionId: extSid, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: regPre, existsInDb: true, isEphemeral: true, rootSessionId: null, refCount: 0, fileExists: true }),
  ]);
  await button(page, "reg-pre.png 移除附件").click();
  // 冷唤醒失败后后端已切至新 SessionActor 代际，显式点击「重新读取」同步最新快照代际后再执行 after_claim
  await button(page, "工作区详情").click();
  await button(page, "重新读取").click();
  await page.keyboard.press("Escape");

  const relBeforeRegPost = host.calls.filter(c => c.action === "blob_lease_release").length;
  await mainPicker.setInputFiles([{ name: "reg-post.png", mimeType: "image/png", buffer: PNG_B }]);
  await expect.poll(() => host.stagedBlobs.length).toBe(5);
  const regPost = host.stagedBlobs[4].blobId;
  await host.setClaimBarrier({
    id: "vext-reg-post",
    phase: "after_claim",
    target: { sessionId: extSid, promptContains: "reg-ext-after-claim" },
    once: true,
  });
  await mainInput.fill("reg-ext-after-claim");
  await button(page, "发送").click();
  await expect(page.getByRole("button", { name: "预览附件 reg-post.png · 需重新选择", exact: true })).toBeVisible();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(relBeforeRegPost);
  expect(await host.inspectBlobs([extOk, regPost])).toEqual([
    expect.objectContaining({ blobId: extOk, existsInDb: true, isEphemeral: false, rootSessionId: extSid, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: regPost, existsInDb: true, isEphemeral: false, rootSessionId: extSid, refCount: 1, fileExists: true }),
  ]);
  // 移除未确认旧图不发释放，重选新图提交仅携带新租约 ID 并成功完成
  await button(page, "reg-post.png 移除附件").click();
  expect(host.calls.filter(c => c.action === "blob_lease_release")).toHaveLength(relBeforeRegPost);
  await mainPicker.setInputFiles([{ name: "reg-final.png", mimeType: "image/png", buffer: PNG_C }]);
  await expect.poll(() => host.stagedBlobs.length).toBe(6);
  const regFinal = host.stagedBlobs[5].blobId;
  await button(page, "发送").click();
  await expect(mainInput).toHaveValue("");
  await expect.poll(async () => (await host.command("session_list", { includeArchived: false }))
    .sessions.find(s => s.sessionId === extSid)?.isRunning).toBe(false);
  await host.flush();
  expect(host.calls.filter(c => c.action === "session_prompt").at(-1).payload.attachmentBlobIds).toEqual([regFinal]);
  expect(await host.inspectBlobs([extOk, regPost, regFinal])).toEqual([
    expect.objectContaining({ blobId: extOk, existsInDb: true, isEphemeral: false, rootSessionId: extSid, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: regPost, existsInDb: true, isEphemeral: false, rootSessionId: extSid, refCount: 1, fileExists: true }),
    expect.objectContaining({ blobId: regFinal, existsInDb: true, isEphemeral: false, rootSessionId: extSid, refCount: 1, fileExists: true }),
  ]);
  await host.clearClaimBarriers();
});
