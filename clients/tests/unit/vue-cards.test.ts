import { expect, it } from "vitest";
import { progress, diffStats, reliableAgents, runningParents } from "../../apps/desktop-workbench/vue/shared/cards";

it("VCARD-001 以已完成项计数", () => {
  expect(progress([])).toBe("暂无任务");
  expect(progress(["completed", "pending", "unknown", "in_progress"].map(status => ({ status })))).toBe("1/4 · 25%");
});
it("VCARD-002 排除文件头，保留内容中的加减号", () => {
  expect(diffStats([{ preview: "--- a/f\r\n+++ b/f\r\n@@ -1,2 +1,3 @@\r\n same\r\n-x\r\n+y\r\n+++ z", truncated: true },
    { preview: "", truncated: false }])).toBe("预览 +2 −1 · 预览已截断 · 部分预览缺失");
  expect(diffStats([{ preview: "", truncated: false }])).toBe("暂无预览");
});
it("VCARD-002 聚合预览的多组文件头与形似文件头的正文", () => {
  const preview = [
    "--- old/a", "+++ new/a", "@@ -1 +1 @@", "--- x", "+++ y",
    "\\ No newline at end of file",
    "--- old/b", "+++ new/b", "@@ -0,0 +1,2 @@", "+first", "+second",
    "--- old/c", "+++ new/c", "@@ -1,2 +1 @@", " same", "-gone",
  ].join("\n");
  expect(diffStats([{ preview, truncated: false }])).toBe("预览 +3 −2");
});
it("VCARD-003 运行提示向上聚合，终态覆盖旧状态，不沿环无限遍历", () => {
  const row = (scope: string, parentSessionId: string, status = "completed") =>
    ({ delegationId: scope, subagentSessionId: scope, parentSessionId, status });
  const tree = [row("a", "root"), row("b", "a"), row("c", "b", "running")];
  expect([...runningParents(tree, "root")]).toEqual(["b", "a"]);
  expect(runningParents([...tree, row("c", "b")], "root").size).toBe(0);
  expect(runningParents([row("a", "b"), row("b", "a", "running")], "root").size).toBe(2);
});

it("VCARD-003 拒绝空标识、根自身和冲突委派，保留同子会话多次委派", () => {
  const row = (delegationId: string, subagentSessionId: string) => ({ delegationId, subagentSessionId });
  const good = [row("one", "s"), row("two", "s")];
  expect(reliableAgents([row("empty", ""), row(" ", "x"), row("self", "root"), row("dup", "x"),
    ...good, row("dup", "y")], "root")).toEqual(good);
});
