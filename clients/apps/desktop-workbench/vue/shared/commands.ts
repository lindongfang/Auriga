import type { SessionRow } from "./directory";
import { candidates } from "./references";
import { relativeFile } from "./review";

export function commandFile(file: { path: string; isBinary?: boolean }) {
  return relativeFile(file.path) && candidates([{ path: file.path, isBinary: !!file.isBinary }]).length === 1;
}

export function sessionCommands(active: readonly SessionRow[], stored: readonly SessionRow[]) {
  const seen = new Set<string>();
  return [active, stored].flatMap((rows, i) => rows.flatMap(row => {
    if (seen.has(row.sessionId)) return [];
    seen.add(row.sessionId);
    return [{
      id: JSON.stringify(["session", i, row.sessionId, row.generation]),
      label: row.title || "未命名会话",
      hint: [i ? "已归档" : "会话", row.gitBranch, row.workspacePath].filter(Boolean).join(" · "),
      row, archived: i === 1,
    }];
  }));
}
