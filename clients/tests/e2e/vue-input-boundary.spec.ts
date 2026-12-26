import { expect, test } from "@playwright/test";
import { openAgentSession } from "../support/agent-session";
import { open } from "../support/prompt-session";

// 双内核网页分项。只在浏览器页内派发事件，不作为系统输入法或原生窗口位移证明。
for (const width of [1280, 390]) {
  test("VPRM-005 / VCMD-001 组合起止与键盘还焦 " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { input, probe, errors } = await open(page);
    const draft = "组合草稿\n保留末行";
    const commands = page.getByRole("combobox", { name: "搜索命令" });
    const sends = async () => (await probe()).commands.filter(c =>
      ["session_prompt", "session_steer", "session_cancel", "session_review"].includes(c.action));
    await input.fill(draft);
    await input.dispatchEvent("compositionstart", { data: "" });
    await input.dispatchEvent("compositionupdate", { data: "组" });
    // 覆盖合成期间未随键盘事件上报 isComposing 的路径。
    for (const key of [{ key: "Enter" }, { key: "Escape" }, { key: "k", ctrlKey: true },
      { key: "k", metaKey: true }, { key: ",", ctrlKey: true }]) {
      await input.dispatchEvent("keydown", key);
      await expect(input).toBeFocused();
      await expect(input).toHaveValue(draft);
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(commands).toHaveCount(0);
      expect(await sends()).toEqual([]);
    }
    await input.dispatchEvent("compositionend", { data: "组" });
    await input.dispatchEvent("keydown", { key: "Enter", keyCode: 229 });
    await expect(input).toHaveValue(draft);
    expect(await sends()).toEqual([]);
    await input.press("Control+k");
    await expect(commands).toBeFocused();
    await commands.press("Escape");
    await expect(commands).toHaveCount(0);
    await expect(input).toBeFocused();
    await expect(input).toHaveValue(draft);
    await input.press("Enter");
    await expect(input).toHaveValue("");
    expect((await sends()).map(c => [c.action, c.payload.text])).toEqual([["session_prompt", draft]]);
    expect((await probe()).uploads).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("VPRM-005 声明支持转向的运行会话只允许普通排队 " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, input, probe, errors } = await open(page);
    const draft = "  排队草稿\n  保留缩进";
    const actions = async () => (await probe()).commands.filter(c =>
      ["session_prompt", "session_steer", "session_cancel", "session_review", "session_prewarm",
        "session_config_update"].includes(c.action));
    await probe(2);
    await input.fill(draft);
    await expect(button("排队")).toBeEnabled();
    await expect(page.getByRole("button", { name: /转向|纠偏/ })).toHaveCount(0);
    for (const key of ["Control+Enter", "Meta+Enter"]) {
      await input.press(key);
      await expect(input).toBeFocused();
      await expect(input).toHaveValue(draft);
      expect(await actions()).toEqual([]);
    }
    await input.press("Control+k");
    const search = page.getByRole("combobox", { name: "搜索命令" });
    await search.fill("转向");
    await expect(page.getByText("没有匹配的命令", { exact: true })).toBeVisible();
    await search.press("Enter");
    await expect(search).toBeFocused();
    await search.press("Escape");
    await expect(input).toBeFocused();
    await expect(input).toHaveValue(draft);
    expect(await actions()).toEqual([]);
    await input.press("Enter");
    await expect(input).toHaveValue("");
    expect((await actions()).map(c => [c.action, c.payload.text])).toEqual([["session_prompt", draft]]);
    expect((await probe()).uploads).toEqual([]);
    expect(errors).toEqual([]);
  });

  test("IVS-011 网页标题栏拖动命中与窗口三键分离 " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 600 : 800 });
    const { button, errors } = await openAgentSession(page, "daylight", false, [], undefined, "tauri-windows");
    const title = page.locator(".chat-header .chat-title");
    await expect(title).toHaveText("Atlas");
    await expect(title).toBeVisible();
    await title.hover();
    const draggable = await title.evaluate(element => {
      const rect = element.getBoundingClientRect();
      const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
      return hit === element && hit.hasAttribute("data-tauri-drag-region") && !hit.closest("button");
    });
    expect(draggable).toBe(true);
    const controls = page.getByRole("group", { name: "窗口控制" });
    await expect(controls).toBeVisible();
    await expect(controls).toHaveAttribute("data-tauri-drag-region", "false");
    expect((await controls.boundingBox())?.width).toBe(102);
    for (const label of ["最小化窗口", "最大化窗口", "关闭窗口"]) {
      const target = button(label);
      await expect(target).toBeVisible();
      expect(await target.evaluate(element => {
        const rect = element.getBoundingClientRect();
        const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
        return hit !== null && hit.closest("button") === element && !hit.hasAttribute("data-tauri-drag-region") &&
          hit.closest("[data-tauri-drag-region]")?.getAttribute("data-tauri-drag-region") === "false";
      })).toBe(true);
    }
    expect(errors).toEqual([]);
  });
}
