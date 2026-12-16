import { expect, it } from "vitest";
import { sessionActions } from "../../apps/desktop/vue/actions/management";
import { setup, row, tick, side, history, isStream } from "../support/session-bridge";

const workspacePath = "/repo", harnessId = "custom";
const native = { workspacePath, harnessId, nativeSessionId: "native", title: "Imported" };
const base = { ...row, workspacePath, harnessId };
const adopted = { ...base, sessionId: "adopted" };
const driver = { harnessId, enabled: true, capabilities: { supportsEffort: true, supportedEfforts: ["deep"] } };
const page = { sessions: [native] };
async function fixture(delayed = false, supportsImageAttachments = false) {
  let release!: () => void;
  const uploads: { blobId: string; bytes: Uint8Array; mediaType: string }[] = [];
  const f = await setup(true, async (node, blob, bytes, mediaType) => {
    expect(node).toBe("R");
    uploads.push({ blobId: blob, bytes, mediaType });
    if (delayed) await new Promise<void>(resolve => { release = resolve; });
    return blob;
  });
  f.push([base]);
  const ext = f.actions.external;
  const open = f.actions.browse(workspacePath);
  const current = { ...driver, capabilities: { ...driver.capabilities, supportsImageAttachments } };
  f.reply("harness_config_list", { harnesses: [{ ...driver, enabled: false, harnessId: "off" }, current,
    { ...driver, harnessId: "other" }] });
  await tick();
  const list = async () => {
    f.reply("external_sessions_list", page);
    await open;
  };
  const preview = async () => {
    await list();
    const request = ext.preview(ext.state.rows[0]!);
    f.reply("external_session_preview", { nativeSessionId: "native", items: [], truncated: false });
    await request;
  };
  const payloads = (action: string) => f.commands().filter(c => c.command.action === action).map(c => c.command.payload);
  return { ...f, ext, state: ext.state, open, list, preview, payloads, uploads, release: () => release() };
}

function replyOpened(f: Awaited<ReturnType<typeof fixture>>, generation = adopted.generation) {
  f.reply("session_history_page", { ...history(), sessionId: adopted.sessionId, generation });
  f.reply("session_subagents_list", { ...side, sessionId: adopted.sessionId,
    subagents: side.subagents.map(entry => ({ ...entry, parentSessionId: adopted.sessionId })) });
}

it.each(["driver", "close", "connection", "scope", "path"])("VEXT-001 拒绝列表错配或过期响应 %s", async kind => {
  const f = await fixture();
  expect(f.payloads("external_sessions_list")).toEqual([{ workspacePath, harnessId, cursor: null }]);
  if (kind === "driver") {
    const newer = f.ext.query("other");
    f.reply("external_sessions_list", { sessions: [] });
    await newer;
  }
  if (kind === "close") f.ext.close();
  if (kind === "connection") f.switchConnection();
  f.reply("external_sessions_list", { sessions: [{ ...native, workspacePath: kind === "path" ? "/" : workspacePath,
    harnessId: kind === "scope" ? "wrong" : harnessId }] }, false, 0);
  await f.open;
  expect(f.state.rows).toEqual([]);
  f.dispose();
});

it.each(["exit", "wrong", "revoked"])("VEXT-002 预览身份隔离 %s", async kind => {
  const f = await fixture();
  await f.list();
  const pending = f.ext.preview(f.state.rows[0]!);
  if (kind === "exit") f.actions.back();
  if (kind === "revoked") f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
  f.reply("external_session_preview", { nativeSessionId: kind === "wrong" ? "other" : "native", items: [] });
  await pending;
  expect(f.state.preview).toBeNull();
  expect(f.payloads("external_session_prompt")).toEqual([]);
  f.dispose();
});

it.each(["remove", "exit", "late"])("VEXT-002 临时附件仅经所属连接释放一次 %s", async kind => {
  const f = await fixture(kind === "late");
  await f.preview();
  const uploading = f.ext.attach(new File(["x"], "test.txt"));
  if (kind === "late") {
    await tick();
    f.actions.dispose();
    f.release();
  }
  await uploading;
  if (kind === "remove") f.ext.remove(f.state.attachments[0]!.blobId);
  f.ext.close();
  expect(f.payloads("blob_lease_release")).toHaveLength(1);
  f.reply("blob_lease_release", { accepted: true });
  f.dispose();
});

