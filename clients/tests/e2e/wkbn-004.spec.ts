import { expect, test, type Locator, type Page } from "@playwright/test";
import type { RecordedCommandCall } from "../../apps/desktop/src/workbench/mock-transport.js";

const root = "appr-main-4";
const secondary = "appr-local-cancel";
const child = "appr-sub-2";
const session = "sess-alpha";
const modal = "subagent-workbench-modal";
const four = [
  ["allow_once", "仅本次允许", "allow_once"],
  ["allow_always", "始终允许", "allow_always"],
  ["reject_once", "本次拒绝", "reject_once"],
  ["reject_always", "永久拒绝", "reject_always"],
] as const;
const two = [
  ["approve_read", "授权读取目录", "allow_once"],
  ["deny_read", "拒绝读取", "reject_once"],
] as const;

async function payloads(page: Page, action: RecordedCommandCall["action"] = "approval_decide") {
  return page.evaluate((kind) => {
    const host = window.__aurigaMockHost;
    if (!host) throw new Error("missing local workbench test host");
    return host.getCommandCalls().filter(c => c.action === kind).map(c => c.payload);
  }, action);
}

function card(page: Page, id: string): Locator {
  const scope = id === child ? page.getByTestId(modal) : page.getByTestId("conversation-canvas");
  return scope.getByTestId("approval-card-" + id);
}

async function pending(page: Page, id: string, options: typeof four | typeof two) {
  const item = card(page, id);
  await expect(item).toHaveAttribute("data-approval-status", "pending");
  await expect(item.getByTestId("approval-status-" + id)).toHaveText("等待审批");
  await expect(item.locator('input[type="checkbox"], [role="switch"]')).toHaveCount(0);
  const buttons = item.getByTestId("approval-options-" + id).locator("button");
  await expect(buttons).toHaveCount(options.length + 1);
  for (const [index, [option, label, kind]] of options.entries()) {
    const button = buttons.nth(index);
    await expect(button).toHaveAttribute("data-testid", "approval-option-" + id + "-" + option);
    await expect(button).toHaveAttribute("data-option-kind", kind);
    await expect(button).toHaveText(label);
    await expect(button).toBeEnabled();
  }
  await expect(buttons.last()).toHaveAttribute("data-testid", "approval-cancel-" + id);
  await expect(buttons.last()).toHaveText("取消本轮");
  await expect(buttons.last()).toBeEnabled();
}

async function frozen(page: Page, id: string, choice?: readonly [string, string]) {
  const item = card(page, id);
  const status = item.getByTestId("approval-status-" + id);
  await expect(item).toHaveAttribute("data-approval-status", choice ? "approved" : "cancelled");
  await expect(status).toHaveText(choice ? "已裁决 · " + choice[1] : "已取消");
  if (choice) await expect(status).toHaveAttribute("data-selected-option-id", choice[0]);
  else expect(await status.getAttribute("data-selected-option-id")).toBeNull();
  await expect(item.getByTestId("approval-options-" + id)).toHaveCount(0);
  await expect(item.locator('[data-testid^="approval-option-"], [data-testid^="approval-cancel-"]')).toHaveCount(0);
}

async function openChild(page: Page) {
  await page.getByTestId("subagent-toggle-sub-sec-1").click();
  await expect(page.getByTestId(modal)).toBeVisible();
  await expect(card(page, child)).toBeVisible();
  const source = card(page, child).getByTestId("approval-subagent-" + child);
  await expect(source).toBeVisible();
  await expect(source).toContainText("sub-sec-1");
}

async function closeChild(page: Page) {
  await page.getByTestId("subagent-modal-close-btn").click();
  await expect(page.getByTestId(modal)).toHaveCount(0);
}

