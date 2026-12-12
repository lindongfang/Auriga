import { test, expect } from "@playwright/test";
import { resolve } from "node:path";

test("独立挂载 SessionPicker，每次操作仅派发一个事件并在卸载时释放", async ({ page }) => {
  const { build } = await import("vite");
  const { default: vue } = await import("@vitejs/plugin-vue");
  const output = await build({
    configFile: false, plugins: [vue()], logLevel: "error",
    define: { "process.env.NODE_ENV": JSON.stringify("production") },
    build: {
      write: false,
      lib: { entry: resolve("tests/component/picker.ts"), formats: ["iife"], name: "PickerTest" },
    },
  });
  const bundle = Array.isArray(output) ? output[0] : output;
  if (!bundle || !("output" in bundle)) throw Error("组件测试构建失败");
  await page.addScriptTag({ content: bundle.output[0].code });
  const counts = () => page.evaluate(() => Reflect.get(window, "counts")());
  await page.getByRole("button", { name: /样例/ }).press("Enter");
  expect(await counts()).toEqual({ chosen: ["样例"], dismissed: 0 });
  await page.keyboard.press("Escape");
  expect(await counts()).toEqual({ chosen: ["样例"], dismissed: 1 });
  await page.evaluate(() => Reflect.get(window, "dispose")());
  await page.keyboard.press("Escape");
  await expect(page.getByRole("textbox")).toHaveCount(0);
  expect(await counts()).toEqual({ chosen: ["样例"], dismissed: 1 });
});