it.each(["close", "dispose", "reject"])("VEXT-003 重开预览保留连接内接管记录 %s", async kind => {
  const f = await fixture();
  await f.preview();
  const first = f.ext.adopt(false);
  const api = f.directory.sessions("R", f.node().epoch)!;
  if (kind === "close") f.actions.back();
  else f.actions.dispose();
  const next = kind === "close" ? f.actions : sessionActions("R", api, () => f.node().sessions);
  const browsing = next.browse(workspacePath);
  f.reply("harness_config_list", { harnesses: [driver] });
  await tick();
  f.reply("external_sessions_list", page);
  await browsing;
  const ext = next.external;
  const preview = ext.preview(ext.state.rows[0]!);
  f.reply("external_session_preview", { nativeSessionId: "native", items: [], truncated: false });
  await preview;
  const attempt = ext.adopt(false);
  expect(f.payloads("external_session_prompt")).toHaveLength(1);
  await attempt;
  f.reply("external_session_prompt", { sessionId: "adopted", generation: "g" }, kind === "reject");
  await first;
  expect(next.state.selected).toBeNull();
  expect(ext.state.selected?.nativeSessionId).toBe("native");
  const retry = ext.adopt(false);
  expect(f.payloads("external_session_prompt")).toHaveLength(kind === "reject" ? 2 : 1);
  if (kind === "reject") f.reply("external_session_prompt", {}, true);
  await retry;
  next.dispose();
  f.dispose(true);
});

it("VEXT-003 旧请求结果未知需在新预览核对，不复用原租约", async () => {
  const f = await fixture();
  await f.preview();
  await f.ext.attach(new File(["x"], "doc.txt"));
  f.state.text = "continue";
  const first = f.ext.adopt(true);
  f.actions.dispose();
  const next = sessionActions("R", f.directory.sessions("R", f.node().epoch)!, () => f.node().sessions);
  const browsing = next.browse(workspacePath);
  f.reply("harness_config_list", { harnesses: [driver] });
  await tick();
  f.reply("external_sessions_list", page);
  await browsing;
  const ext = next.external;
  const preview = ext.preview(ext.state.rows[0]!);
  f.reply("external_session_preview", { nativeSessionId: "native", items: [], truncated: false });
  await preview;
  f.reply("external_session_prompt", {});
  await first;
  const again = ext.adopt(false);
  expect(f.payloads("external_session_prompt")).toHaveLength(1);
  await again;
  expect(ext.state.needsCheck).toBe(true);
  ext.checked();
  expect(ext.state.attachments).toEqual([]);
  const retry = ext.adopt(false);
  expect(f.payloads("external_session_prompt")).toHaveLength(2);
  f.reply("external_session_prompt", {}, true);
  await retry;
  next.dispose();
  expect(f.payloads("blob_lease_release")).toEqual([]);
  f.dispose(true);
});

// 两张独立的 1×1 灰度 PNG，按黑、白顺序暂存。
const images = [
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AAAAAgABfgUN0gAAAABJRU5ErkJggg==",
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAADUlEQVR4AQECAP3/AP8BAQEAYIcStQAAAABJRU5ErkJggg==",
].map((data, i) => new File([Uint8Array.from(atob(data), c => c.charCodeAt(0))], i ? "a.png" : "z.png", { type: "image/png" }));

