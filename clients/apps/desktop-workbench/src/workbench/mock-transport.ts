/**
 * 独立高保真内存模拟传输驱动（非 Tauri 浏览器预览 & Playwright 双内核端到端验收专用）。
 *
 * 直接基于 `@auriga/contract-client` 的 `FrameSessionTransport` + `RawFrameChannel` 运行，
 * 确保控制帧格式、并发 `Command`、单调 `Watch`、`CursorStream` 增量与 `SessionActor` 语义一致。
 */

import {
  FrameSessionTransport,
  PROTOCOL_VERSION,
  WORKSPACE_READ_FILE_INLINE_MAX_BYTES,
  WORKSPACE_READ_FILE_MAX_BYTES,
  type AccessScope,
  type ApprovalCardPayload,
  type ClientFrame,
  type CommandAction,
  type CommandPayload,
  type CommandResponse,
  type ElicitationCardPayload,
  type ExternalNativeSessionSummary,
  type ExternalPreviewItem,
  type FileDiffPayload,
  type HarnessCapabilities,
  type HistoryDetailParams,
  type HistoryDetailResult,
  type HarnessCatalogEntry,
  type HarnessDoctorEntry,
  type HarnessIntegrationSource,
  type HarnessRuntimeConfigItem,
  type HostCreateDirectoryResult,
  type HostDirectoryEntryWire,
  type HostListDirectoriesResult,
  type PairedDeviceSummary,
  type PendingPairingRequestSummary,
  type PlanChecklistPayload,
  type RawFrameChannel,
  type RemoteGatewayStatusResult,
  type RemoteTlsProvisioningModeWire,
  type ServerFrame,
  type SessionSummary,
  type StorageCompactColdResult,
  type StorageStatsResult,
  type SubagentIndexEntry,
  type TimelineDelta,
  type TimelineGenerationToken,
  type TimelineHistoryItem,
  type TurnIdleWarningPayload,
  type TurnUsagePayload,
  type WelcomeFrame,
  type WorkspaceFileChangeKind,
  type WorkspaceFileEntryWire,
  type WorkspaceReadFileResult,
} from "@auriga/contract-client";
import type { BlobRangeChunk } from "../components/timeline/helpers.js";
import type {
  CloseGuardSummary,
  DesktopBootstrapState,
  NonTauriBridgeTestControl,
  PairingPollView,
  RemoteNodeSnapshot,
  RemoteServerFrameEvent,
} from "./platform-port.js";
import { validateNewDirectoryName } from "./modals/directory-browser-model.js";
import { formatSpkiGrouped, parsePairingCodeClientSide } from "./pairing-helpers.js";

export interface RecordedCommandCall {
  readonly requestId: string;
  readonly action: CommandAction;
  readonly payload: unknown;
  readonly nodeId?: string | undefined;
}

export type MockReconnectOutcome =
  | { readonly ok: true }
  | { readonly ok: false; readonly message: string };

type MockPromptError = {
  category: "capability_unsupported" | "internal_unavailable";
  message: string;
  hold?: boolean;
};

type RefreshFault = "error" | "incomplete" | "gap" | "generation" | "subagents" | "reject" | "rejectSync" | "send" | "hold";

export interface MockHistoryFixture {
  sessionId?: string;
  rejectRevert?: boolean;
  items: readonly TimelineHistoryItem[];
  boundary: number;
  delivered(failed: boolean): void;
  read(params: HistoryDetailParams): Promise<HistoryDetailResult>;
}

export interface MockHostTestHandle {
  setHistoryFixture(fixture: MockHistoryFixture): void;
  resetFixtureGeneration(): void;
  failRevertRefresh(fault: RefreshFault): void;
  releaseRevertRefresh(): number;
  emitHistoryDelta(delta: TimelineDelta, mode: "append" | "replace", anchor: number): number;
  getSessionsSummary(): readonly SessionSummary[];
  failNextPrompt(error: MockPromptError): void;
  holdNextPromptSuccess(): void;
  releasePrompt(): void;
  getCommandCalls(): readonly RecordedCommandCall[];
  getFrameTrace(): readonly string[];
  getReleasedBlobIds(): readonly string[];
  getSpawnedProcessCount(): number;
  setApprovalDelayMs(delayMs: number): void;
  injectXssSamples(sessionId?: string): void;
  injectWideOverflowSamples(sessionId?: string): void;
  lagBetaHistory(gap: boolean): void;
  betaSubscribed(): boolean;
  lagAlpha(): void;
  resumeAlpha(): void;
  alphaStatus(): { paused: string; subscribed: boolean; requests: string[] };
  pushDeltaItem(
    sessionId: string,
    itemKey: string,
    text: string,
    eventSeqOverride?: number,
  ): void;
  startStreamBurst(sessionId?: string, count?: number): void;
  stopStreamBurst(): void;
  resolveApprovalRemotely(
    sessionId: string,
    approvalId: string,
    outcome: "approved" | "cancelled",
    selectedOptionId?: string | null,
  ): void;
  setSessionsSummary(nextSessions: readonly SessionSummary[]): void;
  triggerCloseGuardWarning(summary: CloseGuardSummary): void;
  triggerHostDisconnect(reason: string): void;
  setNextReconnectOutcome(outcome: MockReconnectOutcome): void;
  getConfirmCloseWindowCalls(): number;
  getReconnectHostCalls(): number;
  setExternalListUnsupported(flag: boolean): void;
  getProbeRemoteConnectionsCalls(): number;
  getPairingSubmitCalls(): number;
  getRemoteGatewayEnableCalls(): number;
  setNextPairingOutcome(outcome: "approved" | "rejected" | "expired"): void;
  setTamperedRecordCount(count: number): void;
  injectRemoteNodeState(
    patch: Partial<RemoteNodeSnapshot> & { readonly nodeId: string },
  ): void;
  addMockRemoteNode(snap: RemoteNodeSnapshot, sessions?: readonly SessionSummary[]): void;
  pushPairedDevicesWatchSnapshot(devices: readonly PairedDeviceSummary[]): void;
  setSessionIdleWarning(
    sessionId: string,
    warning: TurnIdleWarningPayload | null,
    options?: { readonly isRunning?: boolean | undefined },
  ): void;
  markHarnessUnintegrated(harnessId: string): void;
  setHarnessCapabilitiesOverride(
    harnessId: string,
    patch: Partial<HarnessCapabilities>,
    nodeId?: string,
  ): void;
  injectApprovalCard(
    sessionId: string,
    itemKey: string,
    approvalCard: ApprovalCardPayload,
    text?: string,
  ): void;
  injectUrlElicitationCard(
    sessionId: string,
    itemKey: string,
    elicitationCard: ElicitationCardPayload,
    text?: string,
  ): void;
  injectPushGovernanceFixture(): {
    readonly secretHpkePubkey: string;
    readonly secretPushTargetId: string;
    readonly notifierDeviceId: string;
    readonly clientDeviceId: string;
  };
  createBridgeTestControl(): NonTauriBridgeTestControl;
  createTransport(): FrameSessionTransport;
  readMockBlobRange?:
    | ((
        blobId: string,
        start: number,
        endInclusive: number,
      ) => {
        readonly bytes: Uint8Array;
        readonly text: string;
        readonly contentRange: string;
        readonly status: number;
      } | null)
    | undefined;
}

declare global {
  interface Window {
    __aurigaMockHost?: MockHostTestHandle;
  }
}

const GEN_ALPHA = "gen-alpha-1" as TimelineGenerationToken;
const GEN_BETA = "gen-beta-1" as TimelineGenerationToken;
const GEN_ARCHIVED = "gen-archived-1" as TimelineGenerationToken;
const GEN_SHOWCASE = "gen-showcase-1" as TimelineGenerationToken;
const GEN_SHOWCASE_AGY = "gen-showcase-agy-1" as TimelineGenerationToken;
const GEN_SHOWCASE_EMPTY = "gen-showcase-empty-1" as TimelineGenerationToken;

function buildSampleLongOutput(): string {
  const lines = Array.from({ length: 34 }, (_, idx) => `stdout line ${idx + 1}: check ok`);
  return [
    "[bash] cargo test -p auriga-node",
    ...lines,
    "完整日志已保存：auriga-blob://localhost/blob-0123456789abcdef",
  ].join("\n");
}

function buildSampleDiffOutput(): string {
  return [
    "[edit_file] 更新 src/workbench/DesktopWorkbenchApp.tsx",
    "```diff",
    "--- a/src/workbench/DesktopWorkbenchApp.tsx",
    "+++ b/src/workbench/DesktopWorkbenchApp.tsx",
    "@@ -10,3 +10,4 @@",
    " export function DesktopWorkbenchApp() {",
    "-  const mode = 'legacy';",
    "+  const mode = 'workbench';",
    "+  const strict = true;",
    " }",
    "```",
  ].join("\n");
}

function makeApprovalCard(
  approvalId: string,
  toolCallId: string,
  toolName: string,
  subagentSessionId: string | null,
  optionCount: 4 | 2,
): ApprovalCardPayload {
  const fourOptions = [
    {
      optionId: "allow_once",
      optionIdRawJson: '"allow_once"',
      label: "仅本次允许",
      kind: "allow_once",
      rawJson: '{"optionId":"allow_once","name":"仅本次允许","kind":"allow_once"}',
    },
    {
      optionId: "allow_always",
      optionIdRawJson: '"allow_always"',
      label: "始终允许",
      kind: "allow_always",
      rawJson: '{"optionId":"allow_always","name":"始终允许","kind":"allow_always"}',
    },
    {
      optionId: "reject_once",
      optionIdRawJson: '"reject_once"',
      label: "本次拒绝",
      kind: "reject_once",
      rawJson: '{"optionId":"reject_once","name":"本次拒绝","kind":"reject_once"}',
    },
    {
      optionId: "reject_always",
      optionIdRawJson: '"reject_always"',
      label: "永久拒绝",
      kind: "reject_always",
      rawJson: '{"optionId":"reject_always","name":"永久拒绝","kind":"reject_always"}',
    },
  ];
  const twoOptions = [
    {
      optionId: "approve_read",
      optionIdRawJson: '"approve_read"',
      label: "授权读取目录",
      kind: "allow_once",
      rawJson: '{"optionId":"approve_read","name":"授权读取目录","kind":"allow_once"}',
    },
    {
      optionId: "deny_read",
      optionIdRawJson: '"deny_read"',
      label: "拒绝读取",
      kind: "reject_once",
      rawJson: '{"optionId":"deny_read","name":"拒绝读取","kind":"reject_once"}',
    },
  ];
  return {
    approvalId,
    toolCallId,
    toolName,
    status: "pending",
    selectedOptionId: null,
    options: optionCount === 4 ? fourOptions : twoOptions,
    subagentSessionId,
  };
}

export function parseMockScopeFromSearch(search: string): AccessScope {
  const scope = new URLSearchParams(search).get("scope");
  switch (scope) {
    case "local_admin":
    case "remote_client":
    case "remote_notifier":
    case "unknown":
    case "local_owner":
      return scope;
    default:
      return "local_owner";
  }
}

export interface MockWorkbenchOptions {
  readonly multinode?: boolean | undefined;
  readonly remoteEmptySessions?: boolean | undefined;
  readonly remoteHarnessListFail?: boolean | undefined;
  readonly tamperedRecordCount?: number | undefined;
  readonly showcase?: boolean | undefined;
  readonly customDriversOnly?: boolean | undefined;
}

export function parseMockBootOptionsFromSearch(search: string): MockWorkbenchOptions {
  const params = new URLSearchParams(search);
  const multinode = params.get("multinode") === "1";
  const remoteEmptySessions = params.get("remoteEmptySessions") === "1";
  const remoteHarnessListFail = params.get("remoteHarnessListFail") === "1";
  const showcase = params.get("showcase") === "1";
  const customDriversOnly = params.get("customDriversOnly") === "1";
  const rawTamper = Number(params.get("tamperCount") ?? "0");
  const tamperedRecordCount = Number.isFinite(rawTamper) && rawTamper > 0 ? Math.floor(rawTamper) : 0;
  return {
    multinode,
    remoteEmptySessions,
    remoteHarnessListFail,
    tamperedRecordCount,
    showcase,
    customDriversOnly,
  };
}

function encodeBase64UrlUtf8(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i] ?? 0);
  }
  if (typeof globalThis.btoa !== "function") {
    throw new Error("当前运行时缺少 Base64 编码器");
  }
  return globalThis
    .btoa(bin)
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");
}

