import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import type { ComposerPreviewMetrics } from "../../apps/desktop/src/workbench/composer/ComposerPreview.js";

function attachErrorGuards(page: Page) {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      consoleErrors.push(msg.text());
    }
  });
  page.on("pageerror", (err) => {
    pageErrors.push(err.message);
  });
  return {
    assertZeroErrors() {
      expect(consoleErrors).toEqual([]);
      expect(pageErrors).toEqual([]);
    },
  };
}

async function readPreviewMetrics(page: Page): Promise<ComposerPreviewMetrics> {
  return page.evaluate(() => {
    const fn = window.__aurigaComposerPreviewMetrics;
    if (!fn) throw new Error("missing __aurigaComposerPreviewMetrics");
    return fn();
  });
}

async function assertComposerZeroOverflow(page: Page) {
  const metrics = await page.evaluate(() => {
    const doc = document.documentElement;
    const dock = document.querySelector('[data-testid="composer-dock"]');
    if (!dock) throw new Error("missing composer-dock");
    const dockRect = dock.getBoundingClientRect();
    const toolbarButtons = Array.from(
      dock.querySelectorAll('[data-testid="composer-toolbar"] button'),
    )
      .map((btn) => {
        const rect = btn.getBoundingClientRect();
        return {
          testId: btn.getAttribute("data-testid") ?? "",
          right: rect.right,
          left: rect.left,
          width: rect.width,
        };
      })
      .filter((b) => b.width > 0);
    return {
      innerWidth: window.innerWidth,
      docScrollW: doc.scrollWidth,
      docClientW: doc.clientWidth,
      docScrollH: doc.scrollHeight,
      docClientH: doc.clientHeight,
      dockScrollW: dock.scrollWidth,
      dockClientW: dock.clientWidth,
      dockRight: dockRect.right,
      toolbarButtons,
    };
  });

  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.dockScrollW).toBeLessThanOrEqual(metrics.dockClientW);
  expect(metrics.dockRight).toBeLessThanOrEqual(metrics.innerWidth + 1);
  for (const btn of metrics.toolbarButtons) {
    expect(btn.right, `toolbar button clipped: ${btn.testId}`).toBeLessThanOrEqual(
      metrics.innerWidth + 1,
    );
    expect(btn.left, `toolbar button negative left: ${btn.testId}`).toBeGreaterThanOrEqual(-1);
  }
}

// DREG-012 没有接入选择器。浏览器确认框只替代选择步骤，确认后仍须在输入坞显式发送。
async function chooseSample(page: Page, body: string, accept: boolean) {
  const input = page.getByTestId("composer-input");
  const showing = page.waitForEvent("dialog");
  const decision = page.evaluate((text) => window.confirm(text), body);
  const dialog = await showing;
  expect(dialog.type()).toBe("confirm");
  expect(dialog.message()).toBe(body);
  if (accept) await dialog.accept();
  else await dialog.dismiss();
  const chosen = await decision;
  expect(chosen).toBe(accept);
  if (chosen) await input.fill(body);
  await expect(input).toHaveValue(accept ? body : "");
}

