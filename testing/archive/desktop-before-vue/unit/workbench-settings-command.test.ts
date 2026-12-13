import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";
import type { HarnessCapabilities, PairedDeviceSummary } from "@auriga/contract-client";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";
import * as opsHelpers from "../../apps/desktop-workbench/src/workbench/ops-helpers.js";
import * as settingsHelpers from "../../apps/desktop-workbench/src/workbench/settings/settings-helpers.js";
import {
  DEFAULT_READING_WIDTH_PX,
  READING_WIDTH_OPTIONS,
  SETTINGS_TABS,
  applyReadingWidthCssVariable,
  buildHarnessToggleUpdatePayload,
  describeSettingsDeviceRevokePrompt,
  formatDesensitizedPushBindingSummary,
  formatHarnessReloadSummary,
  getAllowedGrantRoles,
  hasPairingCodePrefix,
  loadPersistedReadingWidth,
  normalizeChatDisplayMode,
  normalizeReadingWidthPx,
  parseCustomArgsInput,
  parseFailClosedPairingCode,
  resolveEffectivePermissionModeForHarness,
  resolveEffectiveSettingsScope,
  resolveHarnessEnvReloadPolicy,
  resolveHarnessesTabActivePermissionMode,
  resolveHarnessesTabSubmittedPermissionMode,
  resolveOfficialHarnessInstallHint,
  resolveSettingsCapabilities,
  savePersistedReadingWidth,
  validateCustomProgramPath,
  validateDeclarativeHarnessId,
  validateHarnessDefaultPermissionMode,
  validatePairingGrantRole,
  validatePhysicalAbsoluteBackupPath,
} from "../../apps/desktop-workbench/src/workbench/settings/settings-helpers.js";
import {
  buildCommandCenterItems,
  filterCommandCenterItems,
  isBinaryWorkspaceFile,
  resolveJumpSessionSidebarFilter,
  resolveJumpSessionViewMode,
  stepCommandSelection,
  type CommandCenterSessionEntry,
  type CommandCenterWorkspaceFile,
} from "../../apps/desktop-workbench/src/workbench/modals/command-center-model.js";

function encodeBase64Url(json: unknown): string {
  return Buffer.from(JSON.stringify(json), "utf8").toString("base64url");
}

function makePairingCode(overrides?: Partial<Record<string, unknown>>): string {
  const payload = {
    v: 1,
    nodeId: "remote-gpu-01",
    url: "https://10.0.0.18:48443",
    spkiSha256: "A1B2c3d4".repeat(8),
    pairingToken: "tok_secret_never_leak_in_dom",
    expiresAtMs: Date.now() + 300_000,
    ...overrides,
  };
  return `auriga-pair:v1:${encodeBase64Url(payload)}`;
}

