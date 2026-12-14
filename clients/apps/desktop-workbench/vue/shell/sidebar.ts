import { computed, nextTick, onScopeDispose, ref, shallowReactive, watch, watchEffect, type Ref } from "vue";
import { useSidebar, type Timeline } from "../models";
import { activity, directoryLabels, groupSessions, type Filter } from "../shared/sidebar";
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
  const pending = shallowReactive(new Map<string, { generation: string | null; questions: number; approvals: number }>());
  watchEffect(() => {
    const active = new Map<string, Index>();
    for (const row of source.value) {
      const timeline = actions.timelineFor(row.sessionId);
      if (timeline?.history && (timeline.mode === "following" || timeline.mode === "snapshot")) {
        active.set(row.sessionId, timeline.index);
      }
    }
    for (const [id, link] of subscriptions) {
      if (active.get(id) === link.index) continue;
      link.stop();
      pending.delete(id);
      subscriptions.delete(id);
    }
    for (const [id, index] of active) {
      if (subscriptions.has(id)) continue;
      let gates: Index["gates"] | undefined;
      let generation: string | null = null;
      const stop = index.subscribe(() => {
        if (index.gates === gates && generation === index.generation) return;
        gates = index.gates;
        generation = index.generation;
        pending.set(id, { generation, questions: gates.pendingElicitations.length, approvals: gates.pendingApprovals.length });
      });
      subscriptions.set(id, { index, stop });
    }
  });
  onScopeDispose(() => { for (const link of subscriptions.values()) link.stop(); });

  const labels = computed(() => directoryLabels(source.value.map(row => row.workspacePath ?? "")));
  const rows = computed(() => {
    const word = search.value.trim().toLowerCase();
    return source.value.flatMap(row => {
      if (word && ![row.title || "未命名会话", row.gitBranch, row.workspacePath, row.harnessId]
        .some(text => text?.toLowerCase().includes(word))) return [];
      const gates = pending.get(row.sessionId);
      const state = gates?.generation === row.generation ? activity(row, gates.questions, gates.approvals) : activity(row);
      if (!s.archived && filter.value !== "全部" && state.group !== filter.value &&
          !(keep.value === row.sessionId && s.selected?.sessionId === row.sessionId)) return [];
      return [{ ...row, activity: state }];
    });
  });
  const groups = computed(() => groupSessions(rows.value, priority.value, prefs.pinned.has).map(({ name, entries }) => {
    const flat = priority.value || !name || !!search.value.trim();
    const folded = !flat && prefs.folded.has(name);
    const expanded = flat || prefs.expanded.has(name);
    return {
      name, label: priority.value ? name : labels.value.get(name), folded, expanded,
      total: entries.length, visible: folded ? [] : expanded ? entries : entries.slice(0, 3),
    };
  }));
  const directories = computed(() => Array.from(labels.value.keys()).filter(Boolean));
  const collapsed = computed(() => directories.value.every(prefs.folded.has));
  function toggleAll() {
    const fold = !collapsed.value;
    for (const path of directories.value) prefs.folded.set(path, fold);
  }
  function view(next: "tree" | "priority" | "archive") {
    if (s.submitting || s.listing) return;
    search.value = "";
    filter.value = "全部";
    if (next === "archive" && s.archived) return void actions.list(false);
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
  watch(() => s.selected?.sessionId, id => { keep.value = id ?? ""; }, { flush: "sync" });
  watch(() => s.archived, () => { filter.value = "全部"; search.value = ""; });
  function showCurrent(container: HTMLElement | undefined) {
    void nextTick(() => container?.querySelector('.row[aria-current="true"]')?.scrollIntoView({ block: "nearest" }));
  }
  return { prefs, priority, filter, labels, groups, collapsed, directories, toggleAll, view, choose, select, reveal, showCurrent };
}
