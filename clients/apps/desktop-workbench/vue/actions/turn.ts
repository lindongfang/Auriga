import { checkAttachment } from "../shared/external";
import type { SessionApi } from "../backend/api";
import { draft, type SavedDraft } from "../models/draft";
import type { DirectoryNode, SessionRow } from "../shared/directory";
import { relativeFile } from "../shared/review";
import { candidates, compose } from "../shared/references";
import { createFeed, type Feed } from "./streams";

const uncertain = "操作结果未知，请先核对会话记录。附件如需重发请重新选择。";

function createTurn(nodeId: string, row: SessionRow, api: SessionApi, feeds: Map<string, Feed>, saved?: SavedDraft) {
  const id = row.sessionId;
  const state = draft(row, saved);
  let feed: Feed;
  let visible = false;
  let listing: Promise<void> | undefined;
  let dispatched = false;

  function files() {
    if (state.disposed || state.paths) return;
    if (listing) return listing;
    state.loading = true;
    listing = api.files(id).then(result => {
      if (state.disposed) return;
      state.paths = candidates(result.files);
      state.truncated = result.truncated;
    }).catch(() => {
      if (!state.disposed) state.notice = "文件列表读取失败，未识别的引用将保留原文。";
    }).finally(() => { listing = undefined; state.loading = false; });
    return listing;
  }

  function release(blobId: string) {
    void api.release(blobId).catch(() => {
      if (!state.disposed) state.notice = "未确认附件释放，临时附件将到期清理。";
    });
  }

  async function attach(file: File) {
    if (state.locked) return;
    const checked = checkAttachment(file, !!state.row.images);
    if (typeof checked === "string") { state.notice = checked; return; }
    const { image } = checked;
    state.uploading++;
    state.notice = "";
    try {
      const blobId = await api.upload(file);
      if (state.disposed) return release(blobId);
      state.attachments = [...state.attachments, { blobId, name: file.name, image }];
    } catch {
      if (!state.disposed) state.notice = "附件上传失败，请重新选择。";
    } finally { state.uploading--; }
  }

  function check() {
    if (state.locked || state.uploading || feed.disposed || !feed.model.history ||
        !["snapshot", "following"].includes(feed.model.mode)) return false;
    if (!state.filled) return state.row.isRunning;
    const gates = feed.model.index.gates;
    if (state.full) state.notice = "已有 3 条消息排队，请稍后提交。";
    else if (state.attachments.some(a => a.image) && !state.row.images) state.notice = "请先移除不支持的图片。";
    else if (!state.row.isRunning && (state.row.pendingApprovals || gates.pendingApprovals.length ||
        gates.pendingElicitations.length)) state.notice = "请先处理待审批或待回答事项。";
    else return true;
    return false;
  }

  function follow() {
    const current = feeds.get(id) ?? feed;
    if (current.following) return;
    if (current.disposed) {
      feed = createFeed(nodeId, state.row, api);
      feeds.set(id, feed);
      void feed.load(true);
    } else {
      feeds.set(id, current);
      if (current.model.history && current.model.mode === "snapshot") current.start();
      else void current.load(true);
    }
  }

  function ready() {
    return !state.locked && api.valid() && !feed.disposed && !!feed.model.history &&
      feed.model.displayGeneration === state.row.generation && ["snapshot", "following"].includes(feed.model.mode);
  }

  function configurable() {
    return ready() && !state.row.isRunning && !state.row.queuedInputs && !state.row.pendingApprovals &&
      !feed.model.index.gates.pendingApprovals.length && !feed.model.index.gates.pendingElicitations.length;
  }

  async function configure(field: "model" | "permissionMode", value: string) {
    const { options, generation } = state.row;
    if (!options || !configurable() || !value || state.row[field] === value) return;
    if (field === "model" ? !options.models.includes(value) : !options.permissions.some(p => p.id === value)) return;
    const active = () => !state.disposed && api.valid() && state.row.generation === generation;
    state.configuring = true;
    state.notice = "";
    try {
      const result = await api.configure(id, field === "model" ? { model: value } : { permissionMode: value });
      if (!active()) return;
      if (result === "accepted") await api.refresh();
      else state.notice = result === "rejected" ? "配置未获批准，请核对会话状态。" : "配置结果未知，请刷新列表核对。";
    } catch {
      if (active()) state.notice = "配置结果未知，请刷新列表核对。";
    } finally { state.configuring = false; }
  }

  async function submit() {
    if (!check()) return;
    const send = state.filled;
    state.notice = "";
    if (send && /(^|\s)@/.test(state.text) && !state.paths) {
      state.pending = true;
      await files();
      state.pending = false;
      if (!check()) return;
    }
    const text = compose(state.text, state.references, state.paths ?? [], state.truncated);
    // 普通 session_prompt 要求非空正文。外部接管不走此路径。
    const attachmentBlobIds = state.attachments.map(a => a.blobId);
    state.pending = true;
    dispatched = true;
    const result = await api.submit(id, send ? {
      text: text.trim() ? text : "已附加 " + attachmentBlobIds.length + " 个附件",
      attachmentBlobIds,
      ...(state.effort && state.row.options?.efforts.includes(state.effort) ? { effort: state.effort } : {}),
    } : null);
    if (state.disposed) {
      if (result === "rejected") attachmentBlobIds.forEach(release);
      return;
    }
    state.pending = false;
    dispatched = false;
    if (result === "rejected") {
      state.notice = "宿主拒绝了操作，请核对会话状态。";
    } else if (result === "unknown") {
      state.uncertain = true;
      state.notice = uncertain;
      state.attachments = [];
    } else if (send) {
      state.text = "";
      state.references = [];
      state.attachments = [];
      state.notice = "宿主已接收";
      follow();
    } else state.notice = "已请求停止";
  }

  return { state, submit, files, attach, configure, configurable,
    effort(value: string) {
      if (ready() && (!value || state.row.options?.efforts.includes(value))) state.effort = value;
    },
    bind(current: Feed) { feed = current; visible = true; },
    unbind() { visible = false; },
    edit(text: string) {
      if (state.locked) return;
      state.text = text;
      state.notice = "";
    },
    cite(path: string, start: number | null, end: number | null, question: string) {
      if (!visible || !ready() || !relativeFile(path)) return false;
      if (start === null && end !== null) return false;
      if (start !== null && (!Number.isSafeInteger(start) || start < 1 || end == null ||
          !Number.isSafeInteger(end) || end < start)) return false;
      const suffix = start === null ? "" : ":L" + start + (end === start ? "" : "-L" + end);
      state.references = [...new Set([...state.references, path + suffix])];
      if (question.trim()) state.text += (state.text ? "\n" : "") + question.trim();
      return true;
    },
    mention(path: string, text: string) {
      if (state.locked || !state.paths?.includes(path)) return;
      state.references = [...new Set([...state.references, path])];
      state.text = text;
    },
    removeRef(path: string) {
      if (!state.locked) state.references = state.references.filter(p => p !== path);
    },
    remove(blobId: string) {
      if (state.locked || !state.attachments.some(a => a.blobId === blobId)) return;
      state.attachments = state.attachments.filter(a => a.blobId !== blobId);
      release(blobId);
    },
    checked() { state.uncertain = false; state.notice = ""; },
    dispose(): SavedDraft {
      state.disposed = true;
      if (!dispatched) state.attachments.forEach(a => release(a.blobId));
      const unknown = dispatched || state.uncertain;
      return { text: state.text, references: state.references, uncertain: unknown,
        notice: unknown ? uncertain : state.attachments.length || state.uploading ? "连接已变更，请重新选择附件。" : "" };
    },
  };
}

