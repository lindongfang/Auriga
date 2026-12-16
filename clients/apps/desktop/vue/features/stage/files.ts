import type { Management } from "../sessions";
import type { Message } from "../../models";
import { computeLineDiff, computeSplitDiffPairs, parseUnifiedDiffToSplitModel, toSourceCodeLines } from "../../../code/diff-engine";
import { relativeFile } from "../../shared/review";

type Files = Management["review"];
type WorkspaceList = Awaited<ReturnType<Files["files"]>>;
export type Snapshot = NonNullable<Message["fileDiff"]>["files"][number];
export type Entry = { path: string; snapshot: Snapshot } | WorkspaceList["files"][number];

class InvalidList extends Error {}

function projectList(result: WorkspaceList, changedOnly: boolean) {
  const { files, truncated, changesAvailable, totalCount } = result;
  if (!Array.isArray(files) || files.some(file => !file || typeof file.path !== "string") ||
      typeof truncated !== "boolean" ||
      (Object.hasOwn(result, "changesAvailable") && typeof changesAvailable !== "boolean") ||
      (totalCount != null && (!Number.isSafeInteger(totalCount) || totalCount < 0))) throw new InvalidList();

  // 空集只按宿主原始清单判断，不能把搜索、非法路径过滤或树的显示上限当成无变更证明。
  const complete = !truncated && (totalCount == null || totalCount === files.length);
  const empty = changesAvailable === true && complete &&
    (changedOnly ? files.length === 0 : !files.some(file => file.changeKind != null));
  const visible = files.filter(file => (!changedOnly || file.changeKind != null) && relativeFile(file.path));
  const notes: string[] = [];
  if (changesAvailable === false) notes.push("无法取得工作区变更清单");
  if (changesAvailable === undefined) notes.push("工作区变更状态未知");
  if (truncated) notes.push("清单已截断");
  else if (!complete) notes.push("清单不完整");
  if (changedOnly && complete && changesAvailable && !empty && !visible.length) {
    notes.push("返回的变更条目无法显示");
  }
  if (totalCount != null) notes.push("共 " + totalCount + " 个文件");
  return { files: visible, note: notes.join(" · "), empty };
}

/** 每个文件页只缓存本会话两种清单，刷新时一并失效。 */
export function workspaceLists(query: Files["files"], session: string) {
  const cache = new Map<boolean, ReturnType<typeof projectList>>();
  let version = 0;
  function clear() {
    version++;
    cache.clear();
  }
  async function load(changedOnly: boolean, refresh = false) {
    if (refresh) clear();
    const ticket = ++version;
    const cached = cache.get(changedOnly);
    if (cached) return cached;
    try {
      const result = await query(session, changedOnly);
      if (ticket !== version) return;
      if (result.sessionId !== session) throw new InvalidList();
      const list = projectList(result, changedOnly);
      cache.set(changedOnly, list);
      return list;
    } catch (error) {
      if (ticket !== version) return;
      cache.clear();
      const invalid = error instanceof InvalidList || (error && typeof error === "object" &&
        "category" in error && error.category === "protocol_incompatible");
      return { error: invalid ? "文件清单格式错误" : "文件清单读取失败" };
    }
  }
  return { load, clear };
}

export async function readDocument(files: Files, sessionId: string, entry: Entry, signal: AbortSignal) {
  if ("snapshot" in entry) {
    const patch = entry.snapshot;
    if (patch.truncated && !patch.diffBlobId) return { warning: "缺少完整补丁，无法审阅" };
    const raw = patch.truncated && patch.diffBlobId ? await files.patch(patch.diffBlobId, signal) : patch.preview;
    signal.throwIfAborted();
    const parsed = parseUnifiedDiffToSplitModel(raw, patch.kind);
    if (parsed.isFallbackPreview) return { warning: "补丁无法解析，请返回查看预览" };
    return { pairs: parsed.splitPairs, lines: parsed.newLines, deleted: patch.kind === "delete",
      source: parsed.newLines.map(line => line.text).join("\n") };
  }
  if (!relativeFile(entry.path)) throw new Error("路径无效");
  const result = await files.read(sessionId, entry.path, signal);
  signal.throwIfAborted();
  if ("warning" in result) return { warning: result.warning };
  const { content, base } = result;
  const deleted = entry.changeKind === "deleted" || content === null;
  const source = content ?? "";
  const rows = computeLineDiff(base ?? (entry.changeKind === "added" ? "" : source), source,
    deleted ? "deleted" : entry.changeKind);
  return { pairs: computeSplitDiffPairs(rows), lines: deleted ? [] : toSourceCodeLines(source), deleted, source };
}

export type CodeDocument = Extract<Awaited<ReturnType<typeof readDocument>>, { source: string }>;
