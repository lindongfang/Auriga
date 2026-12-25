import type { HarnessConfigUpdateParams, HarnessRuntimeConfigItem, MultiNodeSessionManager } from "@auriga/contract-client";
import type { Driver } from "../../shared/drivers";

export interface DriverNamesTracker {
  begin(): number;
  commit(ticket: number, harnesses: readonly Pick<HarnessRuntimeConfigItem, "harnessId" | "displayName">[]): void;
  evict(harnessId: string): void;
  invalidatePending(): void;
}

/**
 * 仅从所属节点已集成的 harnesses 列表提取完整 harnessId 到有效 displayName 的冻结映射。
 * 绝不消费未安装的 availableCatalog；若载荷异常或含重复 harnessId 则拒收。
 */
export function extractHarnessNames(
  harnesses: readonly Pick<HarnessRuntimeConfigItem, "harnessId" | "displayName">[] | unknown,
): Readonly<Record<string, string>> | undefined {
  if (!Array.isArray(harnesses)) return undefined;
  const seen = new Set<string>();
  const names: Record<string, string> = {};
  for (const item of harnesses) {
    if (!item || typeof item !== "object") return undefined;
    const id = (item as { harnessId?: unknown }).harnessId;
    if (typeof id !== "string" || !id.trim() || seen.has(id)) return undefined;
    seen.add(id);
    const rawName = (item as { displayName?: unknown }).displayName;
    if (typeof rawName === "string") {
      const displayName = rawName.trim();
      if (displayName) {
        Object.defineProperty(names, id, {
          value: displayName,
          enumerable: true,
          configurable: false,
          writable: false,
        });
      }
    }
  }
  return Object.freeze(names);
}

export function driverApi(manager: MultiNodeSessionManager, node: string, request: () => string,
  write: <T>(submit: () => Promise<T>) => Promise<T>, writing: () => boolean,
  driverNames?: DriverNamesTracker) {
  return {
    async list() {
      if (writing()) throw new Error("请在操作结束后刷新");
      const ticket = driverNames?.begin();
      const result = await manager.sendCommand(node, request(), "harness_config_list", {});
      const rows = result.harnesses.map((h): Driver => {
        const custom = h.source === "declarative_acp";
        const args = custom || h.capabilities.driverTrack === "standard_acp" || h.customArgs?.length
          ? h.customArgs ?? [] : undefined;
        return { id: h.harnessId, name: h.displayName ?? "", enabled: h.enabled, custom,
          removable: h.removable === true && h.source !== "builtin_plugin", args,
          program: h.customProgram ?? "", detected: h.detectedProgram ?? "",
          permission: h.defaultPermissionMode ?? "", modes: h.capabilities.permissionModes ?? [] };
      });
      const ids = new Set(rows.map(r => r.id));
      const catalog = (result.availableCatalog ?? []).filter(c => c.integrated === false && !ids.has(c.harnessId))
        .map(c => ({ id: c.harnessId, name: c.displayName, installed: c.installed }));
      if (ids.size !== rows.length || new Set(catalog.map(c => c.id)).size !== catalog.length)
        throw new Error("目录有重复项");
      if (ticket !== undefined) driverNames?.commit(ticket, result.harnesses);
      return { rows, catalog };
    },
    update: (payload: HarnessConfigUpdateParams) => write(async () => {
      const r = await manager.sendCommand(node, request(), "harness_config_update", payload);
      if (r.harnessId !== payload.harnessId || r.enabled !== payload.enabled) throw new Error("未确认更新");
      if (payload.displayName !== undefined) driverNames?.evict(payload.harnessId);
      else driverNames?.invalidatePending();
      return "配置已保存";
    }),
    remove: (harnessId: string) => write(async () => {
      const r = await manager.sendCommand(node, request(), "harness_config_remove", { harnessId });
      if (r.harnessId !== harnessId || r.removed !== true) throw new Error("未确认移除");
      driverNames?.evict(harnessId);
      return "已移除驱动";
    }),
    reload: () => write(async () => {
      const r = await manager.sendCommand(node, request(), "harness_reload_env", {});
      if (![r.envRevision, r.pathEntriesCount, r.reloadedAtMs].every(n => Number.isSafeInteger(n) && n >= 0) ||
          !Array.isArray(r.reloadedHarnessIds)) throw new Error("未确认重载");
      driverNames?.invalidatePending();
      return "已重载环境 · 修订 " + r.envRevision + " · PATH 目录 " + r.pathEntriesCount +
        " · 更新驱动 " + r.reloadedHarnessIds.length;
    }),
  };
}
