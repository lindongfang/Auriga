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

test.describe("Issue #360: 零 innerHTML 的 GFM Markdown 表格解析与双内核防溢出", () => {
  test("标准列对齐、转义竖线、行内安全格式、流式未闭合回退及 390x600 窄视口防溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/");

    await expect(page.getByTestId("workbench-shell")).toBeVisible();
    await page.getByTestId("sidebar-session-select-sess-beta").click();
    await expect(page.getByTestId("composer-input")).toBeVisible();

    const markdownPayload = [
      "表格渲染验证开始：",
      "| 模块 | 状态 | 耗时 | 详情 |",
      "| :--- | :---: | ---: | --- |",
      String.raw`| ` + "`parser.ts`" + String.raw` | **通过** | 12ms | 表达式 ` + "a \\| b" + String.raw` 与 *斜体* [安全链接](https://example.com/gfm-table) |`,
      "| 安全降级 | 拦截 | 0ms | [恶意](javascript:window.__aurigaTableXss=1) data:text/html,<script>window.__aurigaTableXss=2</script> |",
      "",
      "| 节点ID | 仓库相对路径与超长诊断标识 | 协议版本 | 吞吐率 | 状态标签 | 备注摘要 |",
      "| --- | --- | --- | --- | --- | --- |",
      "| node-alpha-01 | clients/apps/desktop/src/components/markdown/MarkdownContent.tsx | v2026.12 | 4820 msg/s | healthy | 超宽表格在窄视口应仅触发容器内部横向滚动而不撑破外层卡片 |",
      "",
      "| 待闭合列1 | 待闭合列2 |",
      "| --- | -",
    ].join("\n");

    await page.getByTestId("composer-input").fill(markdownPayload);
    await page.getByTestId("composer-send-btn").click();

    const tableWraps = page.getByTestId("md-table-scroll");
    await expect(tableWraps).toHaveCount(2);

    const card = page.locator(".tl-card, .tl-user-bubble, .tl-msg-assistant, .tl-card-assistant", {
      has: tableWraps.first(),
    });
    await expect(card).toBeVisible();

    // 1. 验证第一张表的结构、列对齐与单元格内安全格式
    const firstTable = tableWraps.nth(0).locator("table.md-table");
    await expect(firstTable.locator("thead th")).toHaveCount(4);
    await expect(firstTable.locator("tbody tr")).toHaveCount(2);

    const alignments = await firstTable.evaluate((tbl) => {
      const ths = Array.from(tbl.querySelectorAll("thead th"));
      const tds = Array.from(tbl.querySelectorAll("tbody tr:first-child td"));
      return {
        thAttrs: ths.map((el) => el.getAttribute("data-align")),
        thComputed: ths.map((el) => getComputedStyle(el).textAlign),
        tdComputed: tds.map((el) => getComputedStyle(el).textAlign),
      };
    });
    expect(alignments.thAttrs).toEqual(["left", "center", "right", null]);
    expect(alignments.thComputed).toEqual(["left", "center", "right", "left"]);
    expect(alignments.tdComputed).toEqual(["left", "center", "right", "left"]);

    // 验证行内元素、转义竖线与安全外链降级
    await expect(firstTable.locator("code.tl-inline-code")).toHaveText("parser.ts");
    await expect(firstTable.locator("strong")).toHaveText("通过");
    await expect(firstTable.locator("em")).toHaveText("斜体");
    await expect(
      firstTable.locator("tbody tr").first().locator("td").nth(3),
    ).toContainText("a | b");
    await expect(
      firstTable.locator('a[href="https://example.com/gfm-table"]'),
    ).toHaveCount(1);
    await expect(firstTable.locator('a[href^="javascript:"]')).toHaveCount(0);
    await expect(firstTable.locator('a[href^="data:"]')).toHaveCount(0);
    await expect(firstTable.locator("tbody tr").nth(1).locator("td").nth(3)).toContainText(
      "恶意 (javascript:window.__aurigaTableXss=1)",
    );

    const xssGlobal = await page.evaluate(
      () => (window as unknown as { __aurigaTableXss?: number }).__aurigaTableXss,
    );
    expect(xssGlobal).toBeUndefined();

    // 2. 文末流式未闭合分隔行安全回退为段落，未生成第三张表
    await expect(card.locator("p.tl-paragraph", { hasText: "待闭合列1" })).toBeVisible();

    // 3. 标准视口与 390x600 窄视口双内核零溢出验证
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("workbench-shell")).toHaveAttribute(
      "data-viewport-mode",
      "narrow",
    );

    const overflowMetrics = await page.evaluate(() => {
      const doc = document.documentElement;
      const shell = document.querySelector('[data-testid="workbench-shell"]');
      const canvas = document.querySelector('[data-testid="conversation-canvas"]');
      const scrollContainers = Array.from(
        document.querySelectorAll('[data-testid="md-table-scroll"]'),
      );
      const wideScroll = scrollContainers[1];
      const cardEl = wideScroll?.closest(".tl-card, .tl-user-bubble, .tl-msg-assistant, .tl-card-assistant");
      if (!shell || !canvas || !wideScroll || !cardEl) {
        throw new Error("missing required containers for overflow assertion");
      }
      return {
        selectCount: document.querySelectorAll("select").length,
        docScrollW: doc.scrollWidth,
        docClientW: doc.clientWidth,
        docScrollH: doc.scrollHeight,
        docClientH: doc.clientHeight,
        shellScrollW: shell.scrollWidth,
        shellClientW: shell.clientWidth,
        shellScrollH: shell.scrollHeight,
        shellClientH: shell.clientHeight,
        canvasScrollW: canvas.scrollWidth,
        canvasClientW: canvas.clientWidth,
        cardScrollW: cardEl.scrollWidth,
        cardClientW: cardEl.clientWidth,
        wideTableScrollW: wideScroll.scrollWidth,
        wideTableClientW: wideScroll.clientWidth,
      };
    });

    expect(overflowMetrics.selectCount).toBe(0);
    expect(overflowMetrics.wideTableScrollW).toBeGreaterThan(
      overflowMetrics.wideTableClientW,
    );
    expect(overflowMetrics.cardScrollW).toBeLessThanOrEqual(
      overflowMetrics.cardClientW,
    );
    expect(overflowMetrics.canvasScrollW).toBeLessThanOrEqual(
      overflowMetrics.canvasClientW,
    );
    expect(overflowMetrics.shellScrollW).toBeLessThanOrEqual(
      overflowMetrics.shellClientW,
    );
    expect(overflowMetrics.shellScrollH).toBeLessThanOrEqual(
      overflowMetrics.shellClientH,
    );
    expect(overflowMetrics.docScrollW).toBeLessThanOrEqual(overflowMetrics.docClientW);
    expect(overflowMetrics.docScrollH).toBeLessThanOrEqual(overflowMetrics.docClientH);

    guards.assertZeroErrors();
  });
});
