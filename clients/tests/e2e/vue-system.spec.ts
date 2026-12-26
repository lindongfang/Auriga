import { expect, test, type Page } from "@playwright/test";

async function candidate(page: Page, admin = false, failRefreshAfterCompact = false) {
  const errors: string[] = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", e => { if (e.type() === "error" || e.text().includes("private-marker")) errors.push(e.type()); });
  await page.addInitScript(({ admin, failRefreshAfterCompact }) => {
    const callbacks = new Map<number, (event: unknown) => void>();
    const events = new Map<string, number>();
    const calls: string[] = [];
    let compactedOnce = false;
    const remote = (nodeId: string, grantedScope: string) => ({ nodeId, label: nodeId, grantedScope,
      connectionGeneration: 1, status: "connected", acceptedFeatures: [] });
    const stats = { controlDbBytes: 400, transcriptDbBytes: 500, transcriptWalBytes: 25, transcriptUsedBytes: 300,
      transcriptFreelistBytes: 20, transcriptFreelistPages: 2, transcriptPageCount: 50, transcriptPageSize: 10,
      subagentEventsBytes: 15, subagentShareBps: 500, blobsTotalBytes: 100, blobsAttachmentsBytes: 25,
      blobsInlineMediaBytes: 25, blobsOffloadedTextBytes: 25, blobsEphemeralBytes: 25, aurigaManagedTotalBytes: 1000,
      diskAvailableBytes: 10000, nativeHarnessDirs: [{ harnessId: "drive", displayPath: "/host-only", byteLen: 10, fileCount: 1 }],
      softWarnings: [{ kind: "disk_low_space", thresholdBytes: 12000, actualBytes: 10000, message: "private-marker" }],
      eligibleArchivedSessions: 2, eligibleSettledSubagents: 5, alreadyCompactedItems: 12, autoCompactEnabled: false };
    const result = { compactedItems: 10, compactedSessions: 1, compactedSubagents: 2, freedLogicalBytes: 17,
      freedBlobBytes: 50, freedBlobFiles: 1, skippedActiveSessions: 1, vacuumReclaimedPages: 20 };
    const report = { os: "Linux", arch: "x86_64", pathEntriesCount: 4, keyringAvailable: true,
      keyProtection: admin ? "private-marker" : "os_protected_user_store", trustTamperedCount: 0, effectiveLogLevel: admin ? "private-marker" : "info", extra: "private-marker",
      harnesses: [{ harnessId: "custom", enabled: true, binaryFound: true, acpProbeOk: true, binaryPath: "private-marker" },
        { harnessId: "pt_private-marker" }, { harnessId: "Bearer private-marker", enabled: false }] };
    Object.assign(window, {
      calls, isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
      __TAURI_INTERNALS__: {
        transformCallback(handler: (data: unknown) => void) {
          callbacks.set(callbacks.size + 1, handler);
          return callbacks.size;
        },
        async invoke(cmd: string, args: { event: string; handler: number; nodeId?: string; connectionGeneration?: number; frame: { type: string; requestId: string;
          command: { action: string; payload: { outputPath?: string } } } }) {
          if (cmd === "plugin:event|listen") { events.set(args.event, args.handler); return args.handler; }
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "desktop_bootstrap_state") return { ...remote("L", admin ? "local_admin" : "local_owner"), connected: true };
          if (cmd === "desktop_remote_nodes_list") return [remote("R", "remote_client"), remote("N", "remote_notifier")];
          const f = args.frame;
          if (f.type !== "command") return;
          const { action, payload } = f.command;
          const id = args.nodeId ?? "L";
          calls.push(id + "/" + action);
          if (action === "storage_compact_cold") compactedOnce = true;
          const failRefresh = failRefreshAfterCompact && action === "storage_stats" && compactedOnce;
          const data = action === "session_list" ? { sessions: [] }
            : action === "harness_config_list" ? { harnesses: [] }
            : action === "host_doctor" ? report
            : action === "storage_stats" ? { ...stats, controlDbBytes: id === "L" ? (admin ? 550 : 400) : 700 }
            : action === "storage_compact_cold" ? result
            : { nodeId: id, outputPath: payload.outputPath, byteLen: 12, controlSchemaVersion: 4,
              identityFingerprint: "a".repeat(64), controlDbSha256: "b".repeat(64) };
          const frame = {
            type: "command_result",
            requestId: f.requestId,
            outcome: failRefresh
              ? { status: "err", category: "internal_unavailable", message: "private-marker" }
              : { status: "ok", response: { action, data } },
          };
          const event = args.nodeId ? "remote-server-frame" : "server-frame";
          callbacks.get(events.get("auriga://" + event)!)!({ payload: args.nodeId ? { nodeId: id, connectionGeneration: args.connectionGeneration, frame } : frame });
        },
      },
    });
  }, { admin, failRefreshAfterCompact });
  await page.goto("http://127.0.0.1:4175");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const calls = () => page.evaluate(() => (window as Window & { calls?: string[] }).calls!);
  const trigger = button("设置");
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "设置", exact: true });
  await expect(dialog).toBeVisible();
  if (admin) await dialog.getByRole("button", { name: "本机", exact: true }).click();
  const finish = async () => {
    await expect(dialog).not.toContainText("private-marker");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth &&
      document.documentElement.scrollHeight <= innerHeight)).toBe(true);
    expect(errors).toEqual([]);
  };
  return { button, trigger, dialog, calls, finish };
}

