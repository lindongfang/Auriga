// 用受控 Codex 仅登记，不构造历史。节点、存储、订阅和候选客户端均使用当前实现。
import { expect } from "@playwright/test";
import { digest, test } from "./bridge.mjs";

test("IVW-016 VEXT-003 仅登记的真实空首屏以无游标方式跟随，首次发送只发一次", async ({ page, host }) => {
  const control = "existing control";
  const message = "first after registration";
  const button = name => page.getByRole("button", { name, exact: true });
  const history = page.getByLabel("消息时间线", { exact: true });
  const calls = name => host.calls.filter(call => call.action === name);
  await host.seed(control);
  expect(calls("external_sessions_list")).toHaveLength(0);
  await page.getByRole("button", { name: /^目录更多 · / }).click();
  await button("浏览 / 导入外部会话…").click();
  await button("加载更多").click();
  await page.getByRole("button", { name: /第二页摘要/ }).click();
  await expect(page.getByText("历史回答", { exact: true })).toBeVisible();
  expect(calls("external_session_prompt")).toHaveLength(0);
  expect(host.driver()).toEqual([digest(control)]);
  await button("登记并接管").click();

  const registered = () => host.summaries.at(-1)?.find(row => row.sessionId !== host.session);
  await expect.poll(() => !!registered()).toBe(true);
  const { sessionId, generation } = registered();
  expect(typeof generation === "string" && !!generation).toBe(true);
  const forSession = name => calls(name).filter(call => call.payload.sessionId === sessionId);
  const subscriptions = () => host.events.filter(e => e.type === "subscribe" && e.target.streamId === sessionId);
  await expect(history.getByText("暂无历史消息", { exact: true })).toBeVisible();
  await expect.poll(() => subscriptions().length).toBe(1);
  expect(subscriptions()[0].target.resumeCursor).toBeNull();
  expect(calls("external_session_prompt")).toHaveLength(1);
  const request = calls("external_session_prompt")[0].payload;
  expect(request.text).toBeNull();
  expect(request.attachmentBlobIds).toEqual([]);
  for (const name of ["session_history_page", "session_subagents_list"]) {
    expect(forSession(name).map(call => call.payload.generation)).toEqual([null]);
  }
  const pages = host.pages.filter(page => page.sessionId === sessionId);
  expect(pages).toHaveLength(1);
  expect(pages[0].generation ?? null).toBeNull();
  expect(pages[0].persistedWatermarkSeq).toBe(0);
  expect(pages[0].boundarySeq).toBe(0);
  expect(pages[0].hasWriteGap).toBe(false);
  expect(pages[0].items).toHaveLength(0);
  expect(host.driver()).toEqual([digest(control)]);
  expect(host.writes()).toHaveLength(0);

  await page.getByLabel("消息正文", { exact: true }).fill(message);
  await button("发送").click();
  await expect(history.getByText(message, { exact: true })).toBeVisible();
  await expect(history.getByText("accepted", { exact: true })).toBeVisible();
  await expect.poll(() => registered()?.isRunning).toBe(false);
  await host.flush();
  const saved = await host.command("session_history_page", {
    sessionId, generation, turnsPerPage: 10, direction: "backward_from_latest",
  });
  expect(saved.generation === generation && saved.sessionId === sessionId).toBe(true);
  expect(saved.items.filter(row => row.kind === "user_prompt").map(row => row.text)).toEqual([message]);
  expect(saved.items.some(row => /历史问题|历史回答/.test(row.text ?? ""))).toBe(false);
  expect(host.writes().map(entry => entry.action)).toEqual(["session_prompt"]);
  expect(forSession("session_prompt")).toHaveLength(1);
  expect(calls("external_session_prompt")).toHaveLength(1);
  expect(host.driver()).toEqual([digest(control), digest(message)]);
  expect(subscriptions()).toHaveLength(1);
  expect(host.events.filter(event => event.outcome?.status === "err")).toHaveLength(0);
});
