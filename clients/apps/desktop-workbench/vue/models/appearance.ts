import { defineStore } from "pinia";
import { ref } from "vue";

export const themes = ["daylight", "obsidian", "slate"] as const;
export const widths = [720, 780, 920] as const;
export const modes = [["expanded", "全展开"], ["all", "标准"], ["compact", "精简"], ["zen", "专注"]] as const;

export const useAppearance = defineStore("appearance", () => {
  const theme = ref<typeof themes[number]>("daylight");
  const width = ref<typeof widths[number]>(780);
  const mode = ref<typeof modes[number][0]>("all");
  function cycleTheme() {
    theme.value = themes[(themes.indexOf(theme.value) + 1) % themes.length] ?? "daylight";
  }
  return { theme, width, mode, cycleTheme };
});
