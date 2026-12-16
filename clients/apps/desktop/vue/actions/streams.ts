import type { SessionApi } from "../backend/api";
import { timeline, freshIndex, feedMap, type Generation } from "../models/timeline";
import type { DirectoryNode, SessionRow } from "../shared/directory";

type Page = Awaited<ReturnType<SessionApi["history"]>>;

function matches(page: Page, id: string, generation: Generation) {
  return page.sessionId === id && page.subagentSessionId == null &&
    page.generation === generation && page.items.every(item => item.stamp.generation === generation);
}

export function createFeed(nodeId: string, row: SessionRow, api: SessionApi) {
  const id = row.sessionId;
  const model = timeline(nodeId, id);
  let following = false;
  let disposed = false;
  let epoch = 0;
  let pageVersion = 0;
  let unsubscribe: (() => void) | undefined;
  let resetCount = 0;
  let resume: { generation: NonNullable<Generation>; lastEventSeq: number } | null = null;

  function stop() {
    epoch++;
    pageVersion++;
    following = false;
    unsubscribe?.();
    unsubscribe = undefined;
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
    let targetSeq = 0;
    let applied = 0;
    let scopes: string[] = [];
    let lagGeneration: Generation = null;
    model.mode = "following";
    try {
      const cancel = api.follow(id, {
        initialCursor: resume,
        getExpandedSubagentIds: () => scopes,
        onDelta(frame) {
          if (!valid()) return;
          resetCount = 0;
          if (model.summaryFor !== null && model.summaryFor !== frame.stamp.generation) model.summaryFor = null;
          model.index.apply(frame);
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
          void load(true, generation);
        },
        onLagged(notice, local) {
          if (!valid()) return;
          pageVersion++;
          model.reading = false;
          model.mode = "recovering";
          model.childEpoch++;
          // 同时覆盖已打开的子页和仅由实时流创建的子作用域。
          scopes = Object.keys(model.index.snapshot().subagentTimelines);
          targetSeq = notice.watermarkEventSeq;
          lagGeneration = notice.generation;
          applied = local;
        },
        onRecovered(result) {
          if (!valid()) return;
          const pages = result.pagesChronological;
          const side = result.subagentIndexResult;
          const gen = result.generation;
          const starts = pages.flatMap(page => page.items.map(item => item.stamp.eventSeq));
          if (gen !== lagGeneration || (snapshot.generation && snapshot.generation !== gen) ||
              !side || side.sessionId !== id || side.generation !== gen ||
              !pages.length || pages.some(page => !matches(page, id, gen)) ||
              result.hasWriteGap || result.resumeEventSeq < targetSeq ||
              (applied < targetSeq && !starts.some(n => n <= applied + 1))) {
            interrupt(true);
            return;
          }
          const index = model.index;
          // 传输层从每个子会话的首轮正向补一页。仍有下一页时无法证明待办已同步。
          const children = result.subagentPages;
          if (children.length !== scopes.length || children.some((page, i) => {
            const scope = scopes[i];
            if (!scope || page.sessionId !== id || page.subagentSessionId !== scope ||
                page.generation !== gen || page.hasWriteGap || page.nextCursorTurn != null ||
                !(page.persistedWatermarkSeq >= result.resumeEventSeq) ||
                page.items.some(item => item.stamp.generation !== gen || item.subagentSessionId !== scope)) return true;
            const versions = new Map(page.items.map(item => [item.itemKey, item.stamp.eventSeq]));
            return [...index.gates.pendingApprovals, ...index.gates.pendingElicitations].some(gate =>
              gate.subagentSessionId === scope && (versions.get(gate.itemKey) ?? -1) < gate.lastItemEventSeq);
          })) return interrupt(true);
          for (const page of children) {
            const scope = page.subagentSessionId!;
            if (!index.complete(index.begin({ kind: "history", scope }), page)) return interrupt(true);
          }
          for (const page of pages) {
            if (!index.complete(index.begin({ kind: "history", scope: null }), page, false)) {
              interrupt(true);
              return;
            }
          }
          if (!index.complete(index.begin({ kind: "subagents" }), side)) return interrupt(true);
          model.summaryFor = null;
          model.history = index.snapshot();
          resume = { generation: gen, lastEventSeq: result.resumeEventSeq };
          model.mode = "following";
        },
        onClose() { if (valid()) interrupt(); },
        onError() { if (valid()) interrupt(); },
      });
      if (valid()) unsubscribe = cancel;
      else cancel();
    } catch {
      if (valid()) interrupt();
    }
  }

  async function load(live: boolean, generation: Generation = null) {
    if (disposed) return;
    stop();
    following = live;
    const version = epoch;
    model.summaryFor = null;
    const requestedFor = row.generation;
    model.index = freshIndex(nodeId, id);
    model.history = null;
    model.readError = false;
    model.reading = true;
    model.mode = live ? "recovering" : "snapshot";
    try {
      const [page, side] = await Promise.all([api.history(id, generation, null), api.children(id, generation)]);
      if (version !== epoch) return;
      const expected = generation ?? page.generation ?? null;
      const empty = !expected && !page.items.length && !side.subagents.length && page.nextCursorTurn == null;
      const index = model.index;
      if (page.sessionId !== id || page.subagentSessionId != null || side.sessionId !== id ||
          (side.generation ?? null) !== expected || (!empty && (!expected || !matches(page, id, expected))) ||
          !index.complete(index.begin({ kind: "history", scope: null }), page) ||
          !index.complete(index.begin({ kind: "subagents" }), side)) throw new Error("历史不一致");
      // 冷历史会话与空会话的控制面摘要代际可能为当前宿主启动期占位符，与 transcript 落盘代际不同；
      // 初次按当前摘要读取（generation === null）成功时绑定发起读取时的摘要代际，直至实时流接管或摘要换代。
      if (generation === null && (!empty || (!page.hasWriteGap && page.persistedWatermarkSeq === 0))) {
        model.summaryFor = requestedFor;
      }
      model.history = index.snapshot();
      resume = expected ? { generation: expected, lastEventSeq: page.persistedWatermarkSeq } : null;
      model.reading = false;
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
    if (disposed || model.reading || model.mode === "recovering" || !prior || prior.mainNextCursorTurn === null) return;
    const ticket = ++pageVersion;
    const index = model.index;
    model.reading = true;
    model.readError = false;
    try {
      const page = await api.history(id, prior.generation, prior.mainNextCursorTurn);
      if (ticket !== pageVersion) return;
      if (!matches(page, id, prior.generation) || page.nextCursorTurn === prior.mainNextCursorTurn ||
          !index.complete(index.begin({ kind: "history", scope: null }), page)) throw new Error("历史不一致");
      model.history = index.snapshot();
    } catch {
      if (ticket === pageVersion) model.readError = true;
    } finally {
      if (ticket === pageVersion) model.reading = false;
    }
  }

  return { model, earlier, stop, load,
    get row() { return row; },
    set row(current: SessionRow) { row = current; },
    get following() { return following; },
    get disposed() { return disposed; },
    start() {
      if (disposed || following || !model.history) return;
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
