import { computed, nextTick, onScopeDispose, ref, shallowReactive, watch, watchEffect, type Ref } from "vue";
import { useSidebar, type Timeline } from "../models";
import { activity, directoryLabels, filters, formatStreamTime, groupSessions, type Filter } from "../shared/sidebar";
import type { DirectoryNode } from "../shared/directory";
import type { Management } from "../features/sessions";

export function sidebar(node: () => DirectoryNode, actions: Management, search: Ref<string>) {
  const s = actions.state;
  const prefs = useSidebar(node().nodeId, node().epoch);
  const priority = computed(() => !s.archived && prefs.priority);
  const filter = ref<Filter>("全部");
  const keep = ref("");
  const source = computed(() => s.archived ? s.archives : node().sessions);
  type Index = Timeline["index"];
  const subscriptions = new Map<string, { index: Index; stop: () => void }>();
  const pending = shallowReactive(new Map<string, {
    generation: string | null;
    questions: number;
    approvals: number;
    unstarted: boolean;
    lastAtMs: number | null;
  }>());

  watchEffect(() => {
    const active = new Map<string, { index: Index; watermark: number; displayGen: () => string | null }>();
    for (const row of source.value) {
      const timeline = actions.timelineFor(row.sessionId);
      if (timeline?.history && (timeline.mode === "following" || timeline.mode === "snapshot")) {
        active.set(row.sessionId, {
          index: timeline.index,
          watermark: timeline.history.lastEventSeq,
          displayGen: () => timeline.displayGeneration,
        });
      }
    }
    for (const [id, link] of subscriptions) {
      if (active.get(id)?.index === link.index) continue;
      link.stop();
      pending.delete(id);
      subscriptions.delete(id);
    }
    for (const [id, { index, watermark, displayGen }] of active) {
      if (subscriptions.has(id)) continue;
      let gates: Index["gates"] | undefined;
      let generation: string | null = null;
      let unstarted: boolean | undefined;
      let lastAtMs: number | null | undefined;
      const sync = () => {
        const currentGen = displayGen();
        const total = index.range(null, 0, 0).total;
        const nextUnstarted = watermark === 0 && total === 0;
        const nextLastAtMs = total > 0 ? (index.range(null, total - 1, 1).items[0]?.createdAtMs ?? null) : null;
        if (index.gates === gates && generation === currentGen && unstarted === nextUnstarted && lastAtMs === nextLastAtMs) return;
        gates = index.gates;
        generation = currentGen;
        unstarted = nextUnstarted;
        lastAtMs = nextLastAtMs;
        pending.set(id, {
          generation,
          questions: gates.pendingElicitations.length,
          approvals: gates.pendingApprovals.length,
          unstarted: nextUnstarted,
          lastAtMs: nextLastAtMs,
        });
      };
      const stop = index.subscribe(sync);
      sync();
      subscriptions.set(id, { index, stop });
    }
  });
  onScopeDispose(() => { for (const link of subscriptions.values()) link.stop(); });

  const labels = computed(() => directoryLabels(source.value.map(row => row.workspacePath ?? "")));
  function rowState(row: DirectoryNode["sessions"][number]) {
    const gates = pending.get(row.sessionId);
    return gates && gates.generation === row.generation
      ? activity(row, gates.questions, gates.approvals)
      : activity(row);
  }

  function badgeTextFor(row: DirectoryNode["sessions"][number], state: ReturnType<typeof activity>): string {
    if (s.archived) return "";
    if (state.group === "待处理" || state.group === "运行中") return state.text;
    if (node().status !== "ready") return "离线";
    if (!priority.value && (filter.value === "运行中" || filter.value === "待处理")) return state.text;
    const gates = pending.get(row.sessionId);
    if (gates && gates.generation === row.generation && gates.unstarted) return "未开始";
    return "";
  }

  function timeTextFor(row: DirectoryNode["sessions"][number]): string {
    if (s.archived) return "";
    const gates = pending.get(row.sessionId);
    if (!gates || gates.generation !== row.generation) return "";
    return formatStreamTime(gates.lastAtMs);
  }

  // 搜索匹配后的基础池，用于实时计算各状态筛选标签数字计数
  const matchedRows = computed(() => {
    const word = search.value.trim().toLowerCase();
    return source.value.flatMap(row => {
      if (word && ![row.title || "未命名会话", row.gitBranch, row.workspacePath, row.harnessId]
        .some(text => text?.toLowerCase().includes(word))) return [];
      const state = rowState(row);
      return [{ ...row, activity: state, badgeText: badgeTextFor(row, state), timeText: timeTextFor(row) }];
    });
  });

  const counts = computed<Record<Filter, number>>(() => {
    const totals: Record<Filter, number> = { 全部: matchedRows.value.length, 待处理: 0, 运行中: 0, 空闲: 0 };
    for (const row of matchedRows.value) totals[row.activity.group]++;
    return totals;
  });

  const rows = computed(() => matchedRows.value.filter(row =>
    s.archived || priority.value || filter.value === "全部" || row.activity.group === filter.value ||
    (keep.value === row.sessionId && s.selected?.sessionId === row.sessionId)));

  const groups = computed(() => groupSessions(rows.value, priority.value, prefs.pinned.has).map(({ name, entries }) => {
    const flat = priority.value || !name || !!search.value.trim();
    const folded = !flat && prefs.folded.has(name);
    const expanded = flat || prefs.expanded.has(name);
    const attention = entries.filter(item => item.activity.group === "待处理").length;
    return {
      name, label: priority.value ? name : labels.value.get(name), folded, expanded, attention,
      total: entries.length, visible: folded ? [] : expanded ? entries : entries.slice(0, 3),
    };
  }));

  // 左轨「会话」图标实时待处理数与运行态统计
  const railStats = computed(() => {
    let attention = 0;
    let running = 0;
    for (const row of node().sessions) {
      const state = rowState(row);
      if (state.group === "待处理") attention++;
      else if (state.group === "运行中") running++;
    }
    return { attention, running };
  });

  const directories = computed(() => Array.from(labels.value.keys()).filter(Boolean));
  const collapsed = computed(() => directories.value.length > 0 && directories.value.every(prefs.folded.has));
  function toggleAll() {
    const fold = !collapsed.value;
    for (const path of directories.value) prefs.folded.set(path, fold);
  }
  function view(next: "tree" | "priority" | "archive") {
    if (s.submitting || s.listing) return;
    search.value = "";
    filter.value = "全部";
    if (next !== "archive") prefs.choose(next === "priority");
    if (s.archived !== (next === "archive")) void actions.list(next === "archive");
  }
  function select(id: string) {
    const row = source.value.find(item => item.sessionId === id);
    if (row) void actions.read(row);
  }
  function choose(next: Filter) {
    if (s.submitting || s.archived || s.listing) return;
    keep.value = "";
    filter.value = next;
    if (!s.selected || rows.value.some(row => row.sessionId === s.selected?.sessionId)) {
      keep.value = s.selected?.sessionId ?? "";
      return;
    }
    const first = groups.value.find(group => group.visible.length)?.visible[0] ?? rows.value[0];
    if (!first) return actions.back();
    if (first.workspacePath && !priority.value && !search.value.trim()) prefs.folded.set(first.workspacePath, false);
    select(first.sessionId);
  }
  function reveal() {
    filter.value = "全部";
    search.value = "";
    const path = s.selected?.workspacePath;
    if (path && !priority.value) {
      prefs.folded.set(path, false);
      if (source.value.filter(r => r.workspacePath === path).findIndex(r => r.sessionId === s.selected?.sessionId) >= 3) {
        prefs.expanded.set(path, true);
      }
    }
  }
  const filteredOut = computed(() => {
    const id = s.selected?.sessionId;
    if (!id) return false;
    if (!search.value.trim() && (priority.value || filter.value === "全部")) return false;
    return source.value.some(row => row.sessionId === id) &&
      !groups.value.some(group => group.visible.some(row => row.sessionId === id));
  });

  watch(() => s.selected?.sessionId, id => { keep.value = id ?? ""; }, { flush: "sync" });
  watch(() => s.archived, () => { filter.value = "全部"; search.value = ""; });
  function showCurrent(container: HTMLElement | undefined) {
    void nextTick(() => container?.querySelector('.row[aria-current="true"]')?.scrollIntoView({ block: "nearest" }));
  }
  void filters;
  return { prefs, priority, filter, counts, railStats, labels, groups, collapsed, directories, filteredOut, toggleAll, view, choose, select, reveal, showCurrent };
}
