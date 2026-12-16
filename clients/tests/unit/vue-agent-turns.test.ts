import { expect, it, vi } from "vitest";
import { TimelineIndex, type SubagentDelegationPayload, type TimelineGenerationToken } from "@auriga/contract-client";
import { agentTurns } from "../../apps/desktop/vue/features/stage/agent-turns";

const generation = "g" as TimelineGenerationToken;
const agent = (delegationId: string, subagentSessionId = "child"): SubagentDelegationPayload =>
  ({ delegationId, subagentSessionId, parentSessionId: "s", title: "task", status: "completed" });

function source(node = "L") {
  const index = new TimelineIndex(node, "s", generation);
  let eventSeq = 0;
  function put(anchorSeq: number, turnIndex: number, itemKey = "row", delegation?: SubagentDelegationPayload,
    scope: string | null = null, token = generation) {
    index.apply({ streamId: "s", coalesced: false, mergeMode: "replace",
      stamp: { generation: token, anchorSeq, eventSeq: ++eventSeq },
      delta: { kind: delegation ? "subagent_delegation" : itemKey === "prompt" ? "user_prompt" : "assistant_message",
        itemKey, turnIndex, textDelta: String(eventSeq), isComplete: false, subagentSessionId: scope,
        ...(delegation && { delegation }) } });
  }
  return { index, put };
}

function observe(index: TimelineIndex) {
  const turns = agentTurns(index);
  const changed = vi.fn();
  const stop = index.subscribe(notice => { if (turns.update(notice)) changed(); });
  return { turn: turns.turn, changed, stop };
}

it("VSTG-002 主域一万行，正文增量只读目标行，子域不触发轮次重建", () => {
  const { index, put } = source();
  for (let i = 1; i <= 10_000; i++) put(i, 1);
  const view = observe(index);
  const read = vi.spyOn(index, "read");
  const range = vi.spyOn(index, "range");
  view.changed.mockClear();
  for (let i = 1; i <= 100; i++) put(i, 1);
  put(1, 4, "row", agent("same"), "child");
  expect(range.mock.calls.length).toBe(0);
  expect(read).toHaveBeenCalledTimes(100);
  expect(read).toHaveBeenLastCalledWith(null, "row", 100);
  expect(view.changed).not.toHaveBeenCalled();
  expect(index.metrics.fullReads).toBe(0);
  view.stop();
  put(101, 2);
  expect(read).toHaveBeenCalledTimes(100);
});

it("VSTG-002 初次订阅只构建一次，尾部提示与委派按实际变动量读取", () => {
  const { index, put } = source();
  for (let i = 1; i <= 300; i++) put(i, 1);
  const range = vi.spyOn(index, "range");
  const subscribe = vi.spyOn(index, "subscribe");
  const view = observe(index);
  expect(subscribe).toHaveBeenCalledTimes(1);
  const rows = range.mock.results.reduce((sum, result) =>
    result.type === "return" ? sum + result.value.items.length : sum, 0);
  expect(rows).toBe(300);
  range.mockClear();
  const read = vi.spyOn(index, "read");
  const position = vi.spyOn(index, "position");
  for (let turn = 2; turn <= 51; turn++) {
    put(300 + turn * 2, turn, "prompt");
    put(301 + turn * 2, turn, "job", agent("task-" + turn));
    expect(view.turn(agent("task-" + turn))).toBe(turn);
    expect(view.turn(agent("other"))).toBe(turn);
  }
  expect(range.mock.calls.length).toBe(0);
  expect(read).toHaveBeenCalledTimes(100);
  expect(position.mock.calls.length).toBeLessThanOrEqual(100);
  expect(index.metrics.fullReads).toBe(0);
  view.stop();
});

