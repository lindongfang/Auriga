import type { SessionApi } from "../backend/api";
import { timeline, freshIndex, feedMap, type Generation } from "../models/timeline";
import type { DirectoryNode, SessionRow } from "../shared/directory";
import { combinedPage, historyChain } from "./history-chain";

export function createFeed(nodeId: string, row: SessionRow, api: SessionApi) {
  const id = row.sessionId;
  const model = timeline(nodeId, id);
  let following = false;
  let disposed = false;
  let epoch = 0;
  let pageVersion = 0;
  let subscription: ReturnType<SessionApi["follow"]> | undefined;
  let resetCount = 0;
  let resume: { generation: NonNullable<Generation>; lastEventSeq: number } | null = null;

  function stop() {
    epoch++;
    pageVersion++;
    following = false;
    subscription?.stop();
    subscription = undefined;
    model.childEpoch++;
    model.reading = false;
    model.mode = "snapshot";
  }

  function interrupt(gap = false) {
    stop();
    model.mode = gap ? "gap" : "interrupted";
  }

  function subscribe() {
    const snapshot = model.history;
    if (!snapshot || disposed || !following) return;
    const version = ++epoch;
    const valid = () => !disposed && version === epoch;
    const index = model.index;
    let lag: { scopes: string[]; summary: string | null } | undefined;
    model.mode = "following";
    try {
      const handle = api.follow(id, {
        initialCursor: resume,
        getExpandedSubagentIds() {
          if (!valid()) return [];
          if (!lag) {
            lag = { scopes: [...model.expandedScopes], summary: row.generation };
            pageVersion++;
            model.reading = false;
            model.mode = "recovering";
            model.recoveryBatches = 0;
            model.childEpoch++;
          }
          return lag.scopes;
        },
        async onRecoveryProgress() {
          if (!valid()) return;
          model.recoveryBatches++;
          await new Promise(resolve => setTimeout(resolve, 0));
        },
        onDelta(frame) {
          if (!valid() || !api.valid() || frame.streamId !== id ||
              (index.generation !== null && index.generation !== frame.stamp.generation)) return;
          resetCount = 0;
          if (model.summaryFor !== frame.stamp.generation) model.summaryFor = null;
          index.apply(frame);
          resume = { generation: frame.stamp.generation, lastEventSeq: frame.stamp.eventSeq };
        },
        onReset(generation) {
          if (!valid()) return;
          if (++resetCount > 2) {
            interrupt();
            resume = null;
            model.summaryFor = null;
            model.history = null;
            model.index = freshIndex(nodeId, id);
            return;
          }
          return load(true, generation);
        },
        onGap() { if (valid()) interrupt(true); },
        onRecovered(result) {
          if (!valid()) return;
          if (!lag || !api.valid() || model.index !== index || row.generation !== lag.summary ||
              (resume && resume.generation !== result.generation) || !index.recover(result, lag.scopes)) {
            interrupt(true);
            return;
          }
          lag = undefined;
          model.summaryFor = null;
          model.history = index.snapshot();
          resume = { generation: result.generation, lastEventSeq: result.resumeEventSeq };
          model.mode = "following";
        },
        onClose() { if (valid()) interrupt(); },
        onError(error) {
          if (!valid()) return;
          if (error.message.includes("等待历史提交超时")) model.recoveryNotice = "等待历史提交超时，订阅未恢复，请重新读取。";
          interrupt();
        },
      });
      if (valid()) subscription = handle;
      else handle.stop();
    } catch {
      if (valid()) interrupt();
    }
  }

  async function load(live: boolean, generation: Generation = null) {
    if (disposed) return;
    stop();
    following = live;
    const version = epoch;
    const requestedFor = row.generation;
    const active = () => version === epoch && api.valid() &&
      (row.generation === requestedFor || (generation !== null && row.generation === generation));
    model.summaryFor = null;
    model.index = freshIndex(nodeId, id);
    model.history = null;
    model.readError = false;
    model.reading = true;
    model.recoveryNotice = "";
    model.recoveryBatches = 0;
    model.mode = live ? "recovering" : "snapshot";
    resume = null;
    try {
      const [pages, side] = await Promise.all([
        historyChain(api, id, generation, null, null, null, active), api.children(id, generation),
      ]);
      if (version !== epoch) return;
      const page = pages[0]!;
      const expected = page.generation ?? null;
      const index = model.index;
      if (!active() || (!expected && side.subagents.length !== 0) ||
          !index.initialize(pages, side)) throw new Error("历史不一致");
      // 冷态摘要可能使用本次启动期占位代际。它仅绑定本次读取，不能用于流游标。
      if (generation === null) model.summaryFor = requestedFor;
      model.history = index.snapshot();
      model.reading = false;
      if (model.history.hasWriteGap) return interrupt(true);
      resume = expected ? { generation: expected, lastEventSeq: model.history.lastEventSeq } : null;
      if (live) subscribe();
    } catch {
      if (version !== epoch) return;
      model.reading = false;
      model.readError = true;
      if (live) interrupt();
    }
  }

  async function earlier() {
    const prior = model.history;
    const readable = ["snapshot", "following"].includes(model.mode) || (model.mode === "gap" && prior?.hasWriteGap);
    if (disposed || model.reading || !readable || !prior ||
        (prior.mainNextCursorTurn === null && !prior.mainNextContinuation)) return;
    const ticket = ++pageVersion;
    const index = model.index;
    const summary = row.generation;
    const active = () => ticket === pageVersion && api.valid() && summary === row.generation &&
      model.index === index && index.generation === prior.generation;
    model.reading = true;
    model.readError = false;
    try {
      const pages = await historyChain(api, id, prior.generation, null, prior.mainNextCursorTurn,
        prior.mainNextContinuation, active);
      if (ticket !== pageVersion) return;
      if (!active() || !index.complete(index.begin({ kind: "history", scope: null }), combinedPage(pages), true, true)) {
        throw new Error("历史不一致");
      }
      model.history = index.snapshot();
      if (model.history.hasWriteGap) interrupt(true);
    } catch {
      if (ticket === pageVersion) model.readError = true;
    } finally {
      if (ticket === pageVersion) model.reading = false;
    }
  }

  return { model, earlier, stop, load,
    initialSend() { return subscription?.initialSend(); },
    get row() { return row; },
    set row(current: SessionRow) {
      if (row.generation !== current.generation && model.mode === "recovering" && model.history) interrupt();
      row = current;
    },
    get following() { return following; },
    get disposed() { return disposed; },
    start() {
      if (disposed || following || !model.history || model.history.hasWriteGap || model.readError) return;
      following = true;
      resetCount = 0;
      subscribe();
    },
    dispose() {
      disposed = true;
      stop();
      model.history = null;
      model.index = freshIndex(nodeId, id);
    },
  };
}

