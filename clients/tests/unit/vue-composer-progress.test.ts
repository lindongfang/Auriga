import { expect, it, vi } from "vitest";
import { TimelineIndex, type TimelineDelta, type TimelineGenerationToken } from "@auriga/contract-client";
import { projectStage } from "../../apps/desktop/vue/features/stage/projection";

it("VI-087 输入坞只取最新主回合清单，协作区保留历史清单，普通增量只读变动锚点", () => {
  const generation = "g" as TimelineGenerationToken;
  const index = new TimelineIndex("L", "s", generation);
  let eventSeq = 0;
  function publish(delta: TimelineDelta, anchor?: number) {
    index.apply({ streamId: "s", coalesced: false, mergeMode: "replace",
      stamp: { generation, eventSeq: ++eventSeq, anchorSeq: anchor ?? eventSeq }, delta });
  }
  const plan = (title: string, turnIndex: number): TimelineDelta => ({
    kind: "plan_checklist", itemKey: "same", turnIndex, textDelta: null, isComplete: true,
    planChecklist: { title, items: [{ id: "first", text: title, status: "pending" }] },
  });
  publish(plan("第一轮", 1));
  const subscribe = vi.spyOn(index, "subscribe");
  const projection = projectStage(index);
  expect(subscribe).toHaveBeenCalledTimes(1);
  expect(projection.view.currentPlan).toBe(projection.view.plan);
  const read = vi.spyOn(index, "read");
  const range = vi.spyOn(index, "range");
  publish({ ...plan("子任务", 9), subagentSessionId: "child" });
  expect(projection.view.currentPlan?.title).toBe("第一轮");
  publish({ kind: "user_prompt", itemKey: "next", turnIndex: 2, isComplete: true, textDelta: "第二轮" });
  expect(projection.view.currentPlan).toBeNull();
  expect(projection.view.plan?.title).toBe("第一轮");
  publish(plan("旧锚更新", 1), 1);
  expect(projection.view.currentPlan).toBeNull();
  expect(projection.view.plan?.title).toBe("旧锚更新");
  expect(read.mock.calls).toEqual([[null, "next", 3], [null, "same", 1]]);
  expect(range).not.toHaveBeenCalled();
  projection.dispose();

  const reopened = projectStage(index);
  expect(reopened.view.currentPlan).toBeNull();
  expect(reopened.view.plan?.title).toBe("旧锚更新");
  range.mockClear();
  publish(plan("第二轮清单", 2));
  expect(reopened.view.currentPlan?.title).toBe("第二轮清单");
  expect(reopened.view.currentPlan).toBe(reopened.view.plan);
  expect(subscribe).toHaveBeenCalledTimes(2);
  expect(range).not.toHaveBeenCalled();
  expect(index.metrics.fullReads).toBe(0);
  reopened.dispose();
});

it("VI-091 同代同轮清单重建或原位更新时身份不变，异锚、异轮、换代彼此隔离", () => {
  function identity(token = "g", turnIndex = 1, anchorSeq = 1, itemKey = "plan") {
    const generation = token as TimelineGenerationToken;
    const index = new TimelineIndex("L", "s", generation);
    const stage = projectStage(index);
    const publish = (eventSeq: number, title: string) => index.apply({
      streamId: "s", coalesced: false, mergeMode: "replace", stamp: { generation, eventSeq, anchorSeq },
      delta: { kind: "plan_checklist", itemKey, turnIndex, isComplete: true, textDelta: null,
        planChecklist: { title, items: [{ id: "1", text: "步骤", status: "completed" }] } },
    });
    publish(anchorSeq, "清单");
    const key = stage.view.currentPlanKey;
    expect(key).toBeTruthy();
    publish(anchorSeq + 1, "原地更新");
    expect(stage.view.currentPlan?.title).toBe("原地更新");
    expect(stage.view.currentPlanKey).toBe(key);
    stage.dispose();
    return key;
  }

  const first = identity();
  expect(identity()).toBe(first);
  expect(new Set([first, identity("g", 1, 2), identity("g", 2), identity("next"), identity("g", 1, 1, "other")]).size).toBe(5);
});