it.each([
  ["ok", "成功对照"],
  ["capability_unsupported", "恢复或提示外部原生会话失败"],
  ["internal_unavailable", "恢复或提示外部原生会话失败"],
  ["internal_unavailable", "private-marker"],
  ["receipt_unavailable", "原操作结果不可用，请核实状态，勿自动重发"],
])("IVW-017 预览打开后另端已登记，旧预览向同一外部会话提交两图 %s / %s", async (category, message) => {
  const f = await fixture(false, true);
  const other = sessionActions("R", f.directory.sessions("R", f.node().epoch)!, () => f.node().sessions);
  try {
    await f.preview();
    // 新列表能看到登记映射，旧预览只持有原生目标，不能根据错误类别推断宿主认领进度。
    f.push([base, adopted]);
    const browsing = other.browse(workspacePath);
    f.reply("harness_config_list", { harnesses: [driver] });
    await tick();
    const registered = { ...native, registeredSessionId: adopted.sessionId };
    f.reply("external_sessions_list", { sessions: [registered] });
    await browsing;
    expect(other.external.state.rows).toEqual([registered]);
    await other.external.preview(other.external.state.rows[0]!);
    expect(other.external.state.selected).toBeUndefined();
    expect(f.payloads("external_session_preview")).toHaveLength(1);
    expect(f.payloads("external_session_prompt")).toEqual([]);

    f.state.text = "continue";
    for (const image of images) await f.ext.attach(image);
    const ids = f.uploads.map(upload => upload.blobId);
    expect(new Set(ids).size).toBe(2);
    expect(f.uploads.map(upload => upload.mediaType)).toEqual(["image/png", "image/png"]);
    expect(f.uploads.map(upload => upload.bytes)).toEqual(await Promise.all(images.map(async image =>
      new Uint8Array(await image.arrayBuffer()))));
    const pending = f.ext.adopt(true);
    const request = f.commands().find(c => c.command.action === "external_session_prompt")!;
    expect(request.command.payload).toEqual({ ...native, text: "continue", attachmentBlobIds: ids });
    expect(f.payloads("blob_lease_release")).toEqual([]);
    const accepted = category === "ok";
    if (accepted) {
      f.reply("external_session_prompt", { sessionId: adopted.sessionId, generation: adopted.generation,
        newlyRegistered: false, runId: "accepted" });
      await tick();
      f.reply("session_list", { sessions: [base, adopted] });
      await tick();
      replyOpened(f);
    } else f.deliver({ type: "command_result", requestId: request.requestId, outcome: { status: "err", category, message } });
    await pending;
    expect(f.state.pending).toBe(false);
    expect(f.state.text).toBe(accepted ? "" : "continue");
    expect(f.state.notice).not.toMatch(/private-marker|已释放|自动清理|自动释放|已认领|未认领/);
    if (!accepted) {
      expect(f.s.selected).toBeNull();
      expect(f.state.notice).not.toMatch(/已接管|已发送|已交付/);
    }
    expect(f.payloads("blob_lease_release")).toEqual([]);
    const rejected = category === "capability_unsupported";
    if (accepted) {
      expect(f.s.selected?.sessionId).toBe(adopted.sessionId);
      expect(f.s.timeline?.mode).toBe("following");
      expect(f.state.attachments).toEqual([]);
    } else if (rejected) {
      expect(f.state.notice).toContain("拒绝");
      expect(f.state.uncertain).toBe(false);
      expect(f.state.needsCheck).toBe(false);
      expect(f.state.attachments.map(a => a.blobId)).toEqual(ids);
    } else {
      expect(f.state.notice).toContain("核对");
      expect(f.state.uncertain).toBe(true);
      expect(f.state.needsCheck).toBe(true);
      expect(f.state.attachments).toEqual([]);
      await f.ext.adopt(true);
      f.ext.checked();
      expect(f.state.attachments).toEqual([]);
    }
    f.ext.close();
    const releases = f.payloads("blob_lease_release");
    expect(releases).toEqual(rejected ? ids.map(blobId => ({ blobId })) : []);
    releases.forEach((_, i) => f.reply("blob_lease_release", { accepted: true }, false, i));
    expect(f.commands().filter(c => c.command.action === "external_session_prompt")).toEqual([request]);
    expect(f.payloads("session_prompt")).toEqual([]);
    expect(f.uploads).toHaveLength(2);
  } finally { other.dispose(); f.dispose(true); }
});

it("VEXT-003 切走后收到明确拒绝，释放原批次附件", async () => {
  const f = await fixture();
  await f.preview();
  await f.ext.attach(new File(["x"], "doc.txt"));
  const blobId = f.state.attachments[0]!.blobId;
  f.state.text = "continue";
  const pending = f.ext.adopt(true);
  f.actions.back();
  expect(f.payloads("blob_lease_release")).toEqual([]);
  f.reply("external_session_prompt", {}, true);
  await pending;
  expect(f.payloads("blob_lease_release")).toEqual([{ blobId }]);
  f.reply("blob_lease_release", { accepted: true });
  f.dispose(true);
});