export type Feed = ReturnType<typeof createFeed>;

/** 仅保留明确跟随的会话。断线后只记恢复意图，重新授权并核对摘要后再读取。 */
export function windowStreams() {
  const nodes = new Map<string, { epoch: string; feeds: Map<string, Feed> }>();
  const resume = new Map<string, Set<string>>();

  function release(id: string, remember: boolean) {
    const current = nodes.get(id);
    if (!remember) resume.delete(id);
    if (!current) return;
    const keys = new Set<string>();
    for (const [key, feed] of current.feeds) {
      if (remember && feed.following) keys.add(key);
      feed.dispose();
    }
    if (keys.size) resume.set(id, keys);
    nodes.delete(id);
  }

  function sync(node: DirectoryNode, api?: SessionApi) {
    const id = node.nodeId;
    if (node.status !== "ready" || !api) {
      release(id, ["disconnected", "connecting", "loading"].includes(node.status));
      return;
    }
    if (nodes.get(id)?.epoch !== node.epoch) release(id, true);
    if (!nodes.has(id)) nodes.set(id, { epoch: node.epoch, feeds: feedMap<Feed>() });
    const feeds = nodes.get(id)!.feeds;
    const rows = new Map(node.sessions.map(row => [row.sessionId, row]));
    for (const [key, feed] of feeds) {
      const row = rows.get(key);
      if (!row || (!feed.following && row.generation !== feed.row.generation)) {
        feed.dispose();
        feeds.delete(key);
      } else {
        feed.row = row;
      }
    }
    const keys = resume.get(id);
    resume.delete(id);
    for (const key of keys ?? []) {
      const row = rows.get(key);
      if (!row) continue;
      const feed = createFeed(id, row, api);
      feeds.set(key, feed);
      void feed.load(true);
    }
    return feeds;
  }
  return { sync, dispose() {
    for (const id of nodes.keys()) release(id, false);
    resume.clear();
  } };
}