describe("F-07 WP1: 设置中心纯逻辑校验器与权限裁剪 (WKBN-031)", () => {
  test("设置中心严格遵循六标签顺序，并彻底移除全局 4 档权限预设与已下线并发池/熔断导出", () => {
    expect(SETTINGS_TABS.map((t) => t.id)).toEqual([
      "environments",
      "harnesses",
      "policy",
      "appearance",
      "shortcuts",
      "diagnostics",
    ]);
    expect("DEFAULT_PERMISSION_PRESETS" in settingsHelpers).toBe(false);
    expect("resolveInitialPermissionModeForHarness" in settingsHelpers).toBe(false);
    expect("GLOBAL_CONCURRENCY_PRESETS" in settingsHelpers).toBe(false);
    expect("GLOBAL_CONCURRENCY_DEFAULT" in settingsHelpers).toBe(false);
    expect("GLOBAL_CONCURRENCY_MIN" in settingsHelpers).toBe(false);
    expect("GLOBAL_CONCURRENCY_MAX" in settingsHelpers).toBe(false);
    expect("validateGlobalConcurrencyLimit" in settingsHelpers).toBe(false);
    expect("clampGlobalConcurrencyLimit" in settingsHelpers).toBe(false);
    expect("getOpenCircuitHarnesses" in settingsHelpers).toBe(false);
    expect("DEFAULT_PREWARM_COOLDOWN_MS" in opsHelpers).toBe(false);
    expect("buildPrewarmScopeKey" in opsHelpers).toBe(false);
    expect("shouldTriggerSessionPrewarm" in opsHelpers).toBe(false);
  });

  test("parseFailClosedPairingCode: 合法 https/wss 校验通过且完全剔除 pairingToken，非法格式失败关闭", () => {
    const validHttps = parseFailClosedPairingCode(makePairingCode());
    expect(validHttps.ok).toBe(true);
    if (validHttps.ok) {
      expect(validHttps.preview.nodeId).toBe("remote-gpu-01");
      expect(validHttps.preview.url).toBe("https://10.0.0.18:48443");
      expect(validHttps.preview.spkiSha256).toBe("a1b2c3d4".repeat(8));
      expect(validHttps.preview.spkiGroupedFingerprint).toContain(" ");
      expect("pairingToken" in validHttps.preview).toBe(false);
      expect(JSON.stringify(validHttps.preview)).not.toContain("tok_secret_never_leak_in_dom");
    }

    const validWss = parseFailClosedPairingCode(
      makePairingCode({ url: "wss://edge.example.com:8443/ws" }),
    );
    expect(validWss.ok).toBe(true);

    const invalidInputs = [
      "",
      "   ",
      "invalid-prefix:123",
      "auriga-pair:v1:!!!not-base64!!!",
      makePairingCode({ url: "http://10.0.0.18:48443" }),
      makePairingCode({ url: "ws://10.0.0.18:48443" }),
      makePairingCode({ url: "https://10.0.0.18:48443?token=1" }),
      makePairingCode({ url: "https://10.0.0.18:48443#frag" }),
      makePairingCode({ nodeId: "   " }),
      makePairingCode({ pairingToken: "" }),
      makePairingCode({ spkiSha256: "abc123" }),
      makePairingCode({ spkiSha256: "g".repeat(64) }),
    ];
    for (const raw of invalidInputs) {
      const outcome = parseFailClosedPairingCode(raw);
      expect(outcome.ok).toBe(false);
    }

    const prefixedInvalid = parseFailClosedPairingCode(
      makePairingCode({ url: "http://insecure.local:8080" }),
    );
    expect(prefixedInvalid.ok).toBe(false);
    if (!prefixedInvalid.ok) {
      expect(prefixedInvalid.hasPairingPrefix).toBe(true);
    }
    expect(hasPairingCodePrefix("  auriga-pair:v1:abc ")).toBe(true);
  });

  test("validatePhysicalAbsoluteBackupPath: 拦截波浪号、相对路径、盘符相对路径与目录，放行合法物理绝对路径", () => {
    const rejected = [
      "",
      "   ",
      "~",
      "~/backup.auribak",
      "~\\backup.auribak",
      "./backup.auribak",
      "../backup.auribak",
      "backups/node.auribak",
      "node.auribak",
      "C:relative.auribak",
      "//server/share/bad.auribak",
      "/var/backups/",
      "D:\\Backups\\",
      "/var/backups/bad\0.auribak",
      "/var/backups/bad\n.auribak",
    ];
    for (const candidate of rejected) {
      expect(validatePhysicalAbsoluteBackupPath(candidate).ok, candidate).toBe(false);
    }

    const accepted = [
      "/var/backups/auriga-node.auribak",
      "D:\\Auriga\\Backups\\node.auribak",
      "C:/Auriga/Backups/node.auribak",
      "\\\\fileserver\\share\\auriga-node.auribak",
    ];
    for (const candidate of accepted) {
      const res = validatePhysicalAbsoluteBackupPath(candidate);
      expect(res.ok, candidate).toBe(true);
    }
  });

  test("validateCustomProgramPath: 拦截大小写与引号包裹的 Windows .cmd/.bat 与控制字符，放行空串与原生二进制", () => {
    expect(validateCustomProgramPath("")).toEqual({ ok: true, customProgram: null });
    expect(validateCustomProgramPath("   ")).toEqual({ ok: true, customProgram: null });
    expect(validateCustomProgramPath("C:\\bin\\codex.exe").ok).toBe(true);
    expect(validateCustomProgramPath("/usr/local/bin/agy").ok).toBe(true);

    expect(validateCustomProgramPath("C:\\tools\\codex.cmd").ok).toBe(false);
    expect(validateCustomProgramPath('"C:\\tools\\agy.BAT"').ok).toBe(false);
    expect(validateCustomProgramPath("'pi.cmd'").ok).toBe(false);
    expect(validateCustomProgramPath("codex.exe\n--evil").ok).toBe(false);
    expect(validateCustomProgramPath("codex.exe\0").ok).toBe(false);
  });

  test("StartupModeDialog、CircuitBreakerBanner 与 prewarm-controller 物理删除且业务源码零残留，样式收敛", () => {
    const appRoot = join(
      dirname(fileURLToPath(import.meta.url)),
      "../../apps/desktop-workbench",
    );
    expect(
      existsSync(join(appRoot, "src/workbench/StartupModeDialog.tsx")),
    ).toBe(false);
    expect(
      existsSync(join(appRoot, "src/workbench/settings/CircuitBreakerBanner.tsx")),
    ).toBe(false);
    expect(
      existsSync(join(appRoot, "src/workbench/composer/prewarm-controller.ts")),
    ).toBe(false);

    const srcRoot = join(appRoot, "src");
    const walkSrc = (dir: string): string[] => {
      const out: string[] = [];
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const full = join(dir, entry.name);
        if (entry.isDirectory()) {
          out.push(...walkSrc(full));
        } else if (entry.name.endsWith(".ts") || entry.name.endsWith(".tsx")) {
          out.push(full);
        }
      }
      return out;
    };

    for (const filePath of walkSrc(srcRoot)) {
      const content = readFileSync(filePath, "utf8");
      expect(content, filePath).not.toContain("StartupModeDialog");
      expect(content, filePath).not.toContain("startupMode");
      expect(content, filePath).not.toContain("selectStartupMode");
      expect(content, filePath).not.toContain("enableLocalHost");
      expect(content, filePath).not.toContain("remote_only");
      expect(content, filePath).not.toContain("pending_mode_choice");
      expect(content, filePath).not.toContain("remote-only-empty-view");
      expect(content, filePath).not.toContain("env-enable-local-host-btn");
      expect(content, filePath).not.toContain("CircuitBreakerBanner");
      expect(content, filePath).not.toContain("prewarm-controller");
      expect(content, filePath).not.toContain("createComposerPrewarmController");
      expect(content, filePath).not.toContain("host_concurrency_update");
      expect(content, filePath).not.toContain("harness_circuit_reset");
      expect(content, filePath).not.toContain("session_prewarm");
      expect(content, filePath).not.toContain("maxConcurrentProcesses");
      expect(content, filePath).not.toContain("circuitState");
      expect(content, filePath).not.toContain("deploymentAdvisory");
      expect(content, filePath).not.toContain("guardrailNotice");
      expect(content, filePath).not.toContain("DEFAULT_PERMISSION_PRESETS");
      expect(content, filePath).not.toContain("DefaultPermissionPreset");
      expect(content, filePath).not.toContain("resolveInitialPermissionModeForHarness");
      expect(content, filePath).not.toContain("policy-preset-");
      expect(content, filePath).not.toContain("跟随驱动默认");
      expect(content, filePath).not.toContain("-default`}");
    }

    const rawCss = readFileSync(join(appRoot, "src/styles/settings.css"), "utf8");
    const cleanedCss = rawCss.replace(/\/\*[\s\S]*?\*\//g, "");
    expect(cleanedCss).toContain(".aw-top-banner");
    expect(cleanedCss).not.toContain(".aw-stepper");
    expect(cleanedCss).not.toContain(".aw-circuit-banner");
    expect(cleanedCss.toLowerCase()).not.toContain("backdrop-filter");

    const tokensCss = readFileSync(join(appRoot, "src/styles/tokens.css"), "utf8").replace(
      /\/\*[\s\S]*?\*\//g,
      "",
    );
    expect(tokensCss).not.toContain(".wb-startup-dialog");
    expect(tokensCss).not.toContain(".wb-mode-choice-grid");
    expect(tokensCss).not.toContain(".wb-mode-card");
  });

  test("Issue #358 & #389: 按驱动独立校验与解析原生 defaultPermissionMode，无跟随驱动默认冗余项且隔离高危兜底", () => {
    const codexCaps: HarnessCapabilities = {
      driverTrack: "native",
      supportsEffort: true,
      supportedEfforts: ["low", "medium", "high"],
      supportsSteer: true,
      supportsFork: true,
      supportsRevert: true,
      supportsReview: true,
      supportsStructuredDiff: true,
      supportsUsageTelemetry: true,
      supportsInteractiveApproval: true,
      supportsElicitation: true,
      supportsNativeResume: true,
      supportsExternalSessions: true,
      supportsExternalPreview: true,
      supportsImageAttachments: true,
      models: ["gpt-5-codex"],
      defaultModel: "gpt-5-codex",
      permissionModes: [
        { id: "read-only", label: "read-only", description: "", dangerous: false },
        { id: "workspace-write", label: "workspace-write", description: "", dangerous: false },
        { id: "danger-full-access", label: "danger-full-access", description: "", dangerous: true },
      ],
      defaultPermissionMode: "workspace-write",
      optionDescriptors: [],
    };

    // 1. 驱动配置优先于驱动自身默认，显式配置高危档位亦可准确回填；未配置时回退驱动自身默认
    expect(resolveEffectivePermissionModeForHarness(null, codexCaps)).toBe("workspace-write");
    expect(resolveEffectivePermissionModeForHarness("  ", codexCaps)).toBe("workspace-write");
    expect(resolveEffectivePermissionModeForHarness("read-only", codexCaps)).toBe("read-only");
    expect(resolveEffectivePermissionModeForHarness("danger-full-access", codexCaps)).toBe(
      "danger-full-access",
    );
    // 过时或非法配置安全回退至驱动默认
    expect(resolveEffectivePermissionModeForHarness("accept_edits", codexCaps)).toBe(
      "workspace-write",
    );

    // 1.5 Issue #389: HarnessesTab 未覆写时直接高亮驱动原生默认，仅在显式点选或已持久化时提交覆写
    expect(
      resolveHarnessesTabActivePermissionMode(
        { defaultPermissionMode: null, capabilities: codexCaps },
        false,
        null,
      ),
    ).toBe("workspace-write");
    expect(
      resolveHarnessesTabSubmittedPermissionMode(
        { defaultPermissionMode: null, capabilities: codexCaps },
        false,
        null,
      ),
    ).toBeNull();
    expect(
      resolveHarnessesTabActivePermissionMode(
        { defaultPermissionMode: null, capabilities: codexCaps },
        true,
        "read-only",
      ),
    ).toBe("read-only");
    expect(
      resolveHarnessesTabSubmittedPermissionMode(
        { defaultPermissionMode: null, capabilities: codexCaps },
        true,
        "read-only",
      ),
    ).toBe("read-only");
    expect(
      resolveHarnessesTabSubmittedPermissionMode(
        { defaultPermissionMode: "danger-full-access", capabilities: codexCaps },
        false,
        null,
      ),
    ).toBe("danger-full-access");

    const acpCaps: HarnessCapabilities = {
      ...codexCaps,
      driverTrack: "standard_acp",
      permissionModes: [
        { id: "default", label: "Default", description: "", dangerous: false },
        { id: "acceptEdits", label: "Accept Edits", description: "", dangerous: false },
        { id: "plan", label: "Plan", description: "", dangerous: false },
        { id: "bypassPermissions", label: "Bypass Permissions", description: "", dangerous: true },
      ],
      defaultPermissionMode: "default",
    };
    expect(resolveEffectivePermissionModeForHarness(null, acpCaps)).toBe("default");
    expect(resolveEffectivePermissionModeForHarness("acceptEdits", acpCaps)).toBe("acceptEdits");
    expect(resolveEffectivePermissionModeForHarness("plan", acpCaps)).toBe("plan");

    // 2. 无可用权限模式的驱动（如 pi）恒返回 null
    const piCaps: HarnessCapabilities = {
      ...codexCaps,
      driverTrack: "standard_acp",
      permissionModes: [],
      defaultPermissionMode: null,
    };
    expect(resolveEffectivePermissionModeForHarness(null, piCaps)).toBeNull();
    expect(resolveEffectivePermissionModeForHarness("read-only", piCaps)).toBeNull();
    expect(resolveEffectivePermissionModeForHarness("read-only", null)).toBeNull();
    expect(
      resolveHarnessesTabActivePermissionMode(
        { defaultPermissionMode: "read-only", capabilities: piCaps },
        true,
        "read-only",
      ),
    ).toBeNull();
    expect(
      resolveHarnessesTabSubmittedPermissionMode(
        { defaultPermissionMode: "read-only", capabilities: piCaps },
        true,
        "read-only",
      ),
    ).toBeNull();

    // 3. 驱动自身未指定 defaultPermissionMode 时安全兜底首个非高危档位；仅含高危档位且未显式配置时不自动选中高危
    const noDefaultSafeCaps: HarnessCapabilities = {
      ...codexCaps,
      permissionModes: [
        { id: "danger-first", label: "高危", description: "", dangerous: true },
        { id: "safe-second", label: "安全", description: "", dangerous: false },
      ],
      defaultPermissionMode: null,
    };
    expect(resolveEffectivePermissionModeForHarness(null, noDefaultSafeCaps)).toBe("safe-second");

    const dangerOnlyCaps: HarnessCapabilities = {
      ...codexCaps,
      permissionModes: [
        { id: "yolo-only", label: "完全免确认", description: "", dangerous: true },
      ],
      defaultPermissionMode: "yolo-only",
    };
    expect(resolveEffectivePermissionModeForHarness(null, dangerOnlyCaps)).toBe("yolo-only");
    expect(
      resolveEffectivePermissionModeForHarness(null, {
        ...dangerOnlyCaps,
        defaultPermissionMode: null,
      }),
    ).toBeNull();

    // 4. validateHarnessDefaultPermissionMode 严格校验归属与控制字符
    expect(validateHarnessDefaultPermissionMode(null, codexCaps)).toEqual({
      ok: true,
      defaultPermissionMode: null,
    });
    expect(validateHarnessDefaultPermissionMode("   ", piCaps)).toEqual({
      ok: true,
      defaultPermissionMode: null,
    });
    expect(validateHarnessDefaultPermissionMode(" read-only ", codexCaps)).toEqual({
      ok: true,
      defaultPermissionMode: "read-only",
    });
    expect(validateHarnessDefaultPermissionMode("accept_edits", codexCaps).ok).toBe(false);
    expect(validateHarnessDefaultPermissionMode("read-only", piCaps).ok).toBe(false);
    expect(validateHarnessDefaultPermissionMode("read-only\n", codexCaps).ok).toBe(false);
  });

  test("validatePairingGrantRole: 允许 client 单向降级为 notifier，严禁 notifier 越权提级为 client", () => {
    expect(getAllowedGrantRoles("client")).toEqual(["client", "notifier"]);
    expect(getAllowedGrantRoles("notifier")).toEqual(["notifier"]);
    expect(getAllowedGrantRoles("unknown")).toEqual([]);

    expect(validatePairingGrantRole("client", "client")).toEqual({
      ok: true,
      grantedRole: "client",
    });
    expect(validatePairingGrantRole("client", "notifier")).toEqual({
      ok: true,
      grantedRole: "notifier",
    });
    expect(validatePairingGrantRole("notifier", "notifier")).toEqual({
      ok: true,
      grantedRole: "notifier",
    });
    expect(validatePairingGrantRole("notifier", "client").ok).toBe(false);
    expect(validatePairingGrantRole("client", "unknown").ok).toBe(false);
    expect(validatePairingGrantRole("unknown", "notifier").ok).toBe(false);
  });

  test("resolveSettingsCapabilities: 四级 AccessScope 严格裁剪", () => {
    const owner = resolveSettingsCapabilities("local_owner");
    expect(owner.canManageLocalHost).toBe(true);
    expect(owner.canViewLocalGateway).toBe(true);
    expect(owner.canManageHarnesses).toBe(true);
    expect(owner.canRunHostDoctor).toBe(true);
    expect(owner.canAccessStorage).toBe(true);
    expect(owner.canViewStorageHostPath).toBe(true);
    expect(owner.canCreateBackup).toBe(true);
    expect(owner.canAccessSessions).toBe(true);
    expect(owner.visibleTabs).toEqual([
      "environments",
      "harnesses",
      "policy",
      "appearance",
      "shortcuts",
      "diagnostics",
    ]);

    const admin = resolveSettingsCapabilities("local_admin");
    expect(admin.canViewLocalGateway).toBe(true);
    expect(admin.canViewStorageHostPath).toBe(true);

    const remoteClient = resolveSettingsCapabilities("remote_client");
    expect(remoteClient.canManageLocalHost).toBe(false);
    expect(remoteClient.canViewLocalGateway).toBe(false);
    expect(remoteClient.canManageHarnesses).toBe(false);
    expect(remoteClient.canRunHostDoctor).toBe(false);
    expect(remoteClient.canAccessStorage).toBe(true);
    expect(remoteClient.canViewStorageHostPath).toBe(false);
    expect(remoteClient.canCreateBackup).toBe(false);
    expect(remoteClient.canAccessSessions).toBe(true);
    expect(remoteClient.visibleTabs).toEqual([
      "environments",
      "policy",
      "appearance",
      "shortcuts",
      "diagnostics",
    ]);

    const notifier = resolveSettingsCapabilities("remote_notifier");
    expect(notifier.canManageLocalHost).toBe(false);
    expect(notifier.canViewLocalGateway).toBe(false);
    expect(notifier.canAccessStorage).toBe(false);
    expect(notifier.canAccessSessions).toBe(false);
    expect(notifier.visibleTabs).toEqual(["appearance", "shortcuts"]);
  });

  test("官方只读安装指引 / 设备脱敏摘要与分级撤销提示", () => {
    expect(resolveOfficialHarnessInstallHint("codex").command).toContain("codex");
    expect(resolveOfficialHarnessInstallHint("agy").command).toContain("agy");
    expect(resolveOfficialHarnessInstallHint("pi").command).toContain("pi");
    expect(resolveOfficialHarnessInstallHint("custom-agent").command).toContain("custom-agent");

    const notifierDev: PairedDeviceSummary = {
      deviceId: "dev-notify-1",
      role: "notifier",
      revoked: false,
      authGeneration: 1,
      publicKeyFingerprint: "abcd".repeat(16),
      pushTargetConfigured: null,
      pushBindingNotifierId: null,
      boundPushTargetCount: 3,
    };
    const summary = formatDesensitizedPushBindingSummary(notifierDev);
    expect(summary).toContain("3");
    expect(summary).not.toContain("pt_");
    const revokeText = describeSettingsDeviceRevokePrompt(notifierDev);
    expect(revokeText.description).toContain("3");
    expect(revokeText.description).toContain("RemoteNotifier");
  });

  test("CommandCenterModel: 跳过二进制、已删文件直达 Split、已归档自动切筛选与权限裁剪", () => {
    const sessions: CommandCenterSessionEntry[] = [
      {
        nodeId: "local",
        summary: {
          sessionId: "sess-active",
          harnessId: "codex",
          workspacePath: "/repo/auriga",
          title: "活跃排查会话",
          gitBranch: "feat/command-branch",
          archived: false,
          isRunning: false,
          pendingApprovals: 0,
          updatedAtMs: 200,
          isDirty: false,
          activeSubagents: 0,
        },
      },
      {
        nodeId: "local",
        summary: {
          sessionId: "sess-archived",
          harnessId: "agy",
          workspacePath: "/repo/auriga",
          title: "历史归档重构",
          archived: true,
          isRunning: false,
          pendingApprovals: 0,
          updatedAtMs: 100,
          isDirty: false,
          activeSubagents: 0,
        },
      },
    ];
    const files: CommandCenterWorkspaceFile[] = [
      { path: "src/main.ts", changeKind: "modified", additions: 12, deletions: 4 },
      { path: "src/legacy/Removed.tsx", changeKind: "deleted", additions: 0, deletions: 42 },
      { path: "assets/logo.bin", changeKind: "added", additions: 0, deletions: 0, isBinary: true },
      { path: "assets/banner.png", changeKind: "added", additions: 0, deletions: 0 },
    ];

    expect(isBinaryWorkspaceFile(files[2]!)).toBe(true);
    expect(isBinaryWorkspaceFile(files[3]!)).toBe(true);
    expect(isBinaryWorkspaceFile(files[0]!)).toBe(false);

    const ownerItems = buildCommandCenterItems({
      grantedScope: "local_owner",
      sessions,
      workspaceFiles: files,
      nodeLabelsById: { local: "本机" },
    });

    // 二进制文件不得出现
    expect(ownerItems.some((i) => i.id.includes("logo.bin") || i.id.includes("banner.png"))).toBe(
      false,
    );

    const archivedItem = ownerItems.find((i) => i.id === "session:local:sess-archived");
    expect(archivedItem?.action).toEqual({
      kind: "jump_session",
      nodeId: "local",
      sessionId: "sess-archived",
      archived: true,
      autoSwitchToArchived: true,
    });

    const sourceItem = ownerItems.find((i) => i.id === "file:src/main.ts");
    expect(sourceItem?.action).toEqual({
      kind: "open_workspace_file",
      path: "src/main.ts",
      openMode: "source",
    });

    const deletedItem = ownerItems.find((i) => i.id === "file:src/legacy/Removed.tsx");
    expect(deletedItem?.action).toEqual({
      kind: "open_workspace_file",
      path: "src/legacy/Removed.tsx",
      openMode: "split",
    });

    expect(filterCommandCenterItems(ownerItems, "已归档").map((i) => i.id)).toEqual([
      "session:local:sess-archived",
    ]);
    // Issue #401: 支持按 gitBranch 检索会话，且无分支名时不拼接多余分隔符
    const activeItem = ownerItems.find((i) => i.id === "session:local:sess-active");
    expect(activeItem?.subtitle).toContain("feat/command-branch");
    expect(archivedItem?.subtitle).toBe("[本机] /repo/auriga · agy");
    expect(filterCommandCenterItems(ownerItems, "feat/command-branch").map((i) => i.id)).toEqual([
      "session:local:sess-active",
    ]);
    expect(stepCommandSelection(0, -1, 4)).toBe(3);
    expect(stepCommandSelection(3, 1, 4)).toBe(0);

    // remote_notifier 严禁暴露会话或源码条目
    const notifierItems = buildCommandCenterItems({
      grantedScope: "remote_notifier",
      sessions,
      workspaceFiles: files,
    });
    expect(notifierItems.some((i) => i.category === "session" || i.category === "workspace_file")).toBe(
      false,
    );
  });

  test("Issue #361: resolveEffectiveSettingsScope 解耦本机宿主管理权限与当前远程会话节点", () => {
    // 具备本机宿主管理权时，选中远程节点会话仍保留本机宿主管理权限
    expect(
      resolveEffectiveSettingsScope({
        activeNodeScope: "remote_client",
        localHostScope: "local_owner",
      }),
    ).toBe("local_owner");
    expect(
      resolveEffectiveSettingsScope({
        activeNodeScope: "remote_client",
        localHostScope: "local_admin",
      }),
    ).toBe("local_admin");

    // 无本机宿主管理权限或仅远程作用域时严格按激活节点权限裁剪
    expect(
      resolveEffectiveSettingsScope({
        activeNodeScope: "remote_client",
        localHostScope: "remote_client",
      }),
    ).toBe("remote_client");
    expect(
      resolveEffectiveSettingsScope({
        activeNodeScope: "remote_notifier",
        localHostScope: null,
      }),
    ).toBe("remote_notifier");
  });

  test("Issue #361: 4 档密度无损对齐、zen 模式与阅读列宽归一化及 CSS 变量同步", () => {
    expect(settingsHelpers.CHAT_DISPLAY_DENSITIES.map((d) => d.id)).toEqual([
      "expanded",
      "all",
      "compact",
      "zen",
    ]);
    expect(normalizeChatDisplayMode("zen")).toBe("zen");
    expect(normalizeChatDisplayMode("compact")).toBe("compact");
    expect(normalizeChatDisplayMode("standard")).toBe("all");
    expect(normalizeChatDisplayMode("detailed")).toBe("expanded");
    expect(normalizeChatDisplayMode("unknown")).toBe("all");

    expect(DEFAULT_READING_WIDTH_PX).toBe(780);
    expect(READING_WIDTH_OPTIONS).toEqual([720, 780, 920]);
    expect(normalizeReadingWidthPx(720)).toBe(720);
    expect(normalizeReadingWidthPx("920")).toBe(920);
    expect(normalizeReadingWidthPx(640)).toBe(780);

    const mem = new Map<string, string>();
    const storage = {
      getItem: (k: string) => mem.get(k) ?? null,
      setItem: (k: string, v: string) => {
        mem.set(k, v);
      },
    };
    expect(loadPersistedReadingWidth(storage)).toBe(780);
    savePersistedReadingWidth(storage, 920);
    expect(loadPersistedReadingWidth(storage)).toBe(920);

    let appliedVar: string | null = null;
    applyReadingWidthCssVariable(
      {
        style: {
          setProperty: (name: string, value: string) => {
            if (name === "--aw-reading-max-width") {
              appliedVar = value;
            }
          },
        } as CSSStyleDeclaration,
      },
      720,
    );
    expect(appliedVar).toBe("720px");
  });

  test("Issue #361: CommandCenterModel 新增高频动作门控与跨节点/跨归档跳转筛选放宽", () => {
    const ownerFullItems = buildCommandCenterItems({
      grantedScope: "local_owner",
      platform: "tauri-windows",
      canCreateSession: true,
      canForkActiveSession: true,
      canToggleRightPanel: true,
      sessions: [],
      workspaceFiles: [],
    });
    expect(ownerFullItems.find((i) => i.id === "act:new")?.action).toEqual({
      kind: "new_session",
    });
    expect(ownerFullItems.find((i) => i.id === "act:fork")?.action).toEqual({
      kind: "fork_session",
    });
    const toggleRightItem = ownerFullItems.find((i) => i.id === "act:toggle-right");
    expect(toggleRightItem?.action).toEqual({ kind: "toggle_right_panel" });
    expect(toggleRightItem?.subtitle).toContain("Ctrl+J");
    expect(ownerFullItems.find((i) => i.id === "density:zen")?.action).toEqual({
      kind: "set_density",
      density: "zen",
    });

    // 不可写或不支持 Fork 时严格隐藏对应动作
    const gatedItems = buildCommandCenterItems({
      grantedScope: "local_admin",
      canCreateSession: false,
      canForkActiveSession: false,
      sessions: [],
      workspaceFiles: [],
    });
    expect(gatedItems.some((i) => i.id === "act:new")).toBe(false);
    expect(gatedItems.some((i) => i.id === "act:fork")).toBe(false);

    const notifierItems = buildCommandCenterItems({
      grantedScope: "remote_notifier",
      canCreateSession: true,
      canForkActiveSession: true,
      canToggleRightPanel: true,
      sessions: [],
      workspaceFiles: [],
    });
    expect(
      notifierItems.some(
        (i) => i.id === "act:new" || i.id === "act:fork" || i.id === "act:toggle-right",
      ),
    ).toBe(false);

    // 跨节点/跨归档跳转筛选联动
    expect(
      resolveJumpSessionSidebarFilter({
        currentStatusFilter: "archived",
        currentNodeScope: "local",
        targetNodeId: "remote-gpu-1",
        targetArchived: false,
      }),
    ).toEqual({
      statusFilter: "all",
      nodeScope: "all",
      changed: true,
    });

    expect(
      resolveJumpSessionSidebarFilter({
        currentStatusFilter: "all",
        currentNodeScope: "remote-gpu-1",
        targetNodeId: "local",
        targetArchived: true,
      }),
    ).toEqual({
      statusFilter: "archived",
      nodeScope: "all",
      changed: true,
    });

    expect(
      resolveJumpSessionSidebarFilter({
        currentStatusFilter: "all",
        currentNodeScope: "local",
        targetNodeId: "local",
        targetArchived: false,
      }),
    ).toEqual({
      statusFilter: "all",
      nodeScope: "local",
      changed: false,
    });

    // Activity Bar 视图模式跨归档联动
    expect(
      resolveJumpSessionViewMode({
        currentViewMode: "priority",
        preferredActiveViewMode: "priority",
        targetArchived: true,
      }),
    ).toBe("archived");
    expect(
      resolveJumpSessionViewMode({
        currentViewMode: "archived",
        preferredActiveViewMode: "priority",
        targetArchived: false,
      }),
    ).toBe("priority");
    expect(
      resolveJumpSessionViewMode({
        currentViewMode: "hierarchy",
        preferredActiveViewMode: "hierarchy",
        targetArchived: false,
      }),
    ).toBe("hierarchy");
  });

  test("#508 WHS-001 目录推荐值不转成显式配置", () => {
    for (const driverTrack of ["native", "standard_acp"] as const) {
      for (const defaultArgs of [[], ["acp"]]) {
        expect(settingsHelpers.buildCatalogAddPayload({
          harnessId: "sample", displayName: "Sample", driverTrack, defaultArgs,
          installed: false, integrated: false,
        })).toStrictEqual({
          harnessId: "sample", displayName: "Sample", enabled: true,
          customProgram: null, defaultPermissionMode: null,
        });
      }
    }
    for (const id of ["pi", "agy", "../bad"]) {
      expect(validateDeclarativeHarnessId(id, ["pi", "agy"]).ok).toBe(false);
    }
    expect(parseCustomArgsInput('--label "my agent" --stdio')).toEqual({
      ok: true, args: ["--label", "my agent", "--stdio"],
    });
  });

  test("#508 WHS-002 旧节点缺省字段与同轨不同来源", async () => {
    const mock = createMockWorkbenchTransport("local_owner");
    await mock.transport.handshake({
      protocolVersion: 1, productVersion: "0.1.0", clientKind: "local_workbench",
      features: ["cursor_stream", "sessions_summary"],
    });
    const { harnesses } = await mock.transport.sendCommand("list", "harness_config_list", {});
    const pi = harnesses.find((item) => item.harnessId === "pi")!;
    const legacy = { harnessId: "old", enabled: true, capabilities: {
      ...pi.capabilities, driverTrack: "unknown" as const,
    } };
    const fields = settingsHelpers.resolveHarnessConfigFields;
    const hidden = { isCustom: false, showArgsField: false, canRemove: false };
    expect(fields(legacy)).toEqual(hidden);
    expect(fields({ ...legacy, source: "unknown" })).toEqual(hidden);
    expect(fields({ ...legacy, source: null, customArgs: ["--stdio"] }))
      .toEqual({ ...hidden, showArgsField: true });
    expect(fields(harnesses.find((item) => item.harnessId === "codex")!)).toEqual(hidden);
    expect(fields({ ...pi, removable: true })).toEqual({ ...hidden, showArgsField: true });
    expect(fields({ ...legacy, capabilities: pi.capabilities })).toEqual({
      ...hidden, showArgsField: true,
    });
    for (const removable of [true, false]) {
      expect(fields({ ...pi, source: "declarative_acp", removable })).toEqual({
        isCustom: true, showArgsField: true, canRemove: removable,
      });
    }
    expect(fields({ ...legacy, source: "declarative_acp" })).toEqual({
      isCustom: true, showArgsField: true, canRemove: false,
    });
  });

  test("Issue #427 (D1/D9): 环境重载本机隔离策略、声明式集成校验与 mock 端到端指令", async () => {
    expect(
      resolveHarnessEnvReloadPolicy({ grantedScope: "local_owner", targetNodeKind: "local" }),
    ).toEqual({ allowed: true, reason: null });
    expect(
      resolveHarnessEnvReloadPolicy({ grantedScope: "local_admin", targetNodeKind: "local" }),
    ).toEqual({ allowed: true, reason: null });
    expect(
      resolveHarnessEnvReloadPolicy({ grantedScope: "local_owner", targetNodeKind: "remote" }),
    ).toEqual({ allowed: false, reason: "仅支持在本机节点重载环境" });
    expect(
      resolveHarnessEnvReloadPolicy({ grantedScope: "remote_client", targetNodeKind: "local" }),
    ).toEqual({ allowed: false, reason: "仅支持在本机节点重载环境" });

    expect(validateDeclarativeHarnessId("custom-acp", ["codex"]).ok).toBe(true);
    expect(validateDeclarativeHarnessId("codex", ["codex"]).ok).toBe(false);
    expect(validateDeclarativeHarnessId("bad id;rm", []).ok).toBe(false);
    expect(validateDeclarativeHarnessId("../hack", []).ok).toBe(false);

    expect(parseCustomArgsInput('--acp --label "my agent"')).toEqual({
      ok: true,
      args: ["--acp", "--label", "my agent"],
    });
    expect(parseCustomArgsInput('unclosed "quote').ok).toBe(false);
    expect(parseCustomArgsInput("bad\nline").ok).toBe(false);

    const summary = formatHarnessReloadSummary({
      envRevision: 3,
      pathEntriesCount: 18,
      reloadedHarnessIds: ["codex", "pi"],
      reloadedAtMs: 1_765_000_000_000,
    });
    expect(summary).toContain("修订 #3");
    expect(summary).toContain("18 项系统路径");
    expect(summary).toContain("2 个驱动");
    expect(summary).not.toMatch(/PATH=|TOKEN|SECRET/i);

    const mock = createMockWorkbenchTransport("local_owner", { multinode: true });
    await mock.transport.handshake({
      protocolVersion: 1,
      productVersion: "0.1.0",
      clientKind: "local_workbench",
      features: ["cursor_stream", "sessions_summary"],
    });

    const list1 = await mock.transport.sendCommand("r1", "harness_config_list", {});
    expect(list1.availableCatalog?.some((c) => c.harnessId === "claude-code" && !c.integrated)).toBe(
      true,
    );

    const added = await mock.transport.sendCommand("r2", "harness_config_update", {
      harnessId: "my-agent",
      enabled: true,
      customProgram: null,
      defaultPermissionMode: null,
      displayName: "My Agent",
      customArgs: ["--acp"],
      source: "declarative_acp",
    });
    expect(added.removable).toBe(true);
    expect(added.source).toBe("declarative_acp");

    const reloadRes = await mock.transport.sendCommand("r3", "harness_reload_env", {});
    expect(reloadRes.envRevision).toBeGreaterThanOrEqual(2);
    expect(reloadRes.reloadedHarnessIds).toContain("my-agent");

    const removed = await mock.transport.sendCommand("r4", "harness_config_remove", {
      harnessId: "my-agent",
    });
    expect(removed.removed).toBe(true);

    // 切换驱动启停开关仅提交已保存配置，绝不携带未保存草稿
    const togglePayload = buildHarnessToggleUpdatePayload({
      harnessId: "codex",
      enabled: true,
      customProgram: "/usr/local/bin/codex-saved",
      detectedProgram: "/usr/bin/codex",
      defaultPermissionMode: "read-only",
      capabilities: {
        driverTrack: "native",
        supportsEffort: true,
        supportedEfforts: ["low", "medium", "high"],
        supportsSteer: true,
        supportsFork: true,
        supportsRevert: true,
        supportsReview: true,
        supportsStructuredDiff: true,
        supportsUsageTelemetry: true,
        supportsInteractiveApproval: true,
        supportsElicitation: true,
        supportsNativeResume: true,
        supportsExternalSessions: true,
        supportsExternalPreview: true,
        supportsImageAttachments: true,
        models: ["gpt-5-codex"],
        defaultModel: "gpt-5-codex",
        permissionModes: [
          { id: "read-only", label: "只读", description: null, dangerous: false },
          { id: "workspace-write", label: "工作区写入", description: null, dangerous: false },
        ],
        defaultPermissionMode: "workspace-write",
        optionDescriptors: [],
      },
    });
    expect(togglePayload).toEqual({
      harnessId: "codex",
      enabled: false,
      customProgram: "/usr/local/bin/codex-saved",
      defaultPermissionMode: "read-only",
    });
  });
});