for (const width of [1280, 390]) test.describe(String(width), () => {
  test.use({ viewport: { width, height: width === 390 ? 600 : 800 } });
  test("VSYS-001 四组十二页和仅通知角色", async ({ page }) => {
    const { button, calls, dialog, finish, trigger } = await candidate(page);
    const nav = dialog.getByRole("navigation");
    await expect(nav.locator("h3")).toHaveText(["工作台", "运行环境", "远程接入", "系统"]);
    await expect(dialog).not.toContainText("全局用量");
    await expect(nav.getByRole("button")).toHaveCount(12);
    for (const tab of await nav.getByRole("button").all()) {
      await tab.click();
      await expect(tab).toHaveAttribute("aria-current", "true");
    }
    await button("外观").click();
    await button("深海蓝灰").click();
    await button("N").click();
    await expect(button("深海蓝灰")).toHaveAttribute("aria-pressed", "true");
    await expect(nav.getByRole("button")).toHaveText(["外观", "通知", "快捷键", "关于"]);
    expect((await calls()).filter(c => /harness|probe|prewarm/.test(c) || c.startsWith("N/")))
      .toEqual(["L/harness_config_list"]);
    await finish();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    await page.keyboard.press("Control+,");
    await expect(dialog).toBeVisible();
  });

  test("VSYS-001 本机管理员(local_admin)零 session_list 且本机运维各子页全可达", async ({ page }) => {
    const { calls, dialog, finish } = await candidate(page, true);
    const nav = dialog.getByRole("navigation");
    expect(await calls()).not.toContain("L/session_list");
    for (const label of ["节点连接", "智能体驱动", "网关服务", "信任设备", "存储空间", "数据备份", "运行诊断", "关于"]) {
      const tab = nav.getByRole("button", { name: label, exact: true });
      await expect(tab).toBeVisible();
      await tab.click();
      await expect(tab).toHaveAttribute("aria-current", "true");
    }
    expect(await calls()).not.toContain("L/session_list");
    await finish();
  });

  test("VSYS-002 切换节点、管理员差异账单、精确统计与刷新失败回退", async ({ page }) => {
    const { button, calls, dialog, finish } = await candidate(page);
    await button("存储空间").click();
    await expect(dialog).toContainText("/host-only");
    // 核对各统计字段精确数值：控制库 400 B、展示库 500 B、WAL 25 B、空闲页 20 B、子代理占比 5%、附件 100 B
    for (const expectedText of ["400 B", "500 B", "25 B", "20 B", "5%", "100 B", "磁盘空间不足"]) {
      await expect(dialog).toContainText(expectedText);
    }
    await button("冷态压缩瘦身").click();
    await page.keyboard.press("Escape");
    await expect(button("冷态压缩瘦身")).toBeFocused();
    expect((await calls()).some(c => c.endsWith("storage_compact_cold"))).toBe(false);
    for (const id of ["L", "R"]) {
      if (id === "R") {
        await button("R").click();
        await expect(dialog).toContainText("700 B");
        await expect(dialog).not.toContainText("/host-only");
        for (const label of ["网关服务", "信任设备", "数据备份", "运行诊断", "智能体驱动"])
          await expect(button(label)).toHaveCount(0);
      }
      await button("冷态压缩瘦身").click();
      await expect(page.getByRole("dialog", { name: "确认冷态瘦身" })).toContainText("保留主对话和图像附件");
      await button("确认瘦身").click();
      await expect(dialog).toContainText("释放逻辑空间 17 B");
      expect((await calls()).filter(c => c.startsWith(id + "/storage"))).toEqual(
        [id + "/storage_stats", id + "/storage_compact_cold", id + "/storage_stats"]);
    }
    await finish();
  });

  test("VSYS-002 本机管理员差异化账单数值与瘦身成功后刷新失败不自动重试", async ({ page }) => {
    const { button, calls, dialog, finish } = await candidate(page, true, true);
    await button("存储空间").click();
    await expect(dialog).toContainText("550 B");
    await button("冷态压缩瘦身").click();
    await button("确认瘦身").click();
    await expect(dialog).toContainText("释放逻辑空间 17 B");
    await expect(dialog).toContainText(/刷新.*失败|无法刷新|重新读取/);
    expect((await calls()).filter(c => c === "L/storage_compact_cold")).toHaveLength(1);
    await finish();
  });

  for (const admin of [true, false]) test("VSYS-003 本机诊断与备份 " + admin, async ({ page }) => {
    const { button, calls, dialog, finish } = await candidate(page, admin);
    if (admin) expect(await calls()).not.toContain("L/session_list");
    await button("运行诊断").click();
    await button("运行健康自检").click();
    await expect(dialog).toContainText("Linux");
    await expect(dialog).toContainText("custom");
    await expect(dialog).not.toContainText("private-marker");
    if (!admin) await expect(dialog).toContainText("os_protected_user_store");
    await button("数据备份").click();
    const path = page.getByLabel("备份路径");
    for (const invalid of ["~/file", "path", "/dir/", "/dir\\", "\\\\host\\share"]) {
      await path.fill(invalid);
      await button("生成备份").click();
      await expect(dialog).toContainText("请输入包含文件名的绝对路径");
    }
    expect(await calls()).not.toContain("L/host_backup_create");
    await path.fill(admin ? "\\\\host\\share\\a'b.auribak" : "/tmp/a b'c.auribak");
    await button("生成备份").click();
    await expect(dialog.locator("code")).toHaveText(admin ?
      "auri backup restore --input '\\\\host\\share\\a''b.auribak'" : "auri backup restore --input '/tmp/a b'\\''c.auribak'");
    await expect(dialog).toContainText("a".repeat(64));
    expect((await calls()).filter(c => c.includes("backup"))).toEqual(["L/host_backup_create"]);
    await finish();
  });
});
