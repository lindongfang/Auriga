import { describe, expect, it } from "vitest";
import {
  PROTOCOL_VERSION,
  type NativeHarnessStorageRef,
  type StorageStatsResult,
} from "@auriga/contract-client";
import {
  canAccessNodeStorage,
  formatBpsPercent,
  formatBytes,
  formatCompactResultFeedback,
  formatNativePathDisplay,
  formatTranscriptPagesSummary,
  isRedactedNativePath,
  summarizeSoftWarnings,
} from "../../apps/desktop-workbench/src/workbench/storage-helpers.js";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";

function makeStats(overrides: Partial<StorageStatsResult> = {}): StorageStatsResult {
  return {
    controlDbBytes: 131_072,
    transcriptDbBytes: 4_194_304,
    transcriptWalBytes: 524_288,
    transcriptUsedBytes: 3_932_160,
    transcriptFreelistBytes: 262_144,
    transcriptFreelistPages: 64,
    transcriptPageCount: 1024,
    transcriptPageSize: 4096,
    subagentEventsBytes: 1_048_576,
    subagentShareBps: 2500,
    blobsTotalBytes: 3_145_728,
    blobsAttachmentsBytes: 1_048_576,
    blobsInlineMediaBytes: 1_048_576,
    blobsOffloadedTextBytes: 1_048_576,
    blobsEphemeralBytes: 0,
    aurigaManagedTotalBytes: 7_995_392,
    diskAvailableBytes: 2_147_483_648,
    nativeHarnessDirs: [],
    softWarnings: [],
    eligibleArchivedSessions: 2,
    eligibleSettledSubagents: 3,
    alreadyCompactedItems: 1,
    autoCompactEnabled: false,
    ...overrides,
  };
}

