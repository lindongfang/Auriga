import { expect, test, type Page } from "@playwright/test";

type HarnessItem = {
  harnessId: string;
  enabled: boolean;
  displayName?: string | null;
  source?: "builtin_plugin" | "declarative_acp";
  removable?: boolean;
  capabilities?: object;
};

type CatalogItem = {
  harnessId: string;
  displayName: string;
  integrated: boolean;
  installed: boolean;
};

type HarnessPayload = {
  harnesses: HarnessItem[];
  availableCatalog?: CatalogItem[] | undefined;
};

type HarnessWindow = Window & {
  __harnessCommands?: { node: string; action: string; payload: object }[];
  __xssHit?: boolean;
  __setLocalDrivers?: (next: HarnessPayload) => void;
  __holdNextRemoteList?: () => void;
  __releaseHeldRemote?: (payload: HarnessPayload) => void;
  __pushLocalWatch?: (extraTitle: string) => void;
  __rotateRemoteGeneration?: () => void;
};

async function mountWorkbench(page: Page) {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(msg.text());
  });

  await page.addInitScript(() => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const listeners = new Map<string, number>();
    const emit = (name: string, payload: unknown) => callbacks.get(listeners.get("auriga://" + name)!)!({ payload });
    let remoteGen = 1;
    let watchL = "";

    const localSessions = [
      { sessionId: "s-codex", title: "内置 Cod", harnessId: "codex", workspacePath: "/repo/a", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-suffix", title: "后缀 Cod", harnessId: "codex:work", workspacePath: "/repo/a", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-upper", title: "大写 Cod", harnessId: "CODEX:Prod", workspacePath: "/repo/a", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-agy", title: "未装 Agy", harnessId: "agy", workspacePath: "/repo/a", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-custom", title: "自定义驱动", harnessId: "acme-custom", workspacePath: "/repo/b", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-blank", title: "空白名称", harnessId: "blank-name", workspacePath: "/repo/b", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-xss", title: "特殊字符", harnessId: "<img src=x onerror=window.__xssHit=1>", workspacePath: "/repo/b", generation: "g1", isRunning: false, archived: false },
      { sessionId: "s-none", title: "无驱动会话", workspacePath: "/repo/b", generation: "g1", isRunning: false, archived: false },
    ];
    const remoteSessions = [
      { sessionId: "r-codex", title: "远端 Cod", harnessId: "codex", workspacePath: "/srv/r", generation: "rg1", isRunning: false, archived: false },
      { sessionId: "r-custom", title: "远端自定义", harnessId: "acme-custom", workspacePath: "/srv/r", generation: "rg1", isRunning: false, archived: false },
    ];

    let localDrivers: HarnessPayload = {
      harnesses: [
        { harnessId: "codex", enabled: true, displayName: "宿主 Codex <b>纯文本</b>", source: "builtin_plugin", capabilities: { driverTrack: "native" } },
        { harnessId: "acme-custom", enabled: true, displayName: "Acme 工作台", source: "declarative_acp", removable: true, capabilities: { driverTrack: "standard_acp" } },
        { harnessId: "blank-name", enabled: true, displayName: "   ", source: "declarative_acp", removable: true, capabilities: { driverTrack: "standard_acp" } },
      ],
      availableCatalog: [
        { harnessId: "agy", displayName: "未安装 Antigravity", integrated: false, installed: false },
      ],
    };
    let remoteDrivers: HarnessPayload = {
      harnesses: [
        { harnessId: "codex", enabled: true, displayName: "远端新 Codex", capabilities: { driverTrack: "native" } },
        { harnessId: "acme-custom", enabled: true, displayName: "远端 Acme", capabilities: { driverTrack: "standard_acp" } },
      ],
    };

    const commands: { node: string; action: string; payload: object }[] = [];
    let holdNextRemoteList = false;
    let releaseHeldRemote: ((payload: HarnessPayload) => void) | undefined;

    const respond = (nodeId: string | undefined, gen: number | undefined, requestId: string, action: string, data: object) => {
      const frame = { type: "command_result", requestId, outcome: { status: "ok", response: { action, data } } };
      if (nodeId) emit("remote-server-frame", { nodeId, connectionGeneration: gen, frame });
      else emit("server-frame", frame);
    };

    Object.assign(window, {
      __harnessCommands: commands,
      __setLocalDrivers(next: HarnessPayload) { localDrivers = next; },
      __setRemoteDrivers(next: HarnessPayload) { remoteDrivers = next; },
      __holdNextRemoteList() { holdNextRemoteList = true; },
      __releaseHeldRemote(payload: HarnessPayload) {
        const fn = releaseHeldRemote;
        releaseHeldRemote = undefined;
        fn?.(payload);
      },
      __pushLocalWatch(extraTitle: string) {
        emit("server-frame", {
          type: "watch_update",
          subscriptionId: watchL,
          revision: 99,
          state: {
            topic: "sessions_summary",
            snapshot: [...localSessions, { sessionId: "s-extra", title: extraTitle, harnessId: "codex", workspacePath: "/repo/a", generation: "g2", isRunning: false, archived: false }],
          },
        });
      },
      __rotateRemoteGeneration() {
        remoteGen += 1;
        emit("remote-node-state", {
          nodeId: "R",
          label: "远端",
          status: "connected",
          grantedScope: "remote_client",
          connectionGeneration: remoteGen,
          acceptedFeatures: [],
        });
      },
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: {
          event: string;
          handler: number;
          nodeId?: string;
          connectionGeneration?: number;
          frame?: {
            type: string;
            requestId: string;
            subscriptionId: string;
            target?: { kind: string };
            command?: { action: string; payload: { sessionId?: string; harnessId?: string } };
          };
        }) {
          if (cmd === "plugin:event|listen") {
            listeners.set(args.event, args.handler);
            return args.handler;
          }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") {
            return { nodeId: "L", grantedScope: "local_owner", connected: true, protocolVersion: 1, productVersion: "1.0.0", acceptedFeatures: [] };
          }
          if (cmd === "desktop_remote_nodes_list") {
            return [{ nodeId: "R", label: "远端", status: "connected", grantedScope: "remote_client", connectionGeneration: remoteGen, acceptedFeatures: [] }];
          }
          const f = args.frame;
          if (!f) return;
          if (f.type === "subscribe" && f.target?.kind === "watch") {
            if (!args.nodeId) watchL = f.subscriptionId;
            return;
          }
          if (f.type !== "command" || !f.command) return;
          const { action, payload } = f.command;
          const node = args.nodeId ?? "L";
          commands.push({ node, action, payload });

          if (action === "harness_config_list" && args.nodeId === "R" && holdNextRemoteList) {
            holdNextRemoteList = false;
            const heldGen = args.connectionGeneration;
            releaseHeldRemote = (override: HarnessPayload) => respond(args.nodeId, heldGen, f.requestId, action, override);
            return;
          }
          if (action === "harness_config_remove" && !args.nodeId) {
            const id = payload.harnessId ?? "";
            localDrivers = {
              harnesses: localDrivers.harnesses.filter(item => item.harnessId !== id),
              availableCatalog: localDrivers.availableCatalog,
            };
            respond(undefined, undefined, f.requestId, action, { harnessId: id, removed: true });
            return;
          }
          const rows = args.nodeId ? remoteSessions : localSessions;
          const data = action === "session_list"
            ? { sessions: rows }
            : action === "harness_config_list"
              ? (args.nodeId ? remoteDrivers : localDrivers)
              : action === "session_history_page"
                ? {
                    sessionId: payload.sessionId,
                    generation: null,
                    items: [],
                    boundarySeq: 0,
                    persistedWatermarkSeq: 0,
                    nextCursorTurn: null,
                    nextContinuation: null,
                    firstTurn: null,
                    lastTurn: null,
                    firstTurnComplete: true,
                    lastTurnComplete: true,
                    hasWriteGap: false,
                  }
                : action === "session_subagents_list"
                  ? { sessionId: payload.sessionId, generation: null, subagents: [] }
                  : {};
          respond(args.nodeId, args.connectionGeneration, f.requestId, action, data);
        },
      },
    });
  });

  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const listCount = () => page.evaluate(() =>
    ((window as HarnessWindow).__harnessCommands ?? [])
      .filter(c => c.action === "harness_config_list").length);
  const prewarmCount = () => page.evaluate(() =>
    ((window as HarnessWindow).__harnessCommands ?? [])
      .filter(c => c.action === "session_prewarm").length);
  const switchNode = async (name: string) => {
    const pop = page.locator(".node-popover");
    if (!(await pop.isVisible())) await button("切换节点").click();
    await pop.getByRole("region", { name, exact: true }).getByRole("button", { name, exact: true }).click();
  };
  const expandAll = async () => {
    for (const more of await page.locator("button.more-rows").all()) {
      if ((await more.getAttribute("aria-expanded")) === "false") await more.click();
    }
  };
  return { button, listCount, prewarmCount, switchNode, expandAll, errors };
}

