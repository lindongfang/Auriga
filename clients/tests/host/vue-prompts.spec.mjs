import { expect } from "@playwright/test";
import { realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { digest, test } from "./bridge.mjs";

async function compose(page, mode) {
  const button = name => page.getByRole("button", { name, exact: true });
  const editor = page.getByLabel("消息正文", { exact: true });
  if (mode === "selected" || mode === "typed") {
    await editor.fill("@");
    await expect(page.locator(".choices button")).toHaveCount(1);
    await editor.press(mode === "selected" ? "Enter" : "Escape");
  } else if (mode === "lines") {
    await button("文件").click();
    await button("a.ts").click();
    await button("新版第 1 行").click();
    await button("新版第 2 行").click({ modifiers: ["Shift"] });
    await button("引用回对话").click();
  }
  if (mode === "selected" || mode === "lines") await expect(page.locator(".chips")).toContainText("a.ts");
  const body = "\n   多字节—α\n    beta  \n";
  const input = (mode === "typed" ? "@a.ts" : "") + body;
  await editor.fill(input);
  expect(await editor.inputValue() === input).toBe(true);
  const header = mode === "plain" ? "" : "[引用工作区文件: @a.ts" + (mode === "lines" ? ":L1-L2" : "") + "]\n\n";
  return header + body;
}

async function state(host) {
  const { sessions } = await host.command("session_list", { includeArchived: false });
  const row = sessions.find(s => s.sessionId === host.session);
  return [row?.isRunning, row?.queuedInputs];
}

for (const queued of [false, true]) for (const mode of ["plain", "selected", "typed", "lines"]) {
  const action = queued ? "排队" : "发送";
  test("IVW-012/013 受控驱动逐字节核对 · " + action + " · " + mode, async ({ page, host }) => {
    const { workspace } = await host.start;
    const root = realpathSync(workspace);
    expect(dirname(dirname(root)) === realpathSync(host.home)).toBe(true);
    writeFileSync(join(root, "a.ts"), "const a = 1\nconst b = 2\nconst c = 3\n", { flag: "wx" });
    const control = queued ? "browser-transcript-stream" : "fixture existing";
    await host.seed(control);
    const expected = await compose(page, mode);
    await page.getByRole("button", { name: action, exact: true }).click();
    await expect.poll(() => host.writes().length).toBe(1);
    const [{ requestId, action: command, payload }] = host.writes();
    expect(command).toBe("session_prompt");
    expect(payload.sessionId === host.session && payload.text === expected).toBe(true);
    expect(payload.attachmentBlobIds.length).toBe(0);
    const ack = () => host.events.find(e => e.requestId === requestId)?.outcome?.response?.data;
    await expect.poll(() => ack()?.sessionId === host.session && !!ack()?.runId).toBe(true);

    if (queued) {
      // 首轮驱动仍在等待。节点须已接纳队列项，驱动尚未收到第二轮。
      await expect.poll(() => state(host)).toEqual([true, 1]);
      expect(host.driver()).toEqual([digest(control)]);
      for (let step = 0; step < 5; step++) host.signal("go-" + step);
    }
    await expect.poll(() => host.driver().length).toBe(2);
    await expect.poll(() => state(host)).toEqual([false, 0]);
    await host.flush();
    const saved = await host.command("session_history_page", {
      sessionId: host.session, generation: host.generation, turnsPerPage: 10, direction: "backward_from_latest",
    });
    expect(saved.sessionId === host.session && saved.generation === host.generation && !saved.hasWriteGap).toBe(true);
    const rows = saved.items.filter(row => row.kind === "user_prompt");
    expect(rows.length).toBe(2);
    expect(rows.filter(row => row.text === expected && row.promptStatus == null).length).toBe(1);
    expect(host.driver()).toEqual([digest(control), digest(expected)]);
    expect(host.writes().length).toBe(1);
  });
}
