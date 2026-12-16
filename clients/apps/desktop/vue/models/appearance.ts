import { defineStore } from "pinia";
import { usePreferenceRuntime } from "./preferences";
import { ref } from "vue";

export const themes = ["daylight", "obsidian", "slate"] as const;
type Theme = typeof themes[number];
export const themeNames: Readonly<Record<Theme, string>> = {
  daylight: "明亮白昼", obsidian: "深空黑", slate: "深海蓝灰",
};
export const themeAliases: Readonly<Record<Theme, string>> = {
  daylight: "日光", obsidian: "黑曜石", slate: "岩灰",
};
/** 执行过程 4 档显示模式单一真源（对齐原型 2 字短名 + 4 字副标 + 说明）。 */
export const modes = [["expanded", "详尽"], ["all", "标准"], ["compact", "精简"], ["zen", "专注"]] as const;
export type DisplayMode = typeof modes[number][0];

export const modeMeta: Record<DisplayMode, {
  readonly shortLabel: string;
  readonly label: string;
  readonly desc: string;
}> = {
  expanded: { shortLabel: "详尽", label: "全部展开", desc: "流式输出全过程，完成后保持展开并显示每步耗时" },
  all: { shortLabel: "标准", label: "汇总步骤", desc: "流式输出全过程，思考与步骤完成后自动折叠" },
  compact: { shortLabel: "精简", label: "折叠步骤", desc: "流式输出全过程，各步先单独折叠，再整体收起" },
  zen: { shortLabel: "专注", label: "聚焦对话", desc: "流式打印当前步骤（不折叠），完成后只留对话与待办" },
};

const useWindowAppearance = defineStore("appearance", () => {
  const theme = ref<Theme>("daylight");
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
