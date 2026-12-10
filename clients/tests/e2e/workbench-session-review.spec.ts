import { expect, test, type Page } from "@playwright/test";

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

async function assertBoundsAndStyleInvariants(page: Page) {
  await expect(page.locator("select")).toHaveCount(0);
  const metrics = await page.evaluate(() => {
    const doc = document.documentElement;
    const shell = document.querySelector('[data-testid="workbench-shell"]');
    const reviewModal = document.querySelector('[data-testid="modal-session-review"]');

    let hasBackdropBlur = false;
    const targets: Element[] = [];
    if (shell) targets.push(shell);
    if (reviewModal) targets.push(reviewModal);
    const inspPanel = document.querySelector('[data-testid="inspector-panel"]');
    if (inspPanel) targets.push(inspPanel);
    for (const el of targets) {
      const style = window.getComputedStyle(el);
      if (style.backdropFilter && style.backdropFilter.includes("blur")) {
        hasBackdropBlur = true;
      }
    }

    const htmlContent = document.body?.innerHTML ?? "";
    // 禁止出现未转义脚本或内联危险属性（以脚本/事件属性检查兜底）
    const hasUnexpectedInlineScript = /<script\b/i.test(htmlContent);

    return {
      docScrollW: doc.scrollWidth,
      docClientW: doc.clientWidth,
      docScrollH: doc.scrollHeight,
      docClientH: doc.clientHeight,
      shellScrollW: shell?.scrollWidth ?? 0,
      shellClientW: shell?.clientWidth ?? 0,
      modalOverflow: reviewModal ? reviewModal.scrollWidth > reviewModal.clientWidth : false,
      hasBackdropBlur,
      hasUnexpectedInlineScript,
    };
  });

  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.shellScrollW).toBeLessThanOrEqual(metrics.shellClientW);
  expect(metrics.modalOverflow).toBe(false);
  expect(metrics.hasBackdropBlur).toBe(false);
  expect(metrics.hasUnexpectedInlineScript).toBe(false);
}

async function ensureRightPanelOpen(page: Page) {
  const panel = page.getByTestId("inspector-panel");
  if ((await panel.count()) === 0 || !(await panel.isVisible())) {
    await page.getByTestId("aw-toggle-right-btn").click();
  }
  await expect(panel).toBeVisible();
  await page.getByTestId("inspector-tab-files").click();
}

async function createIdleCodexSession(page: Page, title: string) {
  await page.getByTestId("sidebar-header-new-session").click();
  await expect(page.getByTestId("modal-new-session")).toBeVisible();
  await page.getByTestId("new-session-title-input").fill(title);
  await page.getByTestId("new-session-dir-input").fill("D:/Workspace/Auriga");
  await page.getByTestId("new-session-submit").click();
  await expect(page.getByTestId("modal-new-session")).toHaveCount(0);
  await expect(page.getByTestId("conv-session-title")).toContainText(title);
}