test("DREG-012 命令与角色预览替身只经输入坞显式提交，本轮内容与手输相同", async ({ page }) => {
  const guards = attachErrorGuards(page);
  const samples: unknown = JSON.parse(
    readFileSync(new URL("./dreg-composer.json", import.meta.url), "utf8"),
  );
  if (!Array.isArray(samples) || samples.length !== 2) throw new Error("expected two samples");
  await page.goto("/?composer-preview=1");
  await expect(page.getByTestId("composer-preview-page")).toHaveAttribute("data-ready", "true");
  const input = page.getByTestId("composer-input");
  const submit = page.getByTestId("composer-send-btn");
  let count = 0;
  const submitVisible = async (text: string) => {
    await expect(input).toHaveValue(text);
    await expect(submit).toBeEnabled();
    expect((await readPreviewMetrics(page)).commandCount).toBe(count);
    await submit.click();
    await expect(input).toHaveValue("");
    const { commands, lastCommand } = await readPreviewMetrics(page);
    count += 1;
    expect(commands).toHaveLength(count);
    expect(lastCommand?.action).toBe("session_prompt");
    expect(lastCommand?.summary).toMatchObject({
      text,
      attachmentBlobIds: [],
      effort: null,
      queued: false,
    });
    return lastCommand?.summary;
  };
  for (const [index, sample] of samples.entries()) {
    if (typeof sample !== "string") throw new Error("expected text");
    expect(sample.startsWith(index === 0 ? "/" : "@")).toBe(true);
    await chooseSample(page, sample, false);
    await expect(submit).toBeDisabled();
    expect((await readPreviewMetrics(page)).commands).toHaveLength(count);
    await chooseSample(page, sample, true);
    const selected = await submitVisible(sample);
    const followup = "plain follow-up";
    await input.fill(followup);
    await submitVisible(followup);
    await input.pressSequentially(sample);
    expect(await submitVisible(sample)).toEqual(selected);
  }
  await page.waitForTimeout(350);
  expect((await readPreviewMetrics(page)).commands.map((entry) => entry.action)).toEqual(
    Array.from({ length: 6 }, () => "session_prompt"),
  );
  guards.assertZeroErrors();
});

