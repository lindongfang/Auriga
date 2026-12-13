import { defineStore } from "pinia";
import { usePreferenceRuntime } from "./preferences";
import { ref } from "vue";

export const themes = ["daylight", "obsidian", "slate"] as const;
export const modes = [["expanded", "全展开"], ["all", "标准"], ["compact", "精简"], ["zen", "专注"]] as const;

const useWindowAppearance = defineStore("appearance", () => {
  const theme = ref<typeof themes[number]>("daylight");
  const mode = ref<typeof modes[number][0]>("all");
  function cycleTheme() {
    theme.value = themes[(themes.indexOf(theme.value) + 1) % themes.length] ?? "daylight";
  }
  function selectTheme(value: typeof theme.value) { theme.value = value; }
  function selectMode(value: typeof mode.value) { mode.value = value; }
  return { theme, mode, cycleTheme, selectTheme, selectMode };
});

export function useAppearance(...args: Parameters<typeof useWindowAppearance>) {
  const preferences = usePreferenceRuntime(...args);
  const store = useWindowAppearance(...args);
  return {
    get theme() { return store.theme; },
    get width() { return preferences.width; },
    get mode() { return store.mode; },
    cycleTheme: store.cycleTheme,
    selectTheme: store.selectTheme,
    selectWidth: preferences.selectWidth,
    selectMode: store.selectMode,
  };
}