it("VEXT-003 附件不能代填正文，发送未知后不重发或提前释放", async () => {
  const f = await fixture();
  await f.preview();
  await f.ext.attach(new File(["x"], "test.png"));
  await f.ext.attach({ size: 20 * 1024 ** 2, name: "large", type: "" } as File);
  expect(f.state.attachments).toHaveLength(0);
  await f.ext.attach(new File(["x"], "test.txt"));
  f.state.text = "  ";
  await f.ext.adopt(false);
  await f.ext.adopt(true);
  expect(f.payloads("external_session_prompt")).toHaveLength(0);
  f.state.text = "continue";
  f.state.effort = "deep";
  const pending = f.ext.adopt(true);
  await f.ext.adopt(true);
  expect(f.payloads("external_session_prompt")).toEqual([{ ...native, text: "continue", effort: "deep",
    attachmentBlobIds: [f.state.attachments[0]!.blobId] }]);
  f.reply("external_session_prompt", {});
  await pending;
  await f.ext.adopt(true);
  expect(f.payloads("external_session_prompt")).toHaveLength(1);
  expect(f.state.notice).toContain("未知");
  f.ext.close();
  expect(f.payloads("blob_lease_release")).toHaveLength(0);
  f.dispose(true);
});

it.each(["ok", "exit", "refresh", "row", "first", "id", "driver", "directory", "leaveDuringRead"])(
  "VEXT-003 仅登记且核对列表和首屏 %s", async issue => {
    const f = await fixture();
    await f.preview();
    const adopt = f.ext.adopt(false);
    expect(f.payloads("external_session_prompt")).toEqual([{ ...native, text: null, attachmentBlobIds: [] }]);
    if (issue === "exit") f.actions.back();
    f.reply("external_session_prompt", { sessionId: "adopted", generation: "g", newlyRegistered: true });
    await tick();
    if (issue !== "exit") {
      f.reply("session_list", { sessions: [base, { ...adopted,
        harnessId: issue === "driver" ? "bad" : harnessId, workspacePath: issue === "directory" ? "bad" : workspacePath,
        sessionId: issue === "id" ? "bad" : "adopted", generation: issue === "row" ? "bad" : "g" }] }, issue === "refresh");
      await tick();
      if (["ok", "first", "leaveDuringRead"].includes(issue)) {
        if (issue === "leaveDuringRead") f.actions.back();
        replyOpened(f, issue === "first" ? "bad" : "g");
      }
    }
    await adopt;
    if (issue === "ok") {
      expect(f.s.selected?.sessionId).toBe("adopted");
      expect(f.s.timeline?.mode).toBe("following");
    } else expect(f.s.selected).toBeNull();
    if (issue === "refresh") expect(f.state.notice).toContain("刷新失败");
    expect(f.state.notice).not.toContain("private-marker");
    await f.ext.adopt(false);
    expect(f.payloads("external_session_prompt")).toHaveLength(1);
    f.dispose(true);
  });

