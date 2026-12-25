import { describe, expect, it, vi } from "vitest";
import type { WorkspaceFilesListResult } from "@auriga/contract-client";
import { workspaceLists } from "../../apps/desktop/vue/features/stage/files";
import { setup } from "../support/session-bridge";

const plain = { path: "src/file.ts" };
const changed = { path: "src/changed.ts", changeKind: "modified" as const, additions: 5 };
const complete: WorkspaceFilesListResult = { sessionId: "s", truncated: false, files: [], changesAvailable: true };

describe("IVW-005 工作区清单可用性", () => {
  for (const available of [true, false, undefined]) {
    for (const truncated of [true, false]) {
      it("读取文件与变更时保留状态 " + available + "，截断 " + truncated, async () => {
        const f = await setup(true);
        const lists = workspaceLists(f.actions.review.files, "s");
        try {
          for (const changedOnly of [false, true]) {
            const pending = lists.load(changedOnly);
            expect(f.commands().at(-1)?.command).toEqual({
              action: "workspace_files_list", payload: { sessionId: "s", changedOnly },
            });
            const files = changedOnly ? [] : [plain];
            const totalCount = files.length + Number(truncated);
            f.reply("workspace_files_list", { sessionId: "s", files, truncated, totalCount,
              ...(available !== undefined && { changesAvailable: available }) });
            const result = await pending;
            expect(result).toMatchObject({ files, empty: available === true && !truncated });
            if (!result || "error" in result) throw new Error("未取得文件清单");
            expect(result.note.includes("无法取得")).toBe(available === false);
            expect(result.note.includes("未知")).toBe(available === undefined);
            expect(result.note.includes("已截断")).toBe(truncated);
            expect(result.note).toContain("共 " + totalCount + " 个文件");
          }
          await lists.load(false);
          expect(f.commands().filter(c => c.command.action === "workspace_files_list")).toHaveLength(2);
        } finally { lists.clear(); f.dispose(); }
      });
    }
  }

  it.each([null, "false", 1])("非法 changesAvailable=%s 经真实前端传输拒绝，失效回复不暴露内容", async value => {
    const f = await setup(true);
    try {
      const lists = workspaceLists(f.actions.review.files, "s");
      const pending = lists.load(true);
      f.reply("workspace_files_list", { ...complete, changesAvailable: value });
      expect(await pending).toEqual({ error: "文件清单格式错误" });
      const retry = lists.load(true);
      f.reply("workspace_files_list", complete);
      expect(await retry).toMatchObject({ empty: true });
    } finally { f.dispose(); }
  });

  it("保留条目和已有统计，筛掉不受信任的路径不会变成空变更证明", async () => {
    const list = workspaceLists(async () => ({ ...complete, files: [plain, changed,
      { path: "src/pending.ts", changeKind: "unknown", deletions: null }] }), "s");
    expect(await list.load(true)).toEqual({ files: [changed, { path: "src/pending.ts", changeKind: "unknown", deletions: null }],
      note: "", empty: false });
    const hidden = workspaceLists(async () => ({ ...complete, files: [{ ...changed, path: "../outside.ts" }] }), "s");
    expect(await hidden.load(false)).toMatchObject({ files: [], empty: false });
    expect(await hidden.load(true)).toMatchObject({ files: [], empty: false });
    const inconsistent = workspaceLists(async () => ({ ...complete, totalCount: 3 }), "s");
    expect(await inconsistent.load(true)).toMatchObject({ files: [], empty: false, note: "清单不完整 · 共 3 个文件" });
  });

  it("切换页签与刷新后逆序返回、最后卸载，旧结果不写入缓存", async () => {
    const waiting: ((value: WorkspaceFilesListResult) => void)[] = [];
    const query = vi.fn(() => new Promise<WorkspaceFilesListResult>(resolve => waiting.push(resolve)));
    const list = workspaceLists(query, "s");
    const first = list.load(false);
    const second = list.load(true);
    const refreshed = list.load(true, true);
    waiting[2]!({ ...complete, files: [changed] });
    expect(await refreshed).toMatchObject({ files: [changed], empty: false });
    waiting[1]!(complete);
    waiting[0]!({ ...complete, files: [plain] });
    expect(await first).toBeUndefined();
    expect(await second).toBeUndefined();
    expect(await list.load(true)).toMatchObject({ files: [changed] });
    const fourth = list.load(false);
    expect(query).toHaveBeenCalledTimes(4);
    list.clear();
    waiting[3]!({ ...complete, changesAvailable: false });
    expect(await fourth).toBeUndefined();
  });

  it("原节点撤权后丢弃在途结果", async () => {
    const f = await setup(true);
    try {
      const list = workspaceLists(f.actions.review.files, "s");
      const pending = list.load(false);
      list.clear();
      f.switchConnection();
      f.reply("workspace_files_list", { ...complete, files: [plain] });
      expect(await pending).toBeUndefined();
    } finally { f.dispose(); }
  });

  it("格式错误与拒权都会使另一页缓存失效，重新打开须重新核对会话", async () => {
    const query = vi.fn<() => Promise<WorkspaceFilesListResult>>()
      .mockResolvedValueOnce({ ...complete, files: [plain] })
      .mockResolvedValueOnce({ ...complete, totalCount: -1 })
      .mockResolvedValueOnce({ ...complete, files: [changed] })
      .mockRejectedValueOnce({ category: "unauthorized", message: "private-marker" })
      .mockResolvedValueOnce({ ...complete, sessionId: "other" });
    const list = workspaceLists(query, "s");
    expect(await list.load(false)).toMatchObject({ files: [plain] });
    expect(await list.load(true)).toEqual({ error: "文件清单格式错误" });
    expect(await list.load(false)).toMatchObject({ files: [changed] });
    expect(await list.load(true)).toEqual({ error: "文件清单读取失败" });
    expect(await list.load(false)).toEqual({ error: "文件清单格式错误" });
    expect(query).toHaveBeenCalledTimes(5);
  });

  it("换节点同名会话(异 nodeId 同 sessionId)迟到清单不覆盖目标节点缓存", async () => {
    const f = await setup(true);
    try {
      const localNode = f.directory.nodes.value.find(n => n.nodeId === "L")!;
      const localApi = f.directory.sessions("L", localNode.epoch)!;
      const listL = workspaceLists(localApi.files, "s");
      const listR = workspaceLists(f.actions.review.files, "s");
      // 先对本机 L 的同名会话 s 发起请求并暂缓，再对远端 R 的同名会话 s 加载成功
      const pendingL = listL.load(false);
      const pendingR = listR.load(false);
      f.reply("workspace_files_list", { ...complete, files: [changed] });
      expect(await pendingR).toMatchObject({ files: [changed] });
      // 切离 L 清空后放行 L 的迟到回执：绝不污染 R 的同名会话缓存
      listL.clear();
      const lCmd = f.frames.filter(x => x.id === "L" && x.frame.type === "command" && x.frame.command.action === "workspace_files_list").at(-1)!.frame;
      if (lCmd.type === "command") {
        f.fire("server-frame", {
          type: "command_result",
          requestId: lCmd.requestId,
          outcome: { status: "ok", response: { action: "workspace_files_list", data: { ...complete, files: [plain] } } },
        });
      }
      expect(await pendingL).toBeUndefined();
      expect(await listR.load(false)).toMatchObject({ files: [changed] });
    } finally {
      f.dispose();
    }
  });
});