describe("WKBN-014 storage-helpers 纯逻辑与多节点 Mock 存储契约测试", () => {
  it("formatBytes 正确格式化 B/KiB/MiB/GiB/TiB 并对异常数字安全降级", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-128)).toBe("0 B");
    expect(formatBytes(Number.NaN)).toBe("0 B");
    expect(formatBytes(Number.POSITIVE_INFINITY)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1 KiB");
    expect(formatBytes(1536)).toBe("1.5 KiB");
    expect(formatBytes(1024 * 1024 * 2.25)).toBe("2.25 MiB");
    expect(formatBytes(1024 ** 3 * 5)).toBe("5 GiB");
    expect(formatBytes(1024 ** 4 * 2)).toBe("2 TiB");
  });

  it("formatBpsPercent 精确转换万分比并对越界值安全钳制", () => {
    expect(formatBpsPercent(0)).toBe("0.00%");
    expect(formatBpsPercent(-100)).toBe("0.00%");
    expect(formatBpsPercent(Number.NaN)).toBe("0.00%");
    expect(formatBpsPercent(75)).toBe("0.75%");
    expect(formatBpsPercent(2450)).toBe("24.50%");
    expect(formatBpsPercent(10_000)).toBe("100.00%");
    expect(formatBpsPercent(15_000)).toBe("100.00%");
  });

  it("isRedactedNativePath 与 formatNativePathDisplay 严格识别并隐藏脱敏路径", () => {
    const redactedNull: NativeHarnessStorageRef = {
      harnessId: "codex",
      displayPath: null,
      byteLen: 1024,
      fileCount: 3,
      truncated: false,
    };
    const redactedBlank: NativeHarnessStorageRef = {
      harnessId: "pi",
      displayPath: "   ",
      byteLen: 512,
      fileCount: 1,
      truncated: false,
    };
    const localRef: NativeHarnessStorageRef = {
      harnessId: "codex",
      displayPath: "C:\\Users\\alice\\.codex",
      byteLen: 4096,
      fileCount: 12,
      truncated: true,
    };

    expect(isRedactedNativePath(redactedNull)).toBe(true);
    expect(isRedactedNativePath(redactedBlank)).toBe(true);
    expect(isRedactedNativePath(localRef)).toBe(false);

    expect(formatNativePathDisplay(redactedNull)).toContain("脱敏");
    expect(formatNativePathDisplay(redactedBlank)).toContain("脱敏");
    expect(formatNativePathDisplay(localRef)).toBe("C:\\Users\\alice\\.codex");
  });

  it("summarizeSoftWarnings 支持已知告警并安全降级未知 kind: 'unknown'", () => {
    const empty = summarizeSoftWarnings(makeStats({ softWarnings: [] }));
    expect(empty.hasWarnings).toBe(false);
    expect(empty.count).toBe(0);
    expect(empty.items).toEqual([]);

    const mixed = summarizeSoftWarnings(
      makeStats({
        softWarnings: [
          {
            kind: "snapshot_exceeds_soft_limit",
            thresholdBytes: 10 * 1024 ** 3,
            actualBytes: 12 * 1024 ** 3,
            message: "快照占用超过 10 GiB",
          },
          {
            kind: "disk_low_space",
            thresholdBytes: 5 * 1024 ** 3,
            actualBytes: 2 * 1024 ** 3,
            message: "",
          },
          {
            kind: "unknown",
            thresholdBytes: 1024,
            actualBytes: 2048,
            message: "未来版本新增告警描述",
          },
        ],
      }),
    );

    expect(mixed.hasWarnings).toBe(true);
    expect(mixed.count).toBe(3);
    expect(mixed.pillLabel).toContain("3");
    expect(mixed.items[0]?.isUnknownKind).toBe(false);
    expect(mixed.items[1]?.detail).toContain("2 GiB");
    expect(mixed.items[1]?.detail).toContain("5 GiB");
    expect(mixed.items[2]?.isUnknownKind).toBe(true);
    expect(mixed.items[2]?.title).toContain("未知告警类型");
    expect(mixed.items[2]?.detail).toBe("未来版本新增告警描述");
  });

  it("canAccessNodeStorage 与汇总格式化辅助函数行为稳定", () => {
    expect(canAccessNodeStorage("local_owner")).toBe(true);
    expect(canAccessNodeStorage("local_admin")).toBe(true);
    expect(canAccessNodeStorage("remote_client")).toBe(true);
    expect(canAccessNodeStorage("remote_notifier")).toBe(false);
    expect(canAccessNodeStorage("unknown")).toBe(false);
    expect(canAccessNodeStorage(null)).toBe(false);
    expect(canAccessNodeStorage(undefined)).toBe(false);

    const pagesSummary = formatTranscriptPagesSummary(makeStats());
    expect(pagesSummary).toContain("960 页");
    expect(pagesSummary).toContain("空闲 64 页");

    const zeroCompact = formatCompactResultFeedback({
      compactedItems: 0,
      compactedSessions: 0,
      compactedSubagents: 0,
      freedLogicalBytes: 0,
      freedBlobBytes: 0,
      freedBlobFiles: 0,
      skippedActiveSessions: 1,
      vacuumReclaimedPages: 0,
    });
    expect(zeroCompact).toContain("无可折叠");
    expect(zeroCompact).toContain("1 个活跃运行中会话");

    const okCompact = formatCompactResultFeedback({
      compactedItems: 8,
      compactedSessions: 2,
      compactedSubagents: 1,
      freedLogicalBytes: 2048,
      freedBlobBytes: 1024,
      freedBlobFiles: 3,
      skippedActiveSessions: 0,
      vacuumReclaimedPages: 12,
    });
    expect(okCompact).toContain("折叠 8 条");
    expect(okCompact).toContain("2 KiB");
    expect(okCompact).toContain("1 KiB");
    expect(okCompact).toContain("12 个空闲页");
  });

  it("MockWorkbenchTransport 严格对齐四类 Scope 对 storage_stats / storage_compact_cold 的脱敏与拦截", async () => {
    const hello = {
      protocolVersion: PROTOCOL_VERSION,
      productVersion: "0.1.0",
      clientKind: "local_workbench" as const,
      features: ["cursor_stream", "sessions_summary"],
    };

    const ownerMock = createMockWorkbenchTransport("local_owner");
    await ownerMock.transport.handshake(hello);
    const ownerStats = await ownerMock.transport.sendCommand("st-1", "storage_stats", {});
    expect(ownerStats.nativeHarnessDirs.some((d) => d.displayPath !== null)).toBe(true);
    const compactRes = await ownerMock.transport.sendCommand("cmp-1", "storage_compact_cold", {
      archivedMinAgeDays: 0,
      subagentMinAgeDays: 0,
    });
    expect(compactRes.compactedItems).toBeGreaterThan(0);

    const remoteMock = createMockWorkbenchTransport("remote_client");
    await remoteMock.transport.handshake(hello);
    const remoteStats = await remoteMock.transport.sendCommand("st-2", "storage_stats", {});
    expect(remoteStats.nativeHarnessDirs.every((d) => d.displayPath === null)).toBe(true);

    const notifierMock = createMockWorkbenchTransport("remote_notifier");
    await notifierMock.transport.handshake(hello);
    await expect(notifierMock.transport.sendCommand("st-3", "storage_stats", {})).rejects.toMatchObject({
      category: "unauthorized",
    });
    await expect(
      notifierMock.transport.sendCommand("cmp-2", "storage_compact_cold", {}),
    ).rejects.toMatchObject({
      category: "unauthorized",
    });
  });
});