export type Turn = ReturnType<typeof createTurn>;

export function windowTurns() {
  const connections = new Map<string, { epoch: string; turns: Map<string, Turn> }>();
  const recovery = new Map<string, Map<string, SavedDraft>>();

  function sync(node: DirectoryNode, api?: SessionApi, feeds?: Map<string, Feed>) {
    const id = node.nodeId;
    let connection = connections.get(id);
    const ready = node.status === "ready" && api && feeds;
    if (connection && (!ready || connection.epoch !== node.epoch)) {
      const saved = new Map<string, SavedDraft>();
      for (const [key, turn] of connection.turns) saved.set(key, turn.dispose());
      recovery.set(id, saved);
      connections.delete(id);
      connection = undefined;
    }
    if (!ready || !api || !feeds) {
      if (!["disconnected", "connecting", "loading"].includes(node.status)) recovery.delete(id);
      return;
    }
    if (!connection) {
      connection = { epoch: node.epoch, turns: new Map() };
      connections.set(id, connection);
    }
    const turns = connection.turns;
    const rows = new Map(node.sessions.map(r => [r.sessionId, r]));
    for (const [key, turn] of turns) {
      const row = rows.get(key);
      if (row) {
        if (row.generation !== turn.state.row.generation || !row.options?.efforts.includes(turn.state.effort)) {
          turn.state.effort = "";
        }
        turn.state.row = row;
      }
      else { turn.dispose(); turns.delete(key); }
    }
    const saved = recovery.get(id);
    recovery.delete(id);
    for (const [key, draft] of saved ?? []) {
      const row = rows.get(key);
      if (row) turns.set(key, createTurn(id, row, api, feeds, draft));
    }
    return (feed: Feed) => {
      const key = feed.row.sessionId;
      if (connections.get(id) !== connection) return;
      let turn = turns.get(key);
      if (!turn) {
        turn = createTurn(id, feed.row, api, feeds);
        turns.set(key, turn);
      }
      turn.bind(feed);
      return turn;
    };
  }
  function releaseDrafts(id: string) {
    const turns = [...(connections.get(id)?.turns.values() ?? [])];
    if (turns.some(t => t.state.uploading || t.state.pending || t.state.configuring)) return false;
    for (const t of turns) {
      for (const file of t.state.attachments) t.remove(file.blobId);
    }
    return true;
  }
  return { sync, releaseDrafts, dispose() {
    for (const connection of connections.values()) for (const turn of connection.turns.values()) turn.dispose();
    connections.clear();
    recovery.clear();
  } };
}
