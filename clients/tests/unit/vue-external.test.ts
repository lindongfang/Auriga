import { expect, it } from "vitest";
import { sessionActions } from "../../apps/desktop/vue/actions/management";
import type { NativeOption } from "../../apps/desktop/vue/shared/native-options";
import { setup, row, tick, side, history, isStream } from "../support/session-bridge";

const workspacePath = "/repo", harnessId = "custom";
const native = { workspacePath, harnessId, nativeSessionId: "native", title: "Imported" };
const base = { ...row, workspacePath, harnessId };
const adopted = { ...base, sessionId: "adopted" };
const driver = { harnessId, enabled: true, capabilities: { supportsEffort: true, supportedEfforts: ["deep"] } };
const page = { sessions: [native] };
const format: NativeOption = { key: "format", label: "格式", defaultValue: "plain", scope: "turn",
  choices: [{ value: "plain", label: "普通" }, { value: "special", label: "特殊" }] };
function catalog(optionDescriptors: readonly NativeOption[], supportsImageAttachments = false) {
  return { ...driver, capabilities: { ...driver.capabilities, supportsImageAttachments, optionDescriptors } };
}
async function fixture(delayed = false, supportsImageAttachments = false, options: readonly NativeOption[] = []) {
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
  const current = catalog(options, supportsImageAttachments);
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

it.each(["removed", "scope", "unknown-scope", "default", "old-default", "narrower", "wider", "shadowed", "missing-driver", "failed"])(
  "IVW-012 外部接管复核本驱动的最新声明，未派发时保留正文和有效租约 %s", async mode => {
    const f = await fixture(false, false, [format]);
    try {
      await f.preview();
      await f.ext.attach(new File(["x"], "doc.txt"));
      const [attachment] = f.state.attachments;
      const selected = { format: mode === "old-default" ? "plain" : "special" };
      f.state.turnOptions = selected;
      f.state.text = "  draft  ";
      const pending = f.ext.adopt(true);
      expect(f.payloads("harness_config_list")).toHaveLength(2);
      expect(f.payloads("external_session_prompt")).toEqual([]);
      const other = { ...catalog([format]), harnessId: "other" };
      const scoped = { ...format, scope: "session" as const };
      const changed: readonly NativeOption[] = mode === "removed" ? []
        : mode === "scope" ? [scoped] : mode === "unknown-scope" ? [{ ...format, scope: "unknown" }]
        : mode === "narrower" ? [{ ...format, choices: format.choices.slice(0, 1) }]
        : mode === "wider" ? [{ ...format, choices: [...format.choices, { label: "新增", value: "extra" }] }]
        : mode === "shadowed" ? [scoped, format] : [{ ...format, defaultValue: "special" }];
      f.reply("harness_config_list", { harnesses: [other, { ...catalog(changed), enabled: mode !== "missing-driver" }] },
        mode === "failed");
      await pending;
      expect(f.state.text).toBe("  draft  ");
      expect(f.state.turnOptions).toEqual(selected);
      expect(f.state.attachments).toEqual([attachment]);
      expect(f.state.attachments[0]?.lease).toBe("temporary");
      expect(f.state.pending).toBe(false);
      expect(f.state.uncertain || f.state.needsCheck).toBe(false);
      expect(f.state.notice).toMatch(/选项|驱动/);
      expect(f.state.invalidatedNames).toEqual(["missing-driver", "failed"].includes(mode) ? []
        : [{ key: "format", label: "格式" }]);
      expect(f.state.notice).not.toMatch(/private-marker|已接管|结果未知/);
      expect(f.payloads("external_session_prompt")).toEqual([]);
      expect(f.payloads("blob_lease_release")).toEqual([]);
      f.ext.close();
      expect(f.state.invalidatedNames).toEqual([]);
      expect(f.payloads("blob_lease_release")).toEqual([{ blobId: attachment!.blobId }]);
      f.reply("blob_lease_release", { accepted: true });
    } finally { f.dispose(); }
  });

it("IVW-012 逐键重选才能继续接管，派发后拒绝保留显式选项且仅可释放新附件", async () => {
  const quality = { ...format, key: "quality", label: "质量" };
  const original = [format, quality, { ...format, key: "other", label: "其他" }];
  const latest = [format, quality].map(d => ({ ...d, defaultValue: "special" }));
  const f = await fixture(false, false, original);
  try {
    await f.preview();
    const file = new File(["x"], "same.txt");
    await f.ext.attach(file);
    f.state.text = "  draft  ";
    const values = { format: "special", quality: "special", other: "special" };
    f.state.turnOptions = values;
    const pending = f.ext.adopt(true);
    expect(f.payloads("harness_config_list")).toHaveLength(2);
    const current = { harnesses: [catalog([...latest, original[2]!])] };
    f.reply("harness_config_list", current);
    await pending;
    expect(f.state.invalidated).toEqual(new Set(["format", "quality"]));
    expect(f.state.invalidatedNames).toEqual([{ key: "format", label: "格式" }, { key: "quality", label: "质量" }]);
    f.ext.pickOption(values, "format");
    await f.ext.adopt(true);
    expect(f.payloads("external_session_prompt")).toEqual([]);
    expect(f.payloads("harness_config_list")).toHaveLength(2);
    expect(f.state.invalidated).toEqual(new Set(["quality"]));
    expect(f.state.invalidatedNames).toEqual([{ key: "quality", label: "质量" }]);
    const updated = { ...values, quality: "plain" };
    f.ext.pickOption(updated, "quality");
    expect(f.state.invalidatedNames).toEqual([]);
    const send = f.ext.adopt(true);
    expect(f.payloads("harness_config_list")).toHaveLength(3);
    f.reply("harness_config_list", current);
    await tick();
    const first = f.uploads[0]!.blobId;
    expect(f.payloads("external_session_prompt")).toEqual([{ ...native, text: "  draft  ",
      attachmentBlobIds: [first], turnOptions: { quality: "plain", other: "special" } }]);
    f.reply("external_session_prompt", {}, true);
    await send;
    expect(f.state.turnOptions).toEqual(updated);
    expect(f.state.attachments[0]?.lease).toBe("unconfirmed");
    await f.ext.attach(file);
    await f.ext.adopt(true);
    expect(f.payloads("harness_config_list")).toHaveLength(3);
    expect(f.payloads("external_session_prompt")).toHaveLength(1);
    f.ext.remove(first);
    expect(f.state.attachments.map(item => item.name)).toEqual(["same.txt"]);
    f.ext.close();
    expect(f.payloads("blob_lease_release")).toEqual([{ blobId: f.uploads[1]!.blobId }]);
    f.reply("blob_lease_release", { accepted: true });
  } finally { f.dispose(true); }
});

it.each(["close", "reopen", "disconnect", "path", "reject"])(
  "IVW-012 复核声明挂起时锁定，失效后不接管或污染新预览 %s", async mode => {
    const f = await fixture(false, false, [format]);
    try {
      await f.preview();
      await f.ext.attach(new File(["x"], "old.txt"));
      const { blobId } = f.uploads[0]!;
      f.state.text = "draft";
      f.state.turnOptions = { format: "special" };
      const pending = f.ext.adopt(true);
      await f.ext.adopt(true);
      expect(f.state.locked).toBe(true);
      expect(f.payloads("harness_config_list")).toHaveLength(2);
      expect(f.payloads("external_session_prompt")).toEqual([]);
      f.ext.remove(blobId);
      await f.ext.attach(new File(["y"], "ignored.txt"));
      f.ext.pickOption({}, "format");
      expect(f.state.attachments).toHaveLength(1);
      expect(f.state.turnOptions).toEqual({ format: "special" });
      expect(f.uploads).toHaveLength(1);
      let fresh: Promise<void> | undefined;
      if (mode === "path") f.push([]);
      else if (mode === "disconnect") f.switchConnection();
      else {
        f.ext.close();
        expect(f.payloads("blob_lease_release")).toEqual([{ blobId }]);
        f.reply("blob_lease_release", { accepted: true });
        if (mode === "reopen") {
          const open = f.actions.browse(workspacePath);
          f.reply("harness_config_list", { harnesses: [driver] });
          await tick();
          f.reply("external_sessions_list", page);
          await open;
          const preview = f.ext.preview(f.state.rows[0]!);
          f.reply("external_session_preview", { nativeSessionId: "native", items: [], truncated: false });
          await preview;
          f.state.text = "new";
          fresh = f.ext.adopt(true);
          expect(f.payloads("external_session_prompt")).toEqual([{ ...native, text: "new", attachmentBlobIds: [] }]);
        }
      }
      f.reply("harness_config_list", { harnesses: [catalog([format])] }, mode === "reject", 1);
      await pending;
      if (mode === "reopen") {
        expect(f.state.text).toBe("new");
        expect(f.state.turnOptions).toEqual({});
        expect(f.state.notice).toBe("");
        expect(f.state.pending).toBe(true);
        expect(f.payloads("external_session_prompt")).toHaveLength(1);
        f.reply("external_session_prompt", {}, true);
        await fresh;
      } else expect(f.payloads("external_session_prompt")).toEqual([]);
      f.ext.close();
      expect(f.payloads("blob_lease_release")).toEqual([{ blobId }]);
      expect(f.frames.filter(({ frame }) => frame.type === "command" && frame.command.action === "blob_lease_release")
        .map(({ id, connectionGeneration }) => [id, connectionGeneration])).toEqual([["R", 1]]);
      if (mode === "path") f.reply("blob_lease_release", { accepted: true });
    } finally { f.dispose(mode === "reopen"); }
  });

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
  ["capability_unsupported", "private-marker"],
  ["unauthorized", "private-marker"],
  ["invalid_request", "private-marker"],
  ["harness_auth_required", "private-marker"],
  ["harness_tos_restricted", "private-marker"],
  ["harness_quota_exhausted", "private-marker"],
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
    const rejected = !accepted && !["internal_unavailable", "receipt_unavailable"].includes(category);
    if (accepted) {
      expect(f.s.selected?.sessionId).toBe(adopted.sessionId);
      expect(f.s.timeline?.mode).toBe("following");
      expect(f.state.attachments).toEqual([]);
    } else if (rejected) {
      expect(f.state.notice).toContain("拒绝");
      expect(f.state.uncertain).toBe(false);
      expect(f.state.needsCheck).toBe(false);
      expect(f.state.attachments.map(a => a.blobId)).toEqual(ids);
      expect(f.state.attachments.map(a => a.lease)).toEqual(["unconfirmed", "unconfirmed"]);
      expect(f.state.notice).toContain("核对");
      expect(f.state.notice).toContain("重新选择");
      const retry = f.ext.adopt(true);
      expect(f.payloads("external_session_prompt")).toHaveLength(1);
      await retry;
    } else {
      expect(f.state.notice).toContain("核对会话列表，勿重复提交");
      expect(f.state.notice).toContain("如需再次发送附件，请重新选择");
      expect(f.state.notice).not.toContain("移除");
      expect(f.state.uncertain).toBe(true);
      expect(f.state.needsCheck).toBe(true);
      expect(f.state.attachments).toEqual([]);
      await f.ext.adopt(true);
      f.ext.checked();
      expect(f.state.attachments).toEqual([]);
    }
    f.ext.close();
    expect(f.payloads("blob_lease_release")).toEqual([]);
    expect(f.commands().filter(c => c.command.action === "external_session_prompt")).toEqual([request]);
    expect(f.payloads("session_prompt")).toEqual([]);
    expect(f.uploads).toHaveLength(2);
  } finally { other.dispose(); f.dispose(true); }
});

