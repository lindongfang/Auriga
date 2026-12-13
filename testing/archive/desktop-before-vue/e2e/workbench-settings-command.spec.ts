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

function encodeBase64Url(json: unknown): string {
  return Buffer.from(JSON.stringify(json), "utf8").toString("base64url");
}

function makePairingCode(overrides?: Partial<Record<string, unknown>>): string {
  return `auriga-pair:v1:${encodeBase64Url({
    v: 1,
    nodeId: "remote-edge-99",
    url: "https://10.9.0.22:48443",
    spkiSha256: "abcdef0123456789".repeat(4),
    pairingToken: "tok_e2e_secret_must_scrub",
    expiresAtMs: Date.now() + 300_000,
    ...overrides,
  })}`;
}

async function assertContainerBoundsAndScrollRegions(
  page: Page,
  containerSelector: string,
) {
  const metrics = await page.evaluate((sel) => {
    const doc = document.documentElement;
    const container = document.querySelector(sel);
    if (!container) {
      throw new Error(`missing container: ${sel}`);
    }
    const scrollRegions = Array.from(container.querySelectorAll(".scroll-region"));
    const scrollRegionOverflowX = scrollRegions.map((el) => ({
      testId: el.getAttribute("data-testid") ?? el.className,
      scrollW: el.scrollWidth,
      clientW: el.clientWidth,
    }));
    return {
      docScrollW: doc.scrollWidth,
      docClientW: doc.clientWidth,
      docScrollH: doc.scrollHeight,
      docClientH: doc.clientHeight,
      boxScrollW: container.scrollWidth,
      boxClientW: container.clientWidth,
      boxScrollH: container.scrollHeight,
      boxClientH: container.clientHeight,
      scrollRegionOverflowX,
    };
  }, containerSelector);

  expect(metrics.docScrollW).toBeLessThanOrEqual(metrics.docClientW);
  expect(metrics.docScrollH).toBeLessThanOrEqual(metrics.docClientH);
  expect(metrics.boxScrollW).toBeLessThanOrEqual(metrics.boxClientW);
  expect(metrics.boxScrollH).toBeLessThanOrEqual(metrics.boxClientH);
  for (const sr of metrics.scrollRegionOverflowX) {
    expect(sr.scrollW, `${sr.testId} 发生横向溢出`).toBeLessThanOrEqual(sr.clientW);
  }
}

