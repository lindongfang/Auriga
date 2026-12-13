import { defineStore } from "pinia";
import { ref } from "vue";

export const themes = ["daylight", "obsidian", "slate"] as const;
export const widths = [720, 780, 920] as const;
export const modes = [["expanded", "全展开"], ["all", "标准"], ["compact", "精简"], ["zen", "专注"]] as const;

const useWindowAppearance = defineStore("appearance", () => {
  const theme = ref<typeof themes[number]>("daylight");
  const width = ref<typeof widths[number]>(780);
  const mode = ref<typeof modes[number][0]>("all");
  function cycleTheme() {
    theme.value = themes[(themes.indexOf(theme.value) + 1) % themes.length] ?? "daylight";
  }
  function selectTheme(value: typeof theme.value) { theme.value = value; }
  function selectWidth(value: typeof width.value) { width.value = value; }
  function selectMode(value: typeof mode.value) { mode.value = value; }
  return { theme, width, mode, cycleTheme, selectTheme, selectWidth, selectMode };
});

export function useAppearance(...args: Parameters<typeof useWindowAppearance>) {
  const store = useWindowAppearance(...args);
  return {
    get theme() { return store.theme; },
    get width() { return store.width; },
    get mode() { return store.mode; },
    cycleTheme: store.cycleTheme,
    selectTheme: store.selectTheme,
    selectWidth: store.selectWidth,
    selectMode: store.selectMode,
  };
}
