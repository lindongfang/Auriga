import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import type { HarnessCapabilities, SessionTimelineState, TimelineGenerationToken } from "@auriga/contract-client";
import {
  FORBIDDEN_HTML_SINKS,
  FORBIDDEN_NATIVE_SELECT,
  findViolations,
  isDesktopPreviewOrMockFixture,
  listSourceFiles,
  stripJsComments,
} from "../support/source-scan.mjs";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";
import { MAX_EPHEMERAL_BLOB_BYTES } from "../../apps/desktop-workbench/src/workbench/platform-port.js";
import {
  buildOutboundPromptPayload,
  canonicalHarnessLabel,
  composerFileAccept,
  computePlanBarSummary,
  detectAtMentionTrigger,
  extractInlineHandTypedRefs,
  extractLatestPlanChecklist,
  filterEligibleAtFiles,
  formatByteSize,
  formatEffortMeta,
  hasComposerPayload,
  isBinaryWorkspaceFile,
  isImageAttachmentFile,
  mergeMentionChips,
  middleTruncateWorkspacePath,
  parseWorkspaceRefSpec,
  resolveCapabilityGateState,
  resolveComposerActionState,
  resolveComposerLockState,
  resolveEnterSubmitMode,
  resolvePlanBarHeading,
  resolveTopDisconnectBannerState,
  stripAtQueryOnSelect,
  validateAttachmentFile,
  type WorkspaceFileCandidate,
} from "../../apps/desktop-workbench/src/workbench/composer/composer-model.js";
import {
  FALLBACK_EMPTY_HARNESS_CAPABILITIES,
  formatHarnessDisplayName,
  selectFirstEnabledHarnessId,
} from "../../apps/desktop-workbench/src/components/harness-presentation.js";

const APP_ROOT = join(
  dirname(fileURLToPath(import.meta.url)),
  "../../apps/desktop-workbench",
);

