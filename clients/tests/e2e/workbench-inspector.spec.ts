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

async function assertViewportZeroOverflow(page: Page) {
  const metrics = await page.evaluate(() => {
    const doc = document.documentElement;
    const shell = document.querySelector('[data-testid="inspector-preview-shell"]');
    if (!shell) {
      throw new Error("missing inspector-preview-shell");
    }
    const codeModal = document.querySelector('[data-testid="code-review-modal"]');
    const saModal = document.querySelector('[data-testid="subagent-workbench-modal"]');
    return {
      docScrollW: doc.scrollWidth,
      docClientW: doc.clientWidth,
      docScrollH: doc.scrollHeight,
      docClientH: doc.clientHeight,
      shellScrollW: shell.scrollWidth,
      shellClientW: shell.clientWidth,
      shellScrollH: shell.scrollHeight,
      shellClientH: shell.clientHeight,
      codeModalOverflow: codeModal
        ? codeModal.scrollWidth > codeModal.clientWidth
        : false,
      saModalOverflow: saModal
        ? saModal.scrollWidth > saModal.clientWidth
        : false,
    };
  });
  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.shellScrollW).toBeLessThanOrEqual(metrics.shellClientW);
  expect(metrics.shellScrollH).toBeLessThanOrEqual(metrics.shellClientH);
  expect(metrics.codeModalOverflow).toBe(false);
  expect(metrics.saModalOverflow).toBe(false);
}

