import { expect, it } from "vitest";
import type { WorkspaceFilesListResult } from "@auriga/contract-client";
import { createWorkspaceFilesLoader } from "../../apps/desktop-workbench/vue/shared/workspace-files-loader.js";

it.each(["node", "session", "revoke", "unmount", "refresh"])("WGIT-006 ignores late success and failure after %s", async (change) => {
  const scope = { nodeId: "a", sessionId: "one", readable: true };
  const events: unknown[] = [];
  const loader = createWorkspaceFilesLoader<WorkspaceFilesListResult>(() => scope,
    (result, error) => events.push([result, error]), (busy) => events.push(busy));
  loader.sync();
  let resolve!: (value: WorkspaceFilesListResult) => void;
  let reject!: (err: Error) => void;
  const old = loader.load("a", "one", () => new Promise((done) => { resolve = done; }));
  const failed = loader.load("a", "one", () => new Promise((_, fail) => { reject = fail; }));
  if (change === "node") scope.nodeId = "b";
  if (change === "session") scope.sessionId = "two";
  if (change === "revoke") scope.readable = false;
  if (change === "unmount") loader.dispose();
  else loader.sync();
  if (change !== "unmount" && change !== "refresh") expect(events.slice(-2)).toEqual([[undefined, undefined], false]);
  const latest = { sessionId: scope.sessionId, files: [], changesAvailable: false, truncated: true };
  if (change !== "unmount" && scope.readable) {
    await loader.load(scope.nodeId, scope.sessionId, async () => latest);
    expect(events.slice(-2)).toEqual([[latest, undefined], false]);
  }
  const count = events.length;
  reject(new Error("stale"));
  resolve({ sessionId: "one", files: [], changesAvailable: true, truncated: false });
  await Promise.all([old, failed]);
  expect(events).toHaveLength(count);
});
