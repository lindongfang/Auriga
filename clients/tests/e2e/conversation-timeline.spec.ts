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

async function assertZeroOverflow(page: Page) {
  const metrics = await page.evaluate(() => {
    const doc = document.documentElement;
    const shell = document.querySelector('[data-testid="conversation-preview-shell"]');
    const canvas = document.querySelector('[data-testid="conversation-canvas"]');
    if (!shell || !canvas) {
      throw new Error("missing conversation shell or canvas");
    }
    return {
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
    };
  });
  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.shellScrollW).toBeLessThanOrEqual(metrics.shellClientW);
  expect(metrics.shellScrollH).toBeLessThanOrEqual(metrics.shellClientH);
  expect(metrics.canvasScrollW).toBeLessThanOrEqual(metrics.canvasClientW);
}

test.describe("F-04: 主/子共用对话时间线、4 档过程展示密度与提问/审批/变更卡片套件双内核验证", () => {
  test("WKBN-024: 顶栏工作区拓扑、4 档密度、唯一待介入提醒条定位、多题提交回显、子代理冒泡审批与 390x600 零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?conversation-preview=1");

    await expect(page.getByTestId("conversation-canvas")).toBeVisible();
    await expect(page.getByTestId("timeline-view")).toBeVisible();
    await expect(page.locator("select")).toHaveCount(0);

    // 0. 顶栏状态圆点、去重节点胶囊、带竖线分支胶囊（无下拉箭头）与宽屏居中阅读列宽
    const nodePill = page.getByTestId("conv-node-pill");
    await expect(nodePill).toBeVisible();
    await expect(nodePill.locator(".conv-node-dot")).toHaveCount(0);

    const statusDot = page.getByTestId("conv-session-status-dot");
    await expect(statusDot).toBeVisible();
    await expect(statusDot).toHaveAttribute("data-status", /^(approval|question|running|done|idle)$/);

    const topologyTrigger = page.getByTestId("conv-topology-trigger");
    await expect(topologyTrigger).toBeVisible();
    await expect(topologyTrigger.locator("svg")).toHaveCount(1);
    const diffDivider = await topologyTrigger.evaluate((btn) => {
      const pills = btn.querySelector(".conv-diff-pills");
      if (!pills) return null;
      return getComputedStyle(pills).borderLeftWidth;
    });
    expect(diffDivider).toBe("1px");

    const tlMetrics = await page.getByTestId("timeline-view").evaluate((el) => {
      const rect = el.getBoundingClientRect();
      return { width: rect.width };
    });
    expect(tlMetrics.width).toBeLessThanOrEqual(781);

    const userRefChip = page.getByTestId("user-ref-chip-preview-user-turn2-0");
    await expect(userRefChip).toBeVisible();
    await expect(userRefChip).toContainText("@src/app.ts:L12-L21");
    await userRefChip.click();
    await expect(page.getByTestId("conv-preview-action-note")).toContainText(
      "已点击文件引用芯片：src/app.ts:L12-L21",
    );
    await expect(
      page.getByTestId("message-driver-preview-asst-streaming-code"),
    ).toHaveText("Codex");

    // 1. 零 innerHTML Markdown 词法着色、代码块不强行折行、危险链接降级与流式未闭合代码块一键复制
    const xssEval = await page.evaluate(() => (window as unknown as { __aurigaXss?: number }).__aurigaXss);
    expect(xssEval).toBeUndefined();

    const richCard = page.getByTestId("timeline-item-preview-asst-streaming-code");
    await expect(richCard).toBeVisible();
    const codeBlockMetrics = await richCard
      .locator(".tl-code-block")
      .first()
      .evaluate((el) => ({
        whiteSpace: getComputedStyle(el).whiteSpace,
        scrollW: el.scrollWidth,
        clientW: el.clientWidth,
      }));
    expect(codeBlockMetrics.whiteSpace).toBe("pre-wrap");
    expect(codeBlockMetrics.scrollW).toBeLessThanOrEqual(codeBlockMetrics.clientW);
    await expect(richCard.locator('a[href^="javascript:"]')).toHaveCount(0);
    await expect(richCard.locator('a[href^="data:"]')).toHaveCount(0);
    await expect(richCard.locator('a[href="https://example.com/docs#anchor"]')).toHaveCount(1);
    await expect(richCard.locator('[data-unclosed="true"][data-language="rust"]')).toHaveCount(1);

    // 验证 Shell URL #fragment 未被染作注释，而独立 # 注释为 .tok-cmt
    const shellCheck = await richCard.evaluate((el) => {
      const bashCode = el.querySelector('[data-language="bash"] code');
      if (!bashCode) return null;
      const cmts = [...bashCode.querySelectorAll(".tok-cmt")].map((n) => n.textContent ?? "");
      return { cmts };
    });
    expect(shellCheck).not.toBeNull();
    expect(shellCheck?.cmts.some((t) => t.includes("#frag"))).toBe(false);
    expect(shellCheck?.cmts.some((t) => t.includes("Shell 注释仅在空白后生效"))).toBe(true);

    // 验证 CSS #hex 色值着为 .tok-num 而非注释
    const cssCheck = await richCard.evaluate((el) => {
      const cssCode = el.querySelector('[data-language="css"] code');
      if (!cssCode) return null;
      const nums = [...cssCode.querySelectorAll(".tok-num")].map((n) => n.textContent ?? "");
      return { nums };
    });
    expect(cssCheck?.nums).toContain("#151519");
    expect(cssCheck?.nums).toContain("#38bdf8cc");

    await richCard.getByTestId("md-copy-code-btn").first().click();
    await expect(page.getByTestId("conv-preview-action-note")).toContainText("已复制代码块");

    // 2. 顶栏工作区拓扑 Popover（含复制路径）、4 档密度高亮与 LIFO Escape 焦点栈
    await page.getByTestId("conv-topology-trigger").click();
    await expect(page.getByTestId("conv-topology-popover")).toBeVisible();
    await page.getByTestId("conv-topology-copy-path-btn").click();
    await expect(page.getByTestId("conv-topology-copy-path-btn")).toContainText("已复制路径");
    await expect(page.getByTestId("conv-preview-action-note")).toContainText("已复制路径");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("conv-topology-popover")).toHaveCount(0);

    // 切换 4 档密度：all -> compact (高亮) -> zen -> expanded -> all (取消高亮)
    await expect(page.getByTestId("conv-display-mode-trigger")).toHaveAttribute("data-active", "false");
    await page.getByTestId("conv-display-mode-trigger").click();
    await expect(page.getByTestId("conv-display-mode-popover")).toBeVisible();
    await page.getByTestId("conv-mode-option-compact").click();
    await expect(page.getByTestId("conversation-canvas")).toHaveAttribute("data-display-mode", "compact");
    await expect(page.getByTestId("conv-display-mode-trigger")).toHaveAttribute("data-active", "true");
    const workFoldToggle = page.locator('[data-testid^="work-fold-toggle-"]').first();
    await expect(workFoldToggle).toBeVisible();
    await workFoldToggle.click();

    await page.getByTestId("conv-display-mode-trigger").click();
    await page.getByTestId("conv-mode-option-zen").click();
    await expect(page.getByTestId("conversation-canvas")).toHaveAttribute("data-display-mode", "zen");
    // Zen 下隐藏中间 Plan/FileDiff，但绝不隐藏待决提问、待决审批、含待决门禁子代理与错误工具
    await expect(page.getByTestId("plan-checklist-card-alpha-plan-1")).toHaveCount(0);
    await expect(page.getByTestId("file-changes-card-alpha-file-diff-1")).toHaveCount(0);
    await expect(page.getByTestId("elicitation-card-elicit-alpha-1")).toBeVisible();
    await expect(page.getByTestId("approval-card-appr-main-4")).toBeVisible();
    await expect(page.getByTestId("approval-card-appr-patch-preview")).toBeVisible();
    await expect(page.getByTestId("subagent-card-sub-sec-1")).toBeVisible();
    await expect(page.getByTestId("tool-card-preview-tool-error")).toBeVisible();

    await page.getByTestId("conv-display-mode-trigger").click();
    await page.getByTestId("conv-mode-option-expanded").click();
    await expect(page.getByTestId("conversation-canvas")).toHaveAttribute("data-display-mode", "expanded");
    await expect(page.getByTestId("subagent-body-sub-sec-1")).toBeVisible();

    await page.getByTestId("conv-display-mode-trigger").click();
    await page.getByTestId("conv-mode-option-all").click();
    await expect(page.getByTestId("conv-display-mode-trigger")).toHaveAttribute("data-active", "false");
    await expect(page.getByTestId("plan-checklist-card-alpha-plan-1")).toBeVisible();

    // 3. 紧凑工具卡头部摘要/耗时、单行收敛、196px 日志封顶与轻量化脚注、auriga-blob 按需拉取
    const singleReadCard = page.getByTestId("tool-card-alpha-ro-single");
    await expect(singleReadCard).toBeVisible();
    await expect(page.getByTestId("tool-command-alpha-ro-single")).toHaveText("single-after-bash.ts");
    await expect(page.getByTestId("tool-output-alpha-ro-single")).toHaveCount(0);
    await expect(page.getByTestId("tool-footer-alpha-ro-single")).toHaveCount(0);
    const singleCardHeight = await singleReadCard.evaluate((el) => el.getBoundingClientRect().height);
    expect(singleCardHeight).toBeLessThanOrEqual(44);

    // 带耗时与超长命令的短输出工具卡片：单行省略不撑破容器，点击头部可收起/展开
    const timedCard = page.getByTestId("tool-card-preview-tool-timed");
    await expect(timedCard).toBeVisible();
    await expect(page.getByTestId("tool-duration-preview-tool-timed")).toHaveText("1.42s");
    await expect(page.getByTestId("tool-command-preview-tool-timed")).toContainText("cargo test --workspace");
    await expect(page.getByTestId("tool-output-preview-tool-timed")).toBeVisible();
    const timedMetrics = await timedCard.evaluate((el) => ({
      scrollW: el.scrollWidth,
      clientW: el.clientWidth,
    }));
    expect(timedMetrics.scrollW).toBeLessThanOrEqual(timedMetrics.clientW);
    await page.getByTestId("tool-toggle-preview-tool-timed").click();
    await expect(page.getByTestId("tool-output-preview-tool-timed")).toHaveCount(0);
    await page.getByTestId("tool-toggle-preview-tool-timed").click();
    await expect(page.getByTestId("tool-output-preview-tool-timed")).toBeVisible();

    // 长输出卡片：头部展示命令摘要、输出 196px 封顶、轻量脚注条支持展开/收起且不暴露 blob- 前缀
    await expect(page.getByTestId("tool-command-alpha-bash-long")).toHaveText(
      "cargo test -p auriga-host",
    );
    const toolOut = page.getByTestId("tool-output-alpha-bash-long");
    const outHeight = await toolOut.evaluate((el) => el.clientHeight);
    expect(outHeight).toBeLessThanOrEqual(200);
    const longFooter = page.getByTestId("tool-footer-alpha-bash-long");
    await expect(longFooter).toContainText("共 35 行工具输出日志");
    const longBlobBtn = page.getByTestId("tool-load-blob-blob-0123456789abcdef");
    await expect(longBlobBtn).toHaveText("加载全文");
    await expect(longBlobBtn).not.toContainText("blob-");
    await page.getByTestId("tool-expand-alpha-bash-long").click();
    await expect(page.getByTestId("tool-expand-alpha-bash-long")).toContainText("收起日志");
    const expandedOutHeight = await toolOut.evaluate((el) => el.clientHeight);
    expect(expandedOutHeight).toBeGreaterThan(220);
    await page.getByTestId("tool-expand-alpha-bash-long").click();
    await expect(page.getByTestId("tool-expand-alpha-bash-long")).toContainText("展开全部日志");

    await page.route("**/__mock_blobs/blob-huge0123456789*", async (route) => {
      await route.fulfill({
        status: 206,
        headers: {
          "Content-Type": "text/plain; charset=utf-8",
          "Content-Range": "bytes 0-32/33",
        },
        body: "BLOB_FIRST_CHUNK_OK_0123456789ABC",
      });
    });
    const hugeBlobBtn = page.getByTestId("tool-load-blob-blob-huge0123456789");
    await expect(hugeBlobBtn).toHaveText("加载全文");
    await hugeBlobBtn.click();
    await expect(page.getByTestId("tool-blob-content-alpha-huge-blob")).toContainText("BLOB_FIRST_CHUNK_OK");

    // PlanChecklistCard 纯单向只读（零 checkbox）
    const planCard = page.getByTestId("plan-checklist-card-alpha-plan-1");
    await expect(planCard.locator('input[type="checkbox"]')).toHaveCount(0);
    await expect(page.getByTestId("plan-checklist-count-alpha-plan-1")).toHaveText("1/3");

    // TurnFileChangesCard 点击触发审阅回调
    await page.getByTestId("file-change-row-alpha-file-diff-1-src/app.ts").click();
    await expect(page.getByTestId("conv-preview-action-note")).toContainText("已触发文件审阅：src/app.ts");

    // cancelled_queued 与 supportsRevert 二次确认
    await expect(page.getByTestId("timeline-prompt-status-preview-user-cancelled")).toHaveText(
      "已取消（未派发）",
    );
    await expect(page.getByTestId("message-revert-preview-user-cancelled")).toHaveCount(0);
    await page.getByTestId("timeline-item-preview-user-turn2").hover();
    await page.getByTestId("message-revert-preview-user-turn2").click();
    await page.getByTestId("message-edit-next-preview-user-turn2").click();
    await expect(page.getByTestId("message-revert-confirm-preview-user-turn2")).toContainText(
      "工作区磁盘文件保持不变",
    );
    await page.getByTestId("message-revert-confirm-btn-preview-user-turn2").click();
    await expect(page.getByTestId("conv-preview-action-note")).toContainText("磁盘不变");

    // TurnUsage + Fork + RawInspector + 非对称气泡与唯一原始载荷守卫
    for (const userItemId of ["timeline-item-preview-user-turn2", "timeline-item-preview-user-cancelled"]) {
      const userStyleCheck = await page.getByTestId(userItemId).evaluate((el) => {
        const outer = getComputedStyle(el);
        const bubble = el.querySelector(".tl-user-bubble");
        const inner = bubble ? getComputedStyle(bubble) : null;
        return {
          outerBg: outer.backgroundColor,
          outerBorderTop: outer.borderTopWidth,
          outerBorderLeft: outer.borderLeftWidth,
          hasBubble: Boolean(bubble),
          innerBg: inner?.backgroundColor ?? "",
          innerBorderTop: inner?.borderTopWidth ?? "",
        };
      });
      expect(userStyleCheck.outerBg).toBe("rgba(0, 0, 0, 0)");
      expect(userStyleCheck.outerBorderTop).toBe("0px");
      expect(userStyleCheck.outerBorderLeft).toBe("0px");
      expect(userStyleCheck.hasBubble).toBe(true);
      expect(userStyleCheck.innerBg).not.toBe("rgba(0, 0, 0, 0)");
      expect(userStyleCheck.innerBorderTop).not.toBe("0px");
    }

    // 对话区不渲染独立 turn_usage 行与 Tokens 遥测文案，仅保留原始载荷可检视
    await expect(page.getByTestId("timeline-item-alpha-turn-usage-1")).toHaveCount(0);
    await expect(page.locator('[data-testid^="message-usage-"]')).toHaveCount(0);
    await expect(page.locator('[data-testid^="turn-usage-summary-"]')).toHaveCount(0);
    await expect(page.getByTestId("timeline-view")).not.toContainText("Tokens ");

    // 对话区不展示轮次序号，也不再常驻 </> 微图标或独立占行按钮，统一收进右键上下文菜单
    await expect(page.locator(".tl-item-inspect-row")).toHaveCount(0);
    await expect(page.locator(".tl-raw-corner-btn")).toHaveCount(0);
    await expect(page.locator('[data-testid^="inspect-raw-"]')).toHaveCount(0);
    await expect(
      page.getByTestId("timeline-item-preview-user-turn2").locator(".tl-user-actions-bar"),
    ).not.toContainText("#");
    await expect(
      page.getByTestId("timeline-item-preview-asst-streaming-code").locator(".tl-assistant-header"),
    ).not.toContainText("#");

    // 持久化消息时间戳（MM-DD HH:mm）展示、旧/未设时间戳消息优雅省略、底栏悬停显隐、正文 14px 与 copy 图标坐标校验
    await expect(page.getByTestId("message-time-preview-user-turn2")).toHaveText(
      /^\d{2}-\d{2} \d{2}:\d{2}$/,
    );
    await expect(page.getByTestId("message-time-preview-asst-streaming-code")).toHaveText(
      /^\d{2}-\d{2} \d{2}:\d{2}$/,
    );
    await expect(page.getByTestId("message-time-preview-user-cancelled")).toHaveCount(0);

    // 清除焦点并将鼠标移至空白处，验证用户与助手底栏默认隐藏、悬停对应消息块才展示
    await page.evaluate(() => {
      if (document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
    });
    await page.mouse.move(1, 1);
    const userCard = page.getByTestId("timeline-item-preview-user-turn2");
    const asstCard = page.getByTestId("timeline-item-preview-asst-streaming-code");
    await expect
      .poll(() =>
        userCard
          .locator(".tl-user-actions-bar")
          .evaluate((el) => getComputedStyle(el).opacity),
      )
      .toBe("0");
    await expect
      .poll(() =>
        asstCard
          .locator(".tl-assistant-footer")
          .evaluate((el) => getComputedStyle(el).opacity),
      )
      .toBe("0");

    await userCard.hover();
    await expect
      .poll(() =>
        userCard
          .locator(".tl-user-actions-bar")
          .evaluate((el) => getComputedStyle(el).opacity),
      )
      .toBe("1");

    await asstCard.hover();
    await expect
      .poll(() =>
        asstCard
          .locator(".tl-assistant-footer")
          .evaluate((el) => getComputedStyle(el).opacity),
      )
      .toBe("1");

    const bodyAndIconCheck = await page
      .getByTestId("timeline-item-preview-asst-streaming-code")
      .evaluate((card) => {
        const body = card.querySelector(".tl-card-body");
        const copyRect = card.querySelector(
          '[data-testid="message-copy-preview-asst-streaming-code"] svg rect',
        );
        return {
          bodyFontSize: body ? getComputedStyle(body).fontSize : "",
          rectX: copyRect?.getAttribute("x") ?? "",
          rectY: copyRect?.getAttribute("y") ?? "",
          rectW: copyRect?.getAttribute("width") ?? "",
          rectH: copyRect?.getAttribute("height") ?? "",
        };
      });
    expect(bodyAndIconCheck.bodyFontSize).toBe("14px");
    expect(bodyAndIconCheck.rectX).toBe("8");
    expect(bodyAndIconCheck.rectY).toBe("8");
    expect(bodyAndIconCheck.rectW).toBe("14");
    expect(bodyAndIconCheck.rectH).toBe("14");

    // 用户与助手底栏镜像排布校验：输入下方时间靠左（操作按钮前），回复下方时间靠右（紧跟操作按钮后）且左对齐紧排
    await userCard.hover();
    const userFooterOrder = await userCard.evaluate((card) => {
      const time = card.querySelector('[data-testid="message-time-preview-user-turn2"]');
      const copy = card.querySelector('[data-testid="message-copy-preview-user-turn2"]');
      if (!time || !copy) return null;
      return {
        timeRight: time.getBoundingClientRect().right,
        copyLeft: copy.getBoundingClientRect().left,
      };
    });
    expect(userFooterOrder).not.toBeNull();
    expect(userFooterOrder!.timeRight).toBeLessThanOrEqual(userFooterOrder!.copyLeft);

    await asstCard.hover();
    const asstFooterAlign = await asstCard
      .locator(".tl-assistant-footer")
      .evaluate((footer) => {
        const actions = footer.querySelector(".tl-message-actions");
        const fork = footer.querySelector(
          '[data-testid="message-fork-preview-asst-streaming-code"]',
        );
        const time = footer.querySelector(
          '[data-testid="message-time-preview-asst-streaming-code"]',
        );
        if (!actions || !fork || !time) return null;
        return {
          justifyContent: getComputedStyle(footer).justifyContent,
          actionsMarginLeft: getComputedStyle(actions).marginLeft,
          footerRight: footer.getBoundingClientRect().right,
          actionsRight: actions.getBoundingClientRect().right,
          forkRight: fork.getBoundingClientRect().right,
          timeLeft: time.getBoundingClientRect().left,
          timeRight: time.getBoundingClientRect().right,
        };
      });
    expect(asstFooterAlign).not.toBeNull();
    expect(["flex-start", "start", "flow-start"]).toContain(asstFooterAlign?.justifyContent);
    expect(asstFooterAlign?.actionsMarginLeft).toBe("0px");
    expect(asstFooterAlign!.timeLeft).toBeGreaterThanOrEqual(asstFooterAlign!.forkRight);
    expect((asstFooterAlign?.footerRight ?? 0) - (asstFooterAlign?.timeRight ?? 0)).toBeGreaterThan(80);

    // 右键任意时间线条目均可弹出受控菜单并打开 RawInspectorDrawer
    await page.getByTestId("tool-card-preview-tool-error").click({ button: "right" });
    await expect(page.getByTestId("timeline-context-menu")).toBeVisible();
    await expect(page.getByTestId("inspect-raw-preview-tool-error")).toHaveCount(1);
    await page.getByTestId("inspect-raw-preview-tool-error").click();
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    await page.getByTestId("timeline-item-preview-asst-streaming-code").hover();
    await page.getByTestId("message-fork-preview-asst-streaming-code").click();
    await expect(page.getByTestId("conv-preview-action-note")).toContainText("Fork");

    await page
      .getByTestId("timeline-item-preview-asst-streaming-code")
      .click({ button: "right" });
    await expect(page.getByTestId("timeline-context-menu")).toBeVisible();
    await page.getByTestId("inspect-raw-preview-asst-streaming-code").click();
    await expect(page.getByTestId("raw-inspector-drawer")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("raw-inspector-drawer")).toHaveCount(0);

    // 4. 多题 ElicitationCard：Q1/Q2 题号徽章、单选圆形 Radio / 多选方形 Checkbox、底部操作流、推荐预选计数与双模式回显
    const alphaElicit = page.getByTestId("elicitation-card-elicit-alpha-1");
    const q1SelectedOpt = alphaElicit.locator(".tl-elicit-option-selected").first();
    await expect(q1SelectedOpt).toBeVisible();
    await q1SelectedOpt.hover();
    const hoveredSelectedOptStyle = await q1SelectedOpt.evaluate((el) => {
      const probe = document.createElement("span");
      probe.style.backgroundColor = "var(--cyan-soft)";
      document.body.append(probe);
      const expectedBg = getComputedStyle(probe).backgroundColor;
      probe.remove();
      return {
        actualBg: getComputedStyle(el).backgroundColor,
        expectedBg,
      };
    });
    expect(hoveredSelectedOptStyle.actualBg).toBe(hoveredSelectedOptStyle.expectedBg);
    await expect(page.getByTestId("elicitation-q-badge-elicit-alpha-1")).toHaveText("Q1");
    await expect(page.getByTestId("elicitation-progress-elicit-alpha-1")).toHaveText(
      "已确认 0/2 · 含推荐预选",
    );
    await expect(page.getByTestId("elicitation-skip-elicit-alpha-1")).toHaveText("跳过提问");
    await expect(page.getByTestId("elicitation-prev-elicit-alpha-1")).toBeDisabled();
    await expect(page.getByTestId("elicitation-next-elicit-alpha-1")).toContainText(
      "确认并下一题 (2/2)",
    );
    await expect(page.getByTestId("elicitation-submit-elicit-alpha-1")).toHaveAttribute(
      "data-submit-variant",
      "preselected",
    );
    await expect(page.getByTestId("elicitation-submit-elicit-alpha-1")).toContainText(
      "采用预选并提交 (已看 0/2)",
    );

    // 验证 Q1 单选题指示器为圆形 Radio
    const q1RadioIndicator = alphaElicit
      .locator('[data-indicator-kind="radio"]')
      .first();
    await expect(q1RadioIndicator).toBeVisible();
    await expect(alphaElicit.locator('[data-indicator-kind="checkbox"]')).toHaveCount(0);
    const q1BorderRadius = await q1RadioIndicator.evaluate((el) =>
      Number.parseFloat(getComputedStyle(el).borderTopLeftRadius),
    );
    expect(q1BorderRadius).toBeGreaterThanOrEqual(8);

    // 单选取消推荐预选项，提交禁用
    await page.getByTestId("elicitation-option-elicit-alpha-1-q-scope-opt-full").click();
    await expect(page.getByTestId("elicitation-submit-elicit-alpha-1")).toBeDisabled();
    // 重新选中并点击「确认并下一题」切换第 2 题
    await page.getByTestId("elicitation-option-elicit-alpha-1-q-scope-opt-fast").click();
    await page.getByTestId("elicitation-next-elicit-alpha-1").click();
    await expect(page.getByTestId("elicitation-q-badge-elicit-alpha-1")).toHaveText("Q2");
    await expect(page.getByTestId("elicitation-progress-elicit-alpha-1")).toContainText("已确认 1/2");

    // 验证 Q2 多选题指示器为方形 Checkbox
    const q2CheckboxIndicator = alphaElicit
      .locator('[data-indicator-kind="checkbox"]')
      .first();
    await expect(q2CheckboxIndicator).toBeVisible();
    await expect(alphaElicit.locator('[data-indicator-kind="radio"]')).toHaveCount(0);
    const q2BorderRadius = await q2CheckboxIndicator.evaluate((el) =>
      Number.parseFloat(getComputedStyle(el).borderTopLeftRadius),
    );
    expect(q2BorderRadius).toBeLessThanOrEqual(6);

    // 点击「确认本题」后全部题已看，主提交按钮切换为 primary 「提交回答 (2/2)」
    await page.getByTestId("elicitation-confirm-current-elicit-alpha-1").click();
    await expect(page.getByTestId("elicitation-progress-elicit-alpha-1")).toHaveText("已确认 2/2");
    await expect(page.getByTestId("elicitation-submit-elicit-alpha-1")).toHaveAttribute(
      "data-submit-variant",
      "primary",
    );
    await expect(page.getByTestId("elicitation-submit-elicit-alpha-1")).toContainText(
      "提交回答 (2/2)",
    );

    await page.getByTestId("elicitation-note-elicit-alpha-1").fill("双内核已核对");
    await page.getByTestId("elicitation-submit-elicit-alpha-1").click();
    await expect(page.getByTestId("elicitation-status-elicit-alpha-1")).toHaveText("已锁定");
    await expect(page.getByTestId("elicitation-echo-list-elicit-alpha-1")).toContainText("仅单元测试");
    await expect(page.getByTestId("elicitation-echo-note-elicit-alpha-1")).toContainText("双内核已核对");
    await page.getByTestId("elicitation-echo-paged-elicit-alpha-1").click();
    await expect(page.getByTestId("elicitation-echo-paged-body-elicit-alpha-1")).toBeVisible();

    // 跳过第二张提问卡验证立即终态锁定
    await page.getByTestId("elicitation-skip-elicit-skip-preview").click();
    await expect(page.getByTestId("elicitation-status-elicit-skip-preview")).toHaveText("已跳过");

    // 5. 唯一顶部提醒条（绝无盲批按钮）、审批按钮隐藏协议枚举且语义色阶分层、定位展开孙代理与双形态审批裁决
    const mainApprovalCard = page.getByTestId("approval-card-appr-main-4");
    await expect(mainApprovalCard.locator(".tl-option-kind")).toHaveCount(0);
    const mainApprovalOptions = mainApprovalCard.getByTestId("approval-options-appr-main-4");
    await expect(mainApprovalOptions.locator("button")).toHaveCount(5);
    for (const [optId, expectedLabel] of [
      ["allow_once", "仅本次允许"],
      ["allow_always", "始终允许"],
      ["reject_once", "本次拒绝"],
      ["reject_always", "永久拒绝"],
    ] as const) {
      const btn = mainApprovalCard.getByTestId(`approval-option-appr-main-4-${optId}`);
      await expect(btn).toHaveText(expectedLabel);
      await expect(btn).toHaveAttribute("data-option-kind", optId);
      await expect(btn).toHaveAttribute("data-approval-tone", optId);
    }
    await expect(
      mainApprovalCard.getByTestId("approval-cancel-appr-main-4"),
    ).toHaveAttribute("data-approval-tone", "cancel");

    const approvalStyles = await mainApprovalOptions.evaluate((container) => {
      const pick = (selector: string) => {
        const el = container.querySelector(selector);
        if (!el) return null;
        const cs = getComputedStyle(el);
        return { bg: cs.backgroundColor, border: cs.borderColor, color: cs.color };
      };
      return {
        allowOnce: pick('[data-approval-tone="allow_once"]'),
        allowAlways: pick('[data-approval-tone="allow_always"]'),
        rejectOnce: pick('[data-approval-tone="reject_once"]'),
        cancel: pick('[data-approval-tone="cancel"]'),
      };
    });
    expect(approvalStyles.allowOnce).not.toEqual(approvalStyles.allowAlways);
    expect(approvalStyles.allowOnce).not.toEqual(approvalStyles.rejectOnce);
    expect(approvalStyles.rejectOnce).not.toEqual(approvalStyles.cancel);
    await expect(page.getByTestId("subagent-card-sub-sec-1")).not.toContainText("状态:");
    await expect(page.getByTestId("subagent-status-pill-sub-sec-1")).toHaveText("待介入");
    await expect(page.getByTestId("subagent-badge-approval-sub-sec-1")).toContainText("2 待审");
    const attentionBar = page.getByTestId("pending-attention-bar");
    await expect(attentionBar).toBeVisible();
    await expect(attentionBar.locator('button:has-text("批准"), button:has-text("全部放行")')).toHaveCount(0);

    // 切换提醒条焦点定位至嵌套孙代理审批 appr-grandchild-1
    let foundGrandchild = false;
    for (let step = 0; step < 6; step += 1) {
      const lbl = await page.getByTestId("pending-attention-label").textContent();
      if (lbl?.includes("git_status")) {
        foundGrandchild = true;
        break;
      }
      await page.getByTestId("pending-attention-next").click();
    }
    expect(foundGrandchild).toBe(true);
    await page.getByTestId("pending-attention-locate").click();

    await expect(page.getByTestId("subagent-body-sub-sec-1")).toBeVisible();
    await expect(page.getByTestId("subagent-body-sub-nested-2")).toBeVisible();
    const grandchildCard = page.getByTestId("approval-card-appr-grandchild-1");
    await expect(grandchildCard).toBeVisible();
    await grandchildCard.getByTestId("approval-option-appr-grandchild-1-approve_read").click();
    await expect(page.getByTestId("approval-status-appr-grandchild-1")).toContainText("已裁决");
    await expect(page.getByTestId("approval-status-appr-grandchild-1")).toContainText("授权读取目录");
    await expect(grandchildCard.getByTestId("approval-options-appr-grandchild-1")).toHaveCount(0);

    // 验证补丁形态审批卡
    const patchApproval = page.getByTestId("approval-card-appr-patch-preview");
    await expect(patchApproval).toHaveAttribute("data-approval-mode", "patch");
    await expect(patchApproval.getByTestId("diff-view")).toBeVisible();

    // 6. 冷历史向上分页滚动锚点不跳动、底部回底胶囊与 390x600 双内核零溢出
    const viewport = page.getByTestId("conv-scroll-viewport");
    const loadOlderBtn = page.getByTestId("conv-load-older-btn");
    await loadOlderBtn.scrollIntoViewIfNeeded();
    const anchorTarget = page.getByTestId("tool-card-alpha-bash-long");
    const anchorBefore = await anchorTarget.evaluate((el) => el.getBoundingClientRect().top);
    await loadOlderBtn.click();
    await expect(page.getByTestId("timeline-item-alpha-u0")).toBeVisible();
    await page.waitForTimeout(80);
    const scrollAfterLoad = await viewport.evaluate((el) => el.scrollTop);
    const anchorAfter = await anchorTarget.evaluate((el) => el.getBoundingClientRect().top);
    expect(scrollAfterLoad).toBeGreaterThan(100);
    expect(Math.abs(anchorAfter - anchorBefore)).toBeLessThanOrEqual(20);

    // 展开只读探索工具组验证紧凑条目渲染与无冗余内边距
    const roGroup = page.locator('[data-testid^="readonly-group-"]').first();
    const readonlyGroupStyles = await roGroup.evaluate((el) => ({
      paddingTop: getComputedStyle(el).paddingTop,
      paddingLeft: getComputedStyle(el).paddingLeft,
    }));
    expect(readonlyGroupStyles.paddingTop).toBe("0px");
    expect(readonlyGroupStyles.paddingLeft).toBe("0px");

    const roGroupToggle = page.locator('[data-testid^="readonly-group-toggle-"]').first();
    await expect(roGroupToggle).toBeVisible();
    await roGroupToggle.click();
    await expect(page.locator('[data-testid^="readonly-group-items-"]').first()).toBeVisible();

    // 滚动回顶部触发「最新输出」胶囊并点击回底
    await viewport.evaluate((el) => {
      el.scrollTop = 0;
      el.dispatchEvent(new Event("scroll"));
    });
    await expect(page.getByTestId("conv-scroll-bottom-pill")).toBeVisible();
    await page.getByTestId("conv-scroll-bottom-pill").click();

    // 切换三套主题确认无报错
    await page.getByTestId("conv-preview-theme-slate").click();
    await page.getByTestId("conv-preview-theme-daylight").click();
    await page.getByTestId("conv-preview-theme-obsidian").click();

    await assertZeroOverflow(page);

    // 窄视口 390x600 零溢出验证
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForTimeout(80);
    await assertZeroOverflow(page);

    guards.assertZeroErrors();
  });

  test("WKBN-024-RO: 只读门禁态禁用提问卡与审批卡操作及 remote_notifier 受限分流", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?conversation-preview=1&readonly=1");

    await expect(page.getByTestId("elicitation-card-elicit-alpha-1")).toBeVisible();
    await expect(
      page.getByTestId("elicitation-option-elicit-alpha-1-q-scope-opt-fast"),
    ).toBeDisabled();
    await expect(page.getByTestId("elicitation-note-elicit-alpha-1")).toBeDisabled();
    await expect(page.getByTestId("elicitation-skip-elicit-alpha-1")).toBeDisabled();
    await expect(page.getByTestId("elicitation-submit-elicit-alpha-1")).toBeDisabled();
    // 只读态仍可翻题浏览但不误标已确认
    await page.getByTestId("elicitation-next-elicit-alpha-1").click();
    await expect(page.getByTestId("elicitation-q-badge-elicit-alpha-1")).toHaveText("Q2");
    await expect(page.getByTestId("elicitation-progress-elicit-alpha-1")).toHaveText(
      "已确认 0/2 · 含推荐预选",
    );

    const approvalCard = page.getByTestId("approval-card-appr-main-4");
    await expect(approvalCard).toBeVisible();
    await expect(page.getByTestId("approval-readonly-appr-main-4")).toBeVisible();
    await expect(page.getByTestId("approval-options-appr-main-4")).toHaveCount(0);

    // remote_notifier 受限只读作用域分流验证
    await page.goto("/?scope=remote_notifier");
    await expect(page.getByTestId("aw-remote-notifier-view")).toBeVisible();
    await expect(page.getByTestId("restricted-notifier-view")).toBeVisible();

    guards.assertZeroErrors();
  });

  test("Issue #427 (D10a): 6+ 项乱序审批卡按 kind 统一排位、默认中文补齐、超长省略与「更多允许」收纳双视口零溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?conversation-preview=1");

    const overflowCard = page.getByTestId("approval-card-appr-overflow-6");
    await expect(overflowCard).toBeVisible();
    await overflowCard.scrollIntoViewIfNeeded();

    const optionsRow = overflowCard.getByTestId("approval-options-appr-overflow-6");
    await expect(optionsRow).toBeVisible();

    // 验证主栏按钮严格排位：allow_once -> 更多允许 (3) ▾ -> 未知 kind -> reject_once -> reject_always -> 取消本轮
    const rowButtons = await optionsRow.locator("button").evaluateAll((els) =>
      els.map((el) => ({
        testId: el.getAttribute("data-testid") ?? "",
        tone: el.getAttribute("data-approval-tone") ?? "",
        text: (el.textContent ?? "").trim(),
        title: el.getAttribute("title") ?? "",
      })),
    );
    expect(rowButtons.map((b) => b.testId)).toEqual([
      "approval-option-appr-overflow-6-allow_single_long",
      "approval-more-allow-appr-overflow-6",
      "approval-option-appr-overflow-6-custom_fallback_opt",
      "approval-option-appr-overflow-6-reject_single",
      "approval-option-appr-overflow-6-reject_forever",
      "approval-cancel-appr-overflow-6",
    ]);
    expect(rowButtons[0]?.tone).toBe("allow_once");
    expect(rowButtons[0]?.title).toContain(
      "仅本次允许执行当前远程推送命令并记录到审计日志中以便后续核对",
    );
    expect(rowButtons[1]?.text).toContain("更多允许 (3)");
    expect(rowButtons[2]?.tone).toBe("neutral");
    expect(rowButtons[2]?.text).toBe("仅查看参数详情");
    // 空 label 按 kind 自动补中文默认文案
    expect(rowButtons[3]?.text).toBe("本次拒绝");
    expect(rowButtons[4]?.text).toBe("永久拒绝");
    expect(rowButtons[5]?.text).toBe("取消本轮");

    // 桌面 1280x800 展开「更多允许 ▾」前与展开后均零溢出，且 3 个 allow_always 变体全部保留不截断
    await assertZeroOverflow(page);
    await page.getByTestId("approval-more-allow-appr-overflow-6").click();
    const moreMenu = overflowCard.getByTestId("approval-more-allow-menu-appr-overflow-6");
    await expect(moreMenu).toBeVisible();
    const menuIds = await moreMenu
      .locator("button")
      .evaluateAll((els) => els.map((el) => el.getAttribute("data-testid") ?? ""));
    expect(menuIds).toEqual([
      "approval-option-appr-overflow-6-always_prefix_git",
      "approval-option-appr-overflow-6-always_exact_push",
      "approval-option-appr-overflow-6-always_session",
    ]);
    await assertZeroOverflow(page);

    // 390x600 窄视口下超长按钮与展开菜单均零水平溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForTimeout(80);
    await assertZeroOverflow(page);

    // 点击收纳菜单内一项完成裁决，确认状态冻结且菜单收起
    await page.getByTestId("approval-option-appr-overflow-6-always_exact_push").click();
    await expect(page.getByTestId("approval-status-appr-overflow-6")).toContainText("已裁决");
    await expect(page.getByTestId("approval-status-appr-overflow-6")).toContainText(
      "始终允许此推送命令",
    );
    await expect(overflowCard.getByTestId("approval-options-appr-overflow-6")).toHaveCount(0);
    await expect(moreMenu).toHaveCount(0);

    await assertZeroOverflow(page);
    guards.assertZeroErrors();
  });

  test("Issue #420 (D10b): 本机 mode=url 授权跳转、远程只读引导隔离与 DiagnosticNoticeCard 防 XSS 渲染", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);

    // 1. 本机桌面所有者视图：验证脱敏主机展示、一键跳转与完成授权，以及只读诊断卡 XSS 转义
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?conversation-preview=1&d10b=1");

    const urlPanel = page.getByTestId("elicitation-url-panel-elicit-url-d10b");
    await expect(urlPanel).toBeVisible();
    await expect(page.getByTestId("elicitation-url-host-elicit-url-d10b")).toContainText(
      "auth.example.com",
    );
    await expect(urlPanel).toContainText("/oauth/authorize");
    await expect(urlPanel).not.toContainText("access_token=");

    await page.getByTestId("elicitation-open-url-elicit-url-d10b").click();
    await expect(page.getByTestId("elicitation-url-opened-elicit-url-d10b")).toBeVisible();

    await page.getByTestId("elicitation-url-complete-elicit-url-d10b").click();
    await expect(page.getByTestId("elicitation-status-elicit-url-d10b")).toContainText(
      "已完成授权",
    );

    const unkNotice = page.getByTestId("diagnostic-notice-diag-d10b-unk");
    const blockedNotice = page.getByTestId("diagnostic-notice-diag-d10b-blocked");
    await expect(unkNotice).toBeVisible();
    await expect(blockedNotice).toBeVisible();
    await expect(page.getByTestId("diagnostic-notice-method-diag-d10b-unk")).toContainText(
      "<img src=x",
    );
    await expect(unkNotice).toContainText("<script>window.__xssDiag=2</script>");
    await expect(blockedNotice).toContainText("<img src=x");
    await expect(unkNotice.locator("button")).toHaveCount(0);
    await expect(blockedNotice.locator("button")).toHaveCount(0);
    const xssTriggered = await page.evaluate(
      () => (window as unknown as { __xssDiag?: unknown }).__xssDiag !== undefined,
    );
    expect(xssTriggered).toBe(false);

    await assertZeroOverflow(page);
    await page.setViewportSize({ width: 390, height: 600 });
    await page.waitForTimeout(80);
    await assertZeroOverflow(page);

    // 2. 远程只读客户端视图：仅展示本机只读引导，绝不暴露跳转/完成/取消按钮
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?conversation-preview=1&scope=remote_client&d10b=1");
    await expect(page.getByTestId("elicitation-url-readonly-elicit-url-d10b")).toBeVisible();
    await expect(page.getByTestId("elicitation-open-url-elicit-url-d10b")).toHaveCount(0);
    await expect(page.getByTestId("elicitation-url-complete-elicit-url-d10b")).toHaveCount(0);
    await expect(page.getByTestId("elicitation-url-cancel-elicit-url-d10b")).toHaveCount(0);

    await assertZeroOverflow(page);
    guards.assertZeroErrors();
  });
});