export function createMockWorkbenchTransport(
  grantedScope: AccessScope = "local_owner",
  options: MockWorkbenchOptions = {},
): { readonly transport: FrameSessionTransport; readonly host: MockHostTestHandle } {
  const nodeId = "auriga-preview";
  const mockIdentityFp = "1234567890abcdef".repeat(4);
  const mockCustomCertSpki = "fedcba9876543210".repeat(4);
  const frameListeners = new Set<(frame: ServerFrame) => void>();
  const disconnectListeners = new Set<(reason: string) => void>();
  const closeGuardListeners = new Set<(summary: CloseGuardSummary) => void>();
  const bridgeDisconnectListeners = new Set<(reason: string) => void>();
  const remoteFrameListeners = new Set<(event: RemoteServerFrameEvent) => void>();
  const remoteNodeStateListeners = new Set<(snapshot: RemoteNodeSnapshot) => void>();
  const commandCalls: RecordedCommandCall[] = [];
  const frameTrace: string[] = [];
  const releasedBlobIds: string[] = [];
  let approvalDelayMs = 0;
  let watchRevision = 1;
  let historyFixture: MockHistoryFixture | undefined;
  let refreshFault: RefreshFault | undefined;
  let revertedId: string | undefined;
  let deliverRejection: (() => void) | undefined;
  const heldRefresh: Array<() => void> = [];
  let eventSeqCounter = 200;
  let nextAnchorSeq = 200;
  let sessionSeq = 1;
  let spawnedProcessCount = 0;
  let burstTimer: ReturnType<typeof setInterval> | null = null;
  let confirmCloseWindowCalls = 0;
  let reconnectHostCalls = 0;
  let externalListUnsupported = false;
  let nextPromptError: MockPromptError | undefined;
  let holdSuccess = false;
  let heldPrompt: (() => void) | undefined;
  let nextReconnectOutcome: MockReconnectOutcome = { ok: true };
  let probeRemoteConnectionsCalls = 0;
  let pairingSubmitCalls = 0;
  let remoteGatewayEnableCalls = 0;
  let nextPairingOutcome: "approved" | "rejected" | "expired" = "approved";

  // 远程网关与 2A 审批模拟状态
  let remoteGatewayEnabled = false;
  let remoteListenAddr: string | null = null;
  let remoteTlsMode: RemoteTlsProvisioningModeWire | null = null;
  let remoteTlsSpki: string | null = null;
  let activePairingWindows = 0;
  let tamperedRecordCount = options.tamperedRecordCount ?? 0;

  interface MockHarnessState {
    enabled: boolean;
    customProgram: string | null;
    detectedProgram: string | null;
    defaultPermissionMode: string | null;
    displayName: string | null;
    customArgs: string[];
    source: HarnessIntegrationSource;
    removable: boolean;
    capabilitiesOverride?: Partial<HarnessCapabilities> | null;
  }

  let mockEnvRevision = 1;

  const catalogTemplates = new Map<string, Omit<HarnessCatalogEntry, "integrated">>(
    options.customDriversOnly
      ? [
          [
            "custom-acp",
            {
              harnessId: "custom-acp",
              displayName: "Custom ACP",
              driverTrack: "standard_acp",
              defaultArgs: ["--acp"],
              detectedProgram: "D:/Tools/custom-acp.exe",
              installed: true,
            },
          ],
          [
            "acme-agent",
            {
              harnessId: "acme-agent",
              displayName: "Acme Agent",
              driverTrack: "standard_acp",
              defaultArgs: [],
              detectedProgram: "D:/Tools/acme-agent.exe",
              installed: true,
            },
          ],
          [
            "zen-agent",
            {
              harnessId: "zen-agent",
              displayName: "Zen Agent",
              driverTrack: "standard_acp",
              defaultArgs: ["--stdio"],
              detectedProgram: "D:/Tools/zen-agent.exe",
              installed: true,
            },
          ],
        ]
      : [
          [
            "codex",
            {
              harnessId: "codex",
              displayName: "Codex",
              driverTrack: "native",
              defaultArgs: [],
              detectedProgram: "D:/Tools/codex.exe",
              installed: true,
            },
          ],
          [
            "pi",
            {
              harnessId: "pi",
              displayName: "Pi",
              driverTrack: "standard_acp",
              defaultArgs: [],
              detectedProgram: "D:/Tools/pi.exe",
              installed: true,
            },
          ],
          [
            "agy",
            {
              harnessId: "agy",
              displayName: "Antigravity (agy)",
              driverTrack: "standard_acp",
              defaultArgs: ["acp"],
              detectedProgram: "C:/Program Files/Antigravity/agy.exe",
              installed: true,
            },
          ],
          [
            "claude-code",
            {
              harnessId: "claude-code",
              displayName: "Claude Code",
              driverTrack: "standard_acp",
              defaultArgs: ["--acp"],
              detectedProgram: "D:/Tools/claude.exe",
              installed: true,
            },
          ],
        ],
  );

  const harnessStates = new Map<string, MockHarnessState>(
    options.customDriversOnly
      ? [
          [
            "custom-acp",
            {
              enabled: true,
              customProgram: null,
              detectedProgram: "D:/Tools/custom-acp.exe",
              defaultPermissionMode: null,
              displayName: "Custom ACP",
              customArgs: ["--acp"],
              source: "declarative_acp",
              removable: true,
            },
          ],
          [
            "acme-agent",
            {
              enabled: true,
              customProgram: null,
              detectedProgram: "D:/Tools/acme-agent.exe",
              defaultPermissionMode: null,
              displayName: "Acme Agent",
              customArgs: [],
              source: "declarative_acp",
              removable: true,
            },
          ],
        ]
      : [
          [
            "codex",
            {
              enabled: true,
              customProgram: null,
              detectedProgram: "D:/Tools/codex.exe",
              defaultPermissionMode: null,
              displayName: "Codex",
              customArgs: [],
              source: "builtin_plugin",
              removable: false,
            },
          ],
          [
            "pi",
            {
              enabled: true,
              customProgram: null,
              detectedProgram: "D:/Tools/pi.exe",
              defaultPermissionMode: null,
              displayName: "Pi",
              customArgs: [],
              source: "builtin_plugin",
              removable: false,
            },
          ],
          [
            "agy",
            {
              enabled: true,
              customProgram: null,
              detectedProgram: "C:/Program Files/Antigravity/agy.exe",
              defaultPermissionMode: null,
              displayName: "Antigravity (agy)",
              customArgs: [],
              source: "builtin_plugin",
              removable: false,
            },
          ],
        ],
  );

  const builtinIds = new Set(
    [...harnessStates].filter(([, state]) => state.source === "builtin_plugin").map(([id]) => id),
  );

  const mockCapabilitiesFor = (harnessId: string): HarnessCapabilities => {
    const normalized = harnessId.trim().toLowerCase();
    if (normalized === "custom-acp") {
      return {
        driverTrack: "standard_acp",
        supportsEffort: true,
        supportedEfforts: ["low", "medium", "high"],
        supportsSteer: true,
        supportsFork: true,
        supportsRevert: false,
        supportsReview: true,
        supportsStructuredDiff: true,
        supportsUsageTelemetry: true,
        supportsInteractiveApproval: true,
        supportsElicitation: true,
        supportsNativeResume: true,
        supportsExternalSessions: true,
        supportsExternalPreview: true,
        supportsImageAttachments: true,
        models: ["custom-pro", "custom-mini"],
        defaultModel: "custom-pro",
        permissionModes: [
          {
            id: "ask",
            label: "受控审批",
            description: "执行变更前人工确认",
            dangerous: false,
          },
          {
            id: "auto",
            label: "自动编辑",
            description: "允许自动修改工作区",
            dangerous: false,
          },
        ],
        defaultPermissionMode: "ask",
        optionDescriptors: [],
      };
    }
    if (normalized === "codex") {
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
        models: ["gpt-5-codex", "gpt-5.1-codex-mini", "o3"],
        defaultModel: "gpt-5-codex",
        permissionModes: [
          {
            id: "read-only",
            label: "read-only",
            description: "仅允许只读浏览与分析，禁止修改工作区文件",
            dangerous: false,
          },
          {
            id: "workspace-write",
            label: "workspace-write",
            description: "允许读写当前工作区目录内的文件",
            dangerous: false,
          },
          {
            id: "danger-full-access",
            label: "danger-full-access",
            description: "解除沙箱限制，允许完全文件系统与网络访问（高危）",
            dangerous: true,
          },
        ],
        defaultPermissionMode: "workspace-write",
        optionDescriptors: [],
      };
    }
    if (normalized === "agy") {
      return {
        driverTrack: "standard_acp",
        supportsEffort: true,
        supportedEfforts: ["low", "medium", "high"],
        supportsSteer: false,
        supportsFork: false,
        supportsRevert: false,
        supportsReview: false,
        supportsStructuredDiff: false,
        supportsUsageTelemetry: false,
        supportsInteractiveApproval: true,
        supportsElicitation: true,
        supportsNativeResume: true,
        supportsExternalSessions: true,
        supportsExternalPreview: true,
        supportsImageAttachments: false,
        models: ["gemini-2.5-pro", "gemini-2.5-flash"],
        defaultModel: "gemini-2.5-pro",
        permissionModes: [
          {
            id: "ask",
            label: "受控审批",
            description: "高危工具需人工批准",
            dangerous: false,
          },
          {
            id: "auto-edit",
            label: "自动编辑",
            description: "允许自动修改工作区文件",
            dangerous: false,
          },
        ],
        defaultPermissionMode: "ask",
        optionDescriptors: [],
      };
    }
    return {
      driverTrack: "standard_acp",
      supportsEffort: false,
      supportedEfforts: [],
      supportsSteer: false,
      supportsFork: false,
      supportsRevert: false,
      supportsReview: false,
      supportsStructuredDiff: false,
      supportsUsageTelemetry: false,
      supportsInteractiveApproval: true,
      supportsElicitation: true,
      supportsNativeResume: false,
      supportsExternalSessions: false,
      supportsExternalPreview: false,
      supportsImageAttachments: false,
      models: ["claude-sonnet-4", "claude-haiku-3.5"],
      defaultModel: "claude-sonnet-4",
      permissionModes: [],
      defaultPermissionMode: null,
      optionDescriptors: [],
    };
  };

  const resolveCapabilitiesWithOverride = (
    harnessId: string,
    st?: MockHarnessState,
  ): HarnessCapabilities => {
    const base = mockCapabilitiesFor(harnessId);
    const patch = st?.capabilitiesOverride;
    if (!patch) {
      return base;
    }
    return {
      ...base,
      ...patch,
    };
  };

  const toRuntimeItem = (harnessId: string, st: MockHarnessState): HarnessRuntimeConfigItem => ({
    harnessId,
    enabled: st.enabled,
    customProgram: st.customProgram,
    detectedProgram: st.detectedProgram,
    defaultPermissionMode: st.defaultPermissionMode,
    capabilities: resolveCapabilitiesWithOverride(harnessId, st),
    displayName: st.displayName,
    customArgs: [...st.customArgs],
    source: st.source,
    removable: st.removable,
  });

  const buildAvailableCatalog = (redactPaths: boolean): HarnessCatalogEntry[] =>
    [...catalogTemplates.values()].map((tpl) => ({
      ...tpl,
      detectedProgram: redactPaths ? null : (tpl.detectedProgram ?? null),
      integrated: harnessStates.has(tpl.harnessId),
    }));

  const buildDoctorHarnesses = (): HarnessDoctorEntry[] =>
    [...harnessStates.entries()].map(([id, st]) => {
      const resolvedBin = st.customProgram ?? st.detectedProgram;
      return {
        harnessId: id,
        enabled: st.enabled,
        binaryFound: resolvedBin !== null,
        binaryPath: resolvedBin,
        acpProbeOk: null,
        versionSummary: null,
        capabilities: mockCapabilitiesFor(id),
      };
    });

  let pendingPairingRequests: PendingPairingRequestSummary[] = [
    {
      requestId: "req-pair-alpha",
      deviceId: "dev_mobile_alpha",
      role: "client",
      publicKeyFingerprint: "aaaa1111bbbb2222cccc3333dddd4444eeee5555ffff66661111222233334444",
      status: "pending",
      createdAtMs: 1_764_900_001_000,
      expiresAtMs: 1_764_900_301_000,
    },
    {
      requestId: "req-pair-beta",
      deviceId: "dev_notifier_beta",
      role: "notifier",
      publicKeyFingerprint: "9999888877776666555544443333222211110000aaaabbbbccccddddeeeeffff",
      status: "pending",
      createdAtMs: 1_764_900_002_000,
      expiresAtMs: 1_764_900_302_000,
    },
  ];

  let pairedDevices: PairedDeviceSummary[] = [
    {
      deviceId: "dev_existing_workstation",
      role: "client",
      revoked: false,
      authGeneration: 1,
      publicKeyFingerprint: "abcdef0123456789".repeat(4),
      pushTargetConfigured: false,
      pushBindingNotifierId: null,
    },
  ];
  // 模拟控制面后端隐私账本（严禁透传至桌面端 PairedDeviceSummary 或 DOM）。
  const mockBackendPushSecrets = new Map<
    string,
    { readonly notifierDeviceId: string; readonly hpkePublicKeyB64: string; readonly pushTargetId: string }
  >();

  interface MockPairingWindowRecord {
    readonly nodeId: string;
    readonly url: string;
    readonly spkiSha256: string;
    readonly label: string;
    readonly requestId: string;
    readonly expiresAtMs: number;
    pollCount: number;
  }
  const pairingSessions = new Map<string, MockPairingWindowRecord>();

  const remoteNodesMap = new Map<string, RemoteNodeSnapshot>();
  const remoteSessionsByNode = new Map<string, SessionSummary[]>();
  const remoteWatchSubs = new Map<string, Set<{ subId: string; topic: string }>>();
  const remoteStorageByNode = new Map<string, StorageStatsResult>();
  const remoteHarnessConfigsByNode = new Map<string, HarnessRuntimeConfigItem[]>();

  const buildInitialLocalStorageStats = (): StorageStatsResult => ({
    controlDbBytes: 131_072,
    transcriptDbBytes: 6_291_456,
    transcriptWalBytes: 524_288,
    transcriptUsedBytes: 6_029_312,
    transcriptFreelistBytes: 262_144,
    transcriptFreelistPages: 64,
    transcriptPageCount: 1536,
    transcriptPageSize: 4096,
    subagentEventsBytes: 1_572_864,
    subagentShareBps: 2450,
    blobsTotalBytes: 6_422_528,
    blobsAttachmentsBytes: 1_048_576,
    blobsInlineMediaBytes: 2_097_152,
    blobsOffloadedTextBytes: 3_145_728,
    blobsEphemeralBytes: 131_072,
    aurigaManagedTotalBytes: 13_369_344,
    diskAvailableBytes: 2_147_483_648,
    nativeHarnessDirs: options.customDriversOnly
      ? [
          {
            harnessId: "custom-acp",
            displayPath: "C:\\Users\\demo\\.custom-acp",
            byteLen: 2_097_152,
            fileCount: 18,
            truncated: false,
          },
        ]
      : [
          {
            harnessId: "codex",
            displayPath: "C:\\Users\\demo\\.codex",
            byteLen: 4_194_304,
            fileCount: 42,
            truncated: false,
          },
          {
            harnessId: "pi",
            displayPath: "C:\\Users\\demo\\.pi",
            byteLen: 1_048_576,
            fileCount: 15,
            truncated: false,
          },
        ],
    softWarnings: [
      {
        kind: "disk_low_space",
        thresholdBytes: 5 * 1024 * 1024 * 1024,
        actualBytes: 2_147_483_648,
        message: "数据目录所在卷可用空间低于 5 GiB 软水位阈值（仅提示，不阻塞操作）",
      },
    ],
    eligibleArchivedSessions: 2,
    eligibleSettledSubagents: 3,
    alreadyCompactedItems: 4,
    autoCompactEnabled: false,
  });

  const buildInitialRemoteStorageStats = (): StorageStatsResult => ({
    controlDbBytes: 262_144,
    transcriptDbBytes: 10_485_760,
    transcriptWalBytes: 1_048_576,
    transcriptUsedBytes: 9_961_472,
    transcriptFreelistBytes: 524_288,
    transcriptFreelistPages: 128,
    transcriptPageCount: 2560,
    transcriptPageSize: 4096,
    subagentEventsBytes: 3_145_728,
    subagentShareBps: 3125,
    blobsTotalBytes: 8_650_752,
    blobsAttachmentsBytes: 1_572_864,
    blobsInlineMediaBytes: 2_621_440,
    blobsOffloadedTextBytes: 4_194_304,
    blobsEphemeralBytes: 262_144,
    aurigaManagedTotalBytes: 20_447_232,
    diskAvailableBytes: 10_737_418_240,
    nativeHarnessDirs: [
      {
        harnessId: "codex",
        displayPath: null,
        byteLen: 8_388_608,
        fileCount: 120,
        truncated: false,
      },
      {
        harnessId: "pi",
        displayPath: null,
        byteLen: 524_288,
        fileCount: 9,
        truncated: true,
      },
    ],
    softWarnings: [
      {
        kind: "snapshot_exceeds_soft_limit",
        thresholdBytes: 10 * 1024 * 1024,
        actualBytes: 20_447_232,
        message: "远程节点快照与附件总占用超出 10 MiB 软水位（仅提示）",
      },
    ],
    eligibleArchivedSessions: 3,
    eligibleSettledSubagents: 5,
    alreadyCompactedItems: 2,
    autoCompactEnabled: true,
  });

  const applyMockColdCompaction = (
    current: StorageStatsResult,
  ): { readonly next: StorageStatsResult; readonly report: StorageCompactColdResult } => {
    if (current.eligibleArchivedSessions === 0 && current.eligibleSettledSubagents === 0) {
      return {
        next: current,
        report: {
          compactedItems: 0,
          compactedSessions: 0,
          compactedSubagents: 0,
          freedLogicalBytes: 0,
          freedBlobBytes: 0,
          freedBlobFiles: 0,
          skippedActiveSessions: 0,
          vacuumReclaimedPages: 0,
        },
      };
    }
    const compactedSessions = current.eligibleArchivedSessions;
    const compactedSubagents = current.eligibleSettledSubagents;
    const compactedItems = compactedSessions * 4 + compactedSubagents * 2;
    const freedBlobBytes = Math.floor(current.blobsOffloadedTextBytes * 0.75);
    const freedLogicalBytes = freedBlobBytes * 2;
    const freedBlobFiles = compactedSessions * 2 + compactedSubagents;
    const vacuumReclaimedPages = Math.min(current.transcriptFreelistPages, 48);
    const reclaimedBytes = vacuumReclaimedPages * current.transcriptPageSize;

    const nextOffloaded = Math.max(0, current.blobsOffloadedTextBytes - freedBlobBytes);
    const nextBlobsTotal =
      current.blobsAttachmentsBytes +
      current.blobsInlineMediaBytes +
      nextOffloaded +
      current.blobsEphemeralBytes;
    const nextFreelistPages = Math.max(0, current.transcriptFreelistPages - vacuumReclaimedPages);
    const nextFreelistBytes = nextFreelistPages * current.transcriptPageSize;
    const nextPageCount = Math.max(0, current.transcriptPageCount - vacuumReclaimedPages);
    const nextTranscriptDbBytes = Math.max(0, current.transcriptDbBytes - reclaimedBytes);
    const nextManagedTotal =
      current.controlDbBytes + nextTranscriptDbBytes + current.transcriptWalBytes + nextBlobsTotal;

    const nextWarnings = current.softWarnings
      .map((w) =>
        w.kind === "snapshot_exceeds_soft_limit"
          ? { ...w, actualBytes: nextManagedTotal }
          : w,
      )
      .filter((w) =>
        w.kind === "snapshot_exceeds_soft_limit" ? w.actualBytes > w.thresholdBytes : true,
      );

    return {
      next: {
        ...current,
        transcriptDbBytes: nextTranscriptDbBytes,
        transcriptFreelistBytes: nextFreelistBytes,
        transcriptFreelistPages: nextFreelistPages,
        transcriptPageCount: nextPageCount,
        blobsOffloadedTextBytes: nextOffloaded,
        blobsTotalBytes: nextBlobsTotal,
        aurigaManagedTotalBytes: nextManagedTotal,
        softWarnings: nextWarnings,
        eligibleArchivedSessions: 0,
        eligibleSettledSubagents: 0,
        alreadyCompactedItems: current.alreadyCompactedItems + compactedItems,
      },
      report: {
        compactedItems,
        compactedSessions,
        compactedSubagents,
        freedLogicalBytes,
        freedBlobBytes,
        freedBlobFiles,
        skippedActiveSessions: 0,
        vacuumReclaimedPages,
      },
    };
  };

  let localStorageStats: StorageStatsResult = buildInitialLocalStorageStats();

  if (options.multinode) {
    const gpuSpki = "0011223344556677".repeat(4);
    const notifySpki = "8899aabbccddeeff".repeat(4);
    const remoteGpuCodexCaps: HarnessCapabilities = {
      driverTrack: "standard_acp",
      supportsEffort: false,
      supportedEfforts: [],
      supportsSteer: false,
      supportsFork: false,
      supportsRevert: false,
      supportsReview: false,
      supportsStructuredDiff: false,
      supportsUsageTelemetry: false,
      supportsInteractiveApproval: true,
      supportsElicitation: true,
      supportsNativeResume: true,
      supportsExternalSessions: true,
      supportsExternalPreview: true,
      supportsImageAttachments: true,
      models: ["gpu-codex-v2", "gpu-codex-mini"],
      defaultModel: "gpu-codex-v2",
      permissionModes: [
        {
          id: "remote-read-only",
          label: "远端只读",
          description: "远程节点只读探索模式",
          dangerous: false,
        },
        {
          id: "remote-supervised",
          label: "远端受控",
          description: "远程节点受控审批模式",
          dangerous: false,
        },
      ],
      defaultPermissionMode: "remote-supervised",
      optionDescriptors: [],
    };
    const remoteGpuPiCaps: HarnessCapabilities = {
      driverTrack: "standard_acp",
      supportsEffort: false,
      supportedEfforts: [],
      supportsSteer: false,
      supportsFork: false,
      supportsRevert: false,
      supportsReview: false,
      supportsStructuredDiff: false,
      supportsUsageTelemetry: false,
      supportsInteractiveApproval: true,
      supportsElicitation: true,
      supportsNativeResume: false,
      supportsExternalSessions: false,
      supportsExternalPreview: false,
      supportsImageAttachments: false,
      models: ["gpu-pi-reasoner"],
      defaultModel: "gpu-pi-reasoner",
      permissionModes: [],
      defaultPermissionMode: null,
      optionDescriptors: [],
    };
    const remoteGpuAgyCaps: HarnessCapabilities = {
      driverTrack: "standard_acp",
      supportsEffort: false,
      supportedEfforts: [],
      supportsSteer: false,
      supportsFork: false,
      supportsRevert: false,
      supportsReview: false,
      supportsStructuredDiff: false,
      supportsUsageTelemetry: false,
      supportsInteractiveApproval: false,
      supportsElicitation: false,
      supportsNativeResume: false,
      supportsExternalSessions: false,
      supportsExternalPreview: false,
      supportsImageAttachments: false,
      models: [],
      defaultModel: null,
      permissionModes: [],
      defaultPermissionMode: null,
      optionDescriptors: [],
    };
    remoteHarnessConfigsByNode.set("remote-gpu-1", [
      {
        harnessId: "codex",
        enabled: true,
        customProgram: "/opt/gpu-host/custom/codex",
        detectedProgram: "/usr/local/bin/codex",
        capabilities: remoteGpuCodexCaps,
      },
      {
        harnessId: "pi",
        enabled: true,
        customProgram: null,
        detectedProgram: "/usr/local/bin/pi",
        capabilities: remoteGpuPiCaps,
      },
      {
        harnessId: "agy",
        enabled: false,
        customProgram: null,
        detectedProgram: "/usr/local/bin/agy",
        capabilities: remoteGpuAgyCaps,
      },
    ]);
    remoteNodesMap.set("remote-gpu-1", {
      nodeId: "remote-gpu-1",
      label: "GPU 算力节点",
      url: "https://10.20.0.18:8443",
      spkiSha256: gpuSpki,
      spkiGroupedFingerprint: formatSpkiGrouped(gpuSpki),
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_client",
      acceptedFeatures: ["cursor_stream", "sessions_summary"],
      addedAtMs: 1_764_900_000_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    remoteStorageByNode.set("remote-gpu-1", buildInitialRemoteStorageStats());
    remoteSessionsByNode.set(
      "remote-gpu-1",
      options.remoteEmptySessions
        ? []
        : [
            {
              sessionId: "sess-gpu-1",
              harnessId: "codex",
              workspacePath: "/srv/gpu-train",
              title: "远端多节点训练会话",
              isRunning: false,
              queuedInputs: 0,
              pendingApprovals: 0,
              archived: false,
              generation: GEN_BETA,
              capabilities: remoteGpuCodexCaps,
              isWorktree: false,
              worktreeCleaned: false,
            },
          ],
    );
    remoteNodesMap.set("remote-notify-2", {
      nodeId: "remote-notify-2",
      label: "告警只读哨兵节点-超长名称验证换行防溢出样式表现",
      url: "wss://10.20.0.19:8443",
      spkiSha256: notifySpki,
      spkiGroupedFingerprint: formatSpkiGrouped(notifySpki),
      status: "connected",
      disconnectCategory: null,
      errorMessage: null,
      grantedScope: "remote_notifier",
      acceptedFeatures: ["attention_digest"],
      addedAtMs: 1_764_900_010_000,
      autoReconnectAttempts: 0,
      connectionGeneration: 1,
      pingSentCount: 0,
    });
    remoteSessionsByNode.set("remote-notify-2", []);
  }

  const watchSubscriptions = new Map<string, string>();
  const streamSubscriptions = new Map<string, string>();

  const hasReadScope = () => grantedScope === "local_owner" || grantedScope === "remote_client";
  const hasWriteScope = () => grantedScope === "local_owner" || grantedScope === "remote_client";
  const hasAdminScope = () => grantedScope === "local_owner" || grantedScope === "local_admin";
  const hasNotifierScope = () => grantedScope === "remote_notifier";

  const primaryHarness = options.customDriversOnly ? "custom-acp" : "codex";
  const secondaryHarness = options.customDriversOnly ? "acme-agent" : "pi";
  const primaryModel = options.customDriversOnly ? "custom-pro" : "gpt-5-codex";
  const primaryPerm = options.customDriversOnly ? "ask" : "workspace-write";
  const primaryReadonlyPerm = options.customDriversOnly ? "ask" : "read-only";

  let externalSessions: ExternalNativeSessionSummary[] = [
    {
      nativeSessionId: "ext-nat-alpha",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: primaryHarness,
      title: options.customDriversOnly ? "已登记外部 Custom ACP 会话" : "已登记外部 Codex 会话",
      updatedAt: "2026-12-03T10:00:00Z",
      registeredSessionId: "sess-alpha",
    },
    {
      nativeSessionId: "ext-nat-xss",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: primaryHarness,
      title: '<script>window.__aurigaXss=10</script>外部 XSS 原生标题',
      updatedAt: "2026-12-03T11:00:00Z",
      registeredSessionId: null,
    },
    {
      nativeSessionId: "ext-nat-page2",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: primaryHarness,
      title: "第二页外部原生历史会话",
      updatedAt: "2026-12-03T12:00:00Z",
      registeredSessionId: null,
    },
  ];

  const externalPreviewsByNativeId = new Map<string, readonly ExternalPreviewItem[]>([
    [
      "ext-nat-alpha",
      [
        {
          kind: "user_prompt",
          text: "请帮我核查桌面工作台安全基线",
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "assistant_message",
          text: "已完成 CSP 与权限白名单只读检查。",
          isComplete: true,
          subagentSessionId: null,
        },
      ],
    ],
    [
      "ext-nat-xss",
      [
        {
          kind: "user_prompt",
          text: '<script>window.__aurigaXss=11</script>\n<img src=x onerror="window.__aurigaXss=12">',
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "assistant_message",
          text: '恶意载荷回放 [evil](javascript:window.__aurigaXss=13) 仅应以纯文本渲染。',
          isComplete: true,
          subagentSessionId: "sub-ext-preview",
        },
      ],
    ],
    [
      "ext-nat-page2",
      [
        {
          kind: "user_prompt",
          text: "请核查 `src/workbench/layout/WorkbenchShell.tsx` 的窄视口样式溢出风险。",
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "reasoning_block",
          text: "- 检查 Flex 子容器是否均声明 `min-width: 0`\n- 核对滚动区高度约束与横幅换行策略",
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "tool_call",
          text: "$ rg -n \"scroll-region\" clients/apps/desktop-workbench/src\n12: class=\"ext-preview-viewport scroll-region\"\n44: class=\"conv-scroll-viewport scroll-region\"\n68: class=\"ext-preview-code-output scroll-region\"\nline-4\nline-5\nline-6\nline-7\nline-8\nline-9\nline-10\nline-11\nline-12\nline-13\nline-14\nline-15",
          isComplete: true,
          subagentSessionId: null,
        },
        {
          kind: "assistant_message",
          text: "## 排查结论\n\n- 第 2 页只读外部预览内容（零落库）。\n- 已复用受控块级渲染器输出结构化段落与代码块。\n\n```ts\nexport const previewReady = true;\n```",
          isComplete: true,
          subagentSessionId: null,
        },
      ],
    ],
  ]);

  const truncatedExternalPreviewIds = new Set<string>(["ext-nat-page2"]);

  let sessions: SessionSummary[] = [
    ...(options.showcase
      ? ([
          {
            sessionId: "sess-showcase-harness",
            workspacePath: "D:/Workspace/Auriga",
            harnessId: "codex",
            title: "Harness 全行为样式验收",
            generation: GEN_SHOWCASE,
            isRunning: false,
            pendingApprovals: 3,
            queuedInputs: 0,
            archived: false,
            capabilities: mockCapabilitiesFor("codex"),
            model: "gpt-5-codex",
            permissionMode: "workspace-write",
            gitBranch: "feat/ai-ui-qa-showcase",
            isWorktree: true,
            worktreePath: "D:/Workspace/Auriga/.worktrees/showcase",
            worktreeCleaned: false,
          },
          {
            sessionId: "sess-showcase-agy",
            workspacePath: "D:/Workspace/Auriga",
            harnessId: "agy",
            title: "Antigravity 标准 ACP 能力退化验收",
            generation: GEN_SHOWCASE_AGY,
            isRunning: false,
            pendingApprovals: 0,
            queuedInputs: 0,
            archived: false,
            capabilities: mockCapabilitiesFor("agy"),
            model: "gemini-2.5-pro",
            permissionMode: "ask",
            gitBranch: "main",
            isWorktree: false,
            worktreeCleaned: false,
          },
          {
            sessionId: "sess-showcase-empty",
            workspacePath: "D:/Workspace/Auriga",
            harnessId: "codex",
            title: "空工作区引导态验收",
            generation: GEN_SHOWCASE_EMPTY,
            isRunning: false,
            pendingApprovals: 0,
            queuedInputs: 0,
            archived: false,
            capabilities: mockCapabilitiesFor("codex"),
            model: "gpt-5-codex",
            permissionMode: "workspace-write",
            gitBranch: "main",
            isWorktree: false,
            worktreeCleaned: false,
          },
        ] satisfies SessionSummary[])
      : []),
    {
      sessionId: "sess-alpha",
      workspacePath: "D:/Workspace/Auriga",
      harnessId: primaryHarness,
      title: "Alpha 工作台集成会话",
      generation: GEN_ALPHA,
      isRunning: false,
      pendingApprovals: 4,
      queuedInputs: 0,
      archived: false,
      capabilities: mockCapabilitiesFor(primaryHarness),
      model: primaryModel,
      permissionMode: primaryPerm,
      gitBranch: "main",
      isWorktree: false,
      worktreeCleaned: false,
    },
    {
      sessionId: "sess-beta",
      workspacePath: "D:/Workspace/Docs",
      harnessId: secondaryHarness,
      title: "Beta 历史只读排查",
      generation: GEN_BETA,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: false,
      capabilities: mockCapabilitiesFor(secondaryHarness),
      model: "claude-sonnet-4",
      permissionMode: null,
      gitBranch: "main",
      isWorktree: false,
      worktreeCleaned: false,
    },
    {
      sessionId: "sess-archived",
      workspacePath: "D:/Workspace/Legacy",
      harnessId: primaryHarness,
      title: "已归档旧会话",
      generation: GEN_ARCHIVED,
      isRunning: false,
      pendingApprovals: 0,
      queuedInputs: 0,
      archived: true,
      capabilities: mockCapabilitiesFor(primaryHarness),
      model: primaryModel,
      permissionMode: primaryReadonlyPerm,
      gitBranch: "legacy",
      isWorktree: false,
      worktreeCleaned: false,
    },
  ];

  // Alpha 会话两页主历史（Turn 0 为较早页，Turn 1 为最新页）
  const alphaOlderItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "alpha-u0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "请先检索现有桌面桥接实现，参考 [规范文档](https://example.com/spec)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "alpha-r0",
      kind: "reasoning_block",
      mergeMode: "replace",
      isComplete: true,
      text: "思考步骤：先只读检索 crates/desktop/src/desktop 与 clients/ 目录结构。",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 3, anchorSeq: 3 },
      turnIndex: 0,
      itemKey: "alpha-ro-1",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] crates/desktop/src/desktop/attached_pipe.rs (ok)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 4, anchorSeq: 4 },
      turnIndex: 0,
      itemKey: "alpha-ro-2",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[grep] forward_server_frame_to_main (3 matches)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 5, anchorSeq: 5 },
      turnIndex: 0,
      itemKey: "alpha-ro-3",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[list_files] clients/apps/desktop-workbench/src/",
      subagentSessionId: null,
    },
  ];

  const samplePlanChecklistFixture: PlanChecklistPayload = {
    title: "本轮任务规划清单",
    items: [
      { id: "plan-1", text: "补齐协议结构化字段投影", status: "completed" },
      { id: "plan-2", text: "校验主子孙门禁冒泡计数", status: "in_progress" },
      { id: "plan-3", text: "完成工作区双源只读验证", status: "pending" },
    ],
  };

  const sampleFileDiffFixture: FileDiffPayload = {
    itemId: "turn-diff",
    totalRawBytes: 184,
    files: [
      {
        path: "src/app.ts",
        kind: "update",
        movePath: null,
        byteLen: 184,
        preview: "@@ -1,2 +1,3 @@\n-export const appVersion = 1;\n+export const appVersion = 2;\n+export const ready = true;",
        truncated: false,
        diffBlobId: "df-0123456789abcdef",
      },
    ],
  };

  const sampleTurnUsageFixture: TurnUsagePayload = {
    last: {
      inputTokens: 1500,
      cachedInputTokens: 900,
      cacheWriteInputTokens: 120,
      outputTokens: 380,
      reasoningOutputTokens: 80,
      totalTokens: 1880,
    },
    total: {
      inputTokens: 6400,
      cachedInputTokens: 3200,
      cacheWriteInputTokens: 420,
      outputTokens: 1620,
      reasoningOutputTokens: 310,
      totalTokens: 8020,
    },
    modelContextWindow: 200000,
  };

  const sampleElicitationFixture: ElicitationCardPayload = {
    elicitationId: "elicit-alpha-1",
    mode: "form",
    status: "pending",
    allowCustomInput: true,
    subagentSessionId: null,
    submittedAnswer: null,
    questions: [
      {
        id: "q-scope",
        shortStem: "验证范围",
        prompt: "请选择本轮需要覆盖的验证范围",
        multiSelect: false,
        options: [
          { id: "opt-fast", label: "仅单元测试", description: "快速反馈", recommended: false },
          { id: "opt-full", label: "单测与双内核 E2E", description: "完整回归", recommended: true },
        ],
      },
      {
        id: "q-targets",
        shortStem: "目标内核",
        prompt: "请选择验证内核组合",
        multiSelect: true,
        options: [
          { id: "k-chromium", label: "Chromium", description: "Blink 内核", recommended: true },
          { id: "k-webkit", label: "WebKit", description: "WebKit 内核", recommended: true },
        ],
      },
    ],
  };

  const alphaLatestItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 10, anchorSeq: 10 },
      turnIndex: 1,
      itemKey: "alpha-bash-long",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleLongOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 11, anchorSeq: 11 },
      turnIndex: 1,
      itemKey: "alpha-ro-single",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] single-after-bash.ts",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 12, anchorSeq: 12 },
      turnIndex: 1,
      itemKey: "alpha-diff",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleDiffOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 13, anchorSeq: 13 },
      turnIndex: 1,
      itemKey: "alpha-sub-del-1",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "委派安全审查子 Agent",
      subagentSessionId: null,
      delegation: {
        delegationId: "del-sub-1",
        subagentSessionId: "sub-sec-1",
        parentSessionId: "sess-alpha",
        parentToolCallId: "tc-sub-1",
        title: "安全与协议巡检子 Agent",
        status: "completed",
      },
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 14, anchorSeq: 14 },
      turnIndex: 1,
      itemKey: "alpha-appr-main",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "请求执行高风险命令",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-main-4",
        "tc-main-exec",
        "run_command: cargo build",
        null,
        4,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 17, anchorSeq: 17 },
      turnIndex: 1,
      itemKey: "alpha-appr-cancel",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "待本地取消审批卡片",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-local-cancel",
        "tc-local-cancel",
        "write_temp_file",
        null,
        2,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 18, anchorSeq: 18 },
      turnIndex: 1,
      itemKey: "alpha-huge-blob",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] 超大日志输出 (>256KiB)\n请按 Range 分片拉取：auriga-blob://localhost/blob-huge0123456789",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 19, anchorSeq: 19 },
      turnIndex: 1,
      itemKey: "alpha-plan-1",
      kind: "plan_checklist",
      mergeMode: "replace",
      isComplete: true,
      text: "本轮任务规划清单",
      subagentSessionId: null,
      planChecklist: samplePlanChecklistFixture,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 20, anchorSeq: 20 },
      turnIndex: 1,
      itemKey: "alpha-file-diff-1",
      kind: "file_diff",
      mergeMode: "replace",
      isComplete: true,
      text: "结构化文件变更：src/app.ts",
      subagentSessionId: null,
      fileDiff: sampleFileDiffFixture,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 21, anchorSeq: 21 },
      turnIndex: 1,
      itemKey: "alpha-turn-usage-1",
      kind: "turn_usage",
      mergeMode: "replace",
      isComplete: true,
      text: "本轮用量：1880 tokens",
      subagentSessionId: null,
      turnUsage: sampleTurnUsageFixture,
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 22, anchorSeq: 22 },
      turnIndex: 1,
      itemKey: "alpha-elicit-1",
      kind: "elicitation_card",
      mergeMode: "replace",
      isComplete: false,
      text: "请确认本轮测试范围",
      subagentSessionId: null,
      elicitationCard: sampleElicitationFixture,
    },
  ];

  const sub1Page0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 30, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "sub1-step-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话第 1 页：开始核查 CSP 与导航白名单。",
      subagentSessionId: "sub-sec-1",
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 31, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "sub1-nested-del",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "嵌套派发孙子验证器",
      subagentSessionId: "sub-sec-1",
      delegation: {
        delegationId: "del-nested-2",
        subagentSessionId: "sub-nested-2",
        parentSessionId: "sub-sec-1",
        parentToolCallId: "tc-nested",
        title: "嵌套 WebKit 核验子 Agent",
        status: "completed",
      },
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 32, anchorSeq: 3 },
      turnIndex: 0,
      itemKey: "alpha-appr-sub",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "子会话请求读取凭证目录",
      subagentSessionId: "sub-sec-1",
      approvalCard: makeApprovalCard(
        "appr-sub-2",
        "tc-sub-read",
        "inspect_config",
        "sub-sec-1",
        2,
      ),
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 33, anchorSeq: 4 },
      turnIndex: 0,
      itemKey: "sub1-file-diff-1",
      kind: "file_diff",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话关联变更：src/app.ts",
      subagentSessionId: "sub-sec-1",
      fileDiff: sampleFileDiffFixture,
    },
  ];

  const sub1Page1: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 34, anchorSeq: 5 },
      turnIndex: 1,
      itemKey: "sub1-step-2",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "子会话第 2 页：全部核验通过。",
      subagentSessionId: "sub-sec-1",
    },
  ];

  const nestedSubPage0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 40, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "nested-step-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "嵌套子会话步骤：WebKit overflow 检查通过。",
      subagentSessionId: "sub-nested-2",
    },
    {
      stamp: { generation: GEN_ALPHA, eventSeq: 41, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "nested-appr-grandchild",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "孙子会话请求执行只读检查",
      subagentSessionId: "sub-nested-2",
      approvalCard: makeApprovalCard(
        "appr-grandchild-1",
        "tc-grandchild-check",
        "git_status",
        "sub-nested-2",
        2,
      ),
    },
  ];

  const betaOlderItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_BETA, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "beta-older-0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "Beta 第 1 页更早冷历史提示词（零进程翻页验证）。",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_BETA, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "beta-older-cancelled-1",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: '历史未派发排队输入：<script>window.__aurigaXss=2821</script> [link](javascript:window.__aurigaXss=2822)',
      subagentSessionId: null,
      promptStatus: "cancelled_queued",
    },
  ];

  let betaGap = false;
  let pendingPage: (()=>void)|undefined;
  let pausedScope = "";
  const alphaRequests: string[] = [];
  const betaItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_BETA, eventSeq: 3, anchorSeq: 3 },
      turnIndex: 1,
      itemKey: "beta-msg-1",
      details: [
        { field: "message", revision: "fixture", status: "available" },
        { field: "tool_input", revision: "fixture", status: "source_missing" },
        { field: "tool_output", revision: "fixture", status: "truncated" },
        { field: "reasoning", revision: "fixture", status: "compacted" },
        { field: "diff_text", revision: "fixture", status: "write_gap" },
      ],
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "Beta 会话首屏快照已从 transcript.db 只读加载（零活跃进程）。\n\n```ts\nexport const ready = true;\n```",
      subagentSessionId: null,
      createdAtMs: 1_765_260_120_000,
    },
  ];

  const archivedCompactedItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_ARCHIVED, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "archived-compacted-1",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] 已冷态折叠历史工具输出摘要",
      subagentSessionId: null,
      compactedAtMs: 1_764_800_000_000,
      payloadRawBytes: 12_288,
    },
  ];

  const showcaseOlderItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "showcase-u0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "[引用工作区文件: @src/app.ts:L1-L20]\n\n请加载更早一页历史记录以校验时间线滚动锚点稳定性",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "showcase-r0",
      kind: "reasoning_block",
      mergeMode: "replace",
      isComplete: true,
      text: "历史轮次思考：先通过只读工具确认仓库入口文件、协议契约与测试目录结构。",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 3, anchorSeq: 3 },
      turnIndex: 0,
      itemKey: "showcase-ro-older-1",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] clients/apps/desktop-workbench/src/app.tsx (0.12s)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 4, anchorSeq: 4 },
      turnIndex: 0,
      itemKey: "showcase-ro-older-2",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[grep] buildTimelineDisplayEntries (0.08s)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 5, anchorSeq: 5 },
      turnIndex: 0,
      itemKey: "showcase-ro-older-3",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[list_files] clients/apps/desktop-workbench/src/components/timeline/ (0.05s)",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 6, anchorSeq: 6 },
      turnIndex: 0,
      itemKey: "showcase-a0",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "已完成基线结构排查，接下来将在最新轮次演示全部 Harness 行为卡片。",
      subagentSessionId: null,
    },
  ];

  const showcaseFileDiffFixture: FileDiffPayload = {
    itemId: "showcase-turn-diff",
    totalRawBytes: 6420,
    files: [
      {
        path: "src/app.ts",
        kind: "update",
        movePath: null,
        byteLen: 184,
        preview: "@@ -1,2 +1,3 @@\n-export const appVersion = 1;\n+export const appVersion = 2;\n+export const ready = true;",
        truncated: false,
        diffBlobId: "df-0123456789abcdef",
      },
      {
        path: "src/new-feature.ts",
        kind: "add",
        movePath: null,
        byteLen: 96,
        preview: "@@ -0,0 +1,2 @@\n+export const ready = true;\n+export const mode = \"showcase\";",
        truncated: false,
        diffBlobId: null,
      },
      {
        path: "src/legacy.ts",
        kind: "delete",
        movePath: null,
        byteLen: 120,
        preview: "@@ -1,2 +0,0 @@\n-export const legacy = true;\n-export const deprecated = 1;",
        truncated: false,
        diffBlobId: null,
      },
      {
        path: "src/old-policy.ts",
        kind: "update",
        movePath: "src/policy.ts",
        byteLen: 4800,
        preview: "@@ -1,2 +1,2 @@\n-export const strict = false;\n+export const strict = true;",
        truncated: true,
        diffBlobId: "df-0123456789abcdef",
      },
    ],
  };

  const showcaseElicitationMultiFixture: ElicitationCardPayload = {
    elicitationId: "elicit-showcase-multi",
    mode: "form",
    status: "pending",
    allowCustomInput: true,
    subagentSessionId: null,
    submittedAnswer: null,
    questions: [
      {
        id: "sq-scope",
        shortStem: "回归策略",
        prompt: "请选择本轮对话区视觉验收覆盖范围",
        multiSelect: false,
        options: [
          { id: "sq-opt-fast", label: "仅标准视口", description: "快速抽检", recommended: false },
          { id: "sq-opt-full", label: "三视口与三主题正交验收", description: "覆盖窄屏与浅色主题", recommended: true },
        ],
      },
      {
        id: "sq-checks",
        shortStem: "门禁核查",
        prompt: "勾选需要重点验证的安全边界项",
        multiSelect: true,
        options: [
          { id: "sq-chk-xss", label: "危险协议链接降级", description: "阻断 javascript:/data:", recommended: true },
          { id: "sq-chk-blob", label: "Blob 分片上限保护", description: "256 KiB 内存安全封顶", recommended: true },
          { id: "sq-chk-readonly", label: "只读视图禁用写入口", description: "local_admin / remote_notifier", recommended: false },
        ],
      },
    ],
  };

  const showcaseElicitationSkipFixture: ElicitationCardPayload = {
    elicitationId: "elicit-showcase-skip",
    mode: "form",
    status: "pending",
    allowCustomInput: false,
    subagentSessionId: null,
    submittedAnswer: null,
    questions: [
      {
        id: "sq-bench",
        shortStem: "基准采样",
        prompt: "是否在收尾阶段附加性能基线采样（供测跳过终态锁定）？",
        multiSelect: false,
        options: [
          { id: "sq-bench-yes", label: "执行采样", description: null, recommended: true },
          { id: "sq-bench-no", label: "暂不采样", description: null, recommended: false },
        ],
      },
    ],
  };

  const showcaseLatestItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 10, anchorSeq: 10 },
      turnIndex: 1,
      itemKey: "showcase-user-cancelled",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: '已取消排队的测试指令：<script>window.__aurigaXss=301</script> [danger](javascript:window.__aurigaXss=302)',
      subagentSessionId: null,
      promptStatus: "cancelled_queued",
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 11, anchorSeq: 11 },
      turnIndex: 1,
      itemKey: "showcase-user-1",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "[引用工作区文件: @src/app.ts:L12-L21, @src/policy.ts:L1-L8]\n\n请演示所有 Harness 行为卡片、安全降级、工具态与审批提问门禁",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 12, anchorSeq: 12 },
      turnIndex: 1,
      itemKey: "showcase-reason-1",
      kind: "reasoning_block",
      mergeMode: "replace",
      isComplete: true,
      text: "1. 先执行只读文件检索确认目标路径与契约类型\n2. 运行测试与静态门禁检查，观察长日志与失败告警渲染\n3. 委派子 Agent 巡检并挂起高危命令与补丁审批等待人工裁决",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 13, anchorSeq: 13 },
      turnIndex: 1,
      itemKey: "showcase-ro-1",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[read_file] crates/control-plane/src/lib.rs (0.14s)\npub mod domain;\npub mod ingress;",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 14, anchorSeq: 14 },
      turnIndex: 1,
      itemKey: "showcase-ro-2",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[grep] SessionActor (0.21s)\ncrates/control-plane/src/domain/session_hub.rs:42",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 15, anchorSeq: 15 },
      turnIndex: 1,
      itemKey: "showcase-tool-timed",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] cargo test --workspace --all-targets --locked -- --test-threads=2 (1.42s)\nrunning 12 tests\ntest result: ok. 12 passed; 0 failed",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 16, anchorSeq: 16 },
      turnIndex: 1,
      itemKey: "showcase-tool-running",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: false,
      text: "[bash] cargo clippy --workspace --all-targets\nChecking auriga-control-plane v0.1.0\nBuilding auriga-node v0.1.0...",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 17, anchorSeq: 17 },
      turnIndex: 1,
      itemKey: "showcase-tool-error",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] cargo check --locked\nerror: failed to verify sandbox policy guardrail",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 18, anchorSeq: 18 },
      turnIndex: 1,
      itemKey: "showcase-tool-diff",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: buildSampleDiffOutput(),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 19, anchorSeq: 19 },
      turnIndex: 1,
      itemKey: "showcase-tool-blob-huge",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: [
        "[bash] cargo test --workspace --nocapture (3.65s)",
        ...Array.from({ length: 34 }, (_, idx) => `stdout line ${idx + 1}: check ok`),
        "完整日志已保存：auriga-blob://localhost/blob-showcase-huge01",
      ].join("\n"),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 20, anchorSeq: 20 },
      turnIndex: 1,
      itemKey: "showcase-plan-1",
      kind: "plan_checklist",
      mergeMode: "replace",
      isComplete: true,
      text: "全行为样式验收任务清单",
      subagentSessionId: null,
      planChecklist: samplePlanChecklistFixture,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 21, anchorSeq: 21 },
      turnIndex: 1,
      itemKey: "showcase-file-diff-1",
      kind: "file_diff",
      mergeMode: "replace",
      isComplete: true,
      text: "本轮结构化文件变更汇总",
      subagentSessionId: null,
      fileDiff: showcaseFileDiffFixture,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 22, anchorSeq: 22 },
      turnIndex: 1,
      itemKey: "showcase-sub-running",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: false,
      text: "委派安全与协议巡检子 Agent",
      subagentSessionId: null,
      delegation: {
        delegationId: "del-showcase-running",
        subagentSessionId: "sub-showcase-running",
        parentSessionId: "sess-showcase-harness",
        parentToolCallId: "tc-showcase-sub-1",
        title: "运行中安全巡检子 Agent",
        status: "running",
      },
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 23, anchorSeq: 23 },
      turnIndex: 1,
      itemKey: "showcase-sub-failed",
      kind: "subagent_delegation",
      mergeMode: "replace",
      isComplete: true,
      text: "委派离线回归子 Agent（失败样例）",
      subagentSessionId: null,
      delegation: {
        delegationId: "del-showcase-failed",
        subagentSessionId: "sub-showcase-failed",
        parentSessionId: "sess-showcase-harness",
        parentToolCallId: "tc-showcase-sub-2",
        title: "离线端到端冒烟子 Agent",
        status: "failed",
      },
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 24, anchorSeq: 24 },
      turnIndex: 1,
      itemKey: "showcase-appr-cmd",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "git push origin feat/ai-ui-qa-showcase --force-with-lease",
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-showcase-cmd-4",
        "tc-showcase-cmd",
        "run_command: git push",
        null,
        4,
      ),
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 25, anchorSeq: 25 },
      turnIndex: 1,
      itemKey: "showcase-appr-patch",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: [
        "请求应用安全策略补丁：",
        "```diff",
        "--- a/src/policy.ts",
        "+++ b/src/policy.ts",
        "@@ -1,2 +1,3 @@",
        "-export const strict = false;",
        "+export const strict = true;",
        "+export const allowScriptHref = false;",
        "```",
      ].join("\n"),
      subagentSessionId: null,
      approvalCard: makeApprovalCard(
        "appr-showcase-patch-2",
        "tc-showcase-patch",
        "apply_patch: src/policy.ts",
        null,
        2,
      ),
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 26, anchorSeq: 26 },
      turnIndex: 1,
      itemKey: "showcase-elicit-multi",
      kind: "elicitation_card",
      mergeMode: "replace",
      isComplete: false,
      text: "请确认验证策略与安全边界项",
      subagentSessionId: null,
      elicitationCard: showcaseElicitationMultiFixture,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 27, anchorSeq: 27 },
      turnIndex: 1,
      itemKey: "showcase-elicit-skip",
      kind: "elicitation_card",
      mergeMode: "replace",
      isComplete: false,
      text: "是否附加性能基准采样",
      subagentSessionId: null,
      elicitationCard: showcaseElicitationSkipFixture,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 28, anchorSeq: 28 },
      turnIndex: 1,
      itemKey: "showcase-asst-rich",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: [
        "### Harness 行为样式验收摘要",
        "",
        "请核查合法外链 [安全规范文档](https://example.com/docs#anchor) 与降级链路 [危险脚本](javascript:window.__aurigaXss=303) 以及 data:text/html,<script>window.__aurigaXss=304</script>。",
        "",
        "| 行为类别 | 协议字段 | 密级防线 | 折叠策略 | 交互状态 | 备注 |",
        "| :--- | :--- | :--- | :--- | :--- | :--- |",
        "| 权限审批 | `approval_card` | 原样多选项不压扁 | 永不隐藏 | 待裁决 / 已锁定 | 支持命令与补丁双形态 |",
        "| 结构化提问 | `elicitation_card` | 区分推荐与已确认 | 永不隐藏 | 支持跳过与对照回显 | 支持子会话冒泡定位 |",
        "| 工具调用 | `tool_call` | `auriga-blob` 分片 | 连续只读自动折叠 | 执行中 / 失败 / 已完成 | 日志超过 7 行 196px 封顶 |",
        "",
        "```bash",
        "curl https://example.com/api#frag --silent # Shell 注释仅在空白后生效",
        "export TOKEN_LIMIT=64",
        "```",
        "",
        "```css",
        ":root { --bg-canvas: #151519; color: #38bdf8cc; }",
        "```",
        "",
        "```rust",
        "pub fn stream_preview(count: usize) -> bool {",
        '    let status = "streaming";',
      ].join("\r\n"),
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 29, anchorSeq: 29 },
      turnIndex: 1,
      itemKey: "showcase-usage-merged",
      kind: "turn_usage",
      mergeMode: "replace",
      isComplete: true,
      text: "Turn 1 Usage",
      subagentSessionId: null,
      turnUsage: sampleTurnUsageFixture,
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 30, anchorSeq: 30 },
      turnIndex: 2,
      itemKey: "showcase-usage-standalone",
      kind: "turn_usage",
      mergeMode: "replace",
      isComplete: true,
      text: "独立无归属用量脚注",
      subagentSessionId: null,
      turnUsage: {
        last: {
          inputTokens: 420,
          cachedInputTokens: 180,
          cacheWriteInputTokens: 20,
          outputTokens: 95,
          reasoningOutputTokens: 15,
          totalTokens: 515,
        },
        total: {
          inputTokens: 6820,
          cachedInputTokens: 3380,
          cacheWriteInputTokens: 440,
          outputTokens: 1715,
          reasoningOutputTokens: 325,
          totalTokens: 8535,
        },
        modelContextWindow: 200000,
      },
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 31, anchorSeq: 31 },
      turnIndex: 2,
      itemKey: "showcase-unknown-1",
      kind: "unknown",
      mergeMode: "replace",
      isComplete: true,
      text: "收到来自上游协议扩展 `ext.vendor.telemetry.v2` 的只读诊断事件摘要，已安全保留原始内容供 RawInspector 核查。",
      subagentSessionId: null,
    },
  ];

  const subShowcaseRunningPage0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 40, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "sub-showcase-run-1",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "运行中子 Agent 第 1 页：正在核查策略白名单与工作区权限边界。",
      subagentSessionId: "sub-showcase-running",
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 41, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "sub-showcase-run-tool",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[grep] allowScriptHref clients/apps/desktop-workbench/src (0.09s)\nsrc/components/timeline/helpers.ts:102",
      subagentSessionId: "sub-showcase-running",
    },
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 42, anchorSeq: 3 },
      turnIndex: 0,
      itemKey: "sub-showcase-run-appr",
      kind: "approval_card",
      mergeMode: "replace",
      isComplete: false,
      text: "子 Agent 请求执行工作区安全扫描命令",
      subagentSessionId: "sub-showcase-running",
      approvalCard: makeApprovalCard(
        "appr-showcase-sub-1",
        "tc-showcase-sub-scan",
        "npm run check:static",
        "sub-showcase-running",
        2,
      ),
    },
  ];

  const subShowcaseRunningPage1: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 43, anchorSeq: 4 },
      turnIndex: 1,
      itemKey: "sub-showcase-run-2",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "运行中子 Agent 第 2 页：正序分页加载验证通过，等待主会话放行后收尾。",
      subagentSessionId: "sub-showcase-running",
    },
  ];

  const subShowcaseFailedPage0: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_SHOWCASE, eventSeq: 45, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "sub-showcase-fail-tool",
      kind: "tool_call",
      mergeMode: "replace",
      isComplete: true,
      text: "[bash] npx playwright test --project=webkit\nerror: failed to connect mock browser target",
      subagentSessionId: "sub-showcase-failed",
    },
  ];

  const showcaseAgyItems: TimelineHistoryItem[] = [
    {
      stamp: { generation: GEN_SHOWCASE_AGY, eventSeq: 1, anchorSeq: 1 },
      turnIndex: 0,
      itemKey: "showcase-agy-u0",
      kind: "user_prompt",
      mergeMode: "replace",
      isComplete: true,
      text: "检查 Antigravity 标准 ACP 驱动的能力矩阵与不支持能力的隐藏表现",
      subagentSessionId: null,
    },
    {
      stamp: { generation: GEN_SHOWCASE_AGY, eventSeq: 2, anchorSeq: 2 },
      turnIndex: 0,
      itemKey: "showcase-agy-a0",
      kind: "assistant_message",
      mergeMode: "replace",
      isComplete: true,
      text: "当前会话运行在标准 ACP 轨道（不支持 `steer` / `fork` / `revert` / `review`），用户消息不应出现「重新编辑」，助手消息底栏不应出现「Fork」，输入坞输入文本时不显示「转向纠偏」。",
      subagentSessionId: null,
    },
  ];

  const mainHistoryBySession = new Map<string, TimelineHistoryItem[][]>([
    ["sess-alpha", [alphaOlderItems, alphaLatestItems]],
    ["sess-beta", [betaOlderItems, betaItems]],
    ["sess-archived", [archivedCompactedItems]],
    ...(options.showcase
      ? ([
          ["sess-showcase-harness", [showcaseOlderItems, showcaseLatestItems]],
          ["sess-showcase-agy", [showcaseAgyItems]],
          ["sess-showcase-empty", [[]]],
        ] satisfies Array<[string, TimelineHistoryItem[][]]>)
      : []),
  ]);
  const hasPendingGatesForSession = (sessionId: string): boolean => {
    const sess = sessions.find((s) => s.sessionId === sessionId);
    if ((sess?.pendingApprovals ?? 0) > 0) {
      return true;
    }
    const pages = mainHistoryBySession.get(sessionId) ?? [];
    for (const page of pages) {
      for (const item of page) {
        if (item.kind === "elicitation_card" && item.elicitationCard?.status === "pending") {
          return true;
        }
      }
    }
    if (sessionId === "sess-alpha") {
      for (const subPage of [sub1Page0, sub1Page1, nestedSubPage0]) {
        for (const item of subPage) {
          if (item.kind === "elicitation_card" && item.elicitationCard?.status === "pending") {
            return true;
          }
        }
      }
    }
    if (sessionId === "sess-showcase-harness") {
      for (const subPage of [subShowcaseRunningPage0, subShowcaseRunningPage1, subShowcaseFailedPage0]) {
        for (const item of subPage) {
          if (
            (item.kind === "elicitation_card" && item.elicitationCard?.status === "pending") ||
            (item.kind === "approval_card" && item.approvalCard?.status === "pending")
          ) {
            return true;
          }
        }
      }
    }
    return false;
  };
  const queuedPromptsBySession = new Map<
    string,
    Array<{ readonly text: string }>
  >();

  const subagentsBySession = new Map<string, SubagentIndexEntry[]>([
    [
      "sess-alpha",
      [
        {
          delegationId: "del-sub-1",
          subagentSessionId: "sub-sec-1",
          parentSessionId: "sess-alpha",
          parentAnchorSeq: 13,
          parentTurnIndex: 1,
          parentToolCallId: "tc-sub-1",
          title: "安全与协议巡检子 Agent",
          status: "completed",
          hasHistory: true,
        },
        {
          delegationId: "del-nested-2",
          subagentSessionId: "sub-nested-2",
          parentSessionId: "sub-sec-1",
          parentAnchorSeq: 2,
          parentTurnIndex: 0,
          parentToolCallId: "tc-nested",
          title: "嵌套 WebKit 核验子 Agent",
          status: "completed",
          hasHistory: true,
        },
      ],
    ],
    ...(options.showcase
      ? ([
          [
            "sess-showcase-harness",
            [
              {
                delegationId: "del-showcase-running",
                subagentSessionId: "sub-showcase-running",
                parentSessionId: "sess-showcase-harness",
                parentAnchorSeq: 22,
                parentTurnIndex: 1,
                parentToolCallId: "tc-showcase-sub-1",
                title: "运行中安全巡检子 Agent",
                status: "running",
                hasHistory: true,
              },
              {
                delegationId: "del-showcase-failed",
                subagentSessionId: "sub-showcase-failed",
                parentSessionId: "sess-showcase-harness",
                parentAnchorSeq: 23,
                parentTurnIndex: 1,
                parentToolCallId: "tc-showcase-sub-2",
                title: "离线端到端冒烟子 Agent",
                status: "failed",
                hasHistory: true,
              },
            ],
          ],
        ] satisfies Array<[string, SubagentIndexEntry[]]>)
      : []),
  ]);

  const emitFrame = (frame: ServerFrame) => {
    for (const listener of frameListeners) {
      listener(frame);
    }
  };

  const broadcastSessionsSummary = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "sessions_summary") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: { topic: "sessions_summary", snapshot: [...sessions] },
        });
      }
    }
  };

  const broadcastHostStatus = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "host_status") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: {
            topic: "host_status",
            snapshot: {
              nodeId,
              protocolVersion: PROTOCOL_VERSION,
              productVersion: "0.1.0-preview",
              activeSessions: sessions.filter((s) => !s.archived).length,
              remoteGatewayEnabled,
              remoteListenAddr,
              remoteTlsSpkiFingerprint: remoteTlsSpki,
              identityFingerprint: mockIdentityFp,
              keyProtection: "os_protected_user_store",
              trustTamperedCount: tamperedRecordCount,
              effectiveLogLevel: "info",
              logLevelElevated: false,
            },
          },
        });
      }
    }
  };

  const broadcastPairedDevices = () => {
    watchRevision += 1;
    for (const [subId, topic] of watchSubscriptions) {
      if (topic === "paired_devices") {
        emitFrame({
          type: "watch_update",
          subscriptionId: subId,
          revision: watchRevision,
          state: {
            topic: "paired_devices",
            snapshot: pairedDevices.map((d) => ({ ...d })),
          },
        });
      }
    }
  };

  const buildRemoteGatewayStatus = (): RemoteGatewayStatusResult => ({
    enabled: remoteGatewayEnabled,
    listenAddr: remoteListenAddr,
    tlsMode: remoteTlsMode,
    tlsSpkiFingerprint: remoteTlsSpki,
    activeRemoteConnections: [...remoteNodesMap.values()].filter(
      (n) => n.status === "connected",
    ).length,
    activePairingWindows,
  });

  const emitRemoteNodeState = (snap: RemoteNodeSnapshot) => {
    for (const listener of remoteNodeStateListeners) {
      listener(snap);
    }
  };

  const emitRemoteFrame = (targetNodeId: string, frame: ServerFrame) => {
    for (const listener of remoteFrameListeners) {
      listener({ nodeId: targetNodeId, frame });
    }
  };

  const mockAnchorCreatedAtMs = new Map<string, number>();

  const emitStreamDelta = (
    streamId: string,
    delta: TimelineDelta,
    mergeMode: "append" | "replace",
    anchorSeq: number,
  ) => {
    const sess = sessions.find((s) => s.sessionId === streamId);
    const generation = sess?.generation ?? GEN_ALPHA;
    const anchorKey = `${streamId}::${String(generation)}::${anchorSeq}`;
    let resolvedCreatedAtMs = mockAnchorCreatedAtMs.get(anchorKey);
    if (resolvedCreatedAtMs === undefined) {
      resolvedCreatedAtMs = delta.createdAtMs ?? Date.now();
      mockAnchorCreatedAtMs.set(anchorKey, resolvedCreatedAtMs);
    }
    const enrichedDelta: TimelineDelta = {
      ...delta,
      createdAtMs: resolvedCreatedAtMs,
    };
    eventSeqCounter += 1;
    for (const [subId, targetStreamId] of streamSubscriptions) {
      if (targetStreamId === streamId) {
        emitFrame({
          type: "stream_delta",
          subscriptionId: subId,
          frame: {
            streamId,
            stamp: {
              generation,
              eventSeq: eventSeqCounter,
              anchorSeq,
            },
            mergeMode,
            coalesced: false,
            delta: enrichedDelta,
          },
        });
      }
    }
  };

  const remoteHistoryByNode = new Map<string, Map<string, TimelineHistoryItem[][]>>();

  const buildDefaultRemoteHistory = (
    targetNodeId: string,
    generation: TimelineGenerationToken,
  ): TimelineHistoryItem[][] => [
    [
      {
        stamp: { generation, eventSeq: 1, anchorSeq: 1 },
        turnIndex: 0,
        itemKey: `remote-tool-${targetNodeId}`,
        kind: "tool_call",
        mergeMode: "replace",
        isComplete: true,
        text: [
          `[bash] remote inspect (${targetNodeId})`,
          ...Array.from(
            { length: 24 },
            (_, idx) => `remote stdout line ${idx + 1}: healthy`,
          ),
          "完整日志已保存：auriga-blob://localhost/blob-remote-demo-1",
        ].join("\n"),
        subagentSessionId: null,
      },
      {
        stamp: { generation, eventSeq: 2, anchorSeq: 2 },
        turnIndex: 0,
        itemKey: `remote-elicit-${targetNodeId}`,
        kind: "elicitation_card",
        mergeMode: "replace",
        isComplete: false,
        text: "远程节点确认参数",
        subagentSessionId: null,
        elicitationCard: {
          ...sampleElicitationFixture,
          elicitationId: `elicit-remote-${targetNodeId}`,
        },
      },
    ],
  ];

  interface MockWorkspaceFileFixture {
    readonly path: string;
    readonly changeKind: WorkspaceFileChangeKind | null;
    readonly additions: number | null;
    readonly deletions: number | null;
    readonly isBinary: boolean;
    readonly byteLen: number;
    readonly content: string | null;
    readonly contentBlobId: string | null;
    readonly baseByteLen: number | null;
    readonly baseContent: string | null;
    readonly baseContentBlobId: string | null;
  }

  const largeCurContent = `// large-cur\n${"a".repeat(80_000 - 13)}`;
  const largeBaseContent = `// large-base\n${"b".repeat(80_000 - 14)}`;

  const workspaceFileFixtures: readonly MockWorkspaceFileFixture[] = [
    {
      path: "src/app.ts",
      changeKind: "modified",
      additions: 4,
      deletions: 1,
      isBinary: false,
      byteLen: new TextEncoder().encode("export const appVersion = 2;\n").byteLength,
      content: "export const appVersion = 2;\n",
      contentBlobId: null,
      baseByteLen: new TextEncoder().encode("export const appVersion = 1;\n").byteLength,
      baseContent: "export const appVersion = 1;\n",
      baseContentBlobId: null,
    },
    {
      path: "src/new-feature.ts",
      changeKind: "added",
      additions: 3,
      deletions: 0,
      isBinary: false,
      byteLen: new TextEncoder().encode("export const ready = true;\n").byteLength,
      content: "export const ready = true;\n",
      contentBlobId: null,
      baseByteLen: null,
      baseContent: null,
      baseContentBlobId: null,
    },
    {
      path: "src/legacy.ts",
      changeKind: "deleted",
      additions: 0,
      deletions: 12,
      isBinary: false,
      byteLen: 0,
      content: "",
      contentBlobId: null,
      baseByteLen: new TextEncoder().encode("export const legacy = true;\n").byteLength,
      baseContent: "export const legacy = true;\n",
      baseContentBlobId: null,
    },
    {
      path: "README.md",
      changeKind: null,
      additions: null,
      deletions: null,
      isBinary: false,
      byteLen: new TextEncoder().encode("# Auriga Workspace\n").byteLength,
      content: "# Auriga Workspace\n",
      contentBlobId: null,
      baseByteLen: new TextEncoder().encode("# Auriga Workspace\n").byteLength,
      baseContent: "# Auriga Workspace\n",
      baseContentBlobId: null,
    },
    {
      path: "assets/logo.png",
      changeKind: null,
      additions: null,
      deletions: null,
      isBinary: true,
      byteLen: 4096,
      content: null,
      contentBlobId: null,
      baseByteLen: null,
      baseContent: null,
      baseContentBlobId: null,
    },
    {
      path: "fixtures/large-inline-with-base.ts",
      changeKind: "modified",
      additions: 120,
      deletions: 120,
      isBinary: false,
      byteLen: 80_000,
      content: largeCurContent,
      contentBlobId: "blob-ws-large-cur",
      baseByteLen: 80_000,
      baseContent: largeBaseContent,
      baseContentBlobId: "blob-ws-large-base",
    },
    {
      path: "fixtures/medium-blob.ts",
      changeKind: "modified",
      additions: 50,
      deletions: 10,
      isBinary: false,
      byteLen: 200_000,
      content: null,
      contentBlobId: "blob-ws-medium-cur",
      baseByteLen: null,
      baseContent: null,
      baseContentBlobId: null,
    },
    {
      path: "fixtures/oversize-file.log",
      changeKind: null,
      additions: null,
      deletions: null,
      isBinary: false,
      byteLen: 600_000,
      content: null,
      contentBlobId: null,
      baseByteLen: null,
      baseContent: null,
      baseContentBlobId: null,
    },
  ];

  const isUnsafeWorkspacePath = (rawPath: string): boolean => {
    const trimmed = rawPath.trim();
    if (!trimmed || trimmed.includes("\0")) return true;
    if (trimmed.startsWith("/") || trimmed.startsWith("\\")) return true;
    if (/^[a-zA-Z]:/.test(trimmed)) return true;
    return trimmed.split(/[\\/]/).some((seg) => seg === "..");
  };

  interface MockDirectoryNode {
    readonly path: string;
    readonly parentPath: string | null;
    readonly readOnly?: boolean | undefined;
    entries: HostDirectoryEntryWire[];
  }

  const createInitialMockDirTree = (isRemote: boolean): Map<string, MockDirectoryNode> => {
    const seed: readonly MockDirectoryNode[] = isRemote
      ? [
          {
            path: "/",
            parentPath: null,
            entries: [
              { name: "home", path: "/home", isGitRepo: false },
              { name: "srv", path: "/srv", isGitRepo: false },
            ],
          },
          {
            path: "/home",
            parentPath: "/",
            entries: [{ name: "remote-dev", path: "/home/remote-dev", isGitRepo: false }],
          },
          {
            path: "/home/remote-dev",
            parentPath: "/home",
            entries: [
              { name: "projects", path: "/home/remote-dev/projects", isGitRepo: false },
              { name: "sandbox", path: "/home/remote-dev/sandbox", isGitRepo: false },
            ],
          },
          {
            path: "/home/remote-dev/projects",
            parentPath: "/home/remote-dev",
            entries: [
              {
                name: "Auriga-Remote",
                path: "/home/remote-dev/projects/Auriga-Remote",
                isGitRepo: true,
              },
              {
                name: "notes",
                path: "/home/remote-dev/projects/notes",
                isGitRepo: false,
              },
            ],
          },
          {
            path: "/home/remote-dev/projects/Auriga-Remote",
            parentPath: "/home/remote-dev/projects",
            entries: [
              {
                name: "crates",
                path: "/home/remote-dev/projects/Auriga-Remote/crates",
                isGitRepo: false,
              },
            ],
          },
          {
            path: "/home/remote-dev/projects/notes",
            parentPath: "/home/remote-dev/projects",
            entries: [],
          },
          {
            path: "/home/remote-dev/sandbox",
            parentPath: "/home/remote-dev",
            entries: [],
          },
          {
            path: "/srv",
            parentPath: "/",
            entries: [
              { name: "builds", path: "/srv/builds", isGitRepo: false },
              { name: "readonly", path: "/srv/readonly", isGitRepo: false },
            ],
          },
          {
            path: "/srv/builds",
            parentPath: "/srv",
            entries: [{ name: "Auriga", path: "/srv/builds/Auriga", isGitRepo: true }],
          },
          {
            path: "/srv/builds/Auriga",
            parentPath: "/srv/builds",
            entries: [],
          },
          {
            path: "/srv/readonly",
            parentPath: "/srv",
            readOnly: true,
            entries: [],
          },
        ]
      : [
          {
            path: "C:/",
            parentPath: null,
            entries: [{ name: "Users", path: "C:/Users", isGitRepo: false }],
          },
          {
            path: "C:/Users",
            parentPath: "C:/",
            entries: [{ name: "mock", path: "C:/Users/mock", isGitRepo: false }],
          },
          {
            path: "C:/Users/mock",
            parentPath: "C:/Users",
            entries: [
              { name: "projects", path: "C:/Users/mock/projects", isGitRepo: false },
              { name: "docs", path: "C:/Users/mock/docs", isGitRepo: false },
            ],
          },
          {
            path: "C:/Users/mock/projects",
            parentPath: "C:/Users/mock",
            entries: [
              { name: "Auriga", path: "C:/Users/mock/projects/Auriga", isGitRepo: true },
              { name: "Scratch", path: "C:/Users/mock/projects/Scratch", isGitRepo: false },
            ],
          },
          {
            path: "C:/Users/mock/projects/Auriga",
            parentPath: "C:/Users/mock/projects",
            entries: [
              {
                name: "clients",
                path: "C:/Users/mock/projects/Auriga/clients",
                isGitRepo: false,
              },
            ],
          },
          {
            path: "C:/Users/mock/projects/Auriga/clients",
            parentPath: "C:/Users/mock/projects/Auriga",
            entries: [],
          },
          {
            path: "C:/Users/mock/projects/Scratch",
            parentPath: "C:/Users/mock/projects",
            entries: [],
          },
          {
            path: "C:/Users/mock/docs",
            parentPath: "C:/Users/mock",
            entries: [],
          },
          {
            path: "D:/",
            parentPath: null,
            entries: [
              { name: "Workspace", path: "D:/Workspace", isGitRepo: false },
              { name: "ReadOnly", path: "D:/ReadOnly", isGitRepo: false },
            ],
          },
          {
            path: "D:/Workspace",
            parentPath: "D:/",
            entries: [
              { name: "Auriga", path: "D:/Workspace/Auriga", isGitRepo: true },
              { name: "Docs", path: "D:/Workspace/Docs", isGitRepo: false },
            ],
          },
          {
            path: "D:/Workspace/Auriga",
            parentPath: "D:/Workspace",
            entries: [],
          },
          {
            path: "D:/Workspace/Docs",
            parentPath: "D:/Workspace",
            entries: [],
          },
          {
            path: "D:/ReadOnly",
            parentPath: "D:/",
            readOnly: true,
            entries: [],
          },
        ];
    return new Map(
      seed.map((node) => [
        node.path,
        {
          ...node,
          entries: node.entries.map((entry) => ({ ...entry })),
        },
      ]),
    );
  };

  const localMockDirTree = createInitialMockDirTree(false);
  const remoteMockDirTree = createInitialMockDirTree(true);

  const normalizeMockHostPathKey = (isRemote: boolean, raw: string): string => {
    const homePath = isRemote ? "/home/remote-dev" : "C:/Users/mock";
    let s = raw.trim().replace(/\\/g, "/");
    if (!s || s === "~") return homePath;
    if (s.startsWith("~/")) {
      const tail = s.slice(2).replace(/^\/+/, "");
      s = tail ? `${homePath}/${tail}` : homePath;
    }
    if (/^[a-zA-Z]:$/.test(s)) {
      return `${s.toUpperCase()}/`;
    }
    if (/^[a-zA-Z]:\/$/.test(s)) {
      return s.toUpperCase();
    }
    if (/^[a-zA-Z]:/.test(s)) {
      s = `${s.slice(0, 1).toUpperCase()}${s.slice(1)}`;
    }
    if (s !== "/" && !/^[A-Z]:\/$/.test(s)) {
      s = s.replace(/\/+$/, "");
    }
    return s;
  };

  const resolveMockHostDirectories = (
    isRemote: boolean,
    rawPath: string | null | undefined,
  ): HostListDirectoriesResult | null => {
    const homePath = isRemote ? "/home/remote-dev" : "C:/Users/mock";
    const roots = isRemote ? ["/"] : ["C:/", "D:/"];
    const tree = isRemote ? remoteMockDirTree : localMockDirTree;
    const key =
      rawPath && rawPath.trim().length > 0
        ? normalizeMockHostPathKey(isRemote, rawPath)
        : homePath;
    const hit = tree.get(key);
    if (!hit) {
      return null;
    }
    return {
      currentPath: hit.path,
      parentPath: hit.parentPath,
      homePath,
      roots,
      entries: [...hit.entries],
      truncated: false,
    };
  };

  const createMockHostDirectory = (
    isRemote: boolean,
    rawParentPath: string,
    rawName: string,
  ):
    | { readonly ok: true; readonly result: HostCreateDirectoryResult }
    | { readonly ok: false; readonly message: string } => {
    const trimmedParent = rawParentPath.trim();
    if (!trimmedParent || trimmedParent.includes("\0")) {
      return { ok: false, message: "宿主机父目录不存在、不是有效目录或无法访问" };
    }
    const nameErr = validateNewDirectoryName(rawName);
    if (nameErr) {
      return {
        ok: false,
        message:
          "文件夹名称不合法：请勿包含空白、. / ..、路径分隔符、控制字符、特殊非法字符、尾部点或空格及系统保留名称",
      };
    }
    const tree = isRemote ? remoteMockDirTree : localMockDirTree;
    const parentKey = normalizeMockHostPathKey(isRemote, trimmedParent);
    const parentNode = tree.get(parentKey);
    if (!parentNode) {
      return { ok: false, message: "宿主机父目录不存在、不是有效目录或无法访问" };
    }
    if (parentNode.readOnly) {
      return { ok: false, message: "宿主机父目录无写入权限，无法创建文件夹" };
    }
    const existsConflict = parentNode.entries.some((entry) =>
      isRemote
        ? entry.name === rawName
        : entry.name.toLowerCase() === rawName.toLowerCase(),
    );
    if (existsConflict) {
      return { ok: false, message: "当前目录下已存在同名文件或文件夹" };
    }

    const childPath = parentNode.path.endsWith("/")
      ? `${parentNode.path}${rawName}`
      : `${parentNode.path}/${rawName}`;
    const newEntry: HostDirectoryEntryWire = {
      name: rawName,
      path: childPath,
      isGitRepo: false,
    };
    parentNode.entries = [...parentNode.entries, newEntry].sort((a, b) => {
      const aHidden = a.name.startsWith(".");
      const bHidden = b.name.startsWith(".");
      if (aHidden !== bHidden) return aHidden ? 1 : -1;
      const lowerCmp = a.name.toLowerCase().localeCompare(b.name.toLowerCase());
      if (lowerCmp !== 0) return lowerCmp;
      return a.name.localeCompare(b.name);
    });
    tree.set(childPath, {
      path: childPath,
      parentPath: parentNode.path,
      entries: [],
    });

    return {
      ok: true,
      result: {
        path: childPath,
        name: rawName,
        parentPath: parentNode.path,
      },
    };
  };

  interface MockNodeCommandChannel {
    readonly isRemote?: boolean | undefined;
    readonly canRead: () => boolean;
    readonly canWrite: () => boolean;
    readonly isLocalOwner: () => boolean;
    readonly getSessions: () => SessionSummary[];
    readonly setSessions: (next: SessionSummary[]) => void;
    readonly broadcastSessionsSummary: () => void;
    readonly getHistoryPages: (sessionId: string) => TimelineHistoryItem[][];
    readonly setHistoryPages: (sessionId: string, pages: TimelineHistoryItem[][]) => void;
    readonly deleteSessionData: (sessionId: string) => void;
    readonly emitDelta: (
      streamId: string,
      delta: TimelineDelta,
      mergeMode: "append" | "replace",
      anchorSeq: number,
    ) => void;
    readonly emitReset: (streamId: string, newGeneration: TimelineGenerationToken) => void;
    readonly respondOk: (requestId: string, response: CommandResponse) => void;
    readonly respondErr: (
      requestId: string,
      category: "unauthorized" | "invalid_request" | "capability_unsupported" | "internal_unavailable",
      message: string,
    ) => void;
    readonly getHarnessConfig?:
      | ((harnessId: string) => HarnessRuntimeConfigItem | undefined)
      | undefined;
    readonly onSpawnProcess?: (() => void) | undefined;
  }

  const updateApprovalCardInItems = (
    items: TimelineHistoryItem[],
    approvalId: string,
    outcome: "approved" | "cancelled",
    selectedOptionId: string | null,
    nextSeq: number,
  ): TimelineHistoryItem | null => {
    for (let i = 0; i < items.length; i += 1) {
      const it = items[i];
      if (it?.kind === "approval_card" && it.approvalCard?.approvalId === approvalId) {
        const updated: TimelineHistoryItem = {
          ...it,
          stamp: { ...it.stamp, eventSeq: nextSeq },
          isComplete: true,
          approvalCard: {
            ...it.approvalCard,
            status: outcome,
            selectedOptionId: outcome === "approved" ? selectedOptionId : null,
          },
        };
        items[i] = updated;
        return updated;
      }
    }
    return null;
  };

  const findElicitationCardInItems = (
    items: readonly TimelineHistoryItem[],
    elicitationId: string,
  ): TimelineHistoryItem | null => {
    for (const it of items) {
      if (
        it.kind === "elicitation_card" &&
        it.elicitationCard?.elicitationId === elicitationId
      ) {
        return it;
      }
    }
    return null;
  };

  const updateElicitationCardInItems = (
    items: TimelineHistoryItem[],
    elicitationId: string,
    status: "submitted" | "cancelled",
    submittedAnswer: ElicitationCardPayload["submittedAnswer"],
    nextSeq: number,
  ): TimelineHistoryItem | null => {
    for (let i = 0; i < items.length; i += 1) {
      const it = items[i];
      if (
        it?.kind === "elicitation_card" &&
        it.elicitationCard?.elicitationId === elicitationId
      ) {
        const updated: TimelineHistoryItem = {
          ...it,
          stamp: { ...it.stamp, eventSeq: nextSeq },
          isComplete: true,
          elicitationCard: {
            ...it.elicitationCard,
            status,
            submittedAnswer: submittedAnswer ?? null,
          },
        };
        items[i] = updated;
        return updated;
      }
    }
    return null;
  };

  const applyApprovalResolution = (
    ch: MockNodeCommandChannel,
    sessionId: string,
    approvalId: string,
    outcome: "approved" | "cancelled",
    selectedOptionId: string | null,
  ) => {
    const seq = ++eventSeqCounter;
    let matched: TimelineHistoryItem | null = null;
    for (const page of ch.getHistoryPages(sessionId)) {
      matched = updateApprovalCardInItems(page, approvalId, outcome, selectedOptionId, seq);
      if (matched) break;
    }
    if (!matched) {
      matched =
        updateApprovalCardInItems(sub1Page0, approvalId, outcome, selectedOptionId, seq) ??
        updateApprovalCardInItems(sub1Page1, approvalId, outcome, selectedOptionId, seq) ??
        updateApprovalCardInItems(nestedSubPage0, approvalId, outcome, selectedOptionId, seq) ??
        updateApprovalCardInItems(subShowcaseRunningPage0, approvalId, outcome, selectedOptionId, seq) ??
        updateApprovalCardInItems(subShowcaseRunningPage1, approvalId, outcome, selectedOptionId, seq) ??
        updateApprovalCardInItems(subShowcaseFailedPage0, approvalId, outcome, selectedOptionId, seq);
    }

    const fallback =
      approvalId === "appr-main-4"
        ? {
            itemKey: "alpha-appr-main",
            anchorSeq: 14,
            turnIndex: 1,
            subagentSessionId: null as string | null,
            baseCard: makeApprovalCard(
              "appr-main-4",
              "tc-main-exec",
              "run_command: cargo build",
              null,
              4,
            ),
          }
        : approvalId === "appr-local-cancel"
          ? {
              itemKey: "alpha-appr-cancel",
              anchorSeq: 17,
              turnIndex: 1,
              subagentSessionId: null as string | null,
              baseCard: makeApprovalCard(
                "appr-local-cancel",
                "tc-local-cancel",
                "write_temp_file",
                null,
                2,
              ),
            }
          : approvalId === "appr-grandchild-1"
            ? {
                itemKey: "nested-appr-grandchild",
                anchorSeq: 2,
                turnIndex: 0,
                subagentSessionId: "sub-nested-2" as string | null,
                baseCard: makeApprovalCard(
                  "appr-grandchild-1",
                  "tc-grandchild-check",
                  "git_status",
                  "sub-nested-2",
                  2,
                ),
              }
            : {
                itemKey: "alpha-appr-sub",
                anchorSeq: 3,
                turnIndex: 0,
                subagentSessionId: "sub-sec-1" as string | null,
                baseCard: makeApprovalCard(
                  "appr-sub-2",
                  "tc-sub-read",
                  "inspect_config",
                  "sub-sec-1",
                  2,
                ),
              };

    const resolvedCard = matched?.approvalCard ?? {
      ...fallback.baseCard,
      status: outcome,
      selectedOptionId: outcome === "approved" ? selectedOptionId : null,
    };
    const outerSubId =
      matched?.subagentSessionId ??
      resolvedCard.subagentSessionId ??
      fallback.subagentSessionId;

    ch.emitDelta(
      sessionId,
      {
        itemKey: matched?.itemKey ?? fallback.itemKey,
        kind: "approval_card",
        turnIndex: matched?.turnIndex ?? fallback.turnIndex,
        isComplete: true,
        textDelta: null,
        subagentSessionId: outerSubId,
        approvalCard: {
          ...resolvedCard,
          subagentSessionId: outerSubId,
        },
      },
      "replace",
      matched?.stamp.anchorSeq ?? fallback.anchorSeq,
    );
    ch.setSessions(
      ch.getSessions().map((s) =>
        s.sessionId === sessionId
          ? { ...s, pendingApprovals: Math.max(0, s.pendingApprovals - 1) }
          : s,
      ),
    );
    ch.broadcastSessionsSummary();
  };

  /** 本机与远程节点复用的会话与工作区命令处理器（严格执行读/写权限）。 */
  const handleSharedSessionWorkspaceCommand = (
    ch: MockNodeCommandChannel,
    requestId: string,
    command: CommandPayload,
  ): boolean => {
    switch (command.action) {
      case "session_list": {
        if (!ch.canRead()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无会话读取权限");
          return true;
        }
        const list = command.payload.includeArchived
          ? ch.getSessions()
          : ch.getSessions().filter((s) => !s.archived);
        ch.respondOk(requestId, {
          action: "session_list",
          data: { sessions: [...list] },
        });
        return true;
      }

      case "session_create": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无会话写入权限");
          return true;
        }
        const p = command.payload;
        const harnessCfg = ch.getHarnessConfig?.(p.harnessId);
        if (harnessCfg && !harnessCfg.enabled) {
          ch.respondErr(
            requestId,
            "capability_unsupported",
            `Harness "${p.harnessId}" 在当前节点已被禁用`,
          );
          return true;
        }
        if (p.workspacePath.includes("__nonexistent__")) {
          ch.respondErr(requestId, "invalid_request", "目标工作区目录不存在");
          return true;
        }
        const createdCaps = harnessCfg?.capabilities ?? mockCapabilitiesFor(p.harnessId);
        if (p.model !== undefined && p.model !== null) {
          const trimmedModel = p.model.trim();
          if (!trimmedModel) {
            ch.respondErr(requestId, "invalid_request", "模型标识不能为空");
            return true;
          }
          if (createdCaps.models.length > 0 && !createdCaps.models.includes(trimmedModel)) {
            ch.respondErr(
              requestId,
              "invalid_request",
              `当前节点驱动 ${p.harnessId} 不支持模型 ${trimmedModel}`,
            );
            return true;
          }
        }
        if (p.permissionMode !== undefined && p.permissionMode !== null) {
          const trimmedMode = p.permissionMode.trim();
          if (!trimmedMode) {
            ch.respondErr(requestId, "invalid_request", "权限模式标识不能为空");
            return true;
          }
          if (createdCaps.permissionModes.length === 0) {
            ch.respondErr(
              requestId,
              "capability_unsupported",
              `当前节点驱动 ${p.harnessId} 不支持配置初始权限模式`,
            );
            return true;
          }
          if (!createdCaps.permissionModes.some((m) => m.id === trimmedMode)) {
            ch.respondErr(
              requestId,
              "invalid_request",
              `当前节点驱动 ${p.harnessId} 不支持权限模式 ${trimmedMode}`,
            );
            return true;
          }
        }
        sessionSeq += 1;
        ch.onSpawnProcess?.();
        const newId = `sess-created-${sessionSeq}`;
        const newGen = `gen-created-${sessionSeq}` as TimelineGenerationToken;
        const useWorktree = p.useWorktree === true;
        const branchName = p.newBranch?.trim() || (useWorktree ? `auri/${newId}` : p.baseBranch?.trim() || "main");
        const createdSummary: SessionSummary = {
          sessionId: newId,
          workspacePath: p.workspacePath,
          harnessId: p.harnessId,
          title: p.title ?? `会话 ${sessionSeq}`,
          generation: newGen,
          isRunning: false,
          pendingApprovals: 0,
          queuedInputs: 0,
          archived: false,
          capabilities: createdCaps,
          model: p.model !== undefined ? p.model : (createdCaps.defaultModel ?? null),
          permissionMode:
            p.permissionMode !== undefined
              ? p.permissionMode
              : (createdCaps.defaultPermissionMode ?? null),
          gitBranch: branchName,
          isWorktree: useWorktree,
          worktreePath: useWorktree ? `${p.workspacePath}/.worktrees/${newId}` : null,
          worktreeCleaned: false,
        };
        ch.setSessions([createdSummary, ...ch.getSessions()]);
        ch.setHistoryPages(newId, [[]]);
        ch.respondOk(requestId, {
          action: "session_create",
          data: { sessionId: newId, generation: newGen, capabilities: createdCaps },
        });
        ch.broadcastSessionsSummary();
        return true;
      }

      case "session_rename": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无会话重命名权限");
          return true;
        }
        const p = command.payload;
        const existing = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!existing) {
          ch.respondErr(requestId, "invalid_request", `未找到会话：${p.sessionId}`);
          return true;
        }
        const trimmed = p.title?.trim() ?? "";
        const updated: SessionSummary = {
          ...existing,
          title: trimmed.length > 0 ? trimmed : null,
        };
        ch.setSessions(
          ch.getSessions().map((s) => (s.sessionId === p.sessionId ? updated : s)),
        );
        ch.broadcastSessionsSummary();
        ch.respondOk(requestId, {
          action: "session_rename",
          data: updated,
        });
        return true;
      }

      case "session_config_update": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无会话配置变更权限");
          return true;
        }
        const p = command.payload;
        const existing = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!existing) {
          ch.respondErr(requestId, "invalid_request", `未找到会话：${p.sessionId}`);
          return true;
        }
        let nextModel = existing.model ?? existing.capabilities.defaultModel ?? null;
        let nextPermissionMode =
          existing.permissionMode ?? existing.capabilities.defaultPermissionMode ?? null;

        if (p.model !== undefined && p.model !== null) {
          const cleanModel = p.model.trim();
          if (
            !cleanModel ||
            (existing.capabilities.models.length > 0 &&
              !existing.capabilities.models.includes(cleanModel))
          ) {
            ch.respondErr(requestId, "invalid_request", `不支持的模型标识：${p.model}`);
            return true;
          }
          nextModel = cleanModel;
        }

        if (p.permissionMode !== undefined && p.permissionMode !== null) {
          if (existing.capabilities.permissionModes.length === 0) {
            ch.respondErr(
              requestId,
              "capability_unsupported",
              `驱动 ${existing.harnessId} 不支持运行时切换权限模式`,
            );
            return true;
          }
          const validMode = existing.capabilities.permissionModes.some(
            (m) => m.id === p.permissionMode,
          );
          if (!validMode) {
            ch.respondErr(
              requestId,
              "invalid_request",
              `不支持的权限模式：${p.permissionMode}`,
            );
            return true;
          }
          nextPermissionMode = p.permissionMode;
        }

        const updated: SessionSummary = {
          ...existing,
          model: nextModel,
          permissionMode: nextPermissionMode,
        };
        ch.setSessions(
          ch.getSessions().map((s) => (s.sessionId === p.sessionId ? updated : s)),
        );
        ch.broadcastSessionsSummary();
        ch.respondOk(requestId, {
          action: "session_config_update",
          data: updated,
        });
        return true;
      }

      case "session_fork": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无派生会话权限");
          return true;
        }
        const p = command.payload;
        const source = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!source) {
          ch.respondErr(requestId, "invalid_request", `未找到源会话：${p.sessionId}`);
          return true;
        }
        if (!source.capabilities.supportsFork) {
          ch.respondErr(
            requestId,
            "capability_unsupported",
            `驱动 ${source.harnessId} 不支持 session_fork`,
          );
          return true;
        }
        sessionSeq += 1;
        const forkedSessionId = `sess-fork-${sessionSeq}`;
        const generation = `gen-fork-${sessionSeq}` as TimelineGenerationToken;
        const useWorktree = p.useWorktree === true;
        const branchName =
          p.newBranch?.trim() ||
          (useWorktree ? `fork/${forkedSessionId}` : p.baseBranch?.trim() || source.gitBranch || "main");
        const forkedSummary: SessionSummary = {
          ...source,
          sessionId: forkedSessionId,
          title: source.title ? `${source.title} (Fork)` : `派生会话 ${sessionSeq}`,
          generation,
          isRunning: false,
          pendingApprovals: 0,
          queuedInputs: 0,
          archived: false,
          gitBranch: branchName,
          isWorktree: useWorktree,
          worktreePath: useWorktree
            ? `${source.workspacePath}/.worktrees/${forkedSessionId}`
            : null,
          worktreeCleaned: false,
        };
        const clonedPages = ch
          .getHistoryPages(p.sessionId)
          .map((page) => page.map((item) => ({ ...item, stamp: { ...item.stamp, generation } })));
        ch.setSessions([forkedSummary, ...ch.getSessions()]);
        ch.setHistoryPages(forkedSessionId, clonedPages);
        ch.broadcastSessionsSummary();
        ch.respondOk(requestId, {
          action: "session_fork",
          data: {
            sourceSessionId: p.sessionId,
            forkedSessionId,
            generation,
          },
        });
        return true;
      }

      case "session_steer": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无实时插话权限");
          return true;
        }
        const p = command.payload;
        const sess = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!sess) {
          ch.respondErr(requestId, "invalid_request", `未找到会话：${p.sessionId}`);
          return true;
        }
        if (!sess.capabilities.supportsSteer) {
          ch.respondErr(
            requestId,
            "capability_unsupported",
            `驱动 ${sess.harnessId} 不支持 session_steer`,
          );
          return true;
        }
        const seq = ++eventSeqCounter;
        const anchor = ++nextAnchorSeq;
        ch.respondOk(requestId, {
          action: "session_steer",
          data: {
            sessionId: p.sessionId,
            runId: `run-steer-${seq}`,
            turnId: `turn-steer-${seq}`,
          },
        });
        ch.emitDelta(
          p.sessionId,
          {
            itemKey: `steer-${anchor}`,
            kind: "user_prompt",
            turnIndex: 2,
            isComplete: true,
            textDelta: p.text,
            subagentSessionId: null,
          },
          "replace",
          anchor,
        );
        return true;
      }

      case "session_revert": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无历史回退权限");
          return true;
        }
        const p = command.payload;
        const sess = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!sess) {
          ch.respondErr(requestId, "invalid_request", `未找到会话：${p.sessionId}`);
          return true;
        }
        if (!sess.capabilities.supportsRevert) {
          ch.respondErr(
            requestId,
            "capability_unsupported",
            `驱动 ${sess.harnessId} 不支持 session_revert`,
          );
          return true;
        }
        if (!Number.isInteger(p.beforeTurnIndex) || p.beforeTurnIndex < 0) {
          ch.respondErr(requestId, "invalid_request", "无效的回退轮次索引");
          return true;
        }
        if (!ch.isRemote && historyFixture?.sessionId === p.sessionId) {
          if (historyFixture.rejectRevert) {
            ch.respondErr(requestId, "internal_unavailable", "回退失败");
            return true;
          }
          revertedId = p.sessionId;
          historyFixture = undefined;
        }
        const nextGen = `gen-revert-${++eventSeqCounter}` as TimelineGenerationToken;
        const prunedPages = ch
          .getHistoryPages(p.sessionId)
          .map((page) =>
            page
              .filter((item) => item.turnIndex < p.beforeTurnIndex)
              .map((item) => ({ ...item, stamp: { ...item.stamp, generation: nextGen } })),
          );
        ch.setHistoryPages(p.sessionId, prunedPages.length > 0 ? prunedPages : [[]]);
        ch.setSessions(
          ch.getSessions().map((s) =>
            s.sessionId === p.sessionId ? { ...s, generation: nextGen } : s,
          ),
        );
        ch.emitReset(p.sessionId, nextGen);
        ch.broadcastSessionsSummary();
        ch.respondOk(requestId, {
          action: "session_revert",
          data: {
            sessionId: p.sessionId,
            generation: nextGen,
            revertedToTurnIndex: p.beforeTurnIndex,
            filesystemUnchanged: true,
          },
        });
        return true;
      }

      case "session_review": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无代码审查权限");
          return true;
        }
        const p = command.payload;
        const sess = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!sess) {
          ch.respondErr(requestId, "invalid_request", `未找到会话：${p.sessionId}`);
          return true;
        }
        if (!sess.capabilities.supportsReview) {
          ch.respondErr(
            requestId,
            "capability_unsupported",
            `驱动 ${sess.harnessId} 不支持 session_review`,
          );
          return true;
        }
        if (sess.archived) {
          ch.respondErr(requestId, "invalid_request", "已归档会话不支持启动代码审查");
          return true;
        }
        if (sess.isRunning || sess.queuedInputs > 0) {
          ch.respondErr(requestId, "invalid_request", "当前会话忙碌或存在排队输入，无法启动代码审查");
          return true;
        }

        let promptSummary = "[代码审查] 未提交变更";
        let detailSummary = "目标：当前工作区未提交变更（uncommittedChanges）";
        switch (p.target.type) {
          case "uncommittedChanges":
            break;
          case "baseBranch": {
            const branch = p.target.branch.trim();
            if (!branch) {
              ch.respondErr(requestId, "invalid_request", "baseBranch 目标必须指定非空分支名");
              return true;
            }
            promptSummary = `[代码审查] 对比基准分支：${branch}`;
            detailSummary = `目标：对比基准分支 ${branch}`;
            break;
          }
          case "commit": {
            const sha = p.target.sha.trim();
            if (!sha) {
              ch.respondErr(requestId, "invalid_request", "commit 目标必须指定非空提交哈希");
              return true;
            }
            const cleanTitle = p.target.title?.trim();
            promptSummary = cleanTitle
              ? `[代码审查] 指定提交 ${sha}（${cleanTitle}）`
              : `[代码审查] 指定提交 ${sha}`;
            detailSummary = cleanTitle
              ? `目标：提交 ${sha}（${cleanTitle}）`
              : `目标：提交 ${sha}`;
            break;
          }
          case "custom": {
            const instructions = p.target.instructions.trim();
            if (!instructions) {
              ch.respondErr(requestId, "invalid_request", "custom 目标必须提供审查指令");
              return true;
            }
            promptSummary = "[代码审查] 自定义审查指令";
            detailSummary = `目标：自定义指令（长度 ${instructions.length} 字符）`;
            break;
          }
        }

        const runId = `run-review-${++eventSeqCounter}`;
        ch.respondOk(requestId, {
          action: "session_review",
          data: {
            sessionId: p.sessionId,
            runId,
            generation: sess.generation,
          },
        });
        const pages = ch.getHistoryPages(p.sessionId);
        const maxTurn = pages
          .flat()
          .reduce((max, item) => Math.max(max, item.turnIndex), 0);
        const reviewTurnIndex = maxTurn + 1;

        const promptAnchor = ++nextAnchorSeq;
        ch.emitDelta(
          p.sessionId,
          {
            itemKey: `review-prompt-${promptAnchor}`,
            kind: "user_prompt",
            turnIndex: reviewTurnIndex,
            isComplete: true,
            textDelta: promptSummary,
            subagentSessionId: null,
          },
          "replace",
          promptAnchor,
        );

        const messageAnchor = ++nextAnchorSeq;
        ch.emitDelta(
          p.sessionId,
          {
            itemKey: `review-msg-${messageAnchor}`,
            kind: "assistant_message",
            turnIndex: reviewTurnIndex,
            isComplete: true,
            textDelta: `已完成原生代码审查（${p.target.type}）：${detailSummary}，未发现阻断级问题，关键变更已汇总至下方 FileDiff。`,
            subagentSessionId: null,
          },
          "replace",
          messageAnchor,
        );

        const diffAnchor = ++nextAnchorSeq;
        ch.emitDelta(
          p.sessionId,
          {
            itemKey: `review-diff-${diffAnchor}`,
            kind: "file_diff",
            turnIndex: reviewTurnIndex,
            isComplete: true,
            textDelta: `内联代码审查完成（${p.target.type}）`,
            subagentSessionId: null,
            fileDiff: sampleFileDiffFixture,
          },
          "replace",
          diffAnchor,
        );
        return true;
      }

      case "session_archive": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无会话归档权限");
          return true;
        }
        const p = command.payload;
        ch.setSessions(
          ch.getSessions().map((s) => {
            if (s.sessionId !== p.sessionId) return s;
            const shouldClean = p.archived && p.cleanupWorktree === true && s.isWorktree;
            return {
              ...s,
              archived: p.archived,
              ...(shouldClean ? { worktreeCleaned: true, worktreePath: null } : {}),
            };
          }),
        );
        ch.broadcastSessionsSummary();
        ch.respondOk(requestId, {
          action: "session_archive",
          data: { sessionId: p.sessionId, archived: p.archived },
        });
        return true;
      }

      case "session_delete_hard": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无会话删除权限");
          return true;
        }
        const p = command.payload;
        ch.setSessions(ch.getSessions().filter((s) => s.sessionId !== p.sessionId));
        ch.deleteSessionData(p.sessionId);
        ch.broadcastSessionsSummary();
        ch.respondOk(requestId, {
          action: "session_delete_hard",
          data: {
            sessionId: p.sessionId,
            deleted: true,
            nativeDeleteAttempted: false,
            nativeDeleteSucceeded: false,
          },
        });
        return true;
      }

      case "approval_decide": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无审批裁决权限");
          return true;
        }
        const p = command.payload;
        const finishDecide = () => {
          const outcome = p.decision.outcome === "selected" ? "approved" : "cancelled";
          const optionId =
            p.decision.outcome === "selected" ? p.decision.optionId : null;
          applyApprovalResolution(ch, p.sessionId, p.approvalId, outcome, optionId);
          ch.respondOk(requestId, {
            action: "approval_decide",
            data: {
              sessionId: p.sessionId,
              approvalId: p.approvalId,
              applied: true,
            },
          });
        };
        if (approvalDelayMs > 0) {
          setTimeout(finishDecide, approvalDelayMs);
        } else {
          finishDecide();
        }
        return true;
      }

      case "elicitation_respond": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无提问响应权限");
          return true;
        }
        const p = command.payload;
        if (
          p.decision.kind !== "submit" &&
          p.decision.kind !== "url_auth_completed" &&
          p.decision.kind !== "cancelled"
        ) {
          ch.respondErr(requestId, "invalid_request", "无效的结构化提问裁决类型");
          return true;
        }
        const nextStatus =
          p.decision.kind === "cancelled" ? "cancelled" : "submitted";
        const submittedAnswer =
          p.decision.kind === "submit"
            ? {
                answers: p.decision.answers.map((a) => ({
                  questionId: a.questionId,
                  selectedOptionIds: [...a.selectedOptionIds],
                })),
                customNote: p.decision.customNote ?? null,
              }
            : null;
        let existing: TimelineHistoryItem | null = null;
        for (const page of ch.getHistoryPages(p.sessionId)) {
          existing = findElicitationCardInItems(page, p.elicitationId);
          if (existing) break;
        }
        if (!existing) {
          existing =
            findElicitationCardInItems(sub1Page0, p.elicitationId) ??
            findElicitationCardInItems(nestedSubPage0, p.elicitationId) ??
            findElicitationCardInItems(subShowcaseRunningPage0, p.elicitationId);
        }
        if (!existing || !existing.elicitationCard) {
          ch.respondErr(
            requestId,
            "invalid_request",
            `未找到结构化提问卡：${p.elicitationId}`,
          );
          return true;
        }
        if (existing.elicitationCard.mode === "url" && !ch.isLocalOwner()) {
          ch.respondErr(
            requestId,
            "unauthorized",
            "仅宿主机本机桌面所有者可裁决外部网页授权请求",
          );
          return true;
        }
        const seq = ++eventSeqCounter;
        let matched: TimelineHistoryItem | null = null;
        for (const page of ch.getHistoryPages(p.sessionId)) {
          matched = updateElicitationCardInItems(
            page,
            p.elicitationId,
            nextStatus,
            submittedAnswer,
            seq,
          );
          if (matched) break;
        }
        if (!matched) {
          matched =
            updateElicitationCardInItems(sub1Page0, p.elicitationId, nextStatus, submittedAnswer, seq) ??
            updateElicitationCardInItems(nestedSubPage0, p.elicitationId, nextStatus, submittedAnswer, seq) ??
            updateElicitationCardInItems(subShowcaseRunningPage0, p.elicitationId, nextStatus, submittedAnswer, seq);
        }
        if (!matched || !matched.elicitationCard) {
          ch.respondErr(
            requestId,
            "invalid_request",
            `未找到结构化提问卡：${p.elicitationId}`,
          );
          return true;
        }
        const outerSubId =
          matched.subagentSessionId ?? matched.elicitationCard.subagentSessionId ?? null;
        ch.emitDelta(
          p.sessionId,
          {
            itemKey: matched.itemKey,
            kind: "elicitation_card",
            turnIndex: matched.turnIndex,
            isComplete: true,
            textDelta: null,
            subagentSessionId: outerSubId,
            elicitationCard: matched.elicitationCard,
          },
          "replace",
          matched.stamp.anchorSeq,
        );
        ch.respondOk(requestId, {
          action: "elicitation_respond",
          data: {
            sessionId: p.sessionId,
            elicitationId: p.elicitationId,
            status: nextStatus,
          },
        });
        return true;
      }

      case "elicitation_open_url": {
        if (!ch.isLocalOwner()) {
          ch.respondErr(requestId, "unauthorized", "仅本机桌面所有者可执行外部网页授权跳转");
          return true;
        }
        const p = command.payload;
        const seq = ++eventSeqCounter;
        let matched: TimelineHistoryItem | null = null;
        for (const page of ch.getHistoryPages(p.sessionId)) {
          for (let i = 0; i < page.length; i += 1) {
            const it = page[i];
            if (
              it?.kind === "elicitation_card" &&
              it.elicitationCard?.elicitationId === p.elicitationId &&
              it.elicitationCard.mode === "url" &&
              it.elicitationCard.status === "pending" &&
              it.elicitationCard.urlAuth
            ) {
              const updated: TimelineHistoryItem = {
                ...it,
                stamp: { ...it.stamp, eventSeq: seq },
                elicitationCard: {
                  ...it.elicitationCard,
                  urlAuth: { ...it.elicitationCard.urlAuth, browserOpened: true },
                },
              };
              page[i] = updated;
              matched = updated;
              break;
            }
          }
          if (matched) break;
        }
        if (!matched || !matched.elicitationCard) {
          ch.respondErr(requestId, "invalid_request", `未找到待决外部授权卡：${p.elicitationId}`);
          return true;
        }
        ch.emitDelta(
          p.sessionId,
          {
            itemKey: matched.itemKey,
            kind: "elicitation_card",
            turnIndex: matched.turnIndex,
            isComplete: false,
            textDelta: null,
            subagentSessionId: matched.subagentSessionId ?? null,
            elicitationCard: matched.elicitationCard,
          },
          "replace",
          matched.stamp.anchorSeq,
        );
        ch.respondOk(requestId, {
          action: "elicitation_open_url",
          data: {
            sessionId: p.sessionId,
            elicitationId: p.elicitationId,
            opened: true,
          },
        });
        return true;
      }

      case "blob_lease_release": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无租约释放权限");
          return true;
        }
        releasedBlobIds.push(command.payload.blobId);
        ch.respondOk(requestId, {
          action: "blob_lease_release",
          data: { accepted: true },
        });
        return true;
      }

      case "workspace_files_list": {
        if (!ch.canRead()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无工作区文件列举权限");
          return true;
        }
        const p = command.payload;
        if (p.pathPrefix && isUnsafeWorkspacePath(p.pathPrefix)) {
          ch.respondErr(requestId, "invalid_request", "非法的路径前缀参数");
          return true;
        }
        const prefix = p.pathPrefix?.trim() || "";
        const filtered = workspaceFileFixtures
          .filter((f) => (p.changedOnly ? f.changeKind !== null : true))
          .filter((f) => (prefix ? f.path.startsWith(prefix) : true))
          .map<WorkspaceFileEntryWire>((f) => ({
            path: f.path,
            changeKind: f.changeKind,
            additions: f.additions,
            deletions: f.deletions,
          }));
        ch.respondOk(requestId, {
          action: "workspace_files_list",
          data: {
            sessionId: p.sessionId,
            files: filtered,
            truncated: false,
            totalCount: filtered.length,
          },
        });
        return true;
      }

      case "workspace_read_file": {
        if (!ch.canRead()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无工作区只读访问权限");
          return true;
        }
        const p = command.payload;
        if (isUnsafeWorkspacePath(p.path)) {
          ch.respondErr(
            requestId,
            "invalid_request",
            "非法工作区相对路径：禁止绝对路径或 ../ 路径穿越",
          );
          return true;
        }
        const file = workspaceFileFixtures.find((f) => f.path === p.path);
        if (!file) {
          ch.respondErr(requestId, "invalid_request", `未找到工作区文件：${p.path}`);
          return true;
        }

        let result: WorkspaceReadFileResult;
        if (
          file.byteLen > WORKSPACE_READ_FILE_MAX_BYTES ||
          (p.includeBase && (file.baseByteLen ?? 0) > WORKSPACE_READ_FILE_MAX_BYTES)
        ) {
          result = {
            sessionId: p.sessionId,
            path: file.path,
            content: null,
            baseContent: null,
            contentBlobId: null,
            baseContentBlobId: null,
            isBinary: false,
            exceedsSizeLimit: true,
            byteLen: file.byteLen,
            baseByteLen: null,
          };
        } else if (file.isBinary) {
          result = {
            sessionId: p.sessionId,
            path: file.path,
            content: null,
            baseContent: null,
            contentBlobId: null,
            baseContentBlobId: null,
            isBinary: true,
            exceedsSizeLimit: false,
            byteLen: file.byteLen,
            baseByteLen: null,
          };
        } else {
          const baseBytes = p.includeBase ? (file.baseByteLen ?? 0) : 0;
          const totalBytes = file.byteLen + baseBytes;
          if (totalBytes <= WORKSPACE_READ_FILE_INLINE_MAX_BYTES) {
            result = {
              sessionId: p.sessionId,
              path: file.path,
              content: file.content,
              baseContent: p.includeBase ? file.baseContent : null,
              contentBlobId: null,
              baseContentBlobId: null,
              isBinary: false,
              exceedsSizeLimit: false,
              byteLen: file.byteLen,
              baseByteLen: p.includeBase ? file.baseByteLen : null,
            };
          } else {
            result = {
              sessionId: p.sessionId,
              path: file.path,
              content: null,
              baseContent: null,
              contentBlobId: file.contentBlobId,
              baseContentBlobId: p.includeBase ? file.baseContentBlobId : null,
              isBinary: false,
              exceedsSizeLimit: false,
              byteLen: file.byteLen,
              baseByteLen: p.includeBase ? file.baseByteLen : null,
            };
          }
        }
        ch.respondOk(requestId, {
          action: "workspace_read_file",
          data: result,
        });
        return true;
      }

      case "host_list_directories": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无宿主机目录浏览权限");
          return true;
        }
        const resolved = resolveMockHostDirectories(Boolean(ch.isRemote), command.payload.path);
        if (!resolved) {
          ch.respondErr(requestId, "invalid_request", "目标目录不存在或不可读取");
          return true;
        }
        ch.respondOk(requestId, {
          action: "host_list_directories",
          data: resolved,
        });
        return true;
      }

      case "host_create_directory": {
        if (!ch.canWrite()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无宿主机目录创建权限");
          return true;
        }
        const outcome = createMockHostDirectory(
          Boolean(ch.isRemote),
          command.payload.parentPath,
          command.payload.name,
        );
        if (!outcome.ok) {
          ch.respondErr(requestId, "invalid_request", outcome.message);
          return true;
        }
        ch.respondOk(requestId, {
          action: "host_create_directory",
          data: outcome.result,
        });
        return true;
      }

      case "history_detail": {
        if (!ch.isRemote && historyFixture && ch.canRead() && command.payload.sessionId === (historyFixture.sessionId ?? "sess-alpha")) {
          const fixture = historyFixture;
          void fixture.read(command.payload).then(
            data => {
              ch.respondOk(requestId, { action: "history_detail", data });
              fixture.delivered(false);
            },
            () => {
              ch.respondErr(requestId, "internal_unavailable", "读取失败");
              fixture.delivered(true);
            },
          );
          return true;
        }
        if (!ch.canRead() || command.payload.revision !== "fixture") {
          ch.respondErr(requestId, "unauthorized", "读取失败");
          return true;
        }
        const first = command.payload.offset === 0;
        ch.respondOk(requestId, {
          action: "history_detail", data: {
            dataBase64: btoa(first ? "<script>" : "alert(1)</script>"),
            status: "complete", nextOffset: first ? 8 : null,
          },
        });
        return true;
      }
      case "session_history_page": {
        if (!ch.canRead()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无历史分页读取权限");
          return true;
        }
        const p = command.payload;
        if (!ch.isRemote && historyFixture && p.sessionId === (historyFixture.sessionId ?? "sess-alpha")) {
          const {items, boundary} = historyFixture;
          const scope = p.subagentSessionId ?? null;
          const delegation = ch.getHistoryPages(p.sessionId).flat().filter(i => i.itemKey === "alpha-sub-del-1");
          ch.respondOk(requestId, {
            action: "session_history_page", data: {
              sessionId: p.sessionId, generation: items[0]?.stamp.generation ?? GEN_ALPHA, subagentSessionId: scope,
              items: [...(scope ? [] : delegation), ...items.filter(i => i.subagentSessionId === scope)],
              persistedWatermarkSeq: boundary, boundarySeq: boundary,
              firstTurnComplete: true, lastTurnComplete: true, nextCursorTurn: null, hasWriteGap: false,
            },
          });
          return true;
        }
        if (p.sessionId === "sess-alpha" && (p.recoveryAfterSeq != null || p.recoveryId)) {
          const scope = p.subagentSessionId ?? null;
          const key = scope ? "child" : "main";
          const index = Number(p.continuation?.split("-")[1] ?? 0);
          alphaRequests.push(key + "-" + index);
          const seq = scope ? 207 + index : 206 - index;
          const last = index === (scope ? 3 : 5);
          const deliver = () => ch.respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId, generation: GEN_ALPHA, recoveryId: "alpha-recovery",
              subagentSessionId: scope, persistedWatermarkSeq: 210, boundarySeq: 210,
              firstTurn: 3, lastTurn: 3, hasWriteGap: false,
              firstTurnComplete: scope ? index === 0 : last, lastTurnComplete: scope ? last : index === 0,
              nextContinuation: last ? null : key + "-" + (index + 1), nextCursorTurn: null,
              requiredScopes: [null,"sub-sec-1"].map(subagentSessionId => ({subagentSessionId,requiredFromTurn:3,requiredThroughTurn:3})),
              items: [{
                itemKey: "recover-" + seq, text: "recovered-" + seq, subagentSessionId: scope,
                kind: "assistant_message", isComplete: true, mergeMode: "replace",
                turnIndex: 3, stamp: { generation: GEN_ALPHA, eventSeq: seq, anchorSeq: seq },
              }],
            },
          });
          if (index === 3) { pausedScope = key; pendingPage = deliver; } else deliver();
          return true;
        }
        if (p.sessionId === "sess-beta" && (p.recoveryAfterSeq != null || p.recoveryId)) {
          const page = Number(p.continuation ?? 0);
          const seq = 19 - page;
          ch.respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId, generation: GEN_BETA, recoveryId: "beta-recovery",
              subagentSessionId: null, persistedWatermarkSeq: 19, boundarySeq: 19,
              firstTurn: 2, lastTurn: 2, hasWriteGap: betaGap,
              firstTurnComplete: page === 3, lastTurnComplete: page === 0,
              nextContinuation: page < 3 ? String(page + 1) : null, nextCursorTurn: null,
              requiredScopes: [{ requiredFromTurn: 2, requiredThroughTurn: 2 }],
              items: [{
                itemKey: "beta-recovered-" + seq, text: "历史片段 " + seq,
                kind: "assistant_message", isComplete: true, mergeMode: "replace",
                turnIndex: 2, stamp: { generation: GEN_BETA, eventSeq: seq, anchorSeq: seq },
              }],
            },
          });
          return true;
        }
        if (p.subagentSessionId === "sub-sec-1") {
          const turn = p.cursorTurn ?? 0;
          const items = turn === 0 ? sub1Page0 : sub1Page1;
          ch.respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_ALPHA,
              subagentSessionId: "sub-sec-1",
              items,
              nextCursorTurn: turn === 0 ? 1 : null,
              persistedWatermarkSeq: 40,
              hasWriteGap: false,
            },
          });
          return true;
        }
        if (p.subagentSessionId === "sub-nested-2") {
          ch.respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_ALPHA,
              subagentSessionId: "sub-nested-2",
              items: nestedSubPage0,
              nextCursorTurn: null,
              persistedWatermarkSeq: 41,
              hasWriteGap: false,
            },
          });
          return true;
        }
        if (p.subagentSessionId === "sub-showcase-running") {
          const turn = p.cursorTurn ?? 0;
          const items = turn === 0 ? subShowcaseRunningPage0 : subShowcaseRunningPage1;
          ch.respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_SHOWCASE,
              subagentSessionId: "sub-showcase-running",
              items,
              nextCursorTurn: turn === 0 ? 1 : null,
              persistedWatermarkSeq: 43,
              hasWriteGap: false,
            },
          });
          return true;
        }
        if (p.subagentSessionId === "sub-showcase-failed") {
          ch.respondOk(requestId, {
            action: "session_history_page",
            data: {
              sessionId: p.sessionId,
              generation: GEN_SHOWCASE,
              subagentSessionId: "sub-showcase-failed",
              items: subShowcaseFailedPage0,
              nextCursorTurn: null,
              persistedWatermarkSeq: 45,
              hasWriteGap: false,
            },
          });
          return true;
        }
        const fault = !ch.isRemote && revertedId === p.sessionId ? refreshFault : undefined;
        if (fault === "error" || fault === "hold") {
          const fail = () => ch.respondErr(requestId, "internal_unavailable", "刷新失败");
          if (fault === "hold") heldRefresh.push(fail);
          else fail();
          return true;
        }
        const pages = ch.getHistoryPages(p.sessionId);
        const targetIdx =
          p.cursorTurn === null || p.cursorTurn === undefined
            ? Math.max(0, pages.length - 1)
            : Math.max(0, Math.min(pages.length - 1, p.cursorTurn));
        const items = pages[targetIdx] ?? [];
        const nextCursorTurn = targetIdx > 0 ? targetIdx - 1 : null;
        const sess = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        ch.respondOk(requestId, {
          action: "session_history_page",
          data: {
            sessionId: p.sessionId,
            generation: fault === "generation" ? GEN_ALPHA : sess?.generation ?? GEN_ALPHA,
            subagentSessionId: null,
            items,
            nextCursorTurn,
            persistedWatermarkSeq: items.length ? 15 : 0, boundarySeq: items.length ? 15 : 0,
            firstTurnComplete: true, lastTurnComplete: fault !== "incomplete",
            hasWriteGap: fault === "gap",
          },
        });
        return true;
      }

      case "session_subagents_list": {
        if (!ch.canRead()) {
          ch.respondErr(requestId, "unauthorized", "当前连接范围无子代理列表读取权限");
          return true;
        }
        const p = command.payload;
        const sess = ch.getSessions().find((s) => s.sessionId === p.sessionId);
        if (!ch.isRemote && revertedId === p.sessionId && deliverRejection) {
          deliverRejection();
          deliverRejection = undefined;
        }
        if (!ch.isRemote && revertedId === p.sessionId && refreshFault === "subagents") {
          ch.respondErr(requestId, "internal_unavailable", "子索引刷新失败");
          return true;
        }
        const allEntries = subagentsBySession.get(p.sessionId) ?? [];
        const targetParent = p.parentSessionId ?? p.sessionId;
        const filtered = allEntries.filter(
          (entry) => entry.parentSessionId === targetParent,
        );
        ch.respondOk(requestId, {
          action: "session_subagents_list",
          data: {
            sessionId: p.sessionId,
            generation: sess?.generation ?? GEN_ALPHA,
            subagents: filtered,
          },
        });
        return true;
      }

      default:
        return false;
    }
  };

  const localChannelContext: MockNodeCommandChannel = {
    canRead: hasReadScope,
    canWrite: hasWriteScope,
    isLocalOwner: () => grantedScope === "local_owner",
    getSessions: () => sessions,
    setSessions: (next) => {
      sessions = next;
    },
    broadcastSessionsSummary,
    getHistoryPages: (sessionId) => mainHistoryBySession.get(sessionId) ?? [[]],
    setHistoryPages: (sessionId, pages) => {
      mainHistoryBySession.set(sessionId, pages);
    },
    deleteSessionData: (sessionId) => {
      mainHistoryBySession.delete(sessionId);
      queuedPromptsBySession.delete(sessionId);
    },
    emitDelta: emitStreamDelta,
    emitReset: (streamId, newGeneration) => {
      for (const [subId, targetStreamId] of streamSubscriptions) {
        if (targetStreamId === streamId) {
          emitFrame({
            type: "stream_reset",
            subscriptionId: subId,
            generation: newGeneration,
          });
        }
      }
    },
    respondOk: (requestId, response) => respondOk(requestId, response),
    respondErr: (requestId, category, message) => {
      emitFrame({
        type: "command_result",
        requestId,
        outcome: { status: "err", category, message },
      });
    },
    getHarnessConfig: (harnessId) => {
      const st = harnessStates.get(harnessId);
      return st ? toRuntimeItem(harnessId, st) : undefined;
    },
    onSpawnProcess: () => {
      spawnedProcessCount += 1;
    },
  };

  const respondOk = (requestId: string, response: CommandResponse) => {
    emitFrame({
      type: "command_result",
      requestId,
      outcome: { status: "ok", response },
    });
  };

  const handleCommand = (requestId: string, command: CommandPayload) => {
    commandCalls.push({
      requestId,
      action: command.action,
      payload: command.payload,
      nodeId,
    });

    if (handleSharedSessionWorkspaceCommand(localChannelContext, requestId, command)) {
      return;
    }

    const rejectUnauthorized = (message: string) => {
      emitFrame({
        type: "command_result",
        requestId,
        outcome: {
          status: "err",
          category: "unauthorized",
          message,
        },
      });
    };

    const requireRead = () => {
      if (!hasReadScope()) {
        rejectUnauthorized("当前连接范围无会话读取权限");
        return false;
      }
      return true;
    };

    const requireWrite = () => {
      if (!hasWriteScope()) {
        rejectUnauthorized("当前连接范围无会话写入权限");
        return false;
      }
      return true;
    };

    const requireAdmin = () => {
      if (!hasAdminScope()) {
        rejectUnauthorized("缺少本机管理令牌");
        return false;
      }
      return true;
    };

    switch (command.action) {
      case "host_status":
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "host_status",
          data: {
            nodeId,
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0-preview",
            activeSessions: sessions.filter((s) => !s.archived).length,
            remoteGatewayEnabled,
            remoteListenAddr,
            remoteTlsSpkiFingerprint: remoteTlsSpki,
            identityFingerprint: mockIdentityFp,
            keyProtection: "os_protected_user_store",
            trustTamperedCount: tamperedRecordCount,
            effectiveLogLevel: "info",
            logLevelElevated: false,
          },
        });
        return;

      case "host_doctor":
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "host_doctor",
          data: {
            os: "windows",
            arch: "x86_64",
            dataDirOk: true,
            pathEntriesCount: 12,
            keyringAvailable: true,
            keyProtection: "os_protected_user_store",
            keyDegraded: false,
            trustTamperedCount: 0,
            harnesses: buildDoctorHarnesses(),
            effectiveLogLevel: "info",
            logLevelElevated: false,
          },
        });
        return;

      case "host_backup_create": {
        if (!requireAdmin()) return;
        const cleanOutput = command.payload.outputPath.trim();
        if (!cleanOutput) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "备份输出路径不能为空",
            },
          });
          return;
        }
        respondOk(requestId, {
          action: "host_backup_create",
          data: {
            outputPath: cleanOutput,
            nodeId,
            identityFingerprint: "fp-mock-auriga-node-0123456789abcdef",
            controlSchemaVersion: 4,
            controlDbSha256: "a".repeat(64),
            byteLen: 16384,
          },
        });
        return;
      }

      case "host_shutdown":
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "host_shutdown",
          data: { accepted: true },
        });
        return;

      case "external_sessions_list": {
        if (!requireRead()) return;
        const p = command.payload;
        if (externalListUnsupported || p.harnessId === "pi") {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "capability_unsupported",
              message: `Harness "${p.harnessId}" 不支持 session/list 外部原生会话列举`,
            },
          });
          return;
        }
        const filtered = externalSessions.filter((s) => s.harnessId === p.harnessId);
        const pageItems =
          p.cursor === "ext-page-2" ? filtered.slice(2) : filtered.slice(0, 2);
        const nextCursor =
          p.cursor !== "ext-page-2" && filtered.length > 2 ? "ext-page-2" : null;
        respondOk(requestId, {
          action: "external_sessions_list",
          data: {
            sessions: pageItems.map((item) => ({
              ...item,
              workspacePath: p.workspacePath || item.workspacePath,
            })),
            nextCursor,
          },
        });
        return;
      }

      case "external_session_preview": {
        if (!requireRead()) return;
        const p = command.payload;
        if (externalListUnsupported || p.harnessId === "pi") {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "capability_unsupported",
              message: `Harness "${p.harnessId}" 不支持 session/load 只读预览`,
            },
          });
          return;
        }
        const previewItems = externalPreviewsByNativeId.get(p.nativeSessionId) ?? [
          {
            kind: "assistant_message",
            text: `外部原生会话 ${p.nativeSessionId} 只读预览`,
            isComplete: true,
            subagentSessionId: null,
          },
        ];
        respondOk(requestId, {
          action: "external_session_preview",
          data: {
            nativeSessionId: p.nativeSessionId,
            items: [...previewItems],
            truncated: truncatedExternalPreviewIds.has(p.nativeSessionId),
          },
        });
        return;
      }

      case "external_session_prompt": {
        if (!requireWrite()) return;
        const p = command.payload;
        const existingExt = externalSessions.find(
          (s) => s.nativeSessionId === p.nativeSessionId && s.harnessId === p.harnessId,
        );
        let boundSessionId = existingExt?.registeredSessionId ?? null;
        let newlyRegistered = false;
        let generation = GEN_ALPHA;

        if (!boundSessionId) {
          sessionSeq += 1;
          spawnedProcessCount += 1;
          newlyRegistered = true;
          boundSessionId = `sess-ext-${sessionSeq}`;
          generation = `gen-ext-${sessionSeq}` as TimelineGenerationToken;
          const previewHistory: TimelineHistoryItem[] = (
            externalPreviewsByNativeId.get(p.nativeSessionId) ?? []
          ).map((item, idx) => ({
            stamp: { generation, eventSeq: idx + 1, anchorSeq: idx + 1 },
            turnIndex: 0,
            itemKey: `ext-hist-${boundSessionId}-${idx}`,
            kind: item.kind,
            mergeMode: "replace",
            isComplete: item.isComplete,
            text: item.text,
            subagentSessionId: item.subagentSessionId ?? null,
          }));
          const newSummary: SessionSummary = {
            sessionId: boundSessionId,
            workspacePath: p.workspacePath,
            harnessId: p.harnessId,
            title: p.title ?? existingExt?.title ?? p.nativeSessionId,
            generation,
            isRunning: Boolean(p.text && p.text.trim().length > 0),
            pendingApprovals: 0,
            queuedInputs: 0,
            archived: false,
            capabilities: mockCapabilitiesFor(p.harnessId),
            isWorktree: false,
            worktreeCleaned: false,
          };
          sessions = [newSummary, ...sessions];
          mainHistoryBySession.set(boundSessionId, [previewHistory]);
          externalSessions = externalSessions.map((entry) =>
            entry.nativeSessionId === p.nativeSessionId
              ? { ...entry, registeredSessionId: boundSessionId }
              : entry,
          );
          broadcastSessionsSummary();
        } else {
          const existingSess = sessions.find((s) => s.sessionId === boundSessionId);
          generation = existingSess?.generation ?? GEN_ALPHA;
        }

        const promptText = p.text?.trim() ?? "";
        const runId = promptText.length > 0 ? `run-ext-${++eventSeqCounter}` : null;
        respondOk(requestId, {
          action: "external_session_prompt",
          data: {
            sessionId: boundSessionId,
            generation,
            runId,
            newlyRegistered,
          },
        });
        if (promptText.length > 0) {
          const anchor = ++nextAnchorSeq;
          const newUserItem: TimelineHistoryItem = {
            stamp: { generation, eventSeq: ++eventSeqCounter, anchorSeq: anchor },
            turnIndex: 1,
            itemKey: `ext-user-${anchor}`,
            kind: "user_prompt",
            mergeMode: "replace",
            isComplete: true,
            text: promptText,
            subagentSessionId: null,
          };
          const pages = mainHistoryBySession.get(boundSessionId) ?? [[]];
          const lastIdx = Math.max(0, pages.length - 1);
          const updatedLast = [...(pages[lastIdx] ?? []), newUserItem];
          pages[lastIdx] = updatedLast;
          mainHistoryBySession.set(boundSessionId, pages);
          emitStreamDelta(
            boundSessionId,
            {
              itemKey: newUserItem.itemKey,
              kind: "user_prompt",
              turnIndex: 1,
              isComplete: true,
              textDelta: promptText,
              subagentSessionId: null,
            },
            "replace",
            anchor,
          );
        }
        return;
      }

      case "session_prompt": {
        if (!requireWrite()) return;
        if (nextPromptError) {
          const { category, message, hold } = nextPromptError;
          nextPromptError = undefined;
          const reject = () => localChannelContext.respondErr(requestId, category, message);
          if (hold) heldPrompt = reject;
          else reject();
          return;
        }
        const p = command.payload;
        const existing = sessions.find((s) => s.sessionId === p.sessionId);
        const wasRunning = existing?.isRunning ?? false;
        if (!wasRunning && hasPendingGatesForSession(p.sessionId)) {
          localChannelContext.respondErr(
            requestId,
            "invalid_request",
            "当前会话存在未决提问或待审批门禁且后台未运行，请先完成裁决或取消本轮后再发送新消息",
          );
          return;
        }
        spawnedProcessCount += 1;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId
            ? {
                ...s,
                isRunning: true,
                queuedInputs: wasRunning ? s.queuedInputs + 1 : s.queuedInputs,
              }
            : s,
        );
        broadcastSessionsSummary();
        const result = { sessionId: p.sessionId, runId: `run-${++eventSeqCounter}` };
        const acknowledge = () => respondOk(requestId, { action: "session_prompt", data: result });
        if (holdSuccess) {
          holdSuccess = false;
          heldPrompt = acknowledge;
        } else {
          acknowledge();
        }
        if (wasRunning) {
          // 运行中排队提示词在真正派发前不得提前占坑时间线。
          const queued = queuedPromptsBySession.get(p.sessionId) ?? [];
          queued.push({ text: p.text });
          queuedPromptsBySession.set(p.sessionId, queued);
          return;
        }
        const anchor = ++nextAnchorSeq;
        emitStreamDelta(
          p.sessionId,
          {
            itemKey: `user-${anchor}`,
            kind: "user_prompt",
            turnIndex: 2,
            isComplete: true,
            textDelta: p.text,
            subagentSessionId: null,
          },
          "replace",
          anchor,
        );
        return;
      }

      case "session_cancel": {
        if (!requireWrite()) return;
        const p = command.payload;
        const drainedQueued = queuedPromptsBySession.get(p.sessionId) ?? [];
        queuedPromptsBySession.delete(p.sessionId);
        const targetSess = sessions.find((s) => s.sessionId === p.sessionId);
        const targetGen = targetSess?.generation ?? GEN_ALPHA;
        sessions = sessions.map((s) =>
          s.sessionId === p.sessionId
            ? { ...s, isRunning: false, queuedInputs: 0 }
            : s,
        );
        broadcastSessionsSummary();
        respondOk(requestId, {
          action: "session_cancel",
          data: { accepted: true },
        });
        // 将运行中未曾派发的排队提示词按 FIFO 终态留痕并同步写入历史快照。
        if (drainedQueued.length > 0) {
          const pages = mainHistoryBySession.get(p.sessionId) ?? [[]];
          const lastIdx = Math.max(0, pages.length - 1);
          const tail = [...(pages[lastIdx] ?? [])];
          for (const queued of drainedQueued) {
            const anchor = ++nextAnchorSeq;
            const itemKey = `user-${anchor}`;
            const turnIndex = tail.reduce((maxT, it) => Math.max(maxT, it.turnIndex), 0) + 1;
            const histItem: TimelineHistoryItem = {
              stamp: { generation: targetGen, eventSeq: ++eventSeqCounter, anchorSeq: anchor },
              turnIndex,
              itemKey,
              kind: "user_prompt",
              mergeMode: "replace",
              isComplete: true,
              text: queued.text,
              subagentSessionId: null,
              promptStatus: "cancelled_queued",
            };
            tail.push(histItem);
            emitStreamDelta(
              p.sessionId,
              {
                itemKey,
                kind: "user_prompt",
                turnIndex,
                isComplete: true,
                textDelta: queued.text,
                subagentSessionId: null,
                promptStatus: "cancelled_queued",
              },
              "replace",
              anchor,
            );
          }
          pages[lastIdx] = tail;
          mainHistoryBySession.set(p.sessionId, pages);
        }
        return;
      }

      case "remote_status": {
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "remote_status",
          data: buildRemoteGatewayStatus(),
        });
        return;
      }

      case "remote_enable": {
        if (!requireAdmin()) return;
        remoteGatewayEnableCalls += 1;
        const p = command.payload;
        const requestedAddr = p.listenAddr?.trim() || "127.0.0.1:0";
        const resolvedAddr = requestedAddr.endsWith(":0")
          ? requestedAddr.replace(/:0$/, ":48443")
          : requestedAddr;
        const isCustom = Boolean(p.tlsCertPemPath?.trim() && p.tlsKeyPemPath?.trim());
        remoteGatewayEnabled = true;
        remoteListenAddr = resolvedAddr;
        remoteTlsMode = isCustom ? "custom_certificate" : "self_signed_spki_pinned";
        remoteTlsSpki = isCustom ? mockCustomCertSpki : mockIdentityFp;
        broadcastHostStatus();
        respondOk(requestId, {
          action: "remote_enable",
          data: buildRemoteGatewayStatus(),
        });
        return;
      }

      case "remote_disable": {
        if (!requireAdmin()) return;
        remoteGatewayEnabled = false;
        remoteListenAddr = null;
        remoteTlsMode = null;
        remoteTlsSpki = null;
        activePairingWindows = 0;
        broadcastHostStatus();
        respondOk(requestId, {
          action: "remote_disable",
          data: buildRemoteGatewayStatus(),
        });
        return;
      }

      case "remote_pairing_code": {
        if (!requireAdmin()) return;
        if (!remoteGatewayEnabled || !remoteListenAddr || !remoteTlsSpki) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "请先开启远程网关后再签发短期配对码",
            },
          });
          return;
        }
        const p = command.payload;
        const ttlSec = p.ttlSeconds ?? 300;
        if (ttlSec < 30 || ttlSec > 600) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "TTL 须在 30 至 600 秒之间",
            },
          });
          return;
        }
        const advertiseUrl = p.advertiseUrl?.trim() || `https://${remoteListenAddr}`;
        const expiresAtMs = Date.now() + ttlSec * 1000;
        const mockTok = `mock_tok_${Date.now().toString(36)}`;
        const payloadJson = JSON.stringify({
          v: 1,
          url: advertiseUrl,
          nodeId,
          spkiSha256: remoteTlsSpki,
          pairingToken: mockTok,
          expiresAtMs,
        });
        const pairingCode = `auriga-pair:v1:${encodeBase64UrlUtf8(payloadJson)}`;
        activePairingWindows += 1;
        respondOk(requestId, {
          action: "remote_pairing_code",
          data: {
            pairingCode,
            pairingToken: mockTok,
            advertiseUrl,
            nodeId,
            tlsSpkiFingerprint: remoteTlsSpki,
            expiresAtMs,
          },
        });
        return;
      }

      case "pairing_requests_list": {
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "pairing_requests_list",
          data: {
            requests: pendingPairingRequests.map((r) => ({ ...r })),
          },
        });
        return;
      }

      case "pairing_request_decide": {
        if (!requireAdmin()) return;
        const p = command.payload;
        const target = pendingPairingRequests.find((r) => r.requestId === p.requestId);
        if (!target) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: `未找到待审配对请求：${p.requestId}`,
            },
          });
          return;
        }
        const effectiveRole = p.grantedRole ?? target.role;
        if (p.approve) {
          if (effectiveRole === "unknown") {
            emitFrame({
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "invalid_request",
                message: "不允许授予 unknown 角色",
              },
            });
            return;
          }
          if (target.role === "notifier" && effectiveRole === "client") {
            emitFrame({
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "invalid_request",
                message: "安全策略禁止将 notifier 申请越权提级为 client",
              },
            });
            return;
          }
        }

        pendingPairingRequests = pendingPairingRequests.filter(
          (r) => r.requestId !== p.requestId,
        );
        let approvedDevice: PairedDeviceSummary | null = null;
        if (p.approve) {
          const boundForNotifier = pairedDevices.filter(
            (d) =>
              d.role === "client" &&
              !d.revoked &&
              d.pushTargetConfigured === true &&
              d.pushBindingNotifierId === target.deviceId,
          ).length;
          const createdDevice: PairedDeviceSummary =
            effectiveRole === "notifier"
              ? {
                  deviceId: target.deviceId,
                  role: effectiveRole,
                  revoked: false,
                  authGeneration: 1,
                  publicKeyFingerprint: target.publicKeyFingerprint,
                  boundPushTargetCount: boundForNotifier,
                }
              : {
                  deviceId: target.deviceId,
                  role: effectiveRole,
                  revoked: false,
                  authGeneration: 1,
                  publicKeyFingerprint: target.publicKeyFingerprint,
                  pushTargetConfigured: false,
                  pushBindingNotifierId: null,
                };
          approvedDevice = createdDevice;
          pairedDevices = [
            ...pairedDevices.filter((d) => d.deviceId !== target.deviceId),
            createdDevice,
          ];
          broadcastPairedDevices();
        }
        respondOk(requestId, {
          action: "pairing_request_decide",
          data: {
            requestId: p.requestId,
            status: p.approve ? "approved" : "rejected",
            approvedDevice,
          },
        });
        return;
      }

      case "device_list": {
        if (!requireAdmin()) return;
        respondOk(requestId, {
          action: "device_list",
          data: {
            devices: pairedDevices.map((d) => ({ ...d })),
            tamperedRecordCount,
          },
        });
        return;
      }

      case "device_revoke": {
        if (!requireAdmin()) return;
        const p = command.payload;
        let updatedGen: number | null = null;
        let revokedAny = false;
        let revokedRole: string | null = null;
        pairedDevices = pairedDevices.map((d) => {
          if (d.deviceId === p.deviceId && !d.revoked) {
            revokedAny = true;
            revokedRole = d.role;
            updatedGen = d.authGeneration + 1;
            return {
              ...d,
              revoked: true,
              authGeneration: updatedGen,
              ...(d.role === "notifier" ? { boundPushTargetCount: 0 } : {}),
              ...(d.role === "client"
                ? { pushTargetConfigured: false, pushBindingNotifierId: null }
                : {}),
            };
          }
          return d;
        });
        if (revokedAny && revokedRole === "notifier") {
          for (const [cid, sec] of mockBackendPushSecrets.entries()) {
            if (sec.notifierDeviceId === p.deviceId) {
              mockBackendPushSecrets.delete(cid);
            }
          }
          pairedDevices = pairedDevices.map((d) =>
            d.role === "client" && d.pushBindingNotifierId === p.deviceId
              ? { ...d, pushTargetConfigured: false, pushBindingNotifierId: null }
              : d,
          );
        } else if (revokedAny && revokedRole === "client") {
          const prevSec = mockBackendPushSecrets.get(p.deviceId);
          mockBackendPushSecrets.delete(p.deviceId);
          if (prevSec) {
            pairedDevices = pairedDevices.map((d) =>
              d.deviceId === prevSec.notifierDeviceId && !d.revoked
                ? {
                    ...d,
                    boundPushTargetCount: Math.max(0, (d.boundPushTargetCount ?? 0) - 1),
                  }
                : d,
            );
          }
        }
        broadcastPairedDevices();
        respondOk(requestId, {
          action: "device_revoke",
          data: {
            deviceId: p.deviceId,
            revoked: revokedAny,
            authGeneration: updatedGen,
          },
        });
        return;
      }

      case "harness_config_list": {
        if (!hasReadScope() && !hasAdminScope()) {
          rejectUnauthorized("当前连接范围无 Harness 能力查询权限");
          return;
        }
        const redactPaths = !hasAdminScope();
        const harnesses = [...harnessStates.entries()].map(([id, st]) => {
          const item = toRuntimeItem(id, st);
          return redactPaths
            ? { ...item, customProgram: null, detectedProgram: null, customArgs: [] }
            : item;
        });
        respondOk(requestId, {
          action: "harness_config_list",
          data: {
            harnesses,
            availableCatalog: buildAvailableCatalog(redactPaths),
          },
        });
        return;
      }

      case "harness_config_update": {
        if (!requireAdmin()) return;
        const p = command.payload;
        const hid = p.harnessId.trim();
        if (!hid || !/^[a-z0-9][a-z0-9_-]{0,31}$/.test(hid)) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: `非法 Harness 标识：${hid}`,
            },
          });
          return;
        }
        const customTrim = p.customProgram?.trim() || null;
        if (customTrim && /\.(cmd|bat)$/i.test(customTrim)) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "Windows 禁止配置 .cmd / .bat 批处理包装脚本，请使用原生 .exe",
            },
          });
          return;
        }
        const permRaw = p.defaultPermissionMode;
        if (permRaw !== null && permRaw !== undefined && /[\0\r\n]/.test(permRaw)) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: {
              status: "err",
              category: "invalid_request",
              message: "默认权限模式标识不得包含控制字符",
            },
          });
          return;
        }
        const existing = harnessStates.get(hid);
        const catalogTpl = catalogTemplates.get(hid);
        const builtin = builtinIds.has(hid);
        const source = builtin ? "builtin_plugin" : "declarative_acp";
        if (p.source != null && p.source !== source) {
          emitFrame({
            type: "command_result",
            requestId,
            outcome: { status: "err", category: "invalid_request", message: "集成来源不匹配" },
          });
          return;
        }
        const targetState: MockHarnessState = existing ?? {
          enabled: p.enabled,
          customProgram: customTrim,
          detectedProgram: catalogTpl?.detectedProgram ?? null,
          defaultPermissionMode: null,
          displayName: p.displayName?.trim() || catalogTpl?.displayName || hid,
          customArgs: [],
          source,
          removable: !builtin,
        };
        const permTrim = permRaw?.trim() || null;
        if (permTrim) {
          const caps = resolveCapabilitiesWithOverride(hid, targetState);
          if (!caps.permissionModes.some((m) => m.id === permTrim)) {
            emitFrame({
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "invalid_request",
                message: `权限模式 "${permTrim}" 不属于 ${hid} 声明的可用档位`,
              },
            });
            return;
          }
        }
        targetState.enabled = p.enabled;
        targetState.customProgram = customTrim;
        targetState.defaultPermissionMode = permTrim;
        if (p.displayName !== undefined) {
          targetState.displayName = p.displayName?.trim() || targetState.displayName || hid;
        }
        if (p.customArgs !== undefined && p.customArgs !== null) {
          targetState.customArgs = [...p.customArgs];
        }
        if (!existing) {
          harnessStates.set(hid, targetState);
        }
        respondOk(requestId, {
          action: "harness_config_update",
          data: toRuntimeItem(hid, targetState),
        });
        return;
      }

      case "harness_config_remove": {
        if (!requireAdmin()) return;
        const hid = command.payload.harnessId.trim();
        const existing = harnessStates.get(hid);
        if (!existing || !existing.removable) {
          respondOk(requestId, {
            action: "harness_config_remove",
            data: {
              harnessId: hid,
              removed: false,
            },
          });
          return;
        }
        harnessStates.delete(hid);
        respondOk(requestId, {
          action: "harness_config_remove",
          data: {
            harnessId: hid,
            removed: true,
          },
        });
        return;
      }

      case "harness_reload_env": {
        if (!requireAdmin()) return;
        mockEnvRevision += 1;
        const targetId = command.payload.harnessId?.trim();
        const reloadedIds = targetId
          ? (harnessStates.has(targetId) ? [targetId] : [])
          : [...harnessStates.entries()]
              .filter(([, st]) => st.enabled)
              .map(([id]) => id);
        respondOk(requestId, {
          action: "harness_reload_env",
          data: {
            envRevision: mockEnvRevision,
            pathEntriesCount: 14,
            reloadedHarnessIds: reloadedIds,
            reloadedAtMs: Date.now(),
          },
        });
        return;
      }

      case "storage_stats": {
        if (!hasReadScope() && !hasAdminScope()) {
          rejectUnauthorized("当前连接范围无存储账单查看权限");
          return;
        }
        const sanitizedDirs = localStorageStats.nativeHarnessDirs.map((dir) =>
          grantedScope === "remote_client" ? { ...dir, displayPath: null } : { ...dir },
        );
        respondOk(requestId, {
          action: "storage_stats",
          data: {
            ...localStorageStats,
            nativeHarnessDirs: sanitizedDirs,
            softWarnings: localStorageStats.softWarnings.map((w) => ({ ...w })),
          },
        });
        return;
      }

      case "storage_compact_cold": {
        if (!hasWriteScope() && !hasAdminScope()) {
          rejectUnauthorized("当前连接范围无冷态存储瘦身权限");
          return;
        }
        const compacted = applyMockColdCompaction(localStorageStats);
        localStorageStats = compacted.next;
        respondOk(requestId, {
          action: "storage_compact_cold",
          data: compacted.report,
        });
        return;
      }

      default: {
        const fallbackAction = (command as { readonly action: string }).action;
        emitFrame({
          type: "command_result",
          requestId,
          outcome: {
            status: "err",
            category: "capability_unsupported",
            message: `Mock 宿主暂未实现指令：${fallbackAction}`,
          },
        });
      }
    }
  };

  const welcomeFrame: WelcomeFrame = {
    nodeId,
    protocolVersion: PROTOCOL_VERSION,
    productVersion: "0.1.0-preview",
    grantedScope,
    acceptedFeatures: ["cursor_stream", "sessions_summary"],
  };

  const createChannelTransport = (): FrameSessionTransport => {
    const channel: RawFrameChannel = {
      preAuthorizedWelcome: async () => welcomeFrame,
      async send(frame: ClientFrame): Promise<void> {
        if (frame.type === "subscribe") {
          if (frame.target.kind === "watch") {
            const topic = frame.target.topic;
            const authorized =
              (topic === "host_status" && (hasReadScope() || hasAdminScope())) ||
              (topic === "paired_devices" && hasAdminScope()) ||
              (topic === "sessions_summary" && hasReadScope()) ||
              (topic === "attention_digest" && hasNotifierScope());
            if (!authorized) {
              queueMicrotask(() => {
                emitFrame({
                  type: "subscription_rejected",
                  subscriptionId: frame.subscriptionId,
                  category: "unauthorized",
                  message: `当前连接范围无权订阅主题 ${topic}`,
                });
              });
              return;
            }
            frameTrace.push("subscribe:watch:" + topic);
            watchSubscriptions.set(frame.subscriptionId, topic);
            queueMicrotask(() => {
              if (topic === "sessions_summary") {
                broadcastSessionsSummary();
              } else if (topic === "host_status") {
                broadcastHostStatus();
              } else if (topic === "paired_devices") {
                broadcastPairedDevices();
              }
            });
          } else {
            if (!hasReadScope()) {
              queueMicrotask(() => {
                emitFrame({
                  type: "subscription_rejected",
                  subscriptionId: frame.subscriptionId,
                  category: "unauthorized",
                  message: "当前连接范围无会话流读取权限",
                });
              });
              return;
            }
            if (frame.target.streamId === revertedId && refreshFault === "send") {
              await new Promise(resolve => setTimeout(resolve, 20));
              throw new Error("订阅发送失败");
            }
            if (frame.target.streamId === revertedId && (refreshFault === "reject" || refreshFault === "rejectSync")) {
              // 拒绝紧邻下一条子索引响应到达，晚于本地 send 成功。
              const reject = () => emitFrame({
                type: "subscription_rejected", subscriptionId: frame.subscriptionId,
                category: "unauthorized", message: "订阅拒绝",
              });
              if (refreshFault === "rejectSync") reject();
              else deliverRejection = reject;
              return;
            }
            streamSubscriptions.set(frame.subscriptionId, frame.target.streamId);
            frameTrace.push(`subscribe:cursor_stream:${frame.target.streamId}`);
          }
          return;
        }
        if (frame.type === "unsubscribe") {
          watchSubscriptions.delete(frame.subscriptionId);
          streamSubscriptions.delete(frame.subscriptionId);
          return;
        }
        if (frame.type === "command") {
          frameTrace.push(`command:${frame.command.action}`);
          queueMicrotask(() => {
            handleCommand(frame.requestId, frame.command);
          });
        }
      },
      onFrame(handler) {
        frameListeners.add(handler);
        return () => {
          frameListeners.delete(handler);
        };
      },
      onDisconnect(handler) {
        disconnectListeners.add(handler);
        return () => {
          disconnectListeners.delete(handler);
        };
      },
    };
    return new FrameSessionTransport(channel);
  };

  const mockBlobBytesById: ReadonlyMap<string, Uint8Array> | null = options.showcase
    ? (() => {
        const encoder = new TextEncoder();
        const hugeLines = Array.from({ length: 5200 }, (_, i) => {
          const seq = String(i + 1).padStart(4, "0");
          return `[showcase-log-${seq}] cargo test check passed - payload-ok-0123456789`;
        }).join("\n");
        const mediumContent = Array.from({ length: 3200 }, (_, i) => {
          const seq = String(i + 1).padStart(4, "0");
          return `export const showcaseLine_${seq} = "auriga-medium-blob-fixture";`;
        }).join("\n");
        const diffFullText = [
          "--- a/src/app.ts",
          "+++ b/src/app.ts",
          "@@ -1,4 +1,6 @@",
          " export const appVersion = 2;",
          " export const ready = true;",
          "+export const showcaseDiffBlob = true;",
          "+export const strictSecurity = true;",
        ].join("\n");
        return new Map<string, Uint8Array>([
          ["blob-showcase-huge01", encoder.encode(hugeLines)],
          ["blob-0123456789abcdef", encoder.encode(hugeLines.slice(0, 96_000))],
          ["blob-huge0123456789", encoder.encode(hugeLines)],
          ["df-0123456789abcdef", encoder.encode(diffFullText)],
          ["blob-ws-large-cur", encoder.encode(largeCurContent)],
          ["blob-ws-large-base", encoder.encode(largeBaseContent)],
          ["blob-ws-medium-cur", encoder.encode(mediumContent)],
        ]);
      })()
    : null;

  const readMockBlobSlice = (
    blobId: string,
    start: number,
    endInclusive: number,
  ): {
    readonly bytes: Uint8Array;
    readonly text: string;
    readonly contentRange: string;
    readonly status: number;
  } | null => {
    if (!mockBlobBytesById) {
      return null;
    }
    const raw = mockBlobBytesById.get(blobId);
    if (!raw || raw.byteLength === 0) {
      return null;
    }
    const safeStart = Math.max(0, Math.min(start, raw.byteLength - 1));
    const safeEnd = Math.max(safeStart, Math.min(endInclusive, raw.byteLength - 1));
    const sliced = raw.slice(safeStart, safeEnd + 1);
    return {
      bytes: sliced,
      text: new TextDecoder("utf-8").decode(sliced),
      contentRange: `bytes ${safeStart}-${safeEnd}/${raw.byteLength}`,
      status: 206,
    };
  };

  const transport = createChannelTransport();

  const host: MockHostTestHandle = {
    setHistoryFixture(fixture) {
      historyFixture = fixture;
      eventSeqCounter = fixture.boundary;
    },
    failRevertRefresh(fault) { refreshFault = fault; },
    releaseRevertRefresh() {
      const pending = heldRefresh.splice(0);
      pending.forEach(deliver => deliver());
      return pending.length;
    },
    resetFixtureGeneration() {
      const fixture = historyFixture;
      if (!fixture?.sessionId) throw Error("missing fixture");
      const generation = "gen-edit-reset" as TimelineGenerationToken;
      historyFixture = {...fixture, items:fixture.items.map(i => ({
        ...i, stamp:{...i.stamp,generation},
      }))};
      sessions = sessions.map(s => s.sessionId === fixture.sessionId ? {...s,generation} : s);
      localChannelContext.emitReset(fixture.sessionId,generation);
      broadcastSessionsSummary();
    },
    emitHistoryDelta(delta, mode, anchor) {
      emitStreamDelta(historyFixture?.sessionId ?? "sess-alpha", delta, mode, anchor);
      return eventSeqCounter;
    },
    getSessionsSummary: () => structuredClone(sessions),
    failNextPrompt: (error) => { nextPromptError = error; },
    holdNextPromptSuccess: () => { holdSuccess = true; },
    releasePrompt: () => {
      heldPrompt?.();
      heldPrompt = undefined;
    },
    getCommandCalls: () => [...commandCalls],
    getFrameTrace: () => [...frameTrace],
    getReleasedBlobIds: () => [...releasedBlobIds],
    getSpawnedProcessCount: () => spawnedProcessCount,
    pushPairedDevicesWatchSnapshot: (nextDevices) => {
      pairedDevices = nextDevices.map((d) => ({ ...d }));
      broadcastPairedDevices();
    },
    injectPushGovernanceFixture: () => {
      const secretHpkePubkey = "BMOCK_SECRET_HPKE_PUBKEY_DO_NOT_LEAK_DOM_9999";
      const secretPushTargetId = "pt_0123456789abcdef0123456789abcdef";
      const notifierDeviceId = "dev_notifier_beta";
      const clientDeviceId = "dev_mobile_bound";
      mockBackendPushSecrets.set(clientDeviceId, {
        notifierDeviceId,
        hpkePublicKeyB64: secretHpkePubkey,
        pushTargetId: secretPushTargetId,
      });
      pairedDevices = [
        {
          deviceId: "dev_existing_workstation",
          role: "client",
          revoked: false,
          authGeneration: 1,
          publicKeyFingerprint: "abcdef0123456789".repeat(4),
          pushTargetConfigured: false,
          pushBindingNotifierId: null,
        },
        {
          deviceId: clientDeviceId,
          role: "client",
          revoked: false,
          authGeneration: 2,
          publicKeyFingerprint: "1122334455667788".repeat(4),
          pushTargetConfigured: true,
          pushBindingNotifierId: notifierDeviceId,
        },
      ];
      pendingPairingRequests = [
        {
          requestId: "req-pair-alpha",
          deviceId: "dev_mobile_alpha",
          role: "client",
          publicKeyFingerprint: "aaaa1111bbbb2222cccc3333dddd4444eeee5555ffff66661111222233334444",
          status: "pending",
          createdAtMs: 1_764_900_001_000,
          expiresAtMs: 1_764_900_301_000,
        },
        {
          requestId: "req-pair-beta",
          deviceId: notifierDeviceId,
          role: "notifier",
          publicKeyFingerprint: "9999888877776666555544443333222211110000aaaabbbbccccddddeeeeffff",
          status: "pending",
          createdAtMs: 1_764_900_002_000,
          expiresAtMs: 1_764_900_302_000,
        },
      ];
      broadcastPairedDevices();
      return {
        secretHpkePubkey,
        secretPushTargetId,
        notifierDeviceId,
        clientDeviceId,
      };
    },
    setApprovalDelayMs: (delayMs) => {
      approvalDelayMs = delayMs;
    },
    injectXssSamples: (sessionId = "sess-alpha") => {
      sessions = sessions.map((s) =>
        s.sessionId === sessionId
          ? { ...s, title: '<img src=x onerror="window.__aurigaXss=2">XSS标题' }
          : s,
      );
      broadcastSessionsSummary();
      const a1 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-msg-${a1}`,
          kind: "assistant_message",
          turnIndex: 3,
          isComplete: true,
          textDelta: [
            '<script>window.__aurigaXss=1</script>',
            '<img src=x onerror="window.__aurigaXss=2">',
            '<svg><script>window.__aurigaXss=3</script></svg>',
            "点击 [evil](javascript:window.__aurigaXss=4)",
            "或 data:text/html,<script>window.__aurigaXss=5</script>",
          ].join("\n"),
          subagentSessionId: null,
        },
        "replace",
        a1,
      );
      const a2 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-tool-${a2}`,
          kind: "tool_call",
          turnIndex: 3,
          isComplete: true,
          textDelta: [
            "[bash] xss output",
            "```diff",
            "--- a/xss.txt",
            "+++ b/xss.txt",
            "@@ -1,1 +1,2 @@",
            "-safe",
            '+<script>window.__aurigaXss=6</script>',
            "```",
          ].join("\n"),
          subagentSessionId: null,
        },
        "replace",
        a2,
      );
      const a3 = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `xss-appr-${a3}`,
          kind: "approval_card",
          turnIndex: 3,
          isComplete: false,
          textDelta: "XSS 审批卡片测试",
          subagentSessionId: null,
          approvalCard: {
            approvalId: `appr-xss-${a3}`,
            toolCallId: `tc-xss-${a3}`,
            toolName: '<img src=x onerror="window.__aurigaXss=7">bad_tool',
            status: "pending",
            selectedOptionId: null,
            options: [
              {
                optionId: "allow_once",
                optionIdRawJson: '"allow_once"',
                label: '<script>window.__aurigaXss=8</script>允许',
                kind: "allow_once",
                rawJson: "{}",
              },
            ],
            subagentSessionId: null,
          },
        },
        "replace",
        a3,
      );
    },
    injectWideOverflowSamples: (sessionId = "sess-alpha") => {
      const longToken = `WIDE_UNBREAKABLE_${"X".repeat(220)}_END`;
      sessions = sessions.map((s) =>
        s.sessionId === sessionId ? { ...s, title: longToken } : s,
      );
      broadcastSessionsSummary();
      const anchor = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey: `wide-msg-${anchor}`,
          kind: "assistant_message",
          turnIndex: 3,
          isComplete: true,
          textDelta: `${longToken}\n\n\`\`\`ts\nconst overflow = "${"Y".repeat(240)}";\n\`\`\``,
          subagentSessionId: null,
        },
        "replace",
        anchor,
      );
    },
    lagAlpha: () => {
      for (const [subscriptionId,id] of streamSubscriptions) {
        if (id === "sess-alpha") emitFrame({type:"stream_lagged",subscriptionId,
          notice:{generation:GEN_ALPHA,watermarkEventSeq:210}});
      }
    },
    resumeAlpha: () => {
      const resume = pendingPage; pendingPage = undefined; pausedScope = ""; resume?.();
    },
    alphaStatus: () => ({paused:pausedScope,subscribed:[...streamSubscriptions.values()].includes("sess-alpha"),requests:[...alphaRequests]}),
    betaSubscribed: () => [...streamSubscriptions.values()].includes("sess-beta"),
    lagBetaHistory: (gap) => {
      betaGap = gap;
      for (const [subscriptionId, id] of streamSubscriptions) {
        if (id === "sess-beta") emitFrame({
          type: "stream_lagged", subscriptionId,
          notice: { generation: GEN_BETA, watermarkEventSeq: 19 },
        });
      }
    },
    pushDeltaItem: (sessionId, itemKey, text, eventSeqOverride) => {
      const anchor = ++nextAnchorSeq;
      const sess = sessions.find((s) => s.sessionId === sessionId);
      const generation = sess?.generation ?? GEN_ALPHA;
      const seq = eventSeqOverride ?? ++eventSeqCounter;
      for (const [subId, targetStreamId] of streamSubscriptions) {
        if (targetStreamId === sessionId) {
          emitFrame({
            type: "stream_delta",
            subscriptionId: subId,
            frame: {
              streamId: sessionId,
              stamp: { generation, eventSeq: seq, anchorSeq: anchor },
              mergeMode: "replace",
              coalesced: false,
              delta: {
                itemKey,
                kind: "assistant_message",
                turnIndex: 3,
                isComplete: true,
                textDelta: text,
                subagentSessionId: null,
              },
            },
          });
        }
      }
    },
    startStreamBurst: (sessionId = "sess-alpha", count = 80) => {
      if (burstTimer !== null) {
        clearInterval(burstTimer);
      }
      const anchor = ++nextAnchorSeq;
      const itemKey = `burst-msg-${anchor}`;
      let tick = 0;
      burstTimer = setInterval(() => {
        tick += 1;
        emitStreamDelta(
          sessionId,
          {
            itemKey,
            kind: "assistant_message",
            turnIndex: 4,
            isComplete: tick >= count,
            textDelta: tick % 4 === 0 ? `replace-frame-${tick} ` : `chunk-${tick} `,
            subagentSessionId: null,
          },
          tick % 4 === 0 ? "replace" : "append",
          anchor,
        );
        sessions = sessions.map((s) =>
          s.sessionId === sessionId
            ? { ...s, isRunning: tick < count, queuedInputs: tick % 3 }
            : s,
        );
        broadcastSessionsSummary();
        if (tick >= count && burstTimer !== null) {
          clearInterval(burstTimer);
          burstTimer = null;
        }
      }, 15);
    },
    stopStreamBurst: () => {
      if (burstTimer !== null) {
        clearInterval(burstTimer);
        burstTimer = null;
      }
    },
    resolveApprovalRemotely: (sessionId, approvalId, outcome, selectedOptionId = null) => {
      applyApprovalResolution(
        localChannelContext,
        sessionId,
        approvalId,
        outcome,
        outcome === "approved" ? (selectedOptionId ?? "allow_once") : null,
      );
    },
    setSessionsSummary: (nextSessions) => {
      sessions = [...nextSessions];
      broadcastSessionsSummary();
    },
    setSessionIdleWarning: (sessionId, warning, opts) => {
      sessions = sessions.map((s) =>
        s.sessionId === sessionId
          ? {
              ...s,
              isRunning: opts?.isRunning !== undefined ? opts.isRunning : warning !== null ? true : s.isRunning,
              idleWarning: warning,
            }
          : s,
      );
      broadcastSessionsSummary();
    },
    markHarnessUnintegrated: (harnessId) => {
      harnessStates.delete(harnessId);
    },
    setHarnessCapabilitiesOverride: (harnessId, patch, targetNodeId) => {
      if (targetNodeId) {
        const list = remoteHarnessConfigsByNode.get(targetNodeId);
        if (list) {
          remoteHarnessConfigsByNode.set(
            targetNodeId,
            list.map((item) =>
              item.harnessId === harnessId
                ? { ...item, capabilities: { ...item.capabilities, ...patch } }
                : item,
            ),
          );
        }
        return;
      }
      const st = harnessStates.get(harnessId);
      if (st) {
        st.capabilitiesOverride = { ...(st.capabilitiesOverride ?? {}), ...patch };
      }
    },
    injectApprovalCard: (sessionId, itemKey, approvalCard, text) => {
      const anchor = ++nextAnchorSeq;
      emitStreamDelta(
        sessionId,
        {
          itemKey,
          kind: "approval_card",
          turnIndex: 3,
          isComplete: approvalCard.status !== "pending",
          textDelta: text ?? approvalCard.toolName,
          subagentSessionId: approvalCard.subagentSessionId ?? null,
          approvalCard,
        },
        "replace",
        anchor,
      );
    },
    injectUrlElicitationCard: (sessionId, itemKey, elicitationCard, text) => {
      const anchor = ++nextAnchorSeq;
      const sess = sessions.find((s) => s.sessionId === sessionId);
      const generation = sess?.generation ?? GEN_ALPHA;
      const item: TimelineHistoryItem = {
        stamp: {
          generation,
          eventSeq: eventSeqCounter + 1,
          anchorSeq: anchor,
        },
        turnIndex: 3,
        itemKey,
        kind: "elicitation_card",
        mergeMode: "replace",
        isComplete: elicitationCard.status !== "pending",
        text: text ?? elicitationCard.urlAuth?.message ?? "",
        subagentSessionId: elicitationCard.subagentSessionId ?? null,
        elicitationCard,
      };
      const pages = mainHistoryBySession.get(sessionId);
      if (!pages || pages.length === 0) {
        mainHistoryBySession.set(sessionId, [[item]]);
      } else {
        const latestPage = pages[pages.length - 1];
        if (latestPage) {
          latestPage.push(item);
        } else {
          pages.push([item]);
        }
      }
      emitStreamDelta(
        sessionId,
        {
          itemKey,
          kind: "elicitation_card",
          turnIndex: 3,
          isComplete: elicitationCard.status !== "pending",
          textDelta: text ?? elicitationCard.urlAuth?.message ?? null,
          subagentSessionId: elicitationCard.subagentSessionId ?? null,
          elicitationCard,
        },
        "replace",
        anchor,
      );
    },
    triggerCloseGuardWarning: (summary) => {
      for (const listener of closeGuardListeners) {
        listener(summary);
      }
    },
    triggerHostDisconnect: (reason) => {
      for (const listener of disconnectListeners) {
        listener(reason);
      }
      for (const listener of bridgeDisconnectListeners) {
        listener(reason);
      }
    },
    setNextReconnectOutcome: (outcome) => {
      nextReconnectOutcome = outcome;
    },
    getConfirmCloseWindowCalls: () => confirmCloseWindowCalls,
    getReconnectHostCalls: () => reconnectHostCalls,
    setExternalListUnsupported: (flag) => {
      externalListUnsupported = flag;
    },
    getProbeRemoteConnectionsCalls: () => probeRemoteConnectionsCalls,
    getPairingSubmitCalls: () => pairingSubmitCalls,
    getRemoteGatewayEnableCalls: () => remoteGatewayEnableCalls,
    setNextPairingOutcome: (outcome) => {
      nextPairingOutcome = outcome;
    },
    setTamperedRecordCount: (count) => {
      tamperedRecordCount = count;
    },
    injectRemoteNodeState: (patch) => {
      const existing = remoteNodesMap.get(patch.nodeId);
      if (!existing) return;
      const updated: RemoteNodeSnapshot = { ...existing, ...patch };
      remoteNodesMap.set(patch.nodeId, updated);
      emitRemoteNodeState(updated);
    },
    addMockRemoteNode: (snap, nodeSessions = []) => {
      remoteNodesMap.set(snap.nodeId, snap);
      remoteSessionsByNode.set(snap.nodeId, [...nodeSessions]);
      emitRemoteNodeState(snap);
    },
    createBridgeTestControl: () => {
      const buildBootstrapSnapshot = (): DesktopBootstrapState => {
        const remoteNodes = [...remoteNodesMap.values()];
        return {
          connected: true,
          backing: "standalone_preview",
          localHost: {
            connected: true,
            nodeId,
            grantedScope,
            protocolVersion: PROTOCOL_VERSION,
            productVersion: "0.1.0-preview",
            acceptedFeatures: ["cursor_stream", "sessions_summary"],
            backing: "standalone_preview",
          },
          desktopDeviceId: "dev_desktop_preview",
          desktopKeyProtectionLevel: "os_protected_user_store",
          remoteNodes,
          nodeId,
          grantedScope,
          platform: "tauri-windows",
          desktopProductVersion: "0.1.0-preview",
          desktopProtocolVersion: PROTOCOL_VERSION,
          protocolVersion: PROTOCOL_VERSION,
          productVersion: "0.1.0-preview",
          acceptedFeatures: ["cursor_stream", "sessions_summary"],
        };
      };

      const handleRemoteNodeFrame = (targetNodeId: string, frame: ClientFrame) => {
        const snap = remoteNodesMap.get(targetNodeId);
        if (!snap || snap.status !== "connected") return;
        const scope = snap.grantedScope ?? "remote_client";
        const canReadRemote = scope === "remote_client" || scope === "local_owner";
        const canWriteRemote = scope === "remote_client" || scope === "local_owner";
        const nodeSessions = remoteSessionsByNode.get(targetNodeId) ?? [];

        if (frame.type === "subscribe") {
          if (frame.target.kind === "watch" && frame.target.topic === "sessions_summary") {
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "subscription_rejected",
                subscriptionId: frame.subscriptionId,
                category: "unauthorized",
                message: "远程设备无会话列表订阅权限",
              });
              return;
            }
            const subs = remoteWatchSubs.get(targetNodeId) ?? new Set();
            subs.add({ subId: frame.subscriptionId, topic: "sessions_summary" });
            remoteWatchSubs.set(targetNodeId, subs);
            emitRemoteFrame(targetNodeId, {
              type: "watch_update",
              subscriptionId: frame.subscriptionId,
              revision: ++watchRevision,
              state: { topic: "sessions_summary", snapshot: [...nodeSessions] },
            });
          }
          return;
        }

        if (frame.type !== "command") return;
        const { requestId, command } = frame;
        commandCalls.push({
          requestId,
          action: command.action,
          payload: command.payload,
          nodeId: targetNodeId,
        });

        const remoteCtx: MockNodeCommandChannel = {
          isRemote: true,
          canRead: () => canReadRemote,
          canWrite: () => canWriteRemote,
          isLocalOwner: () => false,
          getSessions: () => remoteSessionsByNode.get(targetNodeId) ?? [],
          setSessions: (next) => {
            remoteSessionsByNode.set(targetNodeId, next);
          },
          broadcastSessionsSummary: () => {
            const subs = remoteWatchSubs.get(targetNodeId);
            if (!subs) return;
            const latest = remoteSessionsByNode.get(targetNodeId) ?? [];
            watchRevision += 1;
            for (const sub of subs) {
              if (sub.topic === "sessions_summary") {
                emitRemoteFrame(targetNodeId, {
                  type: "watch_update",
                  subscriptionId: sub.subId,
                  revision: watchRevision,
                  state: { topic: "sessions_summary", snapshot: [...latest] },
                });
              }
            }
          },
          getHistoryPages: (sessionId) => {
            let bySess = remoteHistoryByNode.get(targetNodeId);
            if (!bySess) {
              bySess = new Map();
              remoteHistoryByNode.set(targetNodeId, bySess);
            }
            let pages = bySess.get(sessionId);
            if (!pages) {
              const sess = (remoteSessionsByNode.get(targetNodeId) ?? []).find(
                (s) => s.sessionId === sessionId,
              );
              pages = buildDefaultRemoteHistory(
                targetNodeId,
                sess?.generation ?? GEN_BETA,
              );
              bySess.set(sessionId, pages);
            }
            return pages;
          },
          setHistoryPages: (sessionId, pages) => {
            let bySess = remoteHistoryByNode.get(targetNodeId);
            if (!bySess) {
              bySess = new Map();
              remoteHistoryByNode.set(targetNodeId, bySess);
            }
            bySess.set(sessionId, pages);
          },
          deleteSessionData: (sessionId) => {
            remoteHistoryByNode.get(targetNodeId)?.delete(sessionId);
          },
          emitDelta: () => {
            // 远程模拟通道目前不维护持久化游标流表，关键结果通过命令响应与历史回读暴露
          },
          emitReset: () => {
            // 同上
          },
          respondOk: (reqId, response) => {
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId: reqId,
              outcome: { status: "ok", response },
            });
          },
          respondErr: (reqId, category, message) => {
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId: reqId,
              outcome: { status: "err", category, message },
            });
          },
          getHarnessConfig: (harnessId) =>
            (remoteHarnessConfigsByNode.get(targetNodeId) ?? []).find(
              (item) => item.harnessId === harnessId,
            ),
        };

        if (handleSharedSessionWorkspaceCommand(remoteCtx, requestId, command)) {
          return;
        }

        switch (command.action) {
          case "harness_config_list": {
            if (options.remoteHarnessListFail) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "internal_unavailable",
                  message: "mock: remote harness_config_list unavailable",
                },
              });
              return;
            }
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权查询 Harness 能力列表",
                },
              });
              return;
            }
            const rawList = remoteHarnessConfigsByNode.get(targetNodeId) ?? [];
            const sanitized = rawList.map((item) => ({
              ...item,
              customProgram: null,
              detectedProgram: null,
            }));
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "harness_config_list",
                  data: {
                    harnesses: sanitized,
                  },
                },
              },
            });
            return;
          }

          case "storage_stats": {
            if (!canReadRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权查询存储账单",
                },
              });
              return;
            }
            const currentStats =
              remoteStorageByNode.get(targetNodeId) ?? buildInitialRemoteStorageStats();
            remoteStorageByNode.set(targetNodeId, currentStats);
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "storage_stats",
                  data: {
                    ...currentStats,
                    nativeHarnessDirs: currentStats.nativeHarnessDirs.map((dir) => ({
                      ...dir,
                      displayPath: null,
                    })),
                    softWarnings: currentStats.softWarnings.map((w) => ({ ...w })),
                  },
                },
              },
            });
            return;
          }

          case "storage_compact_cold": {
            if (!canWriteRemote) {
              emitRemoteFrame(targetNodeId, {
                type: "command_result",
                requestId,
                outcome: {
                  status: "err",
                  category: "unauthorized",
                  message: "remote_notifier 无权执行冷态瘦身",
                },
              });
              return;
            }
            const currentStats =
              remoteStorageByNode.get(targetNodeId) ?? buildInitialRemoteStorageStats();
            const compacted = applyMockColdCompaction(currentStats);
            remoteStorageByNode.set(targetNodeId, compacted.next);
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "ok",
                response: {
                  action: "storage_compact_cold",
                  data: compacted.report,
                },
              },
            });
            return;
          }

          default:
            emitRemoteFrame(targetNodeId, {
              type: "command_result",
              requestId,
              outcome: {
                status: "err",
                category: "unauthorized",
                message: `远程节点无权或暂不支持指令：${command.action}`,
              },
            });
        }
      };

      return {
        onBootstrap: () => buildBootstrapSnapshot(),
        subscribeCloseGuard: (handler) => {
          closeGuardListeners.add(handler);
          return () => {
            closeGuardListeners.delete(handler);
          };
        },
        subscribeHostDisconnected: (handler) => {
          bridgeDisconnectListeners.add(handler);
          return () => {
            bridgeDisconnectListeners.delete(handler);
          };
        },
        onConfirmCloseWindow: () => {
          confirmCloseWindowCalls += 1;
        },
        onReconnectHost: async () => {
          reconnectHostCalls += 1;
          if (!nextReconnectOutcome.ok) {
            throw new Error(nextReconnectOutcome.message);
          }
          watchSubscriptions.clear();
          streamSubscriptions.clear();
          return buildBootstrapSnapshot();
        },
        onSendRemoteFrame: async (targetNodeId, frame) => {
          queueMicrotask(() => handleRemoteNodeFrame(targetNodeId, frame));
        },
        subscribeRemoteServerFrame: (handler) => {
          remoteFrameListeners.add(handler);
          return () => {
            remoteFrameListeners.delete(handler);
          };
        },
        subscribeRemoteNodeState: (handler) => {
          remoteNodeStateListeners.add(handler);
          return () => {
            remoteNodeStateListeners.delete(handler);
          };
        },
        onListRemoteNodes: async () => [...remoteNodesMap.values()],
        onPreviewPairingCode: async (rawCode) => {
          const parsed = parsePairingCodeClientSide(rawCode);
          if (!parsed.ok) {
            throw new Error(parsed.message);
          }
          return parsed.preview;
        },
        onSubmitPairing: async (rawCode, label) => {
          pairingSubmitCalls += 1;
          const parsed = parsePairingCodeClientSide(rawCode);
          if (!parsed.ok) {
            throw new Error(parsed.message);
          }
          const sid = `pair-sess-${pairingSubmitCalls}`;
          const reqId = `req-2a-${pairingSubmitCalls}`;
          pairingSessions.set(sid, {
            nodeId: parsed.preview.nodeId,
            url: parsed.preview.url,
            spkiSha256: parsed.preview.spkiSha256,
            label: label?.trim() || parsed.preview.nodeId,
            requestId: reqId,
            expiresAtMs: parsed.preview.expiresAtMs || Date.now() + 300_000,
            pollCount: 0,
          });
          return {
            pairingSessionId: sid,
            nodeId: parsed.preview.nodeId,
            requestId: reqId,
            status: "pending",
            expiresAtMs: parsed.preview.expiresAtMs || Date.now() + 300_000,
          };
        },
        onPollPairing: async (pairingSessionId): Promise<PairingPollView> => {
          const rec = pairingSessions.get(pairingSessionId);
          if (!rec) {
            throw new Error("配对会话不存在或已清理");
          }
          rec.pollCount += 1;
          if (rec.pollCount === 1) {
            return {
              pairingSessionId,
              nodeId: rec.nodeId,
              requestId: rec.requestId,
              status: "pending",
              expiresAtMs: rec.expiresAtMs,
              node: null,
            };
          }
          pairingSessions.delete(pairingSessionId);
          if (nextPairingOutcome !== "approved") {
            return {
              pairingSessionId,
              nodeId: rec.nodeId,
              requestId: rec.requestId,
              status: nextPairingOutcome,
              expiresAtMs: rec.expiresAtMs,
              node: null,
            };
          }
          const newNode: RemoteNodeSnapshot = {
            nodeId: rec.nodeId,
            label: rec.label,
            url: rec.url,
            spkiSha256: rec.spkiSha256,
            spkiGroupedFingerprint: formatSpkiGrouped(rec.spkiSha256),
            status: "connected",
            disconnectCategory: null,
            errorMessage: null,
            grantedScope: "remote_client",
            acceptedFeatures: ["cursor_stream", "sessions_summary"],
            addedAtMs: Date.now(),
            autoReconnectAttempts: 0,
            connectionGeneration: 1,
            pingSentCount: 0,
          };
          remoteNodesMap.set(rec.nodeId, newNode);
          if (!remoteSessionsByNode.has(rec.nodeId)) {
            remoteSessionsByNode.set(rec.nodeId, [
              {
                sessionId: `sess-${rec.nodeId}-1`,
                harnessId: "codex",
                workspacePath: "/srv/remote-ws",
                title: `${rec.label} 默认会话`,
                isRunning: false,
                queuedInputs: 0,
                pendingApprovals: 0,
                archived: false,
                generation: GEN_BETA,
                capabilities: mockCapabilitiesFor("codex"),
                isWorktree: false,
                worktreeCleaned: false,
              },
            ]);
          }
          emitRemoteNodeState(newNode);
          return {
            pairingSessionId,
            nodeId: rec.nodeId,
            requestId: rec.requestId,
            status: "approved",
            expiresAtMs: rec.expiresAtMs,
            node: newNode,
          };
        },
        onConnectRemoteNode: async (targetId) => {
          const existing = remoteNodesMap.get(targetId);
          if (!existing) {
            throw new Error(`未知远程节点：${targetId}`);
          }
          const updated: RemoteNodeSnapshot = {
            ...existing,
            status: "connected",
            disconnectCategory: null,
            errorMessage: null,
            connectionGeneration: existing.connectionGeneration + 1,
          };
          remoteNodesMap.set(targetId, updated);
          emitRemoteNodeState(updated);
          return updated;
        },
        onDisconnectRemoteNode: async (targetId) => {
          const existing = remoteNodesMap.get(targetId);
          if (!existing) return;
          const updated: RemoteNodeSnapshot = {
            ...existing,
            status: "disconnected",
            disconnectCategory: "user_disconnected",
            errorMessage: "user_disconnected: 已由用户手动断开连接",
          };
          remoteNodesMap.set(targetId, updated);
          emitRemoteNodeState(updated);
        },
        onRemoveRemoteNode: async (targetId) => {
          remoteNodesMap.delete(targetId);
          remoteSessionsByNode.delete(targetId);
        },
        onProbeRemoteConnections: async () => {
          probeRemoteConnectionsCalls += 1;
        },
        onInspectTlsCert: async (certPath, keyPath) => {
          if (!certPath.trim() || !keyPath.trim()) {
            throw new Error("证书与私钥路径不能为空");
          }
          return {
            mode: "custom_certificate",
            spkiFingerprintHex: mockCustomCertSpki,
            spkiGroupedFingerprint: formatSpkiGrouped(mockCustomCertSpki),
          };
        },
        ...(options.showcase
          ? {
              onLoadBlobRange: async (
                _nodeId: string,
                blobId: string,
                start: number,
                endInclusive: number,
              ): Promise<BlobRangeChunk | null> => {
                const slice = readMockBlobSlice(blobId, start, endInclusive);
                if (!slice) {
                  return null;
                }
                return {
                  text: slice.text,
                  contentRange: slice.contentRange,
                  status: slice.status,
                };
              },
            }
          : {}),
      };
    },
    createTransport: () => createChannelTransport(),
    ...(options.showcase ? { readMockBlobRange: readMockBlobSlice } : {}),
  };

  if (typeof window !== "undefined") {
    window.__aurigaMockHost = host;
  }

  return { transport, host };
}
