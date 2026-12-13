import type { SessionApi } from "../backend/api";
import { managementState, type Operation } from "../models/management";
import type { SessionRow, Selection } from "../shared/directory";

import { externalActions } from "./external";
import { childPage } from "./child-page";
import { createFeed, type Feed } from "./streams";
import type { Turn } from "./turn";
import { approvalActions, approvalsFor, type ApprovalActions } from "./approval";

export interface FormValues extends Selection { title: string; path: string; driver: string }

export function sessionActions(nodeId: string, api: SessionApi, activeRows: () => readonly SessionRow[],
  background?: Map<string, Feed>, bindTurn?: (feed: Feed) => Turn | undefined) {
  const state = managementState();
  let disposed = false;
  const feeds = background ?? new Map<string, Feed>();
  let listing = 0;
  let selection = 0;
  let selected: Feed | null = null;
  let turn: Turn | undefined;
  let approvals: ApprovalActions | undefined;

  const external = externalActions(api,
    path => !!path && !disposed && !state.archived && activeRows().some(r => r.workspacePath === path),
    async (id, generation, target) => {
      const row = activeRows().find(r => r.sessionId === id && r.generation === generation &&
        r.workspacePath === target.workspacePath && r.harnessId === target.harnessId);
      if (!row) return false;
      const feed = createFeed(nodeId, row, api);
      const version = selection;
      await feed.load(false, generation);
      const latest = current(row);
      if (disposed || version !== selection || !api.valid() || latest?.workspacePath !== target.workspacePath ||
          latest.harnessId !== target.harnessId ||
          external.state.selected !== target || feed.model.index.generation !== generation || !feed.model.history) {
        feed.dispose();
        return false;
      }
      feeds.get(id)?.dispose();
      feeds.set(id, feed);
      feed.start();
      await read(latest);
      return true;
    });
  function browse(path: string) {
    if (disposed || state.submitting || state.editor || state.archived || external.state.pending ||
        !activeRows().some(row => row.workspacePath === path)) return;
    clear();
    return external.browse(path);
  }

  function clear() {
    external.close();
    selection++;
    if (selected && feeds.get(selected.row.sessionId) !== selected) selected.dispose();
    selected = null;
    turn?.unbind();
    turn = undefined;
    approvals = undefined;
    state.selected = null;
    state.timeline = null;
    state.editor = null;
  }

  function dispose() {
    disposed = true;
    external.dispose();
    listing++;
    clear();
    if (!background) for (const feed of feeds.values()) feed.dispose();
  }

  function current(row: SessionRow) {
    const rows = state.archived ? state.archives : activeRows();
    return rows.find(r => r.sessionId === row.sessionId && r.generation === row.generation);
  }

  function reconcile() {
    if (external.state.directory && !external.state.pending &&
        !activeRows().some(row => row.workspacePath === external.state.directory)) external.close();
    if (state.archived) {
      const live = new Set(activeRows().map(row => row.sessionId));
      state.archives = state.archives.filter(row => !live.has(row.sessionId));
    }
    if (state.selected) {
      const row = current(state.selected);
      if (row) state.selected = row;
      else {
        // 同连接的摘要与流重置独立到达，旧编辑失效，跟随重建由流负责。
        const next = !state.archived && (selected?.following || turn?.state.pending) &&
          activeRows().find(r => r.sessionId === selected?.row.sessionId);
        if (!next) return clear();
        state.editor = null;
        state.selected = next;
      }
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
    if (earlier) {
      if (selected?.row.sessionId === row.sessionId) await selected.earlier();
      return;
    }
    clear();
    state.selected = row;
    const cached = !state.archived && feeds.get(row.sessionId);
    selected = cached || createFeed(nodeId, row, api);
    if (!state.archived) turn = bindTurn?.(selected);
    const target = selected;
    if (!state.archived) approvals = approvalActions(api, target, approvalsFor(api).forSession(row.sessionId),
      () => !disposed && !state.archived && !state.editor && !state.submitting && selected === target &&
        !!state.selected && current(state.selected)?.generation === target.model.index.generation);
    state.timeline = selected.model;
    if (!cached) {
      const live = row.isRunning && !state.archived;
      if (live) feeds.set(row.sessionId, selected);
      await selected.load(live);
    }
  }

  function toggle() {
    if (disposed || !selected || state.archived || !state.selected || !current(state.selected)) return;
    if (selected.following) {
      selected.stop();
      feeds.delete(selected.row.sessionId);
    } else if (state.history) {
      feeds.set(selected.row.sessionId, selected);
      selected.start();
    }
  }

  function reload() {
    if (disposed || !selected || !state.selected || !current(state.selected)) return;
    approvals?.reread();
    return selected.load(feeds.get(selected.row.sessionId) === selected);
  }

  async function edit(kind: Operation) {
    if (disposed || state.editor || state.submitting || state.listing) return;
    if (external.state.directory) clear();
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
        const choice: Selection = {};
        if (values.model || values.permissionMode) {
          const shown = editor.drivers?.find(d => d.id === values.driver)?.options;
          const permission = shown?.permissions.find(p => p.id === values.permissionMode);
          if ((values.model && !shown?.models.includes(values.model)) || (values.permissionMode && !permission)) return;
          const latest = (await api.drivers()).find(d => d.id === values.driver);
          if (disposed || state.editor !== editor || !api.valid()) return;
          const options = latest?.options;
          if (!options || (values.model && !options.models.includes(values.model)) ||
              (values.permissionMode && !options.permissions.some(p => p.id === values.permissionMode &&
                p.dangerous === permission?.dangerous && p.label === permission.label))) {
            state.warning = "驱动选项已变化，请重新选择后创建会话。";
            state.editor = null;
            return;
          }
          if (values.model && values.model !== options.defaultModel) choice.model = values.model;
          if (values.permissionMode && values.permissionMode !== options.defaultPermission) {
            choice.permissionMode = values.permissionMode;
          }
        }
        await api.create(values.path.trim(), values.driver, title || null, choice);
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
    if (target && (kind === "delete" || kind === "archive")) {
      feeds.get(target.sessionId)?.dispose();
      feeds.delete(target.sessionId);
    }
    state.feedback = feedback;
    await list(state.archived && kind === "delete");
  }

  function commandSession() {
    const version = selection;
    const index = state.timeline?.index;
    const source = state.selected;
    let closed = false;
    const valid = () => !closed && !disposed && api.valid() && version === selection && !state.editor &&
      !state.submitting && !state.listing && index === state.timeline?.index &&
      (!source || (!!current(source) && current(source)?.workspacePath === source.workspacePath));
    async function archives() {
      if (!valid()) return [];
      const rows = await api.archived();
      return valid() ? rows : [];
    }
    async function jump(row: SessionRow, archived: boolean) {
      if (!valid()) return false;
      const rows = archived ? await archives() : activeRows();
      if (!valid() || (archived && activeRows().some(r => r.sessionId === row.sessionId))) return false;
      const target = rows.find(r => r.sessionId === row.sessionId && r.generation === row.generation);
      if (!target) return false;
      if (source?.sessionId === target.sessionId && state.archived === archived) return true;
      state.archived = archived;
      state.archives = archived ? rows : [];
      state.warning = "";
      state.feedback = "";
      void read(target);
      return true;
    }
    async function files() {
      if (!source || !valid()) return;
      const result = await api.files(source.sessionId);
      return valid() ? result : undefined;
    }
    return { archives, jump, files, valid, close() { closed = true; } };
  }

  const review = {
    child(scope: string, signal: AbortSignal) {
      if (!selected || disposed || !state.selected || !current(state.selected)) return Promise.resolve(false);
      const version = selection;
      return childPage(api, selected.model, scope, signal, () => version === selection);
    },
    files: api.files, read: api.readFile, patch: api.patch,
  };
  return { state, review, commandSession, external, browse, get turn() { return turn; }, get approvals() { return approvals; },
    dispose, reconcile, read, toggle, reload, list, edit, submit,
    cancel() { if (!state.submitting) state.editor = null; },
    back() { if (!state.submitting) clear(); },
  };
}

export type Management = ReturnType<typeof sessionActions>;