it.each(["empty", "known", "sent", "stale", "mismatch", "side", "watermark", "gap", "wrongScope", "running", "incomplete"])(
  "VEXT-003 IVW-016 登记后无持久历史，只有完整空页能以无游标方式跟随 %s", async issue => {
    const f = await fixture();
    await f.preview();
    const send = issue === "sent";
    if (send) f.state.text = "continue";
    const pending = f.ext.adopt(send);
    f.reply("external_session_prompt", { sessionId: adopted.sessionId, generation: "g",
      newlyRegistered: issue !== "known", runId: send ? "turn" : null });
    await tick();
    f.reply("session_list", { sessions: [base, { ...adopted, isRunning: issue === "running" }] });
    await tick();
    if (issue === "stale") f.push([base, { ...adopted, generation: "later" }]);
    const generation = issue === "mismatch" ? "other" : null;
    f.reply("session_history_page", { ...history("empty", null), sessionId: adopted.sessionId, generation,
      hasWriteGap: issue === "gap", firstTurnComplete: issue !== "incomplete",
      persistedWatermarkSeq: issue === "watermark" ? 1 : 0 });
    f.reply("session_subagents_list", { sessionId: adopted.sessionId,
      generation: issue === "side" ? "g" : generation, subagents: issue === "wrongScope" ? side.subagents : [] });
    await pending;
    const streams = f.frames.map(entry => entry.frame).filter(isStream);
    if (issue === "empty" || issue === "known") {
      expect(f.s.selected?.sessionId).toBe(adopted.sessionId);
      expect(f.s.timeline?.mode).toBe("following");
      expect(f.s.timeline?.index.generation).toBeNull();
      expect(f.s.timeline?.displayGeneration).toBe("g");
      expect(f.s.timeline?.history?.mainItems).toEqual([]);
      expect(streams).toHaveLength(1);
      expect(streams[0]?.target.resumeCursor).toBeNull();
      f.deliver({ type: "stream_delta", subscriptionId: streams[0]!.subscriptionId, frame: {
        streamId: adopted.sessionId, stamp: { generation: "g", eventSeq: 1, anchorSeq: 1 }, mergeMode: "replace",
        delta: { itemKey: "first", kind: "assistant_message", turnIndex: 0, isComplete: true, textDelta: "first" },
      } });
      expect(f.s.timeline?.index.generation).toBe("g");
      expect(f.s.timeline?.index.snapshot().mainItems.map(item => item.text)).toEqual(["first"]);
    } else {
      expect(f.s.selected).toBeNull();
      expect(streams).toEqual([]);
      expect(f.state.notice).toContain("核对");
    }
    for (const name of ["session_history_page", "session_subagents_list"]) {
      expect(f.payloads(name)).toEqual([expect.objectContaining({ sessionId: adopted.sessionId, generation: send ? "g" : null })]);
    }
    expect(f.payloads("external_session_prompt")).toHaveLength(1);
    expect(f.payloads("session_prompt")).toEqual([]);
    f.dispose(true);
  });

it.each(["missing", "scope", "changed", "default", "unknown", "rejected"])(
  "IVW-013 外部接管仅随显式输入发送单轮选项 %s", async mode => {
    const f = await fixture();
    await f.preview();
    const options = f.state.driver!.options!;
    const descriptor = { key: "format", label: "格式", defaultValue: "plain",
      choices: [{ value: "plain", label: "普通" }, { value: "special", label: "特殊" }] };
    f.state.driver = { ...f.state.driver!, options: { ...options, descriptors: mode === "missing" ? [] :
      [{ ...descriptor, scope: mode === "scope" ? "session" : "turn" }] } };
    const turnOptions = { format: mode === "default" ? "plain" : "special" };
    f.state.turnOptions = turnOptions;
    const sent = () => f.payloads("external_session_prompt");
    await f.ext.adopt(false);
    expect(sent()).toEqual([]);
    expect(f.state.notice).toContain("单轮选项");
    f.state.text = "continue";
    const request = f.ext.adopt(true);
    if (mode === "missing" || mode === "scope") {
      expect(sent()).toEqual([]);
      expect(f.state.notice).toContain("选项");
    } else {
      expect(sent()).toEqual([{ ...native, text: "continue", attachmentBlobIds: [],
        ...(mode === "default" ? {} : { turnOptions }) }]);
      f.reply("external_session_prompt", mode === "unknown" ? {} :
        { generation: "g", sessionId: "adopted", runId: "adopted-run", newlyRegistered: true }, mode === "rejected");
      if (mode === "changed" || mode === "default") {
        await tick();
        f.reply("session_list", { sessions: [base, adopted] });
        await tick();
        replyOpened(f);
      }
    }
    await request;
    expect(f.state.turnOptions).toEqual(["missing", "scope", "rejected"].includes(mode) ? turnOptions : {});
    if (mode === "unknown") {
      await f.ext.adopt(true);
      expect(f.state.needsCheck).toBe(true);
      expect(sent()).toHaveLength(1);
    }
    f.dispose(true);
  });
