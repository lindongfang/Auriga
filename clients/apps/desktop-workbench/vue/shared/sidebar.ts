import type { SessionRow } from "./directory";

export const filters = ["全部", "待处理", "运行中", "空闲"] as const;
export type Filter = typeof filters[number];

export function activity(row: SessionRow, questions = 0, approvals = 0) {
  if (questions) return { group: "待处理", kind: "question", text: "待回答 " + questions } as const;
  if (row.isRunning) return { group: "运行中", kind: "running", text: "运行中" } as const;
  const count = Math.max(approvals, row.pendingApprovals ?? 0);
  if (count) return { group: "待处理", kind: "approval", text: "待审批 " + count } as const;
  return { group: "空闲", kind: "idle", text: "空闲" } as const;
}

/** 格式化会话模式右侧最近活动时间标签（无真实时间戳时返回空串，不伪造时间）。 */
export function formatStreamTime(timestampMs: number | null | undefined, nowMs = Date.now()): string {
  if (typeof timestampMs !== "number" || !Number.isFinite(timestampMs) || timestampMs <= 0) return "";
  const d = new Date(timestampMs);
  if (Number.isNaN(d.getTime())) return "";
  const now = new Date(nowMs);
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const targetStart = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diffDays = Math.round((todayStart - targetStart) / 86400000);
  const pad2 = (n: number) => String(n).padStart(2, "0");
  if (diffDays <= 0) return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  if (diffDays === 1) return "昨天";
  return `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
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

export function groupSessions<T extends Listing>(rows: readonly T[], priority: boolean, pinned: (path: string) => boolean) {
  const groups = new Map<string, T[]>();
  for (const row of rows) {
    const key = priority ? row.activity.group : row.workspacePath ?? "";
    const bucket = groups.get(key);
    if (bucket) bucket.push(row);
    else groups.set(key, [row]);
  }
  if (priority) return filters.slice(1).flatMap(name => {
    const entries = groups.get(name);
    if (!entries) return [];
    // 对齐原型：待处理组内「待审批」优先排在「待回答」之前
    const ordered = name === "待处理"
      ? [...entries].sort((a, b) => (a.activity.kind === "approval" ? 0 : 1) - (b.activity.kind === "approval" ? 0 : 1))
      : entries;
    return [{ name, entries: ordered }];
  });
  return Array.from(groups, ([name, entries]) => ({ name, entries }))
    .sort((a, b) => Number(pinned(b.name)) - Number(pinned(a.name)));
}
