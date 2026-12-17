import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { open } from "../support/prompt-session";

// 只用确认框替代选择步骤。两种样本和受控下行 DREG-006 共用同一原始输入。
async function confirmPreview(page: Page, sample: string, accept: boolean) {
  const pending = page.waitForEvent("dialog");
  const choice = page.evaluate(text => window.confirm(text), sample);
  const dialog = await pending;
  expect(dialog.type()).toBe("confirm");
  expect(dialog.message()).toBe(sample);
  if (accept) await dialog.accept();
  else await dialog.dismiss();
  expect(await choice).toBe(accept);
}

test("DREG-012 命令与角色预览替身、取消及下一轮都不注入内容", async ({ page }) => {
  const samples: unknown = JSON.parse(readFileSync(new URL("./dreg-composer.json", import.meta.url), "utf8"));
  if (!Array.isArray(samples) || samples.length !== 2) throw Error("expected two samples");
  const { input, button, probe, errors } = await open(page);
  const send = button("发送");
  const expected: string[] = [];
  async function verify() {
    const { commands, uploads } = await probe();
    expect(uploads).toEqual([]);
    expect(commands.slice(0, 3).map(c => c.action)).toEqual([
      "session_list", "session_history_page", "session_subagents_list",
    ]);
    // @ 可能触发文件名查询。此命令不提交输入，也不访问下行驱动。
    expect(commands.slice(3).filter(c => c.action !== "workspace_files_list")).toEqual(
      expected.map(text => ({ action: "session_prompt", payload: { sessionId: "s", text, attachmentBlobIds: [] } })),
    );
  }
  async function submit(text: string) {
    await expect(input).toHaveValue(text);
    await expect(send).toBeEnabled();
    await verify();
    await send.click();
    await expect(input).toHaveValue("");
    expected.push(text);
    await verify();
  }
  for (const [index, sample] of samples.entries()) {
    if (typeof sample !== "string") throw Error("expected text");
    expect(sample.startsWith(index === 0 ? "/" : "@")).toBe(true);
    await confirmPreview(page, sample, false);
    await expect(input).toHaveValue("");
    await expect(send).toBeDisabled();
    await verify();
    await confirmPreview(page, sample, true);
    await verify();
    await input.fill(sample);
    await submit(sample);
    await input.fill("plain follow-up");
    await submit("plain follow-up");
    await input.pressSequentially(sample);
    await submit(sample);
  }
  expect(expected).toHaveLength(6);
  expect(errors).toEqual([]);
});
