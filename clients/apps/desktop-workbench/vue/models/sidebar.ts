import { defineStore } from "pinia";
import { ref, reactive } from "vue";

const windowSidebar = defineStore("sidebar", () => {
  const priority = ref(false);
  const pinned = reactive(new Set<string>());
  const folded = reactive(new Set<string>());
  const expanded = reactive(new Set<string>());
  return { priority, pinned, folded, expanded };
});

export function useSidebar(node: string, epoch: string) {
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
    get priority() { return state.priority; },
    choose(priority: boolean) { state.priority = priority; },
    pinned: flag(state.pinned), folded: flag(state.folded), expanded: flag(state.expanded),
  };
}
