import type { MultiNodeSessionManager } from "@auriga/contract-client";
import { ContractCommandError } from "@auriga/contract-client";
import { gatewayApi } from "./gateway";
import { driverApi, type DriverNamesTracker } from "./drivers";
import { backupPath } from "../../shared/system";

function safe(value: unknown) {
  if (typeof value !== "string" || !/^[\p{L}\d_ .-]{1,96}$/u.test(value) ||
      /pt_|sk-|bearer|private key|password|token|secret/i.test(value)) return "未显示";
  return value;
}
function allowed(value: string, values: readonly string[]) {
  return typeof value === "string" && values.includes(value.toLowerCase()) ? value : "未显示";
}

function number(value: number) {
  if (!Number.isSafeInteger(value) || value < 0) throw new Error("统计字段无效");
  return value;
}

export function systemApi(manager: MultiNodeSessionManager, nodeId: string, valid: () => boolean,
  local: boolean, version: string, driverNames?: DriverNamesTracker) {
  function id(admin = false) {
    if (!valid() || (admin && !local)) throw new Error("操作不可用");
    return crypto.randomUUID();
  }
  let writing = false;
  let stopping = false;
  async function write<T>(submit: () => Promise<T>) {
    if (writing) throw new Error("操作进行中");
    writing = true;
    try { return await submit(); } finally { writing = false; }
  }
  return {
    rejected(error: unknown) {
      return error instanceof ContractCommandError &&
        ["unauthorized", "invalid_request", "capability_unsupported"].includes(error.category);
    },
    gateway: gatewayApi(manager, nodeId, () => id(true), write),
    drivers: driverApi(manager, nodeId, () => id(true), write, () => writing, driverNames),
    local, valid, version: version ? safe(version) : "未提供",
    stopping: () => stopping,
    shutdown: () => write(async () => {
      if (stopping) throw new Error("正在停机");
      const r = await manager.sendCommand(nodeId, id(true), "host_shutdown", {});
      if (r.accepted === true) stopping = true;
      return stopping;
    }),
    async stats() {
      const data = await manager.sendCommand(nodeId, id(), "storage_stats", {});
      return {
        total: number(data.aurigaManagedTotalBytes), available: data.diskAvailableBytes == null ? null : number(data.diskAvailableBytes),
        metrics: ([
          ["控制数据库", data.controlDbBytes], ["会话数据库", data.transcriptDbBytes], ["写前日志 WAL", data.transcriptWalBytes],
          ["已用空间", data.transcriptUsedBytes], ["空闲页空间", data.transcriptFreelistBytes], ["每页", data.transcriptPageSize],
          ["子代理事件", data.subagentEventsBytes], ["文件合计", data.blobsTotalBytes],
          ["附件", data.blobsAttachmentsBytes], ["内联媒体", data.blobsInlineMediaBytes],
          ["外置文本", data.blobsOffloadedTextBytes], ["临时文件", data.blobsEphemeralBytes],
        ] as const).map(([label, bytes]) => ({ label, bytes: number(bytes) })),
        free: number(data.transcriptFreelistPages), pages: number(data.transcriptPageCount),
        share: number(data.subagentShareBps) / 100, archived: number(data.eligibleArchivedSessions),
        settled: number(data.eligibleSettledSubagents), compacted: number(data.alreadyCompactedItems),
        auto: data.autoCompactEnabled === true,
        dirs: data.nativeHarnessDirs.map(d => ({ name: safe(d.harnessId), bytes: number(d.byteLen),
          count: number(d.fileCount), truncated: d.truncated, path: local ? d.displayPath : null })),
        warnings: data.softWarnings.map(w => ({ kind: w.kind === "disk_low_space" ? "磁盘空间不足" :
          w.kind === "snapshot_exceeds_soft_limit" ? "快照超过软水位" : "存储水位提醒",
          threshold: number(w.thresholdBytes), actual: number(w.actualBytes) })),
      };
    },
    compact: () => write(async () => {
      const r = await manager.sendCommand(nodeId, id(), "storage_compact_cold", {});
      return { items: number(r.compactedItems), sessions: number(r.compactedSessions), agents: number(r.compactedSubagents),
        logical: number(r.freedLogicalBytes), files: number(r.freedBlobFiles), bytes: number(r.freedBlobBytes),
        skipped: number(r.skippedActiveSessions), pages: number(r.vacuumReclaimedPages) };
    }),
    async doctor() {
      const r = await manager.sendCommand(nodeId, id(true), "host_doctor", {});
      return {
        os: allowed(r.os, ["macos", "linux", "windows"]),
        arch: allowed(r.arch, ["aarch64", "x86_64", "x86", "arm", "riscv64", "powerpc64", "s390x", "loongarch64"]), dataDir: r.dataDirOk === true,
        paths: number(r.pathEntriesCount), keyring: r.keyringAvailable === true, protection: allowed(r.keyProtection, ["hardware_non_exportable", "os_protected_user_store", "degraded_key_file", "unknown"]),
        degraded: r.keyDegraded === true, trust: number(r.trustTamperedCount),
        level: allowed(r.effectiveLogLevel, ["off", "error", "warn", "info", "debug", "trace", "unknown"]), elevated: r.logLevelElevated === true,
        drivers: r.harnesses.map(h => ({ id: typeof h.harnessId === "string" && /^[a-z0-9][a-z0-9_-]{0,31}$/.test(h.harnessId) ? safe(h.harnessId) : "未显示", enabled: h.enabled === true,
          found: h.binaryFound === true, probe: h.acpProbeOk == null ? "未探测" : h.acpProbeOk ? "通过" : "失败" })),
      };
    },
    backup: (outputPath: string) => write(async () => {
      if (!backupPath(outputPath)) throw new Error("路径不可用");
      const r = await manager.sendCommand(nodeId, id(true), "host_backup_create", { outputPath });
      if (r.outputPath !== outputPath || r.nodeId !== nodeId ||
          !/^[a-f0-9]{64}$/i.test(r.controlDbSha256) || !/^[a-f0-9]{64}$/i.test(r.identityFingerprint)) {
        throw new Error("备份未确认");
      }
      return { path: outputPath, fingerprint: r.identityFingerprint, hash: r.controlDbSha256,
        schema: number(r.controlSchemaVersion), bytes: number(r.byteLen) };
    }),
  };
}
export type SystemApi = ReturnType<typeof systemApi>;