test.describe("F-06: 右侧检视面板、双栏代码审阅工作台与子 Agent 协同弹窗双内核验证", () => {
  test("WKBN-026: 右侧文件/子 Agent 面板、双源加载、防竞态、安全拦截、已删切 Split 与新版行号区间连选", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?inspector-preview=1");

    await expect(page.getByTestId("inspector-panel")).toBeVisible();
    await expect(page.locator("select")).toHaveCount(0);

    // 1. 默认聚焦「会话变更」，未包含未变更文件 README.md；折叠 src 目录验证三色点聚合。
    await expect(page.getByTestId("inspector-filter-changed")).toHaveClass(/is-active/);
    await expect(page.getByTestId("inspector-file-row-src/app.ts")).toBeVisible();
    await expect(page.getByTestId("inspector-file-row-README.md")).toHaveCount(0);

    // 切换至「工作区文件」查看全部文件并折叠 src 目录核对聚合变更色点。
    await page.getByTestId("inspector-filter-all").click();
    await expect(page.getByTestId("inspector-file-row-README.md")).toBeVisible();
    await page.getByTestId("inspector-dir-toggle-src").click();
    await expect(page.getByTestId("inspector-dir-dots-src")).toBeVisible();
    await expect(page.getByTestId("inspector-dir-dot-mod-src")).toBeVisible();
    await expect(page.getByTestId("inspector-dir-dot-add-src")).toBeVisible();
    await expect(page.getByTestId("inspector-dir-dot-del-src")).toBeVisible();

    // 开启 truncated == true 模拟并点击刷新验证友好截断提示与刷新计数。
    await page.getByTestId("insp-preview-toggle-truncated").click();
    await expect(page.getByTestId("inspector-files-truncated-notice")).toBeVisible();
    await expect(page.getByTestId("inspector-files-truncated-notice")).toContainText("共 42 项");
    await page.getByTestId("inspector-refresh-files-btn").click();
    await expect(page.getByTestId("insp-preview-refresh-count")).toContainText("刷新次数:1");

    // 关键字过滤自动展开匹配子树、隐藏不匹配目录。
    await page.getByTestId("inspector-file-search-input").fill("app.ts");
    await expect(page.getByTestId("inspector-file-row-src/app.ts")).toBeVisible();
    await expect(page.getByTestId("inspector-file-row-README.md")).toHaveCount(0);

    // 点击行尾 @ 按钮：注入输入框芯片且不打开代码审阅窗。
    await page.getByTestId("inspector-file-at-src/app.ts").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(page.getByTestId("insp-preview-chip-src/app.ts")).toBeVisible();

    // 2. 清空搜索后查看「子 Agent」标签页状态圆点、驱动徽章与最近摘要。
    await page.getByTestId("inspector-file-search-input").fill("");
    await page.getByTestId("inspector-tab-subagents").click();
    await expect(page.getByTestId("inspector-subagent-card-sub-sec-1")).toBeVisible();
    await expect(page.getByTestId("inspector-subagent-card-sub-run-2")).toBeVisible();
    await expect(page.getByTestId("inspector-subagent-driver-sub-run-2")).toContainText("Codex");

    // 切换回文件标签页并切回「会话变更」（或展开 src 目录），单击文件行直接打开双栏代码审阅窗。
    await page.getByTestId("inspector-tab-files").click();
    await page.getByTestId("inspector-filter-changed").click();
    await page.getByTestId("inspector-file-open-src/app.ts").click();
    const modal = page.getByTestId("code-review-modal");
    await expect(modal).toBeVisible();
    await expect(page.getByTestId("code-modal-view-source")).toHaveClass(/is-active/);
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("内联直返");

    // 严禁存在单栏 Unified 按钮及工作区还原/保存写入按钮。
    await expect(modal.getByRole("button", { name: /Unified|还原|回滚|保存/i })).toHaveCount(0);

    // 3. 验证 Blob 旁路大文件加载、>5 行上下文折叠、变更块导航、换行与页内搜索/Esc 分级剥离。
    await page.getByTestId("code-modal-tree-file-fixtures/large-inline-with-base.ts").click();
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("auriga-blob 旁路全文");
    await expect(page.getByTestId("code-modal-view-split")).toBeVisible();

    await page.getByTestId("code-modal-view-split").click();
    await expect(page.getByTestId("split-diff-table")).toBeVisible();
    const foldBar = page.locator('[data-testid^="split-hunk-fold-"]').first();
    await expect(foldBar).toBeVisible();
    await expect(foldBar).toHaveAttribute("data-hunk-expanded", "false");
    await foldBar.click();
    await expect(foldBar).toHaveAttribute("data-hunk-expanded", "true");
    await page.getByTestId("code-modal-toggle-context").click();
    await page.getByTestId("code-modal-next-block").click();
    await page.getByTestId("code-modal-toggle-wrap").click();

    // 验证页内搜索（⌘F/Ctrl+F 快捷键 + Enter 跳转）与首按 Esc 优先关闭搜索框。
    await page.getByTestId("code-modal-tree-file-fixtures/medium-blob.ts").click();
    await page.getByTestId("code-modal-view-source").click();
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("auriga-blob 旁路全文");
    const modKey = process.platform === "darwin" ? "Meta+f" : "Control+f";
    await page.keyboard.press(modKey);
    await expect(page.getByTestId("code-modal-search-bar")).toBeVisible();
    await page.getByTestId("code-modal-search-input").fill("aurigaBlobTarget");
    await expect(page.getByTestId("code-modal-search-counter")).toContainText("1/2");
    await page.getByTestId("code-modal-search-input").press("Enter");
    await expect(page.getByTestId("code-modal-search-counter")).toContainText("2/2");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-modal-search-bar")).toHaveCount(0);
    await expect(modal).toBeVisible();

    // 4. 新版行号单击与 Shift+单击区间连选（含逆序）回填 @relative/path:Lstart-Lend + 复制 + 追问；旧版左栏不可选。
    await page.getByTestId("source-line-btn-3").click();
    await page.getByTestId("source-line-btn-1").click({ modifiers: ["Shift"] });
    await expect(page.getByTestId("code-selection-ref")).toHaveText(
      "@fixtures/medium-blob.ts:L1-L3",
    );
    await page.getByTestId("code-selection-copy-btn").click();
    await expect(page.getByTestId("insp-preview-copied-payload")).toContainText(
      "medium blob payload",
    );
    await page.getByTestId("code-selection-attach-btn").click();
    await expect(
      page.getByTestId("insp-preview-chip-fixtures/medium-blob.ts:L1-L3"),
    ).toBeVisible();

    // 切换至 Split 验证右栏新版连选与左栏旧版行号不可点击作为引用坐标。
    await page.getByTestId("code-modal-tree-file-src/app.ts").click();
    await page.getByTestId("code-modal-view-split").click();
    await page.getByTestId("split-old-line-1").click({ force: true });
    await expect(page.getByTestId("code-selection-capsule")).toHaveCount(0);
    await page.getByTestId("split-new-line-btn-1").click();
    await expect(page.getByTestId("code-selection-ref")).toHaveText("@src/app.ts:L1");

    // 5. 二进制文件与超限文件拦截；已删文件引导一键切 Split 查看旧版基线。
    await page.getByTestId("code-modal-view-source").click();
    await page.getByTestId("code-modal-filter-all").click();
    await page.getByTestId("code-modal-tree-file-assets/logo.png").click();
    await expect(page.getByTestId("code-view-security-guard")).toBeVisible();
    await page.getByTestId("code-modal-tree-file-fixtures/oversize-file.log").click();
    await expect(page.getByTestId("code-view-security-guard")).toContainText("512 KiB");

    await page.getByTestId("code-modal-tree-file-src/legacy.ts").click();
    await expect(page.getByTestId("code-view-deleted-guide")).toBeVisible();
    await page.getByTestId("code-view-switch-split-btn").click();
    await expect(page.getByTestId("split-diff-table")).toBeVisible();
    await expect(page.getByTestId("split-old-line-1")).toBeVisible();

    // 验证 [ / ] 切换文件及关闭弹窗后检查慢速竞态防护与追问提交。
    await page.keyboard.press("]");
    await expect(page.getByTestId("code-modal-active-filename")).not.toHaveText("legacy.ts");

    // 慢速读取竞态防护：点击慢文件 README.md 后立即切到 src/app.ts，等待超过 300ms 仍保持 src/app.ts。
    await page.getByTestId("code-modal-close-btn").click();
    await page.getByTestId("inspector-filter-all").click();
    await page.getByTestId("insp-preview-toggle-slow-read").click();
    await page.getByTestId("inspector-file-open-README.md").click();
    await page.getByTestId("code-modal-tree-file-src/app.ts").click();
    await page.waitForTimeout(420);
    await expect(page.getByTestId("code-modal-active-filename")).toHaveText("app.ts");
    await expect(page.getByTestId("source-code-table")).toContainText("appVersion = 2");

    // 提交选区追问。
    await page.getByTestId("source-line-btn-1").click();
    await page.getByTestId("code-selection-ask-toggle-btn").click();
    await page.getByTestId("code-selection-ask-input").fill("请核查版本号导出是否安全");
    await page.getByTestId("code-selection-ask-submit-btn").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(page.getByTestId("insp-preview-draft-input")).toHaveValue(
      /@src\/app\.ts:L1 请核查版本号导出是否安全/,
    );

    const xssEval = await page.evaluate(
      () => (window as unknown as { __aurigaXss?: number }).__aurigaXss,
    );
    expect(xssEval).toBeUndefined();
    guards.assertZeroErrors();
  });

  test("WKBN-027: 不可变历史快照隔离、双栏子 Agent 弹窗与 Esc 往返栈及三主题 390x600 零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?inspector-preview=1");
    await expect(page.getByTestId("inspector-panel")).toBeVisible();

    // 1. 不可变历史轮次快照模式：内联预览与 diffBlobId 旁路加载，与实时工作区完全隔离。
    await page.getByTestId("insp-preview-open-snapshot-btn").click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("code-modal-snapshot-badge")).toContainText("历史轮次快照 · 只读");
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("内联快照预览");
    // 左侧列表严格限定于快照文件（不含实时工作区 README.md）。
    await expect(page.getByTestId("code-modal-tree-file-src/snapshot-only.ts")).toBeVisible();
    await expect(page.getByTestId("code-modal-tree-file-README.md")).toHaveCount(0);

    // 切换至走 diffBlobId 旁路的快照文件并核对非 L1 真实行号 L120..L123。
    await page.getByTestId("code-modal-tree-file-src/snapshot-only.ts").click();
    await expect(page.getByTestId("code-modal-source-kind")).toContainText("diffBlobId 旁路快照");
    await page.getByTestId("code-modal-view-source").click();
    await expect(page.getByTestId("source-line-btn-120")).toBeVisible();
    await expect(page.getByTestId("source-line-btn-122")).toBeVisible();

    // 触发「覆写实时工作区」后验证历史快照仍保持原版本（不被篡改）。
    await page.getByTestId("code-modal-close-btn").click();
    await page.getByTestId("insp-preview-mutate-live").click();
    await page.getByTestId("insp-preview-open-snapshot-btn").click();
    await expect(page.getByTestId("split-diff-table")).toContainText("appVersion = 1");
    await expect(page.getByTestId("split-diff-table")).not.toContainText("appVersion = 999");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);

    // 2. 双栏子 Agent 协同弹窗：1:1 外壳、复用 TimelineView、4 档密度、[ / ] 切换、无独立停止按钮。
    await page.getByTestId("inspector-tab-subagents").click();
    await page.getByTestId("inspector-subagent-card-sub-run-2").click();
    const saModal = page.getByTestId("subagent-workbench-modal");
    await expect(saModal).toBeVisible();
    await expect(page.getByTestId("subagent-modal-cancel-scope-hint")).toContainText(
      "随主回合统一取消",
    );
    await expect(
      saModal.getByRole("button", { name: /停止|取消本轮|终止/ }),
    ).toHaveCount(0);
    await expect(page.getByTestId("subagent-modal-timeline-sub-run-2")).toBeVisible();

    // 切换 4 档密度与 [ / ] 切至另一子代理并切回。
    await page.getByTestId("subagent-modal-density-zen").click();
    await expect(page.getByTestId("subagent-modal-density-zen")).toHaveClass(/is-active/);
    await page.keyboard.press("[");
    await expect(page.getByTestId("subagent-modal-title")).toContainText("安全与协议巡检");
    await page.keyboard.press("]");
    await expect(page.getByTestId("subagent-modal-title")).toContainText("流式代码与 Diff 核验");

    // 复制对话与查看底部 +N 更多关联文件弹出层。
    await page.getByTestId("subagent-modal-copy-transcript").click();
    await expect(page.getByTestId("insp-preview-copied-payload")).toContainText("流式代码");
    await page.getByTestId("subagent-modal-more-files-btn").click();
    await expect(page.getByTestId("subagent-modal-more-files-popover")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("subagent-modal-more-files-popover")).toHaveCount(0);
    await expect(saModal).toBeVisible();

    // 3. 点击关联文件跳转代码审阅窗，验证「返回子 Agent」及两次 Esc 往返栈。
    await page.getByTestId("subagent-modal-linked-file-src/app.ts").click();
    await expect(saModal).toHaveCount(0);
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("code-modal-back-to-subagent")).toBeVisible();

    await page.getByTestId("code-modal-back-to-subagent").click();
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(saModal).toBeVisible();

    // 再次点击关联文件，按两次 Esc：首按退回子 Agent 弹窗，次按关闭子 Agent 弹窗。
    await page.getByTestId("subagent-modal-linked-file-src/app.ts").click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("code-review-modal")).toHaveCount(0);
    await expect(saModal).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(saModal).toHaveCount(0);

    // 切主会话防串台（模拟外部切走会话时自动清理已打开弹窗与返回栈）并验证无子代理空态。
    await page.getByTestId("inspector-subagent-card-sub-sec-1").click();
    await expect(saModal).toBeVisible();
    await page.evaluate(() => {
      const btn = document.querySelector(
        '[data-testid="insp-preview-switch-session"]',
      ) as HTMLButtonElement | null;
      btn?.click();
    });
    await expect(saModal).toHaveCount(0);
    await expect(page.getByTestId("inspector-subagents-empty")).toBeVisible();
    await page.getByTestId("insp-preview-switch-session").click();
    await expect(page.getByTestId("inspector-subagent-card-sub-sec-1")).toBeVisible();

    // 4. 三主题与 390x600 窄视口双内核零水平溢出、零 XSS。
    for (const themeId of ["obsidian", "slate", "daylight"] as const) {
      await page.getByTestId(`insp-preview-theme-${themeId}`).click();
      await expect(page.locator("html")).toHaveAttribute("data-theme", themeId);
    }

    // 先在窄视口下验证主工作台与 CodeReviewModal 零溢出。
    await page.setViewportSize({ width: 390, height: 600 });
    await assertViewportZeroOverflow(page);

    await page.getByTestId("insp-preview-open-snapshot-btn").click();
    await expect(page.getByTestId("code-review-modal")).toBeVisible();
    await expect(page.getByTestId("split-diff-table")).toBeVisible();
    await assertViewportZeroOverflow(page);
    await page.getByTestId("code-modal-view-source").click();
    await assertViewportZeroOverflow(page);
    await page.keyboard.press("Escape");

    // 切回宽屏点开子 Agent 弹窗后再缩至 390x600，验证 SubagentWorkbenchModal 窄视口零溢出。
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.getByTestId("inspector-tab-subagents").click();
    await page.getByTestId("inspector-subagent-card-sub-run-2").click();
    await expect(saModal).toBeVisible();
    await page.setViewportSize({ width: 390, height: 600 });
    await assertViewportZeroOverflow(page);
    await page.keyboard.press("Escape");
    await expect(saModal).toHaveCount(0);

    const xssEval = await page.evaluate(
      () => (window as unknown as { __aurigaXss?: number }).__aurigaXss,
    );
    expect(xssEval).toBeUndefined();
    guards.assertZeroErrors();
  });
});