test.describe("WKBN-044: Codex 超集 session_review 原生内联代码审查双内核验收", () => {
  test("双入口、四类 ReviewTargetWire、空值拦截、Esc 焦点栈与流式 Diff 渲染（1280x800 & 390x600）", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    // 1. 默认选中 sess-alpha（supportsReview=true 但存在 4 条待决审批）：右栏入口可见但处于互斥禁用态
    await ensureRightPanelOpen(page);
    const alphaReviewBtn = page.getByTestId("inspector-code-review-btn");
    await expect(alphaReviewBtn).toBeVisible();
    await expect(alphaReviewBtn).toBeDisabled();
    await expect(page.getByTestId("inspector-code-review-reason")).toContainText("待决审批");

    // 2. 新建空闲 Codex 会话（无待决审批）：右栏入口启用，测试从右栏打开 + Esc 关闭 + 表单复位
    await createIdleCodexSession(page, "Codex Review Session");
    await ensureRightPanelOpen(page);
    await expect(page.getByTestId("inspector-code-review-btn")).toBeEnabled();
    await expect(page.getByTestId("inspector-code-review-reason")).toHaveCount(0);

    await page.getByTestId("inspector-code-review-btn").click();
    await expect(page.getByTestId("modal-session-review")).toBeVisible();
    await expect(page.getByTestId("review-target-uncommittedChanges")).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await assertBoundsAndStyleInvariants(page);

    // 2a. 空值拦截：切换至 baseBranch 并清空输入 -> 提交被拦截并显示错误
    await page.getByTestId("review-target-baseBranch").click();
    await page.getByTestId("review-base-branch-input").fill("   ");
    await page.getByTestId("review-submit-btn").click();
    await expect(page.getByTestId("review-validation-error")).toBeVisible();
    await expect(page.getByTestId("modal-session-review")).toBeVisible();

    // 2b. 按 Esc 经 LIFO EscapeStack 关闭弹窗（不误关闭外层工作台），重新打开确认已复位为 uncommittedChanges
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);
    await expect(page.getByTestId("workbench-shell")).toBeVisible();

    await page.getByTestId("inspector-code-review-btn").click();
    await expect(page.getByTestId("review-target-uncommittedChanges")).toHaveAttribute(
      "aria-checked",
      "true",
    );

    // 3. 提交四类 ReviewTargetWire 并断言协议载荷与时间线实时输出
    // 3a. uncommittedChanges
    await page.getByTestId("review-submit-btn").click();
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);
    await expect(page.getByTestId("timeline-view")).toContainText("已完成原生代码审查（uncommittedChanges）");
    await expect(page.locator('[data-testid^="file-changes-card-"]').first()).toBeVisible();

    // 3b. 通过 ⌘K 命令中心入口打开弹窗并提交 baseBranch
    await page.getByTestId("aw-open-cmd-btn").click();
    await expect(page.getByTestId("command-center-modal")).toBeVisible();
    await page.getByTestId("command-center-input").fill("Code Review");
    await expect(page.getByTestId("cmd-item-act:review")).toBeVisible();
    await page.getByTestId("cmd-item-act:review").click();
    await expect(page.getByTestId("modal-session-review")).toBeVisible();

    await page.getByTestId("review-target-baseBranch").click();
    await page.getByTestId("review-base-branch-input").fill("release/v1");
    await page.getByTestId("review-submit-btn").click();
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);
    await expect(page.getByTestId("timeline-view")).toContainText("对比基准分支 release/v1");

    // 3c. commit（含 SHA + title）
    await page.getByTestId("inspector-code-review-btn").click();
    await page.getByTestId("review-target-commit").click();
    await page.getByTestId("review-commit-sha-input").fill("a1b2c3d4");
    await page.getByTestId("review-commit-title-input").fill("fix control plane race");
    await page.getByTestId("review-submit-btn").click();
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);
    await expect(page.getByTestId("timeline-view")).toContainText(
      "提交 a1b2c3d4（fix control plane race）",
    );

    // 3d. custom
    await page.getByTestId("inspector-code-review-btn").click();
    await page.getByTestId("review-target-custom").click();
    await page.getByTestId("review-custom-instructions-input").fill("重点核查权限与空值边界");
    await page.getByTestId("review-submit-btn").click();
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);
    await expect(page.getByTestId("timeline-view")).toContainText("已完成原生代码审查（custom）");

    // 校验 4 次真实发出的 session_review 命令载荷
    const reviewPayloads = await page.evaluate(() =>
      (window.__aurigaMockHost?.getCommandCalls() ?? [])
        .filter((c) => c.action === "session_review")
        .map((c) => (c.payload as { target: unknown }).target),
    );
    expect(reviewPayloads).toEqual([
      { type: "uncommittedChanges" },
      { type: "baseBranch", branch: "release/v1" },
      { type: "commit", sha: "a1b2c3d4", title: "fix control plane race" },
      { type: "custom", instructions: "重点核查权限与空值边界" },
    ]);

    // 4. 窄视口 390x600 下（右栏抽屉按架构自动收敛隐藏）经 ⌘K 命令中心唤起弹窗，验证零水平溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("aw-open-cmd-btn").click();
    await expect(page.getByTestId("command-center-modal")).toBeVisible();
    await page.getByTestId("command-center-input").fill("Code Review");
    await page.getByTestId("cmd-item-act:review").click();
    await expect(page.getByTestId("modal-session-review")).toBeVisible();
    await page.getByTestId("review-target-commit").click();
    await assertBoundsAndStyleInvariants(page);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);

    // 5. 切回 1280x800（rightOpen 仍为 true，待 resize 生效后右栏自动恢复可见），验证活跃回合运行中互斥禁用态
    await page.setViewportSize({ width: 1280, height: 800 });
    await expect(page.getByTestId("inspector-panel")).toBeVisible();
    await page.getByTestId("inspector-tab-files").click();
    await page.getByTestId("composer-input").fill("keep turn running");
    await page.getByTestId("composer-send-btn").click();
    await expect(page.getByTestId("inspector-code-review-btn")).toBeVisible();
    await expect(page.getByTestId("inspector-code-review-btn")).toBeDisabled();
    await expect(page.getByTestId("inspector-code-review-reason")).toContainText("回合运行中");

    await assertBoundsAndStyleInvariants(page);
    guards.assertZeroErrors();
  });

  test("能力门控严格隐藏：supportsReview=false、外部预览、已归档、离线节点与 remote_notifier 只读", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    await ensureRightPanelOpen(page);

    // 1. supportsReview=false（pi 会话 sess-beta）：右栏入口与 ⌘K 条目均严格隐藏
    await page.getByTestId("sidebar-session-select-sess-beta").click();
    await expect(page.getByTestId("conv-session-title")).toContainText("Beta");
    await expect(page.getByTestId("inspector-code-review-btn")).toHaveCount(0);
    await page.getByTestId("aw-open-cmd-btn").click();
    await page.getByTestId("command-center-input").fill("Code Review");
    await expect(page.getByTestId("cmd-item-act:review")).toHaveCount(0);
    await page.keyboard.press("Escape");

    // 2. 切回 sess-alpha 进入外部只读预览 -> 入口严格隐藏
    await page.getByTestId("sidebar-session-select-sess-alpha").click();
    await expect(page.getByTestId("inspector-code-review-btn")).toBeVisible();
    const firstDirMenuBtn = page.locator('[data-testid^="sidebar-dir-menu-"]').first();
    await firstDirMenuBtn.click();
    await page.getByTestId("dir-context-menu-browse-external").click();
    await expect(page.getByTestId("modal-external-sessions")).toBeVisible();
    const firstExtItem = page.locator('[data-testid^="dir-external-item-"]').first();
    await expect(firstExtItem).toBeVisible();
    await firstExtItem.click();
    await expect(page.getByTestId("external-preview-canvas")).toBeVisible();
    await expect(page.getByTestId("inspector-code-review-btn")).toHaveCount(0);
    await page.getByTestId("leave-external-preview-btn").click();
    await expect(page.getByTestId("external-preview-canvas")).toHaveCount(0);

    // 3. 已归档会话（sess-archived）：入口严格隐藏
    await page.getByTestId("activity-bar-mode-archived").click();
    await page.getByTestId("sidebar-session-select-sess-archived").click();
    await expect(page.getByTestId("conv-archived-banner")).toBeVisible();
    await expect(page.getByTestId("inspector-code-review-btn")).toHaveCount(0);

    // 切回全部分组并选中 sess-alpha，触发节点断连（离线节点）：入口严格隐藏
    await page.getByTestId("activity-bar-mode-hierarchy").click();
    await page.getByTestId("sidebar-filter-all").click();
    await page.getByTestId("sidebar-session-select-sess-alpha").click();
    await expect(page.getByTestId("inspector-code-review-btn")).toBeVisible();
    await page.evaluate(() => {
      window.__aurigaMockHost?.triggerHostDisconnect("local_pipe_broken");
    });
    await expect(page.getByTestId("inspector-code-review-btn")).toHaveCount(0);

    await assertBoundsAndStyleInvariants(page);

    // 4. remote_notifier 只读作用域：受限视图下无代码审查入口与命令条目
    await page.goto("/?scope=remote_notifier");
    await expect(page.getByTestId("restricted-notifier-view")).toBeVisible();
    await expect(page.getByTestId("inspector-code-review-btn")).toHaveCount(0);
    await expect(page.getByTestId("modal-session-review")).toHaveCount(0);

    await assertBoundsAndStyleInvariants(page);
    guards.assertZeroErrors();
  });
});
