import { createPinia } from "pinia";
import { expect, it } from "vitest";
import { usePreferences } from "../../apps/desktop-workbench/vue/models";

import { usePreferenceRuntime } from "../../apps/desktop-workbench/vue/models/preferences";

const oldWidth = "auriga.workbench.readingWidthPx";
const oldMode = "auriga.workbench.sidebarViewMode";
const oldPaths = "auriga.desktop.nodeRecentWorkspaces.v1";
const width = "auriga.vue.readingWidthPx.v1";
const mode = "auriga.vue.sidebarViewMode.v1";
const paths = "auriga.vue.recent.v1.";
function fixture() {
  const data = new Map([[oldWidth, "920"], [oldMode, "priority"], [oldPaths, JSON.stringify({
    A: [" /a ", "/A", "/a/", "C:\\Work", "c:/work/", null, "", "/a\nb", "/b", "/c", "/d", "/e"], B: ["/other"],
  })]]);
  const writes: string[] = [];
  const open = () => {
    const store = usePreferenceRuntime(createPinia());
    store.restore(() => ({
      getItem(key) { return data.get(key) ?? null; },
      setItem(key, value) { writes.push(key); data.set(key, value); },
    }));
    return store;
  };
  return { data, writes, open };
}

it("VPREF-001 只继承缺失项，重开不回写，损坏按项降级", () => {
  const { data, open, writes } = fixture();
  expect(Object.keys(usePreferences(createPinia())).sort()).toEqual(["notice", "recent"]);
  const original = [...data];
  const prefs = open();
  expect([prefs.width, prefs.priority]).toEqual([920, true]);
  expect(writes).toEqual([]);
  prefs.selectWidth(720);
  prefs.choose(false);
  for (let i = 0; i < 2; i++) {
    const next = open();
    expect([next.width, next.priority]).toEqual([720, false]);
  }
  expect(writes).toEqual([width, mode]);
  expect([...data].slice(0, 3)).toEqual(original);
  data.set(width, "720px");
  data.set(mode, "archive");
  data.set(paths + "A", "{");
  expect([open().width, open().priority, open().recent("A"), open().recent("B")]).toEqual([780, false, [], ["/other"]]);
  data.clear();
  expect([open().width, open().priority, open().recent("A")]).toEqual([780, false, []]);
  data.set(oldWidth, "0");
  data.set(oldMode, "archive");
  data.set(oldPaths, "{");
  expect([open().width, open().priority, open().recent("A")]).toEqual([780, false, []]);
  expect(writes).toEqual([width, mode]);
});

it("VPREF-001 访问、读、写失败时仍可使用，无异常正文", () => {
  const fail = () => { throw Error("private-marker"); };
  for (const access of [fail, () => ({ getItem: fail, setItem: fail }), () => ({ getItem: () => null, setItem: fail })]) {
    const prefs = usePreferenceRuntime(createPinia());
    prefs.restore(access);
    prefs.selectWidth(920);
    prefs.choose(true);
    prefs.remember("A", "/a");
    expect([prefs.width, prefs.priority, prefs.recent("A"), prefs.recent("B")]).toEqual([920, true, ["/a"], []]);
    expect(prefs.notice).toBe("偏好未保存，当前窗口仍可使用。");
  }
});

it("VPREF-002 路径去重、置顶、限长与按节点保存", () => {
  const { open, writes } = fixture();
  const prefs = open();
  expect(prefs.recent("__proto__")).toEqual([]);
  expect(prefs.recent("A")).toEqual(["/a", "/A", "C:\\Work", "/b", "/c", "/d"]);
  prefs.remember("A", "c:/work");
  prefs.remember("A", "/new");
  expect(open().recent("A")).toEqual(["/new", "c:/work", "/a", "/A", "/b", "/c"]);
  expect(open().recent("B")).toEqual(["/other"]);
  expect(writes).toEqual([paths + "A", paths + "A"]);
});
