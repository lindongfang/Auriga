import { describe, expect, it } from "vitest";
import { createPinia } from "pinia";
import { bindWindow } from "../../apps/desktop-workbench/vue/app/runtime/bind";
import { useSessions } from "../../apps/desktop-workbench/vue/models/sessions";
import { keyOf, type Update } from "../../apps/desktop-workbench/vue/models";

const base = { project: "test", branch: "main", status: "空闲", question: "", answer: "" };
const entries = [
  { ...base, node: "local", id: "1", title: "本地一" },
  { ...base, node: "local", id: "2", title: "本地二" },
  { ...base, node: "remote", id: "1", title: "远程一" },
] as const;

describe("预览窗口", () => {
  it("按节点和会话隔离，重复释放、迟到回调不污染其他窗口", () => {
    const listeners = new Set<(event: Update) => void>();
    function mount() {
      const sessions = useSessions(createPinia());
      let late: ((event: Update) => void) | undefined;
      const dispose = bindWindow((receive) => {
        late = receive;
        listeners.add(receive);
        return () => listeners.delete(receive);
      }, sessions);
      return { sessions, dispose, push: (text: string) => late?.({ ...entries[0], text, mine: false }) };
    }
    for (let round = 0; round < 3; round++) {
      const a = mount();
      const b = mount();
      expect(listeners.size).toBe(2);
      for (const item of entries) a.sessions.edit(item, item.title);
      for (const item of entries) expect(a.sessions.drafts[keyOf(item)]).toBe(item.title);
      expect(b.sessions.drafts).toEqual({});
      a.push("后台更新");
      expect(b.sessions.messages).toEqual({});
      expect(Object.keys(a.sessions.messages)).toEqual([keyOf(entries[0])]);
      a.dispose();
      a.dispose();
      a.push("迟到");
      expect(listeners.size).toBe(1);
      expect(a.sessions.messages[keyOf(entries[0])]).toHaveLength(1);
      b.push("仍可用");
      expect(b.sessions.messages[keyOf(entries[0])]?.[0]?.text).toBe("仍可用");
      b.dispose();
      expect(listeners.size).toBe(0);
    }
  });
});
