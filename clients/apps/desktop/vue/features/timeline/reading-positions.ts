import type { Timeline } from "../../models";

interface ReadingPosition {
  itemKey: string;
  anchorSeq: number;
  offset: number;
}

export function historyIdentity(history: Timeline["history"]) {
  if (!history?.generation) return;
  return JSON.stringify([history.nodeId, history.sessionId, history.generation]);
}

// 由当前连接的工作区持有，随连接销毁。只记回看的行标识和像素偏移，不保留正文或 DOM。
export function readingPositions() {
  const entries = new Map<string, ReadingPosition>();
  return {
    get(key: string) { return entries.get(key); },
    remember(key: string, position: ReadingPosition | undefined) {
      entries.delete(key);
      if (!position) return;
      entries.set(key, position);
      if (entries.size > 20) entries.delete(entries.keys().next().value!);
    },
  };
}

export type ReadingPositions = ReturnType<typeof readingPositions>;