it("VAGT-002 与当前主时间线逐步对照，同键异锚、同锚异键、前插与委派改写", () => {
  const { index, put } = source();
  const view = observe(index);
  const targets: Array<SubagentDelegationPayload & { parentAnchorSeq?: number }> = [
    agent("one"), agent("two"), agent("unknown"), agent("redirect", "other"),
    ...[0, 1, 4, 5, 6, 7, 9, 12].map(parentAnchorSeq => ({ ...agent("", ""), parentAnchorSeq }))];
  function check() {
    const rows = index.snapshot().mainItems;
    const links = rows.filter(row => row.kind === "subagent_delegation" && row.delegation);
    for (const target of targets) {
      const found = links.findLast(row => row.delegation?.delegationId === target.delegationId)
        ?? links.findLast(row => row.delegation?.subagentSessionId === target.subagentSessionId)
        ?? rows.findLast(row => typeof target.parentAnchorSeq === "number" && row.anchorSeq <= target.parentAnchorSeq);
      expect(view.turn(target)).toBe(Math.max(1, found?.turnIndex ?? 1));
    }
  }
  put(9, 6, "same", agent("two")); check();
  put(5, 2, "same", agent("one")); check();
  put(5, 3, "z", agent("one")); check();
  put(1, 0, "prompt"); check();
  put(7, 4, "prompt"); check();
  put(9, 6, "same", agent("redirect", "other")); check();
  put(5, 2, "z"); check();
  put(5, 5, "same", agent("one")); check();
  put(6, 4); check();
  put(9, 8, "same"); check();
  view.stop();
});

it("VAGT-002 缺失标识不能误命中字面值相同的委派，较早提示可前移同轮分界", () => {
  const { index, put } = source();
  put(1, 2, "prompt");
  put(9, 6, "job", agent("undefined", "null"));
  put(10, 7, "job", agent("null", "undefined"));
  const view = observe(index);
  expect(view.turn({ delegationId: "undefined" })).toBe(6);
  expect(view.turn({ subagentSessionId: "undefined" })).toBe(7);
  expect(view.turn({ delegationId: null, subagentSessionId: null })).toBe(1);
  expect(view.turn({ parentAnchorSeq: 5 })).toBe(2);
  view.changed.mockClear();
  put(4, 6, "prompt");
  expect(view.changed).toHaveBeenCalledTimes(1);
  expect(view.turn({ parentAnchorSeq: 5 })).toBe(6);
  expect(view.turn({ parentAnchorSeq: 3 })).toBe(2);
  view.stop();
});

it("VSTG-002 跨版本缺失通知时按当前位置恢复，后续正文恢复单行读取", () => {
  const { index, put } = source();
  const view = agentTurns(index);
  let skip = false;
  const stop = index.subscribe(change => { if (!skip) view.update(change); });
  put(9, 5, "job", agent("one"));
  skip = true;
  put(4, 3, "job", agent("two"));
  skip = false;
  const range = vi.spyOn(index, "range");
  put(9, 6, "job", agent("one"));
  expect(view.turn(agent("two"))).toBe(3);
  expect(view.turn(agent("one"))).toBe(6);
  expect(range).toHaveBeenCalledTimes(1);
  put(9, 7, "job", agent("one"));
  expect(view.turn(agent("one"))).toBe(7);
  expect(range).toHaveBeenCalledTimes(1);
  stop();
});

it("VAGT-001 换代重置、旧代迟到、跨节点同标识及释放互不污染", () => {
  const a = source();
  a.put(10, 4, "same", agent("one"));
  const first = observe(a.index);
  expect(first.turn(agent("one"))).toBe(4);
  const next = "g2" as TimelineGenerationToken;
  a.index.reset(next);
  a.put(10, 8, "same", agent("one"));
  expect(first.turn(agent("one"))).toBe(1);
  a.put(10, 3, "same", agent("one"), null, next);
  expect(first.turn(agent("one"))).toBe(3);
  first.stop();
  const b = source("B");
  const second = observe(b.index);
  b.put(10, 5, "same", agent("one"));
  a.put(10, 9, "same", agent("one"), null, next);
  expect(first.turn(agent("one"))).toBe(3);
  expect(second.turn(agent("one"))).toBe(5);
  second.stop();
});
