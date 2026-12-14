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
  let unsubscribe: ReturnType<SessionApi["follow"]> | undefined;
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
    model.notice = "";
    model.mode = "following";
    try {
      const cancel = api.follow(id, {
        initialCursor: resume,
        getExpandedSubagentIds: () => scopes,
        onDelta(frame) {
          if (!valid()) return;
          resetCount = 0;
          model.index.apply(frame);
          resume = { generation: frame.stamp.generation, lastEventSeq: frame.stamp.eventSeq };
        },
        onReset(generation) {
          if (!valid()) return;
          if (++resetCount > 2) {
            interrupt();
            resume = null;
            model.emptyFor = null;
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
          // 折叠域按需重载。未决门禁即使不在当前视口也必须核验终态。
          const gates = model.index.gates;
          const pending = [...gates.pendingApprovals, ...gates.pendingElicitations]
            .flatMap(gate => gate.subagentSessionId ? [gate.subagentSessionId] : []);
          scopes = [...new Set([...model.expanded, ...pending])];
          targetSeq = notice.watermarkEventSeq;
          lagGeneration = notice.generation;
          applied = local;
        },
        onRecoveryProgress() {
          if (valid()) model.notice = "正在继续补齐历史，尚未恢复订阅";
          return new Promise<void>(resolve => setTimeout(resolve, 0));
        },
        onGap() {
          if (!valid()) return;
          model.notice = lagGeneration && row.generation && lagGeneration !== row.generation ? "会话已换代，旧订阅未恢复，请重新加载" : "历史存在缺口，订阅已暂停，请重新加载";
          interrupt(true);
        },
        async onRecovered(result) {
          if (!valid()) return;
          const pages = result.pagesChronological;
          const side = result.subagentIndexResult;
          const gen = result.generation;
          if (row.generation && row.generation !== gen) {
            model.notice = "会话已换代，旧订阅未恢复，请重新加载";
            return interrupt();
          }
          if (gen !== lagGeneration || (snapshot.generation && snapshot.generation !== gen) ||
              !side || side.sessionId !== id || side.generation !== gen ||
              !pages.length || pages.some(page => !matches(page, id, gen)) ||
              result.hasWriteGap || result.resumeEventSeq < Math.max(applied, targetSeq)) return interrupt(true);
          const index = model.index;
          // 协议端已核对所有连续页，待办还须覆盖本地各子域的未决版本。
          const children = result.subagentPages;
          for (const scope of scopes) {
            const child = children.filter(page => page.subagentSessionId === scope);
            const range = child[0]?.requiredScopes?.find(r => r.subagentSessionId === scope);
            if (!range) return interrupt(true);
            if (range.requiredFromTurn === null && range.requiredThroughTurn === null) continue;
            const versions = new Map(child.flatMap(page => page.items.map(item =>
              [item.stamp.anchorSeq + ":" + item.itemKey, item.stamp.eventSeq] as const)));
            for (const gate of [...index.gates.pendingApprovals, ...index.gates.pendingElicitations]) {
              if (gate.subagentSessionId !== scope) continue;
              const item = index.read(scope, gate.itemKey, gate.anchorSeq).item;
              if (!item || range.requiredFromTurn == null || range.requiredThroughTurn == null) return interrupt(true);
              if (item.turnIndex < range.requiredFromTurn || item.turnIndex > range.requiredThroughTurn) continue;
              if ((versions.get(gate.anchorSeq + ":" + gate.itemKey) ?? -1) < gate.lastItemEventSeq) return interrupt(true);
            }
          }
          if (!index.recover(result)) return interrupt(true);
          model.history = index.snapshot();
          resume = { generation: gen, lastEventSeq: result.resumeEventSeq };
          model.notice = "";
          model.mode = "following";
        },
        onClose() { if (valid()) interrupt(); },
        onError(error) {
          if (!valid()) return;
          if (lagGeneration && row.generation && lagGeneration !== row.generation) model.notice = "会话已换代，旧订阅未恢复，请重新加载";
          else if (error.message.includes("等待历史提交超时")) model.notice = "等待历史提交超时，旧订阅未恢复，请重新加载";
          interrupt();
        },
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
    model.emptyFor = null;
    const requestedFor = row.generation;
    model.expanded.clear();
    model.index = freshIndex(nodeId, id);
    model.history = null;
    model.restartEarlier = false;
    model.notice = "";
    model.readError = false;
    model.reading = true;
    model.mode = live ? "recovering" : "snapshot";
    try {
      const [page, side] = await Promise.all([api.history(id, generation, null), api.children(id, generation)]);
      if (version !== epoch) return;
      const expected = generation ?? page.generation ?? null;
      const empty = !expected && !page.items.length && !side.subagents.length && page.nextCursorTurn == null;
      const pages = [page];
      const seen = new Set<string>();
      let tail = page;
      while (tail.firstTurnComplete === false) {
        const position = tail.nextContinuation;
        if (!position || seen.has(position)) throw new Error("续读位置无效");
        seen.add(position);
        if (seen.size % 3 === 0) {
          model.notice = "正在继续补齐历史，尚未恢复订阅";
          await new Promise<void>(resolve => setTimeout(resolve, 0));
          if (version !== epoch) return;
        }
        tail = await api.history(id, expected, null, null, position);
        if (version !== epoch) return;
        if (!matches(tail, id, expected)) throw new Error("代际不一致");
        pages.push(tail);
      }
      const index = model.index;
      model.notice = "";
      if (page.sessionId !== id || page.subagentSessionId != null || side.sessionId !== id ||
          (side.generation ?? null) !== expected || (!empty && (!expected || !matches(page, id, expected))) ||
          (!empty && !page.hasWriteGap && !index.initialize(pages)) ||
          ((empty || page.hasWriteGap) && !index.complete(index.begin({ kind: "history", scope: null }), page)) ||
          !index.complete(index.begin({ kind: "subagents" }), side)) throw new Error("历史不一致");
      // 无持久化水位的空页没有代际。只为展示和运行配置关联发起读取时的摘要，不构造恢复游标。
      if (empty && !page.hasWriteGap && page.persistedWatermarkSeq === 0) model.emptyFor = requestedFor;
      model.history = index.snapshot();
      resume = !page.hasWriteGap && expected ? { generation: expected, lastEventSeq: model.history.lastEventSeq } : null;
      model.reading = false;
      if (page.hasWriteGap && !live) return;
      if (page.hasWriteGap) {
        model.notice = "历史存在缺口，订阅已暂停，请重新加载";
        interrupt(true);
        return;
      }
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
    if (disposed || model.reading || model.mode === "recovering" || !prior || (!model.restartEarlier && prior.mainNextCursorTurn === null && !prior.mainNextContinuation)) return;
    const ticket = ++pageVersion;
    const index = model.index;
    model.reading = true;
    model.readError = false;
    try {
      const page = await api.history(id, prior.generation, prior.mainNextCursorTurn, null, prior.mainNextContinuation);
      if (ticket !== pageVersion) return;
      if (!matches(page, id, prior.generation) ||
          (prior.mainNextContinuation ? prior.mainNextContinuation === page.nextContinuation :
            prior.mainNextCursorTurn != null && page.nextCursorTurn === prior.mainNextCursorTurn) ||
          !index.complete(index.begin({ kind: "history", scope: null, historicalOnly: true }), page)) throw new Error("历史不一致");
      model.history = index.snapshot();
      model.restartEarlier = false;
    } catch (error) {
      if (ticket !== pageVersion) return;
      model.readError = true;
      if (prior.mainNextContinuation && api.expiredHistoryPosition(error) &&
          index.expireContinuation(null, prior.mainNextContinuation)) {
        model.history = index.snapshot();
        model.restartEarlier = true;
      }
    } finally {
      if (ticket === pageVersion) model.reading = false;
    }
  }

  async function confirmFollow(generation: NonNullable<Generation>) {
    const cancel = unsubscribe;
    const sent = cancel?.initialSend();
    if (!sent || !cancel) return false;
    await sent;
    const valid = () => !disposed && cancel === unsubscribe && cancel.initialSend() === sent &&
      model.mode === "following" && model.index.generation === generation;
    if (!valid()) return false;
    // 同一连接的后续请求回执排在订阅拒绝之后。发送完成本身不代表宿主确认。
    const side = await api.children(id, generation);
    return valid() && side.sessionId === id && side.generation === generation;
  }

  return { model, earlier, stop, load, confirmFollow,
    get row() { return row; },
    set row(current: SessionRow) {
      row = current;
      if (model.mode === "recovering" && model.history && model.index.generation &&
          row.generation && row.generation !== model.index.generation) {
        model.notice = "会话已换代，旧订阅未恢复，请重新加载";
        interrupt();
      }
    },
    get following() { return following; },
    get disposed() { return disposed; },
    start() {
      if (disposed || following || !model.history || model.history.hasWriteGap || model.mode !== "snapshot") return;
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
