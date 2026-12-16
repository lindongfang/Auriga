import { detailAccess } from "./detail-access";
import { detailError, messageReference, readMessageText } from "./history-detail";
import type { Message } from "../models";
import { revisionActions } from "./revision";
import { reviewTarget, type ReviewForm } from "../shared/native-review";
import { checkAttachment } from "../shared/external";
import type { SessionApi } from "../backend/api";
import { attachmentWarning, draft, type SavedDraft } from "../models/draft";
import { nativeSettings } from "./native-settings";
import { canResume, type DirectoryNode, type SessionRow, type Selection } from "../shared/directory";
import { relativeFile } from "../shared/review";
import { candidates, compose } from "../shared/references";
import { createFeed, type Feed } from "./streams";

const uncertain = "操作结果未知，请先核对会话记录。附件如需重发请重新选择。";

function createTurn(nodeId: string, row: SessionRow, api: SessionApi, feeds: Map<string, Feed>,
  saved?: SavedDraft) {
  const id = row.sessionId;
  const state = draft(row, saved);
  const native = nativeSettings(state);
  let feed: Feed;
  let visible = false;
  let binding = 0;
  let listing: Promise<void> | undefined;
  let dispatched = false;
  let stopping = false;
  let reviewing = false;

  function files() {
    if (state.disposed || state.paths) return;
    if (listing) return listing;
    state.loading = true;
    const request = api.files(id).then(result => {
      if (state.disposed || listing !== request) return;
      state.paths = candidates(result.files);
      state.truncated = result.truncated;
    }).catch(() => {
      if (!state.disposed && listing === request) state.notice = "文件列表读取失败，未识别的引用将保留原文。";
    }).finally(() => {
      if (listing === request) { listing = undefined; state.loading = false; }
    });
    listing = request;
    return request;
  }

  function release(blobId: string) {
    void api.release(blobId).catch(() => {
      if (!state.disposed) state.notice = "附件释放未确认，请核对原节点状态。";
    });
  }

  async function attach(file: File) {
    if (state.draftLocked) return;
    const checked = checkAttachment(file, !!state.row.images);
    if (typeof checked === "string") { state.notice = checked; return; }
    const { image } = checked;
    cancelRefill();
    state.uploading++;
    state.notice = "";
    try {
      const blobId = await api.upload(file);
      if (state.disposed) return release(blobId);
      state.attachments = [...state.attachments, { blobId, name: file.name, image, file, lease: "temporary" }];
    } catch {
      if (!state.disposed) state.notice = "附件上传失败，请重新选择。";
    } finally { state.uploading--; }
  }

  function check() {
    if (!visible || !ready() || state.uploading) return false;
    if (!state.filled) return state.row.isRunning;
    const gates = feed.model.index.gates;
    if (state.needsReselection) state.notice = attachmentWarning;
    else if (state.full) state.notice = "已有 3 条消息排队，请稍后提交。";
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

  function reviewBlock() {
    if (!visible || !state.row.supportsReview || !api.valid() || state.disposed) return "当前会话不可审查";
    if (state.row.isRunning) return "请等待当前回合结束";
    if (state.row.queuedInputs) return "请等待排队消息处理完成";
    if (state.row.pendingApprovals || feed.model.index.gates.pendingApprovals.length ||
        feed.model.index.gates.pendingElicitations.length) return "请先处理待审批或待回答事项";
    if (state.uploading || !ready()) return "请等待会话就绪或核对上次操作";
    return "";
  }

  function review(form: ReviewForm) {
    const blocked = reviewBlock();
    if (blocked) return blocked;
    const target = reviewTarget(form);
    if (typeof target === "string") return target;
    const generation = state.row.generation;
    reviewing = true;
    state.pending = true;
    state.notice = "正在请求代码审查…";
    void api.review(id, target).then(({ result, generation: confirmed }) => {
      if (state.disposed) return;
      reviewing = false;
      state.pending = false;
      if (result === "rejected") state.notice = "宿主拒绝了代码审查，请核对会话状态。";
      else if (result === "unknown" || (generation !== null && generation !== confirmed) ||
          (state.row.generation !== null && state.row.generation !== confirmed)) {
        state.uncertain = true;
        state.notice = "代码审查结果未知，请先核对会话记录。";
      } else {
        state.notice = "";
        follow();
      }
    });
    return "";
  }

  async function configure(field: "model" | "permissionMode", value: string) {
    const { options } = state.row;
    if (!options || !configurable() || !value || state.row[field] === value) return;
    if (field === "model" ? !options.models.includes(value) : !options.permissions.some(p => p.id === value)) return;
    return applyConfiguration(field === "model" ? { model: value } : { permissionMode: value });
  }

  function configureNative() {
    if (!visible || !configurable()) return;
    const prepared = native.prepare("session");
    if (prepared.error) { state.notice = prepared.error; return; }
    if (!Object.keys(prepared.values).length) return;
    return applyConfiguration({ sessionOptions: prepared.values });
  }

  async function applyConfiguration(change: Selection) {
    const generation = state.row.generation;
    const active = () => !state.disposed && api.valid() && state.row.generation === generation;
    state.configuring = true;
    state.notice = "";
    try {
      const result = await api.configure(id, change);
      if (!active()) return;
      if (change.sessionOptions && result !== "rejected") native.clear("session");
      if (result === "accepted") await api.refresh();
      else state.notice = result === "rejected" ? "配置未获批准，请核对会话状态。" : "配置结果未知，请刷新列表核对。";
    } catch {
      if (active()) state.notice = "配置结果未知，请刷新列表核对。";
    } finally { state.configuring = false; }
  }

  function canInterrupt() {
    return visible && ready() && !state.uploading && state.row.isRunning && state.row.idleSecs != null;
  }

  async function submit(stopOnly = false) {
    if (stopOnly ? !canInterrupt() : !check()) return;
    const send = !stopOnly && state.filled;
    state.notice = "";
    if (send && /(^|\s)@/.test(state.text) && !state.paths) {
      const original = binding;
      const generation = state.row.generation;
      state.pending = true;
      await files();
      state.pending = false;
      if (original !== binding || generation !== state.row.generation || !check()) return;
    }
    const selected = send ? native.prepare("turn") : undefined;
    if (selected?.error) { state.notice = selected.error; return; }
    const text = compose(state.text, state.references, state.paths ?? [], state.truncated);
    // 普通 session_prompt 要求非空正文。外部接管不走此路径。
    const attachmentBlobIds = send ? state.attachments.map(a => a.blobId) : [];
    state.pending = true;
    dispatched = send;
    stopping = !send;
    const { result, notice } = await api.submit(id, send ? {
      text: text.trim() ? text : state.attachmentSummary,
      attachmentBlobIds,
      ...(selected && Object.keys(selected.values).length ? { turnOptions: selected.values } : {}),
      ...(state.effort && state.row.options?.efforts.includes(state.effort) ? { effort: state.effort } : {}),
    } : null);
    if (state.disposed) return;
    state.pending = false;
    dispatched = stopping = false;
    if (send && result !== "rejected") native.clear("turn");
    if (result === "rejected") {
      state.notice = notice || "宿主拒绝了操作，请核对会话状态。";
      // 拒绝可能晚于认领。保留本地文件供核对，旧标识不能再用于提交或释放。
      if (attachmentBlobIds.length) {
        state.attachments = state.attachments.map(a => ({ ...a, lease: "unconfirmed" }));
        state.notice += " " + attachmentWarning;
      }
    } else if (result === "unknown") {
      state.uncertain = true;
      state.notice = send ? (notice ? notice + " " : "") + uncertain : "停止结果未知，请先核对会话记录。";
      if (send) state.attachments = [];
    } else if (send) {
      state.text = "";
      state.references = [];
      state.attachments = [];
      state.notice = "";
      follow();
    } else state.notice = "";
  }

  let refillRequest: AbortController | undefined;
  function cancelRefill() {
    refillRequest?.abort();
    refillRequest = undefined;
  }

  function canRefill(item: Message) {
    return visible && ready() && !state.row.isRunning && !state.row.queuedInputs &&
      !state.uploading && !state.text && !state.filled && !state.revisionText &&
      item.kind === "user_prompt" && item.subagentSessionId == null && item.promptStatus === "cancelled_queued" &&
      (!!item.text.trim() || !!messageReference(item)) && feed.model.index.read(null, item.itemKey, item.anchorSeq).item === item;
  }

  async function refill(item: Message) {
    if (!canRefill(item) || refillRequest) return;
    const request = new AbortController();
    refillRequest = request;
    const original = binding;
    const active = () => request === refillRequest && binding === original && canRefill(item);
    try {
      const text = messageReference(item)
        ? await readMessageText(item, detailAccess(api, () => feed, active).read, "refill", request.signal)
        : item.text;
      if (!active()) return;
      state.text = text;
      state.notice = "已放回正文，如需附件请重新选择。";
      state.refillCount++;
    } catch (error) {
      if (active()) state.notice = detailError(error);
    } finally {
      if (refillRequest === request) refillRequest = undefined;
    }
  }

  const revision = revisionActions(state, api, () => visible ? feed : undefined, feeds, follow);
  return { state, revision, configureNative, pickOption: native.pick, resetOptions: native.reset, canRefill, refill, canInterrupt, submit, files, attach, configure, configurable, review, reviewBlock,
    effort(value: string) {
      if (ready() && (!value || state.row.options?.efforts.includes(value))) state.effort = value;
    },
    bind(current: Feed) { binding++; feed = current; visible = true; },
    invalidateFiles() {
      binding++;
      listing = undefined;
      state.paths = null;
      state.loading = state.truncated = false;
    },
    unbind() { cancelRefill(); binding++; visible = false; revision.leave(); },
    edit(text: string) {
      if (state.textLocked) return;
      cancelRefill();
      state.text = text;
      if (!state.reverting) state.notice = "";
    },
    cite(path: string, start: number | null, end: number | null, question: string) {
      if (!visible || !ready() || !relativeFile(path)) return false;
      if (start === null && end !== null) return false;
      if (start !== null && (!Number.isSafeInteger(start) || start < 1 || end == null ||
          !Number.isSafeInteger(end) || end < start)) return false;
      const suffix = start === null ? "" : ":L" + start + (end === start ? "" : "-L" + end);
      cancelRefill();
      state.references = [...new Set([...state.references, path + suffix])];
      if (question.trim()) state.text += (state.text ? "\n" : "") + question;
      return true;
    },
    mention(path: string, text: string) {
      if (state.draftLocked || !state.paths?.includes(path)) return;
      cancelRefill();
      state.references = [...new Set([...state.references, path])];
      state.text = text;
    },
    removeRef(path: string) {
      if (!state.draftLocked) state.references = state.references.filter(p => p !== path);
    },
    remove(blobId: string) {
      const item = state.attachments.find(a => a.blobId === blobId);
      if (state.draftLocked || !item) return;
      state.attachments = state.attachments.filter(a => a.blobId !== blobId);
      if (item.lease === "temporary") release(blobId);
      else if (!state.needsReselection) state.notice = "";
    },
    clearRevision() { if (!state.draftLocked) state.revisionText = ""; },
    checked() { state.uncertain = false; state.notice = ""; },
    dispose(): SavedDraft {
      cancelRefill();
      state.disposed = true;
      if (!dispatched) for (const a of state.attachments) {
        if (a.lease === "temporary") release(a.blobId);
      }
      const unknown = state.reverting || reviewing || stopping || dispatched || state.uncertain;
      const saved = { revisionText: state.revisionText, text: state.text, references: state.references, uncertain: unknown,
        notice: unknown ? uncertain : native.pending ? "连接已变更，请重新选择扩展选项和附件。" :
          state.attachments.length || state.uploading ? "连接已变更，请重新选择附件。" : "" };
      state.attachments = [];
      state.effort = "";
      native.clear("session");
      native.clear("turn");
      return saved;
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
      if (!canResume(node)) recovery.delete(id);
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
        if (row.generation !== turn.state.row.generation || row.harnessId !== turn.state.row.harnessId) {
          turn.invalidateFiles();
          turn.resetOptions();
        }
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
