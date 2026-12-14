import { createPinia, setActivePinia } from "pinia";
import { expect, it } from "vitest";
import { useSidebar } from "../../apps/desktop-workbench/vue/models";
import { activity, directoryLabels, formatStreamTime, groupSessions } from "../../apps/desktop-workbench/vue/shared/sidebar";

const row = { sessionId: "a", title: "A", generation: "g", isRunning: false, workspacePath: "/a" };

it("VSBR-001 仅缩短可区分的尾部，保留根目录和完整路径", () => {
  const paths = ["C:/work/app", "D:/work/app", "//server/share/app", "/a/sub/app", "/b/sub/app", "/", "/etc", "/etc"];
  expect([...directoryLabels(paths).values()]).toEqual(["C:/work/app", "D:/work/app", "share/app", "a/sub/app", "b/sub/app", "/", "etc"]);
  const deep = ["/a/1/2/3/4", "/b/1/2/3/4"];
  expect([...directoryLabels(deep).values()]).toEqual(deep);
});

it("VSBR-002 待回答优先于运行，运行优先于审批，待处理组内待审批排在待回答前", () => {
  const active = { ...row, isRunning: true, pendingApprovals: 3 };
  expect(activity(active, 1).text).toBe("待回答 1");
  expect(activity(active).text).toBe("运行中");
  expect(activity(row, 0, 2).text).toBe("待审批 2");
  const rows = [activity(row), activity(active), activity(active, 1), activity(row, 0, 2)]
    .map((status, i) => ({ ...row, workspacePath: "/" + i, activity: status }));
  const grouped = groupSessions(rows, true, () => false);
  expect(grouped.map(g => [g.name, g.entries.length]))
    .toEqual([["待处理", 2], ["运行中", 1], ["空闲", 1]]);
  expect(grouped[0]?.entries.map(e => e.activity.text)).toEqual(["待审批 2", "待回答 1"]);
  expect(groupSessions(rows, false, path => path === "/2").map(g => g.name)).toEqual(["/2", "/0", "/1", "/3"]);
});

it("VSBR-002 仅对有效时间戳格式化最近活动时间，不伪造空时间", () => {
  const now = new Date(2026, 11, 14, 14, 30, 0).getTime();
  expect(formatStreamTime(null, now)).toBe("");
  expect(formatStreamTime(0, now)).toBe("");
  expect(formatStreamTime(new Date(2026, 11, 14, 9, 5, 0).getTime(), now)).toBe("09:05");
  expect(formatStreamTime(new Date(2026, 11, 13, 21, 15, 0).getTime(), now)).toBe("昨天");
  expect(formatStreamTime(new Date(2026, 11, 9, 10, 0, 0).getTime(), now)).toBe("12-09");
});

it("VSBR-003 节点与连接隔离，窗口重开重置", () => {
  setActivePinia(createPinia());
  const local = useSidebar("L", "1");
  local.choose(true);
  local.pinned.set("/a", true);
  local.folded.set("/a", true);
  expect(useSidebar("R", "1").pinned.has("/a")).toBe(false);
  expect(useSidebar("L", "2").folded.has("/a")).toBe(false);
  expect(useSidebar("L", "1").folded.has("/a")).toBe(true);
  setActivePinia(createPinia());
  expect(useSidebar("L", "1").priority).toBe(false);
  expect(useSidebar("L", "1").pinned.has("/a")).toBe(false);
});
