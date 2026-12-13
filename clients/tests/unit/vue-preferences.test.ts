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
const local = (nodeId: string) => ({ nodeId, epoch: "local", local: true, status: "ready" as const });
function fixture() {
  const data = new Map([[oldWidth, "920"], [oldMode, "priority"], [oldPaths, JSON.stringify({
    A: [" /a ", "/A", "/a/", "C:\\Work", "c:/work/", null, "", "/a\nb", "/b", "/c", "/d", "/e"], B: ["/other"],
  })]]);
  const reads: string[] = [];
  const writes: string[] = [];
  const open = () => {
    const store = usePreferenceRuntime(createPinia());
    store.restore(() => ({
      getItem(key) { reads.push(key); return data.get(key) ?? null; },
      setItem(key, value) { writes.push(key); data.set(key, value); },
    }));
    return store;
  };
  return { data, reads, writes, open };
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
  expect([open().width, open().priority, open().recent(local("A")), open().recent(local("B"))]).toEqual([780, false, [], ["/other"]]);
  data.clear();
  expect([open().width, open().priority, open().recent(local("A"))]).toEqual([780, false, []]);
  data.set(oldWidth, "0");
  data.set(oldMode, "archive");
  data.set(oldPaths, "{");
  expect([open().width, open().priority, open().recent(local("A"))]).toEqual([780, false, []]);
  expect(writes).toEqual([width, mode]);
});

it("VPREF-001 访问、读、写失败时仍可使用，无异常正文", () => {
  const fail = () => { throw Error("private-marker"); };
  for (const access of [fail, () => ({ getItem: fail, setItem: fail }), () => ({ getItem: () => null, setItem: fail })]) {
    const prefs = usePreferenceRuntime(createPinia());
    prefs.restore(access);
    prefs.selectWidth(920);
    prefs.choose(true);
    prefs.remember(local("A"), "/a");
    expect([prefs.width, prefs.priority, prefs.recent(local("A")), prefs.recent(local("B"))]).toEqual([920, true, ["/a"], []]);
    expect(prefs.notice).toBe("偏好未保存，当前窗口仍可使用。");
  }
});

it("VPREF-002 路径去重、置顶、限长与按节点保存", () => {
  const { open, writes } = fixture();
  const prefs = open();
  expect(prefs.recent(local("__proto__"))).toEqual([]);
  expect(prefs.recent(local("A"))).toEqual(["/a", "/A", "C:\\Work", "/b", "/c", "/d"]);
  prefs.remember(local("A"), "c:/work");
  prefs.remember(local("A"), "/new");
  expect(open().recent(local("A"))).toEqual(["/new", "c:/work", "/a", "/A", "/b", "/c"]);
  expect(open().recent(local("B"))).toEqual(["/other"]);
  expect(writes).toEqual([paths + "A", paths + "A"]);
});

it("VPREF-002 远端仅在同一可用连接保留，不访问本机存储", () => {
  const { data, reads, writes, open } = fixture();
  const a = { ...local("A"), local: false, epoch: "first" };
  const b = { ...a, nodeId: "B" };
  const next = { ...a, epoch: "next" };
  for (const id of ["A", "B"]) data.set(paths + id, '["/old"]');
  const prefs = open();
  reads.length = 0;
  prefs.syncFolders([a, b]);
  expect(prefs.recent(a)).toEqual([]);
  prefs.remember(b, "/other-node");
  for (const invalid of ["disconnected", "restricted", "removed", "replaced"] as const) {
    for (const n of [1, 2, 3, 4, 5, 6, 7, 3]) prefs.remember(a, "/" + n);
    prefs.remember(a, " ");
    prefs.syncFolders([b, a]);
    expect(prefs.recent(a)).toEqual(["/3", "/7", "/6", "/5", "/4", "/2"]);
    if (invalid === "removed") prefs.syncFolders([b]);
    else if (invalid === "replaced") prefs.syncFolders([next, b]);
    else prefs.syncFolders([{ ...a, status: invalid }, b]);
    prefs.remember(a, "/late");
    expect(prefs.recent(a)).toEqual([]);
    expect(prefs.recent(next)).toEqual([]);
    prefs.syncFolders([a, b]);
    expect(prefs.recent(a)).toEqual([]);
    expect(prefs.recent(b)).toEqual(["/other-node"]);
  }
  expect([reads, writes]).toEqual([[], []]);
  const reopened = open();
  reopened.syncFolders([b]);
  expect(reopened.recent(b)).toEqual([]);
});