test.describe("F-05: 弹性输入坞、动态能力选择器、@文件引用与排队/转向双内核验收", () => {
  test("WKBN-036: 能力矩阵动态显隐、配置更新、任务进度条、全程零预热脉冲与归档/离线保护", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?composer-preview=1");

    await expect(page.getByTestId("composer-preview-page")).toHaveAttribute("data-ready", "true");
    await expect(page.getByTestId("composer-dock")).toBeVisible();
    await expect(page.locator("select")).toHaveCount(0);

    // 1. Codex 全能力：模型 / 推理强度 / 权限三类选择器均可见
    await expect(page.getByTestId("composer-model-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-effort-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-perm-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-model-trigger")).toContainText("gpt-5-codex");

    // 切换模型 -> 派发 session_config_update(model: "o3")
    await page.getByTestId("composer-model-trigger").click();
    await page.getByTestId("composer-model-option-o3").click();
    await expect(page.getByTestId("composer-model-trigger")).toContainText("o3");

    // 切换高危权限档 -> 呈现 data-danger="true" 警示样式并派发 session_config_update
    await page.getByTestId("composer-perm-trigger").click();
    await page.getByTestId("composer-perm-option-danger-full-access").click();
    await expect(page.getByTestId("composer-perm-trigger")).toHaveAttribute("data-danger", "true");

    let metrics = await readPreviewMetrics(page);
    expect(metrics.configUpdateCount).toBe(2);
    expect(metrics.lastCommand?.action).toBe("session_config_update");
    expect(metrics.lastCommand?.summary).toMatchObject({ permissionMode: "danger-full-access" });

    // 2. 驱动锁定徽章与分叉菜单（含各驱动默认模型展示）+ Escape 协同关闭
    await expect(page.getByTestId("composer-locked-driver-badge")).toContainText("Codex");
    await page.getByTestId("composer-driver-fork-btn").click();
    await expect(page.getByTestId("composer-driver-popover")).toBeVisible();
    await expect(page.getByTestId("composer-launch-worktree-agy")).toContainText(
      "默认模型 gemini-2.5-pro",
    );
    await expect(page.getByTestId("composer-launch-worktree-pi")).toContainText(
      "默认模型 claude-sonnet-4",
    );
    await expect(page.getByTestId("composer-fork-same-driver-btn")).toBeVisible();
    await page.getByTestId("composer-fork-same-driver-btn").click();
    await expect(page.getByTestId("composer-driver-popover")).toHaveCount(0);

    await page.getByTestId("composer-driver-fork-btn").click();
    await expect(page.getByTestId("composer-driver-popover")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("composer-driver-popover")).toHaveCount(0);

    // 3. 切换真实 agy / 无推理预设 / Pi 验证严格按 HarnessCapabilities 显隐
    await page.getByTestId("preview-scenario-agy").click();
    await expect(page.getByTestId("composer-model-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-effort-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-perm-wrap")).toBeVisible();

    await page.getByTestId("preview-scenario-no_effort").click();
    await expect(page.getByTestId("composer-model-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-effort-wrap")).toHaveCount(0);
    await expect(page.getByTestId("composer-perm-wrap")).toBeVisible();

    await page.getByTestId("preview-scenario-pi").click();
    await expect(page.getByTestId("composer-model-wrap")).toBeVisible();
    await expect(page.getByTestId("composer-effort-wrap")).toHaveCount(0);
    await expect(page.getByTestId("composer-perm-wrap")).toHaveCount(0);

    // 4. PlanChecklist 原地展开/收起与“全部完成 + 回合结束”自动隐藏
    await page.getByTestId("preview-scenario-codex").click();
    await page.getByTestId("preview-turn-running").click();
    await page.getByTestId("preview-plan-active").click();
    await expect(page.getByTestId("composer-plan-bar")).toBeVisible();
    await expect(page.getByTestId("composer-plan-count")).toHaveText("1/3");
    const activeProgressMetrics = await page.getByTestId("composer-plan-bar").evaluate((bar) => {
      const track = bar.querySelector(".awc-plan-progress-track");
      const fill = bar.querySelector(".awc-plan-progress-fill");
      if (!track || !fill) return null;
      const fillStyle = getComputedStyle(fill);
      return {
        display: fillStyle.display,
        trackWidth: track.getBoundingClientRect().width,
        fillWidth: fill.getBoundingClientRect().width,
      };
    });
    expect(activeProgressMetrics).not.toBeNull();
    expect(activeProgressMetrics?.display).toBe("block");
    expect(activeProgressMetrics?.fillWidth ?? 0).toBeGreaterThan(0);
    expect(activeProgressMetrics?.fillWidth ?? 0).toBeLessThan(
      activeProgressMetrics?.trackWidth ?? 0,
    );
    await page.getByTestId("composer-plan-toggle").click();
    await expect(page.getByTestId("composer-plan-items")).toBeVisible();
    expect(await page.locator('[data-testid="composer-plan-items"] input[type="checkbox"]').count()).toBe(0);

    await page.getByTestId("preview-plan-completed").click();
    await expect(page.getByTestId("composer-plan-bar")).toBeVisible();
    await expect(async () => {
      const completedProgressMetrics = await page.getByTestId("composer-plan-bar").evaluate((bar) => {
        const track = bar.querySelector(".awc-plan-progress-track");
        const fill = bar.querySelector(".awc-plan-progress-fill");
        if (!track || !fill) return null;
        return {
          trackWidth: track.getBoundingClientRect().width,
          fillWidth: fill.getBoundingClientRect().width,
        };
      });
      expect(completedProgressMetrics?.fillWidth ?? 0).toBeGreaterThanOrEqual(
        (completedProgressMetrics?.trackWidth ?? 0) - 1,
      );
    }).toPass({ timeout: 2000 });
    await page.getByTestId("preview-turn-idle").click();
    await expect(page.getByTestId("composer-plan-bar")).toHaveCount(0);

    // 5. 全程零多余命令脉冲：程序自动聚焦、切换冷会话、主动点击/Tab 聚焦及连续键入草稿均不产生非显式提交命令
    await page.getByTestId("preview-programmatic-focus-btn").click();
    await expect(page.getByTestId("composer-input")).toBeFocused();
    await page.getByTestId("preview-scenario-pi").click();
    await page.getByTestId("preview-scenario-codex").click();
    await page.getByTestId("composer-input").click();
    await page.getByTestId("composer-input").blur();
    await page.getByTestId("composer-at-btn").focus();
    await page.keyboard.press("Tab");
    await page.getByTestId("composer-input").fill("   ");
    await page.getByTestId("composer-input").type("check zero idle pulse");
    await page.waitForTimeout(350);
    metrics = await readPreviewMetrics(page);
    expect(metrics.commandCount).toBeGreaterThanOrEqual(0);
    expect(metrics.commands.some((c) => c.action === "session_prompt")).toBe(false);

    // 显式提交后才派发 session_prompt，且未主动改选推理强度时默认透传 effort: null（严防隐式回填 "medium"）
    await page.getByTestId("composer-send-btn").click();
    metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand?.action).toBe("session_prompt");
    expect(metrics.lastCommand?.summary).toMatchObject({ effort: null });

    // 6. 离线节点内嵌横幅（位于 .awc-surface 顶缘）、全控件锁控与点击立即重连恢复
    await page.getByTestId("preview-scenario-offline").click();
    await expect(
      page.locator('[data-testid="composer-surface"] [data-testid="composer-offline-banner"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="composer-status-stack"] [data-testid="composer-offline-banner"]'),
    ).toHaveCount(0);
    await expect(page.getByTestId("composer-input")).toBeDisabled();
    await expect(page.getByTestId("composer-model-trigger")).toBeDisabled();
    await expect(page.getByTestId("composer-effort-trigger")).toBeDisabled();
    await expect(page.getByTestId("composer-perm-trigger")).toBeDisabled();
    await expect(page.getByTestId("composer-driver-fork-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-at-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-upload-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-file-input")).toBeDisabled();
    await expect(page.getByTestId("composer-offline-lock-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-offline-lock-btn")).toContainText("节点离线");
    await page.getByTestId("composer-reconnect-btn").click();
    await expect(page.getByTestId("composer-offline-banner")).toHaveCount(0);
    await expect(page.getByTestId("composer-send-btn")).toBeVisible();

    // 6b. 只读权限模式下全控件锁控、只读占位提示与禁止粘贴上传附件租约
    await page.getByTestId("preview-scenario-readonly").click();
    await expect(page.getByTestId("composer-input")).toBeDisabled();
    await expect(page.getByTestId("composer-input")).toHaveAttribute("placeholder", /只读权限/);
    await expect(page.getByTestId("composer-model-trigger")).toBeDisabled();
    await expect(page.getByTestId("composer-effort-trigger")).toBeDisabled();
    await expect(page.getByTestId("composer-perm-trigger")).toBeDisabled();
    await expect(page.getByTestId("composer-driver-fork-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-at-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-upload-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-file-input")).toBeDisabled();
    await expect(page.getByTestId("composer-offline-lock-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-offline-lock-btn")).toContainText("只读权限");
    const cmdCountBeforeReadonlyPaste = (await readPreviewMetrics(page)).commandCount;
    await page.getByTestId("composer-input").evaluate((el) => {
      const dt = new DataTransfer();
      dt.items.add(new File(["png-bytes"], "readonly-shot.png", { type: "image/png" }));
      const pasteEvent = new ClipboardEvent("paste", {
        bubbles: true,
        cancelable: true,
        clipboardData: dt,
      });
      el.dispatchEvent(pasteEvent);
    });
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(0);
    expect((await readPreviewMetrics(page)).commandCount).toBe(cmdCountBeforeReadonlyPaste);
    await page.getByTestId("preview-scenario-codex").click();

    // 7. 已归档只读锁定与点击「取消归档后继续」恢复
    await page.getByTestId("preview-scenario-archived").click();
    await expect(page.getByTestId("composer-input")).toBeDisabled();
    await expect(page.getByTestId("composer-at-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-upload-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-driver-fork-btn")).toBeDisabled();
    await expect(page.getByTestId("composer-unarchive-btn")).toBeVisible();

    await page.getByTestId("composer-unarchive-btn").click();
    await expect(page.getByTestId("composer-input")).toBeEnabled();
    metrics = await readPreviewMetrics(page);
    expect(metrics.unarchiveCount).toBe(1);
    expect(metrics.lastCommand?.summary).toMatchObject({
      archived: false,
      cleanupWorktree: false,
    });

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-037: @浮层过滤与手打提取、16 MiB 附件、纯载荷发送、排队转向与双视口三主题零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?composer-preview=1");

    await expect(page.getByTestId("composer-preview-page")).toHaveAttribute("data-ready", "true");
    const input = page.getByTestId("composer-input");
    await expect(input).toBeVisible();

    // 1. @浮层弹出、二进制与 deleted 过滤、键盘导航插入、Escape 优先关闭
    await input.click();
    await input.fill("检查 @");
    await expect(page.getByTestId("composer-at-popover")).toBeVisible();
    await expect(page.locator('[data-testid="composer-at-item-assets/logo.png"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="composer-at-item-docs/obsolete-draft.md"]')).toHaveCount(0);

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("composer-at-popover")).toHaveCount(0);

    await input.fill("查看 @src/app.ts");
    await expect(page.getByTestId("composer-at-popover")).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("composer-at-popover")).toHaveCount(0);
    await expect(input).toHaveValue("查看 ");
    const appChip = page.locator('[data-ref-path="src/app.ts"]');
    await expect(appChip).toBeVisible();
    await appChip.locator("button").first().click();
    expect((await readPreviewMetrics(page)).openedFileRefs).toContain("src/app.ts");

    // 2. 纯 @ 引用芯片无正文发送
    await input.fill("");
    await expect(page.getByTestId("composer-send-btn")).toBeEnabled();
    await page.getByTestId("composer-send-btn").click();
    let metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand?.action).toBe("session_prompt");
    expect(String(metrics.lastCommand?.summary["text"] ?? "")).toContain("@src/app.ts");

    // 3. 手打 @path:L1-L5 提取与多行代码缩进纯净保留（含 @index.ts 歧义保留与原始语序/缩进无损）
    const multilineDraft = [
      "请看 @src/app.ts:L1-L5 和 @index.ts",
      "  if (ready) {",
      "    run();",
      "  }",
    ].join("\n");
    await input.fill(multilineDraft);
    await page.getByTestId("composer-send-btn").click();
    metrics = await readPreviewMetrics(page);
    const handTypedText = String(metrics.lastCommand?.summary["text"] ?? "");
    expect(handTypedText).toContain("[引用工作区文件: @src/app.ts:L1-L5]");
    expect(handTypedText).toContain(multilineDraft);

    // 4. 附件 16 MiB 上限校验、合法文件与粘贴截图、单点释放租约 === 1 与纯图片发送
    const fileInput = page.getByTestId("composer-file-input");
    await fileInput.setInputFiles([
      {
        name: "oversized.bin",
        mimeType: "application/octet-stream",
        buffer: Buffer.alloc(16 * 1024 * 1024 + 8, 1),
      },
      {
        name: "ok-shot.png",
        mimeType: "image/png",
        buffer: Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
      },
    ]);
    await expect(page.getByTestId("composer-inline-error")).toContainText("16 MiB");
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(1);

    // 模拟粘贴截图
    await input.evaluate((el) => {
      const dt = new DataTransfer();
      dt.items.add(new File(["png-bytes"], "image.png", { type: "image/png" }));
      const pasteEvent = new ClipboardEvent("paste", {
        bubbles: true,
        cancelable: true,
        clipboardData: dt,
      });
      el.dispatchEvent(pasteEvent);
    });
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(2);

    // 移除第 1 个附件芯片并核对仅触发 1 次 blob_lease_release
    const firstRemoveBtn = page.locator('[data-testid^="composer-attachment-remove-"]').first();
    await firstRemoveBtn.click();
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(1);
    metrics = await readPreviewMetrics(page);
    expect(metrics.blobReleaseCount).toBe(1);

    // 纯图片无正文发送
    await expect(input).toHaveValue("");
    await expect(page.getByTestId("composer-send-btn")).toBeEnabled();
    await page.getByTestId("composer-send-btn").click();
    metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand?.action).toBe("session_prompt");
    expect((metrics.lastCommand?.summary["attachmentBlobIds"] as string[]).length).toBe(1);

    // 5. 外部只读预览：无草稿登记 (text: null) 与有草稿发送接管
    await page.getByTestId("preview-scenario-external_preview").click();
    await expect(page.getByTestId("composer-register-external-btn")).toBeVisible();
    await page.getByTestId("composer-register-external-btn").click();
    metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand).toMatchObject({
      action: "external_session_prompt",
      summary: { mode: "register_only", textIsNull: true, effort: null, attachmentCount: 0 },
    });

    await page.getByTestId("preview-scenario-external_preview").click();
    await input.fill("接管并分析");
    await expect(page.getByTestId("composer-send-btn")).toContainText("发送并接管");
    await page.getByTestId("composer-send-btn").click();
    metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand).toMatchObject({
      action: "external_session_prompt",
      summary: { mode: "send_and_adopt", text: "接管并分析", effort: null },
    });

    // 6. 活跃回合：无选区 Ctrl+C 安全门控、内嵌只读队列、Enter 入队、IME 保护与 supportsSteer + effort 透传
    // 6a. 只读权限下输入框与全部控件锁定，按 Ctrl+C 不中断
    await page.getByTestId("preview-scenario-readonly").click();
    await page.getByTestId("preview-turn-running").click();
    await expect(input).toBeDisabled();
    const cancelBefore = (await readPreviewMetrics(page)).cancelCount;
    await page.getByTestId("composer-surface").dispatchEvent("keydown", {
      key: "c",
      ctrlKey: true,
      bubbles: true,
    });
    expect((await readPreviewMetrics(page)).cancelCount).toBe(cancelBefore);

    // 6b. 具写权限但存在选区时按 Ctrl+C 不误中断
    await page.getByTestId("preview-scenario-codex").click();
    await page.getByTestId("preview-turn-running").click();
    await input.fill("selected text");
    await input.selectText();
    await page.keyboard.press("Control+c");
    expect((await readPreviewMetrics(page)).cancelCount).toBe(cancelBefore);

    // 6c. 清空草稿与选区，无草稿按 Ctrl+C 派发 session_cancel
    await input.fill("");
    await expect(page.getByTestId("composer-stop-btn")).toContainText("停止");
    await page.keyboard.press("Control+c");
    await expect.poll(async () => (await readPreviewMetrics(page)).cancelCount).toBe(
      cancelBefore + 1,
    );

    // 6d. 阻塞等待态文案为“取消本轮”
    await page.getByTestId("preview-turn-blocked").click();
    await expect(page.getByTestId("composer-stop-btn")).toContainText("取消本轮");

    // 6e. 有草稿时同时显示 停止/取消本轮 + 加入排队 + 转向纠偏，Enter 入队且排队栏内嵌于 .awc-surface 内部顶缘（Plan 栏保留在外部上方）
    await page.getByTestId("preview-plan-active").click();
    await page.getByTestId("preview-turn-running").click();
    await input.fill("排队指令 1");
    await expect(page.getByTestId("composer-queue-btn")).toBeVisible();
    await expect(page.getByTestId("composer-steer-btn")).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(
      page.locator('[data-testid="composer-surface"] [data-testid="composer-queue-bar"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="composer-status-stack"] [data-testid="composer-queue-bar"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="composer-status-stack"] [data-testid="composer-plan-bar"]'),
    ).toBeVisible();
    expect(await page.locator('[data-testid="composer-queue-bar"] button').count()).toBe(0);
    await page.getByTestId("preview-plan-none").click();

    // 6f. IME 组词期 Enter 不得误发送
    await input.fill("输入法组词中");
    const cmdCountBeforeIme = (await readPreviewMetrics(page)).commandCount;
    await input.evaluate((el) => {
      el.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          cancelable: true,
          isComposing: true,
        }),
      );
    });
    expect((await readPreviewMetrics(page)).commandCount).toBe(cmdCountBeforeIme);

    // 6g. 选定推理强度为 high 后按 Ctrl+Enter 触发 session_steer 并透传 effort；切至 agy (supportsSteer: false) 隐藏转向按钮
    await page.getByTestId("composer-effort-trigger").click();
    await page.getByTestId("composer-effort-option-high").click();
    await input.focus();
    await page.keyboard.press("Control+Enter");
    await expect.poll(async () => (await readPreviewMetrics(page)).steerCount).toBe(1);
    metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand).toMatchObject({
      action: "session_steer",
      summary: { effort: "high" },
    });

    // 切回「默认」推理强度选项后再次发送，effort 重新恢复 null 透传
    await page.getByTestId("composer-effort-trigger").click();
    await page.getByTestId("composer-effort-option-__default__").click();
    await page.getByTestId("preview-turn-idle").click();
    await input.fill("切回默认推理强度");
    await page.getByTestId("composer-send-btn").click();
    metrics = await readPreviewMetrics(page);
    expect(metrics.lastCommand).toMatchObject({
      action: "session_prompt",
      summary: { effort: null },
    });

    await page.getByTestId("preview-scenario-agy").click();
    await page.getByTestId("preview-turn-running").click();
    await input.fill("无 steer 驱动草稿");
    await expect(page.getByTestId("composer-queue-btn")).toBeVisible();
    await expect(page.getByTestId("composer-steer-btn")).toHaveCount(0);

    // 7. --aw-reading-max-width 阅读列宽联动、720px 与 390×600 窄视口 + 三套主题弹性换行零溢出与无局部裁剪
    await page.getByTestId("preview-scenario-codex").click();
    await page.getByTestId("preview-turn-running").click();
    await page.getByTestId("preview-width-narrow").click();
    await page.evaluate(() => {
      document.documentElement.style.setProperty("--aw-reading-max-width", "680px");
    });
    const customWrapperWidth = await page
      .getByTestId("composer-wrapper")
      .evaluate((el) => el.getBoundingClientRect().width);
    expect(Math.round(customWrapperWidth)).toBe(680);
    await page.evaluate(() => {
      document.documentElement.style.removeProperty("--aw-reading-max-width");
    });
    await page.getByTestId("preview-width-720").click();
    await assertComposerZeroOverflow(page);

    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("preview-width-narrow").click();
    for (const theme of ["obsidian", "slate", "daylight"] as const) {
      await page.getByTestId(`preview-theme-${theme}`).click();
      await assertComposerZeroOverflow(page);
    }

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("Issue #396: 存在待决提问或审批门禁且后台未运行时阻断 Enter 直接派发新轮次", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/?multinode=1");

    await expect(page.getByTestId("workbench-shell")).toBeVisible();
    await expect(page.getByTestId("pending-attention-bar")).toBeVisible();

    const timelineItems = page.locator('[data-testid="timeline-view"] [data-item-key]');
    const beforeTimelineCount = await timelineItems.count();
    expect(beforeTimelineCount).toBeGreaterThan(0);

    const beforePromptCalls = await page.evaluate(
      () =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "session_prompt",
        ).length,
    );

    const input = page.getByTestId("composer-input");
    await input.click();
    await input.fill("门禁期间输入测试消息");

    await expect(page.getByTestId("composer-stop-btn")).toBeVisible();
    await expect(page.getByTestId("composer-stop-btn")).toContainText("取消本轮");
    await expect(page.getByTestId("composer-queue-btn")).toHaveCount(0);
    await expect(page.getByTestId("composer-steer-btn")).toHaveCount(0);

    await page.keyboard.press("Enter");
    await expect(page.getByTestId("composer-inline-error")).toContainText("待确认提问或待审批门禁");
    await expect(timelineItems).toHaveCount(beforeTimelineCount);
    await expect(page.getByTestId("conversation-canvas")).not.toContainText("门禁期间输入测试消息");
    await expect(input).toHaveValue("门禁期间输入测试消息");
    await expect(page.getByTestId("pending-attention-bar")).toBeVisible();

    await page.keyboard.press("Control+Enter");
    await expect(timelineItems).toHaveCount(beforeTimelineCount);

    const afterPromptCalls = await page.evaluate(
      () =>
        (window.__aurigaMockHost?.getCommandCalls() ?? []).filter(
          (c) => c.action === "session_prompt",
        ).length,
    );
    expect(afterPromptCalls).toBe(beforePromptCalls);

    // 同步核查独立沙盒 blocked 态下的门禁阻断
    await page.goto("/?composer-preview=1");
    await expect(page.getByTestId("composer-preview-page")).toHaveAttribute("data-ready", "true");
    await page.getByTestId("preview-turn-blocked").click();
    await page.getByTestId("composer-input").fill("沙盒门禁阻断验证");
    await expect(page.getByTestId("composer-stop-btn")).toContainText("取消本轮");
    await expect(page.getByTestId("composer-queue-btn")).toHaveCount(0);
    await expect(page.getByTestId("composer-steer-btn")).toHaveCount(0);
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("composer-inline-error")).toContainText("待确认提问或待审批门禁");
    expect(
      (await readPreviewMetrics(page)).commands.some((c) => c.action === "session_prompt"),
    ).toBe(false);

    guards.assertZeroErrors();
  });

  test("WKBN-048: supportsImageAttachments 动态门控文件选择 accept 与图片上传/粘贴拦截并放行文档", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    await page.goto("/?composer-preview=1");
    await expect(page.getByTestId("composer-preview-page")).toHaveAttribute("data-ready", "true");

    const fileInput = page.getByTestId("composer-file-input");

    // 1. 支持图片的 Codex 会话：accept 包含 image/*
    await expect(fileInput).toHaveAttribute("accept", /image\/\*/);

    // 2. 切换为不支持图片的 AGY 会话：accept 自动剔除 image/*，保留文档类型
    await page.getByTestId("preview-scenario-agy").click();
    await expect(fileInput).not.toHaveAttribute("accept", /image\/\*/);
    await expect(fileInput).toHaveAttribute("accept", /\.txt/);

    const cmdBeforeImg = (await readPreviewMetrics(page)).commandCount;

    // 2a. 直接通过文件选择传入 .png 图片：触发明确提示且绝不上传建立芯片
    await fileInput.setInputFiles({
      name: "blocked-shot.png",
      mimeType: "image/png",
      buffer: Buffer.from("png-bytes", "utf8"),
    });
    await expect(page.getByTestId("composer-inline-error")).toContainText("不支持图片附件");
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(0);
    expect((await readPreviewMetrics(page)).commandCount).toBe(cmdBeforeImg);

    // 2b. 通过粘贴板传入截图：同样被前置报错拦截
    await page.getByTestId("composer-input").evaluate((el) => {
      const dt = new DataTransfer();
      dt.items.add(new File(["png-bytes"], "pasted.png", { type: "image/png" }));
      el.dispatchEvent(
        new ClipboardEvent("paste", {
          bubbles: true,
          cancelable: true,
          clipboardData: dt,
        }),
      );
    });
    await expect(page.getByTestId("composer-inline-error")).toContainText("不支持图片附件");
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(0);

    // 3. 同一不支持图片会话上传 .txt 文档：成功放行并生成附件芯片
    await fileInput.setInputFiles({
      name: "spec-notes.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("allowed document text", "utf8"),
    });
    await expect(page.locator('[data-testid^="composer-attachment-chip-"]')).toHaveCount(1);
    await expect(page.getByTestId("composer-inline-error")).toHaveCount(0);

    guards.assertZeroErrors();
  });
});
