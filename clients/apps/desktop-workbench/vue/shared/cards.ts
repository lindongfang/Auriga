export type CardTarget =
  | { kind: "file"; key: string; sequence: number; index: number }
  | { kind: "agent"; scope: string; delegation?: string };
export type OpenCard = (target: CardTarget, origin: EventTarget | null) => void;

export function progress(items: readonly { status: string }[]) {
  if (!items.length) return "暂无任务";
  const done = items.filter(item => item.status === "completed").length;
  return done + "/" + items.length + " · " + Math.round(100 * done / items.length) + "%";
}

export const stepStatus = { completed: "完成", in_progress: "进行中", pending: "待处理", unknown: "未知" };
export const agentStatus = { running: "运行中", completed: "已完成", failed: "失败", cancelled: "已取消", unknown: "未知" };

export function diffStats(files: readonly { preview: string; truncated: boolean }[]) {
  let added = 0, removed = 0, missing = false, truncated = false;
  for (const file of files) {
    truncated ||= file.truncated;
    if (!file.preview) { missing = true; continue; }
    let oldLeft = 0, newLeft = 0;
    for (const line of file.preview.split(/\r\n?|\n/)) {
      const header = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/.exec(line);
      if (header) {
        oldLeft = Number(header[1] ?? 1);
        newLeft = Number(header[2] ?? 1);
        continue;
      }
      if (line.startsWith("diff --git ")) oldLeft = newLeft = 0;
      if (line.startsWith("+")) {
        if (newLeft <= 0 && /^\+\+\+(?:\s|$)/.test(line)) continue;
        added++;
        newLeft--;
      } else if (line.startsWith("-")) {
        if (oldLeft <= 0 && /^---(?:\s|$)/.test(line)) continue;
        removed++;
        oldLeft--;
      } else if (line.startsWith(" ")) {
        oldLeft--;
        newLeft--;
      }
    }
  }
  const counts = files.some(file => file.preview) ? "预览 +" + added + " −" + removed : "暂无预览";
  return counts + (truncated ? " · 预览已截断" : "") +
    (missing && files.some(file => file.preview) ? " · 部分预览缺失" : "");
}

interface AgentKey { delegationId: string; subagentSessionId: string }

export function reliableAgents<T extends AgentKey>(entries: readonly T[], root: string) {
  const byId = new Map<string, T>();
  const conflicts = new Set<string>();
  for (const item of entries) {
    const { delegationId: id, subagentSessionId: scope } = item;
    if (!id?.trim() || !scope?.trim() || root === scope) continue;
    const previous = byId.get(id);
    if (previous && previous.subagentSessionId !== scope) conflicts.add(id);
    byId.set(id, item);
  }
  for (const id of conflicts) byId.delete(id);
  return [...byId.values()];
}

export function runningParents(entries: readonly (AgentKey & { parentSessionId: string; status: string })[], root: string) {
  const parents = new Map<string, Set<string>>();
  const queue: string[] = [];
  for (const item of reliableAgents(entries, root)) {
    if (item.status === "running") queue.push(item.subagentSessionId);
    const parent = item.parentSessionId;
    if (!parent || parent === root || parent === item.subagentSessionId) continue;
    const set = parents.get(item.subagentSessionId) ?? new Set<string>();
    set.add(parent);
    parents.set(item.subagentSessionId, set);
  }
  const result = new Set<string>();
  for (const id of queue) {
    for (const parent of parents.get(id) ?? []) {
      if (result.has(parent)) continue;
      result.add(parent);
      queue.push(parent);
    }
  }
  return result;
}
