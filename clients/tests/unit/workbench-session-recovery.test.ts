import { expect, it } from "vitest";
import { ContractCommandError } from "@auriga/contract-client";
import { createWorkbenchStore } from "../../apps/desktop-workbench/src/workbench/workbench-store.js";
import { recoveryNotice, promptFailure } from "../../apps/desktop-workbench/src/workbench/session-recovery.js";

it("WKBN-051 only reports a positive declaration", () => {
  expect(recoveryNotice(true)).toContain("支持原生恢复");
  expect(recoveryNotice(false)).toBe(recoveryNotice(undefined));
  expect(recoveryNotice(undefined)).toContain("未知");
});

it("WKBN-052 preserves public guidance without interpreting the category", () => {
  for (const message of ["请新建会话", "不支持图片"]) {
    expect(promptFailure(new ContractCommandError("capability_unsupported", "id", "session_prompt", message))).toBe(message);
  }
  expect(promptFailure(new ContractCommandError("harness_auth_required", "id", "session_prompt", "请登录"))).toBe("请登录");
  expect(promptFailure(new Error("private"))).not.toContain("private");
  expect(promptFailure(new Error())).toContain("核对历史");
});

it.each(["disconnectRemoteNode", "removeRemoteNode"] as const)(
  "WKBN-054 %s releases leases and invalidates pending feedback",
  (cleanup) => {
    const released: string[] = [];
    const store = createWorkbenchStore({
      releaseBlobLease: (node, id) => { released.push(node + ":" + id); },
    });
    const key = "remote::same";
    store.setDraftText("local", "local::same");
    store.setDraftText("remote", key);
    store.addPendingAttachment({ blobId: "lease", name: "file", mediaType: "text/plain", byteLen: 3 }, key);
    store.prompts.begin(key, true)?.("retry");
    expect(store.getComposerDraft(key).pendingAttachments).toHaveLength(1);
    const late = store.prompts.begin(key, true);
    store[cleanup]("remote");
    late?.("obsolete");
    expect(store.prompts.state[key]).toBeUndefined();
    expect(store.getComposerDraft(key).pendingAttachments).toHaveLength(0);
    expect(store.getComposerDraft("local::same").text).toBe("local");
    expect(released).toEqual(["remote:lease"]);
  },
);

it("WKBN-052 protects newer drafts and ignores stale receipts", () => {
  const store = createWorkbenchStore();
  const key = "a::b";
  store.setDraftText("first", key);
  const finish = store.prompts.begin(key, true);
  expect(store.prompts.begin(key, true)).toBeUndefined();
  store.setDraftText("second", key);
  finish?.();
  expect(store.getComposerDraft(key).text).toBe("second");
  store.prompts.begin(key, false)?.();
  expect(store.getComposerDraft(key).text).toBe("second");
  const late = store.prompts.begin(key, true);
  store.setDisconnected("offline", "a");
  expect(store.prompts.state[key]?.error).toContain("核对历史");
  late?.();
  expect(store.getComposerDraft(key).text).toBe("second");
  store.prompts.begin(key, true)?.("retry");
  expect(store.prompts.state[key]?.error).toBe("retry");
  store.prompts.begin(key, true)?.();
  expect(store.getComposerDraft(key).text).toBe("");
  const removed = store.prompts.begin(key, true);
  store.removeSessionLocally("a", "b");
  removed?.("late");
  expect(store.prompts.state[key]).toBeUndefined();
});
