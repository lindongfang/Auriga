import { defineStore } from "pinia";
import { usePreferenceRuntime } from "./preferences";
import { reactive } from "vue";

const windowSidebar = defineStore("sidebar", () => {
  const pinned = reactive(new Set<string>());
  const folded = reactive(new Set<string>());
  const expanded = reactive(new Set<string>());
  return { pinned, folded, expanded };
});

export function useSidebar(node: string, epoch: string) {
  const preferences = usePreferenceRuntime();
  const state = windowSidebar();
  const key = (path: string) => JSON.stringify([node, epoch, path]);
  function flag(set: Set<string>) {
    return {
      has: (path: string) => set.has(key(path)),
      set(path: string, enabled: boolean) {
        if (enabled) set.add(key(path));
        else set.delete(key(path));
      },
    };
  }
  return {
    get priority() { return preferences.priority; },
    choose: preferences.choose,
    pinned: flag(state.pinned), folded: flag(state.folded), expanded: flag(state.expanded),
  };
}
