import type { SessionApi } from "../backend/api";
import { timeline, freshIndex, feedMap, type Generation } from "../models/timeline";
import { canResume, type DirectoryNode, type SessionRow } from "../shared/directory";
import { combinedPage, historyChain, readableHistory, rememberSeam } from "./history-chain";

type ResumeCursor = { generation: NonNullable<Generation>; lastEventSeq: number };

function isGeneration(value: string | null): value is NonNullable<Generation> {
  return typeof value === "string" && value.trim().length > 0;
}

export function createFeed(nodeId: string, row: SessionRow, api: SessionApi) {
  const id = row.sessionId;
  const model = timeline(nodeId, id);
  let following = false;
  let disposed = false;
  let epoch = 0;
  let pageVersion = 0;
  let subscription: ReturnType<SessionApi["follow"]> | undefined;
  let resetCount = 0;
  let rebuilding: Generation = null;
  let resume: ResumeCursor | null = null;
  // 仅记录本连接、本会话已核对的冷态摘要和实际历史，退订时摘要可能暂时切回占位。
  let cold: { summary: string; history: string } | undefined;

  function stop() {
    epoch++;
    pageVersion++;
    following = false;
    rebuilding = null;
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

  function rebuild(generation: string | null) {
    if (!isGeneration(generation) || ++resetCount > 2) {
      interrupt();
      resume = null;
      model.summaryFor = null;
      model.history = null;
      model.historySeams.clear();
      model.index = freshIndex(nodeId, id);
      return;
    }
    return load(true, generation);
  }

  function subscribe() {
    const snapshot = model.history;
    if (!snapshot || disposed || !following) return;
    const version = ++epoch;
    const valid = () => !disposed && version === epoch;
    const index = model.index;
    const subscribedFor = row.generation;
    let lag: { scopes: string[]; summary: string | null } | undefined;
    rebuilding = null;
    model.mode = "following";
    try {
      const handle = api.follow(id, {
        initialCursor: resume,
        getExpandedSubagentIds() {
          if (!valid()) return [];
          if (row.generation !== subscribedFor && row.generation !== resume?.generation) {
            void rebuild(row.generation);
            return [];
          }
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
          if (valid()) return rebuild(generation);
        },
        onGap() { if (valid()) interrupt(true); },
        onRecovered(result) {
          if (!valid()) return;
          if (!lag || !api.valid() || model.index !== index || row.generation !== lag.summary ||
              (resume && resume.generation !== result.generation) || !index.recover(result, lag.scopes)) {
            interrupt(true);
            return;
          }
          for (const scope of model.historySeams.keys()) {
            if (scope !== null && !lag.scopes.includes(scope)) model.historySeams.delete(scope);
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

  async function load(live: boolean, generation: Generation = null, { requireEmpty = false } = {}) {
    if (disposed) return;
    const prior = live && following && generation === null && !requireEmpty ? cold : undefined;
    cold = prior;
    stop();
    following = live;
    if (generation === null) resetCount = 0;
    if (live) rebuilding = generation;
    const version = epoch;
    const requestedFor = row.generation;
    const active = () => version === epoch && api.valid() && (prior
      ? cold === prior && (row.generation === prior.history || row.generation === prior.summary)
      : row.generation === requestedFor || (generation !== null && row.generation === generation));
    model.summaryFor = null;
    model.index = freshIndex(nodeId, id);
    model.historySeams.clear();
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
      if (!active() || (prior && expected !== prior.history) ||
          !Array.isArray(side.subagents) || (!expected && side.subagents.length !== 0) ||
          (requireEmpty && (pages.length !== 1 || page.items.length !== 0 || page.boundarySeq !== 0 ||
            page.persistedWatermarkSeq !== 0 || side.subagents.length !== 0)) ||
          !index.initialize(pages, side)) throw new Error("历史不一致");
      // 首读用占位摘要绑定视图。跟随中的重读必须重新验证实际代际，不把占位用作提交依据。
      if (generation === null && !prior) model.summaryFor = requestedFor;
      rememberSeam(model, pages.at(-1)!);
      model.history = index.snapshot();
      model.reading = false;
      if (model.history.hasWriteGap) return interrupt(true);
      if (!prior && generation === null && isGeneration(requestedFor) && isGeneration(expected) && requestedFor !== expected) {
        cold = { summary: requestedFor, history: expected };
      }
      // 重建时旧投影已释放，即使同代也只能从本次完整主链实际覆盖的位置续接。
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
    if (disposed || model.reading || !readableHistory(model) || !prior ||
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
        prior.mainNextContinuation, active, model.historySeams);
      if (ticket !== pageVersion) return;
      if (!active() || !index.complete(index.begin({ kind: "history", scope: null }), combinedPage(pages), true, true)) {
        throw new Error("历史不一致");
      }
      rememberSeam(model, pages.at(-1)!);
      model.history = index.snapshot();
      if (model.history.hasWriteGap && model.mode !== "gap") interrupt(true);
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
      const changed = row.generation !== current.generation;
      row = current;
      if (changed && cold) {
        // 摘要可早于第一条增量对齐。离开这对标识时，在途重读即失效。
        model.summaryFor = null;
        if (current.generation !== cold.summary && current.generation !== cold.history) cold = undefined;
      }
      // 滞后流已经退订，不能再等它发重置。与流重置共用重建预算和旧请求失效逻辑。
      if (changed && following && model.mode === "recovering" &&
          (model.history || (rebuilding && rebuilding !== current.generation))) void rebuild(current.generation);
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
      model.historySeams.clear();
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
      release(id, canResume(node));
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
