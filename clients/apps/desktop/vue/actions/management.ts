import { prepareOptions } from "../shared/native-options";
import { detailAccess } from "./detail-access";
import { toolDisplay, type Message } from "../models";
import { canFork, managedPath, nativeFork, worktree, type TreeRequest } from "../shared/worktree";
import type { SessionApi } from "../backend/api";
import { managementState, type Editor, type Operation } from "../models/management";
import type { SessionRow, Selection } from "../shared/directory";

import { externalActions } from "./external";
import { childPage } from "./child-page";
import { createFeed, type Feed } from "./streams";
import type { Turn } from "./turn";
import { approvalActions, approvalsFor, type ApprovalActions } from "./approval";

export type ToolOutput = ReturnType<typeof sessionActions>["review"]["toolOutput"];

export interface FormValues extends Selection { title: string; path: string; driver: string;
  isolated?: boolean; base?: string; branch?: string; cleanup?: boolean }

export function sessionActions(nodeId: string, api: SessionApi, activeRows: () => readonly SessionRow[],
  background?: Map<string, Feed>, bindTurn?: (feed: Feed) => Turn | undefined,
  remember?: (node: string, path: string) => void) {
  const state = managementState();
  let disposed = false;
  const feeds = background ?? new Map<string, Feed>();
  let listing = 0;
  let selection = 0;
  let selected: Feed | null = null;
  let turn: Turn | undefined;
  let approvals: ApprovalActions | undefined;
  let submission: { editor: Editor; dispatched: boolean } | undefined;

  const external = externalActions(api,
    path => !!path && !disposed && !state.archived && activeRows().some(r => r.workspacePath === path),
    async (id, generation, target, mode) => {
      const row = activeRows().find(r => r.sessionId === id && r.generation === generation &&
        r.workspacePath === target.workspacePath && r.harnessId === target.harnessId);
      if (!row) return false;
      const feed = createFeed(nodeId, row, api);
      const version = selection;
      // 仅登记不产生首条消息。先查本次实际快照，不能拿运行中的代际要求展示库已有同代历史。
      await feed.load(false, mode === "register" ? null : generation);
      const latest = current(row);
      const { history, index, summaryFor } = feed.model;
      const empty = mode === "register" && index.generation === null && summaryFor === generation &&
        !latest?.isRunning && history?.lastEventSeq === 0 && !history.hasWriteGap;
      if (disposed || version !== selection || !api.valid() || latest?.generation !== generation ||
          latest.workspacePath !== target.workspacePath || latest.harnessId !== target.harnessId ||
          external.state.selected !== target || !history || (!empty && index.generation !== generation)) {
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

  function dismissEditor() {
    state.editor = null;
    state.submitting = false;
    submission = undefined;
  }

  function clear(keepWrite = false) {
    external.close();
    selection++;
    if (selected && feeds.get(selected.row.sessionId) !== selected) selected.dispose();
    selected = null;
    turn?.unbind();
    turn = undefined;
    approvals = undefined;
    state.selected = null;
    state.timeline = null;
    if (!keepWrite) dismissEditor();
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

  function reflectsWrite({ kind, target }: Editor) {
    if (!target) return false;
    const live = activeRows().find(row => row.sessionId === target.sessionId);
    if (kind === "restore") return state.archived && !!live && sameTarget(target, live);
    return !state.archived && (kind === "archive" || kind === "delete") && !live;
  }

  function reconcile() {
    if (external.state.directory && !external.state.pending &&
        !activeRows().some(row => row.workspacePath === external.state.directory)) external.close();
    if (state.archived) {
      const live = new Set(activeRows().map(row => row.sessionId));
      state.archives = state.archives.filter(row => !live.has(row.sessionId));
    }
    // 节点可能先推送列表变化。释放已移出列表的视图，等同一次写入的回执确认结果。
    const target = state.editor?.target;
    const reflected = submission?.dispatched && reflectsWrite(submission.editor);
    if (reflected) state.editor = null;
    else if ((submission && !state.editor) ||
        (target && (!current(target) || (submission?.dispatched && !sameTarget(target))))) dismissEditor();
    if (state.selected) {
      const row = current(state.selected);
      if (row) {
        state.selected = row;
        if (selected && feeds.get(selected.row.sessionId) !== selected) selected.row = row;
      } else {
        // 同连接的摘要与流重置独立到达，旧编辑失效，跟随重建由流负责。
        const interrupted = selected && !selected.disposed && selected.model.mode === "interrupted" &&
          feeds.get(selected.row.sessionId) === selected;
        const next = !state.archived && (selected?.following || turn?.state.pending || interrupted) &&
          activeRows().find(r => r.sessionId === selected?.row.sessionId);
        if (!next) return clear(reflected);
        dismissEditor();
        state.selected = next;
        if (selected && feeds.get(selected.row.sessionId) !== selected) selected.row = next;
      }
    }
  }

  async function list(archived: boolean, keepSelection = false) {
    if (disposed || state.submitting) return;
    const ticket = ++listing;
    const switching = !keepSelection || state.archived !== archived;
    if (switching) {
      clear();
      state.archived = archived;
      state.archives = [];
    } else {
      state.editor = null;
    }
    state.listing = true;
    state.warning = "";
    try {
      if (archived) {
        const rows = await api.archived();
        if (ticket === listing) {
          state.archives = rows;
          reconcile();
        }
      } else {
        await api.refresh();
        if (ticket === listing) reconcile();
      }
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
      if (live) feeds.set(row.sessionId, target);
      await target.load(live);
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

  async function edit(kind: Operation, directory = "", explicitTarget?: SessionRow | null) {
    if (disposed || state.editor || state.submitting || state.listing || (kind !== "create" && turn?.state.reverting)) return;
    const candidate = kind === "create" ? null : (explicitTarget ?? state.selected);
    if (kind === "fork" && (external.state.directory || !canFork(candidate, state.archived))) return;
    if (external.state.directory) clear();
    const target = kind === "create" ? null : candidate;
    if (kind !== "create" && (!target || !current(target))) return;
    state.feedback = "";
    const editor = { kind, directory, target, drivers: null, error: "" };
    state.editor = editor;
    if (kind !== "create" && kind !== "fork") return;
    try {
      const drivers = await api.drivers();
      if (state.editor === editor) state.editor = { ...editor, drivers };
    } catch {
      if (state.editor === editor) state.editor = { ...editor, drivers: [], error: "无法读取驱动配置。" };
    }
  }

  function sameTarget(row: SessionRow, live = current(row)) {
    return !!live && live.sessionId === row.sessionId && live.generation === row.generation &&
      live.workspacePath === row.workspacePath && live.harnessId === row.harnessId &&
      live.worktreePath === row.worktreePath && live.worktreeCleaned === row.worktreeCleaned &&
      live.isWorktree === row.isWorktree && live.gitBranch === row.gitBranch;
  }

  async function submit(input: FormValues) {
    const values = { ...input };
    const editor = state.editor;
    if (disposed || state.submitting || !editor || !api.valid()) return;
    const { target, kind } = editor;
    const title = values.title.trim();
    if (target && !current(target)) return clear();
    const creating = kind === "create" || kind === "fork";
    if (creating && !editor.drivers?.some(d => d.id === values.driver)) return;
    if (kind === "create" && !values.path.trim()) return;
    const fail = (error: string) => { if (state.editor === editor) state.editor = { ...editor, error }; };
    const stale = () => fail("会话或驱动已变化，请关闭后重新打开。");
    const cleanup = values.cleanup === true && (kind === "archive" || kind === "delete");
    if (target && (typeof target.sessionId !== "string" || !target.sessionId.trim() || !sameTarget(target))) return stale();
    if (cleanup && (!target || !managedPath(target))) return stale();
    let tree: TreeRequest | undefined;
    if (kind === "fork" || (kind === "create" && values.isolated)) {
      const checked = worktree(target?.workspacePath ?? values.path, values.base ?? "", values.branch ?? "", activeRows());
      if (typeof checked === "string") return fail(checked);
      tree = checked;
    }
    if (kind === "rename" && !title) return;
    const attempt = { editor, dispatched: false };
    submission = attempt;
    state.submitting = true;
    let feedback = "操作已完成";
    let acknowledged = false;
    function ownsSubmission() {
      if (disposed || !api.valid() || submission !== attempt) return false;
      if (!state.editor) return attempt.dispatched && reflectsWrite(attempt.editor);
      return state.editor === editor && (!target || !attempt.dispatched || sameTarget(target));
    }
    async function checkCreationReceipt(id: string, generation: string, existing: ReadonlySet<string>) {
      if (typeof id !== "string" || !id.trim() || existing.has(id) ||
          typeof generation !== "string" || !generation.trim() || generation === target?.generation)
        throw new Error("创建回执不匹配");
      acknowledged = true;
      // 摘要可能先于创建回执到达，已经出现的目标不能被后续旧查询覆盖。
      if (!activeRows().some(row => row.sessionId === id)) await api.refresh();
    }
    function createdTarget(id: string, generation: string) {
      const matches = activeRows().filter(row => row.sessionId === id);
      const next = matches[0];
      if (matches.length !== 1 || !next || next.generation !== generation || next.harnessId !== values.driver)
        throw new Error("新会话摘要未确认");
      return next;
    }
    try {
      if (cleanup && target) {
        if (!state.archived) await api.refresh();
        const fresh = state.archived ? await api.archived() : activeRows();
        if (disposed || !api.valid() || state.editor !== editor) return;
        const refreshed = fresh.find(row => row.sessionId === target.sessionId && row.generation === target.generation);
        if (!refreshed || !sameTarget(target) || managedPath(refreshed) !== managedPath(target) ||
            refreshed.workspacePath !== target.workspacePath) return stale();
      }
      if (kind === "fork" && target && tree) {
        const drivers = await api.drivers();
        if (disposed || state.editor !== editor || !api.valid()) return;
        const live = current(target);
        if (!live || !canFork(live, state.archived) || !sameTarget(target) ||
            nativeFork(live, values.driver) !== nativeFork(target, values.driver) ||
            !drivers.some(driver => driver.id === values.driver)) return stale();
        const path = live.workspacePath!;
        const checked = worktree(path, values.base ?? "", values.branch ?? "", activeRows());
        if (typeof checked === "string") return fail(checked);
        const before = new Set(activeRows().map(row => row.sessionId));
        const native = nativeFork(live, values.driver);
        attempt.dispatched = true;
        const result = native
          ? await api.fork(live.sessionId, checked)
          : await api.create(path, values.driver, title || null, {}, checked);
        if (disposed || !api.valid() || state.editor !== editor) return;
        if (native !== ("forkedSessionId" in result) ||
            ("forkedSessionId" in result && result.sourceSessionId !== target.sessionId))
          throw new Error("派生来源未确认");
        const id = "forkedSessionId" in result ? result.forkedSessionId : result.sessionId;
        await checkCreationReceipt(id, result.generation, before);
        if (disposed || !api.valid() || state.editor !== editor) return;
        const next = createdTarget(id, result.generation);
        if (!sameTarget(target)) throw new Error("派生目标已变化");
        state.editor = null;
        state.submitting = false;
        state.warning = "";
        state.navigation++;
        state.feedback = "已创建独立会话";
        void read(next);
        return;
      } else if (kind === "create") {
        const choice: Selection = {};
        const hasOptions = Object.keys(values.sessionOptions ?? {}).length > 0;
        if (values.model || values.permissionMode || hasOptions) {
          const shown = editor.drivers?.find(d => d.id === values.driver)?.options;
          const request = { ...values.sessionOptions };
          const initial = prepareOptions(shown?.descriptors, "session", request, true);
          if (initial.error) return fail(initial.error);
          const permission = shown?.permissions.find(p => p.id === values.permissionMode);
          if ((values.model && !shown?.models.includes(values.model)) || (values.permissionMode && !permission)) return;
          const latest = (await api.drivers()).find(d => d.id === values.driver);
          if (disposed || state.editor !== editor || !api.valid()) return;
          const options = latest?.options;
          const prepared = prepareOptions(shown?.descriptors, "session", request, true, options?.descriptors ?? []);
          if (prepared.error) return fail(prepared.error);
          if (Object.keys(prepared.values).length) choice.sessionOptions = prepared.values;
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
        if (tree) {
          if (!values.model && !values.permissionMode && !hasOptions) {
            const drivers = await api.drivers();
            if (disposed || state.editor !== editor || !api.valid()) return;
            if (!drivers.some(d => d.id === values.driver)) return stale();
          }
          const checked = worktree(values.path, values.base ?? "", values.branch ?? "", activeRows());
          if (typeof checked === "string") return fail(checked);
          tree = checked;
        }
        const path = values.path.trim();
        const before = new Set(activeRows().map(row => row.sessionId));
        attempt.dispatched = true;
        const result = await api.create(path, values.driver, title || null, choice, tree);
        if (disposed || !api.valid() || state.editor !== editor) return;
        await checkCreationReceipt(result.sessionId, result.generation, before);
        if (disposed || !api.valid() || state.editor !== editor) return;
        createdTarget(result.sessionId, result.generation);
        remember?.(nodeId, path);
        feedback = "会话已创建";
      } else if (target) {
        const id = target.sessionId;
        attempt.dispatched = true;
        if (kind === "rename") {
          const before = activeRows();
          const result = await api.rename(id, title);
          if (!ownsSubmission()) return;
          if (result.sessionId !== id) throw new Error("会话不匹配");
          acknowledged = true;
          if (before === activeRows()) await api.refresh();
          if (disposed || !api.valid()) return;
          if (!sameTarget(target) || state.editor !== editor) throw new Error("会话已变化");
          feedback = "会话已重命名";
        } else if (kind === "delete") {
          const result = await api.remove(id, cleanup);
          if (result.sessionId !== id || result.deleted !== true) throw new Error("删除未确认");
          feedback = result.nativeDeleteAttempted && !result.nativeDeleteSucceeded
            ? "会话已删除，原生记录未能删除" : "会话已删除";
        } else {
          const result = await api.archive(id, kind === "archive", cleanup);
          if (result.sessionId !== id || result.archived !== (kind === "archive")) throw new Error("归档未确认");
          feedback = result.archived ? "会话已归档" : "会话已恢复";
        }
      }
      if (!ownsSubmission()) return;
    } catch (error) {
      if (ownsSubmission()) {
        state.editor = null;
        if (acknowledged) state.warning = "已收到操作回执，列表尚未确认目标，请刷新原节点核对。";
        else if (attempt.dispatched) {
          const reason = api.rejectionReason(error);
          state.warning = reason ? `宿主拒绝了操作，${reason}。请核对原节点。` : "操作结果未知，请先刷新原节点列表核对。";
        } else state.warning = "操作前核对失败，未发送写入请求，请刷新原节点列表。";
      }
      return;
    } finally {
      if (submission === attempt) {
        state.submitting = false;
        submission = undefined;
      }
    }
    if (target && (kind === "delete" || kind === "archive")) {
      feeds.get(target.sessionId)?.dispose();
      feeds.delete(target.sessionId);
    }
    state.feedback = feedback;
    if (kind === "create" || kind === "rename" || !state.editor) {
      clear();
      state.archived = false;
      state.archives = [];
      state.warning = "";
      return;
    }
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
      state.navigation++;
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

  async function* toolOutput(item: Message, resource: string, signal: AbortSignal) {
    const target = selected;
    const version = selection;
    const row = state.selected;
    const active = () => !signal.aborted && !disposed && api.valid() && target && !target.disposed &&
      selection === version && selected === target && row && current(row) &&
      target.model.displayGeneration === row.generation &&
      target.model.index.read(item.subagentSessionId ?? null, item.itemKey, item.anchorSeq).item === item;
    if (item.kind !== "tool_call" || !active() || !toolDisplay(item.text).resources.includes(resource)) return;
    const pages = api.toolPages(resource, signal);
    while (active()) {
      const result = await pages.next();
      if (!active() || result.done) return;
      yield result.value;
    }
  }

  const review = {
    toolOutput,
    detail: detailAccess(api, () => selected, () => !disposed && !!state.selected && !!current(state.selected) &&
      selected?.model.displayGeneration === state.selected.generation),
    child(scope: string, signal: AbortSignal) {
      if (!selected || disposed || !state.selected || !current(state.selected)) return Promise.resolve(false);
      const version = selection;
      return childPage(api, selected.model, scope, signal, () => version === selection);
    },
    files: api.files, read: api.readFile, patch: api.patch,
  };
  function timelineFor(id: string) {
    if (state.archived) return;
    if (state.selected?.sessionId === id) return state.timeline;
    return feeds.get(id)?.model;
  }
  return { state, folders: api.folders, timelineFor, review, commandSession, external, browse, get turn() { return turn; }, get approvals() { return approvals; },
    get pendingWrite() { return submission?.dispatched ?? false; },
    dispose, reconcile, read, toggle, reload, list, edit, submit,
    cancel() { if (!state.submitting) state.editor = null; },
    back() { if (!state.submitting) clear(); },
  };
}

export type Management = ReturnType<typeof sessionActions>;
