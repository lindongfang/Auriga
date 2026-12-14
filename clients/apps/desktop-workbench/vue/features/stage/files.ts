import type { Management } from "../sessions";
import type { Message } from "../../models";
import { computeLineDiff, computeSplitDiffPairs, parseUnifiedDiffToSplitModel, toSourceCodeLines } from "../../../code/diff-engine";
import { relativeFile } from "../../shared/review";

type Files = Management["review"];
export type Snapshot = NonNullable<Message["fileDiff"]>["files"][number];
export type Entry = { path: string; snapshot: Snapshot } | Awaited<ReturnType<Files["files"]>>["files"][number];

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