test.describe("F-07: 双栏设置中心、2A 降级治理、Harness 四要素配置、诊断与 ⌘K 命令中心", () => {
  test("WKBN-032: 六标签排序、双视口防溢出、LIFO Escape、环境节点运维与失败关闭配对码擦除", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?settings-preview=1");

    await expect(page.locator("select")).toHaveCount(0);
    await expect(page.getByTestId("preview-running-turn-badge")).toContainText("活跃运行回合：进行中");

    // 1. 打开设置中心并验证 6 标签顺序与双轴外框防溢出
    await page.getByTestId("preview-open-settings-btn").click();
    const modal = page.getByTestId("settings-modal");
    await expect(modal).toBeVisible();

    const navLabels = await page
      .locator('[data-testid="settings-nav"] button .aw-settings-nav-btn-label > span')
      .allInnerTexts();
    expect(navLabels).toEqual([
      "环境节点",
      "Harness",
      "会话与权限",
      "外观与排版",
      "快捷键",
      "维护与诊断",
    ]);
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');

    // 1b. 验证 ⌘, / Ctrl+, 可关闭再打开设置中心
    const modComma = process.platform === "darwin" ? "Meta+," : "Control+,";
    await page.keyboard.press(modComma);
    await expect(modal).toHaveCount(0);
    await page.keyboard.press(modComma);
    await expect(modal).toBeVisible();

    // 2. 打开内嵌配对抽屉，验证 LIFO Escape 逐层剥离且不中断运行回合
    await page.getByTestId("env-open-pairing-btn").click();
    await expect(page.getByTestId("settings-pairing-drawer")).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("settings-pairing-drawer")).toHaveCount(0);
    await expect(modal).toBeVisible();

    await page.keyboard.press("Escape");
    await expect(modal).toHaveCount(0);
    await expect(page.getByTestId("preview-running-turn-badge")).toContainText("活跃运行回合：进行中");

    // 3. 切到 390x600 窄视口核实顶部横向标签与零横向溢出
    await page.setViewportSize({ width: 390, height: 600 });
    await page.getByTestId("preview-open-settings-btn").click();
    await expect(modal).toBeVisible();
    const mobileLabels = await page
      .locator('[data-testid="settings-mobile-tabs"] button')
      .allInnerTexts();
    expect(mobileLabels).toEqual([
      "环境节点",
      "Harness",
      "会话与权限",
      "外观与排版",
      "快捷键",
      "维护与诊断",
    ]);
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
    await page.getByTestId("settings-close-btn").click();
    await page.setViewportSize({ width: 1280, height: 800 });

    // 4. 确认无纯远程模式/开启本机入口，验证停机二次确认与重连 + 远程节点移除
    await expect(page.getByTestId("preview-mode-remote_only")).toHaveCount(0);
    await page.getByTestId("preview-open-settings-btn").click();
    await expect(page.getByTestId("env-enable-local-host-btn")).toHaveCount(0);
    await expect(page.getByTestId("env-node-card-auriga-preview")).toBeVisible();

    // 本机停机二次确认：先取消，再确认，再重连
    await page.getByTestId("env-shutdown-local-btn").click();
    await expect(page.getByTestId("env-shutdown-confirm-dialog")).toBeVisible();
    await page.getByTestId("env-shutdown-cancel").click();
    await expect(page.getByTestId("preview-action-log")).not.toContainText("host_shutdown");

    await page.getByTestId("env-shutdown-local-btn").click();
    await page.getByTestId("env-shutdown-confirm").click();
    await expect(page.getByTestId("preview-action-log")).toContainText("host_shutdown");

    await page.getByTestId("env-reconnect-local-btn").click();
    await expect(page.getByTestId("preview-action-log")).toContainText("desktop_reconnect_host");

    // 远程节点移除专属二次确认
    await page.getByTestId("env-remove-remote-btn-gpu-prod-01").click();
    const removeDialog = page.getByTestId("env-remove-confirm-dialog-gpu-prod-01");
    await expect(removeDialog).toContainText("仅断开本地连接");
    await expect(removeDialog).toContainText("释放 2 个未发送暂存附件租约");
    await expect(removeDialog).toContainText("绝不会修改或删除远端真实会话");
    await page.getByTestId("env-remove-cancel-gpu-prod-01").click();
    await expect(page.getByTestId("env-node-card-gpu-prod-01")).toBeVisible();

    await page.getByTestId("env-remove-remote-btn-gpu-prod-01").click();
    await page.getByTestId("env-remove-confirm-gpu-prod-01").click();
    await expect(page.getByTestId("env-node-card-gpu-prod-01")).toHaveCount(0);
    await expect(page.getByTestId("preview-action-log")).toContainText(
      "desktop_remove_remote_node:gpu-prod-01",
    );

    // 5. 失败关闭配对抽屉：非法输入拦截 + 带前缀失败输入擦除 + 合法 paste/input 立即擦除 DOM
    await page.getByTestId("env-open-pairing-btn").click();
    const codeInput = page.getByTestId("pairing-code-input");

    await codeInput.fill("http://plain.example.com");
    await expect(page.getByTestId("pairing-error")).toBeVisible();
    await expect(page.getByTestId("pairing-submit-btn")).toBeDisabled();

    // 携带 auriga-pair:v1: 前缀但端点非法：立即擦除 DOM value 且阻断提交
    const invalidHttpPrefixed = makePairingCode({ url: "http://insecure.local:48443" });
    await codeInput.fill(invalidHttpPrefixed);
    await expect(page.getByTestId("pairing-error")).toContainText("https:// 或 wss://");
    await expect(codeInput).toHaveValue("");
    await expect(page.getByTestId("pairing-submit-btn")).toBeDisabled();

    // 合法配对码 via paste 事件 + input 事件：DOM input.value === ""
    const validCode = makePairingCode();
    await codeInput.evaluate((el, text) => {
      const input = el as HTMLInputElement;
      const dt = new DataTransfer();
      dt.setData("text/plain", text);
      input.dispatchEvent(
        new ClipboardEvent("paste", {
          bubbles: true,
          cancelable: true,
          clipboardData: dt,
        }),
      );
    }, validCode);
    await expect(codeInput).toHaveValue("");
    await expect(page.getByTestId("pairing-preview-card")).toContainText("remote-edge-99");

    await codeInput.fill(makePairingCode({ nodeId: "remote-edge-100" }));
    await expect(codeInput).toHaveValue("");
    await expect(page.getByTestId("pairing-preview-card")).toContainText("remote-edge-100");

    await page.getByTestId("pairing-label-input").fill("边缘测试节点");
    await page.getByTestId("pairing-submit-btn").click();
    await expect(page.getByTestId("preview-action-log")).toContainText("pairing_submit:");
    await expect(page.locator("body")).not.toContainText("tok_e2e_secret_must_scrub");

    guards.assertZeroErrors();
  });

  test("WKBN-033: 本机远程网关热启、倒计时刷新、2A 单向降级与禁提级警示、分级撤销及 DOM 零泄露", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?settings-preview=1");

    // 1. remote_client 与 remote_notifier 物理隐藏本机网关与 2A 设备账本
    await page.getByTestId("preview-scope-remote_client").click();
    await page.getByTestId("preview-open-settings-btn").click();
    await expect(page.getByTestId("local-gateway-section")).toHaveCount(0);
    await page.getByTestId("settings-close-btn").click();

    await page.getByTestId("preview-scope-remote_notifier").click();
    await page.getByTestId("restricted-open-settings-btn").click();
    await expect(page.getByTestId("local-gateway-section")).toHaveCount(0);
    await page.getByTestId("settings-close-btn").click();

    // 2. 切回 local_owner，切至环境节点核验网关热启确认回显与单次配对码倒计时
    await page.getByTestId("restricted-reset-owner-btn").click();
    await page.getByTestId("preview-open-settings-btn").click();
    await page.getByTestId("settings-nav-environments").click();
    await expect(page.getByTestId("local-gateway-section")).toBeVisible();

    await page.getByTestId("gateway-prepare-enable-btn").click();
    const enableDialog = page.getByTestId("gateway-enable-confirm");
    await expect(enableDialog).toContainText("SelfSignedSpkiPinned");
    await expect(enableDialog).toContainText("1234 5678");
    await page.getByTestId("gateway-enable-cancel").click();
    await expect(enableDialog).toHaveCount(0);

    await page.getByTestId("gateway-prepare-enable-btn").click();
    await page.getByTestId("gateway-enable-confirm-btn").click();
    await expect(page.getByTestId("gateway-pairing-issue-box")).toBeVisible();

    await page.getByTestId("gateway-issue-pairing-btn").click();
    await expect(page.getByTestId("gateway-pairing-countdown")).toContainText(/\d{2}:\d{2}/);
    await page.getByTestId("gateway-issue-pairing-btn").click();
    await expect(page.getByTestId("gateway-pairing-countdown")).toContainText(/\d{2}:\d{2}/);

    // 3. 2A 审批：client 请求单向降级为 notifier
    await page.getByTestId("pending-approve-open-req-pair-alpha").click();
    await expect(page.getByTestId("grant-role-option-client")).toBeVisible();
    await expect(page.getByTestId("grant-role-option-notifier")).toBeVisible();
    await page.getByTestId("grant-role-option-notifier").click();
    await page.getByTestId("pairing-approve-confirm").click();
    await expect(page.getByTestId("preview-action-log")).toContainText(
      "pairing_request_decide:req-pair-alpha:notifier",
    );

    // 4. 2A 审批：notifier 请求展示只读禁提级警示且不提供 client 选项
    await page.getByTestId("pending-approve-open-req-pair-beta").click();
    await expect(page.getByTestId("notifier-only-warning")).toBeVisible();
    await expect(page.getByTestId("grant-role-option-client")).toHaveCount(0);
    await page.getByTestId("pairing-approve-confirm").click();
    await expect(page.getByTestId("preview-action-log")).toContainText(
      "pairing_request_decide:req-pair-beta:notifier",
    );

    // 5. 核验脱敏绑定计数与按角色分级撤销
    await expect(page.getByTestId("device-push-summary-dev_notifier_beta")).toContainText("1");
    await page.getByTestId("device-revoke-btn-dev_notifier_beta").click();
    await expect(page.getByTestId("device-revoke-confirm-dialog")).toContainText(
      "1 个加密推送绑定将同步失效",
    );
    await page.getByTestId("device-revoke-cancel").click();
    await page.getByTestId("device-revoke-btn-dev_notifier_beta").click();
    await page.getByTestId("device-revoke-confirm").click();
    await expect(page.getByTestId("preview-action-log")).toContainText(
      "device_revoke:dev_notifier_beta",
    );

    // 6. 全量 DOM 零暴露原始 HPKE 公钥或 pt_* 哨兵令牌与 mock_tok_*
    const domLeakCheck = await page.evaluate(() => {
      const text = document.body.innerText;
      const attrs: string[] = [];
      for (const el of Array.from(document.querySelectorAll("*"))) {
        for (const attr of Array.from(el.attributes)) {
          attrs.push(attr.value);
        }
        if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
          attrs.push(el.value);
        }
      }
      const combined = `${text}\n${attrs.join("\n")}`;
      return {
        hasHpkeSentinel: combined.includes("BMOCK_SECRET_HPKE_PUBKEY_DO_NOT_LEAK_DOM_9999"),
        hasPtToken: /\bpt_[0-9a-f]{16,}/i.test(combined),
        hasPairingTok: /mock_tok_|tok_secret/i.test(combined),
      };
    });
    expect(domLeakCheck.hasHpkeSentinel).toBe(false);
    expect(domLeakCheck.hasPtToken).toBe(false);
    expect(domLeakCheck.hasPairingTok).toBe(false);

    guards.assertZeroErrors();
  });

  test("WKBN-034: 极简四要素 Harness 配置、只读安装指引、.cmd/.bat 拦截与维护诊断三卡片", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.addInitScript(() => {
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value: {
          writeText: async (text: string) => {
            (window as unknown as { __aurigaCopiedText?: string }).__aurigaCopiedText = text;
          },
        },
      });
    });
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?settings-preview=1");

    // 1. 先开启远程网关并注入旧熔断态刷新，核查顶栏零熔断横幅
    await page.getByTestId("preview-open-settings-btn").click();
    await page.getByTestId("gateway-prepare-enable-btn").click();
    await page.getByTestId("gateway-enable-confirm-btn").click();
    await page.getByTestId("settings-close-btn").click();

    await page.getByTestId("preview-toggle-missing-pi-btn").click();
    await expect(page.getByTestId("circuit-breaker-banner")).toHaveCount(0);

    // 2. 打开 Harness 标签页：验证四要素卡片、零并发池、零合规说教与零行内熔断框
    await page.getByTestId("preview-open-settings-btn").click();
    await page.getByTestId("settings-nav-harnesses").click();
    await expect(page.getByTestId("settings-tab-harnesses")).toBeVisible();

    await expect(page.getByTestId("global-concurrency-card")).toHaveCount(0);
    await expect(page.getByTestId("pool-stepper")).toHaveCount(0);
    await expect(page.locator('[data-testid^="pool-preset-"]')).toHaveCount(0);
    await expect(page.getByTestId("agy-single-tenant-advisory")).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-circuit-badge-"]')).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-inline-circuit-"]')).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-inline-reset-"]')).toHaveCount(0);

    // 切换驱动开关并确认 harness_config_update 携带 { harnessId, enabled, customProgram, defaultPermissionMode }
    await page.getByTestId("harness-toggle-pi").click();
    await expect
      .poll(() =>
        page.evaluate(() => {
          const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
          return calls.filter((c) => c.action === "harness_config_update").length;
        }),
      )
      .toBeGreaterThanOrEqual(1);
    const updatePayload = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      const last = [...calls].reverse().find((c) => c.action === "harness_config_update");
      return last?.payload as Record<string, unknown> | undefined;
    });
    expect(updatePayload).toEqual({
      harnessId: "pi",
      enabled: false,
      customProgram: null,
      defaultPermissionMode: null,
    });

    // 无权限模式枚举的 pi 驱动不展示默认权限模式配置区块及徽章
    await expect(page.getByTestId("harness-default-perm-badge-pi")).toHaveCount(0);
    await page.getByTestId("harness-expand-pi").click();
    await expect(page.getByTestId("harness-config-panel-pi")).toBeVisible();
    await expect(page.getByTestId("harness-permission-section-pi")).toHaveCount(0);
    await page.getByTestId("harness-expand-codex").click();

    // 3. 未检测驱动展示只读安装命令复制框（点击写入剪贴板且按钮态切换）
    await expect(page.getByTestId("harness-install-guide-pi")).toBeVisible();
    await page.getByTestId("harness-copy-install-pi").click();
    await expect(page.getByTestId("harness-copy-install-pi")).toContainText("已复制");
    expect(
      await page.evaluate(
        () => (window as unknown as { __aurigaCopiedText?: string }).__aurigaCopiedText ?? "",
      ),
    ).toContain("pi-coding-agent");

    // 零内置安装按钮与自定义密码凭证表单
    const forbiddenHarnessControls = await page
      .locator('[data-testid="settings-tab-harnesses"]')
      .evaluate((root) => {
        const btns = Array.from(root.querySelectorAll("button")).map((b) => b.textContent ?? "");
        const pwdInputs = root.querySelectorAll('input[type="password"]');
        return {
          hasInstallBtn: btns.some((t) => /一键安装|自动更新/.test(t)),
          pwdCount: pwdInputs.length,
        };
      });
    expect(forbiddenHarnessControls.hasInstallBtn).toBe(false);
    expect(forbiddenHarnessControls.pwdCount).toBe(0);

    // 4. 展开 codex 配置测试 .cmd/.bat/引号拦截与合法原生路径保存
    const codexInput = page.getByTestId("harness-custom-program-codex");
    await codexInput.fill("C:\\tools\\codex.cmd");
    await expect(page.getByTestId("harness-program-error-codex")).toContainText(".cmd / .bat");
    await expect(page.getByTestId("harness-save-program-codex")).toBeDisabled();

    await codexInput.fill('"C:\\tools\\codex.BAT"');
    await expect(page.getByTestId("harness-program-error-codex")).toBeVisible();

    await codexInput.fill("C:\\tools\\codex.exe");
    await expect(page.getByTestId("harness-save-program-codex")).toBeEnabled();
    await page.getByTestId("harness-save-program-codex").click();

    await codexInput.fill("");
    await expect(page.getByTestId("harness-save-program-codex")).toBeEnabled();
    await page.getByTestId("harness-save-program-codex").click();

    // 为 codex 核查移除「跟随驱动默认」且未覆写时直接高亮原生默认 workspace-write；改选 read-only 保存并切换启停开关不覆盖已保存值
    await expect(page.getByTestId("harness-permission-section-codex")).toBeVisible();
    await expect(page.getByTestId("harness-permission-option-codex-default")).toHaveCount(0);
    await expect(page.getByTestId("harness-permission-section-codex")).not.toContainText("跟随驱动默认");
    await expect(page.getByTestId("harness-permission-option-codex-workspace-write")).toHaveAttribute(
      "data-active",
      "true",
    );
    await expect(page.getByTestId("harness-default-perm-badge-codex")).toContainText("workspace-write");

    await page.getByTestId("harness-permission-option-codex-read-only").click();
    await page.getByTestId("harness-save-program-codex").click();
    await expect(page.getByTestId("harness-default-perm-badge-codex")).toContainText("read-only");

    await page.getByTestId("harness-toggle-codex").click();
    await expect(page.getByTestId("harness-default-perm-badge-codex")).toContainText("read-only");
    await page.getByTestId("harness-toggle-codex").click();

    // PolicyTab 剥离全局 4 档权限预设，仅保留跨驱动通用会话策略（Worktree 开关）
    await page.getByTestId("settings-nav-policy").click();
    await expect(page.getByTestId("settings-tab-policy")).toBeVisible();
    await expect(page.locator('[data-testid^="policy-preset-"]')).toHaveCount(0);
    await expect(page.getByTestId("policy-default-worktree-toggle")).toBeVisible();

    const bannedCalls = await page.evaluate(() => {
      const calls = window.__aurigaMockHost?.getCommandCalls() ?? [];
      return calls.filter(
        (c) => c.action === "host_concurrency_update" || c.action === "harness_circuit_reset",
      ).length;
    });
    expect(bannedCalls).toBe(0);

    // 5. 维护与诊断三卡片（精简 host_doctor 报告不含 concurrency/circuit/advisory）
    await page.getByTestId("settings-nav-diagnostics").click();
    await page.getByTestId("diag-run-doctor-btn").click();
    const doctorText = await page.getByTestId("diag-doctor-report").innerText();
    expect(doctorText).toContain("OS:");
    expect(doctorText).toContain("Harness[codex]: enabled=");
    expect(doctorText).not.toContain("concurrency=");
    expect(doctorText).not.toContain("circuit=");
    expect(doctorText).not.toContain("advisory=");

    // 本机与远程存储切换及二次确认冷态瘦身
    await expect(page.getByTestId("diag-storage-metrics")).toBeVisible();
    await expect(page.getByTestId("diag-storage-host-path")).toBeVisible();
    await page.getByTestId("diag-storage-node-gpu-prod-01").click();
    await expect(page.getByTestId("diag-storage-path-hidden")).toBeVisible();

    await page.getByTestId("diag-storage-compact-open-btn").click();
    await expect(page.getByTestId("diag-compact-confirm-dialog")).toBeVisible();
    await page.getByTestId("diag-compact-cancel").click();
    await page.getByTestId("diag-storage-compact-open-btn").click();
    await page.getByTestId("diag-compact-confirm").click();
    await expect(page.getByTestId("diag-compact-result")).toBeVisible();

    // 备份卡强制物理绝对路径校验（拦截 ~ 与相对路径）
    const backupInput = page.getByTestId("diag-backup-path-input");
    await backupInput.fill("~/backup.auribak");
    await page.getByTestId("diag-backup-create-btn").click();
    await expect(page.getByTestId("diag-backup-error")).toContainText("`~`");
    await expect(page.getByTestId("preview-action-log")).not.toContainText("host_backup_create");

    await backupInput.fill("backups/rel.auribak");
    await page.getByTestId("diag-backup-create-btn").click();
    await expect(page.getByTestId("diag-backup-error")).toContainText("禁止相对路径");

    await backupInput.fill("C:\\Auriga\\backups\\valid-node.auribak");
    await page.getByTestId("diag-backup-create-btn").click();
    await expect(page.getByTestId("diag-backup-result")).toContainText("valid-node.auribak");
    await expect(page.getByTestId("diag-backup-restore-cmd")).toContainText(
      "auri backup restore --input",
    );

    // 双视口三主题零双轴溢出校验（含窄视口下的 Harness 标签页）
    await page.getByTestId("settings-nav-harnesses").click();
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
    await page.setViewportSize({ width: 390, height: 600 });
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
    for (const theme of ["obsidian", "slate", "daylight"] as const) {
      await page.getByTestId("settings-mobile-tab-appearance").click();
      await expect(page.getByTestId(`appearance-theme-swatches-${theme}`)).toBeVisible();
      await page.getByTestId(`appearance-theme-${theme}`).click();
      await page.getByTestId("settings-mobile-tab-harnesses").click();
      await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
    }

    // 外观页 4 档过程展示密度（含 zen）与阅读列宽（720/780/920）更新 CSS 变量
    await page.getByTestId("settings-mobile-tab-appearance").click();
    await expect(page.getByTestId("appearance-density-expanded")).toBeVisible();
    await expect(page.getByTestId("appearance-density-all")).toBeVisible();
    await expect(page.getByTestId("appearance-density-compact")).toBeVisible();
    await expect(page.getByTestId("appearance-density-zen")).toBeVisible();
    await page.getByTestId("appearance-density-zen").click();
    await expect(page.getByTestId("preview-density-value")).toHaveText("zen");

    await page.getByTestId("appearance-width-920").click();
    await expect(page.getByTestId("preview-width-value")).toHaveText("920px");
    await expect
      .poll(() =>
        page.evaluate(() =>
          document.documentElement.style.getPropertyValue("--aw-reading-max-width"),
        ),
      )
      .toBe("920px");
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');

    // 6. remote_client 与 remote_notifier 隐藏 Harness 标签页；remote_client 保留脱敏存储账单
    await page.getByTestId("settings-close-btn").click();
    await page.getByTestId("preview-scope-remote_client").click();
    await page.getByTestId("preview-open-settings-btn").click();
    await expect(page.getByTestId("settings-mobile-tab-harnesses")).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-card-"]')).toHaveCount(0);
    await page.getByTestId("settings-mobile-tab-diagnostics").click();
    await expect(page.getByTestId("diag-storage-card")).toBeVisible();
    await expect(page.getByTestId("diag-storage-path-hidden")).toBeVisible();
    await expect(page.getByTestId("diag-doctor-card")).toHaveCount(0);
    await expect(page.getByTestId("diag-backup-card")).toHaveCount(0);

    await page.getByTestId("settings-close-btn").click();
    await page.getByTestId("preview-scope-remote_notifier").click();
    await page.getByTestId("restricted-open-settings-btn").click();
    await expect(page.getByTestId("settings-mobile-tab-harnesses")).toHaveCount(0);
    await expect(page.locator('[data-testid^="harness-card-"]')).toHaveCount(0);

    await expect(page.locator("select")).toHaveCount(0);
    guards.assertZeroErrors();
  });

  test("WKBN-035: ⌘K 全局命令中心键盘导航、已归档切筛选、跳过二进制与已删直达 Split 及四级权限矩阵", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?settings-preview=1");

    // 1. 快捷键 / 顶栏按钮打开命令中心，校验零 backdrop-filter、底部状态栏、新增动作与键盘上下导航
    await page.keyboard.press("Meta+k");
    const cmdModal = page.getByTestId("command-center-modal");
    await expect(cmdModal).toBeVisible();
    await expect(page.getByTestId("command-center-footer")).toBeVisible();
    await expect(page.getByTestId("cmd-item-act:new")).toBeVisible();
    await expect(page.getByTestId("cmd-item-act:fork")).toBeVisible();
    await expect(page.getByTestId("cmd-item-act:toggle-right")).toBeVisible();
    await expect(page.getByTestId("cmd-item-density:zen")).toBeVisible();
    const backdropFilter = await page
      .getByTestId("command-center-backdrop")
      .evaluate((el) => getComputedStyle(el).backdropFilter);
    expect(backdropFilter).toBe("none");

    // 键盘 ArrowDown / ArrowUp
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowUp");
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="command-center-modal"]');

    // 2. 搜索并回车跳转已归档会话，验证侧栏自动切至 archived 筛选；再按 gitBranch 搜索跳转常规会话（#401）
    const cmdInput = page.getByTestId("command-center-input");
    await cmdInput.fill("历史归档");
    await page.keyboard.press("Enter");
    await expect(cmdModal).toHaveCount(0);
    await expect(page.getByTestId("preview-active-session")).toHaveText("sess-archived-1");
    await expect(page.getByTestId("preview-sidebar-filter")).toHaveText("archived");

    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("feat/control-queue");
    await page.keyboard.press("Enter");
    await expect(cmdModal).toHaveCount(0);
    await expect(page.getByTestId("preview-active-session")).toHaveText("sess-alpha");
    await expect(page.getByTestId("preview-sidebar-filter")).toHaveText("all");

    // 3. 过滤检查跳过二进制源码；普通源码直达 source；已删源码直达 split
    await page.getByTestId("preview-open-command-btn").click();
    await expect(page.locator('[data-testid*="preview-sprite.bin"]')).toHaveCount(0);
    await expect(page.locator('[data-testid*="brand-logo.png"]')).toHaveCount(0);

    await page.getByTestId("command-center-input").fill("SettingsModal.tsx");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("preview-opened-file")).toContainText("SettingsModal.tsx");
    await expect(page.getByTestId("preview-opened-file-mode")).toHaveText("source");

    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("DeprecatedPanel.tsx");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("preview-opened-file")).toContainText("DeprecatedPanel.tsx");
    await expect(page.getByTestId("preview-opened-file-mode")).toHaveText("split");

    // 4. 切换主题、展示密度、跳转设置页及 Escape 不中断运行回合
    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("Slate");
    await page.keyboard.press("Enter");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "slate");

    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("隐藏工具调用");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("preview-density-value")).toHaveText("compact");

    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("极简对话");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("preview-density-value")).toHaveText("zen");

    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("新建项目会话");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("preview-action-log")).toContainText("cmd:new_session");

    await page.getByTestId("preview-open-command-btn").click();
    await page.getByTestId("command-center-input").fill("打开设置：快捷键");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("settings-tab-shortcuts")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("settings-modal")).toHaveCount(0);

    // 5. 四级 AccessScope 在 390x600 窄屏下的裁剪与防溢出全矩阵
    await page.setViewportSize({ width: 390, height: 600 });
    for (const scope of ["local_owner", "local_admin", "remote_client"] as const) {
      await page.getByTestId(`preview-scope-${scope}`).click();
      await page.getByTestId("preview-open-settings-btn").click();
      await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
      await page.getByTestId("settings-close-btn").click();

      await page.getByTestId("preview-open-command-btn").click();
      await assertContainerBoundsAndScrollRegions(page, '[data-testid="command-center-modal"]');
      await page.keyboard.press("Escape");
      await expect(page.getByTestId("preview-running-turn-badge")).toContainText("活跃运行回合：进行中");
    }

    // remote_notifier：顶栏隐藏、⌘K 被屏蔽，通过受限插槽按钮验证无会话/源码条目
    await page.getByTestId("preview-scope-remote_notifier").click();
    await expect(page.getByTestId("restricted-notifier-preview")).toBeVisible();
    await page.keyboard.press("Meta+k");
    await expect(page.getByTestId("command-center-modal")).toHaveCount(0);

    await page.getByTestId("restricted-open-settings-btn").click();
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
    const notifierTabs = await page
      .locator('[data-testid="settings-mobile-tabs"] button')
      .allInnerTexts();
    expect(notifierTabs).toEqual(["外观与排版", "快捷键"]);
    await page.getByTestId("settings-close-btn").click();

    await page.getByTestId("restricted-open-command-btn").click();
    await expect(page.locator('[data-testid^="cmd-item-session:"]')).toHaveCount(0);
    await expect(page.locator('[data-testid^="cmd-item-file:"]')).toHaveCount(0);
    await assertContainerBoundsAndScrollRegions(page, '[data-testid="command-center-modal"]');
    await page.keyboard.press("Escape");

    guards.assertZeroErrors();
  });

  test("Issue #394: @ 文件引用浮层与 Ctrl+K 命令中心互斥且首次 Escape 正确关闭顶层弹窗", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/?multinode=1");

    await expect(page.getByTestId("workbench-shell")).toBeVisible();
    await page.getByTestId("sidebar-session-select-sess-beta").click();

    const input = page.getByTestId("composer-input");
    await input.click();
    await input.fill("@");
    await expect(page.getByTestId("composer-at-popover")).toBeVisible();

    const modK = process.platform === "darwin" ? "Meta+k" : "Control+k";
    await page.keyboard.press(modK);

    await expect(page.getByTestId("command-center-input")).toBeVisible();
    await expect(page.getByTestId("composer-at-popover")).toHaveCount(0);

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("command-center-modal")).toHaveCount(0);
    await expect(page.getByTestId("command-center-input")).toHaveCount(0);
    await expect(page.getByTestId("composer-at-popover")).toHaveCount(0);

    guards.assertZeroErrors();
  });

  test("Issue #408: 设置中心全部 6 个标签页字号层级收敛、零 16px 倒挂与双视口防溢出", async ({
    page,
  }) => {
    const guards = attachErrorGuards(page);
    await page.goto("/?settings-preview=1");

    const tabs = [
      "environments",
      "harnesses",
      "policy",
      "appearance",
      "shortcuts",
      "diagnostics",
    ] as const;

    const verifyTypographyHierarchy = async (isMobile: boolean) => {
      for (const tab of tabs) {
        const trigger = isMobile
          ? page.getByTestId(`settings-mobile-tab-${tab}`)
          : page.getByTestId(`settings-nav-${tab}`);
        await trigger.click();
        await expect(page.getByTestId(`settings-tab-${tab}`)).toBeVisible();

        if (tab === "harnesses") {
          await expect(page.getByTestId("harness-config-panel-codex")).toBeVisible();
        }

        const metrics = await page.evaluate((currentTab) => {
          const modal = document.querySelector('[data-testid="settings-modal"]');
          if (!modal) {
            throw new Error("missing settings modal");
          }
          const isVisible = (el: Element): boolean => {
            const rect = el.getBoundingClientRect();
            const style = getComputedStyle(el);
            return (
              rect.width > 0 &&
              rect.height > 0 &&
              style.display !== "none" &&
              style.visibility !== "hidden"
            );
          };
          const readStyle = (el: Element) => {
            const cs = getComputedStyle(el);
            return {
              fontSize: Number.parseFloat(cs.fontSize),
              fontWeight: Number.parseInt(cs.fontWeight, 10),
            };
          };

          const titleEl = modal.querySelector(".aw-settings-title");
          const h3El = modal.querySelector(".aw-settings-h3");
          if (!titleEl || !h3El) {
            throw new Error(`missing title or h3 in tab ${currentTab}`);
          }

          const modalStyle = readStyle(modal);
          const titleStyle = readStyle(titleEl);
          const h3Style = readStyle(h3El);

          const cardTitles = Array.from(modal.querySelectorAll(".aw-settings-card-title"))
            .filter(isVisible)
            .map(readStyle);
          const choiceCardTitles = Array.from(
            modal.querySelectorAll(".aw-settings-choice-card strong"),
          )
            .filter(isVisible)
            .map(readStyle);
          const descs = Array.from(modal.querySelectorAll(".aw-settings-desc"))
            .filter(isVisible)
            .map(readStyle);
          const badges = Array.from(
            modal.querySelectorAll(".aw-settings-badge, .aw-kbd, .aw-settings-scope-pill"),
          )
            .filter(isVisible)
            .map(readStyle);

          // 全页倒挂兜底扫描：除弹窗主标题、页标题与存储 KPI 数值外，任何可见文本均不得 >= 15px
          const oversizedElements: Array<{ tag: string; cls: string; fontSize: number; text: string }> =
            [];
          for (const el of Array.from(modal.querySelectorAll("*"))) {
            if (!isVisible(el)) continue;
            const hasDirectText = Array.from(el.childNodes).some(
              (n) => n.nodeType === Node.TEXT_NODE && (n.textContent?.trim().length ?? 0) > 0,
            );
            if (!hasDirectText) continue;
            if (
              el.classList.contains("aw-settings-title") ||
              el.classList.contains("aw-settings-h3") ||
              el.classList.contains("aw-settings-metric-value")
            ) {
              continue;
            }
            const fontSize = Number.parseFloat(getComputedStyle(el).fontSize);
            if (fontSize >= 15) {
              oversizedElements.push({
                tag: el.tagName.toLowerCase(),
                cls: el.className,
                fontSize,
                text: (el.textContent ?? "").trim().slice(0, 40),
              });
            }
          }

          // 分页专项观测数据
          let envDeviceIds: number[] = [];
          let harnessLabels: number[] = [];
          let shortcutDescs: number[] = [];
          let shortcutKbds: number[] = [];
          let diagMetricValues: Array<{ fontSize: number; fontWeight: number }> = [];
          let representativeBodySize = 12;

          if (currentTab === "environments") {
            const rows = Array.from(
              modal.querySelectorAll(
                '[data-testid^="pending-pairing-row-"] .aw-mono-code, [data-testid^="paired-device-row-"] .aw-mono-code',
              ),
            ).filter(isVisible);
            envDeviceIds = rows.map((el) => Number.parseFloat(getComputedStyle(el).fontSize));
            if (envDeviceIds[0] !== undefined) {
              representativeBodySize = envDeviceIds[0];
            }
          } else if (currentTab === "harnesses") {
            const labels = Array.from(
              modal.querySelectorAll(
                '[data-testid="harness-config-panel-codex"] label > span, [data-testid="harness-permission-section-codex"] > span',
              ),
            ).filter(isVisible);
            harnessLabels = labels.map((el) => Number.parseFloat(getComputedStyle(el).fontSize));
            if (harnessLabels[0] !== undefined) {
              representativeBodySize = harnessLabels[0];
            }
          } else if (currentTab === "shortcuts") {
            shortcutDescs = Array.from(modal.querySelectorAll(".aw-settings-shortcut-desc"))
              .filter(isVisible)
              .map((el) => Number.parseFloat(getComputedStyle(el).fontSize));
            shortcutKbds = Array.from(
              modal.querySelectorAll('[data-testid="settings-tab-shortcuts"] .aw-kbd'),
            )
              .filter(isVisible)
              .map((el) => Number.parseFloat(getComputedStyle(el).fontSize));
            if (shortcutDescs[0] !== undefined) {
              representativeBodySize = shortcutDescs[0];
            }
          } else if (currentTab === "diagnostics") {
            diagMetricValues = Array.from(modal.querySelectorAll(".aw-settings-metric-value"))
              .filter(isVisible)
              .map(readStyle);
          }

          return {
            modalStyle,
            titleStyle,
            h3Style,
            cardTitles,
            choiceCardTitles,
            descs,
            badges,
            oversizedElements,
            envDeviceIds,
            harnessLabels,
            shortcutDescs,
            shortcutKbds,
            diagMetricValues,
            representativeBodySize,
          };
        }, tab);

        expect(metrics.modalStyle.fontSize, `${tab} 弹窗基础字号`).toBe(13);
        expect(metrics.titleStyle.fontSize, `${tab} 弹窗主标题字号`).toBe(16);
        expect(metrics.titleStyle.fontWeight, `${tab} 弹窗主标题字重`).toBe(600);
        expect(metrics.h3Style.fontSize, `${tab} 页一级标题字号`).toBe(16);
        expect(metrics.h3Style.fontWeight, `${tab} 页一级标题字重`).toBe(600);

        for (const ct of metrics.cardTitles) {
          expect(ct.fontSize, `${tab} 卡片标题字号`).toBe(13);
          expect(ct.fontWeight, `${tab} 卡片标题字重`).toBe(600);
        }
        for (const cct of metrics.choiceCardTitles) {
          expect(cct.fontSize, `${tab} 选择卡标题字号`).toBe(13);
          expect(cct.fontWeight, `${tab} 选择卡标题字重`).toBe(600);
        }
        for (const d of metrics.descs) {
          expect(d.fontSize, `${tab} 辅助描述字号`).toBe(12);
        }
        for (const b of metrics.badges) {
          expect(b.fontSize, `${tab} 徽章字号`).toBe(11);
        }
        expect(metrics.oversizedElements, `${tab} 发现未受控大字号元素`).toEqual([]);

        if (tab === "environments") {
          expect(metrics.envDeviceIds.length).toBeGreaterThan(0);
          for (const sz of metrics.envDeviceIds) {
            expect(sz, "设备 ID 与指纹应为 12px").toBe(12);
          }
        }
        if (tab === "harnesses") {
          expect(metrics.harnessLabels.length).toBeGreaterThan(0);
          for (const sz of metrics.harnessLabels) {
            expect(sz, "Harness 字段标签应为 12px").toBe(12);
          }
        }
        if (tab === "shortcuts") {
          expect(metrics.shortcutDescs.length).toBeGreaterThan(0);
          for (const sz of metrics.shortcutDescs) {
            expect(sz, "快捷键列表正文应为 12px").toBe(12);
          }
          expect(metrics.shortcutKbds.length).toBeGreaterThan(0);
          for (const sz of metrics.shortcutKbds) {
            expect(sz, "快捷键按键徽章应为 11px").toBe(11);
          }
        }
        if (tab === "diagnostics") {
          expect(metrics.diagMetricValues).toHaveLength(3);
          for (const mv of metrics.diagMetricValues) {
            expect(mv.fontSize, "存储统计 KPI 数值应保留 16px").toBe(16);
            expect(mv.fontWeight, "存储统计 KPI 数值字重应为 600").toBe(600);
          }
        }

        // 严格字号不等式：弹窗主标题 >= 页标题 > 卡片标题 > 正文 >= 描述 > 徽章
        const sampleCardTitle = metrics.cardTitles[0]?.fontSize ?? 13;
        const sampleDesc = metrics.descs[0]?.fontSize ?? 12;
        const sampleBadge = metrics.badges[0]?.fontSize ?? 11;
        expect(metrics.titleStyle.fontSize).toBeGreaterThanOrEqual(metrics.h3Style.fontSize);
        expect(metrics.h3Style.fontSize).toBeGreaterThan(sampleCardTitle);
        expect(sampleCardTitle).toBeGreaterThan(metrics.representativeBodySize);
        expect(metrics.representativeBodySize).toBeGreaterThanOrEqual(sampleDesc);
        expect(sampleDesc).toBeGreaterThan(sampleBadge);

        await assertContainerBoundsAndScrollRegions(page, '[data-testid="settings-modal"]');
      }
    };

    // 1. 1440×900 宽屏双栏验收
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.getByTestId("preview-open-settings-btn").click();
    await expect(page.getByTestId("settings-modal")).toBeVisible();
    await verifyTypographyHierarchy(false);

    // 2. 390×600 窄屏顶部横滑标签验收
    await page.setViewportSize({ width: 390, height: 600 });
    await expect(page.getByTestId("settings-mobile-tabs")).toBeVisible();
    await verifyTypographyHierarchy(true);

    guards.assertZeroErrors();
  });
});
