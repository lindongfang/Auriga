import type { SessionApi } from "../backend/api";
import { managementState, newIndex, type Operation } from "../models/management";
import type { SessionRow } from "../shared/directory";

export interface FormValues { title: string; path: string; driver: string }

export function sessionActions(nodeId: string, api: SessionApi, activeRows: () => readonly SessionRow[]) {
  const state = managementState();
  let disposed = false;
  let view = 0;
  let listing = 0;
  let index: ReturnType<typeof newIndex> | null = null;

  function clear() {
    view++;
    index = null;
    state.selected = null;
    state.history = null;
    state.reading = false;
    state.readError = false;
    state.editor = null;
  }

  function dispose() {
    disposed = true;
    listing++;
    clear();
  }

  function current(row: SessionRow) {
    const rows = state.archived ? state.archives : activeRows();
    return rows.find(r => r.sessionId === row.sessionId && r.generation === row.generation);
  }

  function reconcile() {
    if (state.archived) {
      const live = new Set(activeRows().map(row => row.sessionId));
      state.archives = state.archives.filter(row => !live.has(row.sessionId));
    }
    if (state.selected) {
      const row = current(state.selected);
      if (row) state.selected = row;
      else clear();
    }
  }

  async function list(archived: boolean) {
    if (disposed || state.submitting) return;
    const ticket = ++listing;
    clear();
    state.archived = archived;
    state.archives = [];
    state.listing = true;
    state.warning = "";
    try {
      if (archived) {
        const rows = await api.archived();
        if (ticket === listing) {
          state.archives = rows;
          reconcile();
        }
      } else await api.refresh();
    } catch {
      if (ticket === listing) state.warning = "列表读取失败，请刷新。";
    } finally {
      if (ticket === listing) state.listing = false;
    }
  }

  async function read(row: SessionRow, earlier = false) {
    if (disposed || !current(row) || state.submitting || state.editor) return;
    const previous = state.history;
    if (earlier && (state.reading || !previous || previous.mainNextCursorTurn === null ||
        previous.sessionId !== row.sessionId || !index)) return;
    if (!earlier) {
      clear();
      state.selected = row;
      index = newIndex(nodeId, row);
    }
    const target = index;
    if (!target) return;
    const ticket = ++view;
    const generation = earlier ? previous?.generation ?? null : null;
    const cursor = earlier ? previous?.mainNextCursorTurn ?? null : null;
    const pageRequest = target.begin({ kind: "history", scope: null });
    const childRequest = earlier ? null : target.begin({ kind: "subagents" });
    state.reading = true;
    state.readError = false;
    try {
      const [page, children] = await Promise.all([
        api.history(row.sessionId, generation, cursor),
        earlier ? null : api.children(row.sessionId, generation),
      ]);
      if (view !== ticket || !current(row)) return;
      // 新会话可能尚未持久化任何历史，此时两份空快照均没有代际。
      const empty = !earlier && page.generation == null && children?.generation == null &&
        !page.items.length && !children?.subagents.length && page.nextCursorTurn == null;
      // 冷会话的摘要可能使用宿主启动代际，分页只延续持久快照的代际。
      const expected = generation ?? page.generation;
      if ((!empty && (!expected || page.generation !== expected || (children && children.generation !== expected) ||
          page.items.some(item => item.stamp.generation !== expected))) ||
          (earlier && cursor === page.nextCursorTurn) ||
          !target.complete(pageRequest, page) ||
          (children && childRequest && !target.complete(childRequest, children))) {
        throw new Error("历史不一致");
      }
      state.history = target.snapshot();
    } catch {
      if (ticket === view) state.readError = true;
    } finally {
      pageRequest.cancel();
      childRequest?.cancel();
      if (ticket === view) state.reading = false;
    }
  }

  async function edit(kind: Operation) {
    if (disposed || state.editor || state.submitting || state.listing) return;
    const target = kind === "create" ? null : state.selected;
    if (kind !== "create" && (!target || !current(target))) return;
    state.feedback = "";
    const editor = { kind, target, drivers: null, error: "" };
    state.editor = editor;
    if (kind !== "create") return;
    try {
      const drivers = await api.drivers();
      if (state.editor === editor) state.editor = { ...editor, drivers };
    } catch {
      if (state.editor === editor) state.editor = { ...editor, drivers: [], error: "无法读取驱动配置。" };
    }
  }

  async function submit(values: FormValues) {
    const editor = state.editor;
    if (disposed || state.submitting || !editor) return;
    const { target, kind } = editor;
    const title = values.title.trim();
    if (target && !current(target)) return clear();
    if (kind === "create" && (!values.path.trim() || !editor.drivers?.some(d => d.id === values.driver))) return;
    if (kind === "rename" && !title) return;
    state.submitting = true;
    let feedback = "操作已完成";
    try {
      if (kind === "create") {
        await api.create(values.path.trim(), values.driver, title || null);
        feedback = "会话已创建";
      } else if (target) {
        const id = target.sessionId;
        if (kind === "rename") {
          const result = await api.rename(id, title);
          if (result.sessionId !== id) throw new Error("会话不匹配");
          feedback = "会话已重命名";
        } else if (kind === "delete") {
          const result = await api.remove(id);
          if (result.sessionId !== id || !result.deleted) throw new Error("删除未确认");
          feedback = result.nativeDeleteAttempted && !result.nativeDeleteSucceeded
            ? "会话已删除，原生记录未能删除" : "会话已删除";
        } else {
          const result = await api.archive(id, kind === "archive");
          if (result.sessionId !== id || result.archived !== (kind === "archive")) throw new Error("归档未确认");
          feedback = result.archived ? "会话已归档" : "会话已恢复";
        }
      }
    } catch {
      if (!disposed) {
        state.editor = null;
        state.warning = "操作未获确认，请先刷新列表核对结果。";
      }
      return;
    } finally {
      state.submitting = false;
    }
    if (disposed) return;
    state.feedback = feedback;
    await list(state.archived && kind === "delete");
  }

  return { state, dispose, reconcile, read, list, edit, submit,
    cancel() { if (!state.submitting) state.editor = null; },
    back() { if (!state.submitting) clear(); },
  };
}

export type Management = ReturnType<typeof sessionActions>;
