import type { SessionRow } from "./directory";

export const filters = ["全部", "待介入", "运行", "已完成"] as const;
export type Filter = typeof filters[number];

export function activity(row: SessionRow, questions = 0, approvals = 0) {
  if (questions) return { group: "待介入", text: "待回答 " + questions } as const;
  if (row.isRunning) return { group: "运行", text: "运行中" } as const;
  const count = Math.max(approvals, row.pendingApprovals ?? 0);
  if (count) return { group: "待介入", text: "待审批 " + count } as const;
  return { group: "已完成", text: "已完成" } as const;
}

export function directoryLabels(paths: readonly string[]) {
  const suffixes = new Map<string, string[]>();
  const counts = new Map<string, number>();
  for (const path of new Set(paths)) {
    const parts = path.split(/[\\/]+/).filter(Boolean);
    const labels: string[] = [];
    // 最多补三级父目录，再冲突时直接保留原路径，避免深层路径二次增长。
    for (let i = 1; i <= Math.min(4, parts.length); i++) {
      const label = parts.slice(-i).join("/");
      labels.push(label);
      const key = label.toLowerCase();
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    suffixes.set(path, labels);
  }
  return new Map(Array.from(suffixes, ([path, labels]) => [
    path, labels.find(label => counts.get(label.toLowerCase()) === 1) ?? path,
  ]));
}

export type Listing = SessionRow & { activity: ReturnType<typeof activity> };

export function groupSessions(rows: readonly Listing[], priority: boolean, pinned: (path: string) => boolean) {
  const groups = new Map<string, Listing[]>();
  for (const row of rows) {
    const key = priority ? row.activity.group : row.workspacePath ?? "";
    const bucket = groups.get(key);
    if (bucket) bucket.push(row);
    else groups.set(key, [row]);
  }
  if (priority) return filters.slice(1).flatMap(name => {
    const entries = groups.get(name);
    return entries ? [{ name, entries }] : [];
  });
  return Array.from(groups, ([name, entries]) => ({ name, entries }))
    .sort((a, b) => Number(pinned(b.name)) - Number(pinned(a.name)));
}