for (const width of [1280, 390]) test.describe(`WKBN-048-names-${width}`, () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });

  test.afterEach(async ({ page }) => {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    expect(await page.evaluate(() => Boolean((window as Window & { __xssHit?: boolean }).__xssHit))).toBe(false);
  });

  test("WKBN-048 目录缺失零查询、原样完整 ID、按需刷新保留草稿与卸载/清空回退", async ({ page }) => {
    const { button, listCount, prewarmCount, expandAll, errors } = await mountWorkbench(page);
    const tip = page.locator(".rail-tooltip.session-tip");
    const detailDialog = page.getByRole("dialog", { name: "工作区详情" });
    const driverTag = detailDialog.locator(".chat-pop-tag.is-accent");

    await expandAll();

    // 1) 目录未加载时：悬停提示与工作区详情均不硬编码品牌名，零额外 harness_config_list 查询
    const inspectDriver = async (title: string, expectedTag: string | null, expectedTipDriver: string) => {
      if (width < 809 && await button("返回列表").isVisible()) await button("返回列表").click();
      await expandAll();
      const rowBtn = button(title);
      if (width >= 1280) {
        await rowBtn.hover();
        await expect(tip).toBeVisible();
        await expect(tip).toContainText(`驱动：${expectedTipDriver} · 本机`);
        await page.mouse.move(0, 0);
        await expect(tip).toHaveCount(0);
      }
      await rowBtn.click();
      await button("工作区详情").click();
      await expect(detailDialog).toBeVisible();
      if (expectedTag === null) {
        await expect(driverTag).toHaveCount(0);
      } else {
        await expect(driverTag).toHaveText(expectedTag);
        // 确保纯文本渲染，无 HTML 注入元素
        expect(await driverTag.locator("*").count()).toBe(0);
      }
      await page.keyboard.press("Escape");
      await expect(detailDialog).toHaveCount(0);
    };

    await inspectDriver("内置 Cod", "codex", "codex");
    await inspectDriver("后缀 Cod", "codex:work", "codex:work");
    await inspectDriver("大写 Cod", "CODEX:Prod", "CODEX:Prod");
    await inspectDriver("未装 Agy", "agy", "agy");
    await inspectDriver("自定义驱动", "acme-custom", "acme-custom");
    await inspectDriver("空白名称", "blank-name", "blank-name");
    await inspectDriver("特殊字符", "<img src=x onerror=window.__xssHit=1>", "<img src=x onerror=window.__xssHit=1>");
    await inspectDriver("无驱动会话", null, "智能体");
    expect(await listCount()).toBe(0);
    expect(await prewarmCount()).toBe(0);

    // 2) 选中内置 Cod 并输入草稿，再按需打开新建会话刷新目录：草稿与选中不丢，仅精确匹配的已集成有效名称生效
    if (width < 809 && await button("返回列表").isVisible()) await button("返回列表").click();
    await button("内置 Cod").click();
    const input = page.getByRole("textbox", { name: "消息正文" });
    await input.fill("keep-my-draft");

    if (width < 809) await button("返回列表").click();
    await button("新建会话").click();
    await expect(page.getByRole("button", { name: "宿主 Codex <b>纯文本</b>", exact: true })).toBeVisible();
    await button("取消").click();
    expect(await listCount()).toBe(1);

    // 确认新建关闭后草稿与选中状态完好保留，且工作区详情和悬停提示立即切换为宿主 displayName
    if (width < 809) await button("内置 Cod").click();
    await expect(input).toHaveValue("keep-my-draft");
    await button("工作区详情").click();
    await expect(driverTag).toHaveText("宿主 Codex <b>纯文本</b>");
    expect(await driverTag.locator("b").count()).toBe(0);
    await page.keyboard.press("Escape");

    // 推送 watch 更新整节点后，已获驱动名称继续保留
    await page.evaluate(() => (window as HarnessWindow).__pushLocalWatch!("新增会话"));
    await button("工作区详情").click();
    await expect(driverTag).toHaveText("宿主 Codex <b>纯文本</b>");
    await page.keyboard.press("Escape");

    // 对照精确匹配、不消费 availableCatalog、空白名称回退及自定义驱动同一套逻辑
    await inspectDriver("后缀 Cod", "codex:work", "codex:work");
    await inspectDriver("大写 Cod", "CODEX:Prod", "CODEX:Prod");
    await inspectDriver("未装 Agy", "agy", "agy");
    await inspectDriver("自定义驱动", "Acme 工作台", "Acme 工作台");
    await inspectDriver("空白名称", "blank-name", "blank-name");
    expect(await listCount()).toBe(1);

    // 3) 通过本机设置移除 acme-custom 并清空 codex 的 displayName，同时核对设置页空白名称卡片回退完整 harnessId
    await page.evaluate(() => (window as HarnessWindow).__setLocalDrivers!({
      harnesses: [
        { harnessId: "codex", enabled: true, displayName: "", source: "builtin_plugin", capabilities: { driverTrack: "native" } },
        { harnessId: "acme-custom", enabled: true, displayName: "Acme 工作台", source: "declarative_acp", removable: true, capabilities: { driverTrack: "standard_acp" } },
        { harnessId: "blank-name", enabled: true, displayName: "   ", source: "declarative_acp", removable: true, capabilities: { driverTrack: "standard_acp" } },
      ],
      availableCatalog: [
        { harnessId: "acme-custom", displayName: "目录中的 Acme", integrated: false, installed: false },
      ],
    }));
    await button("设置").click();
    await page.getByRole("button", { name: "智能体驱动", exact: true }).click();
    await expect(page.getByRole("dialog", { name: "设置", exact: true }).locator(".ui-card").first().locator(".drv-row .drv-title strong")).toHaveText([
      "codex",
      "Acme 工作台",
      "blank-name",
    ]);
    await page.getByRole("button", { name: "移除 acme-custom", exact: true }).click();
    await page.getByRole("button", { name: "确认移除", exact: true }).click();
    await expect(page.getByText("已移除驱动")).toBeVisible();
    await page.getByRole("button", { name: "关闭设置", exact: true }).click();

    await inspectDriver("内置 Cod", "codex", "codex");
    await inspectDriver("自定义驱动", "acme-custom", "acme-custom");
    expect(await prewarmCount()).toBe(0);
    expect(errors).toEqual([]);
  });

  test("WKBN-048 多节点同 ID 隔离、异步乱序防覆盖与远程换代清空旧名称", async ({ page }) => {
    const { button, listCount, prewarmCount, switchNode, errors } = await mountWorkbench(page);
    const tip = page.locator(".rail-tooltip.session-tip");
    const detailDialog = page.getByRole("dialog", { name: "工作区详情" });
    const driverTag = detailDialog.locator(".chat-pop-tag.is-accent");

    // 1) 本机先按需获取目录
    await button("新建会话").click();
    await expect(page.getByRole("button", { name: "宿主 Codex <b>纯文本</b>", exact: true })).toBeVisible();
    await button("取消").click();
    expect(await listCount()).toBe(1);

    // 2) 切到远端节点：此时远端尚未查询目录，同 ID 会话不得借用本机名称，且不触发额外请求
    await switchNode("远端");
    if (width >= 1280) {
      await button("远端 Cod").hover();
      await expect(tip).toContainText("驱动：codex · 远端");
      await page.mouse.move(0, 0);
    }
    await button("远端 Cod").click();
    await button("工作区详情").click();
    await expect(driverTag).toHaveText("codex");
    await page.keyboard.press("Escape");
    expect(await listCount()).toBe(1);

    // 3) 远端乱序响应：先发慢请求 #1，取消后再发快请求 #2 返回新名称，再释放旧请求 #1 迟到返回
    await page.evaluate(() => (window as HarnessWindow).__holdNextRemoteList!());
    if (width < 809) await button("返回列表").click();
    await button("新建会话").click();
    await expect(page.getByText("正在读取配置…")).toBeVisible();
    await button("取消").click();

    await button("新建会话").click();
    await expect(page.getByRole("button", { name: "远端新 Codex", exact: true })).toBeVisible();
    await button("取消").click();

    // 放行迟到的旧请求 #1（携带旧名称）
    await page.evaluate(() => (window as HarnessWindow).__releaseHeldRemote!({
      harnesses: [
        { harnessId: "codex", enabled: true, displayName: "迟到旧 Codex", capabilities: { driverTrack: "native" } },
      ],
    }));

    if (width >= 1280) {
      await button("远端 Cod").hover();
      await expect(tip).toContainText("驱动：远端新 Codex · 远端");
      await page.mouse.move(0, 0);
    }
    if (width < 809) await button("远端 Cod").click();
    await button("工作区详情").click();
    await expect(driverTag).toHaveText("远端新 Codex");
    await page.keyboard.press("Escape");

    // 4) 切回本机：本机仍保持本机名称，未受远端影响
    if (width < 809) await button("返回列表").click();
    await switchNode("本机");
    await button("内置 Cod").click();
    await button("工作区详情").click();
    await expect(driverTag).toHaveText("宿主 Codex <b>纯文本</b>");
    await page.keyboard.press("Escape");

    // 5) 远端连接换代：切回远端后旧代次名称立即失效，回退原样显示完整 ID
    if (width < 809) await button("返回列表").click();
    await switchNode("远端");
    await page.evaluate(() => (window as HarnessWindow).__rotateRemoteGeneration!());
    await expect(button("远端 Cod")).toBeVisible();
    if (width >= 1280) {
      await button("远端 Cod").hover();
      await expect(tip).toContainText("驱动：codex · 远端");
      await page.mouse.move(0, 0);
    }
    await button("远端 Cod").click();
    await button("工作区详情").click();
    await expect(driverTag).toHaveText("codex");
    await page.keyboard.press("Escape");

    expect(await prewarmCount()).toBe(0);
    expect(errors).toEqual([]);
  });
});