function stripCssComments(css: string): string {
  return css.replace(/\/\*[\s\S]*?\*\//g, "");
}

function makeCaps(overrides: Partial<HarnessCapabilities> = {}): HarnessCapabilities {
  return {
    driverTrack: "native",
    supportsEffort: true,
    supportedEfforts: ["low", "medium", "high", "xhigh"],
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
    models: ["gpt-5-codex", "o3"],
    defaultModel: "gpt-5-codex",
    permissionModes: [
      { id: "read-only", label: "只读探索", description: "仅读取", dangerous: false },
      { id: "danger-full-access", label: "完全放行", description: "高危放行", dangerous: true },
    ],
    defaultPermissionMode: "read-only",
    optionDescriptors: [],
    ...overrides,
  };
}

describe("F-05 源码/样式静态隔离与合规扫描", () => {
  it("composer.css 剥离注释后零硬编码 #hex、零 backdrop-filter 与 -webkit-backdrop-filter，且 .awc-wrapper 绑定 --aw-reading-max-width", () => {
    const cssPath = join(APP_ROOT, "src/styles/composer.css");
    expect(existsSync(cssPath)).toBe(true);
    const cleaned = stripCssComments(readFileSync(cssPath, "utf8"));
    expect(cleaned).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(cleaned.toLowerCase()).not.toContain("backdrop-filter");
    expect(cleaned.toLowerCase()).not.toContain("-webkit-backdrop-filter");
    expect(cleaned).toContain("var(--aw-reading-max-width, 780px)");
  });

  it("src/workbench/composer/ 已物理删除 prewarm-controller 且零残留引用，零原生 <select>、零 innerHTML，app.tsx 挂载 ?composer-preview=1", () => {
    const dir = join(APP_ROOT, "src/workbench/composer");
    expect(existsSync(join(dir, "prewarm-controller.ts"))).toBe(false);
    const files = readdirSync(dir).filter((f) => f.endsWith(".ts") || f.endsWith(".tsx"));
    expect(files.length).toBeGreaterThanOrEqual(8);
    for (const file of files) {
      const raw = readFileSync(join(dir, file), "utf8");
      expect(findViolations(raw, FORBIDDEN_NATIVE_SELECT, file)).toEqual([]);
      expect(findViolations(raw, FORBIDDEN_HTML_SINKS, file)).toEqual([]);
      expect(raw).not.toContain("prewarm-controller");
      expect(raw).not.toContain("createComposerPrewarmController");
      expect(raw).not.toContain("onPrewarm");
      expect(raw).not.toContain("session_prewarm");
    }
    const appSource = readFileSync(join(APP_ROOT, "src/app.tsx"), "utf8");
    expect(appSource).toContain('params?.get("composer-preview") === "1"');
    expect(appSource).toContain('params?.get("shell-preview") === "1"');
    expect(appSource).toContain('params?.get("smoke") === "1"');
  });
});

describe("WKBN-036: HarnessCapabilities 显隐门控与 PlanChecklist 状态提取", () => {
  it("按能力矩阵精确控制模型、推理强度、高危权限档与未知档位保真", () => {
    const codex = resolveCapabilityGateState(makeCaps(), null, undefined, "danger-full-access");
    expect(codex.showModelSelector).toBe(true);
    expect(codex.showEffortSelector).toBe(true);
    expect(codex.showPermissionSelector).toBe(true);
    expect(codex.supportsSteer).toBe(true);
    expect(codex.supportsFork).toBe(true);
    expect(codex.effectiveModel).toBe("gpt-5-codex");
    // 未主动选择推理强度时一律返回 null，严禁隐式回填 "medium"
    expect(codex.effectiveEffort).toBeNull();
    expect(codex.effectivePermissionMode?.dangerous).toBe(true);

    const explicitEffort = resolveCapabilityGateState(makeCaps(), null, "high", undefined);
    expect(explicitEffort.effectiveEffort).toBe("high");

    // D3: 未出现在静态 models 列表中的真实观测模型名必须如实保留展示
    const observedCustomModel = resolveCapabilityGateState(
      makeCaps({ models: ["gpt-5-codex", "o3"], defaultModel: "gpt-5-codex" }),
      "custom-proxy/deepseek-r1",
    );
    expect(observedCustomModel.showModelSelector).toBe(true);
    expect(observedCustomModel.effectiveModel).toBe("custom-proxy/deepseek-r1");

    const observedWithEmptyList = resolveCapabilityGateState(
      makeCaps({ models: [], defaultModel: null }),
      "remote-observed-v1",
    );
    expect(observedWithEmptyList.showModelSelector).toBe(true);
    expect(observedWithEmptyList.effectiveModel).toBe("remote-observed-v1");

    const agy = resolveCapabilityGateState(
      makeCaps({
        driverTrack: "standard_acp",
        supportedEfforts: ["low", "medium", "high"],
        supportsSteer: false,
        supportsFork: false,
        models: ["gemini-2.5-pro"],
        defaultModel: "gemini-2.5-pro",
      }),
    );
    expect(agy.showEffortSelector).toBe(true);
    expect(agy.supportsSteer).toBe(false);
    expect(agy.supportsFork).toBe(false);

    const noEffort = resolveCapabilityGateState(
      makeCaps({ supportsEffort: false, supportedEfforts: [] }),
    );
    expect(noEffort.showEffortSelector).toBe(false);
    expect(noEffort.effectiveEffort).toBeNull();

    const pi = resolveCapabilityGateState(
      makeCaps({
        driverTrack: "standard_acp",
        supportsEffort: false,
        supportedEfforts: [],
        permissionModes: [],
        defaultPermissionMode: null,
        models: ["claude-sonnet-4"],
        defaultModel: "claude-sonnet-4",
      }),
    );
    expect(pi.showModelSelector).toBe(true);
    expect(pi.showEffortSelector).toBe(false);
    expect(pi.showPermissionSelector).toBe(false);
    expect(pi.effectivePermissionMode).toBeNull();

    expect(canonicalHarnessLabel("agy")).toBe("Antigravity");
    expect(canonicalHarnessLabel("codex")).toBe("Codex");
    expect(canonicalHarnessLabel("pi")).toBe("Pi");
    expect(formatEffortMeta("custom-turbo").label).toBe("custom-turbo");
  });

  it("PlanChecklist 逆序提取最新清单并在全部完成且回合结束后自动隐藏", () => {
    const timeline: SessionTimelineState = {
      nodeId: "n1",
      sessionId: "s1",
      generation: "gen-1" as TimelineGenerationToken,
      lastEventSeq: 10,
      hasWriteGap: false,
      mainNextCursorTurn: null,
      subagentIndex: [],
      subagentTimelines: {},
      mainItems: [
        {
          itemKey: "plan-1",
          anchorSeq: 1,
          lastItemEventSeq: 1,
          turnIndex: 1,
          kind: "plan_checklist",
          isComplete: true,
          text: "",
          subagentSessionId: null,
          delegation: null,
          approvalCard: null,
          promptStatus: null,
          fileDiff: null,
          turnUsage: null,
          compactedAtMs: null,
          createdAtMs: null,
          payloadRawBytes: null,
          elicitationCard: null,
          planChecklist: {
            title: "旧任务",
            items: [{ id: "1", text: "旧步骤", status: "completed" }],
          },
        },
        {
          itemKey: "plan-2",
          anchorSeq: 2,
          lastItemEventSeq: 2,
          turnIndex: 2,
          kind: "plan_checklist",
          isComplete: true,
          text: "",
          subagentSessionId: null,
          delegation: null,
          approvalCard: null,
          promptStatus: null,
          fileDiff: null,
          turnUsage: null,
          compactedAtMs: null,
          createdAtMs: null,
          payloadRawBytes: null,
          elicitationCard: null,
          planChecklist: {
            title: "新任务",
            items: [
              { id: "a", text: "步骤 A", status: "completed" },
              { id: "b", text: "步骤 B", status: "completed" },
            ],
          },
        },
      ],
    };

    const latest = extractLatestPlanChecklist(timeline);
    expect(latest?.title).toBe("新任务");

    const activeSummary = computePlanBarSummary(latest, true);
    expect(activeSummary.completed).toBe(2);
    expect(activeSummary.total).toBe(2);
    expect(activeSummary.allCompleted).toBe(true);
    expect(activeSummary.shouldHide).toBe(false);

    const idleCompletedSummary = computePlanBarSummary(latest, false);
    expect(idleCompletedSummary.shouldHide).toBe(true);

    expect(computePlanBarSummary(null, true).shouldHide).toBe(true);
  });
});

describe("WKBN-037: @工作区引用、16 MiB 校验、载荷构造与动作按钮状态机", () => {
  const sampleFiles: WorkspaceFileCandidate[] = [
    { path: "packages/a/index.ts", changeKind: "modified", additions: 5, deletions: 1 },
    { path: "packages/b/index.ts", changeKind: "added", additions: 10, deletions: 0 },
    { path: "src/app.ts", changeKind: null },
    { path: "assets/logo.png", changeKind: "added" },
    { path: "data/blob.custom", changeKind: null, isBinary: true },
    { path: "docs/old.md", changeKind: "deleted", additions: 0, deletions: 20 },
  ];

  it("强过滤二进制（显式 isBinary + 扩展名）与 deleted 已删文件，并支持路径与文件名匹配", () => {
    expect(isBinaryWorkspaceFile({ path: "assets/logo.png" })).toBe(true);
    expect(isBinaryWorkspaceFile({ path: "data/blob.custom", isBinary: true })).toBe(true);
    expect(isBinaryWorkspaceFile({ path: "src/app.ts" })).toBe(false);

    const eligible = filterEligibleAtFiles(sampleFiles);
    expect(eligible.map((f) => f.path)).toEqual([
      "packages/a/index.ts",
      "packages/b/index.ts",
      "src/app.ts",
    ]);

    const byIndex = filterEligibleAtFiles(sampleFiles, "INDEX");
    expect(byIndex.map((f) => f.path)).toEqual([
      "packages/a/index.ts",
      "packages/b/index.ts",
    ]);
  });

  it("支持 @ 触发检测、选中剥离、手打 @path:L1-L5 提取、路径穿越拒绝与 Monorepo 同名歧义保留", () => {
    expect(detectAtMentionTrigger("查看 @src/ap", 11)).toEqual({ startPos: 3, query: "src/ap" });
    expect(detectAtMentionTrigger("email@host.com", 14)).toBeNull();

    const stripped = stripAtQueryOnSelect("查看 @src/ap 代码", 10, 10);
    expect(stripped.nextText).toBe("查看 @src/ap 代码");

    const strippedActual = stripAtQueryOnSelect("查看 @src/ap 代码", 3, 10);
    expect(strippedActual.nextText).toBe("查看 代码");
    expect(strippedActual.nextCursorPos).toBe(3);

    expect(parseWorkspaceRefSpec("../secret.txt")).toBeNull();
    expect(parseWorkspaceRefSpec("/etc/passwd")).toBeNull();
    expect(parseWorkspaceRefSpec("src\\app.ts:12-20")?.canonical).toBe("src/app.ts:L12-L20");

    const eligible = filterEligibleAtFiles(sampleFiles);
    // 唯一文件（精确路径带行号 & 唯一裸文件名）应提取芯片，同时完整保留句中 @path 语序、换行与代码缩进
    const multilineCode = [
      "请检查 @src/app.ts:L1-L5 与歧义 @index.ts 还有 @../escape.ts",
      "```ts",
      "@Component({ selector: 'app-root' })",
      "  const mail = 'user@example.com';",
      "```",
    ].join("\n");
    const extracted = extractInlineHandTypedRefs(multilineCode, eligible);
    expect(extracted.extractedChips.map((c) => c.path)).toEqual(["src/app.ts:L1-L5"]);
    expect(extracted.cleanedText).toBe(multilineCode);

    // 显式完整相对路径命中其中一个 Monorepo 包时精确提取且不改写原句
    const exactRepo = extractInlineHandTypedRefs("修复 @packages/b/index.ts:L3", eligible);
    expect(exactRepo.extractedChips.map((c) => c.path)).toEqual(["packages/b/index.ts:L3"]);
    expect(exactRepo.cleanedText).toBe("修复 @packages/b/index.ts:L3");

    expect(middleTruncateWorkspacePath("clients/apps/desktop-workbench/src/app.ts", 28)).toContain(
      "...",
    );

    const merged = mergeMentionChips(
      [{ path: "src/app.ts:L1-L5" }],
      [{ path: "src/app.ts:L1-L5" }, { path: "packages/a/index.ts" }],
    );
    expect(merged.map((m) => m.path)).toEqual(["src/app.ts:L1-L5", "packages/a/index.ts"]);
  });

  it("强制执行 16 MiB 单文件硬上限校验，并支持纯芯片/纯图片无正文构造合法载荷", () => {
    expect(validateAttachmentFile({ name: "empty.png", size: 0 }).ok).toBe(false);
    expect(validateAttachmentFile({ name: "exact.png", size: MAX_EPHEMERAL_BLOB_BYTES }).ok).toBe(
      true,
    );
    const over = validateAttachmentFile({
      name: "huge.bin",
      size: MAX_EPHEMERAL_BLOB_BYTES + 1,
    });
    expect(over.ok).toBe(false);
    if (!over.ok) {
      expect(over.message).toContain("16 MiB");
    }
    expect(formatByteSize(512)).toBe("512 B");
    expect(formatByteSize(2048)).toBe("2 KB");
    expect(formatByteSize(2 * 1024 * 1024)).toBe("2.00 MiB");

    expect(hasComposerPayload("   ", [], [])).toBe(false);
    expect(hasComposerPayload("", [{ path: "src/app.ts" }], [])).toBe(true);
    expect(
      hasComposerPayload("", [], [{ blobId: "b1", name: "a.png", mediaType: "image/png", byteLen: 100 }]),
    ).toBe(true);

    const chipOnly = buildOutboundPromptPayload({
      cleanedText: "",
      mentions: [{ path: "src/app.ts:L1-L5" }],
      attachments: [],
    });
    expect(chipOnly.text).toBe("[引用工作区文件: @src/app.ts:L1-L5]");
    expect(chipOnly.attachmentBlobIds).toEqual([]);

    const imageOnly = buildOutboundPromptPayload({
      cleanedText: "",
      mentions: [],
      attachments: [{ blobId: "blob-1", name: "shot.png", mediaType: "image/png", byteLen: 1024 }],
    });
    expect(imageOnly.text).toBe("");
    expect(imageOnly.attachmentBlobIds).toEqual(["blob-1"]);

    const externalImageOnly = buildOutboundPromptPayload({
      cleanedText: "",
      mentions: [],
      attachments: [{ blobId: "blob-1", name: "shot.png", mediaType: "image/png", byteLen: 1024 }],
      requireNonEmptyText: true,
    });
    expect(externalImageOnly.text).toContain("shot.png");
    expect(externalImageOnly.attachmentBlobIds).toEqual(["blob-1"]);
  });

  it("动态动作按钮状态机与快捷键语义精确匹配各生命周期", () => {
    expect(
      resolveComposerActionState({
        archived: true,
        nodeConnected: true,
        canWrite: true,
        activeTurn: false,
        blockedOnUser: false,
        isExternalPreview: false,
        hasDraft: false,
        supportsSteer: true,
      }).mode,
    ).toBe("archived");

    expect(
      resolveComposerActionState({
        archived: false,
        nodeConnected: false,
        canWrite: true,
        activeTurn: true,
        blockedOnUser: false,
        isExternalPreview: false,
        hasDraft: true,
        supportsSteer: true,
      }).mode,
    ).toBe("offline");

    const blockedNoDraft = resolveComposerActionState({
      archived: false,
      nodeConnected: true,
      canWrite: true,
      activeTurn: true,
      blockedOnUser: true,
      isExternalPreview: false,
      hasDraft: false,
      supportsSteer: true,
    });
    expect(blockedNoDraft.mode).toBe("active_stop_only");
    expect(blockedNoDraft.stopLabel).toBe("取消本轮");

    const activeSteer = resolveComposerActionState({
      archived: false,
      nodeConnected: true,
      canWrite: true,
      activeTurn: true,
      blockedOnUser: false,
      isExternalPreview: false,
      hasDraft: true,
      supportsSteer: true,
    });
    expect(activeSteer.mode).toBe("active_with_draft");
    expect(activeSteer.canSteer).toBe(true);

    const activeNoSteer = resolveComposerActionState({
      archived: false,
      nodeConnected: true,
      canWrite: true,
      activeTurn: true,
      blockedOnUser: false,
      isExternalPreview: false,
      hasDraft: true,
      supportsSteer: false,
    });
    expect(activeNoSteer.canSteer).toBe(false);

    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: false,
        shiftKey: true,
        activeTurn: false,
        supportsSteer: true,
      }),
    ).toBe("newline");
    expect(
      resolveEnterSubmitMode({
        metaKey: true,
        ctrlKey: false,
        shiftKey: false,
        activeTurn: true,
        supportsSteer: true,
      }),
    ).toBe("steer");
    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: true,
        shiftKey: false,
        activeTurn: true,
        supportsSteer: false,
      }),
    ).toBe("queue");
    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: false,
        shiftKey: false,
        activeTurn: false,
        supportsSteer: false,
      }),
    ).toBe("send");

    // Issue #396: 存在待决门禁且后台未运行时，有草稿也仅显示「取消本轮」，Enter / Ctrl+Enter 均拦截
    const blockedWithDraft = resolveComposerActionState({
      archived: false,
      nodeConnected: true,
      canWrite: true,
      activeTurn: true,
      blockedOnUser: true,
      isRunning: false,
      isExternalPreview: false,
      hasDraft: true,
      supportsSteer: true,
    });
    expect(blockedWithDraft.mode).toBe("active_stop_only");
    expect(blockedWithDraft.stopLabel).toBe("取消本轮");
    expect(blockedWithDraft.canSteer).toBe(false);
    expect(blockedWithDraft.canSubmit).toBe(false);

    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: false,
        shiftKey: false,
        activeTurn: true,
        supportsSteer: true,
        isRunning: false,
        blockedOnUser: true,
      }),
    ).toBe("blocked");
    expect(
      resolveEnterSubmitMode({
        metaKey: true,
        ctrlKey: true,
        shiftKey: false,
        activeTurn: true,
        supportsSteer: true,
        isRunning: false,
        blockedOnUser: true,
      }),
    ).toBe("blocked");
    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: false,
        shiftKey: true,
        activeTurn: true,
        supportsSteer: true,
        isRunning: false,
        blockedOnUser: true,
      }),
    ).toBe("newline");

    // 后台模型处于运行态且伴随待审批时，仍允许入队与转向纠偏
    const runningWithApproval = resolveComposerActionState({
      archived: false,
      nodeConnected: true,
      canWrite: true,
      activeTurn: true,
      blockedOnUser: true,
      isRunning: true,
      isExternalPreview: false,
      hasDraft: true,
      supportsSteer: true,
    });
    expect(runningWithApproval.mode).toBe("active_with_draft");
    expect(runningWithApproval.canSteer).toBe(true);
    expect(runningWithApproval.canSubmit).toBe(true);
    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: false,
        shiftKey: false,
        activeTurn: true,
        supportsSteer: true,
        isRunning: true,
        blockedOnUser: true,
      }),
    ).toBe("queue");
    expect(
      resolveEnterSubmitMode({
        metaKey: false,
        ctrlKey: true,
        shiftKey: false,
        activeTurn: true,
        supportsSteer: true,
        isRunning: true,
        blockedOnUser: true,
      }),
    ).toBe("steer");
  });

  it("resolveComposerLockState 按 archived > offline > readonly 优先级精确锁定全场景", () => {
    expect(
      resolveComposerLockState({ archived: false, nodeConnected: true, canWrite: true }),
    ).toEqual({ isLocked: false, reason: null });

    expect(
      resolveComposerLockState({ archived: false, nodeConnected: true, canWrite: false }),
    ).toEqual({ isLocked: true, reason: "readonly" });

    expect(
      resolveComposerLockState({ archived: false, nodeConnected: false, canWrite: true }),
    ).toEqual({ isLocked: true, reason: "offline" });

    expect(
      resolveComposerLockState({ archived: false, nodeConnected: false, canWrite: false }),
    ).toEqual({ isLocked: true, reason: "offline" });

    expect(
      resolveComposerLockState({ archived: true, nodeConnected: false, canWrite: false }),
    ).toEqual({ isLocked: true, reason: "archived" });
  });

  it("resolveTopDisconnectBannerState 精准去重激活节点断连横幅并保留后台/空画布兜底", () => {
    // 激活会话已内嵌渲染本机宿主断连条 -> 顶部 host-disconnect-banner 收敛不重复渲染
    expect(
      resolveTopDisconnectBannerState({
        localNodeId: "local-host",
        localConnected: false,
        localDisconnectReason: "pipe_broken",
        activeNodeId: "local-host",
        activeNodeKind: "local",
        activeNodeStatus: "disconnected",
        composerOfflineBannerNodeId: "local-host",
      }),
    ).toEqual({
      showLocalHostDisconnectBanner: false,
      showActiveRemoteDisconnectBanner: false,
    });

    // 激活会话已内嵌渲染远程节点断连条 -> 顶部 remote-disconnect-banner 收敛不重复渲染
    expect(
      resolveTopDisconnectBannerState({
        localNodeId: "local-host",
        localConnected: true,
        localDisconnectReason: null,
        activeNodeId: "remote-1",
        activeNodeKind: "remote",
        activeNodeStatus: "disconnected",
        composerOfflineBannerNodeId: "remote-1",
      }),
    ).toEqual({
      showLocalHostDisconnectBanner: false,
      showActiveRemoteDisconnectBanner: false,
    });

    // 正在浏览远程节点时后台本机宿主异常断开 -> 顶部保留 host-disconnect-banner 兜底
    expect(
      resolveTopDisconnectBannerState({
        localNodeId: "local-host",
        localConnected: false,
        localDisconnectReason: "daemon_crashed",
        activeNodeId: "remote-1",
        activeNodeKind: "remote",
        activeNodeStatus: "connected",
        composerOfflineBannerNodeId: null,
      }),
    ).toEqual({
      showLocalHostDisconnectBanner: true,
      showActiveRemoteDisconnectBanner: false,
    });

    // 无选中会话或空画布时（composerOfflineBannerNodeId === null）-> 顶部保留兜底横幅
    expect(
      resolveTopDisconnectBannerState({
        localNodeId: "local-host",
        localConnected: false,
        localDisconnectReason: "pipe_broken",
        activeNodeId: "local-host",
        activeNodeKind: "local",
        activeNodeStatus: "disconnected",
        composerOfflineBannerNodeId: null,
      }),
    ).toEqual({
      showLocalHostDisconnectBanner: true,
      showActiveRemoteDisconnectBanner: false,
    });
    expect(
      resolveTopDisconnectBannerState({
        localNodeId: null,
        localConnected: false,
        localDisconnectReason: null,
        activeNodeId: "remote-1",
        activeNodeKind: "remote",
        activeNodeStatus: "disconnected",
        composerOfflineBannerNodeId: null,
      }),
    ).toEqual({
      showLocalHostDisconnectBanner: false,
      showActiveRemoteDisconnectBanner: true,
    });

    // 全部在线时均不显示
    expect(
      resolveTopDisconnectBannerState({
        localNodeId: "local-host",
        localConnected: true,
        localDisconnectReason: null,
        activeNodeId: "local-host",
        activeNodeKind: "local",
        activeNodeStatus: "connected",
        composerOfflineBannerNodeId: null,
      }),
    ).toEqual({
      showLocalHostDisconnectBanner: false,
      showActiveRemoteDisconnectBanner: false,
    });
  });

  it("resolvePlanBarHeading 将默认占位标题精简为任务清单并仅对非默认标题保留副标题", () => {
    expect(resolvePlanBarHeading(null)).toEqual({ title: "任务清单", subtitle: null });
    expect(resolvePlanBarHeading("   ")).toEqual({ title: "任务清单", subtitle: null });
    expect(resolvePlanBarHeading("任务清单")).toEqual({ title: "任务清单", subtitle: null });
    expect(resolvePlanBarHeading("本轮任务清单")).toEqual({ title: "任务清单", subtitle: null });
    expect(resolvePlanBarHeading("本轮任务规划清单")).toEqual({
      title: "任务清单",
      subtitle: null,
    });
    expect(resolvePlanBarHeading("重构会话状态机")).toEqual({
      title: "任务清单",
      subtitle: "重构会话状态机",
    });
  });

  it("WKBN-048: supportsImageAttachments 动态剔除 image/* 并拦截图片附件同时放行文档附件", () => {
    expect(composerFileAccept(true)).toContain("image/*");
    expect(composerFileAccept(true)).toContain(".txt");
    expect(composerFileAccept(false)).not.toContain("image/*");
    expect(composerFileAccept(false)).toContain(".txt");
    expect(composerFileAccept(false)).toContain(".md");

    expect(isImageAttachmentFile({ name: "shot.png", type: "image/png" })).toBe(true);
    expect(isImageAttachmentFile({ name: "photo.JPG", type: "" })).toBe(true);
    expect(isImageAttachmentFile({ name: "notes.txt", type: "text/plain" })).toBe(false);

    const noImgCaps = makeCaps({ supportsImageAttachments: false });
    const imgCaps = makeCaps({ supportsImageAttachments: true });

    const imgRejected = validateAttachmentFile(
      { name: "diagram.png", size: 128, type: "image/png" },
      MAX_EPHEMERAL_BLOB_BYTES,
      noImgCaps,
    );
    expect(imgRejected.ok).toBe(false);
    if (!imgRejected.ok) {
      expect(imgRejected.message).toContain("不支持图片");
    }

    const txtAllowed = validateAttachmentFile(
      { name: "notes.txt", size: 128, type: "text/plain" },
      MAX_EPHEMERAL_BLOB_BYTES,
      noImgCaps,
    );
    expect(txtAllowed).toEqual({ ok: true });

    const imgAllowed = validateAttachmentFile(
      { name: "diagram.png", size: 128, type: "image/png" },
      MAX_EPHEMERAL_BLOB_BYTES,
      imgCaps,
    );
    expect(imgAllowed).toEqual({ ok: true });
  });

  it("WKBN-050: 共享驱动展示助手、保守零能力回退与全非图标业务源码彻底清除 codex 硬编码特判", () => {
    // 1. FALLBACK_EMPTY_HARNESS_CAPABILITIES 全部 7 项新增边界字段保守闭合为 false / []
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.supportsInteractiveApproval).toBe(false);
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.supportsElicitation).toBe(false);
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.supportsNativeResume).toBe(false);
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.supportsExternalSessions).toBe(false);
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.supportsExternalPreview).toBe(false);
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.supportsImageAttachments).toBe(false);
    expect(FALLBACK_EMPTY_HARNESS_CAPABILITIES.optionDescriptors).toEqual([]);

    // 2. Mock 预设与展示辅助函数对齐自定义驱动（zero-codex 模式）
    const mockCustom = createMockWorkbenchTransport("local_owner", { customDriversOnly: true });
    expect(mockCustom.transport).toBeDefined();

    expect(
      formatHarnessDisplayName("custom-acp-cli", { displayName: "Custom ACP" }),
    ).toBe("Custom ACP");
    expect(formatHarnessDisplayName("custom-acp-cli")).toBe("custom-acp-cli");
    expect(formatHarnessDisplayName("", { emptyFallback: "助手" })).toBe("助手");

    expect(
      selectFirstEnabledHarnessId([
        { harnessId: "disabled-first", enabled: false },
        { harnessId: "claude-acp", enabled: true },
        { harnessId: "custom-agent", enabled: true },
      ]),
    ).toBe("claude-acp");

    // 3. 递归扫描 clients/apps/desktop-workbench/src/ 全部生产源文件，仅豁免品牌图标表、官方只读 metadata 字典与注释/测试夹具
    const srcRoot = join(APP_ROOT, "src");
    const prodFiles = listSourceFiles(srcRoot);
    expect(prodFiles.length).toBeGreaterThan(25);

    const leakedCodexRefs: string[] = [];
    for (const fullPath of prodFiles) {
      const rel = relative(APP_ROOT, fullPath).split(sep).join("/");
      if (isDesktopPreviewOrMockFixture(fullPath)) continue;
      if (rel === "src/components/ui/icon-paths.ts") continue;

      let code = stripJsComments(readFileSync(fullPath, "utf8"));
      if (rel === "src/components/harness-presentation.ts") {
        code = code.replace(
          /const CANONICAL_HARNESS_LABELS[\s\S]*?\n\};\r?\n?/,
          "",
        );
      } else if (rel === "src/workbench/settings/settings-helpers.ts") {
        code = code.replace(
          /export const OFFICIAL_HARNESS_INSTALL_HINTS[\s\S]*?\n\};\r?\n?/,
          "",
        );
      }

      const lines = code.split(/\r?\n/);
      lines.forEach((lineText, idx) => {
        if (/codex/i.test(lineText)) {
          leakedCodexRefs.push(`${rel}:${idx + 1}: ${lineText.trim()}`);
        }
      });
    }
    expect(
      leakedCodexRefs,
      `生产非图标源码禁止残留任何 Codex 硬编码特判或默认假定：\n${leakedCodexRefs.join("\n")}`,
    ).toEqual([]);
  });
});
