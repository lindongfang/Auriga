import { ContractCommandError } from "@auriga/contract-client";
import type { HarnessConfigUpdateParams, MultiNodeSessionManager } from "@auriga/contract-client";
import type { Driver } from "../../shared/drivers";

export function driverApi(manager: MultiNodeSessionManager, node: string, request: () => string,
  write: <T>(submit: () => Promise<T>) => Promise<T>, writing: () => boolean) {
  return {
    rejected(error: unknown) {
      return error instanceof ContractCommandError &&
        ["unauthorized", "invalid_request", "capability_unsupported"].includes(error.category);
    },
    async list() {
      if (writing()) throw new Error("请在操作结束后刷新");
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
      return { rows, catalog };
    },
    update: (payload: HarnessConfigUpdateParams) => write(async () => {
      const r = await manager.sendCommand(node, request(), "harness_config_update", payload);
      if (r.harnessId !== payload.harnessId || r.enabled !== payload.enabled) throw new Error("未确认更新");
      return "配置已保存";
    }),
    remove: (harnessId: string) => write(async () => {
      const r = await manager.sendCommand(node, request(), "harness_config_remove", { harnessId });
      if (r.harnessId !== harnessId || r.removed !== true) throw new Error("未确认移除");
      return "已移除驱动";
    }),
    reload: () => write(async () => {
      const r = await manager.sendCommand(node, request(), "harness_reload_env", {});
      if (![r.envRevision, r.pathEntriesCount, r.reloadedAtMs].every(n => Number.isSafeInteger(n) && n >= 0) ||
          !Array.isArray(r.reloadedHarnessIds)) throw new Error("未确认重载");
      return "已重载环境 · 修订 " + r.envRevision + " · PATH 目录 " + r.pathEntriesCount +
        " · 更新驱动 " + r.reloadedHarnessIds.length;
    }),
  };
}
