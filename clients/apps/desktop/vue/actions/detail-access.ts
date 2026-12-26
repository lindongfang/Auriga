import type { SessionApi } from "../backend/api";
import type { Message } from "../models/timeline";
import type { Feed } from "./streams";
import { DetailInvalidated, type ReadHistoryDetail } from "./history-detail";

/** 详情请求只能来自当前选中行的原始引用。连接、根和加载批次不可跨段替换。 */
export function detailAccess(api: SessionApi, selected: () => Feed | null | undefined, active: () => boolean) {
  function current(item: Message) {
    const feed = selected();
    return !!feed && !feed.disposed && active() && api.valid() &&
      feed.model.index.read(item.subagentSessionId ?? null, item.itemKey, item.anchorSeq).item === item;
  }
  const read: ReadHistoryDetail = async (item, ref, offset, signal) => {
    const target = selected();
    const index = target?.model.index;
    const generation = index?.generation;
    const valid = () => current(item) && selected() === target && index === target?.model.index &&
      generation === index?.generation && !signal.aborted && item.details?.includes(ref);
    if (!target || !generation || !valid()) throw new DetailInvalidated();
    try {
      const result = await api.historyDetail({
        sessionId: target.row.sessionId, generation, subagentSessionId: item.subagentSessionId,
        itemKey: item.itemKey, field: ref.field, revision: ref.revision, offset,
      }, signal);
      if (!valid()) throw new DetailInvalidated();
      return result;
    } catch (error) {
      if (!valid()) throw new DetailInvalidated();
      throw error;
    }
  };
  return { current, read };
}

export type DetailAccess = ReturnType<typeof detailAccess>;