it("VEXT-003 切走后收到明确拒绝，不再释放归属不明的附件", async () => {
  const f = await fixture();
  await f.preview();
  await f.ext.attach(new File(["x"], "doc.txt"));
  const blobId = f.state.attachments[0]!.blobId;
  f.state.text = "continue";
  const pending = f.ext.adopt(true);
  expect(f.payloads("external_session_prompt")).toEqual([{ ...native, text: "continue", attachmentBlobIds: [blobId] }]);
  f.actions.back();
  expect(f.payloads("blob_lease_release")).toEqual([]);
  f.reply("external_session_prompt", {}, true);
  await pending;
  expect(f.payloads("blob_lease_release")).toEqual([]);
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
  expect(f.state.notice).toContain("重新选择");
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
    const options = mode === "missing" ? [] : [mode === "scope" ? { ...format, scope: "session" as const } : format];
    const f = await fixture(false, false, options);
    await f.preview();
    const turnOptions = { format: mode === "default" ? "plain" : "special" };
    f.state.turnOptions = turnOptions;
    const sent = () => f.payloads("external_session_prompt");
    await f.ext.adopt(false);
    expect(sent()).toEqual([]);
    expect(f.payloads("harness_config_list")).toHaveLength(1);
    expect(f.state.notice).toContain("单轮选项");
    f.state.text = "continue";
    const request = f.ext.adopt(true);
    if (mode === "missing" || mode === "scope") {
      expect(sent()).toEqual([]);
      expect(f.state.notice).toContain("选项");
      expect(f.payloads("harness_config_list")).toHaveLength(1);
    } else {
      expect(f.payloads("harness_config_list")).toHaveLength(2);
      expect(sent()).toEqual([]);
      f.reply("harness_config_list", { harnesses: [catalog([{ ...format, label: "新标签",
        choices: [...format.choices].reverse() }])] });
      await tick();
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
      expect(f.state.notice).toBe("接管结果未知，请先核对会话列表，勿重复提交");
      await f.ext.adopt(true);
      expect(f.state.needsCheck).toBe(true);
      expect(sent()).toHaveLength(1);
    }
    f.dispose(true);
  });

it.each(["disconnected", "local_admin", "remote_notifier"] as const)(
  "VEXT-001 离线、无读权限与仅通知节点 %s 不得发起 external_sessions_list", async kind => {
    const f = await setup(true);
    try {
      if (kind === "disconnected") {
        f.fire("remote-node-state", { ...f.snapshot, status: "disconnected" });
      } else if (kind === "remote_notifier") {
        f.fire("remote-node-state", { ...f.snapshot, grantedScope: "remote_notifier" });
      } else {
        f.fire("remote-node-state", { ...f.snapshot, grantedScope: "local_admin" });
      }
      await tick();
      // 失效/受限节点不暴露可用会话目录或浏览入口
      expect(f.node().status).not.toBe("ready");
      expect(f.commands().filter(c => c.command.action === "external_sessions_list")).toEqual([]);
    } finally { f.dispose(); }
  },
);
