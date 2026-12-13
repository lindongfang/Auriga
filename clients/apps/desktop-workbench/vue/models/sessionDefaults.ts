import { defineStore } from "pinia";
import { reactive } from "vue";
import type { DirectoryNode } from "../shared/directory";

function identity(node: DirectoryNode) {
  if (node.status !== "ready" || !node.settings || node.settings === "basic") return;
  if (node.local) return JSON.stringify(["local", node.nodeId]);
  const remote = node.remote;
  return JSON.stringify(["remote", node.nodeId, remote?.added || node.epoch, remote?.fingerprint]);
}

const useWindowDefaults = defineStore("session-defaults", () => {
  const isolated = reactive(new Set<string>());
  function enabled(node: DirectoryNode) {
    const key = identity(node);
    return !!key && isolated.has(key);
  }
  function toggle(node: DirectoryNode) {
    const key = identity(node);
    if (!key) return;
    if (isolated.has(key)) isolated.delete(key);
    else isolated.add(key);
  }
  return { isolated, enabled, toggle };
});

export function useSessionDefaults() {
  return { enabled: useWindowDefaults().enabled };
}

export function useWorktreeToggle() {
  return useWindowDefaults().toggle;
}
