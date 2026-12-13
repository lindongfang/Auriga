import { defineStore } from "pinia";
import { ref } from "vue";

import type { DirectoryNode } from "../shared/directory";

type FolderScope = Pick<DirectoryNode, "nodeId" | "epoch" | "local" | "status">;
export const widths = [720, 780, 920] as const;
type Width = typeof widths[number];
type StorageAccess = () => Pick<Storage, "getItem" | "setItem">;

const reading = "auriga.vue.readingWidthPx.v1";
const sidebar = "auriga.vue.sidebarViewMode.v1";
const directories = "auriga.vue.recent.v1.";

function clean(items: unknown): string[] {
  const paths = new Map<string, string>();
  if (!Array.isArray(items)) return [];
  for (const item of items) {
    if (typeof item !== "string" || !item.trim() || /\p{Cc}/u.test(item)) continue;
    const path = item.trim();
    const windows = /^[a-z]:[\\/]|^\\\\/i.test(path);
    const normalized = windows ? path.replaceAll("\\", "/").toLowerCase() : path;
    const key = normalized.replace(/\/+$/, "") || "/";
    if (!paths.has(key)) paths.set(key, path);
    if (paths.size === 6) break;
  }
  return [...paths.values()];
}

const useStore = defineStore("preferences", () => {
  let access: StorageAccess | undefined;
  const width = ref<Width>(780);
  const priority = ref(false);
  const notice = ref("");
  const unsaved = new Map<string, string[]>();

  function read(key: string) {
    try {
      return access?.().getItem(key) ?? null;
    } catch {
      notice.value ||= "无法读取本机偏好，当前窗口仍可使用。";
      return undefined;
    }
  }
  function save(key: string, value: string) {
    try {
      if (!access) return false;
      access().setItem(key, value);
      return true;
    } catch {
      notice.value = "偏好未保存，当前窗口仍可使用。";
      return false;
    }
  }
  function restore(storage: StorageAccess) {
    if (access) return;
    access = storage;
    const value = read(reading);
    const size = value === null ? read("auriga.workbench.readingWidthPx") : value;
    width.value = widths.find(px => String(px) === size) ?? 780;
    const mode = read(sidebar);
    priority.value = (mode === null ? read("auriga.workbench.sidebarViewMode") : mode) === "priority";
  }
  function selectWidth(size: Width) {
    width.value = size;
    save(reading, String(size));
  }
  function choose(enabled: boolean) {
    priority.value = enabled;
    save(sidebar, enabled ? "priority" : "hierarchy");
  }
  const remote = new Map<string, { epoch: string; paths: string[] }>();
  function syncFolders(nodes: readonly FolderScope[]) {
    const current = new Set<string>();
    for (const { local, status, epoch, nodeId } of nodes) {
      if (local || status !== "ready") continue;
      current.add(nodeId);
      if (remote.get(nodeId)?.epoch !== epoch) remote.set(nodeId, { epoch, paths: [] });
    }
    for (const id of remote.keys()) if (!current.has(id)) remote.delete(id);
  }
  function recent(scope: FolderScope): readonly string[] {
    if (scope.status !== "ready") return [];
    const node = scope.nodeId;
    if (!scope.local) {
      const entry = remote.get(node);
      return entry?.epoch === scope.epoch ? [...entry.paths] : [];
    }
    const pending = unsaved.get(node);
    if (pending) return [...pending];
    try {
      const value = read(directories + node);
      if (value !== null) return value ? clean(JSON.parse(value)) : [];
      const legacy: unknown = JSON.parse(read("auriga.desktop.nodeRecentWorkspaces.v1") ?? "null");
      return legacy && typeof legacy === "object" && !Array.isArray(legacy) && Object.hasOwn(legacy, node)
        ? clean((legacy as Record<string, unknown>)[node]) : [];
    } catch {
      return [];
    }
  }
  function remember(scope: FolderScope, path: string) {
    if (scope.status !== "ready" || !clean([path]).length) return;
    const node = scope.nodeId;
    const paths = clean([path, ...recent(scope)]);
    if (!scope.local) {
      const entry = remote.get(node);
      if (entry?.epoch === scope.epoch) entry.paths = paths;
      return;
    }
    if (save(directories + node, JSON.stringify(paths))) unsaved.delete(node);
    else unsaved.set(node, paths);
  }
  return { width, priority, notice, restore, selectWidth, choose, syncFolders, recent, remember };
});

export function usePreferences(...args: Parameters<typeof useStore>) {
  const store = useStore(...args);
  return { get notice() { return store.notice; }, recent: store.recent };
}

export function usePreferenceRuntime(...args: Parameters<typeof useStore>) {
  const store = useStore(...args);
  return {
    syncFolders: store.syncFolders, restore: store.restore, remember: store.remember, recent: store.recent,
    selectWidth: store.selectWidth, choose: store.choose,
    get notice() { return store.notice; },
    get width() { return store.width; },
    get priority() { return store.priority; },
    dismiss() { store.notice = ""; },
  };
}
