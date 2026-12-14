import { expect, it } from "vitest";
import { setup } from "../support/session-bridge";
import { settingsActions } from "../../apps/desktop-workbench/vue/actions/system";
import { backupPath, restoreHint } from "../../apps/desktop-workbench/vue/shared/system";

const stats = { controlDbBytes: 400, transcriptDbBytes: 500, transcriptWalBytes: 25, transcriptUsedBytes: 300,
  transcriptFreelistBytes: 20, transcriptFreelistPages: 2, transcriptPageCount: 50, transcriptPageSize: 10,
  subagentEventsBytes: 15, subagentShareBps: 500, blobsTotalBytes: 100, blobsAttachmentsBytes: 25,
  blobsInlineMediaBytes: 25, blobsOffloadedTextBytes: 25, blobsEphemeralBytes: 25, aurigaManagedTotalBytes: 1000,
  diskAvailableBytes: 10000, nativeHarnessDirs: [{ harnessId: "drive", displayPath: "/private", byteLen: 10, fileCount: 1 }],
  softWarnings: [{ kind: "disk_low_space", thresholdBytes: 12000, actualBytes: 10000, message: "private" }],
  eligibleArchivedSessions: 2, eligibleSettledSubagents: 5, alreadyCompactedItems: 12, autoCompactEnabled: false };
const result = { compactedItems: 10, compactedSessions: 1, compactedSubagents: 2, freedLogicalBytes: 17,
  freedBlobBytes: 50, freedBlobFiles: 1, skippedActiveSessions: 1, vacuumReclaimedPages: 20 };

async function fixture(remote = false) {
  const f = await setup(remote);
  const api = f.directory.system(f.node().nodeId, f.node().epoch)!;
  const actions = settingsActions(api);
  const calls = (action: string) => f.commands().filter(c => c.command.action === action);
  const load = async () => {
    const request = actions.select("存储空间");
    f.reply("storage_stats", stats);
    await request;
  };
  return { ...f, api, actions, calls, load, state: actions.state };
}

it.each(["tab", "node", "epoch", "close"])("VSYS-001 旧账单在 %s 后不能回填", async cause => {
  const f = await fixture(true);
  const pending = f.actions.select("存储空间");
  if (cause === "tab") f.actions.select("通用");
  if (cause === "node" || cause === "close") f.actions.dispose();
  if (cause === "epoch") f.switchConnection();
  f.reply("storage_stats", stats);
  await pending;
  expect(f.state.stats).toBeNull();
  expect(f.directory.system("N", f.node().epoch)).toBeUndefined();
  f.dispose();
});

it.each([false, true])("VSYS-002 账单与二次确认 remote=%s", async remote => {
  const f = await fixture(remote);
  await f.load();
  expect(f.state.stats?.dirs[0]?.path).toBe(remote ? null : "/private");
  expect(f.state.stats?.share).toBe(5);
  expect(JSON.stringify(f.state.stats?.warnings)).not.toContain("private");
  await f.actions.confirm();
  expect(f.calls("storage_compact_cold")).toHaveLength(0);
  f.state.confirmation = true;
  const pending = f.actions.confirm();
  await f.actions.confirm();
  expect(f.calls("storage_compact_cold")).toHaveLength(1);
  f.reply("storage_compact_cold", result);
  await new Promise(resolve => setTimeout(resolve, 0));
  f.reply("storage_stats", stats, remote);
  await pending;
  expect(f.state.compacted?.bytes).toBe(50);
  if (remote) expect(f.state.notice).toContain("刷新账单失败");
  else expect(f.state.stats?.total).toBe(1000);
  f.dispose();
});

it("VSYS-002 结果未知不自动重试", async () => {
  const f = await fixture();
  await f.load();
  f.state.confirmation = true;
  const pending = f.actions.confirm();
  f.reply("storage_compact_cold", {}, true);
  await pending;
  expect(f.state.notice).toContain("未知");
  expect(f.state.compacted).toBeNull();
  expect(f.calls("storage_compact_cold")).toHaveLength(1);
  f.dispose();
});

it.each(["", "~/file", "relative", "/a/", "/a/../x", "C:rel", "C:\\bad?.txt", "D:\\nul.txt", "/tmp/dir\\", "\\\\host\\share", "\\\\?\\C:\\x", "\\\\host\\share\\a’b", "/a\nb"])(
  "VSYS-003 非法备份路径 %j", async path => {
    expect(backupPath(path)).toBe(false);
    expect(restoreHint(path)).toBe("");
    const f = await fixture();
    f.actions.select("数据备份");
    await f.actions.backup(path);
    expect(f.calls("host_backup_create")).toHaveLength(0);
    f.dispose();
  });

it("VSYS-003 平台终端引用与回执归属", async () => {
  expect(restoreHint("\\\\host\\share\\a'b")).toBe("auri backup restore --input '\\\\host\\share\\a''b'");
  const path = "/tmp/a b'c.auribak";
  expect(restoreHint(path)).toBe("auri backup restore --input '/tmp/a b'\\''c.auribak'");
  expect(restoreHint("C:\\a b'c")).toBe("auri backup restore --input 'C:\\a b''c'");
  const f = await fixture();
  f.actions.select("数据备份");
  const pending = f.actions.backup(path);
  f.reply("host_backup_create", { outputPath: path, nodeId: "other", byteLen: 50, controlSchemaVersion: 2,
    identityFingerprint: "a".repeat(64), controlDbSha256: "b".repeat(64) });
  await pending;
  expect(f.state.backup).toBeNull();
  expect(f.state.notice).toContain("未知");
  f.dispose();
});

it("VSYS-003 诊断拒绝未知枚举、平台和敏感驱动标识", async () => {
  const f = await fixture();
  const pending = f.api.doctor();
  f.reply("host_doctor", { os: "private", arch: "private", keyProtection: "private", effectiveLogLevel: "private",
    pathEntriesCount: 2, trustTamperedCount: 0, harnesses: [{ harnessId: "pt_private" }] });
  const report = await pending;
  expect(JSON.stringify(report)).not.toContain("private");
  expect(report.drivers[0]?.id).toBe("未显示");
  f.dispose();
});

it("VSYS-003 远程端口拒绝本机管理", async () => {
  const f = await fixture(true);
  await expect(f.api.doctor()).rejects.toThrow();
  await expect(f.api.backup("/out")).rejects.toThrow();
  expect(f.calls("host_doctor")).toHaveLength(0);
  expect(f.calls("host_backup_create")).toHaveLength(0);
  f.dispose();
});
