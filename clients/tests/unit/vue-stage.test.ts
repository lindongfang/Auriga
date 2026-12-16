import { expect, it, vi } from "vitest";
import { TimelineIndex, type TimelineGenerationToken } from "@auriga/contract-client";
import { projectStage } from "../../apps/desktop/vue/features/stage/projection";

it("VSTG-002 增量只读取受影响的消息，释放后不再接收变化", () => {
  const generation = "g" as TimelineGenerationToken;
  const index = new TimelineIndex("L", "s", generation);
  const plan = (eventSeq: number, anchorSeq: number, title: string) => index.apply({
    streamId: "s", coalesced: false, stamp: { generation, eventSeq, anchorSeq }, mergeMode: "replace",
    delta: { itemKey: String(anchorSeq), kind: "plan_checklist", turnIndex: 1, isComplete: false,
      textDelta: null, planChecklist: { title, items: [] } },
  });
  plan(1, 1, "old");
  plan(2, 2, "new");
  const subscribe = vi.spyOn(index, "subscribe");
  const projection = projectStage(index, "1:1");
  expect(subscribe).toHaveBeenCalledTimes(1);
  expect(projection.view.plan?.title).toBe("new");
  const read = vi.spyOn(index, "read");
  const range = vi.spyOn(index, "range");
  plan(3, 1, "changed");
  expect(read.mock.calls).toEqual([[null, "1", 1]]);
  expect(range).not.toHaveBeenCalled();
  expect(projection.view.item?.planChecklist?.title).toBe("changed");
  expect(projection.view.plan?.title).toBe("new");
  projection.dispose();
  plan(4, 2, "later");
  expect(read).toHaveBeenCalledTimes(1);
  const reopened = projectStage(index);
  expect(reopened.view.plan?.title).toBe("later");
  expect(index.metrics.fullReads).toBe(0);
  reopened.dispose();
});
