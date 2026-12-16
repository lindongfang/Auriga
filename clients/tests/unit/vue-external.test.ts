import { expect, it } from "vitest";
import { sessionActions } from "../../apps/desktop/vue/actions/management";
import { setup, row, tick, side, history } from "../support/session-bridge";

const workspacePath = "/repo", harnessId = "custom";
const native = { workspacePath, harnessId, nativeSessionId: "native", title: "Imported" };
const base = { ...row, workspacePath, harnessId };
const adopted = { ...base, sessionId: "adopted" };
const driver = { harnessId, enabled: true, capabilities: { supportsEffort: true, supportedEfforts: ["deep"] } };
const page = { sessions: [native] };
async function fixture(delayed = false) {
  let release!: () => void;
  const f = await setup(true, async (node, blob) => {
    expect(node).toBe("R");
    if (delayed) await new Promise<void>(resolve => { release = resolve; });
    return blob;
  });
  f.push([base]);
  const ext = f.actions.external;
  const open = f.actions.browse(workspacePath);
  f.reply("harness_config_list", { harnesses: [{ ...driver, enabled: false, harnessId: "off" }, driver,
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
  return { ...f, ext, state: ext.state, open, list, preview, payloads, release: () => release() };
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
        f.reply("session_history_page", { ...history(), sessionId: "adopted", generation: issue === "first" ? "bad" : "g" });
        f.reply("session_subagents_list", { ...side, sessionId: "adopted",
          subagents: side.subagents.map(entry => ({ ...entry, parentSessionId: "adopted" })) });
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
