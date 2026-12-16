import { expect, it } from "vitest";
import { createEmptySessionTimeline, type TimelineGenerationToken } from "@auriga/contract-client";
import { historyIdentity, readingPositions } from "../../apps/desktop/vue/features/timeline/reading-positions";

const identity = (node: string, session: string, generation: string) =>
  historyIdentity(createEmptySessionTimeline(node, session, generation as TimelineGenerationToken))!;
const point = { itemKey: "same", anchorSeq: 37, offset: -18.5 };

it("VTLM-009 阅读位置隔离连接、节点、会话和真实代际，空快照不共享键", () => {
  const first = readingPositions();
  const key = identity("a:b", "c", "g");
  first.remember(key, point);
  expect(first.get(key)).toEqual(point);
  expect(first.get(identity("a", "b:c", "g"))).toBeUndefined();
  expect(first.get(identity("a:b", "c", "h"))).toBeUndefined();
  expect(first.get(identity("a:b", "d", "g"))).toBeUndefined();
  expect(readingPositions().get(key)).toBeUndefined();
  expect(historyIdentity(createEmptySessionTimeline("a:b", "c", null))).toBeUndefined();
  expect(historyIdentity(null)).toBeUndefined();
});

it("VTLM-009 只保留最近二十个回看位置，回到底部后移除", () => {
  const positions = readingPositions();
  for (let n = 0; n < 20; n++) positions.remember(String(n), point);
  positions.remember("0", { ...point, anchorSeq: 38 });
  positions.remember("20", point);
  expect(positions.get("0")?.anchorSeq).toBe(38);
  expect(positions.get("1")).toBeUndefined();
  expect(positions.get("2")).toEqual(point);
  positions.remember("0", undefined);
  expect(positions.get("0")).toBeUndefined();
});