test.describe("WKBN-004 Solid 审批裁决", () => {
  test.use({ viewport: { width: 1280, height: 800 } });
  test.beforeEach(async ({ page }) => {
    await page.clock.install();
    await page.goto("/");
    await expect(page.getByTestId("workbench-shell")).toBeVisible();
    await page.getByTestId("sidebar-session-select-sess-alpha").click();
    await page.getByTestId("conv-display-mode-trigger").click();
    await page.getByTestId("conv-mode-option-all").click();
    await pending(page, root, four);
    expect(await payloads(page)).toEqual([]);
  });

  test("阻塞首个回执，全部选项与取消立即禁用，只发送第二个选项", async ({ page }) => {
    await pending(page, secondary, two);
    await page.clock.pauseAt(await page.evaluate(() => Date.now() + 5_000));
    await page.evaluate(() => window.__aurigaMockHost!.setApprovalDelayMs(2_000));

    // 整组点击在同一浏览器任务内完成，避免自动等待把第二击推迟到响应之后。
    const state = await card(page, root).getByTestId("approval-options-" + root).evaluate(group => {
      const buttons = [...group.querySelectorAll("button")];
      const second = buttons[1];
      if (!second || second.disabled) throw new Error("missing second action");
      second.click();
      const disabled = buttons.map(button => button.isConnected && button.disabled);
      for (const button of buttons) button.click();
      return disabled;
    });
    expect(state).toEqual([true, true, true, true, true]);
    const chosen = {
      sessionId: session, approvalId: root, decision: { outcome: "selected", optionId: "allow_always" },
    };
    await expect.poll(() => payloads(page)).toEqual([chosen]);
    await expect(card(page, root).getByTestId("approval-status-" + root)).toHaveText("提交裁决中…");
    await expect(card(page, root).locator("button:disabled")).toHaveCount(5);
    await page.clock.fastForward(2_001);
    await page.clock.resume();
    await frozen(page, root, ["allow_always", "始终允许"]);
    await page.evaluate(() => window.__aurigaMockHost!.setApprovalDelayMs(0));
    await pending(page, secondary, two);
    await card(page, secondary).getByTestId("approval-cancel-" + secondary).click();
    await frozen(page, secondary);
    expect(await payloads(page)).toEqual([
      chosen, { sessionId: session, approvalId: secondary, decision: { outcome: "cancelled" } },
    ]);
  });

  test("另一连接发回 Replace，主子均按确切选项冻结，本窗零提交", async ({ page }) => {
    await openChild(page);
    await pending(page, child, two);
    await page.evaluate(() => {
      const host = window.__aurigaMockHost!;
      host.resolveApprovalRemotely("sess-alpha", "appr-sub-2", "approved", "approve_read");
      host.resolveApprovalRemotely("sess-alpha", "appr-main-4", "approved", "allow_always");
    });
    await frozen(page, child, ["approve_read", "授权读取目录"]);
    await frozen(page, root, ["allow_always", "始终允许"]);
    await closeChild(page);
    await pending(page, secondary, two);
    await openChild(page);
    await frozen(page, child, ["approve_read", "授权读取目录"]);
    expect(await payloads(page)).toEqual([]);
  });

  test("运行取消后接收主子失败关闭更新，不代发审批裁决", async ({ page }) => {
    await openChild(page);
    await pending(page, child, two);
    await closeChild(page);
    await page.evaluate(() => {
      window.__aurigaMockHost!.setSessionIdleWarning("sess-alpha", null, { isRunning: true });
    });
    await page.getByTestId("composer-stop-btn").click();
    await expect.poll(() => payloads(page, "session_cancel")).toEqual([{ sessionId: session }]);
    await openChild(page);
    await pending(page, child, two);
    // 模拟宿主的 session_cancel 不发送审批终态。通过其流接口另发取消通知。
    await page.evaluate(() => {
      const host = window.__aurigaMockHost!;
      for (const id of ["appr-main-4", "appr-local-cancel", "appr-sub-2", "appr-grandchild-1"]) {
        host.resolveApprovalRemotely("sess-alpha", id, "cancelled");
      }
    });
    await frozen(page, child);
    await frozen(page, root);
    await closeChild(page);
    await frozen(page, secondary);
    await openChild(page);
    await frozen(page, child);
    expect(await payloads(page)).toEqual([]);
    expect(await payloads(page, "session_cancel")).toEqual([{ sessionId: session }]);
  });
});
